//! Sees the fn key, in any app. macOS has no shortcut for it: this looks at the changes of the
//! modifier keys, and at nothing else. It cannot see what is typed, and it changes nothing.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use core_foundation::base::TCFType;
use core_foundation::runloop::{
    kCFRunLoopCommonModes, kCFRunLoopDefaultMode, CFRunLoop, CFRunLoopRunResult,
};
use core_graphics::event::{
    CGEvent, CGEventFlags, CGEventTap, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement,
    CGEventType, EventField,
};
use tauri::{AppHandle, Manager};

use super::hands_free::{Action, SECOND_TAP};
use super::held::Held;
use super::places::KEYBOARD;
use crate::dictation::{self, By};
use crate::log::note;
use crate::state::AppState;
use crate::{paste, permissions};

extern "C" {
    fn CGEventTapEnable(tap: *const c_void, enable: bool);
    fn CGEventSourceFlagsState(state: i32) -> u64;
    fn CGEventSourceSecondsSinceLastEventType(state: i32, kind: u32) -> f64;
}

/// `kVK_Function`: the place of the fn key.
const FN_PLACE: i64 = 63;

/// How often the thread checks that no event was lost: often during a press, rarely otherwise.
///
/// These checks read what macOS shares with every app. They never ask it whether the watcher is
/// on (`CGEventTapIsEnabled`): each question leaves something in the kernel, and after some days
/// the whole Mac stops. See https://github.com/cjpais/Handy/issues/1827.
const CHECK_DOWN: Duration = Duration::from_millis(200);
const CHECK_UP: Duration = Duration::from_secs(2);

/// The keyboard itself, without an event.
fn is_down_now() -> bool {
    let flags = CGEventFlags::from_bits_truncate(unsafe { CGEventSourceFlagsState(KEYBOARD) });
    flags.contains(CGEventFlags::CGEventFlagSecondaryFn)
}

/// When a key other than a modifier went down for the last time. macOS gives a time, and not the
/// key.
fn last_key(now: Instant) -> Option<Instant> {
    const KEY_DOWN: u32 = 10;
    let ago = unsafe { CGEventSourceSecondsSinceLastEventType(KEYBOARD, KEY_DOWN) };
    now.checked_sub(Duration::try_from_secs_f64(ago).ok()?)
}

/// The thread that looks at the key.
pub struct FnKey {
    run_loop: CFRunLoop,
    stopping: Arc<AtomicBool>,
    held: Arc<Held>,
    thread: JoinHandle<()>,
}

impl FnKey {
    /// `None` when macOS refuses.
    pub fn watch(app: AppHandle) -> Option<Self> {
        let (tell, told) = mpsc::channel();
        let stopping = Arc::new(AtomicBool::new(false));
        let held = Arc::new(Held::default());
        let (stopping_inside, held_inside) = (stopping.clone(), held.clone());
        let thread = thread::spawn(move || {
            if run(app, &tell, &stopping_inside, &held_inside).is_none() {
                note("macOS refused to show the fn key");
            }
        });
        let run_loop = told.recv().ok()?;
        Some(Self {
            run_loop,
            stopping,
            held,
            thread,
        })
    }

    pub fn is_held(&self) -> bool {
        self.held.is_down()
    }

    /// False when macOS closed the door, for example after the permission was taken away.
    pub fn is_watching(&self) -> bool {
        !self.thread.is_finished()
    }

    pub fn stop(self) {
        // `run_loop.stop` is lost between two checks: the flag is not.
        self.stopping.store(true, Ordering::Release);
        self.run_loop.stop();
        let _ = self.thread.join();
    }
}

