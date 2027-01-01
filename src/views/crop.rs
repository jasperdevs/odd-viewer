//! Cutting a picture: the frame over it, how it is pulled, and writing what is left into a file.

use crate::gfx::*;
use crate::picture::*;
use crate::theme::*;
use crate::ui::{Cursor, icons};
use crate::view::*;
use std::path::{Path, PathBuf};

const LEFT: u8 = 1;
const TOP: u8 = 2;
const RIGHT: u8 = 4;
const BOTTOM: u8 = 8;
const ALL: u8 = 15;

/// The shapes one can choose, as width by height. 0 is any shape, and -1 the one the picture has.
const SHAPES: [(&str, f32); 9] = [
    ("Free", 0.0),
    ("Original", -1.0),
    ("Square", 1.0),
    ("4:5", 0.8),
    ("3:2", 1.5),
    ("4:3", 4.0 / 3.0),
    ("16:9", 16.0 / 9.0),
    ("9:16", 9.0 / 16.0),
    ("2:3", 2.0 / 3.0),
];

/// The part that stays, in points of the picture as you see it: left, top, right, bottom.
type Part = [f32; 4];

pub struct Crop {
    part: Part,
    shape: f32,
    size: (f32, f32),
    /// Which edges are held, where the hand took them, and how it was then.
    hold: Option<(u8, f32, f32, Part)>,
}

/// The new part after some edges were moved by so much.
fn moved(from: Part, edges: u8, dx: f32, dy: f32, size: (f32, f32), shape: f32) -> Part {
    let [mut l, mut t, mut r, mut b] = from;
    let (w, h) = size;
    if edges == ALL {
        // A part that is as large as the picture can be a hair larger, and clamp does not take that.
        let within = |d: f32, low: f32, high: f32| d.round().clamp(low.min(0.0), high.max(0.0));
        let (dx, dy) = (within(dx, -l, w - r), within(dy, -t, h - b));
        return [l + dx, t + dy, r + dx, b + dy];
    }
    let least = 8f32.min(w).min(h);
    if edges & LEFT != 0 {
        l = (l + dx).clamp(0.0, (r - least).max(0.0));
    }
    if edges & RIGHT != 0 {
        r = (r + dx).clamp((l + least).min(w), w);
    }
    if edges & TOP != 0 {
        t = (t + dy).clamp(0.0, (b - least).max(0.0));
    }
    if edges & BOTTOM != 0 {
        b = (b + dy).clamp((t + least).min(h), h);
    }
    if shape > 0.0 {
        let (across, down) = (edges & (LEFT | RIGHT) != 0, edges & (TOP | BOTTOM) != 0);
        let (cx, cy) = ((l + r) / 2.0, (t + b) / 2.0);
        // How much room there is to the side that gives way.
        let wide = if !across {
            2.0 * cx.min(w - cx)
        } else if edges & LEFT != 0 {
            r
        } else {
            w - l
        };
        let high = if !down {
            2.0 * cy.min(h - cy)
        } else if edges & TOP != 0 {
            b
        } else {
            h - t
        };
        let want = match (across, down) {
            (true, true) => (r - l).max((b - t) * shape),
            (true, false) => r - l,
            _ => (b - t) * shape,
        };
        let nw = want.min(wide).min(high * shape);
        let nh = nw / shape;
        (l, r) = if !across {
            (cx - nw / 2.0, cx + nw / 2.0)
        } else if edges & LEFT != 0 {
            (r - nw, r)
        } else {
            (l, l + nw)
        };
        (t, b) = if !down {
            (cy - nh / 2.0, cy + nh / 2.0)
        } else if edges & TOP != 0 {
            (b - nh, b)
        } else {
            (t, t + nh)
        };
    }
    [l.max(0.0), t.max(0.0), r.min(w), b.min(h)]
}

impl Crop {
    pub fn new(size: (f32, f32)) -> Crop {
        Crop { part: [0.0, 0.0, size.0, size.1], shape: 0.0, size, hold: None }
    }

