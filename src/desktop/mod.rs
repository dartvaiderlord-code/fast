mod chrome;
mod fullscreen;
mod tabs;
mod ui;
mod vector;
mod web;

use crate::{
    browser::{allowed, Browser, Reply, BLANK, EXPRESS},
    storage::{Performance, Profile, Site, Startup},
};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet, VecDeque},
    error::Error,
    fs::{self, File, OpenOptions},
    path::PathBuf,
    rc::Rc,
};
use ui::{Page, Ui};
use web::View;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use windows::{
    core::{w, Owned, Result, PCWSTR},
    Win32::{
        Foundation::{HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Gdi::{GetSysColorBrush, COLOR_BTNFACE},
        System::{
            Com::*,
            LibraryLoader::GetModuleHandleW,
            Memory::{
                CreateMemoryResourceNotification, LowMemoryResourceNotification,
                QueryMemoryResourceNotification,
            },
        },
        UI::{
            Controls::*,
            HiDpi::{
                GetDpiForWindow, SetProcessDpiAwarenessContext,
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            },
            Input::KeyboardAndMouse::{GetFocus, SetFocus, VK_CONTROL, VK_MENU, VK_SHIFT},
            WindowsAndMessaging::*,
        },
    },
};

const WM_EVENTS: u32 = WM_APP + 1;
const WM_ACTION: u32 = WM_APP + 2;
const WM_CLOSE_TAB: u32 = WM_APP + 3;
const SAVE_TIMER: usize = 1;
const MEMORY_TIMER: usize = 2;
const FULLSCREEN_NOTICE_TIMER: usize = 3;

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(u16)]
enum Action {
    Back = 1000,
    Forward,
    Reload,
    Home,
    SubmitAddress,
    Menu,
    New,
    Close,
    SubmitSearch,
    FocusAddress,
    Reopen,
    NextTab,
    PreviousTab,
    Express,
    Bookmark,
    Bookmarks,
    History,
    Downloads,
    ListOpen,
    ListRemove,
    ListClose,
    ShortcutAdd,
    Shortcuts,
    Google,
    Yandex,
    DuckDuckGo,
    Bing,
    ModeMemory,
    ModeBalanced,
    ModeSpeed,
    GoogleWeb,
    StartupSession,
    BottomAddress,
    DarkTheme,
    AdBlock,
    SetHomeExpress,
    SetHomeCurrent,
    Compact,
    ScrollTabsLeft,
    StartupExpress,
    StartupHome,
    StartupCurrent,
    StartupAddress,
    HideAddress,
    ScrollTabsRight,
    ExitFullscreen,
}

impl Action {
    fn from_id(id: u16) -> Option<Self> {
        (Self::Back as u16..=Self::ExitFullscreen as u16)
            .contains(&id)
            .then(|| {
                // The repr(u16) variants are contiguous in this range.
                unsafe { std::mem::transmute::<u16, Self>(id) }
            })
    }
}

fn key_action(key: u32, ctrl: bool, shift: bool, alt: bool) -> Option<Action> {
    match (key, ctrl, shift, alt) {
        (0x4c, true, false, false) | (0x44, false, false, true) => Some(Action::FocusAddress),
        (0x54, true, false, false) => Some(Action::New),
        (0x57, true, false, false) => Some(Action::Close),
        (0x54, true, true, false) => Some(Action::Reopen),
        (0x09, true, false, false) => Some(Action::NextTab),
        (0x09, true, true, false) => Some(Action::PreviousTab),
        (0x25 | 0xa6, false, false, true) | (0xa6, false, false, false) => Some(Action::Back),
        (0x27 | 0xa7, false, false, true) | (0xa7, false, false, false) => Some(Action::Forward),
        (0x24, false, false, true) => Some(Action::Express),
        (0x74, false, false, false) | (0x52, true, false, false) => Some(Action::Reload),
        (0x44, true, false, false) => Some(Action::Bookmark),
        (0x42, true, true, false) => Some(Action::Bookmarks),
        (0x48, true, false, false) => Some(Action::History),
        (0x4a, true, false, false) => Some(Action::Downloads),
        _ => None,
    }
}

enum Event {
    Environment(Result<ICoreWebView2Environment>),
    Controller(i32, u64, Result<ICoreWebView2Controller>),
    Started(i32, u64),
    Finished(i32, u64, bool, COREWEBVIEW2_WEB_ERROR_STATUS),
    Metadata(i32, u64),
    FullscreenChanged(i32, u64),
    NewTab(i32, u64, String),
    Popup(i32, u64, String, web::Popup),
    ClosePopup(i32, u64),
    ProcessFailed(i32, u64, bool),
    ThemeFailed(i32, u64, bool, String),
    Action(Action),
}

#[derive(Clone)]
struct Events {
    window: HWND,
    queue: Rc<RefCell<VecDeque<Event>>>,
}

impl Events {
    fn post(&self, event: Event) {
        let mut queue = self.queue.borrow_mut();
        let wake = queue.is_empty();
        queue.push_back(event);
        if wake {
            let _ = unsafe { PostMessageW(Some(self.window), WM_EVENTS, WPARAM(0), LPARAM(0)) };
        }
    }
}

struct App {
    ui: Ui,
    events: Events,
    profile: Profile,
    profile_dir: PathBuf,
    _profile_lock: File,
    browser: Browser,
    panel: Option<Page>,
    address_open: bool,
    editing_startup: bool,
    visible: Option<i32>,
    minimized: bool,
    fullscreen: Option<fullscreen::Fullscreen>,
    low_memory: Option<Owned<HANDLE>>,
    status: String,
    dirty: bool,
    env: Option<ICoreWebView2Environment>,
    env_starting: bool,
    env_failed: bool,
    views: HashMap<i32, View>,
    failed: HashSet<i32>,
    popup_requests: HashMap<i32, web::Popup>,
    popup_openers: HashMap<i32, i32>,
    pending: Option<(i32, u64)>,
    background: VecDeque<i32>,
    pending_express_back: HashSet<i32>,
    express_forward: HashMap<i32, String>,
    clock: u64,
}

