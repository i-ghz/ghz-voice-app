//! From what was heard to what is written.

pub mod basic;
pub mod guard;
pub mod ollama;
mod prompt;
mod repair;
mod spoken;

pub use spoken::take_enter;

use std::time::Duration;

use reqwest::blocking::Client;

use crate::failure::Failure;
use crate::front_app::App;
use crate::keys::Keys;
use crate::service::{Clients, Service};
use crate::settings::{Cleanup, Settings};
use crate::text::{phrases, words};

/// A terminal has its own keys to paste.
#[cfg(target_os = "linux")]
pub fn is_terminal(app: &App) -> bool {
    prompt::place(app) == Some(prompt::Place::Terminal)
}

/// What a clean-up can use to reach a model.
pub struct Reach<'a> {
    pub service: &'a Clients,
    pub ollama: &'a Client,
    pub ollama_url: &'a str,
    pub keys: &'a dyn Keys,
}

/// Always gives a text. When a model fails or answers something else, the rules of
/// `Cleanup::Basic` are used in its place, and the failure is given too.
pub fn clean(
    reach: &Reach,
    settings: &Settings,
    heard: &str,
    language: Option<&str>,
    app: Option<&App>,
) -> (String, Option<Failure>) {
    let heard = &guard::only_text(heard);
    if let Some(text) = phrases::whole(heard, &settings.phrases) {
        return (text.to_owned(), None);
    }
    let place = app.and_then(prompt::place);
    let basic = || words::apply(&basic::clean(heard, language, place), &settings.words);
    let (text, failure) = match settings.cleanup {
        Cleanup::Off => (words::apply(heard, &settings.words), None),
        Cleanup::Basic => (basic(), None),
        Cleanup::Ollama | Cleanup::Cloud if needs_no_model(heard) => (basic(), None),
        Cleanup::Ollama | Cleanup::Cloud => {
            let said = words::apply(&spoken::signs(heard, place), &settings.words);
            match corrected(reach, settings, &said, app) {
                Ok(text) => (text, None),
                Err(failure) => (basic(), Some(failure)),
            }
        }
    };
    // Nobody said these new lines: a model or a service wrote them. The ones of a phrase stay.
    let text = match place {
        Some(prompt::Place::Terminal) => guard::one_line(&text),
        _ => text,
    };
    (phrases::inside(&text, &settings.phrases), failure)
}

fn corrected(
    reach: &Reach,
    settings: &Settings,
    said: &str,
    app: Option<&App>,
) -> Result<String, Failure> {
    let system = prompt::system(&settings.words, app);
    let user = prompt::user(said);
    let patience = patience(said);
    let answer = if settings.cleanup == Cleanup::Ollama {
        ollama::ask(
            reach.ollama,
            reach.ollama_url,
            &settings.ollama_model,
            &system,
            &user,
            patience,
        )?
    } else {
        Service::open(reach.service, &settings.cloud.url, reach.keys)?.ask(
            &settings.cloud.text_model,
            &system,
            &user,
            patience,
        )?
    };
    let answer = guard::only_text(&answer);
    let text = guard::unwrap(&answer);
    if text.is_empty() || guard::is_not_a_correction(said, text) {
        return Err(Failure::new(
            "The model did not correct the text: your own words were kept.",
            format!("clean-up refused ({} characters)", text.chars().count()),
        ));
    }
    Ok(text.to_owned())
}

/// How long the text can wait for a model. Then the simple rules are used, and the text is there.
fn patience(said: &str) -> Duration {
    let seconds = 6 + said.len() as u64 / 50;
    Duration::from_secs(seconds.min(30))
}

