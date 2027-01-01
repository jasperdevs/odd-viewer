//! One window with one file. Everything slow happens on other threads, which hand in what they made with `post`.

use crate::files::{self, Kind};
use crate::gfx::*;
use crate::mpv::Player;
use crate::picture::store::{State, Store};
use crate::picture::{decode, store};
use crate::settings::Settings;
use crate::tabs::{self, TabCmd};
use crate::theme::*;
use crate::ui::*;
use crate::view::*;
use crate::views::{self, picture::PictureView, video::VideoView};
use crate::window::{self, BUTTON, Full, TITLE_BAR};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicI32, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::*;
use windows::Win32::System::Power::*;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

pub const CLASS: PCWSTR = w!("OddViewerWindow");
const WAKE: u32 = WM_APP + 1;

type Job = Box<dyn FnOnce(&mut App) + Send>;
static WINDOW: AtomicIsize = AtomicIsize::new(0);
static JOBS: Mutex<VecDeque<Job>> = Mutex::new(VecDeque::new());

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Is this a run that nobody sees?
pub fn is_test() -> bool {
    std::env::args_os().nth(1).is_some_and(|a| a == "--test")
}

/// Draw again soon. Can be called from everywhere.
pub fn wake() {
    let w = WINDOW.load(Ordering::SeqCst);
    if w != 0 {
        unsafe {
            let _ = PostMessageW(Some(HWND(w as *mut _)), WAKE, WPARAM(0), LPARAM(0));
        }
    }
}

/// Hands something in to be done on the thread of the window.
pub fn post(job: impl FnOnce(&mut App) + Send + 'static) {
    JOBS.lock().unwrap().push_back(Box::new(job));
    wake();
}

/// Ends the program as if the window had been closed.
pub fn close_all() {
    let hwnd = HWND(WINDOW.load(Ordering::SeqCst) as *mut _);
    unsafe {
        let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
}

/// How much of the parts for captions is there, in percent, while they are fetched.
static GETTING: Mutex<Option<u64>> = Mutex::new(None);

static CHECKING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

static OUTSIDE: Mutex<VecDeque<Box<dyn FnOnce() + Send>>> = Mutex::new(VecDeque::new());

/// Runs on the thread of the window, but while nothing of it is in use. For dialogs of Windows, which turn messages.
pub fn post_outside(job: impl FnOnce() + Send + 'static) {
    OUTSIDE.lock().unwrap().push_back(Box::new(job));
    wake();
}

pub fn beside_program(name: &str) -> PathBuf {
    let exe = std::env::current_exe().unwrap_or_default();
    let p = exe.with_file_name(name);
    if p.exists() {
        return p;
    }
    // The command for the terminal is in a folder of its own, one further in.
    let up = exe.parent().and_then(|a| a.parent()).map(|a| a.join(name)).filter(|p| p.exists());
    if exe.parent().is_some_and(|a| a.ends_with("command"))
        && let Some(p) = up
    {
        return p;
    }
    // While developing they are in the folder of the source.
    exe.ancestors().map(|a| a.join("libs").join(name)).find(|p| p.exists()).unwrap_or(p)
}

pub struct Menu {
    pub items: Vec<Item>,
    pub at: Rect,
    pub chosen: usize,
    pub since: Instant,
    pub scroll: f32,
}

impl Menu {
    pub fn new(items: Vec<Item>, at: Rect) -> Menu {
        Menu { items, at, chosen: usize::MAX, since: Instant::now(), scroll: 0.0 }
    }

    /// What a key does in it. True for the one that chooses.
    pub fn key(&mut self, k: VIRTUAL_KEY) -> bool {
        let n = self.items.len();
        let d = match k {
            VK_DOWN | VK_TAB => 1,
            VK_UP => n - 1,
            _ => return matches!(k, VK_RETURN | VK_SPACE),
        };
        for _ in 0..n {
            self.chosen = if self.chosen >= n { if d == 1 { 0 } else { n - 1 } } else { (self.chosen + d) % n };
            if self.items[self.chosen].cmd != Cmd::Nothing {
                break;
            }
        }
        false
    }
}

pub type Then = Box<dyn FnOnce(&mut App)>;

pub struct Question {
    title: String,
    pub text: String,
    button: &'static str,
    cmd: Cmd,
    /// Another way out, before Cancel. With it, the first one harms nothing.
    other: Option<(&'static str, Cmd)>,
    /// The file it is about, whatever is opened while it asks.
    pub path: PathBuf,
    /// Something to write into it. Then the text is what was wrong with it.
    pub field: Option<Field>,
}

impl Question {
    pub fn with_field(title: &str, button: &'static str, cmd: Cmd, field: Field, path: PathBuf) -> Question {
        Question { title: title.into(), text: String::new(), button, cmd, other: None, path, field: Some(field) }
    }
}

/// Where you come back to: the list stands there as you left it.
pub struct Before {
    path: PathBuf,
    list: Vec<PathBuf>,
    kind: Kind,
    pub view: Option<Box<dyn View>>,
}

pub struct App {
    pub hwnd: HWND,
    g: Rc<Gfx>,
    /// Only for a moment there is none: when the graphics card was changed.
    surface: Option<Surface>,
    /// What drew before. It stays a moment under or over the new one, so that nothing blinks.
    old: Option<(Surface, Rc<Gfx>, Instant)>,
    /// The picture of the player, which it owns itself.
    film: isize,
    pub ui: Ui,
    pub t: Theme,
    pub s: Settings,
    pub view: Option<Box<dyn View>>,
    pub path: Option<PathBuf>,
    pub kind: Kind,
    /// Which wish to open something is the newest. What older ones still bring is thrown away.
    pub turn: u64,
    /// The file is still being read; what is on the screen is the one before.
    pub pending: Option<Instant>,
    pub list: Vec<PathBuf>,
    pub list_folder: Option<PathBuf>,
    direction: i32,
    pub back: Vec<Before>,
    /// The other files that are open, and the place of this one between them.
    pub tabs: Vec<crate::tabs::Tab>,
    pub tab: usize,
    pub tab_key: u64,
    /// Tabs that were closed, the last one at the end.
    pub closed: Vec<PathBuf>,
    /// The comic whose pages are shown.
    pub book: Option<(PathBuf, Vec<PathBuf>)>,
    pub store: Arc<Store>,
    player: Option<Rc<Player>>,
    pub full: Full,
    pub menu: Option<Menu>,
    pub question: Option<Question>,
    /// What was about to happen when it asked whether to save.
    pub leaving: Option<Then>,
    /// The first half of a letter that Windows sends in two.
    half: u16,
    note: Option<(String, Instant)>,
    info: bool,
    disk_facts: Option<(PathBuf, u64, Option<std::time::SystemTime>)>,
    slides: Option<Instant>,
    last_mouse: Instant,
    last_paint: Instant,
    pub dirty: bool,
    next: Option<Instant>,
    clicks: (Instant, i32, i32, u32),
    pub pressed: bool,
    drag_out: Option<(i32, i32)>,
    tracking: bool,
    size: (u32, u32),
    shown: bool,
    active: bool,
    awake: bool,
    pub changed: Option<(PathBuf, std::time::SystemTime)>,
    pub last_check: Instant,
    pub test: Option<crate::testing::Test>,
    pub started: Instant,
    bad_paints: u32,
    pub folder_changed: Option<std::time::SystemTime>,
    /// Where the view stood before the same file is opened again.
    pub spot: Option<(f64, f64)>,
    /// Where you read, while the same file is opened in another way. And what is done as soon as it is there.
    pub here: Option<crate::view::Here>,
    pub then: Option<Cmd>,
    /// The text was opened from the finished page, and Esc leads back there.
    pub from_page: bool,
    /// Another program was clicked. A moment later it is known which one.
    away: Option<Instant>,
    dragged: Option<Instant>,
    /// Since when the space bar is down on a video.
    space: Option<Instant>,
    pub how: views::As,
    /// The turn that the small picture inside a photo was shown for.
    quick_turn: u64,
    /// Small steps of a touchpad, until they are as much as one of a wheel.
    wheel_sum: f32,
    pub first_picture: Option<Duration>,
    pub paint_times: Vec<f32>,
    /// How often it was drawn because something changed, and not only for the test.
    pub needed: usize,
    drawn_at: Instant,
    /// The longest time in ms from one drawing to the next.
    pub pause: f32,
    /// What is behind the window shines through where nothing is drawn.
    glass: bool,
    /// Known before there was a player.
    video_size: Option<(PathBuf, (f32, f32))>,
    video_first: Option<(PathBuf, crate::preview::Shot)>,
    /// The window still has to take the shape of what it shows.
    shape_due: bool,
    /// Where a window for this kind of file was the last time, and the name it is kept under.
    place: Option<window::Place>,
    room: &'static str,
    /// Where it was put, and the area of the picture it was made for. Another size now means that somebody chose it.
    set: Option<(RECT, f32)>,
    shape: Option<Shape>,
    /// A key is held down: the window keeps still until it is let go.
    held: bool,
    was_max: bool,
    /// Where the mouse was last on the frame.
    frame_mouse: (i32, i32),
    /// The window was made larger for the gallery, and takes the shape of the next picture again.
    pub from_gallery: bool,
    /// It was made larger for it.
    grown: bool,
    /// Space in the Explorer has opened it, so Space closes it and the arrows go to the next file of any kind.
    pub peek: bool,
    /// Somebody has clicked or written in it, so in a text the keys are for writing again.
    pub touched: bool,
    /// The songs of the folder, mixed.
    pub any_order: Vec<PathBuf>,
    pub over_since: Option<Instant>,
}

/// The window can have the right shape before the player knows it.
fn ask_video_size(path: &Path) {
    let path = path.to_owned();
    std::thread::spawn(move || {
        let Some(size) = files::video_size(&path) else { return };
        post(move |a| {
            if a.path.as_ref() != Some(&path) {
                return;
            }
            match a.view.as_mut().and_then(|v| v.as_any().downcast_mut::<VideoView>()) {
                Some(v) => v.guess = Some(size),
                None => a.video_size = Some((path, size)),
            }
        });
    });
}

/// From where to where the title bar has something to click, in points of the window.
pub static TITLE_FREE: (AtomicI32, AtomicI32) = (AtomicI32::new(0), AtomicI32::new(0));

/// Gives the file to a window that is already open. As a tab only to one that shows something of that kind.
pub fn hand_over(path: &Path, tab: bool) -> bool {
    let mut last = None;
    while let Ok(w) = unsafe { FindWindowExW(None, last, CLASS, None) } {
        if give(w, path, tab) {
            return true;
        }
        if !tab {
            break;
        }
        last = Some(w);
    }
    false
}

fn give(w: HWND, path: &Path, tab: bool) -> bool {
    unsafe {
        let path = std::path::absolute(path).unwrap_or(path.to_owned());
        let wide: Vec<u16> = files::wide(&path).into_iter().filter(|c| *c != 0).collect();
        let c =
            COPYDATASTRUCT { dwData: 1 + tab as usize, cbData: wide.len() as u32 * 2, lpData: wide.as_ptr() as *mut _ };
        let mut pid = 0;
        GetWindowThreadProcessId(w, Some(&mut pid));
        let _ = AllowSetForegroundWindow(pid);
        let mut done = 0;
        let c = LPARAM(&c as *const _ as isize);
        SendMessageTimeoutW(w, WM_COPYDATA, WPARAM(0), c, SMTO_ABORTIFHUNG, 2000, Some(&mut done));
        if done == 1 {
            if IsIconic(w).as_bool() {
                let _ = ShowWindow(w, SW_RESTORE);
            }
            let _ = SetForegroundWindow(w);
        }
        done == 1
    }
}

fn hurry(yes: bool) {
    use windows::Win32::System::Threading::*;
    let how = if yes { HIGH_PRIORITY_CLASS } else { NORMAL_PRIORITY_CLASS };
    unsafe {
        let _ = SetPriorityClass(GetCurrentProcess(), how);
    }
}

pub fn run(paths: Vec<PathBuf>, test: Option<PathBuf>, settings: bool, peek: bool, started: Instant) -> Result<()> {
    // Somebody waits for it, whatever else the PC is doing. Once it is there it is like all others again.
    hurry(true);
    let card = Gfx::begin();
    crate::testing::seen("");
    unsafe {
        let _ = OleInitialize(None);
        let s = Settings::load();
        crate::testing::step("settings", started);
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get() / 2).clamp(2, 6);
        let store = Store::new(threads, |p| {
            let p = p.to_owned();
            post(move |a| a.picture_ready(&p));
        });
        std::thread::spawn(|| crate::archive::tidy(false));
        // The file is read while Windows still makes the window.
        let paths: Vec<PathBuf> = paths.into_iter().map(|p| std::path::absolute(&p).unwrap_or(p)).collect();
        let path = paths.first().cloned();
        let early = path.as_deref().and_then(files::kind_by_name);
        // Without the colors of the screen no picture can be read right, and asking for them takes a while.
        let (first, all) = (path.clone().filter(|_| early == Some(Kind::Picture)), store.clone());
        std::thread::spawn(move || {
            decode::set_screen_profile(window::screen_profile(HWND::default()));
            if let Some(p) = first {
                all.want(vec![p]);
            }
        });
        if matches!(early, Some(Kind::Video | Kind::Audio)) {
            std::thread::spawn(crate::mpv::lib);
            path.as_deref().filter(|_| early == Some(Kind::Video)).inspect(|p| ask_video_size(p));
            if let Some(p) = path.clone().filter(|_| early == Some(Kind::Video)) {
                let at = if s.yes("remember") { s.place_of(&p) } else { 0.0 };
                std::thread::spawn(move || {
                    crate::preview::first(&p.clone(), at, move |shot| {
                        crate::testing::seen("first picture");
                        post(move |a| {
                            a.dirty = true;
                            match a.view.as_mut().and_then(|v| v.as_any().downcast_mut::<VideoView>()) {
                                Some(v) if a.path.as_ref() == Some(&p) => v.first_picture(shot),
                                // It can be quicker than the window.
                                _ => a.video_first = Some((p, shot)),
                            }
                        });
                    });
                });
            }
        }
        crate::testing::step("file asked", started);
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(proc),
            hInstance: instance,
            hIcon: LoadIconW(Some(instance), PCWSTR(std::ptr::dangling::<u16>())).unwrap_or_default(),
            lpszClassName: CLASS,
            ..Default::default()
        };
        RegisterClassExW(&class);
        let hwnd = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP
                | WS_EX_ACCEPTFILES
                | if s.yes("on-top") { WS_EX_TOPMOST } else { WINDOW_EX_STYLE(0) },
            CLASS,
            w!("OddViewer"),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            1000,
            700,
            None,
            None,
            Some(instance),
            None,
        )?;
        crate::testing::step("window made", started);
        // Each kind of file has its own size, and comes back as it was left: large, full, or neither.
        let room = room_of(early);
        let place = window::Place::read(s.text(room));
        let show = window::put_back(hwnd, place);
        let full = window::Full::new();
        if path.is_some() && place.is_some_and(|p| p.full) {
            full.set(hwnd, true);
        }
        let show = if full.on.get() { SW_SHOWNORMAL } else { show };
        let t = Theme::load(s.text("theme"));
        window::moves_softly(hwnd, s.yes("animations") && animations_wanted());
        let glass = window::dress(hwnd, t.dark, s.yes("glass") && !t.contrast);
        let (w, h) = window::client(hwnd);
        crate::testing::step("window dressed", started);
        // Only now, because Windows makes the window while the other thread gets ready to draw.
        let Over(g) = card.join().map_err(|_| Error::from(E_FAIL))??;
        let g = Rc::new(g);
        crate::testing::step("graphics", started);
        let surface = Surface::new(&g, hwnd, w, h, true)?;
        crate::testing::step("surface", started);
        let mut ui = Ui::new();
        ui.animate = s.yes("animations") && animations_wanted();
        let app = App {
            hwnd,
            g,
            surface: Some(surface),
            old: None,
            film: 0,
            ui,
            t,
            s,
            view: None,
            path: None,
            kind: Kind::Other,
            turn: 0,
            pending: None,
            list: vec![],
            list_folder: None,
            direction: 1,
            back: vec![],
            tabs: vec![],
            tab: 0,
            tab_key: 0,
            closed: vec![],
            book: None,
            store,
            player: None,
            full,
            menu: None,
            question: None,
            leaving: None,
            half: 0,
            note: None,
            info: false,
            disk_facts: None,
            slides: None,
            // It opens with nothing but the picture. The buttons come with the mouse.
            last_mouse: Instant::now() - Duration::from_secs(9),
            last_paint: Instant::now(),
            dirty: true,
            next: None,
            clicks: (Instant::now() - Duration::from_secs(9), 0, 0, 0),
            pressed: false,
            drag_out: None,
            tracking: false,
            size: (w, h),
            shown: false,
            active: true,
            awake: false,
            changed: None,
            bad_paints: 0,
            folder_changed: None,
            spot: None,
            here: None,
            then: None,
            from_page: false,
            away: None,
            dragged: None,
            space: None,
            how: views::As::Itself,
            quick_turn: 0,
            wheel_sum: 0.0,
            last_check: Instant::now(),
            test: test.map(|t| crate::testing::Test::new(&t)),
            started,
            first_picture: None,
            paint_times: vec![],
            needed: 0,
            drawn_at: Instant::now(),
            pause: 0.0,
            glass,
            video_size: None,
            video_first: None,
            shape_due: false,
            shape: None,
            held: false,
            frame_mouse: (0, 0),
            from_gallery: false,
            grown: false,
            peek,
            touched: false,
            any_order: vec![],
            over_since: None,
            was_max: show == SW_SHOWMAXIMIZED,
            place,
            room,
            set: None,
        };
        crate::testing::step("parts", started);
        APP.with(|a| *a.borrow_mut() = Some(app));
        WINDOW.store(hwnd.0 as isize, Ordering::SeqCst);
        with(|a| {
            if !paths.is_empty() {
                a.dropped(paths);
            }
            if settings {
                a.run(Cmd::Settings);
            }
        });
        if with(|a| a.path.is_none() && !settings && a.test.is_none() && !a.s.yes("welcomed")).unwrap_or(false) {
            let g = with(|a| a.g.clone()).unwrap();
            views::settings::welcome(g);
        }
        crate::testing::step("app", started);
        // No empty window: it comes with its first picture, or after a moment without it.
        let until = Instant::now() + Duration::from_millis(350);
        // A video comes with its first picture. Before that there would be only black.
        let film_until = Instant::now() + Duration::from_millis(1500);
        let formed = Cell::new(false);
        turn_messages(|a| {
            let unknown = a.view.as_mut().is_none_or(|v| {
                v.shape().is_some_and(|s| s.w == 0.0)
                    || v.as_any().downcast_mut::<VideoView>().is_some_and(|v| v.waits_for_cover())
            });
            let mut wait = (a.path.is_some() && unknown && Instant::now() < until) || views::settings::welcoming();
            let dark = a.kind == Kind::Video
                && Instant::now() < film_until
                && a.view.as_mut().is_some_and(|v| v.as_any().downcast_mut::<VideoView>().is_some_and(|v| v.is_dark()));
            if !wait && !a.shown && dark {
                // It already takes its size, so that the first picture is made for it.
                if !formed.replace(true) {
                    a.paint();
                }
                wait = true;
            }
            if !wait && !a.shown {
                a.shown = true;
                crate::testing::step("picture there", started);
                a.paint();
                crate::testing::step("painted", started);
                let _ = ShowWindow(a.hwnd, show);
                crate::testing::step("shown", started);
                std::thread::spawn(|| {
                    std::thread::sleep(Duration::from_millis(700));
                    hurry(false);
                });
                let _ = SetForegroundWindow(a.hwnd);
                a.next = Some(Instant::now());
                if let Some(e) = a.path.as_deref().map(files::ends_with).filter(|e| !e.is_empty()) {
                    std::thread::spawn(move || crate::register::look_again(&e));
                }
                // Only now, because the driver would hold up the first picture. It takes over when it is ready.
                std::thread::spawn(|| {
                    if let Ok(g) = Gfx::new(true).map(Over) {
                        post(move |a| {
                            let _ = a.move_to(g.take());
                            crate::testing::step("card draws", a.started);
                        });
                    }
                });
            }
            a.shown
        });
        WINDOW.store(0, Ordering::SeqCst);
        if let Some(app) = APP.with(|a| a.borrow_mut().take()) {
            drop(app);
        }
        crate::archive::finish();
        crate::archive::tidy(true);
        Ok(())
    }
}

