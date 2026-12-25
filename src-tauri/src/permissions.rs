//! The three things that macOS lets the person refuse: the microphone, writing in other apps
//! (Accessibility), and seeing the fn key (Input Monitoring).
//!
//! Nothing here asks by itself. A question appears after a click, or at the first dictation for
//! the microphone.

use std::process::Command;
use std::sync::mpsc;
use std::time::Duration;

use block2::RcBlock;
use core_foundation::base::TCFType;
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
use core_foundation::string::CFString;
use objc2::rc::autoreleasepool;
use objc2::runtime::Bool;
use objc2::{class, msg_send};
use objc2_foundation::NSString;
use serde::Serialize;

use crate::failure::Failure;

#[link(name = "AVFoundation", kind = "framework")]
extern "C" {
    static AVMediaTypeAudio: &'static NSString;
}

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrustedWithOptions(options: CFDictionaryRef) -> bool;
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGPreflightListenEventAccess() -> bool;
    fn CGRequestListenEventAccess() -> bool;
}

#[link(name = "Carbon", kind = "framework")]
extern "C" {
    fn IsSecureEventInputEnabled() -> u8;
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Microphone {
    Granted,
    NotAsked,
    Refused,
}

pub fn microphone() -> Microphone {
    let status: isize = autoreleasepool(|_| unsafe {
        msg_send![class!(AVCaptureDevice), authorizationStatusForMediaType: AVMediaTypeAudio]
    });
    match status {
        0 => Microphone::NotAsked,
        3 => Microphone::Granted,
        _ => Microphone::Refused, // by the person, or by an administrator
    }
}

/// Asks for the microphone if nobody did, and waits for the answer. Not on the main thread.
pub fn need_microphone() -> Result<(), Failure> {
    let refused = || {
        Failure::new(
            "GHZ Voice cannot use the microphone. Allow it in System Settings, Privacy & Security.",
            "microphone refused",
        )
    };
    match microphone() {
        Microphone::Granted => Ok(()),
        Microphone::Refused => Err(refused()),
        Microphone::NotAsked => match ask_microphone(Duration::from_secs(60)) {
            Some(true) => Ok(()),
            Some(false) => Err(refused()),
            None => Err(Failure::new(
                "macOS is asking for the microphone. Answer, then try again.",
                "microphone: no answer yet",
            )),
        },
    }
}

fn ask_microphone(patience: Duration) -> Option<bool> {
    let (tell, told) = mpsc::channel();
    let answer = RcBlock::new(move |granted: Bool| {
        let _ = tell.send(granted.as_bool());
    });
    // macOS keeps its own copy of the block, so a late answer finds it.
    let _: () = unsafe {
        msg_send![
            class!(AVCaptureDevice),
            requestAccessForMediaType: AVMediaTypeAudio,
            completionHandler: &*answer
        ]
    };
    told.recv_timeout(patience).ok()
}

/// `ask`: macOS shows its window, which leads to the right page of System Settings.
pub fn accessibility(ask: bool) -> bool {
    autoreleasepool(|_| {
        let key = CFString::new("AXTrustedCheckOptionPrompt");
        let pairs = [(key.as_CFType(), CFBoolean::from(ask).as_CFType())];
        let options = CFDictionary::from_CFType_pairs(&pairs);
        unsafe { AXIsProcessTrustedWithOptions(options.as_concrete_TypeRef()) }
    })
}

/// Can the app see the fn key?
pub fn input_monitoring() -> bool {
    unsafe { CGPreflightListenEventAccess() }
}

pub fn ask_input_monitoring() -> bool {
    unsafe { CGRequestListenEventAccess() }
}

/// The person is in a password field, in any app. macOS says so while it hides what is typed from
/// the other apps. A terminal can ask for that all the time.
pub fn password_field() -> bool {
    unsafe { IsSecureEventInputEnabled() != 0 }
}

/// The pages of System Settings that the window can open.
#[derive(serde::Deserialize, Clone, Copy, Debug)]
#[serde(rename_all = "kebab-case")]
pub enum Page {
    Microphone,
    Accessibility,
    InputMonitoring,
}

pub fn open_settings(page: Page) {
    let page = match page {
        Page::Microphone => "com.apple.preference.security?Privacy_Microphone",
        Page::Accessibility => "com.apple.preference.security?Privacy_Accessibility",
        Page::InputMonitoring => "com.apple.preference.security?Privacy_ListenEvent",
    };
    let _ = Command::new("/usr/bin/open")
        .arg(format!("x-apple.systempreferences:{page}"))
        .spawn();
}