impl App {
    fn new(ui: Ui, profile_dir: PathBuf, lock: File, profile: Profile) -> Self {
        let browser = profile.restore_browser();
        let events = Events {
            window: ui.window,
            queue: Default::default(),
        };
        Self {
            ui,
            events,
            profile,
            profile_dir,
            _profile_lock: lock,
            browser,
            panel: None,
            address_open: false,
            editing_startup: false,
            visible: None,
            minimized: false,
            fullscreen: None,
            low_memory: unsafe {
                CreateMemoryResourceNotification(LowMemoryResourceNotification)
                    .ok()
                    .map(|h| Owned::new(h))
            },
            status: String::new(),
            dirty: false,
            env: None,
            env_starting: false,
            env_failed: false,
            views: HashMap::new(),
            failed: HashSet::new(),
            popup_requests: HashMap::new(),
            popup_openers: HashMap::new(),
            pending: None,
            background: VecDeque::new(),
            pending_express_back: HashSet::new(),
            express_forward: HashMap::new(),
            clock: 0,
        }
    }

    fn start(&mut self, address: Option<String>) {
        chrome::set_dark(self.ui.window, self.profile.dark_theme);
        self.ui.set_search_engine(self.profile.search);
        self.ui.setup_shortcuts(&self.profile.shortcuts);
        if let Some(address) = address {
            self.command("navigate", 0, &address);
        } else {
            self.refresh(true);
            self.ensure_view();
        }
        if self.page() == Page::Express {
            self.ui.focus_search();
        }
    }

    fn page(&self) -> Page {
        self.panel
            .unwrap_or(if self.browser.active_tab().url == EXPRESS {
                Page::Express
            } else {
                Page::Web
            })
    }

    fn status(&mut self, value: &str) {
        if self.status != value {
            let geometry_changed = self.status.is_empty() != value.is_empty();
            self.status = value.into();
            ui::set_text(self.ui.status, value);
            if geometry_changed {
                self.layout();
            }
        }
    }

    fn changed(&mut self) {
        if !self.dirty {
            self.dirty = true;
            unsafe {
                SetTimer(Some(self.ui.window), SAVE_TIMER, 1000, None);
            }
        }
    }

    fn save(&mut self) {
        let _ = unsafe { KillTimer(Some(self.ui.window), SAVE_TIMER) };
        if self.dirty {
            self.dirty = false;
            self.profile.session = if self.profile.startup() == &Startup::Session {
                self.browser.session()
            } else {
                String::new()
            };
            if let Err(error) = self.profile.save(&self.profile_dir) {
                self.dirty = true;
                self.status(&format!("Не удалось сохранить профиль: {error}"));
                unsafe {
                    SetTimer(Some(self.ui.window), SAVE_TIMER, 5000, None);
                }
            }
        }
    }

    fn layout(&self) {
        let bounds = match &self.fullscreen {
            Some(fullscreen) => self.ui.fullscreen_layout(fullscreen.notice_visible),
            None => self.ui.layout(
                self.page(),
                &self.profile,
                self.address_open,
                !self.status.is_empty(),
            ),
        };
        if let Some(view) = self.visible.and_then(|id| self.views.get(&id)) {
            view.set_bounds(bounds);
        }
    }

    fn refresh(&mut self, address: bool) {
        let tab = self.browser.active_tab();
        let id = tab.id;
        if address && !self.editing_startup {
            ui::set_text(
                self.ui.address,
                if tab.url == EXPRESS { "" } else { &tab.url },
            );
            ui::set_text(self.ui.search, "");
        }
        let title = if tab.url == EXPRESS || tab.title.is_empty() {
            "Rusty".into()
        } else {
            format!("{} — Rusty", tab.title)
        };
        ui::set_text(self.ui.window, &title);
        self.ui.update_tabs(&self.browser.tabs, id);
        let page = self.page();
        let visible = (page == Page::Web && self.views.contains_key(&id)).then_some(id);
        if self.visible != visible {
            self.leave_fullscreen();
            if let Some(view) = self.visible.and_then(|old| self.views.get(&old)) {
                view.show(false);
            }
            self.visible = visible;
            self.layout();
            if let Some(view) = self.visible.and_then(|current| self.views.get(&current)) {
                view.show(!self.minimized);
            }
        } else {
            self.layout();
        }
        self.refresh_navigation();
    }

    fn sync_fullscreen(&mut self, id: i32) {
        let view = &self.views[&id];
        if !view.contains_fullscreen() {
            self.leave_fullscreen();
            return;
        }
        if self.fullscreen.is_some() || self.minimized {
            return;
        }
        let origin = view.url().ok().and_then(|s| url::Url::parse(&s).ok());
        let Some(origin) = origin.filter(|url| allowed(url.as_str())) else {
            return;
        };
        match fullscreen::Fullscreen::enter(self.ui.window) {
            Ok(fullscreen) => {
                self.fullscreen = Some(fullscreen);
                ui::set_text(
                    self.ui.fullscreen_notice,
                    &format!(
                        "{}   ·   Esc — выйти из полного экрана",
                        origin.origin().ascii_serialization()
                    ),
                );
                unsafe { SetTimer(Some(self.ui.window), FULLSCREEN_NOTICE_TIMER, 4000, None) };
                self.layout();
                let _ = self.views[&id].focus();
            }
            Err(error) => {
                view.exit_fullscreen();
                self.status(&error.to_string());
            }
        }
    }

