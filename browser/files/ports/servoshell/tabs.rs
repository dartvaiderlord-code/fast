// SPDX-License-Identifier: MPL-2.0
//! Tab slots outlive their Servo browsing contexts. A sleeping slot owns only
//! metadata. No document, pending network load or texture is retained by it.
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;

use servo::{JSValue, LoadStatus, WebViewId};
use url::Url;

use crate::nautilus::{Mode, write_profile_file};
use crate::running_app_state::RunningAppState;
use crate::window::{ServoShellWindow, TopLevelWebViewCreationRequest};

const NEW_TAB: &str = "servo:newtab";

#[derive(Clone)]
pub(crate) enum Slot {
    Live(WebViewId),
    Sleeping(Url, String),
}

impl Slot {
    pub fn id(&self) -> Option<WebViewId> {
        match self {
            Self::Live(id) => Some(*id),
            Self::Sleeping(..) => None,
        }
    }
}

#[derive(Default)]
pub(crate) struct Tabs {
    pub slots: RefCell<Vec<Slot>>,
    pub check: Cell<bool>,
    recent: RefCell<Vec<WebViewId>>,
    pending: RefCell<Vec<WebViewId>>,
}

impl Tabs {
    pub fn activated(&self, id: WebViewId) {
        let mut recent = self.recent.borrow_mut();
        recent.retain(|i| *i != id);
        recent.push(id);
        self.check.set(true);
    }
    pub fn removed(&self, id: WebViewId) {
        self.slots.borrow_mut().retain(|slot| slot.id() != Some(id));
        self.recent.borrow_mut().retain(|i| *i != id);
        self.pending.borrow_mut().retain(|i| *i != id);
    }
    fn cold(&self, id: WebViewId, keep: usize) -> bool {
        !self
            .recent
            .borrow()
            .iter()
            .rev()
            .take(keep)
            .any(|i| *i == id)
    }
}

pub(crate) fn web_url(input: &str) -> Option<Url> {
    if input.len() > 8192 {
        return None;
    }
    let url = Url::parse(input).ok()?;
    (matches!(url.scheme(), "http" | "https")
        && url.host().is_some()
        && url.username().is_empty()
        && url.password().is_none())
    .then_some(url)
}

pub(crate) fn home() -> String {
    web_url(&servo::browser_settings::current().home)
        .map_or_else(|| NEW_TAB.into(), |u| u.to_string())
}

pub(crate) fn restore(dir: Option<&Path>) -> (Option<Url>, Vec<Url>, usize) {
    let prefs = servo::browser_settings::current();
    let startup = web_url(&prefs.startup);
    if prefs.restore
        && let Some(dir) = dir
        && let Ok(bytes) = std::fs::read(dir.join("last-session.json"))
        && let Ok((index, entries)) = serde_json::from_slice::<(usize, Vec<String>)>(&bytes)
    {
        let urls: Vec<_> = entries
            .iter()
            .take(100)
            .filter_map(|s| web_url(s))
            .collect();
        if let Some(url) = urls.get(index) {
            return (Some(url.clone()), urls, index);
        }
    }
    (startup, vec![], 0)
}

impl ServoShellWindow {
    pub(crate) fn restore_tabs(&self, urls: Vec<Url>, active: usize) {
        if urls.is_empty() {
            return;
        }
        let Some(view) = self.active_webview() else {
            return;
        };
        *self.tabs.slots.borrow_mut() = urls
            .into_iter()
            .enumerate()
            .map(|(i, url)| {
                if i == active {
                    Slot::Live(view.id())
                } else {
                    let label = url.host_str().unwrap_or_default().to_owned();
                    Slot::Sleeping(url, label)
                }
            })
            .collect();
    }

    pub(crate) fn save_tabs(&self, dir: Option<&Path>) {
        if !servo::browser_settings::current().restore {
            return;
        }
        let Some(dir) = dir else { return };
        let active_id = self.active_webview().map(|v| v.id());
        let mut active = 0;
        let mut urls = Vec::new();
        for slot in self.tabs.slots.borrow().iter() {
            let url = match slot {
                Slot::Live(id) => self.webview_by_id(*id).and_then(|v| v.url()),
                Slot::Sleeping(url, _) => Some(url.clone()),
            };
            if let Some(url) = url.and_then(|u| web_url(u.as_str())) {
                if slot.id() == active_id {
                    active = urls.len();
                }
                urls.push(url.to_string());
            }
        }
        let path = dir.join("last-session.json");
        if urls.is_empty() {
            let _ = std::fs::remove_file(path);
        } else if let Ok(bytes) = serde_json::to_vec(&(active, urls))
            && let Err(e) = write_profile_file(&path, &bytes)
        {
            log::warn!("Cannot save session: {e}");
        }
    }

