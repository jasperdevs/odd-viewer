//! The settings, and the window of the first start. Both are small windows of their own.

use crate::app::{Menu, draw_menu, point, title_buttons};
use crate::gfx::*;
use crate::picture::Pixels;
use crate::settings::Settings;
use crate::theme::*;
use crate::ui::*;
use crate::view::*;
use crate::window::{self, TITLE_BAR};
use crate::{files, register, update};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Gdi::ValidateRect;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const PROJECT: &str = "https://github.com/jasperdevs/odd-viewer";
const RELEASES: &str = "https://github.com/jasperdevs/odd-viewer/releases/latest";
const SMALLTITLE: f32 = 220.0;

#[derive(Clone, Copy, PartialEq)]
enum Does {
    Associate,
    Terminal,
    Backup,
    Restore,
    Reset,
    Look,
    Get,
    Go(&'static str),
}

enum Control {
    Switch(&'static str),
    Choice(&'static str, &'static [(&'static str, &'static str)]),
    /// On or off, but not something in the file of settings.
    State(Does),
    Button(&'static str, Does),
    /// The whole row is a button that leads somewhere.
    Link(Does),
    Keys(&'static str),
    Updates,
}

struct Row {
    page: usize,
    part: &'static str,
    icon: char,
    title: &'static str,
    text: &'static str,
    control: Control,
}

const PAGES: [(&str, char); 6] = [
    ("General", icons::SETTINGS),
    ("Pictures", icons::PICTURE),
    ("Videos and sounds", icons::VIDEO),
    ("Text and code", icons::CODE),
    ("Keys", icons::KEYBOARD),
    ("About", icons::INFO),
];

const fn row(
    page: usize,
    part: &'static str,
    icon: char,
    title: &'static str,
    text: &'static str,
    control: Control,
) -> Row {
    Row { page, part, icon, title, text, control }
}

const fn key(part: &'static str, title: &'static str, keys: &'static str) -> Row {
    row(4, part, ' ', title, "", Control::Keys(keys))
}

use Control::*;

const ROWS: &[Row] = &[
    row(
        0,
        "Startup",
        icons::FILE,
        "Files that OddViewer opens",
        "Windows shows a list, and you choose there.",
        Button("Choose", Does::Associate),
    ),
    row(
        0,
        "Startup",
        icons::PICTURE,
        "Preview with Space",
        "Space shows the file you chose in the Explorer. A small part of OddViewer starts with Windows for it.",
        Switch("space-preview"),
    ),
    row(
        0,
        "Startup",
        icons::WINDOW,
        "One window",
        "A file you open takes the place of the one before.",
        Switch("one-window"),
    ),
    row(0, "Startup", icons::CONTENTS, "Tabs", "Text, documents, tables, and PDFs share one window.", Switch("tabs")),
    row(
        0,
        "Startup",
        icons::CLOSE,
        "Close when you click away",
        "A click outside closes the window. Not in full screen, with several tabs, or when something is not saved.",
        Switch("click-away"),
    ),
    row(
        0,
        "Startup",
        icons::PIN,
        "Stay on top",
        "The window lies over all others, but not when it fills the screen.",
        Switch("on-top"),
    ),
    row(0, "Startup", icons::CODE, "Use in the terminal", "Type oddviewer in any new terminal.", State(Does::Terminal)),
    row(
        0,
        "Appearance",
        icons::THEME,
        "Look",
        "Light, dark, or the same as Windows.",
        Choice("theme", &[("system", "Same as Windows"), ("light", "Light"), ("dark", "Dark")]),
    ),
    row(
        0,
        "Appearance",
        icons::FLIP,
        "Animations",
        "Buttons and menus fade in and out. Without it, all is there at once.",
        Switch("animations"),
    ),
    row(
        0,
        "Appearance",
        icons::SLIDERS,
        "Bar with the tools",
        "Over videos, and over photos if they have one.",
        Choice("bar", &[("rests", "Hides by itself"), ("always", "Always there")]),
    ),
    row(
        0,
        "Appearance",
        icons::PICTURE,
        "Bar under photos",
        "Without it, a right-click has everything.",
        Switch("photo-bar"),
    ),
    row(
        0,
        "Appearance",
        icons::WINDOW,
        "Window fits the picture",
        "It takes the shape of each picture and video.",
        Switch("window-fits"),
    ),
    row(
        0,
        "Appearance",
        icons::PICTURE,
        "See-through window",
        "Around a small picture you see what is behind, and not black.",
        Switch("glass"),
    ),
    row(0, "Files", icons::REPEAT, "Go around", "After the last file comes the first one again.", Switch("around")),
    row(
        0,
        "Files",
        icons::DELETE,
        "Ask before deleting",
        "Files go to the Recycle Bin either way.",
        Switch("ask-delete"),
    ),
    row(
        0,
        "Back up and reset",
        icons::SAVE,
        "Save your settings",
        "One small file for another PC, or for later.",
        Button("Save", Does::Backup),
    ),
    row(
        0,
        "Back up and reset",
        icons::FOLDER,
        "Load your settings",
        "Takes the place of what is set now.",
        Button("Load", Does::Restore),
    ),
    row(
        0,
        "Back up and reset",
        icons::RESET,
        "Reset",
        "Sets everything back to how it was at the start.",
        Button("Reset", Does::Reset),
    ),
    row(
        1,
        "Opening",
        icons::FIT,
        "Size",
        "How large a picture is when it opens.",
        Choice("zoom", &[("fit", "Fits the window"), ("actual", "Full size")]),
    ),
    row(
        1,
        "Opening",
        icons::PIN,
        "Keep the size",
        "The next picture opens at the same size and place.",
        Switch("keep-zoom"),
    ),
    row(
        1,
        "Looking",
        icons::MOUSE,
        "Mouse wheel",
        "With Ctrl it always changes the size.",
        Choice("wheel", &[("zoom", "Larger and smaller"), ("next", "Next and previous")]),
    ),
    row(
        1,
        "Looking",
        icons::PICTURE,
        "Sharp points",
        "Small pictures stay sharp when they are made very large.",
        Switch("sharp"),
    ),
    row(1, "Looking", icons::TABLE, "Checkers", "Show where a picture is see-through.", Switch("checkers")),
    row(
        1,
        "Slides",
        icons::CLOCK,
        "Time for each picture",
        "Press S or F5 to start.",
        Choice(
            "slide-seconds",
            &[("2", "2 seconds"), ("4", "4 seconds"), ("7", "7 seconds"), ("10", "10 seconds"), ("20", "20 seconds")],
        ),
    ),
    row(
        2,
        "Playing",
        icons::PLAY,
        "Go on where you stopped",
        "Long videos, PDFs, and books open where you left them.",
        Switch("remember"),
    ),
    row(2, "Playing", icons::REPEAT, "Loop", "Start again at the end.", Switch("repeat")),
    row(
        2,
        "Playing",
        icons::AFTER,
        "Play the next song",
        "When a song ends, the next one in the folder starts.",
        Switch("next-song"),
    ),
    row(2, "Playing", icons::SHUFFLE, "Shuffle", "Songs of a folder play in any order.", Switch("shuffle")),
    row(2, "Playing", icons::CAPTIONS, "Subtitles", "Show them when a video has some.", Switch("subtitles")),
    row(2, "Playing", icons::LYRICS, "Lyrics", "Songs open with their words.", Switch("lyrics")),
    row(
        2,
        "Control",
        icons::KEYBOARD,
        "Left and right keys",
        "What they do in a video.",
        Choice("video-arrows", &[("seek", "Skip 5 seconds"), ("next", "Next and previous")]),
    ),
    row(
        2,
        "Control",
        icons::SPEED,
        "Use the graphics card",
        "Turn this off if videos look broken.",
        Switch("hardware"),
    ),
    row(
        3,
        "Text",
        icons::FONT,
        "Text size",
        "Also for documents and tables.",
        Choice(
            "text-size",
            &[
                ("12", "12"),
                ("14", "14"),
                ("16", "16"),
                ("18", "18"),
                ("20", "20"),
                ("24", "24"),
                ("28", "28"),
                ("32", "32"),
            ],
        ),
    ),
    row(3, "Text", icons::WRAP, "Wrap long lines", "Nothing goes past the edge of the window.", Switch("wrap")),
    row(3, "Text", icons::TABLE, "Line numbers", "At the left of text and code.", Switch("numbers")),
    key("Everywhere", "Next and previous file", "Right, Left"),
    key("Everywhere", "Full screen", "F, F11, or a click with the wheel"),
    key("Everywhere", "Larger, smaller", "Ctrl++, Ctrl+-"),
    key("Everywhere", "Fit the window", "Ctrl+0"),
    key("Everywhere", "Full size", "Ctrl+1"),
    key("Everywhere", "Find", "Ctrl+F"),
    key("Everywhere", "Details", "I"),
    key("Everywhere", "Open, copy", "Ctrl+O, Ctrl+C"),
    key("Everywhere", "Copy the path", "Ctrl+Shift+C"),
    key("Everywhere", "Show in folder", "Ctrl+E"),
    key("Everywhere", "Rename", "F2"),
    key("Everywhere", "Delete", "Del"),
    key("Everywhere", "Stay on top", "Ctrl+T"),
    key("Everywhere", "Close", "Esc"),
    key("Pictures", "Larger and smaller", "The wheel, Up, Down"),
    key("Pictures", "Close up, and back", "A double-click"),
    key("Pictures", "Whole picture, full size", "0, 1"),
    key("Pictures", "Gallery", "G"),
    key("Pictures", "Crop", "C"),
    key("Pictures", "Copy the words in it", "T"),
    key("Pictures", "Turn", "R, Shift+R"),
    key("Pictures", "Mirror", "M"),
    key("Pictures", "Start the slides", "S, F5"),
    key("Videos and sounds", "Play and pause", "Space, K"),
    key("Videos and sounds", "Full screen", "A double-click"),
    key("Videos and sounds", "Gallery", "G"),
    key("Videos and sounds", "Twice as fast", "Hold Space, or the mouse"),
    key("Videos and sounds", "Skip 5 seconds", "Right, Left"),
    key("Videos and sounds", "Skip 10 seconds", "L, J"),
    key("Videos and sounds", "One picture on, one back", "Dot, comma"),
    key("Videos and sounds", "Louder, quieter", "Up, Down"),
    key("Videos and sounds", "Sound off", "M"),
    key("Videos and sounds", "Subtitles, captions, or lyrics", "C"),
    key("Text", "Write in a finished page, and back", "E, Esc"),
    key("Text", "Next and previous tab", "Ctrl+Tab, Ctrl+Shift+Tab"),
    key("Text", "Close a tab, and bring it back", "Ctrl+W, Ctrl+Shift+T"),
    key("Text", "Next and previous file", "Ctrl+Page Down, Ctrl+Page Up"),
    key("Text", "Save, save as", "Ctrl+S, Ctrl+Shift+S"),
    key("Text", "Undo, redo", "Ctrl+Z, Ctrl+Y"),
    key("Text", "Find and replace", "Ctrl+H"),
    key("PDFs", "Next and previous page", "Page Down, Page Up"),
    key("PDFs", "Go to a page", "Ctrl+G"),
    row(5, "Updates", icons::UPDATE, "Newer version", "", Updates),
    row(
        5,
        "Updates",
        icons::INFO,
        "What's new",
        "Everything that changed, version by version.",
        Link(Does::Go("https://github.com/jasperdevs/odd-viewer/blob/main/CHANGELOG.md")),
    ),
    row(
        5,
        "Help",
        icons::KEYBOARD,
        "What it opens and what it can do",
        "Every kind of file, every key, and every command.",
        Link(Does::Go("https://github.com/jasperdevs/odd-viewer/blob/main/docs/FEATURES.md")),
    ),
    row(
        5,
        "Links",
        icons::LINK,
        "GitHub",
        "The source code. Ask a question or report a bug here.",
        Link(Does::Go(PROJECT)),
    ),
    row(
        5,
        "Links",
        icons::PACKAGE,
        "OddSuite",
        "The other apps of the family.",
        Link(Does::Go("https://jasperdevs.github.io/odd-suite/")),
    ),
    row(5, "Support", icons::HEART, "Ko-fi", "Buy the maker a coffee.", Link(Does::Go("https://ko-fi.com/T6T71X9ZAM"))),
    row(
        5,
        "Support",
        icons::HEART,
        "PayPal",
        "Give any amount.",
        Link(Does::Go("https://www.paypal.com/paypalme/9KGFX")),
    ),
    row(
        5,
        "Uninstall",
        icons::DELETE,
        "Uninstall",
        "Opens the list of apps in Windows.",
        Link(Does::Go("ms-settings:appsfeatures")),
    ),
];

#[derive(PartialEq, Clone, Copy)]
enum What {
    Settings,
    Welcome,
}

struct Side {
    hwnd: HWND,
    g: Rc<Gfx>,
    surface: Surface,
    ui: Ui,
    t: Theme,
    s: Settings,
    what: What,
    page: usize,
    at: f32,
    rest: f32,
    search: Field,
    menu: Option<Menu>,
    /// A row that was looked for, and since when it is marked.
    mark: Option<(usize, Instant)>,
    jump: bool,
    note: Option<(String, Instant)>,
    before_reset: Option<String>,
    associate: bool,
    logo: Option<(u32, Color, ID2D1Bitmap1)>,
    dirty: bool,
    last: Instant,
    active: bool,
    tracking: bool,
}

thread_local! {
    static SIDE: RefCell<Option<Side>> = const { RefCell::new(None) };
}

fn with<T>(f: impl FnOnce(&mut Side) -> T) -> Option<T> {
    SIDE.with(|s| s.try_borrow_mut().ok().and_then(|mut s| s.as_mut().map(f)))
}

pub fn open(_owner: HWND, g: Rc<Gfx>) {
    if let Some(h) = with(|s| s.hwnd) {
        unsafe {
            let _ = SetForegroundWindow(h);
        }
        return;
    }
    let _ = make(g, What::Settings);
}

pub fn welcome(g: Rc<Gfx>) {
    let _ = make(g, What::Welcome);
}

/// Draws once more, because something happened in the background.
pub fn again() {
    with(|s| s.dirty = true);
}

/// Something was changed in the other window.
pub fn refresh() {
    with(|s| {
        if s.s.look_again() {
            s.restyle();
        }
    });
}

/// The large window waits until the first start is done.
pub fn welcoming() -> bool {
    with(|s| s.what == What::Welcome).unwrap_or(false)
}

fn make(g: Rc<Gfx>, what: What) -> Result<()> {
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(proc),
            hInstance: instance,
            hIcon: LoadIconW(Some(instance), PCWSTR(std::ptr::dangling::<u16>())).unwrap_or_default(),
            lpszClassName: w!("OddViewerSettings"),
            ..Default::default()
        };
        RegisterClassExW(&class);
        let (name, size, style) = match what {
            What::Settings => (w!("Settings - OddViewer"), (800.0, 634.0), WS_OVERLAPPEDWINDOW),
            What::Welcome => (w!("OddViewer"), (520.0, 560.0), WS_CAPTION | WS_SYSMENU),
        };
        let class = w!("OddViewerSettings");
        let hwnd = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP,
            class,
            name,
            style,
            0,
            0,
            800,
            634,
            None,
            None,
            Some(instance),
            None,
        )?;
        window::middle(hwnd, Some(size));
        let s = Settings::load();
        // The viewer would lie over it otherwise.
        if what == What::Settings && s.yes("on-top") {
            window::stay_on_top(hwnd, true);
        }
        let t = Theme::load(s.text("theme"));
        window::moves_softly(hwnd, s.yes("animations") && animations_wanted());
        window::dress(hwnd, t.dark, false);
        let (w, h) = window::client(hwnd);
        let mut ui = Ui::new();
        ui.animate = s.yes("animations") && animations_wanted();
        let surface = Surface::new(&g, hwnd, w, h, true)?;
        let side = Side {
            hwnd,
            g,
            surface,
            ui,
            t,
            s,
            what,
            page: 0,
            at: 0.0,
            rest: 0.0,
            search: Field::default(),
            menu: None,
            mark: None,
            jump: false,
            note: None,
            before_reset: None,
            associate: true,
            logo: None,
            dirty: true,
            last: Instant::now(),
            active: true,
            tracking: false,
        };
        SIDE.with(|x| *x.borrow_mut() = Some(side));
        // Shown with its first picture, so there is no white flash.
        with(|s| s.paint());
        let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
        let _ = SetForegroundWindow(hwnd);
        Ok(())
    }
}

/// Draws when something has changed. Says in how many milliseconds it wants to be asked again.
pub fn tick() -> u32 {
    with(|s| {
        if s.dirty {
            s.surface.wait_turn();
            s.paint();
        }
        if s.dirty {
            0
        } else if s.ui.tip_waits() || s.note.is_some() || s.mark.is_some() || s.ui.in_field() {
            s.dirty = s.note.is_some() || s.mark.is_some() || s.ui.tip_waits();
            40
        } else {
            1000
        }
    })
    .unwrap_or(1000)
}

fn done(what: What) {
    if what == What::Welcome {
        crate::app::post(|a| {
            a.s.set("welcomed", "yes");
        });
    }
}

extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let fixed = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & WS_THICKFRAME.0 == 0;
        match msg {
            WM_NCCALCSIZE if w.0 != 0 => return window::calc_size(hwnd, l, false),
            WM_NCHITTEST => return window::hit(hwnd, l, false, if fixed { 1 } else { 3 }, !fixed),
            WM_ERASEBKGND => return LRESULT(1),
            WM_GETMINMAXINFO => {
                let s = window::scale(hwnd);
                (*(l.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: (500.0 * s) as i32, y: (440.0 * s) as i32 };
                return LRESULT(0);
            }
            WM_PAINT => {
                let _ = ValidateRect(Some(hwnd), None);
            }
            WM_CLOSE => {
                let gone = SIDE.with(|s| s.try_borrow_mut().ok().and_then(|mut s| s.take()));
                if let Some(s) = gone {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                    done(s.what);
                    drop(s);
                    let _ = DestroyWindow(hwnd);
                }
                return LRESULT(0);
            }
            _ => {}
        }
        match with(|s| s.message(msg, w, l)).flatten() {
            Some(r) => r,
            None => DefWindowProcW(hwnd, msg, w, l),
        }
    }
}

