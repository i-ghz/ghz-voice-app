//! What the person chose, in `settings.json`.

use std::io::ErrorKind;

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::storage::{set_aside, write_atomic, Store};
use crate::text::words::words;
use crate::transcription::models;

/// Written in the file. A file without it comes from GHZ Voice 0.1.
const VERSION: u32 = 2;

const MAX_WORDS: usize = 500;
const MAX_PHRASES: usize = 200;
const MAX_SHORT: usize = 200;
const MAX_PHRASE: usize = 4000;

/// Where speech becomes text.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Engine {
    /// Whisper, on this Mac.
    #[default]
    Local,
    /// A service with an OpenAI-compatible address, with the key of the person.
    Cloud,
}

/// What happens to the text before it is pasted.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Cleanup {
    /// Nothing. The words and phrases of the person still apply.
    Off,
    /// A few rules, on this Mac: see `cleanup/basic.rs`.
    #[default]
    Basic,
    /// A model in Ollama, on this Mac.
    Ollama,
    /// The text model of the same service as `Engine::Cloud`.
    Cloud,
}

/// "When you hear this, write that."
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Word {
    pub heard: String,
    pub written: String,
}

/// "When I say this, write that text": an address, a signature, a prompt.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Phrase {
    pub said: String,
    pub text: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Cloud {
    pub url: String,
    pub speech_model: String,
    pub text_model: String,
}

impl Default for Cloud {
    fn default() -> Self {
        Self {
            url: "https://api.groq.com/openai/v1".into(),
            speech_model: "whisper-large-v3-turbo".into(),
            text_model: "openai/gpt-oss-20b".into(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub version: u32,
    pub engine: Engine,
    /// The file of the Whisper model, in the `models` folder.
    pub model: String,
    /// "auto", or a code of two letters.
    pub language: String,
    /// `None`: the app chooses, see `audio/devices.rs`.
    pub microphone: Option<String>,
    pub cloud: Cloud,
    pub cleanup: Cleanup,
    /// Empty: the first model that Ollama has.
    pub ollama_model: String,
    pub paste: bool,
    pub restore_clipboard: bool,
    /// Linux: Ctrl+Shift+V where the desktop hides the app. For who dictates mostly in terminals.
    pub paste_shifted: bool,
    /// "Press enter", at the end of a dictation, presses Return. It can send a message.
    pub say_enter: bool,
    pub keep_history: bool,
    pub open_at_login: bool,
    /// Press to start, press to stop.
    pub toggle_key: String,
    /// Hold to talk. "fn", a shortcut, or empty.
    pub hold_key: String,
    /// Writes the last text again.
    pub again_key: String,
    pub words: Vec<Word>,
    pub phrases: Vec<Phrase>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: VERSION,
            engine: Engine::default(),
            model: models::RECOMMENDED.into(),
            language: "auto".into(),
            microphone: None,
            cloud: Cloud::default(),
            cleanup: Cleanup::default(),
            ollama_model: String::new(),
            paste: true,
            restore_clipboard: true,
            paste_shifted: false,
            say_enter: false,
            keep_history: true,
            open_at_login: false,
            // Linux: no fn key for the apps, and some desktops may use Ctrl+Alt+D.
            toggle_key: if cfg!(target_os = "linux") {
                "ctrl+alt+g".into()
            } else {
                "ctrl+alt+d".into()
            },
            hold_key: if cfg!(target_os = "linux") {
                "ctrl+alt+space".into()
            } else {
                "fn".into()
            },
            again_key: if cfg!(target_os = "linux") {
                "ctrl+alt+v".into()
            } else {
                "ctrl+cmd+v".into()
            },
            words: Vec::new(),
            phrases: Vec::new(),
        }
    }
}

impl Settings {
    /// Reads a file of any version, and says if all of it was understood.
    fn from_json(text: &str) -> serde_json::Result<(Self, bool)> {
        let fields: Map<String, Value> = serde_json::from_str(text)?;
        let (settings, whole) = if is_0_1(&fields) {
            (from_0_1(&Value::Object(fields)), true)
        } else {
            from_fields(fields)
        };
        Ok((settings.checked(), whole))
    }

