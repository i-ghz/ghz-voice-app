//! What a press on the fn key means: hold to talk, or press twice quickly to talk without
//! holding. Only the times count here, so it is tested without a keyboard.

use std::time::{Duration, Instant};

use parking_lot::Mutex;

/// A press shorter than this is a tap.
const TAP: Duration = Duration::from_millis(280);
/// The second tap must start this soon after the end of the first.
pub const SECOND_TAP: Duration = Duration::from_millis(350);

/// Another key this soon after the fn key makes it fn and an arrow, not a dictation. Later, the
/// person is talking, and what was said is not thrown away.
const TOGETHER: Duration = Duration::from_secs(1);
/// The fn key of a recent Mac also sends a key of its own when it goes up. That is not another key.
const ECHO: Duration = Duration::from_millis(30);
/// The time macOS gives for a key that this app pressed is not exactly ours.
const NEAR: Duration = Duration::from_millis(100);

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

    /// fn and another key: page down, delete forward, F5. True once, and this press then means
    /// nothing, neither a dictation nor the first of two taps.
    ///
    /// `key`: when a key that is not a modifier went down for the last time. `ours`: when this app
    /// pressed one, to paste.
    pub fn is_with_another_key(
        &self,
        now: Instant,
        key: Option<Instant>,
        ours: Option<Instant>,
    ) -> bool {
        let mut state = self.0.lock();
        let (Some(pressed_at), Some(key)) = (state.pressed_at, key) else {
            return false;
        };
        let since = key.checked_duration_since(pressed_at);
        let is_together = since.is_some_and(|since| !since.is_zero() && since <= TOGETHER);
        let is_echo = now.saturating_duration_since(key) < ECHO;
        let is_ours = ours.is_some_and(|ours| {
            key.saturating_duration_since(ours) < NEAR && ours.saturating_duration_since(key) < NEAR
        });
        if !is_together || is_echo || is_ours {
            return false;
        }
        state.pressed_at = None;
        state.tapped_at = None;
        true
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

/// A click shorter than this goes on without the button. A longer one is held to talk. Nobody can
/// say a word in this time, and a slow click is still a click.
const CLICK: Duration = Duration::from_millis(500);

/// The button of a mouse that starts and stops: a click starts, the next one stops. When the first
/// one is held, letting go stops.
#[derive(Default)]
pub struct Clicks(Mutex<Option<Instant>>);

impl Clicks {
    pub fn press(&self, now: Instant, recording: bool) -> Action {
        *self.0.lock() = (!recording).then_some(now);
        if recording {
            Action::Stop
        } else {
            Action::Start
        }
    }

    pub fn release(&self, now: Instant) -> Action {
        match self.0.lock().take() {
            None => Action::Nothing, // this press stopped the recording
            Some(pressed_at) if now.duration_since(pressed_at) > CLICK => Action::Stop,
            Some(_) => Action::HandsFree,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_starts_the_next_one_stops_and_a_long_one_does_both() {
        let (clicks, start) = (Clicks::default(), Instant::now());
        let at = |ms| start + Duration::from_millis(ms);
        assert_eq!(clicks.press(at(0), false), Action::Start);
        assert_eq!(clicks.release(at(300)), Action::HandsFree);
        assert_eq!(clicks.press(at(5000), true), Action::Stop);
        assert_eq!(clicks.release(at(7000)), Action::Nothing);

        assert_eq!(clicks.press(at(8000), false), Action::Start);
        assert_eq!(clicks.release(at(10_000)), Action::Stop);
    }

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
        fn is_with_another_key(&self, now: u64, key: Option<u64>, ours: Option<u64>) -> bool {
            let at = |ms: u64| self.start + Duration::from_millis(ms);
            self.taps
                .is_with_another_key(at(now), key.map(at), ours.map(at))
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
    fn fn_and_an_arrow_is_not_a_dictation() {
        let fn_key = Keyboard::new();
        assert_eq!(fn_key.press(1000, false), Action::Start);
        assert!(!fn_key.is_with_another_key(1100, None, None));
        assert!(
            !fn_key.is_with_another_key(1100, Some(900), None),
            "typed before"
        );
        assert!(fn_key.is_with_another_key(1200, Some(1150), None));
        assert!(!fn_key.is_with_another_key(1300, Some(1250), None), "once");
        assert_eq!(fn_key.release(1400), Action::Nothing);
    }

    #[test]
    fn page_down_twice_does_not_start_to_record() {
        let fn_key = Keyboard::new();
        fn_key.press(0, false);
        assert!(fn_key.is_with_another_key(120, Some(50), None));
        assert_eq!(fn_key.release(120), Action::Nothing);
        assert_eq!(fn_key.press(250, false), Action::Start);
    }

    #[test]
    fn what_was_said_is_not_thrown_away_for_a_key() {
        let fn_key = Keyboard::new();
        fn_key.press(0, false);
        let is_other = |now, key, ours| fn_key.is_with_another_key(now, Some(key), ours);
        assert!(!is_other(5000, 4000, None), "in the middle of a sentence");
        assert!(
            !is_other(500, 300, Some(290)),
            "the paste of the dictation before"
        );
        assert!(!is_other(800, 799, None), "the echo of fn itself");
        assert_eq!(fn_key.release(800), Action::Stop);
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