    pub(crate) fn select_slot(self: &Rc<Self>, state: &Rc<RunningAppState>, index: usize) {
        let slot = self.tabs.slots.borrow().get(index).cloned();
        match slot {
            Some(Slot::Live(id)) => self.activate_webview(id),
            Some(Slot::Sleeping(url, _)) => {
                let view = self.create_and_activate_toplevel_webview(
                    state.clone(),
                    TopLevelWebViewCreationRequest::WithUrl(url),
                );
                let mut slots = self.tabs.slots.borrow_mut();
                slots.retain(|s| s.id() != Some(view.id()));
                slots[index] = Slot::Live(view.id());
            }
            None => {}
        }
    }

    pub(crate) fn close_slot(self: &Rc<Self>, state: &Rc<RunningAppState>, index: usize) {
        let slot = self.tabs.slots.borrow().get(index).cloned();
        match slot {
            Some(Slot::Live(id)) => {
                if self.active_webview().is_some_and(|v| v.id() == id) {
                    let count = self.tabs.slots.borrow().len();
                    if count <= 1 {
                        self.create_and_activate_toplevel_webview(
                            state.clone(),
                            TopLevelWebViewCreationRequest::WithUrl(Url::parse(NEW_TAB).unwrap()),
                        );
                    } else {
                        self.select_slot(
                            state,
                            if index + 1 < count {
                                index + 1
                            } else {
                                index - 1
                            },
                        );
                    }
                }
                self.close_webview(id);
            }
            Some(Slot::Sleeping(..)) => {
                self.tabs.slots.borrow_mut().remove(index);
                self.set_needs_repaint();
            }
            None => {}
        }
    }

    // Check on tab changes and load completion only. Protected tabs stay live
    // when the probe fails, or if the user returns while it is running.
    pub(crate) fn trim_tabs(self: &Rc<Self>, mode: Mode) {
        let keep = match mode {
            Mode::Ultra => 1,
            Mode::Eco => 2,
            _ => return,
        };
        if !self.tabs.check.take() || self.tabs.recent.borrow().len() <= keep {
            return;
        }
        for (id, view) in self.webviews() {
            if !self.tabs.cold(id, keep)
                || self.tabs.pending.borrow().contains(&id)
                || view.load_status() != LoadStatus::Complete
            {
                continue;
            }
            let Some(url) = view.url().filter(|u| {
                web_url(u.as_str()).is_some() || (mode == Mode::Ultra && u.as_str() == NEW_TAB)
            }) else {
                continue;
            };
            let owner = Rc::downgrade(self);
            self.tabs.pending.borrow_mut().push(id);
            view.evaluate_javascript(r#"(() => {
                if (window.opener || window.onbeforeunload || document.pictureInPictureElement ||
                    document.fullscreenElement || document.querySelector('dialog[open],iframe,[contenteditable],input[type=file],input[type=password]'))
                    return false;
                for (const m of document.querySelectorAll('video,audio')) if (!m.paused && !m.ended) return false;
                for (const e of document.querySelectorAll('input, textarea, option')) {
                    if (e.value !== e.defaultValue && e.tagName !== 'OPTION' ||
                        e.checked !== e.defaultChecked || e.selected !== e.defaultSelected) return false;
                }
                return true;
            })()"#, move |result| {
                let Some(window) = owner.upgrade() else { return };
                window.tabs.pending.borrow_mut().retain(|v| *v != id);
                if !matches!(result, Ok(JSValue::Boolean(true))) || !window.tabs.cold(id, keep) ||
                    window.active_webview().is_some_and(|v| v.id()==id) { return; }
                let Some(view) = window.webview_by_id(id) else { return };
                if view.url().as_ref()!=Some(&url) || view.load_status()!=LoadStatus::Complete { return; }
                let title = view.page_title().unwrap_or_else(|| url.to_string());
                {
                    let mut slots = window.tabs.slots.borrow_mut();
                    let Some(slot) = slots.iter_mut().find(|s|s.id()==Some(id)) else {return};
                    *slot=Slot::Sleeping(url,title);
                }
                window.close_webview(id);
            });
        }
    }
}