/// Nothing when it is already at work, for example while a dialog of Windows is open.
fn with<T>(what: impl FnOnce(&mut App) -> T) -> Option<T> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(what)))
}

/// The setting that keeps the place of a window for this kind of file.
fn room_of(kind: Option<Kind>) -> &'static str {
    match kind {
        Some(Kind::Picture) => "size-picture",
        Some(Kind::Video) => "size-video",
        Some(Kind::Audio) => "size-sound",
        Some(_) => "size-page",
        None => "window",
    }
}

fn in_folder_window() -> bool {
    let mut b = [0u16; 32];
    let n = unsafe { GetClassNameW(GetForegroundWindow(), &mut b) } as usize;
    String::from_utf16_lossy(&b[..n]) == "CabinetWClass"
}

/// A button of the mouse is down, or was since the last time this was asked.
fn clicked() -> bool {
    [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].iter().fold(false, |c, b| c | unsafe { GetAsyncKeyState(b.0 as i32) != 0 })
}

fn turn_messages(ready: impl Fn(&mut App) -> bool) {
    unsafe {
        loop {
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                if m.message == WM_QUIT {
                    return;
                }
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
            loop {
                let job = OUTSIDE.lock().unwrap().pop_front();
                match job {
                    Some(j) => j(),
                    None => break,
                }
            }
            let wait = with(|a| {
                a.jobs();
                if !ready(a) {
                    return if views::settings::welcoming() { 100 } else { 5 };
                }
                a.tick();
                if a.dirty || a.next.is_some_and(|n| n <= Instant::now()) {
                    a.needed += a.dirty as usize;
                    a.surf().wait_turn();
                    a.paint();
                }
                match a.next {
                    _ if a.dirty => 0,
                    Some(n) => n.saturating_duration_since(Instant::now()).as_micros().div_ceil(1000) as u32,
                    None => 1000,
                }
            })
            .unwrap_or(50);
            let wait = wait.min(views::settings::tick());
            if wait > 0 {
                MsgWaitForMultipleObjectsEx(None, wait.min(1000), QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            }
        }
    }
}

extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let full = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & WS_THICKFRAME.0 == 0;
        match msg {
            WM_NCCALCSIZE if w.0 != 0 => return window::calc_size(hwnd, l, full),
            WM_NCHITTEST => {
                let r = window::hit(hwnd, l, full, 3, true);
                if r.0 == HTCAPTION as isize {
                    let mut p = POINT { x: l.0 as i16 as i32, y: 0 };
                    let _ = ScreenToClient(hwnd, &mut p);
                    if (TITLE_FREE.0.load(Ordering::Relaxed)..TITLE_FREE.1.load(Ordering::Relaxed)).contains(&p.x) {
                        return LRESULT(HTCLIENT as isize);
                    }
                }
                return r;
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_GETMINMAXINFO => {
                let s = window::scale(hwnd);
                (*(l.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: (360.0 * s) as i32, y: (240.0 * s) as i32 };
                return LRESULT(0);
            }
            WM_PAINT => {
                let _ = ValidateRect(Some(hwnd), None);
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                return LRESULT(0);
            }
            _ => {}
        }
        match with(|a| a.message(msg, w, l)).flatten() {
            Some(r) => r,
            None => DefWindowProcW(hwnd, msg, w, l),
        }
    }
}

pub fn point(l: LPARAM) -> (i32, i32) {
    (l.0 as i16 as i32, (l.0 >> 16) as i16 as i32)
}

impl App {
    fn message(&mut self, msg: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        let done = Some(LRESULT(0));
        unsafe {
            match msg {
                WAKE => self.dirty = true,
                WM_PAINT => {
                    self.dirty = true;
                    return done;
                }
                WM_SIZE => {
                    // Windows turns the messages itself while you pull at the edge.
                    let max = w.0 as u32 == SIZE_MAXIMIZED;
                    if w.0 as u32 != SIZE_MINIMIZED && self.shown {
                        self.shape_due |= std::mem::replace(&mut self.was_max, max) && !max;
                        self.jobs();
                        self.paint();
                    }
                    return done;
                }
                WM_DPICHANGED => {
                    let r = &*(l.0 as *const RECT);
                    let _ = SetWindowPos(
                        self.hwnd,
                        None,
                        r.left,
                        r.top,
                        r.right - r.left,
                        r.bottom - r.top,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                    self.dirty = true;
                    return done;
                }
                // While you hold the title bar, Windows turns the messages itself.
                WM_ENTERSIZEMOVE => {
                    SetTimer(Some(self.hwnd), 1, 15, None);
                }
                WM_EXITSIZEMOVE => {
                    let _ = KillTimer(Some(self.hwnd), 1);
                }
                WM_TIMER if w.0 == 1 => {
                    self.jobs();
                    if self.dirty || self.next.is_some_and(|n| n <= Instant::now()) {
                        self.paint();
                    }
                    return done;
                }
                WM_SIZING if !window::mods().shift => {
                    if let Some(s) = self.set.and_then(|_| self.fits()) {
                        window::keep_shape(self.hwnd, w.0 as u32, &mut *(l.0 as *mut RECT), s);
                        return Some(LRESULT(1));
                    }
                }
                WM_KEYUP | WM_KILLFOCUS => {
                    if std::mem::take(&mut self.held) {
                        self.dirty = true;
                    }
                    if msg == WM_KEYUP {
                        self.key_up(w.0 as u16);
                    } else {
                        self.space = None;
                        self.hold();
                    }
                    return None;
                }
                WM_SYSCHAR if w.0 == VK_RETURN.0 as usize => return done,
                WM_SETTINGCHANGE | WM_THEMECHANGED | WM_SYSCOLORCHANGE => self.restyle(),
                WM_ACTIVATE => {
                    self.active = w.0 as u16 != 0;
                    self.dirty = true;
                    self.away = (!self.active && clicked()).then(Instant::now);
                    if self.active {
                        // Changed from the terminal, or in another window.
                        if self.s.look_again() {
                            self.restyle();
                        }
                        self.last_check = Instant::now() - Duration::from_secs(9);
                    }
                }
                WM_MOUSEMOVE => {
                    if !self.tracking {
                        self.tracking = true;
                        let mut t = TRACKMOUSEEVENT {
                            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE,
                            hwndTrack: self.hwnd,
                            ..Default::default()
                        };
                        let _ = TrackMouseEvent(&mut t);
                    }
                    let (x, y) = point(l);
                    self.mouse_move(x, y);
                    return done;
                }
                WM_MOUSELEAVE => {
                    self.tracking = false;
                    self.ui.left();
                    self.mouse_gone();
                }
                WM_NCMOUSEMOVE => {
                    self.ui_at_frame(w);
                    if matches!(w.0 as u32, HTMINBUTTON | HTMAXBUTTON | HTCLOSE) {
                        return done;
                    }
                }
                WM_NCMOUSELEAVE => {
                    self.ui.left();
                    self.mouse_gone();
                }
                WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK if matches!(w.0 as u32, HTMINBUTTON | HTMAXBUTTON | HTCLOSE) => {
                    let (x, y) = self.ui_at_frame(w);
                    self.menu = None;
                    self.ui.press(x, y);
                    return done;
                }
                WM_NCLBUTTONUP if matches!(w.0 as u32, HTMINBUTTON | HTMAXBUTTON | HTCLOSE) => {
                    let (x, y) = self.ui_at_frame(w);
                    self.ui.release(x, y);
                    return done;
                }
                WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                    SetCapture(self.hwnd);
                    let (x, y) = point(l);
                    self.press(x, y);
                    return done;
                }
                WM_LBUTTONUP => {
                    let _ = ReleaseCapture();
                    let (x, y) = point(l);
                    self.release(x, y);
                    return done;
                }
                WM_CAPTURECHANGED => {
                    if self.pressed {
                        self.pressed = false;
                        if let Some(v) = &mut self.view {
                            v.release();
                        }
                    }
                    self.ui.cancel();
                }
                WM_RBUTTONUP => {
                    let (x, y) = point(l);
                    let s = self.scale();
                    self.ui.moved(x as f32 / s, y as f32 / s);
                    if let Some(i) = self.tab_at(x as f32 / s, y as f32 / s) {
                        self.run(Cmd::Tab(TabCmd::To(i)));
                    }
                    self.more(rect(x as f32 / s, y as f32 / s, 0.0, 0.0));
                    return done;
                }
                WM_MBUTTONDOWN => {
                    let ((x, y), s) = (point(l), self.scale());
                    if let Some(i) = self.tab_at(x as f32 / s, y as f32 / s) {
                        self.run(Cmd::Tab(TabCmd::CloseAt(i)));
                        return done;
                    }
                    self.run(Cmd::FullScreen);
                    return done;
                }
                WM_XBUTTONUP => {
                    let back = (w.0 >> 16) as u16 == 1;
                    // In a folder or an archive it leads out, like everywhere in Windows.
                    let inside = !self.back.is_empty() || matches!(self.kind, Kind::Folder | Kind::Archive);
                    self.run(if back && inside { Cmd::Back } else { Cmd::Step(if back { -1 } else { 1 }) });
                    return Some(LRESULT(1));
                }
                WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                    let (x, y) = point(l);
                    let mut p = POINT { x, y };
                    let _ = ScreenToClient(self.hwnd, &mut p);
                    let turn = (w.0 >> 16) as i16 as f32 / 120.0;
                    let across = msg == WM_MOUSEHWHEEL;
                    self.wheel(p.x, p.y, if across { -turn } else { 0.0 }, if across { 0.0 } else { turn });
                    return done;
                }
                WM_KEYDOWN | WM_SYSKEYDOWN => {
                    let again = l.0 >> 30 & 1 == 1;
                    self.held = again;
                    if self.key(w.0 as u16, window::mods(), again) {
                        return done;
                    }
                }
                WM_CHAR => {
                    let unit = w.0 as u16;
                    if (0xd800..0xdc00).contains(&unit) {
                        self.half = unit;
                        return done;
                    }
                    let both = [std::mem::take(&mut self.half), unit];
                    let both = if both[0] == 0 { &both[1..] } else { &both[..] };
                    if let Some(c) = char::decode_utf16(both.iter().copied()).next().and_then(|c| c.ok())
                        && !c.is_control()
                    {
                        if self.ui.in_field() {
                            self.ui.typed.push(Typed::Char(c));
                        } else if self.pending.is_none()
                            && let Some(v) = &mut self.view
                        {
                            v.typed(c);
                        }
                        self.dirty = true;
                    }
                    return done;
                }
                WM_SETCURSOR if l.0 as u16 as u32 == HTCLIENT => {
                    window::set_cursor(self.cursor());
                    return Some(LRESULT(1));
                }
                WM_DROPFILES => {
                    let d = HDROP(w.0 as *mut _);
                    let n = DragQueryFileW(d, u32::MAX, None);
                    let mut all = vec![];
                    for i in 0..n {
                        let mut b = vec![0u16; DragQueryFileW(d, i, None) as usize + 1];
                        DragQueryFileW(d, i, Some(&mut b));
                        b.pop();
                        all.push(PathBuf::from(String::from_utf16_lossy(&b)));
                    }
                    DragFinish(d);
                    self.dropped(all);
                    return done;
                }
                WM_COPYDATA => {
                    let c = &*(l.0 as *const COPYDATASTRUCT);
                    let b = std::slice::from_raw_parts(c.lpData as *const u16, c.cbData as usize / 2);
                    let path = PathBuf::from(String::from_utf16_lossy(b));
                    if c.dwData == 2 && (!self.takes_tabs() || self.question.is_some()) {
                        return Some(LRESULT(0));
                    }
                    // Now it is a window like any other.
                    self.peek = false;
                    if !self.take_as_tabs(std::slice::from_ref(&path)) {
                        self.back.clear();
                        self.open(path);
                    }
                    return Some(LRESULT(1));
                }
                WM_APPCOMMAND => {
                    let what = (l.0 >> 16) as u32 & 0xfff;
                    let cmd = match what {
                        14 | 46 | 47 => Cmd::Play,
                        11 => Cmd::Step(1),
                        12 => Cmd::Step(-1),
                        _ => return None,
                    };
                    self.run(cmd);
                    return Some(LRESULT(1));
                }
                WM_GETOBJECT => {
                    return crate::views::readable::answer(self.hwnd, w, l, &self.ui);
                }
                views::readable::PRESSED => {
                    let id = w.0 as u64;
                    if l.0 == 1 {
                        (self.ui.focus, self.ui.ring) = (id, true);
                    } else {
                        self.ui.click(id);
                    }
                    self.dirty = true;
                    return done;
                }
                // Windows wants to shut down, and there is something nobody saved.
                WM_QUERYENDSESSION if self.any_unsaved() => {
                    self.keeps_window();
                    return Some(LRESULT(0));
                }
                WM_CLOSE => {
                    if self.keeps_window() || !crate::update::may_go() {
                        return done;
                    }
                    self.leave_view();
                    self.keep_place();
                    // Gone at once. What still has to be tidied up nobody needs to watch.
                    let _ = ShowWindow(self.hwnd, SW_HIDE);
                    self.view = None;
                    self.player = None;
                    PostQuitMessage(0);
                    return done;
                }
                _ => return None,
            }
        }
        None
    }

    fn surf(&self) -> &Surface {
        self.surface.as_ref().unwrap()
    }

    pub fn scale(&self) -> f32 {
        window::scale(self.hwnd)
    }

    pub fn redraw(&mut self) {
        self.dirty = true;
    }

    pub fn restyle(&mut self) {
        let t = Theme::load(self.s.text("theme"));
        self.ui.animate = self.s.yes("animations") && animations_wanted();
        window::moves_softly(self.hwnd, self.ui.animate);
        self.glass = window::dress(self.hwnd, t.dark, self.s.yes("glass") && !t.contrast);
        window::stay_on_top(self.hwnd, self.s.yes("on-top"));
        self.t = t;
        self.shape_due = true;
        self.dirty = true;
    }

    /// The buttons go with the mouse. From the picture to the edge of the window it is still here.
    /// A click outside closes the window, unless something would be lost or it is meant to stay.
    pub fn click_away(&mut self, test: bool) {
        let own = unsafe {
            let mut id = 0;
            GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut id));
            id == std::process::id() && !test
        };
        // The next file is often picked in a folder, and then it comes as a tab.
        let picks = !test && self.takes_tabs() && in_folder_window();
        let busy = !self.tabs.is_empty()
            || self.picture().is_some_and(|v| v.crop.is_some())
            || picks
            || self.unsaved()
            || self.question.is_some()
            || GETTING.lock().unwrap().is_some();
        let dragged = self.dragged.is_some_and(|d| d.elapsed().as_secs() < 2);
        if self.s.yes("click-away")
            && self.path.is_some()
            && !(own || busy || dragged || self.full.on.get())
            && (!self.active || test)
        {
            self.run(Cmd::Close);
        }
    }

    fn mouse_gone(&mut self) {
        let mut p = POINT::default();
        if self.test.is_none() && unsafe { GetCursorPos(&mut p).is_ok() && WindowFromPoint(p) == self.hwnd } {
            return;
        }
        self.leave();
    }

    pub fn leave(&mut self) {
        self.ui.left();
        self.last_mouse = Instant::now() - Duration::from_secs(9);
        self.dirty = true;
    }

    fn ui_at_frame(&mut self, w: WPARAM) -> (f32, f32) {
        unsafe {
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            // Windows also says it when only something under the mouse has changed.
            if std::mem::replace(&mut self.frame_mouse, (p.x, p.y)) != (p.x, p.y) {
                self.last_mouse = Instant::now();
            }
            let mut t = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE | TME_NONCLIENT,
                hwndTrack: self.hwnd,
                ..Default::default()
            };
            let _ = TrackMouseEvent(&mut t);
        }
        let n = match w.0 as u32 {
            HTCLOSE => 0.5,
            HTMAXBUTTON => 1.5,
            HTMINBUTTON => 2.5,
            _ => {
                self.ui.left();
                self.dirty = true;
                return (-1.0, -1.0);
            }
        };
        let (x, y) = (self.size.0 as f32 / self.scale() - n * BUTTON, 12.0);
        self.ui.moved(x, y);
        self.dirty = true;
        (x, y)
    }

    pub fn jobs(&mut self) {
        window::stay_on_top(self.hwnd, self.s.yes("on-top"));
        loop {
            let job = JOBS.lock().unwrap().pop_front();
            match job {
                Some(j) => {
                    j(self);
                    self.dirty = true;
                }
                None => return,
            }
        }
    }

    /// What has to be looked at now and then.
    fn tick(&mut self) {
        if let Some(mut t) = self.test.take() {
            t.step(self);
            self.test = Some(t);
        }
        if let Some((s, g, _)) = self.old.take_if(|o| o.2.elapsed().as_millis() > 60) {
            s.leave(&g);
        }
        if self.active {
            // Forgets the clicks in this window.
            clicked();
        }
        self.hold();
        self.go_on_playing();
        if self.away.take_if(|t| t.elapsed().as_millis() > 30).is_some() {
            self.click_away(false);
        }
        let minimized = unsafe { IsIconic(self.hwnd).as_bool() };
        if let Some(since) = self.slides {
            let wait = self.s.number("slide-seconds").max(1.0);
            let looks = self.question.is_none() && self.menu.is_none() && !minimized;
            if since.elapsed().as_secs_f32() >= wait && self.pending.is_none() && looks {
                self.slides = Some(Instant::now());
                self.step(1);
            }
        }
        if self.active && self.last_check.elapsed().as_millis() > 1000 {
            self.last_check = Instant::now();
            self.look_for_changes();
        }
        // The screen stays on while something plays.
        let plays = self.view.as_mut().is_some_and(|v| {
            v.as_any().downcast_ref::<VideoView>().is_some_and(|v| v.playing() && !matches!(self.kind, Kind::Audio))
        });
        let awake = !minimized && (plays || self.slides.is_some());
        if awake != self.awake {
            self.awake = awake;
            let more = if awake { ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED } else { Default::default() };
            unsafe {
                SetThreadExecutionState(ES_CONTINUOUS | more);
            }
        }
    }

    /// A program that you work with beside this one saves the file: show it anew.
    fn look_for_changes(&mut self) {
        let Some(p) = self.path.clone() else { return };
        if matches!(self.kind, Kind::Video | Kind::Audio | Kind::Folder) || self.pending.is_some() {
            return;
        }
        // One at a time: a drive that sleeps or is gone lets each of them wait.
        if CHECKING.swap(true, Ordering::SeqCst) {
            return;
        }
        let known = self.changed.clone().filter(|c| c.0 == p).map(|c| c.1);
        let folder = self.list_folder.clone().zip(self.folder_changed);
        let turn = self.turn;
        std::thread::spawn(move || {
            let file = known.is_some_and(|k| store::changed(&p).is_some_and(|now| now != k));
            let around = folder.is_some_and(|(f, k)| store::changed(&f).is_some_and(|now| now != k));
            CHECKING.store(false, Ordering::SeqCst);
            if file || around {
                post(move |a| {
                    if a.turn != turn || a.pending.is_some() {
                        return;
                    }
                    if around {
                        a.read_folder(p.clone());
                    }
                    // What you wrote is worth more. When it is saved, it asks.
                    let busy = a.unsaved() || a.in_gallery().is_some() || a.picture().is_some_and(|v| v.crop.is_some());
                    if file && !busy {
                        a.store.forget(&p);
                        a.changed = None;
                        a.reopen();
                    }
                });
            }
        });
    }

    // -------------------------------------------------------- files

    pub fn open(&mut self, path: PathBuf) {
        let path = std::path::absolute(&path).unwrap_or(path);
        // Twice in one window, one would write over the other.
        if let Some(i) = self.tab_of(&path) {
            return self.go_to_other(i);
        }
        if self.unsaved() {
            self.keeps_open(|a| a.open(path));
            return;
        }
        self.leave_view();
        self.turn += 1;
        (self.menu, self.question) = (None, None);
        self.wheel_sum = 0.0;
        if self.path.as_ref() != Some(&path) {
            (self.spot, self.how) = (None, views::As::Itself);
            (self.here, self.then, self.from_page) = (None, None, false);
        }
        self.pending = Some(Instant::now());
        self.dirty = true;
        if self.book.as_ref().is_some_and(|b| !b.1.contains(&path)) {
            self.book = None;
        }
        self.path = Some(path.clone());
        self.changed = None;
        self.set_title();
        crate::testing::step("title", self.started);
        self.look_beside(&path);
        crate::testing::step("beside", self.started);
        let early = files::kind_by_name(&path);
        if early == Some(Kind::Picture) && files::ends_with(&path) != "raw" {
            self.kind = Kind::Picture;
            self.want_pictures();
            if self.store.get(&path).is_some() {
                self.picture_ready(&path);
            } else {
                // A large photo takes a moment. The small one inside it is there at once.
                let turn = self.turn;
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(60));
                    if let Some(p) = decode::quick_look(&path) {
                        post(move |a| {
                            // The small one can't stand at a size or place that is meant for the large one.
                            let plain = !a.s.yes("keep-zoom") && a.s.text("zoom") == "fit";
                            if a.turn == turn && a.pending.is_some() && plain {
                                a.quick_turn = turn;
                                a.show(Box::new(PictureView::new(Arc::new(p), true)));
                                a.pending = Some(Instant::now());
                            }
                        });
                    }
                });
            }
            return;
        }
        let turn = self.turn;
        std::thread::Builder::new()
            .stack_size(16 << 20)
            .spawn(move || {
                let kind = files::kind(&path);
                Self::load(path, kind, turn, views::As::Itself);
            })
            .ok();
    }

    fn load(path: PathBuf, kind: Kind, turn: u64, how: views::As) {
        // From before it is read. If it is saved in the meantime, that is noticed.
        if let Some(when) = store::changed(&path) {
            let p = path.clone();
            post(move |a| {
                if a.turn == turn {
                    a.changed = Some((p, when));
                }
            });
        }
        if kind == Kind::Picture && how == views::As::Itself {
            return post(move |a| {
                if a.turn == turn {
                    a.kind = kind;
                    a.want_pictures();
                    a.picture_ready(&path);
                }
            });
        }
        if matches!(kind, Kind::Video | Kind::Audio) && how == views::As::Itself {
            if let Err(e) = std::fs::File::open(&path) {
                let why = decode::why(&e);
                return post(move |a| a.trouble(turn, "This file can't be opened", &why));
            }
            // A MIDI file has only notes. Its sound is made first, and plays in its place.
            let sound = if kind == Kind::Audio && crate::midi::is_midi(&path) {
                match rayon::join(crate::mpv::lib, || crate::midi::to_wav(&path)).1 {
                    Ok(p) => Some(p),
                    Err(why) => {
                        return post(move |a| {
                            if a.turn == turn {
                                a.kind = kind;
                                a.trouble(turn, "This file can't be opened", &why);
                            }
                        });
                    }
                }
            } else {
                crate::mpv::lib();
                None
            };
            return post(move |a| {
                if a.turn == turn {
                    a.play(&path, sound.as_deref(), kind);
                }
            });
        }
        let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| views::load(&path, kind, how)));
        let made = made.unwrap_or_else(|_| Err(decode::DAMAGED.into()));
        post(move |a| {
            if a.turn != turn {
                return;
            }
            a.kind = kind;
            match made {
                Ok(make) => {
                    if let Some(v) = make(a) {
                        a.show(v);
                    }
                }
                Err(why) => a.trouble(turn, "This file can't be opened", &why),
            }
        });
    }

    /// A comic: its pages are a folder of their own.
    pub fn open_pages(&mut self, pages: Vec<PathBuf>) {
        let first = pages[0].clone();
        self.list_folder = first.parent().map(|p| p.to_owned());
        self.book = self.path.clone().map(|b| (b, pages.clone()));
        self.list = pages;
        self.open(first);
    }

    pub fn trouble(&mut self, turn: u64, title: &str, why: &str) {
        if self.turn == turn {
            self.show(Box::new(views::other::Message::new(title, why)));
        }
    }

    /// The same file again, at the same place and in the same way.
    pub fn reopen(&mut self) {
        let Some(p) = self.path.clone() else { return };
        self.spot = self.view.as_ref().and_then(|v| v.spot());
        if self.how == views::As::Itself { self.open(p) } else { self.open_as(self.how) }
    }

    /// The same file in another way: as text, as bytes.
    pub fn open_as(&mut self, how: views::As) {
        let Some(p) = self.path.clone() else { return };
        if self.keeps_open(move |a| a.open_as(how)) {
            return;
        }
        self.here = self.view.as_ref().and_then(|v| v.here());
        self.leave_view();
        self.turn += 1;
        self.how = how;
        self.pending = Some(Instant::now());
        let (turn, kind) = (self.turn, self.kind);
        std::thread::spawn(move || Self::load(p, kind, turn, how));
    }

    /// `sound` is what is played in place of the file, when the player can't read the file itself.
    fn play(&mut self, path: &Path, sound: Option<&Path>, kind: Kind) {
        if self.player.is_none() {
            let (w, h) = self.video_room();
            let hwnd = self.hwnd.0 as isize;
            let options = [
                ("hwdec", if self.s.yes("hardware") { "auto-safe" } else { "no" }.to_string()),
                ("volume", self.s.text("volume").to_string()),
                ("image-display-duration", "inf".to_string()),
                ("ao", if self.test.is_some() { "null" } else { "" }.to_string()),
            ];
            let show = move |swap: isize| {
                // The player waits until it is taken off the window, or it would be used after it is gone.
                let (send, done) = std::sync::mpsc::channel();
                post(move |a| {
                    a.show_video(swap);
                    let _ = send.send(());
                });
                if swap == 0 && hwnd != 0 {
                    let _ = done.recv_timeout(Duration::from_millis(200));
                }
            };
            self.player = Player::new((w, h), &options, show, wake).map(Rc::new);
        }
        let Some(p) = self.player.clone() else {
            let why =
                "The file libmpv-2.dll is missing beside OddViewer. Get OddViewer again and keep its files together.";
            return self.trouble(self.turn, "Videos and sounds can't be played", why);
        };
        self.kind = kind;
        let known = self.video_size.take().filter(|k| k.0 == path);
        if kind == Kind::Video && known.is_none() {
            ask_video_size(path);
        }
        let mut v = VideoView::new(p, path, sound, kind, &self.s);
        v.guess = known.map(|k| k.1);
        if let Some((_, shot)) = self.video_first.take().filter(|f| f.0 == path) {
            v.first_picture(shot);
        }
        self.show(Box::new(v));
    }

    fn show_video(&mut self, swap: isize) {
        self.film = swap;
        unsafe {
            let raw = swap as *mut std::ffi::c_void;
            let v = &self.surf().video;
            let _ = match IUnknown::from_raw_borrowed(&raw) {
                Some(u) => v.SetContent(u),
                None => v.SetContent(None),
            };
            let _ = self.g.comp.Commit();
        }
        self.dirty = true;
    }

    /// Where a video goes, in points of the screen.
    fn video_room(&self) -> (u32, u32) {
        let a = self.area(self.size.0 as f32 / self.scale(), self.size.1 as f32 / self.scale());
        ((a.w * self.scale()).round() as u32, (a.h * self.scale()).round() as u32)
    }

    /// What nobody reads in one go.
    fn is_long_read(&self) -> bool {
        let book = || {
            let ending = self.path.as_deref().map(files::ends_with).unwrap_or_default();
            matches!(ending.as_str(), "epub" | "mobi" | "azw" | "azw3" | "fb2")
        };
        self.how == views::As::Itself && (self.kind == Kind::Pdf || self.kind == Kind::Document && book())
    }

    pub fn show(&mut self, mut v: Box<dyn View>) {
        if self.spot.is_none()
            && self.here.is_none()
            && self.pending.is_some()
            && self.s.yes("remember")
            && self.is_long_read()
        {
            let at = self.path.as_deref().map_or(0.0, |p| self.s.place_of(p));
            self.spot = (at > 0.0).then_some((at, 0.0));
        }
        if let (Some(new), Some(old)) = (
            v.as_any().downcast_mut::<PictureView>(),
            self.view.as_mut().and_then(|o| o.as_any().downcast_mut::<PictureView>()),
        ) && self.s.yes("keep-zoom")
        {
            new.keep_place(old);
        }
        if let Some(spot) = self.spot.take() {
            v.go_to_spot(spot);
        }
        if let Some(h) = self.here.take() {
            v.go_here(&h);
        }
        let writes = v.as_any().is::<views::text::TextView>();
        self.view = Some(v);
        self.pending = None;
        match self.then.take() {
            Some(c) if writes => self.run(c),
            Some(_) => self.say("This file is too large to change here"),
            None => {}
        }
        // Not under a hand that is about to click again.
        let gallery = self.in_gallery().is_some();
        let back = !gallery && std::mem::take(&mut self.from_gallery);
        self.shape_due = !gallery && (back || !(self.ui.inside && self.ui.hot != 0 && self.shown));
        self.shape = self.view.as_ref().and_then(|v| v.shape());
        self.dirty = true;
        self.disk_facts = None;
        if self.slides.is_some() {
            self.slides = Some(Instant::now());
        }
        if self.first_picture.is_none() {
            self.first_picture = Some(self.started.elapsed());
        }
    }

    pub fn picture_ready(&mut self, path: &Path) {
        if self.path.as_deref() != Some(path) || self.pending.is_none() || self.kind != Kind::Picture {
            return;
        }
        match self.store.get(path) {
            Some(State::Ready(p)) => {
                self.pending = None;
                self.dirty = true;
                self.changed = self.store.when(path).map(|w| (path.to_owned(), w));
                self.last_check = Instant::now() - Duration::from_secs(9);
                if let Some(v) = self.view.as_mut().and_then(|v| v.as_any().downcast_mut::<PictureView>())
                    && v.quick
                    && self.quick_turn == self.turn
                {
                    v.sharpen(p);
                    self.shape_due = true;
                    return self.disk_facts = None;
                }
                let mut v = PictureView::new(p, false);
                v.start(&self.s);
                self.show(Box::new(v));
            }
            Some(State::Trouble(t)) => match &*t {
                decode::Trouble::File(why) => self.trouble(self.turn, "This picture can't be opened", why),
                decode::Trouble::TooLarge => {
                    self.trouble(self.turn, "This picture is too large", "It has more points than fit into memory.")
                }
                decode::Trouble::Unknown => {
                    // Its name may lie.
                    let (p, turn) = (path.to_owned(), self.turn);
                    std::thread::spawn(move || {
                        let real = files::kind_by_content(&files::head(&p, 4096).unwrap_or_default());
                        if matches!(real, Kind::Picture | Kind::Other) {
                            post(move |a| a.trouble(turn, "This picture can't be opened", decode::DAMAGED));
                        } else {
                            Self::load(p, real, turn, views::As::Itself);
                        }
                    });
                }
            },
            None => {}
        }
    }

    /// The one you see, then those you will see next if you go on like this.
    fn want_pictures(&self) {
        let Some(p) = &self.path else { return };
        let mut want = vec![p.clone()];
        if let Some(i) = self.index() {
            let n = self.list.len() as i32;
            for d in [1, 2, -1, 3] {
                let i = i as i32 + d * self.direction;
                let i = if self.s.yes("around") { i.rem_euclid(n) } else { i };
                if let Some(q) = self.list.get(i as usize)
                    && !want.contains(q)
                    && files::kind_by_name(q) == Some(Kind::Picture)
                {
                    want.push(q.clone());
                }
            }
        }
        self.store.want(want);
    }

    fn look_beside(&mut self, path: &Path) {
        let folder = path.parent().map(|p| p.to_owned());
        let inside = self.list.iter().any(|p| p == path);
        // Files that were dropped together, or found by a search, come from many folders and stay together.
        if inside {
            return;
        }
        self.list.clear();
        self.list_folder = folder;
        self.read_folder(path.to_owned());
    }

    fn read_folder(&mut self, path: PathBuf) {
        let folder = path.parent().map(|p| p.to_owned());
        self.folder_changed = None;
        let all = self.peek;
        let _ = std::thread::Builder::new().name("folder".into()).spawn(move || unsafe {
            if path.is_dir() {
                return;
            }
            if let Some(when) = folder.as_deref().and_then(store::changed) {
                let f = folder.clone();
                post(move |a| {
                    if a.list_folder == f {
                        a.folder_changed = Some(when);
                    }
                });
            }
            let kind = files::kind_by_name(&path).unwrap_or_else(|| files::kind(&path));
            let list = files::beside(&path, kind, all);
            let (f, l) = (folder.clone(), list);
            post(move |a| a.take_list(f, l));
            // Explorer knows a better order, but takes longer.
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            if let Some(l) = files::explorer_order(&path, kind, all) {
                post(move |a| a.take_list(folder, l));
            }
            CoUninitialize();
        });
    }

    fn take_list(&mut self, folder: Option<PathBuf>, mut list: Vec<PathBuf>) {
        if self.list_folder == folder {
            // What you look at was taken away: the ones beside it are still its neighbors.
            if let (Some(p), Some(i)) = (&self.path, self.index())
                && !list.contains(p)
            {
                list.insert(i.min(list.len()), p.clone());
            }
            self.list = list;
            let (all, now) = (self.list.clone(), self.path.clone());
            if let Some(g) = self.in_gallery() {
                g.take(&all, now.as_deref());
            }
            if self.kind == Kind::Picture {
                self.want_pictures();
            }
        }
    }

    fn index(&self) -> Option<usize> {
        let p = self.path.as_ref()?;
        self.list.iter().position(|q| q == p)
    }

    pub fn step(&mut self, by: i32) {
        // From song to song, and not to the picture of the cover between them.
        if self.kind == Kind::Audio && !self.peek {
            if !self.step_song(by, self.s.yes("around")) && self.list.len() > 1 {
                self.say(if by < 0 { "This is the first one" } else { "This is the last one" });
            }
            return;
        }
        let n = self.list.len() as i32;
        let Some(i) = self.index().filter(|_| n > 1) else { return };
        self.direction = by.signum();
        let mut to = i as i32 + by;
        if self.s.yes("around") {
            to = to.rem_euclid(n);
        } else if to < 0 || to >= n {
            return self.say(if to < 0 { "This is the first one" } else { "This is the last one" });
        }
        self.open(self.list[to as usize].clone());
    }

    pub fn dropped(&mut self, all: Vec<PathBuf>) {
        let Some(first) = all.first().cloned() else { return };
        // A subtitle dropped on a video belongs to it.
        if let (Some(v), "srt" | "ass" | "ssa" | "vtt" | "sub") =
            (self.view.as_mut().and_then(|v| v.as_any().downcast_mut::<VideoView>()), files::ends_with(&first).as_str())
        {
            v.player.tell(&["sub-add", &first.to_string_lossy(), "select"]);
            return self.say("Subtitles added");
        }
        if self.take_as_tabs(&all) {
            return self.come_forward();
        }
        if self.unsaved() {
            self.keeps_open(|a| a.dropped(all));
            return;
        }
        self.back.clear();
        let own = all.len() > 1;
        self.open(first);
        if own {
            // Several at once: go through these, not through the folder.
            self.list_folder = Some(PathBuf::from("*"));
            self.list = all;
        }
        self.come_forward();
    }

    fn come_forward(&self) {
        if self.shown {
            unsafe {
                let _ = SetForegroundWindow(self.hwnd);
            }
        }
    }

    /// Before something else is shown: remember where a video was, and make it quiet.
    pub fn leave_view(&mut self) {
        if let (Some(p), true) = (self.path.clone(), self.s.yes("remember") && self.pending.is_none())
            && self.is_long_read()
            && let Some((at, _)) = self.view.as_ref().and_then(|v| v.spot())
        {
            // At the very beginning there is nothing to come back to.
            let begun = at > if self.kind == Kind::Pdf { 300.0 } else { 5.0 };
            self.s.set_place(&p, if begun { at } else { 0.0 });
        }
        if let Some(v) = self.view.as_mut().and_then(|v| v.as_any().downcast_mut::<VideoView>()) {
            let place = v.place();
            let volume = v.player.now().volume.round().to_string();
            v.player.tell(&["stop"]);
            if let Some((p, t)) = place {
                self.s.set_place(&p, t);
            }
            self.s.set("volume", &volume);
            self.view = None;
        }
    }

    pub fn set_title(&self) {
        let name = self.name();
        let t = if name.is_empty() { "OddViewer".to_string() } else { format!("{name} - OddViewer") };
        unsafe {
            let _ = SetWindowTextW(self.hwnd, &HSTRING::from(t));
        }
    }

    pub fn name(&self) -> String {
        if let Some((b, _)) = &self.book {
            return b.file_name().unwrap_or_default().to_string_lossy().into_owned();
        }
        let gallery = self.view.as_ref().is_some_and(|v| v.is_gallery());
        self.path.as_ref().map_or(String::new(), |p| {
            let p = p.parent().filter(|_| gallery).unwrap_or(p);
            p.file_name().map_or_else(|| p.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned())
        })
    }

    pub fn say(&mut self, words: &str) {
        self.note = Some((words.to_string(), Instant::now()));
        self.dirty = true;
    }

    // -------------------------------------------------------- hands

    fn mouse_move(&mut self, px: i32, py: i32) {
        let s = self.scale();
        let (x, y) = (px as f32 / s, py as f32 / s);
        if (self.ui.x - x).abs() + (self.ui.y - y).abs() > 0.5 {
            self.last_mouse = Instant::now();
        } else if !self.pressed {
            return;
        }
        self.ui.moved(x, y);
        if self.pressed {
            if let Some((gx, gy)) = self.drag_out {
                if (px - gx).abs() + (py - gy).abs() > 6 {
                    self.drag_out = None;
                    self.pressed = false;
                    if window::mods().ctrl { self.drag_file() } else { self.drag_window() }
                }
            } else if let Some(v) = &mut self.view {
                v.drag(x, y);
            }
        }
        self.dirty = true;
    }

    fn press(&mut self, px: i32, py: i32) {
        self.touched = true;
        let s = self.scale();
        let (x, y) = (px as f32 / s, py as f32 / s);
        self.last_mouse = Instant::now();
        let (when, ox, oy, n) = self.clicks;
        let quick = when.elapsed().as_millis() < unsafe { GetDoubleClickTime() } as u128;
        let n = if quick && (ox - px).abs() < 5 && (oy - py).abs() < 5 { n % 3 + 1 } else { 1 };
        self.clicks = (Instant::now(), px, py, n);
        self.dirty = true;
        let taken = self.ui.press(x, y);
        if self.menu.is_some() && !taken {
            self.menu = None;
            return;
        }
        if n == 2 && taken {
            self.ui.double();
        }
        if taken || self.question.is_some() {
            return;
        }
        self.pressed = true;
        let media = matches!(self.kind, Kind::Picture | Kind::Video | Kind::Audio);
        if let Some(v) = &mut self.view {
            v.press(x, y, window::mods(), n);
        }
        // On a picture they come closer, and that is for the view.
        if n == 2 && self.picture().is_some() {
            self.pressed = false;
        } else if n == 2 && media && self.in_gallery().is_none() {
            self.pressed = false;
            // The first of the two clicks has paused it. Two of them are for the size only.
            if self.kind == Kind::Video {
                self.run(Cmd::Play);
            }
            self.run(Cmd::FullScreen);
        }
        let whole = self.fits().is_some();
        self.drag_out = (whole && n == 1 && !self.full.on.get()).then_some((px, py));
    }

    fn release(&mut self, px: i32, py: i32) {
        let s = self.scale();
        // Before it is let go, so that a long press is never taken for a click.
        self.hold();
        self.ui.release(px as f32 / s, py as f32 / s);
        if std::mem::take(&mut self.pressed)
            && let Some(v) = &mut self.view
        {
            v.release();
            if let Some(c) = v.click() {
                self.run(c);
            }
        }
        self.drag_out = None;
        self.dirty = true;
        self.hold();
    }

    /// Held down on a video, the mouse or the space bar make it twice as fast until you let go.
    fn hold(&mut self) {
        let long = |t: Instant| t.elapsed().as_millis() >= 400;
        let key = self.space.is_some_and(long);
        let mouse = self.pressed && long(self.clicks.0);
        let Some(v) = self.view.as_mut().and_then(|v| v.as_any().downcast_mut::<VideoView>()) else { return };
        let on = key || (mouse && (v.is_fast() || v.is_held()));
        if on != v.is_fast() {
            v.set_fast(on);
            if on {
                self.drag_out = None;
            }
            self.dirty = true;
        }
    }

    pub fn key_up(&mut self, key: u16) {
        if key == VK_SPACE.0 && self.space.is_some() {
            self.hold();
            self.space = None;
            let was =
                self.view.as_mut().is_some_and(|v| v.as_any().downcast_ref::<VideoView>().is_some_and(|v| v.is_fast()));
            if was { self.hold() } else { self.run(Cmd::Play) }
        }
    }

    /// There is no title bar to take it by, so the whole picture is one.
    fn drag_window(&mut self) {
        unsafe {
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            let _ = ReleaseCapture();
            let at = LPARAM((p.y as i16 as isize) << 16 | (p.x as u16 as isize));
            // Not sent: Windows holds on to it until the hand lets go, and this program has to go on drawing.
            let _ = PostMessageW(Some(self.hwnd), WM_NCLBUTTONDOWN, WPARAM(HTCAPTION as usize), at);
        }
        self.ui.cancel();
    }

    /// With Ctrl: pull a picture out of the window and let it go in a message or a folder.
    fn drag_file(&mut self) {
        let Some(p) = self.path.clone() else { return };
        unsafe {
            let _ = ReleaseCapture();
            let go = || -> Result<()> {
                let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(p.as_os_str()), None)?;
                let data: IDataObject = item.BindToHandler(None, &BHID_DataObject)?;
                SHDoDragDrop(Some(self.hwnd), &data, None, DROPEFFECT_COPY)?;
                Ok(())
            };
            let _ = go();
        }
        self.dragged = Some(Instant::now());
        self.ui.cancel();
    }

    fn wheel(&mut self, px: i32, py: i32, dx: f32, dy: f32) {
        let s = self.scale();
        let (x, y) = (px as f32 / s, py as f32 / s);
        self.dirty = true;
        if let Some(m) = &mut self.menu {
            m.scroll = (m.scroll - dy * 60.0).max(0.0);
            return;
        }
        if self.question.is_some() {
            return;
        }
        let m = window::mods();
        let c = self.view.as_mut().and_then(|v| v.wheel(x, y, dx, dy, m, &self.s));
        if let Some(c) = c {
            let d = dx + dy;
            if self.wheel_sum * d < 0.0 {
                self.wheel_sum = 0.0;
            }
            self.wheel_sum += d;
            if self.wheel_sum.abs() >= 1.0 {
                self.wheel_sum = 0.0;
                self.run(c);
            }
        }
    }

    pub fn key(&mut self, key: u16, m: Mods, again: bool) -> bool {
        self.dirty = true;
        let k = VIRTUAL_KEY(key);
        if let Some(q) = &self.question {
            match k {
                VK_ESCAPE => self.question = None,
                VK_RETURN if q.field.is_some() && self.ui.in_field() => {
                    let c = q.cmd.clone();
                    self.run(c);
                }
                _ if self.ui.in_field() && k != VK_TAB && !m.alt => {
                    self.ui.typed.push(Typed::Key(key, m.shift, m.ctrl));
                    // Letters come as letters. Only what does something is a key.
                    return m.ctrl || !(0x20..=0x5a).contains(&key) || (0x21..=0x2e).contains(&key);
                }
                VK_TAB => self.ui.tab(m.shift),
                VK_RETURN | VK_SPACE => {
                    self.ui.press_focused();
                }
                _ => {}
            }
            return true;
        }
        if let Some(menu) = &mut self.menu {
            if matches!(k, VK_ESCAPE | VK_LEFT) {
                self.menu = None;
            } else if menu.key(k) {
                let c = menu.items.get(menu.chosen).map(|i| i.cmd.clone());
                self.menu = None;
                if let Some(c) = c {
                    self.run(c);
                }
            }
            return true;
        }
        if k == VK_TAB && m.ctrl && !m.alt {
            self.run(Cmd::Tab(TabCmd::Next(if m.shift { -1 } else { 1 })));
            return true;
        }
        if self.ui.in_field() && !matches!(k, VK_TAB | VK_ESCAPE | VK_F3 | VK_F11) && !m.alt {
            self.ui.typed.push(Typed::Key(key, m.shift, m.ctrl));
            // Letters come as letters. Only what does something is a key.
            return m.ctrl || !(0x20..=0x5a).contains(&key) || (0x21..=0x2e).contains(&key);
        }
        if self.peek && !(m.ctrl || m.alt || m.shift) && self.peek_key(k, again) {
            return true;
        }
        if self.view.as_ref().is_some_and(|v| v.edits()) && !self.ui.in_field() && !self.ui.ring {
            // Some keyboards write signs with Ctrl and Alt together.
            if m.alt && m.ctrl {
                return false;
            }
            if !m.alt {
                // The next file is about to take its place, and what is changed now would be lost.
                let wait = self.pending.is_some();
                if !wait && self.view.as_mut().is_some_and(|v| v.key(key, m)) {
                    return true;
                }
                if !m.ctrl && matches!(key, 0x20 | 0x30..=0x5a | 0x60..=0x6f | 0xba..=0xe2) {
                    return false;
                }
                if wait && !m.ctrl && matches!(k, VK_BACK | VK_DELETE | VK_RETURN | VK_TAB) {
                    return true;
                }
            }
        }
        let waits = self.pending.is_some();
        if k == VK_TAB && !m.ctrl {
            self.ui.tab(m.shift);
            return true;
        }
        if matches!(k, VK_RETURN | VK_SPACE) && self.ui.ring && !m.alt && self.ui.press_focused() {
            return true;
        }
        if self.view.as_mut().is_some_and(|v| !(waits && v.edits()) && v.key(key, m)) {
            return true;
        }
        let video = matches!(self.kind, Kind::Video | Kind::Audio);
        let c = match k {
            VK_ESCAPE => {
                if self.ui.focus != 0 {
                    (self.ui.focus, self.ui.ring) = (0, false);
                } else if self.slides.is_some() {
                    self.slides = None;
                    self.full.set(self.hwnd, false);
                } else if self.info {
                    self.info = false;
                } else if self.full.on.get() {
                    self.run(Cmd::FullScreen);
                } else if self.from_page && self.how == views::As::Text {
                    self.run(Cmd::AsPicture);
                } else if !self.back.is_empty() {
                    self.run(Cmd::Back);
                } else {
                    self.close_tab();
                }
                return true;
            }
            VK_RETURN if m.alt => Cmd::FullScreen,
            VK_F4 if m.alt => return false,
            _ if m.alt => return false,
            VK_LEFT | VK_RIGHT => {
                let d = if k == VK_LEFT { -1 } else { 1 };
                if video && !m.ctrl && self.s.text("video-arrows") == "seek" {
                    Cmd::Seek(d as f64 * if m.shift { 1.0 } else { 5.0 })
                } else if again && self.pending.is_some() {
                    // Held down: shows every picture instead of running ahead of them.
                    return true;
                } else {
                    Cmd::Step(d)
                }
            }
            VK_PRIOR | VK_NEXT => {
                if again && self.pending.is_some() {
                    return true;
                }
                Cmd::Step(if k == VK_PRIOR { -1 } else { 1 })
            }
            VK_HOME => Cmd::First,
            VK_END => Cmd::Last,
            VK_UP if video => Cmd::Volume(5.0),
            VK_DOWN if video => Cmd::Volume(-5.0),
            VK_F11 => Cmd::FullScreen,
            VK_F2 if again => return true,
            VK_F2 => Cmd::Rename,
            VK_F5 => Cmd::Slides,
            VK_F3 => Cmd::FindNext(if m.shift { -1 } else { 1 }),
            // One press, one file. And none that is not on the screen yet.
            VK_DELETE if again || self.pending.is_some() => return true,
            VK_DELETE if m.shift => Cmd::DeleteForGood,
            VK_DELETE => Cmd::Delete,
            VK_BACK => Cmd::Back,
            // Short, it plays or pauses when it is let go. Held, it is twice as fast.
            VK_SPACE if video => {
                if !again {
                    self.space = Some(Instant::now());
                }
                return true;
            }
            VK_SPACE => {
                let plays = self.view.as_mut().is_some_and(|v| {
                    v.as_any().downcast_ref::<PictureView>().is_none_or(|v| v.picture.moving.is_some())
                });
                if plays { Cmd::Play } else { Cmd::Step(1) }
            }
            VK_ADD | VK_OEM_PLUS => Cmd::Zoom(1.25),
            VK_SUBTRACT | VK_OEM_MINUS => Cmd::Zoom(0.8),
            VK_OEM_COMMA if m.ctrl => Cmd::Settings,
            VK_OEM_COMMA => Cmd::Frame(-1),
            VK_OEM_PERIOD => Cmd::Frame(1),
            VK_OEM_4 => Cmd::Speed(-1.0),
            VK_OEM_6 => Cmd::Speed(0.0),
            _ => match (key as u8 as char, m.ctrl) {
                ('C', true) if m.shift => Cmd::CopyPath,
                ('C', true) => Cmd::Copy,
                ('O', true) => Cmd::Open,
                ('P', true) => Cmd::Print,
                ('E', true) => Cmd::ShowInFolder,
                ('W', true) => Cmd::Tab(TabCmd::Close),
                ('Q', true) => Cmd::Close,
                ('S', true) if m.shift => Cmd::SetText("save".into(), "as".into()),
                ('H', true) => Cmd::Replace,
                ('E', false) => Cmd::Edit,
                ('S', true) => {
                    if self.kind == Kind::Video {
                        Cmd::SaveFrame
                    } else {
                        Cmd::SaveCopy
                    }
                }
                ('F', true) => Cmd::Find,
                ('G', true) => Cmd::GoToPage,
                ('T', true) if m.shift => Cmd::Tab(TabCmd::Reopen),
                ('T', true) => Cmd::Pin,
                ('0', true) | ('`', true) => Cmd::Fit,
                ('1', true) => Cmd::ZoomTo(1.0),
                ('I', _) => Cmd::Info,
                ('C', false) if self.kind == Kind::Picture => Cmd::Crop,
                ('C', false) if !video => return false,
                (_, true) => return false,
                ('F', _) => Cmd::FullScreen,
                ('G', _) => Cmd::Gallery,
                ('T', _) if self.kind == Kind::Picture => Cmd::CopyWords,
                ('R', _) => Cmd::Turn(if m.shift { -1 } else { 1 }),
                ('M', _) if video => Cmd::Mute,
                ('M', _) => Cmd::Flip,
                ('K', _) => Cmd::Play,
                ('J', _) => Cmd::Seek(-10.0),
                ('L', _) => Cmd::Seek(10.0),
                ('C', _) => Cmd::Subtitle(-1),
                ('W', _) => Cmd::Wrap,
                ('S', _) => Cmd::Slides,
                _ => return false,
            },
        };
        self.run(c);
        true
    }

    fn cursor(&self) -> Cursor {
        let hidden = (self.full.on.get() || self.over())
            && self.s.text("bar") == "rests"
            && self.last_mouse.elapsed().as_millis() > 2000
            && self.menu.is_none()
            && self.question.is_none()
            && self.view.as_ref().is_some_and(|v| v.hides_bar());
        if hidden { Cursor::Hidden } else { self.ui.cursor }
    }

    // -------------------------------------------------------- what can be done

    /// Captions need parts that are not in the app. They are fetched once, and only after a yes.
    pub fn ask_for_captions(&mut self) {
        if let Some(done) = GETTING.lock().unwrap().as_ref() {
            let words = format!("Getting the parts for captions, {done}%");
            return self.say(&words);
        }
        let size = crate::captions::size();
        let mb = (size as f64 / 1e6).ceil();
        self.question = Some(Question {
            title: "Get what captions need?".into(),
            text: format!(
                "OddViewer can write down what is said in a video or sung in a song. It happens on this PC, and nothing is sent. It needs \
                 {mb} MB from GitHub and Hugging Face, one time."
            ),
            button: "Download",
            cmd: Cmd::SetText("captions".into(), "get".into()),
            other: None,
            field: None,
            path: self.path.clone().unwrap_or_default(),
        });
        self.focus_question();
    }

    fn get_captions(&mut self) {
        self.question = None;
        if GETTING.lock().unwrap().replace(0).is_some() {
            return;
        }
        self.say("Getting the parts for captions. You can go on watching");
        std::thread::spawn(|| {
            let mut last = Instant::now();
            let done = crate::captions::get(|done, all| {
                *GETTING.lock().unwrap() = Some(done * 100 / all.max(1));
                if last.elapsed().as_secs() >= 5 {
                    last = Instant::now();
                    let percent = done * 100 / all.max(1);
                    post(move |a| a.say(&format!("Getting the parts for captions, {percent}%")));
                }
                true
            });
            *GETTING.lock().unwrap() = None;
            post(move |a| match done {
                Ok(()) if a.kind == Kind::Video => a.run(Cmd::Captions),
                Ok(()) if a.kind == Kind::Audio => {
                    if let Some(v) = a.view.as_mut().and_then(|v| v.as_any().downcast_mut::<VideoView>()) {
                        v.begin_lyrics(false);
                    }
                }
                Ok(()) => a.say("Captions are ready to use. Press C in a video or a song"),
                Err(why) => a.say(&why),
            });
        });
    }

    pub fn unsaved(&self) -> bool {
        self.view.as_ref().is_some_and(|v| v.unsaved())
    }

    /// Something was written and not saved. Then it asks first, and does `then` only after the answer.
    pub fn keeps_open(&mut self, then: impl FnOnce(&mut App) + 'static) -> bool {
        if !self.unsaved() {
            return false;
        }
        self.leaving = Some(Box::new(then));
        self.menu = None;
        self.question = Some(Question {
            title: "Save your changes?".into(),
            text: format!("You changed {}.", self.name()),
            button: "Save",
            cmd: Cmd::SetText("save".into(), "leave".into()),
            other: Some(("Don't save", Cmd::SetText("save".into(), "drop".into()))),
            field: None,
            path: self.path.clone().unwrap_or_default(),
        });
        self.ui.focus = id("answer");
        self.ui.ring = true;
        self.dirty = true;
        true
    }

    /// `how`: "" in its own file, "as" in another one, "over" whatever happened to the file, "leave" and then away.
    fn save(&mut self, how: &str) {
        self.question = None;
        self.dirty = true;
        let Some(path) = self.path.clone() else { return };
        if how != "leave" && how != "drop" && how != "over" {
            self.leaving = None;
        }
        let is_text = self.view.as_mut().is_some_and(|v| v.as_any().is::<views::text::TextView>());
        if !is_text {
            return;
        }
        if how == "as" {
            let (hwnd, name) = (self.hwnd.0 as isize, self.name());
            return post_outside(move || {
                let to = files::ask_where_to_save(HWND(hwnd as *mut _), &name);
                post(move |a| {
                    let Some(to) = to else { return };
                    // While it asked, another file may have come to the front. That one was not meant.
                    if a.path.as_ref() != Some(&path) || a.pending.is_some() {
                        return a.say("Not saved, because another file was opened");
                    }
                    match a.view.as_mut().map(|v| v.save(Some(&to))) {
                        Some(Ok(words)) => {
                            a.say(words);
                            if let Some(v) = &mut a.view {
                                v.forget();
                            }
                            a.open(to);
                        }
                        Some(Err(why)) => a.say(&why),
                        None => {}
                    }
                });
            });
        }
        let Some(v) = &mut self.view else { return };
        if how == "drop" {
            v.forget();
        } else if v.unsaved() {
            let known = self.changed.as_ref().filter(|c| c.0 == path).map(|c| c.1);
            let now = crate::picture::store::changed(&path);
            if how != "over" && known.is_some() && now.is_some() && now != known {
                self.question = Some(Question {
                    title: "Save over the newer file?".into(),
                    text: format!("Another program changed {} while you had it open here.", self.name()),
                    button: "Save over it",
                    cmd: Cmd::SetText("save".into(), "over".into()),
                    other: None,
                    field: None,
                    path,
                });
                return self.focus_question();
            }
            match v.save(None) {
                Ok(words) => {
                    self.changed = crate::picture::store::changed(&path).map(|w| (path, w));
                    self.say(words);
                }
                Err(why) => {
                    self.leaving = None;
                    return self.say(&why);
                }
            }
        }
        if let Some(then) = self.leaving.take() {
            then(self);
        }
    }

    pub fn run(&mut self, c: Cmd) {
        self.dirty = true;
        if let Cmd::SetText(what, how) = &c
            && what == "save"
        {
            return self.save(&how.clone());
        }
        if c == Cmd::SetText("captions".into(), "get".into()) {
            return self.get_captions();
        }
        if c == Cmd::SaveCopy && self.view.as_mut().is_some_and(|v| v.as_any().is::<views::text::TextView>()) {
            return self.save("");
        }
        if let Some(v) = &mut self.view
            && v.cmd(&c, self.hwnd, &mut self.s)
        {
            return;
        }
        let path = self.path.clone();
        match c {
            Cmd::Open => {
                let hwnd = self.hwnd.0 as isize;
                post_outside(move || {
                    let all = files::ask_for_files(HWND(hwnd as *mut _));
                    post(move |a| a.dropped(all));
                });
            }
            Cmd::OpenInside(p) => {
                if let Some(path) = path {
                    let view = self.view.take_if(|v| v.as_any().is::<views::list::ListView>());
                    self.back.push(Before { path, list: std::mem::take(&mut self.list), kind: self.kind, view });
                    self.list_folder = None;
                }
                self.open(p);
            }
            Cmd::Back => {
                if self.keeps_open(|a| a.run(Cmd::Back)) {
                    return;
                }
                if let Some(b) = self.back.pop() {
                    self.list_folder = b.path.parent().map(|p| p.to_owned());
                    self.list = b.list;
                    self.book = None;
                    match b.view {
                        Some(v) => {
                            self.leave_view();
                            self.turn += 1;
                            self.path = Some(b.path);
                            self.kind = b.kind;
                            self.set_title();
                            self.show(v);
                        }
                        None => self.open(b.path),
                    }
                } else if self.kind == Kind::Folder
                    && let Some(p) = path.as_deref().and_then(|p| p.parent())
                {
                    self.open(p.to_owned());
                }
            }
            Cmd::Step(d) => self.step(d),
            Cmd::Gallery => self.gallery(),
            Cmd::Show(p) => self.leave_gallery(Some(p)),
            Cmd::Rename => self.ask_name(),
            Cmd::Shuffle => self.shuffle(),
            Cmd::CropSave(replace) => self.save_crop(replace),
            Cmd::CopyWords => self.copy_words(),
            Cmd::Crop if self.kind == Kind::Picture => self.say("Drawings and moving pictures can't be cropped"),
            Cmd::Tab(c) => self.tab_cmd(c),
            Cmd::First | Cmd::Last => {
                let p = if c == Cmd::First { self.list.first() } else { self.list.last() };
                if let Some(p) = p.cloned().filter(|p| Some(p) != self.path.as_ref()) {
                    self.open(p);
                }
            }
            Cmd::FullScreen => {
                self.slides = None;
                self.full.set(self.hwnd, !self.full.on.get());
                self.last_mouse = Instant::now() - Duration::from_millis(1200);
                self.shape_due = true;
            }
            Cmd::Close => unsafe {
                let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
            },
            Cmd::Copy => {
                let Some(p) = path else { return };
                let seen = self
                    .view
                    .as_mut()
                    .and_then(|v| v.as_any().downcast_ref::<PictureView>())
                    .filter(|v| !v.quick)
                    .map(|v| v.pixels_as_seen());
                std::thread::spawn(move || {
                    let ok = files::copy_file(&p, seen.as_ref().map(|s| (s.w, s.h, &s.data[..])));
                    post(move |a| a.say(if ok { "Copied" } else { "Another program holds the clipboard. Try again." }));
                });
            }
            Cmd::CopyPath => {
                if let Some(p) = path
                    && files::copy_text(&p.to_string_lossy())
                {
                    self.say("Path copied");
                }
            }
            Cmd::ShowInFolder => {
                if let Some(p) = path {
                    std::thread::spawn(move || unsafe {
                        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                        files::show_in_folder(&p);
                    });
                }
            }
            Cmd::OpenWith => {
                if let Some(p) = path {
                    files::open_with(self.hwnd, &p);
                }
            }
            Cmd::Print => {
                if let Some(p) = path {
                    let w = HSTRING::from(p.as_os_str());
                    let ok = unsafe { ShellExecuteW(Some(self.hwnd), w!("print"), &w, None, None, SW_SHOWNORMAL) };
                    if ok.0 as usize <= 32 {
                        self.say("No app on this PC prints this kind of file");
                    }
                }
            }
            Cmd::Wallpaper => {
                let Some(p) = path else { return };
                std::thread::spawn(move || unsafe {
                    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                    let ok = files::set_wallpaper(&p);
                    post(move |a| {
                        a.say(if ok { "Background set" } else { "Windows can't use this picture as a background" })
                    });
                });
            }
            Cmd::Delete | Cmd::DeleteForGood if self.kind == Kind::Folder || self.path.is_none() => {}
            Cmd::Delete => {
                if self.s.yes("ask-delete") {
                    self.question = Some(Question {
                        title: "Delete this file?".into(),
                        text: format!("{} goes to the Recycle Bin.", self.name()),
                        button: "Delete",
                        cmd: Cmd::SetText("delete".into(), "".into()),
                        other: None,
                        field: None,
                        path: self.path.clone().unwrap_or_default(),
                    });
                    self.focus_question();
                } else {
                    self.delete(false);
                }
            }
            Cmd::DeleteForGood => {
                if self.path.is_some() {
                    self.question = Some(Question {
                        title: "Delete this file for good?".into(),
                        text: format!("{} does not go to the Recycle Bin and can't be put back.", self.name()),
                        button: "Delete",
                        cmd: Cmd::SetText("delete".into(), "for good".into()),
                        other: None,
                        field: None,
                        path: self.path.clone().unwrap_or_default(),
                    });
                    self.focus_question();
                }
            }
            Cmd::SetText(what, how) if what == "delete" => {
                // What you were asked about, and nothing else.
                let asked = self.question.take().map(|q| q.path);
                if asked.is_some() && asked == self.path {
                    self.delete(how == "for good");
                }
            }
            Cmd::SetText(what, _) if what == "rename" => self.rename(),
            Cmd::SetText(name, value) => {
                self.s.set(&name, &value);
                self.restyle();
                views::settings::refresh();
            }
            Cmd::Info => self.info = !self.info,
            Cmd::Settings => crate::views::settings::open(self.hwnd, self.g.clone()),
            Cmd::Pin => {
                let on = self.s.yes("on-top");
                self.s.set("on-top", if on { "no" } else { "yes" });
                window::stay_on_top(self.hwnd, !on);
                views::settings::refresh();
                self.say(if on { "No longer on top" } else { "Stays on top of other windows" });
            }
            Cmd::Slides => {
                if self.kind == Kind::Picture && self.slides.is_none() {
                    self.slides = Some(Instant::now());
                    self.full.set(self.hwnd, true);
                    self.last_mouse = Instant::now() - Duration::from_secs(9);
                } else if self.slides.take().is_some() {
                    self.full.set(self.hwnd, false);
                }
            }
            Cmd::AsText => self.open_as(views::As::Text),
            Cmd::AsBytes => self.open_as(views::As::Bytes),
            Cmd::AsPicture => {
                if self.keeps_open(|a| a.run(Cmd::AsPicture)) {
                    return;
                }
                let here = self.view.as_ref().and_then(|v| v.here());
                (self.how, self.from_page) = (views::As::Itself, false);
                self.reopen();
                // The lines of the text are not the parts of the page.
                (self.spot, self.here) = (None, here);
            }
            Cmd::Edit | Cmd::Replace => {
                let Some(p) = path else { return };
                if self.how == views::As::Text || self.pending.is_some() {
                    return;
                }
                if !matches!(self.kind, Kind::Folder) && files::can_write(&p) {
                    (self.then, self.from_page) = (Some(c), true);
                    self.open_as(views::As::Text);
                } else {
                    self.say("Only files made of text can be changed here");
                }
            }
            Cmd::Link(to) => {
                // Only what opens in a browser or a mail program. A file could start a program.
                if ["http://", "https://", "mailto:"].iter().any(|s| to.starts_with(s)) {
                    files::run(&to, "");
                } else {
                    self.say("This link does not lead to a website");
                }
            }
            Cmd::Menu(items, at) => self.menu = Some(Menu::new(items, at)),
            Cmd::More(at) => self.more(at),
            Cmd::Say(s) => self.say(&s),
            _ => self.dirty = true,
        }
    }

    fn focus_question(&mut self) {
        // What can't be undone must not happen by pressing Enter.
        self.ui.focus = id("cancel");
        self.ui.ring = true;
    }

    fn delete(&mut self, for_good: bool) {
        let Some(p) = self.path.clone().filter(|_| self.kind != Kind::Folder) else { return };
        if p.starts_with(crate::archive::place()) {
            return self.say("This file is inside an archive");
        }
        // The next one is on the screen before Windows is done with this one.
        let i = self.index();
        let after =
            i.and_then(|i| self.list.get(i + 1).or_else(|| i.checked_sub(1).and_then(|i| self.list.get(i)))).cloned();
        self.leave_view();
        let turn = self.turn;
        std::thread::spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let mut done = files::delete(&p, for_good);
            // A video needs a moment until it is let go.
            for _ in 0..10 {
                if done != files::Deleted::No {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
                done = files::delete(&p, for_good);
            }
            post(move |a| match done {
                files::Deleted::Yes => {
                    a.list.retain(|q| *q != p);
                    a.store.forget(&p);
                    a.say(if for_good { "Deleted for good" } else { "Moved to the Recycle Bin" });
                    a.forget_tab(&p);
                    if a.turn == turn && !a.tabs.is_empty() {
                        if let Some(v) = &mut a.view {
                            v.forget();
                        }
                        a.close_tab();
                    } else if a.turn == turn {
                        match after {
                            Some(q) => a.open(q),
                            None => {
                                (a.view, a.path, a.pending) = (None, None, None);
                                a.set_title();
                            }
                        }
                    }
                }
                _ => {
                    let nobin = done == files::Deleted::NoBin;
                    a.say(if nobin {
                        "Not deleted. This drive has no Recycle Bin."
                    } else {
                        "Not deleted. Another program uses the file."
                    });
                    if a.turn == turn && a.view.is_none() {
                        a.reopen();
                    }
                }
            });
        });
    }

    fn more(&mut self, at: Rect) {
        let has = self.path.is_some();
        let mut m = vec![item(icons::FOLDER, "Open...", "Ctrl+O", Cmd::Open)];
        if self.in_gallery().is_some() {
            let full = self.full.on.get();
            m.push(item(icons::GALLERY, "Leave the gallery", "G", Cmd::Gallery));
            m.push(Item { on: full, ..item(icons::FULL, "Full screen", "F", Cmd::FullScreen) });
        } else if has {
            if !self.back.is_empty() {
                m.insert(0, item(icons::LEFT, "Back", "Backspace", Cmd::Back));
            }
            m.push(line());
            let own = self.view.as_ref().map(|v| v.menu()).unwrap_or_default();
            if !own.is_empty() {
                m.extend(own);
                m.push(line());
            }
            m.push(item(icons::COPY, "Copy", "Ctrl+C", Cmd::Copy));
            m.push(item(icons::LINK, "Copy path", "Ctrl+Shift+C", Cmd::CopyPath));
            m.push(item(icons::FILE, "Show in folder", "Ctrl+E", Cmd::ShowInFolder));
            m.push(item(icons::OPEN_WITH, "Open with...", "", Cmd::OpenWith));
            if matches!(self.kind, Kind::Picture | Kind::Pdf | Kind::Text | Kind::Document) {
                m.push(item(icons::PRINT, "Print...", "Ctrl+P", Cmd::Print));
            }
            self.more_deeds(&mut m);
            m.push(item(icons::DELETE, "Delete", "Del", Cmd::Delete));
            m.push(line());
            if !self.tabs.is_empty() {
                m.push(item(icons::CLOSE, "Close tab", "Ctrl+W", Cmd::Tab(TabCmd::Close)));
                m.push(item(' ', "Close other tabs", "", Cmd::Tab(TabCmd::Others)));
            }
            if !self.closed.is_empty() {
                m.push(item(icons::RESET, "Reopen closed tab", "Ctrl+Shift+T", Cmd::Tab(TabCmd::Reopen)));
            }
            let full = self.full.on.get();
            m.push(Item { on: full, ..item(icons::FULL, "Full screen", "F", Cmd::FullScreen) });
            m.push(Item { on: self.info, ..item(icons::INFO, "Details", "I", Cmd::Info) });
        }
        let on = self.s.yes("on-top");
        m.push(Item { on, ..item(icons::PIN, "Stay on top", "Ctrl+T", Cmd::Pin) });
        m.push(item(icons::SETTINGS, "Settings", "Ctrl+,", Cmd::Settings));
        self.menu = Some(Menu::new(m, at));
        self.dirty = true;
    }

    // -------------------------------------------------------- the picture of the window

    /// The picture goes up to the edges, and the title lies over it.
    fn over(&self) -> bool {
        !self.info && !self.full.on.get() && self.view.as_ref().is_some_and(|v| v.shape().is_some())
    }

    /// The shape of what is shown, if all of it can be seen.
    fn fits(&mut self) -> Option<Shape> {
        let v = self.view.as_mut()?;
        let s = v.shape().filter(|s| s.w > 0.0)?;
        let v = v.as_any();
        let zoomed = v.downcast_ref::<PictureView>().is_some_and(|v| v.is_zoomed())
            || v.downcast_ref::<PictureView>().is_some_and(|v| v.crop.is_some())
            || v.downcast_ref::<VideoView>().is_some_and(|v| v.is_zoomed());
        (!zoomed).then_some(s)
    }

    /// Remembers the size if somebody has changed it since it was set.
    fn see_size(&mut self) {
        let Some((set, area)) = self.set else { return };
        let r = self.full.placement(self.hwnd).r;
        let size = |r: &RECT| (r.right - r.left, r.bottom - r.top);
        if size(&r) != size(&set) {
            self.place = Some(window::Place { r, area, ..self.place.unwrap_or_default() });
            self.set = Some((r, area));
        }
    }

    /// The next file of this kind opens the way this one was left.
    fn keep_place(&mut self) {
        self.see_size();
        let now = self.full.placement(self.hwnd);
        let room = room_of(self.path.as_ref().map(|_| self.kind));
        let before = if room == self.room { self.place } else { window::Place::read(self.s.text(room)) };
        // Going through pictures by itself is not how the next one should open.
        let full = now.full && self.slides.is_none();
        let mut p = window::Place { max: now.max, full, ..before.unwrap_or_default() };
        if let Some(r) = p.chosen(0.0).filter(|_| room == self.room) {
            // As large as it was chosen, where the window is now.
            let (dx, dy) = (now.r.left + now.r.right - r.left - r.right, now.r.top + now.r.bottom - r.top - r.bottom);
            p.r =
                RECT { left: r.left + dx / 2, top: r.top + dy / 2, right: r.right + dx / 2, bottom: r.bottom + dy / 2 };
        }
        if room == "window" {
            p.r = now.r;
        }
        self.s.set(room, &p.write());
        self.s.set(
            self.room,
            &self.place.filter(|_| room != self.room).map_or(self.s.text(self.room).into(), |p| p.write()),
        );
    }

    /// The window gets the size of what is in it, or the one that was chosen for this kind of file.
    fn take_shape(&mut self) {
        let shape = self.view.as_ref().and_then(|v| v.shape());
        // It was turned, or a video has said how large it is.
        if shape != self.shape && self.pending.is_none() {
            self.shape = shape;
            self.shape_due = true;
        }
        if !self.shape_due || self.held || self.pressed || self.full.on.get() || self.was_max {
            return;
        }
        // A video that has not said yet how large it is.
        if self.view.is_none() || shape.is_some_and(|s| s.w == 0.0) {
            return;
        }
        self.shape_due = false;
        if !window::is_free(self.hwnd) {
            self.set = None;
            return;
        }
        self.see_size();
        let room = room_of(Some(self.kind));
        let new = room != self.room || self.set.is_none() || std::mem::take(&mut self.grown);
        if room != self.room {
            if let Some(p) = self.place {
                self.s.set(self.room, &p.write());
            }
            self.room = room;
            self.place = window::Place::read(self.s.text(room));
        }
        let area = shape.map_or(0.0, |s| s.w * s.h);
        let chosen = self.place.and_then(|p| p.chosen(area));
        let size = match (shape.filter(|_| self.s.yes("window-fits") && !self.info), chosen) {
            (Some(s), Some(r)) => window::Size::Like(s, r),
            (Some(s), None) => window::Size::Natural(s),
            // From one page to the next it stays as it is.
            _ if !new && shape.is_none() => return,
            (None, Some(r)) => window::Size::Chosen(r),
            (None, None) => window::Size::Usual(match self.kind {
                Kind::Audio => (440.0, 740.0),
                Kind::Pdf | Kind::Document | Kind::Text => (980.0, 1100.0),
                _ => (1200.0, 800.0),
            }),
        };
        // The first time it opens where it was the last time.
        let around = chosen.filter(|_| self.set.is_none()).unwrap_or_else(|| window::outer(self.hwnd));
        self.set = Some((window::fit(self.hwnd, size, around), area));
    }

    /// The gallery of a small picture needs more room than the picture.
    pub fn make_room(&mut self) {
        let ((w, h), s) = (window::client(self.hwnd), self.scale());
        let small = (w as f32) < 900.0 * s || (h as f32) < 600.0 * s;
        if !small || self.full.on.get() || self.was_max || !window::is_free(self.hwnd) {
            return;
        }
        self.see_size();
        let area = self.set.map_or(0.0, |s| s.1);
        self.grown = true;
        let size = window::Size::Usual(((w as f32 / s).max(1100.0), (h as f32 / s).max(760.0)));
        self.set = Some((window::fit(self.hwnd, size, window::outer(self.hwnd)), area));
    }

    pub fn slides_end(&mut self) {
        self.slides = None;
    }

    pub fn look_at_folder_again(&mut self) {
        self.disk_facts = None;
        if let Some(p) = self.path.clone() {
            self.read_folder(p);
        }
    }

    fn area(&self, w: f32, h: f32) -> Rect {
        let top = if self.full.on.get() || self.over() { 0.0 } else { TITLE_BAR };
        let side = if self.info && self.path.is_some() && w > 560.0 { 280.0 } else { 0.0 };
        rect(0.0, top, w - side, (h - top).max(1.0))
    }

    pub fn paint(&mut self) {
        if self.try_paint(true).is_err() {
            // Once can happen, for example while the window changes its size. Again and again is something else.
            self.bad_paints += 1;
            if self.g.lost() || self.bad_paints == 3 {
                self.make_new();
            }
            self.next = Some(Instant::now() + Duration::from_millis(if self.bad_paints > 3 { 1000 } else { 50 }));
        } else {
            self.bad_paints = 0;
        }
    }

    /// The driver was updated, or the graphics card went away: everything is made again.
    pub fn make_new(&mut self) {
        // The player has lost its own part too.
        let video = self.player.is_some();
        let spot = self.view.as_ref().and_then(|v| v.spot());
        if video {
            self.leave_view();
            self.player = None;
            self.jobs();
        }
        let Ok(g) = Gfx::new(true).or_else(|_| Gfx::new(false)) else { return };
        // Without one there is nothing to see. But what was written is not thrown away.
        if self.move_to(g).is_err() && !self.any_unsaved() {
            std::process::exit(1);
        }
        if video && self.view.is_none() {
            self.reopen();
            self.spot = spot;
        }
    }

    /// From here on another graphics card draws. What is open stays as it is.
    fn move_to(&mut self, g: Gfx) -> Result<()> {
        let g = Rc::new(g);
        let new = Surface::new(&g, self.hwnd, self.size.0, self.size.1, !self.surf().top)?;
        let from = self.surf().dc.clone();
        let carry = |b: &windows::Win32::Graphics::Direct2D::ID2D1Bitmap1| carry(&from, &new.dc, b);
        let tabs = self
            .tabs
            .iter_mut()
            .flat_map(|t| t.view.iter_mut().chain(t.back.iter_mut().filter_map(|b| b.view.as_mut())));
        for v in self.view.iter_mut().chain(self.back.iter_mut().filter_map(|b| b.view.as_mut())).chain(tabs) {
            v.renew(&carry);
        }
        if let Some((s, g, _)) = self.old.take() {
            s.leave(&g);
        }
        let old = self.surface.replace(new).unwrap();
        self.old = Some((old, std::mem::replace(&mut self.g, g), Instant::now()));
        if self.film != 0 {
            self.show_video(self.film);
        }
        // So that the video is put in its place too.
        self.size = (0, 0);
        self.paint();
        Ok(())
    }

    pub fn try_paint(&mut self, show: bool) -> Result<Option<Vec<u8>>> {
        let begun = Instant::now();
        self.take_shape();
        let (w, h) = window::client(self.hwnd);
        self.dirty = false;
        self.next = None;
        if w == 0 || h == 0 {
            return Ok(None);
        }
        self.surface.as_mut().unwrap().resize(w, h)?;
        let s = self.scale();
        let before = (self.size, self.video_room());
        self.size = (w, h);
        let area = self.area(w as f32 / s, h as f32 / s);
        let room = self.video_room();
        if before.1 != room || before.0 != self.size {
            self.place_video(room, area, s);
        }
        let dt = self.last_paint.elapsed().as_secs_f32().min(0.05);
        self.last_paint = begun;
        self.ui.begin(dt);
        self.ui.modal = self.question.is_some();
        let mut p = self.surf().begin()?;
        p.units(s);
        let whole = rect(0.0, 0.0, w as f32 / s, h as f32 / s);
        let mut asked = vec![];
        let hole = self.view.as_ref().is_some_and(|v| v.has_hole());
        let page = self.t.page;
        let over = self.over();
        let dark = self.full.on.get() && matches!(self.kind, Kind::Picture | Kind::Video);
        // Words are read on a plain ground. Around a picture, and in an empty window, the glass can be seen.
        let ground = if self.glass && !dark && !self.info && (over || self.path.is_none()) {
            page.alpha(0.3)
        } else if (dark || over) && !self.t.contrast {
            BLACK
        } else {
            page
        };
        if hole {
            if area.y > 0.0 {
                p.fill(rect(0.0, 0.0, whole.w, area.y), page);
            }
            if area.right() < whole.w {
                p.fill(rect(area.right(), 0.0, whole.w - area.right(), whole.h), page);
            }
        } else {
            p.replace(ground);
        }
        let video = matches!(self.kind, Kind::Video | Kind::Picture);
        // Does anybody need the buttons?
        let rests = self.last_mouse.elapsed().as_millis() > 2000;
        let on_it = self.ui.hot != 0;
        let hides = self.view.as_ref().is_some_and(|v| v.hides_bar()) && self.s.text("bar") == "rests" && video;
        let want = !hides
            || !rests
            || (on_it && !self.full.on.get())
            || self.menu.is_some()
            || self.ui.ring
            || self.ui.active != 0;
        let bar = self.ui.fade(id("the bar"), want as u8 as f32, if want { 100.0 } else { 250.0 });
        let t = self.t.clone();
        let labels = if self.takes_tabs() { self.labels() } else { vec![] };
        let tab = self.tab;
        let gallery = self.in_gallery().map(|g| g.len());
        let to_gallery = gallery.is_some() || self.has_gallery();
        let title = if self.path.is_some() { self.name() } else { "OddViewer".to_string() };
        let mut st = Stage {
            pen: Pen { g: &self.g, p, ui: &mut self.ui, t: &t },
            area,
            scale: s,
            s: &self.s,
            cmds: &mut asked,
            bar,
            full: self.full.on.get(),
            over,
            ground,
        };
        let mut again: Option<f64> = None;
        if let Some(v) = &mut self.view {
            // A dark picture has light words over it, also in the light look.
            v.paint(&mut st);
            if self.kind == Kind::Picture && v.shape().is_some() && v.hides_bar() && !self.s.yes("photo-bar") {
                if self.list.len() > 1 {
                    side_buttons(&mut st);
                }
            } else {
                v.bar(&mut st);
            }
            again = v.moves();
        } else if self.path.is_none() {
            empty(&mut st);
        } else if self.pending.is_some_and(|p| p.elapsed().as_millis() > 400) {
            st.say("", "Opening...");
        }
        if self.pending.is_some() {
            again = Some(again.unwrap_or(0.1).min(0.1));
        }
        let Stage { mut pen, cmds, .. } = st;
        // The title bar. Over a picture it comes and goes with the other buttons.
        let light = t.over();
        if over {
            pen.p.opacity.set(bar);
            pen.t = &light;
            if t.contrast {
                pen.p.fill(rect(0.0, 0.0, whole.w, TITLE_BAR), page);
            } else if bar > 0.0 {
                pen.p.shade(rect(0.0, 0.0, whole.w, 72.0), 0.6);
            }
        }
        tabs::keep_free(0.0, 0.0, s);
        if !self.full.on.get() {
            let t = pen.t;
            title_buttons(&mut pen, self.hwnd, whole.w, 3, self.active);
            let several = labels.len() > 1;
            // At the left there is the way to all of them.
            let x = if to_gallery { 40.0 } else { 12.0 };
            if to_gallery {
                let on = gallery.is_some();
                let name = if on { "Back to the picture (G)" } else { "Gallery (G)" };
                if pen.icon_button("gallery", icons::GALLERY, rect(4.0, 0.0, 32.0, 32.0), name, false, true) {
                    cmds.push(Cmd::Gallery);
                }
                tabs::keep_free(0.0, 38.0, s);
            }
            let name = title;
            let room = whole.w - 3.0 * BUTTON - 12.0 - x;
            // Songs are counted without the pictures of covers between them.
            let song = self.kind == Kind::Audio;
            let counts =
                |p: &&PathBuf| !song || Some(*p) == self.path.as_ref() || files::kind_by_name(p) == Some(Kind::Audio);
            let count = match self
                .path
                .as_ref()
                .filter(|_| gallery.is_none())
                .and_then(|p| self.list.iter().filter(counts).position(|q| q == p))
            {
                Some(i) if self.list.iter().filter(counts).nth(1).is_some() && !several => {
                    let all = self.list.iter().filter(counts).count() as u64;
                    format!("{} of {}", files::number_words(i as u64 + 1), files::number_words(all))
                }
                _ => gallery.map(|n| files::number_words(n as u64)).unwrap_or_default(),
            };
            let count = if !several && self.view.as_ref().is_some_and(|v| v.unsaved()) {
                "Not saved".to_string()
            } else {
                count
            };
            let cw = if count.is_empty() { 0.0 } else { pen.g.width(&count, SMALL) + 12.0 };
            let nw = pen.g.width(&name, SMALL).ceil().min((room - cw).max(40.0));
            let ink = if self.active { t.text } else { t.muted };
            let mut end = x + nw;
            if several {
                end = tabs::draw(&mut pen, &labels, tab, whole.w, self.active, cmds);
            } else {
                pen.p.text(pen.g, &name, SMALL, rect(x, 0.0, nw + 1.0, TITLE_BAR), Align::Left, ink);
            }
            if !labels.is_empty() && whole.w - 3.0 * BUTTON - end > 40.0 {
                let from = if several { 0.0 } else { end + 6.0 };
                end = tabs::plus(&mut pen, end + 6.0, cmds);
                tabs::keep_free(from, end, s);
            }
            if cw > 0.0 && whole.w - 3.0 * BUTTON - 12.0 > end + cw {
                pen.p.text(pen.g, &count, SMALL, rect(end + 12.0, 0.0, cw, TITLE_BAR), Align::Left, t.quiet);
            }
        }
        pen.p.opacity.set(1.0);
        pen.t = &t;
        if area.right() < whole.w {
            let r = rect(area.right(), area.y, whole.w - area.right(), area.h);
            if self.disk_facts.as_ref().map(|f| &f.0) != self.path.as_ref() {
                let p = self.path.clone().unwrap_or_default();
                self.disk_facts = Some((p.clone(), 0, None));
                std::thread::spawn(move || {
                    let Ok(m) = std::fs::metadata(&p) else { return };
                    post(move |a| {
                        if a.disk_facts.as_ref().is_some_and(|f| f.0 == p) {
                            a.disk_facts = Some((p, m.len(), m.modified().ok()));
                        }
                    });
                });
            }
            let own = self.view.as_ref().map(|v| v.facts()).unwrap_or_default();
            facts(&mut pen, r, self.disk_facts.as_ref().unwrap(), own, cmds);
        }
        // A short word at the bottom
        if let Some((words, since)) = &self.note {
            let age = since.elapsed().as_secs_f32();
            if age < 4.0 {
                let f = if pen.ui.animate { (age / 0.14).min(1.0).min((4.0 - age) / 0.15) } else { 1.0 };
                let w = (pen.g.width(words, TEXT) + 32.0).clamp(120.0, whole.w - 16.0);
                let y = area.bottom() - 12.0 - 40.0 - (BAR + 8.0) * if self.view.is_some() { bar } else { 0.0 };
                let r = rect((area.x + (area.w - w) / 2.0).round(), y.round(), w, 40.0);
                pen.p.opacity.set(f);
                pen.p.round(r, 8.0, t.popup);
                pen.p.text(pen.g, words, TEXT, r.inset2(16.0, 0.0), Align::Center, t.text);
                pen.p.opacity.set(1.0);
                let soon = match pen.ui.animate {
                    true if !(0.14..=3.8).contains(&age) => 0.0,
                    true => 0.05,
                    false => 4.01 - age as f64,
                };
                again = Some(again.unwrap_or(soon).min(soon));
            } else {
                self.note = None;
            }
        }
        if let Some(m) = &mut self.menu
            && let Some(c) = draw_menu(&mut pen, m, whole)
        {
            self.menu = None;
            cmds.push(c);
        }
        if let Some(q) = &mut self.question {
            pen.p.fill(whole, BLACK.alpha(if t.dark { 0.5 } else { 0.3 }));
            pen.ui.ground(whole, "question");
            let w = 448f32.min(whole.w - 16.0);
            let high = if q.text.is_empty() { 0.0 } else { pen.g.height(&q.text, TEXT, w - 48.0) };
            let above = if q.field.is_some() { 32.0 + if high > 0.0 { 8.0 } else { 0.0 } } else { 0.0 };
            let h = 24.0 + 28.0 + 8.0 + above + high + 24.0 + 32.0 + 24.0;
            let r = rect(((whole.w - w) / 2.0).round(), ((whole.h - h) / 2.0).round(), w, h);
            pen.p.round(r, 8.0, if t.dark { rgb(0x2c2c2c) } else { rgb(0xf9f9f9) });
            pen.p.text(pen.g, &q.title, SUBTITLE, rect(r.x + 24.0, r.y + 22.0, w - 48.0, 28.0), Align::Left, t.text);
            if let Some(f) = &mut q.field
                && pen.field("answer field", f, rect(r.x + 24.0, r.y + 60.0, w - 48.0, 32.0), "Name").changed
            {
                q.text.clear();
            }
            let under = rect(r.x + 24.0, r.y + 60.0 + above, w - 48.0, high);
            pen.p.lines(pen.g, &q.text, TEXT, under, Align::Left, t.text);
            let y = r.bottom() - 24.0 - 32.0;
            let red = if t.dark { (rgb(0xff99a4), BLACK) } else { (rgb(0xc42b1c), WHITE) };
            let red = if t.contrast || q.other.is_some() || q.field.is_some() || q.button == "Download" {
                (t.accent, t.on_accent)
            } else {
                red
            };
            let mut left = r.right() - 24.0 - 200.0;
            if let Some((words, cmd)) = &q.other {
                if pen.button("other", words, rect(left, y, 96.0, 32.0), false) {
                    cmds.push(cmd.clone());
                }
                left -= 104.0;
            }
            if pen.button_in("answer", q.button, rect(left, y, 96.0, 32.0), Some(red)) {
                cmds.push(q.cmd.clone());
            }
            if pen.button("cancel", "Cancel", rect(r.right() - 24.0 - 96.0, y, 96.0, 32.0), false) {
                cmds.insert(0, Cmd::SetText("".into(), "".into()));
            }
        }
        pen.draw_tip(whole);
        self.ui.end();
        views::readable::keep(self.hwnd, &self.ui);
        self.surf().end(false)?;
        let shot = if show { None } else { Some(self.surf().read(&self.g)?) };
        if show {
            unsafe {
                self.surf().swap.Present(0, windows::Win32::Graphics::Dxgi::DXGI_PRESENT(0)).ok()?;
            }
        }
        if self.ui.again {
            self.dirty = true;
        }
        // When to look again by itself.
        let mut soon = |s: f64| again = Some(again.map_or(s, |a: f64| a.min(s)));
        if self.ui.tip_waits() {
            soon(0.53);
        }
        if hides && !rests {
            soon(2.02 - self.last_mouse.elapsed().as_secs_f64().min(2.0));
        }
        if self.old.is_some() {
            soon(0.07);
        }
        if self.away.is_some() {
            soon(0.035);
        }
        if self.kind == Kind::Video && self.pressed || self.space.is_some() {
            soon(0.05);
        }
        if self.slides.is_some() {
            soon(0.2);
        }
        if self.test.is_some() {
            soon(0.005);
        }
        self.next = again.map(|s| begun + Duration::from_secs_f64(s));
        for c in asked {
            if c == Cmd::SetText("".into(), "".into()) {
                self.question = None;
                self.dirty = true;
            } else {
                self.run(c);
            }
        }
        if self.shown && self.last_mouse.elapsed().as_millis() > 1900 {
            // Hides the pointer without waiting for it to move.
            let c = self.cursor();
            if c == Cursor::Hidden && self.ui.inside {
                window::set_cursor(c);
            }
        }
        if self.test.is_some() {
            self.paint_times.push(begun.elapsed().as_secs_f32() * 1000.0);
            self.pause = self.pause.max(self.drawn_at.elapsed().as_secs_f32() * 1000.0);
            self.drawn_at = Instant::now();
        }
        Ok(shot)
    }

    fn place_video(&mut self, room: (u32, u32), area: Rect, s: f32) {
        if let Some(p) = &self.player {
            p.resize(room.0, room.1);
        }
        unsafe {
            let _ = self.surf().video.SetOffsetX2((area.x * s).round());
            let _ = self.surf().video.SetOffsetY2((area.y * s).round());
            let _ = self.g.comp.Commit();
        }
    }

    pub fn video_offset(&self) -> (i32, i32) {
        let a = self.area(self.size.0 as f32 / self.scale(), self.size.1 as f32 / self.scale());
        ((a.x * self.scale()).round() as i32, (a.y * self.scale()).round() as i32)
    }

    pub fn window_size(&self) -> (u32, u32) {
        self.size
    }

    pub fn player(&self) -> Option<Rc<Player>> {
        self.player.clone()
    }

    pub fn mouse(&mut self, what: &str, x: i32, y: i32) {
        match what {
            "move" => self.mouse_move(x, y),
            "press" => self.press(x, y),
            _ => self.release(x, y),
        }
    }

    pub fn turn_wheel(&mut self, x: i32, y: i32, by: f32) {
        self.wheel(x, y, 0.0, by);
    }

    pub fn type_text(&mut self, text: &str) {
        for c in text.chars() {
            if self.ui.in_field() {
                self.ui.typed.push(Typed::Char(c));
            } else if let Some(v) = &mut self.view {
                v.typed(c);
            }
        }
        self.dirty = true;
    }

    pub fn gfx(&self) -> Rc<Gfx> {
        self.g.clone()
    }

    pub fn list_len(&self) -> usize {
        self.list.len()
    }
}

