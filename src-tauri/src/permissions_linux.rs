//! Linux has no permission of this kind for an app that comes from a package: the desktop asks by
//! itself for the shortcuts and the paste. Same functions as `permissions.rs`.

use serde::Serialize;

use crate::failure::Failure;

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
#[allow(dead_code)] // the window knows the three
pub enum Microphone {
    Granted,
    NotAsked,
    Refused,
}

pub fn microphone() -> Microphone {
    Microphone::Granted
}

pub fn need_microphone() -> Result<(), Failure> {
    Ok(())
}

/// Nothing to allow beforehand: a paste that cannot be done says so.
pub fn accessibility(_ask: bool) -> bool {
    true
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
#[allow(dead_code)] // the window knows the three
pub enum Control {
    Granted,
    SomeApps,
    Refused,
}

pub fn control() -> Control {
    Control::Granted
}

pub fn control_page() -> &'static str {
    "Accessibility"
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum FnUse {}

pub fn fn_use() -> Option<FnUse> {
    None
}

/// The fn key cannot be seen.
pub fn input_monitoring() -> bool {
    false
}

pub fn ask_input_monitoring() -> bool {
    true
}

/// Linux does not say it: a dictated password stays in the history. LINUX.md warns about it.
pub fn password_field() -> bool {
    false
}

#[derive(serde::Deserialize, Clone, Copy, Debug)]
#[serde(rename_all = "kebab-case")]
pub enum Page {
    Microphone,
    Accessibility,
    InputMonitoring,
    Keyboard,
}

pub fn open_settings(_page: Page) {}
