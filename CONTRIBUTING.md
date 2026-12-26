# Work on your copy

This repository does not change any more: nobody reads issues or pull requests here. [Fork it](https://github.com/i-ghz/ghz-voice-app/fork), or make a repository of your own from it, private if you want. The [MIT licence](LICENSE) allows both. What follows is how the project was made, and it goes on working in your copy.

## What you need

What the [README](README.md#build-it-yourself) lists, then:

```sh
npm install
npx playwright install webkit   # for the tests of the windows, about 100 MB
npm run check                   # everything that must pass, then what failed and where
```

| Command | What it does |
| --- | --- |
| `npm run preview` | shows the windows in a browser, with a pretend app and invented data behind them |
| `npm run dev` | builds and opens the real app |
| `npm run build` | makes `GHZ Voice.app` |
| `npm run check` | runs all the checks, and opens nothing |
| `npm run notices` | writes THIRD-PARTY-NOTICES.md again, after a change of the packages |
| `npm run pictures` | draws the pictures of the README again |

`npm run dev` opens an app that macOS sees as your terminal: the permissions are then asked for the terminal. To try them for real, use `npm run build`.

## Make a change

1. Read [AGENTS.md](AGENTS.md). It says where each thing goes, and what must stay true.
2. Work on a branch, on one subject. Leave the lines that your change does not need as they are.
3. Add a test that fails without your change, when the change can be tested without a microphone or a permission. Say what you could only try by hand.
4. Run `npm run check` until it ends with "Good.". If a window changed, look at it with `npm run preview`, wide and at 390 pixels.
5. Add a line to [CHANGELOG.md](CHANGELOG.md), and correct the README when it is no longer true.

Use invented names, `example.com` and `example.org` in the code, the tests and the pictures. `npm run check:public` looks for email addresses, public IP addresses, home folders, keys and signing identities. Put the names that only you know in a file named `.private-words`, one per line: git ignores it, and the check looks for them too. It does not read pictures.

The project was made with Rust 1.94.1. A more recent one can give warnings that did not exist then, and the check counts them as errors.

## What GitHub runs

Each push and pull request to `main` runs [the same check](.github/workflows/check.yml) on macOS 26, then builds the app. It uses no secret. A fork has it turned off until you allow it in its Actions tab. It has not run to its end yet: on 25 and 26 December 2026, GitHub had no Mac free for its first two runs and cancelled them after 15 minutes. Its first full run can need a correction. On a private repository, GitHub charges for the minutes of macOS.

## Give the app to other people

`npm run build` signs the app without an identity, and macOS blocks it on another Mac until its owner allows it. To avoid that you need a paid Apple developer account: [the guide of Tauri](https://tauri.app/distribute/sign/macos/) explains how to sign and notarise. Keep the certificate and its password out of the repository, and change the `identifier` in `src-tauri/tauri.conf.json`, the name and the icon: two apps with the same identifier share their permissions.

whisper.cpp is built for the processor of your Mac. An app made on a recent one can stop at once on an older one: build it on the oldest kind of Mac that you want to serve.

A build contains the paths of the machine that made it, with the name of your home folder. This leaves them out:

```sh
RUSTFLAGS="--remap-path-prefix=$HOME=/build" \
CFLAGS="-ffile-prefix-map=$HOME=/build" \
CXXFLAGS="-ffile-prefix-map=$HOME=/build" npm run build
```

Keep [LICENSE](LICENSE) and [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) with the app. The build puts both inside it.