/// The next and the one before, where the mouse comes near the side. For photos without a bar.
fn side_buttons(st: &mut Stage) {
    let a = st.area;
    let near = 72f32.min(a.w / 4.0);
    let y = (a.y + a.h / 2.0 - 20.0).round();
    for (name, icon, x, cmd) in [
        ("Previous (Left)", icons::LEFT, a.x + 12.0, Cmd::Step(-1)),
        ("Next (Right)", icons::RIGHT, a.right() - 52.0, Cmd::Step(1)),
    ] {
        let r = rect(x, y, 40.0, 40.0);
        let mouse = &st.pen.ui;
        let is = mouse.inside && mouse.y > a.y + 48.0 && (mouse.x - (x + 20.0)).abs() < near;
        let f = st.pen.ui.fade(id((name, "near")), is as u8 as f32, 120.0) * st.bar;
        if f <= 0.0 && !views::readable::asked() {
            continue;
        }
        st.pen.p.opacity.set(f);
        st.pen.p.round(r, 8.0, st.pen.t.popup.alpha(0.86));
        if st.pen.icon_button(name, icon, r.inset(4.0), name, false, true) {
            st.cmds.push(cmd);
        }
        st.pen.p.opacity.set(1.0);
    }
}

fn empty(st: &mut Stage) {
    let a = st.area;
    let y = (a.y + a.h * 0.40).round();
    let (g, t) = (st.pen.g, st.pen.t);
    st.pen.p.text(g, "Drop files here", SUBTITLE, rect(a.x, y, a.w, 28.0), Align::Center, t.text);
    let words = "Pictures, videos, sounds, PDFs, code, and nearly every other file.";
    let w = 360f32.min(a.w - 32.0);
    let h = st.pen.p.lines(g, words, TEXT, rect(a.x + (a.w - w) / 2.0, y + 32.0, w, 60.0), Align::Center, t.quiet);
    let r = rect((a.x + a.w / 2.0 - 60.0).round(), y + 32.0 + h + 16.0, 120.0, 32.0);
    if st.pen.button("choose", "Choose files", r, true) {
        st.cmds.push(Cmd::Open);
    }
    let r = rect(a.right() - 44.0, a.bottom() - 44.0, 32.0, 32.0);
    if st.pen.icon_button("settings", icons::SETTINGS, r, "Settings (Ctrl+,)", false, true) {
        st.cmds.push(Cmd::Settings);
    }
}

