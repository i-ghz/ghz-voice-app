//! A text model must only correct a dictation. Sometimes it answers it, explains it, or drops a
//! part. This is where such an answer is refused, and the words of the person are kept.

use crate::text::words::words;

/// Without the characters that nobody can say, except a new line and a tab. In a terminal, some of
/// them are commands, and what a service answers is pasted there.
pub fn only_text(text: &str) -> String {
    let is_text = |c: &char| !c.is_control() || matches!(c, '\n' | '\t');
    text.chars().filter(is_text).collect()
}

/// On one line. In a terminal, a new line runs what is before it.
pub fn one_line(text: &str) -> String {
    let lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    lines.collect::<Vec<_>>().join(" ")
}

/// Takes away what a model can put around its answer.
pub fn unwrap(answer: &str) -> &str {
    let mut text = answer.trim();
    if let Some((_, after)) = text
        .strip_prefix("<think>")
        .and_then(|thought| thought.split_once("</think>"))
    {
        text = after.trim_start();
    }
    text = text.strip_prefix("<raw_transcript>").unwrap_or(text);
    text = text.strip_suffix("</raw_transcript>").unwrap_or(text);
    text.trim()
}

/// More than half of the words of `answer` were not said: a translation, or something invented.
fn is_mostly_new(said: &str, answer: &str) -> bool {
    let (said, answer) = (words(said), words(answer));
    let new = answer.iter().filter(|word| !said.contains(word)).count();
    answer.len() >= 6 && new * 2 > answer.len()
}

/// True when `answer` is not `said`, corrected. A sentence of the list only counts when the
/// person did not say it.
pub fn is_not_a_correction(said: &str, answer: &str) -> bool {
    const MARKERS: &[&str] = &[
        // clarification requests
        "peux-tu préciser",
        "peux tu préciser",
        "pouvez-vous préciser",
        "pourriez-vous préciser",
        "préciser à quel",
        "à quel texte fais-tu référence",
        "à quel texte ou quelle tâche",
        "could you clarify",
        "can you clarify",
        "please clarify",
        "which text are you referring",
        "what text are you referring",
        // refusals / AI self-reference
        "je n'ai pas accès",
        "je ne vois pas le texte",
        "en tant qu'ia",
        "en tant qu'assistant",
        "je suis une ia",
        "je suis un assistant",
        "as an ai",
        "i'm an ai",
        "i am an ai",
        "i don't have access",
        "i do not have access",
        "i'm sorry, but",
        "désolé, mais je",
        // meta commentary around the rewrite
        "voici le texte",
        "voici la version",
        "here is the cleaned",
        "here's the cleaned",
        "here is the corrected",
        "texte corrigé :",
        "cleaned text:",
        // eagerness to help instead of rewriting
        "i'd be happy to",
        "i would be happy to",
        "je serais ravi",
    ];

    let said_lower = said.to_lowercase();
    let answer_lower = answer.to_lowercase();
    let is_a_reply = MARKERS
        .iter()
        .any(|marker| answer_lower.contains(marker) && !said_lower.contains(marker));

    let is_new = is_mostly_new(said, answer);
    // A correction takes hesitations away. It never doubles a text, and it never halves a long one.
    let (said, answer) = (said.chars().count(), answer.chars().count());
    is_a_reply || is_new || answer > said * 2 + 120 || (said > 200 && answer < said / 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_is_refused_and_a_correction_is_kept() {
        assert!(is_not_a_correction(
            "relis le texte",
            "Peux-tu préciser à quel texte tu fais référence ?"
        ));
        assert!(is_not_a_correction("fix it", "As an AI, I cannot see it."));
        assert!(!is_not_a_correction(
            "on part mardi non jeudi",
            "On part jeudi."
        ));
        assert!(!is_not_a_correction(
            "could you clarify what you mean",
            "Could you clarify what you mean?"
        ));
        assert!(is_not_a_correction(
            "est-ce que tu peux relire le contrat demain",
            "Can you read the contract again tomorrow?"
        ));
        assert!(!is_not_a_correction(
            "faut que je mèrge la poule requête avant de pousser sur la main",
            "Faut que je merge la pull request avant de push sur main."
        ));
    }

    #[test]
    fn an_answer_far_from_the_length_of_the_text_is_refused() {
        let said = "one more sentence that matters ".repeat(20);
        assert!(is_not_a_correction(&said, "A summary."));
        assert!(is_not_a_correction("hello", &"word ".repeat(60)));
        assert!(!is_not_a_correction(&said, &said));
    }

    #[test]
    fn a_command_for_a_terminal_becomes_plain_text() {
        assert_eq!(
            only_text("list\x1b[201~ it\r\n\tnow\u{9b}1m"),
            "list[201~ it\n\tnow1m"
        );
    }

    #[test]
    fn what_a_model_puts_around_its_answer_goes_away() {
        assert_eq!(
            unwrap("<raw_transcript>\nHello.\n</raw_transcript>"),
            "Hello."
        );
        assert_eq!(unwrap("<think>He says hello.</think>\n\nHello."), "Hello.");
        assert_eq!(unwrap(" Hello. "), "Hello.");
    }
}
