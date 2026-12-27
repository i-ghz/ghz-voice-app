//! What the windows can ask. `src/lib/backend.js` has one function for each.
//!
//! A plain command runs on the main thread and would freeze the windows: whatever touches the
//! disk, the network, the microphones or a permission goes through `away`.

use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::audio::{convert, devices};
use crate::cleanup::ollama;
use crate::dictation::By;
use crate::failure::Failure;
use crate::history::Entry;
use crate::log::note;
use crate::permissions::{self, Control, FnUse, Microphone, Page};
use crate::service::{self, check_url};
use crate::settings::{Engine, Settings};
use crate::state::AppState;
use crate::transcription::local;
use crate::transcription::models::{self, Listed};
use crate::{dictation, events, hotkey, login, paste, windows};

/// `Err` is a sentence for the person.
type Answer<T> = Result<T, String>;

async fn away<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Answer<T> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|_| "Something went wrong. Please try again.".to_owned())
}

fn shown(failure: Failure) -> String {
    note(&failure.logged);
    failure.shown
}

/// Logs the reason and gives `sentence` to the person.
fn or_say<T>(result: anyhow::Result<T>, sentence: &str) -> Answer<T> {
    result.map_err(|error| {
        note(format!("{sentence} {error}"));
        sentence.to_owned()
    })
}

// --- Settings

#[tauri::command]
pub fn get_settings(state: State<AppState>) -> Settings {
    state.settings.lock().clone()
}

/// Gives back the settings as they were saved.
#[tauri::command]
pub async fn save_settings(app: AppHandle, settings: Settings) -> Answer<Settings> {
    away(move || {
        let state = app.state::<AppState>();
        let new = settings.checked();
        let old = state.settings.lock().clone();
        let shortcuts =
            |s: &Settings| [&s.toggle_key, &s.hold_key, &s.again_key].map(String::clone);
        let new_shortcuts = shortcuts(&new) != shortcuts(&old);
        let new_login = new.open_at_login != old.open_at_login;
        let login = |open| login::set(&app.config().identifier, open);
        let saved = (|| {
            if new_shortcuts {
                hotkey::apply(&app, &new)?;
            }
            if new_login {
                or_say(
                    login(new.open_at_login),
                    "Could not change what opens at login. Check that GHZ Voice is in your Applications folder.",
                )?;
            }
            or_say(
                new.save(&state.store),
                "Could not save the settings. Check that the disk is not full.",
            )
        })();
        if let Err(problem) = saved {
            // The settings are still the old ones: so must be the rest.
            if new_shortcuts {
                let _ = hotkey::apply(&app, &old);
            }
            if new_login {
                let _ = login(old.open_at_login);
            }
            return Err(problem);
        }
        if new_shortcuts {
            *state.shortcut_problem.lock() = None;
        }
        *state.settings.lock() = new.clone();
        if new.model != old.model || new.engine != old.engine {
            state.whisper.unload();
        }
        events::settings(&app, &new);
        Ok(new)
    })
    .await?
}

/// The settings wait for a button of the mouse, or stop waiting. The `mouse-button` events tell it.
#[tauri::command]
pub fn pick_mouse_button(_app: AppHandle, _on: bool) {
    #[cfg(target_os = "macos")]
    hotkey::pick(&_app, _on);
}

// --- What the app needs before a first dictation

#[derive(Serialize)]
pub struct Setup {
    microphone: Microphone,
    /// To press Command V in the other apps.
    control: Control,
    /// How this macOS names the page of that permission.
    control_page: &'static str,
    /// The fn key is seen, or the settings do not use it.
    fn_key: bool,
    /// The buttons of the mouse are seen, or the settings do not use them.
    mouse: bool,
    /// There is a model, or a key, for the chosen engine.
    speech: bool,
    shortcut_problem: Option<String>,
    settings_problem: Option<&'static str>,
    /// What macOS does with fn, when the settings use this key.
    fn_use: Option<FnUse>,
    /// The app runs from its disk image, or from the copy that macOS makes of a download.
    misplaced: bool,
    version: &'static str,
}

