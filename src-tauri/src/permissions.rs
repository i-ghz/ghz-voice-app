//! The three things that macOS lets the person refuse: the microphone, writing in other apps
//! (Accessibility), and seeing the fn key (Input Monitoring).
//!
//! Nothing here asks by itself. A question appears after a click, or at the first dictation for
//! the microphone.

use std::ffi::{c_char, c_int, c_void, CStr};
use std::process::Command;
use std::sync::{mpsc, OnceLock};
use std::time::Duration;

use block2::RcBlock;
use core_foundation::base::{CFType, CFTypeRef, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
use core_foundation::number::CFNumber;
use core_foundation::string::{CFString, CFStringRef};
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

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFPreferencesAppSynchronize(app: CFStringRef) -> u8;
    fn CFPreferencesCopyAppValue(key: CFStringRef, app: CFStringRef) -> CFTypeRef;
}

extern "C" {
    fn sysctlbyname(
        name: *const c_char,
        old: *mut c_void,
        old_len: *mut usize,
        new: *mut c_void,
        new_len: usize,
    ) -> c_int;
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

/// May the app press Command V in the others?
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Control {
    Granted,
    /// macOS 27.3 and later: the person chose a few apps. The keys that we press are then lost,
    /// and macOS does not say so.
    SomeApps,
    Refused,
}

pub fn control() -> Control {
    match (accessibility(false), is_trusted(false, false)) {
        (true, _) => Control::Granted,
        (false, true) => Control::SomeApps,
        (false, false) => Control::Refused,
    }
}

/// Can the app press keys in every other one? `ask`: macOS shows its window, which leads to the
/// right page of System Settings. Since macOS 27.3 it shows none: the person adds the app there.
pub fn accessibility(ask: bool) -> bool {
    is_trusted(ask, has_override(os_version()))
}

/// `all_apps`: without it, macOS 27.3 says yes as soon as one app was chosen.
fn is_trusted(ask: bool, all_apps: bool) -> bool {
    autoreleasepool(|_| {
        let ask = (
            CFString::new("AXTrustedCheckOptionPrompt").as_CFType(),
            CFBoolean::from(ask).as_CFType(),
        );
        // kAXTrustedCheckOptionTargetBundleIdentifier and kAXTrustedCheckTargetAllApplications,
        // which the SDKs before 27.3 do not have.
        let target = (
            CFString::new("AXTrustedCheckOptionTargetBundleIdentifier").as_CFType(),
            CFString::new("*").as_CFType(),
        );
        let options: Vec<_> = [Some(ask), all_apps.then_some(target)]
            .into_iter()
            .flatten()
            .collect();
        let options = CFDictionary::from_CFType_pairs(&options);
        unsafe { AXIsProcessTrustedWithOptions(options.as_concrete_TypeRef()) }
    })
}

/// The name of the page in System Settings, Privacy & Security. The same link opens all three.
pub fn control_page() -> &'static str {
    page_name(os_version())
}

fn page_name(version: (u32, u32)) -> &'static str {
    match version {
        version if has_override(version) => "System & App Protection Override",
        (27, _) => "Device Control and Data Access",
        _ => "Accessibility",
    }
}

fn has_override(version: (u32, u32)) -> bool {
    version >= (27, 3)
}

/// (27, 3) for macOS 27.3.1.
fn os_version() -> (u32, u32) {
    static VERSION: OnceLock<(u32, u32)> = OnceLock::new();
    *VERSION.get_or_init(|| {
        let mut text = [0_u8; 32];
        let mut length = text.len() - 1; // the last one stays 0
        unsafe {
            sysctlbyname(
                c"kern.osproductversion".as_ptr(),
                text.as_mut_ptr().cast(),
                &mut length,
                std::ptr::null_mut(),
                0,
            )
        };
        let text = CStr::from_bytes_until_nul(&text).unwrap_or_default();
        read_version(&text.to_string_lossy())
    })
}

fn read_version(text: &str) -> (u32, u32) {
    let mut parts = text.split('.').map(|part| part.parse().unwrap_or(0));
    (parts.next().unwrap_or(0), parts.next().unwrap_or(0))
}

/// What macOS itself does when fn is pressed.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum FnUse {
    InputSource,
    Emoji,
    Dictation,
}

/// `None`: nothing, or macOS does not say.
pub fn fn_use() -> Option<FnUse> {
    let app = CFString::new("com.apple.HIToolbox");
    let key = CFString::new("AppleFnUsageType");
    let value = unsafe {
        CFPreferencesAppSynchronize(app.as_concrete_TypeRef()); // it can have changed since
        let value = CFPreferencesCopyAppValue(key.as_concrete_TypeRef(), app.as_concrete_TypeRef());
        (!value.is_null()).then(|| CFType::wrap_under_create_rule(value))
    };
    match value?.downcast::<CFNumber>()?.to_i32()? {
        1 => Some(FnUse::InputSource),
        2 => Some(FnUse::Emoji),
        3 => Some(FnUse::Dictation),
        _ => None,
    }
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
    Keyboard,
}

pub fn open_settings(page: Page) {
    let page = match page {
        Page::Microphone => "com.apple.preference.security?Privacy_Microphone",
        Page::Accessibility => "com.apple.preference.security?Privacy_Accessibility",
        Page::InputMonitoring => "com.apple.preference.security?Privacy_ListenEvent",
        Page::Keyboard => "com.apple.Keyboard-Settings.extension",
    };
    let _ = Command::new("/usr/bin/open")
        .arg(format!("x-apple.systempreferences:{page}"))
        .spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_macos_has_its_name_for_the_page() {
        for (version, page) in [
            ("13.0", "Accessibility"),
            ("26.5.1", "Accessibility"),
            ("27.2", "Device Control and Data Access"),
            ("27.3", "System & App Protection Override"),
            ("27.10.1", "System & App Protection Override"),
            ("28.0", "System & App Protection Override"),
            ("", "Accessibility"),
        ] {
            assert_eq!(page_name(read_version(version)), page, "{version}");
        }
        assert!(os_version() >= (13, 0), "this Mac: {:?}", os_version());
    }
}
