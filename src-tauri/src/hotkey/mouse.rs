//! Sees the buttons of the mouse that are a shortcut, in any app: the wheel button and the ones on
//! the side. macOS is never asked for the left and the right one, nor for where the mouse is.

use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Once};
use std::time::{Duration, Instant};

use block2::RcBlock;
use core_foundation::base::TCFType;
use core_foundation::runloop::{
    kCFRunLoopCommonModes, kCFRunLoopDefaultMode, CFRunLoop, CFRunLoopRunResult,
};
use core_graphics::event::{
    CGEvent, CGEventTap, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement, CGEventType,
    CallbackResult, EventField,
};
use objc2_app_kit::{NSEvent, NSEventMask};
use tauri::{AppHandle, Manager};

use super::hands_free::Action;
use super::held::Held;
use super::mouse_button;
use super::places::KEYBOARD;
use super::watcher::Watcher;
use crate::dictation::{self, By};
use crate::settings::Settings;
use crate::state::AppState;
use crate::{events, permissions};

extern "C" {
    fn CGEventTapEnable(tap: *const c_void, enable: bool);
    fn CGEventSourceButtonState(state: i32, button: u32) -> bool;
}

/// How often the thread checks that no event was lost, as for the fn key.
const CHECK_DOWN: Duration = Duration::from_millis(200);
const CHECK_UP: Duration = Duration::from_secs(2);

/// What a button does.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Role {
    Hold,
    Toggle,
    Again,
}

fn role_of(settings: &Settings, button: i64) -> Option<Role> {
    let all = [
        (&settings.hold_key, Role::Hold),
        (&settings.toggle_key, Role::Toggle),
        (&settings.again_key, Role::Again),
    ];
    let mut mine = all.iter().filter(|(k, _)| mouse_button(k) == Some(button));
    mine.next().map(|(_, role)| *role)
}

/// May the app see the buttons? With the permission to paste, it can also keep them for itself.
/// With the one for fn it only looks: a side button then also goes back a page in a browser.
pub fn is_allowed() -> bool {
    permissions::accessibility(false) || permissions::input_monitoring()
}

/// `None` when macOS refuses.
pub fn watch(app: AppHandle) -> Option<Watcher> {
    let refused = "macOS refused to show the buttons of the mouse";
    Watcher::start(app, run, refused)
}

/// See `Watcher::start`.
fn run(
    app: AppHandle,
    tell: &mpsc::Sender<CFRunLoop>,
    stopping: &Arc<AtomicBool>,
    held: &Arc<Held>,
) -> Option<()> {
    // The button that is down, for the checks. It means something only while `held` is down.
    let button = Arc::new(AtomicI64::new(0));
    let port = Arc::new(AtomicUsize::new(0));
    let tap = |options| {
        let (app, stopping, held) = (app.clone(), stopping.clone(), held.clone());
        let (button, port) = (button.clone(), port.clone());
        CGEventTap::new(
            CGEventTapLocation::Session,
            CGEventTapPlacement::HeadInsertEventTap,
            options,
            vec![CGEventType::OtherMouseDown, CGEventType::OtherMouseUp],
            move |_, kind, event| match kind {
                CGEventType::OtherMouseDown | CGEventType::OtherMouseUp => {
                    let is_down = matches!(kind, CGEventType::OtherMouseDown);
                    let settings = app.state::<AppState>().settings.lock().clone();
                    let pressed = number(event);
                    let role = role_of(&settings, pressed);
                    // The settings are waiting for a button: it goes to them.
                    let Some(role) = role.filter(|_| !PICKING.load(Ordering::Acquire)) else {
                        return CallbackResult::Keep;
                    };
                    // One at a time: a second button does nothing until the first one is up.
                    if is_down && !held.is_down() {
                        button.store(pressed, Ordering::Release);
                    }
                    if button.load(Ordering::Acquire) == pressed && held.event(is_down) {
                        changed(&app, role, is_down);
                    }
                    CallbackResult::Drop
                }
                // macOS turns this off after a sleep or when the Mac is very busy.
                _ => {
                    let port = port.load(Ordering::Acquire);
                    if !is_allowed() {
                        stopping.store(true, Ordering::Release);
                        CFRunLoop::get_current().stop();
                    } else if port != 0 {
                        unsafe { CGEventTapEnable(port as *const c_void, true) };
                    }
                    CallbackResult::Keep
                }
            },
        )
        .ok()
    };
    // Asking without the permission would make macOS show a question.
    let keep = permissions::accessibility(false).then(|| tap(CGEventTapOptions::Default));
    let tap = keep.flatten().or_else(|| {
        let look = permissions::input_monitoring().then(|| tap(CGEventTapOptions::ListenOnly));
        look.flatten()
    })?;
    port.store(
        tap.mach_port().as_concrete_TypeRef() as usize,
        Ordering::Release,
    );
    let source = tap.mach_port().create_runloop_source(0).ok()?;
    let run_loop = CFRunLoop::get_current();
    unsafe { run_loop.add_source(&source, kCFRunLoopCommonModes) };
    tap.enable();
    tell.send(run_loop).ok()?;
    let release = || {
        let settings = app.state::<AppState>().settings.lock().clone();
        // It can have another role by now: the recording ends all the same.
        let role = role_of(&settings, button.load(Ordering::Acquire));
        changed(&app, role.unwrap_or(Role::Hold), false);
    };
    while !stopping.load(Ordering::Acquire) {
        let wait = if held.is_down() { CHECK_DOWN } else { CHECK_UP };
        let mode = unsafe { kCFRunLoopDefaultMode };
        if CFRunLoop::run_in_mode(mode, wait, true) == CFRunLoopRunResult::Finished {
            break; // macOS took the tap away
        }
        let place = button.load(Ordering::Acquire) as u32;
        // While the tap was off, the button can have gone up: the microphone would stay open.
        if held.is_down()
            && held.missed_release(unsafe { CGEventSourceButtonState(KEYBOARD, place) })
        {
            release();
        }
    }
    if held.event(false) {
        release(); // nobody will see the release any more
    }
    Some(())
}

