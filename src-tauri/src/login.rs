//! Opens the app when the person logs in, if the settings say so. One small file that the system
//! reads: a launch agent on macOS, an autostart entry on Linux.

use std::path::{Path, PathBuf};
#[cfg(not(target_os = "linux"))]
use std::sync::OnceLock;

use anyhow::{anyhow, Result};

use crate::storage::write_atomic;

/// What the system adds when it opens the app: the main window then stays closed.
pub const HIDDEN: &str = "--hidden";

/// `id`: the identifier of the app, so that a test version has a file of its own.
pub fn set(id: &str, open: bool) -> Result<()> {
    let home = std::env::var_os("HOME").ok_or_else(|| anyhow!("no home folder"))?;
    let path = file(Path::new(&home), id);
    if open {
        return write_atomic(&path, contents(id, &app()?).as_bytes());
    }
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}

#[cfg(target_os = "linux")]
fn file(home: &Path, id: &str) -> PathBuf {
    let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
    let config = config.filter(|dir| dir.is_absolute());
    let config = config.unwrap_or_else(|| home.join(".config"));
    config.join("autostart").join(format!("{id}.desktop"))
}

#[cfg(not(target_os = "linux"))]
fn file(home: &Path, id: &str) -> PathBuf {
    home.join("Library/LaunchAgents")
        .join(format!("{id}.login.plist"))
}

/// The program. An AppImage runs from a folder that goes away: its own file is in `APPIMAGE`.
#[cfg(target_os = "linux")]
fn app() -> Result<String> {
    let path = match std::env::var_os("APPIMAGE") {
        Some(path) => PathBuf::from(path),
        None => std::env::current_exe()?,
    };
    Ok(path.to_string_lossy().into_owned())
}

/// The folder "GHZ Voice.app", three above the program.
#[cfg(not(target_os = "linux"))]
fn app() -> Result<String> {
    let program = std::env::current_exe()?;
    let app = program.ancestors().nth(3);
    let app = app.filter(|app| app.extension().is_some_and(|end| end == "app"));
    let app = app.ok_or_else(|| anyhow!("not in an app"))?;
    Ok(app.to_string_lossy().into_owned())
}

/// The app runs from its disk image, or from the hidden place where macOS puts an app that was
/// opened in Downloads. It is another place at each start.
#[cfg(not(target_os = "linux"))]
pub fn is_misplaced() -> bool {
    static MISPLACED: OnceLock<bool> = OnceLock::new();
    *MISPLACED.get_or_init(|| std::env::current_exe().is_ok_and(|path| is_passing(&path)))
}

#[cfg(target_os = "linux")]
pub fn is_misplaced() -> bool {
    false
}

#[cfg(not(target_os = "linux"))]
fn is_passing(program: &Path) -> bool {
    let is_moved = program
        .components()
        .any(|part| part.as_os_str() == "AppTranslocation");
    // An app can also live on a second disk: only a disk that cannot be written is an image.
    is_moved || (program.starts_with("/Volumes") && is_on_read_only_disk(program))
}

#[cfg(not(target_os = "linux"))]
fn is_on_read_only_disk(file: &Path) -> bool {
    let folder = file.parent().unwrap_or(file);
    tempfile::tempfile_in(folder)
        .is_err_and(|error| error.kind() == std::io::ErrorKind::ReadOnlyFilesystem)
}

#[cfg(target_os = "linux")]
fn contents(_id: &str, app: &str) -> String {
    let mut quoted = String::new();
    for c in app.chars() {
        match c {
            '"' | '`' | '$' => quoted.extend(['\\', '\\', c]),
            '\\' => quoted.push_str(r"\\\\"),
            '%' => quoted.push_str("%%"),
            c => quoted.push(c),
        }
    }
    format!("[Desktop Entry]\nType=Application\nName=GHZ Voice\nExec=\"{quoted}\" {HIDDEN}\n")
}

#[cfg(not(target_os = "linux"))]
fn contents(id: &str, app: &str) -> String {
    let app = app
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>{id}.login</string>
  <key>ProgramArguments</key>
  <array>
    <string>/usr/bin/open</string><string>-g</string><string>-a</string>
    <string>{app}</string>
    <string>--args</string><string>{HIDDEN}</string>
  </array>
  <key>RunAtLoad</key><true/>
</dict>
</plist>
"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_names_the_app_and_is_only_ours() {
        let path = file(Path::new("/nobody"), "com.example.app");
        assert!(path.to_string_lossy().contains("com.example.app"));
        let odd = contents("com.example.app", "/Apps/A & B.app");
        assert!(odd.contains(HIDDEN));
        if cfg!(target_os = "linux") {
            assert!(odd.contains("Exec=\"/Apps/A & B.app\" --hidden\n"));
            assert!(contents("x", "/a$b 5%").contains(r#""/a\\$b 5%%""#));
        } else {
            assert!(odd.contains("<string>/Apps/A &amp; B.app</string>"));
        }
    }

    #[cfg(not(target_os = "linux"))]
    #[test]
    fn an_app_that_macos_moved_or_on_its_image_is_not_at_its_place() {
        let program = "GHZ Voice.app/Contents/MacOS/ghz-voice";
        let at = |folder: &str| is_passing(&Path::new(folder).join(program));
        assert!(at("/private/var/folders/x/T/AppTranslocation/0A-1B/d"));
        assert!(!at("/Applications"));
        assert!(!at("/Volumes/a disk that is not there"));
        // The disk of macOS itself cannot be written.
        assert!(is_on_read_only_disk(Path::new("/x")));
        let dir = tempfile::tempdir().unwrap();
        assert!(!is_on_read_only_disk(&dir.path().join("x")));
    }
}
