//! Keeps the fn key alive while the app runs. macOS can stop showing it without a word: after a
//! sleep, or when the permission is taken away and given back. Then this looks at it anew, and
//! nobody has to open the window or to start the app again.

use std::ffi::{c_char, c_int};
use std::sync::Once;
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use tauri::{AppHandle, Manager};

use super::session;
use crate::dictation;
use crate::state::AppState;

extern "C" {
    fn notify_register_check(name: *const c_char, token: *mut c_int) -> u32;
    fn notify_check(token: c_int, changed: *mut c_int) -> u32;
}

const TICK: Duration = Duration::from_secs(2);
/// Without the permission, macOS is asked again after this many ticks: each time costs a few
/// messages to another program, and it says itself when a permission changed.
const PATIENCE: u32 = 15;
/// The clock of the day against the one that stops while the Mac sleeps.
const NAP: Duration = Duration::from_secs(5);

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
    let mut rounds = Rounds::default();
    loop {
        thread::sleep(TICK);
        let is_new = clock.slept() | permissions.any();
        let state = app.state::<AppState>();
        let is_wanted = state.settings.lock().hold_key == super::FN;
        let (is_watching, is_held) = match state.fn_key.lock().as_ref() {
            Some(watcher) => (watcher.is_watching(), watcher.is_held()),
            None => (false, false),
        };
        match rounds.next(is_wanted, is_watching, is_held, is_new) {
            Next::Leave => {}
            Next::Look => super::look_at_fn(app, false),
            Next::Renew => super::look_at_fn(app, true),
        }
        // Somebody locked the Mac: the microphone does not stay open behind the lock screen.
        if dictation::is_listening(app) && !session::is_here() {
            dictation::stop(app);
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

/// Says when the Mac slept. `Instant` stops during a sleep, the time of the day does not.
struct Clock {
    awake: Instant,
    day: SystemTime,
}

impl Clock {
    fn now() -> Self {
        Self {
            awake: Instant::now(),
            day: SystemTime::now(),
        }
    }

    fn slept(&mut self) -> bool {
        let before = std::mem::replace(self, Self::now());
        let awake = self.awake.duration_since(before.awake);
        // Set back by the person or by a time server: not a sleep.
        let day = self.day.duration_since(before.day).unwrap_or_default();
        day > awake + NAP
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
    fn a_sleep_is_seen_and_a_clock_set_back_is_not_one() {
        let hour = Duration::from_secs(3600);
        let mut clock = Clock::now();
        assert!(!clock.slept());
        clock.day -= hour;
        assert!(clock.slept());
        assert!(!clock.slept(), "only once");
        clock.day += hour;
        assert!(!clock.slept());
    }

    #[test]
    fn a_change_of_permission_is_told_once() {
        let changes = Changes::new();
        assert!(changes.0.is_some());
        assert!(!changes.any());
    }
}