    /// In whole points: left, top, width, height.
    pub fn part(&self) -> [u32; 4] {
        let (w, h) = (self.size.0 as u32, self.size.1 as u32);
        let (l, t) = ((self.part[0].round() as u32).min(w - 1), (self.part[1].round() as u32).min(h - 1));
        [l, t, (self.part[2].round() as u32).clamp(l + 1, w) - l, (self.part[3].round() as u32).clamp(t + 1, h) - t]
    }

    fn ratio(&self) -> f32 {
        if self.shape < 0.0 { self.size.0 / self.size.1 } else { self.shape }
    }

    /// The largest part of this shape, in the middle.
    pub fn take_shape(&mut self, shape: f32) {
        self.shape = shape;
        let q = self.ratio();
        if q > 0.0 {
            let (w, h) = self.size;
            let nw = w.min(h * q);
            let nh = (nw / q).min(h);
            self.part = [(w - nw) / 2.0, (h - nh) / 2.0, (w + nw) / 2.0, (h + nh) / 2.0];
        }
    }

    pub fn nudge(&mut self, dx: f32, dy: f32) {
        self.part = moved(self.part, ALL, dx, dy, self.size, 0.0);
    }

    /// What lies under this point of the picture. `near` is how far away an edge can still be taken.
    fn at(&self, x: f32, y: f32, near: f32) -> u8 {
        let [l, t, r, b] = self.part;
        if x < l - near || x > r + near || y < t - near || y > b + near {
            return 0;
        }
        // A small one can still be moved by its middle.
        let (nx, ny) = (near.min((r - l) / 3.0), near.min((b - t) / 3.0));
        let mut e = 0;
        if x < l + nx {
            e |= LEFT;
        } else if x > r - nx {
            e |= RIGHT;
        }
        if y < t + ny {
            e |= TOP;
        } else if y > b - ny {
            e |= BOTTOM;
        }
        if e == 0 { ALL } else { e }
    }

    /// Says if it was taken. If not, the picture is moved.
    pub fn press(&mut self, x: f32, y: f32, near: f32) -> bool {
        let e = self.at(x, y, near);
        self.hold = (e != 0).then_some((e, x, y, self.part));
        e != 0
    }

    pub fn drag(&mut self, x: f32, y: f32) -> bool {
        let Some((e, fx, fy, from)) = self.hold else { return false };
        self.part = moved(from, e, x - fx, y - fy, self.size, self.ratio());
        true
    }

    pub fn release(&mut self) {
        self.hold = None;
    }

    pub fn cursor(&self, x: f32, y: f32, near: f32) -> Cursor {
        match self.hold.map_or_else(|| self.at(x, y, near), |h| h.0) {
            0 => Cursor::Arrow,
            ALL => Cursor::Move,
            LEFT | RIGHT => Cursor::Across,
            TOP | BOTTOM => Cursor::Down,
            e if e == LEFT | TOP || e == RIGHT | BOTTOM => Cursor::Falling,
            _ => Cursor::Rising,
        }
    }

    /// `x`, `y` is where the picture begins, and `z` how large one of its points is, in units of the design.
    pub fn draw(&self, st: &mut Stage, x: f32, y: f32, z: f32) {
        let [l, t, r, b] = self.part;
        let f = rect(x + l * z, y + t * z, (r - l) * z, (b - t) * z);
        let a = st.area;
        let p = &st.pen.p;
        let dim = BLACK.alpha(0.62);
        let (top, bottom) = (f.y.max(a.y), f.bottom().min(a.bottom()));
        p.fill(rect(a.x, a.y, a.w, (top - a.y).max(0.0)), dim);
        p.fill(rect(a.x, bottom, a.w, (a.bottom() - bottom).max(0.0)), dim);
        p.fill(rect(a.x, top, (f.x - a.x).max(0.0), (bottom - top).max(0.0)), dim);
        p.fill(rect(f.right(), top, (a.right() - f.right()).max(0.0), (bottom - top).max(0.0)), dim);
        if self.hold.is_some() {
            for i in [1.0, 2.0] {
                p.fill(rect(f.x + f.w * i / 3.0, f.y, 1.0, f.h), WHITE.alpha(0.4));
                p.fill(rect(f.x, f.y + f.h * i / 3.0, f.w, 1.0), WHITE.alpha(0.4));
            }
        }
        p.outline(f, 0.0, 1.0, WHITE);
        // The places to take it by.
        let (long, thick) = (18f32.min(f.w / 3.0).min(f.h / 3.0), 3.0);
        for (cx, dx) in [(f.x - 2.0, 1.0), (f.right() + 2.0, -1.0)] {
            for (cy, dy) in [(f.y - 2.0, 1.0), (f.bottom() + 2.0, -1.0)] {
                let from = |c: f32, d: f32, n: f32| if d > 0.0 { c } else { c - n };
                p.fill(rect(from(cx, dx, long), from(cy, dy, thick), long, thick), WHITE);
                p.fill(rect(from(cx, dx, thick), from(cy, dy, long), thick, long), WHITE);
            }
            p.fill(rect(if dx > 0.0 { cx } else { cx - thick }, f.y + (f.h - long) / 2.0, thick, long), WHITE);
        }
        for cy in [f.y - 2.0, f.bottom() + 2.0 - thick] {
            p.fill(rect(f.x + (f.w - long) / 2.0, cy, long, thick), WHITE);
        }
    }

