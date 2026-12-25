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
