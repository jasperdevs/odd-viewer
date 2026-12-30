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

/// Dark or light, without a line around it. With `glass` what is behind the window shines through where nothing is
/// drawn. Says whether this Windows can do that.
pub fn dress(hwnd: HWND, dark: bool, glass: bool) -> bool {
    let on = BOOL::from(dark);
    unsafe {
        let none = DWMWA_COLOR_NONE;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, &none as *const _ as *const _, 4);
        let what = if glass { DWMSBT_TRANSIENTWINDOW } else { DWMSBT_NONE };
        let done = DwmSetWindowAttribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, &what as *const _ as *const _, 4).is_ok();
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &on as *const _ as *const _, 4);
        let _ = DwmExtendFrameIntoClientArea(hwnd, &MARGINS { cyTopHeight: 1, ..Default::default() });
        glass && done
    }
}

/// Windows lets a window grow and fade when it comes, goes, or fills the screen. Without that it is there at once.
/// Over all other windows, or among them.
pub fn stay_on_top(hwnd: HWND, on: bool) {
    unsafe {
        if (GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0) != on {
            let to = if on { HWND_TOPMOST } else { HWND_NOTOPMOST };
            let _ = SetWindowPos(hwnd, Some(to), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}

pub fn moves_softly(hwnd: HWND, yes: bool) {
    let off = BOOL::from(!yes);
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_TRANSITIONS_FORCEDISABLED, &off as *const _ as *const _, 4);
    }
}

pub fn outer(hwnd: HWND) -> RECT {
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(hwnd, &mut r);
    }
    r
}

/// Free to take another size: not maximized, not minimized, and not put beside another window.
pub fn is_free(hwnd: HWND) -> bool {
    unsafe { !IsZoomed(hwnd).as_bool() && !IsIconic(hwnd).as_bool() && !IsWindowArranged(hwnd).as_bool() }
}

/// The smallest that the buttons still fit into.
const LEAST: (f32, f32) = (420.0, 300.0);

/// How large the inside of a window has to be for a picture, when the person made it as large as `own`.
/// Every picture gets about the same area, so that a tall one is not much smaller than a wide one.
pub fn inside_for(shape: crate::view::Shape, own: (f32, f32), most: (f32, f32), s: f32) -> (i32, i32) {
    let (w, h) = (shape.w.max(1.0), shape.h.max(1.0));
    let mut k = (own.0 * own.1 / (w * h)).sqrt().min(most.0 / w).min(most.1 / h);
    if !shape.grows {
        k = k.min(s.max(1.0));
    }
    let least = (LEAST.0 * s, LEAST.1 * s);
    ((w * k).round().max(least.0) as i32, (h * k).round().max(least.1) as i32)
}

/// Makes the window as large as the picture, around the middle of `own`, the place the person gave it.
pub fn take_shape(hwnd: HWND, shape: crate::view::Shape, own: RECT) {
    let now = outer(hwnd);
    let (cw, ch) = client(hwnd);
    let edge = (now.right - now.left - cw as i32, now.bottom - now.top - ch as i32);
    unsafe {
        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromRect(&own, MONITOR_DEFAULTTONEAREST), &mut m);
        let r = m.rcWork;
        let most = ((r.right - r.left) as f32 * 0.94, (r.bottom - r.top) as f32 * 0.94);
        let inside = ((own.right - own.left - edge.0) as f32, (own.bottom - own.top - edge.1) as f32);
        let (w, h) = inside_for(shape, inside, most, scale(hwnd));
        let (w, h) = (w + edge.0, h + edge.1);
        let x = ((own.left + own.right - w) / 2).min(r.right - w).max(r.left - edge.0 / 2);
        let y = ((own.top + own.bottom - h) / 2).min(r.bottom - h).max(r.top);
        let to = RECT { left: x, top: y, right: x + w, bottom: y + h };
        if to != now {
            let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
        }
    }
}

