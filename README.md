# GHZ Voice

Hold the fn key, talk, let go: the text is written where your cursor is, in any app of your Mac. Whisper turns your voice into text on the Mac itself, so once its model is downloaded it works offline, and your voice is not sent anywhere.

It is free, under the [MIT licence](LICENSE), with no account and no server. The code is small enough to read, and laid out so that [a coding agent can change it](#build-on-it).

It was published once, and nobody maintains it: no fix will come, and nobody answers questions here. Fork it, and carry on from your copy.

![The main window: how to talk, then the last dictations](docs/window.png)

A small bar at the bottom of the screen shows that it is listening:

<img src="docs/bar.png" width="320" alt="The bar: a voice, the word Listening, and a Stop button">

- [Install it](#install-it)
- [What it does](#what-it-does)
- [What macOS asks, and why](#what-macos-asks-and-why)
- [What leaves your Mac](#what-leaves-your-mac)
- [Where your data is](#where-your-data-is)
- [Limits](#limits)
- [Not tried yet](#not-tried-yet)
- [Build on it](#build-on-it)

## Install it

Download the `.dmg` of [the last release](https://github.com/i-ghz/ghz-voice-app/releases/latest), open it, and drag GHZ Voice to your Applications folder. It is signed by GHZ Creative F.Z.E and notarised by Apple. You need a Mac with Apple silicon, and macOS 13 or later.

Or build it, which takes a few minutes. You need:

- the command line tools of Apple: `xcode-select --install`
- [Rust](https://rustup.rs) 1.94 or later
- [Node](https://nodejs.org) 24
- CMake, for whisper.cpp: `brew install cmake`

```sh
git clone https://github.com/i-ghz/ghz-voice-app.git
cd ghz-voice-app
npm install
npm run build
open src-tauri/target/release/bundle/macos
```

Drag the `GHZ Voice.app` that you built to your Applications folder.

Then open it. Its first page lists what is left to do: download a Whisper model, and allow three things in macOS.

| Model | Download | For |
| --- | --- | --- |
| Base | 148 MB | an older Mac, mostly in English |
| Large v3 Turbo, compressed | 574 MB | most people, in any language |
| Large v3 Turbo | 1.6 GB | the same model, not compressed |

The models come from [the page of whisper.cpp on Hugging Face](https://huggingface.co/ggerganov/whisper.cpp), at one fixed version. The app checks the size and the SHA-256 of the file, and deletes it if they differ. You can also put your own `ggml-….bin` file in the `models` folder.

On an M4 Max that was busy with other work, a sentence of six seconds became text in 1 to 2 seconds with the compressed Turbo model. The very first one took 16 seconds, while macOS prepared the model.

## What it does

- Hold fn to talk. Press it twice to talk without holding it, and once more to stop. Control Option D also starts and stops. Escape forgets the dictation. Every shortcut can be changed.
- A text did not arrive, or you want it in a second place: Control Command V writes the last dictation again. The icon in the menu bar can also copy it.
- Talk again at once: the next dictation does not wait for the text of the last one. With fn, a space is put between two dictations that follow each other.
- The text is pasted in the app where you started to talk, at its cursor. Then your clipboard gets back what you had copied, pictures and files included.
- A dictionary for the names that come out wrong, which Whisper on the Mac also reads before it listens, and phrases: say "my address", get your address.
- Say "new line", "new paragraph", "question mark", "à la ligne", "nouveau paragraphe", "point d'interrogation" or "virgule", with a short pause around it. Whisper writes most of the signs by itself. In a terminal, these words stay words.
- If you turn it on in Settings, "press enter" or "appuie sur entrée" at the end of a dictation presses Return after the text, to send a message or a command.
- A clean-up that takes "um" and "euh" away with simple rules. A text model can also correct the grammar, in [Ollama](https://ollama.com) on your Mac or with a service. It is off until you choose it.
- The last 200 dictations, on your Mac only. You can search them, erase one or all, or turn the history off. What you dictate in a password field is not kept.
- It can open at login, without its window. It is off until you choose it.
- If you prefer a service for the speech, use your own key with Groq, OpenAI, or any address that answers like the one of OpenAI.

## What macOS asks, and why

| Permission | Why | Without it |
| --- | --- | --- |
| Microphone | To hear you. It is open only while you dictate | Nothing works |
| Accessibility | To press Command V for you in the app you write in | The text is copied, and you paste it |
| Input Monitoring | To see when the fn key goes down and up | Use Control Option D, or another key to hold |

The app asks for each one after a click, never by itself. The only exception is the microphone, if your first dictation comes before that click.

A recent macOS can also ask if GHZ Voice may paste from other apps, the first time it writes a text. It needs that to read what you had copied, and to put it back. If you say no, the app is written to paste the dictation all the same, and to leave it in the clipboard in place of what you had copied.

For fn, it looks at the modifier keys (fn, Shift, Control and so on) and at no other key: [src-tauri/src/hotkey/fn_key.rs](src-tauri/src/hotkey/fn_key.rs). While fn is down, it also asks macOS when a key was last pressed, to tell fn and an arrow from a dictation: macOS gives a time, never the key. For a shortcut that you hold, it asks if the key of that shortcut is still down.

macOS links these permissions to the signature of the app. When you build the app again, its signature changes. If a permission is on in System Settings and does not work, remove GHZ Voice from the list and add it again, or type `tccutil reset All com.ghz.voice`.

If fn also opens the emojis, choose "Do Nothing" for that key in System Settings, Keyboard.

## What leaves your Mac

With Whisper and the simple rules, which is how the app starts, nothing you say leaves it. The download of the model is the only request: Hugging Face sees the address of your connection and the file you ask for.

If you choose a service for the speech, the sound of each dictation goes to its address with your key. If you choose one for the clean-up, the text goes there, with the words of your dictionary and a hint such as "this is an email". The service can keep them, and charge you: read its terms.

A model in Ollama stays on your Mac. Ollama also offers models that run on its own servers: the app does not show them, and refuses to use one.

A text that stays in the clipboard (with the paste off, after "Copy", or when a paste fails) is like anything else you copy: if you use Handoff, macOS can offer it to your other Apple devices. The text of a normal paste is marked to stay on this Mac.

The app has no analytics, no crash report and no search for updates.

## Where your data is

In `~/Library/Application Support/ghz-voice`:

| File | What |
| --- | --- |
| `settings.json` | the settings, the dictionary and the phrases |
| `history.json` | the last 200 dictations, as plain text that only your user can read: the text, what was heard before the clean-up, the time and the name of the app |
| `models/` | the Whisper models |
| `debug.log` | problems. Never what you said, a key, or the app you write in |

Your keys are in the macOS keychain, one for each address, and never go to another address. The sound of a dictation is in a temporary file without a name while you talk. It goes away at the end, also if the app stops in the middle.

To remove everything, quit the app, then delete:

- the app and this folder
- `~/Library/WebKit/com.ghz.voice`, `~/Library/Caches/com.ghz.voice` and `~/Library/Preferences/com.ghz.voice.plist`, which macOS makes for the windows
- `~/Library/LaunchAgents/com.ghz.voice.login.plist`, if you chose "Open at login"
- "GHZ Voice API key" in Keychain Access, if you gave a key
- the permissions: `tccutil reset All com.ghz.voice`

## Limits

- Only for Macs. The window is in English. You can talk in the languages that Whisper knows.
- Holding fn for something else, such as fn and an arrow, also opens the microphone for a moment. When another key goes down within a second, the recording is thrown away, and so is a touch of fn shorter than 0.28 second.
- Only the keyboards of Apple tell the Mac about their fn key. On another keyboard, choose a shortcut to hold in Settings, such as Option Space or F5.
- A dictation stops after five minutes, and says so. When no key is held, it also stops after 30 seconds of silence.
- The text comes at the end, not while you talk.
- Whisper makes mistakes, and can invent a few words on a noise. The app refuses the ones it is known for on a silence.
- When you did not choose a microphone, the app opens up to four of them for a few seconds and keeps the one that hears you best. It leaves headsets for last, because their sound gets worse when their microphone opens.
- macOS says that a password is being typed as long as an app asks for it. Some terminals can ask all the time ("Secure Keyboard Entry"): what you dictate then is written, and not kept in the history.
- The clipboard comes back two seconds after the paste. An app that reads it later than that would paste what you had copied before. If you press Command V yourself in these two seconds, you get the dictation.
- The text waits until you let go of Shift, Control and Option: with them, Command V is another shortcut. After 30 seconds it is copied instead.
- The first private versions (0.1) had the same identifier, `com.ghz.voice`, and the same data folder. If you have one, quit it before you open this one, and delete it: only one of them runs at a time, and both write in the same files.
- Only the app of the release is notarised by Apple. One that you build opens on your Mac. On another Mac, macOS blocks it until its owner allows it in System Settings, Privacy & Security.

A version for Linux is written, and nobody has compiled or tried it: [LINUX.md](LINUX.md).

## Not tried yet

Version 0.2.0 was put together from a private app, and it was not used day to day before it was published. The [check](CONTRIBUTING.md) passes, and the real Whisper models were run on sound files. These parts were read and partly tested, but nobody ran them in the finished app:

- the microphone, the fn key and the paste in other apps
- the questions of macOS, the one about your clipboard included, and what happens after you refuse and change your mind
- a microphone that is unplugged while you talk, a full disk, and a password field
- a download from start to end inside the app
- a real call to Groq, OpenAI or Ollama
- an Intel Mac, a Mac with 8 GB of memory, or a macOS before 27. The app says that it accepts macOS 13 and later, and nobody checked it

## Build on it

Read [AGENTS.md](AGENTS.md), with or without a coding agent: it has a map of the code, the rules that must stay true, and recipes such as adding a speech engine. [CONTRIBUTING.md](CONTRIBUTING.md) says how to run and check your copy, and [SECURITY.md](SECURITY.md) what is yours to look after.

The app contains the work of others, first of all [whisper.cpp](https://github.com/ggml-org/whisper.cpp), [whisper-rs](https://codeberg.org/tazz4843/whisper-rs) and [Tauri](https://tauri.app): [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
