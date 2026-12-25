//! One recording, from the first word to the sound that is given to a speech model.

use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use super::analysis::VoiceActivity;
use super::analysis::{analyze_voice_activity, has_enough_voice, normalize_for_stt, trim_to_voice};
use super::capture::{Capture, Level};
use super::{convert, devices};
use crate::failure::Failure;

/// The archive accepts ten seconds more.
const LONGEST: Duration = Duration::from_secs(300);
/// A recording that nobody holds stops after this long without a sound.
const LONGEST_SILENCE: Duration = Duration::from_secs(30);
const SILENCE_LEVEL: f32 = 0.005;
/// Enough to compare the microphones, short enough to close the others soon.
const FIRST_CHOICE: Duration = Duration::from_secs(4);
const ENOUGH_VOICE_MS: u64 = 1000;

/// What the rest of the app can change while a recording runs.
#[derive(Default)]
pub struct Control {
    /// Stop, and write what was said.
    pub stop: AtomicBool,
    /// Stop, and forget it.
    pub cancel: AtomicBool,
    /// True while a key is held: its release ends the recording, not a silence.
    pub held: AtomicBool,
}

impl Control {
    pub fn is_over(&self) -> bool {
        self.stop.load(Ordering::Acquire) || self.cancel.load(Ordering::Acquire)
    }
}

pub struct Sound {
    /// One channel, at `convert::RATE`.
    pub samples: Vec<f32>,
    pub voiced_ms: u64,
}

/// The microphones, open.
pub struct Recorder {
    captures: Vec<Capture>,
    level: Level,
}

pub struct Recording {
    captures: Vec<Capture>,
    /// Why the recording ended before the person wanted, if it did.
    pub problem: Option<&'static str>,
}

impl Recorder {
    /// `microphone`: the one the person chose, if any.
    pub fn open(microphone: Option<&str>) -> Result<Self, Failure> {
        let level = Level::default();
        let mut problems = Vec::new();
        let mut captures = Vec::new();
        for candidate in devices::candidates(microphone) {
            match Capture::open(candidate, &level) {
                Ok(capture) => captures.push(capture),
                Err(error) => problems.push(error.to_string()),
            }
        }
        if captures.is_empty() {
            return Err(Failure::new(
                "No microphone could be opened. Choose another one in Settings.",
                format!("no microphone: {}", problems.join("; ")),
            ));
        }
        Ok(Self { captures, level })
    }

    /// Listens until `control` says to stop. `show` receives the loudness, from 0 to 1.
    pub fn listen(mut self, control: &Control, mut show: impl FnMut(f32)) -> Recording {
        let started = Instant::now();
        let mut choose_at = started + FIRST_CHOICE;
        let mut last_sound = started;
        let mut last_shown = started;

        while !control.is_over() && started.elapsed() < LONGEST {
            thread::sleep(Duration::from_millis(25));
            self.captures.iter_mut().for_each(Capture::save);
            if self
                .captures
                .iter()
                .all(|capture| capture.problem.is_some())
            {
                break;
            }

            if self.captures.len() > 1 && Instant::now() >= choose_at {
                choose(&mut self.captures);
                choose_at = Instant::now() + Duration::from_secs(2);
            }
            if last_shown.elapsed() < Duration::from_millis(40) {
                continue;
            }
            last_shown = Instant::now();
            let loud = self.level.get();
            if loud >= SILENCE_LEVEL || control.held.load(Ordering::Acquire) {
                last_sound = Instant::now();
            } else if last_sound.elapsed() >= LONGEST_SILENCE {
                break;
            }
            // A voice is quiet, between 0.01 and 0.04: the square root makes it visible.
            show(((loud - SILENCE_LEVEL).max(0.0) * 18.0).sqrt().min(1.0));
        }
        show(0.0);
        for capture in &mut self.captures {
            capture.close();
            capture.save();
        }
        let is_well = self.captures.iter().any(|c| c.problem.is_none());
        let problem = self.captures.iter().find_map(|c| c.problem);
        let is_too_long = started.elapsed() >= LONGEST && !control.is_over();
        let too_long = is_too_long.then_some("A dictation stops after five minutes.");
        Recording {
            captures: self.captures,
            problem: problem.filter(|_| !is_well).or(too_long),
        }
    }
}

