use super::{
    tabs::{Tabs, FIRST as TAB_FIRST},
    wide, Action,
};
use crate::browser::Tab;
use crate::storage::{Performance, Profile, Site, Startup, SEARCH_ENGINES};
use std::cell::Cell;
use windows::{
    core::{w, Result, PCWSTR},
    Win32::{
        Foundation::{HWND, LPARAM, RECT, WPARAM},
        Graphics::Gdi::{
            CreateFontW, DeleteObject, GetStockObject, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS,
            DEFAULT_CHARSET, DEFAULT_GUI_FONT, HFONT, OUT_DEFAULT_PRECIS,
        },
        UI::{
            Controls::*,
            HiDpi::GetDpiForWindow,
            Input::KeyboardAndMouse::{EnableWindow, SetFocus},
            WindowsAndMessaging::*,
        },
    },
};

pub const ADDRESS: u16 = 101;
pub const SEARCH: u16 = 102;
pub const LIST: u16 = 103;
pub const ADDRESS_FRAME: u16 = 104;
pub const SEARCH_FRAME: u16 = 105;
pub const BRAND_MARK: u16 = 106;
pub const SHORTCUT_FIRST: u16 = 200;

pub fn is_tab_button(id: u16) -> bool {
    (TAB_FIRST..TAB_FIRST + 50).contains(&id)
}

pub fn tab_id(hwnd: HWND) -> i32 {
    (unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as i32).abs()
}

pub fn is_chrome_button(id: u16) -> bool {
    is_tab_button(id)
        || (SHORTCUT_FIRST..SHORTCUT_FIRST + 12).contains(&id)
        || matches!(
            Action::from_id(id),
            Some(
                Action::Back
                    | Action::Forward
                    | Action::Reload
                    | Action::Home
                    | Action::SubmitAddress
                    | Action::SubmitSearch
                    | Action::Menu
                    | Action::New
                    | Action::ListOpen
                    | Action::ListRemove
                    | Action::ListClose
                    | Action::ScrollTabsLeft
                    | Action::ScrollTabsRight
            )
        )
}

#[derive(Clone, Copy, PartialEq)]
pub enum Page {
    Web,
    Express,
    Bookmarks,
    History,
    Shortcuts,
}

impl Page {
    pub fn name(self) -> &'static str {
        match self {
            Self::Bookmarks => "Закладки",
            Self::History => "История",
            Self::Shortcuts => "Ярлыки экспресс-панели",
            _ => "",
        }
    }
}

pub struct Ui {
    pub window: HWND,
    tabs: Tabs,
    pub address: HWND,
    pub search: HWND,
    pub list: HWND,
    pub status: HWND,
    pub fullscreen_notice: HWND,
    back: HWND,
    forward: HWND,
    reload: HWND,
    home: HWND,
    go: HWND,
    menu: HWND,
    new_tab: HWND,
    overflow: [HWND; 2],
    brand_mark: HWND,
    address_frame: HWND,
    search_frame: HWND,
    input_font: Cell<HFONT>,
    font_dpi: Cell<u32>,
    interface_font: Cell<HFONT>,
    brand_font: Cell<HFONT>,
    brand: HWND,
    search_go: HWND,
    shortcuts: [HWND; 12],
    library_title: HWND,
    list_open: HWND,
    list_remove: HWND,
    list_close: HWND,
    shortcut_count: usize,
}

