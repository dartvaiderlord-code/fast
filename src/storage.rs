use crate::browser::{allowed, Browser, EXPRESS, HOME};
use serde::{Deserialize, Serialize};
#[cfg(windows)]
use std::path::PathBuf;
use std::{
    fs,
    io::{self, Read, Write},
    path::Path,
};
#[cfg(windows)]
use url::Url;

const MAX_PROFILE_BYTES: u64 = 12 * 1024 * 1024;
pub const SEARCH_ENGINES: [&str; 4] = ["Google", "Яндекс", "DuckDuckGo", "Bing"];

#[derive(Clone, Deserialize, Serialize)]
pub struct Site {
    pub title: String,
    pub url: String,
}

impl Site {
    pub fn new(title: &str, url: &str) -> Self {
        Self {
            title: title.chars().take(120).collect(),
            url: url.into(),
        }
    }

    #[cfg(windows)]
    pub fn label(&self) -> String {
        let host = Url::parse(&self.url)
            .ok()
            .and_then(|url| url.host_str().map(str::to_owned))
            .unwrap_or_default();
        if host == self.title || self.title.is_empty() {
            host
        } else {
            format!("{}  ·  {host}", self.title)
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
pub enum Performance {
    Memory,
    #[default]
    Balanced,
    Speed,
}

impl Performance {
    #[cfg(windows)]
    pub fn resident_limit(self) -> usize {
        match self {
            Self::Memory => 1,
            Self::Balanced => 4,
            Self::Speed => 8,
        }
    }
}

#[derive(Clone, Deserialize, PartialEq, Serialize)]
pub enum Startup {
    Session,
    Express,
    Home,
    Url(String),
}

#[derive(Deserialize, Serialize)]
#[serde(default)]
pub struct Profile {
    pub bookmarks: Vec<Site>,
    pub history: Vec<Site>,
    pub shortcuts: Vec<Site>,
    pub session: String,
    pub home: String,
    pub search: usize,
    pub restore_session: bool,
    pub startup: Option<Startup>,
    pub compact: bool,
    pub dark_theme: bool,
    #[serde(skip_serializing)]
    dark_ui: bool,
    pub block_ads: bool,
    pub web_search: bool,
    pub bottom_address: bool,
    #[serde(skip_serializing)]
    dark_sites: bool,
    pub performance: Performance,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            bookmarks: Vec::new(),
            history: Vec::new(),
            shortcuts: [
                ("Google", HOME),
                ("YouTube", "https://www.youtube.com/"),
                ("Яндекс", "https://ya.ru/"),
                ("Wikipedia", "https://ru.wikipedia.org/"),
            ]
            .into_iter()
            .map(|(title, url)| Site::new(title, url))
            .collect(),
            session: String::new(),
            home: EXPRESS.into(),
            search: 0,
            restore_session: true,
            startup: None,
            compact: false,
            dark_theme: false,
            dark_ui: false,
            block_ads: true,
            web_search: false,
            bottom_address: false,
            dark_sites: false,
            performance: Performance::Balanced,
        }
    }
}

impl Profile {
    pub fn startup(&self) -> &Startup {
        self.startup.as_ref().unwrap_or(if self.restore_session {
            &Startup::Session
        } else {
            &Startup::Home
        })
    }

    pub fn restore_browser(&self) -> Browser {
        let mut browser = Browser::default();
        browser.command("home_setting", 0, &self.home);
        browser.command(
            "search_setting",
            self.search as i32,
            if self.web_search { "web" } else { "" },
        );
        match self.startup() {
            Startup::Session if browser.restore(&self.session) => {}
            Startup::Express => {
                browser.command("reset_express", 0, "");
            }
            Startup::Url(url) if allowed(url) => {
                browser.command("navigate", 0, url);
            }
            _ => {
                browser.command("reset", 0, "");
            }
        }
        browser
    }