/// For pictures of these windows: `settings show 2`, `settings shot file.png`, `settings welcome`.
pub fn shoot(what: &str, g: Rc<Gfx>) {
    let (what, rest) = what.split_once(' ').unwrap_or((what, ""));
    match what {
        "welcome" => welcome(g),
        "open" => open(HWND::default(), g),
        "page" => drop(with(|s| (s.page, s.at, s.dirty) = (rest.parse().unwrap_or(0), 0.0, true))),
        "size" => {
            let n: Vec<f32> = rest.split(' ').filter_map(|v| v.parse().ok()).collect();
            if let Some(h) = with(|s| s.hwnd) {
                window::middle(h, Some((n[0], n[1])));
            }
        }
        "type" => drop(with(|s| {
            s.ui.focus = id("search");
            s.ui.typed.extend(rest.chars().map(Typed::Char));
            s.dirty = true;
        })),
        "click" => {
            let n: Vec<f32> = rest.split(' ').filter_map(|v| v.parse().ok()).collect();
            with(|s| {
                s.press(n[0], n[1]);
                s.ui.release(n[0], n[1]);
                s.dirty = true;
            });
        }
        "wheel" => drop(with(|s| (s.rest, s.dirty) = (rest.parse().unwrap_or(0.0), true))),
        "key" => drop(with(|s| s.key(rest.parse().unwrap_or(9), false))),
        "close" => {
            if let Some(h) = with(|s| s.hwnd) {
                unsafe {
                    SendMessageW(h, WM_CLOSE, None, None);
                }
            }
        }
        _ => drop(with(|s| {
            if let Some(d) = s.draw(false).ok().flatten() {
                let (w, h) = (s.surface.w, s.surface.h);
                let rgba: Vec<u8> = d.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], 255]).collect();
                let _ = image::save_buffer(rest, &rgba, w, h, image::ColorType::Rgba8);
            }
        })),
    }
}

