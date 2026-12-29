//! The window itself: its frame, its buttons, full screen, and where it was last time.

use std::cell::Cell;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

pub const TITLE_BAR: f32 = 32.0;
pub const BUTTON: f32 = 46.0;

/// Only the tests set it: how large everything is, in percent.
pub static TRY_SCALE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub fn scale(hwnd: HWND) -> f32 {
    let v = TRY_SCALE.load(std::sync::atomic::Ordering::Relaxed);
    if v != 0 {
        return v as f32 / 100.0;
    }
    unsafe { GetDpiForWindow(hwnd).max(96) as f32 / 96.0 }
}

pub fn client(hwnd: HWND) -> (u32, u32) {
    let mut r = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut r);
    }
    ((r.right - r.left).max(0) as u32, (r.bottom - r.top).max(0) as u32)
}

pub fn dress(hwnd: HWND, dark: bool) {
    let on = BOOL::from(dark);
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &on as *const _ as *const _, 4);
        let _ = DwmExtendFrameIntoClientArea(hwnd, &MARGINS { cyTopHeight: 1, ..Default::default() });
    }
}

/// The client area is the whole window but for the edges at the sides, which stay so that it can be made larger.
pub fn calc_size(hwnd: HWND, l: LPARAM, full: bool) -> LRESULT {
    unsafe {
        let p = &mut *(l.0 as *mut NCCALCSIZE_PARAMS);
        if full {
            return LRESULT(0);
        }
        let top = p.rgrc[0].top;
        let r = DefWindowProcW(hwnd, WM_NCCALCSIZE, WPARAM(1), l);
        let p = &mut *(l.0 as *mut NCCALCSIZE_PARAMS);
        p.rgrc[0].top = top;
        if IsZoomed(hwnd).as_bool() {
            let dpi = GetDpiForWindow(hwnd);
            p.rgrc[0].top += GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
        }
        r
    }
}

/// What part of the frame a point is. `buttons` is how many there are at the right.
pub fn hit(hwnd: HWND, l: LPARAM, full: bool, buttons: usize, resizes: bool) -> LRESULT {
    unsafe {
        if full {
            return LRESULT(HTCLIENT as isize);
        }
        let r = DefWindowProcW(hwnd, WM_NCHITTEST, WPARAM(0), l);
        if r.0 != HTCLIENT as isize {
            return r;
        }
        let mut p = POINT { x: l.0 as i16 as i32, y: (l.0 >> 16) as i16 as i32 };
        let _ = ScreenToClient(hwnd, &mut p);
        let (w, _) = client(hwnd);
        let s = scale(hwnd);
        if p.y as f32 >= TITLE_BAR * s {
            return r;
        }
        let from_right = (w as i32 - 1 - p.x) as f32 / (BUTTON * s);
        let which = from_right as usize;
        if p.x < w as i32 && which < buttons {
            let hits = [HTCLOSE, HTMAXBUTTON, HTMINBUTTON];
            return LRESULT(if buttons == 1 { HTCLOSE } else { hits[which] } as isize);
        }
        let edge = GetSystemMetricsForDpi(SM_CYSIZEFRAME, GetDpiForWindow(hwnd));
        if resizes && p.y < edge && !IsZoomed(hwnd).as_bool() {
            return LRESULT(HTTOP as isize);
        }
        LRESULT(HTCAPTION as isize)
    }
}

pub struct Full {
    pub on: Cell<bool>,
    before: Cell<WINDOWPLACEMENT>,
}

impl Full {
    pub fn new() -> Full {
        Full { on: Cell::new(false), before: Default::default() }
    }