    /// Puts every field in a state that the rest of the code can trust.
    pub fn checked(mut self) -> Self {
        self.version = VERSION;
        if !models::is_model_name(&self.model) {
            self.model = models::RECOMMENDED.into();
        }
        let is_code =
            self.language.len() == 2 && self.language.bytes().all(|b| b.is_ascii_lowercase());
        if !is_code {
            self.language = "auto".into();
        }
        for field in [
            &mut self.cloud.url,
            &mut self.cloud.speech_model,
            &mut self.cloud.text_model,
            &mut self.ollama_model,
        ] {
            *field = cut(field, MAX_SHORT);
        }
        for word in &mut self.words {
            word.heard = cut(&word.heard, MAX_SHORT);
            word.written = cut(&word.written, MAX_SHORT);
        }
        self.words
            .retain(|w| !words(&w.heard).is_empty() && !w.written.is_empty());
        self.words.truncate(MAX_WORDS);
        for phrase in &mut self.phrases {
            phrase.said = cut(&phrase.said, MAX_SHORT);
            phrase.text = phrase.text.chars().take(MAX_PHRASE).collect();
        }
        self.phrases
            .retain(|p| !words(&p.said).is_empty() && !p.text.trim().is_empty());
        self.phrases.truncate(MAX_PHRASES);
        self
    }

    /// The settings, and what to tell the person when a part of the file could not be read. The
    /// file is then kept aside, as it was.
    pub fn load(store: &Store) -> (Self, Option<&'static str>) {
        let path = store.settings();
        let read = match std::fs::read(&path) {
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return (Self::default(), None); // the first start
            }
            Err(_) => None,
            Ok(bytes) => Self::from_json(&String::from_utf8_lossy(&bytes)).ok(),
        };
        let (settings, problem) = match read {
            Some((settings, true)) => return (settings, None),
            Some((settings, false)) => (settings, SOME_LOST),
            None => (Self::default(), ALL_LOST),
        };
        set_aside(&path);
        if let Err(error) = settings.save(store) {
            crate::log::note(format!("settings: {error}"));
        }
        (settings, Some(problem))
    }

    pub fn save(&self, store: &Store) -> anyhow::Result<()> {
        write_atomic(&store.settings(), &serde_json::to_vec_pretty(self)?)
    }

    /// Writes these settings in place of a file of 0.1, which can hold keys. Another file stays.
    pub fn replace_0_1(&self, store: &Store) -> anyhow::Result<()> {
        let bytes = std::fs::read(store.settings()).unwrap_or_default();
        let is_old = serde_json::from_str(&String::from_utf8_lossy(&bytes))
            .is_ok_and(|fields| is_0_1(&fields));
        if is_old {
            self.save(store)?;
        }
        Ok(())
    }
}

const SOME_LOST: &str = "A part of your settings could not be read, and is as on the first day. The rest is here. The old file is in the data folder: its name starts with “settings.unreadable”.";
const ALL_LOST: &str = "Your settings could not be read, so everything is as on the first day. The old file, with your dictionary and your phrases, is in the data folder: its name starts with “settings.unreadable”.";

/// Field by field, so that one that is wrong does not take the dictionary with it: a file changed
/// by hand, or written by another version. `false` when something was left out.
fn from_fields(fields: Map<String, Value>) -> (Settings, bool) {
    let is_good = |name: &str, value: &Value| {
        serde_json::from_value::<Settings>(json!({ name: value })).is_ok()
    };
    let mut whole = true;
    let mut good = Map::new();
    for (name, mut value) in fields {
        if !is_good(&name, &value) {
            whole = false;
            match &mut value {
                Value::Array(lines) => lines.retain(|line| is_good(&name, &json!([line]))),
                Value::Object(parts) => {
                    parts.retain(|part, value| is_good(&name, &json!({ part: value })));
                }
                _ => continue,
            }
            if !is_good(&name, &value) {
                continue;
            }
        }
        good.insert(name, value);
    }
    let has_address = good
        .get("cloud")
        .is_some_and(|cloud| cloud.get("url").is_some());
    let Ok(mut settings) = serde_json::from_value::<Settings>(Value::Object(good)) else {
        return (Settings::default(), false);
    };
    // The address of the first day is not one that the person chose: nothing goes there.
    if !has_address {
        if settings.engine == Engine::Cloud {
            (settings.engine, whole) = (Engine::default(), false);
        }
        if settings.cleanup == Cleanup::Cloud {
            (settings.cleanup, whole) = (Cleanup::default(), false);
        }
    }
    (settings, whole)
}

fn is_0_1(fields: &Map<String, Value>) -> bool {
    !fields.contains_key("version")
}