    pub fn load(dir: &Path) -> io::Result<Self> {
        let path = dir.join("profile.json");
        let file = match fs::File::open(path) {
            Ok(file) => file,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(err) => return Err(err),
        };
        let mut bytes = Vec::new();
        file.take(MAX_PROFILE_BYTES + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_PROFILE_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Профиль слишком большой",
            ));
        }
        let mut profile: Self = serde_json::from_slice(&bytes)?;
        profile.dark_theme |= profile.dark_ui || profile.dark_sites;
        profile.search = profile.search.min(SEARCH_ENGINES.len() - 1);
        if profile.home != EXPRESS && !allowed(&profile.home) {
            profile.home = EXPRESS.into();
        }
        if matches!(&profile.startup, Some(Startup::Url(url)) if !allowed(url)) {
            profile.startup = Some(Startup::Express);
        }
        for (sites, limit) in [
            (&mut profile.bookmarks, 100),
            (&mut profile.history, 120),
            (&mut profile.shortcuts, 12),
        ] {
            sites.retain(|site| allowed(&site.url) && site.title.chars().count() <= 120);
            sites.truncate(limit);
        }
        Ok(profile)
    }

    pub fn save(&self, dir: &Path) -> io::Result<()> {
        fs::create_dir_all(dir)?;
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer(file.as_file_mut(), self)?;
        file.flush()?;
        file.as_file().sync_all()?;
        file.persist(dir.join("profile.json"))?;
        Ok(())
    }

    #[cfg(windows)]
    pub fn data_dir() -> Option<PathBuf> {
        std::env::var_os("LOCALAPPDATA").map(|path| PathBuf::from(path).join("Rusty"))
    }

    pub fn visit(&mut self, site: Site) -> bool {
        if self
            .history
            .first()
            .is_some_and(|old| old.url == site.url && old.title == site.title)
        {
            return false;
        }
        self.history.retain(|old| old.url != site.url);
        self.history.insert(0, site);
        self.history.truncate(120);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_round_trip_can_replace_previous_session() {
        let dir = tempfile::tempdir().unwrap();
        let mut profile = Profile::load(dir.path()).unwrap();
        let mut browser = profile.restore_browser();
        assert_eq!(browser.active_tab().url, EXPRESS);
        browser.command("navigate", 0, "https://example.org/");
        browser.command("open_background", 0, "https://example.net/");
        profile.session = browser.session();
        profile.visit(Site::new("Example", "https://example.org/"));
        profile.save(dir.path()).unwrap();

        let mut restored = Profile::load(dir.path()).unwrap();
        let browser = restored.restore_browser();
        assert_eq!(browser.active_tab().url, "https://example.org/");
        assert_eq!(browser.tabs.len(), 2);
        assert_eq!(restored.history[0].title, "Example");
        restored.restore_session = false;
        restored.save(dir.path()).unwrap();
        assert_eq!(
            Profile::load(dir.path())
                .unwrap()
                .restore_browser()
                .tabs
                .len(),
            1
        );
    }

    #[test]
    fn startup_home_and_new_tab_are_independent() {
        let profile = Profile {
            startup: Some(Startup::Url("https://ya.ru/".into())),
            home: "https://ru.wikipedia.org/".into(),
            ..Profile::default()
        };
        let mut browser = profile.restore_browser();
        assert_eq!(browser.active_tab().url, "https://ya.ru/");
        browser.command("new_express", 0, "");
        assert_eq!(browser.active_tab().url, EXPRESS);
        browser.command("home", 0, "");
        assert_eq!(browser.active_tab().url, profile.home);
    }

    #[test]
    fn older_profile_keeps_startup_behavior() {
        let profile: Profile =
            serde_json::from_str(r#"{"restore_session":false,"home":"https://ya.ru/"}"#).unwrap();
        assert_eq!(profile.restore_browser().active_tab().url, "https://ya.ru/");
    }

    #[test]
    fn either_legacy_dark_setting_enables_the_unified_theme() {
        let dir = tempfile::tempdir().unwrap();
        for old in [
            r#"{"dark_ui":true,"dark_sites":false}"#,
            r#"{"dark_ui":false,"dark_sites":true}"#,
        ] {
            let path = dir.path().join("profile.json");
            fs::write(&path, old).unwrap();
            let mut profile = Profile::load(dir.path()).unwrap();
            assert!(profile.dark_theme);
            profile.dark_theme = false;
            profile.save(dir.path()).unwrap();
            let saved = fs::read_to_string(path).unwrap();
            assert!(!saved.contains("dark_ui") && !saved.contains("dark_sites"));
            assert!(!Profile::load(dir.path()).unwrap().dark_theme);
        }
    }
}