impl Ui {
    pub fn new(window: HWND) -> Result<Self> {
        let button = |title, action| owner_button(window, title, action as u16, true);
        let back = button("Назад", Action::Back)?;
        let forward = button("Вперёд", Action::Forward)?;
        let reload = button("Обновить", Action::Reload)?;
        let home = button("Домой", Action::Home)?;
        let go = button("Перейти", Action::SubmitAddress)?;
        let menu = button("Меню", Action::Menu)?;
        let new_tab = button("Новая вкладка", Action::New)?;
        let overflow = [
            button("Вкладки слева", Action::ScrollTabsLeft)?,
            button("Вкладки справа", Action::ScrollTabsRight)?,
        ];
        let brand_mark = owner_button(window, "", BRAND_MARK, false)?;
        unsafe {
            let _ = EnableWindow(brand_mark, false);
        }
        let address_frame = child(window, w!("BUTTON"), "", ADDRESS_FRAME, BS_OWNERDRAW as u32)?;
        let search_frame = child(window, w!("BUTTON"), "", SEARCH_FRAME, BS_OWNERDRAW as u32)?;
        let search_go = button("Поиск", Action::SubmitSearch)?;
        let list_open = button("Открыть", Action::ListOpen)?;
        let list_remove = button("Удалить", Action::ListRemove)?;
        let list_close = button("Закрыть", Action::ListClose)?;
        let address = child(
            window,
            w!("EDIT"),
            "",
            ADDRESS,
            WS_TABSTOP.0 | ES_AUTOHSCROLL as u32,
        )?;
        let search = child(
            window,
            w!("EDIT"),
            "",
            SEARCH,
            WS_TABSTOP.0 | ES_AUTOHSCROLL as u32,
        )?;
        let list = child(
            window,
            w!("LISTBOX"),
            "",
            LIST,
            WS_TABSTOP.0
                | WS_BORDER.0
                | WS_VSCROLL.0
                | LBS_NOTIFY as u32
                | LBS_NOINTEGRALHEIGHT as u32,
        )?;
        let status = child(window, w!("STATIC"), "", 0, 0x4000)?;
        let brand = child(window, w!("STATIC"), "Rusty", 0, 1)?;
        let library_title = child(window, w!("STATIC"), "", 0, 0)?;
        let mut shortcuts = [HWND::default(); 12];
        for (n, handle) in shortcuts.iter_mut().enumerate() {
            *handle = child(
                window,
                w!("BUTTON"),
                "",
                SHORTCUT_FIRST + n as u16,
                WS_TABSTOP.0 | BS_OWNERDRAW as u32,
            )?;
        }
        send(address, EM_SETLIMITTEXT, WPARAM(8192), LPARAM(0));
        send(search, EM_SETLIMITTEXT, WPARAM(8192), LPARAM(0));
        let ui = Self {
            window,
            tabs: Tabs::default(),
            address,
            search,
            list,
            status,
            fullscreen_notice: child(window, w!("STATIC"), "", 0, 1)?,
            back,
            forward,
            reload,
            home,
            go,
            menu,
            new_tab,
            overflow,
            brand_mark,
            address_frame,
            search_frame,
            input_font: Cell::new(HFONT::default()),
            font_dpi: Cell::new(0),
            interface_font: Cell::new(HFONT::default()),
            brand_font: Cell::new(HFONT::default()),
            brand,
            search_go,
            shortcuts,
            library_title,
            list_open,
            list_remove,
            list_close,
            shortcut_count: 0,
        };
        ui.set_search_engine(0);
        Ok(ui)
    }

    pub fn set_search_engine(&self, search: usize) {
        let cue = wide(&format!("Поиск в {} или адрес", SEARCH_ENGINES[search]));
        for field in [self.address, self.search] {
            send(
                field,
                EM_SETCUEBANNER,
                WPARAM(1),
                LPARAM(cue.as_ptr() as isize),
            );
        }
    }

    pub fn update_tabs(&mut self, tabs: &[Tab], active: i32) {
        self.tabs
            .update(self.window, tabs, active, self.interface_font.get());
    }

    pub fn scroll_tabs(&self, right: bool) {
        self.tabs.scroll(right);
    }

    pub fn setup_shortcuts(&mut self, sites: &[Site]) {
        self.shortcut_count = sites.len();
        for (handle, site) in self.shortcuts.iter().zip(sites) {
            set_text(*handle, &site.title);
        }
    }

    pub fn setup_list(&self, page: Page, sites: &[Site]) {
        set_text(self.library_title, page.name());
        send(self.list, LB_RESETCONTENT, WPARAM(0), LPARAM(0));
        if sites.is_empty() {
            let text = wide("Список пуст");
            send(
                self.list,
                LB_ADDSTRING,
                WPARAM(0),
                LPARAM(text.as_ptr() as isize),
            );
        } else {
            for site in sites {
                let line = wide(&site.label());
                send(
                    self.list,
                    LB_ADDSTRING,
                    WPARAM(0),
                    LPARAM(line.as_ptr() as isize),
                );
            }
            send(self.list, LB_SETCURSEL, WPARAM(0), LPARAM(0));
        }
        unsafe {
            let _ = EnableWindow(self.list_open, !sites.is_empty());
            let _ = EnableWindow(self.list_remove, !sites.is_empty());
        }
    }