#[tauri::command]
pub async fn get_setup(app: AppHandle) -> Answer<Setup> {
    away(move || {
        let state = app.state::<AppState>();
        let settings = state.settings.lock().clone();
        hotkey::watch(&app, &settings); // a permission can be new
        let shortcut_problem = state.shortcut_problem.lock().clone();
        let settings_problem = *state.settings_problem.lock();
        Setup {
            microphone: permissions::microphone(),
            control: permissions::control(),
            control_page: permissions::control_page(),
            fn_key: settings.hold_key != hotkey::FN || state.fn_key.lock().is_some(),
            mouse: !hotkey::uses_mouse(&settings) || state.mouse.lock().is_some(),
            fn_use: permissions::fn_use().filter(|_| settings.hold_key == hotkey::FN),
            speech: match settings.engine {
                Engine::Local => state.store.models().join(&settings.model).exists(),
                Engine::Cloud => service::is_ready(&settings.cloud.url, state.keys.as_ref()),
            },
            shortcut_problem,
            settings_problem,
            misplaced: login::is_misplaced(),
            version: env!("CARGO_PKG_VERSION"),
        }
    })
    .await
}

/// The person has read what happened to the settings.
#[tauri::command]
pub fn close_settings_problem(state: State<AppState>) {
    *state.settings_problem.lock() = None;
}

/// Quits and opens again: macOS can wait for that to give the fn key.
#[tauri::command]
pub fn restart(app: AppHandle) {
    app.request_restart();
}

/// Asks macOS. After a refusal it does not ask any more: then this opens its settings.
/// Since macOS 27.3 it never asks for `Accessibility`, and the question puts the app in the list
/// that its settings suggest.
#[tauri::command]
pub async fn ask_permission(page: Page) -> Answer<()> {
    away(move || match page {
        Page::Microphone if permissions::microphone() == Microphone::NotAsked => {
            let _ = permissions::need_microphone();
        }
        Page::Accessibility => {
            if !permissions::accessibility(true) {
                permissions::open_settings(page);
            }
        }
        Page::InputMonitoring => {
            if !permissions::ask_input_monitoring() {
                permissions::open_settings(page);
            }
        }
        Page::Microphone | Page::Keyboard => permissions::open_settings(page),
    })
    .await
}

// --- Speech

#[tauri::command]
pub async fn microphones() -> Answer<Vec<String>> {
    away(devices::names).await
}

#[tauri::command]
pub async fn list_models(state: State<'_, AppState>) -> Answer<Vec<Listed>> {
    let folder = state.store.models();
    away(move || models::list(&folder)).await
}

/// Answers at once. The rest comes with the `download` events.
#[tauri::command]
pub fn download_model(app: AppHandle, state: State<AppState>, file: String) -> Answer<()> {
    let model = models::ALL.iter().find(|model| model.file == file);
    let model = model.ok_or("This model is not in the list.")?;
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut download = state.download.lock();
        if download.is_some() {
            return Err("Another model is being downloaded.".into());
        }
        *download = Some(cancel.clone());
    }
    let folder = state.store.models();
    std::thread::spawn(move || {
        let mut told = 0;
        let result = models::download(&models::client(), model, &folder, &cancel, |arrived| {
            if arrived - told > 2_000_000 {
                told = arrived;
                events::download(&app, model.file, arrived);
            }
        });
        *app.state::<AppState>().download.lock() = None;
        if result.is_ok() {
            // All of it is here: the window then says that macOS prepares the model.
            events::download(&app, model.file, model.bytes);
            get_ready(&app.state::<AppState>(), &folder.join(model.file));
        }
        let problem = result.err().map(shown);
        events::download_end(&app, model.file, problem.as_deref());
    });
    Ok(())
}

/// The first time Whisper runs, macOS prepares its Metal code for about ten seconds. Better now
/// than at the first dictation.
fn get_ready(state: &AppState, model: &Path) {
    if let Ok(model) = state.whisper.load(model) {
        let silence = [0.0; convert::RATE as usize];
        let _ = local::transcribe(&model, &silence, Some("en"), "");
        state.whisper.unload_when_unused();
    }
}

