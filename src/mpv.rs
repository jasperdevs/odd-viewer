//! Plays videos and sound, with libmpv. It works on threads of its own and is only told what to do, never waited for,
//! so the window can't hang on a slow disk or a damaged file.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use windows::Win32::System::LibraryLoader::*;
use windows::core::*;

type Handle = *mut c_void;

#[repr(C)]
pub struct Event {
    id: c_int,
    error: c_int,
    reply: u64,
    data: *mut c_void,
}

#[repr(C)]
struct Property {
    name: *const c_char,
    format: c_int,
    data: *mut c_void,
}

#[repr(C)]
struct EndFile {
    reason: c_int,
    error: c_int,
    entry: i64,
    insert_id: i64,
    insert_n: c_int,
}

#[repr(C)]
pub struct RenderParam {
    pub kind: c_int,
    pub data: *mut c_void,
}

const STRING: c_int = 1;
const FLAG: c_int = 3;
const INT: c_int = 4;
const DOUBLE: c_int = 5;

macro_rules! functions {
    ($($name:ident: fn($($t:ty),*) $(-> $r:ty)?;)*) => {
        pub struct Lib { $(pub $name: unsafe extern "C" fn($($t),*) $(-> $r)?,)* }
        impl Lib {
            #[allow(clippy::missing_transmute_annotations)]
            unsafe fn load(m: windows::Win32::Foundation::HMODULE) -> Option<Lib> {
                unsafe { Some(Lib { $($name: std::mem::transmute::<unsafe extern "system" fn() -> isize, _>(
                    GetProcAddress(m, PCSTR(concat!("mpv_", stringify!($name), "\0").as_ptr()))?),)* }) }
            }
        }
    };
}

functions! {
    create: fn() -> Handle;
    initialize: fn(Handle) -> c_int;
    terminate_destroy: fn(Handle);
    set_option_string: fn(Handle, *const c_char, *const c_char) -> c_int;
    set_property_async: fn(Handle, u64, *const c_char, c_int, *mut c_void) -> c_int;
    get_property: fn(Handle, *const c_char, c_int, *mut c_void) -> c_int;
    observe_property: fn(Handle, u64, *const c_char, c_int) -> c_int;
    unobserve_property: fn(Handle, u64) -> c_int;
    command_async: fn(Handle, u64, *const *const c_char) -> c_int;
    wait_event: fn(Handle, f64) -> *mut Event;
    wakeup: fn(Handle);
    render_context_create: fn(*mut Handle, Handle, *mut RenderParam) -> c_int;
    render_context_render: fn(Handle, *mut RenderParam) -> c_int;
    render_context_update: fn(Handle) -> u64;
    render_context_free: fn(Handle);
}

pub fn lib() -> Option<&'static Lib> {
    static LIB: OnceLock<Option<Lib>> = OnceLock::new();
    LIB.get_or_init(|| unsafe {
        let path = crate::app::beside_program("libmpv-2.dll");
        let m = LoadLibraryExW(&HSTRING::from(path.as_os_str()), None, LOAD_WITH_ALTERED_SEARCH_PATH).ok()?;
        Lib::load(m)
    })
    .as_ref()
}

#[derive(Clone, Default, Debug)]
pub struct Track {
    pub id: i64,
    pub kind: String,
    pub name: String,
    pub on: bool,
}

#[derive(Clone, Default, Debug)]
pub struct Now {
    pub length: f64,
    pub paused: bool,
    pub ended: bool,
    pub idle: bool,
    /// The first picture is there.
    pub started: bool,
    pub seeking: bool,
    pub waiting: bool,
    pub volume: f64,
    pub muted: bool,
    pub speed: f64,
    pub repeat: bool,
    pub w: i64,
    pub h: i64,
    /// How far it is turned when it is shown, in degrees.
    pub turned: Option<i64>,
    pub picture: bool,
    pub cover: bool,
    pub tracks: Vec<Track>,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub trouble: Option<String>,
    pub video_codec: String,
    pub audio_codec: String,
    pub hardware: String,
    pub frames: f64,
    pub dropped: i64,
    /// Which file these are about.
    pub number: u64,
}

