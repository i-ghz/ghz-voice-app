# Security

Nobody maintains this project. It was published once, as a base to build on: there is nobody to receive a report here, and no fix will come. The copy that you run is yours to look after. If you find a flaw, correct it there, with a test that fails without the correction.

## What stays yours to update

- The Rust packages, in `src-tauri/Cargo.lock`. `cargo install cargo-audit`, then `cargo audit` in `src-tauri`, lists the ones with a known flaw. `cargo update` takes the corrections that change nothing else. On 24 December 2026, what was left for the Mac came with Tauri: five `unic-*` packages that nobody maintains, and a flaw of `tao` that only exists on Linux.
- whisper.cpp, which comes with the package `whisper-rs`. It reads the model files, so only use models that you trust.
- The app has no update by itself. Build it again after a change.

## What must stay true

None of the following should be possible, before or after your changes:

- a recording that starts without a key, a click or the menu
- a sound, a text or a key that leaves the Mac when the settings say "On this Mac" or name a model in Ollama
- a key in a file, in the log, in an error, or given back to a window
- a key sent to another address than the one it was saved for, after a redirection for example, or over plain http to another machine
- a word that was dictated, or the name of the app it was written in, in `debug.log`
- a model file that is used although its size or its SHA-256 is wrong
- a text from the history, a service or a file that runs as code in a window, or as a command in a terminal
- what was dictated in a password field, in the history
- the fn watcher that looks at another key than the modifiers

The tests hold most of these. The first one and the last two are only visible in the code: `dictation.rs` and `hotkey/fn_key.rs`.

## What it does not protect

- `history.json` and `settings.json` are plain text, and so is a copy that Time Machine makes of them. Another program that runs as you can read them, and so can someone with your open session. Turn the history off if this matters to you.
- While a text is being pasted, it is in the clipboard for two seconds. It carries the mark that asks clipboard managers not to keep it, and some do not look at this mark. With the paste off, or when a paste fails, the text stays in the clipboard, and macOS can offer it to your other Apple devices.
- The permission to paste (Accessibility, or System & App Protection Override since macOS 27.3) lets the app press any key in any app. It only presses Command V, and Return if you turn that on: `paste.rs`. Whoever can replace the app on your disk gets this right, so keep it in the Applications folder.
- The app is signed without an identity ("ad hoc") when you build it. macOS cannot tell who made it.
- A service that you choose receives your voice or your text. What it does with them is between you and it.
- A text model can change the meaning of what you said, or follow an instruction that you dictated. The app refuses the answers that look like a reply or that are too long or too short, and cannot see the others.
