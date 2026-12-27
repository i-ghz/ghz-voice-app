//! Linux: writes the text where the cursor is, through the clipboard and Ctrl+V.
//!
//! X11: `xclip` and `xdotool`. Wayland: `wl-clipboard`, then `wtype` where the desktop accepts it
//! (Sway, Hyprland), else the remote desktop portal (GNOME, KDE), which asks the person once.
//! When nothing can press the keys, `paste` fails and the text stays in the clipboard.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{bail, ensure, Result};
use parking_lot::Mutex;

use crate::cleanup::is_terminal;
use crate::front_app::{self, App};
use crate::portal_linux::{Keyboard, Press, CONTROL_SHIFT_V, CONTROL_V, RETURN};
use crate::settings::Settings;
use crate::tools_linux::{is_wayland, run};

/// Ctrl+V is only a request: the other app reads the clipboard a little later.
const TIME_TO_READ: Duration = Duration::from_millis(800);

const TEXT: &str = "text/plain;charset=utf-8";

/// What was copied, in the one form that is given back.
type Item = (String, Vec<u8>);

/// The form to keep: files, then a picture, then text. `Err` for a password.
fn best_form(kinds: &[&str]) -> Result<Option<String>> {
    ensure!(
        !kinds.contains(&"x-kde-passwordManagerHint"),
        "a password is in the clipboard"
    );
    let wanted = [
        "x-special/gnome-copied-files",
        "text/uri-list",
        "image/png",
        TEXT,
        "UTF8_STRING",
        "text/plain",
        "STRING",
    ];
    let found = wanted.iter().find(|kind| kinds.contains(kind));
    Ok(found.map(|kind| (*kind).to_owned()))
}

fn read_as(kind: &str) -> Result<Vec<u8>> {
    let output = if is_wayland() {
        run("wl-paste", &["--no-newline", "--type", kind], None)?
    } else {
        run(
            "xclip",
            &["-selection", "clipboard", "-o", "-t", kind],
            None,
        )?
    };
    ensure!(output.ok, "the clipboard could not be read");
    Ok(output.stdout)
}

/// `Ok(None)`: it is empty. `Err`: what is there cannot be given back.
fn read() -> Result<Option<Item>> {
    let output = if is_wayland() {
        run("wl-paste", &["--list-types"], None)?
    } else {
        run(
            "xclip",
            &["-selection", "clipboard", "-o", "-t", "TARGETS"],
            None,
        )?
    };
    if !output.ok {
        return Ok(None); // both say it this way when nothing was copied
    }
    let kinds = String::from_utf8_lossy(&output.stdout);
    let kinds: Vec<&str> = kinds.lines().map(str::trim).collect();
    let Some(kind) = best_form(&kinds)? else {
        bail!("the clipboard has an unknown form");
    };
    let data = read_as(&kind)?;
    Ok(Some((kind, data)))
}

fn write(kind: &str, data: &[u8]) -> Result<()> {
    let output = if is_wayland() {
        run("wl-copy", &["--type", kind], Some(data))?
    } else {
        // Old X11 apps only ask for UTF8_STRING.
        let kind = if kind == TEXT { "UTF8_STRING" } else { kind };
        run(
            "xclip",
            &["-selection", "clipboard", "-i", "-t", kind],
            Some(data),
        )?
    };
    ensure!(output.ok, "the clipboard refused the text");
    Ok(())
}

fn clear() {
    let _ = if is_wayland() {
        run("wl-copy", &["--clear"], Some(b""))
    } else {
        run(
            "xclip",
            &["-selection", "clipboard", "-i", "/dev/null"],
            Some(b""),
        )
    };
}

/// What was in the clipboard, while a dictation takes its place.
struct Lent {
    before: Option<Item>,
    ours: String,
}

#[derive(Default)]
pub struct Paster {
    lent: Mutex<Option<Lent>>,
    keyboard: Keyboard,
}

impl Paster {
    /// Puts the text in the clipboard. True when what was there can come back.
    fn lend(&self, text: &str) -> Result<bool> {
        let mut lent = self.lent.lock();
        let before = match lent.take() {
            // Two dictations in a row: what must come back is what was there before the first.
            Some(first) if is_there(&first.ours) => Ok(first.before),
            _ => read(),
        };
        write(TEXT, text.as_bytes())?;
        let Ok(before) = before else {
            return Ok(false);
        };
        *lent = Some(Lent {
            before,
            ours: text.to_owned(),
        });
        Ok(true)
    }

    fn give_back(&self, text: &str) {
        let mut lent = self.lent.lock();
        let Some(mine) = lent.take_if(|lent| lent.ours == text) else {
            return;
        };
        if !is_there(text) {
            return; // the person copied something else since, and it stays
        }
        match mine.before {
            Some((kind, data)) => {
                if write(&kind, &data).is_err() {
                    crate::log::note("the clipboard could not be given back");
                }
            }
            None => clear(),
        }
    }
}

fn is_there(text: &str) -> bool {
    let kind = if is_wayland() { TEXT } else { "UTF8_STRING" };
    read_as(kind).is_ok_and(|now| now == text.as_bytes())
}

/// Puts a text in the clipboard, to stay.
pub fn copy(text: &str) -> Result<()> {
    write(TEXT, text.as_bytes())
}

