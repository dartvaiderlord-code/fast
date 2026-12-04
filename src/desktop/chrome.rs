use super::{ui, Action, WM_ACTION, WM_CLOSE_TAB};
use std::cell::Cell;
use windows::Win32::{
    Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::{Dwm::DwmSetWindowAttribute, Gdi::*},
    UI::{
        Controls::*,
        HiDpi::GetDpiForWindow,
        Input::KeyboardAndMouse::{
            ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
        },
        WindowsAndMessaging::*,
    },
};

#[derive(Clone, Copy)]
struct Palette {
    background: COLORREF,
    field: COLORREF,
    button: COLORREF,
    hover: COLORREF,
    active: COLORREF,
    border: COLORREF,
    ink: COLORREF,
    muted: COLORREF,
}

const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF(r as u32 | (g as u32) << 8 | (b as u32) << 16)
}

const LIGHT: Palette = Palette {
    background: rgb(245, 247, 250),
    field: rgb(255, 255, 255),
    button: rgb(232, 237, 244),
    hover: rgb(219, 228, 239),
    active: rgb(217, 232, 249),
    border: rgb(183, 196, 213),
    ink: rgb(28, 40, 57),
    muted: rgb(108, 122, 141),
};

const DARK: Palette = Palette {
    background: rgb(25, 31, 40),
    field: rgb(33, 42, 53),
    button: rgb(42, 51, 64),
    hover: rgb(59, 73, 91),
    active: rgb(40, 68, 95),
    border: rgb(69, 86, 107),
    ink: rgb(231, 239, 249),
    muted: rgb(152, 168, 187),
};

struct Brush(HBRUSH);

impl Brush {
    fn new(color: COLORREF) -> Self {
        Self(unsafe { CreateSolidBrush(color) })
    }
}

impl Drop for Brush {
    fn drop(&mut self) {
        let _ = unsafe { DeleteObject(self.0.into()) };
    }
}

thread_local! {
    static DARK_MODE: Cell<bool> = const { Cell::new(false) };
    static HOT_TAB: Cell<Option<usize>> = const { Cell::new(None) };
    static PRESSED_CLOSE: Cell<Option<usize>> = const { Cell::new(None) };
    static PAINT_BRUSHES: [Brush; 4] = [
        Brush::new(LIGHT.background), Brush::new(LIGHT.field),
        Brush::new(DARK.background), Brush::new(DARK.field),
    ];
}

fn palette() -> Palette {
    if DARK_MODE.get() {
        DARK
    } else {
        LIGHT
    }
}

pub fn set_dark(window: HWND, dark: bool) {
    DARK_MODE.set(dark);
    let enable = i32::from(dark);
    unsafe {
        let _ = DwmSetWindowAttribute(
            window,
            windows::Win32::Graphics::Dwm::DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&enable as *const i32).cast(),
            std::mem::size_of_val(&enable) as u32,
        );
        let _ = RedrawWindow(
            Some(window),
            None,
            None,
            RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
        );
    }
}

