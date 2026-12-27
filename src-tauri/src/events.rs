//! What the windows are told. `src/lib/backend.js` listens to each of these.

use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::history::Entry;
use crate::settings::Settings;

/// Where a dictation is.
#[derive(Serialize, Clone, Copy, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Idle,
    /// The microphone opens. It does not hear yet.
    Starting,
    Listening,
    Writing,
}

#[derive(Serialize, Clone)]
struct Progress<'a> {
    file: &'a str,
    arrived: u64,
    /// The file is there and it is the right one.
    done: bool,
    /// Why it is not there.
    problem: Option<&'a str>,
}

fn emit(app: &AppHandle, event: &str, payload: impl Serialize + Clone) {
    let _ = app.emit(event, payload); // a window that is closing hears nothing: no matter
}

pub fn phase(app: &AppHandle, phase: Phase) {
    emit(app, "phase", phase);
}

/// How loud the voice is, from 0 to 1.
pub fn level(app: &AppHandle, level: f32) {
    emit(app, "level", level);
}

/// The recording goes on without the key.
pub fn hands_free(app: &AppHandle) {
    emit(app, "hands-free", ());
}

/// Something to read, in plain words.
pub fn notice(app: &AppHandle, text: &str) {
    emit(app, "notice", text);
}

/// The button that was pressed while the settings wait for one: "mouse5".
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn mouse_button(app: &AppHandle, name: &str) {
    emit(app, "mouse-button", name);
}

pub fn dictation(app: &AppHandle, entry: &Entry) {
    emit(app, "dictation", entry);
}

pub fn settings(app: &AppHandle, settings: &Settings) {
    emit(app, "settings", settings);
}

pub fn download(app: &AppHandle, file: &str, arrived: u64) {
    emit(
        app,
        "download",
        Progress {
            file,
            arrived,
            done: false,
            problem: None,
        },
    );
}

pub fn download_end(app: &AppHandle, file: &str, problem: Option<&str>) {
    let done = problem.is_none();
    emit(
        app,
        "download",
        Progress {
            file,
            arrived: 0,
            done,
            problem,
        },
    );
}
