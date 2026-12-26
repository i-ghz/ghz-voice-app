# Changelog

## Unreleased

- A long history is drawn and searched faster.
- The text comes about twice as fast after the key, and four times as fast after a minute of speech: Whisper starts to read while you talk.
- A short last word after a pause is written. Whisper dropped it.
- The end of the last syllable is recorded when the key comes up a little too soon, and a weak first word is kept.
- When a microphone is unplugged or changes its rate, the recording goes on with what is there. A full disk does not stop it.
- A steady noise, like a fan, is no longer written as a word.
- A text model or a service that does not answer holds the text for six to thirty seconds, not sixty. When the speech service fails, Whisper on the Mac writes the dictation if a model is there.
- A model file that is cut short is refused. It could stop the app.

## 0.2.0 (2026-12-25)

The first public version. GHZ Voice was a paid app with a server; this one has neither.

- Whisper runs on the Mac, with Metal. The app downloads the model you choose and checks its SHA-256.
- A service with an OpenAI-compatible address can do it too, with your own key, kept in the keychain.
- The clean-up uses simple rules. A text model in Ollama or in a service is a choice.
- The clipboard gets back what was in it after each paste, in every format.
- Press fn twice to talk without holding it.
- Phrases: say a few words, get a text that you wrote before.
- The history can be turned off and erased, line by line or all at once.
- When the microphone is unplugged or the disk is full, what was heard until then is written.
- What is dictated in a password field is not kept in the history.
- New windows: dictations, words, settings, and a small bar.
- The settings, the dictionary and the history of version 0.1 are read and kept. Its keys and its account are not.
- Gone: the login, the licence, the server, the updates by themselves, and the versions for Windows and Linux.
