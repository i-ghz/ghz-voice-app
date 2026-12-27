// The settings. Each one is saved as soon as it changes.

import { button, choice, confirm, field, select, shortcut, toggle } from "../lib/controls.js";
import { h } from "../lib/dom.js";
import { isLinux, isMouse, LANGUAGES, size } from "../lib/format.js";
import { progress } from "./dictations.js";

/// Services that were read about in December 2026. Any other one with the same kind of address
/// works too.
const SERVICES = [
  { name: "Groq", url: "https://api.groq.com/openai/v1", speech_model: "whisper-large-v3-turbo", text_model: "openai/gpt-oss-20b" },
  { name: "OpenAI", url: "https://api.openai.com/v1", speech_model: "gpt-transcribe", text_model: "gpt-6-luna" },
];

export const settings = {
  async load({ state, backend }) {
    const { cloud, engine, cleanup } = state.settings;
    const usesService = engine === "cloud" || cleanup === "cloud";
    [state.microphones, state.hasKey, state.ollama] = await Promise.all([
      backend.microphones(),
      usesService ? backend.hasKey(cloud.url) : false,
      cleanup === "ollama" ? backend.ollamaModels().catch(String) : [],
    ]);
  },
  draw(app) {
    return [speech(app), cleanup(app), service(app), keys(app), after(app), about(app)];
  },
};

function speech(app) {
  const { settings, microphones } = app.state;
  const { engine, language, microphone } = settings;
  const known = microphone && !microphones.includes(microphone) ? [microphone, ...microphones] : microphones;
  return h("section", {},
    h("h2", {}, "Speech to text"),
    choice("engine", "Speech to text", [
      { value: "local", label: "On this Mac", help: "Whisper. Your voice never leaves the Mac, and it works offline." },
      { value: "cloud", label: "With a service", help: "Your voice is sent to the service below, with your own key. The service may charge you." },
    ], engine, (value) => app.change({ engine: value })),
    engine === "local" && models(app),
    select("language", "Language", LANGUAGES, language, (value) => app.change({ language: value })),
    select("microphone", "Microphone", [["", "Choose the best one"], ...known.map((name) => [name, name])], microphone ?? "",
      (value) => app.change({ microphone: value || null })));
}

function models(app) {
  const { state, backend, act } = app;
  const { model } = state.settings;
  const download = state.download && progress(app);
  const remove = (m) => async () => {
    if (!(await confirm(`Delete ${m.name}?`, `This frees ${size(m.bytes)}. You can download it again.`, "Delete"))) return;
    await act(() => backend.deleteModel(m.file));
    app.refresh();
  };
  return h("div", { class: "sub" },
    h("h3", {}, "Model"),
    choice("model", "Whisper model", state.models.map((m) => {
      const loading = state.download?.file === m.file ? download : null;
      return {
        value: m.file,
        label: m.name,
        help: loading ? loading.help : `${size(m.bytes)}. ${m.about}`,
        disabled: !m.installed,
        extra: loading?.action
          ?? (m.installed
            ? button("Delete", remove(m), { class: "quiet", "aria-label": `Delete ${m.name}` })
            : button("Download", () => act(() => backend.downloadModel(m.file)), { "aria-label": `Download ${m.name}`, disabled: state.download !== null })),
      };
    }), model, (value) => app.change({ model: value })),
    download?.bar);
}

function cleanup(app) {
  const { settings, ollama } = app.state;
  return h("section", {},
    h("h2", {}, "Clean-up"),
    choice("cleanup", "Clean-up", [
      { value: "off", label: "None", help: "The text as it was heard." },
      { value: "basic", label: "Simple rules", help: "Takes away “um”, “euh” and what you take back (“Monday, no wait, Tuesday”). Writes the “new line” and the “question mark” that you say." },
      { value: "ollama", label: "A model in Ollama", help: "Corrects the grammar and the punctuation on this Mac. Slower. Ollama is a separate app that you start yourself." },
      { value: "cloud", label: "A model of a service", help: "The text is sent to the service below, with your own key." },
    ], settings.cleanup, (value) => app.change({ cleanup: value })),
    settings.cleanup === "ollama" && (Array.isArray(ollama)
      ? select("ollama", "Ollama model", [["", "The first one"], ...new Set([settings.ollama_model, ...ollama].filter(Boolean))].map((m) => (Array.isArray(m) ? m : [m, m])),
        settings.ollama_model, (value) => app.change({ ollama_model: value }))
      : h("div", { class: "row" }, h("p", { class: "grow", role: "status" }, ollama), button("Try again", app.refresh))));
}