    pub fn list_selection(&self) -> Option<usize> {
        usize::try_from(send(self.list, LB_GETCURSEL, WPARAM(0), LPARAM(0)).0).ok()
    }

    pub fn set_navigation(&self, back: bool, forward: bool, reload: bool, loading: bool) {
        unsafe {
            let _ = EnableWindow(self.back, back);
            let _ = EnableWindow(self.forward, forward);
            let _ = EnableWindow(self.reload, reload);
        }
        let caption = if loading {
            "Остановить загрузку"
        } else {
            "Обновить"
        };
        if text(self.reload) != caption {
            set_text(self.reload, caption);
        }
    }

    pub fn focus_address(&self) {
        unsafe {
            let _ = SetFocus(Some(self.address));
        }
        send(self.address, EM_SETSEL, WPARAM(0), LPARAM(-1));
    }

    pub fn focus_search(&self) {
        unsafe {
            let _ = SetFocus(Some(self.search));
        }
    }

    pub fn focus_list(&self) {
        unsafe {
            let _ = SetFocus(Some(self.list));
        }
    }

    fn update_fonts(&self, dpi: u32) {
        if self.font_dpi.get() == dpi {
            return;
        }
        self.font_dpi.set(dpi);
        let input = make_font(dpi, 16, 400);
        let interface = make_font(dpi, 14, 400);
        let brand = make_font(dpi, 41, 600);
        for edit in [self.address, self.search] {
            assign_font(edit, input);
        }
        for child in [
            self.list,
            self.status,
            self.fullscreen_notice,
            self.library_title,
            self.list_open,
            self.list_remove,
            self.list_close,
        ]
        .into_iter()
        .chain(self.shortcuts)
        {
            assign_font(child, interface);
        }
        self.tabs.set_font(interface);
        assign_font(self.brand, brand);
        for (slot, new) in [
            (&self.input_font, input),
            (&self.interface_font, interface),
            (&self.brand_font, brand),
        ] {
            delete_font(slot.replace(new));
        }
    }

    fn input(
        &self,
        frame: HWND,
        edit: HWND,
        rect: RECT,
        visible: bool,
        line_height: i32,
        inset: i32,
    ) {
        let height = rect.bottom - rect.top;
        let width = rect.right - rect.left;
        place(frame, rect.left, rect.top, width, height, visible);
        place(
            edit,
            rect.left + inset,
            rect.top + (height - line_height) / 2,
            width - 2 * inset,
            line_height,
            visible,
        );
        if visible {
            let _ = unsafe {
                SetWindowPos(
                    edit,
                    Some(HWND_TOP),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                )
            };
        }
    }

    pub fn fullscreen_layout(&self, notice: bool) -> RECT {
        let mut client = RECT::default();
        unsafe {
            let _ = GetClientRect(self.window, &mut client);
            self.tabs.hide();
            for control in [
                self.back,
                self.forward,
                self.reload,
                self.home,
                self.go,
                self.menu,
                self.new_tab,
                self.overflow[0],
                self.overflow[1],
                self.address,
                self.address_frame,
                self.status,
            ] {
                let _ = ShowWindow(control, SW_HIDE);
            }
            let height = 28 * GetDpiForWindow(self.window).max(96) as i32 / 96;
            place(self.fullscreen_notice, 0, 0, client.right, height, notice);
            if notice {
                client.top += height;
            }
        }
        client
    }

