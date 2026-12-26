//! Whisper on this Mac, with Metal.
//!
//! A model takes 0.2 to 1.6 GB of memory. It is loaded when the app starts and when a recording
//! starts, so that it is ready when the recording ends, and it goes away after a while without a
//! dictation.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{anyhow, Result};
use parking_lot::Mutex;
use whisper_rs::{
    FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters, WhisperState,
};

use super::{models, Heard};
use crate::audio::convert;
use crate::failure::Failure;
use crate::settings::Word;
use crate::text::words::words;

const THREADS: i32 = 4;

const UNUSED: Duration = Duration::from_secs(120);

/// Each word given to Whisper takes a little time, and a long list makes it invent.
const LONGEST_HINT: usize = 300;

/// A model, and what whisper.cpp needs to run it.
pub struct Model {
    context: WhisperContext,
    /// Slow to make: whisper.cpp compiles its Metal code for each one. It is kept only if all went
    /// well. The lock is held for the time of a call: a second one waits, which costs less than a
    /// second state. whisper.cpp clears the text and the words before in it at each start.
    state: Mutex<Option<WhisperState>>,
}

pub struct Whisper {
    /// The file and its model. The lock is held while a model loads: whoever asks for it during
    /// that time waits, and does not load it a second time.
    loaded: Mutex<Option<(String, Arc<Model>)>>,
    /// Goes up at each use, to know that nothing happened since.
    uses: AtomicU64,
}

impl Default for Whisper {
    /// Made once, when the app starts.
    fn default() -> Self {
        // whisper.cpp would keep the model wired in memory with a thread that never ends, and stop
        // the program with an error when the app quits while a model is loaded.
        #[cfg(target_os = "macos")]
        std::env::set_var("GGML_METAL_NO_RESIDENCY", "1");
        Self {
            loaded: Mutex::default(),
            uses: AtomicU64::default(),
        }
    }
}

impl Whisper {
    /// Loads a model, or gives the one that is already there.
    pub fn load(&self, path: &Path) -> Result<Arc<Model>, Failure> {
        self.uses.fetch_add(1, Ordering::Relaxed);
        self.open(path)
    }

    /// Loads a model before the first dictation, without making anybody wait.
    pub fn warm_up(self: &Arc<Self>, path: PathBuf) {
        // Counted before the loading: a dictation that starts during it keeps the model.
        let use_now = self.uses.fetch_add(1, Ordering::Relaxed) + 1;
        let whisper = self.clone();
        std::thread::spawn(move || {
            let _ = whisper.open(&path); // a problem is told at the first dictation
            whisper.unload_unless_used_since(use_now);
        });
    }

    fn open(&self, path: &Path) -> Result<Arc<Model>, Failure> {
        let name = path.to_string_lossy().into_owned();
        let mut loaded = self.loaded.lock();
        if let Some((_, model)) = loaded.as_ref().filter(|(other, _)| *other == name) {
            return Ok(model.clone());
        }
        // The old one first: two models at the same time can be too much.
        *loaded = None;
        if !path.exists() {
            return Err(no_model());
        }
        let broken = |logged: String| {
            Failure::new(
                "This model could not be opened. Delete it in Settings, then download it again.",
                logged,
            )
        };
        // Before whisper.cpp reads it: it stops the whole app on a file that is cut too short.
        if !models::is_whole(path) {
            return Err(broken("whisper: the file of the model is cut".to_owned()));
        }
        whisper_rs::install_logging_hooks(); // whisper.cpp writes a lot in the terminal
        let mut parameters = WhisperContextParameters::default();
        parameters.use_gpu(true).flash_attn(true);
        let context = WhisperContext::new_with_params(&name, parameters)
            .map_err(|error| broken(format!("whisper: {error:?}")))?;
        // Without it, `run` tries again and says why.
        let state = Mutex::new(context.create_state().ok());
        let model = Arc::new(Model { context, state });
        *loaded = Some((name, model.clone()));
        Ok(model)
    }

    pub fn unload(&self) {
        *self.loaded.lock() = None;
        give_memory_back();
    }

    /// Unloads the model in a while, unless it is used again.
    pub fn unload_when_unused(self: &Arc<Self>) {
        let whisper = self.clone();
        let use_now = self.uses.fetch_add(1, Ordering::Relaxed) + 1;
        std::thread::spawn(move || whisper.unload_unless_used_since(use_now));
    }

    fn unload_unless_used_since(&self, use_now: u64) {
        std::thread::sleep(UNUSED);
        if self.uses.load(Ordering::Relaxed) == use_now {
            self.unload();
        }
    }
}

pub fn no_model() -> Failure {
    Failure::new(
        "There is no Whisper model yet. Download one in Settings.",
        "no model file",
    )
}

