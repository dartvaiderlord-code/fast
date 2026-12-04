use super::{ui, Action, WM_ACTION, WM_CLOSE_TAB};
use std::cell::Cell;
use windows::Win32::{
    Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::{Dwm::DwmSetWindowAttribute, Gdi::*},
    UI::{
        Controls::*,
        HiDpi::GetDpiForWindow,
        Input::KeyboardAndMouse::{
            GetCapture, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
        },
        WindowsAndMessaging::*,
    },
};

#[derive(Clone, Copy)]
struct Palette {
    background: COLORREF,
    panel: COLORREF,
    field: COLORREF,
    hover: COLORREF,
    active: COLORREF,
    accent: COLORREF,
    ink: COLORREF,
    muted: COLORREF,
    disabled: COLORREF,
}

const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF(r as u32 | (g as u32) << 8 | (b as u32) << 16)
}

const LIGHT: Palette = Palette {
    background: rgb(250, 251, 252),
    panel: rgb(244, 247, 250),
    field: rgb(235, 240, 245),
    hover: rgb(222, 232, 241),
    active: rgb(219, 237, 248),
    accent: rgb(20, 104, 146),
    ink: rgb(24, 35, 47),
    muted: rgb(79, 98, 119),
    disabled: rgb(151, 164, 180),
};

