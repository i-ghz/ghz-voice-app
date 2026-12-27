//! One recording, from the first word to the sound that is given to a speech model.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use super::analysis::VoiceActivity;
use super::analysis::{
    analyze_voice_activity, frames, has_enough_voice, normalize_for_stt, trim_to_voice,
};
use super::archive::Archive;
use super::capture::{Capture, Level};
use super::{convert, devices};
use crate::clock::Clock;
use crate::failure::Failure;

/// The archive accepts ten seconds more.
const LONGEST: Duration = Duration::from_secs(300);
/// A recording that nobody holds stops after this long without a sound.
const LONGEST_SILENCE: Duration = Duration::from_secs(30);
const SILENCE_LEVEL: f32 = 0.005;
/// Enough to compare the microphones, short enough to close the others soon.
const FIRST_CHOICE: Duration = Duration::from_secs(4);
const ENOUGH_VOICE_MS: u64 = 1000;

/// The key often comes up before the end of the last syllable, and a microphone is a little late.
/// The recording goes on until the voice stops, at least and at most this long.
const LAST_WORD: (Duration, Duration) = (Duration::from_millis(60), Duration::from_millis(250));

/// A microphone that stopped is replaced: for how long to try, and how many times.
const REPLACE: Duration = Duration::from_secs(2);
const MOST_REPLACED: usize = 5;

/// What the rest of the app can change while a recording runs.
#[derive(Default)]
pub struct Control {
    /// Stop, and write what was said.
    pub stop: AtomicBool,
    /// With `stop`: at once, without the end of the last word. Nobody is there any more.
    pub at_once: AtomicBool,
    /// Stop, and forget it.
    pub cancel: AtomicBool,
    /// True while a key is held: its release ends the recording, not a silence.
    pub held: AtomicBool,
}

impl Control {
    /// The person is not at this Mac any more: closes the microphone now, and writes what was said.
    pub fn leave(&self) {
        self.at_once.store(true, Ordering::Release);
        self.stop.store(true, Ordering::Release);
    }

    pub fn is_over(&self) -> bool {
        self.stop.load(Ordering::Acquire) || self.cancel.load(Ordering::Acquire)
    }
}

pub struct Sound {
    /// One channel, at `convert::RATE`.
    pub samples: Vec<f32>,
    pub voiced_ms: u64,
    /// How many samples of silence were taken away before the voice.
    pub start: usize,
}

impl Sound {
    /// Ready for a speech model: without the silence around the voice, and not too quiet. `None`
    /// when there is no voice.
    pub fn of(samples: &[f32]) -> Option<Self> {
        let activity = analyze_voice_activity(samples, convert::RATE);
        has_enough_voice(&activity).then(|| Self::with(samples, &activity))
    }

    fn with(samples: &[f32], activity: &VoiceActivity) -> Self {
        Self {
            samples: normalize_for_stt(&trim_to_voice(samples, activity), activity),
            voiced_ms: activity.voiced_ms,
            start: activity.trim_start,
        }
    }
}

/// The microphones that are being opened, each one as soon as it is.
type Coming = Receiver<anyhow::Result<Capture>>;
type Open = Box<dyn Fn() -> Coming>;