fn facts(
    pen: &mut Pen,
    r: Rect,
    disk: &(PathBuf, u64, Option<std::time::SystemTime>),
    own: Vec<(String, String)>,
    cmds: &mut Vec<Cmd>,
) {
    let t = pen.t;
    pen.ui.ground(r, "Details");
    pen.p.fill(rect(r.x, r.y, r.w, r.h), t.page);
    pen.p.text(pen.g, "Details", STRONG, rect(r.x + 16.0, r.y + 8.0, 150.0, 32.0), Align::Left, t.text);
    if pen.icon_button(
        "close details",
        icons::CLOSE,
        rect(r.right() - 40.0, r.y + 8.0, 32.0, 32.0),
        "Close (I)",
        false,
        true,
    ) {
        cmds.push(Cmd::Info);
    }
    let mut all = vec![("Name".to_string(), disk.0.file_name().unwrap_or_default().to_string_lossy().into_owned())];
    all.extend(own);
    if disk.1 > 0 {
        all.push(("File size".into(), files::size_words(disk.1)));
    }
    if let Some(when) = disk.2 {
        all.push(("Changed".into(), files::date_words(when)));
    }
    if let Some(p) = disk.0.parent() {
        all.push(("Folder".into(), p.to_string_lossy().into_owned()));
    }
    let mut y = r.y + 48.0;
    pen.p.clip(rect(r.x, r.y + 44.0, r.w, r.h - 44.0));
    for (i, (name, value)) in all.iter().enumerate() {
        let h = pen.g.height(value, TEXT, r.w - 32.0);
        let row = rect(r.x + 8.0, y, r.w - 16.0, h + 26.0);
        let key = id(("fact", i));
        pen.ui.add(key, row, Role::Row, &format!("{name}: {value}"));
        let f = pen.ui.fade(key, (pen.ui.hot == key) as u8 as f32, 100.0);
        pen.p.round(row, 4.0, t.hover.alpha(f));
        pen.p.text(pen.g, name, SMALL, rect(r.x + 16.0, y + 3.0, r.w - 32.0, 16.0), Align::Left, t.quiet);
        pen.p.lines(pen.g, value, TEXT, rect(r.x + 16.0, y + 19.0, r.w - 32.0, h), Align::Left, t.text);
        pen.ring(key, row, 4.0);
        if pen.ui.was_clicked(key) && files::copy_text(value) {
            cmds.push(Cmd::Say(format!("{name} copied")));
        }
        y += h + 30.0;
    }
    pen.p.unclip();
}