const DARK: Palette = Palette {
    background: rgb(21, 25, 30),
    panel: rgb(27, 32, 39),
    field: rgb(37, 44, 53),
    hover: rgb(49, 60, 72),
    active: rgb(25, 61, 77),
    accent: rgb(86, 204, 248),
    ink: rgb(230, 237, 243),
    muted: rgb(164, 175, 189),
    disabled: rgb(104, 116, 131),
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

#[derive(Clone, Copy, Default, PartialEq)]
struct Hover {
    control: HWND,
    close: bool,
}

thread_local! {
    static DARK_MODE: Cell<bool> = const { Cell::new(false) };
    static HOVER: Cell<Hover> = Cell::new(Hover::default());
    static PRESSED_CLOSE: Cell<HWND> = Cell::new(HWND::default());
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
            let dpi = unsafe { GetDpiForWindow(window) }.max(96) as i32;
            rect.bottom = rect.bottom.min(42 * dpi / 96);
            fill(dc, &rect, colors.panel);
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
            if item.CtlType != ODT_BUTTON {
                return None;
            }
            let font = ui::send(item.hwndItem, WM_GETFONT, WPARAM(0), LPARAM(0));
            let previous = if font.0 != 0 {
                unsafe { SelectObject(item.hDC, HGDIOBJ(font.0 as _)) }
            } else {
                HGDIOBJ::default()
            };
            draw_button(window, item, colors);
            if !previous.0.is_null() {
                unsafe {
                    SelectObject(item.hDC, previous);
                }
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

fn rounded(dc: HDC, rect: RECT, radius: i32, color: COLORREF, outline: Option<COLORREF>) {
    if rect.left >= rect.right || rect.top >= rect.bottom {
        return;
    }
    let brush = Brush::new(color);
    unsafe {
        let pen = outline.map(|color| CreatePen(PS_SOLID, 1, color));
        let before_brush = SelectObject(dc, brush.0.into());
        let before_pen = SelectObject(dc, pen.map_or_else(|| GetStockObject(NULL_PEN), Into::into));
        let _ = RoundRect(
            dc,
            rect.left,
            rect.top,
            rect.right,
            rect.bottom,
            radius * 2,
            radius * 2,
        );
        SelectObject(dc, before_pen);
        SelectObject(dc, before_brush);
        if let Some(pen) = pen {
            let _ = DeleteObject(pen.into());
        }
    }
}

fn label(dc: HDC, mut rect: RECT, text: &str, ink: COLORREF, align: DRAW_TEXT_FORMAT) {
    let mut buffer: Vec<_> = text.encode_utf16().collect();
    unsafe {
        SetTextColor(dc, ink);
        SetBkMode(dc, TRANSPARENT);
        DrawTextW(
            dc,
            &mut buffer,
            &mut rect,
            DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX | align,
        );
    }
}

#[derive(Clone, Copy)]
enum Glyph {
    Back,
    Forward,
    Home,
    Reload,
    Plus,
    Close,
    Menu,
    Search,
    Grid,
    Left,
    Right,
}

fn paint_glyph(dc: HDC, rect: RECT, glyph: Glyph, ink: COLORREF, size: i32) {
    let x = (rect.left + rect.right) / 2;
    let y = (rect.top + rect.bottom) / 2;
    let px = |u, v| POINT {
        x: x + u * size / 20,
        y: y + v * size / 20,
    };
    let path = |points: &[(i32, i32)]| {
        let mut vertices = [POINT::default(); 10];
        for (target, &(u, v)) in vertices.iter_mut().zip(points) {
            *target = px(u, v);
        }
        unsafe {
            let _ = Polyline(dc, &vertices[..points.len()]);
        }
    };
    unsafe {
        let pen = CreatePen(PS_SOLID, (size / 9).max(1), ink);
        let previous = SelectObject(dc, pen.into());
        match glyph {
            Glyph::Back | Glyph::Forward => {
                let s = if matches!(glyph, Glyph::Forward) {
                    1
                } else {
                    -1
                };
                path(&[(-7 * s, 0), (7 * s, 0)]);
                path(&[(0, -6), (7 * s, 0), (0, 6)]);
            }
            Glyph::Home => {
                path(&[(-8, -1), (0, -8), (8, -1)]);
                path(&[
                    (-6, -2),
                    (-6, 7),
                    (-2, 7),
                    (-2, 2),
                    (2, 2),
                    (2, 7),
                    (6, 7),
                    (6, -2),
                ]);
            }
            Glyph::Reload => {
                path(&[
                    (6, -4),
                    (2, -7),
                    (-3, -7),
                    (-7, -3),
                    (-7, 3),
                    (-3, 7),
                    (3, 7),
                    (7, 4),
                ]);
                path(&[(6, -8), (6, -3), (1, -3)]);
            }
            Glyph::Plus => {
                path(&[(-7, 0), (7, 0)]);
                path(&[(0, -7), (0, 7)]);
            }
            Glyph::Close => {
                path(&[(-5, -5), (5, 5)]);
                path(&[(5, -5), (-5, 5)]);
            }
            Glyph::Menu => {
                for v in [-5, 0, 5] {
                    path(&[(-1, v), (2, v)]);
                }
            }
            Glyph::Search => {
                let top = px(-7, -7);
                let end = px(4, 4);
                let before = SelectObject(dc, GetStockObject(NULL_BRUSH));
                let _ = Ellipse(dc, top.x, top.y, end.x, end.y);
                SelectObject(dc, before);
                path(&[(3, 3), (7, 7)]);
            }
            Glyph::Grid => {
                let before = SelectObject(dc, GetStockObject(NULL_BRUSH));
                for (u, v) in [(-7, -7), (1, -7), (-7, 1), (1, 1)] {
                    let a = px(u, v);
                    let b = px(u + 6, v + 6);
                    let _ = Rectangle(dc, a.x, a.y, b.x, b.y);
                }
                SelectObject(dc, before);
            }
            Glyph::Left => path(&[(3, -6), (-3, 0), (3, 6)]),
            Glyph::Right => path(&[(-3, -6), (3, 0), (-3, 6)]),
        }
        SelectObject(dc, previous);
        let _ = DeleteObject(pen.into());
    }
}

fn centered(rect: RECT, w: i32, h: i32) -> RECT {
    let left = (rect.left + rect.right - w) / 2;
    let top = (rect.top + rect.bottom - h) / 2;
    RECT {
        left,
        top,
        right: left + w,
        bottom: top + h,
    }
}

fn draw_button(root: HWND, item: &DRAWITEMSTRUCT, colors: Palette) {
    let hwnd = item.hwndItem;
    let id = item.CtlID as u16;
    let rect = item.rcItem;
    let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96) as i32;
    let d = |n| n * dpi / 96;
    let hover = HOVER.get();
    let hot = hover.control == hwnd;
    let pressed = (item.itemState.0 & ODS_SELECTED.0) != 0;
    let disabled = (item.itemState.0 & ODS_DISABLED.0) != 0;
    let focus =
        (item.itemState.0 & ODS_FOCUS.0) != 0 && (item.itemState.0 & ODS_NOFOCUSRECT.0) == 0;
    let outline = focus.then_some(colors.accent);
    let ink = if disabled {
        colors.disabled
    } else {
        colors.ink
    };
    let is_tab = ui::is_tab_button(id);
    let action = Action::from_id(id);
    let in_toolbar = is_tab
        || matches!(
            action,
            Some(
                Action::Back
                    | Action::Forward
                    | Action::Reload
                    | Action::Home
                    | Action::New
                    | Action::Menu
                    | Action::ScrollTabsLeft
                    | Action::ScrollTabsRight
            )
        );
    fill(
        item.hDC,
        &rect,
        if in_toolbar {
            colors.panel
        } else {
            colors.background
        },
    );

    if is_tab {
        let active = unsafe { GetWindowLongW(hwnd, GWL_STYLE) } as u32 & WS_TABSTOP.0 != 0;
        let surface = if active {
            colors.active
        } else if hot || pressed {
            colors.hover
        } else {
            colors.field
        };
        rounded(item.hDC, rect, d(11), surface, outline);
        let title = ui::text(hwnd);
        let badge = RECT {
            left: rect.left + d(8),
            right: rect.left + d(29),
            ..centered(rect, 0, d(21))
        };
        rounded(
            item.hDC,
            badge,
            d(9),
            if active {
                colors.panel
            } else {
                colors.background
            },
            None,
        );
        if unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } < 0 {
            paint_glyph(item.hDC, badge, Glyph::Grid, colors.accent, d(14));
        } else {
            let initial: String = title.chars().next().unwrap_or('•').to_uppercase().collect();
            label(
                item.hDC,
                badge,
                &initial,
                if active { colors.accent } else { colors.muted },
                DT_CENTER,
            );
        }
        let close = close_rect(hwnd, rect);
        label(
            item.hDC,
            RECT {
                left: badge.right + d(7),
                right: close.left - d(3),
                ..rect
            },
            &title,
            ink,
            DT_LEFT,
        );
        if hot || focus {
            if hot && hover.close {
                rounded(
                    item.hDC,
                    centered(close, d(20), d(20)),
                    d(7),
                    colors.field,
                    None,
                );
            }
            paint_glyph(item.hDC, close, Glyph::Close, colors.muted, d(17));
        }
        return;
    }
    if id == ui::BRAND_MARK {
        let icon = HICON(unsafe { GetClassLongPtrW(root, GCLP_HICON) } as _);
        let area = centered(rect, d(34), d(34));
        unsafe {
            let _ = DrawIconEx(
                item.hDC,
                area.left,
                area.top,
                icon,
                d(34),
                d(34),
                0,
                None,
                DI_NORMAL,
            );
        }
        return;
    }
    if [ui::ADDRESS_FRAME, ui::SEARCH_FRAME].contains(&id) {
        rounded(item.hDC, rect, d(16), colors.field, None);
        return;
    }
    if (ui::SHORTCUT_FIRST..ui::SHORTCUT_FIRST + 12).contains(&id) {
        rounded(
            item.hDC,
            rect,
            d(14),
            if hot || pressed {
                colors.hover
            } else {
                colors.field
            },
            outline,
        );
        let title = ui::text(hwnd);
        let badge = centered(
            RECT {
                bottom: d(47),
                ..rect
            },
            d(29),
            d(29),
        );
        rounded(item.hDC, badge, d(10), colors.active, None);
        let initial: String = title.chars().next().unwrap_or('•').to_uppercase().collect();
        label(item.hDC, badge, &initial, colors.accent, DT_CENTER);
        label(
            item.hDC,
            RECT {
                left: d(8),
                right: rect.right - d(8),
                top: d(42),
                ..rect
            },
            &title,
            ink,
            DT_CENTER,
        );
        return;
    }
    let glyph = match action {
        Some(Action::Back) => Some(Glyph::Back),
        Some(Action::Forward | Action::SubmitAddress) => Some(Glyph::Forward),
        Some(Action::Home) => Some(Glyph::Home),
        Some(Action::Reload) if ui::text(hwnd) == "Остановить загрузку" => {
            Some(Glyph::Close)
        }
        Some(Action::Reload) => Some(Glyph::Reload),
        Some(Action::Menu) => Some(Glyph::Menu),
        Some(Action::New) => Some(Glyph::Plus),
        Some(Action::SubmitSearch) => Some(Glyph::Search),
        Some(Action::ScrollTabsLeft) => Some(Glyph::Left),
        Some(Action::ScrollTabsRight) => Some(Glyph::Right),
        _ => None,
    };
    let accent = matches!(
        action,
        Some(Action::New | Action::SubmitSearch | Action::SubmitAddress)
    );
    if hot || pressed || !in_toolbar || accent || focus {
        let surface = if hot || pressed {
            colors.hover
        } else if accent {
            colors.active
        } else {
            colors.field
        };
        rounded(item.hDC, rect, d(11), surface, outline);
    }
    if let Some(glyph) = glyph {
        paint_glyph(
            item.hDC,
            rect,
            glyph,
            if accent && !disabled {
                colors.accent
            } else {
                ink
            },
            d(19),
        );
    } else {
        label(item.hDC, rect, &ui::text(hwnd), ink, DT_CENTER);
    }
}

fn close_rect(hwnd: HWND, item: RECT) -> RECT {
    let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96) as i32;
    let right = item.right - 5 * dpi / 96;
    RECT {
        left: right - 25 * dpi / 96,
        right,
        top: item.top,
        bottom: item.bottom,
    }
}