/// The microphones, open. The first one is enough to listen: the others join it, and nothing that
/// was said before is lost.
pub struct Recorder {
    captures: Vec<Capture>,
    /// `None` when they are all there.
    coming: Option<Coming>,
    level: Level,
    open: Open,
    clock: Clock,
    slept: bool,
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
        let (microphone, shared) = (microphone.map(str::to_owned), level.clone());
        let open: Open = Box::new(move || {
            let (tell, coming) = channel();
            for candidate in devices::candidates(microphone.as_deref()) {
                let (tell, level) = (tell.clone(), shared.clone());
                // One after the other, three microphones took more than a second. When the
                // recording is over, nobody receives this one: it is dropped, and closed.
                thread::spawn(move || drop(tell.send(Capture::open(&candidate, &level))));
            }
            coming
        });
        let coming = open();
        Ok(Self {
            captures: vec![first(&coming)?],
            coming: Some(coming),
            level,
            open,
            clock: Clock::now(),
            slept: false,
        })
    }

    /// Listens until `control` says to stop. `show` receives the loudness, from 0 to 1. `follow`
    /// receives all that the best microphone heard until now, and if it is the only one left.
    pub fn listen(
        mut self,
        control: &Control,
        mut show: impl FnMut(f32),
        mut follow: impl FnMut(&[f32], bool),
    ) -> Recording {
        let started = Instant::now();
        let mut choose_at = started + FIRST_CHOICE;
        let mut follow_at = started;
        let mut last_sound = started;
        let mut last_shown = started;
        let mut replaced = 0;

        while !control.is_over() && started.elapsed() < LONGEST {
            thread::sleep(Duration::from_millis(25));
            if self.slept() {
                break;
            }
            self.captures.iter_mut().for_each(Capture::save);
            self.join();
            if self.captures.iter().all(|c| c.problem.is_some()) {
                replaced += 1;
                if replaced > MOST_REPLACED || !self.replace(control) {
                    break;
                }
                choose_at = Instant::now() + FIRST_CHOICE;
            }

            let now = Instant::now();
            if self.captures.len() > 1 && now >= choose_at {
                choose(&mut self.captures);
                choose_at = now + Duration::from_secs(2);
            }
            if now >= follow_at {
                if let Some(best) = best(&self.captures) {
                    let is_kept = self.captures.len() == 1 && self.coming.is_none();
                    follow(best.archive.samples(), is_kept);
                }
                follow_at = now + Duration::from_millis(250);
            }
            if last_shown.elapsed() < Duration::from_millis(40) {
                continue;
            }
            last_shown = now;
            let loud = self.level.get();
            if loud >= SILENCE_LEVEL || control.held.load(Ordering::Acquire) {
                last_sound = now;
            } else if last_sound.elapsed() >= LONGEST_SILENCE {
                break;
            }
            // A voice is quiet, between 0.01 and 0.04: the square root makes it visible.
            show(((loud - SILENCE_LEVEL).max(0.0) * 18.0).sqrt().min(1.0));
        }
        let is_too_long = started.elapsed() >= LONGEST && !control.is_over();
        if control.stop.load(Ordering::Acquire) && !self.slept() {
            self.last_word(control);
        }
        show(0.0);
        for capture in &mut self.captures {
            capture.close();
            capture.save();
            if let Err(error) = capture.archive.finish() {
                crate::log::note(format!("recording: {error}"));
            }
        }
        let is_well = self.captures.iter().any(|c| c.problem.is_none());
        let problem = self.captures.iter().find_map(|c| c.problem);
        let too_long = is_too_long.then_some("A dictation stops after five minutes.");
        Recording {
            captures: self.captures,
            problem: problem.filter(|_| !is_well).or(too_long),
        }
    }

    /// Takes the microphones that are open since the last time. Each one goes on after the best of
    /// the others, which heard the first words.
    fn join(&mut self) {
        while let Some(coming) = &self.coming {
            match coming.try_recv() {
                Ok(Ok(mut late)) => {
                    late.save();
                    if let Some(best) = best(&self.captures) {
                        late.archive.goes_after(best.archive.samples());
                    }
                    self.captures.push(late);
                }
                Ok(Err(error)) => crate::log::note(format!("microphone: {error}")),
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => self.coming = None,
            }
        }
    }

    /// The person still talks, and no microphone hears it any more: opens what there is now, after
    /// what was heard. False when there is nothing to open.
    fn replace(&mut self, control: &Control) -> bool {
        let lost = Instant::now();
        let before = best(&self.captures).map(|c| c.archive.samples().to_vec());
        let before = before.unwrap_or_default();
        while !control.is_over() && lost.elapsed() < REPLACE && !self.slept() {
            let coming = (self.open)();
            if let Ok(mut capture) = first(&coming) {
                crate::log::note("the recording goes on with another microphone");
                capture.archive.goes_after(&before);
                self.captures = vec![capture];
                self.coming = Some(coming);
                return true;
            }
            thread::sleep(Duration::from_millis(100));
        }
        false
    }

    /// The Mac slept since the start: the person left, and the microphone does not come back alone.
    fn slept(&mut self) -> bool {
        self.slept |= self.clock.slept();
        self.slept
    }

    fn last_word(&mut self, control: &Control) {
        let asked = Instant::now();
        let (least, most) = LAST_WORD;
        let is_cut =
            || control.cancel.load(Ordering::Acquire) || control.at_once.load(Ordering::Acquire);
        while asked.elapsed() < most && !is_cut() {
            thread::sleep(Duration::from_millis(10));
            if self.slept() {
                break;
            }
            self.captures.iter_mut().for_each(Capture::save);
            let mut well = self.captures.iter().filter(|c| c.problem.is_none());
            if asked.elapsed() >= least && well.all(|capture| is_over(&capture.archive)) {
                break;
            }
        }
    }
}

