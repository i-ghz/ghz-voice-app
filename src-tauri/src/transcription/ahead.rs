//! What Whisper can do while the person still talks, so that little is left when the key comes up.
//!
//! It finds the language, which takes as long as reading thirty seconds of sound. And a long
//! dictation is written piece by piece: each one ends in the middle of a pause, so no word is cut.
//! When something fails here, everything is read again at the end, as if this did not exist.

use std::ops::Range;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::thread::{self, JoinHandle};

use super::local::{self, Model, Whisper};
use super::Heard;
use crate::audio::analysis::{analyze_voice_activity, frames, limit, FRAME_MS};
use crate::audio::convert::RATE;
use crate::audio::recorder::Sound;
use crate::failure::Failure;
use crate::text::silence::said_nothing;

/// Whisper reads thirty seconds at a time. A piece is a little shorter, and never very short: it
/// understands a sentence better with the ones around it.
const LEAST_PIECE: usize = 12 * SECOND;
const SECOND: usize = RATE as usize;

/// From this length, the text is cut in a long pause. A shorter one can be a comma, and Whisper
/// would write a full stop there.
const PIECE: usize = 20 * SECOND;
const LONG_PAUSE_MS: usize = 800;
/// From this length, it is cut where Whisper ends a sentence.
const LATE_PIECE: usize = 26 * SECOND;
const BREATH_MS: usize = 120;

/// The language is looked for after this much voice, then again: the first words can be in another
/// one than the rest. The second time counts for any length.
const LISTEN_MS: [u64; 2] = [2_000, 6_000];
/// The first time counts for this many times what was heard.
const LISTEN_PART: u64 = 4;

/// How much of the text before is given to Whisper, in bytes, and before how long a sound.
const CONTEXT: usize = 300;
const LEAST_AFTER: usize = 5 * SECOND;

enum Job {
    Language {
        samples: Vec<f32>,
        voiced_ms: u64,
    },
    /// `whole`: everything becomes text, else everything but the last sentence, which can go on.
    Text {
        samples: Vec<f32>,
        whole: bool,
    },
}

/// What Whisper found, and on how much voice.
#[derive(Clone, Debug, PartialEq)]
struct Found {
    language: String,
    voiced_ms: u64,
}

/// What is ready when the recording ends.
#[derive(Default, Debug, PartialEq)]
pub struct Ready {
    pub text: String,
    /// The language of the last piece of `text`.
    pub language: Option<String>,
    /// How many samples became `text`.
    pub samples: usize,
    /// The language of what comes after.
    found: Option<Found>,
}

impl Ready {
    fn add(&mut self, heard: Heard, voiced_ms: u64) {
        if !said_nothing(&heard.text, voiced_ms) {
            join(&mut self.text, &heard.text);
            self.language = heard.language;
        }
    }

    /// The words of the person, then the end of what is already written: Whisper goes on in the
    /// same way, with the same names and numbers. After a short sound or in another language, it
    /// would repeat it or translate.
    fn prompt(&self, hint: &str, language: Option<&str>, sound: &Sound) -> String {
        let goes_on = language.is_some() && language == self.language.as_deref();
        if !goes_on || sound.samples.len() < LEAST_AFTER {
            return hint.to_owned();
        }
        let from = self.text.len().saturating_sub(CONTEXT);
        let from = (from..=self.text.len()).find(|at| self.text.is_char_boundary(*at));
        let end = &self.text[from.unwrap_or_default()..];
        // Its first word can be cut.
        let end = end.split_once(' ').map_or("", |(_, whole)| whole);
        let parts = [hint, end].into_iter().filter(|part| !part.is_empty());
        parts.collect::<Vec<_>>().join(". ")
    }

    /// `samples` more are done.
    fn end(&mut self, samples: usize, shared: &Shared) {
        self.samples += samples;
        self.found = None;
        shared.written.store(self.samples, Ordering::Release);
    }

    /// The language of the rest, when it is known well enough.
    pub fn language_of(&self, voiced_ms: u64) -> Option<String> {
        known(self.found.as_ref(), voiced_ms).or_else(|| {
            // Two words are not enough to know. The person did not change in the middle.
            let before = self.language.clone();
            before.filter(|_| voiced_ms < LISTEN_MS[0])
        })
    }
}

/// `found` was heard in a good part of the voice, or in enough of it for any length.
fn known(found: Option<&Found>, voiced_ms: u64) -> Option<String> {
    let enough = |found: &&Found| {
        found.voiced_ms >= LISTEN_MS[1] || found.voiced_ms * LISTEN_PART >= voiced_ms
    };
    found.filter(enough).map(|found| found.language.clone())
}

