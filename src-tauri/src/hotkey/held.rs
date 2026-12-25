//! Whether the fn key is down, even when macOS forgets to say that it went up. No macOS call here,
//! so it is tested without a keyboard.

use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Default)]
pub struct Held {
    is_down: AtomicBool,
    /// macOS, asked directly, also said that this press is down.
    confirmed: AtomicBool,
}

impl Held {
    pub fn is_down(&self) -> bool {
        self.is_down.load(Ordering::Acquire)
    }

    /// An event says where the key is. True when that is new.
    pub fn event(&self, is_down: bool) -> bool {
        let is_new = self.is_down.swap(is_down, Ordering::AcqRel) != is_down;
        if is_new {
            self.confirmed.store(false, Ordering::Release);
        }
        is_new
    }

    /// `is_down`: what macOS answers when it is asked. True when the key went up without an event.
    ///
    /// An "up" only counts after a "down" of the same press: on a keyboard whose fn key does not
    /// show in that answer, a dictation must not be cut.
    pub fn missed_release(&self, is_down: bool) -> bool {
        if !self.is_down() {
            return false;
        }
        if is_down {
            self.confirmed.store(true, Ordering::Release);
            return false;
        }
        self.confirmed.load(Ordering::Acquire) && self.event(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_change_is_new() {
        let key = Held::default();
        assert!(!key.event(false));
        assert!(key.event(true));
        assert!(!key.event(true)); // Shift moved while fn is down
        assert!(key.event(false));
    }

    #[test]
    fn a_release_that_macos_did_not_tell_is_found_once() {
        let key = Held::default();
        key.event(true);
        assert!(!key.missed_release(true));
        assert!(key.missed_release(false));
        assert!(!key.missed_release(false));
        assert!(key.event(true), "the next press works");
    }

    #[test]
    fn a_keyboard_that_never_shows_fn_does_not_cut_the_dictation() {
        let key = Held::default();
        key.event(true);
        assert!(!key.missed_release(false));
        assert!(!key.missed_release(false));
        assert!(key.event(false));
        // What was confirmed for a press says nothing about the next one.
        key.event(true);
        key.missed_release(true);
        key.event(false);
        key.event(true);
        assert!(!key.missed_release(false));
    }
}
