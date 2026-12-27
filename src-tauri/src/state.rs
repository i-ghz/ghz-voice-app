//! What the whole app shares. Tauri keeps it: `app.state::<AppState>()`.

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use parking_lot::Mutex;
use reqwest::blocking::Client;

use crate::audio::recorder::Control;
use crate::cleanup::ollama;
use crate::front_app::FrontApps;
use crate::history::History;
use crate::hotkey::{Clicks, Taps, Watcher};
use crate::keys::{Keychain, Keys};
use crate::last::Last;
use crate::paste::Paster;
use crate::service;
use crate::settings::Settings;
use crate::storage::Store;
use crate::transcription::local::Whisper;

pub struct AppState {
    pub store: Store,
    pub settings: Mutex<Settings>,
    /// What to tell the person about the file of the settings, until they have read it.
    pub settings_problem: Mutex<Option<&'static str>>,
    pub history: History,
    pub keys: Box<dyn Keys>,
    pub service: service::Clients,
    pub ollama: Client,
    pub whisper: Arc<Whisper>,
    pub paster: Arc<Paster>,
    pub front_apps: FrontApps,
    pub taps: Taps,
    pub fn_key: Mutex<Option<Watcher>>,
    pub clicks: Clicks,
    pub mouse: Mutex<Option<Watcher>>,
    /// The last dictation that started, until its text is written.
    pub session: Mutex<Option<Arc<Control>>>,
    /// Held while a text is made and written.
    pub writing: Mutex<()>,
    /// Never what was dictated in a password field.
    pub last: Mutex<Option<Last>>,
    /// The model that is being downloaded, and how to stop it.
    pub download: Mutex<Option<Arc<AtomicBool>>>,
    /// Why the shortcuts of the settings are not in place.
    pub shortcut_problem: Mutex<Option<String>>,
}

impl AppState {
    pub fn new(store: Store) -> Self {
        let (settings, settings_problem) = Settings::load(&store);
        Self {
            settings: Mutex::new(settings),
            settings_problem: Mutex::new(settings_problem),
            history: History::new(store.clone()),
            store,
            keys: Box::new(Keychain::default()),
            service: service::Clients::default(),
            ollama: ollama::client(),
            whisper: Arc::default(),
            paster: Arc::default(),
            front_apps: FrontApps::default(),
            taps: Taps::default(),
            fn_key: Mutex::default(),
            clicks: Clicks::default(),
            mouse: Mutex::default(),
            session: Mutex::default(),
            writing: Mutex::default(),
            last: Mutex::default(),
            download: Mutex::default(),
            shortcut_problem: Mutex::default(),
        }
    }
}
