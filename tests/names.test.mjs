// The window and the app speak by names. A name that is only on one side fails here, and not
// silently in the app.

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

const read = (path) => readFileSync(new URL(`../${path}`, import.meta.url), "utf8");
const all = (text, pattern) => [...new Set([...text.matchAll(pattern)].map((match) => match[1]))].sort();

test("each command exists on both sides, and in the pretend app", () => {
  const rust = all(read("src-tauri/src/lib.rs"), /commands::(\w+)/g);
  const mock = read("tests/mock.js").split("const commands = {")[1].split("\n};")[0];
  assert.ok(rust.length > 15);
  assert.deepEqual(all(read("src/lib/backend.js"), /invoke\("(\w+)"/g), rust);
  assert.deepEqual(all(mock, /^ {2}(\w+):/gm), rust);
});

test("each event that a window waits for is sent", () => {
  const sent = all(read("src-tauri/src/events.rs"), /emit\(\s*app,\s*"([\w-]+)"/g);
  const awaited = all(read("src/main.js") + read("src/pill.js"), /^on\("([\w-]+)"/gm);
  assert.deepEqual(awaited, sent);
});

test("the version is the same everywhere", () => {
  const { version } = JSON.parse(read("package.json"));
  assert.equal(JSON.parse(read("src-tauri/tauri.conf.json")).version, version);
  assert.match(read("src-tauri/Cargo.toml"), new RegExp(`^version = "${version}"$`, "m"));
  assert.match(read("CHANGELOG.md"), new RegExp(`^## ${version}`, "m"));
});
