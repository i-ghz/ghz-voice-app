//! What a press on the fn key means: hold to talk, or press twice quickly to talk without
//! holding. Only the times count here, so it is tested without a keyboard.

use std::time::{Duration, Instant};

use parking_lot::Mutex;

/// A press shorter than this is a tap.
const TAP: Duration = Duration::from_millis(280);
/// The second tap must start this soon after the end of the first.
pub const SECOND_TAP: Duration = Duration::from_millis(350);

#[derive(Debug, PartialEq)]
pub enum Action {
    /// Record for as long as the key is held.
    Start,
    /// Write what was said.
    Stop,
    /// A tap alone. After `SECOND_TAP`, ask `was_alone` with this number.
    WaitForSecondTap(u64),
    /// Go on recording without the key.
    HandsFree,
    /// The same, but the recording of the first tap is gone: Escape, or a text still being written.
    StartHandsFree,
    Nothing,
}

#[derive(Default)]
pub struct Taps(Mutex<State>);

#[derive(Default)]
struct State {
    pressed_at: Option<Instant>,
    tapped_at: Option<Instant>,
    presses: u64,
    hands_free: bool,
}

impl Taps {
    /// `recording`: a recording can end without the key, after a silence, with the other
    /// shortcut or with a click. A press then starts a new one.
    pub fn press(&self, now: Instant, recording: bool) -> Action {
        let mut state = self.0.lock();
        state.presses += 1;
        state.pressed_at = None;
        let tapped_at = state.tapped_at.take();
        if std::mem::take(&mut state.hands_free) && recording {
            return Action::Stop;
        }
        if tapped_at.is_some_and(|tap| now.duration_since(tap) <= SECOND_TAP) {
            state.hands_free = true;
            return if recording {
                Action::HandsFree
            } else {
                Action::StartHandsFree
            };
        }
        state.pressed_at = Some(now);
        Action::Start
    }

    pub fn release(&self, now: Instant) -> Action {
        let mut state = self.0.lock();
        // None: this press started or ended hands-free, and its release means nothing.
        let Some(pressed_at) = state.pressed_at.take() else {
            return Action::Nothing;
        };
        if now.duration_since(pressed_at) > TAP {
            return Action::Stop;
        }
        state.tapped_at = Some(now);
        Action::WaitForSecondTap(state.presses)
    }

    /// True when no press came after this tap.
    pub fn was_alone(&self, press: u64) -> bool {
        let mut state = self.0.lock();
        let alone = state.presses == press;
        if alone {
            state.tapped_at = None;
        }
        alone
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Keyboard {
        taps: Taps,
        start: Instant,
    }

    impl Keyboard {
        fn new() -> Self {
            Self {
                taps: Taps::default(),
                start: Instant::now(),
            }
        }
        fn press(&self, ms: u64, recording: bool) -> Action {
            self.taps
                .press(self.start + Duration::from_millis(ms), recording)
        }
        fn release(&self, ms: u64) -> Action {
            self.taps.release(self.start + Duration::from_millis(ms))
        }
    }

    #[test]
    fn hold_to_talk() {
        let fn_key = Keyboard::new();
        assert_eq!(fn_key.press(0, false), Action::Start);
        assert_eq!(fn_key.release(900), Action::Stop);
    }

    #[test]
    fn two_quick_taps_record_until_the_next_press() {
        let fn_key = Keyboard::new();
        assert_eq!(fn_key.press(0, false), Action::Start);
        assert_eq!(fn_key.release(100), Action::WaitForSecondTap(1));
        assert_eq!(fn_key.press(250, true), Action::HandsFree);
        assert!(!fn_key.taps.was_alone(1));
        assert_eq!(fn_key.release(320), Action::Nothing);
        assert_eq!(fn_key.press(9000, true), Action::Stop);
        assert_eq!(fn_key.release(9080), Action::Nothing);
    }

    #[test]
    fn a_second_tap_records_even_when_escape_ended_the_first() {
        let fn_key = Keyboard::new();
        fn_key.press(0, false);
        fn_key.release(100);
        assert_eq!(fn_key.press(250, false), Action::StartHandsFree);
        assert_eq!(fn_key.release(320), Action::Nothing);
        assert_eq!(fn_key.press(9000, true), Action::Stop);
    }

    #[test]
    fn a_tap_alone_and_a_second_one_too_late() {
        let fn_key = Keyboard::new();
        fn_key.press(0, false);
        assert_eq!(fn_key.release(100), Action::WaitForSecondTap(1));
        assert!(fn_key.taps.was_alone(1));
        assert_eq!(fn_key.press(600, false), Action::Start);
    }

    #[test]
    fn after_a_hands_free_recording_that_ended_alone_a_press_starts_a_new_one() {
        let fn_key = Keyboard::new();
        fn_key.press(0, false);
        fn_key.release(100);
        assert_eq!(fn_key.press(250, true), Action::HandsFree);
        fn_key.release(320);
        // Thirty seconds of silence stopped it.
        assert_eq!(fn_key.press(60_000, false), Action::Start);
        assert_eq!(fn_key.release(61_000), Action::Stop);
    }
}
