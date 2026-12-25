//! Wayland: the two things that only the desktop can give, through its portal. The person says yes
//! in a window of the desktop, not of this app.
//!
//! - GlobalShortcuts: https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.GlobalShortcuts.html
//! - RemoteDesktop, only for Ctrl+V and Return: https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.RemoteDesktop.html

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, ensure, Result};
use parking_lot::Mutex;
use zbus::blocking::{connection, Connection, MessageIterator};
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};
use zbus::MatchRule;

use crate::log::note;
use crate::storage::{write_atomic, Store};

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const SHORTCUTS: &str = "org.freedesktop.portal.GlobalShortcuts";
const REMOTE: &str = "org.freedesktop.portal.RemoteDesktop";
/// The name of our .desktop file, without its end.
const APP_ID: &str = "com.ghz.voice";

/// A saved permission comes back in less time. A question to the person takes longer.
const SAVED_PERMISSION: Duration = Duration::from_secs(3);

/// The desktop starts its portal at the first call, which can be slow just after the login.
const SLOW_START: Duration = Duration::from_secs(30);
/// Longer than this for one key: the portal is stuck, and the text is better copied.
const STUCK: Duration = Duration::from_secs(5);
/// A question without an answer for this long is lost: the next paste asks again.
const LOST_QUESTION: Duration = Duration::from_secs(120);

/// The person said no in the window of the desktop.
#[derive(Debug)]
struct Refused;

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("the person said no")
    }
}

impl std::error::Error for Refused {}

type Options<'a> = HashMap<&'a str, Value<'a>>;
type Results = HashMap<String, OwnedValue>;

struct Portal(Connection);

impl Portal {
    /// No call waits longer than `patience`. Only the answers of the person have no limit here.
    fn open(patience: Duration) -> Result<Self> {
        let bus = connection::Builder::session()?.method_timeout(patience);
        let portal = Self(bus.build()?);
        // Tells the desktop who asks. Portals older than this call find it alone, or not at all.
        let _ = portal.0.call_method(
            Some(PORTAL),
            PATH,
            Some("org.freedesktop.host.portal.Registry"),
            "Register",
            &(APP_ID, Options::new()),
        );
        Ok(portal)
    }

    /// Calls a method that answers later, with a signal: listens first, then calls. `body` gets
    /// the name that the request must carry.
    fn ask<B>(
        &self,
        interface: &str,
        method: &str,
        body: impl FnOnce(String) -> B,
    ) -> Result<Results>
    where
        B: serde::Serialize + zbus::zvariant::DynamicType,
    {
        let me = self.0.unique_name().ok_or_else(|| anyhow!("no bus name"))?;
        let token = token();
        let path = request_path(me.as_str(), &token);
        let rule = MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface("org.freedesktop.portal.Request")?
            .member("Response")?
            .path(path.as_str())?
            .build();
        let mut answers = MessageIterator::for_match_rule(rule, &self.0, Some(4))?;
        self.0
            .call_method(Some(PORTAL), PATH, Some(interface), method, &body(token))?;
        let answer = answers.next().ok_or_else(|| anyhow!("the bus is gone"))??;
        let body = answer.body();
        let (refused, results): (u32, Results) = body.deserialize()?;
        match refused {
            0 => Ok(results),
            1 => Err(Refused.into()),
            _ => bail!("{method}: no ({refused})"),
        }
    }

    fn session(&self, interface: &str) -> Result<OwnedObjectPath> {
        let results = self.ask(interface, "CreateSession", |request| {
            let options = Options::from([
                ("handle_token", Value::from(request)),
                ("session_handle_token", Value::from(token())),
            ]);
            (options,)
        })?;
        let session = text(&results, "session_handle").ok_or_else(|| anyhow!("no session"))?;
        Ok(ObjectPath::try_from(session)?.into())
    }
}

/// A name that no other request of this app has.
fn token() -> String {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    format!("ghz_voice_{}", NEXT.fetch_add(1, Ordering::Relaxed))
}

/// Where the answer comes: this form is fixed by the portal.
fn request_path(bus_name: &str, token: &str) -> String {
    let sender = bus_name.trim_start_matches(':').replace('.', "_");
    format!("{PATH}/request/{sender}/{token}")
}

