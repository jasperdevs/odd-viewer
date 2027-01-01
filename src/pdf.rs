//! Reads PDF files with PDFium. PDFium can do only one thing at a time, so each file has one thread that draws its
//! pages in small squares, and the window is never made to wait for it.

use crate::picture::Pixels;
use std::collections::{HashMap, VecDeque};
use std::ffi::{CString, c_char, c_int, c_uint, c_ulong, c_void};
use std::fs::File;
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use windows::Win32::System::LibraryLoader::*;
use windows::core::*;

type H = *mut c_void;

#[repr(C)]
#[derive(Default)]
struct Box4 {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

#[repr(C)]
struct Access {
    len: c_ulong,
    get: unsafe extern "C" fn(*mut c_void, c_ulong, *mut u8, c_ulong) -> c_int,
    with: *mut c_void,
}

macro_rules! functions {
    ($($name:ident: fn($($t:ty),*) $(-> $r:ty)?;)*) => {
        #[allow(non_snake_case)]
        struct Lib { $($name: unsafe extern "C" fn($($t),*) $(-> $r)?,)* }
        impl Lib {
            #[allow(clippy::missing_transmute_annotations)]
            unsafe fn load(m: windows::Win32::Foundation::HMODULE) -> Option<Lib> {
                unsafe { Some(Lib { $($name: std::mem::transmute::<unsafe extern "system" fn() -> isize, _>(
                    GetProcAddress(m, PCSTR(concat!("FPDF", stringify!($name), "\0").as_ptr()))
                        .or_else(|| GetProcAddress(m, PCSTR(concat!(stringify!($name), "\0").as_ptr())))?),)* }) }
            }
        }
    };
}

functions! {
    _InitLibrary: fn();
    _LoadCustomDocument: fn(*mut Access, *const c_char) -> H;
    _GetLastError: fn() -> c_ulong;
    _CloseDocument: fn(H);
    _GetPageCount: fn(H) -> c_int;
    _GetPageSizeByIndexF: fn(H, c_int, *mut [f32; 2]) -> c_int;
    _LoadPage: fn(H, c_int) -> H;
    _ClosePage: fn(H);
    _GetMetaText: fn(H, *const c_char, *mut c_void, c_ulong) -> c_ulong;
    Bitmap_CreateEx: fn(c_int, c_int, c_int, *mut c_void, c_int) -> H;
    Bitmap_Destroy: fn(H);
    _RenderPageBitmap: fn(H, H, c_int, c_int, c_int, c_int, c_int, c_int);
    _FFLDraw: fn(H, H, H, c_int, c_int, c_int, c_int, c_int, c_int);
    DOC_InitFormFillEnvironment: fn(H, *mut usize) -> H;
    DOC_ExitFormFillEnvironment: fn(H);
    _PageToDevice: fn(H, c_int, c_int, c_int, c_int, c_int, f64, f64, *mut c_int, *mut c_int) -> c_int;
    Text_LoadPage: fn(H) -> H;
    Text_ClosePage: fn(H);
    Text_CountChars: fn(H) -> c_int;
    Text_GetUnicode: fn(H, c_int) -> c_uint;
    Text_GetLooseCharBox: fn(H, c_int, *mut Box4) -> c_int;
    Link_Enumerate: fn(H, *mut c_int, *mut H) -> c_int;
    Link_GetAnnotRect: fn(H, *mut Box4) -> c_int;
    Link_GetDest: fn(H, H) -> H;
    Link_GetAction: fn(H) -> H;
    Action_GetURIPath: fn(H, H, *mut c_void, c_ulong) -> c_ulong;
    Action_GetDest: fn(H, H) -> H;
    Dest_GetDestPageIndex: fn(H, H) -> c_int;
    Dest_GetLocationInPage: fn(H, *mut c_int, *mut c_int, *mut c_int, *mut f32, *mut f32, *mut f32) -> c_int;
    Link_LoadWebLinks: fn(H) -> H;
    Link_CountWebLinks: fn(H) -> c_int;
    Link_GetURL: fn(H, c_int, *mut u16, c_int) -> c_int;
    Link_CountRects: fn(H, c_int) -> c_int;
    Link_GetRect: fn(H, c_int, c_int, *mut f64, *mut f64, *mut f64, *mut f64) -> c_int;
    Link_CloseWebLinks: fn(H);
    Bookmark_GetFirstChild: fn(H, H) -> H;
    Bookmark_GetNextSibling: fn(H, H) -> H;
    Bookmark_GetTitle: fn(H, *mut c_void, c_ulong) -> c_ulong;
    Bookmark_GetDest: fn(H, H) -> H;
    Bookmark_GetAction: fn(H) -> H;
}

/// Held for every call into PDFium, also between two files.
static ONE: Mutex<()> = Mutex::new(());

fn one() -> std::sync::MutexGuard<'static, ()> {
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}

