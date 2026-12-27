# Working on this project with a coding agent

For coding agents (Claude Code, Codex, Cursor and others) and for the people who drive them. This is the only file of instructions for agents: read it, then the files you are about to change.

## The project in one minute

A dictation app for the Mac. Hold a key, talk, and the text is written at the cursor. The app is in Rust with [Tauri 2](https://tauri.app). Its two windows are plain HTML, CSS and JavaScript: no framework, no bundler, the file you edit is the file that runs. Whisper runs inside the app, through `whisper-rs`.

Start with `src-tauri/src/dictation.rs`. The function `run` follows one dictation from the key to the text, and calls every other part:

```
the key         hotkey/          fn, a shortcut, or a button of the mouse
the microphone  audio/           opens it, records, keeps the voice
the words       transcription/   Whisper here, or service.rs with a key
the text        cleanup/         phrases, dictionary, hesitations, a text model if chosen
the cursor      paste.rs         clipboard, Command V, clipboard back
the memory      history.rs       the last 200
```

## Where to change what

| Request | Where |
| --- | --- |
| A word in a window | `src/pages/<page>.js`, `src/pill.js`. The messages that come from the app are in the Rust file that gives them |
| The look | `src/tokens.css` for the colours, the sizes and the font, then `src/style.css`, and `src/pill.css` for the bar |
| A setting | `settings.rs`, then `src/pages/settings.js`: see the recipe |
| What the simple clean-up removes | `cleanup/basic.rs` |
| "New line", "point d'interrogation" | `cleanup/spoken.rs` |
| What a text model is told, and in which app | `cleanup/prompt.rs` |
| When the answer of a text model is refused | `cleanup/guard.rs` |
| What Whisper invents on a silence | `text/silence.rs` |
| How words and phrases are found | `text/words.rs`, `text/phrases.rs` |
| A Whisper model of the list | `transcription/models.rs` |
| The options of Whisper | `transcription/local.rs` |
| Which microphone is used | `audio/devices.rs` to order them, `audio/recorder.rs` to keep the best |
| When a recording stops by itself | the constants of `audio/recorder.rs` |
| Hold, tap and double tap, a click of the mouse | `hotkey/hands_free.rs` |
| "Write the last dictation again", the space between two dictations | `last.rs` |
| The menu | `tray.rs` |
| What a permission is called, and if it is there | `permissions.rs` |
| The steps before a first dictation, and what they say | `src/pages/dictations.js`, from `get_setup` in `commands.rs` |
| What a window can ask | `commands.rs`, `lib.rs`, `src/lib/backend.js`, `tests/mock.js` |

Paths without a folder are in `src-tauri/src/`.

## See and check a change

```sh
npm run check       # everything that must pass, then what failed and where
npm run preview     # the windows in a browser, with a pretend app behind them
```

`npm run check` opens no window, no microphone and no keychain, and does not touch the clipboard of the person: the tests of `paste.rs` use a clipboard of their own. You can run it at any time.

`npm run dev` and the built app do all of that for real. They take the fn key, open the microphone and ask for permissions on the screen of the person who works on this Mac. Ask before you start one.

A change is finished when the check ends with "Good." and, if a window changed, when you have seen it at 820 and 390 pixels. Say what you could not try: the microphone, the keys, the paste and the permissions cannot be tested without a person.

One part at a time: `cargo test --lib paste` in `src-tauri`, or `node --test tests/interface.test.mjs`.

### Try a real model

Without a microphone, on a sound file that `say` makes:

```sh
say -o /tmp/hello.wav --data-format=LEI16@16000 "Can you read this back to me?"
cd src-tauri
WHISPER_MODEL=/path/to/ggml-base.bin WHISPER_WAV=/tmp/hello.wav \
  cargo test --release --lib a_recording_becomes_a_text -- --ignored --nocapture
```

`cargo test --lib the_models_are_where_we_say -- --ignored` asks Hugging Face whether the files of the list are still there.

## What must stay true

1. The app works with a Whisper model and nothing else: no account, no key, no server of ours, no analytics, no search for updates.
2. Nothing that was said is sent unless the settings name a service, and Ollama is only asked for a model that is on this Mac. `service.rs`, `cleanup/ollama.rs` and `transcription/models.rs` are the only files that use the network, and the security rules of `tauri.conf.json` keep the windows from using it.
3. A key lives in the keychain under the address it was given for (`keys.rs`). It never goes in a file, a log, an error or a window. A request that carries a key, a sound or a text follows no redirection, and one to this Mac goes through no proxy. Only the download of a model follows them, over https.
4. `log::note` receives what happened and a number. It never receives a dictated word, a written text, a key, an answer of a service or the name of an app. That is why `Failure` has two texts: `shown` for the person, `logged` for the file.
5. The person's words are never lost. When the microphone goes away, another one goes on after it, and without one what was heard until then is written. When a model fails or answers something else, the simple rules are used on what was heard. When a paste fails, or when the app of the person does not come back in front, the text is in the clipboard, or only in the history when Shift, Control or Option stayed down and nothing was pasted. The exception is a password field: what is dictated there is not in the history, so it is in the clipboard.
6. The clipboard comes back as it was, in every format, unless something else was copied in the meantime or macOS does not let the app read it.
7. Nothing asks macOS for a permission without a click, or a dictation for the microphone.
8. The fn watcher reads the modifier keys and nothing else. It may ask macOS when a key was last pressed, never which one. The mouse watcher runs only when a button is a shortcut, and never asks for the left button, the right one or where the mouse is.
9. A dictation ends in every case, also after a bug: `End` in `dictation.rs` frees the place for the next one, and `Capture` closes its microphone when it is dropped.
10. A file is written in one step (`storage::write_atomic`), and a file that cannot be read is set aside, never overwritten. The person is told when it held their settings.
11. In a window, a text goes in with `h()`, as text. No `innerHTML`.
12. Every control is ours, and works with the keyboard and a screen reader: `src/lib/controls.js`. No bare `<select>`, no `confirm()`.
13. One theme: black, with white blocks. A state is a word, never only a colour.
14. Everything is in plain English. The examples use invented names and `example.com`.

## Map

```
src-tauri/
  src/
    main.rs, lib.rs       the start: plugins, commands, windows
    bench.rs              the time of each step on sound files: npm run bench, docs/BENCH.md
    dictation.rs          one dictation, from the key to the text. Read it first
    state.rs              what the whole app shares
    commands.rs           what the windows can ask
    events.rs             what the windows are told
    settings.rs           the settings, their limits, and how the ones of 0.1 are read
    leftovers.rs          what 0.1 left on the Mac, taken away once
    history.rs            the last dictations
    login.rs              what opens the app at login, and if the app is at its place
    last.rs               the last text, in memory: to write it again
    storage.rs  log.rs    the data folder and how a file is written; the log
    clock.rs              if the Mac slept
    failure.rs            a problem, for the person and for the log
    keys.rs               the keychain, and one in memory for the tests
    service.rs            speech and text with an OpenAI-compatible address
    paste.rs              the clipboard, Command V, and the clipboard back
    front_app.rs          the app the person writes in
    permissions.rs        microphone, the control of other apps, Input Monitoring, what macOS does with fn,
                          and if a password is being typed
    windows.rs  tray.rs   the two windows; the menu
    hotkey/               mod.rs the shortcuts, fn_key.rs the fn key, mouse.rs the buttons of the mouse,
                          watcher.rs the thread of these two, held.rs a release that macOS did not tell,
                          hands_free.rs what a press means, guard.rs watches them again after a sleep or a permission,
                          places.rs the keys and the shortcuts of macOS, session.rs the lock screen
    audio/                devices.rs which microphones, capture.rs one microphone, archive.rs its sound in memory,
                          recorder.rs the whole recording, analysis.rs where the voice is, convert.rs rate and WAV
    transcription/        local.rs Whisper, ahead.rs what it does while the person still talks,
                          models.rs the list and the downloads
    cleanup/              mod.rs the order of things, basic.rs the rules, repair.rs what the person took back,
                          spoken.rs the signs and the lines that are said,
                          cases.json the dictations of the tests, prompt.rs and guard.rs around a text model, ollama.rs
    text/                 words.rs, phrases.rs, silence.rs: from a text to a text
    testing.rs            a small server for the tests
    *_linux.rs, hotkey/linux.rs   Linux: the same functions as the file of macOS. See LINUX.md
  examples/bench.rs       starts bench.rs
  capabilities/           what a window may do: listen to events
  icons/                  icon.svg and tray.svg are the sources
  tauri.conf.json  Info.plist  Entitlements.plist
src/
  tokens.css  fonts/                every colour, size and curve; the font and its licence
  index.html  main.js  style.css    the main window: its state, and when a page is drawn again
  pages/                  dictations.js, words.js, settings.js
  pill.html  pill.js  pill.css      the bar
  lib/                    backend.js (commands and events), dom.js, controls.js, format.js, setup.js
tests/                    the windows and the scripts. mock.js is the pretend app
scripts/                  check, check-public, bench, notices, pictures, serve (the preview)
```

## Good to know

- A command that is a plain `fn` runs on the main thread and freezes the windows while it works. Use `away` in `commands.rs` for the disk, the network, the microphones and the permissions.
- `reqwest::blocking` stops the program when it is used in an `async` function. `away` avoids that too.
- Whisper takes ten to twenty seconds the first time it runs on a Mac, because macOS prepares its Metal code. `get_ready` does it after a download. Later starts are quick.
- The model is loaded when the app starts and when a recording starts, and goes away after two minutes without one: `Whisper` in `local.rs`. The state of whisper.cpp is kept with it between two dictations.
- Finding the language takes Whisper as long as reading thirty seconds of sound, and the time after the key was mostly that. `ahead.rs` does it while the person talks.
- Do not shorten what Whisper reads with `audio_ctx`. It is three to four times faster, and it was tried: it repeats sentences, invents some on a short word, and translates.
- `lto` stays off in `Cargo.toml`. With it, `npm run build` ends with "Undefined symbols: ___isPlatformVersionAtLeast", and `npm run check` does not see it: [Rust 164915](https://github.com/rust-lang/rust/issues/164915).
- whisper.cpp stops the whole program on some errors, and Rust cannot catch it. That is why `open` in `local.rs` looks at the size of a model first, and why `GGML_METAL_NO_RESIDENCY` is set: without it, the app would stop with an error each time it quits with a model loaded.
- A USB audio interface takes half a second to wake up, and opening three microphones one after the other took more than a second. `Recorder::open` opens them together and listens with the first one. The others join it, each with what the best one heard before: `Archive::goes_after`.
- A side button of the mouse goes to the settings through `pick` in `mouse.rs`, because WebKit does not tell one from the other. An event tap that keeps a click for itself holds back the mouse while its callback runs: nothing slow there.
- macOS can go on calling the callback of a microphone that was closed. `Inbox::open` in `capture.rs` is there for that. Without it the memory grew by gigabytes. For the same reason, macOS can say that a microphone was unplugged for recordings that are over.
- AppKit stops the program when two threads use a clipboard at the same time, even two different ones. Everything in `paste.rs` goes through `Board`, which holds `ONE_THREAD`.
- The permission to paste is "Accessibility" until macOS 26, "Device Control and Data Access" in 27.0 to 27.2, and "System & App Protection Override" since 27.3. One link opens all three. Since 27.3, macOS shows no question, and `AXIsProcessTrusted` says yes as soon as one app was chosen: `accessibility` asks about all the apps.
- macOS turns the fn watcher off after a sleep. The callback turns it on again, and `guard.rs` starts a new one, because macOS can also say nothing. Do not ask `CGEventTapIsEnabled` in a loop: in another app, that stopped the whole Mac after some days ([Handy 1827](https://github.com/cjpais/Handy/issues/1827)).
- macOS accepts a shortcut that it keeps for itself, like Command Space, and never tells that it was pressed. `places.rs` reads its list.
- An event of the modifier keys can come from a program. Only the fn key itself says where fn is: `Held::after`.
- In a terminal, a new line can run a command. `clean` takes away the ones that a model or a service wrote, before it writes the phrases of the person.
- A click on the bar brings GHZ Voice in front. `By::Click` makes the text go to the app that was there before.
- WebKit does not give the keyboard to a button that is clicked. Call `focus()` when it matters.
- In `src/main.js`, `draw` waits while a list is open (`data-busy`) and between the two halves of a click.
- The keychain asks again after each build, because the signature of the app changed. `Keys::has` does not make it ask, `Keys::get` can: the windows only use the first.
- An icon: change `icon.svg`, run `npx tauri icon src-tauri/icons/icon.svg`, then keep only the files that `tauri.conf.json` names. `tray.png` is `tray.svg` at 44 pixels, black on transparent.

## Recipes

### Add a setting

1. Add the field to `Settings` in `settings.rs`, with its value in `Default` and its limits in `checked`. An old file without the field gets the default.
2. Read it where it matters: `dictation.rs` has a copy of the settings for the whole dictation.
3. Add its control to `src/pages/settings.js` with a function of `controls.js`, and its value to the settings of `tests/mock.js`.
4. Test the rule in Rust, and the control in `tests/interface.test.mjs` if it does something new.

Do not rename or remove a field without reading the old name too.

### Add a speech engine

For a service with the address of OpenAI (`/audio/transcriptions`), there is nothing to write: choose "Another one" in the settings, or add a line to `SERVICES` in `src/pages/settings.js`.

For another kind of engine:

1. Write `transcription/<engine>.rs` with a function that takes the samples (one channel, 16,000 per second, from -1 to 1) and the language, and gives a `Heard` or a `Failure`.
2. Add it to `Engine` in `settings.rs`. The compiler then shows each `match` to complete: `ready` in `dictation.rs` says what is missing before the person talks, `hear` calls the engine, and `get_setup` in `commands.rs` says whether it is ready.
3. Add it to the first `choice` of `src/pages/settings.js`, and say there what leaves the Mac.
4. If it needs a key, use `keys.rs`. If it needs a file, use `transcription/models.rs` and its check of the SHA-256.
5. Test it with `testing::Server`: a good answer, a refusal, a cut answer. Check that the log gets no content.

### Add a Whisper model to the list

Add a `Model` to `ALL` in `transcription/models.rs`, and to `tests/mock.js`. Take the size and the SHA-256 from the page of the file on Hugging Face, at the revision written in `SOURCE`. Compare them with a file that you downloaded: `shasum -a 256 <file>`.

### Add a kind of clean-up

Add it to `Cleanup` in `settings.rs`, then to `clean` in `cleanup/mod.rs`. A text model goes through `guard.rs`, and a failure falls back on `basic`. Add it to the second `choice` of `src/pages/settings.js`.

### Add a language to the simple rules

Add its hesitations to `is_hesitation` in `cleanup/basic.rs`, for this language only: "um" is a word in Portuguese and in German. Test one sentence where they go away, and one of another language where the same letters stay.

### Add a command

Write it in `commands.rs`, name it in `lib.rs`, `src/lib/backend.js` and `tests/mock.js`. `tests/names.test.mjs` fails when one of the four is missing.
