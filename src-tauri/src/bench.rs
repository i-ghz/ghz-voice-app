//! How long each step of a dictation takes, on sound files: see docs/BENCH.md.
//!
//! It calls the functions of the app in the order of `audio/recorder.rs` and `dictation.rs`. It
//! asks the network for nothing, and prints times and numbers of words, never the text. The
//! microphone and the paste are not here: the log of the app has the times of real dictations.
//!
//! When `mine.txt` is next to `mine.wav`, it holds the right text, and the wrong words are counted:
//! a change that is faster and loses a word is not good.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::audio::convert;
use crate::audio::recorder::Sound;
use crate::cleanup::{self, ollama, Reach};
use crate::keys::Keychain;
use crate::service::Clients;
use crate::settings::{Cleanup, Settings};
use crate::storage::Store;
use crate::text::words::words;
use crate::transcription::ahead::{self, Ahead, Ready};
use crate::transcription::local::Whisper;

const USAGE: &str =
    "bench [--model file.bin] [--language auto|fr|en] [--rounds 5] [--json out.json] file.wav...
The sounds: one channel, 16 bits, any rate.";

/// In the order in which `measure` takes them.
const STEPS: [&str; 8] = [
    "read the file",
    "convert the rate",
    "cut the silence",
    "load the model",
    "words, cold model",
    "words, warm model",
    "words, as the app",
    "clean the text",
];
/// The app loads the model and starts to read while the person talks. Cold is the worst case:
/// nothing was ready.
const COLD: [usize; 5] = [1, 2, 3, 4, 7];
const APP: [usize; 2] = [6, 7];
/// The recorder gives what it heard this often.
const TICK: Duration = Duration::from_millis(250);

struct Options {
    model: PathBuf,
    language: String,
    rounds: usize,
    json: Option<PathBuf>,
    files: Vec<PathBuf>,
}

struct Round {
    seconds: f64,
    words: usize,
    /// `None`: nobody wrote the right text.
    wrong: Option<usize>,
    /// Milliseconds, one for each of `STEPS`.
    times: Vec<f64>,
}

