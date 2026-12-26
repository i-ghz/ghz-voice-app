// What to do before the first dictation, then the button and the history.

import { button, confirm, keys } from "../lib/controls.js";
import { h } from "../lib/dom.js";
import { plain, size, timeLeft, when } from "../lib/format.js";

export const dictations = {
  async load({ state, backend }) {
    state.history = await backend.history();
  },
  draw(app) {
    const steps = setup(app);
    const todo = steps.filter((step) => !step.done);
    return [todo.length ? first(steps) : talk(app), history(app)];
  },
};

/// The steps before a first dictation, with what is done already.
function setup(app) {
  const { state, backend } = app;
  const { microphone, accessibility, fn_key, speech, shortcut_problem } = state.setup;
  const { engine, model } = state.settings;
  // The file is there before macOS has prepared it: the step ends with the download event.
  const preparing = engine === "local" && state.download?.file === model;
  const ask = (page) => () => app.act(() => backend.askPermission(page)).then(app.refresh);
  const steps = [
    {
      done: speech && !preparing,
      title: "Choose what turns speech into text",
      ...speechStep(app),
    },
    {
      done: microphone === "granted",
      title: "Allow the microphone",
      help: microphone === "refused"
        ? "macOS says no for now. Turn GHZ Voice on in System Settings, Privacy & Security, Microphone."
        : "It is open only while you dictate.",
      action: button(microphone === "refused" ? "Open System Settings" : "Allow", ask("microphone")),
    },
    // Without the paste, the text only goes to the clipboard: nothing to allow.
    state.settings.paste && {
      done: accessibility,
      title: "Allow Accessibility",
      help: "GHZ Voice presses Command V for you, in the app you write in.",
      action: button("Allow", ask("accessibility")),
    },
    {
      done: fn_key,
      title: "Allow Input Monitoring",
      help: "To see when you hold the fn key. GHZ Voice does not look at what you type. You may have to quit it and open it again.",
      action: button("Allow", ask("input-monitoring")),
    },
  ].filter(Boolean);
  if (shortcut_problem) {
    steps.push({ done: false, title: "Choose another shortcut", help: shortcut_problem, action: button("Settings", () => app.go("settings")) });
  }
  return steps;
}

function speechStep(app) {
  const { state, backend } = app;
  if (state.settings.engine === "cloud") {
    return { help: "The key of your service is missing.", action: button("Add the key", () => app.go("settings")) };
  }
  if (state.download) return progress(app);
  const model = state.models.find((m) => m.recommended);
  return {
    help: `Download Whisper, ${size(model.bytes)}, from Hugging Face. Your voice then stays on this Mac. There are other choices in Settings.`,
    action: button("Download", () => app.act(() => backend.downloadModel(model.file)), { class: "strong" }),
  };
}

export function progress({ state, backend, act }) {
  const { file, arrived } = state.download;
  const { bytes } = state.models.find((m) => m.file === file);
  const bar = h("progress", { max: bytes, value: arrived, "aria-label": "Download" });
  // Nothing can stop macOS now: no button that does nothing.
  if (arrived >= bytes) {
    return { help: "The model is here. macOS prepares it, only this once. It can take 20 seconds.", action: h("span", {}, "Preparing"), bar };
  }
  return {
    help: [`${size(arrived)} of ${size(bytes)}`, timeLeft(bytes, state.download)].filter(Boolean).join(", "),
    action: button("Cancel", () => act(backend.cancelDownload)),
    bar,
  };
}

const first = (steps) =>
  h("section", { class: "block" },
    h("h2", {}, "Before your first dictation"),
    h("ol", { class: "steps" }, ...steps.map(({ done, title, help, action, bar }) =>
      h("li", { class: done ? "done" : "" },
        h("div", { class: "grow" },
          h("h3", {}, title),
          !done && h("p", { class: "help" }, help),
          !done && bar),
        done ? h("span", {}, "Done") : action))));

function talk({ state, backend, act }) {
  const { hold_key, toggle_key, paste } = state.settings;
  const where = paste ? "written where your cursor is" : "in the clipboard";
  const { title, action } = {
    idle: { title: hold_key ? ["Hold ", keys(hold_key), " and talk."] : ["Ready."], action: "Start a dictation" },
    listening: { title: ["Listening."], action: "Stop and write" },
    writing: { title: ["Writing."], action: null },
  }[state.phase];
  return h("section", { class: "block talk" },
    h("div", { role: "status" }, h("h2", {}, ...title)),
    h("p", {}, hold_key ? `Let go, and the text is ${where}.` : `The text is ${where}.`),
    hold_key === "fn" && h("p", {}, "Press fn twice to talk without holding it. Press it again to stop."),
    toggle_key && h("p", {}, hold_key ? "Or press " : "Press ", keys(toggle_key), " to start, and again to stop."),
    h("div", { class: "actions" },
      button(action ?? "Writing", () => act(backend.toggleDictation), { class: "strong", id: "talk", disabled: action === null }),
      button("Show the bar", () => act(backend.showPill))));
}

function history(app) {
  const { state, backend, act } = app;
  const all = state.history;
  if (!state.settings.keep_history && !all.length) {
    return h("section", {}, h("h2", {}, "History"), h("p", { class: "help" }, "The history is off. You can turn it on in Settings."));
  }
  if (!all.length) {
    return h("section", {}, h("h2", {}, "History"), h("p", { class: "help" }, "Your last 200 dictations will be here, and only on this Mac."));
  }
  const search = h("input", { type: "search", id: "search", placeholder: "Search", "aria-label": "Search in the history", spellcheck: "false" });
  search.value = state.search;
  const list = h("ul", { class: "history" });
  // Keep the normalized text only while there is a search.
  const index = new Map();
  const fill = () => {
    const wanted = plain(state.search);
    if (!wanted) index.clear();
    const found = !wanted ? all : all.filter((entry) => {
      if (!index.has(entry)) index.set(entry, plain(`${entry.cleaned} ${entry.raw} ${entry.app_name ?? ""}`));
      return index.get(entry).includes(wanted);
    });
    const formats = {};
    list.replaceChildren(...found.map((entry) => line(app, entry, when(entry.timestamp, new Date(), formats))));
    if (!found.length) list.append(h("li", { class: "help" }, "Nothing found."));
  };
  search.addEventListener("input", () => {
    state.search = search.value;
    fill();
  });
  fill();
  const erase = async () => {
    if (!(await confirm("Delete the whole history?", "The text of your dictations goes away for good.", "Delete"))) return;
    await act(backend.forgetAll);
    state.search = "";
    app.refresh();
  };
  return h("section", {},
    h("div", { class: "head" }, h("h2", {}, "History"), search, button("Delete all", erase)),
    list);
}

function line({ backend, act, notice, refresh }, entry, date) {
  const copy = async () => {
    await act(async () => {
      await backend.copy(entry.cleaned);
      notice("Copied.");
    });
  };
  const where = [date, entry.app_name].filter(Boolean).join(", ");
  return h("li", {},
    h("p", { class: "text" }, entry.cleaned),
    entry.raw !== entry.cleaned && h("details", {}, h("summary", {}, "What was heard"), h("p", {}, entry.raw)),
    h("div", { class: "foot" },
      h("span", { class: "help grow" }, where),
      button("Copy", copy, { class: "quiet" }),
      button("Delete", () => act(() => backend.forget(entry)).then(refresh), { class: "quiet" })));
}
