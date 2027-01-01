//! Reads archives and takes files out of them, many at the same time. ZIP and 7z are read here. For the others Windows
//! has a library, the one behind its own tar.

use sevenz_rust2 as seven;
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::os::windows::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::{SyncSender, sync_channel};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const DAMAGED: &str = "It is damaged.";
pub const LOCKED: &str = "It has a password.";
const NO_KEY: &str = "It has a password. OddViewer can open locked ZIP and 7z files, but not this kind.";
const OLD: &str = "It is damaged, or this Windows is too old to read it. ZIP and 7z always work.";
const WRONG: &str = "That is not the password.";
pub const STOPPED: &str = "Stopped";

/// Up to here a file is read whole and then written at once.
const SMALL: usize = 1 << 20;
/// From here on a second thread is worth it.
const LARGE: u64 = 16 << 20;
/// To make a file takes about as long as to write this much.
const EACH: u64 = 40_000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    /// With / between the folders, and without one at the end.
    pub name: String,
    pub size: u64,
    pub folder: bool,
    pub changed: Option<SystemTime>,
    /// Where it comes in the archive.
    at: usize,
    locked: bool,
    packed: u64,
    /// Another file of the archive that it is the same as.
    same: Option<String>,
    /// Only Windows can read how it is packed.
    foreign: bool,
}

enum How {
    Zip(zip::ZipArchive<Piece>),
    Seven(Box<seven::Archive>),
    Windows { raw: bool },
}

pub struct Archive {
    path: PathBuf,
    how: How,
    pub all: Vec<Entry>,
    word: Option<String>,
    /// It ends in the middle. What came before can be looked at.
    cut: bool,
}

/// How far it is. It can be told to stop.
#[derive(Default)]
pub struct Work {
    done: AtomicU64,
    all: AtomicU64,
    stop: AtomicBool,
    over: AtomicBool,
    shown: AtomicU64,
}

impl Work {
    fn add(&self, n: u64) {
        let now = self.done.fetch_add(n, Relaxed) + n;
        // Drawn again for every half percent.
        let step = self.all.load(Relaxed) / 200;
        if step > 0 && self.shown.swap(now / step, Relaxed) != now / step {
            crate::app::wake();
        }
    }

    /// From 0 to 1, or nothing when nobody knows.
    pub fn part(&self) -> Option<f32> {
        let all = self.all.load(Relaxed);
        (all > 0).then(|| (self.done.load(Relaxed) as f64 / all as f64).min(1.0) as f32)
    }

    pub fn stop(&self) {
        self.stop.store(true, Relaxed);
    }

    /// It has come to its end, in whatever way.
    pub fn end(&self) {
        self.over.store(true, Relaxed);
    }

    pub fn is_over(&self) -> bool {
        self.over.load(Relaxed)
    }

    pub fn stopped(&self) -> bool {
        self.stop.load(Relaxed)
    }
}

/// The passwords that were right, until the program ends.
static WORDS: LazyLock<Mutex<HashMap<PathBuf, String>>> = LazyLock::new(Default::default);

/// How many work at the same time. On a drive with a turning disk the head would only jump back and forth.
fn threads(places: &[&Path]) -> usize {
    let all = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(2, 16);
    if places.iter().any(|p| turns(p)) { 2 } else { all }
}

fn turns(place: &Path) -> bool {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use std::path::{Component, Prefix};
    use windows::Win32::{Foundation::HANDLE, System::IO::DeviceIoControl, System::Ioctl::*};
    let Some(Component::Prefix(p)) = place.components().next() else { return false };
    let (Prefix::Disk(d) | Prefix::VerbatimDisk(d)) = p.kind() else { return false };
    // Without any rights, which is enough to ask.
    let Ok(drive) = File::options().access_mode(0).open(format!("\\\\.\\{}:", d as char)) else { return false };
    let ask = STORAGE_PROPERTY_QUERY { PropertyId: StorageDeviceSeekPenaltyProperty, ..Default::default() };
    let mut said = DEVICE_SEEK_PENALTY_DESCRIPTOR::default();
    let mut n = 0;
    let r = unsafe {
        DeviceIoControl(
            HANDLE(drive.as_raw_handle()),
            IOCTL_STORAGE_QUERY_PROPERTY,
            Some(&ask as *const _ as *const _),
            size_of_val(&ask) as u32,
            Some(&mut said as *mut _ as *mut _),
            size_of_val(&said) as u32,
            Some(&mut n),
            None,
        )
    };
    r.is_ok() && n as usize >= size_of_val(&said) && said.IncursSeekPenalty
}

/// How many gigabytes of memory nobody uses.
fn free_memory() -> usize {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe { GlobalMemoryStatusEx(&mut m).map_or(1, |_| (m.ullAvailPhys >> 30) as usize) }
}

// ------------------------------------------------------------ the file itself

/// Each thread reads through one of its own, or they would wait for each other.
pub struct Piece {
    path: Arc<PathBuf>,
    file: File,
    size: u64,
    at: u64,
    from: u64,
    held: Vec<u8>,
}

const HELD: usize = 128 << 10;

impl Piece {
    fn open(path: &Path) -> io::Result<Piece> {
        let file = File::open(path)?;
        let size = file.metadata()?.len();
        Ok(Piece { path: Arc::new(path.to_owned()), file, size, at: 0, from: 0, held: vec![] })
    }

    fn again(&self) -> io::Result<Piece> {
        let file = File::open(&*self.path).or_else(|_| self.file.try_clone())?;
        Ok(Piece { path: self.path.clone(), file, size: self.size, at: 0, from: 0, held: vec![] })
    }
}

impl Clone for Piece {
    fn clone(&self) -> Piece {
        self.again().expect("the archive can be opened again")
    }
}

impl Read for Piece {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let end = self.from + self.held.len() as u64;
        if !(self.from..end).contains(&self.at) {
            if out.len() >= HELD {
                let n = self.file.seek_read(out, self.at)?;
                self.at += n as u64;
                return Ok(n);
            }
            self.held.resize(HELD, 0);
            let n = self.file.seek_read(&mut self.held, self.at);
            self.held.truncate(*n.as_ref().unwrap_or(&0));
            n?;
            self.from = self.at;
        }
        let held = &self.held[(self.at - self.from) as usize..];
        let n = held.len().min(out.len());
        out[..n].copy_from_slice(&held[..n]);
        self.at += n as u64;
        Ok(n)
    }
}

