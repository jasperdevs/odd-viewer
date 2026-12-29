//! The bytes of any file. Only those on the screen are read, so the size does not matter.

use crate::files;
use crate::gfx::*;
use crate::settings::Settings;
use crate::ui::*;
use crate::view::*;
use std::fs::File;
use std::os::windows::fs::FileExt;
use std::path::Path;
use windows::Win32::Foundation::HWND;

pub struct BytesView {
    file: File,
    size: u64,
    /// The first row, with how much of it is already gone.
    top: f64,
    rest: f64,
    rows: f64,
    per: u64,
    data: (u64, Vec<u8>),
}

impl BytesView {
    pub fn new(path: &Path) -> std::io::Result<BytesView> {
        let file = File::open(path)?;
        let size = file.metadata()?.len();
        Ok(BytesView { file, size, top: 0.0, rest: 0.0, rows: 1.0, per: 16, data: (u64::MAX, vec![]) })
    }

    fn read(&mut self, at: u64, n: usize) {
        if self.data.0 == at && self.data.1.len() >= n {
            return;
        }
        let mut b = vec![0; n];
        let mut have = 0;
        while have < n {
            match self.file.seek_read(&mut b[have..], at + have as u64) {
                Ok(0) | Err(_) => break,
                Ok(m) => have += m,
            }
        }
        b.truncate(have);
        self.data = (at, b);
    }

    fn most(&self) -> f64 {
        (self.size.div_ceil(self.per) as f64 + 1.0 - self.rows).max(0.0)
    }
}

impl View for BytesView {
    fn paint(&mut self, st: &mut Stage) {
        let a = st.area;
        let size = st.s.number("text-size");
        let font = Font::mono(size);
        let letter = st.pen.g.width("0000000000", font) / 10.0;
        let row = metrics(&st.pen.g.layout("0", font, 100.0, false, Align::Left)).height;
        // 8 for the place, 3 for each byte, 1 for its letter, and the room between.
        let digits = format!("{:X}", self.size.max(1) - 1).len().max(6);
        let fits = |per: u64| (digits as f32 + 4.0 + per as f32 * 4.0 + per as f32 / 8.0) * letter + 40.0 <= a.w;
        self.per = [32, 16, 8].into_iter().find(|p| fits(*p)).unwrap_or(4);
        self.rows = ((a.h - 8.0) / row) as f64;
        let by = if st.pen.ui.animate { self.rest * (1.0 - (-st.pen.ui.dt as f64 * 24.0).exp()) } else { self.rest };
        let by = if self.rest.abs() < 0.05 { self.rest } else { by };
        self.rest -= by;
        let want = self.top + by;
        self.top = want.clamp(0.0, self.most());
        if self.top != want {
            self.rest = 0.0;
        }
        st.pen.ui.again |= self.rest != 0.0;
        let first = self.top as u64;
        self.read(first * self.per, ((self.rows as u64 + 3) * self.per) as usize);
        let t = st.pen.t;
        st.pen.p.clip(a);
        let mut y = a.y + 8.0 - (self.top.fract() as f32) * row;
        for (i, bytes) in self.data.1.chunks(self.per as usize).enumerate() {
            let place = format!("{:0digits$X}", (first + i as u64) * self.per);
            let mut hex = String::with_capacity(bytes.len() * 3 + 4);
            let mut words = String::with_capacity(bytes.len());
            for (j, b) in bytes.iter().enumerate() {
                if j > 0 && j % 8 == 0 {
                    hex.push(' ');
                }
                hex += &format!("{b:02X} ");
                words.push(if (32..127).contains(b) { *b as char } else { '\u{b7}' });
            }
            let mut x = a.x + 16.0;
            let mut put = |s: &str, n: f32, c| {
                let l = st.pen.g.layout(s, font, 1.0e5, false, Align::Left);
                st.pen.p.layout(&l, x, y, c);
                x += n * letter;
            };
            put(&place, digits as f32 + 2.0, t.muted);
            put(&hex, self.per as f32 * 3.0 + (self.per / 8) as f32, t.text);
            put(&words, self.per as f32, t.quiet);
            y += row;
        }
        st.pen.p.unclip();
        let shown = self.rows.max(1.0);
        let unit = a.h as f64 / shown;
        let mut at = (self.top * unit) as f32;
        let all = ((self.most() + shown) * unit) as f32;
        if st.pen.scrollbar("bytes scroll", a, &mut at, all) {
            // Between two points of the screen there may be a thousand rows, but the hand means a place.
            (self.top, self.rest) = ((at as f64 / unit).clamp(0.0, self.most()), 0.0);
        }
    }

    fn bar(&mut self, st: &mut Stage) {
        st.tools(vec![
            tool(icons::LEFT, "Previous (Left)", Cmd::Step(-1)),
            tool(icons::RIGHT, "Next (Right)", Cmd::Step(1)),
            Tool::Line,
            tool(icons::PICTURE, "Show it as it is meant", Cmd::AsPicture),
            tool(icons::CODE, "Show it as text", Cmd::AsText),
            tool(icons::MORE, "More", Cmd::More(Rect::default())),
        ]);
    }

    fn wheel(&mut self, _x: f32, _y: f32, _dx: f32, dy: f32, _m: Mods, _s: &Settings) -> Option<Cmd> {
        self.rest -= dy as f64 * 4.0;
        None
    }

    fn key(&mut self, key: u16, _m: Mods) -> bool {
        match key {
            0x26 => self.rest -= 2.0,
            0x28 => self.rest += 2.0,
            0x21 => self.rest -= self.rows - 2.0,
            0x22 | 0x20 => self.rest += self.rows - 2.0,
            0x24 => (self.top, self.rest) = (0.0, 0.0),
            0x23 => (self.top, self.rest) = (self.most(), 0.0),
            _ => return false,
        }
        true
    }

    fn cmd(&mut self, _c: &Cmd, _hwnd: HWND, _s: &mut Settings) -> bool {
        false
    }

    fn facts(&self) -> Vec<(String, String)> {
        vec![("Bytes".into(), files::number_words(self.size))]
    }

    fn hides_bar(&self) -> bool {
        false
    }

    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }
}
