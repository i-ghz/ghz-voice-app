//! Whether the person is at this Mac: not on the lock screen, and not another account in front.

use core_foundation::base::{CFType, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
use core_foundation::string::CFString;

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGSessionCopyCurrentDictionary() -> CFDictionaryRef;
}

/// On the lock screen a key must not open the microphone, and the text would have nowhere to go.
pub fn is_here() -> bool {
    let session = unsafe { CGSessionCopyCurrentDictionary() };
    if session.is_null() {
        return true; // nobody knows: the key goes on working
    }
    is_in_front(&unsafe { CFDictionary::wrap_under_create_rule(session) })
}

fn is_in_front(session: &CFDictionary<CFString, CFType>) -> bool {
    let says = |name: &'static str| {
        let value = session.find(CFString::from_static_string(name))?;
        Some(bool::from(value.downcast::<CFBoolean>()?))
    };
    // macOS only writes the first one while the screen is locked.
    says("CGSSessionScreenIsLocked") != Some(true) && says("kCGSSessionOnConsoleKey") != Some(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_waits_while_the_screen_is_locked_or_another_account_is_in_front() {
        let session = |pairs: &[(&'static str, bool)]| {
            let pairs: Vec<_> = pairs
                .iter()
                .map(|(name, is)| {
                    let is = CFBoolean::from(*is).as_CFType();
                    (CFString::from_static_string(name), is)
                })
                .collect();
            is_in_front(&CFDictionary::from_CFType_pairs(&pairs))
        };
        let (locked, front) = ("CGSSessionScreenIsLocked", "kCGSSessionOnConsoleKey");
        assert!(session(&[(front, true)]));
        assert!(session(&[(front, true), (locked, false)]));
        assert!(!session(&[(front, true), (locked, true)]));
        assert!(!session(&[(front, false)]));
        assert!(session(&[]));
    }
}