/// While you pull at an edge, the window keeps the shape of the picture.
pub fn keep_shape(hwnd: HWND, side: u32, r: &mut RECT, shape: crate::view::Shape) {
    let now = outer(hwnd);
    let (cw, ch) = client(hwnd);
    let edge = (now.right - now.left - cw as i32, now.bottom - now.top - ch as i32);
    let s = scale(hwnd);
    let by = shape.w / shape.h;
    let (mut w, mut h) = ((r.right - r.left - edge.0) as f32, (r.bottom - r.top - edge.1) as f32);
    let from_height = matches!(side, WMSZ_TOP | WMSZ_BOTTOM);
    if from_height {
        w = h * by;
    }
    w = w.max(LEAST.0 * s).max(LEAST.1 * s * by);
    h = w / by;
    let (w, h) = (w.round() as i32 + edge.0, h.round() as i32 + edge.1);
    if matches!(side, WMSZ_LEFT | WMSZ_TOPLEFT | WMSZ_BOTTOMLEFT) {
        r.left = r.right - w;
    } else {
        r.right = r.left + w;
    }
    if matches!(side, WMSZ_TOP | WMSZ_TOPLEFT | WMSZ_TOPRIGHT) {
        r.top = r.bottom - h;
    } else {
        r.bottom = r.top + h;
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
        if !IsZoomed(hwnd).as_bool() {
            // Windows keeps a thin line at the sides for itself. It is ours, so nothing is around the picture.
            let mut line = 0u32;
            let asked =
                DwmGetWindowAttribute(hwnd, DWMWA_VISIBLE_FRAME_BORDER_THICKNESS, &mut line as *mut _ as *mut _, 4);
            let line = if asked.is_ok() && line > 0 { line.min(4) as i32 } else { 1 };
            p.rgrc[0].left -= line;
            p.rgrc[0].right += line;
            p.rgrc[0].bottom += line;
        }
        if IsZoomed(hwnd).as_bool() {
            let dpi = GetDpiForWindow(hwnd);
            p.rgrc[0].top +=
                GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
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
                // At the start it is not seen yet, and it must not be hidden again when it leaves full screen.
                if !IsWindowVisible(hwnd).as_bool() {
                    p.showCmd = SW_SHOWNORMAL.0 as u32;
                }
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

    /// `own` is where the person put it, if it has the shape of a picture at the moment.
    pub fn placement(&self, hwnd: HWND, own: Option<RECT>) -> Place {
        let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        if self.on.get() {
            p = self.before.get();
        } else {
            unsafe {
                let _ = GetWindowPlacement(hwnd, &mut p);
            }
        }
        let mut r = p.rcNormalPosition;
        if let Some(own) = own.filter(|_| !self.on.get() && is_free(hwnd)) {
            // The two are not counted from the same corner when the taskbar is at the top or left.
            let now = outer(hwnd);
            let (dx, dy) = (r.left - now.left, r.top - now.top);
            r = RECT { left: own.left + dx, top: own.top + dy, right: own.right + dx, bottom: own.bottom + dy };
        }
        let max = p.showCmd == SW_SHOWMAXIMIZED.0 as u32;
        Place { r, max, full: self.on.get(), area: 0.0 }
    }
}

/// Where a window was, and how.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Place {
    pub r: RECT,
    pub max: bool,
    pub full: bool,
    /// How large the picture was that the person made the window this large for. 0 if there was none.
    pub area: f32,
}

impl Place {
    pub fn read(saved: &str) -> Option<Place> {
        let n: Vec<f64> = saved.split(' ').filter_map(|v| v.parse().ok()).collect();
        let (&[x, y, w, h, how], more) = n.split_first_chunk::<5>()?;
        let (x, y, w, h, how) = (x as i32, y as i32, w as i32, h as i32, how as i32);
        let r = RECT { left: x, top: y, right: x.saturating_add(w), bottom: y.saturating_add(h) };
        let area = more.first().map_or(0.0, |a| *a as f32);
        (w > 200 && h > 150).then_some(Place { r, max: how & 1 == 1, full: how & 2 == 2, area })
    }

    pub fn write(&self) -> String {
        let r = self.r;
        let how = self.max as u8 + 2 * self.full as u8;
        format!("{} {} {} {} {how} {}", r.left, r.top, r.right - r.left, r.bottom - r.top, self.area)
    }

    /// What is kept when the window closes. `sized` says that the person made it another size.
    pub fn after(self, now: Place, sized: bool, grown: bool) -> Place {
        if sized {
            return now;
        }
        // It was only larger for this one large file. The next one gets the size that was chosen.
        let r = if grown { self.r } else { now.r };
        let area = if grown { self.area } else { self.area.max(now.area) };
        Place { r, area, ..now }
    }
}

/// So much larger that the size chosen for another one says nothing about it. From 480 to 1080 lines it is.
pub fn much_larger(area: f32, before: f32) -> bool {
    before > 0.0 && area > before * 4.1
}

/// The place a window gets that was never moved, if that is larger.
pub fn roomy(now: RECT) -> RECT {
    unsafe {
        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromRect(&now, MONITOR_DEFAULTTONEAREST), &mut m);
        let r = m.rcWork;
        let (w, h) = ((r.right - r.left) * 66 / 100, (r.bottom - r.top) * 74 / 100);
        if (w as i64 * h as i64) <= (now.right - now.left) as i64 * (now.bottom - now.top) as i64 {
            return now;
        }
        let (x, y) = ((now.left + now.right - w) / 2, (now.top + now.bottom - h) / 2);
        RECT { left: x, top: y, right: x + w, bottom: y + h }
    }
}

