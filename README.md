# GHZ Voice

Hold the fn key, talk, let go: the text is written where your cursor is, in any app of your Mac.

Whisper turns your voice into text on the Mac itself. Once its model is downloaded, it works offline and your voice is not sent anywhere. The app is free, under the [MIT licence](LICENSE), with no account and no server.

![The main window: how to talk, then the last dictations](docs/window.png)

A small bar at the bottom of the screen shows that it is listening:

<img src="docs/bar.png" width="320" alt="The bar: a voice, the word Listening, and a Stop button">

- [Install it](#install-it)
- [Your first dictation](#your-first-dictation)
- [What macOS asks, and why](#what-macos-asks-and-why)
- [When something does not work](#when-something-does-not-work)
- [What it does](#what-it-does)
- [What leaves your Mac](#what-leaves-your-mac)
- [Where your data is](#where-your-data-is)
- [Limits](#limits)
- [Not tried yet](#not-tried-yet)
- [Contribute, or build on it](#contribute-or-build-on-it)

This version is published as it is. Nobody maintains the project or answers questions here: fork it, and carry on from your copy.

## Install it

You need a Mac with Apple silicon, and macOS 13 or later.

1. Download the `.dmg` of [the last release](https://github.com/i-ghz/ghz-voice-app/releases/latest). It is signed by GHZ Creative F.Z.E and notarised by Apple.
2. Open it, and drag GHZ Voice to your Applications folder.
3. Open GHZ Voice from Applications, not from the disk image: macOS can forget what you allow to an app that runs from there.

You can also [build it yourself](#build-it-yourself).

## Your first dictation

The first page of the app lists what is left to do, and each line has its button. You can do the others while the model downloads.

1. **Download a Whisper model.** The app suggests the second one of this list.

   | Model | Download | For |
   | --- | --- | --- |
   | Base | 148 MB | an older Mac, mostly in English |
   | Large v3 Turbo, compressed | 574 MB | most people, in any language |
   | Large v3 Turbo | 1.6 GB | the same model, not compressed |

2. **Allow the microphone.**
3. **Allow the paste,** or choose "Copy only" and press Command V yourself.
4. **Allow the fn key,** or choose "Do without" and use Control Option D.

Then click in any text field, hold fn, say a sentence, and let go.

For the shortest way, take "Copy only" and "Do without": the microphone is then the only thing to allow. You can turn the rest on later in Settings.

## What macOS asks, and why

| Permission | Why | Without it |
| --- | --- | --- |
| Microphone | To hear you. It is open only while you dictate | Nothing works |
| The one to control other apps, see below | To press Command V for you in the app you write in | The text is copied, and you paste it |
| Input Monitoring | To see when the fn key goes down and up | Use Control Option D, another key to hold, or a button of the mouse |

The app asks for each one after a click, never by itself. The only exception is the microphone, if your first dictation comes before that click.

### The permission to paste has three names

| Your macOS | Its name in System Settings, Privacy & Security |
| --- | --- |
| 13 to 26 | Accessibility |
| 27.0 to 27.2 | Device Control and Data Access |
| 27.3 and later | System & App Protection Override |

Since macOS 27.3, macOS no longer shows a question for it. You add the app yourself:

1. In GHZ Voice, click "Open System Settings". The right page opens.
2. Click +, and choose GHZ Voice, under "Recently Requested" or with "Choose App…".
3. Choose "Override System Protections", and confirm.

macOS warns you several times, because this permission allows much more than a paste: an app that has it can act in all the others. GHZ Voice uses it to press Command V, and Return if you turn "press enter" on: [src-tauri/src/paste.rs](src-tauri/src/paste.rs). [Apple explains the permission here](https://support.apple.com/en-us/149699). With "Choose Apps" instead, macOS drops the keys that GHZ Voice presses, so the app treats it as not allowed and copies the text. A permission that you gave before 27.3 stays.

### The rest

For fn, the app looks at the modifier keys (fn, Shift, Control and so on) and at no other key: [src-tauri/src/hotkey/fn_key.rs](src-tauri/src/hotkey/fn_key.rs). While fn is down, it also asks macOS when a key was last pressed, to tell fn and an arrow from a dictation: macOS gives a time, never the key. For a shortcut that you hold, it asks if the key of that shortcut is still down.

A button of the mouse is a shortcut only if you choose one. The app then sees the wheel button and the side buttons, never the left and the right one: [src-tauri/src/hotkey/mouse.rs](src-tauri/src/hotkey/mouse.rs). The permission to paste is enough for that, and the click does not go to the other apps. With Input Monitoring alone, it also goes to them: a side button then changes the page of a browser too.

A recent macOS can also ask if GHZ Voice may paste from other apps, the first time it writes a text. It needs that to read what you had copied, and to put it back. If you say no, the app is written to paste the dictation all the same, and to leave it in the clipboard in place of what you had copied.

## When something does not work

The bar shows what went wrong for a few seconds. The first page of the app keeps the last message, and lists what is missing.

**fn does nothing, or opens the emojis or the dictation of macOS.**
In System Settings, Keyboard, choose "Do Nothing" for the fn key (or the globe key). Then look at the first page of the app: if "Allow Input Monitoring" is there, do that step, and click "Restart" if it stays. Control Option D works without any of this.

**The text is copied, but not pasted.**
The permission to paste is missing: see [its three names](#the-permission-to-paste-has-three-names). On macOS 27.3 and later, "Choose Apps" is not enough. If the permission is there and an app did not take the text, press Control Command V in it to write the text again.

**A permission is on in System Settings, and the app still asks for it.**
macOS links a permission to the signature of the app, so a version that you built again is another app for it. In System Settings, remove GHZ Voice from the list with −, add it again with +, and restart GHZ Voice. To start from zero, quit the app, type this in Terminal, and do the steps again:

```sh
tccutil reset All com.ghz.voice
```

**"No words were heard."**
In Settings, choose your microphone by its name, instead of "Choose the best one". Check that it is not muted, and that its level moves in System Settings, Sound, Input. Hold the key until the end of your sentence: a touch shorter than 0.28 second is thrown away.

**The download of the model stops, or the first dictation is slow.**
Click "Try again": a download starts again from zero. You can also put a `ggml-….bin` file from [the page of whisper.cpp](https://huggingface.co/ggerganov/whisper.cpp) in the `models` folder ("Open the data folder", in Settings), and choose it in Settings. The first time a model runs, macOS prepares it for 10 to 20 seconds. The next times are quick.

For anything else, `debug.log` in the data folder says what happened. It never contains what you said.

## What it does

- Hold fn to talk. Press it twice to talk without holding it, and once more to stop. Control Option D also starts and stops. Escape forgets the dictation. Every shortcut can be changed, and can be a button of the mouse: the wheel, or one on the side.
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

## What leaves your Mac

With Whisper and the simple rules, which is how the app starts, nothing you say leaves it. The download of the model is the only request: Hugging Face sees the address of your connection and the file you ask for. The app takes one fixed version of [the files of whisper.cpp](https://huggingface.co/ggerganov/whisper.cpp), checks the size and the SHA-256, and deletes a file that differs.

If you choose a service for the speech, the sound of each dictation goes to its address with your key. If you choose one for the clean-up, the text goes there, with the words of your dictionary and a hint such as "this is an email". The service can keep them, and charge you: read its terms.

A model in Ollama stays on your Mac. Ollama also offers models that run on its own servers: the app does not show them, and refuses to use one.

A text that stays in the clipboard (with the paste off, after "Copy", or when a paste fails) is like anything else you copy: if you use Handoff, macOS can offer it to your other Apple devices. The text of a normal paste is marked to stay on this Mac.

The app has no analytics, no crash report and no search for updates.

## Where your data is

In `~/Library/Application Support/ghz-voice`:

| File | What |
| --- | --- |
| `settings.json` | the settings, the dictionary and the phrases. If a part cannot be read, the app says so, keeps the rest, and puts the old file aside as `settings.unreadable-…` |
| `history.json` | the last 200 dictations, as plain text that only your user can read: the text, what was heard before the clean-up, the time and the name of the app |
| `models/` | the Whisper models |
| `debug.log` | problems. Never what you said, a key, or the app you write in |
| `0.1-cleared` | an empty file: what version 0.1 left was taken away |

Your keys are in the macOS keychain, one for each address, and never go to another address. The sound of a dictation stays in memory while you talk, and is never written on the disk.

To remove everything, quit the app, then delete:

- the app and this folder
- `~/Library/WebKit/com.ghz.voice`, `~/Library/Caches/com.ghz.voice` and `~/Library/Preferences/com.ghz.voice.plist`, which macOS makes for the windows
- `~/Library/LaunchAgents/com.ghz.voice.login.plist`, if you chose "Open at login"
- "GHZ Voice API key" in Keychain Access, if you gave a key
- the permissions: `tccutil reset All com.ghz.voice`

## Limits

- The time to wait depends on the Mac and on the model. On an M4 Max, on sound files, a sentence of three seconds became text in about 0.35 second, and a minute of speech in about 0.45 second. The microphone and the paste are not counted. [Measure yours](docs/BENCH.md).
- Only for Macs. The window is in English. You can talk in the languages that Whisper knows.
- Holding fn for something else, such as fn and an arrow, also opens the microphone for a moment. When another key goes down within a second, the recording is thrown away, and so is a touch of fn shorter than 0.28 second.
- Only the keyboards of Apple tell the Mac about their fn key. On another keyboard, choose a shortcut to hold in Settings, such as Option Space or F5.
- A dictation stops after five minutes, and says so. It also stops when the Mac sleeps for more than five seconds and, when no key is held, after 30 seconds of silence.
- The text comes at the end, not while you talk.
- Whisper makes mistakes, and can invent a few words on a noise. The app refuses the ones it is known for on a silence.
- When you did not choose a microphone, the app opens up to four of them for a few seconds and keeps the one that hears you best. It listens with the first one that is open, about 0.2 second after the key, while a USB audio interface can need 0.6 second to wake up. If you choose that one by its name, wait for "Listening" before you talk. It leaves headsets for last, because their sound gets worse when their microphone opens.
- macOS says that a password is being typed as long as an app asks for it. Some terminals can ask all the time ("Secure Keyboard Entry"): what you dictate then is written, and not kept in the history.
- The clipboard comes back two seconds after the paste. An app that reads it later than that would paste what you had copied before. If you press Command V yourself in these two seconds, you get the dictation.
- The text waits until you let go of Shift, Control and Option: with them, Command V is another shortcut. After 30 seconds it is not pasted: you find it in the history, and what you had copied is still in the clipboard. Without the history, or in a password field, it is copied instead.
- In a terminal, a dictation is written on one line, because a new line can run a command. Your own phrases keep their lines. The app knows the usual terminals, and not the one inside a code editor: there, a text model can still write a new line.
- The first private versions (0.1) had the same identifier, `com.ghz.voice`, and the same data folder. If you have one, quit it before you open this one, and delete it: only one of them runs at a time, and both write in the same files. At its first start, this one keeps the settings, the dictionary and the history of 0.1, and takes away its log, its keys and its account.
- Only the app of the release is notarised by Apple. One that you build opens on your Mac. On another Mac, macOS blocks it until its owner allows it in System Settings, Privacy & Security.

A version for Linux is written, and nobody has compiled or tried it: [LINUX.md](LINUX.md).

## Not tried yet

Version 0.2.0 was put together from a private app, and it was not used day to day before it was published. The [check](CONTRIBUTING.md) passes, and the real Whisper models were run on sound files. Since then, its author has dictated with the version of this repository on one Mac, an M4 Max with macOS 27.3: the microphone, the shortcuts, a button of the mouse and the paste work there. These parts were read and partly tested, but nobody ran them in the finished app:

- the questions of macOS, the one about your clipboard included, and what happens after you refuse and change your mind
- the steps of macOS 27.3 for the permission to paste, from start to end, and the "Restart" button. The names of its pages were read on a Mac with 27.3. That "Choose Apps" loses the keys comes from what the makers of other apps saw
- the fn key after a sleep, after a permission that was turned off and on, and next to other keys, such as fn and an arrow
- a dictation when the Mac gets locked, and a shortcut that macOS keeps for itself
- a microphone that is unplugged while you talk, and a password field
- a download from start to end inside the app
- the first start on a Mac that had version 0.1: the files are tested, the keychain is not
- a real call to Groq, OpenAI or Ollama
- an Intel Mac, a Mac with 8 GB of memory, or a macOS before 27. The app says that it accepts macOS 13 and later, and nobody checked it

## Contribute, or build on it

Nobody reads issues or pull requests here, so the way to contribute is your own copy: [fork it](https://github.com/i-ghz/ghz-voice-app/fork), change it, and publish it if you want. The MIT licence allows it, also for a paid product.

### Build it yourself

It takes a few minutes. You need:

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

### Change it

`npm run preview` shows the windows in a browser, with invented data, and `npm run check` says if a change is good. Neither needs a permission or a microphone.

Read [AGENTS.md](AGENTS.md), with or without a coding agent: it has a map of the code, the rules that must stay true, and recipes such as adding a speech engine. [CONTRIBUTING.md](CONTRIBUTING.md) says how to run and check your copy, and [SECURITY.md](SECURITY.md) what is yours to look after.

The app contains the work of others, first of all [whisper.cpp](https://github.com/ggml-org/whisper.cpp), [whisper-rs](https://codeberg.org/tazz4843/whisper-rs) and [Tauri](https://tauri.app): [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
