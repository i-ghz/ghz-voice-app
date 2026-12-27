// The small bar at the bottom of the screen.

import { backend, on } from "./lib/backend.js";
import { button, keys } from "./lib/controls.js";
import { bars, h, setLevel } from "./lib/dom.js";
import { isReady } from "./lib/setup.js";

const bar = document.getElementById("bar");
/// `fix`: something is missing, and the main window has the button for it.
const state = { phase: "idle", handsFree: false, notice: "", fix: false, settings: await backend.getSettings() };

const stop = () => button("Stop", backend.toggleDictation, { class: "strong" });

function parts() {
  const { hold_key, toggle_key } = state.settings;
  const shortcut = hold_key || toggle_key;
  if (state.phase === "starting") return [bars(), h("span", { class: "grow" }, "Starting"), stop()];
  if (state.phase === "listening") {
    return [bars(), h("span", { class: "grow" }, state.handsFree ? "Listening, hands free" : "Listening"), stop()];
  }
  if (state.notice) {
    const fix = () => {
      tell("");
      backend.openMain();
    };
    return [h("p", { class: "grow" }, state.notice), state.fix ? button("Fix", fix, { class: "strong" }) : button("Close", () => tell(""))];
  }
  if (state.phase === "writing") return [bars(), h("span", { class: "grow" }, "Writing")];
  return [
    button("Talk", backend.toggleDictation, { class: "strong" }),
    h("span", { class: "grow" }, shortcut ? ["or ", hold_key ? "hold " : "press ", keys(shortcut)] : ""),
    button("Open", backend.openMain),
    button("Hide", backend.hidePill),
  ];
}

let meter;
function draw() {
  bar.className = state.phase;
  bar.replaceChildren(h("div", { class: "in", role: "status" }, ...parts()));
  meter = null;
}

let hiding;
function tell(notice) {
  Object.assign(state, { notice, fix: false });
  clearTimeout(hiding);
  if (notice) hiding = setTimeout(() => tell(""), 7000);
  draw();
}

on("phase", (phase) => {
  state.phase = phase;
  // Not later: a quick press is let go before the microphone is open.
  if (phase === "starting") Object.assign(state, { handsFree: false, notice: "" });
  draw();
});
on("hands-free", () => {
  state.handsFree = true;
  draw();
});
on("level", (level) => {
  meter ??= bar.querySelectorAll(".bars i");
  setLevel(meter, level);
});
on("notice", async (notice) => {
  tell(notice);
  const mine = hiding;
  const setup = await backend.getSetup().catch(() => null);
  // Meanwhile, the message can be gone, or be another one.
  if (!setup || !state.notice || hiding !== mine) return;
  state.fix = !isReady(setup, state.settings);
  if (state.fix) draw();
});
on("settings", (settings) => {
  state.settings = settings;
  draw();
});

// The bar moves like the title of a window.
bar.addEventListener("pointerdown", (event) => {
  if (event.button === 0 && !event.target.closest("button")) backend.dragPill();
});

draw();
