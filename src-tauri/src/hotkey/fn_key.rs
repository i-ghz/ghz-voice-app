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
    CGEventFlags, CGEventTap, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement,
    CGEventType,
};
use tauri::{AppHandle, Manager};

use super::hands_free::{Action, SECOND_TAP};
use super::held::Held;
use crate::dictation::{self, By};
use crate::log::note;
use crate::state::AppState;

extern "C" {
    fn CGEventTapEnable(tap: *const c_void, enable: bool);
    fn CGEventTapIsEnabled(tap: *const c_void) -> bool;
    fn CGEventSourceFlagsState(state: i32) -> u64;
}

/// `kCGEventSourceStateHIDSystemState`: the keyboard itself, not what programs pretend to type.
const KEYBOARD: i32 = 1;

/// How often the thread checks that no event was lost: often during a press, rarely otherwise.
const CHECK_DOWN: Duration = Duration::from_millis(200);
const CHECK_UP: Duration = Duration::from_secs(2);

/// The thread that looks at the key.
pub struct FnKey {
    run_loop: CFRunLoop,
    stopping: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

impl FnKey {
    /// `None` when macOS refuses.
    pub fn watch(app: AppHandle) -> Option<Self> {
        let (tell, told) = mpsc::channel();
        let stopping = Arc::new(AtomicBool::new(false));
        let stopping_inside = stopping.clone();
        let thread = thread::spawn(move || {
            if run(app, &tell, &stopping_inside).is_none() {
                note("macOS refused to show the fn key");
            }
        });
        let run_loop = told.recv().ok()?;
        Some(Self {
            run_loop,
            stopping,
            thread,
        })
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
fn run(app: AppHandle, tell: &mpsc::Sender<CFRunLoop>, stopping: &AtomicBool) -> Option<()> {
    let held = Arc::new(Held::default());
    let (held_inside, app_inside) = (held.clone(), app.clone());
    // macOS turns this off after a sleep or when the Mac is very busy, without a word. The
    // callback turns it on again, and needs its address for that.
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
                let port = port_inside.load(Ordering::Acquire);
                if port != 0 {
                    unsafe { CGEventTapEnable(port as *const c_void, true) };
                }
                return None;
            }
            // Nothing is logged here: this runs for each modifier key, in each app.
            let is_down = event
                .get_flags()
                .contains(CGEventFlags::CGEventFlagSecondaryFn);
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
    let port = tap.mach_port.as_concrete_TypeRef() as *const c_void;
    while !stopping.load(Ordering::Acquire) {
        let wait = if held.is_down() { CHECK_DOWN } else { CHECK_UP };
        let mode = unsafe { kCFRunLoopDefaultMode };
        match CFRunLoop::run_in_mode(mode, wait, true) {
            CFRunLoopRunResult::Finished => break, // macOS took the tap away
            CFRunLoopRunResult::TimedOut => {}
            CFRunLoopRunResult::Stopped | CFRunLoopRunResult::HandledSource => continue,
        }
        // `tap` lives until the end of this function, so its port is still good.
        if unsafe { !CGEventTapIsEnabled(port) } {
            unsafe { CGEventTapEnable(port, true) };
        }
        // While the tap was off, the key can have gone up: without this, the microphone stays open.
        let flags = CGEventFlags::from_bits_truncate(unsafe { CGEventSourceFlagsState(KEYBOARD) });
        if held.missed_release(flags.contains(CGEventFlags::CGEventFlagSecondaryFn)) {
            changed(&app, false);
        }
    }
    if held.event(false) {
        changed(&app, false); // nobody will see the release any more
    }
    Some(())
}

fn changed(app: &AppHandle, is_down: bool) {
    let state = app.state::<AppState>();
    let now = Instant::now();
    let action = if is_down {
        state.taps.press(now, dictation::is_listening(app))
    } else {
        state.taps.release(now)
    };
    match action {
        Action::Start => dictation::start(app, By::Holding),
        Action::HandsFree => dictation::let_go(app),
        Action::StartHandsFree => dictation::start(app, By::Key),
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