/// The whole text: what is ready, then `rest`, read now. When only the end cannot be read, what
/// comes before is given with the failure.
pub fn complete(
    model: &Model,
    ready: Ready,
    rest: Option<&Sound>,
    chosen: Option<&str>,
    hint: &str,
) -> Result<(Heard, Option<Failure>), Failure> {
    let mut heard = Heard {
        text: ready.text.clone(),
        language: ready.language.clone(),
    };
    let Some(rest) = rest else {
        return Ok((heard, None));
    };
    let found = ready.language_of(rest.voiced_ms);
    let language = chosen.or(found.as_deref());
    let prompt = ready.prompt(hint, language, rest);
    let last = match local::transcribe(model, &rest.samples, language, &prompt) {
        Ok(last) => last,
        Err(failure) if heard.text.is_empty() => return Err(failure),
        Err(failure) => return Ok((heard, Some(failure))),
    };
    if !said_nothing(&last.text, rest.voiced_ms) {
        join(&mut heard.text, &last.text);
        heard.language = last.language;
    }
    Ok((heard, None))
}

pub struct Ahead {
    /// `None` once the recording is over.
    jobs: Option<Sender<Job>>,
    worker: Option<JoinHandle<Option<Ready>>>,
    shared: Arc<Shared>,
    /// How many samples were a text the last time.
    written: usize,
    /// From how many samples of rest its sentences are looked for.
    late: usize,
    /// How many of `LISTEN_MS` are behind, for the rest.
    asked: usize,
    finds_language: bool,
}

#[derive(Default)]
struct Shared {
    /// The recording is over: the language is not looked for any more.
    over: AtomicBool,
    /// Nobody wants the text any more.
    forgotten: AtomicBool,
    waiting: AtomicUsize,
    /// How many samples are a text.
    written: AtomicUsize,
}

impl Ahead {
    /// Loads the model at once. `language`: the one the person chose, if any.
    pub fn start(
        whisper: Arc<Whisper>,
        model: PathBuf,
        language: Option<String>,
        hint: String,
    ) -> Self {
        let (jobs, todo) = channel();
        let shared = Arc::new(Shared::default());
        let (finds_language, for_worker) = (language.is_none(), shared.clone());
        let worker = thread::spawn(move || {
            // A problem is told at the end, by whoever asks for the same model.
            let model = whisper.load(&model).ok()?;
            work(&model, &todo, &for_worker, language.as_deref(), &hint)
        });
        Self {
            jobs: Some(jobs),
            worker: Some(worker),
            shared,
            written: 0,
            late: LATE_PIECE,
            asked: 0,
            finds_language,
        }
    }

    /// `all`: everything that was heard until now. `is_kept`: by the microphone that will be used.
    /// Until this is known, only the language is looked for.
    pub fn hear(&mut self, all: &[f32], is_kept: bool) {
        if !self.is_idle() {
            return; // one thing at a time, and nothing twice
        }
        let written = self.shared.written.load(Ordering::Acquire);
        if written > self.written {
            self.written = written;
            self.late = LATE_PIECE;
            // The language is the one of the piece before, until there is enough to look again.
            self.asked = 1;
        }
        let rest = &all[written.min(all.len())..];
        if is_kept && rest.len() >= PIECE {
            if let Some(at) = long_pause(rest) {
                let samples = rest[..at].to_vec();
                return self.give(Job::Text {
                    samples,
                    whole: true,
                });
            }
        }
        if is_kept && rest.len() >= self.late {
            self.late = rest.len() + 5 * SECOND; // when no sentence ends here
            let samples = rest.to_vec();
            return self.give(Job::Text {
                samples,
                whole: false,
            });
        }
        if !self.finds_language {
            return;
        }
        let voiced_ms = analyze_voice_activity(rest, RATE).voiced_ms;
        let is_enough = |least: &&u64| voiced_ms >= **least;
        let enough = LISTEN_MS.iter().filter(is_enough).count();
        if enough > self.asked {
            let samples = rest.to_vec();
            self.give(Job::Language { samples, voiced_ms });
            self.asked = enough;
        }
    }

    fn give(&self, job: Job) {
        self.shared.waiting.fetch_add(1, Ordering::AcqRel);
        if let Some(jobs) = &self.jobs {
            let _ = jobs.send(job); // without a model, nobody receives it
        }
    }