    fn leave_fullscreen(&mut self) {
        let Some(fullscreen) = self.fullscreen.take() else {
            return;
        };
        let _ = unsafe { KillTimer(Some(self.ui.window), FULLSCREEN_NOTICE_TIMER) };
        if let Some(view) = self.visible.and_then(|id| self.views.get(&id)) {
            if view.contains_fullscreen() {
                view.exit_fullscreen();
            }
        }
        fullscreen.restore(self.ui.window);
        self.layout();
    }

    fn refresh_navigation(&self) {
        let view = self.visible.and_then(|id| self.views.get(&id));
        self.ui.set_navigation(
            self.panel.is_some()
                || view.is_some_and(|view| view.can_go(false) || view.return_to_express),
            view.is_some_and(|view| view.can_go(true))
                || self.express_forward.contains_key(&self.browser.active),
            self.page() == Page::Web,
            view.is_some_and(|view| view.loading),
        );
    }

    fn close_view(&mut self, id: i32) {
        if self.visible == Some(id) {
            self.leave_fullscreen();
        }
        self.forget_popup(id);
        self.views.remove(&id);
        if self.views.is_empty() {
            let _ = unsafe { KillTimer(Some(self.ui.window), MEMORY_TIMER) };
        }
        if self.visible == Some(id) {
            self.visible = None;
        }
    }

    fn forget_popup(&mut self, id: i32) {
        self.popup_requests.remove(&id);
        self.popup_openers.retain(|child, opener| {
            if *opener == id {
                self.popup_requests.remove(child);
            }
            *child != id && *opener != id
        });
    }

    fn open_popup(&mut self, opener: i32, url: &str, request: web::Popup) {
        let reply = self.browser.command("open_popup", 0, url);
        if let Some(error) = reply.error {
            self.status(&error);
            return;
        }
        let id = self.browser.active;
        self.popup_requests.insert(id, request);
        self.popup_openers.insert(id, opener);
        self.panel = None;
        self.address_open = false;
        self.changed();
        self.refresh(true);
        self.ensure_view();
    }

    fn use_view(&mut self, id: i32) {
        self.clock += 1;
        if let Some(view) = self.views.get_mut(&id) {
            view.used = self.clock;
        }
    }

    fn low_memory(&self) -> bool {
        self.low_memory.as_ref().is_some_and(|handle| {
            let mut low = Default::default();
            unsafe { QueryMemoryResourceNotification(**handle, &mut low).is_ok() && low.as_bool() }
        })
    }

    fn resident_limit(&self) -> usize {
        if self.low_memory() {
            1
        } else {
            self.profile.performance.resident_limit()
        }
    }

    fn trim(&mut self, max: usize) {
        let active = self.browser.active;
        while self.views.len() > max {
            let evict = self
                .views
                .iter()
                .filter(|(id, view)| {
                    **id != active
                        && !self.popup_openers.contains_key(id)
                        && !self.popup_openers.values().any(|opener| opener == *id)
                        && !view.playing_audio()
                })
                .min_by_key(|(_, view)| view.used)
                .map(|(id, _)| *id);
            let Some(id) = evict else { break };
            self.close_view(id);
        }
    }

    fn ensure_view(&mut self) {
        if self.pending.is_some() || self.env_failed {
            return;
        }
        let active = self.browser.active;
        let foreground = self.browser.active_tab().url != EXPRESS
            && !self.views.contains_key(&active)
            && !self.failed.contains(&active);
        let limit = self.resident_limit();
        let preload = self.profile.performance == Performance::Speed
            && limit > 1
            && self.views.len() < limit
            && self.env.is_some();
        let id = if foreground {
            self.trim(limit - 1);
            Some(active)
        } else if let Some(id) = self.popup_requests.keys().next() {
            Some(*id)
        } else if preload {
            self.background.pop_front()
        } else {
            None
        };
        let Some(id) = id else {
            if self.views.is_empty() {
                self.env = None;
            }
            return;
        };
        if self.env.is_none() {
            if !self.env_starting {
                self.env_starting = true;
                self.status("Запуск WebView2…");
                if let Err(error) =
                    web::start_environment(self.events.clone(), &self.profile_dir.join("WebView2"))
                {
                    self.env_error(&error.to_string());
                }
            }
            return;
        }
        self.background.retain(|queued| *queued != id);
        self.clock += 1;
        let generation = self.clock;
        self.pending = Some((id, generation));
        if id == active {
            self.status("Загрузка страницы…");
        }
        if let Err(error) = web::start_view(
            self.env.as_ref().unwrap(),
            self.events.clone(),
            self.ui.window,
            id,
            generation,
        ) {
            self.controller_ready(id, generation, Err(error));
        }
    }

    fn env_error(&mut self, error: &str) {
        self.env_starting = false;
        self.env_failed = true;
        self.status(&format!(
            "WebView2 не запустился. Проверьте наличие WebView2 Runtime. {error}"
        ));
    }