function service(app) {
  const { state, backend, act } = app;
  const { engine, cleanup, cloud } = state.settings;
  if (engine !== "cloud" && cleanup !== "cloud") return null;
  const set = (some) => app.change({ cloud: { ...state.settings.cloud, ...some } });
  const known = SERVICES.findIndex(({ url }) => url === cloud.url);
  const pick = (at) => {
    const { name, ...service } = SERVICES[at] ?? { url: "", speech_model: "", text_model: "" };
    return set(service);
  };
  const key = h("input", { type: "password", id: "key", autocomplete: "off", placeholder: state.hasKey ? "Saved in the keychain" : "", "aria-describedby": "key-help" });
  const save = (value) => act(() => backend.setKey(cloud.url, value)).then(app.refresh);
  key.addEventListener("change", () => {
    const { value } = key;
    key.value = "";
    if (value.trim()) save(value);
  });
  return h("section", {},
    h("h2", {}, "Service"),
    select("service", "Service", [...SERVICES.map(({ name }, i) => [i, name]), [-1, "Another one"]], known, pick),
    known < 0 && field("url", "Address", cloud.url, (url) => set({ url }), { placeholder: "https://api.example.com/v1", help: "The service must answer like the one of OpenAI." }),
    h("div", { class: "field" },
      h("label", { for: "key" }, "Your key"),
      h("div", { class: "side" }, key, state.hasKey && button("Remove", () => save(""), { "aria-label": "Remove the key" })),
      h("p", { class: "help", id: "key-help" }, "It stays in the macOS keychain, and only goes to this address.")),
    engine === "cloud" && field("speech-model", "Speech model", cloud.speech_model, (speech_model) => set({ speech_model })),
    cleanup === "cloud" && field("text-model", "Text model", cloud.text_model, (text_model) => set({ text_model })));
}

function keys(app) {
  const { hold_key, toggle_key, again_key } = app.state.settings;
  const pickMouse = isLinux ? null : (on) => app.act(() => app.backend.pickMouseButton(on));
  return h("section", {},
    h("h2", {}, "Shortcuts"),
    shortcut("hold-key", "Hold to talk",
      hold_key === "fn" ? "If fn also opens the emojis, choose “Do Nothing” for it in the keyboard settings of macOS." : "The text is written when you let go.",
      hold_key, (value) => app.change({ hold_key: value }), { fn: !isLinux, pickMouse }),
    shortcut("toggle-key", "Start and stop",
      isMouse(toggle_key) ? "Click to start, and click again to stop. Or hold the button while you talk." : "Press once to start, and once to stop.",
      toggle_key, (value) => app.change({ toggle_key: value }), { pickMouse }),
    shortcut("again-key", "Write the last dictation again", "For a text that did not arrive, or that you want in a second place.", again_key, (value) => app.change({ again_key: value }), { pickMouse }));
}

function after(app) {
  const { paste, restore_clipboard, paste_shifted, say_enter, keep_history } = app.state.settings;
  return h("section", {},
    h("h2", {}, "After a dictation"),
    toggle("paste", "Paste at the cursor", "If not, the text is only copied.", paste, (value) => app.change({ paste: value })),
    paste && toggle("restore", "Put the clipboard back", "What you had copied before is there again after the paste.", restore_clipboard, (value) => app.change({ restore_clipboard: value })),
    paste && isLinux && toggle("paste-shifted", "Paste with Ctrl+Shift+V", "For GNOME and KDE on Wayland, if you dictate mostly in a terminal. Elsewhere, GHZ Voice sees by itself that it is in a terminal.", paste_shifted, (value) => app.change({ paste_shifted: value })),
    paste && toggle("say-enter", "Say “press enter” to send", "At the end of a dictation, “press enter” or “appuie sur entrée” presses Return after the text.", say_enter, (value) => app.change({ say_enter: value })),
    toggle("history", "Keep a history", "The last 200 dictations, on this Mac only. To erase what is there, use “Delete all” in Dictations.", keep_history, (value) => app.change({ keep_history: value })));
}

const about = ({ act, backend, change, state }) =>
  h("section", {},
    toggle("login", "Open at login", "GHZ Voice is then always ready. Its window stays closed.", state.settings.open_at_login, (value) => change({ open_at_login: value })),
    h("p", { class: "help" }, `GHZ Voice ${state.setup.version} is free and open source. It has no account, it sends nothing by itself, and it does not look for updates.`),
    button("Open the data folder", () => act(backend.openDataFolder)));
