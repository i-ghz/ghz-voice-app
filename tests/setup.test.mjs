import assert from "node:assert/strict";
import { test } from "node:test";

import { isReady } from "../src/lib/setup.js";

const all = { microphone: "granted", accessibility: true, fn_key: true, speech: true };

test("a dictation needs all of its permissions and something that reads speech", () => {
  assert.equal(isReady(all, { paste: true }), true);
  for (const missing of [{ microphone: "refused" }, { microphone: "not-asked" }, { fn_key: false }, { speech: false }]) {
    assert.equal(isReady({ ...all, ...missing }, { paste: false }), false, JSON.stringify(missing));
  }
});

test("Accessibility is needed only to paste", () => {
  assert.equal(isReady({ ...all, accessibility: false }, { paste: true }), false);
  assert.equal(isReady({ ...all, accessibility: false }, { paste: false }), true);
});
