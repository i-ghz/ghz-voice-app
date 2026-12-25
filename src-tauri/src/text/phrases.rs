//! Phrases: say a few words, get a text you wrote before.

use super::words::{replace, words, Rule};
use crate::settings::Phrase;

/// The text of the phrase, when the dictation is this phrase and nothing else.
pub fn whole<'a>(heard: &str, phrases: &'a [Phrase]) -> Option<&'a str> {
    let heard = words(heard);
    let phrase = phrases
        .iter()
        .find(|p| !heard.is_empty() && words(&p.said) == heard)?;
    Some(&phrase.text)
}

/// Writes the phrases that are said inside a sentence. One of a single word only works alone:
/// it is too easy to say by accident.
pub fn inside(text: &str, phrases: &[Phrase]) -> String {
    let rules = phrases
        .iter()
        .map(|phrase| Rule {
            find: words(&phrase.said),
            write: &phrase.text,
        })
        .filter(|rule| rule.find.len() > 1);
    replace(text, rules.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn phrase(said: &str, text: &str) -> Phrase {
        Phrase {
            said: said.into(),
            text: text.into(),
        }
    }

    #[test]
    fn a_dictation_that_is_only_the_phrase_gives_its_text() {
        let mine = [phrase("mon adresse", "1 Example Street, Exampletown")];
        for heard in ["Mon adresse.", "mon  ADRESSE !"] {
            assert_eq!(whole(heard, &mine), Some("1 Example Street, Exampletown"));
        }
        assert_eq!(whole("Mon adresse est longue", &mine), None);
        assert_eq!(whole("", &mine), None);
    }

    #[test]
    fn a_phrase_inside_a_sentence_is_written_where_it_is_said() {
        let mine = [
            phrase("ma signature", "Sam, Example Ltd"),
            phrase("prompt revue", "Relis ce code."),
        ];
        assert_eq!(
            inside("Merci beaucoup, ma signature.", &mine),
            "Merci beaucoup, Sam, Example Ltd."
        );
        assert_eq!(
            inside("Prompt révue puis lance les tests", &mine),
            "Relis ce code. puis lance les tests"
        );
    }

    #[test]
    fn a_phrase_of_one_word_only_works_alone() {
        let mine = [phrase("signature", "Sam")];
        assert_eq!(whole("Signature.", &mine), Some("Sam"));
        let sentence = "Ajoute ta signature en bas";
        assert_eq!(inside(sentence, &mine), sentence);
    }
}
