//! Which microphone to listen to.
//!
//! When the person chose none, the app does not trust the default of macOS blindly: it is often a
//! Bluetooth headset, whose sound gets worse as soon as its microphone opens, or a virtual device
//! that only gives silence. Several microphones are opened, and `recorder.rs` keeps the one that
//! hears a voice.

use std::collections::HashSet;

use cpal::traits::{DeviceTrait, HostTrait};
use parking_lot::Mutex;

/// More would be slow to open, and nobody has more real ones.
const MOST_CANDIDATES: usize = 4;

/// Headsets, virtual devices and phones: only when the person chooses them.
const LAST_RESORT: &[&str] = &[
    "airpod",
    "bluetooth",
    "beats",
    "buds",
    "bose",
    "sony wh",
    "sony wf",
    "sennheiser",
    "casque",
    "headphone",
    "headset",
    "zoom",
    "ndi",
    "blackhole",
    "loopback",
    "soundflower",
    "audio hijack",
    "aggregate",
    "iphone",
    "ipad",
    "continuity",
    "continuité",
    "airplay",
];

const BUILT_IN: &[&str] = &[
    "macbook",
    "imac",
    "mac mini",
    "mac studio",
    "mac pro",
    "built-in",
    "built in",
    "internal",
];

/// How macOS starts the name of its own microphone in other languages.
const BUILT_IN_STARTS: &[&str] = &["mikrofon", "micrófono", "microfono", "マイク"];

#[derive(Clone)]
pub struct Candidate {
    pub device: cpal::Device,
    pub name: String,
}

pub fn names() -> Vec<String> {
    all().into_iter().map(|c| c.name).collect()
}

/// The chosen microphone alone when it is there, else a few to try, the most likely first.
pub fn candidates(chosen: Option<&str>) -> Vec<Candidate> {
    let mut devices = all();
    if let Some(chosen) = chosen.map(str::trim).filter(|name| !name.is_empty()) {
        let same = |c: &Candidate| c.name.to_lowercase() == chosen.to_lowercase();
        if let Some(at) = devices.iter().position(same) {
            return vec![devices.swap_remove(at)];
        }
        crate::log::note("the chosen microphone is not there: choosing one");
    }
    // ALSA lists each microphone many times. "default" is the one chosen in the desktop.
    #[cfg(target_os = "linux")]
    if let Some(at) = devices.iter().position(|c| c.name == "default") {
        return vec![devices.swap_remove(at)];
    }
    let default = cpal::default_host()
        .default_input_device()
        .and_then(|device| device.name().ok());
    let order = order(&names_of(&devices), default.as_deref());
    let mut slots: Vec<_> = devices.into_iter().map(Some).collect();
    order
        .into_iter()
        .filter_map(|at| slots[at].take())
        .collect()
}

/// The list of the last time, and what macOS had then. Making it takes a fifth of a second, and the
/// person already talks.
static LAST: Mutex<Option<(Vec<u32>, Vec<Candidate>)>> = Mutex::new(None);

fn all() -> Vec<Candidate> {
    // Before the list: what is plugged in meanwhile is then seen the next time.
    let now = ids();
    let mut last = LAST.lock();
    if let Some((_, all)) = last.as_ref().filter(|(then, _)| Some(then) == now.as_ref()) {
        return all.clone();
    }
    let devices = cpal::default_host().input_devices().into_iter().flatten();
    let all: Vec<_> = devices
        .filter_map(|device| {
            let name = device.name().ok()?;
            Some(Candidate { device, name })
        })
        .collect();
    *last = now.map(|now| (now, all.clone()));
    all
}