/// Waits for the first microphone that opens.
fn first(coming: &Coming) -> Result<Capture, Failure> {
    let mut problems = Vec::new();
    for opened in coming {
        match opened {
            Ok(capture) => return Ok(capture),
            Err(error) => problems.push(error.to_string()),
        }
    }
    Err(Failure::new(
        "No microphone could be opened. Choose another one in Settings.",
        format!("no microphone: {}", problems.join("; ")),
    ))
}

/// The end is much weaker than the voice of the last seconds.
fn is_over(archive: &Archive) -> bool {
    let loudest = |samples| {
        let frames = frames(samples, convert::RATE);
        frames.into_iter().fold(0.0, f32::max)
    };
    loudest(archive.last(60)) < (loudest(archive.last(RECENT_MS)) * 0.12).max(SILENCE_LEVEL)
}

/// What the microphones are compared on.
const RECENT_MS: usize = 4000;

fn score(activity: &VoiceActivity) -> f32 {
    activity.peak + activity.rms * 4.0
}

/// The one that hears best now.
fn best(captures: &[Capture]) -> Option<&Capture> {
    let score = |capture: &Capture| {
        let recent = capture.archive.last(RECENT_MS);
        score(&analyze_voice_activity(recent, convert::RATE))
    };
    let scored = captures.iter().map(|capture| (capture, score(capture)));
    let best = scored.max_by(|a, b| a.1.total_cmp(&b.1));
    best.map(|(capture, _)| capture)
}