/// The words of the dictionary, for Whisper to expect them: "Tauri, Postgres". The newest first,
/// as many as fit. Empty without a dictionary.
pub fn hint(dictionary: &[Word]) -> String {
    let mut hint = String::new();
    for word in dictionary.iter().rev() {
        let word: String = word.written.chars().filter(|c| !c.is_control()).collect();
        let is_known = hint.split(", ").any(|known| known == word);
        if is_known || word.trim().is_empty() || hint.len() + word.len() > LONGEST_HINT {
            continue;
        }
        if !hint.is_empty() {
            hint.push_str(", ");
        }
        hint.push_str(&word);
    }
    hint
}

/// On a noise, Whisper can answer with the words it was given.
fn is_hint(text: &str, hint: &str) -> bool {
    let given = words(hint);
    given.len() > 2 && words(text) == given
}

/// `language`: a code of two letters, or `None` to let Whisper find it. `hint`: see above.
pub fn transcribe(
    model: &Model,
    samples: &[f32],
    language: Option<&str>,
    hint: &str,
) -> Result<Heard, Failure> {
    sentences(model, samples, language, hint).map(heard)
}

pub fn heard(sentences: Vec<Sentence>) -> Heard {
    let text: String = sentences.iter().map(|sentence| &*sentence.text).collect();
    Heard {
        text: text.trim().to_owned(),
        language: sentences.into_iter().next().and_then(|s| s.language),
    }
}

/// What Whisper writes between two of its times: a sentence, or a part of a long one.
pub struct Sentence {
    /// With the space before it.
    pub text: String,
    /// Where it ends in the sound, in samples. Not exact.
    pub end: usize,
    pub language: Option<String>,
}

pub fn sentences(
    model: &Model,
    samples: &[f32],
    language: Option<&str>,
    hint: &str,
) -> Result<Vec<Sentence>, Failure> {
    run(model, samples, language, hint)
        // After an error the kept state is gone: once more, with a new one.
        .or_else(|_| run(model, samples, language, hint))
        .map_err(|error| {
            Failure::new(
                "Whisper could not read this recording.",
                format!("whisper: {error}"),
            )
        })
}

/// Under one second, a model guesses more than it reads: a short word gets a silence after it.
fn padded(samples: &[f32]) -> Vec<f32> {
    let least = convert::RATE as usize * 11 / 10;
    let mut padded = samples.to_vec();
    padded.resize(samples.len().max(least), 0.0);
    padded
}

/// The kept state is there again only if `work` did not fail.
fn with_state<T>(model: &Model, work: impl FnOnce(&mut WhisperState) -> Result<T>) -> Result<T> {
    let mut kept = model.state.lock();
    let mut state = match kept.take() {
        Some(state) => state,
        None => model.context.create_state().map_err(failed)?,
    };
    let done = work(&mut state)?;
    *kept = Some(state);
    Ok(done)
}

fn failed(error: whisper_rs::WhisperError) -> anyhow::Error {
    anyhow!("{error:?}")
}

/// How sure Whisper must be of a language for it to be used without looking again.
const SURE: f32 = 0.8;

/// The language of a voice, as a code of two letters. `None`: not sure, or it failed.
pub fn find_language(model: &Model, samples: &[f32]) -> Option<String> {
    let found = with_state(model, |state| {
        let threads = THREADS as usize;
        state
            .pcm_to_mel(&padded(samples), threads)
            .map_err(failed)?;
        state.lang_detect(0, threads).map_err(failed)
    });
    let (id, chances) = found.ok()?;
    let is_sure = usize::try_from(id).is_ok_and(|id| chances.get(id) >= Some(&SURE));
    let name = is_sure.then(|| whisper_rs::get_lang_str(id)).flatten();
    name.map(str::to_owned)
}

fn run(
    model: &Model,
    samples: &[f32],
    language: Option<&str>,
    hint: &str,
) -> Result<Vec<Sentence>> {
    let mut parameters = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
    parameters.set_n_threads(THREADS);
    parameters.set_translate(false);
    parameters.set_language(language);
    parameters.set_suppress_blank(true);
    parameters.set_suppress_nst(true); // no "[music]", as in the Whisper of OpenAI
    parameters.set_no_speech_thold(0.6);
    if !hint.is_empty() {
        parameters.set_initial_prompt(hint);
    }
    parameters.set_print_special(false);
    parameters.set_print_progress(false);
    parameters.set_print_realtime(false);
    parameters.set_print_timestamps(false);

    let sentences = with_state(model, |state| {
        state.full(parameters, &padded(samples)).map_err(failed)?;
        let language = whisper_rs::get_lang_str(state.full_lang_id_from_state());
        let sentence = |segment: whisper_rs::WhisperSegment| {
            Ok(Sentence {
                text: segment.to_str_lossy().map_err(failed)?.into_owned(),
                // In hundredths of a second.
                end: segment.end_timestamp().max(0) as usize * convert::RATE as usize / 100,
                language: language.map(str::to_owned),
            })
        };
        state.as_iter().map(sentence).collect::<Result<Vec<_>>>()
    })?;
    let text: String = sentences.iter().map(|sentence| &*sentence.text).collect();
    Ok(if is_hint(&text, hint) {
        Vec::new()
    } else {
        sentences
    })
}