    fn controller_ready(
        &mut self,
        id: i32,
        generation: u64,
        result: Result<ICoreWebView2Controller>,
    ) {
        if self.pending != Some((id, generation)) {
            if let Ok(controller) = result {
                let _ = unsafe { controller.Close() };
            }
            return;
        }
        self.pending = None;
        let url = self
            .browser
            .tabs
            .iter()
            .find(|tab| tab.id == id)
            .map(|tab| tab.url.clone());
        // Selection or the memory policy may have changed during asynchronous creation.
        let wanted = id == self.browser.active
            || self.popup_requests.contains_key(&id)
            || (self.profile.performance == Performance::Speed
                && !self.low_memory()
                && self.views.len() < self.resident_limit());
        let result = match (
            result,
            url.filter(|url| wanted && url != EXPRESS),
            self.env.as_ref(),
        ) {
            (Ok(controller), Some(url), Some(env)) => {
                View::attach(controller, env, &self.events, id, generation).map(|view| (view, url))
            }
            (Ok(controller), _, _) => {
                let _ = unsafe { controller.Close() };
                self.ensure_view();
                return;
            }
            (Err(error), _, _) => Err(error),
        };
        match result {
            Ok((mut view, url)) => {
                if let Err(error) = view
                    .set_filtering(self.profile.block_ads)
                    .and_then(|_| view.set_dark(self.profile.dark_theme))
                {
                    self.status(&format!("Не удалось применить настройки WebView2: {error}"));
                }
                view.return_to_express = self.pending_express_back.remove(&id);
                if self.views.is_empty() {
                    unsafe { SetTimer(Some(self.ui.window), MEMORY_TIMER, 15_000, None) };
                }
                self.views.insert(id, view);
                self.use_view(id);
                self.trim(self.resident_limit());
                self.refresh(false);
                if self.visible != Some(id) {
                    if let Some(view) = self.views.get(&id) {
                        view.show(false);
                    }
                }
                if let Some(request) = self.popup_requests.remove(&id) {
                    if let Err(error) = request.attach(&self.views[&id].web) {
                        self.forget_popup(id);
                        self.status(&format!("Не удалось открыть окно сайта: {error}"));
                    } else if self.visible == Some(id) {
                        let _ = self.views[&id].focus();
                    }
                } else {
                    self.navigate_view(id, &url);
                }
            }
            Err(error) => {
                self.forget_popup(id);
                self.failed.insert(id);
                if id == self.browser.active {
                    self.status(&format!(
                        "Не удалось открыть вкладку: {error}. Нажмите «Обновить» для повтора."
                    ));
                }
            }
        }
        self.ensure_view();
    }

    fn navigate_view(&mut self, id: i32, url: &str) {
        if let Some(view) = self.views.get_mut(&id) {
            view.loading = true;
            if let Err(error) = view.navigate(url) {
                view.loading = false;
                if id == self.browser.active {
                    self.status(&format!("Не удалось открыть адрес: {error}"));
                }
            }
        }
    }

    fn valid_view(&self, id: i32, generation: u64) -> bool {
        self.views
            .get(&id)
            .is_some_and(|view| view.generation == generation)
    }

    fn on_event(&mut self, event: Event) {
        match event {
            Event::Action(action) => self.action(action),
            Event::Environment(result) => {
                self.env_starting = false;
                match result {
                    Ok(env) => {
                        self.env = Some(env);
                        self.ensure_view();
                    }
                    Err(error) => self.env_error(&error.to_string()),
                }
            }
            Event::Controller(id, generation, result) => {
                self.controller_ready(id, generation, result)
            }
            Event::FullscreenChanged(id, generation)
                if self.valid_view(id, generation) && self.visible == Some(id) =>
            {
                self.sync_fullscreen(id);
            }
            Event::Started(id, generation) if self.valid_view(id, generation) => {
                if self.visible == Some(id) {
                    self.leave_fullscreen();
                }
                self.views.get_mut(&id).unwrap().loading = true;
                if self.visible == Some(id) {
                    self.status("Загрузка страницы…");
                    self.refresh_navigation();
                }
            }
            Event::Finished(id, generation, success, code) if self.valid_view(id, generation) => {
                if !success && code == COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED {
                    return;
                }
                self.views.get_mut(&id).unwrap().loading = false;
                self.metadata(id, success);
                if self.visible == Some(id) {
                    self.status(if success {
                        ""
                    } else {
                        "Страница не загрузилась. Проверьте адрес или подключение."
                    });
                    self.refresh_navigation();
                }
            }
            Event::Metadata(id, generation) if self.valid_view(id, generation) => {
                self.metadata(id, false);
                if self.visible == Some(id) {
                    self.refresh_navigation();
                }
            }
            Event::Popup(id, generation, url, request)
                if self.visible == Some(id) && self.valid_view(id, generation) =>
            {
                self.open_popup(id, &url, request);
            }
            Event::ClosePopup(id, generation) if self.valid_view(id, generation) => {
                if let Some(&opener) = self.popup_openers.get(&id) {
                    let was_active = self.browser.active == id;
                    self.command("close", id, "");
                    if was_active && self.browser.active != opener {
                        self.command("select", opener, "");
                    }
                }
            }
            Event::NewTab(id, generation, url)
                if self.visible == Some(id) && self.valid_view(id, generation) =>
            {
                self.command("open_background", 0, &url);
            }
            Event::ThemeFailed(id, generation, enabled, error)
                if self.visible == Some(id)
                    && self.valid_view(id, generation)
                    && enabled == self.profile.dark_theme =>
            {
                self.status(&format!("Не удалось переключить оформление сайта: {error}"));
            }
            Event::ProcessFailed(id, generation, all) if self.valid_view(id, generation) => {
                if all {
                    if let Some((id, _)) = self.pending.take() {
                        self.failed.insert(id);
                    }
                    self.popup_requests.clear();
                    self.popup_openers.clear();
                    self.leave_fullscreen();
                    let _ = unsafe { KillTimer(Some(self.ui.window), MEMORY_TIMER) };
                    self.views.clear();
                    self.visible = None;
                    self.env = None;
                    self.env_failed = true;
                } else {
                    self.close_view(id);
                }
                self.failed.insert(id);
                if all {
                    self.failed.insert(self.browser.active);
                }
                if all || id == self.browser.active {
                    self.status("Процесс WebView2 завершился. Нажмите «Обновить» для повтора.");
                    self.refresh_navigation();
                }
            }
            _ => {}
        }
    }

