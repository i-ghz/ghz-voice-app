//! The shortcuts: one to start and stop, one to hold while talking, one to write the last text again.
//!
//! macOS gives an app any shortcut except the fn key alone. That one is seen by `fn_key.rs`,
//! which needs a permission.

#[cfg_attr(target_os = "linux", path = "linux.rs")]
mod fn_key;
mod hands_free;
mod held;

use parking_lot::Mutex;
use tauri::plugin::TauriPlugin;
use tauri::{AppHandle, Manager, Wry};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

use crate::dictation::By;
use crate::settings::Settings;
use crate::state::AppState;
use crate::{dictation, permissions};
pub use fn_key::FnKey;
#[cfg(target_os = "linux")]
pub use fn_key::{command, watch_desktop};
pub use hands_free::Taps;

/// The hold key that is not a shortcut.
pub const FN: &str = "fn";

/// Reads "ctrl+alt+d". A letter alone is refused: nobody could type it any more.
fn parse(keys: &str) -> Result<Shortcut, String> {
    let shortcut: Shortcut = keys
        .parse()
        .map_err(|_| format!("\"{keys}\" is not a shortcut."))?;
    let safe = shortcut
        .mods
        .intersects(Modifiers::CONTROL | Modifiers::ALT | Modifiers::SUPER);
    let is_function_key = {
        let key = shortcut.key.to_string();
        key.len() > 1 && key.starts_with('F') && key[1..].bytes().all(|b| b.is_ascii_digit())
    };
    if safe || is_function_key {
        Ok(shortcut)
    } else {
        Err("A shortcut needs Control, Option or Command.".to_owned())
    }
}

/// Says why these shortcuts cannot work together. Empty means none.
pub fn check(settings: &Settings) -> Result<(), String> {
    let hold = Some(&settings.hold_key).filter(|keys| *keys != FN);
    let all = [Some(&settings.toggle_key), hold, Some(&settings.again_key)];
    let mut taken = Vec::new();
    for keys in all.into_iter().flatten().filter(|keys| !keys.is_empty()) {
        let shortcut = parse(keys)?;
        if taken.contains(&shortcut) {
            return Err("Two shortcuts are the same. Choose another one.".to_owned());
        }
        taken.push(shortcut);
    }
    Ok(())
}

/// The shortcuts that macOS gave us, without Escape.
static IN_PLACE: Mutex<Vec<Shortcut>> = Mutex::new(Vec::new());

/// Replaces the shortcuts that are in place by the ones of the settings.
pub fn apply(app: &AppHandle, settings: &Settings) -> Result<(), String> {
    check(settings)?;
    #[cfg(target_os = "linux")]
    if crate::tools_linux::is_wayland() {
        return Ok(()); // the desktop gives them: see `watch_desktop`
    }
    let shortcuts = app.global_shortcut();
    // One by one: `unregister_all` would give Escape back in the middle of a dictation, and it can
    // freeze the app when a shortcut is pressed at the same moment.
    let old = std::mem::take(&mut *IN_PLACE.lock());
    for shortcut in old {
        let _ = shortcuts.unregister(shortcut);
    }
    for keys in [
        &settings.toggle_key,
        &settings.hold_key,
        &settings.again_key,
    ] {
        if keys.is_empty() || keys == FN {
            continue;
        }
        let shortcut = parse(keys)?;
        shortcuts.register(shortcut).map_err(|_| {
            format!("macOS or another app already uses {keys}. Choose another shortcut.")
        })?;
        IN_PLACE.lock().push(shortcut);
    }
    watch_fn(app, settings);
    Ok(())
}

/// Starts or stops to look at the fn key. Called again after the permission is given.
pub fn watch_fn(app: &AppHandle, settings: &Settings) {
    let state = app.state::<AppState>();
    let mut watcher = state.fn_key.lock();
    let is_allowed = permissions::input_monitoring();
    let is_dead = watcher.as_ref().is_some_and(|w| !w.is_watching());
    // The permission can go away while the app runs: the window must then ask for it again.
    if settings.hold_key != FN || !is_allowed || is_dead {
        if let Some(watcher) = watcher.take() {
            watcher.stop();
        }
    }
    // Without the permission, trying would make macOS ask for it: only a click does that.
    if settings.hold_key == FN && is_allowed && watcher.is_none() {
        *watcher = FnKey::watch(app.clone());
    }
}

/// The Escape shortcuts that are on now. Empty outside a dictation.
static ESCAPES: Mutex<Vec<Shortcut>> = Mutex::new(Vec::new());

