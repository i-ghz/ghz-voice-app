//! The shortcuts: one to start and stop, one to hold while talking, one to write the last text again.
//!
//! macOS gives an app any shortcut except the fn key alone. That one is seen by `fn_key.rs`,
//! which needs a permission. The buttons of the mouse are seen by `mouse.rs`.

#[cfg_attr(target_os = "linux", path = "linux.rs")]
mod fn_key;
#[cfg(target_os = "macos")]
mod guard;
mod hands_free;
mod held;
#[cfg(target_os = "macos")]
mod mouse;
#[cfg(target_os = "macos")]
mod places;
#[cfg(target_os = "macos")]
mod session;
#[cfg(target_os = "macos")]
mod watcher;

#[cfg(target_os = "macos")]
use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(target_os = "macos")]
use std::time::Duration;

use parking_lot::Mutex;
use tauri::plugin::TauriPlugin;
use tauri::{AppHandle, Manager, Wry};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

use crate::dictation::By;
use crate::settings::Settings;
use crate::state::AppState;
use crate::{dictation, permissions};
#[cfg(target_os = "linux")]
pub use fn_key::{command, watch_desktop, Watcher};
pub use hands_free::{Clicks, Taps};
#[cfg(target_os = "macos")]
pub use mouse::pick;
#[cfg(target_os = "macos")]
pub use session::is_here;
#[cfg(target_os = "macos")]
pub use watcher::Watcher;

/// The hold key that is not a shortcut.
pub const FN: &str = "fn";

/// The button that macOS calls 4 in "mouse5", the fifth one. The left and the right one are no
/// shortcut, and Linux has none of them.
fn mouse_button(keys: &str) -> Option<i64> {
    let button: i64 = keys.strip_prefix("mouse")?.parse().ok()?;
    (cfg!(target_os = "macos") && (3..=32).contains(&button)).then_some(button - 1)
}