/// 2 for the wheel, 3 and 4 for the usual side buttons.
fn number(event: &CGEvent) -> i64 {
    event.get_integer_value_field(EventField::MOUSE_EVENT_BUTTON_NUMBER)
}

fn changed(app: &AppHandle, role: Role, is_down: bool) {
    let clicks = &app.state::<AppState>().clicks;
    let now = Instant::now();
    match (role, is_down) {
        (Role::Hold, true) => super::start(app, By::Holding),
        (Role::Hold, false) => dictation::release(app),
        (Role::Toggle, true) => match clicks.press(now, dictation::is_listening(app)) {
            Action::Stop => dictation::stop(app),
            _ => super::start(app, By::Holding),
        },
        (Role::Toggle, false) => match clicks.release(now) {
            Action::HandsFree => dictation::let_go(app),
            Action::Stop => dictation::release(app),
            _ => {}
        },
        (Role::Again, true) => {}
        (Role::Again, false) => dictation::again(app),
    }
}

/// The settings are waiting for the button that will be a shortcut.
static PICKING: AtomicBool = AtomicBool::new(false);

/// Tells the window which button is pressed over it, until `is_on` is false. This only sees what is
/// for this app, so it needs no permission.
pub fn pick(app: &AppHandle, is_on: bool) {
    PICKING.store(is_on, Ordering::Release);
    static ONCE: Once = Once::new();
    if !is_on || ONCE.is_completed() {
        return;
    }
    let inside = app.clone();
    let _ = app.run_on_main_thread(move || {
        ONCE.call_once(|| {
            let see = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
                if !PICKING.load(Ordering::Acquire) {
                    return event.as_ptr();
                }
                let button = unsafe { event.as_ref() }.buttonNumber();
                events::mouse_button(&inside, &format!("mouse{}", button + 1));
                std::ptr::null_mut()
            });
            let down = NSEventMask::OtherMouseDown;
            let monitor =
                unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(down, &see) };
            std::mem::forget(monitor); // for as long as the app runs
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_graphics::event::CGMouseButton;
    use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
    use core_graphics::geometry::CGPoint;

    #[test]
    fn a_button_does_what_the_settings_say() {
        let settings = Settings {
            hold_key: "mouse4".into(),
            toggle_key: "mouse5".into(),
            again_key: "ctrl+cmd+v".into(),
            ..Settings::default()
        };
        assert_eq!(role_of(&settings, 3), Some(Role::Hold));
        assert_eq!(role_of(&settings, 4), Some(Role::Toggle));
        assert_eq!(role_of(&settings, 2), None, "the wheel stays the wheel");
        assert_eq!(role_of(&Settings::default(), 4), None);
    }

    #[test]
    fn the_front_button_of_the_side_is_the_fifth() {
        // An event that is never sent.
        let source = CGEventSource::new(CGEventSourceStateID::Private).unwrap();
        let (kind, at) = (CGEventType::OtherMouseDown, CGPoint::new(0.0, 0.0));
        let event = CGEvent::new_mouse_event(source, kind, at, CGMouseButton::Center).unwrap();
        assert_eq!(number(&event), 2);
        event.set_integer_value_field(EventField::MOUSE_EVENT_BUTTON_NUMBER, 4);
        assert_eq!(mouse_button("mouse5"), Some(number(&event)));
    }
}