    pub fn layout(
        &self,
        page: Page,
        profile: &Profile,
        reveal_address: bool,
        show_status: bool,
    ) -> RECT {
        let _ = unsafe { ShowWindow(self.fullscreen_notice, SW_HIDE) };
        let mut client = RECT::default();
        unsafe {
            let _ = GetClientRect(self.window, &mut client);
        }
        let dpi = unsafe { GetDpiForWindow(self.window) }.max(96);
        self.update_fonts(dpi);
        let d = |value: i32| value * dpi as i32 / 96;
        let width = client.right;
        let height = client.bottom;
        let top = d(42);
        let address_visible = !profile.compact || reveal_address;
        let bottom = profile.bottom_address && !profile.compact;
        let toolbar = if address_visible { d(40) } else { 0 };
        let status_h = if show_status { d(26) } else { 0 };
        let toolbar_y = if bottom {
            height - toolbar - status_h
        } else {
            top
        };
        let page_y = if bottom { top } else { top + toolbar };
        let page_end = if bottom { toolbar_y } else { height - status_h };
        let content = RECT {
            left: 0,
            top: page_y,
            right: width,
            bottom: page_end.max(page_y),
        };

        for (i, button) in [self.back, self.forward, self.reload, self.home]
            .into_iter()
            .enumerate()
        {
            place(button, d(8 + i as i32 * 34), d(5), d(31), d(32), true);
        }
        let tab_x = d(150);
        let plus_x = self
            .tabs
            .layout(tab_x, d(5), width - tab_x - d(86), d, self.overflow);
        place(self.new_tab, plus_x, d(5), d(33), d(32), true);
        place(self.menu, width - d(42), d(5), d(34), d(32), true);
        let address_y = toolbar_y + d(4);
        let go_x = width - d(43);
        self.input(
            self.address_frame,
            self.address,
            RECT {
                left: d(9),
                top: address_y,
                right: go_x - d(5),
                bottom: address_y + d(31),
            },
            address_visible,
            d(21),
            d(13),
        );
        place(self.go, go_x, address_y, d(34), d(31), address_visible);
        place(
            self.status,
            d(8),
            height - status_h + d(4),
            width - d(16),
            d(20),
            show_status,
        );

        let express = page == Page::Express;
        let library = !matches!(page, Page::Web | Page::Express);
        let inner_width = (width - d(48)).min(d(584)).max(0);
        let left = (width - inner_width) / 2;
        let page_h = page_end - page_y;
        let exp_y = page_y + ((page_h - d(310)) / 4).clamp(d(12), d(116));
        place(
            self.brand_mark,
            width / 2 - d(75),
            exp_y + d(7),
            d(36),
            d(40),
            express,
        );
        place(self.brand, width / 2 - d(36), exp_y, d(112), d(53), express);
        let search_y = exp_y + d(63);
        let search_go_x = left + inner_width - d(42);
        self.input(
            self.search_frame,
            self.search,
            RECT {
                left,
                top: search_y,
                right: search_go_x - d(5),
                bottom: search_y + d(39),
            },
            express,
            d(21),
            d(14),
        );
        place(self.search_go, search_go_x, search_y, d(42), d(39), express);
        let columns = if self.shortcut_count < 4 {
            self.shortcut_count.max(1) as i32
        } else {
            4
        };
        let gap = d(9);
        let column = (inner_width - gap * (columns - 1)) / columns;
        for (index, handle) in self.shortcuts.iter().enumerate() {
            place(
                *handle,
                left + index as i32 % columns * (column + gap),
                search_y + d(55 + index as i32 / columns * 71),
                column,
                d(63),
                express && index < self.shortcut_count,
            );
        }

        place(
            self.library_title,
            d(20),
            page_y + d(12),
            width - d(40),
            d(23),
            library,
        );
        place(
            self.list,
            d(20),
            page_y + d(40),
            width - d(40),
            page_h - d(95),
            library,
        );
        let list_buttons_y = page_end - d(43);
        place(self.list_open, d(20), list_buttons_y, d(90), d(30), library);
        place(
            self.list_remove,
            d(116),
            list_buttons_y,
            d(90),
            d(30),
            library,
        );
        place(
            self.list_close,
            width - d(110),
            list_buttons_y,
            d(90),
            d(30),
            library,
        );
        content
    }