pub fn paint_message(window: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    let colors = palette();
    match msg {
        WM_ERASEBKGND => {
            let mut rect = RECT::default();
            unsafe {
                GetClientRect(window, &mut rect).ok()?;
            }
            let dc = HDC(wp.0 as _);
            PAINT_BRUSHES.with(|brushes| unsafe {
                FillRect(dc, &rect, brushes[if DARK_MODE.get() { 2 } else { 0 }].0);
            });
            Some(LRESULT(1))
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC | WM_CTLCOLORLISTBOX => {
            let dc = HDC(wp.0 as _);
            let field = msg != WM_CTLCOLORSTATIC;
            unsafe {
                SetTextColor(dc, colors.ink);
                SetBkColor(
                    dc,
                    if field {
                        colors.field
                    } else {
                        colors.background
                    },
                );
            }
            let index = if DARK_MODE.get() { 2 } else { 0 } + usize::from(field);
            Some(PAINT_BRUSHES.with(|brushes| LRESULT(brushes[index].0 .0 as isize)))
        }
        WM_DRAWITEM => {
            let item = unsafe { (lp.0 as *const DRAWITEMSTRUCT).as_ref()? };
            if item.CtlID == u32::from(ui::TABS) && item.itemID != u32::MAX {
                draw_tab(item, colors);
            } else if item.CtlType == ODT_BUTTON {
                draw_button(item, colors);
            } else {
                return None;
            }
            Some(LRESULT(1))
        }
        _ => None,
    }
}

fn fill(dc: HDC, rect: &RECT, color: COLORREF) {
    let brush = Brush::new(color);
    unsafe {
        FillRect(dc, rect, brush.0);
    }
}

fn label(dc: HDC, rect: &mut RECT, text: &str, ink: COLORREF, align: DRAW_TEXT_FORMAT) {
    let mut buffer: Vec<_> = text.encode_utf16().collect();
    unsafe {
        SetTextColor(dc, ink);
        SetBkMode(dc, TRANSPARENT);
        DrawTextW(
            dc,
            &mut buffer,
            rect,
            DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX | align,
        );
    }
}

fn draw_button(item: &DRAWITEMSTRUCT, colors: Palette) {
    let target = item.hwndItem;
    let frame = [ui::ADDRESS_FRAME, ui::SEARCH_FRAME].contains(&(item.CtlID as u16));
    let selected = (item.itemState.0 & ODS_SELECTED.0) != 0;
    let disabled = (item.itemState.0 & ODS_DISABLED.0) != 0;
    fill(
        item.hDC,
        &item.rcItem,
        if frame {
            colors.field
        } else if selected {
            colors.hover
        } else {
            colors.button
        },
    );
    let border = Brush::new(colors.border);
    unsafe {
        FrameRect(item.hDC, &item.rcItem, border.0);
    }
    if frame {
        return;
    }
    let mut rect = item.rcItem;
    let ink = if disabled { colors.muted } else { colors.ink };
    label(item.hDC, &mut rect, &ui::text(target), ink, DT_CENTER);
    if (item.itemState.0 & ODS_FOCUS.0) != 0 {
        rect.left += 2;
        rect.right -= 2;
        rect.top += 2;
        rect.bottom -= 2;
        let _ = unsafe { DrawFocusRect(item.hDC, &rect) };
    }
}

fn draw_tab(item: &DRAWITEMSTRUCT, colors: Palette) {
    let hot = HOT_TAB.get() == Some(item.itemID as usize);
    let active =
        ui::send(item.hwndItem, TCM_GETCURSEL, WPARAM(0), LPARAM(0)).0 == item.itemID as isize;
    let mut rect = item.rcItem;
    fill(
        item.hDC,
        &rect,
        if active {
            colors.active
        } else if hot {
            colors.hover
        } else {
            colors.button
        },
    );
    let close = close_rect(item.hwndItem, rect);
    rect.left += scale(item.hwndItem, 7);
    rect.right = close.left - scale(item.hwndItem, 3);
    let mut buffer = [0u16; 128];
    let text = TCITEMW {
        mask: TCIF_TEXT,
        pszText: windows::core::PWSTR(buffer.as_mut_ptr()),
        cchTextMax: buffer.len() as i32,
        ..Default::default()
    };
    ui::send(
        item.hwndItem,
        TCM_GETITEMW,
        WPARAM(item.itemID as usize),
        LPARAM(&text as *const _ as isize),
    );
    let length = buffer
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(buffer.len());
    label(
        item.hDC,
        &mut rect,
        &String::from_utf16_lossy(&buffer[..length]),
        colors.ink,
        DT_LEFT,
    );
    if hot {
        let mut close = close;
        label(item.hDC, &mut close, "×", colors.ink, DT_CENTER);
    }
}

fn scale(hwnd: HWND, n: i32) -> i32 {
    n * unsafe { GetDpiForWindow(hwnd) }.max(96) as i32 / 96
}

fn close_rect(tabs: HWND, item: RECT) -> RECT {
    let right = item.right - scale(tabs, 3);
    RECT {
        left: right - scale(tabs, 22),
        right,
        top: item.top,
        bottom: item.bottom,
    }
}

fn invalidate_tab(tabs: HWND, index: usize) {
    if let Some(rect) = tab_rect(tabs, index) {
        unsafe {
            let _ = InvalidateRect(Some(tabs), Some(&rect), false);
        }
    }
}

pub fn reset_hover(tabs: HWND) {
    if let Some(old) = HOT_TAB.replace(None) {
        invalidate_tab(tabs, old);
    }
}

fn update_hover(tabs: HWND, index: Option<usize>) {
    let old = HOT_TAB.replace(index);
    if old == index {
        return;
    }
    for changed in [old, index].into_iter().flatten() {
        invalidate_tab(tabs, changed);
    }
}

fn tab_rect(tabs: HWND, index: usize) -> Option<RECT> {
    let mut rect = RECT::default();
    (ui::send(
        tabs,
        TCM_GETITEMRECT,
        WPARAM(index),
        LPARAM(&mut rect as *mut _ as isize),
    )
    .0 != 0)
        .then_some(rect)
}

fn tab_hit(tabs: HWND, point: POINT) -> Option<(usize, bool)> {
    let mut hit = TCHITTESTINFO {
        pt: point,
        ..Default::default()
    };
    let id = ui::send(
        tabs,
        TCM_HITTEST,
        WPARAM(0),
        LPARAM(&mut hit as *mut _ as isize),
    )
    .0;
    let index = usize::try_from(id).ok()?;
    let rect = close_rect(tabs, tab_rect(tabs, index)?);
    Some((
        index,
        point.x >= rect.left
            && point.x < rect.right
            && point.y >= rect.top
            && point.y < rect.bottom,
    ))
}

pub fn tab_input(tabs: HWND, root: HWND, msg: &MSG) -> bool {
    let point = POINT {
        x: i32::from(msg.lParam.0 as i16),
        y: i32::from((msg.lParam.0 >> 16) as i16),
    };
    match msg.message {
        WM_MOUSEMOVE => {
            if HOT_TAB.get().is_none() {
                let mut tracking = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: tabs,
                    dwHoverTime: 0,
                };
                let _ = unsafe { TrackMouseEvent(&mut tracking) };
            }
            update_hover(tabs, tab_hit(tabs, point).map(|(index, _)| index));
        }
        WM_MOUSELEAVE => reset_hover(tabs),
        WM_LBUTTONDOWN => {
            if let Some((index, true)) = tab_hit(tabs, point) {
                update_hover(tabs, Some(index));
                PRESSED_CLOSE.set(Some(index));
                unsafe {
                    SetCapture(tabs);
                }
                return true;
            }
        }
        WM_LBUTTONUP => {
            if let Some(index) = PRESSED_CLOSE.take() {
                let _ = unsafe { ReleaseCapture() };
                if tab_hit(tabs, point) == Some((index, true)) {
                    let _ =
                        unsafe { PostMessageW(Some(root), WM_CLOSE_TAB, WPARAM(index), LPARAM(0)) };
                }
                return true;
            }
        }
        WM_CAPTURECHANGED => PRESSED_CLOSE.set(None),
        WM_MBUTTONUP => {
            if let Some((index, _)) = tab_hit(tabs, point) {
                let _ = unsafe { PostMessageW(Some(root), WM_CLOSE_TAB, WPARAM(index), LPARAM(0)) };
                return true;
            }
        }
        WM_KEYDOWN if msg.wParam.0 == 0x2e => {
            let _ = unsafe {
                PostMessageW(
                    Some(root),
                    WM_ACTION,
                    WPARAM(Action::Close as usize),
                    LPARAM(0),
                )
            };
            return true;
        }
        _ => {}
    }
    false
}