impl Seek for Piece {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let to = match to {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::End(n) => self.size.checked_add_signed(n),
            SeekFrom::Current(n) => self.at.checked_add_signed(n),
        };
        self.at = to.ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.at)
    }
}

// ------------------------------------------------------------ the library of Windows

mod windows_library {
    use super::*;
    use std::ffi::{c_char, c_int, c_void};
    use std::sync::OnceLock;
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
    use windows::core::{PCSTR, w};

    type Handle = *mut c_void;
    type Feeds = unsafe extern "C" fn(Handle, *mut c_void, *mut *const c_void) -> isize;
    type Reads = unsafe extern "C" fn(Handle) -> c_int;

    // Only what is read here. Others would start programs, or open files that a list names.
    const FILTERS: [&str; 9] = [
        "filter_gzip",
        "filter_bzip2",
        "filter_xz",
        "filter_lzma",
        "filter_lzip",
        "filter_zstd",
        "filter_lz4",
        "filter_compress",
        "filter_rpm",
    ];
    const FORMATS: [&str; 11] = [
        "format_tar",
        "format_cpio",
        "format_ar",
        "format_lha",
        "format_xar",
        "format_rar",
        "format_rar5",
        "format_iso9660",
        "format_cab",
        "format_7zip",
        "format_zip",
    ];

    macro_rules! functions {
        ($($name:ident: fn($($t:ty),*) $(-> $r:ty)?;)*) => {
            #[allow(non_snake_case)]
            struct Lib { $($name: unsafe extern "C" fn($($t),*) $(-> $r)?,)* reads: HashMap<&'static str, Reads> }
            impl Lib {
                #[allow(clippy::missing_transmute_annotations)]
                fn load(without: &[&str]) -> Option<Lib> {
                    unsafe {
                        let m = LoadLibraryExW(w!("archiveint.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
                        // An older Windows has fewer of them, and still reads the rest.
                        let mut reads = HashMap::new();
                        for n in FILTERS.iter().chain(&FORMATS).chain(&["format_raw"]).filter(|n| !without.contains(n)) {
                            let whole = format!("archive_read_support_{n}\0");
                            if let Some(f) = GetProcAddress(m, PCSTR(whole.as_ptr())) {
                                reads.insert(*n, std::mem::transmute::<unsafe extern "system" fn() -> isize, Reads>(f));
                            }
                        }
                        Some(Lib { $($name: std::mem::transmute::<unsafe extern "system" fn() -> isize, _>(
                            GetProcAddress(m, PCSTR(concat!("archive_", stringify!($name), "\0").as_ptr()))?),)* reads })
                    }
                }
            }
        };
    }

    functions! {
        read_new: fn() -> Handle;
        read_free: fn(Handle) -> c_int;
        read_open: fn(Handle, *mut c_void, *const c_void, Feeds, *const c_void) -> c_int;
        version_details: fn() -> *const c_char;
        read_open_filename_w: fn(Handle, *const u16, usize) -> c_int;
        read_next_header: fn(Handle, *mut Handle) -> c_int;
        read_data: fn(Handle, *mut c_void, usize) -> isize;
        error_string: fn(Handle) -> *const c_char;
        entry_pathname_w: fn(Handle) -> *const u16;
        entry_pathname: fn(Handle) -> *const c_char;
        entry_hardlink_w: fn(Handle) -> *const u16;
        entry_filetype: fn(Handle) -> u32;
        entry_size: fn(Handle) -> i64;
        entry_mtime: fn(Handle) -> i64;
        entry_is_encrypted: fn(Handle) -> c_int;
    }

    fn lib() -> Option<&'static Lib> {
        static LIB: OnceLock<Option<Lib>> = OnceLock::new();
        LIB.get_or_init(|| Lib::load(&[])).as_ref()
    }

    pub struct Reader {
        l: &'static Lib,
        h: Handle,
        /// It is read from here, and has to stay where it is.
        feed: Option<Box<Feed>>,
    }

    struct Feed {
        from: Box<dyn Read>,
        held: Vec<u8>,
        broken: bool,
    }

    unsafe extern "C" fn feed(_: Handle, me: *mut c_void, out: *mut *const c_void) -> isize {
        let me = unsafe { &mut *(me as *mut Feed) };
        let read = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| fill(&mut *me.from, &mut me.held)));
        match read {
            Ok(Ok(n)) => {
                unsafe { *out = me.held.as_ptr() as *const c_void };
                n as isize
            }
            _ => {
                me.broken = true;
                -1
            }
        }
    }

    /// One part after another, as some programs write them.
    struct Zst(Option<ruzstd::decoding::StreamingDecoder<BufReader<File>, ruzstd::decoding::FrameDecoder>>);

