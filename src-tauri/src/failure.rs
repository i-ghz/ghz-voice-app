//! A problem, said twice: in plain words for the person, and in short for the log.

/// `shown` goes in the window. It can hold the answer of a service, so it is never logged.
#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    pub shown: String,
    pub logged: String,
}

impl Failure {
    pub fn new(shown: impl Into<String>, logged: impl Into<String>) -> Self {
        Self {
            shown: shown.into(),
            logged: logged.into(),
        }
    }
}

/// Shift, Control or Option stayed down: nothing was pasted, and the clipboard is as it was.
#[derive(Debug)]
pub struct KeysDown;

impl std::fmt::Display for KeysDown {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("Shift, Control or Option stayed down")
    }
}

impl std::error::Error for KeysDown {}
