// Tab controller ported from Rowser compat-0.54.2 (d8ce2a712063).
use serde::{Deserialize, Serialize};
use url::Url;
pub(crate) const HOME: &str = "https://www.google.com/";
pub(crate) const EXPRESS: &str = "rowser://start";
pub(crate) const BLANK: &str = "about:blank";
fn tab_url(raw: &str) -> bool {
    raw == EXPRESS || raw == BLANK || allowed(raw)
}
const MAX_TABS: usize = 50;
// Bound persisted session size independently of resident renderer count.
const MAX_SESSION_BYTES: usize = 3 * 1024 * 1024;
fn validated_url(raw: &str) -> Option<Url> {
    if raw.len() > 8192 {
        return None;
    }
    Url::parse(raw).ok().filter(|u| {
        matches!(u.scheme(), "https" | "http")
            && u.has_host()
            && u.username().is_empty()
            && u.password().is_none()
    })
}
pub fn allowed(raw: &str) -> bool {
    validated_url(raw).is_some()
}
#[cfg(test)]
pub fn target(raw: &str) -> Result<String, &'static str> {
    target_mode(raw, false)
}
#[cfg(test)]
fn target_mode(raw: &str, web_only: bool) -> Result<String, &'static str> {
    target_engine(raw, web_only, 0, HOME)
}
fn target_engine(
    raw: &str,
    web_only: bool,
    engine: i32,
    home: &str,
) -> Result<String, &'static str> {
    let s = raw.trim();
    if s.is_empty() {
        return Ok(home.into());
    }
    if s.len() > 8192 || s.chars().any(|c| c.is_control()) {
        return Err("Недопустимый адрес");
    }
    if s.contains("://")
        || ["about:", "javascript:", "file:", "data:", "intent:"]
            .iter()
            .any(|p| s.to_ascii_lowercase().starts_with(p))
    {
        return if allowed(s) {
            Ok(Url::parse(s).map_err(|_| "Неверный адрес")?.to_string())
        } else {
            Err("Разрешены только HTTP и HTTPS")
        };
    }
    let first = s.split('/').next().unwrap_or("");
    if !s.contains(char::is_whitespace)
        && (first.contains('.') || first == "localhost" || first.starts_with("localhost:"))
    {
        let candidate = format!("https://{s}");
        if allowed(&candidate) {
            return Ok(Url::parse(&candidate)
                .map_err(|_| "Неверный адрес")?
                .to_string());
        }
    }
    let (endpoint, key) = match engine {
        1 => ("https://yandex.ru/search/", "text"),
        2 => ("https://duckduckgo.com/", "q"),
        3 => ("https://www.bing.com/search", "q"),
        _ => ("https://www.google.com/search", "q"),
    };
    let mut u = Url::parse(endpoint).map_err(|_| "Ошибка адреса поиска")?;
    u.query_pairs_mut().append_pair(key, s);
    if engine == 0 && web_only {
        u.query_pairs_mut().append_pair("udm", "14");
    }
    Ok(u.to_string())
}
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Tab {
    pub id: i32,
    pub url: String,
    pub title: String,
}
#[derive(Serialize)]
pub(crate) struct Reply<'a> {
    pub active: i32,
    pub tabs: &'a [Tab],
    pub load: Option<String>,
    pub error: Option<String>,
    pub allowed: bool,
    pub can_reopen: bool,
    pub max_tabs: usize,
}
#[derive(Serialize, Deserialize)]
struct Session<T> {
    tabs: T,
    active: i32,
}
pub(crate) struct Browser {
    pub tabs: Vec<Tab>,
    pub active: i32,
    next: i32,
    closed: Option<Tab>,
    home: String,
    engine: i32,
    web_only: bool,
}
impl Default for Browser {
    fn default() -> Self {
        Self {
            tabs: vec![Tab {
                id: 1,
                url: HOME.into(),
                title: "Google".into(),
            }],
            active: 1,
            next: 2,
            closed: None,
            home: HOME.into(),
            engine: 0,
            web_only: false,
        }
    }
}
impl Browser {
    pub fn active_tab(&self) -> &Tab {
        self.tabs
            .iter()
            .find(|tab| tab.id == self.active)
            .expect("active tab exists")
    }
    pub fn session(&self) -> String {
        serde_json::to_string(&Session {
            tabs: &self.tabs,
            active: self.active,
        })
        .expect("serializable session")
    }
    #[cfg(windows)]
    pub fn can_reopen(&self) -> bool {
        self.closed.is_some()
    }