fn lib() -> Option<&'static Lib> {
    static LIB: OnceLock<Option<Lib>> = OnceLock::new();
    LIB.get_or_init(|| unsafe {
        let path = crate::app::beside_program("pdfium.dll");
        let l = Lib::load(LoadLibraryExW(&HSTRING::from(path.as_os_str()), None, LOAD_WITH_ALTERED_SEARCH_PATH).ok()?)?;
        (l._InitLibrary)();
        Some(l)
    })
    .as_ref()
}

unsafe extern "C" fn read_block(with: *mut c_void, at: c_ulong, to: *mut u8, n: c_ulong) -> c_int {
    use std::os::windows::fs::FileExt;
    let f = unsafe { &*(with as *const File) };
    let mut to = unsafe { std::slice::from_raw_parts_mut(to, n as usize) };
    let mut at = at as u64;
    while !to.is_empty() {
        match f.seek_read(to, at) {
            Ok(n) if n > 0 => {
                at += n as u64;
                to = &mut to[n..];
            }
            _ => return 0,
        }
    }
    1
}

/// PDFium wants to be able to call these, but nothing here can be typed into.
unsafe extern "C" fn nothing() -> usize {
    0
}

/// In units of the window at full size, from the upper left corner of the page.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Place {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum To {
    Web(String),
    Page(usize, f32),
}

#[derive(Default)]
pub struct Words {
    pub letters: Vec<char>,
    pub places: Vec<Place>,
    pub links: Vec<(Place, To)>,
}

pub struct Head {
    pub text: String,
    pub deep: u8,
    pub to: Option<(usize, f32)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Tile {
    pub page: usize,
    /// How large the whole page is, in points of the screen. Before it is turned.
    pub w: u32,
    pub h: u32,
    pub turn: u8,
    pub x: u32,
    pub y: u32,
}

pub const TILE: u32 = 512;

impl Tile {
    /// The whole page as it lies on the screen.
    pub fn page_size(&self) -> (u32, u32) {
        if self.turn % 2 == 1 { (self.h, self.w) } else { (self.w, self.h) }
    }

