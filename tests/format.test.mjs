import assert from "node:assert/strict";
import { test } from "node:test";

import { keyNames, plain, shortcutOf, size, timeLeft, when } from "../src/lib/format.js";

const press = (code, ...modifiers) => ({ code, ...Object.fromEntries(modifiers.map((m) => [`${m}Key`, true])) });

test("a key press becomes a shortcut that the app can read", () => {
  assert.equal(shortcutOf(press("KeyD", "alt", "ctrl")), "ctrl+alt+d");
  assert.equal(shortcutOf(press("Digit1", "meta", "shift")), "shift+cmd+1");
  assert.equal(shortcutOf(press("F5")), "f5");
  assert.equal(shortcutOf(press("Space", "alt")), "alt+space");
  assert.equal(shortcutOf(press("ControlLeft", "ctrl")), null);
});

test("a shortcut is shown with the names that are on a Mac", () => {
  assert.deepEqual(keyNames("ctrl+alt+d"), ["Control", "Option", "D"]);
  assert.deepEqual(keyNames("cmd+period"), ["Command", "."]);
  assert.deepEqual(keyNames("fn"), ["fn"]);
  assert.deepEqual(keyNames(""), []);
  assert.deepEqual(keyNames("ctrl+alt+v", true), ["Ctrl", "Alt", "V"]);
  assert.deepEqual(keyNames("cmd+space", true), ["Super", "Space"]);
  assert.deepEqual(keyNames("mouse5"), ["Front side button"]);
  assert.deepEqual(keyNames("mouse7"), ["Mouse button 7"]);
  assert.deepEqual(keyNames("alt+f5"), ["Option", "F5"]);
});

test("a size is the one that the Finder shows", () => {
  assert.equal(size(574041195), "574 MB");
  assert.equal(size(1624555275), "1.6 GB");
});

test("the time that is left comes from the speed so far", () => {
  const after = (seconds, arrived, from = 0) => timeLeft(600e6, { arrived, start: { arrived: from, at: 1000 }, now: 1000 + seconds * 1000 });
  assert.equal(after(0, 0), "");
  assert.equal(after(2.9, 100e6), "");
  assert.equal(after(10, 0), "", "nothing arrived: no division by zero");
  assert.equal(after(-50, 100e6), "", "the clock was changed");
  assert.equal(after(10, 300e6), "about 10 seconds left");
  assert.equal(after(10, 599e6), "about 5 seconds left");
  assert.equal(after(10, 90e6), "about 1 minute left");
  assert.equal(after(10, 30e6), "about 3 minutes left");
  assert.equal(after(10, 400e6, 300e6), "about 20 seconds left", "a window that opened in the middle");
});

test("a search does not look at capitals or accents", () => {
  for (const [typed, written] of [["reunion", "Réunion"], ["RÉUNION", "re\u0301union"], ["coeur", "Cœur"], ["d'accord", "D’accord"], ["ca", "Ça"]]) {
    assert.equal(plain(typed), plain(written));
  }
  assert.notEqual(plain("reunion"), plain("region"));
  assert.equal(plain("한국어 हिन्दी").normalize("NFC"), "한국어 हिन्दी");
});

test("a date says the year only when it is another one", () => {
  const now = new Date(2026, 11, 24, 18, 0);
  const formats = {};
  const at = (...date) => when(new Date(...date).getTime() / 1000, now, formats);
  assert.equal(at(2026, 11, 24, 9, 5), "Today, 09:05");
  assert.equal(at(2026, 10, 2, 23, 30), "2 November, 23:30");
  assert.equal(at(2025, 0, 1, 0, 0), "1 January 2025, 00:00");
  assert.equal(at(2026, 2, 9, 6, 7), "9 March, 06:07");
});