fn score(activity: &VoiceActivity) -> f32 {
    activity.peak + activity.rms * 4.0
}

/// Keeps the microphone that hears the voice best, once one of them heard enough of it.
fn choose(captures: &mut Vec<Capture>) {
    let well = |(_, capture): &(usize, &Capture)| capture.problem.is_none();
    let heard = captures.iter().enumerate().filter(well);
    let heard = heard.filter_map(|(at, capture)| {
        let activity = analyze_voice_activity(&capture.archive.recent(), capture.rate);
        let enough = has_enough_voice(&activity) && activity.voiced_ms >= ENOUGH_VOICE_MS;
        enough.then(|| (at, score(&activity)))
    });
    if let Some((best, _)) = heard.max_by(|a, b| a.1.total_cmp(&b.1)) {
        let best = captures.swap_remove(best);
        *captures = vec![best];
    }
}

impl Recording {
    /// The voice of the best microphone, without the silence around it. One that stopped in the
    /// middle comes after the others.
    pub fn sound(self) -> Result<Sound, Failure> {
        let mut best: Option<(Vec<f32>, VoiceActivity)> = None;
        let mut best_score = (false, 0.0);
        let mut long_enough = false;
        for mut capture in self.captures {
            let samples = capture.archive.load().map_err(|error| {
                Failure::new(
                    "The recording was lost. Please try again.",
                    format!("recording: {error}"),
                )
            })?;
            // About two syllables. Under that, a model only guesses.
            if samples.len() < capture.rate as usize * 3 / 10 {
                continue;
            }
            long_enough = true;
            let samples = convert::resample(samples, capture.rate)
                .map_err(|e| Failure::new("Could not prepare the sound.", e.to_string()))?;
            let activity = analyze_voice_activity(&samples, convert::RATE);
            let this_score = (capture.problem.is_none(), score(&activity));
            if has_enough_voice(&activity) && (best.is_none() || this_score > best_score) {
                best = Some((samples, activity));
                best_score = this_score;
            }
        }
        match (best, self.problem) {
            (Some((samples, activity)), _) => Ok(Sound {
                samples: normalize_for_stt(&trim_to_voice(&samples, &activity), &activity),
                voiced_ms: activity.voiced_ms,
            }),
            (None, Some(problem)) => Err(Failure::new(problem, "nothing was recorded")),
            (None, None) if long_enough => Err(Failure::new(
                "The microphone gave no sound. Check it in Settings.",
                "every microphone was silent",
            )),
            (None, None) => Err(Failure::new(
                "Too short. Hold the key while you talk.",
                "recording too short",
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(captures: Vec<Capture>, control: &Control) -> Recording {
        let level = Level::default();
        Recorder { captures, level }.listen(control, |_| {})
    }

    #[test]
    fn a_recording_without_its_microphone_ends_and_gives_what_was_heard() {
        let capture = Capture::pretend(16_000, &[0.1; 16_000]);
        capture.unplug();
        // Nobody asks to stop.
        let recording = record(vec![capture], &Control::default());
        assert_eq!(recording.problem, Some("The microphone stopped."));
        assert_eq!(recording.sound().unwrap().samples.len(), 16_000);

        let capture = Capture::pretend(16_000, &[]);
        capture.unplug();
        let failure = record(vec![capture], &Control::default()).sound().err();
        assert_eq!(failure.unwrap().shown, "The microphone stopped.");
    }

    #[test]
    fn a_microphone_that_works_goes_before_a_louder_one_that_stopped() {
        let loud = Capture::pretend(16_000, &[0.5; 8_000]);
        loud.unplug();
        let whole = Capture::pretend(16_000, &[0.1; 16_000]);
        let control = Control::default();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                thread::sleep(Duration::from_millis(100));
                control.stop.store(true, Ordering::Release);
            });
            let recording = record(vec![loud, whole], &control);
            assert_eq!(recording.problem, None);
            assert_eq!(recording.sound().unwrap().samples.len(), 16_000);
        });
    }
}