    pub fn size(&self) -> (u32, u32) {
        let (w, h) = self.page_size();
        ((w - self.x * TILE).min(TILE), (h - self.y * TILE).min(TILE))
    }
}

pub type Spot = (usize, usize);

#[derive(Default)]
struct Asked {
    /// What is needed now, the most urgent first. Each time the window is drawn it is told anew.
    tiles: Vec<Tile>,
    words: Vec<usize>,
    copy: Option<(Spot, Spot)>,
    find: Option<String>,
    doing: Option<Tile>,
    stop: bool,
}

#[derive(Default)]
pub struct Done {
    pub tiles: VecDeque<(Tile, Pixels)>,
    pub words: Vec<(usize, Words)>,
    /// Where the words are that are looked for: page, first letter, how many.
    pub found: Vec<(usize, usize, usize)>,
    pub looked_at: usize,
}

struct Shared {
    asked: Mutex<Asked>,
    bell: Condvar,
    done: Mutex<Done>,
}

pub struct Pdf {
    pub sizes: Vec<(f32, f32)>,
    pub heads: Vec<Head>,
    pub facts: Vec<(String, String)>,
    shared: Arc<Shared>,
}

pub enum Trouble {
    Locked,
    Other(String),
}

struct Doc {
    l: &'static Lib,
    h: H,
    form: H,
    pages: VecDeque<(usize, H, H)>,
    sizes: Vec<(f32, f32)>,
    // These must stay where they are as long as the document is open.
    _access: Box<Access>,
    _file: Box<File>,
    _info: Box<[usize; 48]>,
}

const UNIT: f32 = 96.0 / 72.0;

fn wide(f: impl Fn(*mut c_void, c_ulong) -> c_ulong) -> String {
    let n = f(std::ptr::null_mut(), 0);
    if n < 2 {
        return String::new();
    }
    let mut v = vec![0u16; n as usize / 2 + 1];
    f(v.as_mut_ptr() as *mut _, n);
    let end = v.iter().position(|c| *c == 0).unwrap_or(v.len());
    String::from_utf16_lossy(&v[..end])
}

impl Doc {
    fn open(path: &Path, password: Option<&str>) -> std::result::Result<Doc, Trouble> {
        let why = |s: &str| Trouble::Other(s.to_string());
        let file = Box::new(File::open(path).map_err(|e| Trouble::Other(crate::picture::decode::why(&e)))?);
        let len = file.metadata().map_or(0, |m| m.len());
        let len = u32::try_from(len).map_err(|_| why("It is larger than four gigabytes."))?;
        if len == 0 {
            return Err(why("The file is empty."));
        }
        let mut access = Box::new(Access { len, get: read_block, with: &*file as *const File as *mut _ });
        let word = CString::new(password.unwrap_or("")).unwrap_or_default();
        let _one = one();
        let l = lib().ok_or_else(|| why("A part of OddViewer is missing: pdfium.dll."))?;
        unsafe {
            let h = (l._LoadCustomDocument)(&mut *access, word.as_ptr());
            if h.is_null() {
                return Err(if (l._GetLastError)() == 4 {
                    Trouble::Locked
                } else {
                    why(crate::picture::decode::DAMAGED)
                });
            }
            let mut info = Box::new([0usize; 48]);
            info[0] = 1;
            info[2..=15].fill(nothing as *const () as usize);
            let form = (l.DOC_InitFormFillEnvironment)(h, info.as_mut_ptr());
            let sizes = (0..(l._GetPageCount)(h))
                .map(|i| {
                    let mut s = [0f32; 2];
                    (l._GetPageSizeByIndexF)(h, i, &mut s);
                    // A page without a size would be nowhere.
                    let good = |v: f32| if v.is_finite() && v >= 1.0 { (v * UNIT).min(60000.0) } else { 800.0 };
                    (good(s[0]), good(s[1]))
                })
                .collect::<Vec<_>>();
            let d = Doc { l, h, form, pages: VecDeque::new(), sizes, _access: access, _file: file, _info: info };
            // Closing it takes the lock itself.
            drop(_one);
            if d.sizes.is_empty() { Err(why("There are no pages in it.")) } else { Ok(d) }
        }
    }

    /// A page, kept open for a while because taking it apart is what takes the time.
    fn page(&mut self, i: usize) -> Option<(H, H)> {
        if let Some(n) = self.pages.iter().position(|p| p.0 == i) {
            let p = self.pages.remove(n)?;
            self.pages.push_back(p);
            return Some((p.1, p.2));
        }
        unsafe {
            let p = (self.l._LoadPage)(self.h, i as c_int);
            if p.is_null() {
                return None;
            }
            let t = (self.l.Text_LoadPage)(p);
            self.pages.push_back((i, p, t));
            if self.pages.len() > 8 {
                self.close_page();
            }
            Some((p, t))
        }
    }

    fn close_page(&mut self) {
        if let Some((_, p, t)) = self.pages.pop_front() {
            unsafe {
                if !t.is_null() {
                    (self.l.Text_ClosePage)(t);
                }
                (self.l._ClosePage)(p);
            }
        }
    }

