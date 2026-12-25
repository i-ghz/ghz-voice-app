//! The rules of `Cleanup::Basic`: take away the hesitations and what the person took back, write the
//! signs and the lines that are said, tidy the spaces and the punctuation. In doubt nothing changes, so that a text can be trusted to be what
//! was said. It takes far less than a millisecond, on this Mac.

use super::prompt::Place;
use super::repair::repair;
use super::spoken;

/// Not a word in any language that Whisper knows well.
const ANYWHERE: &[&str] = &["uh", "uhh", "uhm", "umm", "erm", "euh", "heu", "ähm", "ehm"];

/// Said twice by someone who looks for the next word. "Nous nous", "de de Gaulle", "à la une une"
/// and "très très" are right as they are.
const STUTTERS: &[&str] = &["je", "et", "les", "mais", "i", "the", "and"];

/// A sentence that starts with one of these takes a capital letter. Others can be a command, a
/// file or a name that is written small.
const OPENERS: &[&str] = &[
    "je", "j", "tu", "il", "elle", "on", "nous", "vous", "ils", "elles", "c", "ce", "le", "la",
    "les", "un", "une", "est", "oui", "non", "bonjour", "salut", "merci", "i", "the", "we", "you",
    "it", "this", "that", "can", "please",
];

/// "um" is a hesitation in English, but "one" in Portuguese and "at" in German.
fn is_hesitation(word: &str, language: Option<&str>) -> bool {
    let word = word.to_lowercase();
    ANYWHERE.contains(&word.as_str())
        || is_long_euh(&word)
        || match language {
            Some("en") => word == "um",
            Some("de") => word == "äh",
            _ => false,
        }
}

/// "euuuh", "euhhh". Not "eu", which is a word.
fn is_long_euh(word: &str) -> bool {
    let rest = word.strip_prefix('e').unwrap_or_default();
    let end = rest.trim_start_matches('u');
    rest.starts_with('u') && end.starts_with('h') && end.trim_start_matches('h').is_empty()
}

/// `place`: where the text goes, if it is known.
pub fn clean(text: &str, language: Option<&str>, place: Option<Place>) -> String {
    let text = single_spaces(&without_hesitations(text, language));
    // Before `repair`: a line that ends is the end of what is taken back.
    let mut text = without_stutters(&repair(&spoken::signs(&text, place)));
    // In a command or in code, every sign counts.
    if !matches!(place, Some(Place::Terminal | Place::Editor)) {
        text = punctuation(&text, language == Some("fr"));
        text = first_capital(text);
    }
    if place == Some(Place::Terminal) {
        without_last_stop(&mut text);
    }
    text
}

fn without_hesitations(text: &str, language: Option<&str>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    // True when a capital letter went away with a hesitation: the next word takes it.
    let mut capital = false;
    while !rest.is_empty() {
        let is_letter = rest.starts_with(char::is_alphanumeric);
        let end = rest
            .find(|c: char| c.is_alphanumeric() != is_letter)
            .unwrap_or(rest.len());
        let (part, after) = rest.split_at(end);
        // "uh-huh", "l'euh" and « euh » are not alone: leave them.
        let glued = |c: char| matches!(c, '-' | '\'' | '’' | '"' | '“' | '”');
        let quoted = out.trim_end().ends_with('«');
        let alone = !quoted && !out.ends_with(glued) && !after.starts_with(glued);
        if is_letter && alone && is_hesitation(part, language) {
            capital |= part.starts_with(char::is_uppercase);
            rest = after.trim_start_matches([' ', ',', '…']);
            let first =
                out.trim_end().is_empty() || out.trim_end().ends_with(['.', '!', '?', '\n']);
            if first {
                // "Um. Can you" and "Euh... Oui": the dots belonged to the hesitation.
                rest = rest.trim_start_matches(['.', ' ']);
            } else if rest.is_empty() || rest.starts_with(['.', '!', '?']) {
                // "I think so, um." loses its comma too.
                out.truncate(out.trim_end_matches([' ', ',']).len());
            }
            continue;
        }
        if is_letter && std::mem::take(&mut capital) {
            let mut letters = part.chars();
            out.extend(letters.next().into_iter().flat_map(char::to_uppercase));
            out.push_str(letters.as_str());
        } else {
            out.push_str(part);
        }
        rest = after;
    }
    out
}

