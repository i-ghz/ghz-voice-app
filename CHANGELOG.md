# Changelog

## 0.3.0 (2026-12-27)

The [check](CONTRIBUTING.md) passes on all of this. What needs a hand on the keyboard is in "Not tried yet", in the [README](README.md#not-tried-yet).

The microphone:

- It listens about 0.2 second after the key, where it took 1.3 to 1.4 seconds. Measured on an M4 Max with a Studio Display, a USB audio interface and a camera, all off before each try. The first time after the start of the app takes about half a second. The microphones were opened one after the other: they now open together, the first one listens, and the others join it with what it already heard. Your first words are no longer lost, and the app still keeps the microphone that hears you best.
- The bar comes at once, and says "Starting" until a microphone listens.

The mouse:

- The wheel button and the side buttons can be a shortcut: in Settings, click "Change" and press the button. For "Start and stop", click once to start and once to stop, or hold the button while you talk. The other apps do not get that click, so a browser does not change its page.

The words:

- The text comes about twice as fast after the key, and four times as fast after a minute of speech: Whisper starts to read while you talk. Measured on an M4 Max, on sound files.
- A short last word after a pause is written. Whisper dropped it.
- The end of the last syllable is recorded when the key comes up a little too soon, and a weak first word is kept.
- A steady noise, like a fan, is no longer written as a word. A short answer in the middle of it is.
- When a microphone is unplugged or changes its rate, the recording goes on with what is there. A full disk does not stop it.
- A text model or a service that does not answer holds the text for six to thirty seconds, not sixty. When the speech service fails, Whisper on the Mac writes the dictation if a model is there.
- A model file that is cut short is refused. It could stop the app.

The keys:

- fn is watched again by itself after a sleep, or when Input Monitoring was turned off and on: no need to open the window or to start the app again.
- The app does not ask macOS every two seconds any more if it still sees fn. In another dictation app, that question stopped the whole Mac after some days.
- fn and an arrow, fn and delete, or fn and F5 do not write a text any more, and two of them do not start a recording.
- A program that presses Command V while you hold fn does not cut your dictation.
- When macOS forgets to say that you let go of a shortcut, the recording ends all the same.
- On the lock screen, a key does not open the microphone, and a dictation ends when you lock the Mac.
- When you lock the Mac, the microphone closes within a quarter of a second. It took up to two seconds, and then waited for the end of the last word.
- A sleep ends the dictation. The microphone could come back by itself, or another one, when the Mac woke up. What you said before is written.
- One shortcut that cannot be had does not stop the others and fn. The app says when macOS keeps one for itself, like Command Space.

The paste:

- macOS 27.3: the permission to paste has its new name and its new steps. When it is given for a few apps only, the app says so and copies the text. Before, the text was pasted nowhere.
- The text waits until you let go of Shift, Control and Option: with them, Command V was another shortcut, and nothing was written.
- When you hold one of them for thirty seconds, the text goes to the history, and what you had copied stays in the clipboard. It was replaced by the text. Without the history, it still is.
- When another app comes in front during that wait, neither the text nor Return goes to it: the text is in the clipboard.
- Command V says that it is the left Command key, for the apps that only look at that one, like the ones made with Flutter.
- The clipboard comes back after two seconds, for the apps that are slow to read it, and the text is marked to stay out of the history of Spotlight.
- In a terminal, a new line that a text model or a service wrote becomes a space: it could run a command. The new lines of your own phrases stay.
- An app that you closed while you were talking is not started again: the text is in the clipboard.

The window:

- The first page explains more: a permission that was taken back, a restart that macOS waits for, an app that runs from its disk image, fn that macOS also uses, a download that failed. It keeps the last message of the bar.
- "Copy only" and "Do without" start without the permission to paste or the one for fn.
- One value of `settings.json` that cannot be read no longer resets the others, the dictionary and the phrases. The app says what happened.
- When the address of your service cannot be read, the app goes back to Whisper on the Mac and the simple clean-up. It never takes another service instead.
- A change of the settings that cannot be saved also gives back the old shortcuts.
- With the keyboard, a step that is done leads to the next one.
- The settings show the version.
- A long history is drawn and searched faster.

The build:

- The app is about 1 MB bigger. The new whisper.cpp needs a function that the link-time optimisation of Rust drops, so that optimisation is off.

If you had version 0.1:

- At its first start, the app takes away, once, what 0.1 left: its log, which could hold dictated words, the keys in its settings, and the account of its server in the keychain. The log stays when each of its lines is one that 0.2.0 writes. In doubt, it goes away. If macOS would have to ask you something for the keychain, that part stays there, and no window opens.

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
