//! Keeps the fn key and the mouse alive while the app runs. macOS can stop showing them without a
//! word: after a sleep, or when the permission is taken away and given back. Then this looks at them
//! anew, and nobody has to open the window or to start the app again.

use std::ffi::{c_char, c_int};
use std::sync::Once;
use std::thread;
use std::time::Duration;

use parking_lot::Mutex;
use tauri::{AppHandle, Manager};

use super::watcher::Watcher;
use crate::clock::Clock;
use crate::state::AppState;

extern "C" {
    fn notify_register_check(name: *const c_char, token: *mut c_int) -> u32;
    fn notify_check(token: c_int, changed: *mut c_int) -> u32;
}

const TICK: Duration = Duration::from_secs(2);
/// Without the permission, macOS is asked again after this many ticks: each time costs a few
/// messages to another program, and it says itself when a permission changed.
const PATIENCE: u32 = 15;

/// To call at the start. Once is enough.
pub fn start(app: &AppHandle) {
    static ONCE: Once = Once::new();
    let app = app.clone();
    ONCE.call_once(|| {
        thread::spawn(move || watch(&app));
    });
}

fn watch(app: &AppHandle) {
    let permissions = Changes::new();
    let mut clock = Clock::now();
    let (mut fn_rounds, mut mouse_rounds) = (Rounds::default(), Rounds::default());
    let now = |watcher: &Mutex<Option<Watcher>>| match watcher.lock().as_ref() {
        Some(watcher) => (watcher.is_watching(), watcher.is_held()),
        None => (false, false),
    };
    loop {
        thread::sleep(TICK);
        let is_new = clock.slept() | permissions.any();
        let state = app.state::<AppState>();
        let (wants_fn, wants_mouse) = {
            let settings = state.settings.lock();
            (settings.hold_key == super::FN, super::uses_mouse(&settings))
        };
        let (is_watching, is_held) = now(&state.fn_key);
        match fn_rounds.next(wants_fn, is_watching, is_held, is_new) {
            Next::Leave => {}
            Next::Look => super::look_at_fn(app, false),
            Next::Renew => super::look_at_fn(app, true),
        }
        let (is_watching, is_held) = now(&state.mouse);
        match mouse_rounds.next(wants_mouse, is_watching, is_held, is_new) {
            Next::Leave => {}
            Next::Look => super::look_at_mouse(app, false),
            Next::Renew => super::look_at_mouse(app, true),
        }
    }
}

#[derive(Debug, PartialEq)]
enum Next {
    Leave,
    /// Put in place what is missing, or take away what is not wanted.
    Look,
    /// Start again even if everything looks good: macOS can say that a watcher is on, and tell it
    /// nothing any more.
    Renew,
}

#[derive(Default)]
struct Rounds {
    to_renew: bool,
    /// Rounds before the next try.
    waits: u32,
}

impl Rounds {
    /// `is_new`: the Mac slept, or a permission changed, for any app.
    fn next(&mut self, is_wanted: bool, is_watching: bool, is_held: bool, is_new: bool) -> Next {
        self.to_renew |= is_new;
        if is_wanted && is_watching {
            self.waits = 0;
            // Not in the middle of a dictation: its key would be let go.
            if is_held || !std::mem::take(&mut self.to_renew) {
                return Next::Leave;
            }
            return Next::Renew;
        }
        if !is_wanted {
            self.to_renew = false;
            return if is_watching { Next::Look } else { Next::Leave };
        }
        if std::mem::take(&mut self.to_renew) {
            self.waits = 0;
        }
        if self.waits > 0 {
            self.waits -= 1;
            return Next::Leave;
        }
        self.waits = PATIENCE;
        Next::Look
    }
}

/// Says when a permission of any app changed. Costs nothing: no other program is asked.
struct Changes(Option<c_int>);

impl Changes {
    fn new() -> Self {
        let mut token = 0;
        let name = c"com.apple.tcc.access.changed";
        let is_registered = unsafe { notify_register_check(name.as_ptr(), &mut token) } == 0;
        let changes = Self(is_registered.then_some(token));
        changes.any(); // the first answer is always yes
        changes
    }

    fn any(&self) -> bool {
        let mut changed = 0;
        self.0
            .is_some_and(|token| unsafe { notify_check(token, &mut changed) } == 0 && changed != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_watcher_that_works_is_left_alone() {
        let mut rounds = Rounds::default();
        for _ in 0..100 {
            assert_eq!(rounds.next(true, true, false, false), Next::Leave);
        }
        assert_eq!(rounds.next(false, false, false, true), Next::Leave);
    }

    #[test]
    fn after_a_sleep_the_key_is_watched_anew_but_not_during_a_dictation() {
        let mut rounds = Rounds::default();
        assert_eq!(rounds.next(true, true, true, true), Next::Leave);
        assert_eq!(rounds.next(true, true, true, false), Next::Leave);
        assert_eq!(rounds.next(true, true, false, false), Next::Renew);
        assert_eq!(rounds.next(true, true, false, false), Next::Leave);
    }

    #[test]
    fn a_permission_that_comes_back_is_seen_without_the_window() {
        let mut rounds = Rounds::default();
        // Taken away: the watcher is gone, and macOS is not asked at each round.
        let asked = (0..60).filter(|_| rounds.next(true, false, false, false) == Next::Look);
        assert_eq!(asked.count(), 4);
        // Given back: macOS says that something changed.
        assert_eq!(rounds.next(true, false, false, true), Next::Look);
    }

    #[test]
    fn a_watcher_that_nobody_wants_any_more_goes_away() {
        assert_eq!(
            Rounds::default().next(false, true, false, false),
            Next::Look
        );
    }

    #[test]
    fn a_change_of_permission_is_told_once() {
        let changes = Changes::new();
        assert!(changes.0.is_some());
        assert!(!changes.any());
    }
}