/// The buttons of the window: all three, or only the one that closes it.
pub fn title_buttons(pen: &mut Pen, hwnd: HWND, w: f32, many: usize, active: bool) {
    let t = pen.t;
    let max = unsafe { IsZoomed(hwnd).as_bool() };
    let buttons = [
        ("Close", icons::CLOSE, SC_CLOSE),
        if max { ("Restore", icons::RESTORE, SC_RESTORE) } else { ("Maximize", icons::MAXIMIZE, SC_MAXIMIZE) },
        ("Minimize", icons::MINIMIZE, SC_MINIMIZE),
    ];
    for (i, (name, icon, what)) in buttons.into_iter().take(many).enumerate() {
        let r = rect(w - (i + 1) as f32 * BUTTON, 0.0, BUTTON, TITLE_BAR);
        let key = id(("title", i));
        pen.ui.add(key, r, Role::Button, name);
        let f = pen.ui.fade(key, (pen.ui.hot == key) as u8 as f32, 80.0);
        let (ground, ink) = if i == 0 { (rgb(0xc42b1c), t.text.mix(WHITE, f)) } else { (t.hover, t.text) };
        pen.p.fill(r, ground.alpha(f));
        pen.p.icon(pen.g, icon, 10.0, r, if active { ink } else { t.muted.mix(ink, f) });
        pen.ring(key, r.inset(3.0), 2.0);
        if pen.ui.was_clicked(key) {
            unsafe {
                let _ = PostMessageW(Some(hwnd), WM_SYSCOMMAND, WPARAM(what as usize), LPARAM(0));
            }
        }
    }
}