    pub fn bar(&self, st: &mut Stage) {
        let shapes =
            SHAPES.iter().map(|s| Item { on: s.1 == self.shape, ..item(' ', s.0, "", Cmd::CropShape(s.1)) }).collect();
        let name = SHAPES.iter().find(|s| s.1 == self.shape).map_or("Free", |s| s.0);
        let words = |text: &str, width, name, cmd| Tool::Words { text: text.into(), width, name, cmd };
        let mut tools = vec![words(name, 64.0, "Shape", Cmd::Menu(shapes, Rect::default()))];
        if st.area.w > 520.0 {
            let [_, _, w, h] = self.part();
            tools.extend([Tool::Line, words(&format!("{w} x {h}"), 92.0, "", Cmd::Nothing)]);
        }
        tools.extend([
            Tool::Line,
            tool(icons::WORDS, "Copy the words in it (T)", Cmd::CopyWords),
            tool(icons::ROTATE, "Turn (R)", Cmd::Turn(1)),
            Tool::Line,
            words("Cancel", 56.0, "Cancel (Esc)", Cmd::Crop),
            words("Replace", 62.0, "Replace the file", Cmd::CropSave(true)),
            words("Save a copy", 88.0, "Save a copy (Enter)", Cmd::CropSave(false)),
        ]);
        st.tools(tools);
    }
}

/// This part of a picture, as it is seen after its turn.
pub fn cut(from: &Pixels, turn: Turn, part: [u32; 4]) -> Pixels {
    let all;
    let from = if turn == Turn::default() {
        from
    } else {
        all = crate::views::picture::turned(from, turn);
        &all
    };
    let [l, t, w, h] = part;
    let (l, t) = (l.min(from.w - 1), t.min(from.h - 1));
    let (w, h) = (w.min(from.w - l), h.min(from.h - t));
    let mut data = Vec::with_capacity(w as usize * h as usize * 4);
    for y in t..t + h {
        let at = (y as usize * from.w as usize + l as usize) * 4;
        data.extend_from_slice(&from.data[at..at + w as usize * 4]);
    }
    Pixels { w, h, data }
}

/// A name beside the file that is still free, and an ending that can be written.
fn free_name(path: &Path, opaque: bool) -> PathBuf {
    let ext = crate::files::ends_with(path);
    let ext = match &*ext {
        e if can_replace(path) => e.to_string(),
        // Photos of phones and cameras stay about as small as they were.
        "heic" | "heif" | "hif" | "avif" | "jxl" | "jp2" | "jfif" | "jpe" | "dng" | "cr2" | "nef" | "arw" if opaque => {
            "jpg".into()
        }
        _ => "png".into(),
    };
    let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    (1..)
        .map(|n| if n == 1 { format!("{stem} cropped.{ext}") } else { format!("{stem} cropped {n}.{ext}") })
        .map(|n| path.with_file_name(n))
        .find(|p| !p.exists())
        .unwrap()
}

pub fn can_replace(path: &Path) -> bool {
    matches!(&*crate::files::ends_with(path), "jpg" | "jpeg" | "png" | "webp" | "bmp" | "tif" | "tiff")
}

