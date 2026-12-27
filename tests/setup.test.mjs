import assert from "node:assert/strict";
import { test } from "node:test";

import { isReady } from "../src/lib/setup.js";

const all = { microphone: "granted", control: "granted", fn_key: true, mouse: true, speech: true };

test("a dictation needs all of its permissions and something that reads speech", () => {
  assert.equal(isReady(all, { paste: true }), true);
  for (const missing of [{ microphone: "refused" }, { microphone: "not-asked" }, { fn_key: false }, { mouse: false }, { speech: false }]) {
    assert.equal(isReady({ ...all, ...missing }, { paste: false }), false, JSON.stringify(missing));
  }
});

test("the permission to press keys is needed only to paste, and a few apps are not enough", () => {
  for (const control of ["refused", "some-apps"]) {
    assert.equal(isReady({ ...all, control }, { paste: true }), false, control);
    assert.equal(isReady({ ...all, control }, { paste: false }), true, control);
  }
});

test("without an answer of the app, nothing is ready", () => {
  assert.equal(isReady(null, { paste: true }), false);
});
