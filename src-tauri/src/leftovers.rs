//! What GHZ Voice 0.1 left on this Mac: a log that could hold dictated words, keys in its settings,
//! and the account of its server in the keychain. It goes away once, at the first start.

use std::fs;
use std::io::ErrorKind;

use crate::log::note;
use crate::settings::Settings;
use crate::storage::{write_atomic, Store};

/// `settings`: the ones in use. `forget_account`: takes away what 0.1 put in the keychain. The tests
/// give another one.
pub fn clear_once(store: &Store, settings: &Settings, forget_account: impl FnOnce()) {
    let done = store.dir().join("0.1-cleared");
    if done.exists() {
        return;
    }
    let cleared = (|| {
        // Deleted, not emptied: 0.1 let the other users of the Mac read it.
        if !is_safe_log(&fs::read(store.log()).unwrap_or_default()) {
            match fs::remove_file(store.log()) {
                Err(error) if error.kind() != ErrorKind::NotFound => return Err(error.into()),
                _ => {}
            }
        }
        settings.replace_0_1(store)?;
        write_atomic(&done, b"")
    })();
    match cleared {
        Ok(()) => forget_account(),
        Err(error) => note(format!("what 0.1 left: {error}")), // the next start tries again
    }
}

/// What 0.2.0 wrote in the same log, with "#" for a number. The lines that end with an error of
/// macOS are not here: a line of 0.1 could look like them.
const LINES_OF_0_2: &[&str] = &[
    "timing: voice # ms, sound # ms, words # ms, clean-up # ms, paste # ms, total # ms",
    "no words heard",
    "nothing was recorded",
    "every microphone was silent",
    "recording too short",
    "clean-up refused (# characters)",
    "ollama has no model",
    "ollama: answer cut",
    "ollama: no such model",
    "ollama: timeout",
    "ollama: no answer",
    "ollama: not JSON",
    "ollama: HTTP #",
    "a dictation stopped on a bug",
    "no last text",
    "accessibility refused",
    "paste: the app did not come back in front",
    "macOS refused to show the fn key",
    "macOS refused Escape: it may not cancel this dictation",
    "the clipboard could not be given back",
    "the chosen microphone is not there: choosing one",
    "The microphone stopped.",
    "The Mac was too busy to record.",
    "microphone refused",
    "microphone: no answer yet",
    "address of the service refused",
    "no key",
    "answer cut",
    "answer without a text",
    "not JSON",
    "timeout",
    "network error",
    "HTTP #",
    "no model file",
    "model: network error",
    "model: HTTP #",
    "model: cancelled",
    "could not read \"settings.json\", set aside",
    "could not read \"history.json\", set aside",
];

/// Every line is one that 0.2 writes, so none holds a dictated word. One doubt, and it is not.
fn is_safe_log(log: &[u8]) -> bool {
    let is_ours = |line: &str| {
        without_numbers(line)
            .strip_prefix("[#] ")
            .is_some_and(|line| LINES_OF_0_2.contains(&line))
    };
    let lines = std::str::from_utf8(log).unwrap_or_default();
    !lines.is_empty() && lines.lines().all(is_ours)
}

/// "HTTP 429" is "HTTP #". A "#" that was there is not a number.
fn without_numbers(line: &str) -> String {
    let mut short = String::new();
    let mut was_digit = false;
    for c in line.chars() {
        let is_digit = c.is_ascii_digit();
        match c {
            _ if is_digit && was_digit => {}
            _ if is_digit => short.push('#'),
            '#' => short.push_str("##"),
            c => short.push(c),
        }
        was_digit = is_digit;
    }
    short
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    const OLD: &str = r#"{"mode": "external", "theme": "white", "api_keys": {"groq": "old-secret"},
        "dictionary": [{"pattern": "post grès", "replacement": "Postgres"}]}"#;

    #[test]
    fn what_0_1_left_goes_away_once_and_the_rest_stays() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        fs::write(store.log(), "[1] cleanup refused: words that were said").unwrap();
        fs::write(store.settings(), OLD).unwrap();
        fs::write(store.history(), "[]").unwrap();
        let (settings, _) = Settings::load(&store);
        let forgotten = Cell::new(0);
        let clear = || clear_once(&store, &settings, || forgotten.set(forgotten.get() + 1));

        clear();
        assert!(!store.log().exists());
        let written = fs::read_to_string(store.settings()).unwrap();
        assert!(!written.contains("old-secret") && !written.contains("theme"));
        assert_eq!(Settings::load(&store), (settings.clone(), None));
        assert_eq!(settings.words[0].written, "Postgres");
        assert!(store.history().exists());
        assert_eq!(forgotten.get(), 1);

        // The log of this version stays.
        fs::write(store.log(), "[2] timing").unwrap();
        clear();
        assert!(store.log().exists());
        assert_eq!(forgotten.get(), 1);
    }

    #[test]
    fn a_log_of_this_version_only_stays() {
        let ours = "[1798300000] timing: voice 800 ms, sound 4 ms, words 101 ms, clean-up 0 ms, paste 1 ms, total 106 ms\n\
            [1798300050] no words heard\n[1798300060] HTTP 429\n[1798300070] the clipboard could not be given back\n";
        let kept = |log: &[u8]| {
            let dir = tempfile::tempdir().unwrap();
            let store = Store::new(dir.path());
            Settings::default().save(&store).unwrap();
            fs::write(store.log(), log).unwrap();
            clear_once(&store, &Settings::load(&store).0, || ());
            fs::read(store.log()).ok()
        };
        assert_eq!(kept(ours.as_bytes()).as_deref(), Some(ours.as_bytes()));
        // One line that this version does not write, wherever it is, and nobody knows.
        for other in [
            "[1] cleanup refused: no words heard",
            "no words heard",
            "[2] no words heard, he said",
            "[3] timing: voice six ms",
            "[4] paste: something",
            "[#] HTTP #",
            "[1798300050] ",
            "",
        ] {
            assert_eq!(kept(format!("{other}\n{ours}").as_bytes()), None, "{other}");
            assert_eq!(kept(format!("{ours}{other}\n").as_bytes()), None, "{other}");
        }
        assert_eq!(kept(&[ours.as_bytes(), &[0xFF]].concat()), None);
        assert_eq!(kept(b""), None);
    }

    #[test]
    fn the_settings_of_this_version_or_a_later_one_are_not_written_again() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("not-there-yet"));
        clear_once(&store, &Settings::default(), || ());
        assert!(!store.settings().exists(), "the first start of all");

        let store = Store::new(dir.path());
        let later = r#"{"version": 9, "new": 1}"#;
        fs::write(store.settings(), later).unwrap();
        fs::write(store.log(), "old").unwrap();
        clear_once(&store, &Settings::load(&store).0, || ());
        assert!(!store.log().exists());
        assert_eq!(fs::read_to_string(store.settings()).unwrap(), later);
    }

    #[test]
    fn after_a_problem_the_next_start_tries_again() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        fs::create_dir(store.log()).unwrap(); // cannot be deleted as a file
        let forgotten = Cell::new(false);
        let clear = || clear_once(&store, &Settings::default(), || forgotten.set(true));
        clear();
        assert!(!forgotten.get());
        fs::remove_dir(store.log()).unwrap();
        clear();
        assert!(forgotten.get());
    }
}
