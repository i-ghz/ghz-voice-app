//! The signs and the new lines that the person says: "Bonjour Paul, à la ligne, tu viens demain
//! point d'interrogation" → "Bonjour Paul,⏎Tu viens demain ?"
//!
//! Whisper writes most signs by itself. Here, only the names that are clear: "point", "period" and
//! "deux points" have too many other meanings. In doubt nothing changes: "ajoute un point
//! d'interrogation" talks about the sign, and "la nouvelle ligne de métro" about a train.

use super::prompt::Place;
use super::repair::NUMBERS;
use crate::text::words::{spans, words, Span};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Mark {
    /// Goes with the word before.
    Close(&'static str),
    /// Goes with the word after.
    Open(&'static str),
    Line(Line),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Line {
    /// "à la ligne": needs a pause before.
    Plain,
    /// "nouvelle ligne": needs a pause on both sides.
    Thing,
    /// "retour à la ligne": nobody says it by accident.
    Clear,
    /// "point à la ligne": the full stop too.
    Stop,
    Paragraph,
}

/// Without accents, the longest first.
const MARKS: &[(&[&str], Mark)] = &[
    (&["point", "a", "la", "ligne"], Mark::Line(Line::Stop)),
    (&["retour", "a", "la", "ligne"], Mark::Line(Line::Clear)),
    (&["saut", "de", "ligne"], Mark::Line(Line::Clear)),
    (&["a", "la", "ligne"], Mark::Line(Line::Plain)),
    (&["nouvelle", "ligne"], Mark::Line(Line::Thing)),
    (&["new", "line"], Mark::Line(Line::Thing)),
    (&["newline"], Mark::Line(Line::Thing)),
    (&["nouveau", "paragraphe"], Mark::Line(Line::Paragraph)),
    (&["new", "paragraph"], Mark::Line(Line::Paragraph)),
    (&["point", "d", "interrogation"], Mark::Close("?")),
    (&["question", "mark"], Mark::Close("?")),
    (&["point", "d", "exclamation"], Mark::Close("!")),
    (&["exclamation", "mark"], Mark::Close("!")),
    (&["exclamation", "point"], Mark::Close("!")),
    (&["points", "de", "suspension"], Mark::Close("…")),
    (&["point", "virgule"], Mark::Close(";")),
    (&["virgule"], Mark::Close(",")),
    (&["ouvrez", "les", "guillemets"], Mark::Open("« ")),
    (&["ouvre", "les", "guillemets"], Mark::Open("« ")),
    (&["fermez", "les", "guillemets"], Mark::Close(" »")),
    (&["ferme", "les", "guillemets"], Mark::Close(" »")),
    (&["ouvrez", "la", "parenthese"], Mark::Open("(")),
    (&["ouvre", "la", "parenthese"], Mark::Open("(")),
    (&["fermez", "la", "parenthese"], Mark::Close(")")),
    (&["ferme", "la", "parenthese"], Mark::Close(")")),
];

/// After one of these, the sign is a thing that the person talks about.
const NAMED: &[&str] = &[
    "le", "la", "les", "l", "un", "une", "du", "des", "de", "d", "ce", "cet", "cette", "ces",
    "mon", "ma", "ton", "ta", "son", "sa", "notre", "votre", "au", "aux", "chaque", "aucun",
    "aucune", "avec", "sans", "par", "pour", "en", "mot", "signe", "trois", "3", "the", "a", "an",
    "this", "that", "any", "no", "of", "with", "without", "my", "your", "each", "every", "three",
];

/// Before one of these, "ligne" is a line of something.
const LINE_OF: &[&str] = &[
    "de",
    "du",
    "des",
    "d",
    "of",
    "qui",
    "que",
    "that",
    "pour",
    "for",
    "dans",
    "in",
    "sur",
    "suivante",
    "precedente",
    "automatique",
    "pres",
    "numero",
    "number",
    "items",
];

/// A new sentence can start with one of these.
const STARTS: &[&str] = &[
    "je", "j", "tu", "il", "elle", "on", "nous", "vous", "ils", "elles", "c", "ce", "i", "we",
    "you", "it", "the", "this",
];

/// "Bonjour Paul," and "Cordialement," keep their comma at the end of a line. "Du lait," does not.
const KEEPS_COMMA: &[&str] = &[
    "bonjour",
    "bonsoir",
    "salut",
    "coucou",
    "cher",
    "chere",
    "chers",
    "cheres",
    "madame",
    "monsieur",
    "hello",
    "hi",
    "hey",
    "dear",
    "cordialement",
    "amicalement",
    "bien",
    "merci",
    "best",
    "kind",
    "regards",
    "thanks",
];

const PAUSE: &[char] = &[',', '.', '!', '?', '…', ';', ':', '\n'];

/// At the end of a dictation, when the settings allow it: presses Return after the text.
const ENTER: &[&[&str]] = &[
    &["appuie", "sur", "entree"],
    &["appuyez", "sur", "entree"],
    &["press", "enter"],
    &["press", "return"],
];

/// "On y va, appuie sur Entrée." → "On y va" and true. Only the last words, after a pause:
/// "to send it, you press enter" is a sentence.
pub fn take_enter(text: &str) -> (&str, bool) {
    let said = Said {
        text,
        spans: spans(text),
    };
    let count = said.spans.len();
    let first = ENTER.iter().find_map(|name| {
        let first = count.checked_sub(name.len())?;
        let is_here = (0..name.len()).all(|k| said.word(first + k) == name[k]);
        (is_here && said.paused_before(first)).then_some(first)
    });
    let Some(first) = first else {
        return (text, false);
    };
    let before = &text[..said.spans[first].start];
    (before.trim_end_matches([' ', ',']), true)
}

/// Not in a terminal: there, a new line can start a command that is not finished.
pub fn signs(text: &str, place: Option<Place>) -> String {
    match place {
        Some(Place::Terminal) => text.to_owned(),
        place => write_signs(text, place != Some(Place::Editor)),
    }
}

/// `prose`: a new sentence takes a capital letter. Not in code.
fn write_signs(text: &str, prose: bool) -> String {
    let said = Said {
        text,
        spans: spans(text),
    };
    let mut out = String::with_capacity(text.len());
    let mut capital = false;
    let (mut copied, mut i) = (0, 0);
    while i < said.spans.len() {
        let Some((length, mark)) = said.mark(i) else {
            i += 1;
            continue;
        };
        push(&mut out, &text[copied..said.spans[i].start], &mut capital);
        i += length;
        let end = said.spans[i - 1].end;
        let mut rest = &text[end..];
        match mark {
            Mark::Line(line) => {
                end_line(&mut out, line);
                rest = rest.trim_start_matches([' ', ',', '.', '…', ';']);
                capital = prose;
                // "À la ligne, tiret, du lait": a list.
                let is_dash = matches!(said.word(i), "tiret" | "dash");
                if is_dash && said.spans[i].start == text.len() - rest.len() {
                    out.push_str("- ");
                    rest = &text[said.spans[i].end..];
                    rest = rest.trim_start_matches([' ', ',', '.', '…']);
                    i += 1;
                }
            }
            Mark::Open(sign) => {
                out.truncate(out.trim_end_matches([' ', ',']).len());
                if !out.is_empty() && !out.ends_with('\n') {
                    out.push(' ');
                }
                out.push_str(sign);
                rest = rest.trim_start_matches([' ', ',', '.', '…', ':']);
            }
            Mark::Close(sign) => {
                let is_end = matches!(sign, "?" | "!" | "…" | ";");
                // "Demain. Point d'interrogation." is one sentence.
                let before: &[char] = if is_end {
                    &[' ', ',', '.', '…']
                } else {
                    &[' ', ',']
                };
                out.truncate(out.trim_end_matches(before).len());
                out.push_str(sign);
                let after: &[char] = if is_end {
                    &[' ', ',', '.', '…', '?', '!', ';']
                } else {
                    &[' ', ',']
                };
                rest = rest.trim_start_matches(after);
                if rest.starts_with(|c: char| !PAUSE.contains(&c) && c != ')') {
                    out.push(' ');
                }
                capital = capital || (prose && matches!(sign, "?" | "!"));
            }
        }
        copied = text.len() - rest.len();
    }
    push(&mut out, &text[copied..], &mut capital);
    out
}

/// Adds a part of the text. Its first letter becomes a capital one if `capital` says so.
fn push(out: &mut String, part: &str, capital: &mut bool) {
    let first = part.char_indices().find(|(_, c)| c.is_alphanumeric());
    let Some((at, letter)) = first.filter(|_| *capital) else {
        out.push_str(part);
        return;
    };
    *capital = false;
    out.push_str(&part[..at]);
    out.extend(letter.to_uppercase());
    out.push_str(&part[at + letter.len_utf8()..]);
}

fn end_line(out: &mut String, line: Line) {
    let last = out.rsplit('\n').next().unwrap_or_default();
    let last = words(last);
    let is_greeting = last.len() <= 4
        && last
            .iter()
            .any(|word| KEEPS_COMMA.contains(&word.as_str()) || word == "bientot");
    let comma: &[char] = if is_greeting { &[' '] } else { &[' ', ','] };
    out.truncate(out.trim_end_matches(comma).len());
    if line == Line::Stop {
        out.truncate(out.trim_end_matches([' ', ',']).len());
        if out.ends_with(char::is_alphanumeric) {
            out.push('.');
        }
    }
    out.push('\n');
    if line == Line::Paragraph {
        out.push('\n');
    }
}

struct Said<'a> {
    text: &'a str,
    spans: Vec<Span>,
}

impl Said<'_> {
    fn word(&self, i: usize) -> &str {
        self.spans.get(i).map_or("", |span| &span.word)
    }

    /// What is between the word `i` and the one after.
    fn gap(&self, i: usize) -> &str {
        let end = self.spans.get(i + 1).map_or(self.text.len(), |s| s.start);
        &self.text[self.spans[i].end..end]
    }

    /// The mark whose name starts at the word `i`, and its number of words.
    fn mark(&self, i: usize) -> Option<(usize, Mark)> {
        let is_here = |name: &[&str]| {
            (0..name.len()).all(|k| self.word(i + k) == name[k])
                && (0..name.len() - 1).all(|k| !self.gap(i + k).contains(PAUSE))
        };
        let (name, mark) = MARKS.iter().find(|(name, _)| is_here(name))?;
        let length = name.len();
        let is_meant = match mark {
            Mark::Line(line) => self.is_line(i, i + length, *line),
            Mark::Close(",") => !self.is_named(i) && !self.is_decimal(i),
            Mark::Close(_) => !self.is_named(i),
            Mark::Open(_) => true,
        };
        is_meant.then_some((length, *mark))
    }

    fn paused_before(&self, i: usize) -> bool {
        i == 0 || self.gap(i - 1).contains(PAUSE)
    }

    /// "Un point d'interrogation", "the question mark".
    fn is_named(&self, i: usize) -> bool {
        !self.paused_before(i) && NAMED.contains(&self.word(i - 1))
    }

    /// "Trois virgule cinq".
    fn is_decimal(&self, i: usize) -> bool {
        let is_number = |word: &str| {
            word.starts_with(|c: char| c.is_ascii_digit())
                || NUMBERS.contains(&word)
                || matches!(word, "zero" | "un")
        };
        i > 0 && is_number(self.word(i - 1)) && is_number(self.word(i + 1))
    }

    /// `next`: the word after the name.
    fn is_line(&self, i: usize, next: usize, line: Line) -> bool {
        let word = self.word(next);
        let paused_after = word.is_empty() || self.gap(next - 1).contains(PAUSE);
        let is_of = !paused_after
            && (LINE_OF.contains(&word) || word.starts_with(|c: char| c.is_ascii_digit()));
        // "Nouvelle ligne ouverte à Paris": the first words are a title more often than an order.
        if is_of || self.is_named(i) || (i == 0 && !paused_after) {
            return false;
        }
        match line {
            Line::Plain => self.paused_before(i),
            Line::Thing => self.paused_before(i) && (paused_after || STARTS.contains(&word)),
            Line::Clear | Line::Paragraph => true,
            // "C'est non, point à la ligne." ends a talk, not a line.
            Line::Stop => !word.is_empty(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_and_signs_are_written() {
        for (said, written) in [
            ("Nouvelle ligne.", "\n"),
            (
                "Bonjour Paul, à la ligne, je t'envoie le devis. À la ligne. Merci.",
                "Bonjour Paul,\nJe t'envoie le devis.\nMerci.",
            ),
            (
                "Du lait, à la ligne, du pain, nouvelle ligne, des œufs.",
                "Du lait\nDu pain\nDes œufs.",
            ),
            (
                "À acheter : à la ligne, tiret, lait, à la ligne, tiret, pain.",
                "À acheter :\n- Lait\n- Pain.",
            ),
            (
                "C'est prêt point à la ligne on part demain.",
                "C'est prêt.\nOn part demain.",
            ),
            (
                "Première idée. Nouveau paragraphe. Deuxième idée.",
                "Première idée.\n\nDeuxième idée.",
            ),
            (
                "Tu viens demain point d'interrogation oui point d'exclamation",
                "Tu viens demain? Oui!",
            ),
            (
                "Tu viens demain. Point d'interrogation.",
                "Tu viens demain?",
            ),
            ("Oui virgule je viens.", "Oui, je viens."),
            (
                "Il a dit : ouvrez les guillemets, on verra, fermez les guillemets.",
                "Il a dit : « on verra ».",
            ),
            (
                "Le devis, ouvrez la parenthèse, en euros, fermez la parenthèse, est prêt.",
                "Le devis (en euros) est prêt.",
            ),
            (
                "Hi Sam, new line, can we talk question mark",
                "Hi Sam,\nCan we talk?",
            ),
            ("One. New paragraph. Two.", "One.\n\nTwo."),
        ] {
            assert_eq!(write_signs(said, true), written, "{said}");
        }
        assert_eq!(
            write_signs("// first, new line, // second", false),
            "// first\n// second"
        );
    }

    #[test]
    fn return_is_pressed_only_after_the_last_words() {
        for (said, rest) in [
            ("Lance les tests, appuie sur Entrée.", "Lance les tests"),
            ("Is it done? Press enter.", "Is it done?"),
            ("Appuyez sur entrée", ""),
        ] {
            assert_eq!(take_enter(said), (rest, true), "{said}");
        }
        for said in [
            "",
            "To send it, you press enter.",
            "Press enter, then wait.",
            "J'appuie sur entrée.",
        ] {
            assert_eq!(take_enter(said), (said, false));
        }
    }

    #[test]
    fn talking_about_a_sign_or_a_line_changes_nothing() {
        for said in [
            "",
            "Ajoute un point d'interrogation à la fin.",
            "Il manque la virgule après le nom.",
            "C'est exact à la virgule près.",
            "Le taux est de trois virgule cinq.",
            "La nouvelle ligne de métro ouvre lundi.",
            "Nouvelle ligne ouverte à Paris.",
            "On lance une nouvelle ligne, et un nouveau paragraphe.",
            "Le retour à la ligne automatique est actif.",
            "Il pêche à la ligne le dimanche.",
            "Regarde l'erreur, à la ligne 42.",
            "C'est non, point à la ligne.",
            "Mets trois points de suspension.",
            "Add a new line of code.",
            "The question mark is missing.",
            "Il reste deux points à voir.",
        ] {
            assert_eq!(write_signs(said, true), said);
        }
    }
}