    pub fn popup_menu(
        &self,
        profile: &Profile,
        has_site: bool,
        can_reopen: bool,
    ) -> Option<Action> {
        let menu = Menu::new().ok()?;
        let settings = Menu::new().ok()?;
        let search = Menu::new().ok()?;
        let performance = Menu::new().ok()?;
        let startup = Menu::new().ok()?;
        let home = Menu::new().ok()?;
        let appearance = Menu::new().ok()?;
        for (index, action) in [
            Action::Google,
            Action::Yandex,
            Action::DuckDuckGo,
            Action::Bing,
        ]
        .into_iter()
        .enumerate()
        {
            search.item(action, SEARCH_ENGINES[index], profile.search == index, true);
        }
        for (action, mode, name) in [
            (Action::ModeMemory, Performance::Memory, "Экономия памяти"),
            (Action::ModeBalanced, Performance::Balanced, "Баланс"),
            (Action::ModeSpeed, Performance::Speed, "Скорость"),
        ] {
            performance.item(action, name, profile.performance == mode, true);
        }
        settings.submenu("Поисковик", search);
        settings.submenu("Производительность", performance);
        settings.item(
            Action::GoogleWeb,
            "Поиск Google: только веб-результаты",
            profile.web_search,
            profile.search == 0,
        );
        for (action, mode, name) in [
            (
                Action::StartupSession,
                Startup::Session,
                "Восстановить вкладки",
            ),
            (Action::StartupExpress, Startup::Express, "Экспресс-панель"),
            (Action::StartupHome, Startup::Home, "Домашняя страница"),
        ] {
            startup.item(action, name, profile.startup() == &mode, true);
        }
        startup.item(Action::StartupAddress, "Указать адрес…", false, true);
        if let Startup::Url(url) = profile.startup() {
            startup.item(
                Action::StartupCurrent,
                &format!("Сейчас: {}", abbreviate(url, 42)),
                true,
                false,
            );
        }
        startup.item(
            Action::StartupCurrent,
            "Использовать текущий сайт",
            false,
            has_site,
        );
        settings.submenu("При запуске", startup);
        home.item(
            Action::SetHomeExpress,
            "Экспресс-панель",
            profile.home == crate::browser::EXPRESS,
            true,
        );
        home.item(
            Action::SetHomeCurrent,
            "Использовать текущий сайт",
            false,
            has_site,
        );
        settings.submenu("Домашняя страница", home);
        appearance.item(Action::Compact, "Компактный вид", profile.compact, true);
        appearance.item(
            Action::BottomAddress,
            "Адресная строка снизу",
            profile.bottom_address,
            !profile.compact,
        );
        appearance.item(Action::DarkTheme, "Тёмная тема", profile.dark_theme, true);
        settings.submenu("Внешний вид", appearance);
        settings.item(
            Action::AdBlock,
            "Блокировать рекламные домены",
            profile.block_ads,
            true,
        );
        menu.item(
            Action::FocusAddress,
            "Открыть адресную строку\tCtrl+L",
            false,
            true,
        );
        menu.item(Action::Express, "Экспресс-панель\tAlt+Home", false, true);
        menu.item(Action::New, "Новая вкладка\tCtrl+T", false, true);
        menu.item(
            Action::Reopen,
            "Открыть закрытую вкладку\tCtrl+Shift+T",
            false,
            can_reopen,
        );
        menu.separator();
        menu.item(
            Action::Bookmark,
            "Добавить закладку\tCtrl+D",
            false,
            has_site,
        );
        menu.item(Action::Bookmarks, "Закладки\tCtrl+Shift+B", false, true);
        menu.item(Action::History, "История\tCtrl+H", false, true);
        menu.item(Action::Downloads, "Загрузки\tCtrl+J", false, has_site);
        menu.item(
            Action::ShortcutAdd,
            "Добавить сайт на экспресс-панель",
            false,
            has_site,
        );
        menu.item(Action::Shortcuts, "Управление ярлыками", false, true);
        menu.separator();
        menu.submenu("Настройки", settings);
        let mut anchor = RECT::default();
        unsafe {
            let _ = GetWindowRect(self.menu, &mut anchor);
            let _ = SetForegroundWindow(self.window);
            let result = TrackPopupMenu(
                menu.0,
                TPM_RETURNCMD | TPM_RIGHTALIGN | TPM_NONOTIFY | TPM_TOPALIGN,
                anchor.right,
                anchor.bottom,
                None,
                self.window,
                None,
            );
            Action::from_id(result.0 as u16)
        }
    }
}

