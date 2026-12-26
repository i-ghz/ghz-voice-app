# Changelog

## Unreleased

- A long history is drawn and searched faster.
- macOS 27.3: the permission to paste has its new name and its new steps. When it is given for a few apps only, the app says so and copies the text. Before, the text was pasted nowhere.
- The first page explains more: a permission that was taken back, a restart that macOS waits for, an app that runs from its disk image, fn that macOS also uses, a download that failed. It keeps the last message of the bar.
- "Copy only" and "Do without" start without the permission to paste or the one for fn.
- One value of `settings.json` that cannot be read no longer resets the others, the dictionary and the phrases. The app says what happened.
- A change of the settings that cannot be saved also gives back the old shortcuts.
- With the keyboard, a step that is done leads to the next one.
- The settings show the version.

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