pub fn draw_menu(pen: &mut Pen, m: &mut Menu, whole: Rect) -> Option<Cmd> {
    let t = pen.t;
    let row = |i: &Item| if i.cmd == Cmd::Nothing { 9.0 } else { 32.0 };
    let icons_there = m.items.iter().any(|i| i.icon != ' ' || i.on);
    let left = if icons_there { 40.0 } else { 14.0 };
    let words = m.items.iter().map(|i| pen.g.width(&i.text, TEXT)).fold(0.0, f32::max);
    let keys = m.items.iter().map(|i| pen.g.width(i.keys, SMALL)).fold(0.0, f32::max);
    let w = (left + words + if keys > 0.0 { keys + 32.0 } else { 0.0 } + 20.0)
        .clamp(120.0, (whole.w - 8.0).min(420.0))
        .round();
    let high: f32 = m.items.iter().map(row).sum::<f32>() + 8.0;
    let h = high.min(whole.h - 8.0);
    let pointer = m.at.w == 0.0;
    let x = if pointer { m.at.x } else { m.at.x + m.at.w / 2.0 - w / 2.0 };
    let below = m.at.bottom() + if pointer { 0.0 } else { 8.0 };
    let above = m.at.y - h - if pointer { 0.0 } else { 8.0 };
    let y = if below + h <= whole.h - 4.0 {
        below
    } else if above >= 4.0 {
        above
    } else {
        whole.h - h - 4.0
    };
    let r = rect(x.clamp(4.0, (whole.w - w - 4.0).max(4.0)).round(), y.max(4.0).round(), w, h);
    m.scroll = m.scroll.clamp(0.0, high - h);
    let f = if pen.ui.animate { (m.since.elapsed().as_secs_f32() / 0.08).min(1.0) } else { 1.0 };
    if f < 1.0 {
        pen.ui.again = true;
    }
    pen.p.opacity.set(f);
    pen.p.round(r, 8.0, t.popup);
    if t.contrast {
        pen.p.outline(r, 8.0, 1.0, t.line);
    }
    pen.ui.ground(r, "Menu");
    pen.p.clip(r);
    let mut y = r.y + 4.0 - m.scroll;
    let mut out = None;
    for (i, item) in m.items.iter().enumerate() {
        if item.cmd == Cmd::Nothing {
            pen.p.fill(rect(r.x + 12.0, y + 4.0, w - 24.0, 1.0), t.line.alpha(1.6));
            y += 9.0;
            continue;
        }
        let b = rect(r.x + 4.0, y, w - 8.0, 32.0);
        let key = id(("menu", i));
        pen.ui.add(key, b.overlap(&r), Role::Menu, &item.text);
        if item.on {
            pen.ui.state(Some(true), 0.0);
        }
        if pen.ui.hot == key {
            m.chosen = usize::MAX;
        }
        if pen.ui.hot == key || m.chosen == i {
            pen.p.round(b, 4.0, t.hover);
        }
        let icon = if item.on { icons::CHECK } else { item.icon };
        if icon != ' ' {
            pen.p.icon(pen.g, icon, 14.0, rect(b.x + 6.0, b.y, 24.0, 32.0), if item.on { t.accent } else { t.text });
        }
        pen.p.text(pen.g, &item.text, TEXT, rect(r.x + left, y, w - left - 12.0, 32.0), Align::Left, t.text);
        pen.p.text(pen.g, item.keys, SMALL, rect(r.x + left, y, w - left - 14.0, 32.0), Align::Right, t.quiet);
        if pen.ui.was_clicked(key) {
            out = Some(item.cmd.clone());
        }
        y += 32.0;
    }
    pen.p.unclip();
    pen.p.opacity.set(1.0);
    out
}