    impl Read for Zst {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            loop {
                let Some(d) = &mut self.0 else { return Ok(0) };
                let n = d.read(out)?;
                if n > 0 || out.is_empty() {
                    return Ok(n);
                }
                let mut rest = self.0.take().unwrap().into_inner();
                if rest.fill_buf()?.is_empty() {
                    return Ok(0);
                }
                self.0 = Some(ruzstd::decoding::StreamingDecoder::new(rest).map_err(io::Error::other)?);
            }
        }
    }

    /// Before Windows 11 the library does not know every way to pack. Then it is unpacked here, and it only sees the rest.
    /// Nothing when it needs no help.
    fn help(l: &Lib, path: &Path, always: bool) -> Option<Box<dyn Read>> {
        let p = unsafe { (l.version_details)() };
        let knows = if p.is_null() { "".into() } else { unsafe { std::ffi::CStr::from_ptr(p) }.to_string_lossy() };
        let lacks = |name: &str| always || !knows.contains(name);
        let mut start = [0; 6];
        let n = File::open(path).ok()?.read(&mut start).ok()?;
        let start = &start[..n];
        let file = BufReader::with_capacity(1 << 18, File::open(path).ok()?);
        if start == b"\xfd7zXZ\0" && lacks("liblzma") {
            Some(Box::new(lzma_rust2::XzReader::new(file, true)))
        } else if start.starts_with(b"LZIP") && lacks("liblzma") {
            Some(Box::new(lzma_rust2::LzipReader::new(file)))
        } else if start.starts_with(b"BZh") && lacks("bz2lib") {
            Some(Box::new(bzip2::bufread::MultiBzDecoder::new(file)))
        } else if start.starts_with(b"\x28\xb5\x2f\xfd") && lacks("libzstd") {
            Some(Box::new(Zst(Some(ruzstd::decoding::StreamingDecoder::new(file).ok()?))))
        } else if start.starts_with(b"\x5d\0\0")
            && matches!(crate::files::ends_with(path).as_str(), "lzma" | "tlz")
            && lacks("liblzma")
        {
            Some(Box::new(lzma_rust2::LzmaReader::new_mem_limit(file, 1 << 20, None).ok()?))
        } else {
            None
        }
    }

    impl Drop for Reader {
        fn drop(&mut self) {
            unsafe { (self.l.read_free)(self.h) };
        }
    }

    unsafe fn wide(p: *const u16) -> Option<String> {
        if p.is_null() {
            return None;
        }
        unsafe {
            let n = (0..).take_while(|i| *p.add(*i) != 0).count();
            Some(String::from_utf16_lossy(std::slice::from_raw_parts(p, n)))
        }
    }

    impl Reader {
        /// `raw`: one file that is only packed, and no archive.
        pub fn open(path: &Path, raw: bool) -> Result<Reader, String> {
            Self::with(path, raw, false)
        }

        fn with(path: &Path, raw: bool, always: bool) -> Result<Reader, String> {
            let l = lib().ok_or(OLD)?;
            unsafe {
                let mut r = Reader { l, h: (l.read_new)(), feed: None };
                if r.h.is_null() {
                    return Err(DAMAGED.into());
                }
                for name in FILTERS.iter().chain(if raw { &["format_raw"][..] } else { &FORMATS[..] }) {
                    if let Some(f) = l.reads.get(name) {
                        f(r.h);
                    }
                }
                let opened = if let Some(from) = help(l, path, always) {
                    let f = r.feed.insert(Box::new(Feed { from, held: vec![0; 1 << 18], broken: false }));
                    let me = &mut **f as *mut Feed as *mut c_void;
                    (l.read_open)(r.h, me, std::ptr::null(), feed, std::ptr::null())
                } else {
                    let p = crate::files::wide(path);
                    (l.read_open_filename_w)(r.h, p.as_ptr(), 1 << 20)
                };
                if opened < -20 {
                    return Err(r.why());
                }
                Ok(r)
            }
        }

        fn why(&self) -> String {
            let p = unsafe { (self.l.error_string)(self.h) };
            let words = if p.is_null() {
                String::new()
            } else {
                unsafe { std::ffi::CStr::from_ptr(p) }.to_string_lossy().to_lowercase()
            };
            let locked = ["encrypt", "passphrase", "password"].iter().any(|w| words.contains(w));
            if locked {
                NO_KEY.into()
            } else if self.feed.as_ref().is_some_and(|f| f.broken) {
                DAMAGED.into()
            } else if self.l.reads.len() <= FILTERS.len() + FORMATS.len() {
                OLD.into()
            } else {
                DAMAGED.into()
            }
        }

        /// The next one, also when it is of a kind that has no name here. Its number is all that counts then.
        pub fn next(&mut self) -> Option<Result<Entry, String>> {
            unsafe {
                let mut e = std::ptr::null_mut();
                let r = (self.l.read_next_header)(self.h, &mut e);
                if r == 1 {
                    return None;
                }
                if r < -20 || e.is_null() {
                    return Some(Err(self.why()));
                }
                let kind = (self.l.entry_filetype)(e) & 0o170000;
                let same = wide((self.l.entry_hardlink_w)(e)).map(|n| clean(&n));
                // Links could lead out of the archive, and devices are not for Windows.
                let name = if matches!(kind, 0o040000 | 0o100000) || same.is_some() {
                    wide((self.l.entry_pathname_w)(e)).or_else(|| {
                        let p = (self.l.entry_pathname)(e);
                        (!p.is_null()).then(|| std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned())
                    })
                } else {
                    None
                };
                let when = (self.l.entry_mtime)(e);
                Some(Ok(Entry {
                    name: clean(&name.unwrap_or_default()),
                    size: (self.l.entry_size)(e).max(0) as u64,
                    folder: kind == 0o040000,
                    changed: (when > 0).then(|| UNIX_EPOCH.checked_add(Duration::from_secs(when as u64))).flatten(),
                    locked: (self.l.entry_is_encrypted)(e) > 0,
                    same,
                    ..Default::default()
                }))
            }
        }
    }

    /// The same small archive, packed in every way that an older Windows does not know.
    #[test]
    fn what_windows_can_not_unpack() {
        let dir = std::env::temp_dir().join(format!("oddviewer-packed-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let all: [(&str, &[u8]); 4] = [
            ("two.tar.xz", include_bytes!("tests/two.tar.xz")),
            ("two.tar.lzma", include_bytes!("tests/two.tar.lzma")),
            ("two.tar.bz2", include_bytes!("tests/two.tar.bz2")),
            ("two.tar.zst", include_bytes!("tests/two.tar.zst")),
        ];
        for (name, data) in all {
            let p = dir.join(name);
            std::fs::write(&p, data).unwrap();
            // With our own, and then the way this Windows does it.
            assert!(help(lib().unwrap(), &p, true).is_some());
            for always in [true, false] {
                let mut r = Reader::with(&p, false, always).unwrap();
                let mut seen = vec![];
                while let Some(e) = r.next() {
                    let (e, mut text) = (e.unwrap(), String::new());
                    r.read_to_string(&mut text).unwrap();
                    seen.push((e.name, text));
                }
                let of = |a: &str, b: &str| (a.to_string(), b.to_string());
                assert_eq!(seen, [of("\u{65e5}\u{672c}/a.txt", "hello"), of("b.txt", "world")], "{name} {always}");
            }
            std::fs::write(&p, &data[..data.len() * 2 / 3]).unwrap();
            let cut = Reader::with(&p, false, true).and_then(|mut r| {
                while let Some(e) = r.next() {
                    e?;
                    io::copy(&mut r, &mut io::sink()).map_err(|e| e.to_string())?;
                }
                Ok(())
            });
            assert!(cut.is_err(), "{name}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_older_windows_reads_the_rest() {
        let l = Lib::load(&["filter_zstd", "filter_lz4", "format_rar5"]).unwrap();
        assert!(l.reads.contains_key("format_tar") && !l.reads.contains_key("format_rar5"));
    }

    impl Read for Reader {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            let n = unsafe { (self.l.read_data)(self.h, out.as_mut_ptr() as *mut c_void, out.len()) };
            if n < 0 { Err(io::Error::other(self.why())) } else { Ok(n as usize) }
        }
    }
}

use windows_library::Reader;

// ------------------------------------------------------------ what is in it

fn clean(name: &str) -> String {
    let n = name.replace('\\', "/");
    let mut n = n.trim_matches('/');
    while let Some(r) = n.strip_prefix("./") {
        n = r.trim_start_matches('/');
    }
    if n == "." { String::new() } else { n.to_string() }
}

impl Archive {
    pub fn open(path: &Path) -> Result<Archive, String> {
        let word = WORDS.lock().unwrap().get(path).cloned();
        Self::with(path, word)
    }

    fn with(path: &Path, word: Option<String>) -> Result<Archive, String> {
        let mut start = [0; 6];
        let mut file = Piece::open(path).map_err(|e| crate::picture::decode::why(&e))?;
        let n = file.read(&mut start).unwrap_or(0);
        let start = &start[..n];
        let made = |how, all, cut| Ok(Archive { path: path.to_owned(), how, all, word: word.clone(), cut });
        if start.starts_with(b"PK\x03\x04") || start.starts_with(b"PK\x05\x06") {
            // One whose end is missing may still have most of its files. Windows reads it from the beginning.
            if let Ok(z) = zip::ZipArchive::new(file) {
                let all = in_zip(&z);
                return made(How::Zip(z), all, false);
            }
        } else if start == b"7z\xbc\xaf\x27\x1c" {
            let w = word.as_deref().map_or(seven::Password::empty(), seven::Password::new);
            match seven::Archive::read(&mut file, &w) {
                Ok(a) => {
                    let all = in_seven(&a);
                    return made(How::Seven(Box::new(a)), all, false);
                }
                Err(e) if is_locked(&e) => return Err(LOCKED.into()),
                // With a wrong word the list is only noise.
                Err(_) if word.is_some() => return Err(WRONG.into()),
                Err(_) => {}
            }
        }
        let packed = matches!(
            crate::files::ends_with(path).as_str(),
            "gz" | "bz2" | "xz" | "zst" | "lz" | "lzma" | "lz4" | "z" | "txz" | "tgz"
        );
        match in_windows(path, false) {
            Ok((all, cut)) if !all.is_empty() || !packed => made(How::Windows { raw: false }, all, cut),
            // One file that is only packed, such as a .gz, is no archive.
            _ if packed => {
                let (mut all, cut) = in_windows(path, true)?;
                if let Some(e) = all.first_mut() {
                    e.name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                    e.changed = None;
                }
                made(How::Windows { raw: true }, all, cut)
            }
            Ok(_) => Err(DAMAGED.into()),
            Err(why) => Err(why),
        }
    }

    /// What is wrong before anything is written.
    fn refuses(&self, jobs: &[Job]) -> Result<(), String> {
        match jobs.iter().any(|j| j.locked) {
            false => Ok(()),
            true if matches!(self.how, How::Windows { .. }) => Err(NO_KEY.into()),
            true if self.word.is_none() => Err(LOCKED.into()),
            true => Ok(()),
        }
    }
}

fn in_zip(z: &zip::ZipArchive<Piece>) -> Vec<Entry> {
    use zip::CompressionMethod as M;
    let mut out = Vec::with_capacity(z.len());
    for at in 0..z.len() {
        let Ok(f) = z.by_index_data(at) else { continue };
        let name = f.name().unwrap_or_default();
        out.push(Entry {
            folder: name.ends_with(['/', '\\']),
            name: clean(&name),
            size: f.size(),
            changed: f.last_modified().and_then(local_time),
            at,
            locked: f.encrypted(),
            packed: f.compressed_size(),
            same: None,
            foreign: !matches!(f.compression(), M::Stored | M::Deflated | M::Deflate64 | M::Bzip2 | M::Lzma | M::Xz),
        });
    }
    out
}

fn in_seven(a: &seven::Archive) -> Vec<Entry> {
    let mut out = Vec::with_capacity(a.files.len());
    for (at, f) in a.files.iter().enumerate().filter(|f| !f.1.is_anti_item) {
        // In tenths of a millionth of a second since 1601.
        let when = f.has_last_modified_date.then(|| u64::from(f.last_modified_date));
        out.push(Entry {
            name: clean(&f.name),
            size: f.size,
            folder: f.is_directory,
            changed: when.and_then(since_1601),
            at,
            locked: a.is_file_encrypted(at),
            ..Default::default()
        });
    }
    out
}

fn in_windows(path: &Path, raw: bool) -> Result<(Vec<Entry>, bool), String> {
    let mut r = Reader::open(path, raw)?;
    let mut out: Vec<Entry> = vec![];
    for at in 0.. {
        match r.next() {
            None => break,
            Some(Ok(e)) if e.name.is_empty() => {}
            Some(Ok(e)) => out.push(Entry { at, ..e }),
            Some(Err(_)) if !out.is_empty() => return Ok((out, true)),
            Some(Err(why)) => return Err(why),
        }
    }
    Ok((out, false))
}

fn since_1601(n: u64) -> Option<SystemTime> {
    let since = n.checked_sub(116_444_736_000_000_000)?;
    UNIX_EPOCH.checked_add(Duration::from_micros(since / 10))
}

/// A ZIP has the time of the clock on the wall.
fn local_time(d: zip::DateTime) -> Option<SystemTime> {
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::Time::{SystemTimeToFileTime, TzSpecificLocalTimeToSystemTime};
    let wall = SYSTEMTIME {
        wYear: d.year(),
        wMonth: d.month() as u16,
        wDay: d.day() as u16,
        wHour: d.hour() as u16,
        wMinute: d.minute() as u16,
        wSecond: d.second() as u16,
        ..Default::default()
    };
    let (mut world, mut t) = (SYSTEMTIME::default(), FILETIME::default());
    unsafe {
        TzSpecificLocalTimeToSystemTime(None, &wall, &mut world).ok()?;
        SystemTimeToFileTime(&world, &mut t).ok()?;
    }
    since_1601((t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64)
}

// ------------------------------------------------------------ out of it

struct Job {
    at: usize,
    to: PathBuf,
    size: u64,
    packed: u64,
    changed: Option<SystemTime>,
    locked: bool,
    foreign: bool,
    name: String,
    same: Option<String>,
}

impl Job {
    fn new(e: &Entry, to: PathBuf) -> Job {
        Job {
            at: e.at,
            to,
            size: e.size,
            packed: e.packed,
            changed: e.changed,
            locked: e.locked,
            foreign: e.foreign,
            name: e.name.clone(),
            same: e.same.clone(),
        }
    }
}

struct Put<'a> {
    /// Windows warns about files from the internet, and also about what was in them.
    mark: Option<Vec<u8>>,
    work: &'a Work,
    /// Whoever sees the file may already read it, so it only gets its name when it is complete. And when one can't be
    /// read, the others still can.
    careful: bool,
    /// A size is not known for each of them.
    any_size: bool,
    threads: usize,
    why: Mutex<Option<String>>,
}

fn trouble(e: io::Error) -> String {
    match e.raw_os_error() {
        Some(112) => "There is not enough room on the drive.",
        // The drive is made like an old memory stick.
        Some(223) => "A file in it is larger than this drive can keep.",
        Some(5 | 19) => "Nothing can be written into this folder.",
        _ => "A file in it can't be written.",
    }
    .into()
}

fn is_locked(e: &seven::Error) -> bool {
    matches!(e, seven::Error::PasswordRequired)
}

fn fill(from: &mut dyn Read, buf: &mut [u8]) -> io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match from.read(&mut buf[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(n)
}

impl Put<'_> {
    fn over(&self) -> bool {
        self.work.stopped() || (!self.careful && self.why.lock().unwrap().is_some())
    }

    fn fail(&self, why: String) {
        self.why.lock().unwrap().get_or_insert(why);
    }

    fn end(&self) -> Result<(), String> {
        if self.work.stopped() {
            return Err(STOPPED.into());
        }
        self.why.lock().unwrap().take().map_or(Ok(()), Err)
    }

    fn bad(&self, j: &Job, e: &io::Error) -> String {
        let said = e.to_string();
        if said == NO_KEY || said == OLD {
            said
        } else if j.locked {
            WRONG.into()
        } else {
            DAMAGED.into()
        }
    }

    /// Reads one to its end, which is also where its checksum is compared.
    fn file(&self, j: &Job, from: &mut dyn Read, buf: &mut Vec<u8>) -> Result<(), String> {
        // One more than it should have, to see its end.
        let room = if self.any_size { SMALL } else { (j.size.min(SMALL as u64 - 1) + 1) as usize };
        buf.resize(room, 0);
        let mut n = fill(from, buf).map_err(|e| self.bad(j, &e))?;
        if n < buf.len() {
            if !self.any_size && n as u64 != j.size {
                return Err(DAMAGED.into());
            }
            return self.whole(j, &buf[..n]);
        }
        buf.resize(SMALL, 0);
        let half = self.half(j);
        let mut f = File::create(&half).map_err(trouble)?;
        if !self.any_size && j.size >= LARGE {
            self.long(j, from, std::mem::take(buf), &mut f)?;
            self.work.add(EACH);
            return self.finish(j, f, &half);
        }
        let mut all = 0;
        loop {
            all += n as u64;
            // Not more than it says it is.
            if !self.any_size && all > j.size {
                return Err(DAMAGED.into());
            }
            f.write_all(&buf[..n]).map_err(trouble)?;
            self.work.add(n as u64);
            if self.work.stopped() {
                return Err(STOPPED.into());
            }
            n = fill(from, buf).map_err(|e| self.bad(j, &e))?;
            if n == 0 {
                break;
            }
        }
        if !self.any_size && all != j.size {
            return Err(DAMAGED.into());
        }
        self.work.add(EACH);
        self.finish(j, f, &half)
    }

    /// Unpacks a long one, while another thread writes what has come out of it so far.
    fn long(&self, j: &Job, from: &mut dyn Read, first: Vec<u8>, f: &mut File) -> Result<(), String> {
        let (send, get) = sync_channel::<Vec<u8>>(2);
        let (back, empty) = std::sync::mpsc::channel();
        std::thread::scope(|s| {
            let writer = s.spawn(move || -> Result<(), String> {
                for b in get {
                    f.write_all(&b).map_err(trouble)?;
                    let _ = back.send(b);
                }
                Ok(())
            });
            let (mut now, mut all, mut made) = (first, 0, 1);
            let read = loop {
                all += now.len() as u64;
                // Not more than it says it is.
                if all > j.size {
                    break Err(DAMAGED.into());
                }
                self.work.add(now.len() as u64);
                if self.work.stopped() {
                    break Err(STOPPED.into());
                }
                // When nobody takes it any more, the other one says why.
                if send.send(now).is_err() {
                    break Ok(());
                }
                now = if made < 4 {
                    made += 1;
                    vec![0; SMALL]
                } else {
                    empty.recv().unwrap_or_default()
                };
                now.resize(SMALL, 0);
                match fill(from, &mut now) {
                    Ok(0) => break if all == j.size { Ok(()) } else { Err(DAMAGED.into()) },
                    Ok(n) => now.truncate(n),
                    Err(e) => break Err(self.bad(j, &e)),
                }
            };
            drop(send);
            writer.join().unwrap_or(Err(DAMAGED.into()))?;
            read
        })
    }

    fn whole(&self, j: &Job, data: &[u8]) -> Result<(), String> {
        let half = self.half(j);
        let mut f = File::create(&half).map_err(trouble)?;
        f.write_all(data).map_err(trouble)?;
        self.work.add(data.len() as u64 + EACH);
        self.finish(j, f, &half)
    }

    fn half(&self, j: &Job) -> PathBuf {
        if !self.careful {
            return j.to.clone();
        }
        static NUMBER: AtomicUsize = AtomicUsize::new(0);
        j.to.with_file_name(format!("{}.half", NUMBER.fetch_add(1, Relaxed)))
    }

    fn finish(&self, j: &Job, f: File, half: &Path) -> Result<(), String> {
        if self.mark.is_none()
            && let Some(t) = j.changed
        {
            let _ = f.set_modified(t);
        }
        drop(f);
        if let Some(m) = &self.mark {
            let _ = std::fs::write(format!("{}:Zone.Identifier", half.display()), m);
            // The mark counts as a change.
            if let Some(t) = j.changed
                && let Ok(f) = File::options().write(true).open(half)
            {
                let _ = f.set_modified(t);
            }
        }
        if self.careful
            && let Err(e) = std::fs::rename(half, &j.to)
        {
            let _ = std::fs::remove_file(half);
            // Somebody else took it out in the meantime.
            if !j.to.is_file() {
                return Err(trouble(e));
            }
        }
        Ok(())
    }

    /// One after another comes out of the archive, and many are written at the same time.
    fn writers<'j>(&self, f: impl FnOnce(&SyncSender<(&'j Job, Vec<u8>)>)) {
        let (send, get) = sync_channel::<(&Job, Vec<u8>)>(64);
        let get = Mutex::new(get);
        std::thread::scope(|s| {
            for _ in 0..self.threads {
                s.spawn(|| {
                    loop {
                        let Ok((j, data)) = get.lock().unwrap().recv() else { return };
                        if !self.over()
                            && let Err(why) = self.whole(j, &data)
                        {
                            self.fail(why);
                        }
                    }
                });
            }
            f(&send);
            drop(send);
        });
    }

    fn pass<'j>(&self, j: &'j Job, from: &mut dyn Read, send: &SyncSender<(&'j Job, Vec<u8>)>, buf: &mut Vec<u8>) {
        let r = if j.size < SMALL as u64 && !self.any_size {
            let mut data = vec![0; j.size as usize + 1];
            match fill(from, &mut data) {
                Ok(n) if n as u64 == j.size => {
                    data.truncate(n);
                    let _ = send.send((j, data));
                    Ok(())
                }
                Ok(_) => Err(DAMAGED.into()),
                Err(e) => Err(self.bad(j, &e)),
            }
        } else {
            self.file(j, from, buf)
        };
        if let Err(why) = r {
            self.fail(why);
        }
    }

    fn out_of_zip(&self, z: &zip::ZipArchive<Piece>, mut jobs: Vec<Job>, word: Option<&str>) {
        // The large ones first, or one of them would be left for the end.
        jobs.sort_by_key(|j| if j.packed > 4 << 20 { (0, u64::MAX - j.packed) } else { (1, 0) });
        let next = AtomicUsize::new(0);
        std::thread::scope(|s| {
            for _ in 0..self.threads.min(jobs.len()) {
                s.spawn(|| {
                    let mut z = z.clone();
                    let mut buf = vec![];
                    while let Some(j) = jobs.get(next.fetch_add(1, Relaxed)).filter(|_| !self.over()) {
                        let f = match word.filter(|_| j.locked) {
                            Some(w) => z.by_index_decrypt(j.at, w.as_bytes()),
                            None => z.by_index(j.at),
                        };
                        let r = match f {
                            Ok(mut f) => self.file(j, &mut f, &mut buf),
                            Err(_) => Err(if j.locked { WRONG } else { DAMAGED }.into()),
                        };
                        if let Err(why) = r {
                            self.fail(why);
                        }
                    }
                });
            }
        });
    }

    /// Says no when it is packed in a way that is not known here.
    fn out_of_seven(&self, a: &seven::Archive, jobs: &[Job], path: &Path, word: Option<&str>) -> bool {
        let wanted: HashMap<usize, &Job> = jobs.iter().map(|j| (j.at, j)).collect();
        let mut blocks: Vec<usize> =
            jobs.iter().filter_map(|j| a.stream_map.file_block_index.get(j.at).copied().flatten()).collect();
        blocks.sort_unstable();
        blocks.dedup();
        let last: HashMap<usize, usize> = jobs
            .iter()
            .filter_map(|j| a.stream_map.file_block_index.get(j.at).copied().flatten().map(|b| (b, j.at)))
            .fold(HashMap::new(), |mut m, (b, at)| {
                m.entry(b).and_modify(|l: &mut usize| *l = at.max(*l)).or_insert(at);
                m
            });
        // Each needs memory of its own, up to the size of its dictionary.
        let side = blocks.len().min(free_memory()).min(self.threads).clamp(1, 6);
        let each = (self.threads / side).max(1) as u32;
        let w = word.map_or(seven::Password::empty(), seven::Password::new);
        let (next, known) = (AtomicUsize::new(0), AtomicBool::new(true));
        self.writers(|send| {
            for j in jobs.iter().filter(|j| !a.files[j.at].has_stream) {
                let _ = send.send((j, vec![]));
            }
            std::thread::scope(|s| {
                for _ in 0..side.min(blocks.len()) {
                    s.spawn(|| {
                        let Ok(mut file) = Piece::open(path) else { return self.fail(DAMAGED.into()) };
                        let mut buf = vec![];
                        while let Some(b) = blocks.get(next.fetch_add(1, Relaxed)).filter(|_| !self.over()) {
                            let mut at = a.stream_map.block_first_file_index[*b];
                            let r = seven::BlockDecoder::new(each, *b, a, &w, &mut file).for_each_entries(
                                &mut |f, from| {
                                    if let Some(j) = wanted.get(&at).filter(|_| f.has_stream) {
                                        self.pass(j, from, send, &mut buf);
                                    }
                                    at += 1;
                                    Ok(at <= last[b] && !self.over())
                                },
                            );
                            match r {
                                Ok(_) => {}
                                Err(seven::Error::UnsupportedCompressionMethod(_) | seven::Error::Unsupported(_)) => {
                                    known.store(false, Relaxed);
                                    return;
                                }
                                Err(e) if is_locked(&e) => self.fail(LOCKED.into()),
                                Err(_) => self.fail(if word.is_some() { WRONG } else { DAMAGED }.into()),
                            }
                        }
                    });
                }
            });
        });
        known.load(Relaxed)
    }

    /// `named`: the numbers are from somewhere else, so only the names count.
    fn out_of_windows(&self, path: &Path, jobs: &[Job], raw: bool, named: Option<&[Entry]>) {
        let by_number: HashMap<usize, &Job> = jobs.iter().map(|j| (j.at, j)).collect();
        let by_name: HashMap<&str, &Job> = jobs.iter().map(|j| (j.name.as_str(), j)).collect();
        let mut left = jobs.iter().filter(|j| j.same.is_none()).count();
        // A name can be there more than once. Then only the last one counts.
        let mut times: HashMap<&str, usize> = HashMap::new();
        for e in named.into_iter().flatten().filter(|e| !e.folder && by_name.contains_key(e.name.as_str())) {
            *times.entry(&e.name).or_default() += 1;
        }
        self.writers(|send| {
            let mut r = match Reader::open(path, raw) {
                Ok(r) => r,
                Err(why) => return self.fail(why),
            };
            let mut buf = vec![];
            for at in 0.. {
                if left == 0 || self.over() {
                    return;
                }
                let e = match r.next() {
                    Some(Ok(e)) => e,
                    Some(Err(why)) => return self.fail(why),
                    None => return self.fail(DAMAGED.into()),
                };
                let j = if named.is_some() { by_name.get(e.name.as_str()) } else { by_number.get(&at) };
                if let Some(j) = j.filter(|j| j.same.is_none() && !e.folder) {
                    if let Some(n) = times.get_mut(e.name.as_str()) {
                        *n = n.wrapping_sub(1);
                        if *n != 0 {
                            continue;
                        }
                    }
                    self.pass(j, &mut r, send, &mut buf);
                    left -= 1;
                }
            }
        });
    }
}