    fn reply(&self, load: Option<String>, error: Option<String>, permit: bool) -> Reply<'_> {
        Reply {
            active: self.active,
            tabs: &self.tabs,
            load,
            error,
            allowed: permit,
            can_reopen: self.closed.is_some(),
            max_tabs: MAX_TABS,
        }
    }
    pub fn title_for(url: &str) -> String {
        if url == EXPRESS {
            return "Экспресс-панель".into();
        }
        Url::parse(url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_owned))
            .unwrap_or_else(|| "Вкладка".into())
    }
    fn reset_tabs(&mut self, url: String) {
        let title = Self::title_for(&url);
        self.tabs = vec![Tab { id: 1, url, title }];
        self.active = 1;
        self.next = 2;
        self.closed = None;
    }
    pub fn restore(&mut self, value: &str) -> bool {
        if value.len() > MAX_SESSION_BYTES {
            return false;
        }
        let Ok(session) = serde_json::from_str::<Session<Vec<Tab>>>(value) else {
            return false;
        };
        if session.tabs.is_empty() || session.tabs.len() > MAX_TABS {
            return false;
        }
        let mut ids = std::collections::HashSet::new();
        if session.tabs.iter().any(|t| {
            t.id <= 0
                || t.id >= i32::MAX - 1
                || !ids.insert(t.id)
                || !tab_url(&t.url)
                || t.title.chars().count() > 120
        }) || !ids.contains(&session.active)
        {
            return false;
        }
        self.next = ids.iter().max().copied().unwrap_or(1) + 1;
        self.tabs = session.tabs;
        self.active = session.active;
        self.closed = None;
        true
    }
    // Page callbacks only mutate one field. No tab clone or JSON serialization.
    pub fn update_tab(&mut self, id: i32, kind: i32, value: &str) -> bool {
        if kind == 0 && value != BLANK && !allowed(value) {
            return false;
        }
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return false;
        };
        match kind {
            0 => {
                if tab.url != value {
                    tab.url.clear();
                    tab.url.push_str(value);
                }
            }
            1 => {
                let title: String = value.chars().take(120).collect();
                if tab.title != title {
                    tab.title = title;
                }
            }
            _ => return false,
        }
        true
    }
    pub fn command(&mut self, cmd: &str, id: i32, value: &str) -> Reply<'_> {
        let mut load = None;
        match cmd {
            "reset" => {
                self.reset_tabs(self.home.clone());
                load = Some(self.home.clone());
            }
            "reset_express" => {
                self.reset_tabs(EXPRESS.into());
                load = Some(EXPRESS.into());
            }
            "restore" => {
                if !self.restore(value) {
                    self.reset_tabs(self.home.clone());
                }
            }
            "express" => {
                if let Some(t) = self.tabs.iter_mut().find(|t| t.id == self.active) {
                    t.url = EXPRESS.into();
                    t.title = Self::title_for(EXPRESS);
                }
                load = Some(EXPRESS.into());
            }
            "home_setting" => {
                if value != EXPRESS && !allowed(value) {
                    return self.reply(None, Some("Неверная стартовая страница".into()), false);
                }
                self.home = if value == EXPRESS {
                    EXPRESS.into()
                } else {
                    Url::parse(value).expect("validated URL").to_string()
                };
            }
            "search_setting" => {
                if !(0..=3).contains(&id) {
                    return self.reply(None, Some("Неизвестный поисковик".into()), false);
                }
                self.engine = id;
                self.web_only = value == "web";
            }
            "new" | "new_express" | "open_link" | "open_popup" | "open_background" | "reopen" => {
                if self.tabs.len() >= MAX_TABS {
                    return self.reply(None, Some(format!("Не более {} вкладок", MAX_TABS)), false);
                }
                let Some(next) = self.next.checked_add(1) else {
                    return self.reply(None, Some("Лимит вкладок".into()), false);
                };
                let (url, title) = match cmd {
                    "new" => (self.home.clone(), Self::title_for(&self.home)),
                    "new_express" => (EXPRESS.into(), Self::title_for(EXPRESS)),
                    "open_popup" if value == BLANK => (BLANK.into(), Self::title_for(BLANK)),
                    "reopen" => match self.closed.take() {
                        Some(tab) => (tab.url, tab.title),
                        None => {
                            return self.reply(None, Some("Нет закрытых вкладок".into()), false)
                        }
                    },
                    _ => {
                        if !allowed(value) {
                            return self.reply(
                                None,
                                Some("Разрешены только HTTP и HTTPS".into()),
                                false,
                            );
                        }
                        let Ok(u) = Url::parse(value) else {
                            return self.reply(None, Some("Неверная ссылка".into()), false);
                        };
                        (u.to_string(), u.host_str().unwrap_or("Вкладка").into())
                    }
                };
                let id = self.next;
                self.next = next;
                self.tabs.push(Tab {
                    id,
                    url: url.clone(),
                    title,
                });
                if cmd != "open_background" {
                    self.active = id;
                    load = Some(url);
                }
            }
            "select" => {
                if self.tabs.iter().any(|t| t.id == id) {
                    self.active = id;
                }
            }
            "close" => {
                if let Some(i) = self.tabs.iter().position(|t| t.id == id) {
                    if self.tabs.len() == 1 {
                        return self.reply(
                            None,
                            Some("Нельзя закрыть последнюю вкладку".into()),
                            false,
                        );
                    }
                    self.closed = Some(self.tabs.remove(i));
                    if self.active == id {
                        self.active = self.tabs[i.min(self.tabs.len() - 1)].id;
                    }
                }
            }
            "navigate" | "navigate_web" | "navigate_reuse" | "home" | "home_reuse" => {
                let target = if cmd == "home" || cmd == "home_reuse" {
                    Ok(self.home.clone())
                } else {
                    target_engine(
                        value,
                        self.web_only || cmd == "navigate_web",
                        self.engine,
                        &self.home,
                    )
                };
                match target {
                    Ok(url) => {
                        let reuse = cmd == "navigate_reuse" || cmd == "home_reuse";
                        let existing = if reuse {
                            self.tabs
                                .iter()
                                .find(|t| t.id != self.active && t.url == url)
                                .map(|t| t.id)
                        } else {
                            None
                        };
                        if let Some(id) = existing {
                            self.active = id;
                        } else {
                            if let Some(t) = self.tabs.iter_mut().find(|t| t.id == self.active) {
                                t.url = url.clone();
                                t.title = Self::title_for(&url);
                            }
                            load = Some(url);
                        }
                    }
                    Err(e) => return self.reply(None, Some(e.into()), false),
                }
            }
            "url" => {
                self.update_tab(id, 0, value);
            }
            "title" => {
                self.update_tab(id, 1, value);
            }
            "allow" => return self.reply(None, None, allowed(value)),
            "state" => {}
            _ => return self.reply(None, Some("Неизвестная команда".into()), false),
        }
        self.reply(load, None, true)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn google_query_and_url_policy() {
        let u = Url::parse(&target("Википедия & Rust +").unwrap()).unwrap();
        assert_eq!(u.host_str(), Some("www.google.com"));
        assert_eq!(u.path(), "/search");
        assert_eq!(
            u.query_pairs().find(|(k, _)| k == "q").unwrap().1,
            "Википедия & Rust +"
        );
        assert_eq!(target("www.google.com").unwrap(), HOME);
        assert!(target("https://user:pass@example.com/").is_err());
        assert!(!allowed("javascript:alert(1)"));
        assert!(!allowed("file:///data/local"));
        assert!(!allowed("https://example.com@evil.example/"));
        assert!(allowed("https://example.com/"));
        assert!(allowed("http://example.com/"));
    }
    #[test]
    fn lightweight_search_is_still_google() {
        let u = Url::parse(&target_mode("Википедия", true).unwrap()).unwrap();
        assert_eq!(u.host_str(), Some("www.google.com"));
        assert_eq!(u.query_pairs().find(|(k, _)| k == "udm").unwrap().1, "14");
        assert_eq!(
            u.query_pairs().find(|(k, _)| k == "q").unwrap().1,
            "Википедия"
        );
        assert_eq!(
            target_mode("https://example.com/", true).unwrap(),
            "https://example.com/"
        );
    }
    #[test]
    fn restore_session_is_bounded_and_validated() {
        let mut b = Browser::default();
        b.command("open_background", 0, "https://example.com/");
        b.command("select", 2, "");
        let saved = serde_json::to_string(&b.command("state", 0, "")).unwrap();
        let mut restored = Browser::default();
        assert!(restored.restore(&saved));
        assert_eq!(restored.active, 2);
        assert_eq!(restored.tabs.len(), 2);
        assert_eq!(restored.command("new", 0, "").active, 3);
        for bad in [
            r#"{"active":1,"tabs":[]}"#,
            r#"{"active":2,"tabs":[{"id":1,"url":"https://example.com/","title":"x"}]}"#,
            r#"{"active":1,"tabs":[{"id":1,"url":"file:///data","title":"x"}]}"#,
            r#"{"active":1,"tabs":[{"id":1,"url":"https://example.com/","title":"x"},{"id":1,"url":"https://example.org/","title":"y"}]}"#,
        ] {
            assert!(!restored.restore(bad));
        }
        assert_eq!(restored.tabs.len(), 3);
    }
    #[test]
    fn link_tabs_and_reopen() {
        let mut b = Browser::default();
        let start = b.active;
        let original = b.tabs[0].url.clone();
        let reply = b.command("open_background", 0, "https://example.com/a?q=1");
        assert_eq!(reply.active, start);
        assert!(reply.load.is_none());
        let background = b.tabs.last().unwrap().id;
        assert_eq!(b.tabs[1].url, "https://example.com/a?q=1");
        assert_eq!(b.tabs[0].url, original);
        assert!(b
            .command("open_link", 0, "javascript:alert(1)")
            .error
            .is_some());
        assert!(b
            .command("open_background", 0, "file:///data/local")
            .error
            .is_some());
        let reply = b.command("open_link", 0, "https://example.org/");
        assert_ne!(reply.active, start);
        assert_eq!(reply.load.as_deref(), Some("https://example.org/"));
        let foreground = b.active;
        let reply = b.command("close", foreground, "");
        assert!(reply.can_reopen);
        let reopened = b.command("reopen", 0, "");
        assert!(!reopened.can_reopen);
        assert_ne!(reopened.active, foreground);
        assert_eq!(reopened.load.as_deref(), Some("https://example.org/"));
        assert_eq!(b.command("select", background, "").active, background);
        while b.tabs.len() < MAX_TABS {
            assert!(b.command("new", 0, "").error.is_none());
        }
        assert_eq!(b.tabs.len(), MAX_TABS);
        assert!(b
            .command("open_background", 0, "https://example.net/")
            .error
            .is_some());
    }
    #[test]
    fn metadata_fast_path_does_not_change_other_tabs() {
        let mut b = Browser::default();
        b.command("open_background", 0, "https://example.com/");
        assert!(b.update_tab(2, 0, "https://example.org/a"));
        assert!(b.update_tab(2, 1, &"Я".repeat(200)));
        assert_eq!(b.tabs[1].title.chars().count(), 120);
        assert_eq!(b.tabs[0].url, HOME);
        assert_eq!(b.active, 1);
        assert!(!b.update_tab(2, 0, "file:///data/local"));
        assert!(!b.update_tab(2, 0, "https://user:pass@example.org/"));
        assert!(!b.update_tab(99, 1, "missing"));
        assert!(!b.update_tab(2, 9, "invalid"));
        assert_eq!(b.tabs[1].url, "https://example.org/a");
        assert!(b.update_tab(2, 0, "https://example.org/a"));
    }
    #[test]
    fn express_is_internal_only() {
        let mut b = Browser::default();
        assert!(!allowed(EXPRESS));
        assert!(target(EXPRESS).is_err());
        assert!(b.command("open_link", 0, EXPRESS).error.is_some());
        assert!(b.command("home_setting", 0, EXPRESS).error.is_none());
        assert_eq!(b.command("reset", 0, "").tabs[0].url, EXPRESS);
        assert_eq!(b.command("new", 0, "").load.as_deref(), Some(EXPRESS));
        let saved = serde_json::to_string(&b.command("state", 0, "")).unwrap();
        assert!(b.restore(&saved));
        assert_eq!(b.tabs.len(), 2);
        b.command("home_setting", 0, HOME);
        assert_eq!(
            b.command("reset_express", 0, "").tabs[0].title,
            "Экспресс-панель"
        );
        assert!(!b.update_tab(1, 0, EXPRESS));
        assert_eq!(b.command("reset", 0, "").tabs[0].url, HOME);
    }
    #[test]
    fn configurable_home_and_search_and_reuse() {
        let mut b = Browser::default();
        assert!(b
            .command("home_setting", 0, "file:///data/local")
            .error
            .is_some());
        assert!(b
            .command("home_setting", 0, "https://www.youtube.com/")
            .error
            .is_none());
        assert_eq!(
            b.command("restore", 0, "").tabs[0].url,
            "https://www.youtube.com/"
        );
        for (engine, host, key) in [
            (0, "www.google.com", "q"),
            (1, "yandex.ru", "text"),
            (2, "duckduckgo.com", "q"),
            (3, "www.bing.com", "q"),
        ] {
            b.command("search_setting", engine, "web");
            let reply = b.command("navigate", 0, "кот & Rust +");
            let url = Url::parse(reply.load.as_deref().unwrap()).unwrap();
            assert_eq!(url.host_str(), Some(host));
            assert_eq!(
                url.query_pairs().find(|(k, _)| k == key).unwrap().1,
                "кот & Rust +"
            );
            assert_eq!(url.query_pairs().any(|(k, _)| k == "udm"), engine == 0);
        }
        let first = b.active;
        let new = b.command("new", 0, "");
        assert_eq!(new.load.as_deref(), Some("https://www.youtube.com/"));
        let second = b.active;
        b.command("navigate", 0, "https://example.com/");
        b.command("select", first, "");
        let reused = b.command("navigate_reuse", 0, "https://example.com/");
        assert_eq!(reused.active, second);
        assert!(reused.load.is_none());
        assert_eq!(b.tabs.len(), 2);
        let fresh = b.command("new", 0, "");
        assert_eq!(fresh.load.as_deref(), Some("https://www.youtube.com/"));
        assert_ne!(fresh.active, second);
        assert_eq!(b.tabs.len(), 3);
    }
    #[test]
    fn fifty_tabs_restore_without_old_session_limit() {
        let mut b = Browser::default();
        for i in 1..MAX_TABS {
            let url = format!("https://example.com/{}/{}", i, "a".repeat(6000));
            assert!(b.command("open_background", 0, &url).error.is_none());
        }
        let last = b.tabs.last().unwrap().id;
        assert_eq!(b.command("select", last, "").active, last);
        let reply = b.command("state", 0, "");
        assert_eq!(reply.max_tabs, 50);
        let saved = serde_json::to_string(&reply).unwrap();
        assert!(saved.len() > 128 * 1024);
        let mut restored = Browser::default();
        assert!(restored.restore(&saved));
        assert_eq!(restored.tabs.len(), MAX_TABS);
        assert_eq!(restored.active, last);
        assert!(restored.command("new", 0, "").error.is_some());
        restored.command("close", last, "");
        assert!(restored.command("reopen", 0, "").error.is_none());
        assert_eq!(restored.tabs.len(), MAX_TABS);
    }
    #[test]
    fn tabs_are_isolated_and_bounded() {
        let mut b = Browser::default();
        b.command("navigate", 0, "rust language");
        let old = b.tabs[0].url.clone();
        let reply = b.command("new", 0, "");
        assert_eq!(reply.active, 2);
        b.command("url", 2, "https://example.com/");
        assert_eq!(b.tabs[0].url, old);
        b.command("select", 1, "");
        assert_eq!(b.active, 1);
        while b.tabs.len() < MAX_TABS {
            assert!(b.command("new", 0, "").error.is_none());
        }
        assert_eq!(b.tabs.len(), MAX_TABS);
        assert!(b.command("new", 0, "").error.is_some());
        b.command("close", b.active, "");
        assert_eq!(b.tabs.len(), MAX_TABS - 1);
        assert!(b.tabs.iter().any(|t| t.id == b.active));
    }
}
