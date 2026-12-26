//! Where the keys of a shortcut are on the keyboard, and what macOS knows about them: whether one
//! is down now, and which shortcuts it keeps for itself. Nothing here sees what is typed.

use core_foundation::array::{CFArray, CFArrayRef};
use core_foundation::base::{CFType, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::CFDictionary;
use core_foundation::number::CFNumber;
use core_foundation::string::CFString;
use tauri_plugin_global_shortcut::{Code, Modifiers, Shortcut};

#[link(name = "Carbon", kind = "framework")]
extern "C" {
    fn CopySymbolicHotKeys(all: *mut CFArrayRef) -> i32;
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventSourceKeyState(state: i32, place: u16) -> bool;
}

/// `kCGEventSourceStateHIDSystemState`: the keyboard itself, not what programs pretend to type.
pub const KEYBOARD: i32 = 1;

/// The same places on every keyboard, whatever is printed on the keys: `kVK_…` in `Events.h`.
#[rustfmt::skip]
const PLACES: &[(Code, u16)] = &[
    (Code::KeyA, 0), (Code::KeyS, 1), (Code::KeyD, 2), (Code::KeyF, 3), (Code::KeyH, 4),
    (Code::KeyG, 5), (Code::KeyZ, 6), (Code::KeyX, 7), (Code::KeyC, 8), (Code::KeyV, 9),
    (Code::KeyB, 11), (Code::KeyQ, 12), (Code::KeyW, 13), (Code::KeyE, 14), (Code::KeyR, 15),
    (Code::KeyY, 16), (Code::KeyT, 17), (Code::Digit1, 18), (Code::Digit2, 19),
    (Code::Digit3, 20), (Code::Digit4, 21), (Code::Digit6, 22), (Code::Digit5, 23),
    (Code::Equal, 24), (Code::Digit9, 25), (Code::Digit7, 26), (Code::Minus, 27),
    (Code::Digit8, 28), (Code::Digit0, 29), (Code::BracketRight, 30), (Code::KeyO, 31),
    (Code::KeyU, 32), (Code::BracketLeft, 33), (Code::KeyI, 34), (Code::KeyP, 35),
    (Code::Enter, 36), (Code::KeyL, 37), (Code::KeyJ, 38), (Code::Quote, 39), (Code::KeyK, 40),
    (Code::Semicolon, 41), (Code::Backslash, 42), (Code::Comma, 43), (Code::Slash, 44),
    (Code::KeyN, 45), (Code::KeyM, 46), (Code::Period, 47), (Code::Tab, 48), (Code::Space, 49),
    (Code::Backquote, 50), (Code::Backspace, 51),
    (Code::F17, 64), (Code::F18, 79), (Code::F19, 80), (Code::F20, 90), (Code::F5, 96),
    (Code::F6, 97), (Code::F7, 98), (Code::F3, 99), (Code::F8, 100), (Code::F9, 101),
    (Code::F11, 103), (Code::F13, 105), (Code::F16, 106), (Code::F14, 107), (Code::F10, 109),
    (Code::F12, 111), (Code::F15, 113), (Code::F4, 118), (Code::F2, 120), (Code::F1, 122),
    (Code::ArrowLeft, 123), (Code::ArrowRight, 124), (Code::ArrowDown, 125), (Code::ArrowUp, 126),
];

pub fn place_of(key: Code) -> Option<u16> {
    PLACES
        .iter()
        .find(|(code, _)| *code == key)
        .map(|(_, at)| *at)
}

/// Is this key down now? One key is asked for, the one of the shortcut.
pub fn is_down(place: u16) -> bool {
    unsafe { CGEventSourceKeyState(KEYBOARD, place) }
}

/// The modifier keys, as Carbon writes them.
const COMMAND: i64 = 0x100;
const SHIFT: i64 = 0x200;
const OPTION: i64 = 0x800;
const CONTROL: i64 = 0x1000;
const FN: i64 = 0x20000;

/// A shortcut of macOS that is turned on: Spotlight, the input sources, a screenshot.
#[derive(Clone, Copy, Debug, PartialEq)]
struct System {
    place: i64,
    modifiers: i64,
}

/// macOS answers these itself, and the app that also asked for one never hears of it. It accepts
/// the shortcut without a word: this is the only way to know.
pub fn is_taken_by_macos(shortcut: &Shortcut) -> bool {
    is_among(shortcut, &of_macos())
}

fn is_among(shortcut: &Shortcut, system: &[System]) -> bool {
    let Some(place) = place_of(shortcut.key).map(i64::from) else {
        return false;
    };
    let mods = shortcut.mods;
    let modifiers = [
        (Modifiers::SUPER | Modifiers::META, COMMAND),
        (Modifiers::SHIFT, SHIFT),
        (Modifiers::ALT, OPTION),
        (Modifiers::CONTROL, CONTROL),
    ];
    let mine: i64 = modifiers
        .into_iter()
        .filter(|(key, _)| mods.intersects(*key))
        .map(|(_, bit)| bit)
        .sum();
    // The arrows and F1 to F20 carry the mark of fn by themselves. On a letter, fn is another key
    // to press: fn F is not F.
    let has_fn_mark = place >= 64;
    system.iter().any(|taken| {
        let needs_fn = taken.modifiers & FN != 0 && !has_fn_mark;
        taken.place == place && taken.modifiers & !FN == mine && !needs_fn
    })
}

fn of_macos() -> Vec<System> {
    let mut all: CFArrayRef = std::ptr::null();
    if unsafe { CopySymbolicHotKeys(&mut all) } != 0 || all.is_null() {
        return Vec::new();
    }
    let all: CFArray<CFDictionary<CFString, CFType>> =
        unsafe { CFArray::wrap_under_create_rule(all) };
    let read = |one: &CFDictionary<CFString, CFType>| {
        let value = |name: &str| one.find(CFString::new(name)).map(|value| value.clone());
        let number = |name: &str| value(name)?.downcast::<CFNumber>()?.to_i64();
        let is_on: bool = value("kHISymbolicHotKeyEnabled")?
            .downcast::<CFBoolean>()?
            .into();
        is_on.then_some(System {
            place: number("kHISymbolicHotKeyCode")?,
            modifiers: number("kHISymbolicHotKeyModifiers")?,
        })
    };
    all.iter().filter_map(|one| read(&one)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shortcut(keys: &str) -> Shortcut {
        keys.parse().unwrap()
    }

    #[test]
    fn every_key_that_the_settings_can_record_has_its_place() {
        let letters = (b'a'..=b'z').map(|key| char::from(key).to_string());
        let digits = (0..10).map(|digit| digit.to_string());
        let functions = (1..=20).map(|n| format!("f{n}"));
        let others = "space enter tab backspace up down left right minus equal bracketleft \
                      bracketright backslash semicolon quote comma period slash backquote";
        let others = others.split_whitespace().map(str::to_owned);
        let mut places = Vec::new();
        for key in letters.chain(digits).chain(functions).chain(others) {
            let place = place_of(shortcut(&format!("ctrl+{key}")).key);
            places.push(place.unwrap_or_else(|| panic!("{key} has no place")));
        }
        let all = places.len();
        places.sort_unstable();
        places.dedup();
        assert_eq!(places.len(), all, "two keys at the same place");
        assert_eq!(PLACES.len(), all);
    }

    #[test]
    fn a_shortcut_that_macos_keeps_is_known() {
        let system = [
            System {
                place: 49,
                modifiers: COMMAND,
            }, // Spotlight
            System {
                place: 103,
                modifiers: FN,
            }, // F11, the desktop
            System {
                place: 126,
                modifiers: FN | CONTROL,
            }, // Control and the arrow up
            System {
                place: 2,
                modifiers: FN | CONTROL,
            }, // fn Control D
            System {
                place: 0xFFFF,
                modifiers: 0,
            },
        ];
        for (keys, taken) in [
            ("cmd+space", true),
            ("cmd+shift+space", false),
            ("alt+space", false),
            ("f11", true),
            ("cmd+f11", false),
            ("ctrl+up", true),
            ("ctrl+d", false),
        ] {
            assert_eq!(is_among(&shortcut(keys), &system), taken, "{keys}");
        }
    }

    #[test]
    fn macos_says_which_shortcuts_it_keeps() {
        assert!(!of_macos().is_empty()); // each Mac has its own, and none has none
    }
}
