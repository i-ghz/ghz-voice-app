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
        match fs::remove_file(store.log()) {
            Err(error) if error.kind() != ErrorKind::NotFound => return Err(error.into()),
            _ => {}
        }
        settings.replace_0_1(store)?;
        write_atomic(&done, b"")
    })();
    match cleared {
        Ok(()) => forget_account(),
        Err(error) => note(format!("what 0.1 left: {error}")), // the next start tries again
    }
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