#[tauri::command]
pub fn cancel_download(state: State<AppState>) {
    if let Some(cancel) = state.download.lock().as_ref() {
        cancel.store(true, Ordering::Release);
    }
}

#[tauri::command]
pub async fn delete_model(app: AppHandle, file: String) -> Answer<()> {
    if !models::is_model_name(&file) {
        return Err("This is not a model.".into());
    }
    away(move || {
        let state = app.state::<AppState>();
        if state.settings.lock().model == file {
            state.whisper.unload();
        }
        let deleted = std::fs::remove_file(state.store.models().join(file));
        or_say(deleted.map_err(Into::into), "Could not delete the model.")
    })
    .await?
}

// --- The key of a service, which never comes back to a window

#[tauri::command]
pub async fn has_key(app: AppHandle, url: String) -> Answer<bool> {
    let has_key = move || {
        let keys = &app.state::<AppState>().keys;
        check_url(&url).is_ok_and(|url| keys.has(&url))
    };
    away(has_key).await
}

/// An empty key removes the one that is there.
#[tauri::command]
pub async fn set_key(app: AppHandle, url: String, key: String) -> Answer<()> {
    away(move || {
        let keys = &app.state::<AppState>().keys;
        let url = check_url(&url).map_err(shown)?;
        let key = key.trim();
        let saved = if key.is_empty() {
            keys.remove(&url)
        } else if key.bytes().all(|b| b.is_ascii_graphic()) {
            keys.set(&url, key)
        } else {
            return Err("A key has no space and no accent. Copy it again.".to_owned());
        };
        or_say(saved, "macOS did not let GHZ Voice write in the keychain.")
    })
    .await?
}

// --- Clean-up

#[tauri::command]
pub async fn ollama_models(app: AppHandle) -> Answer<Vec<String>> {
    away(move || ollama::models(&app.state::<AppState>().ollama, ollama::URL).map_err(shown))
        .await?
}

// --- Dictations

#[tauri::command]
pub fn toggle_dictation(app: AppHandle) {
    dictation::toggle(&app, By::Click);
}

#[tauri::command]
pub async fn history(app: AppHandle) -> Answer<Vec<Entry>> {
    away(move || app.state::<AppState>().history.all()).await
}

#[tauri::command]
pub async fn forget(app: AppHandle, timestamp: u64, cleaned: String) -> Answer<()> {
    away(move || {
        let forgotten = app.state::<AppState>().history.remove(timestamp, &cleaned);
        or_say(forgotten, "Could not delete this dictation.")
    })
    .await?
}

#[tauri::command]
pub async fn forget_all(app: AppHandle) -> Answer<()> {
    away(move || {
        let forgotten = app.state::<AppState>().history.clear();
        or_say(forgotten, "Could not delete the history.")
    })
    .await?
}

#[tauri::command]
pub async fn copy(text: String) -> Answer<()> {
    away(move || or_say(paste::copy(&text), "Could not copy the text.")).await?
}

// --- Windows

#[tauri::command]
pub fn open_main(app: AppHandle) {
    windows::open_main(&app);
}

#[tauri::command]
pub fn show_pill(app: AppHandle) {
    windows::show_pill(&app);
}

#[tauri::command]
pub fn hide_pill(app: AppHandle) {
    if let Some(pill) = app.get_webview_window(windows::PILL) {
        let _ = pill.hide();
    }
}

#[tauri::command]
pub fn drag_pill(app: AppHandle) {
    if let Some(pill) = app.get_webview_window(windows::PILL) {
        let _ = pill.start_dragging();
    }
}

#[tauri::command]
pub fn open_data_folder(state: State<AppState>) {
    // At the first start it is not there yet. This is where a person can put a model.
    let _ = std::fs::create_dir_all(state.store.models());
    let open = if cfg!(target_os = "linux") {
        "xdg-open"
    } else {
        "/usr/bin/open"
    };
    let _ = Command::new(open).arg(state.store.dir()).spawn();
}
