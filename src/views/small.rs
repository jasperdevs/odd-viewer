//! Small pictures of photos, videos, and whatever else has one. They are made beside the window and come one by one.

use crate::archive;
use crate::files::{self, Ask, Kind};
use crate::gfx::*;
use crate::picture::{Pixels, decode};
use crate::view::Stage;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;

/// A larger one is not taken out of an archive only to be looked at so small.
const MOST: u64 = 256 << 20;

pub enum From {
    /// The middle as a square, or the icon of a file that has no picture.
    Gallery,
    /// All of it, or nothing.
    Folder,
    /// The same, of files in this archive.
    Archive(PathBuf),
}

pub struct Small {
    pub picture: ID2D1Bitmap1,
    pub w: f32,
    pub h: f32,
    /// How light it is, if one can see through it.
    pub light: Option<f32>,
}

#[derive(Default)]
struct Inside {
    wanted: Vec<PathBuf>,
    working: HashSet<PathBuf>,
    done: Vec<(PathBuf, Option<Pixels>)>,
    side: u32,
    ended: bool,
}

struct Reader {
    inside: Mutex<Inside>,
    bell: Condvar,
    from: From,
}

pub struct Smalls {
    of: HashMap<PathBuf, Option<Small>>,
    reader: Arc<Reader>,
}

/// Is it a kind that has a picture of its own?
pub fn has_one(name: &Path, size: Option<u64>) -> bool {
    let kind = files::kind_by_name(name);
    match size {
        Some(n) => n > 0 && n <= MOST && matches!(kind, Some(Kind::Picture | Kind::Video | Kind::Audio | Kind::Pdf)),
        None => matches!(
            kind,
            Some(Kind::Picture | Kind::Video | Kind::Audio | Kind::Pdf | Kind::Document | Kind::Model | Kind::Font)
        ),
    }
}

/// Not much larger than it is drawn.
fn less(mut p: Pixels, side: u32, short: bool) -> Pixels {
    while (if short { p.w.min(p.h) } else { p.w.max(p.h) }) >= side * 2 {
        p = p.half();
    }
    p
}

fn square(p: Pixels, side: u32) -> Pixels {
    let p = less(p, side, true);
    let n = p.w.min(p.h);
    crate::views::crop::cut(&p, Default::default(), [(p.w - n) / 2, (p.h - n) / 2, n, n])
}

fn read(path: &Path, side: u32, whole: bool, wanted: &dyn Fn() -> bool) -> Option<Pixels> {
    let fit = |p: Pixels| if whole { less(p, side, false) } else { square(p, side) };
    let shell = |ask| files::shell_small(path, (side as i32 * 3 / 2).max(256), ask);
    let kind = files::kind_by_name(path);
    let read = || {
        let mut p = decode::file(path, wanted).ok()?;
        if let Some(d) = p.drawing.as_ref().filter(|_| whole) {
            let size = d.tree.size();
            let scale = side as f32 / size.width().max(size.height());
            let of = |n: f32| (n * scale).ceil().max(1.0) as u32;
            return d.draw(0.0, 0.0, scale, of(size.width()), of(size.height()));
        }
        p.add_levels();
        let enough = |l: &Pixels| if whole { l.w.max(l.h) } else { l.w.min(l.h) } >= side;
        let level = p.levels.iter().rev().find(|l| enough(l)).unwrap_or(&p.levels[0]);
        Some(fit(crate::views::picture::turned(level, p.turn)))
    };
    // A drawing is sharp only when it is drawn in this size.
    if whole
        && files::ends_with(path).starts_with("svg")
        && let Some(p) = read()
    {
        return Some(p);
    }
    let give = |(w, h, data)| fit(Pixels { w, h, data });
    if let Some(p) = shell(Ask::Ready) {
        return Some(give(p));
    }
    // Windows takes several times as long for one it has not made before.
    let mut dark = None;
    match kind {
        Some(Kind::Picture) if std::fs::metadata(path).is_ok_and(|m| m.len() < 40 << 20) => {
            if let Some(p) = read() {
                return Some(p);
            }
        }
        Some(Kind::Video) => {
            let mut shot = None;
            crate::preview::first(path, 0.0, |s| shot = Some(s));
            if let Some((_, w, h, data)) = shot {
                let light = data.chunks_exact(4).step_by(97).any(|c| c[..3].iter().any(|v| *v > 40));
                if light {
                    return Some(give((w, h, data)));
                }
                // It begins black. Windows looks for a better moment.
                dark = Some((w, h, data));
            }
        }
        _ => {}
    }
    if let Some(p) = shell(Ask::Picture).or(dark) {
        return Some(give(p));
    }
    if kind == Some(Kind::Picture)
        && let Some(p) = read()
    {
        return Some(p);
    }
    // What nobody can draw has at least its icon.
    if whole { None } else { shell(Ask::Any).map(give) }
}

/// Nothing for one that fills all of its room.
fn light(p: &Pixels) -> Option<f32> {
    let (mut sum, mut seen, mut all) = (0u64, 0u64, 0u64);
    for c in p.data.chunks_exact(4) {
        // The colors are as strong as the part that is seen.
        sum += (c[0] as u64 * 7 + c[1] as u64 * 72 + c[2] as u64 * 21) / 100;
        seen += c[3] as u64;
        all += 255;
    }
    (seen > 0 && seen * 100 < all * 95).then(|| sum as f32 * 255.0 / seen as f32)
}