    fn tile(&mut self, t: Tile) -> Pixels {
        let (w, h) = t.size();
        let mut data = vec![255u8; (w * h * 4) as usize];
        if let Some((p, _)) = self.page(t.page) {
            let (pw, ph) = t.page_size();
            let (x, y) = (-((t.x * TILE) as c_int), -((t.y * TILE) as c_int));
            let (pw, ph, turn) = (pw as c_int, ph as c_int, t.turn as c_int);
            unsafe {
                let b =
                    (self.l.Bitmap_CreateEx)(w as c_int, h as c_int, 4, data.as_mut_ptr() as *mut _, w as c_int * 4);
                if !b.is_null() {
                    // 1: with notes and marks
                    (self.l._RenderPageBitmap)(b, p, x, y, pw, ph, turn, 1);
                    if !self.form.is_null() {
                        (self.l._FFLDraw)(self.form, b, p, x, y, pw, ph, turn, 1);
                    }
                    (self.l.Bitmap_Destroy)(b);
                }
            }
        }
        Pixels { w, h, data }
    }

    /// From the way PDF counts, from the lower left, and with pages that lie on their side.
    fn place(&self, page: usize, p: H, l: f64, t: f64, r: f64, b: f64) -> Place {
        let (w, h) = self.sizes[page];
        let fine = 16.0;
        let at = |x: f64, y: f64| {
            let (mut dx, mut dy) = (0, 0);
            unsafe {
                (self.l._PageToDevice)(p, 0, 0, (w * fine) as c_int, (h * fine) as c_int, 0, x, y, &mut dx, &mut dy)
            };
            (dx as f32 / fine, dy as f32 / fine)
        };
        let (a, b) = (at(l, t), at(r, b));
        Place { x: a.0.min(b.0), y: a.1.min(b.1), w: (a.0 - b.0).abs(), h: (a.1 - b.1).abs() }
    }

    /// The letters of a page that is only looked through. The pages that are on the screen stay open.
    fn letters_once(&mut self, i: usize) -> Vec<char> {
        let open = self.pages.len();
        if self.pages.iter().any(|p| p.0 == i) || open == 0 {
            return self.letters(i);
        }
        // It would take the place of the one that was used the longest time ago.
        let kept = std::mem::take(&mut self.pages);
        let out = self.letters(i);
        self.close_page();
        self.pages = kept;
        out
    }

    fn letters(&mut self, i: usize) -> Vec<char> {
        let Some((_, t)) = self.page(i).filter(|p| !p.1.is_null()) else { return vec![] };
        unsafe {
            let n = (self.l.Text_CountChars)(t).max(0);
            // Letters outside the first 65536 come as two halves. One place each keeps the count right.
            (0..n).map(|c| char::from_u32((self.l.Text_GetUnicode)(t, c)).unwrap_or('\u{fffd}')).collect()
        }
    }

    fn dest(&mut self, d: H) -> Option<(usize, f32)> {
        if d.is_null() {
            return None;
        }
        unsafe {
            let i =
                usize::try_from((self.l.Dest_GetDestPageIndex)(self.h, d)).ok().filter(|i| *i < self.sizes.len())?;
            let (mut hx, mut hy, mut hz, mut x, mut y, mut z) = (0, 0, 0, 0.0, 0.0, 0.0);
            (self.l.Dest_GetLocationInPage)(d, &mut hx, &mut hy, &mut hz, &mut x, &mut y, &mut z);
            // Good enough without opening the page: only a page on its side is not right.
            let top = if hy != 0 { (self.sizes[i].1 - y * UNIT).clamp(0.0, self.sizes[i].1) } else { 0.0 };
            Some((i, top))
        }
    }