/// Keeps the microphone that hears the voice best, once one of them heard enough of it.
fn choose(captures: &mut Vec<Capture>) {
    let well = |(_, capture): &(usize, &Capture)| capture.problem.is_none();
    let heard = captures.iter().enumerate().filter(well);
    let heard = heard.filter_map(|(at, capture)| {
        let activity = analyze_voice_activity(capture.archive.last(RECENT_MS), convert::RATE);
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
    /// middle comes after the others. `from`: what comes before is already a text.
    pub fn sound(&self, from: usize) -> Result<Sound, Failure> {
        let mut best: Option<(&[f32], VoiceActivity)> = None;
        let mut best_score = (false, 0.0);
        let mut long_enough = false;
        for capture in &self.captures {
            let is_well = capture.problem.is_none();
            let samples = capture.archive.samples();
            let samples = &samples[from.min(samples.len())..];
            // About two syllables. Under that, a model only guesses.
            if samples.len() < convert::RATE as usize * 3 / 10 {
                continue;
            }
            long_enough = true;
            let activity = analyze_voice_activity(samples, convert::RATE);
            let this_score = (is_well, score(&activity));
            if has_enough_voice(&activity) && (best.is_none() || this_score > best_score) {
                best = Some((samples, activity));
                best_score = this_score;
            }
        }
        match (best, self.problem) {
            (Some((samples, activity)), _) => Ok(Sound::with(samples, &activity)),
            (None, Some(problem)) => Err(Failure::new(problem, "nothing was recorded")),
            (None, None) if long_enough => Err(Failure::new(
                "No voice was heard. Check the microphone in Settings.",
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
    use std::sync::Mutex;

    const SECOND: usize = convert::RATE as usize;

    /// Syllables of 200 ms, with 100 ms between them.
    fn voice(loudness: f32, samples: usize) -> Vec<f32> {
        let is_syllable = |i: usize| i % 4800 < 3200;
        (0..samples)
            .map(|i| if is_syllable(i) { loudness } else { 0.0 })
            .collect()
    }

    fn recorder(captures: Vec<Capture>, open: Open) -> Recorder {
        let level = Level::default();
        Recorder {
            captures,
            coming: None,
            level,
            open,
            clock: Clock::now(),
            slept: false,
        }
    }

    fn nothing_else() -> Open {
        Box::new(|| channel().1)
    }

    fn stop_after(ms: u64, control: &Control, then: impl FnOnce()) {
        thread::sleep(Duration::from_millis(ms));
        control.stop.store(true, Ordering::Release);
        then();
    }

    #[test]
    fn a_recording_without_its_microphone_ends_and_gives_what_was_heard() {
        let record = |capture: Capture| {
            capture.unplug();
            // Nobody asks to stop.
            let recorder = recorder(vec![capture], nothing_else());
            recorder.listen(&Control::default(), |_| {}, |_, _| {})
        };
        let recording = record(Capture::pretend(16_000, &voice(0.1, SECOND)));
        assert_eq!(recording.problem, Some("The microphone stopped."));
        assert_eq!(recording.sound(0).unwrap().samples.len(), SECOND);

        let failure = record(Capture::pretend(16_000, &[])).sound(0).err();
        assert_eq!(failure.unwrap().shown, "The microphone stopped.");
    }

    #[test]
    fn another_microphone_goes_on_after_the_one_that_stopped() {
        let first = Capture::pretend(16_000, &voice(0.1, SECOND));
        first.unplug();
        let tries = Mutex::new(0);
        let open: Open = Box::new(move || {
            let mut tries = tries.lock().unwrap();
            *tries += 1;
            let (tell, coming) = channel();
            // The first time, macOS still changes the list.
            if *tries > 1 {
                let more = Capture::pretend(16_000, &voice(0.1, SECOND));
                tell.send(Ok(more)).unwrap();
            }
            coming
        });
        let control = Control::default();
        let started = Instant::now();
        // Until the second one is heard after the first, however slow this computer is.
        let follow = |all: &[f32], _| {
            if all.len() > SECOND || started.elapsed() > Duration::from_secs(10) {
                control.stop.store(true, Ordering::Release);
            }
        };
        let recording = recorder(vec![first], open).listen(&control, |_| {}, follow);
        assert_eq!(recording.problem, None);
        assert_eq!(recording.captures[0].archive.samples().len(), 2 * SECOND);
        let length = recording.sound(0).unwrap().samples.len();
        assert!(length > SECOND * 9 / 10, "{length}");
        assert_eq!(recording.captures.len(), 1);
    }

    #[test]
    fn the_first_microphone_that_opens_is_enough_to_listen() {
        let (tell, coming) = channel();
        tell.send(Err(anyhow::anyhow!("busy"))).unwrap();
        tell.send(Ok(Capture::pretend(16_000, &[0.1; 800])))
            .unwrap();
        // The others still open: this does not wait for them.
        assert!(first(&coming).is_ok());

        tell.send(Err(anyhow::anyhow!("gone"))).unwrap();
        drop(tell);
        assert_eq!(first(&coming).err().unwrap().logged, "no microphone: gone");
    }

    #[test]
    fn a_microphone_that_opens_late_has_the_first_words_of_the_others() {
        let (tell, coming) = channel();
        let near = Capture::pretend(16_000, &voice(0.5, SECOND));
        let mut recorder = recorder(
            vec![Capture::pretend(16_000, &voice(0.05, 2 * SECOND))],
            nothing_else(),
        );
        recorder.coming = Some(coming);
        let control = Control::default();
        let mut kept = Vec::new();
        let recording = thread::scope(|scope| {
            scope.spawn(|| {
                thread::sleep(Duration::from_millis(400));
                tell.send(Ok(near)).unwrap();
                drop(tell);
                stop_after(400, &control, || {});
            });
            recorder.listen(&control, |_| {}, |_, is_kept| kept.push(is_kept))
        });
        assert_eq!(recording.captures.len(), 2);
        // The near one hears the voice best: its sound also has the second before it.
        let sound = recording.sound(0).unwrap();
        assert_eq!(sound.samples.len(), 2 * SECOND);
        let near = &recording.captures[1].archive;
        assert_eq!(near.samples()[SECOND - 4800], 0.05);
        assert_eq!(near.samples()[SECOND], 0.5);
        assert!(!kept[0], "another one can still be the best");
    }

    #[test]
    fn a_lock_closes_the_microphone_without_the_end_of_the_last_word() {
        // While the person talks, then when the key is up and the last word goes on.
        for is_asked in [false, true] {
            let (capture, hear) = Capture::pretend_more(&voice(0.2, SECOND));
            let control = Control::default();
            control.stop.store(is_asked, Ordering::Release);
            let started = Instant::now();
            let recording = thread::scope(|scope| {
                scope.spawn(|| {
                    thread::sleep(Duration::from_millis(50));
                    control.leave();
                    thread::sleep(Duration::from_millis(50));
                    hear(&[0.2; SECOND / 10]);
                });
                recorder(vec![capture], nothing_else()).listen(&control, |_| {}, |_, _| {})
            });
            assert_eq!(recording.captures[0].archive.samples().len(), SECOND);
            assert!(recording.sound(0).is_ok(), "what was said is written");
            assert!(started.elapsed() < Duration::from_millis(1000));
        }
    }

    #[test]
    fn a_sleep_ends_the_recording_and_opens_no_other_microphone() {
        // At the start, then in the middle of the last word. A microphone that goes on talks to
        // nobody: what it hears after the sleep is not kept.
        for (is_there, is_asked) in [(true, false), (false, false), (true, true)] {
            let (capture, hear) = Capture::pretend_more(&voice(0.1, SECOND));
            if !is_there {
                capture.unplug(); // it went away with the sleep
            }
            let open: Open = Box::new(|| panic!("nobody asked for a microphone"));
            let mut recorder = recorder(vec![capture], open);
            recorder.clock = Clock::before_a_sleep();
            let control = Control::default();
            control.stop.store(is_asked, Ordering::Release);
            control.held.store(true, Ordering::Release);
            let recording = thread::scope(|scope| {
                scope.spawn(|| {
                    thread::sleep(Duration::from_millis(100));
                    hear(&[0.2; SECOND / 10]);
                    // For a recording that does not end.
                    stop_after(1000, &control, || {});
                });
                recorder.listen(&control, |_| {}, |_, _| {})
            });
            assert_eq!(recording.captures[0].archive.samples().len(), SECOND);
            assert_eq!(recording.sound(0).unwrap().samples.len(), SECOND);
        }
    }

    #[test]
    fn a_microphone_that_works_goes_before_a_louder_one_that_stopped() {
        let loud = Capture::pretend(16_000, &voice(0.5, SECOND / 2));
        loud.unplug();
        let whole = Capture::pretend(16_000, &voice(0.1, SECOND));
        let control = Control::default();
        let recording = thread::scope(|scope| {
            scope.spawn(|| stop_after(100, &control, || {}));
            recorder(vec![loud, whole], nothing_else()).listen(&control, |_| {}, |_, _| {})
        });
        assert_eq!(recording.problem, None);
        assert_eq!(recording.sound(0).unwrap().samples.len(), SECOND);
    }

    #[test]
    fn the_end_of_the_last_word_is_kept_when_the_key_comes_up_too_soon() {
        // Per block of 10 ms after the key: how loud, and how much of it must be there.
        let record = |after: Vec<f32>| {
            let (capture, hear) = Capture::pretend_more(&voice(0.2, SECOND));
            let control = Control::default();
            let (recording, lasted) = thread::scope(|scope| {
                scope.spawn(|| {
                    stop_after(50, &control, || {
                        // At the pace of a microphone: after a sleep that was too long, it
                        // gives all that it heard since.
                        let mut next = Instant::now();
                        for block in after.chunks(160) {
                            hear(block);
                            next += Duration::from_millis(10);
                            thread::sleep(next.saturating_duration_since(Instant::now()));
                        }
                    });
                });
                let recorder = recorder(vec![capture], nothing_else());
                let started = Instant::now();
                let recording = recorder.listen(&control, |_| {}, |_, _| {});
                (recording, started.elapsed()) // not the time of the thread that talks
            });
            (recording.captures[0].archive.samples().len(), lasted)
        };
        let half_a_word = [vec![0.2; SECOND / 10], vec![0.0; SECOND / 2]].concat();
        let (heard, _) = record(half_a_word);
        assert!(heard >= SECOND * 11 / 10, "{heard}");
        // Somebody else goes on talking, for two seconds: it ends all the same.
        let (_, lasted) = record(vec![0.2; 2 * SECOND]);
        assert!(lasted < Duration::from_millis(1300), "{lasted:?}");
    }

    #[test]
    fn what_is_already_a_text_is_not_given_again() {
        let capture = Capture::pretend(16_000, &voice(0.1, 3 * SECOND));
        let control = Control::default();
        let mut followed = 0;
        let recording = thread::scope(|scope| {
            scope.spawn(|| stop_after(100, &control, || {}));
            recorder(vec![capture], nothing_else()).listen(
                &control,
                |_| {},
                |all, _| followed = all.len(),
            )
        });
        assert_eq!(followed, 3 * SECOND);
        let length = recording.sound(2 * SECOND).unwrap().samples.len();
        assert_eq!(length, SECOND);
    }
}
