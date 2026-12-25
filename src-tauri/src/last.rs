//! The last text that was written, in memory only: to write it again where the person wants it, and
//! to put a space between two dictations that follow each other.

use std::time::Instant;

use crate::front_app::{touched_since, App};
use crate::history::Entry;
use crate::settings::Settings;

pub struct Last {
    pub text: String,
    /// The app it was pasted in, and when. `None`: it was only copied, or nobody knows the app.
    pub pasted: Option<(String, Instant)>,
}

impl Last {
    /// `text`, with a space before it when it goes on right after this one: same app, and no key
    /// and no click since.
    pub fn followed_by(&self, text: &str, app: Option<&App>) -> String {
        let goes_on = match (&self.pasted, app) {
            (Some((id, at)), Some(app)) => {
                *id == app.id && needs_space(&self.text, text) && !touched_since(*at)
            }
            _ => false,
        };
        if goes_on {
            format!(" {text}")
        } else {
            text.to_owned()
        }
    }
}

/// "Hello." and "How are you?" do. Not a new line, a bracket, or a language without spaces.
fn needs_space(before: &str, after: &str) -> bool {
    let spaced = |c: char| (c as u32) < 0x2E80;
    let ends = before.chars().next_back().is_some_and(|c| {
        spaced(c) && !c.is_whitespace() && !matches!(c, '(' | '[' | '/' | '-' | '\'' | '’')
    });
    let starts = after
        .chars()
        .next()
        .is_some_and(|c| spaced(c) && (c.is_alphanumeric() || matches!(c, '«' | '“' | '"' | '(')));
    ends && starts
}

/// What to write again: the last text since the app started, else the newest of the history.
pub fn text(
    last: Option<&Last>,
    settings: &Settings,
    history: impl FnOnce() -> Vec<Entry>,
) -> Option<String> {
    let kept = || history().into_iter().next().map(|entry| entry.cleaned);
    last.map(|last| last.text.clone())
        .or_else(|| settings.keep_history.then(kept).flatten())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_sentences_get_a_space_and_two_lines_do_not() {
        for (before, after, wanted) in [
            ("Hello.", "How are you?", true),
            ("Il a dit", "« oui »", true),
            ("One\n", "Two", false),
            ("Hello", ", Sam", false),
            ("(", "one)", false),
            ("Hello.", "\n", false),
            ("こんにちは。", "元気ですか", false),
            ("", "Hello", false),
        ] {
            assert_eq!(needs_space(before, after), wanted, "{before} {after}");
        }
    }

    #[test]
    fn a_text_for_another_app_stays_as_it_is() {
        let app = |id: &str| App {
            id: id.into(),
            name: String::new(),
        };
        let mut last = Last {
            text: "Hello.".into(),
            pasted: Some(("mail".into(), Instant::now())),
        };
        assert_eq!(last.followed_by("Two.", Some(&app("chat"))), "Two.");
        assert_eq!(last.followed_by("Two.", None), "Two.");
        last.pasted = None;
        assert_eq!(last.followed_by("Two.", Some(&app("mail"))), "Two.");
    }

    #[test]
    fn after_a_restart_the_last_text_comes_from_the_history() {
        let entry = Entry {
            timestamp: 1,
            raw: "um two".into(),
            cleaned: "Two.".into(),
            app_name: None,
            total_ms: None,
        };
        let last = Last {
            text: "One.".into(),
            pasted: None,
        };
        let on = Settings::default();
        let off = Settings {
            keep_history: false,
            ..Settings::default()
        };
        let all = || vec![entry.clone()];
        assert_eq!(text(Some(&last), &on, all).as_deref(), Some("One."));
        assert_eq!(text(None, &on, all).as_deref(), Some("Two."));
        assert_eq!(text(None, &off, all), None);
        assert_eq!(text(None, &on, Vec::new), None);
    }
}
