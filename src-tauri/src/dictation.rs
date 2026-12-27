//! One dictation, from the key to the text at the cursor.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager};

use crate::audio::recorder::{Control, Recorder, Recording};
use crate::cleanup::{self, ollama, Reach};
use crate::events::{self, Phase};
use crate::failure::{Failure, KeysDown};
use crate::front_app::{self, App};
use crate::history::Entry;
use crate::last::{self, Last};
use crate::log::note;
use crate::service::{self, Service};
use crate::settings::{Cleanup, Engine, Settings};
use crate::state::AppState;
use crate::text::silence::said_nothing;
use crate::transcription::ahead::{self, Ahead};
use crate::transcription::{local, models, Heard};
use crate::{hotkey, paste, permissions, windows};

/// What started a dictation.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum By {
    /// A key that is still down: its release ends the recording.
    Holding,
    /// A key that was pressed.
    Key,
    /// A click in our own windows, which can bring them in front.
    Click,
}

/// Starts to listen, unless a dictation already listens. One that is over is still being written:
/// the next words do not wait for it.
pub fn start(app: &AppHandle, by: By) {
    let control = Arc::new(Control::default());
    control.held.store(by == By::Holding, Ordering::Release);
    {
        let state = app.state::<AppState>();
        let mut session = state.session.lock();
        if session.as_ref().is_some_and(|running| !running.is_over()) {
            return;
        }
        *session = Some(control.clone());
    }
    let app = app.clone();
    thread::spawn(move || {
        let _end = End(&app, &control);
        let started = Instant::now();
        if let Err(failure) = run(&app, &control, by) {
            note(&failure.logged);
            // fn and an arrow, not a dictation: nothing to say.
            let with_fn = by == By::Holding
                && app.state::<AppState>().settings.lock().hold_key == hotkey::FN
                && front_app::touched_since(started);
            if !(with_fn && NOTHING_SAID.contains(&failure.logged.as_str())) {
                events::notice(&app, &failure.shown);
            }
        }
    });
}

/// How the failures of a recording without a word are logged, here and in `recorder.rs`.
const NOTHING_SAID: &[&str] = &[
    NO_WORDS,
    "every microphone was silent",
    "recording too short",
];
const NO_WORDS: &str = "no words heard";

/// However a dictation ends, even with a bug, the next one can start.
struct End<'a>(&'a AppHandle, &'a Arc<Control>);

impl Drop for End<'_> {
    fn drop(&mut self) {
        if thread::panicking() {
            note("a dictation stopped on a bug");
            events::notice(self.0, "Something went wrong. Please try again.");
        }
        let state = self.0.state::<AppState>();
        // The next one can already listen: then Escape, the place and the bar are its own.
        let is_last = is_in(&state.session.lock(), self.1);
        if is_last {
            hotkey::take_escape(self.0, false); // before the next one can start and take it
            let mut session = state.session.lock();
            if is_in(&session, self.1) {
                *session = None;
                events::phase(self.0, Phase::Idle);
            }
        }
        state.whisper.unload_when_unused();
        local::give_memory_back();
    }
}

fn is_in(session: &Option<Arc<Control>>, mine: &Arc<Control>) -> bool {
    session.as_ref().is_some_and(|last| Arc::ptr_eq(last, mine))
}

/// Starts, or stops and writes.
pub fn toggle(app: &AppHandle, by: By) {
    if is_listening(app) {
        stop(app);
    } else {
        start(app, by);
    }
}

/// Stops to listen, and writes what was said.
pub fn stop(app: &AppHandle) {
    with_session(app, |control| control.stop.store(true, Ordering::Release));
}

/// The key is up. A recording that another key or a click started goes on.
pub fn release(app: &AppHandle) {
    with_session(app, |control| {
        if control.held.load(Ordering::Acquire) {
            control.stop.store(true, Ordering::Release);
        }
    });
}

/// Goes on without the key: from now on, a silence or a press ends the recording.
pub fn let_go(app: &AppHandle) {
    with_session(app, |control| control.held.store(false, Ordering::Release));
    events::hands_free(app);
}

/// The key was only touched. Forgets the recording.
pub fn cancel_held(app: &AppHandle) {
    with_session(app, |control| {
        if control.held.load(Ordering::Acquire) {
            control.cancel.store(true, Ordering::Release);
        }
    });
}

/// Forgets the dictation, even while its text is being prepared.
pub fn cancel(app: &AppHandle) {
    with_session(app, |control| control.cancel.store(true, Ordering::Release));
}

