import assert from "node:assert/strict";
import { test } from "node:test";

import { findPrivate, readWords } from "../scripts/check-public.mjs";
import { isAccepted } from "../scripts/notices.mjs";

const what = (text, words) => findPrivate(text, words).map((found) => found.what);

test("private details are found", () => {
  // Written in pieces, or this file would not pass its own check.
  assert.deepEqual(what("write to sam@" + "mail.com"), ["email address"]);
  assert.deepEqual(what("ssh 81." + "2.69.142"), ["public IP address"]);
  assert.deepEqual(what("/Users/" + "sam/project"), ["home folder"]);
  assert.deepEqual(what("gs" + "k_" + "a1".repeat(20)), ["key or token"]);
  for (const key of ["sk_" + "live_" + "a1".repeat(12), "AI" + "za" + "b2".repeat(18), "hf_" + "c3".repeat(17)]) {
    assert.deepEqual(what(key), ["key or token"], key.slice(0, 4));
  }
  assert.deepEqual(what("Developer" + " ID Application: Sam (AB12CD34EF)"), ["signing identity"]);
  assert.deepEqual(what("DEVELOPMENT" + "_TEAM: AB12CD34EF"), ["signing identity"]);
  assert.deepEqual(what("<key>team" + "ID</key><string>AB12CD34EF</string>"), ["signing identity"]);
  assert.deepEqual(what("one\nour Secret-Server\n", readWords("# mine\nsecret-server\n")), ["private word"]);
});

test("examples and versions are left alone", () => {
  const text = "sam@example.com, http://127.0.0.1:11434, 192.0.2.7, icons/128x128@2x.png, /Users/you/x, 27.3.0, APPLE_TEAM_ID: ${{ secrets.APPLE_TEAM_ID }}";
  assert.deepEqual(what(text), []);
});

test("a licence is accepted when each part we need is", () => {
  for (const good of ["MIT", "MIT/Apache-2.0", "MIT OR GPL-3.0", "(MIT OR Apache-2.0) AND Unicode-3.0", "Apache-2.0 WITH LLVM-exception"]) {
    assert.equal(isAccepted(good), true, good);
  }
  for (const bad of ["GPL-3.0", "MIT AND GPL-3.0", "(MIT OR GPL-3.0) AND GPL-3.0", "none", ""]) {
    assert.equal(isAccepted(bad), false, bad);
  }
});