    fn metadata(&mut self, id: i32, record_visit: bool) {
        let Some(view) = self.views.get(&id) else {
            return;
        };
        let Ok(url) = view.url() else { return };
        if url != BLANK && !allowed(&url) {
            return;
        }
        let Some(tab) = self.browser.tabs.iter().find(|tab| tab.id == id) else {
            return;
        };
        if tab.url == EXPRESS {
            return;
        }
        let title = view
            .title()
            .ok()
            .filter(|title| !title.trim().is_empty())
            .unwrap_or_else(|| Browser::title_for(&url));
        let site = Site::new(&title, &url);
        let url_changed = tab.url != site.url;
        let title_changed = tab.title != site.title;
        if url_changed {
            self.browser.update_tab(id, 0, &site.url);
        }
        if title_changed {
            self.browser.update_tab(id, 1, &site.title);
        }
        let active = id == self.browser.active;
        let visit_changed = active && record_visit && url != BLANK && self.profile.visit(site);
        if url_changed || title_changed || visit_changed {
            self.changed();
        }
        if active
            && url_changed
            && !self.editing_startup
            && unsafe { GetFocus() } != self.ui.address
        {
            ui::set_text(self.ui.address, &url);
        }
        if title_changed {
            let tab = self.browser.active_tab();
            if active {
                ui::set_text(self.ui.window, &format!("{} — Rusty", tab.title));
            }
            self.ui.update_tabs(&self.browser.tabs, tab.id);
        }
    }

    fn command(&mut self, command: &str, id: i32, value: &str) {
        let previous_id = self.browser.active;
        let from_express = self.browser.active_tab().url == EXPRESS;
        let Reply { load, error, .. } = self.browser.command(command, id, value);
        if let Some(error) = error {
            self.status(&error);
            return;
        }
        let active = self.browser.active;
        if command == "close" {
            self.close_view(id);
            self.background.retain(|queued| *queued != id);
            self.failed.remove(&id);
            self.pending_express_back.remove(&id);
            self.express_forward.remove(&id);
        }
        if command == "open_background" {
            let id = self.browser.tabs.last().unwrap().id;
            if self.profile.performance == Performance::Speed {
                self.background.push_back(id);
            }
            self.changed();
            self.ui.update_tabs(&self.browser.tabs, active);
            self.layout();
            self.ensure_view();
            return;
        }
        if let Some(target) = load.as_deref() {
            self.failed.remove(&active);
            self.express_forward.remove(&active);
            if target == EXPRESS || (from_express && active == previous_id) {
                self.close_view(active);
            }
            if target != EXPRESS && from_express && active == previous_id {
                self.pending_express_back.insert(active);
            } else {
                self.pending_express_back.remove(&active);
            }
            if target != EXPRESS {
                self.navigate_view(active, target);
            }
        }
        self.address_open = false;
        if self.editing_startup {
            self.clear_startup_field();
        }
        self.panel = None;
        self.status("");
        self.use_view(active);
        self.changed();
        self.refresh(command != "close" || previous_id == id);
        self.ensure_view();
        if self.page() == Page::Express {
            self.ui.focus_search();
        }
    }

    fn history_step(&mut self, forward: bool) {
        if self.panel.take().is_some() {
            self.refresh(false);
            return;
        }
        let id = self.browser.active;
        if forward && self.browser.active_tab().url == EXPRESS {
            if let Some(url) = self.express_forward.remove(&id) {
                let loaded = self
                    .views
                    .get(&id)
                    .and_then(|view| view.url().ok())
                    .as_deref()
                    == Some(&url);
                if loaded {
                    self.browser.command("navigate", 0, &url);
                    self.metadata(id, false);
                    self.changed();
                    self.refresh(true);
                    if let Some(view) = self.views.get(&id) {
                        let _ = view.focus();
                    }
                } else {
                    self.command("navigate", 0, &url);
                }
            }
            return;
        }
        let Some(view) = self.views.get(&id) else {
            return;
        };
        if view.can_go(forward) {
            let _ = unsafe {
                if forward {
                    view.web.GoForward()
                } else {
                    view.web.GoBack()
                }
            };
        } else if !forward && self.page() == Page::Web && view.return_to_express {
            self.express_forward
                .insert(id, self.browser.active_tab().url.clone());
            self.browser.command("express", 0, "");
            self.changed();
            self.status("");
            self.refresh(true);
            self.ui.focus_search();
        }
    }

    fn library(&self, page: Page) -> &[Site] {
        match page {
            Page::Bookmarks => &self.profile.bookmarks,
            Page::History => &self.profile.history,
            Page::Shortcuts => &self.profile.shortcuts,
            _ => &[],
        }
    }

    fn show_library(&mut self, page: Page) {
        self.panel = Some(page);
        self.ui.setup_list(page, self.library(page));
        self.refresh(false);
        self.ui.focus_list();
    }

    fn record_site(&mut self, shortcut: bool) {
        let tab = self.browser.active_tab();
        if !allowed(&tab.url) {
            return;
        }
        let site = Site::new(&tab.title, &tab.url);
        let sites = if shortcut {
            &mut self.profile.shortcuts
        } else {
            &mut self.profile.bookmarks
        };
        if sites.iter().any(|saved| saved.url == site.url) {
            self.status(if shortcut {
                "Этот ярлык уже есть."
            } else {
                "Эта закладка уже есть."
            });
            return;
        }
        if sites.len() >= if shortcut { 12 } else { 100 } {
            self.status(if shortcut {
                "На экспресс-панели уже 12 ярлыков."
            } else {
                "В списке уже 100 закладок."
            });
            return;
        }
        sites.push(site);
        self.ui.setup_shortcuts(&self.profile.shortcuts);
        self.changed();
        self.status(if shortcut {
            "Сайт добавлен на экспресс-панель."
        } else {
            "Закладка добавлена."
        });
    }