/// False too when a dictation is over but still being written.
pub fn is_listening(app: &AppHandle) -> bool {
    let state = app.state::<AppState>();
    let session = state.session.lock();
    session.as_ref().is_some_and(|control| !control.is_over())
}

fn with_session(app: &AppHandle, change: impl FnOnce(&Control)) {
    if let Some(control) = app.state::<AppState>().session.lock().as_ref() {
        change(control);
    }
}

fn run(app: &AppHandle, control: &Control, by: By) -> Result<(), Failure> {
    let state = app.state::<AppState>();
    // First of all: showing the bar or a question of macOS can change the app in front.
    let target = match by {
        By::Click => state.front_apps.last_other(),
        By::Holding | By::Key => state.front_apps.now(),
    };
    let mut is_secret = permissions::password_field();
    let settings = state.settings.lock().clone();
    events::phase(app, Phase::Starting);
    // The bar answers the key at once. It waits for the main thread, and the microphone does not
    // wait for it: the person already talks.
    let bar = app.clone();
    thread::spawn(move || windows::show_pill(&bar));
    let started = Instant::now();
    let opened = open(&state, &settings);
    let open_ms = started.elapsed().as_millis();
    paste::find_v(app);
    let (recorder, mut ahead) = opened?;
    hotkey::take_escape(app, true);
    events::phase(app, Phase::Listening);
    let recording = recorder.listen(
        control,
        |level| events::level(app, level),
        |all, is_kept| {
            // Four times a second. Behind the lock screen, the microphone does not stay open.
            #[cfg(target_os = "macos")]
            if !hotkey::is_here() {
                control.leave();
            }
            if let Some(ahead) = &mut ahead {
                ahead.hear(all, is_kept);
            }
        },
    );
    control.stop.store(true, Ordering::Release); // a silence can end it too: `is_listening`
    if control.cancel.load(Ordering::Acquire) {
        return Ok(());
    }

    let ended = Instant::now();
    if let Some(problem) = recording.problem {
        events::notice(app, &format!("{problem} What was heard before is written."));
    }
    events::phase(app, Phase::Writing);
    // One text at a time, in the order they were said.
    let _turn = state.writing.lock();
    let heard = hear(&state, &settings, &recording, ahead);
    drop(recording);
    // Before anything else: neither a problem nor a clean-up matters any more.
    if control.cancel.load(Ordering::Acquire) {
        return Ok(());
    }
    let (heard, problem) = heard?;
    if let Some(problem) = problem {
        events::notice(app, &problem);
    }
    let heard_ms = ended.elapsed().as_millis();
    let no_words = || {
        Failure::new(
            "No words were heard. Try again, or check the microphone in Settings.",
            NO_WORDS,
        )
    };
    if heard.text.is_empty() {
        return Err(no_words());
    }
    let reach = Reach {
        service: &state.service,
        ollama: &state.ollama,
        ollama_url: ollama::URL,
        keys: state.keys.as_ref(),
    };
    let language = heard.language.as_deref();
    let (said, enter) = if settings.say_enter && settings.paste {
        cleanup::take_enter(&heard.text)
    } else {
        (heard.text.as_str(), false)
    };
    let (text, problem) = if said.is_empty() {
        (String::new(), None) // "press enter", and nothing else
    } else {
        cleanup::clean(&reach, &settings, said, language, target.as_ref())
    };
    if control.cancel.load(Ordering::Acquire) {
        return Ok(());
    }
    if let Some(problem) = problem {
        note(&problem.logged);
        events::notice(app, &problem.shown);
    }
    // Only "um": pasting nothing could erase what is selected. "À la ligne" alone is a new line.
    if text.trim_matches(' ').is_empty() && !enter {
        return Err(no_words());
    }
    let cleaned_ms = ended.elapsed().as_millis();
    let written = write(&state, &settings, &text, enter, target.as_ref(), is_secret);
    // Times only, never a word: see log.rs.
    note(format!(
        "timing: microphone {open_ms} ms, words {heard_ms} ms, clean-up {} ms, paste {} ms, total {} ms",
        cleaned_ms - heard_ms,
        ended.elapsed().as_millis() - cleaned_ms,
        ended.elapsed().as_millis(),
    ));
    is_secret |= permissions::password_field();
    if text.is_empty() {
        return written; // only Return: the last text is still the one before
    }
    let goes_on = settings.paste && written.is_ok() && !enter;
    let pasted = target.as_ref().filter(|_| goes_on);
    *state.last.lock() = (!is_secret).then(|| Last {
        text: text.clone(),
        pasted: pasted.map(|app| (app.id.clone(), Instant::now())),
    });

    let entry = Entry {
        timestamp: crate::storage::now().as_secs(),
        raw: heard.text,
        cleaned: text,
        app_name: target.map(|app| app.name),
        total_ms: Some(ended.elapsed().as_millis() as u64),
    };
    // A password does not stay in a file.
    if settings.keep_history && !is_secret {
        if let Err(error) = state.history.add(entry.clone()) {
            note(format!("history: {error}"));
        }
        events::dictation(app, &entry);
    }
    written
}

