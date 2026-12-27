//! Linux has no fn key that an app can see: the keyboard keeps it for itself. This has the shape of
//! `fn_key.rs` and `watcher.rs`, and the shortcuts of Wayland, which come from the desktop.

use std::thread;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use tauri::{AppHandle, Manager};

use crate::dictation::{self, By};
use crate::log::note;
use crate::portal_linux::watch_shortcuts;
use crate::settings::Settings;
use crate::state::AppState;
use crate::tools_linux::is_wayland;

pub struct Watcher;

pub fn watch(_app: AppHandle) -> Option<Watcher> {
    None
}

impl Watcher {
    pub fn is_watching(&self) -> bool {
        false
    }

    pub fn stop(self) {}
}

/// On Wayland, asks the desktop for the shortcuts. To call once, at the start: after that, the
/// person changes the keys in the settings of the desktop.
pub fn watch_desktop(app: &AppHandle, settings: &Settings) {
    if !is_wayland() {
        return;
    }
    let (app, settings) = (app.clone(), settings.clone());
    thread::spawn(move || {
        let changed = |id: &str, is_down: bool| match (id, is_down) {
            ("toggle", true) => dictation::toggle(&app, By::Key),
            ("hold", true) => dictation::start(&app, By::Holding),
            ("hold", false) => dictation::release(&app),
            ("again", false) => dictation::again(&app),
            _ => {}
        };
        let keys = [
            ("toggle", "Start or stop a dictation", &settings.toggle_key),
            ("hold", "Hold to talk", &settings.hold_key),
            (
                "again",
                "Write the last dictation again",
                &settings.again_key,
            ),
        ];
        if let Err(error) = watch_shortcuts(&keys, changed) {
            note(format!("shortcuts: {error}"));
            *app.state::<AppState>().shortcut_problem.lock() = Some(
                "This desktop gave no shortcut to GHZ Voice. In its keyboard settings, link a key \
                 to this command: ghz-voice --toggle"
                    .to_owned(),
            );
        }
    });
}

/// A key that is only touched starts two programs at once, and `--stop` can come first. The
/// `--start` that follows must not open the microphone: nothing would close it.
static EARLY_STOP: Mutex<Option<Instant>> = Mutex::new(None);
const SAME_TOUCH: Duration = Duration::from_millis(500);

/// `ghz-voice --toggle`, `--cancel` or `--again`, and `--start` and `--stop` for a key that is
/// held. The app that already runs receives them. False: there is nothing to do but show the
/// window.
pub fn command(app: &AppHandle, arguments: &[String]) -> bool {
    match arguments.get(1).map(String::as_str) {
        Some("--toggle") => dictation::toggle(app, By::Key),
        Some("--start") => {
            let stopped = EARLY_STOP.lock().take();
            if !stopped.is_some_and(|at| at.elapsed() < SAME_TOUCH) {
                dictation::start(app, By::Holding);
            }
        }
        Some("--stop") => {
            if !dictation::is_listening(app) {
                *EARLY_STOP.lock() = Some(Instant::now());
            }
            dictation::stop(app);
        }
        Some("--cancel") => dictation::cancel(app),
        Some("--again") => dictation::again(app),
        _ => return false,
    }
    true
}