fn update_hover(hover: Hover) {
    let previous = HOVER.replace(hover);
    if previous == hover {
        return;
    }
    for hwnd in [previous.control, hover.control] {
        if !hwnd.0.is_null() {
            let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
        }
        if previous.control == hover.control {
            break;
        }
    }
}

pub fn forget_button(hwnd: HWND) {
    if HOVER.get().control == hwnd {
        update_hover(Hover::default());
    }
    if PRESSED_CLOSE.get() == hwnd {
        PRESSED_CLOSE.set(HWND::default());
    }
}

fn close_hit(hwnd: HWND, point: POINT) -> bool {
    let mut rect = RECT::default();
    let _ = unsafe { GetClientRect(hwnd, &mut rect) };
    let hit = close_rect(hwnd, rect);
    point.x >= hit.left && point.x < hit.right && point.y >= hit.top && point.y < hit.bottom
}

pub fn button_input(root: HWND, msg: &MSG, id: u16) -> bool {
    let hwnd = msg.hwnd;
    let is_tab = ui::is_tab_button(id);
    let point = POINT {
        x: i32::from(msg.lParam.0 as i16),
        y: i32::from((msg.lParam.0 >> 16) as i16),
    };
    let post = |message, argument| unsafe {
        let _ = PostMessageW(Some(root), message, WPARAM(argument), LPARAM(0));
    };
    match msg.message {
        WM_MOUSEMOVE => {
            if HOVER.get().control != hwnd {
                let mut tracking = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                let _ = unsafe { TrackMouseEvent(&mut tracking) };
            }
            update_hover(Hover {
                control: hwnd,
                close: is_tab && close_hit(hwnd, point),
            });
        }
        WM_MOUSELEAVE if HOVER.get().control == hwnd => update_hover(Hover::default()),
        WM_LBUTTONDOWN if is_tab && close_hit(hwnd, point) => {
            update_hover(Hover {
                control: hwnd,
                close: true,
            });
            PRESSED_CLOSE.set(hwnd);
            unsafe {
                SetCapture(hwnd);
            }
            return true;
        }
        WM_LBUTTONUP if is_tab && PRESSED_CLOSE.get() == hwnd => {
            PRESSED_CLOSE.set(HWND::default());
            if unsafe { GetCapture() } == hwnd {
                let _ = unsafe { ReleaseCapture() };
                if close_hit(hwnd, point) {
                    post(WM_CLOSE_TAB, ui::tab_id(hwnd) as usize);
                }
            }
            return true;
        }
        WM_MBUTTONUP if is_tab => {
            post(WM_CLOSE_TAB, ui::tab_id(hwnd) as usize);
            return true;
        }
        WM_MOUSEWHEEL if is_tab => {
            let action = if (msg.wParam.0 >> 16) as i16 > 0 {
                Action::ScrollTabsLeft
            } else {
                Action::ScrollTabsRight
            };
            post(WM_ACTION, action as usize);
            return true;
        }
        _ => {}
    }
    false
}