    fn words(&mut self, i: usize) -> Words {
        let mut out = Words { letters: self.letters(i), ..Default::default() };
        let Some((p, t)) = self.page(i) else { return out };
        let l = self.l;
        unsafe {
            for c in 0..out.letters.len() {
                let mut b = Box4::default();
                let ok = (l.Text_GetLooseCharBox)(t, c as c_int, &mut b) != 0;
                let q = self.place(i, p, b.left as f64, b.top as f64, b.right as f64, b.bottom as f64);
                out.places.push(if ok { q } else { Place::default() });
            }
            let (mut at, mut link) = (0, std::ptr::null_mut());
            while (l.Link_Enumerate)(p, &mut at, &mut link) != 0 && out.links.len() < 5000 {
                let mut b = Box4::default();
                if (l.Link_GetAnnotRect)(link, &mut b) == 0 {
                    continue;
                }
                let place = self.place(i, p, b.left as f64, b.top as f64, b.right as f64, b.bottom as f64);
                let act = (l.Link_GetAction)(link);
                let mut to = (l.Link_GetDest)(self.h, link);
                if to.is_null() && !act.is_null() {
                    to = (l.Action_GetDest)(self.h, act);
                }
                if let Some((n, y)) = self.dest(to) {
                    out.links.push((place, To::Page(n, y)));
                } else if !act.is_null() {
                    let mut v = [0u8; 2048];
                    let n = (l.Action_GetURIPath)(self.h, act, v.as_mut_ptr() as *mut _, 2048) as usize;
                    if n > 1 && n <= 2048 {
                        out.links.push((place, To::Web(String::from_utf8_lossy(&v[..n - 1]).into_owned())));
                    }
                }
            }
            // Addresses that are only written there
            let web = if t.is_null() { std::ptr::null_mut() } else { (l.Link_LoadWebLinks)(t) };
            if !web.is_null() {
                for n in 0..(l.Link_CountWebLinks)(web).min(2000) {
                    let mut v = [0u16; 2048];
                    let long = (l.Link_GetURL)(web, n, v.as_mut_ptr(), 2048).clamp(1, 2048) as usize;
                    let to = To::Web(String::from_utf16_lossy(&v[..long - 1]));
                    for r in 0..(l.Link_CountRects)(web, n) {
                        let (mut a, mut b, mut c, mut d) = (0.0, 0.0, 0.0, 0.0);
                        if (l.Link_GetRect)(web, n, r, &mut a, &mut b, &mut c, &mut d) != 0 {
                            out.links.push((self.place(i, p, a, b, c, d), to.clone()));
                        }
                    }
                }
                (l.Link_CloseWebLinks)(web);
            }
        }
        out
    }

    fn heads(&mut self) -> Vec<Head> {
        let mut out = vec![];
        self.heads_in(std::ptr::null_mut(), 0, &mut out);
        out
    }

    fn heads_in(&mut self, of: H, deep: u8, out: &mut Vec<Head>) {
        let l = self.l;
        unsafe {
            let mut b = (l.Bookmark_GetFirstChild)(self.h, of);
            // A damaged file can lead in a circle.
            while !b.is_null() && out.len() < 1000 {
                let text = wide(|v, n| (l.Bookmark_GetTitle)(b, v, n));
                let mut d = (l.Bookmark_GetDest)(self.h, b);
                let act = (l.Bookmark_GetAction)(b);
                if d.is_null() && !act.is_null() {
                    d = (l.Action_GetDest)(self.h, act);
                }
                let to = self.dest(d);
                out.push(Head { text: text.split_whitespace().collect::<Vec<_>>().join(" "), deep, to });
                if deep < 3 {
                    self.heads_in(b, deep + 1, out);
                }
                b = (l.Bookmark_GetNextSibling)(self.h, b);
            }
        }
    }