/// Escape alone, then with the keys that are down while the person holds `hold_key`: for macOS,
/// Option Escape is another shortcut than Escape.
fn escapes(hold_key: &str) -> Vec<Shortcut> {
    let mut escapes = vec![Shortcut::new(None, Code::Escape)];
    if let Ok(hold) = parse(hold_key) {
        if !hold.mods.is_empty() {
            escapes.push(Shortcut::new(Some(hold.mods), Code::Escape));
        }
    }
    escapes
}

/// Escape forgets the dictation. The other apps do not get the key while this is on, so it is
/// only on during a dictation. Not on the main thread: this waits for it, so no lock is held here.
pub fn take_escape(app: &AppHandle, take: bool) {
    #[cfg(target_os = "linux")]
    if crate::tools_linux::is_wayland() {
        return; // no app can take a key there: see `command` in linux.rs
    }
    let shortcuts = app.global_shortcut();
    if !take {
        // Empty when a dictation failed early.
        let taken = std::mem::take(&mut *ESCAPES.lock());
        for escape in taken {
            let _ = shortcuts.unregister(escape);
        }
        return;
    }
    let hold_key = app.state::<AppState>().settings.lock().hold_key.clone();
    for escape in escapes(&hold_key) {
        let is_ours = IN_PLACE.lock().contains(&escape); // the person chose it to start
                                                         // The dictation before this one can still hold it, while its text is written.
        if is_ours || ESCAPES.lock().contains(&escape) {
            continue;
        }
        if shortcuts.register(escape).is_ok() {
            ESCAPES.lock().push(escape);
        } else {
            crate::log::note("macOS refused Escape: it may not cancel this dictation");
        }
    }
}

/// The plugin that receives the shortcuts, other than fn.
pub fn plugin() -> TauriPlugin<Wry> {
    tauri_plugin_global_shortcut::Builder::new()
        .with_handler(|app, shortcut, event| {
            let is_escape = ESCAPES.lock().contains(shortcut);
            if is_escape {
                if event.state() == ShortcutState::Pressed {
                    dictation::cancel(app);
                }
                return;
            }
            let state = app.state::<AppState>();
            let [toggle, hold, again] = {
                let settings = state.settings.lock();
                [
                    &settings.toggle_key,
                    &settings.hold_key,
                    &settings.again_key,
                ]
                .map(String::clone)
            };
            let is = |keys: &str| parse(keys).is_ok_and(|mine| mine == *shortcut);
            match event.state() {
                ShortcutState::Pressed if is(&toggle) => dictation::toggle(app, By::Key),
                ShortcutState::Pressed if is(&hold) => dictation::start(app, By::Holding),
                ShortcutState::Released if is(&hold) => dictation::release(app),
                // Not before: while the keys are down, X11 keeps every key for this app.
                ShortcutState::Released if is(&again) => dictation::again(app),
                _ => {}
            }
        })
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(toggle: &str, hold: &str) -> Result<(), String> {
        check(&Settings {
            toggle_key: toggle.into(),
            hold_key: hold.into(),
            ..Settings::default()
        })
    }

    #[test]
    fn the_default_shortcuts_are_good() {
        assert_eq!(check(&Settings::default()), Ok(()));
    }

    #[test]
    fn a_shortcut_that_would_take_a_letter_away_is_refused() {
        assert!(with("d", "fn").is_err());
        assert!(with("shift+d", "fn").is_err());
        assert!(with("ctrl+alt", "fn").is_err());
        assert!(with("hello", "fn").is_err());
        assert!(with("escape", "fn").is_err()); // it cancels
        assert_eq!(with("f5", "alt+space"), Ok(()));
        assert_eq!(with("cmd+shift+period", ""), Ok(()));
        assert_eq!(with("", "fn"), Ok(()));
    }

    #[test]
    fn escape_also_cancels_while_the_keys_of_a_shortcut_are_down() {
        assert_eq!(escapes(FN).len(), 1);
        assert_eq!(escapes("").len(), 1);
        assert_eq!(escapes("f5").len(), 1);
        let with_option = Shortcut::new(Some(Modifiers::ALT), Code::Escape);
        assert!(escapes("alt+space").contains(&with_option));
    }

    #[test]
    fn the_same_shortcut_twice_is_refused() {
        assert!(with("ctrl+alt+d", "alt+ctrl+D").is_err());
        let again = Settings::default().again_key;
        assert!(with(&again, "fn").is_err());
        assert!(with("f5", &again).is_err());
    }
}