impl Archive {
    fn run(&self, jobs: Vec<Job>, work: &Work, careful: bool) -> Result<(), String> {
        self.refuses(&jobs)?;
        let folders: HashSet<&Path> = jobs.iter().filter_map(|j| j.to.parent()).collect();
        for f in folders {
            std::fs::create_dir_all(f).map_err(trouble)?;
        }
        let any_size = matches!(self.how, How::Windows { raw: true });
        let put = Put {
            mark: std::fs::read(format!("{}:Zone.Identifier", self.path.display())).ok(),
            work,
            careful,
            any_size,
            threads: threads(&[self.path.as_path(), jobs.first().map_or(self.path.as_path(), |j| &j.to)]),
            why: Mutex::new(None),
        };
        let word = self.word.as_deref();
        let mut links = vec![];
        match &self.how {
            How::Zip(z) => {
                let (foreign, own): (Vec<Job>, Vec<Job>) = jobs.into_iter().partition(|j| j.foreign);
                put.out_of_zip(z, own, word);
                if !foreign.is_empty() && !put.over() {
                    if foreign.iter().any(|j| j.locked) {
                        return Err(NO_KEY.into());
                    }
                    put.out_of_windows(&self.path, &foreign, false, Some(&self.all));
                }
            }
            How::Seven(a) => {
                if !put.out_of_seven(a, &jobs, &self.path, word) && !put.over() {
                    if jobs.iter().any(|j| j.locked) {
                        return Err(NO_KEY.into());
                    }
                    work.done.store(0, Relaxed);
                    put.out_of_windows(&self.path, &jobs, false, Some(&self.all));
                }
            }
            How::Windows { raw } => {
                put.out_of_windows(&self.path, &jobs, *raw, None);
                links = jobs.iter().filter_map(|j| Some((j.to.clone(), j.same.clone()?))).collect();
                if !links.is_empty() {
                    let of: HashMap<&str, &Path> = jobs.iter().map(|j| (j.name.as_str(), j.to.as_path())).collect();
                    let (mut copies, mut rest) = (vec![], vec![]);
                    for (to, same) in links.drain(..) {
                        match of.get(same.as_str()) {
                            Some(from) => copies.push((from.to_path_buf(), to)),
                            None => rest.push((to, same)),
                        }
                    }
                    put.end()?;
                    for (from, to) in copies {
                        std::fs::copy(from, to).map_err(trouble)?;
                    }
                    links = rest;
                }
            }
        }
        put.end()?;
        // It is the same as one that was not asked for.
        for (to, same) in links {
            let e = self.all.iter().find(|e| e.name == same && e.same.is_none() && !e.folder).ok_or(DAMAGED)?;
            self.run(vec![Job::new(e, to)], work, careful)?;
        }
        Ok(())
    }

