// Everything the windows ask the app, and everything it tells them.
// The other side is in src-tauri/src/commands.rs and src-tauri/src/events.rs.

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

export const backend = {
  getSettings: () => invoke("get_settings"),
  saveSettings: (settings) => invoke("save_settings", { settings }),
  pickMouseButton: (on) => invoke("pick_mouse_button", { on }),
  getSetup: () => invoke("get_setup"),
  askPermission: (page) => invoke("ask_permission", { page }),
  closeSettingsProblem: () => invoke("close_settings_problem"),
  restart: () => invoke("restart"),

  microphones: () => invoke("microphones"),
  listModels: () => invoke("list_models"),
  downloadModel: (file) => invoke("download_model", { file }),
  cancelDownload: () => invoke("cancel_download"),
  deleteModel: (file) => invoke("delete_model", { file }),

  hasKey: (url) => invoke("has_key", { url }),
  setKey: (url, key) => invoke("set_key", { url, key }),
  ollamaModels: () => invoke("ollama_models"),

  toggleDictation: () => invoke("toggle_dictation"),
  history: () => invoke("history"),
  forget: ({ timestamp, cleaned }) => invoke("forget", { timestamp, cleaned }),
  forgetAll: () => invoke("forget_all"),
  copy: (text) => invoke("copy", { text }),

  openMain: () => invoke("open_main"),
  showPill: () => invoke("show_pill"),
  hidePill: () => invoke("hide_pill"),
  dragPill: () => invoke("drag_pill"),
  openDataFolder: () => invoke("open_data_folder"),
};

/// `event`: phase, level, hands-free, notice, dictation, settings, download or mouse-button.
export const on = (event, tell) => listen(event, ({ payload }) => tell(payload));