    fn change_setting(&mut self, action: Action) {
        match action {
            Action::Google => self.profile.search = 0,
            Action::Yandex => self.profile.search = 1,
            Action::DuckDuckGo => self.profile.search = 2,
            Action::Bing => self.profile.search = 3,
            Action::ModeMemory => {
                self.profile.performance = Performance::Memory;
                self.background.clear();
            }
            Action::ModeBalanced => {
                self.profile.performance = Performance::Balanced;
                self.background.clear();
            }
            Action::ModeSpeed => self.profile.performance = Performance::Speed,
            Action::GoogleWeb => self.profile.web_search = !self.profile.web_search,
            Action::StartupSession => self.profile.startup = Some(Startup::Session),
            Action::StartupExpress => self.profile.startup = Some(Startup::Express),
            Action::StartupHome => self.profile.startup = Some(Startup::Home),
            Action::StartupCurrent if allowed(&self.browser.active_tab().url) => {
                self.profile.startup = Some(Startup::Url(self.browser.active_tab().url.clone()));
            }
            Action::Compact => {
                self.profile.compact = !self.profile.compact;
                if !self.editing_startup {
                    self.address_open = false;
                }
            }
            Action::BottomAddress => self.profile.bottom_address = !self.profile.bottom_address,
            Action::DarkTheme => {
                self.profile.dark_theme = !self.profile.dark_theme;
                chrome::set_dark(self.ui.window, self.profile.dark_theme);
                let mut error = None;
                for view in self.views.values() {
                    if let Err(failure) = view.set_dark(self.profile.dark_theme) {
                        error = Some(failure);
                    }
                }
                if let Some(error) = error {
                    self.status(&error.to_string());
                }
            }
            Action::AdBlock => {
                self.profile.block_ads = !self.profile.block_ads;
                let error = self
                    .views
                    .values_mut()
                    .find_map(|view| view.set_filtering(self.profile.block_ads).err());
                if let Some(error) = error {
                    self.status(&error.to_string());
                }
            }
            Action::SetHomeExpress => self.profile.home = EXPRESS.into(),
            Action::SetHomeCurrent if allowed(&self.browser.active_tab().url) => {
                self.profile.home = self.browser.active_tab().url.clone()
            }
            _ => return,
        }
        self.browser.command("home_setting", 0, &self.profile.home);
        self.browser.command(
            "search_setting",
            self.profile.search as i32,
            if self.profile.web_search { "web" } else { "" },
        );
        self.ui.set_search_engine(self.profile.search);
        self.trim(self.resident_limit());
        self.changed();
        self.refresh(false);
        self.ensure_view();
    }

    fn clear_startup_field(&mut self) {
        self.editing_startup = false;
        let url = &self.browser.active_tab().url;
        ui::set_text(self.ui.address, if url == EXPRESS { "" } else { url });
        self.status("");
    }

    fn hide_address(&mut self) {
        self.address_open = false;
        if self.editing_startup {
            self.clear_startup_field();
        }
        if let Some(view) = self.visible.and_then(|id| self.views.get(&id)) {
            let _ = view.focus();
        } else if self.page() == Page::Express {
            self.ui.focus_search();
        } else {
            let _ = unsafe { SetFocus(Some(self.ui.window)) };
        }
        self.layout();
    }

    fn submit_startup_url(&mut self, text: &str) {
        let text = text.trim();
        let candidate = if text.contains("://") {
            text.to_owned()
        } else {
            format!("https://{text}")
        };
        if text.is_empty()
            || text.chars().any(|ch| ch.is_whitespace() || ch.is_control())
            || !allowed(&candidate)
        {
            self.status("Введите адрес сайта, например https://ya.ru/");
            self.ui.focus_address();
            return;
        }
        let url = url::Url::parse(&candidate).expect("validated URL");
        self.profile.startup = Some(Startup::Url(url.to_string()));
        self.changed();
        self.hide_address();
        self.status("Стартовая страница сохранена.");
    }

