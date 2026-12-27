//! Where the files of the app live, and how they are written.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Result;

/// A folder named when the app was built: a test version does not touch the data of the other one.
/// See docs/BENCH.md.
pub fn test_folder() -> Option<&'static str> {
    option_env!("GHZ_VOICE_FOLDER").filter(|name| !name.is_empty())
}

/// The data folder. The tests give a temporary one, so they never read or write the real one.
#[derive(Clone, Debug)]
pub struct Store {
    dir: PathBuf,
}

impl Store {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// `~/Library/Application Support/ghz-voice`, or `~/.local/share/ghz-voice` on Linux.
    pub fn of_this_user() -> Self {
        let home = std::env::var_os("HOME").map_or_else(std::env::temp_dir, PathBuf::from);
        let folder = test_folder().unwrap_or("ghz-voice");
        if cfg!(target_os = "linux") {
            let data = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from);
            let data = data.filter(|dir| dir.is_absolute());
            return Self::new(
                data.unwrap_or_else(|| home.join(".local/share"))
                    .join(folder),
            );
        }
        Self::new(home.join("Library/Application Support").join(folder))
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn settings(&self) -> PathBuf {
        self.dir.join("settings.json")
    }

    pub fn history(&self) -> PathBuf {
        self.dir.join("history.json")
    }

    pub fn log(&self) -> PathBuf {
        self.dir.join("debug.log")
    }

    pub fn models(&self) -> PathBuf {
        self.dir.join("models")
    }
}

/// Writes a file that only its owner can read, in one step: a crash leaves the old file or the
/// new one, never half of it.
pub fn write_atomic(path: &Path, contents: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension(format!("tmp-{}", now().as_nanos()));
    let written = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)?;
        file.write_all(contents)?;
        file.sync_all()?;
        fs::rename(&tmp, path)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    Ok(written?)
}

/// Renames a file that cannot be read, so that the next save does not erase what is in it.
pub fn set_aside(path: &Path) {
    let kept = path.with_extension(format!("unreadable-{}", now().as_secs()));
    let name = path.file_name().unwrap_or_default(); // without the folder, which names the person
    match fs::rename(path, &kept) {
        Ok(()) => crate::log::note(format!("could not read {name:?}, set aside")),
        Err(error) => crate::log::note(format!("could not set {name:?} aside: {error}")),
    }
}

pub fn now() -> std::time::Duration {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn a_file_is_replaced_whole_and_only_its_owner_reads_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("deep/settings.json");
        write_atomic(&path, b"first, and longer").unwrap();
        write_atomic(&path, b"second").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"second");
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        let files = fs::read_dir(path.parent().unwrap()).unwrap().count();
        assert_eq!(files, 1, "no temporary file is left");
    }
}
