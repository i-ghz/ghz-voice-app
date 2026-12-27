// What to do before the first dictation, then the button and the history.

import { button, confirm, keys } from "../lib/controls.js";
import { h } from "../lib/dom.js";
import { isMouse, plain, size, timeLeft, when } from "../lib/format.js";

export const dictations = {
  async load({ state, backend }) {
    state.history = await backend.history();
  },
  draw(app) {
    const steps = setup(app);
    const todo = steps.filter((step) => !step.done);
    return [settingsProblem(app), todo.length ? first(steps, app.state) : talk(app), history(app)];
  },
};

function settingsProblem({ state, backend, act, refresh }) {
  const { settings_problem } = state.setup;
  if (!settings_problem) return null;
  return h("section", { class: "block" },
    h("h2", {}, "Your settings"),
    h("p", {}, settings_problem),
    h("div", { class: "actions" },
      button("OK", () => act(backend.closeSettingsProblem).then(refresh), { class: "strong" }),
      button("Open the data folder", () => act(backend.openDataFolder))));
}

/// The steps before a first dictation, with what is done already. `more`: a second paragraph,
/// where the way is not the usual one.
function setup(app) {
  const { state, backend } = app;
  const { microphone, control, fn_key, mouse, speech, shortcut_problem, misplaced } = state.setup;
  const { engine, model, paste, toggle_key } = state.settings;
  // The file is there before macOS has prepared it: the step ends with the download event.
  const preparing = engine === "local" && state.download?.file === model;
  return [
    misplaced && {
      done: false,
      title: "Move GHZ Voice to your Applications folder",
      help: "It runs from its disk image or from Downloads, and macOS can then forget what you allow. Quit it with Command Q, drag it to Applications, and open it from there.",
    },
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
      action: button(microphone === "refused" ? "Open System Settings" : "Allow", ask(app, "microphone")),
    },
    // Without the paste, the text only goes to the clipboard: nothing to allow.
    paste && pasteStep(app),
    {
      done: fn_key,
      title: "Allow Input Monitoring",
      help: "To see when you hold the fn key. GHZ Voice does not look at what you type.",
      more: state.asked["input-monitoring"]
        ? ["Already on in System Settings? Restart GHZ Voice: macOS can wait for that. If this step is still here, remove GHZ Voice from the list with −, and add it again with +."]
        : toggle_key && ["Or do without fn, and press ", keys(toggle_key), " to start and to stop."],
      action: [
        state.asked["input-monitoring"] && button("Restart", () => app.act(backend.restart), { class: "strong" }),
        button("Allow", ask(app, "input-monitoring")),
        toggle_key && button("Do without", () => app.change({ hold_key: "" }), { "aria-label": "Do without fn" }),
      ],
    },
    // The permission to paste is enough for the mouse: no second step while that one is there.
    !mouse && fn_key && (!paste || control === "granted") && {
      done: false,
      title: "Allow the button of the mouse",
      help: "With Input Monitoring, GHZ Voice sees the button that you chose. The other apps see it too: in a browser, a side button also changes the page. The permission to paste avoids that.",
      action: [
        state.asked["input-monitoring"] && button("Restart", () => app.act(backend.restart), { class: "strong" }),
        button("Allow", ask(app, "input-monitoring")),
        button("Do without", () => app.change(withoutMouse(state.settings)), { "aria-label": "Do without the mouse" }),
      ],
    },
    shortcut_problem && {
      done: false,
      title: "Choose another shortcut",
      help: shortcut_problem,
      action: button("Settings", () => app.go("settings")),
    },
  ].filter(Boolean);
}

const withoutMouse = (settings) =>
  Object.fromEntries(["hold_key", "toggle_key", "again_key"].filter((key) => isMouse(settings[key])).map((key) => [key, ""]));

/// Asks macOS for a permission, then looks at the answer.
const ask = (app, page) => () =>
  app.act(() => app.backend.askPermission(page)).then(() => {
    app.state.asked[page] = true;
    return app.refresh();
  });

/// macOS changed the name of this permission twice, and since 27.3 the person adds the app alone.
function pasteStep(app) {
  const { control, control_page } = app.state.setup;
  const byHand = control_page === "System & App Protection Override";
  const why = "GHZ Voice presses Command V for you, in the app you write in.";
  let help = why;
  let more = null;
  if (control === "some-apps") {
    help = "macOS lets GHZ Voice act in a few apps only, and what it pastes is then lost.";
    more = "In the list, remove GHZ Voice with −, add it again with +, and choose Override System Protections.";
  } else if (byHand) {
    more = "In the page that opens, click +, choose GHZ Voice, then Override System Protections. macOS warns you several times, because this permission allows much more than a paste.";
  } else if (app.state.asked.accessibility) {
    more = "Already on in System Settings? Remove GHZ Voice from the list with −, and add it again with +: after an update, macOS can still hold on to the old one.";
  }
  return {
    done: control === "granted",
    title: `Allow ${control_page}`,
    help,
    more: [more && `${more} `, "Or choose Copy only, and press Command V yourself."],
    action: [
      button(byHand ? "Open System Settings" : "Allow", ask(app, "accessibility")),
      button("Copy only", () => app.change({ paste: false })),
    ],
  };
}

function speechStep(app) {
  const { state, backend } = app;
  if (state.settings.engine === "cloud") {
    return { help: "The key of your service is missing.", action: button("Add the key", () => app.go("settings")) };
  }
  if (state.download) return progress(app);
  const model = state.models.find((m) => m.recommended);
  return {
    help: [state.downloadProblem, `Download Whisper, ${size(model.bytes)}, from Hugging Face. Your voice then stays on this Mac. There are other choices in Settings.`].filter(Boolean).join(" "),
    action: button(state.downloadProblem ? "Try again" : "Download", () => app.act(() => backend.downloadModel(model.file)), { class: "strong" }),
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

const first = (steps, { history, message }) =>
  h("section", { class: "block" },
    h("h2", {}, history.length ? "Before your next dictation" : "Before your first dictation"),
    h("ol", { class: "steps" }, ...steps.map(({ done, title, help, more, action, bar }) =>
      h("li", { class: done ? "done" : "" },
        h("div", { class: "grow" },
          h("h3", {}, title),
          !done && h("p", { class: "help" }, help),
          !done && more && h("p", { class: "help" }, ...more),
          !done && bar),
        done ? h("span", {}, "Done") : h("div", { class: "side" }, action)))),
    lastMessage(message));

/// The bar shows a message for a few seconds, over another app: here it can be read later.
const lastMessage = (message) =>
  message && h("p", { class: "help" }, `Last message, ${when(message.at)}: ${message.text}`);

const FN_USES = {
  "input-source": "changes the language of the keyboard",
  emoji: "opens the emojis",
  dictation: "starts the dictation of macOS",
};

function talk(app) {
  const { state, backend, act } = app;
  const { hold_key, toggle_key, paste } = state.settings;
  const { fn_use } = state.setup;
  const where = paste ? "written where your cursor is" : "in the clipboard";
  const { title, action } = {
    idle: { title: hold_key ? ["Hold ", keys(hold_key), " and talk."] : ["Ready."], action: "Start a dictation" },
    starting: { title: ["Starting."], action: "Stop and write" },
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
      button("Show the bar", () => act(backend.showPill))),
    fn_use && h("p", { class: "help" }, `On this Mac, fn also ${FN_USES[fn_use]}. To keep it for GHZ Voice, choose “Do Nothing” for this key. `,
      button("Open the keyboard settings", ask(app, "keyboard"), { class: "quiet" })),
    lastMessage(state.message));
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