/// Writes it. Says where it is now, or why it is not.
pub fn write(path: &Path, shown: &Pixels, turn: Turn, part: [u32; 4], replace: bool) -> Result<PathBuf, String> {
    // Read again, because what is on the screen has the colors of this screen.
    let again = decode::to_keep(path).filter(|p| (p.w, p.h) == (shown.w, shown.h));
    let made = cut(again.as_ref().map_or(shown, |p| &p.levels[0]), turn, part);
    let opaque = made.data.chunks_exact(4).all(|p| p[3] == 255);
    let failed = || "Not saved. This folder can't be written to.".to_string();
    let to = free_name(path, opaque);
    if !crate::views::picture::save(&made, &to) {
        let _ = std::fs::remove_file(&to);
        return Err(failed());
    }
    keep_facts(path, &to);
    if !replace {
        return Ok(to);
    }
    // The one before goes to the Recycle Bin, so that it can always come back.
    match crate::files::delete(path, false) {
        crate::files::Deleted::Yes => {}
        done => {
            let _ = std::fs::remove_file(&to);
            let nobin = done == crate::files::Deleted::NoBin;
            return Err(if nobin {
                "Not replaced, because this drive has no Recycle Bin. Save a copy.".into()
            } else {
                "Not replaced. Another program uses the file.".into()
            });
        }
    }
    // If it can't have the old name, it stays under the new one.
    Ok(if std::fs::rename(&to, path).is_ok() { path.to_owned() } else { to })
}

/// When and with what a photo was taken stays in it.
fn keep_facts(from: &Path, to: &Path) {
    let jpeg = |p: &Path| matches!(&*crate::files::ends_with(p), "jpg" | "jpeg" | "jfif" | "jpe");
    if !jpeg(from) || !jpeg(to) {
        return;
    }
    let (Ok(old), Ok(new)) = (std::fs::read(from), std::fs::read(to)) else { return };
    let Some(facts) = facts_of(&old) else { return };
    if new.len() > 2 && new[..2] == [0xff, 0xd8] {
        let all = [&new[..2], &facts, &new[2..]].concat();
        let _ = std::fs::write(to, all);
    }
}

/// The part of a JPEG with the facts, made right for a picture that stands upright and has no small one inside.
fn facts_of(d: &[u8]) -> Option<Vec<u8>> {
    let mut at = 2;
    loop {
        let head = d.get(at..at + 4)?;
        if head[0] != 0xff || head[1] == 0xda {
            return None;
        }
        let n = u16::from_be_bytes([head[2], head[3]]) as usize;
        let part = d.get(at..at + 2 + n)?;
        if head[1] == 0xe1 && part.get(4..10) == Some(b"Exif\0\0") {
            let mut part = part.to_vec();
            upright(&mut part[10..])?;
            return Some(part);
        }
        at += 2 + n;
    }
}

