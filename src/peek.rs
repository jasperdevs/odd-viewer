//! A press of Space in the Explorer shows the chosen file. Off until somebody turns it on.
//!
//! A small OddViewer without a window waits for it. It listens to the keys only while the Explorer or the desktop is
//! in front, so it never sees what is typed anywhere else.

use std::cell::RefCell;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

pub const SETTING: &str = "space-preview";
/// Starts the one that waits.
const WAIT: &str = "--explorer";
/// Opens a file the way it is opened from there.
pub const SHOW: &str = "--preview";
const LOOK: u32 = WM_APP + 1;

/// Tests have settings of their own, and must not end the real one.
fn is_test() -> bool {
    cfg!(test) || std::env::var_os("ODDVIEWER_DATA").is_some()
}

fn name() -> HSTRING {
    HSTRING::from(if is_test() { "Local\\OddViewer.Explorer.Test" } else { "Local\\OddViewer.Explorer" })
}

/// Turns it on or off, now and for the next start of Windows.
pub fn set(on: bool) {
    if is_test() {
        return;
    }
    crate::register::start_with_windows(on.then_some(WAIT));
    if on { start() } else { stop() }
}

/// A second one ends by itself.
pub fn start() {
    let Ok(exe) = std::env::current_exe() else { return };
    let mut c = Command::new(exe);
    c.arg(WAIT).creation_flags(CREATE_NO_WINDOW.0);
    let _ = c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
}

pub fn stop() {
    unsafe {
        if let Ok(e) = OpenEventW(EVENT_MODIFY_STATE, false, &name()) {
            let _ = SetEvent(e);
            let _ = CloseHandle(e);
        }
    }
}

struct Waits {
    thread: u32,
    keys: Option<HHOOK>,
    /// Space was taken and is still held down.
    held: bool,
    /// When something else was typed. In the Explorer that looks for a name, and names have spaces.
    typed: Option<Instant>,
    shown: Option<(Child, PathBuf)>,
}

thread_local! {
    static WAITS: RefCell<Option<Waits>> = const { RefCell::new(None) };
}

fn with<T>(what: impl FnOnce(&mut Waits) -> T) -> Option<T> {
    WAITS.with(|w| w.try_borrow_mut().ok()?.as_mut().map(what))
}

pub fn called() -> Option<i32> {
    if std::env::args_os().nth(1).is_none_or(|a| a != WAIT) {
        return None;
    }
    Some(wait().is_err() as i32)
}

fn wait() -> Result<()> {
    unsafe {
        let end = CreateEventW(None, true, false, &name())?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return Ok(());
        }
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let w = Waits { thread: GetCurrentThreadId(), keys: None, held: false, typed: None, shown: None };
        WAITS.with(|all| *all.borrow_mut() = Some(w));
        let front = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(front_changed),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        );
        listen(is_explorer(GetForegroundWindow()));
        loop {
            let why = MsgWaitForMultipleObjects(Some(&[end]), false, INFINITE, QS_ALLINPUT);
            if why != WAIT_EVENT(WAIT_OBJECT_0.0 + 1) {
                break;
            }
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                if m.message == LOOK {
                    look();
                } else {
                    DispatchMessageW(&m);
                }
            }
        }
        listen(false);
        let _ = UnhookWinEvent(front);
        let _ = CloseHandle(end);
        Ok(())
    }
}

fn class_of(w: HWND) -> String {
    let mut b = [0u16; 64];
    let n = unsafe { GetClassNameW(w, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

fn is_explorer(w: HWND) -> bool {
    matches!(class_of(w).as_str(), "CabinetWClass" | "ExploreWClass" | "Progman" | "WorkerW")
}

/// The files themselves, and not the box for a new name, the search, the address, or the folders at the left.
fn is_list(class: &str) -> bool {
    matches!(class, "DirectUIHWND" | "SysListView32")
}

fn focus() -> HWND {
    let mut i = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    unsafe {
        let _ = GetGUIThreadInfo(GetWindowThreadProcessId(GetForegroundWindow(), None), &mut i);
    }
    i.hwndFocus
}

fn listen(on: bool) {
    with(|w| unsafe {
        if on && w.keys.is_none() {
            w.typed = None;
            w.keys = SetWindowsHookExW(WH_KEYBOARD_LL, Some(key), None, 0).ok();
        } else if !on && let Some(k) = w.keys.take() {
            let _ = UnhookWindowsHookEx(k);
            w.held = false;
        }
    });
}

unsafe extern "system" fn front_changed(_: HWINEVENTHOOK, _: u32, w: HWND, _: i32, _: i32, _: u32, _: u32) {
    // While Space is still down its repeats would go to the window that has just come, and close it.
    if is_explorer(w) {
        listen(true);
    } else if with(|w| w.held) == Some(false) {
        listen(false);
    }
}

/// Whether this Space asks for the file. `typed` is how long ago a letter was pressed.
fn asks(front: bool, focus: &str, with_others: bool, typed: Option<Duration>) -> bool {
    front && is_list(focus) && !with_others && typed.is_none_or(|t| t > Duration::from_millis(1000))
}

/// Windows waits for this with every key, so it only looks and leaves the work for later.
unsafe extern "system" fn key(code: i32, what: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let k = &*(l.0 as *const KBDLLHOOKSTRUCT);
        let down = matches!(what.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
        if k.vkCode == VK_SPACE.0 as u32 {
            let front = is_explorer(GetForegroundWindow());
            let others = [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN];
            let taken = with(|w| {
                if w.held {
                    // Held down it comes again and again. Only the first one counts.
                    w.held = down;
                    return true;
                }
                let others = others.iter().any(|k| GetAsyncKeyState(k.0 as i32) < 0);
                if down && asks(front, &class_of(focus()), others, w.typed.map(|t| t.elapsed())) {
                    w.held = PostThreadMessageW(w.thread, LOOK, WPARAM(0), LPARAM(0)).is_ok();
                    return w.held;
                }
                if down && w.typed.is_some() {
                    w.typed = Some(Instant::now());
                }
                false
            });
            if !down && !front {
                listen(false);
            }
            if taken == Some(true) {
                return LRESULT(1);
            }
        } else if down && (0x30..=0x5a).contains(&k.vkCode) {
            with(|w| w.typed = Some(Instant::now()));
        }
    }
    CallNextHookEx(None, code, what, l)
}

fn look() {
    let Some(path) = chosen(focus()) else { return };
    let old = with(|w| w.shown.take()).flatten();
    if let Some((mut c, p)) = old
        && c.try_wait().is_ok_and(|e| e.is_none())
    {
        close(c.id());
        if p == path {
            return;
        }
    }
    let Ok(exe) = std::env::current_exe() else { return };
    unsafe {
        // Only who had the last key may bring a window to the front. This key does nothing.
        let k = |up| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0xe8), dwFlags: KEYBD_EVENT_FLAGS(up), ..Default::default() },
            },
        };
        SendInput(&[k(0), k(KEYEVENTF_KEYUP.0)], size_of::<INPUT>() as i32);
    }
    if let Ok(c) = Command::new(exe).arg(SHOW).arg(&path).spawn() {
        unsafe {
            let _ = AllowSetForegroundWindow(c.id());
        }
        with(|w| w.shown = Some((c, path)));
    }
}

