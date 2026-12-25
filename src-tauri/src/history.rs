//! The last dictations, in `history.json` on this Mac.

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::storage::{set_aside, write_atomic, Store};

const LIMIT: usize = 200;

/// The names of the fields are the ones of 0.1, so an old history stays readable.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Entry {
    /// Seconds since 1970.
    pub timestamp: u64,
    /// What was heard.
    pub raw: String,
    /// What was written.
    pub cleaned: String,
    /// The app it was written in.
    #[serde(default)]
    pub app_name: Option<String>,
    /// From the end of the recording to the text.
    #[serde(default)]
    pub total_ms: Option<u64>,
}

pub struct History {
    store: Store,
    /// One change at a time: a dictation can end while the person erases a line.
    change: Mutex<()>,
}

impl History {
    pub fn new(store: Store) -> Self {
        Self {
            store,
            change: Mutex::new(()),
        }
    }

    pub fn all(&self) -> Vec<Entry> {
        let _one = self.change.lock();
        self.read()
    }

    pub fn add(&self, entry: Entry) -> anyhow::Result<()> {
        let _one = self.change.lock();
        let mut entries = self.read();
        entries.insert(0, entry);
        entries.truncate(LIMIT);
        self.write(&entries)
    }

    pub fn remove(&self, timestamp: u64, cleaned: &str) -> anyhow::Result<()> {
        let _one = self.change.lock();
        let mut entries = self.read();
        entries.retain(|e| e.timestamp != timestamp || e.cleaned != cleaned);
        self.write(&entries)
    }

    /// Erases the file, and the older ones that could not be read.
    pub fn clear(&self) -> anyhow::Result<()> {
        let _one = self.change.lock();
        for file in std::fs::read_dir(self.store.dir())
            .into_iter()
            .flatten()
            .flatten()
        {
            if file.file_name().to_string_lossy().starts_with("history.") {
                std::fs::remove_file(file.path())?;
            }
        }
        Ok(())
    }

    fn read(&self) -> Vec<Entry> {
        let path = self.store.history();
        let Ok(bytes) = std::fs::read(&path) else {
            return Vec::new();
        };
        // One byte that is not UTF-8 must not look like an empty history: the next dictation
        // would erase it.
        serde_json::from_str(&String::from_utf8_lossy(&bytes)).unwrap_or_else(|_| {
            set_aside(&path);
            Vec::new()
        })
    }

    fn write(&self, entries: &[Entry]) -> anyhow::Result<()> {
        write_atomic(&self.store.history(), &serde_json::to_vec_pretty(entries)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(timestamp: u64, text: &str) -> Entry {
        Entry {
            timestamp,
            raw: text.into(),
            cleaned: text.into(),
            app_name: None,
            total_ms: Some(700),
        }
    }

    fn history() -> (tempfile::TempDir, History) {
        let dir = tempfile::tempdir().unwrap();
        let history = History::new(Store::new(dir.path()));
        (dir, history)
    }

    #[test]
    fn the_newest_is_first_and_the_oldest_go_away() {
        let (_dir, history) = history();
        for n in 0..LIMIT as u64 + 5 {
            history.add(entry(n, "hello")).unwrap();
        }
        let all = history.all();
        assert_eq!(all.len(), LIMIT);
        assert_eq!(all[0].timestamp, LIMIT as u64 + 4);
        assert_eq!(all.last().unwrap().timestamp, 5);
    }

    #[test]
    fn a_wrong_byte_does_not_erase_the_history() {
        let (dir, history) = history();
        history.add(entry(1, "caf*")).unwrap();
        let path = dir.path().join("history.json");
        let mut bytes = std::fs::read(&path).unwrap();
        for byte in bytes.iter_mut().filter(|byte| **byte == b'*') {
            *byte = 0xe9;
        }
        std::fs::write(&path, bytes).unwrap();
        history.add(entry(2, "two")).unwrap();
        assert_eq!(history.all().len(), 2);
    }

    #[test]
    fn one_line_can_be_erased_and_then_everything() {
        let (dir, history) = history();
        history.add(entry(1, "one")).unwrap();
        history.add(entry(1, "two")).unwrap();
        history.remove(1, "one").unwrap();
        assert_eq!(history.all(), [entry(1, "two")]);

        std::fs::write(dir.path().join("history.unreadable-3"), "words").unwrap();
        std::fs::write(dir.path().join("settings.json"), "{}").unwrap();
        history.clear().unwrap();
        assert!(history.all().is_empty());
        let left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().flatten().collect();
        assert_eq!(left.len(), 1, "only the settings are left");
    }

    #[test]
    fn a_history_of_0_1_is_read_and_a_broken_one_is_kept_aside() {
        let (dir, history) = history();
        let old = r#"[{"timestamp": 9, "raw": "a", "cleaned": "A.", "language": "auto",
            "stt_ms": 300, "llm_ms": 200, "provider": "ghz", "stt_provider": "groq",
            "app_bundle": "com.example.app", "app_name": "Example"}]"#;
        std::fs::write(dir.path().join("history.json"), old).unwrap();
        assert_eq!(history.all()[0].app_name.as_deref(), Some("Example"));

        std::fs::write(dir.path().join("history.json"), "[{").unwrap();
        history.add(entry(10, "new")).unwrap();
        assert_eq!(history.all().len(), 1);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
    }
}