/// The logo as a picture of this size. Without its tile it has the color of the text.
fn draw_logo(w: u32, h: u32, ink: Option<Color>) -> Option<Pixels> {
    use resvg::tiny_skia::{Pixmap, Transform};
    let whole = include_str!("../../assets/oddviewer.svg");
    let svg = match ink {
        None => whole.to_string(),
        Some(c) => {
            let part = |v: f32| (v * 255.0).round() as u8;
            let d = whole.split(" d=\"").nth(1)?.split('"').next()?;
            let c = format!("#{:02x}{:02x}{:02x}", part(c.r), part(c.g), part(c.b));
            format!(
                "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"92 135 840 754\"><path fill=\"{c}\" fill-rule=\"evenodd\" d=\"{d}\"/></svg>"
            )
        }
    };
    let tree = resvg::usvg::Tree::from_str(&svg, &Default::default(), &Default::default()).ok()?;
    let mut map = Pixmap::new(w, h)?;
    let s = (w as f32 / tree.size().width()).min(h as f32 / tree.size().height());
    let at = Transform::from_scale(s, s)
        .post_translate((w as f32 - tree.size().width() * s) / 2.0, (h as f32 - tree.size().height() * s) / 2.0);
    resvg::render(&tree, at, &mut map.as_mut());
    let mut data = map.take();
    data.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
    Some(Pixels { w, h, data })
}