/// Asks the windows of that program to close. What is not saved is asked for as always.
fn close(pid: u32) {
    let mut last = None;
    while let Ok(w) = unsafe { FindWindowExW(None, last, crate::app::CLASS, None) } {
        let mut own = 0;
        unsafe {
            GetWindowThreadProcessId(w, Some(&mut own));
            if own == pid {
                let _ = PostMessageW(Some(w), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
        last = Some(w);
    }
}

/// The first chosen file in the list that has the focus.
fn chosen(focus: HWND) -> Option<PathBuf> {
    unsafe {
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok()?;
        let each = (0..windows.Count().unwrap_or(0)).filter_map(|i| windows.Item(&VARIANT::from(i)).ok());
        let (none, mut hwnd) = (VARIANT::default(), 0);
        let desktop = windows.FindWindowSW(&none, &none, SWC_DESKTOP, &mut hwnd, SWFO_NEEDDISPATCH).ok();
        for one in each.chain(desktop) {
            let found = (|| {
                let provider: IServiceProvider = one.cast().ok()?;
                let browser: IShellBrowser = provider.QueryService(&SID_STopLevelBrowser).ok()?;
                let view = browser.QueryActiveShellView().ok()?;
                // Each tab has a list of its own, and only one of them has the focus.
                IsChild(view.GetWindow().ok()?, focus).as_bool().then_some(view)
            })();
            if let Some(v) = found {
                return first(&v.cast().ok()?);
            }
        }
        None
    }
}

unsafe fn first(view: &IFolderView) -> Option<PathBuf> {
    let items: IShellItemArray = view.Items(SVGIO_SELECTION).ok()?;
    let text = items.GetItemAt(0).ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
    let p = PathBuf::from(text.to_hstring().to_os_string());
    CoTaskMemFree(Some(text.0 as *const _));
    p.exists().then_some(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_lone_space_over_files() {
        let ms = |n| Some(Duration::from_millis(n));
        assert!(asks(true, "DirectUIHWND", false, None));
        assert!(asks(true, "SysListView32", false, ms(1500)));
        // Another window, a new name, the search, a shortcut, and a name that is being typed.
        assert!(!asks(false, "DirectUIHWND", false, None));
        assert!(!asks(true, "Edit", false, None));
        assert!(!asks(true, "Windows.UI.Input.InputSite.WindowClass", false, None));
        assert!(!asks(true, "DirectUIHWND", true, None));
        assert!(!asks(true, "DirectUIHWND", false, ms(300)));
    }

    /// Reads what is chosen in the windows that are open now, and changes nothing.
    #[test]
    #[ignore = "needs an open window of the Explorer"]
    fn reads_the_open_windows() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).unwrap();
            let (none, mut hwnd) = (VARIANT::default(), 0);
            let desktop = windows.FindWindowSW(&none, &none, SWC_DESKTOP, &mut hwnd, SWFO_NEEDDISPATCH).ok();
            let each = (0..windows.Count().unwrap()).filter_map(|i| windows.Item(&VARIANT::from(i)).ok());
            for one in each.chain(desktop) {
                let provider: IServiceProvider = one.cast().unwrap();
                let browser: IShellBrowser = provider.QueryService(&SID_STopLevelBrowser).unwrap();
                let view = browser.QueryActiveShellView().unwrap();
                let list = view.GetWindow().unwrap();
                let inner = GetWindow(list, GW_CHILD).unwrap_or_default();
                let found = chosen(inner);
                println!("{} > {}: something chosen: {}", class_of(list), class_of(inner), found.is_some());
                assert!(is_list(&class_of(inner)));
            }
        }
    }
}
