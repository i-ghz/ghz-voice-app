//! A small log file for problems, in the data folder.
//!
//! It never holds what was said, what was written, a key, an answer of a service, or the name of
//! the app you dictate in. Write what happened and a number, not a content.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::sync::OnceLock;

const MAX_BYTES: u64 = 1_000_000;

/// Set once by the app. The tests leave it empty: they write nothing on the disk.
static FILE: OnceLock<PathBuf> = OnceLock::new();

pub fn start(path: PathBuf) {
    let _ = FILE.set(path);
}

pub fn note(message: impl AsRef<str>) {
    let message = message.as_ref();
    eprintln!("[ghz-voice] {message}");
    let Some(path) = FILE.get() else { return };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    // Past the limit, start again from an empty file.
    if fs::metadata(path).is_ok_and(|meta| meta.len() > MAX_BYTES) {
        let _ = fs::write(path, b"");
    }
    if let Ok(mut file) = OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(path)
    {
        let _ = writeln!(file, "[{}] {message}", crate::storage::now().as_secs());
    }
}