    /// Takes files out into `folder` and says where they are, in the same order. With an error, some may still be there.
    pub fn take(&self, names: &[String], folder: &Path) -> (Vec<PathBuf>, Result<(), String>) {
        // Most ask for a single one out of many.
        let asked: HashSet<&str> = names.iter().map(|n| n.as_str()).collect();
        let known: HashMap<&str, &Entry> = self
            .all
            .iter()
            .filter(|e| !e.folder && asked.contains(e.name.as_str()))
            .map(|e| (e.name.as_str(), e))
            .collect();
        let mut out = vec![];
        let mut jobs: HashMap<PathBuf, Job> = HashMap::new();
        for n in names {
            let e = known.get(n.as_str());
            // Each in a folder of its own: "Read.txt" and "read.txt" would be one file here.
            let to = e.map_or(folder.to_owned(), |e| folder.join(e.at.to_string())).join(safe(n));
            if let Some(e) = e.filter(|_| !to.is_file()) {
                jobs.insert(to.clone(), Job::new(e, to.clone()));
            }
            out.push(to);
        }
        let done =
            if jobs.is_empty() { Ok(()) } else { self.run(jobs.into_values().collect(), &Work::default(), true) };
        (out, done)
    }

    /// Would it cost much to take single files out again and again?
    pub fn is_quick(&self) -> bool {
        matches!(self.how, How::Zip(_)) || self.all.iter().map(|e| e.size).sum::<u64>() < 1 << 30
    }

