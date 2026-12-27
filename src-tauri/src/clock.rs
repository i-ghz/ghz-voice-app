//! Whether the Mac slept. macOS wakes the app where it was, and says nothing.

use std::time::{Duration, Instant, SystemTime};

/// The clock of the day against the one that stops while the Mac sleeps.
const NAP: Duration = Duration::from_secs(5);

/// Says when the Mac slept. `Instant` stops during a sleep, the time of the day does not.
pub struct Clock {
    awake: Instant,
    day: SystemTime,
}

impl Clock {
    pub fn now() -> Self {
        Self {
            awake: Instant::now(),
            day: SystemTime::now(),
        }
    }

    /// Since the last time this was asked.
    pub fn slept(&mut self) -> bool {
        let before = std::mem::replace(self, Self::now());
        let awake = self.awake.duration_since(before.awake);
        // Set back by the person or by a time server: not a sleep.
        let day = self.day.duration_since(before.day).unwrap_or_default();
        day > awake + NAP
    }

    #[cfg(test)]
    pub fn before_a_sleep() -> Self {
        let mut clock = Self::now();
        clock.day -= Duration::from_secs(60);
        clock
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
