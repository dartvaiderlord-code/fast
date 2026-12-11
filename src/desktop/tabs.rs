use super::{chrome, ui};
use crate::browser::{Tab, EXPRESS};
use std::cell::Cell;
use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    Graphics::Gdi::{InvalidateRect, HFONT},
    UI::WindowsAndMessaging::*,
};

pub const FIRST: u16 = 300;

struct Button {
    hwnd: HWND,
    id: i32,
    title: String,
    express: bool,
    active: bool,
}

#[derive(Default)]
pub struct Tabs {
    buttons: Vec<Button>,
    first: Cell<usize>,
    visible: Cell<usize>,
    reveal: Cell<bool>,
    active: i32,
    return_focus: Cell<bool>,
}

impl Tabs {
    pub fn update(&mut self, parent: HWND, tabs: &[Tab], active: i32, font: HFONT) {
        if self.active != active {
            self.active = active;
            self.reveal.set(true);
            let focus = unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetFocus() };
            self.return_focus
                .set(self.buttons.iter().any(|button| focus == button.hwnd));
        }
        for button in self
            .buttons
            .extract_if(.., |button| !tabs.iter().any(|tab| tab.id == button.id))
        {
            chrome::forget_button(button.hwnd);
            let _ = unsafe { DestroyWindow(button.hwnd) };
        }
        for (index, tab) in tabs.iter().enumerate() {
            let express = tab.url == EXPRESS;
            let selected = tab.id == active;
            let mut button = match self.buttons.iter().position(|button| button.id == tab.id) {
                Some(old) => self.buttons.remove(old),
                None => {
                    let Ok(hwnd) =
                        ui::owner_button(parent, &tab.title, FIRST + index as u16, selected)
                    else {
                        continue;
                    };
                    ui::send(hwnd, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(0));
                    Button {
                        hwnd,
                        id: tab.id,
                        title: tab.title.clone(),
                        express: !express,
                        active: !selected,
                    }
                }
            };
            let hwnd = button.hwnd;
            let control_id = (FIRST + index as u16) as i32;
            if unsafe { GetDlgCtrlID(hwnd) } != control_id {
                let _ = unsafe { SetWindowLongPtrW(hwnd, GWLP_ID, control_id as isize) };
            }
            if button.title != tab.title {
                ui::set_text(hwnd, &tab.title);
                button.title.clone_from(&tab.title);
            }
            if button.express != express || button.active != selected {
                // The sign marks the express-panel glyph; the magnitude remains the tab ID.
                let id = if express { -tab.id } else { tab.id };
                unsafe {
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, id as isize);
                    let old = GetWindowLongW(hwnd, GWL_STYLE) as u32;
                    let style = (old & !WS_TABSTOP.0) | if selected { WS_TABSTOP.0 } else { 0 };
                    SetWindowLongW(hwnd, GWL_STYLE, style as i32);
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
                button.express = express;
                button.active = selected;
            }
            self.buttons.insert(index.min(self.buttons.len()), button);
        }
    }

    pub fn hide(&self) {
        for button in &self.buttons {
            let _ = unsafe { ShowWindow(button.hwnd, SW_HIDE) };
        }
    }

    pub fn set_font(&self, font: HFONT) {
        for button in &self.buttons {
            ui::send(button.hwnd, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(0));
        }
    }

    pub fn scroll(&self, right: bool) {
        let first = self.first.get();
        let max = self.buttons.len().saturating_sub(self.visible.get());
        self.first.set(if right {
            (first + 1).min(max)
        } else {
            first.saturating_sub(1)
        });
    }

    pub fn layout(
        &self,
        x: i32,
        y: i32,
        available: i32,
        d: impl Fn(i32) -> i32,
        overflow: [HWND; 2],
    ) -> i32 {
        let count = self.buttons.len();
        if count == 0 {
            return x;
        }
        let gap = d(5);
        let overflow_button = d(26);
        let minimum = d(104);
        let maximum = d(177);
        let needs_scroll = count as i32 * (minimum + gap) > available;
        let tabs_space = if needs_scroll {
            available - 2 * (overflow_button + gap)
        } else {
            available
        };
        let slots = (tabs_space / (minimum + gap)).max(1).min(count as i32) as usize;
        let width = (tabs_space / slots as i32 - gap).clamp(1, maximum);
        let resized = self.visible.replace(slots) != slots;
        let mut first = self.first.get().min(count - slots);
        if self.reveal.replace(false) || resized {
            if let Some(active) = self
                .buttons
                .iter()
                .position(|button| button.id == self.active)
            {
                first = first.clamp(active.saturating_add(1).saturating_sub(slots), active);
            }
        }
        self.first.set(first);
        let end = first + slots;
        let offset = x + if needs_scroll {
            overflow_button + gap
        } else {
            0
        };
        let tabs_end = offset + (width + gap) * slots as i32;
        for (index, button) in self.buttons.iter().enumerate() {
            let visible = (first..end).contains(&index);
            if !visible {
                chrome::forget_button(button.hwnd);
            }
            ui::place(
                button.hwnd,
                offset + (index as i32 - first as i32) * (width + gap),
                y,
                width,
                d(32),
                visible,
            );
        }
        let [left, right] = overflow;
        ui::place(left, x, y, overflow_button, d(32), needs_scroll);
        ui::place(right, tabs_end, y, overflow_button, d(32), needs_scroll);
        unsafe {
            use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus};
            let _ = EnableWindow(left, first > 0);
            let _ = EnableWindow(right, end < count);
            if self.return_focus.replace(false) {
                if let Some(active) = self.buttons[first..end].iter().find(|b| b.active) {
                    let _ = SetFocus(Some(active.hwnd));
                }
            }
        }
        tabs_end
            + if needs_scroll {
                overflow_button + gap
            } else {
                0
            }
    }
}
