//! GHZ Voice: hold a key, talk, and the text is written at the cursor.
//!
//! Start with `dictation.rs`: it follows one dictation from the key to the text, and names each
//! module on the way. AGENTS.md has a map.

// What only the fn key uses is not called on Linux.
#![cfg_attr(target_os = "linux", allow(dead_code))]

mod audio;
#[doc(hidden)] // for examples/bench.rs only
pub mod bench;
mod cleanup;
mod clock;
mod commands;
mod dictation;
mod events;
mod failure;
#[cfg_attr(target_os = "linux", path = "front_app_linux.rs")]
mod front_app;
mod history;
mod hotkey;
#[cfg_attr(target_os = "linux", path = "keys_linux.rs")]
mod keys;
mod last;
mod leftovers;
mod log;
mod login;
#[cfg_attr(target_os = "linux", path = "paste_linux.rs")]
mod paste;
#[cfg_attr(target_os = "linux", path = "permissions_linux.rs")]
mod permissions;
#[cfg(target_os = "linux")]
mod portal_linux;
mod service;
mod settings;
mod state;
mod storage;
#[cfg(test)]
mod testing;
mod text;
#[cfg(target_os = "linux")]
mod tools_linux;
mod transcription;
mod tray;
mod windows;

use tauri::{Manager, WindowEvent};

use state::AppState;
use storage::Store;
use transcription::models;

pub fn run() {
    let store = Store::of_this_user();
    log::start(store.log());

    tauri::Builder::default()
        // First of all: opening the app twice would record and paste everything twice.
        .plugin(tauri_plugin_single_instance::init(|app, _arguments, _| {
            #[cfg(target_os = "linux")]
            if hotkey::command(app, &_arguments) {
                return;
            }
            windows::open_main(app);
        }))
        .plugin(hotkey::plugin())
        .manage(AppState::new(store))
        .invoke_handler(tauri::generate_handler![
            commands::get_settings,
            commands::save_settings,
            commands::pick_mouse_button,
            commands::get_setup,
            commands::ask_permission,
            commands::close_settings_problem,
            commands::restart,
            commands::microphones,
            commands::list_models,
            commands::download_model,
            commands::cancel_download,
            commands::delete_model,
            commands::has_key,
            commands::set_key,
            commands::ollama_models,
            commands::toggle_dictation,
            commands::history,
            commands::forget,
            commands::forget_all,
            commands::copy,
            commands::open_main,
            commands::show_pill,
            commands::hide_pill,
            commands::drag_pill,
            commands::open_data_folder,
        ])
        .setup(|app| {
            let state = app.state::<AppState>();
            state.front_apps.watch();
            // The list is then ready for the first dictation. This opens no microphone.
            std::thread::spawn(audio::devices::names);
            models::delete_parts(&state.store.models());
            let settings = state.settings.lock().clone();
            // Here, not earlier: another GHZ Voice that runs has made this one quit.
            leftovers::clear_once(&state.store, &settings, || {
                #[cfg(target_os = "macos")]
                if storage::test_folder().is_none() {
                    std::thread::spawn(keys::forget_0_1);
                }
            });
            if settings.engine == settings::Engine::Local {
                let model = state.store.models().join(&settings.model);
                state.whisper.warm_up(model);
            }
            if let Err(problem) = hotkey::apply(app.handle(), &settings) {
                log::note(&problem);
                *state.shortcut_problem.lock() = Some(problem);
            }
            #[cfg(target_os = "linux")]
            {
                hotkey::watch_desktop(app.handle(), &settings);
                // A click on the bar must leave the keyboard to the app you write in.
                if let Some(pill) = app.get_webview_window(windows::PILL) {
                    let _ = pill.set_focusable(false);
                }
            }
            tray::build(app)?;
            windows::show_pill(app.handle());
            if settings.open_at_login {
                // Again at each start: the app can have moved.
                if let Err(error) = login::set(&app.config().identifier, true) {
                    log::note(format!("login: {error}"));
                }
            }
            if !std::env::args().any(|argument| argument == login::HIDDEN) {
                windows::open_main(app.handle());
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            // The app goes on without its window: quit with the menu, or with Cmd+Q.
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
            // A button that is a shortcut works again in the other apps.
            #[cfg(target_os = "macos")]
            if let WindowEvent::Focused(false) = event {
                hotkey::pick(window.app_handle(), false);
            }
        })
        .build(tauri::generate_context!())
        .expect("the app could not start")
        .run(|_app, _event| {
            // A click on the icon in the Dock.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = _event {
                windows::open_main(_app);
            }
        });
}