/// Runs until `FnKey::stop`. Tells its run loop once everything is in place.
fn run(
    app: AppHandle,
    tell: &mpsc::Sender<CFRunLoop>,
    stopping: &Arc<AtomicBool>,
    held: &Arc<Held>,
) -> Option<()> {
    let (held_inside, stopping_inside, app_inside) = (held.clone(), stopping.clone(), app.clone());
    // macOS turns this off after a sleep or when the Mac is very busy, and tells the callback. It
    // turns it on again, and needs its address for that.
    let port = Arc::new(AtomicUsize::new(0));
    let port_inside = port.clone();
    let tap = CGEventTap::new(
        CGEventTapLocation::HID,
        CGEventTapPlacement::HeadInsertEventTap,
        CGEventTapOptions::ListenOnly,
        vec![CGEventType::FlagsChanged],
        move |_, kind, event| {
            if matches!(
                kind,
                CGEventType::TapDisabledByTimeout | CGEventType::TapDisabledByUserInput
            ) {
                if !permissions::input_monitoring() {
                    // The person took the permission away. `guard.rs` waits for it to come back.
                    stopping_inside.store(true, Ordering::Release);
                    CFRunLoop::get_current().stop();
                    return None;
                }
                let port = port_inside.load(Ordering::Acquire);
                if port != 0 {
                    unsafe { CGEventTapEnable(port as *const c_void, true) };
                }
                // A press that came while it was off. The loop below finds a release.
                if is_down_now() && held_inside.event(true) {
                    changed(&app_inside, true);
                }
                return None;
            }
            // Nothing is logged here: this runs for each modifier key, in each app.
            let is_down = is_down_after(event, &held_inside, is_down_now);
            if held_inside.event(is_down) {
                changed(&app_inside, is_down);
            }
            None
        },
    )
    .ok()?;
    port.store(
        tap.mach_port.as_concrete_TypeRef() as usize,
        Ordering::Release,
    );
    let source = tap.mach_port.create_runloop_source(0).ok()?;
    let run_loop = CFRunLoop::get_current();
    unsafe { run_loop.add_source(&source, kCFRunLoopCommonModes) };
    tap.enable();
    tell.send(run_loop).ok()?;
    while !stopping.load(Ordering::Acquire) {
        let wait = if held.is_down() { CHECK_DOWN } else { CHECK_UP };
        let mode = unsafe { kCFRunLoopDefaultMode };
        if CFRunLoop::run_in_mode(mode, wait, true) == CFRunLoopRunResult::Finished {
            break; // macOS took the tap away
        }
        if !held.is_down() {
            continue;
        }
        forget_with_another_key(&app);
        // While the tap was off, the key can have gone up: without this, the microphone stays open.
        if held.missed_release(is_down_now()) {
            changed(&app, false);
        }
    }
    if held.event(false) {
        changed(&app, false); // nobody will see the release any more
    }
    Some(())
}

/// Where the fn key is after this event.
fn is_down_after(event: &CGEvent, held: &Held, keyboard: impl FnOnce() -> bool) -> bool {
    let place = event.get_integer_value_field(EventField::KEYBOARD_EVENT_KEYCODE);
    let mark = CGEventFlags::CGEventFlagSecondaryFn;
    held.after(
        place == FN_PLACE,
        event.get_flags().contains(mark),
        keyboard,
    )
}

/// fn and an arrow, or fn and delete: the recording that the fn key started is not one.
fn forget_with_another_key(app: &AppHandle) {
    let now = Instant::now();
    let taps = &app.state::<AppState>().taps;
    if taps.is_with_another_key(now, last_key(now), paste::last_press()) {
        dictation::cancel_held(app);
    }
}

fn changed(app: &AppHandle, is_down: bool) {
    let state = app.state::<AppState>();
    if !is_down {
        forget_with_another_key(app); // a quick one, between two checks
    }
    let now = Instant::now();
    let action = if is_down {
        state.taps.press(now, dictation::is_listening(app))
    } else {
        state.taps.release(now)
    };
    match action {
        Action::Start => super::start(app, By::Holding),
        Action::HandsFree => dictation::let_go(app),
        Action::StartHandsFree => super::start(app, By::Key),
        Action::Stop if is_down => dictation::stop(app),
        Action::Stop => dictation::release(app),
        Action::WaitForSecondTap(press) => {
            let app = app.clone();
            thread::spawn(move || {
                thread::sleep(SECOND_TAP);
                if app.state::<AppState>().taps.was_alone(press) {
                    dictation::cancel_held(&app);
                }
            });
        }
        Action::Nothing => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};

    /// An event that is never sent.
    fn event(place: u16, flags: CGEventFlags) -> CGEvent {
        let source = CGEventSource::new(CGEventSourceStateID::Private).unwrap();
        let event = CGEvent::new_keyboard_event(source, place, true).unwrap();
        event.set_type(CGEventType::FlagsChanged);
        event.set_flags(flags);
        event
    }

    #[test]
    fn a_program_that_pastes_does_not_end_the_dictation_of_a_held_key() {
        const COMMAND: u16 = 55;
        let held = Held::default();
        let fn_down = event(FN_PLACE as u16, CGEventFlags::CGEventFlagSecondaryFn);
        assert!(is_down_after(&fn_down, &held, || false));
        held.event(true);
        // A text expander, or a clipboard manager, presses Command and lets it go.
        for flags in [
            CGEventFlags::CGEventFlagCommand,
            CGEventFlags::CGEventFlagNull,
        ] {
            assert!(is_down_after(&event(COMMAND, flags), &held, || true));
        }
        let fn_up = event(FN_PLACE as u16, CGEventFlags::CGEventFlagNull);
        assert!(!is_down_after(&fn_up, &held, || true));
    }
}