/// The numbers that macOS gives to what is plugged in. They change with it, and asking for them
/// costs nothing. `None`: nobody knows, so the list is made again.
#[cfg(target_os = "macos")]
fn ids() -> Option<Vec<u32>> {
    use std::ffi::c_void;
    use std::ptr::null;

    #[repr(C)]
    struct Address {
        selector: u32,
        scope: u32,
        element: u32,
    }
    #[link(name = "CoreAudio", kind = "framework")]
    extern "C" {
        fn AudioObjectGetPropertyDataSize(
            object: u32,
            address: *const Address,
            qualifier_size: u32,
            qualifier: *const c_void,
            size: *mut u32,
        ) -> i32;
        fn AudioObjectGetPropertyData(
            object: u32,
            address: *const Address,
            qualifier_size: u32,
            qualifier: *const c_void,
            size: *mut u32,
            data: *mut c_void,
        ) -> i32;
    }
    const SYSTEM: u32 = 1; // kAudioObjectSystemObject
    let devices = Address {
        selector: u32::from_be_bytes(*b"dev#"), // kAudioHardwarePropertyDevices
        scope: u32::from_be_bytes(*b"glob"),
        element: 0,
    };
    let each = size_of::<u32>();
    let mut size = 0;
    let status =
        unsafe { AudioObjectGetPropertyDataSize(SYSTEM, &devices, 0, null(), &mut size) };
    if status != 0 {
        return None;
    }
    let mut ids = vec![0_u32; size as usize / each];
    size = (ids.len() * each) as u32;
    let to = ids.as_mut_ptr().cast();
    let status = unsafe { AudioObjectGetPropertyData(SYSTEM, &devices, 0, null(), &mut size, to) };
    ids.truncate(size as usize / each);
    (status == 0).then_some(ids)
}

#[cfg(not(target_os = "macos"))]
fn ids() -> Option<Vec<u32>> {
    None
}

fn names_of(devices: &[Candidate]) -> Vec<String> {
    devices.iter().map(|c| c.name.clone()).collect()
}

/// The places in `names` of the microphones to open.
fn order(names: &[String], default: Option<&str>) -> Vec<usize> {
    let mut seen = HashSet::new();
    let mut good: Vec<(i32, usize)> = names
        .iter()
        .enumerate()
        .filter(|(_, name)| !is_last_resort(name) && seen.insert(name.as_str()))
        .map(|(at, name)| {
            let bonus = if Some(name.as_str()) == default {
                25
            } else {
                0
            };
            (score(name) + bonus, at)
        })
        .collect();
    good.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| names[a.1].cmp(&names[b.1])));
    good.truncate(MOST_CANDIDATES);
    if good.is_empty() && !names.is_empty() {
        // Only headsets or virtual devices: the default, or the first.
        let at = names.iter().position(|name| Some(name.as_str()) == default);
        return vec![at.unwrap_or(0)];
    }
    good.into_iter().map(|(_, at)| at).collect()
}

fn is_last_resort(name: &str) -> bool {
    contains(name, LAST_RESORT)
}

fn score(name: &str) -> i32 {
    match () {
        () if contains(name, &["studio display"]) => 140,
        () if contains(name, BUILT_IN) => 130,
        () if BUILT_IN_STARTS
            .iter()
            .any(|start| name.to_lowercase().starts_with(start)) =>
        {
            130
        }
        () if contains(
            name,
            &[
                "rode",
                "shure",
                "yeti",
                "usb audio",
                "audio interface",
                "interface audio",
            ],
        ) =>
        {
            90
        }
        () if contains(name, &["scarlett", "focusrite"]) => 80,
        () if contains(name, &["camera", "webcam"]) => 10,
        () => 30,
    }
}

fn contains(name: &str, parts: &[&str]) -> bool {
    let name = name.to_lowercase();
    parts.iter().any(|part| name.contains(part))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ordered(names: &[&str], default: &str) -> Vec<String> {
        let names: Vec<String> = names.iter().map(ToString::to_string).collect();
        let order = order(&names, Some(default));
        order.into_iter().map(|at| names[at].clone()).collect()
    }

    #[test]
    fn the_microphone_of_the_mac_comes_before_a_headset() {
        let all = [
            "AirPods Pro",
            "BlackHole 2ch",
            "Webcam C920",
            "MacBook Pro Microphone",
        ];
        assert_eq!(
            ordered(&all, "AirPods Pro"),
            ["MacBook Pro Microphone", "Webcam C920"]
        );
    }

    #[test]
    fn a_headset_is_used_when_there_is_nothing_else() {
        assert_eq!(
            ordered(&["BlackHole 2ch", "AirPods Pro"], "AirPods Pro"),
            ["AirPods Pro"]
        );
        assert_eq!(ordered(&["BlackHole 2ch"], "gone"), ["BlackHole 2ch"]);
        assert!(ordered(&[], "gone").is_empty());
    }

    #[test]
    fn at_most_four_are_opened_and_the_same_name_once() {
        let all = ["Mic A", "Mic A", "Mic B", "Mic C", "Mic D", "Mic E"];
        assert_eq!(ordered(&all, "Mic D"), ["Mic D", "Mic A", "Mic B", "Mic C"]);
    }
}