    pub fn is_zip(&self) -> bool {
        matches!(self.how, How::Zip(_))
    }
}

/// Tries a password. If it is right, everything from this archive opens from then on.
pub fn unlock(path: &Path, word: &str) -> Result<bool, String> {
    let a = match Archive::with(path, Some(word.to_string())) {
        Ok(a) => a,
        Err(why) if why == WRONG => return Ok(false),
        Err(why) => return Err(why),
    };
    let good = match &a.how {
        How::Zip(z) => match a.all.iter().filter(|e| e.locked && !e.foreign && !e.folder).min_by_key(|e| e.packed) {
            Some(e) => {
                let mut z = z.clone();
                let f = z.by_index_decrypt(e.at, word.as_bytes());
                f.is_ok_and(|mut f| io::copy(&mut f, &mut io::sink()).is_ok())
            }
            None => return Err(NO_KEY.into()),
        },
        How::Seven(s) => {
            // Only the first file of a block can be read without all those before it.
            let firsts = (0..s.blocks.len()).filter_map(|b| {
                let from = s.stream_map.block_first_file_index[b];
                let at = (from..s.files.len()).find(|i| s.files[*i].has_stream)?;
                s.is_file_encrypted(at).then_some((s.files[at].size, b))
            });
            match firsts.min() {
                Some((_, b)) => {
                    let w = seven::Password::new(word);
                    let mut file = Piece::open(path).map_err(|e| crate::picture::decode::why(&e))?;
                    let mut read = false;
                    let r = seven::BlockDecoder::new(1, b, s, &w, &mut file).for_each_entries(&mut |f, from| {
                        if f.has_stream {
                            io::copy(from, &mut io::sink())?;
                            read = true;
                        }
                        Ok(!read)
                    });
                    r.is_ok() && read
                }
                // Only the list was locked, and it is here.
                None => true,
            }
        }
        How::Windows { .. } => return Err(NO_KEY.into()),
    };
    if good {
        WORDS.lock().unwrap().insert(path.to_owned(), word.to_string());
    }
    Ok(good)
}

