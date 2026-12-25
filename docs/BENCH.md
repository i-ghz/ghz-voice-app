# Try this version next to another one, and measure it

1. Quit the other GHZ Voice: two of them would both answer to fn. Then, in this folder: `npm install`.
2. Build with another name, identifier and data folder: `GHZ_VOICE_FOLDER=ghz-voice-test npm run build -- --config '{"productName":"GHZ Voice Test","identifier":"com.ghz.voice.test"}'`
3. Drag `src-tauri/target/release/bundle/macos/GHZ Voice Test.app` to Applications. The other app, its settings and its history are not touched.
4. macOS sees a new app: allow the microphone, Accessibility and Input Monitoring again. After each build, if one is on and does not work: `tccutil reset All com.ghz.voice.test`.
5. It starts without settings, history or model. Download the model in its first page. The keychain item has the same name in both apps: a key that you gave to the other one is found, and macOS can ask before it is read. Do not change or remove it here: the other app would lose it.
6. Measure on made-up sentences of about 3, 10 and 30 seconds: `GHZ_VOICE_FOLDER=ghz-voice-test npm run bench -- --json /tmp/bench.json`. Then add `--language fr`, to compare with a chosen language. `--model <file.bin>` and `--rounds 10` exist too.
7. With your own voice, from a recording of QuickTime: `afconvert -f WAVE -d LEI16@48000 -c 1 mine.m4a /tmp/mine.wav`, then the line of step 6 with `/tmp/mine.wav` at its end.
8. "Cold" loads the model again each time, from a file that macOS can still have in memory. The first run after a build can be much slower, while macOS prepares its Metal code: look at "worst".
9. The microphone and the paste are not in the bench. After real dictations: `grep timing "$HOME/Library/Application Support/ghz-voice-test/debug.log"`. These lines hold times, never words.
10. To remove it: delete the app and that data folder, then run the `tccutil` line of step 4.
