use windows::{
    core::Result,
    Win32::{
        Foundation::HWND,
        Graphics::Gdi::{
            GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
        },
        UI::WindowsAndMessaging::*,
    },
};

pub struct Fullscreen {
    placement: WINDOWPLACEMENT,
    style: i32,
    pub notice_visible: bool,
}

impl Fullscreen {
    pub fn enter(window: HWND) -> Result<Self> {
        unsafe {
            let mut monitor = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            GetMonitorInfoW(
                MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST),
                &mut monitor,
            )
            .ok()?;
            let mut placement = WINDOWPLACEMENT {
                length: size_of::<WINDOWPLACEMENT>() as u32,
                ..Default::default()
            };
            GetWindowPlacement(window, &mut placement)?;
            let style = GetWindowLongW(window, GWL_STYLE);
            let saved = Self {
                placement,
                style,
                notice_visible: true,
            };
            let borderless = (style as u32 & !(WS_OVERLAPPEDWINDOW.0 | WS_MAXIMIZE.0)) | WS_POPUP.0;
            SetWindowLongW(window, GWL_STYLE, borderless as i32);
            let rect = monitor.rcMonitor;
            if let Err(error) = SetWindowPos(
                window,
                Some(HWND_TOP),
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
                SWP_FRAMECHANGED | SWP_NOACTIVATE,
            ) {
                saved.restore(window);
                return Err(error);
            }
            Ok(saved)
        }
    }

    pub fn restore(self, window: HWND) {
        unsafe {
            SetWindowLongW(window, GWL_STYLE, self.style);
            let _ = SetWindowPlacement(window, &self.placement);
            let _ = SetWindowPos(
                window,
                None,
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER,
            );
        }
    }
}