/// A name in an archive can be anything, also "../../Windows". Only its harmless parts are used.
pub fn safe(name: &str) -> PathBuf {
    let mut out = PathBuf::new();
    for p in name.split(['/', '\\']) {
        let p: String = p.chars().map(|c| if c < ' ' || "<>:\"|?*".contains(c) { '_' } else { c }).collect();
        let p = p.trim_end_matches(['.', ' ']);
        let stem = p.split('.').next().unwrap_or("").to_uppercase();
        let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")));
        if !p.is_empty() {
            out.push(if device { format!("_{p}") } else { p.to_string() });
        }
    }
    if out.as_os_str().is_empty() { "file".into() } else { out }
}

/// "a.txt", then "a (2).txt"
fn numbered(name: &Path, i: usize, folder: bool) -> PathBuf {
    if i < 2 {
        return name.to_owned();
    }
    let whole = name.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let (stem, end) = whole.rsplit_once('.').filter(|s| !folder && !s.0.is_empty()).unwrap_or((&whole, ""));
    let dot = if end.is_empty() { "" } else { "." };
    name.with_file_name(format!("{stem} ({i}){dot}{end}"))
}

/// Things only a Mac has a use for.
fn is_junk(name: &str) -> bool {
    name.starts_with("__MACOSX/") || name == "__MACOSX"
}

