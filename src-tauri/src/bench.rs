//! How long each step of a dictation takes, on sound files: see docs/BENCH.md.
//!
//! It calls the functions of the app in the order of `audio/recorder.rs` and `dictation.rs`. It
//! asks the network for nothing, and prints times and a number of words, never the text. The
//! microphone and the paste are not here: the log of the app has the times of real dictations.

use std::path::{Path, PathBuf};
use std::time::Instant;

use serde_json::{json, Value};

use crate::audio::{analysis, convert};
use crate::cleanup::{self, ollama, Reach};
use crate::keys::Keychain;
use crate::service::Clients;
use crate::settings::{Cleanup, Settings};
use crate::storage::Store;
use crate::text::silence::said_nothing;
use crate::text::words::words;
use crate::transcription::local::{self, Whisper};

const USAGE: &str =
    "bench [--model file.bin] [--language auto|fr|en] [--rounds 5] [--json out.json] file.wav...
The sounds: one channel, 16 bits, any rate.";

/// In the order in which `measure` takes them.
const STEPS: [&str; 7] = [
    "read the file",
    "convert the rate",
    "cut the silence",
    "load the model",
    "words, cold model",
    "words, warm model",
    "clean the text",
];
/// The app loads the model while the person talks. Cold is the worst case: nothing was ready.
const COLD: [usize; 5] = [1, 2, 3, 4, 6];
const WARM: [usize; 4] = [1, 2, 5, 6];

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
    /// Milliseconds, one for each of `STEPS`.
    times: Vec<f64>,
}

pub fn run(arguments: impl Iterator<Item = String>) -> Result<(), String> {
    let options = options(arguments)?;
    let whisper = Whisper::default();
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

fn measure(whisper: &Whisper, options: &Options, file: &Path) -> Result<Round, String> {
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
    let samples = timed(&mut times, || convert::resample(&samples, rate))
        .map_err(|error| error.to_string())?;
    let (samples, voiced_ms) = timed(&mut times, || {
        let activity = analysis::analyze_voice_activity(&samples, convert::RATE);
        let voice = analysis::trim_to_voice(&samples, &activity);
        let voice = analysis::normalize_for_stt(&voice, &activity);
        (voice, activity.voiced_ms)
    });

    whisper.unload();
    let model = timed(&mut times, || whisper.load(&options.model)).map_err(|f| f.logged)?;
    timed(&mut times, || {
        local::transcribe(&model, &samples, language, "")
    })
    .map_err(|f| f.logged)?;
    let heard = timed(&mut times, || {
        local::transcribe(&model, &samples, language, "")
    })
    .map_err(|f| f.logged)?;
    if said_nothing(&heard.text, voiced_ms) {
        return Err("no words were heard".into());
    }
    let (text, _) = timed(&mut times, || {
        let language = heard.language.as_deref();
        cleanup::clean(&reach, &settings, &heard.text, language, None)
    });
    Ok(Round {
        seconds,
        words: words(&text).len(),
        times,
    })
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
    steps.push(step("TOTAL, warm model", sum(&WARM)));
    json!({
        "file": file,
        "seconds": rounds[0].seconds,
        "words": rounds[0].words,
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
    println!("\n{file}: {seconds:.1} s, {} words", result["words"]);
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
            times: vec![1.0, 2.0, 3.0, load, 50.0, 40.0, 5.0],
        };
        let result = summary("a.wav", &[round(100.0), round(900.0), round(200.0)]);
        let step = |at: usize| {
            let step = &result["steps"][at];
            (step["median_ms"].as_f64(), step["worst_ms"].as_f64())
        };
        assert_eq!(step(3), (Some(200.0), Some(900.0)));
        assert_eq!(step(7), (Some(260.0), Some(960.0)));
        assert_eq!(step(8), (Some(50.0), Some(50.0)));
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