    pub fn is_idle(&self) -> bool {
        self.shared.waiting.load(Ordering::Acquire) == 0
    }

    /// The recording is over: waits for what was started.
    pub fn finish(mut self) -> Ready {
        self.shared.over.store(true, Ordering::Release);
        self.jobs = None;
        let done = self.worker.take().map(JoinHandle::join);
        // After a failure or a bug, the end reads everything again.
        done.and_then(Result::ok).flatten().unwrap_or_default()
    }
}

/// Without `finish`, the dictation was forgotten: what waits is not done.
impl Drop for Ahead {
    fn drop(&mut self) {
        if self.worker.is_some() {
            self.shared.forgotten.store(true, Ordering::Release);
        }
    }
}

fn work(
    model: &Model,
    todo: &Receiver<Job>,
    shared: &Shared,
    chosen: Option<&str>,
    hint: &str,
) -> Option<Ready> {
    let mut ready = Ready::default();
    for job in todo {
        if shared.forgotten.load(Ordering::Acquire) {
            return None;
        }
        match job {
            Job::Language { samples, voiced_ms } => {
                if !shared.over.load(Ordering::Acquire) {
                    let language = Sound::of(&samples)
                        .and_then(|sound| local::find_language(model, &sound.samples));
                    ready.found = language.map(|language| Found {
                        language,
                        voiced_ms,
                    });
                }
            }
            Job::Text { samples, whole } => {
                if let Some(sound) = Sound::of(&samples) {
                    let found = known(ready.found.as_ref(), sound.voiced_ms);
                    let language = chosen.or(found.as_deref());
                    let prompt = ready.prompt(hint, language, &sound);
                    let mut all =
                        local::sentences(model, &sound.samples, language, &prompt).ok()?;
                    let ends: Vec<_> = all.iter().map(|s| sound.start + s.end).collect();
                    let cut = if whole {
                        Some((all.len(), samples.len()))
                    } else {
                        last_sentence(&samples, &ends)
                    };
                    if let Some((kept, at)) = cut {
                        all.truncate(kept);
                        ready.add(local::heard(all), sound.voiced_ms);
                        ready.end(at, shared);
                    }
                } else if whole {
                    ready.end(samples.len(), shared);
                }
            }
        }
        shared.waiting.fetch_sub(1, Ordering::AcqRel);
    }
    Some(ready)
}

/// Adds `text` after a space.
fn join(before: &mut String, text: &str) {
    if !before.is_empty() && !text.is_empty() {
        before.push(' ');
    }
    before.push_str(text);
}

/// The pauses of `sound` that are over, in frames.
fn pauses(sound: &[f32]) -> Vec<Range<usize>> {
    let frames = frames(sound, RATE);
    let limit = limit(&frames);
    let mut pauses = Vec::new();
    let mut pause = 0..0;
    for (at, loudness) in frames.iter().enumerate() {
        if *loudness < limit {
            pause.end = at + 1;
            continue;
        }
        if !pause.is_empty() {
            pauses.push(pause);
        }
        pause = at + 1..at + 1;
    }
    pauses
}

/// In samples.
fn middle(pause: &Range<usize>) -> usize {
    (pause.start + pause.end) / 2 * (SECOND * FRAME_MS / 1000)
}

/// The longest pause where one sentence ends for sure, if there is one.
fn long_pause(rest: &[f32]) -> Option<usize> {
    let pauses = pauses(rest).into_iter();
    let long = pauses.filter(|p| p.len() * FRAME_MS >= LONG_PAUSE_MS && middle(p) >= LEAST_PIECE);
    long.max_by_key(ExactSizeIterator::len).map(|p| middle(&p))
}

