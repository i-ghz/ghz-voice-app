// The main window. It keeps what the app told it in `state`, and draws one page from it.

import { backend, on } from "./lib/backend.js";
import { redraw } from "./lib/dom.js";
import { isReady } from "./lib/setup.js";
import { dictations } from "./pages/dictations.js";
import { settings } from "./pages/settings.js";
import { words } from "./pages/words.js";

const PAGES = { dictations, words, settings };

const state = {
  page: "dictations",
  settings: null,
  setup: null,
  models: [],
  /// The model that is being downloaded: { file, arrived, start, now }, for `timeLeft`.
  download: null,
  /// Why the last download has no model at its end.
  downloadProblem: "",
  /// The permissions that were asked for since the app is open: { "input-monitoring": true }.
  asked: {},
  /// The last message of the app: { text, at }. The bar shows it for a few seconds only.
  message: null,
  phase: "idle",
  history: [],
  search: "",
  microphones: [],
  hasKey: false,
  /// The models of Ollama, or the sentence that says why there are none.
  ollama: [],
  /// New lines of the dictionary and of the phrases, until both sides are written.
  drafts: { words: null, phrases: null },
};

/// What a page can use.
const app = {
  state,
  backend,
  draw,
  go,
  notice,
  /// Runs an action of the person. A problem is shown, never swallowed.
  async act(action) {
    try {
      return await action();
    } catch (problem) {
      notice(String(problem));
      return undefined;
    }
  },
  /// Changes some settings and saves them, one change after the other.
  change(some) {
    state.settings = { ...state.settings, ...some };
    saving = saving.then(async () => {
      try {
        await backend.saveSettings(state.settings);
      } catch (problem) {
        notice(String(problem));
        state.settings = await backend.getSettings();
      }
      await refresh();
    });
    return saving;
  },
  refresh,
};

const page = document.getElementById("page");
let saving = Promise.resolve();
let drawn = "";
let pointerIsDown = false;

/// Draws the page if something changed. It waits while a control is busy, and between the two
/// halves of a click: a button that is replaced in the middle would never be clicked.
function draw({ always = false } = {}) {
  if (!state.setup) return; // the app did not answer yet
  const now = JSON.stringify(state);
  if (pointerIsDown || page.querySelector("[data-busy]")) return;
  if (now === drawn && !always) return;
  drawn = now;
  redraw(page, ...PAGES[state.page].draw(app));
  for (const tab of document.querySelectorAll("nav button")) {
    if (tab.dataset.page === state.page) tab.setAttribute("aria-current", "page");
    else tab.removeAttribute("aria-current");
  }
}

function go(name) {
  state.page = name;
  draw();
  document.scrollingElement.scrollTop = 0;
  refresh();
}

/// Asks again for what can change outside this window: permissions, models, microphones.
async function refresh() {
  try {
    [state.setup, state.models] = await Promise.all([backend.getSetup(), backend.listModels()]);
    await PAGES[state.page].load?.(app);
  } catch (problem) {
    notice(String(problem));
  }
  draw();
}

let hiding;
function notice(text) {
  const box = document.getElementById("notice");
  box.textContent = text;
  box.hidden = false;
  clearTimeout(hiding);
  hiding = setTimeout(() => (box.hidden = true), 8000);
}

on("phase", (phase) => {
  state.phase = phase;
  if (phase === "listening") state.message = null;
  draw();
});
on("dictation", (entry) => {
  state.history.unshift(entry);
  draw();
});
on("notice", async (text) => {
  notice(text);
  state.message = { text, at: Math.floor(Date.now() / 1000) };
  draw();
  // The bar has a button that opens this window: have the steps ready, but never move the page of
  // a person who is using it.
  if (document.hasFocus()) return;
  await refresh();
  if (!isReady(state.setup, state.settings) && !document.hasFocus()) go("dictations");
});
// The settings can be waiting for it: see `shortcut` in controls.js.
on("mouse-button", (detail) => dispatchEvent(new CustomEvent("mouse-button", { detail })));
on("download", async ({ file, arrived, done, problem }) => {
  if (!done && !problem) {
    const now = Date.now();
    const start = state.download?.file === file ? state.download.start : { arrived, at: now };
    state.download = { file, arrived, start, now };
    state.downloadProblem = "";
    return draw();
  }
  state.download = null;
  state.downloadProblem = problem ?? "";
  if (problem) notice(problem);
  const { model, engine } = state.settings;
  const missing = !state.models.some((m) => m.file === model && m.installed);
  if (done && missing && engine === "local") await app.change({ model: file });
  else await refresh();
});

for (const tab of document.querySelectorAll("nav button")) tab.addEventListener("click", () => go(tab.dataset.page));
addEventListener("free", () => draw());
addEventListener("pointerdown", () => (pointerIsDown = true), true);
addEventListener("click", () => (pointerIsDown = false), true);
for (const end of ["pointerup", "pointercancel"]) {
  addEventListener(end, () => setTimeout(() => {
    pointerIsDown = false;
    draw();
  }), true);
}

state.settings = await backend.getSettings();
await refresh();

// A permission is given in System Settings, and macOS does not say so: look again, once at a time.
let looking = false;
addEventListener("focus", refresh);
setInterval(async () => {
  if (looking || document.hidden || isReady(state.setup, state.settings)) return;
  looking = true;
  await refresh().finally(() => (looking = false));
}, 2000);