pub fn run(arguments: impl Iterator<Item = String>) -> Result<(), String> {
    let options = options(arguments)?;
    let whisper = Arc::new(Whisper::default());
    let mut files = Vec::new();
    for file in &options.files {
        let mut rounds = Vec::new();
        for _ in 0..options.rounds {
            let round = measure(&whisper, &options, file)
                .map_err(|problem| format!("{}: {problem}", name(file)))?;
            rounds.push(round);
        }
        let result = summary(&name(file), &rounds);
        print(&result);
        files.push(result);
    }
    if let Some(path) = &options.json {
        let all = json!({
            "version": env!("CARGO_PKG_VERSION"),
            "model": name(&options.model),
            "language": options.language,
            "rounds": options.rounds,
            "files": files,
        });
        std::fs::write(path, format!("{all:#}\n")).map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn options(mut arguments: impl Iterator<Item = String>) -> Result<Options, String> {
    let mut options = Options {
        model: Store::of_this_user()
            .models()
            .join(Settings::default().model),
        language: "auto".into(),
        rounds: 5,
        json: None,
        files: Vec::new(),
    };
    while let Some(argument) = arguments.next() {
        let mut value = || arguments.next().ok_or(USAGE);
        match argument.as_str() {
            "--model" => options.model = value()?.into(),
            "--language" => options.language = value()?,
            "--rounds" => options.rounds = value()?.parse().map_err(|_| USAGE)?,
            "--json" => options.json = Some(value()?.into()),
            option if option.starts_with("--") => return Err(USAGE.into()),
            file => options.files.push(file.into()),
        }
    }
    if options.files.is_empty() || options.rounds == 0 {
        return Err(USAGE.into());
    }
    Ok(options)
}

fn measure(whisper: &Arc<Whisper>, options: &Options, file: &Path) -> Result<Round, String> {
    let settings = Settings {
        cleanup: Cleanup::Basic, // the simple rules ask nobody
        ..Settings::default()
    };
    let reach = Reach {
        service: &Clients::default(),
        ollama: &ollama::client(),
        ollama_url: ollama::URL,
        keys: &Keychain::default(),
    };
    let language = Some(options.language.as_str()).filter(|language| *language != "auto");
    let mut times = Vec::new();

    let (samples, rate) = timed(&mut times, || read(file))?;
    let seconds = samples.len() as f64 / f64::from(rate);
    let all = timed(&mut times, || convert::resample(&samples, rate))
        .map_err(|error| error.to_string())?;
    let sound = timed(&mut times, || Sound::of(&all)).ok_or("no voice")?;

    whisper.unload();
    let model = timed(&mut times, || whisper.load(&options.model)).map_err(|f| f.logged)?;
    for _ in ["cold", "warm"] {
        timed(&mut times, || {
            ahead::complete(&model, Ready::default(), Some(&sound), language, "")
        })
        .map_err(|f| f.logged)?;
    }

    // The person talks: a part of the work is done meanwhile. The time where nothing happens is
    // skipped.
    let chosen = language.map(str::to_owned);
    let mut ahead = Ahead::start(
        whisper.clone(),
        options.model.clone(),
        chosen,
        String::new(),
    );
    let tick = convert::RATE as usize / 1000 * TICK.as_millis() as usize;
    for heard in (tick..all.len()).step_by(tick) {
        ahead.hear(&all[..heard], true);
        let given = Instant::now();
        while !ahead.is_idle() && given.elapsed() < TICK {
            thread::sleep(Duration::from_millis(2));
        }
    }
    let (heard, _) = timed(&mut times, || {
        let ready = ahead.finish();
        let rest = Sound::of(&all[ready.samples..]);
        ahead::complete(&model, ready, rest.as_ref(), language, "")
    })
    .map_err(|f| f.logged)?;
    if heard.text.is_empty() {
        return Err("no words were heard".into());
    }
    let (text, _) = timed(&mut times, || {
        let language = heard.language.as_deref();
        cleanup::clean(&reach, &settings, &heard.text, language, None)
    });
    let right = std::fs::read_to_string(file.with_extension("txt")).ok();
    Ok(Round {
        seconds,
        words: words(&text).len(),
        wrong: right.map(|right| wrong(&words(&right), &words(&text))),
        times,
    })
}

/// How many words to add, to take away or to change, from one text to the other.
fn wrong(right: &[String], written: &[String]) -> usize {
    let mut line: Vec<usize> = (0..=written.len()).collect();
    for (at, word) in right.iter().enumerate() {
        let mut corner = line[0];
        line[0] = at + 1;
        for (i, other) in written.iter().enumerate() {
            let changed = corner + usize::from(word != other);
            corner = line[i + 1];
            line[i + 1] = changed.min(corner + 1).min(line[i] + 1);
        }
    }
    line[written.len()]
}

/// Adds the milliseconds that `work` took.
fn timed<T>(times: &mut Vec<f64>, work: impl FnOnce() -> T) -> T {
    let started = Instant::now();
    let done = work();
    times.push(started.elapsed().as_secs_f64() * 1000.0);
    done
}

fn read(file: &Path) -> Result<(Vec<f32>, u32), String> {
    let mut wav = hound::WavReader::open(file).map_err(|error| error.to_string())?;
    let spec = wav.spec();
    let is_int = matches!(spec.sample_format, hound::SampleFormat::Int);
    if spec.channels != 1 || spec.bits_per_sample != 16 || !is_int {
        return Err("one channel and 16 bits are needed: see docs/BENCH.md".into());
    }
    let samples: Result<Vec<f32>, _> = wav
        .samples::<i16>()
        .map(|sample| sample.map(|sample| f32::from(sample) / 32768.0))
        .collect();
    let samples = samples.map_err(|error| error.to_string())?;
    Ok((samples, spec.sample_rate))
}

/// Without its folder, which can name the person.
fn name(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

fn summary(file: &str, rounds: &[Round]) -> Value {
    let step = |name: &str, times: Vec<f64>| {
        json!({
            "step": name,
            "median_ms": median(&times),
            "worst_ms": times.iter().copied().fold(0.0, f64::max),
            "all_ms": times,
        })
    };
    let sum = |parts: &[usize]| -> Vec<f64> {
        let total = |round: &Round| parts.iter().map(|&part| round.times[part]).sum::<f64>();
        rounds.iter().map(total).collect()
    };
    let mut steps: Vec<Value> = STEPS
        .iter()
        .enumerate()
        .map(|(at, name)| step(name, sum(&[at])))
        .collect();
    steps.push(step("TOTAL, cold model", sum(&COLD)));
    steps.push(step("TOTAL, as the app", sum(&APP)));
    json!({
        "file": file,
        "seconds": rounds[0].seconds,
        "words": rounds[0].words,
        "wrong": rounds.iter().filter_map(|round| round.wrong).max(),
        "steps": steps,
    })
}

fn median(times: &[f64]) -> f64 {
    let mut sorted = times.to_vec();
    sorted.sort_by(f64::total_cmp);
    let middle = sorted.len() / 2;
    if sorted.len() % 2 == 1 {
        sorted[middle]
    } else {
        (sorted[middle - 1] + sorted[middle]) / 2.0
    }
}

fn print(result: &Value) {
    let number = |value: &Value| value.as_f64().unwrap_or_default();
    let file = result["file"].as_str().unwrap_or_default();
    let seconds = number(&result["seconds"]);
    let wrong = match &result["wrong"] {
        Value::Null => String::new(),
        wrong => format!(", {wrong} wrong"),
    };
    println!("\n{file}: {seconds:.1} s, {} words{wrong}", result["words"]);
    println!("{:<20}{:>12}{:>12}", "", "median ms", "worst ms");
    for step in result["steps"].as_array().into_iter().flatten() {
        let name = step["step"].as_str().unwrap_or_default();
        let (median, worst) = (number(&step["median_ms"]), number(&step["worst_ms"]));
        println!("{name:<20}{median:>12.1}{worst:>12.1}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_median_the_worst_and_the_totals_are_right() {
        assert_eq!(median(&[9.0, 1.0, 2.0]), 2.0);
        assert_eq!(median(&[4.0, 1.0, 2.0, 9.0]), 3.0);
        let round = |load: f64| Round {
            seconds: 3.0,
            words: 8,
            wrong: None,
            times: vec![1.0, 2.0, 3.0, load, 50.0, 40.0, 20.0, 5.0],
        };
        let result = summary("a.wav", &[round(100.0), round(900.0), round(200.0)]);
        let step = |at: usize| {
            let step = &result["steps"][at];
            (step["median_ms"].as_f64(), step["worst_ms"].as_f64())
        };
        assert_eq!(step(3), (Some(200.0), Some(900.0)));
        assert_eq!(step(8), (Some(260.0), Some(960.0)));
        assert_eq!(step(9), (Some(25.0), Some(25.0)));
    }

    #[test]
    fn the_wrong_words_are_counted() {
        let count = |right: &str, written: &str| wrong(&words(right), &words(written));
        assert_eq!(
            count("See you tomorrow. Thanks.", "see you tomorrow thanks"),
            0
        );
        assert_eq!(count("See you tomorrow. Thanks.", "See you tomorrow."), 1);
        assert_eq!(count("one two three", "one or two tree"), 2);
        assert_eq!(count("", "you"), 1);
    }

    #[test]
    fn a_wrong_option_is_explained() {
        let read = |line: &str| options(line.split_whitespace().map(str::to_owned));
        assert!(read("--rounds 0 a.wav").is_err());
        assert!(read("--fast a.wav").is_err());
        assert!(read("a.wav --model").is_err());
        let good = read("--language fr a.wav b.wav").ok().unwrap();
        assert_eq!((good.language.as_str(), good.files.len()), ("fr", 2));
    }
}