/// Opens the microphone, and prepares what is needed after it. Fails before the person talks for
/// nothing.
fn open(state: &AppState, settings: &Settings) -> Result<(Recorder, Option<Ahead>), Failure> {
    let path = state.store.models().join(&settings.model);
    match settings.engine {
        Engine::Cloud => {
            Service::open(&state.service, &settings.cloud.url, state.keys.as_ref())?;
        }
        Engine::Local if !path.exists() => return Err(local::no_model()),
        Engine::Local => {}
    }
    permissions::need_microphone()?;
    // First of all, so that the first word is there.
    let recorder = Recorder::open(settings.microphone.as_deref())?;
    if settings.cleanup == Cleanup::Ollama {
        let (client, model) = (state.ollama.clone(), settings.ollama_model.clone());
        // A problem comes back when there is a text to correct.
        thread::spawn(move || ollama::warm_up(&client, ollama::URL, &model));
    }
    let ahead = (settings.engine == Engine::Local).then(|| {
        let hint = local::hint(&settings.words);
        Ahead::start(state.whisper.clone(), path, chosen(settings), hint)
    });
    Ok((recorder, ahead))
}

/// The language of the settings. `None`: Whisper finds it.
fn chosen(settings: &Settings) -> Option<String> {
    Some(settings.language.clone()).filter(|language| language != "auto")
}

/// A service that is slower than this loses its turn, when Whisper can do it here.
const SERVICE_PATIENCE: Duration = Duration::from_secs(20);

/// The words of a recording, empty when there are none, and something to tell the person.
fn hear(
    state: &AppState,
    settings: &Settings,
    recording: &Recording,
    ahead: Option<Ahead>,
) -> Result<(Heard, Option<String>), Failure> {
    let path = state.store.models().join(&settings.model);
    let chosen = chosen(settings);
    let ready = ahead.map(Ahead::finish).unwrap_or_default();
    let rest = match recording.sound(ready.samples) {
        Ok(rest) => Some(rest),
        Err(_) if !ready.text.is_empty() => None, // a silence after the last piece
        Err(failure) => return Err(failure),
    };
    let here = |ready, rest| {
        let model = state.whisper.load(&path)?;
        let hint = local::hint(&settings.words);
        let (heard, failure) = ahead::complete(&model, ready, rest, chosen.as_deref(), &hint)?;
        let told = failure.map(|failure| {
            note(&failure.logged);
            "The end could not be read. What was heard before is written.".to_owned()
        });
        Ok((heard, told))
    };
    let (Engine::Cloud, Some(sound)) = (settings.engine, &rest) else {
        return here(ready, rest.as_ref());
    };
    let is_here = models::is_whole(&path);
    let patience = if is_here {
        SERVICE_PATIENCE
    } else {
        service::PATIENCE
    };
    let service = Service::open(&state.service, &settings.cloud.url, state.keys.as_ref())?;
    let model = &settings.cloud.speech_model;
    match service.transcribe(model, &sound.samples, chosen.as_deref(), patience) {
        Ok(text) if said_nothing(&text, sound.voiced_ms) => Ok((Heard::default(), None)),
        Ok(text) => Ok((
            Heard {
                text,
                language: chosen,
            },
            None,
        )),
        // What was said is not lost with the network.
        Err(failure) if is_here => {
            note(&failure.logged);
            let told = format!("{} Whisper wrote this on your Mac.", failure.shown);
            let (heard, _) = here(ready, rest.as_ref()).map_err(|_: Failure| failure)?;
            Ok((heard, Some(told)))
        }
        Err(failure) => Err(failure),
    }
}

/// Writes the last text again, at the cursor: the app did not take it, or it went elsewhere.
pub fn again(app: &AppHandle) {
    paste::find_v(app);
    with_last(app, |app, settings, text| {
        let state = app.state::<AppState>();
        let target = state.front_apps.now();
        write(&state, settings, text, false, target.as_ref(), false)
    });
}

pub fn copy_last(app: &AppHandle) {
    with_last(app, |app, _, text| {
        paste::copy(text)
            .map_err(|error| Failure::new("Could not copy the text.", format!("copy: {error}")))?;
        events::notice(app, "The last dictation is copied.");
        Ok(())
    });
}