    pub fn set(&self, hwnd: HWND, on: bool) {
        if on == self.on.get() {
            return;
        }
        unsafe {
            let style = WINDOW_STYLE(GetWindowLongPtrW(hwnd, GWL_STYLE) as u32);
            let frame = WS_CAPTION | WS_THICKFRAME;
            if on {
                let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
                let _ = GetWindowPlacement(hwnd, &mut p);
                self.before.set(p);
                self.on.set(true);
                let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
                let _ = GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut m);
                let r = m.rcMonitor;
                SetWindowLongPtrW(hwnd, GWL_STYLE, (style & !frame).0 as isize);
                let _ = SetWindowPos(
                    hwnd,
                    Some(HWND_TOP),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOOWNERZORDER | SWP_FRAMECHANGED,
                );
            } else {
                self.on.set(false);
                SetWindowLongPtrW(hwnd, GWL_STYLE, (style | frame).0 as isize);
                let _ = SetWindowPlacement(hwnd, &self.before.get());
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_FRAMECHANGED,
                );
            }
        }
    }

    pub fn placement(&self, hwnd: HWND) -> String {
        let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        if self.on.get() {
            p = self.before.get();
        } else {
            unsafe {
                let _ = GetWindowPlacement(hwnd, &mut p);
            }
        }
        let r = p.rcNormalPosition;
        let max = p.showCmd == SW_SHOWMAXIMIZED.0 as u32;
        format!("{} {} {} {} {}", r.left, r.top, r.right - r.left, r.bottom - r.top, max as u8)
    }
}

/// Puts it where it was. If that screen is gone, in the middle of the one with the pointer.
pub fn put_back(hwnd: HWND, saved: &str) -> SHOW_WINDOW_CMD {
    unsafe {
        let n: Vec<i32> = saved.split(' ').filter_map(|v| v.parse().ok()).collect();
        if let [x, y, w, h, max] = n[..]
            && w > 200
            && h > 150
        {
            let r = RECT { left: x, top: y, right: x + w, bottom: y + h };
            let m = MonitorFromRect(&r, MONITOR_DEFAULTTONULL);
            if !m.is_invalid() {
                let p = WINDOWPLACEMENT {
                    length: size_of::<WINDOWPLACEMENT>() as u32,
                    rcNormalPosition: r,
                    showCmd: SW_HIDE.0 as u32,
                    ..Default::default()
                };
                let _ = SetWindowPlacement(hwnd, &p);
                return if max == 1 { SW_SHOWMAXIMIZED } else { SW_SHOWNORMAL };
            }
        }
        middle(hwnd, None);
        SW_SHOWNORMAL
    }
}

/// `size` is in units of the design. Without one it takes two thirds of the screen.
pub fn middle(hwnd: HWND, size: Option<(f32, f32)>) {
    unsafe {
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let m = MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST);
        let mut about = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(m, &mut about);
        let (mut dx, mut dy) = (96, 96);
        let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        let r = about.rcWork;
        let (rw, rh) = (r.right - r.left, r.bottom - r.top);
        let s = dx as f32 / 96.0;
        let (w, h) = match size {
            Some((w, h)) => ((w * s) as i32, (h * s) as i32),
            None => ((rw as f32 * 0.66) as i32, (rh as f32 * 0.74) as i32),
        };
        let (w, h) = (w.min(rw), h.min(rh));
        let _ = SetWindowPos(
            hwnd,
            None,
            r.left + (rw - w) / 2,
            r.top + (rh - h) / 2,
            w,
            h,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

pub fn mods() -> crate::view::Mods {
    let down = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) < 0 };
    crate::view::Mods { shift: down(VK_SHIFT), ctrl: down(VK_CONTROL), alt: down(VK_MENU) }
}

pub fn set_cursor(c: crate::ui::Cursor) {
    use crate::ui::Cursor::*;
    unsafe {
        let which = match c {
            Hidden => {
                SetCursor(None);
                return;
            }
            Arrow => IDC_ARROW,
            Hand => IDC_HAND,
            Text => IDC_IBEAM,
            Move => IDC_SIZEALL,
        };
        SetCursor(LoadCursorW(None, which).ok());
    }
}

/// The colors of the screen the window is on.
pub fn screen_profile(hwnd: HWND) -> Option<Vec<u8>> {
    use windows::Win32::UI::ColorSystem::*;
    unsafe {
        let dc = GetDC(Some(hwnd));
        let mut n = 0u32;
        let _ = GetICMProfileW(dc, &mut n, None);
        let mut name = vec![0u16; n as usize + 1];
        let ok = GetICMProfileW(dc, &mut n, Some(PWSTR(name.as_mut_ptr()))).as_bool();
        ReleaseDC(Some(hwnd), dc);
        ok.then(|| std::fs::read(String::from_utf16_lossy(&name[..n.saturating_sub(1) as usize])).ok()).flatten()
    }
}
