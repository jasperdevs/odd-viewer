//! Pictures in memory: reading them, smaller copies for far away, and the ones that move.

pub mod decode;
mod psd;
pub mod store;

use rayon::prelude::*;
use std::sync::Arc;
use std::time::Duration;

/// Four bytes for each point: blue, green, red, and how solid it is. The colors are already dimmed by that.
pub struct Pixels {
    pub w: u32,
    pub h: u32,
    pub data: Vec<u8>,
}

impl Pixels {
    pub fn bytes(&self) -> usize {
        self.data.len()
    }

    /// Half as large. Every new point is the middle of four.
    pub fn half(&self) -> Pixels {
        let (w, h) = (self.w as usize, self.h as usize);
        let (nw, nh) = (w.div_ceil(2), h.div_ceil(2));
        let mut data = vec![0u8; nw * nh * 4];
        data.par_chunks_mut(nw * 4 * 16).enumerate().for_each(|(part, rows)| {
            for (i, row) in rows.chunks_exact_mut(nw * 4).enumerate() {
                let y = (part * 16 + i) * 2;
                let a = &self.data[y * w * 4..][..w * 4];
                let b = &self.data[(y + 1).min(h - 1) * w * 4..][..w * 4];
                let whole = w / 2;
                for ((o, a), b) in
                    row.chunks_exact_mut(4).zip(a.chunks_exact(8)).zip(b.chunks_exact(8))
                {
                    for c in 0..4 {
                        o[c] = ((a[c] as u16 + a[c + 4] as u16 + b[c] as u16 + b[c + 4] as u16 + 2) >> 2) as u8;
                    }
                }
                if nw > whole {
                    for c in 0..4 {
                        let x = (w - 1) * 4 + c;
                        row[whole * 4 + c] = ((a[x] as u16 + b[x] as u16 + 1) >> 1) as u8;
                    }
                }
            }
        });
        Pixels { w: nw as u32, h: nh as u32, data }
    }
}

pub struct Picture {
    /// As it is stored. The turn below comes on top.
    pub w: u32,
    pub h: u32,
    /// The whole picture, then each time half of it.
    pub levels: Vec<Arc<Pixels>>,
    pub opaque: bool,
    pub turn: Turn,
    pub moving: Option<Moving>,
    pub drawing: Option<Arc<Drawing>>,
    pub facts: Vec<(String, String)>,
}

impl Picture {
    pub fn new(p: Pixels, opaque: bool) -> Picture {
        Picture {
            w: p.w,
            h: p.h,
            levels: vec![Arc::new(p)],
            opaque,
            turn: Turn::default(),
            moving: None,
            drawing: None,
            facts: vec![],
        }
    }

    pub fn add_levels(&mut self) {
        while let Some(last) = self.levels.last().filter(|l| l.w.max(l.h) > 800) {
            let next = last.half();
            self.levels.push(Arc::new(next));
        }
    }

    pub fn bytes(&self) -> usize {
        self.levels.iter().map(|l| l.bytes()).sum()
    }

    /// As it is seen, after its turn.
    pub fn size(&self) -> (f32, f32) {
        let (w, h) = (self.w as f32, self.h as f32);
        if self.turn.quarter % 2 == 1 { (h, w) } else { (w, h) }
    }
}

/// Quarter turns to the right, after it was mirrored from left to right.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Turn {
    pub quarter: u8,
    pub mirror: bool,
}

impl Turn {
    /// The eight ways a camera can write down how it was held.
    pub fn from_exif(o: u32) -> Turn {
        let (quarter, mirror) = match o {
            2 => (0, true),
            3 => (2, false),
            4 => (2, true),
            5 => (3, true),
            6 => (1, false),
            7 => (1, true),
            8 => (3, false),
            _ => (0, false),
        };
        Turn { quarter, mirror }
    }

    pub fn right(self, n: i32) -> Turn {
        Turn { quarter: (self.quarter as i32 + n).rem_euclid(4) as u8, ..self }
    }

    pub fn flip(self) -> Turn {
        // Mirrored as you see it: a turn before counts the other way round.
        Turn { quarter: (4 - self.quarter) % 4, mirror: !self.mirror }
    }
}

/// A drawing made of lines, such as SVG. It is drawn again when you come closer.
pub struct Drawing {
    pub tree: resvg::usvg::Tree,
    pub w: f32,
    pub h: f32,
}

impl Drawing {
    /// The part that starts at x, y, in a scale, as `w` times `h` points.
    pub fn draw(&self, x: f32, y: f32, scale: f32, w: u32, h: u32) -> Option<Pixels> {
        let mut to = resvg::tiny_skia::Pixmap::new(w.max(1), h.max(1))?;
        let t = resvg::tiny_skia::Transform::from_scale(scale, scale).post_translate(-x * scale, -y * scale);
        resvg::render(&self.tree, t, &mut to.as_mut());
        let mut data = to.take();
        data.par_chunks_mut(1 << 16).for_each(|c| c.chunks_exact_mut(4).for_each(|p| p.swap(0, 2)));
        Some(Pixels { w: w.max(1), h: h.max(1), data })
    }
}

/// A picture that moves. A thread of its own reads ahead a little, so that a long one needs no more memory.
pub struct Moving {
    pub next: std::sync::Mutex<std::sync::mpsc::Receiver<(Arc<Pixels>, Duration)>>,
}