fn text(results: &Results, name: &str) -> Option<String> {
    match &**results.get(name)? {
        Value::Str(text) => Some(text.to_string()),
        _ => None,
    }
}

// --- The shortcuts

/// Asks for the shortcuts, then calls `changed` with the name of one and whether its key is down.
/// `shortcuts`: the name, what the desktop shows, and the keys to propose. Returns only with a
/// problem, so it needs its own thread.
pub fn watch_shortcuts(
    shortcuts: &[(&str, &str, &String)],
    changed: impl Fn(&str, bool),
) -> Result<()> {
    let portal = Portal::open(SLOW_START)?;
    let session = portal.session(SHORTCUTS)?;
    let rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface(SHORTCUTS)?
        .path(PATH)?
        .build();
    let signals = MessageIterator::for_match_rule(rule, &portal.0, Some(64))?;
    portal.ask(SHORTCUTS, "BindShortcuts", |request| {
        let asked = shortcuts.iter().map(|(id, description, keys)| {
            let mut options = Options::from([("description", Value::from(*description))]);
            if let Some(trigger) = trigger(keys) {
                options.insert("preferred_trigger", Value::from(trigger));
            }
            (*id, options)
        });
        let asked: Vec<_> = asked.collect();
        let options = Options::from([("handle_token", Value::from(request))]);
        (session.clone(), asked, "", options)
    })?;
    for signal in signals {
        let signal = signal?;
        let header = signal.header();
        let is_down = match header.member().map(|name| name.as_str()) {
            Some("Activated") => true,
            Some("Deactivated") => false,
            _ => continue,
        };
        let body = signal.body();
        let (of, id, _time, _options): (OwnedObjectPath, String, u64, Results) =
            body.deserialize()?;
        if of == session {
            changed(&id, is_down);
        }
    }
    bail!("the bus is gone")
}

/// "ctrl+alt+d" as the desktops write it: "CTRL+ALT+d". `None`: the person chooses the keys.
fn trigger(keys: &str) -> Option<String> {
    let parts: Vec<&str> = keys.split('+').map(str::trim).collect();
    let (key, modifiers) = parts.split_last()?;
    let mut written = Vec::new();
    for modifier in modifiers {
        written.push(match modifier.to_lowercase().as_str() {
            "ctrl" | "control" => "CTRL".to_owned(),
            "alt" | "option" => "ALT".to_owned(),
            "shift" => "SHIFT".to_owned(),
            "cmd" | "command" | "super" => "LOGO".to_owned(),
            _ => return None,
        });
    }
    let key = key.to_lowercase();
    let key = key
        .strip_prefix("key")
        .filter(|k| k.len() == 1)
        .unwrap_or(&key);
    let is_f = key.len() > 1 && key.bytes().skip(1).all(|b| b.is_ascii_digit());
    written.push(match key {
        "space" | "period" | "comma" => key.to_owned(),
        _ if key.starts_with('f') && is_f => key.to_uppercase(),
        _ if key.len() == 1 && key.bytes().all(|b| b.is_ascii_alphanumeric()) => key.to_owned(),
        _ => return None,
    });
    Some(written.join("+"))
}

// --- Ctrl+V and Return

/// X11 keysyms, which do not depend on the layout, and whether each key goes down.
pub type Press = (i32, u32);
const CONTROL: i32 = 0xffe3;
const SHIFT: i32 = 0xffe1;
const V: i32 = 0x76;
pub const CONTROL_V: [Press; 4] = [(CONTROL, 1), (V, 1), (V, 0), (CONTROL, 0)];
pub const CONTROL_SHIFT_V: [Press; 6] = [
    (CONTROL, 1),
    (SHIFT, 1),
    (V, 1),
    (V, 0),
    (SHIFT, 0),
    (CONTROL, 0),
];
pub const RETURN: [Press; 2] = [(0xff0d, 1), (0xff0d, 0)];

/// A keyboard lent by the desktop. The permission is asked at the first paste, then kept.
#[derive(Default)]
pub struct Keyboard(Arc<Mutex<State>>);