impl Side {
    fn message(&mut self, msg: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        let zero = Some(LRESULT(0));
        let s = window::scale(self.hwnd);
        let at = |l: LPARAM| {
            let (x, y) = point(l);
            (x as f32 / s, y as f32 / s)
        };
        unsafe {
            match msg {
                WM_PAINT => self.dirty = true,
                WM_SIZE => {
                    if w.0 as u32 != SIZE_MINIMIZED {
                        self.paint();
                    }
                }
                WM_DPICHANGED => {
                    let r = &*(l.0 as *const RECT);
                    let f = SWP_NOZORDER | SWP_NOACTIVATE;
                    let _ = SetWindowPos(self.hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, f);
                    self.dirty = true;
                }
                WM_SETTINGCHANGE | WM_THEMECHANGED | WM_SYSCOLORCHANGE => {
                    self.restyle();
                    return None;
                }
                WM_ACTIVATE => {
                    self.active = w.0 as u16 != 0;
                    if self.active && self.s.look_again() {
                        self.restyle();
                    }
                    self.dirty = true;
                    return None;
                }
                WM_MOUSEMOVE => {
                    if !self.tracking {
                        self.tracking = true;
                        self.track(TME_LEAVE);
                    }
                    let (x, y) = at(l);
                    self.ui.moved(x, y);
                    self.dirty = true;
                }
                WM_MOUSELEAVE | WM_NCMOUSELEAVE => {
                    self.tracking = false;
                    self.ui.left();
                    self.dirty = true;
                }
                WM_NCMOUSEMOVE | WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK | WM_NCLBUTTONUP => {
                    let n = match w.0 as u32 {
                        HTCLOSE => 0.5,
                        HTMAXBUTTON => 1.5,
                        HTMINBUTTON => 2.5,
                        _ => {
                            self.ui.left();
                            self.dirty = true;
                            return None;
                        }
                    };
                    self.track(TME_LEAVE | TME_NONCLIENT);
                    let x = self.surface.w as f32 / s - n * window::BUTTON;
                    match msg {
                        WM_NCMOUSEMOVE => self.ui.moved(x, 12.0),
                        WM_NCLBUTTONUP => self.ui.release(x, 12.0),
                        _ => drop(self.ui.press(x, 12.0)),
                    }
                    self.dirty = true;
                }
                WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                    SetCapture(self.hwnd);
                    let (x, y) = at(l);
                    self.press(x, y);
                }
                WM_LBUTTONUP => {
                    let _ = ReleaseCapture();
                    let (x, y) = at(l);
                    self.ui.release(x, y);
                    self.dirty = true;
                }
                WM_CAPTURECHANGED => self.ui.cancel(),
                WM_MOUSEWHEEL => {
                    self.menu = None;
                    self.rest -= (w.0 >> 16) as i16 as f32 / 120.0 * 90.0;
                    self.dirty = true;
                }
                WM_KEYDOWN => {
                    if !self.key(w.0 as u16, window::mods().shift) {
                        return None;
                    }
                }
                WM_CHAR => {
                    if let Some(c) = char::from_u32(w.0 as u32).filter(|c| !c.is_control())
                        && self.ui.in_field()
                    {
                        self.ui.typed.push(Typed::Char(c));
                        self.dirty = true;
                    }
                }
                WM_SETCURSOR if l.0 as u16 as u32 == HTCLIENT => {
                    window::set_cursor(self.ui.cursor);
                    return Some(LRESULT(1));
                }
                WM_GETOBJECT => return super::readable::answer(self.hwnd, w, l, &self.ui),
                super::readable::PRESSED => {
                    let id = w.0 as u64;
                    if l.0 == 1 {
                        (self.ui.focus, self.ui.ring) = (id, true);
                    } else {
                        self.ui.click(id);
                    }
                    self.dirty = true;
                }
                _ => return None,
            }
        }
        zero
    }

    fn track(&self, how: TRACKMOUSEEVENT_FLAGS) {
        let mut t = TRACKMOUSEEVENT {
            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: how,
            hwndTrack: self.hwnd,
            ..Default::default()
        };
        unsafe {
            let _ = TrackMouseEvent(&mut t);
        }
    }

    fn press(&mut self, x: f32, y: f32) {
        self.dirty = true;
        let taken = self.ui.press(x, y);
        if !taken {
            self.menu = None;
        }
    }

    fn close(&self) {
        unsafe {
            let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }

    fn key(&mut self, key: u16, shift: bool) -> bool {
        self.dirty = true;
        let k = VIRTUAL_KEY(key);
        if let Some(m) = &mut self.menu {
            if k == VK_ESCAPE {
                self.menu = None;
            } else if m.key(k) {
                let c = m.items.get(m.chosen).map(|i| i.cmd.clone());
                self.menu = None;
                if let Some(c) = c {
                    self.run(c);
                }
            }
            return true;
        }
        match k {
            VK_ESCAPE if self.what == What::Settings && !self.search.text.is_empty() => self.search.set(""),
            VK_ESCAPE => self.close(),
            VK_TAB => {
                self.ui.tab(shift);
                self.jump = true;
            }
            _ if self.ui.in_field() => {
                let m = window::mods();
                self.ui.typed.push(Typed::Key(key, m.shift, m.ctrl));
                return m.ctrl || !(0x20..=0x5a).contains(&key) || (0x21..=0x2e).contains(&key);
            }
            VK_RETURN if self.what == What::Welcome && self.ui.focus == 0 => self.start(),
            VK_RETURN | VK_SPACE => drop(self.ui.press_focused()),
            VK_UP => self.rest -= 60.0,
            VK_DOWN => self.rest += 60.0,
            VK_PRIOR => self.rest -= 400.0,
            VK_NEXT => self.rest += 400.0,
            VK_HOME => (self.at, self.rest) = (0.0, 0.0),
            VK_END => self.rest = 1.0e5,
            _ => return false,
        }
        true
    }

    fn restyle(&mut self) {
        // Never taken back while it is open, because the viewer hears of it only later.
        if self.what == What::Settings && self.s.yes("on-top") {
            window::stay_on_top(self.hwnd, true);
        }
        self.t = Theme::load(self.s.text("theme"));
        self.ui.animate = self.s.yes("animations") && animations_wanted();
        window::moves_softly(self.hwnd, self.ui.animate);
        window::dress(self.hwnd, self.t.dark, false);
        self.dirty = true;
    }

    /// The other window has settings of its own in memory. It takes this one over at once.
    fn tell(&mut self) {
        crate::app::post(|a| {
            a.s.look_again();
            a.run(Cmd::SetText(String::new(), String::new()));
        });
        self.restyle();
    }

    fn run(&mut self, c: Cmd) {
        if let Cmd::SetText(n, v) = c {
            self.s.set(&n, &v);
            self.tell();
        }
    }

    fn say(&mut self, s: &str) {
        self.note = Some((s.into(), Instant::now()));
        self.dirty = true;
    }

    fn start(&mut self) {
        if self.associate {
            register::add();
        }
        self.close();
    }

    fn does(&mut self, d: Does) {
        match d {
            Does::Associate => {
                if register::add() {
                    register::choose();
                } else {
                    self.say("Windows did not allow it");
                }
            }
            Does::Terminal => {
                let on = !register::has_command();
                if !register::set_command(on) {
                    self.say("The file command\\oddviewer.exe is missing");
                }
            }
            Does::Backup => {
                let text = self.s.to_text();
                let hwnd = self.hwnd.0 as isize;
                // The dialog of Windows turns messages. It must not find this window at work.
                later(move || {
                    let Some(p) = files::ask_where_to_save(HWND(hwnd as *mut _), "OddViewer settings.json") else {
                        return;
                    };
                    let ok = std::fs::write(&p, &text).is_ok();
                    with(|s| s.say(if ok { "Saved" } else { "Not saved. Choose another folder." }));
                });
            }
            Does::Restore => {
                let hwnd = self.hwnd.0 as isize;
                later(move || {
                    let Some(p) = files::ask_for_files(HWND(hwnd as *mut _)).into_iter().next() else { return };
                    let text = std::fs::read_to_string(&p).unwrap_or_default();
                    with(|s| {
                        let ok = s.s.take_text(&text);
                        s.tell();
                        s.say(if ok { "Settings loaded" } else { "This file has no settings of OddViewer in it" });
                    });
                });
            }
            Does::Reset => {
                match self.before_reset.take() {
                    Some(old) => drop(self.s.take_text(&old)),
                    None => {
                        self.before_reset = Some(self.s.to_text());
                        self.s.reset();
                    }
                }
                self.tell();
            }
            Does::Look => update::look(),
            Does::Get => update::get(),
            Does::Go(to) => drop(files::run(to, "")),
        }
    }

    fn logo(&mut self, p: &Painter, r: Rect, ink: Option<Color>) {
        let s = window::scale(self.hwnd);
        let (w, h) = ((r.w * s).round() as u32, (r.h * s).round() as u32);
        let c = ink.unwrap_or(BLACK);
        if self.logo.as_ref().is_none_or(|l| l.0 != w || l.1 != c) {
            let props = pixel_props(D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_BITMAP_OPTIONS_NONE);
            self.logo = draw_logo(w, h, ink).and_then(|l| {
                let size = D2D_SIZE_U { width: w, height: h };
                let b = unsafe { p.dc.CreateBitmap(size, Some(l.data.as_ptr() as *const _), w * 4, &props) };
                b.ok().map(|b| (w, c, b))
            });
        }
        if let Some((_, _, b)) = &self.logo {
            unsafe {
                p.dc.DrawBitmap(b, Some(&r.d2d()), 1.0, D2D1_INTERPOLATION_MODE_LINEAR, None, None);
            }
        }
    }

    fn paint(&mut self) {
        if self.draw(true).is_err() {
            // The graphics card changed. The window can be opened again in a moment.
            self.close();
        }
    }

    fn draw(&mut self, show: bool) -> Result<Option<Vec<u8>>> {
        let (w, h) = window::client(self.hwnd);
        self.dirty = false;
        if w == 0 || h == 0 {
            return Ok(None);
        }
        self.surface.resize(w, h)?;
        let s = window::scale(self.hwnd);
        let dt = self.last.elapsed().as_secs_f32().min(0.05);
        self.last = Instant::now();
        let mut ui = std::mem::replace(&mut self.ui, Ui::new());
        ui.begin(dt);
        let mut p = self.surface.begin()?;
        p.units(s);
        let (g, t) = (self.g.clone(), self.t.clone());
        let whole = rect(0.0, 0.0, w as f32 / s, h as f32 / s);
        p.fill(whole, t.page);
        let mut pen = Pen { g: &g, p, ui: &mut ui, t: &t };
        let mut asked = None;
        match self.what {
            What::Settings => self.settings(&mut pen, whole, &mut asked),
            What::Welcome => self.first(&mut pen, whole, &mut asked),
        }
        let many = if self.what == What::Welcome { 1 } else { 3 };
        title_buttons(&mut pen, self.hwnd, whole.w, many, self.active);
        if let Some((words, since)) = &self.note {
            let age = since.elapsed().as_secs_f32();
            if age < 4.0 {
                let w = (pen.g.width(words, TEXT) + 32.0).clamp(120.0, whole.w - 16.0);
                let r = rect(((whole.w - w) / 2.0).round(), whole.h - 52.0, w, 40.0);
                if pen.ui.animate {
                    pen.p.opacity.set((age / 0.14).min(1.0).min((4.0 - age) / 0.15));
                }
                pen.p.round(r, 8.0, t.popup);
                pen.p.text(pen.g, words, TEXT, r.inset2(16.0, 0.0), Align::Center, t.text);
                pen.p.opacity.set(1.0);
            } else {
                self.note = None;
            }
        }
        let mut chosen = None;
        if let Some(m) = &mut self.menu {
            chosen = draw_menu(&mut pen, m, whole);
        }
        pen.draw_tip(whole);
        ui.end();
        super::readable::keep(self.hwnd, &ui);
        self.dirty |= ui.again;
        self.ui = ui;
        self.surface.end(false)?;
        let shot = if show { None } else { Some(self.surface.read(&self.g)?) };
        if show {
            unsafe {
                self.surface.swap.Present(0, windows::Win32::Graphics::Dxgi::DXGI_PRESENT(0)).ok()?;
            }
        }
        if let Some(c) = chosen {
            self.menu = None;
            self.run(c);
        }
        if let Some(d) = asked {
            self.does(d);
            self.dirty = true;
        }
        Ok(shot)
    }

    // -------------------------------------------------------- the settings

    fn settings(&mut self, pen: &mut Pen, whole: Rect, asked: &mut Option<Does>) {
        let t = pen.t;
        let narrow = whole.w < 640.0;
        let side = if narrow { 180.0 } else { SMALLTITLE };
        pen.p.text(
            pen.g,
            "Settings",
            SMALL,
            rect(12.0, 0.0, 200.0, TITLE_BAR),
            Align::Left,
            if self.active { t.text } else { t.muted },
        );
        // At the left: the logo, the search, the pages
        self.logo(&pen.p, rect(16.0, 42.0, 40.0, 36.0), Some(t.text));
        pen.p.text(pen.g, "OddViewer", STRONG, rect(66.0, 41.0, side - 70.0, 20.0), Align::Left, t.text);
        pen.p.text(pen.g, &format!("v{VERSION}"), SMALL, rect(66.0, 61.0, side - 70.0, 16.0), Align::Left, t.quiet);
        let a = pen.field("search", &mut self.search, rect(12.0, 92.0, side - 24.0, 32.0), "Find a setting");
        if a.changed {
            (self.at, self.rest) = (0.0, 0.0);
        }
        let mut y = 136.0;
        for (i, (name, icon)) in PAGES.iter().enumerate() {
            if i == PAGES.len() - 1 {
                pen.p.fill(rect(16.0, y + 4.0, side - 32.0, 1.0), t.line.alpha(1.6));
                y += 9.0;
            }
            let r = rect(8.0, y, side - 16.0, 36.0);
            let key = id(("page", i));
            pen.ui.add(key, r, Role::Page, name);
            let on = self.page == i && self.search.text.chars().count() < 2;
            pen.ui.state(Some(on), 0.0);
            let f = pen.ui.fade(key, (pen.ui.hot == key) as u8 as f32, 100.0);
            if on {
                pen.p.round(r, 4.0, t.selected);
                pen.p.round(rect(r.x, r.y + 10.0, 3.0, 16.0), 1.5, t.accent);
            } else {
                pen.p.round(r, 4.0, t.hover.alpha(f));
            }
            pen.p.icon(pen.g, *icon, 16.0, rect(r.x + 10.0, y, 24.0, 36.0), t.text);
            pen.p.text(pen.g, name, TEXT, rect(r.x + 44.0, y, r.w - 48.0, 36.0), Align::Left, t.text);
            pen.ring(key, r, 4.0);
            if pen.ui.was_clicked(key) {
                self.page = i;
                self.search.set("");
                (self.at, self.rest) = (0.0, 0.0);
                pen.ui.set_fade(id("page in"), 0.0);
                pen.ui.again = true;
            }
            y += 40.0;
        }
        // The page
        let area = rect(side, TITLE_BAR, whole.w - side, whole.h - TITLE_BAR);
        let by = if pen.ui.glide { self.rest * (1.0 - (-pen.ui.dt * 38.0).exp()) } else { self.rest };
        let by = if self.rest.abs() < 0.5 { self.rest } else { by };
        self.rest -= by;
        self.at = (self.at + by).max(0.0);
        pen.p.clip(area);
        let come = pen.ui.fade(id("page in"), 1.0, 200.0);
        let slide = 28.0 * (1.0 - come).powi(3);
        let (x, w) = (area.x + 24.0, area.w - 48.0);
        let top = area.y + 12.0 - self.at.round() + slide;
        let mut y = top;
        let looking = self.search.text.chars().count() >= 2;
        let what = self.search.text.to_lowercase();
        pen.p.text(
            pen.g,
            if looking { "Settings found" } else { PAGES[self.page].0 },
            TITLE,
            rect(x, y, w, 36.0),
            Align::Left,
            t.text,
        );
        y += 36.0;
        if looking {
            y += 12.0;
            let hits: Vec<usize> = (0..ROWS.len())
                .filter(|i| {
                    ROWS[*i].title.to_lowercase().contains(&what) || ROWS[*i].text.to_lowercase().contains(&what)
                })
                .take(8)
                .collect();
            if hits.is_empty() {
                pen.p.text(pen.g, "No matching settings", STRONG, rect(x, y + 60.0, w, 20.0), Align::Center, t.quiet);
            }
            for i in hits {
                let r = rect(x, y, w, 56.0);
                let key = id(("hit", i));
                pen.ui.add(key, r.overlap(&area), Role::Button, ROWS[i].title);
                let f = pen.ui.fade(key, (pen.ui.hot == key) as u8 as f32, 100.0);
                pen.p.round(r, 4.0, t.card);
                pen.p.round(r, 4.0, t.hover.alpha(f));
                pen.ring(key, r, 4.0);
                pen.p.text(pen.g, ROWS[i].title, TEXT, rect(x + 16.0, y + 8.0, w - 32.0, 20.0), Align::Left, t.text);
                let place = format!("{} > {}", PAGES[ROWS[i].page].0, ROWS[i].part);
                pen.p.text(pen.g, &place, SMALL, rect(x + 16.0, y + 29.0, w - 32.0, 16.0), Align::Left, t.quiet);
                if pen.ui.was_clicked(key) {
                    self.page = ROWS[i].page;
                    self.search.set("");
                    self.mark = Some((i, Instant::now()));
                    self.jump = true;
                    pen.ui.again = true;
                }
                y += 60.0;
            }
        } else {
            let mut part = "";
            let page = self.page;
            for (i, r) in ROWS.iter().enumerate().filter(|r| r.1.page == page) {
                if r.part != part {
                    part = r.part;
                    y += 20.0;
                    pen.p.text(pen.g, part, STRONG, rect(x, y, w, 20.0), Align::Left, t.text);
                    y += 28.0;
                }
                let h = self.row(pen, i, r, rect(x, y, w, 0.0), area, true, asked);
                let marked = self.mark.as_ref().is_some_and(|m| m.0 == i)
                    || (self.jump && self.mark.is_none() && focused(pen, i));
                if self.jump && marked {
                    if y < area.y + 8.0 || y + h > area.bottom() - 8.0 {
                        self.at = (self.at + y - area.y - area.h / 3.0).max(0.0);
                    }
                    self.jump = false;
                    pen.ui.again = true;
                }
                y += h + 4.0;
            }
            if self.page == PAGES.len() - 1 {
                y += 20.0;
                self.logo(&pen.p, rect(x, y, 40.0, 36.0), Some(t.text));
                pen.p.text(
                    pen.g,
                    &format!("OddViewer v{VERSION}"),
                    STRONG,
                    rect(x + 52.0, y - 1.0, w - 60.0, 20.0),
                    Align::Left,
                    t.text,
                );
                let line = "Free and open source viewer for nearly every file";
                pen.p.text(pen.g, line, SMALL, rect(x + 52.0, y + 19.0, w - 60.0, 16.0), Align::Left, t.quiet);
                y += 36.0;
            }
        }
        if self.mark.as_ref().is_some_and(|m| m.1.elapsed().as_millis() > 1200) {
            self.mark = None;
        }
        pen.p.unclip();
        let all = y - top + 36.0;
        let most = (all - area.h).max(0.0);
        if self.at > most {
            (self.at, self.rest) = (most, 0.0);
            pen.ui.again = true;
        }
        pen.ui.again |= self.rest != 0.0;
        let mut at = self.at;
        if pen.scrollbar("settings scroll", area, &mut at, all) {
            (self.at, self.rest) = (at, 0.0);
            pen.ui.again = true;
        }
    }

    /// One setting. Gives back how high it is.
    #[allow(clippy::too_many_arguments)]
    fn row(
        &mut self,
        pen: &mut Pen,
        i: usize,
        r: &Row,
        at: Rect,
        area: Rect,
        icon: bool,
        asked: &mut Option<Does>,
    ) -> f32 {
        let t = pen.t;
        let (x, y, w) = (at.x, at.y, at.w);
        if let Keys(k) = &r.control {
            let b = rect(x, y, w, 40.0);
            pen.p.round(b, 4.0, t.card);
            pen.p.text(pen.g, r.title, TEXT, rect(x + 16.0, y, w * 0.55, 40.0), Align::Left, t.text);
            pen.p.text(pen.g, k, TEXT, rect(x + w * 0.5, y, w * 0.5 - 16.0, 40.0), Align::Right, t.quiet);
            return 40.0;
        }
        let news = update::state();
        let says = match (&r.control, &news) {
            (Updates, update::State::Quiet) => "See if there is one. OddViewer never looks by itself.".to_string(),
            (Updates, update::State::Looking) => "Looking...".into(),
            (Updates, update::State::Newest) => format!("There is none. {VERSION} is the newest."),
            (Updates, update::State::There(v)) => format!("{v} is there. OddViewer closes and opens again."),
            (Updates, update::State::Getting) => "Getting it. OddViewer opens again when it is done.".into(),
            (Updates, update::State::Alone) => "This copy was unpacked by hand. Get the new one on GitHub.".into(),
            (Updates, update::State::NoAnswer) => "GitHub does not answer. Are you online?".into(),
            (Updates, update::State::Others) => "Close the other windows of OddViewer first.".into(),
            _ => r.text.to_string(),
        };
        let words =
            |v: &str, all: &[(&str, &str)]| all.iter().find(|a| a.0 == v).map_or(v.to_string(), |a| a.1.to_string());
        let need = match &r.control {
            Switch(_) | State(_) => 92.0,
            Choice(_, all) => all.iter().map(|a| pen.g.width(a.1, TEXT)).fold(0.0, f32::max) + 52.0,
            Button(..) | Updates => 96.0,
            _ => 24.0,
        }
        .min(w * 0.5);
        // In a small window the control stands below the words.
        let below = w - need - 88.0 < 150.0 && need > 30.0;
        let left = if icon && !below { 56.0 } else { 16.0 };
        let icon = icon && !below;
        let room = if below { w - 32.0 } else { w - left - need - 32.0 };
        let high = pen.g.height(&says, SMALL, room);
        let own = (high + 20.0 + 2.0 + 28.0).max(68.0).round();
        let h = if below { own + 32.0 } else { own };
        let b = rect(x, y, w, h);
        pen.p.round(b, 4.0, t.card);
        if t.contrast {
            pen.p.outline(b, 4.0, 1.0, t.line);
        }
        if let Some((m, since)) = &self.mark
            && *m == i
        {
            let age = since.elapsed().as_secs_f32();
            pen.p.round(b, 4.0, t.accent.alpha(0.25 * (1.2 - age).clamp(0.0, 1.0)));
        }
        let key = ("setting", i);
        let name = format!("{key:?}");
        // What is scrolled out of sight can't be pressed.
        let hidden = y + h < area.y || y > area.bottom();
        if let Link(d) = &r.control {
            let k = id(&name);
            pen.ui.add(k, b.overlap(&area), Role::Link, r.title);
            let f = pen.ui.fade(k, (pen.ui.hot == k) as u8 as f32, 100.0);
            pen.p.round(b, 4.0, t.hover.alpha(f));
            pen.ring(k, b, 4.0);
            if pen.ui.was_clicked(k) {
                *asked = Some(*d);
            }
        }
        if icon {
            pen.p.icon(pen.g, r.icon, 20.0, rect(x + 16.0, y, 24.0, h), t.text);
        }
        let ty = y + ((own - 22.0 - high) / 2.0).round();
        pen.p.text(pen.g, r.title, TEXT, rect(x + left, ty, room, 20.0), Align::Left, t.text);
        pen.p.lines(pen.g, &says, SMALL, rect(x + left, ty + 22.0, room, high), Align::Left, t.quiet);
        if hidden && !pen.ui.ring {
            return h;
        }
        let right = x + w - 16.0;
        let cy = if below { y + h - 28.0 } else { y + h / 2.0 };
        let c = rect(right - need, cy - 16.0, need, 32.0);
        match &r.control {
            Switch(n) => {
                let on = self.s.yes(n);
                if pen.switch(&name, on, right, cy, r.title) {
                    self.s.set(n, if on { "no" } else { "yes" });
                    self.tell();
                }
            }
            State(d) => {
                let on = register::has_command();
                if pen.switch(&name, on, right, cy, r.title) {
                    *asked = Some(*d);
                }
            }
            Choice(n, all) => {
                let now = self.s.text(n).to_string();
                if pen.choice(&name, &words(&now, all), c, r.title) {
                    let items = all.iter().map(|a| Item {
                        on: a.0 == now,
                        ..item(' ', a.1, "", Cmd::SetText(n.to_string(), a.0.to_string()))
                    });
                    self.menu = Some(Menu::new(items.collect(), c));
                    pen.ui.again = true;
                }
            }
            Button(text, d) => {
                let text = if *d == Does::Reset && self.before_reset.is_some() { "Undo" } else { text };
                if pen.button(&name, text, c, false) {
                    *asked = Some(*d);
                }
            }
            Link(_) => pen.p.icon(pen.g, icons::RIGHT, 12.0, rect(right - 16.0, y, 16.0, h), t.quiet),
            Updates => {
                let (text, d) = match news {
                    update::State::Looking | update::State::Getting => return h,
                    update::State::There(_) | update::State::Others => ("Install", Does::Get),
                    update::State::Alone => ("GitHub", Does::Go(RELEASES)),
                    _ => ("Look", Does::Look),
                };
                if pen.button(&name, text, c, false) {
                    *asked = Some(d);
                }
            }
            Keys(_) => {}
        }
        h
    }

    // -------------------------------------------------------- the first start

    fn first(&mut self, pen: &mut Pen, whole: Rect, asked: &mut Option<Does>) {
        let t = pen.t;
        let (x, w) = (32.0, whole.w - 64.0);
        self.logo(&pen.p, rect(x, 28.0 + TITLE_BAR - 12.0, 56.0, 56.0), None);
        let mut y = 28.0 + TITLE_BAR - 12.0 + 56.0 + 12.0;
        pen.p.text(pen.g, "Welcome to OddViewer", TITLE, rect(x, y, w, 36.0), Align::Left, t.text);
        y += 40.0;
        let says = "Open any file and look at it: pictures, videos, sounds, PDFs, code, and more.";
        y += pen.p.lines(pen.g, says, TEXT, rect(x, y, w, 60.0), Align::Left, t.quiet) + 20.0;
        let b = rect(x, y, w, 68.0);
        pen.p.round(b, 4.0, t.card);
        pen.p.text(
            pen.g,
            "Offer it for your files",
            TEXT,
            rect(x + 16.0, y + 13.0, w - 130.0, 20.0),
            Align::Left,
            t.text,
        );
        let says = "OddViewer is in the list behind \"Open with\".";
        pen.p.text(pen.g, says, SMALL, rect(x + 16.0, y + 35.0, w - 130.0, 16.0), Align::Left, t.quiet);
        if pen.switch("offer", self.associate, x + w - 16.0, y + 34.0, "Offer it for your files") {
            self.associate = !self.associate;
            pen.ui.again = true;
        }
        y += 72.0;
        let r = Row {
            page: 0,
            part: "",
            icon: ' ',
            title: "Always open files with it",
            text: "Windows shows a list, and you choose there.",
            control: Button("Choose", Does::Associate),
        };
        self.row(pen, usize::MAX, &r, rect(x, y, w, 0.0), whole, false, asked);
        if pen.button("start", "Start", rect(whole.w - 32.0 - 96.0, whole.h - 24.0 - 32.0, 96.0, 32.0), true) {
            self.start();
        }
    }
}

fn focused(pen: &Pen, i: usize) -> bool {
    pen.ui.ring && pen.ui.focus == id(format!("{:?}", ("setting", i)))
}

/// Runs when nothing of this window is in use any more.
pub fn later(f: impl FnOnce() + Send + 'static) {
    crate::app::post_outside(f);
}

/// The settings and the keys as a page to read. For docs/FEATURES.md.
#[cfg(test)]
pub fn as_page() -> String {
    let mut out = "\n## Settings\n\n| | | In the terminal |\n|---|---|---|\n".to_string();
    for r in ROWS {
        if let Switch(n) | Choice(n, _) = r.control {
            out += &format!("| {} | {} | `{n}` |\n", r.title, r.text);
        }
    }
    out += "\n## Keys\n";
    let mut part = "";
    for r in ROWS {
        if let Keys(k) = r.control {
            if part != r.part {
                part = r.part;
                out += &format!("\n### {part}\n\n| | |\n|---|---|\n");
            }
            out += &format!("| {} | {k} |\n", r.title);
        }
    }
    out
}
