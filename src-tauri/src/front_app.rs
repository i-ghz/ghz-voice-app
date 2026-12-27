//! The app the person writes in: the one that was in front when the dictation started. The text
//! goes there, even if another one came in front since.

use std::process::{id, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use block2::RcBlock;
use objc2::rc::autoreleasepool;
use objc2_app_kit::{
    NSRunningApplication, NSWorkspace, NSWorkspaceDidActivateApplicationNotification,
};
use objc2_foundation::NSString;
use parking_lot::Mutex;

#[derive(Clone, Debug, PartialEq)]
pub struct App {
    /// Like "com.apple.mail". Empty for a program that is not in an app.
    pub id: String,
    pub name: String,
}

/// What is in front now.
#[derive(Clone, Debug, PartialEq)]
enum Front {
    Us,
    Other(App),
    Unknown,
}

fn front() -> Front {
    autoreleasepool(|_| {
        let Some(app) = NSWorkspace::sharedWorkspace().frontmostApplication() else {
            return Front::Unknown;
        };
        if app.processIdentifier() as u32 == id() {
            return Front::Us;
        }
        let text = |s: Option<_>| {
            s.map(|s: objc2::rc::Retained<objc2_foundation::NSString>| s.to_string())
        };
        Front::Other(App {
            id: text(app.bundleIdentifier()).unwrap_or_default(),
            name: text(app.localizedName()).unwrap_or_default(),
        })
    })
}

/// Remembers the last app in front that is not this one. A click on the bar of GHZ Voice brings
/// GHZ Voice in front: the text must still go to the app the person was in.
#[derive(Clone, Default)]
pub struct FrontApps {
    last_other: Arc<Mutex<Option<App>>>,
}

impl FrontApps {
    /// Listens to macOS for as long as the app runs. To call once, on the main thread.
    pub fn watch(&self) {
        self.note(front());
        let apps = self.clone();
        let changed = RcBlock::new(move |_| apps.note(front()));
        let center = NSWorkspace::sharedWorkspace().notificationCenter();
        let observer = unsafe {
            center.addObserverForName_object_queue_usingBlock(
                Some(NSWorkspaceDidActivateApplicationNotification),
                None,
                None,
                &changed,
            )
        };
        std::mem::forget(observer); // releasing it would stop the notifications
    }

    /// The app in front. `None` for this one, whose own fields can be dictated in.
    pub fn now(&self) -> Option<App> {
        let front = front();
        self.note(front.clone());
        match front {
            Front::Other(app) => Some(app),
            Front::Us | Front::Unknown => None,
        }
    }

    /// The app in front, or the one that was there before this one.
    pub fn last_other(&self) -> Option<App> {
        self.note(front());
        self.last_other.lock().clone()
    }

    fn note(&self, front: Front) {
        if let Front::Other(app) = front {
            *self.last_other.lock() = Some(app);
        }
    }
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventSourceSecondsSinceLastEventType(state: i32, kind: u32) -> f64;
}

/// A key was pressed or the mouse was clicked since `at`: the cursor can be anywhere. macOS gives
/// a time, and neither the key nor the place. fn alone is not a key here.
pub fn touched_since(at: Instant) -> bool {
    const KEYBOARD: i32 = 1; // kCGEventSourceStateHIDSystemState
    const LEFT_CLICK: u32 = 1;
    const RIGHT_CLICK: u32 = 3;
    const KEY_DOWN: u32 = 10;
    // The Command V of the paste can be counted too, and it comes just before `at`.
    let since = at.elapsed().as_secs_f64() - 0.05;
    [LEFT_CLICK, RIGHT_CLICK, KEY_DOWN]
        .iter()
        .any(|kind| unsafe { CGEventSourceSecondsSinceLastEventType(KEYBOARD, *kind) } < since)
}

fn is_running(id: &str) -> bool {
    autoreleasepool(|_| {
        let id = NSString::from_str(id);
        !NSRunningApplication::runningApplicationsWithBundleIdentifier(&id).is_empty()
    })
}

/// Puts the app back in front if it is not there any more, waits for it, and says if it is there.
/// Without an app, the text goes where the cursor is.
pub fn bring_back(app: Option<&App>) -> bool {
    let Some(app) = app.filter(|app| !app.id.is_empty()) else {
        std::thread::sleep(Duration::from_millis(200));
        return true;
    };
    let is_there = || matches!(front(), Front::Other(now) if now.id == app.id);
    if is_there() {
        return true;
    }
    // `open` would start it again, and the text would land in an empty window.
    if !is_running(&app.id) {
        return false;
    }
    let _ = Command::new("/usr/bin/open")
        .args(["-b", &app.id])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    // It can be on another desktop, and macOS takes its time to slide there.
    for _ in 0..60 {
        std::thread::sleep(Duration::from_millis(25));
        if is_there() {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_app_that_was_closed_is_not_started_again() {
        assert!(is_running("com.apple.loginwindow")); // always there
        let closed = App {
            id: "com.example.closed".into(),
            name: "Closed".into(),
        };
        let started = Instant::now();
        assert!(!bring_back(Some(&closed)));
        assert!(started.elapsed() < Duration::from_millis(500));
    }

    #[test]
    fn a_click_on_our_bar_does_not_change_the_target() {
        let apps = FrontApps::default();
        let mail = App {
            id: "com.apple.mail".into(),
            name: "Mail".into(),
        };
        apps.note(Front::Unknown);
        assert_eq!(*apps.last_other.lock(), None);
        apps.note(Front::Other(mail.clone()));
        apps.note(Front::Us);
        assert_eq!(*apps.last_other.lock(), Some(mail));
    }
}
