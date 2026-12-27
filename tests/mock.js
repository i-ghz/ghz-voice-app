// A pretend app for a browser: it answers like src-tauri/src/commands.rs, with invented data.
// ?scene=new is a first start. Without it, everything is ready.

const isNew = new URLSearchParams(location.search).get("scene") === "new";
const listeners = {};
const keys = new Set();
const minutesAgo = (minutes) => Math.floor(Date.now() / 1000) - minutes * 60;

const app = {
  settings: {
    version: 2,
    engine: "local",
    model: "ggml-large-v3-turbo-q5_0.bin",
    language: "auto",
    microphone: null,
    cloud: { url: "https://api.groq.com/openai/v1", speech_model: "whisper-large-v3-turbo", text_model: "openai/gpt-oss-20b" },
    cleanup: "basic",
    ollama_model: "",
    paste: true,
    restore_clipboard: true,
    paste_shifted: false,
    say_enter: false,
    keep_history: true,
    open_at_login: false,
    toggle_key: "ctrl+alt+d",
    hold_key: "fn",
    again_key: "ctrl+cmd+v",
    words: isNew ? [] : [{ heard: "post gres", written: "Postgres" }, { heard: "you ex", written: "UX" }],
    phrases: isNew ? [] : [{ said: "my address", text: "1 Example Street, Exampletown" }],
  },
  setup: {
    microphone: isNew ? "not-asked" : "granted",
    control: isNew ? "refused" : "granted",
    control_page: "System & App Protection Override",
    fn_key: !isNew,
    mouse: true,
    speech: !isNew,
    shortcut_problem: null,
    settings_problem: null,
    fn_use: null,
    misplaced: false,
    version: "0.0.0",
  },
  models: [
    { file: "ggml-base.bin", name: "Base", about: "Small and fast. Makes mistakes, mostly outside English.", bytes: 147951465, installed: false, recommended: false },
    { file: "ggml-large-v3-turbo-q5_0.bin", name: "Large v3 Turbo, compressed", about: "The best choice for most people, in any language.", bytes: 574041195, installed: !isNew, recommended: true },
    { file: "ggml-large-v3-turbo.bin", name: "Large v3 Turbo", about: "The same model, not compressed. Three times the memory.", bytes: 1624555275, installed: false, recommended: false },
  ],
  history: isNew ? [] : [
    { timestamp: minutesAgo(4), raw: "Um, can you review the pull request before lunch? And tell me if a test is missing.", cleaned: "Can you review the pull request before lunch? And tell me if a test is missing.", app_name: "Mail", total_ms: 910 },
    { timestamp: minutesAgo(26), raw: "Move the start up check out of the main thread and add a test for it.", cleaned: "Move the start up check out of the main thread and add a test for it.", app_name: "Terminal", total_ms: 780 },
    { timestamp: minutesAgo(60 * 30), raw: "Euh, on se retrouve jeudi à quinze heures devant la gare.", cleaned: "On se retrouve jeudi à quinze heures devant la gare.", app_name: "Messages", total_ms: 820 },
  ],
};

const commands = {
  get_settings: () => app.settings,
  save_settings: ({ settings }) => {
    if (settings.hold_key && settings.hold_key === settings.toggle_key) throw "The two shortcuts must be different.";
    app.settings = settings;
    return settings;
  },
  pick_mouse_button: () => null,
  get_setup: () => app.setup,
  ask_permission: ({ page }) => {
    if (page === "microphone") app.setup.microphone = "granted";
    if (page === "accessibility") app.setup.control = "granted";
    if (page === "input-monitoring") app.setup.fn_key = app.setup.mouse = true;
  },
  close_settings_problem: () => { app.setup.settings_problem = null; },
  restart: () => null,
  microphones: () => ["MacBook Pro Microphone", "Studio Display Microphone"],
  list_models: () => app.models,
  download_model: () => null,
  cancel_download: () => null,
  delete_model: ({ file }) => { app.models.find((m) => m.file === file).installed = false; },
  has_key: ({ url }) => keys.has(url),
  set_key: ({ url, key }) => { if (key) keys.add(url); else keys.delete(url); },
  ollama_models: () => { throw "Ollama does not answer. Start it, then try again."; },
  toggle_dictation: () => null,
  history: () => app.history,
  forget: ({ timestamp }) => { app.history = app.history.filter((e) => e.timestamp !== timestamp); },
  forget_all: () => { app.history = []; },
  copy: () => null,
  open_main: () => null,
  show_pill: () => null,
  hide_pill: () => null,
  drag_pill: () => null,
  open_data_folder: () => null,
};

window.mock = {
  app,
  commands,
  /// What the page asked: [command, arguments].
  calls: [],
  tell: (event, payload) => (listeners[event] ?? []).forEach((tell) => tell({ payload })),
};

window.__TAURI__ = {
  core: {
    // Like the real one: later, and with a copy.
    invoke: async (command, args) => {
      window.mock.calls.push([command, structuredClone(args)]);
      await new Promise((resolve) => setTimeout(resolve, 5));
      return structuredClone(commands[command](args));
    },
  },
  event: { listen: async (event, tell) => (listeners[event] ??= []).push(tell) },
};