impl Reader {
    fn work(&self) {
        unsafe {
            use windows::Win32::System::Com::*;
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let mut opened = None;
        loop {
            // All of a solid archive comes in one go. Each on its own would begin at the start again.
            let many = match (&self.from, &opened) {
                (From::Archive(p), None) => {
                    opened = crate::unpack::Archive::open(p).ok();
                    match &opened {
                        Some(a) if a.is_quick() => continue,
                        _ => return,
                    }
                }
                (From::Archive(_), Some(a)) => {
                    if a.is_zip() {
                        1
                    } else {
                        64
                    }
                }
                _ => 1,
            };
            let (paths, side) = {
                let mut i = self.inside.lock().unwrap();
                loop {
                    if i.ended {
                        return;
                    }
                    let next: Vec<PathBuf> =
                        i.wanted.iter().filter(|p| !i.working.contains(*p)).take(many).cloned().collect();
                    if !next.is_empty() {
                        i.wanted.retain(|q| !next.contains(q));
                        i.working.extend(next.iter().cloned());
                        break (next, i.side);
                    }
                    i = self.bell.wait(i).unwrap();
                }
            };
            let wanted = || !self.inside.lock().unwrap().ended;
            let give = |path: &PathBuf, made: Option<Pixels>| {
                let mut i = self.inside.lock().unwrap();
                i.working.remove(path);
                i.done.push((path.clone(), made));
                drop(i);
                crate::app::wake();
            };
            let make = |from: &Path, whole| {
                let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| read(from, side, whole, &wanted)));
                made.unwrap_or(None)
            };
            let Some(a) = &opened else {
                give(&paths[0], make(&paths[0], !matches!(self.from, From::Gallery)));
                continue;
            };
            // In a folder of their own, and gone at once. One that you open is not touched.
            static NUMBER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            let n = NUMBER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let folder = archive::place().join(format!("small-{n}"));
            let names: Vec<String> = paths.iter().map(|p| p.to_string_lossy().into_owned()).collect();
            let taken = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| a.take(&names, &folder)));
            match taken {
                Ok((all, _)) => paths.iter().zip(all).for_each(|(p, from)| give(p, make(&from, true))),
                _ => paths.iter().for_each(|p| give(p, None)),
            }
            let _ = std::fs::remove_dir_all(folder);
        }
    }
}

impl Smalls {
    pub fn new(from: From) -> Smalls {
        let cores = std::thread::available_parallelism().map_or(4, |n| n.get() / 2).clamp(2, 6);
        let reader = Arc::new(Reader { inside: Default::default(), bell: Condvar::new(), from });
        for _ in 0..cores {
            let r = reader.clone();
            let _ = std::thread::Builder::new().name("small".into()).stack_size(8 << 20).spawn(move || r.work());
        }
        Smalls { of: HashMap::new(), reader }
    }

    /// Those that have come since the last time.
    pub fn take_ready(&mut self, st: &Stage) {
        let done = std::mem::take(&mut self.reader.inside.lock().unwrap().done);
        for (path, p) in done {
            let b = p.and_then(|p| {
                let props = pixel_props(D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_BITMAP_OPTIONS_NONE);
                let size = D2D_SIZE_U { width: p.w, height: p.h };
                let picture =
                    unsafe { st.pen.p.dc.CreateBitmap(size, Some(p.data.as_ptr() as *const _), p.w * 4, &props).ok()? };
                Some(Small { picture, w: p.w as f32, h: p.h as f32, light: light(&p) })
            });
            self.of.insert(path, b);
        }
    }

    /// These are needed, the first ones first.
    pub fn want(&mut self, all: impl Iterator<Item = PathBuf>, side: f32) {
        let want: Vec<PathBuf> = all.filter(|p| !self.of.contains_key(p)).collect();
        let mut i = self.reader.inside.lock().unwrap();
        i.side = side.round() as u32;
        i.wanted = want;
        drop(i);
        self.reader.bell.notify_all();
    }

    pub fn get(&self, p: &Path) -> Option<&Small> {
        self.of.get(p)?.as_ref()
    }

    pub fn len(&self) -> usize {
        self.of.len()
    }

    pub fn keep(&mut self, near: &HashSet<&PathBuf>) {
        self.of.retain(|p, _| near.contains(p));
    }

    pub fn clear(&mut self) {
        self.of.clear();
    }
}

impl Drop for Smalls {
    fn drop(&mut self) {
        self.reader.inside.lock().unwrap().ended = true;
        self.reader.bell.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ODDVIEWER_SMALLS=folder cargo test --lib --profile trial how_long -- --ignored --nocapture
    #[test]
    #[ignore]
    fn how_long() {
        let Some(dir) = std::env::var_os("ODDVIEWER_SMALLS") else { return };
        unsafe {
            use windows::Win32::System::Com::*;
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        for e in std::fs::read_dir(dir).unwrap().flatten().filter(|e| e.path().is_file()) {
            let p = e.path();
            let time = |f: &dyn Fn() -> bool| {
                let t = std::time::Instant::now();
                let r = f();
                format!("{r} {:.0} ms", t.elapsed().as_secs_f32() * 1000.0)
            };
            let ready = time(&|| files::shell_small(&p, 256, Ask::Ready).is_some());
            let own = time(&|| decode::file(&p, &|| true).is_ok());
            let film = time(&|| crate::preview::first(&p, 0.0, |_| ()).is_some());
            let shell = time(&|| files::shell_small(&p, 256, Ask::Picture).is_some());
            println!("{:?}: ready {ready}, own {own}, film {film}, shell {shell}", e.file_name());
        }
    }
}