impl Drop for Ui {
    fn drop(&mut self) {
        for font in [
            self.input_font.get(),
            self.interface_font.get(),
            self.brand_font.get(),
        ] {
            delete_font(font);
        }
    }
}

fn make_font(dpi: u32, size: i32, weight: i32) -> HFONT {
    unsafe {
        CreateFontW(
            -(size * dpi as i32 / 96),
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            0,
            w!("Segoe UI"),
        )
    }
}

fn assign_font(window: HWND, font: HFONT) {
    if !font.0.is_null() {
        send(window, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
    }
}

fn delete_font(font: HFONT) {
    if !font.0.is_null() {
        let _ = unsafe { DeleteObject(font.into()) };
    }
}

struct Menu(HMENU);

impl Menu {
    fn new() -> Result<Self> {
        unsafe { CreatePopupMenu().map(Self) }
    }

    fn item(&self, action: Action, title: &str, checked: bool, enabled: bool) {
        let mut flags = MF_STRING;
        if checked {
            flags |= MF_CHECKED;
        }
        if !enabled {
            flags |= MF_GRAYED;
        }
        let title = wide(title);
        unsafe {
            let _ = AppendMenuW(self.0, flags, action as usize, PCWSTR(title.as_ptr()));
        }
    }

    fn submenu(&self, title: &str, submenu: Self) {
        let title = wide(title);
        if unsafe {
            AppendMenuW(
                self.0,
                MF_POPUP,
                submenu.0 .0 as usize,
                PCWSTR(title.as_ptr()),
            )
        }
        .is_ok()
        {
            std::mem::forget(submenu);
        }
    }

    fn separator(&self) {
        unsafe {
            let _ = AppendMenuW(self.0, MF_SEPARATOR, 0, PCWSTR::null());
        }
    }
}

impl Drop for Menu {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyMenu(self.0);
        }
    }
}

pub fn owner_button(parent: HWND, title: &str, id: u16, tab_stop: bool) -> Result<HWND> {
    let style = BS_OWNERDRAW as u32 | if tab_stop { WS_TABSTOP.0 } else { 0 };
    child(parent, w!("BUTTON"), title, id, style)
}

fn child(parent: HWND, class: PCWSTR, title: &str, id: u16, style: u32) -> Result<HWND> {
    let title = wide(title);
    unsafe {
        let window = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class,
            PCWSTR(title.as_ptr()),
            WS_CHILD | WINDOW_STYLE(style),
            0,
            0,
            0,
            0,
            Some(parent),
            Some(HMENU(id as usize as _)),
            None,
            None,
        )?;
        let font = GetStockObject(DEFAULT_GUI_FONT);
        send(window, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(0));
        Ok(window)
    }
}

pub fn place(window: HWND, x: i32, y: i32, width: i32, height: i32, visible: bool) {
    unsafe {
        if visible {
            let _ = MoveWindow(window, x, y, width.max(0), height.max(0), true);
        }
        let _ = ShowWindow(window, if visible { SW_SHOWNA } else { SW_HIDE });
    }
}

pub fn send(window: HWND, msg: u32, w: WPARAM, l: LPARAM) -> windows::Win32::Foundation::LRESULT {
    unsafe { SendMessageW(window, msg, Some(w), Some(l)) }
}

pub fn set_text(window: HWND, text: &str) {
    let text = wide(text);
    unsafe {
        let _ = SetWindowTextW(window, PCWSTR(text.as_ptr()));
    }
}

pub fn text(window: HWND) -> String {
    let size = unsafe { GetWindowTextLengthW(window) } as usize;
    let mut buffer = vec![0; size + 1];
    let read = unsafe { GetWindowTextW(window, &mut buffer) };
    String::from_utf16_lossy(&buffer[..read as usize])
}

fn abbreviate(title: &str, max: usize) -> String {
    if title.chars().count() > max {
        let mut shortened: String = title.chars().take(max - 1).collect();
        shortened.push('…');
        shortened
    } else {
        title.into()
    }
}