/// Puts it where it was. If that screen is gone, in the middle of the one with the pointer.
pub fn put_back(hwnd: HWND, saved: Option<Place>) -> SHOW_WINDOW_CMD {
    unsafe {
        if let Some(Place { r, max, .. }) = saved {
            let m = MonitorFromRect(&r, MONITOR_DEFAULTTONULL);
            if !m.is_invalid() {
                let p = WINDOWPLACEMENT {
                    length: size_of::<WINDOWPLACEMENT>() as u32,
                    rcNormalPosition: r,
                    showCmd: SW_HIDE.0 as u32,
                    ..Default::default()
                };
                let _ = SetWindowPlacement(hwnd, &p);
                return if max { SW_SHOWMAXIMIZED } else { SW_SHOWNORMAL };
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
        let _ =
            SetWindowPos(hwnd, None, r.left + (rw - w) / 2, r.top + (rh - h) / 2, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::Shape;

    #[test]
    fn a_place_is_kept_as_it_was() {
        let r = RECT { left: -20, top: 5, right: 900, bottom: 700 };
        let p = Place { r, max: true, full: true, area: 921600.0 };
        assert_eq!(Place::read(&p.write()), Some(p));
        // As the first version wrote it.
        assert_eq!(Place::read("10 20 800 600 1").map(|p| (p.max, p.full, p.area)), Some((true, false, 0.0)));
        assert_eq!(Place::read(""), None);
        assert_eq!(Place::read("0 0 10 10 0"), None);
    }

    #[test]
    fn one_large_file_does_not_change_the_size_that_was_chosen() {
        let of = |w, area| Place { r: RECT { left: 0, top: 0, right: w, bottom: 400 }, area, ..Default::default() };
        let (small, large) = (640.0 * 480.0, 3840.0 * 2160.0);
        assert!(much_larger(large, small) && !much_larger(large, 1920.0 * 1080.0) && !much_larger(large, 0.0));
        assert_eq!(of(500, small).after(of(1300, large), false, true), of(500, small));
        assert_eq!(of(500, small).after(of(1300, large), true, true), of(1300, large));
        // What was watched at that size and not changed was fine too.
        assert_eq!(of(500, small).after(of(510, small * 2.0), false, false), of(510, small * 2.0));
    }

    #[test]
    fn a_window_takes_the_shape_of_the_picture() {
        let (own, most) = ((1200.0, 800.0), (1800.0, 950.0));
        let of = |w, h, grows| inside_for(Shape { w, h, grows }, own, most, 1.0);
        // The same shape as the window, and larger than it.
        assert_eq!(of(6000.0, 4000.0, false), (1200, 800));
        // A tall one gets the height there is.
        assert_eq!(of(3000.0, 4000.0, false), (713, 950));
        // A small picture is not blown up, but a small video is.
        assert_eq!(of(600.0, 400.0, false), (600, 400));
        assert_eq!(of(600.0, 400.0, true), (1200, 800));
        // There is always room for the buttons.
        assert_eq!(of(16.0, 16.0, false), (420, 300));
        assert_eq!(of(70000.0, 10.0, false), (1800, 300));
    }
}