    fn facts(&self) -> Vec<(String, String)> {
        [("Title", "Title"), ("Author", "Author"), ("Creator", "Made with")]
            .into_iter()
            .filter_map(|(tag, name)| {
                let tag = CString::new(tag).unwrap();
                let v = wide(|v, n| unsafe { (self.l._GetMetaText)(self.h, tag.as_ptr(), v, n) });
                (!v.trim().is_empty()).then(|| (name.to_string(), v.trim().to_string()))
            })
            .collect()
    }
}

impl Drop for Doc {
    fn drop(&mut self) {
        let _one = one();
        while !self.pages.is_empty() {
            self.close_page();
        }
        unsafe {
            if !self.form.is_null() {
                (self.l.DOC_ExitFormFillEnvironment)(self.form);
            }
            (self.l._CloseDocument)(self.h);
        }
    }
}

/// The text as it is read: lines end where they end on the page, and a word that was cut in two is whole again.
pub fn text_of(letters: &[char]) -> String {
    let mut out = String::new();
    let mut skip = false;
    for c in letters {
        match c {
            '\u{2}' | '\u{fffe}' => skip = true,
            '\r' => {}
            '\n' if std::mem::take(&mut skip) => {}
            '\n' => out.push('\n'),
            '\0' => {}
            c => {
                skip = false;
                out.push(*c);
            }
        }
    }
    out
}

fn fold(c: char) -> char {
    if c.is_whitespace() { ' ' } else { c.to_lowercase().next().unwrap_or(c) }
}

fn find_in(low: &[char], what: &[char]) -> Vec<usize> {
    let (mut out, mut i) = (vec![], 0);
    let Some(first) = what.first() else { return out };
    while let Some(n) = low[i..].iter().position(|c| c == first) {
        i += n;
        if low[i..].starts_with(what) {
            out.push(i);
            i += what.len();
        } else {
            i += 1;
        }
    }
    out
}

/// So many letters are kept to be searched again, in all pages together.
const MOST_KEPT: usize = 8 << 20;

fn work(mut d: Doc, s: Arc<Shared>) {
    enum Job {
        Tile(Tile),
        Words(usize),
        Copy(Spot, Spot),
        Find(usize),
    }
    let mut what: Vec<char> = vec![];
    let mut next = usize::MAX;
    // Each letter that is typed starts a new search. Taking the pages apart is nearly all of the work, so what was
    // found in them stays here.
    let mut read: HashMap<usize, Box<[char]>> = HashMap::new();
    let mut kept = 0;
    loop {
        let job = {
            let mut a = s.asked.lock().unwrap();
            loop {
                if a.stop {
                    return;
                }
                if let Some(f) = a.find.take() {
                    what = f.chars().map(fold).collect();
                    next = if what.is_empty() { usize::MAX } else { 0 };
                    let mut done = s.done.lock().unwrap();
                    done.found.clear();
                    done.looked_at = 0;
                }
                if let Some((x, y)) = a.copy.take() {
                    break Job::Copy(x, y);
                }
                if !a.tiles.is_empty() {
                    let t = a.tiles.remove(0);
                    a.doing = Some(t);
                    break Job::Tile(t);
                }
                if !a.words.is_empty() {
                    break Job::Words(a.words.remove(0));
                }
                if next < d.sizes.len() {
                    next += 1;
                    break Job::Find(next - 1);
                }
                a = s.bell.wait(a).unwrap();
            }
        };
        let _one = one();
        match job {
            Job::Tile(t) => {
                let p = d.tile(t);
                s.done.lock().unwrap().tiles.push_back((t, p));
                s.asked.lock().unwrap().doing = None;
            }
            Job::Words(i) => {
                let w = d.words(i);
                s.done.lock().unwrap().words.push((i, w));
            }
            Job::Copy(a, b) => {
                let mut out = String::new();
                for i in a.0..=b.0 {
                    let l = d.letters(i);
                    let from = if i == a.0 { a.1.min(l.len()) } else { 0 };
                    let to = if i == b.0 { b.1.min(l.len()) } else { l.len() };
                    out += &text_of(&l[from..to.max(from)]);
                    if i < b.0 {
                        out += "\n\n";
                    }
                }
                crate::app::post(move |a| {
                    crate::files::copy_text(&out);
                    a.say("Copied");
                });
            }
            Job::Find(i) => {
                let hits = match read.get(&i) {
                    Some(low) => find_in(low, &what),
                    None => {
                        let low: Box<[char]> = d.letters_once(i).into_iter().map(fold).collect();
                        let hits = find_in(&low, &what);
                        if kept + low.len() <= MOST_KEPT {
                            kept += low.len();
                            read.insert(i, low);
                        }
                        hits
                    }
                };
                let last = i + 1 == d.sizes.len();
                let mut done = s.done.lock().unwrap();
                done.looked_at = i + 1;
                let some = !hits.is_empty();
                done.found.extend(hits.into_iter().map(|h| (i, h, what.len())));
                if done.found.len() > 100_000 {
                    next = usize::MAX;
                }
                if !some && !last {
                    continue;
                }
            }
        }
        drop(_one);
        crate::app::wake();
    }
}

impl Pdf {
    pub fn open(path: &Path, password: Option<&str>) -> std::result::Result<Pdf, Trouble> {
        let mut d = Doc::open(path, password)?;
        let (heads, facts) = {
            let _one = one();
            (d.heads(), d.facts())
        };
        let shared = Arc::new(Shared { asked: Default::default(), bell: Condvar::new(), done: Default::default() });
        let sizes = d.sizes.clone();
        let s = shared.clone();
        // The handles are only used by this thread from now on, and every call holds the lock.
        struct Move(Doc);
        unsafe impl Send for Move {}
        let d = Move(d);
        std::thread::Builder::new()
            .name("pdf".into())
            .stack_size(16 << 20)
            .spawn(move || {
                let d = d;
                work(d.0, s)
            })
            .map_err(|e| Trouble::Other(e.to_string()))?;
        Ok(Pdf { sizes, heads, facts, shared })
    }

