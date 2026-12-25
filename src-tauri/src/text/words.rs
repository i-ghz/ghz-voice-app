//! Finds words in a text whatever their case and accents, and writes others in their place.

use crate::settings::Word;

/// A word, in lower case and without accents, and where it is, in bytes.
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub word: String,
}

/// Lower case, without accents: "Révue" and "revue" are the same word.
fn fold(word: &str) -> String {
    word.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'à' | 'â' | 'ä' | 'á' | 'ã' | 'å' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' | 'í' | 'ì' => 'i',
            'ô' | 'ö' | 'ó' | 'õ' | 'ò' => 'o',
            'ù' | 'û' | 'ü' | 'ú' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            other => other,
        })
        .collect()
}

/// Letters and digits. An apostrophe and a hyphen separate two words, so that "API" is found in
/// "l'API" and "post grès" in "post-grès".
pub fn spans(text: &str) -> Vec<Span> {
    let mut found = Vec::new();
    let mut start = None;
    for (at, c) in text.char_indices().chain([(text.len(), ' ')]) {
        match (c.is_alphanumeric(), start) {
            (true, None) => start = Some(at),
            (false, Some(from)) => {
                found.push(Span {
                    start: from,
                    end: at,
                    word: fold(&text[from..at]),
                });
                start = None;
            }
            _ => {}
        }
    }
    found
}

pub fn words(text: &str) -> Vec<String> {
    spans(text).into_iter().map(|span| span.word).collect()
}

/// Some words, and what to write in their place.
pub struct Rule<'a> {
    pub find: Vec<String>,
    pub write: &'a str,
}

/// Applies the rules once, from left to right. Where several match, the longest wins.
/// The words of a rule must follow each other: a comma or a full stop between them is no match.
pub fn replace(text: &str, mut rules: Vec<Rule>) -> String {
    rules.retain(|rule| !rule.find.is_empty());
    rules.sort_by_key(|rule| std::cmp::Reverse(rule.find.len()));
    let spans = spans(text);
    let follows = |a: &Span, b: &Span| {
        text[a.end..b.start]
            .chars()
            .all(|c| c.is_whitespace() || matches!(c, '-' | '\'' | '’'))
    };
    let mut out = String::with_capacity(text.len());
    let (mut copied, mut i) = (0, 0);
    while i < spans.len() {
        let rule = rules.iter().find(|rule| {
            spans.get(i..i + rule.find.len()).is_some_and(|here| {
                here.iter().map(|s| &s.word).eq(rule.find.iter())
                    && here.windows(2).all(|two| follows(&two[0], &two[1]))
            })
        });
        let Some(rule) = rule else {
            i += 1;
            continue;
        };
        out.push_str(&text[copied..spans[i].start]);
        out.push_str(rule.write);
        i += rule.find.len();
        copied = spans[i - 1].end;
    }
    out + &text[copied..]
}

/// The personal dictionary.
pub fn apply(text: &str, dictionary: &[Word]) -> String {
    let rules = dictionary.iter().flat_map(|word| {
        // What is already well written stays. Without this rule, "acme" -> "Acme Cloud" would
        // turn "Acme Cloud" into "Acme Cloud Cloud".
        [&word.heard, &word.written].map(|find| Rule {
            find: words(find),
            write: &word.written,
        })
    });
    replace(text, rules.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dictionary(pairs: &[(&str, &str)]) -> Vec<Word> {
        let word = |(heard, written): &(&str, &str)| Word {
            heard: heard.to_string(),
            written: written.to_string(),
        };
        pairs.iter().map(word).collect()
    }

    #[test]
    fn a_word_is_found_whatever_its_case_and_accents() {
        let mine = dictionary(&[("post gres", "Postgres"), ("api", "API")]);
        assert_eq!(
            apply("Le Post-Grès de l'api.", &mine),
            "Le Postgres de l'API."
        );
        assert_eq!(apply("post  grès", &mine), "Postgres");
    }

    #[test]
    fn only_whole_words_that_follow_each_other_are_replaced() {
        let mine = dictionary(&[("cat", "dog"), ("call start", "cold start")]);
        assert_eq!(apply("concatenate the cat", &mine), "concatenate the dog");
        assert_eq!(
            apply("End the call. Start again.", &mine),
            "End the call. Start again."
        );
    }

    #[test]
    fn the_longest_wins_and_what_is_right_already_stays() {
        let mine = dictionary(&[("acme", "Acme Cloud"), ("acme box", "AcmeBox")]);
        assert_eq!(
            apply("acme and Acme Cloud", &mine),
            "Acme Cloud and Acme Cloud"
        );
        assert_eq!(apply("an acme box", &mine), "an AcmeBox");
    }

    #[test]
    fn a_text_without_a_match_does_not_change() {
        let text = "Rien à changer ici… 日本語 🙂";
        assert_eq!(apply(text, &dictionary(&[("nothing", "x")])), text);
        assert_eq!(apply(text, &[]), text);
        assert_eq!(apply("", &dictionary(&[("a", "b")])), "");
    }
}