/// "je je veux" → "je veux". With a comma or a hyphen between them, both stay.
fn without_stutters(text: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for part in text.split(' ') {
        let again = out.last().is_some_and(|last| {
            last.to_lowercase() == part.to_lowercase()
                && STUTTERS.contains(&part.to_lowercase().as_str())
        });
        if !again {
            out.push(part);
        }
    }
    out.join(" ")
}

/// No space before a comma. In French, one before ? ! ; and :
fn punctuation(text: &str, french: bool) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let ends = chars.peek().is_none_or(|next| next.is_whitespace());
        if c == ',' && ends && out.ends_with(' ') {
            out.pop();
        }
        if french && matches!(c, '?' | '!' | ';' | ':') {
            // Not in an address, a path or a file.
            let word = out.rsplit(char::is_whitespace).next().unwrap_or_default();
            let is_plain = !word.contains(['/', '@', '.', ':', '_', '=']);
            let goes_on = matches!(chars.peek(), Some('?' | '!'));
            if is_plain && (ends || goes_on) && word.ends_with(|c: char| c.is_alphanumeric()) {
                out.push(' ');
            }
        }
        out.push(c);
    }
    out
}

/// Only for a whole sentence: a few words can go in the middle of another one.
fn first_capital(text: String) -> String {
    let first = text.split(|c: char| !c.is_alphanumeric()).next();
    let is_sentence = text.ends_with(['.', '!', '?']) && text.split(' ').count() > 2;
    if !is_sentence || !OPENERS.contains(&first.unwrap_or_default()) {
        return text;
    }
    let mut letters = text.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.chain(letters).collect()
}

/// A command never has a full stop.
fn without_last_stop(text: &mut String) {
    let Some(rest) = text.strip_suffix('.') else {
        return;
    };
    let is_one = !rest.contains(['.', '!', '?', '…', '\n']);
    let is_word = rest.ends_with(char::is_alphanumeric) && !rest.ends_with("etc");
    if is_one && is_word {
        text.pop();
    }
}

fn single_spaces(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.trim().chars() {
        if c != ' ' || !out.ends_with(' ') {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hesitations_go_away_with_their_punctuation() {
        for (said, written) in [
            (
                "Um, can you review it before lunch, uh, and tell me?",
                "Can you review it before lunch, and tell me?",
            ),
            ("I think so, um.", "I think so."),
            ("Um. Can you hear me", "Can you hear me"),
            ("so um yes", "so yes"),
            ("It works. Um, I think.", "It works. I think."),
            ("Um", ""),
        ] {
            assert_eq!(clean(said, Some("en"), None), written, "{said}");
        }
        assert_eq!(
            clean("Euh, est-ce que tu peux, heu, relire ?", Some("fr"), None),
            "Est-ce que tu peux, relire ?"
        );
    }

    #[test]
    fn a_word_of_another_language_is_kept() {
        assert_eq!(
            clean("Wir treffen uns um acht", Some("de"), None),
            "Wir treffen uns um acht"
        );
        assert_eq!(clean("Quero um café", Some("pt"), None), "Quero um café");
        assert_eq!(clean("Quero um café", None, None), "Quero um café");
    }

    #[test]
    fn the_rest_of_the_text_does_not_change() {
        for text in [
            "Uh-huh, nous nous sommes vus.",
            "Très très bien : 3,5 € !",
            "first line\nsecond line",
            "The umbrella is in the aerm.",
            "日本語のテキスト。",
        ] {
            assert_eq!(clean(text, Some("en"), None), text);
        }
        assert_eq!(clean("  two   spaces ", None, None), "two spaces");
    }
}