/// Pastes a text in the app that `in_front` puts in front. After an error, copy the text: the
/// person can paste it. `_is_there`: only macOS waits for keys to go up, and must look again.
pub fn paste(
    paster: &Arc<Paster>,
    text: &str,
    settings: &Settings,
    in_front: impl FnOnce() -> bool,
    _is_there: impl Fn() -> bool,
) -> Result<()> {
    let lent = if settings.restore_clipboard {
        paster.lend(text)?
    } else {
        copy(text)?;
        false
    };
    ensure!(in_front(), "the app did not come back in front");
    press_v(&paster.keyboard, settings.paste_shifted)?;
    if lent {
        let (paster, text) = (paster.clone(), text.to_owned());
        std::thread::spawn(move || {
            std::thread::sleep(TIME_TO_READ);
            paster.give_back(&text);
        });
    }
    Ok(())
}

/// Nothing to look for: `xdotool`, `wtype` and the portal find the V by its name, on any layout.
pub fn find_v(_app: &tauri::AppHandle) {}

/// The terminals take Ctrl+Shift+V: for them, Ctrl+V is another order. `None`: this one has no key
/// to paste the clipboard. `shifted`: what the person chose, for a desktop that hides the app.
fn is_shifted(app: Option<&App>, shifted: bool) -> Option<bool> {
    match app {
        Some(app) if [":xterm", ":urxvt"].iter().any(|end| app.id.ends_with(end)) => None,
        Some(app) => Some(is_terminal(app)),
        None => Some(shifted),
    }
}

fn press_v(keyboard: &Keyboard, shifted: bool) -> Result<()> {
    let app = front_app::front();
    let Some(shifted) = is_shifted(app.as_ref(), shifted) else {
        bail!("this terminal does not paste with a key");
    };
    if !is_wayland() {
        let keys = if shifted { "ctrl+shift+v" } else { "ctrl+v" };
        let output = run("xdotool", &["key", "--clearmodifiers", keys], None)?;
        ensure!(output.ok, "xdotool could not press the keys");
        return Ok(());
    }
    // wtype fails at once where the desktop does not let it type: GNOME and KDE.
    let keys: &[&str] = if shifted {
        &[
            "-M", "ctrl", "-M", "shift", "v", "-m", "shift", "-m", "ctrl",
        ]
    } else {
        &["-M", "ctrl", "v", "-m", "ctrl"]
    };
    if run("wtype", keys, None).is_ok_and(|output| output.ok) {
        return Ok(());
    }
    let keys: &[Press] = if shifted {
        &CONTROL_SHIFT_V
    } else {
        &CONTROL_V
    };
    keyboard.press(keys)
}

/// Return, alone, if `is_there` says that the app is still in front.
pub fn press_enter(paster: &Paster, is_there: impl Fn() -> bool) -> Result<()> {
    ensure!(is_there(), "another app is in front");
    if !is_wayland() {
        let output = run("xdotool", &["key", "--clearmodifiers", "Return"], None)?;
        ensure!(output.ok, "xdotool could not press the key");
        return Ok(());
    }
    if run("wtype", &["-k", "Return"], None).is_ok_and(|output| output.ok) {
        return Ok(());
    }
    paster.keyboard.press(&RETURN)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_and_pictures_come_before_their_text() {
        let form = |kinds: &[&str]| best_form(kinds).unwrap();
        assert_eq!(
            form(&["TARGETS", "UTF8_STRING"]).as_deref(),
            Some("UTF8_STRING")
        );
        assert_eq!(
            form(&["text/html", TEXT, "image/png"]).as_deref(),
            Some("image/png")
        );
        assert_eq!(
            form(&[TEXT, "text/uri-list"]).as_deref(),
            Some("text/uri-list")
        );
        assert_eq!(form(&["application/x-other"]), None);
    }

    #[test]
    fn a_terminal_has_its_own_keys() {
        let keys = |id: &str, shifted| {
            let app = App {
                id: id.into(),
                name: String::new(),
            };
            is_shifted(Some(&app), shifted)
        };
        assert_eq!(keys("1:gnome-terminal-", false), Some(true));
        assert_eq!(keys("1:firefox", true), Some(false));
        assert_eq!(keys("1:xterm", false), None);
        assert_eq!(is_shifted(None, true), Some(true));
        assert_eq!(is_shifted(None, false), Some(false));
    }

    /// Only on a screen made for the tests, with `xvfb-run`: see LINUX.md.
    #[test]
    #[ignore = "writes in the clipboard of the X11 screen"]
    fn x11_gives_back_what_was_copied() {
        assert!(!is_wayland(), "not on the screen of a person");
        copy("déjà là").unwrap();
        let paster = Paster::default();
        assert!(paster.lend("One.").unwrap());
        assert!(is_there("One."));
        assert!(paster.lend("Two.").unwrap());
        paster.give_back("One."); // too late: the second is being pasted
        assert!(is_there("Two."));
        paster.give_back("Two.");
        assert!(is_there("déjà là"));

        assert!(paster.lend("Three.").unwrap());
        copy("copied since").unwrap();
        paster.give_back("Three.");
        assert!(is_there("copied since"));
    }

    #[test]
    fn a_password_is_never_read() {
        assert!(best_form(&["x-kde-passwordManagerHint", TEXT]).is_err());
    }
}
