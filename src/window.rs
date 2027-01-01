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

/// It lies over all other windows.
pub fn on_top(hwnd: HWND) -> bool {
    unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0 }
}

fn fills_screen(hwnd: HWND) -> bool {
    unsafe {
        let frame = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & WS_THICKFRAME.0 != 0;
        IsZoomed(hwnd).as_bool() || !frame
    }
}

/// Over all others, but only while there is room beside it. Over the whole screen nobody would get to anything else.
pub fn stay_on_top(hwnd: HWND, on: bool) {
    unsafe {
        let on = on && !fills_screen(hwnd);
        if on_top(hwnd) != on && !IsIconic(hwnd).as_bool() {
            let to = if on { HWND_TOPMOST } else { HWND_NOTOPMOST };
            let _ = SetWindowPos(hwnd, Some(to), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}

/// Windows lets a window grow and fade when it comes, goes, or fills the screen. Without that it is there at once.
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

/// How large the inside is when nobody has chosen a size: as large as the picture is, as long as the screen has room.
pub fn natural(shape: crate::view::Shape, screen: (f32, f32), s: f32) -> (i32, i32) {
    let (w, h) = (shape.w.max(1.0), shape.h.max(1.0));
    let fits = |part: f32| (screen.0 * part / w).min(screen.1 * part / h);
    // A tiny video would be hard to watch.
    let k = if shape.grows { fits(0.45).max(1.0) } else { 1.0 };
    let k = k.min(fits(0.8));
    ((w * k).round().max(LEAST.0 * s) as i32, (h * k).round().max(LEAST.1 * s) as i32)
}

/// How large a window is made.
pub enum Size {
    /// Like the picture, with about as much room as in a window that somebody made this large.
    Like(crate::view::Shape, RECT),
    Natural(crate::view::Shape),
    /// This large on the outside.
    Chosen(RECT),
    /// In units of the design, for a file that has no size of its own.
    Usual((f32, f32)),
}

/// Makes the window this large around the middle of `around`. Says where it is now.
pub fn fit(hwnd: HWND, size: Size, around: RECT) -> RECT {
    let now = outer(hwnd);
    let (cw, ch) = client(hwnd);
    let edge = (now.right - now.left - cw as i32, now.bottom - now.top - ch as i32);
    unsafe {
        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromRect(&around, MONITOR_DEFAULTTONEAREST), &mut m);
        let r = m.rcWork;
        let screen = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
        let s = scale(hwnd);
        let (w, h) = match size {
            Size::Like(shape, own) => {
                let inside = ((own.right - own.left - edge.0) as f32, (own.bottom - own.top - edge.1) as f32);
                let (w, h) = inside_for(shape, inside, (screen.0 * 0.94, screen.1 * 0.94), s);
                (w + edge.0, h + edge.1)
            }
            Size::Natural(shape) => {
                let (w, h) = natural(shape, screen, s);
                (w + edge.0, h + edge.1)
            }
            Size::Chosen(own) => (own.right - own.left, own.bottom - own.top),
            Size::Usual((w, h)) => ((w * s).min(screen.0 * 0.9) as i32, (h * s).min(screen.1 * 0.88) as i32),
        };
        let x = ((around.left + around.right - w) / 2).min(r.right - w).max(r.left - edge.0 / 2);
        let y = ((around.top + around.bottom - h) / 2).min(r.bottom - h).max(r.top);
        let to = RECT { left: x, top: y, right: x + w, bottom: y + h };
        if to != now {
            let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
        }
    }
    outer(hwnd)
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

    /// Where it is when it is neither maximized nor full.
    pub fn placement(&self, hwnd: HWND) -> Place {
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
        Place { r, max, full: self.on.get(), area: 0.0 }
    }
}

/// How a window for one kind of file was left. `r` is empty when nobody ever chose its size.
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
        let r = if w > 200 && h > 150 { r } else { RECT::default() };
        Some(Place { r, max: how & 1 == 1, full: how & 2 == 2, area })
    }

    pub fn write(&self) -> String {
        let r = self.r;
        let how = self.max as u8 + 2 * self.full as u8;
        format!("{} {} {} {} {how} {}", r.left, r.top, r.right - r.left, r.bottom - r.top, self.area)
    }

    /// The size that was chosen, if it says something about a picture this large. One that is much larger or much
    /// smaller gets its own.
    pub fn chosen(&self, area: f32) -> Option<RECT> {
        let near = self.area <= 0.0 || area <= 0.0 || (area < self.area * 4.1 && self.area < area * 4.1);
        (near && self.r.right > self.r.left).then_some(self.r)
    }
}

/// Puts it where it was. If that screen is gone, in the middle of the one with the pointer.
pub fn put_back(hwnd: HWND, saved: Option<Place>) -> SHOW_WINDOW_CMD {
    unsafe {
        let max = saved.is_some_and(|p| p.max);
        if let Some(r) = saved.and_then(|p| p.chosen(0.0)) {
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
        if max { SW_SHOWMAXIMIZED } else { SW_SHOWNORMAL }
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
            Across => IDC_SIZEWE,
            Down => IDC_SIZENS,
            Falling => IDC_SIZENWSE,
            Rising => IDC_SIZENESW,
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

/// Is another OddViewer open, in a program of its own?
pub fn others() -> bool {
    let mut last = None;
    while let Ok(w) = unsafe { FindWindowExW(None, last, crate::app::CLASS, None) } {
        let mut of = 0;
        unsafe { GetWindowThreadProcessId(w, Some(&mut of)) };
        if of != std::process::id() && unsafe { IsWindowVisible(w) }.as_bool() {
            return true;
        }
        last = Some(w);
    }
    false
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
        assert_eq!(Place::read("0 0 0 0 1").map(|p| (p.max, p.chosen(5.0))), Some((true, None)));
    }

    #[test]
    fn a_chosen_size_is_for_pictures_about_as_large() {
        let r = RECT { left: 0, top: 0, right: 500, bottom: 400 };
        let p = Place { r, area: 1920.0 * 1080.0, ..Default::default() };
        assert_eq!(p.chosen(1280.0 * 720.0), Some(r));
        assert_eq!(p.chosen(3840.0 * 2160.0), Some(r));
        assert_eq!((p.chosen(320.0 * 240.0), p.chosen(8000.0 * 6000.0)), (None, None));
        assert_eq!(Place { area: 0.0, ..p }.chosen(9.0), Some(r));
    }

    #[test]
    fn a_window_is_as_large_as_what_is_in_it() {
        let of = |w, h, grows| natural(Shape { w, h, grows }, (2560.0, 1440.0), 1.0);
        assert_eq!(of(1280.0, 720.0, true), (1280, 720));
        assert_eq!(of(800.0, 600.0, false), (800, 600));
        // Never over the edges of the screen, and a tall one neither.
        assert_eq!(of(3840.0, 2160.0, true), (2048, 1152));
        assert_eq!(of(3000.0, 4000.0, false), (864, 1152));
        // A tiny video is made larger, and a tiny picture is not.
        assert_eq!(of(320.0, 180.0, true), (1152, 648));
        assert_eq!(of(32.0, 32.0, false), (420, 300));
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