/// "OK" and "merci" have nothing to correct: do not wait for a model.
fn needs_no_model(heard: &str) -> bool {
    let heard = words::words(heard).join(" ");
    [
        "ok",
        "okay",
        "merci",
        "ok merci",
        "merci beaucoup",
        "thanks",
        "thank you",
        "yes",
        "no",
        "oui",
        "non",
    ]
    .contains(&heard.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::InMemory;
    use crate::settings::{Phrase, Word};
    use crate::testing::{Answer, Server};

    fn settings(cleanup: Cleanup) -> Settings {
        Settings {
            cleanup,
            ollama_model: "some-model".into(),
            words: vec![Word {
                heard: "post grès".into(),
                written: "Postgres".into(),
            }],
            phrases: vec![Phrase {
                said: "my signature".into(),
                text: "Sam, Example Ltd".into(),
            }],
            ..Settings::default()
        }
    }

    fn run(settings: &Settings, ollama_url: &str, heard: &str) -> (String, Option<String>) {
        let reach = Reach {
            service: &Clients::default(),
            ollama: &ollama::client(),
            ollama_url,
            keys: &InMemory::default(),
        };
        let (text, failure) = clean(&reach, settings, heard, Some("en"), None);
        (text, failure.map(|f| f.shown))
    }

    #[derive(serde::Deserialize)]
    struct Case {
        said: String,
        written: String,
        language: String,
        #[serde(default)]
        app: String,
    }

    #[derive(serde::Deserialize)]
    struct Cases {
        words: Vec<Word>,
        phrases: Vec<Phrase>,
        cases: Vec<Case>,
    }

    /// Realistic dictations, and the traps where nothing must change.
    #[test]
    fn every_dictation_of_the_list_is_written_as_expected() {
        let list: Cases = serde_json::from_str(include_str!("cases.json")).unwrap();
        let settings = Settings {
            words: list.words,
            phrases: list.phrases,
            ..Settings::default()
        };
        let reach = Reach {
            service: &Clients::default(),
            ollama: &ollama::client(),
            ollama_url: NOBODY,
            keys: &InMemory::default(),
        };
        let mut wrong = Vec::new();
        for case in &list.cases {
            let app = App {
                id: case.app.clone(),
                name: String::new(),
            };
            let language = Some(case.language.as_str());
            let (text, _) = clean(&reach, &settings, &case.said, language, Some(&app));
            if text != case.written {
                wrong.push(format!(
                    "{}\n  expected {}\n  written  {text}",
                    case.said, case.written
                ));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    const OLLAMA: &str = r#"{"models": [{"name": "some-model"}]}"#;
    const NOBODY: &str = "http://127.0.0.1:1";
    const SAID: &str = "Um, start post grès, my signature";

    #[test]
    fn words_and_phrases_apply_whatever_the_clean_up() {
        let (off, _) = run(&settings(Cleanup::Off), NOBODY, SAID);
        assert_eq!(off, "Um, start Postgres, Sam, Example Ltd");
        let (basic, _) = run(&settings(Cleanup::Basic), NOBODY, SAID);
        assert_eq!(basic, "Start Postgres, Sam, Example Ltd");
        let (alone, _) = run(&settings(Cleanup::Basic), NOBODY, "My signature.");
        assert_eq!(alone, "Sam, Example Ltd");
    }

    #[test]
    fn a_model_corrects_the_text_with_the_words_already_in_place() {
        let server = Server::start([
            Answer::json(200, OLLAMA),
            Answer::json(200, r#"{"response": "Start Postgres."}"#),
        ]);
        let (text, failure) = run(
            &settings(Cleanup::Ollama),
            &server.url,
            "um start post grès",
        );
        assert_eq!((text.as_str(), failure), ("Start Postgres.", None));
        assert!(server.requests()[1].contains("um start Postgres"));
    }

    #[test]
    fn when_a_model_fails_the_words_of_the_person_are_kept() {
        let (text, failure) = run(&settings(Cleanup::Ollama), NOBODY, SAID);
        assert_eq!(text, "Start Postgres, Sam, Example Ltd");
        assert!(failure.unwrap().contains("Ollama does not answer"));

        let server = Server::start([
            Answer::json(200, OLLAMA),
            Answer::json(200, r#"{"response": "As an AI, I cannot."}"#),
        ]);
        let (text, failure) = run(&settings(Cleanup::Ollama), &server.url, "Um, start it");
        assert_eq!(text, "Start it");
        assert!(failure.is_some());
    }

    /// In a terminal, a new line runs what is before it.
    #[test]
    fn in_a_terminal_only_the_phrases_of_the_person_hold_a_new_line() {
        let written = |id: &str, cleanup, heard: &str, answer: &str| {
            let server = Server::start([
                Answer::json(200, OLLAMA),
                Answer::json(200, &serde_json::json!({ "response": answer }).to_string()),
            ]);
            let reach = Reach {
                service: &Clients::default(),
                ollama: &ollama::client(),
                ollama_url: &server.url,
                keys: &InMemory::default(),
            };
            let mut settings = settings(cleanup);
            settings.phrases[0].text = "make\nmake test\n".into();
            let app = App {
                id: id.into(),
                name: String::new(),
            };
            clean(&reach, &settings, heard, Some("en"), Some(&app)).0
        };
        let (terminal, mail) = ("com.apple.Terminal", "com.apple.mail");
        // Written by a text model.
        let (said, answer) = (
            "remove it then list the files",
            "Remove it\n\n  then list the files",
        );
        let asked = |id| written(id, Cleanup::Ollama, said, answer);
        assert_eq!(asked(terminal), "Remove it then list the files");
        assert_eq!(asked(mail), answer);
        // Written by a speech service.
        let heard = "remove it\r\nthen list the files\n";
        for cleanup in [Cleanup::Off, Cleanup::Basic] {
            let text = written(terminal, cleanup, heard, "");
            assert_eq!(text, "remove it then list the files");
        }
        assert!(written(mail, Cleanup::Off, heard, "").contains('\n'));
        // Written by the person.
        let phrase = written(terminal, Cleanup::Off, "My\nsignature.", "");
        assert_eq!(phrase, "make\nmake test\n");
        let inside = written(terminal, Cleanup::Off, "then\nmy signature", "");
        assert_eq!(inside, "then make\nmake test\n");
    }

    #[test]
    fn a_short_text_does_not_wait_long_for_a_model() {
        assert_eq!(patience("Start it"), Duration::from_secs(6));
        assert_eq!(patience(&"a".repeat(10_000)), Duration::from_secs(30));
    }

    #[test]
    fn without_a_key_nothing_is_sent_and_the_text_is_there() {
        let (text, failure) = run(&settings(Cleanup::Cloud), NOBODY, "Um, start it");
        assert_eq!(text, "Start it");
        assert!(failure.unwrap().contains("no key"));
    }

    #[test]
    fn a_thank_you_does_not_wait_for_a_model() {
        let (text, failure) = run(&settings(Cleanup::Ollama), NOBODY, "Thank you.");
        assert_eq!((text.as_str(), failure), ("Thank you.", None));
    }
}