#[derive(Default)]
enum State {
    #[default]
    None,
    Asking(Instant),
    Ready(Portal, OwnedObjectPath),
    /// Asking again at each dictation would be a nuisance: not before the app restarts.
    Refused,
}

impl Keyboard {
    /// Does not wait for the answer of the person: the text would arrive in the wrong place.
    pub fn press(&self, keys: &[Press]) -> Result<()> {
        if self.try_press(keys)? {
            return Ok(());
        }
        let (tell, told) = mpsc::channel();
        {
            let mut state = self.0.lock();
            match &*state {
                State::Refused => bail!("the person refused the keyboard"),
                State::Asking(since) if since.elapsed() < LOST_QUESTION => {
                    bail!("waiting for the permission")
                }
                _ => {}
            }
            *state = State::Asking(Instant::now());
        }
        let state = self.0.clone();
        thread::spawn(move || {
            let answer = ask_keyboard();
            if let Err(error) = &answer {
                note(format!("keyboard: {error}"));
            }
            {
                let mut state = state.lock();
                match answer {
                    Ok((portal, session)) => *state = State::Ready(portal, session),
                    // A later question was answered: this one does not count any more.
                    Err(_) if matches!(*state, State::Ready(..)) => {}
                    Err(error) if error.is::<Refused>() => *state = State::Refused,
                    Err(_) => *state = State::None,
                }
            }
            let _ = tell.send(());
        });
        let _ = told.recv_timeout(SAVED_PERMISSION);
        ensure!(
            self.try_press(keys)?,
            "the desktop did not lend its keyboard"
        );
        Ok(())
    }

    /// False without a session.
    fn try_press(&self, keys: &[Press]) -> Result<bool> {
        let mut state = self.0.lock();
        let State::Ready(portal, session) = &*state else {
            return Ok(false);
        };
        for (at, (key, down)) in keys.iter().enumerate() {
            let sent = portal.0.call_method(
                Some(PORTAL),
                PATH,
                Some(REMOTE),
                "NotifyKeyboardKeysym",
                &(session, Options::new(), key, down),
            );
            if let Err(error) = sent {
                *state = State::None; // the desktop ended the session: ask again
                if at == 0 {
                    return Ok(false);
                }
                bail!("keyboard: {error}");
            }
        }
        Ok(true)
    }
}

fn ask_keyboard() -> Result<(Portal, OwnedObjectPath)> {
    let saved = Store::of_this_user().dir().join("paste-permission");
    let portal = Portal::open(STUCK)?;
    let session = portal.session(REMOTE)?;
    portal.ask(REMOTE, "SelectDevices", |request| {
        let mut options = Options::from([
            ("handle_token", Value::from(request)),
            ("types", Value::from(1u32)),        // the keyboard alone
            ("persist_mode", Value::from(2u32)), // until the person takes it back
        ]);
        if let Ok(token) = std::fs::read_to_string(&saved) {
            options.insert("restore_token", Value::from(token));
        }
        (session.clone(), options)
    })?;
    let results = portal.ask(REMOTE, "Start", |request| {
        let options = Options::from([("handle_token", Value::from(request))]);
        (session.clone(), "", options)
    })?;
    // Each one works once: the next is in this answer.
    if let Some(token) = text(&results, "restore_token") {
        if let Err(error) = write_atomic(&saved, token.as_bytes()) {
            note(format!("keyboard: the permission is not kept: {error}"));
        }
    }
    Ok((portal, session))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_answer_is_awaited_where_the_portal_sends_it() {
        assert_eq!(
            request_path(":1.42", "abc"),
            "/org/freedesktop/portal/desktop/request/1_42/abc"
        );
    }

    #[test]
    fn a_shortcut_is_written_as_the_desktops_write_it() {
        for (ours, theirs) in [
            ("ctrl+alt+d", Some("CTRL+ALT+d")),
            ("Ctrl+Alt+KeyG", Some("CTRL+ALT+g")),
            ("ctrl+alt+space", Some("CTRL+ALT+space")),
            ("super+shift+F5", Some("LOGO+SHIFT+F5")),
            ("f12", Some("F12")),
            ("fn", None),
            ("", None),
        ] {
            assert_eq!(trigger(ours).as_deref(), theirs, "{ours}");
        }
    }
}