/// Gives the free memory back to Linux.
#[cfg(target_os = "linux")]
pub fn give_memory_back() {
    extern "C" {
        fn malloc_trim(pad: usize) -> i32; // of glibc
    }
    unsafe { malloc_trim(0) };
}

/// Asks macOS to take back the memory that is free but still counted for the app.
#[cfg(not(target_os = "linux"))]
pub fn give_memory_back() {
    extern "C" {
        fn malloc_zone_pressure_relief(zone: *mut std::ffi::c_void, goal: usize) -> usize;
    }
    // A null zone means all of them, and a goal of 0 as much as possible.
    unsafe { malloc_zone_pressure_relief(std::ptr::null_mut(), 0) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_word_is_long_enough_for_whisper() {
        let short = padded(&[0.5; 4_800]);
        assert!(short.len() > convert::RATE as usize);
        assert_eq!((short[4_799], short[4_800]), (0.5, 0.0));
        assert_eq!(padded(&[0.5; 32_000]).len(), 32_000);
    }

    #[test]
    fn the_words_of_the_person_are_given_to_whisper() {
        let word = |written: &str| Word {
            heard: "x".into(),
            written: written.into(),
        };
        assert_eq!(hint(&[]), "");
        let mine = [word("Tauri"), word("Post\0gres"), word("Tauri")];
        assert_eq!(hint(&mine), "Tauri, Postgres");
        let many: Vec<_> = (0..500).map(|n| word(&format!("Word{n}"))).collect();
        let many = hint(&many);
        assert!(many.len() < LONGEST_HINT + 10 && many.starts_with("Word499, "));
        assert!(is_hint("Acme, Tauri, Postgres.", "Acme, Tauri, Postgres"));
        assert!(!is_hint("Tauri.", "Tauri"));
        assert!(!is_hint("", ""));
    }

    #[test]
    fn a_missing_or_broken_model_is_explained() {
        let dir = tempfile::tempdir().unwrap();
        let whisper = Whisper::default();
        let path = dir.path().join("ggml-base.bin");
        let told = || whisper.load(&path).err().unwrap().shown;
        assert!(told().contains("Download one"));
        std::fs::write(&path, "not a model").unwrap();
        assert!(told().contains("download it again"));
        // The head of a real file, and nothing after it: whisper.cpp stops the program.
        let head = [&0x6767_6d6c_u32.to_le_bytes()[..], &[0; 1000]].concat();
        for file in ["ggml-base.bin", "ggml-mine.bin"] {
            let path = dir.path().join(file);
            std::fs::write(&path, &head).unwrap();
            let failure = whisper.load(&path).err().unwrap();
            assert_eq!(failure.logged, "whisper: the file of the model is cut");
        }
    }

    /// With a real model and a recording, without a microphone. See "Try a real model" in
    /// AGENTS.md.
    #[test]
    #[ignore = "needs WHISPER_MODEL and WHISPER_WAV"]
    fn a_recording_becomes_a_text() {
        let wav =
            std::env::var("WHISPER_WAV").expect("WHISPER_WAV: a file at 16 kHz, 16 bits, mono");
        let model = std::env::var("WHISPER_MODEL").expect("WHISPER_MODEL: a ggml file");
        let times: usize = std::env::var("TIMES").map_or(1, |n| n.parse().unwrap());
        let mut wav = hound::WavReader::open(wav).unwrap();
        let samples: Vec<f32> = wav
            .samples::<i16>()
            .map(|s| s.unwrap() as f32 / 32768.0)
            .collect();
        let whisper = Arc::new(Whisper::default());
        let mut all = Vec::new();
        for _ in 0..times {
            let started = std::time::Instant::now();
            let model = whisper.load(Path::new(&model)).unwrap();
            let heard = transcribe(&model, &samples, None, "").unwrap();
            println!("{:?} {heard:?}", started.elapsed());
            assert!(!heard.text.is_empty());
            all.push(heard);
        }
        // The state is kept: another dictation in between must change nothing.
        let model = whisper.load(Path::new(&model)).unwrap();
        transcribe(&model, &samples[samples.len() / 2..], None, "").unwrap();
        assert_eq!(transcribe(&model, &samples, None, "").unwrap(), all[0]);
    }
}