    /// The newest wishes. The older ones that nobody has started are forgotten.
    pub fn want(&self, mut tiles: Vec<Tile>, words: Vec<usize>) {
        let mut a = self.shared.asked.lock().unwrap();
        // Not again what is being drawn, or is drawn and only waits to be fetched.
        let done = self.shared.done.lock().unwrap();
        tiles.retain(|t| Some(*t) != a.doing && !done.tiles.iter().any(|d| d.0 == *t));
        drop(done);
        let some = !tiles.is_empty() || !words.is_empty();
        (a.tiles, a.words) = (tiles, words);
        drop(a);
        if some {
            self.shared.bell.notify_one();
        }
    }

    pub fn copy(&self, from: Spot, to: Spot) {
        self.shared.asked.lock().unwrap().copy = Some((from, to));
        self.shared.bell.notify_one();
    }

    pub fn find(&self, what: &str) {
        self.shared.asked.lock().unwrap().find = Some(what.into());
        self.shared.bell.notify_one();
    }

    pub fn done(&self) -> std::sync::MutexGuard<'_, Done> {
        self.shared.done.lock().unwrap()
    }
}

/// All text, page by page. For the command in the terminal.
pub fn all_text(path: &Path) -> std::result::Result<Vec<String>, Trouble> {
    let mut d = Doc::open(path, None)?;
    let _one = one();
    let out = (0..d.sizes.len()).map(|i| text_of(&d.letters(i))).collect();
    drop(_one);
    Ok(out)
}

impl Drop for Pdf {
    fn drop(&mut self) {
        self.shared.asked.lock().unwrap().stop = true;
        self.shared.bell.notify_one();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copied_text() {
        let c = |s: &str| s.chars().collect::<Vec<_>>();
        assert_eq!(text_of(&c("one\r\ntwo")), "one\ntwo");
        assert_eq!(text_of(&c("exam\u{2}\r\nple")), "example");
    }

    #[test]
    fn finding() {
        let c = |s: &str| s.chars().collect::<Vec<_>>();
        let low = |s: &str| s.chars().map(fold).collect::<Vec<_>>();
        assert_eq!(find_in(&low("The\r\nthe THE"), &c("the")), [0, 5, 9]);
        assert_eq!(find_in(&low("a"), &c("ab")), Vec::<usize>::new());
    }
}