fn cut(text: &str, max: usize) -> String {
    text.trim().chars().take(max).collect()
}

/// GHZ Voice 0.1 had two modes. "private" was Whisper and Ollama on the Mac. "external" went
/// through a paid server that this version does not have: it becomes Whisper on the Mac, and the
/// app asks for a model. Its keys were already unused: they are not carried over.
fn from_0_1(old: &Value) -> Settings {
    let text = |name: &str| old.get(name).and_then(Value::as_str).map(str::to_owned);
    let pairs = |list: &str, from: &str, to: &str| -> Vec<(String, String)> {
        let list = old.get(list).and_then(Value::as_array);
        list.into_iter()
            .flatten()
            .filter_map(|e| Some((e.get(from)?.as_str()?.into(), e.get(to)?.as_str()?.into())))
            .collect()
    };
    let mut new = Settings::default();
    if text("mode").as_deref() == Some("private") {
        new.model = text("model").unwrap_or(new.model);
        new.cleanup = Cleanup::Ollama;
        new.ollama_model = "qwen2.5:3b".into();
    }
    new.microphone = text("device_name");
    new.paste = old.get("auto_paste") != Some(&Value::Bool(false));
    new.toggle_key = text("hotkey").unwrap_or(new.toggle_key);
    new.hold_key = text("hotkey_ptt").unwrap_or(new.hold_key);
    new.words = pairs("dictionary", "pattern", "replacement")
        .into_iter()
        .map(|(heard, written)| Word { heard, written })
        .collect();
    new.phrases = pairs("snippets", "trigger", "text")
        .into_iter()
        .map(|(said, text)| Phrase { said, text })
        .collect();
    new
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXTERNAL_0_1: &str = r#"{
        "language": "auto", "device_name": "Desk mic", "model": "ggml-large-v3-turbo.bin",
        "provider": "ghz", "api_keys": {"groq": "old-secret"}, "auto_paste": false,
        "theme": "white", "stt_provider": "groq", "mode": "external",
        "dictionary": [{"pattern": "post grès", "replacement": "Postgres"}, {"pattern": " ", "replacement": "x"}],
        "hotkey": "ctrl+alt+k", "hotkey_ptt": "fn",
        "snippets": [{"trigger": "my address", "text": "1 Example Street"}]
    }"#;

    #[test]
    fn the_paid_mode_of_0_1_becomes_whisper_on_this_mac() {
        let new = Settings::from_json(EXTERNAL_0_1).unwrap().0;
        assert_eq!(new.engine, Engine::Local);
        assert_eq!(new.cleanup, Cleanup::Basic);
        assert_eq!(new.model, models::RECOMMENDED);
        assert_eq!(new.microphone.as_deref(), Some("Desk mic"));
        assert!(!new.paste);
        assert_eq!(new.toggle_key, "ctrl+alt+k");
        assert_eq!(new.words.len(), 1, "an empty word is dropped");
        assert_eq!(new.words[0].written, "Postgres");
        assert_eq!(new.phrases[0].said, "my address");
    }

    #[test]
    fn a_key_of_0_1_is_never_written_again() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        std::fs::write(store.settings(), EXTERNAL_0_1).unwrap();
        Settings::load(&store).0.save(&store).unwrap();
        let written = std::fs::read_to_string(store.settings()).unwrap();
        assert!(!written.contains("old-secret"));
        assert!(!written.contains("api_keys"));
    }

    #[test]
    fn the_private_mode_of_0_1_keeps_its_model_and_ollama() {
        let old = r#"{"mode": "private", "model": "ggml-large-v3-turbo.bin"}"#;
        let new = Settings::from_json(old).unwrap().0;
        assert_eq!(new.engine, Engine::Local);
        assert_eq!(new.model, "ggml-large-v3-turbo.bin");
        assert_eq!(new.cleanup, Cleanup::Ollama);
        assert_eq!(new.ollama_model, "qwen2.5:3b");
    }

    #[test]
    fn what_is_saved_is_read_back_the_same() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        assert_eq!(Settings::load(&store), (Settings::default(), None));
        let mine = Settings {
            engine: Engine::Cloud,
            language: "fr".into(),
            keep_history: false,
            phrases: vec![Phrase {
                said: "sign".into(),
                text: "Best,\nSam".into(),
            }],
            ..Settings::default()
        };
        mine.save(&store).unwrap();
        assert_eq!(Settings::load(&store), (mine, None));
    }

    /// The files that were set aside, as they were.
    fn kept(store: &Store) -> Vec<String> {
        std::fs::read_dir(store.dir())
            .unwrap()
            .flatten()
            .filter(|file| {
                let name = file.file_name();
                name.to_string_lossy().starts_with("settings.unreadable")
            })
            .map(|file| std::fs::read_to_string(file.path()).unwrap())
            .collect()
    }

    #[test]
    fn a_file_that_cannot_be_read_is_kept_aside_and_the_person_knows() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        for broken in ["{ not json", "", "[]", "null"] {
            std::fs::write(store.settings(), broken).unwrap();
            assert_eq!(
                Settings::load(&store),
                (Settings::default(), Some(ALL_LOST))
            );
            assert!(kept(&store).contains(&broken.to_owned()), "{broken}");
            assert_eq!(Settings::load(&store).1, None, "said once");
            for file in std::fs::read_dir(store.dir()).unwrap().flatten() {
                std::fs::remove_file(file.path()).unwrap();
            }
        }
    }

    #[test]
    fn a_wrong_field_does_not_take_the_others_with_it() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        let file = r#"{
            "version": 3, "engine": "telepathy", "language": "fr", "paste": "yes",
            "toggle_key": "ctrl+alt+k", "from_a_later_version": 1,
            "words": [{"heard": "post grès", "written": "Postgres"}, {"heard": "alone"}, 4],
            "phrases": {"said": "not a list"}
        }"#;
        std::fs::write(store.settings(), file).unwrap();
        let (settings, problem) = Settings::load(&store);
        let expected = Settings {
            language: "fr".into(),
            toggle_key: "ctrl+alt+k".into(),
            words: vec![Word {
                heard: "post grès".into(),
                written: "Postgres".into(),
            }],
            ..Settings::default()
        };
        assert_eq!((&settings, problem), (&expected, Some(SOME_LOST)));
        assert_eq!(kept(&store), [file]);
        assert_eq!(Settings::load(&store), (expected, None));
    }

    #[test]
    fn a_service_that_the_person_did_not_choose_is_never_used() {
        let groq = Cloud::default().url;
        let read = |cloud: Value| {
            let file = json!({"version": 2, "engine": "cloud", "cleanup": "cloud", "language": "fr",
                "cloud": cloud});
            Settings::from_json(&file.to_string()).unwrap()
        };
        // The address is there: it stays, and only what is wrong is as on the first day.
        let mine = "http://127.0.0.1:8080/v1";
        let (settings, whole) =
            read(json!({"url": mine, "speech_model": "whisper", "text_model": null}));
        assert!(!whole);
        assert_eq!(settings.engine, Engine::Cloud);
        assert_eq!(settings.cloud.url, mine);
        assert_eq!(settings.cloud.speech_model, "whisper");
        // Nobody knows the address any more: everything stays on this Mac.
        for lost in [
            json!({"url": null, "speech_model": "whisper"}),
            json!({"speech_model": "whisper"}),
            json!("not an object"),
        ] {
            let (settings, whole) = read(lost.clone());
            assert!(!whole, "{lost}");
            assert_eq!(settings.engine, Engine::Local, "{lost}");
            assert_eq!(settings.cleanup, Cleanup::Basic, "{lost}");
            assert_eq!(settings.language, "fr");
        }
        let (settings, whole) = read(json!({"url": groq}));
        assert!(whole);
        assert_eq!(settings.engine, Engine::Cloud, "the person chose this one");
    }

    #[test]
    fn a_field_of_a_later_version_is_not_a_problem() {
        let read = Settings::from_json(r#"{"version": 9, "new": {}, "language": "fr"}"#);
        let (settings, whole) = read.unwrap();
        assert!(whole);
        assert_eq!(settings.language, "fr");
    }

    #[test]
    fn values_out_of_bounds_are_corrected() {
        let odd = Settings {
            model: "../../secrets.bin".into(),
            language: "english please".into(),
            words: vec![
                Word {
                    heard: "x".repeat(900),
                    written: "y".into()
                };
                900
            ],
            ..Settings::default()
        }
        .checked();
        assert_eq!(odd.model, models::RECOMMENDED);
        assert_eq!(odd.language, "auto");
        assert_eq!(odd.words.len(), MAX_WORDS);
        assert_eq!(odd.words[0].heard.len(), MAX_SHORT);
    }
}