/// Takes everything out into a new folder beside the archive, or only one file or folder of it. Says where it is.
pub fn extract(path: &Path, only: Option<&str>, work: &Work) -> Result<PathBuf, String> {
    let a = Archive::open(path)?;
    if a.cut {
        return Err(DAMAGED.into());
    }
    let under = |n: &str, top: &str| n.strip_prefix(top).is_some_and(|r| r.is_empty() || r.starts_with('/'));
    let some = a.all.iter().any(|e| !is_junk(&e.name));
    let all: Vec<&Entry> =
        a.all.iter().filter(|e| only.map_or(!some || !is_junk(&e.name), |o| under(&e.name, o))).collect();
    if only.is_some() && all.is_empty() {
        return Err(DAMAGED.into());
    }
    let size = all.iter().fold(0u64, |n, e| n.saturating_add(e.size));
    // What lies in our own place is gone when the window closes.
    let real = crate::archive::outermost(path);
    let beside = real.parent().ok_or("It has no folder.")?;
    if room(beside).is_some_and(|r| size > r) {
        return Err("There is not enough room on the drive.".into());
    }
    let single = only.and_then(|o| all.iter().find(|e| e.name == o && !e.folder));
    // One folder in it that has everything needs no other one around it.
    let top = match only {
        Some(o) => o.to_string(),
        None => {
            let top = all.first().and_then(|e| e.name.split('/').next()).unwrap_or_default();
            let inside = |e: &&Entry| under(&e.name, top) && (e.name != top || e.folder);
            if !top.is_empty() && all.iter().all(inside) { top.to_string() } else { String::new() }
        }
    };
    let name = match top.rsplit('/').next().filter(|t| !t.is_empty()) {
        Some(t) => t.to_string(),
        None => {
            let name = path.file_stem().unwrap_or_default().to_string_lossy();
            name.strip_suffix(".tar").unwrap_or(&name).to_string()
        }
    };
    let name = safe(&name);
    // The question for a password comes before there is an empty folder.
    let mut jobs = vec![];
    let mut folders = vec![];
    if let Some(e) = single {
        jobs.push(Job::new(e, PathBuf::new()));
    } else {
        let mut taken = HashSet::new();
        let lower = |p: &Path| p.to_string_lossy().to_lowercase();
        let rest = |e: &Entry| safe_or_none(e.name.strip_prefix(top.as_str()).unwrap_or(&e.name));
        for e in &all {
            let Some(p) = rest(e) else { continue };
            let up = if e.folder { Some(p.as_path()) } else { p.parent() };
            for f in up.into_iter().flat_map(|p| p.ancestors()).take_while(|f| !f.as_os_str().is_empty()) {
                if !taken.insert(lower(f)) {
                    break;
                }
            }
            if e.folder {
                folders.push(p);
            }
        }
        let mut of_name: HashMap<&str, usize> = HashMap::new();
        for e in all.iter().filter(|e| !e.folder) {
            let Some(p) = rest(e) else { continue };
            // In a TAR the later one takes the place of the one before.
            if let Some(i) = of_name.get(e.name.as_str()) {
                let to = std::mem::take(&mut jobs[*i].to);
                jobs[*i] = Job::new(e, to);
                continue;
            }
            // "Read.txt" and "read.txt" are two files elsewhere, but not in Windows.
            let p = (1..).map(|i| numbered(&p, i, false)).find(|p| taken.insert(lower(p))).unwrap_or(p.clone());
            of_name.insert(&e.name, jobs.len());
            jobs.push(Job::new(e, p));
        }
    }
    a.refuses(&jobs)?;
    let mut to = beside.join(&name);
    for i in 2.. {
        // Never into a folder that is there already, and never over a file.
        let made = if single.is_some() { File::create_new(&to).map(drop) } else { std::fs::create_dir(&to) };
        match made {
            Ok(()) => break,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && i < 1000 => {
                to = beside.join(numbered(&name, i, single.is_none()));
            }
            Err(_) => return Err("Nothing can be written into this folder.".into()),
        }
    }
    if !matches!(a.how, How::Windows { raw: true }) {
        work.all.store(jobs.iter().map(|j| j.size.saturating_add(EACH)).fold(0, u64::saturating_add), Relaxed);
    }
    let done = if single.is_some() {
        jobs[0].to = to.clone();
        a.run(jobs, work, false)
    } else {
        jobs.iter_mut().for_each(|j| j.to = to.join(&j.to));
        folders
            .iter()
            .try_for_each(|f| std::fs::create_dir_all(to.join(f)).map_err(trouble))
            .and_then(|_| a.run(jobs, work, false))
    };
    if done.is_err() {
        // It was made a moment ago, and only has what came out of the archive.
        let _ = if single.is_some() { std::fs::remove_file(&to) } else { std::fs::remove_dir_all(&to) };
    }
    done.map(|_| to)
}

fn safe_or_none(name: &str) -> Option<PathBuf> {
    (!name.trim_matches(['/', '.', ' ']).is_empty()).then(|| safe(name))
}

/// How many bytes still fit on the drive.
fn room(folder: &Path) -> Option<u64> {
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let w = crate::files::wide(folder);
    let mut free = 0;
    unsafe { GetDiskFreeSpaceExW(windows::core::PCWSTR(w.as_ptr()), Some(&mut free), None, None).ok()? };
    Some(free)
}