/// The settings have a button of the mouse among the shortcuts.
pub fn uses_mouse(settings: &Settings) -> bool {
    [
        &settings.toggle_key,
        &settings.hold_key,
        &settings.again_key,
    ]
    .iter()
    .any(|keys| mouse_button(keys).is_some())
}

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
    let (mut taken, mut buttons) = (Vec::new(), Vec::new());
    let same = || Err("Two shortcuts are the same. Choose another one.".to_owned());
    for keys in all.into_iter().flatten().filter(|keys| !keys.is_empty()) {
        if let Some(button) = mouse_button(keys) {
            if buttons.contains(&button) {
                return same();
            }
            buttons.push(button);
            continue;
        }
        let shortcut = parse(keys)?;
        if taken.contains(&shortcut) {
            return same();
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
    let all = [
        &settings.toggle_key,
        &settings.hold_key,
        &settings.again_key,
    ];
    let (in_place, problem) = put_in_place(&all, is_taken, |shortcut| {
        shortcuts.register(shortcut).is_ok()
    });
    *IN_PLACE.lock() = in_place;
    watch(app, settings);
    #[cfg(target_os = "macos")]
    guard::start(app);
    problem.map_or(Ok(()), Err)
}

/// Asks for each shortcut, also after one that cannot be had: the others must work. Gives the ones
/// that are in place, and the first problem.
fn put_in_place(
    all: &[&String],
    is_taken: impl Fn(&Shortcut) -> bool,
    mut register: impl FnMut(Shortcut) -> bool,
) -> (Vec<Shortcut>, Option<String>) {
    let (mut in_place, mut problem) = (Vec::new(), None);
    let is_shortcut =
        |keys: &&&String| !keys.is_empty() && **keys != FN && mouse_button(keys).is_none();
    for keys in all.iter().filter(is_shortcut) {
        let Ok(shortcut) = parse(keys) else { continue }; // `check` said why
        if register(shortcut) {
            in_place.push(shortcut);
            if !is_taken(&shortcut) {
                continue;
            }
        }
        problem.get_or_insert_with(|| {
            format!("macOS or another app already uses {keys}. Choose another shortcut.")
        });
    }
    (in_place, problem)
}

/// macOS gives a shortcut that it keeps for itself, and then never tells that it was pressed.
fn is_taken(_shortcut: &Shortcut) -> bool {
    #[cfg(target_os = "macos")]
    return places::is_taken_by_macos(_shortcut);
    #[cfg(not(target_os = "macos"))]
    false
}

/// Starts or stops to look at the fn key and at the mouse. Called again after a permission is given.
pub fn watch(app: &AppHandle, settings: &Settings) {
    watch_or_not(app, settings.hold_key == FN, false);
    #[cfg(target_os = "macos")]
    watch_mouse_or_not(app, uses_mouse(settings), false);
}

/// The same, with the settings of now. `anew`: also when a watcher is there.
#[cfg(target_os = "macos")]
fn look_at_fn(app: &AppHandle, anew: bool) {
    let is_wanted = app.state::<AppState>().settings.lock().hold_key == FN;
    watch_or_not(app, is_wanted, anew);
}

/// The same for the mouse.
#[cfg(target_os = "macos")]
fn look_at_mouse(app: &AppHandle, anew: bool) {
    let is_wanted = uses_mouse(&app.state::<AppState>().settings.lock());
    watch_mouse_or_not(app, is_wanted, anew);
}

fn watch_or_not(app: &AppHandle, is_wanted: bool, anew: bool) {
    let is_allowed = permissions::input_monitoring();
    let watcher = &app.state::<AppState>().fn_key;
    keep_watching(watcher, is_wanted, is_allowed, anew, || {
        fn_key::watch(app.clone())
    });
}

#[cfg(target_os = "macos")]
fn watch_mouse_or_not(app: &AppHandle, is_wanted: bool, anew: bool) {
    let is_allowed = is_wanted && mouse::is_allowed();
    let watcher = &app.state::<AppState>().mouse;
    keep_watching(watcher, is_wanted, is_allowed, anew, || {
        mouse::watch(app.clone())
    });
}

fn keep_watching(
    watcher: &Mutex<Option<Watcher>>,
    is_wanted: bool,
    is_allowed: bool,
    anew: bool,
    start: impl FnOnce() -> Option<Watcher>,
) {
    let mut watcher = watcher.lock();
    let is_dead = watcher.as_ref().is_some_and(|w| !w.is_watching());
    // The permission can go away while the app runs: the window must then ask for it again.
    if !is_wanted || !is_allowed || is_dead || anew {
        if let Some(watcher) = watcher.take() {
            watcher.stop();
        }
    }
    // Without the permission, trying would make macOS ask for it: only a click does that.
    if is_wanted && is_allowed && watcher.is_none() {
        *watcher = start();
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

/// Starts to listen, if the person is at this Mac.
fn start(app: &AppHandle, by: By) {
    #[cfg(target_os = "macos")]
    if !session::is_here() {
        return;
    }
    dictation::start(app, by);
}

/// The number of the press that holds the shortcut now. Its release changes it.
#[cfg(target_os = "macos")]
static PRESS: AtomicU64 = AtomicU64::new(0);

/// macOS can forget to say that a shortcut went up: the Mac slept, or its screen was locked. This
/// looks at the key until then, and the microphone does not stay open.
#[cfg(target_os = "macos")]
fn look_for_release(app: &AppHandle, shortcut: &Shortcut) {
    let mine = PRESS.fetch_add(1, Ordering::AcqRel) + 1;
    let Some(place) = places::place_of(shortcut.key) else {
        return;
    };
    let app = app.clone();
    std::thread::spawn(move || {
        let is_over = || PRESS.load(Ordering::Acquire) != mine || !dictation::is_listening(&app);
        if is_released(is_over, || places::is_down(place), CHECK_HELD) {
            dictation::release(&app);
        }
    });
}

#[cfg(target_os = "macos")]
const CHECK_HELD: Duration = Duration::from_millis(200);

/// Waits until the key goes up. False when the press was over before: macOS told it.
#[cfg(target_os = "macos")]
fn is_released(is_over: impl Fn() -> bool, is_down: impl Fn() -> bool, every: Duration) -> bool {
    let held = held::Held::default();
    held.event(true);
    loop {
        if is_over() {
            return false;
        }
        if held.missed_release(is_down()) {
            return true;
        }
        std::thread::sleep(every);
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
                ShortcutState::Pressed if is(&toggle) && dictation::is_listening(app) => {
                    dictation::stop(app);
                }
                ShortcutState::Pressed if is(&toggle) => start(app, By::Key),
                ShortcutState::Pressed if is(&hold) => {
                    start(app, By::Holding);
                    #[cfg(target_os = "macos")]
                    look_for_release(app, shortcut);
                }
                ShortcutState::Released if is(&hold) => {
                    #[cfg(target_os = "macos")]
                    PRESS.fetch_add(1, Ordering::AcqRel);
                    dictation::release(app);
                }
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

    #[cfg(target_os = "macos")]
    #[test]
    fn a_button_of_the_mouse_is_a_shortcut_and_the_two_main_ones_are_not() {
        assert_eq!(with("mouse5", "fn"), Ok(()));
        assert_eq!(with("mouse5", "mouse4"), Ok(()));
        assert!(with("mouse5", "mouse5").is_err(), "twice the same");
        for no in ["mouse1", "mouse2", "mouse0", "mouse99", "mouse", "mousex"] {
            assert!(with(no, "fn").is_err(), "{no}");
        }
        // macOS is not asked for it as for a key.
        let all = ["mouse5".to_owned(), "f5".to_owned()];
        let all: Vec<&String> = all.iter().collect();
        let (in_place, problem) = put_in_place(&all, |_| false, |_| true);
        assert_eq!((in_place.len(), problem), (1, None));
    }

    #[test]
    fn a_shortcut_that_cannot_be_had_leaves_the_others_in_place() {
        let all = ["ctrl+alt+d", "fn", "cmd+space", "f5", ""].map(str::to_owned);
        let all: Vec<&String> = all.iter().collect();
        let taken: Shortcut = "cmd+space".parse().unwrap();
        // Refused.
        let (in_place, problem) = put_in_place(&all, |_| false, |shortcut| shortcut != taken);
        assert_eq!(in_place.len(), 2);
        assert!(problem.unwrap().contains("cmd+space"));
        // Given, but macOS answers it itself.
        let (in_place, problem) = put_in_place(&all, |shortcut| *shortcut == taken, |_| true);
        assert_eq!(in_place.len(), 3, "to give back later");
        assert!(problem.unwrap().contains("cmd+space"));
        assert_eq!(put_in_place(&all, |_| false, |_| true).1, None);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_shortcut_whose_release_is_lost_lets_go() {
        use std::cell::Cell;
        let released = |states: &[bool], over_after: usize| {
            let round = Cell::new(0);
            let is_over = || round.get() >= over_after;
            let is_down = || {
                let now = round.replace(round.get() + 1);
                states.get(now).copied().unwrap_or(false)
            };
            is_released(is_over, is_down, Duration::ZERO)
        };
        assert!(released(&[true, true, false], 99));
        assert!(!released(&[true, true, true], 3), "macOS told the release");
        assert!(!released(&[], 50), "a key that macOS never shows");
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
