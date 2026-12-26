//! From a sound to a text, on this Mac or with a service.

pub mod ahead;
pub mod local;
pub mod models;

/// What a speech model heard.
#[derive(Debug, Default, PartialEq)]
pub struct Heard {
    pub text: String,
    /// A code of two letters, when it is known.
    pub language: Option<String>,
}