fn upright(t: &mut [u8]) -> Option<()> {
    let small = t.get(..2)? == b"II";
    let two = |t: &[u8], at: usize| {
        let b: [u8; 2] = t.get(at..at + 2)?.try_into().ok()?;
        Some(if small { u16::from_le_bytes(b) } else { u16::from_be_bytes(b) } as usize)
    };
    let four: [u8; 4] = t.get(4..8)?.try_into().ok()?;
    let first = if small { u32::from_le_bytes(four) } else { u32::from_be_bytes(four) } as usize;
    let many = two(t, first)?;
    for i in 0..many {
        let at = first + 2 + i * 12;
        if two(t, at)? == 0x112 {
            let one = if small { [1, 0] } else { [0, 1] };
            t.get_mut(at + 8..at + 10)?.copy_from_slice(&one);
        }
    }
    let next = first + 2 + many * 12;
    t.get_mut(next..next + 4)?.fill(0);
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_frame_stays_in_the_picture_and_keeps_its_shape() {
        let size = (400.0, 300.0);
        let whole = [0.0, 0.0, 400.0, 300.0];
        assert_eq!(moved(whole, LEFT, 50.0, 9.0, size, 0.0), [50.0, 0.0, 400.0, 300.0]);
        assert_eq!(moved([10.0, 10.0, 60.0, 60.0], ALL, -99.0, 999.0, size, 0.0), [0.0, 250.0, 50.0, 300.0]);
        for e in 1..15u8 {
            if e & 5 == 5 || e & 10 == 10 {
                continue;
            }
            for (dx, dy) in [(-900.0, -900.0), (900.0, 900.0), (31.0, -17.0), (-40.0, 200.0)] {
                for q in [0.0, 1.0, 16.0 / 9.0, 0.5] {
                    let p = moved([100.0, 100.0, 180.0, 180.0], e, dx, dy, size, q);
                    assert!(p[0] >= 0.0 && p[1] >= 0.0 && p[2] <= 400.0 && p[3] <= 300.0, "{e} {dx} {q} {p:?}");
                    assert!(p[2] - p[0] >= 3.0 && p[3] - p[1] >= 3.0, "{e} {dx} {q} {p:?}");
                    assert!(q == 0.0 || ((p[2] - p[0]) / (p[3] - p[1]) - q).abs() < 0.01, "{e} {dx} {q} {p:?}");
                }
            }
        }
    }

    #[test]
    fn every_shape_can_be_moved_in_every_picture() {
        for h in 100..3000 {
            for w in [h * 3 / 2, h * 2, h * 8 / 5, h * 9 / 10] {
                for (_, shape) in SHAPES {
                    let mut c = Crop::new((w as f32, h as f32));
                    c.take_shape(shape);
                    c.nudge(1.0, 1.0);
                    c.nudge(-9.0, -9.0);
                    let [l, t, r, b] = c.part;
                    assert!(
                        l >= -0.01 && t >= -0.01 && r <= w as f32 + 0.01 && b <= h as f32 + 0.01,
                        "{w}x{h} {shape}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_part_is_cut_where_it_is_seen() {
        let data = (0..6u8).flat_map(|i| [i, i, i, 255]).collect();
        let p = Pixels { w: 3, h: 2, data };
        let firsts = |p: &Pixels| p.data.chunks_exact(4).map(|c| c[0]).collect::<Vec<_>>();
        assert_eq!(firsts(&cut(&p, Turn::default(), [1, 0, 2, 2])), [1, 2, 4, 5]);
        // Turned to the right, 3 and 0 are at the top.
        assert_eq!(firsts(&cut(&p, Turn { quarter: 1, mirror: false }, [0, 0, 2, 1])), [3, 0]);
    }

    #[test]
    fn a_photo_keeps_its_facts_and_stands_upright() {
        let mut t = b"MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0".to_vec();
        t.extend([0, 0, 0, 99]);
        let mut d = vec![0xff, 0xd8, 0xff, 0xe1, 0, (t.len() + 8) as u8];
        d.extend(b"Exif\0\0");
        d.extend(&t);
        d.extend([0xff, 0xda, 0, 2]);
        let f = facts_of(&d).unwrap();
        assert_eq!(f[10 + 18..10 + 20], [0, 1]);
        assert_eq!(f[f.len() - 4..], [0; 4]);
        for n in 0..d.len() {
            facts_of(&d[..n]);
        }
    }

    #[test]
    #[ignore = "puts two pictures into the Recycle Bin"]
    fn a_replaced_photo_is_the_new_one() {
        unsafe {
            use windows::Win32::System::Com::*;
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let d = std::env::temp_dir().join(format!("oddviewer-crop-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for name in ["a.png", "a.jpg"] {
            let f = d.join(name);
            let p = Pixels { w: 30, h: 20, data: [40, 90, 200, 255].repeat(600) };
            assert!(crate::views::picture::save(&p, &f));
            let to = write(&f, &p, Turn { quarter: 1, mirror: false }, [0, 0, 20, 10], true);
            assert_eq!(to, Ok(f.clone()), "{name}");
            assert_eq!(decode::file(&f, &|| true).map(|p| (p.w, p.h)).ok(), Some((20, 10)));
            // While somebody else reads it, nothing happens to it.
            use std::os::windows::fs::OpenOptionsExt;
            let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(&f).unwrap();
            let why = write(&f, &p, Turn::default(), [0, 0, 5, 5], true).unwrap_err();
            assert!(why.contains("uses the file") && f.exists(), "{why}");
            drop(held);
        }
        std::fs::remove_dir_all(&d).unwrap();
    }
}