/// Whisper says where its sentences end, a little too soon or too late. Keeps as many as possible
/// but the last one, which can go on, and cuts in the pause that is there. `ends`: in samples.
/// Gives how many sentences are kept, and where to cut.
fn last_sentence(sound: &[f32], ends: &[usize]) -> Option<(usize, usize)> {
    let pauses = pauses(sound);
    let near = |end: usize| {
        let near = pauses.iter().filter(|p| p.len() * FRAME_MS >= BREATH_MS);
        let near = near.map(middle).filter(|at| at.abs_diff(end) <= SECOND / 2);
        near.min_by_key(|at| at.abs_diff(end))
    };
    let kept = (1..ends.len()).rev();
    let mut cuts = kept.filter_map(|kept| Some((kept, near(ends[kept - 1])?)));
    cuts.next().filter(|(_, at)| *at >= LEAST_PIECE)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Somebody who talks, with pauses: where they start and how long they last, in milliseconds.
    fn talk(seconds: usize, pauses: &[(usize, usize)]) -> Vec<f32> {
        let is_pause = |ms: usize| {
            pauses
                .iter()
                .any(|(at, long)| (*at..at + long).contains(&ms))
        };
        let loudness = |i: usize| {
            let ms = i * 1000 / SECOND;
            match ms {
                _ if is_pause(ms) => 0.001,
                _ if ms % 300 < 200 => 0.1,
                _ => 0.02,
            }
        };
        (0..seconds * SECOND).map(loudness).collect()
    }

    #[test]
    fn a_long_dictation_is_cut_in_its_longest_pause() {
        let near = |cut: Option<usize>, ms: usize| {
            let cut = cut.unwrap() * 1000 / SECOND;
            assert!(cut.abs_diff(ms) <= 40, "{cut}");
        };
        near(
            long_pause(&talk(21, &[(5_000, 1200), (13_000, 850), (17_000, 900)])),
            17_450,
        );
        // Never in a word, however long somebody talks, and not at a comma.
        assert_eq!(long_pause(&talk(60, &[(30_000, 400)])), None);
        // A pause that is not over can still get longer.
        assert_eq!(long_pause(&talk(21, &[(20_000, 1000)])), None);
    }

    #[test]
    fn without_a_long_pause_it_is_cut_between_two_sentences_of_whisper() {
        let sound = talk(26, &[(8_000, 400), (17_000, 300), (21_000, 300)]);
        let end = |ms: usize| ms * SECOND / 1000;
        // The third sentence goes on.
        let (kept, at) = last_sentence(&sound, &[end(8_100), end(17_400), end(26_000)]).unwrap();
        assert_eq!(kept, 2);
        assert!(at.abs_diff(end(17_150)) <= end(40), "{at}");
        // Whisper says that a sentence ends where nobody took a breath: the one before is good.
        let ends = [end(17_100), end(23_000), end(26_000)];
        assert_eq!(last_sentence(&sound, &ends).unwrap().0, 1);
        // Too short, or only one sentence.
        assert_eq!(last_sentence(&sound, &[end(8_200), end(26_000)]), None);
        assert_eq!(last_sentence(&sound, &[end(26_000)]), None);
    }

    #[test]
    fn a_language_heard_in_the_first_words_does_not_count_for_a_long_text() {
        let found = |voiced_ms| Ready {
            found: Some(Found {
                language: "en".into(),
                voiced_ms,
            }),
            ..Ready::default()
        };
        assert_eq!(found(2_000).language_of(5_000).as_deref(), Some("en"));
        assert_eq!(found(2_000).language_of(9_000), None);
        assert_eq!(found(6_000).language_of(200_000).as_deref(), Some("en"));

        let after_french = Ready {
            language: Some("fr".into()),
            ..Ready::default()
        };
        assert_eq!(after_french.language_of(1_500).as_deref(), Some("fr"));
        assert_eq!(after_french.language_of(5_000), None);
    }

    #[test]
    fn whisper_is_told_how_the_text_before_ends() {
        let sound = |seconds: usize| Sound {
            samples: vec![0.0; seconds * SECOND],
            voiced_ms: 0,
            start: 0,
        };
        let ready = |text: &str| Ready {
            text: text.into(),
            language: Some("fr".into()),
            ..Ready::default()
        };
        let long = ready(&"é ".repeat(400));
        let prompt = long.prompt("Tauri", Some("fr"), &sound(9));
        assert!(prompt.starts_with("Tauri. é é "));
        assert!(prompt.len() < CONTEXT + 10);
        let short = ready("On part mardi.");
        assert_eq!(short.prompt("", Some("fr"), &sound(9)), "part mardi.");
        // Another language, one that is not known, and a short sound.
        for (language, seconds) in [(Some("en"), 9), (None, 9), (Some("fr"), 2)] {
            assert_eq!(short.prompt("Tauri", language, &sound(seconds)), "Tauri");
        }
    }

    #[test]
    fn without_a_model_nothing_is_ready_and_nobody_waits() {
        let model = PathBuf::from("/nowhere/ggml-base.bin");
        let mut ahead = Ahead::start(Arc::default(), model, None, String::new());
        ahead.hear(&talk(30, &[(15_000, 900)]), true);
        ahead.hear(&talk(35, &[(15_000, 900)]), true);
        assert_eq!(ahead.finish(), Ready::default());
    }
}