fn with_last(
    app: &AppHandle,
    action: impl FnOnce(&AppHandle, &Settings, &str) -> Result<(), Failure> + Send + 'static,
) {
    let app = app.clone();
    thread::spawn(move || {
        let state = app.state::<AppState>();
        let settings = state.settings.lock().clone();
        // A text that is being written is the last one.
        let _turn = state.writing.lock();
        let text = last::text(state.last.lock().as_ref(), &settings, || {
            state.history.all()
        });
        let done = match text {
            Some(text) => action(&app, &settings, &text),
            None => Err(Failure::new(
                "There is no dictation to write again.",
                "no last text",
            )),
        };
        if let Err(failure) = done {
            note(&failure.logged);
            events::notice(&app, &failure.shown);
        }
    });
}

/// An app reads the clipboard a little after Command V. Return must not come before.
const BEFORE_ENTER: Duration = Duration::from_millis(200);

/// At the cursor, or in the clipboard. After an error, the text is in the clipboard, or in the
/// history: see `is_to_copy`. `enter`: then presses Return. `is_secret`: the history does not get it.
fn write(
    state: &AppState,
    settings: &Settings,
    text: &str,
    enter: bool,
    target: Option<&App>,
    is_secret: bool,
) -> Result<(), Failure> {
    let is_kept = || settings.keep_history && !is_secret && !permissions::password_field();
    let copied = || {
        paste::copy(text).map_err(|error| {
            let kept = if is_kept() {
                " It is in the history."
            } else {
                ""
            };
            Failure::new(
                format!("Could not copy the text.{kept}"),
                format!("copy: {error}"),
            )
        })
    };
    if !settings.paste {
        return copied();
    }
    if !permissions::accessibility(false) {
        copied()?;
        return Err(Failure::new(
            format!(
                "The text is copied: press Command V. To paste it for you, GHZ Voice needs “{}”.",
                permissions::control_page()
            ),
            "accessibility refused",
        ));
    }
    if text.is_empty() {
        return press_enter(state, target);
    }
    let spaced = match state.last.lock().as_ref() {
        Some(last) => last.followed_by(text, target),
        None => text.to_owned(),
    };
    let in_front = || front_app::bring_back(target);
    let is_there = || is_in_front(state, target);
    if let Err(error) = paste::paste(&state.paster, &spaced, settings, in_front, is_there) {
        let logged = format!("paste: {error}");
        if !is_to_copy(&error, settings, is_kept()) {
            return Err(Failure::new(
                "Shift, Control or Option stayed down, so the text was not pasted. It is in the history.",
                logged,
            ));
        }
        copied()?;
        return Err(Failure::new(
            "The text is copied, but it could not be pasted.",
            logged,
        ));
    }
    if enter {
        thread::sleep(BEFORE_ENTER);
        press_enter(state, target)?;
    }
    Ok(())
}

/// After a paste that failed: the words are never lost. A paste that did not even begin leaves the
/// clipboard to the person, when the text is somewhere else.
fn is_to_copy(error: &anyhow::Error, settings: &Settings, is_kept: bool) -> bool {
    !(error.is::<KeysDown>() && settings.restore_clipboard && is_kept)
}

fn press_enter(state: &AppState, target: Option<&App>) -> Result<(), Failure> {
    // Somebody can have changed the app in between: Return could then say yes to anything.
    paste::press_enter(&state.paster, || is_in_front(state, target))
        .map_err(|error| Failure::new("Return could not be pressed.", format!("return: {error}")))
}

/// The app is in front now. Without an app, the text goes where the cursor is.
fn is_in_front(state: &AppState, target: Option<&App>) -> bool {
    target.is_none() || state.front_apps.now().as_ref() == target
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_paste_that_did_not_begin_takes_the_clipboard_only_to_save_the_words() {
        let mine = Settings::default();
        let keys = anyhow::Error::from(KeysDown);
        assert!(!is_to_copy(&keys, &mine, true));
        assert!(is_to_copy(&keys, &mine, false), "a password, or no history");
        let other = anyhow::anyhow!("another app came in front");
        assert!(is_to_copy(&other, &mine, true), "to paste it by hand");
        let free = Settings {
            restore_clipboard: false,
            ..mine
        };
        assert!(is_to_copy(&keys, &free, true));
    }

    #[test]
    fn a_dictation_that_ends_leaves_the_place_of_the_next_one() {
        let (first, second) = (Arc::new(Control::default()), Arc::new(Control::default()));
        assert!(is_in(&Some(first.clone()), &first));
        assert!(!is_in(&Some(second), &first));
        assert!(!is_in(&None, &first));
    }
}