    fn action(&mut self, action: Action) {
        if self.fullscreen.is_some() {
            self.leave_fullscreen();
        }
        match action {
            Action::ExitFullscreen => {}
            Action::Menu => {
                if let Some(action) = self.ui.popup_menu(
                    &self.profile,
                    allowed(&self.browser.active_tab().url),
                    self.browser.can_reopen(),
                ) {
                    self.action(action);
                }
            }
            Action::SubmitAddress | Action::SubmitSearch => {
                let field = if action == Action::SubmitAddress {
                    self.ui.address
                } else {
                    self.ui.search
                };
                let text = ui::text(field);
                if action == Action::SubmitAddress && self.editing_startup {
                    self.submit_startup_url(&text);
                    return;
                }
                if text.trim().is_empty() {
                    return;
                }
                self.command("navigate_reuse", 0, &text);
                if let Some(view) = self.visible.and_then(|id| self.views.get(&id)) {
                    let _ = view.focus();
                } else if self.page() == Page::Web && self.status == "Загрузка страницы…"
                {
                    let _ = unsafe { SetFocus(Some(self.ui.window)) };
                }
            }
            Action::FocusAddress => {
                if self.editing_startup {
                    self.clear_startup_field();
                }
                self.address_open = true;
                self.layout();
                self.ui.focus_address();
            }
            Action::StartupAddress => {
                self.editing_startup = true;
                self.address_open = true;
                self.status("Введите адрес стартовой страницы и нажмите Enter. Esc — отмена.");
                if let Startup::Url(url) = self.profile.startup() {
                    ui::set_text(self.ui.address, url);
                } else {
                    ui::set_text(self.ui.address, "");
                }
                self.layout();
                self.ui.focus_address();
            }
            Action::HideAddress => self.hide_address(),
            Action::ScrollTabsLeft | Action::ScrollTabsRight => {
                self.ui.scroll_tabs(action == Action::ScrollTabsRight);
                self.layout();
            }
            Action::New => self.command("new_express", 0, ""),
            Action::Close => self.command("close", self.browser.active, ""),
            Action::Reopen => self.command("reopen", 0, ""),
            Action::Home => self.command("home_reuse", 0, ""),
            Action::Express => self.command("express", 0, ""),
            Action::Back => self.history_step(false),
            Action::Forward => self.history_step(true),
            Action::PreviousTab | Action::NextTab => {
                let tabs = &self.browser.tabs;
                let current = tabs
                    .iter()
                    .position(|tab| tab.id == self.browser.active)
                    .unwrap();
                let offset = if action == Action::NextTab {
                    1
                } else {
                    tabs.len() - 1
                };
                self.command("select", tabs[(current + offset) % tabs.len()].id, "");
            }
            Action::Reload if self.page() == Page::Web => {
                if let Some(view) = self.views.get_mut(&self.browser.active) {
                    if view.loading {
                        view.loading = false;
                        let _ = unsafe { view.web.Stop() };
                        self.status("");
                        self.refresh_navigation();
                    } else if let Err(error) = unsafe { view.web.Reload() } {
                        self.status(&error.to_string());
                    }
                } else {
                    self.env_failed = false;
                    self.failed.remove(&self.browser.active);
                    self.ensure_view();
                }
            }
            Action::Reload => {}
            Action::Bookmark => self.record_site(false),
            Action::ShortcutAdd => self.record_site(true),
            Action::Bookmarks => self.show_library(Page::Bookmarks),
            Action::History => self.show_library(Page::History),
            Action::Shortcuts => self.show_library(Page::Shortcuts),
            Action::Downloads => {
                if let Some(view) = self.visible.and_then(|id| self.views.get(&id)) {
                    if let Err(error) = view.downloads() {
                        self.status(&error.to_string());
                    }
                }
            }
            Action::ListClose => {
                self.panel = None;
                self.refresh(false);
            }
            Action::ListOpen => {
                if let Some(site) = self
                    .panel
                    .and_then(|page| {
                        self.ui
                            .list_selection()
                            .and_then(|i| self.library(page).get(i))
                    })
                    .cloned()
                {
                    self.command("navigate_reuse", 0, &site.url);
                }
            }
            Action::ListRemove => {
                let (Some(page), Some(i)) = (self.panel, self.ui.list_selection()) else {
                    return;
                };
                let list = match page {
                    Page::Bookmarks => &mut self.profile.bookmarks,
                    Page::History => &mut self.profile.history,
                    Page::Shortcuts => &mut self.profile.shortcuts,
                    _ => return,
                };
                if i < list.len() {
                    list.remove(i);
                    self.ui.setup_shortcuts(&self.profile.shortcuts);
                    self.changed();
                    self.show_library(page);
                }
            }
            _ => self.change_setting(action),
        }
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16()
        .filter(|code| *code != 0)
        .chain([0])
        .collect()
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if let Some(result) = chrome::paint_message(hwnd, msg, wparam, lparam) {
        return result;
    }
    if msg == WM_DESTROY {
        unsafe { PostQuitMessage(0) };
        return LRESULT(0);
    }
    let handled = APP.with(|slot| {
        let Ok(mut slot) = slot.try_borrow_mut() else {
            return false;
        };
        let Some(app) = slot.as_mut() else {
            return false;
        };
        match msg {
            WM_EVENTS => {}
            WM_ACTION => {
                if let Some(action) = Action::from_id(wparam.0 as u16) {
                    app.action(action);
                }
            }
            WM_CLOSE_TAB => app.command("close", wparam.0 as i32, ""),
            WM_COMMAND => {
                let id = wparam.0 as u16;
                let code = (wparam.0 >> 16) as u16;
                if id == ui::ADDRESS_FRAME && code == BN_CLICKED as u16 {
                    app.ui.focus_address();
                } else if id == ui::SEARCH_FRAME && code == BN_CLICKED as u16 {
                    app.ui.focus_search();
                } else if id == ui::LIST && code == LBN_DBLCLK as u16 {
                    app.action(Action::ListOpen);
                } else if (ui::SHORTCUT_FIRST..ui::SHORTCUT_FIRST + 12).contains(&id)
                    && code == BN_CLICKED as u16
                {
                    if let Some(site) = app
                        .profile
                        .shortcuts
                        .get(usize::from(id - ui::SHORTCUT_FIRST))
                        .cloned()
                    {
                        app.command("navigate_reuse", 0, &site.url);
                    }
                } else if ui::is_tab_button(id) && code == BN_CLICKED as u16 {
                    app.command("select", ui::tab_id(HWND(lparam.0 as _)), "");
                } else if code == BN_CLICKED as u16 {
                    if let Some(action) = Action::from_id(id) {
                        app.action(action);
                    }
                }
            }
            WM_SIZE => {
                let minimized = wparam.0 == SIZE_MINIMIZED as usize;
                if app.minimized != minimized {
                    app.minimized = minimized;
                    if let Some(view) = app.visible.and_then(|id| app.views.get(&id)) {
                        view.show(!minimized);
                    }
                }
                app.layout();
            }
            WM_MOVE => {
                if let Some(view) = app.visible.and_then(|id| app.views.get(&id)) {
                    view.parent_moved();
                }
            }
            WM_DPICHANGED => {
                if let Some(rect) = unsafe { (lparam.0 as *const RECT).as_ref() } {
                    let _ = unsafe {
                        SetWindowPos(
                            hwnd,
                            None,
                            rect.left,
                            rect.top,
                            rect.right - rect.left,
                            rect.bottom - rect.top,
                            SWP_NOACTIVATE | SWP_NOZORDER,
                        )
                    };
                    app.layout();
                }
            }
            WM_GETMINMAXINFO => {
                if let Some(info) = unsafe { (lparam.0 as *mut MINMAXINFO).as_mut() } {
                    let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96) as i32;
                    info.ptMinTrackSize.x = 490 * dpi / 96;
                    info.ptMinTrackSize.y = 430 * dpi / 96;
                }
            }
            WM_TIMER if wparam.0 == SAVE_TIMER => app.save(),
            WM_TIMER if wparam.0 == MEMORY_TIMER => {
                let limit = app.resident_limit();
                app.trim(limit);
            }
            WM_TIMER if wparam.0 == FULLSCREEN_NOTICE_TIMER => {
                let _ = unsafe { KillTimer(Some(hwnd), FULLSCREEN_NOTICE_TIMER) };
                if let Some(fullscreen) = app.fullscreen.as_mut() {
                    fullscreen.notice_visible = false;
                    app.layout();
                }
            }
            WM_CLOSE => {
                app.save();
                app.views.clear();
                let _ = unsafe { DestroyWindow(hwnd) };
            }
            _ => return false,
        }
        true
    });
    if handled {
        LRESULT(0)
    } else {
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }
}

