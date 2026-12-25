//! What a speech model answers when nobody spoke.
//!
//! Whisper learned from subtitles. On a silence, a click or a fan it can answer ".", a credit of
//! a subtitle site, or "Thank you.". Pasting that at the cursor would be wrong.

use super::words::words;

/// Never dictated alone, however long the recording is.
const CREDITS: &[&str] = &[
    "blank audio",
    "sous titrage",
    "sous titres",
    "radio canada",
    "amara org",
    "merci d avoir regarde",
    "thanks for watching",
    "thank you for watching",
    "abonnez vous",
];

/// Real words, so they are only refused when there was almost no sound.
const POLITE: &[&str] = &[
    "thank you",
    "thanks",
    "you",
    "bye",
    "merci",
    "gracias",
    "danke",
    "grazie",
    "obrigado",
];
const ALMOST_NO_SOUND_MS: u64 = 300;

/// `voiced_ms`: how long there was a sound, from `audio::analysis`.
pub fn said_nothing(text: &str, voiced_ms: u64) -> bool {
    let text = words(text).join(" ");
    text.is_empty()
        || CREDITS.contains(&text.as_str())
        || (voiced_ms < ALMOST_NO_SOUND_MS && POLITE.contains(&text.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_whisper_invents_on_a_silence_is_refused() {
        // The first three came out of the real models, on a noise and on a click.
        for text in [
            ".",
            "[BLANK_AUDIO]",
            "Gracias.",
            "Thanks for watching!",
            " ",
            "♪",
        ] {
            assert!(said_nothing(text, 20), "{text}");
        }
        assert!(said_nothing("Sous-titrage", 5000));
    }

    #[test]
    fn a_sentence_is_never_refused_for_the_words_it_contains() {
        assert!(!said_nothing("Thank you.", 600));
        assert!(!said_nothing(
            "Les sous-titres de cette vidéo sont incorrects.",
            20
        ));
        assert!(!said_nothing("Please subscribe to the updates.", 20));
    }
}