pub struct Player {
    h: Handle,
    pub now: Arc<Mutex<Now>>,
    time: Arc<AtomicU64>,
    over: Arc<AtomicBool>,
    number: AtomicU64,
    thread: Option<std::thread::JoinHandle<()>>,
}

unsafe impl Send for Player {}

struct Shared(Handle);
unsafe impl Send for Shared {}

fn c(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap()
}

impl Player {
    /// `swapchain` is called with the address of the picture, or with 0 when it goes away.
    pub fn new(
        size: (u32, u32),
        options: &[(&str, String)],
        swapchain: impl Fn(isize) + Send + 'static,
        wake: impl Fn() + Send + 'static,
    ) -> Option<Player> {
        let l = lib()?;
        unsafe {
            let h = (l.create)();
            if h.is_null() {
                return None;
            }
            let fixed = [
                ("config", "no"),
                ("terminal", "no"),
                ("load-scripts", "no"),
                ("load-stats-overlay", "no"),
                ("load-console", "no"),
                ("load-auto-profiles", "no"),
                ("load-select", "no"),
                ("load-positioning", "no"),
                ("load-commands", "no"),
                // A video can name addresses in the web. Nothing is ever fetched.
                ("access-references", "no"),
                ("ytdl", "no"),
                ("osc", "no"),
                ("osd-level", "0"),
                ("osd-bar", "no"),
                ("input-default-bindings", "no"),
                ("input-vo-keyboard", "no"),
                ("input-media-keys", "no"),
                ("idle", "yes"),
                ("force-window", "yes"),
                ("keep-open", "yes"),
                ("vo", "gpu-next"),
                ("gpu-context", "d3d11"),
                ("d3d11-output-mode", "composition"),
                ("audio-client-name", "OddViewer"),
                ("audio-display", "embedded-first"),
                ("sub-auto", "fuzzy"),
                ("cover-art-auto", "exact"),
                ("hr-seek", "yes"),
                ("autoload-files", "yes"),
                ("save-position-on-quit", "no"),
                ("sub-font", "Segoe UI Semibold"),
                ("sub-font-size", "42"),
                ("sub-border-size", "2"),
                ("demuxer-max-bytes", "150MiB"),
                ("demuxer-max-back-bytes", "75MiB"),
                ("background", "color"),
                ("background-color", "#000000"),
            ];
            let set = |n: &str, v: &str| (l.set_option_string)(h, c(n).as_ptr(), c(v).as_ptr());
            for (n, v) in fixed {
                set(n, v);
            }
            set("d3d11-composition-size", &format!("{}x{}", size.0.max(16), size.1.max(16)));
            // What the graphics card runs is made once, and not again for every video. That is most of the wait for one.
            let kept = crate::settings::folder().join("shaders");
            if std::fs::create_dir_all(&kept).is_ok() {
                set("gpu-shader-cache-dir", &kept.to_string_lossy());
            }
            for (n, v) in options {
                set(n, v);
            }
            if (l.initialize)(h) < 0 {
                (l.terminate_destroy)(h);
                return None;
            }
            for (n, f) in WATCHED {
                (l.observe_property)(h, 0, c(n).as_ptr(), *f);
            }
            let now = Arc::new(Mutex::new(Now { volume: 100.0, speed: 1.0, idle: true, ..Default::default() }));
            let (time, over) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicBool::new(false)));
            let (n, t, o, s) = (now.clone(), time.clone(), over.clone(), Shared(h));
            let thread = std::thread::Builder::new()
                .name("video".into())
                .spawn(move || {
                    let s = s;
                    listen(l, s.0, &n, &t, &o, swapchain, wake)
                })
                .ok();
            Some(Player { h, now, time, over, number: AtomicU64::new(0), thread })
        }
    }

    pub fn open(&self, path: &Path, start: f64) -> u64 {
        let number = self.number.fetch_add(1, Ordering::SeqCst) + 1;
        {
            let mut n = self.now.lock().unwrap();
            *n = Now {
                volume: n.volume,
                muted: n.muted,
                speed: n.speed,
                repeat: n.repeat,
                number,
                ..Default::default()
            };
        }
        self.time.store(start.to_bits(), Ordering::Relaxed);
        // The long way of writing a path also takes those over 260 letters.
        let p = path.to_string_lossy();
        self.set("pause", false);
        // Even to go to 0 is a jump, and in a recording from TV it can go past the only whole picture.
        let start = if start > 0.0 { format!("{start:.3}") } else { "none".into() };
        self.tell(&["loadfile", &p, "replace", "-1", &format!("start={start},title=")]);
        number
    }

    pub fn time(&self) -> f64 {
        f64::from_bits(self.time.load(Ordering::Relaxed))
    }

    pub fn now(&self) -> Now {
        self.now.lock().unwrap().clone()
    }

    pub fn tell(&self, words: &[&str]) {
        let words: Vec<CString> = words.iter().map(|w| c(w)).collect();
        let mut list: Vec<*const c_char> = words.iter().map(|w| w.as_ptr()).collect();
        list.push(std::ptr::null());
        unsafe { (lib().unwrap().command_async)(self.h, 0, list.as_ptr()) };
    }

    pub fn set(&self, name: &str, on: bool) {
        self.set_text(name, if on { "yes" } else { "no" });
    }

    pub fn set_number(&self, name: &str, mut v: f64) {
        unsafe { (lib().unwrap().set_property_async)(self.h, 0, c(name).as_ptr(), DOUBLE, &mut v as *mut _ as *mut _) };
    }

    pub fn set_text(&self, name: &str, v: &str) {
        let v = c(v);
        let mut p = v.as_ptr();
        unsafe { (lib().unwrap().set_property_async)(self.h, 0, c(name).as_ptr(), STRING, &mut p as *mut _ as *mut _) };
    }

    pub fn resize(&self, w: u32, h: u32) {
        self.set_text("d3d11-composition-size", &format!("{}x{}", w.max(16), h.max(16)));
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.over.store(true, Ordering::SeqCst);
        unsafe { (lib().unwrap().wakeup)(self.h) };
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

const WATCHED: &[(&str, c_int)] = &[
    ("time-pos", DOUBLE),
    ("duration", DOUBLE),
    ("pause", FLAG),
    ("eof-reached", FLAG),
    ("idle-active", FLAG),
    ("seeking", FLAG),
    ("paused-for-cache", FLAG),
    ("volume", DOUBLE),
    ("mute", FLAG),
    ("speed", DOUBLE),
    ("loop-file", STRING),
    ("dwidth", INT),
    ("dheight", INT),
    ("video-params/rotate", INT),
    ("track-list", STRING),
    ("media-title", STRING),
    ("metadata/by-key/artist", STRING),
    ("metadata/by-key/album", STRING),
    ("video-codec", STRING),
    ("audio-codec", STRING),
    ("hwdec-current", STRING),
    ("container-fps", DOUBLE),
    ("frame-drop-count", INT),
    ("display-swapchain", INT),
];

fn listen(
    l: &Lib,
    h: Handle,
    now: &Mutex<Now>,
    time: &AtomicU64,
    over: &AtomicBool,
    swapchain: impl Fn(isize),
    wake: impl Fn(),
) {
    let mut shown = 0i64;
    let mut show = |v: i64| {
        if v != shown {
            shown = v;
            swapchain(v as isize);
        }
    };
    while !over.load(Ordering::SeqCst) {
        let e = unsafe { &*(l.wait_event)(h, -1.0) };
        match e.id {
            1 => break,
            // A new file
            6 => {
                let mut n = now.lock().unwrap();
                (n.started, n.ended, n.trouble) = (false, false, None);
            }
            // It is open. What is the same as in the file before would not be said again, so all is asked anew.
            8 => unsafe {
                (l.unobserve_property)(h, 0);
                for (n, f) in WATCHED {
                    (l.observe_property)(h, 0, c(n).as_ptr(), *f);
                }
            },
            // The end of one
            7 => {
                let end = unsafe { &*(e.data as *const EndFile) };
                if end.reason == 4 {
                    let words = match end.error {
                        -13 | -17 | -18 => "The file is damaged, or it is not what its name says.",
                        -16 => "There is nothing in it that can be played.",
                        _ => "It can't be played.",
                    };
                    now.lock().unwrap().trouble = Some(words.into());
                }
                wake();
            }
            // Playing goes on after a start or a jump
            21 => {
                now.lock().unwrap().started = true;
                crate::testing::seen("film moves");
                wake();
            }
            // The picture has a new form
            17 => {
                let mut v = 0i64;
                let name = c("display-swapchain");
                if unsafe { (l.get_property)(h, name.as_ptr(), INT, &mut v as *mut _ as *mut _) } >= 0 {
                    show(v);
                }
                wake();
            }
            22 => {
                let p = unsafe { &*(e.data as *const Property) };
                let name = unsafe { CStr::from_ptr(p.name) }.to_str().unwrap_or("");
                let has = !p.data.is_null() && p.format != 0;
                let real = || if has { unsafe { *(p.data as *const f64) } } else { 0.0 };
                let flag = || has && unsafe { *(p.data as *const c_int) } != 0;
                let whole = || if has { unsafe { *(p.data as *const i64) } } else { 0 };
                let words = || {
                    if has {
                        unsafe { CStr::from_ptr(*(p.data as *const *const c_char)) }.to_string_lossy().into_owned()
                    } else {
                        String::new()
                    }
                };
                if name == "time-pos" {
                    if has {
                        time.store(real().to_bits(), Ordering::Relaxed);
                    }
                    continue;
                }
                if name == "display-swapchain" {
                    show(whole());
                    continue;
                }
                let mut n = now.lock().unwrap();
                match name {
                    "duration" => n.length = real(),
                    "pause" => n.paused = flag(),
                    "eof-reached" => n.ended = flag(),
                    "idle-active" => n.idle = flag(),
                    "seeking" => n.seeking = flag(),
                    "paused-for-cache" => n.waiting = flag(),
                    "volume" if has => n.volume = real(),
                    "mute" => n.muted = flag(),
                    "speed" if has => n.speed = real(),
                    "loop-file" => n.repeat = words() == "inf",
                    "dwidth" => n.w = whole(),
                    "dheight" => n.h = whole(),
                    "video-params/rotate" => n.turned = has.then(whole),
                    "media-title" => n.title = words(),
                    "metadata/by-key/artist" => n.artist = words(),
                    "metadata/by-key/album" => n.album = words(),
                    "video-codec" => n.video_codec = words(),
                    "audio-codec" => n.audio_codec = words(),
                    "hwdec-current" => n.hardware = words(),
                    "container-fps" => n.frames = real(),
                    "frame-drop-count" => n.dropped = whole(),
                    "track-list" => read_tracks(&mut n, &words()),
                    _ => {}
                }
                drop(n);
                if name != "frame-drop-count" {
                    wake();
                }
            }
            _ => {}
        }
    }
    show(0);
    unsafe { (l.terminate_destroy)(h) };
}

fn read_tracks(n: &mut Now, json: &str) {
    let all: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
    n.tracks.clear();
    (n.picture, n.cover) = (false, false);
    for t in all.as_array().into_iter().flatten() {
        let s = |k: &str| t[k].as_str().unwrap_or("").to_string();
        let kind = s("type");
        if kind == "video" {
            if t["albumart"].as_bool() == Some(true) || t["image"].as_bool() == Some(true) {
                n.cover = true;
            } else {
                n.picture = true;
            }
        }
        let id = t["id"].as_i64().unwrap_or(0);
        let mut parts = vec![];
        if !s("title").is_empty() {
            parts.push(s("title"));
        }
        if !s("lang").is_empty() {
            parts.push(language(&s("lang")));
        }
        if t["forced"].as_bool() == Some(true) {
            parts.push("forced".into());
        }
        if kind == "audio" && parts.is_empty() {
            parts.push(s("codec").to_uppercase());
        }
        let name = if parts.is_empty() { format!("Track {id}") } else { parts.join(", ") };
        n.tracks.push(Track { id, kind, name, on: t["selected"].as_bool() == Some(true) });
    }
}

/// "de" and "ger" are both German.
fn language(code: &str) -> String {
    use windows::Win32::Globalization::*;
    let mut out = [0u16; 128];
    let n = unsafe { GetLocaleInfoEx(&HSTRING::from(code), LOCALE_SENGLISHLANGUAGENAME, Some(&mut out)) };
    let words = String::from_utf16_lossy(&out[..(n.max(1) - 1) as usize]);
    if n > 1 && !words.starts_with("Unknown") { words } else { code.to_string() }
}