fn native_key(msg: &MSG, root: HWND) -> bool {
    if msg.message != WM_KEYDOWN && msg.message != WM_SYSKEYDOWN {
        return false;
    }
    let mut action = key_action(
        msg.wParam.0 as u32,
        web::pressed(VK_CONTROL.0),
        web::pressed(VK_SHIFT.0),
        web::pressed(VK_MENU.0),
    );
    if msg.wParam.0 == 0x1b
        && APP.with(|slot| {
            slot.borrow()
                .as_ref()
                .is_some_and(|app| app.fullscreen.is_some())
        })
    {
        action = Some(Action::ExitFullscreen);
    }
    if action.is_none() && ui::is_tab_button(unsafe { GetDlgCtrlID(msg.hwnd) } as u16) {
        action = match msg.wParam.0 {
            0x25 => Some(Action::PreviousTab),
            0x27 => Some(Action::NextTab),
            0x2e => Some(Action::Close),
            _ => None,
        };
    }
    if action.is_none()
        && msg.wParam.0 == 0x1b
        && unsafe { GetDlgCtrlID(msg.hwnd) } == i32::from(ui::ADDRESS)
    {
        action = Some(Action::HideAddress);
    }
    if action.is_none() && msg.wParam.0 == 13 {
        let id = unsafe { GetDlgCtrlID(msg.hwnd) } as u16;
        action = match id {
            ui::ADDRESS => Some(Action::SubmitAddress),
            ui::SEARCH => Some(Action::SubmitSearch),
            ui::LIST => Some(Action::ListOpen),
            _ => None,
        };
    }
    if let Some(action) = action {
        if msg.lParam.0 & (1 << 30) == 0 {
            let _ =
                unsafe { PostMessageW(Some(root), WM_ACTION, WPARAM(action as usize), LPARAM(0)) };
        }
        true
    } else {
        false
    }
}

pub fn run() -> std::result::Result<(), Box<dyn Error>> {
    let _vector = vector::Runtime::start()?;
    let profile_dir = std::env::var_os("RUSTY_PROFILE_DIR")
        .map(PathBuf::from)
        .or_else(Profile::data_dir)
        .ok_or("Не удалось найти каталог профиля Rusty")?;
    fs::create_dir_all(&profile_dir)?;
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(profile_dir.join("instance.lock"))?;
    lock.try_lock().map_err(|err| format!("Не удалось открыть профиль Rusty. Если браузер уже запущен, используйте открытое окно. {err}"))?;
    let profile = Profile::load(&profile_dir)
        .map_err(|error| format!("Не удалось прочитать профиль Rusty: {error}"))?;
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let controls = INITCOMMONCONTROLSEX {
            dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_STANDARD_CLASSES,
        };
        let _ = InitCommonControlsEx(&controls);
        let instance = HINSTANCE(GetModuleHandleW(None)?.0);
        let icon = LoadIconW(Some(instance), PCWSTR(1 as _))
            .or_else(|_| LoadIconW(None, IDI_APPLICATION))?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hIcon: icon,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hbrBackground: GetSysColorBrush(COLOR_BTNFACE),
            lpszClassName: w!("RustyDesktopWindow"),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(windows::core::Error::from_thread().into());
        }
        let window = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class.lpszClassName,
            w!("Rusty"),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            1160,
            800,
            None,
            None,
            Some(instance),
            None,
        )?;
        let ui = Ui::new(window)?;
        APP.with(|slot| {
            *slot.borrow_mut() = Some(App::new(ui, profile_dir, lock, profile));
        });
        let _ = ShowWindow(window, SW_SHOW);
        APP.with(|slot| {
            slot.borrow_mut()
                .as_mut()
                .unwrap()
                .start(std::env::args().nth(1));
        });

        let mut msg = MSG::default();
        loop {
            let result = GetMessageW(&mut msg, None, 0, 0).0;
            if result == -1 {
                return Err(windows::core::Error::from_thread().into());
            }
            if result == 0 {
                break;
            }
            let id = GetDlgCtrlID(msg.hwnd) as u16;
            let native_control =
                msg.hwnd == window || (id != 0 && GetParent(msg.hwnd).ok() == Some(window));
            let handled = native_control
                && ((ui::is_chrome_button(id) && chrome::button_input(window, &msg, id))
                    || native_key(&msg, window)
                    || IsDialogMessageW(window, &msg).as_bool());
            if !handled {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            APP.with(|slot| {
                let mut slot = slot.borrow_mut();
                let app = slot.as_mut().unwrap();
                let events = std::mem::take(&mut *app.events.queue.borrow_mut());
                for event in events {
                    app.on_event(event);
                }
            });
        }
        APP.with(|slot| {
            slot.borrow_mut().take();
        });
        CoUninitialize();
    }
    Ok(())
}

pub fn show_fatal_error(error: &str) {
    let message = wide(error);
    unsafe {
        MessageBoxW(
            None,
            PCWSTR(message.as_ptr()),
            w!("Rusty"),
            MB_OK | MB_ICONERROR,
        );
    }
}
