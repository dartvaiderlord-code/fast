// SPDX-License-Identifier: MPL-2.0
//! Only native controls and the top-level internal start page may write these. Keep a
//! small snapshot for the shell, which needs them before any document exists.
#[path = "downloads.rs"]
pub mod downloads;

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, RwLock};

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub engine: String,
    pub theme: String,
    pub home: String,
    pub startup: String,
    pub restore: bool,
    pub smooth: bool,
    pub analog: bool,
    pub dark_sites: bool,
    pub language: String,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            engine: "ddg".into(),
            theme: "sea".into(),
            home: String::new(),
            startup: String::new(),
            restore: false,
            smooth: true,
            analog: false,
            dark_sites: false,
            language: "ru".into(),
        }
    }
}

impl Options {
    pub fn background(&self) -> [u8; 3] {
        match self.theme.as_str() {
            "day" => [243, 249, 255],
            "night" => [20, 22, 25],
            "dusk" => [24, 21, 44],
            _ => [12, 22, 39],
        }
    }
    pub fn search(&self) -> &'static str {
        match self.engine.as_str() {
            "google" => "https://www.google.com/search?q=%s",
            "ya" => "https://ya.ru/search/?text=%s",
            _ => "https://duckduckgo.com/?q=%s",
        }
    }
}

static OPTIONS: OnceLock<RwLock<Arc<Options>>> = OnceLock::new();
static PROFILE: OnceLock<PathBuf> = OnceLock::new();

fn shared() -> &'static RwLock<Arc<Options>> {
    OPTIONS.get_or_init(Default::default)
}

pub fn current() -> Arc<Options> {
    shared().read().unwrap().clone()
}

pub fn initialize(dir: Option<&Path>) {
    let Some(dir) = dir else { return };
    if PROFILE.set(dir.to_owned()).is_err() {
        return;
    }
    if let Ok(data) = std::fs::read(dir.join("browser-settings.json"))
        && let Ok(settings) = serde_json::from_slice::<Options>(&data)
    {
        *shared().write().unwrap() = Arc::new(settings);
    }
}

pub fn update(json: &str) -> std::io::Result<()> {
    save(serde_json::from_str(json)?)
}

pub fn snapshot() -> Option<String> {
    serde_json::to_string(current().as_ref()).ok()
}

pub fn save(settings: Options) -> std::io::Result<()> {
    let mut options = shared().write().unwrap();
    if **options == settings {
        return Ok(());
    }
    if let Some(dir) = PROFILE.get() {
        std::fs::create_dir_all(dir)?;
        let tmp = dir.join(format!("browser-settings-{}.tmp", std::process::id()));
        std::fs::write(&tmp, serde_json::to_vec(&settings)?)?;
        std::fs::rename(&tmp, dir.join("browser-settings.json"))?;
        if !settings.restore {
            let _ = std::fs::remove_file(dir.join("last-session.json"));
        }
    }
    *options = Arc::new(settings);
    Ok(())
}
