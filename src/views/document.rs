//! A document as one long page: Markdown, Word, books, mails. Only the blocks you see are set.

use super::text::{Find, find_all, find_bar};
use crate::doc::{Block, Run, plain};
use crate::gfx::*;
use crate::highlight::{self, Class};
use crate::picture::{Pixels, decode};
use crate::settings::Settings;
use crate::ui::*;
use crate::view::*;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;

const WIDE: f32 = 720.0;

struct Laid {
    height: f32,
    /// Where the words are in the block, and what they look like. The first is the one that can be picked.
    parts: Vec<(IDWriteTextLayout, f32, f32)>,
    /// The lines and grounds of a table or a piece of code.
    boxes: Vec<(Rect, u8)>,
    links: Vec<(Rect, String)>,
    used: u64,
}

/// A block, and how many letters into it. Letters are counted as Windows does.
type Spot = (usize, usize);

type Decoded = Arc<Mutex<HashMap<usize, Option<Pixels>>>>;

pub struct DocumentView {
    blocks: Vec<Block>,
    words: Vec<String>,
    sizes: Vec<(f32, f32)>,
    heights: Vec<f32>,
    laid: HashMap<usize, Laid>,
    turn: u64,
    form: (f32, f32, bool),
    top: usize,
    off: f32,
    rest: f32,
    area: Rect,
    from: Spot,
    to: Spot,
    selecting: bool,
    mouse: (f32, f32),
    pressed_link: Option<String>,
    brushes: Vec<ID2D1SolidColorBrush>,
    decoded: Decoded,
    asked: std::collections::HashSet<usize>,
    bitmaps: HashMap<usize, ID2D1Bitmap1>,
    finding: bool,
    field: Field,
    found: Vec<(usize, usize)>,
    at: usize,
    look: Option<usize>,
    /// The file is text, so it can be changed.
    pub writes: bool,
}

// Made on another thread before it has anything of the window in it.
unsafe impl Send for DocumentView {}

fn name_of_language(l: &str) -> String {
    let e = match l.to_lowercase().as_str() {
        "rust" => "rs",
        "python" | "python3" => "py",
        "javascript" | "typescript" | "node" => "ts",
        "csharp" | "c#" => "cs",
        "c++" => "cpp",
        "shell" | "console" | "zsh" => "sh",
        "powershell" | "pwsh" => "ps1",
        "kotlin" => "kt",
        "ruby" => "rb",
        "golang" => "go",
        "batch" => "bat",
        "yml" => "yaml",
        _ => return format!("a.{l}"),
    };
    format!("a.{e}")
}

impl DocumentView {
    pub fn new(blocks: Vec<Block>) -> DocumentView {
        let words: Vec<String> = blocks
            .iter()
            .map(|b| match b {
                Block::Heading(_, r) | Block::Text(_, _, r) | Block::Quote(r) => plain(r),
                Block::Code(c, _) => c.clone(),
                Block::Table(rows) => {
                    let row = |r: &Vec<Vec<Run>>| r.iter().map(|c| plain(c)).collect::<Vec<_>>().join("\t");
                    rows.iter().map(row).collect::<Vec<_>>().join("\n")
                }
                _ => String::new(),
            })
            .collect();
        let sizes: Vec<(f32, f32)> = blocks
            .iter()
            .map(|b| match b {
                Block::Picture(d) => decode::size_of(d).map_or((0.0, 0.0), |s| (s.0 as f32, s.1 as f32)),
                _ => (0.0, 0.0),
            })
            .collect();
        let n = blocks.len();
        DocumentView {
            heights: vec![0.0; n],
            blocks,
            words,
            sizes,
            laid: HashMap::new(),
            turn: 0,
            form: (0.0, 0.0, false),
            top: 0,
            off: 0.0,
            rest: 0.0,
            area: Rect::default(),
            from: (0, 0),
            to: (0, 0),
            selecting: false,
            mouse: (0.0, 0.0),
            pressed_link: None,
            brushes: vec![],
            decoded: Default::default(),
            asked: Default::default(),
            bitmaps: HashMap::new(),
            finding: false,
            field: Field::default(),
            found: vec![],
            at: 0,
            look: None,
            writes: false,
        }
    }

    /// Before a block is set, a good guess. The bar at the side needs to know how long everything is.
    fn guess(&self, i: usize) -> f32 {
        let (w, z, _) = self.form;
        let lines = |s: &str| (s.len() as f32 * 7.0 * z / w).ceil().max(1.0) + s.matches('\n').count() as f32;
        match &self.blocks[i] {
            Block::Heading(1, _) => 60.0 * z,
            Block::Heading(..) => 44.0 * z,
            Block::Picture(_) => self.picture_size(i).1 + 16.0,
            Block::Line => 33.0,
            Block::Table(r) => r.len() as f32 * 34.0 * z + 16.0,
            _ => lines(&self.words[i]) * 21.0 * z + 10.0,
        }
    }

    fn picture_size(&self, i: usize) -> (f32, f32) {
        let (w, h) = self.sizes[i];
        let z = (self.form.0 / w.max(1.0)).min(1.0);
        (w * z, h * z)
    }

    fn style(&self, l: &IDWriteTextLayout, runs: &[Run], z: f32) -> Vec<(u32, u32, String)> {
        let mut at = 0u32;
        let mut links = vec![];
        for r in runs {
            let n = r.text.encode_utf16().count() as u32;
            let range = DWRITE_TEXT_RANGE { startPosition: at, length: n };
            unsafe {
                if r.style.bold {
                    let _ = l.SetFontWeight(DWRITE_FONT_WEIGHT_SEMI_BOLD, range);
                }
                if r.style.italic {
                    let _ = l.SetFontStyle(DWRITE_FONT_STYLE_ITALIC, range);
                }
                if r.style.under {
                    let _ = l.SetUnderline(true, range);
                }
                if r.style.strike {
                    let _ = l.SetStrikethrough(true, range);
                }
                if r.style.code {
                    let _ = l.SetFontFamilyName(windows::core::w!("Cascadia Mono"), range);
                    let _ = l.SetFontSize(13.0 * z, range);
                }
                if let Some(to) = &r.link {
                    let _ = l.SetDrawingEffect(&self.brushes[5], range);
                    links.push((at, n, to.clone()));
                }
            }
            at += n;
        }
        links
    }

    fn lay(&mut self, st: &mut Stage, i: usize) {
        self.turn += 1;
        if let Some(l) = self.laid.get_mut(&i) {
            l.used = self.turn;
            return;
        }
        let (w, z, _) = self.form;
        let font = |f: Font| Font { size: f.size * z, ..f };
        let mut l = Laid { height: 0.0, parts: vec![], boxes: vec![], links: vec![], used: self.turn };
        let put = |view: &Self, l: &mut Laid, runs: &[Run], f: Font, x: f32, y: f32, w: f32| {
            let t = st.pen.g.fresh_layout(&plain(runs), f, w, true);
            unsafe {
                let line = (f.size * 1.5).round();
                let _ = t.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, line, (f.size * 1.12).round());
                let _ = t.SetIncrementalTabStop(f.size * 3.0);
            }
            for (at, n, to) in view.style(&t, runs, z) {
                let mut boxes = [DWRITE_HIT_TEST_METRICS::default(); 16];
                let mut many = 0;
                if unsafe { t.HitTestTextRange(at, n, x, y, Some(&mut boxes), &mut many) }.is_ok() {
                    l.links.extend(
                        boxes[..many as usize].iter().map(|b| (rect(b.left, b.top, b.width, b.height), to.clone())),
                    );
                }
            }
            let h = metrics(&t).height;
            l.parts.push((t, x, y));
            h
        };
        match &self.blocks[i] {
            Block::Heading(n, r) => {
                let (f, above) = match n {
                    1 => (TITLE, 20.0),
                    2 => (SUBTITLE, 18.0),
                    3 => (Font { size: 16.0, weight: 600, kind: FontKind::Text }, 14.0),
                    _ => (STRONG, 12.0),
                };
                let y = if i == 0 { 4.0 } else { above * z };
                l.height = y + put(self, &mut l, r, font(f), 0.0, y, w) + 8.0 * z;
            }
            Block::Text(deep, mark, r) => {
                let x = *deep as f32 * 24.0 * z;
                let h = put(self, &mut l, r, font(TEXT), x, 0.0, (w - x).max(60.0));
                if !mark.is_empty() {
                    let runs = [Run { text: mark.clone(), ..Default::default() }];
                    put(self, &mut l, &runs, font(TEXT), (x - 20.0 * z).max(0.0), 0.0, 200.0);
                }
                let more =
                    !mark.is_empty() && matches!(self.blocks.get(i + 1), Some(Block::Text(_, m, _)) if !m.is_empty());
                l.height = h + if more { 4.0 } else { 10.0 } * z;
            }
            Block::Quote(r) => {
                let h = put(self, &mut l, r, font(TEXT), 20.0 * z, 0.0, w - 20.0 * z);
                l.boxes.push((rect(4.0, 0.0, 3.0, h), 1));
                l.height = h + 10.0 * z;
            }
            Block::Code(c, name) => {
                let t = st.pen.g.fresh_layout(c, Font::mono(13.0 * z), w - 24.0 * z, true);
                if let Some(lang) = highlight::language(&name_of_language(name)) {
                    let (mut state, mut u, mut parts) = (0, 0u32, vec![]);
                    for line in c.split('\n') {
                        parts.clear();
                        state = lang.read(line.as_bytes(), state, &mut parts);
                        for (a, b, k) in &parts {
                            let count = |s: Option<&str>| s.unwrap_or("").encode_utf16().count() as u32;
                            let k = [Class::Comment, Class::String, Class::Number, Class::Keyword, Class::Name]
                                .iter()
                                .position(|c| c == k);
                            let range = DWRITE_TEXT_RANGE {
                                startPosition: u + count(line.get(..*a)),
                                length: count(line.get(*a..*b)),
                            };
                            unsafe {
                                let _ = t.SetDrawingEffect(&self.brushes[k.unwrap_or(0)], range);
                            }
                        }
                        u += line.encode_utf16().count() as u32 + 1;
                    }
                }
                let h = metrics(&t).height;
                l.boxes.push((rect(0.0, 0.0, w, h + 20.0 * z), 0));
                l.parts.push((t, 12.0 * z, 10.0 * z));
                l.height = h + 34.0 * z;
            }
            Block::Picture(_) => {
                let (_, h) = self.picture_size(i);
                l.height = if h > 0.0 { h + 16.0 * z } else { 0.0 };
            }
            Block::Line => {
                l.boxes.push((rect(0.0, 12.0, w, 1.0), 2));
                l.height = 25.0;
            }
            Block::Table(rows) => {
                let many = rows.iter().map(|r| r.len()).max().unwrap_or(0).max(1);
                // Each column gets what its longest cell needs, as far as there is room.
                let mut need = vec![0f32; many];
                for r in rows.iter().take(200) {
                    for (c, cell) in r.iter().enumerate() {
                        let t = plain(cell);
                        let long = t.lines().max_by_key(|l| l.len()).unwrap_or("");
                        need[c] = need[c].max(st.pen.g.width(long, font(TEXT)) + 24.0 * z);
                    }
                }
                let all: f32 = need.iter().sum();
                if all > w {
                    let fair = w / many as f32;
                    let small: f32 = need.iter().filter(|n| **n <= fair).sum();
                    let large: f32 = need.iter().filter(|n| **n > fair).sum();
                    for n in need.iter_mut().filter(|n| **n > fair) {
                        *n = *n / large * (w - small);
                    }
                }
                let full = need.iter().sum::<f32>().min(w);
                let mut y = 0.0;
                for (j, r) in rows.iter().enumerate() {
                    let (mut x, mut h) = (0.0, 0f32);
                    for (c, cell) in r.iter().enumerate() {
                        h = h.max(put(
                            self,
                            &mut l,
                            cell,
                            font(TEXT),
                            x + 12.0 * z,
                            y + 6.0 * z,
                            (need[c] - 20.0 * z).max(20.0),
                        ));
                        x += need[c];
                    }
                    let h = h.max(21.0 * z) + 12.0 * z;
                    if j % 2 == 0 {
                        l.boxes.push((rect(0.0, y, full, h), 0));
                    }
                    y += h;
                }
                l.height = y + 14.0 * z;
            }
        }
        self.heights[i] = l.height;
        if self.laid.len() > 400 {
            let old = self.turn - 200;
            self.laid.retain(|_, l| l.used > old);
        }
        self.laid.insert(i, l);
    }

    fn height(&mut self, st: &mut Stage, i: usize) -> f32 {
        self.lay(st, i);
        self.heights[i]
    }

    fn scroll(&mut self, st: &mut Stage, by: f32) {
        self.off += by;
        while self.off < 0.0 {
            if self.top == 0 {
                (self.off, self.rest) = (0.0, 0.0);
                break;
            }
            self.top -= 1;
            self.off += self.height(st, self.top);
        }
        while self.top + 1 < self.blocks.len() {
            let h = self.height(st, self.top);
            if self.off < h {
                break;
            }
            self.off -= h;
            self.top += 1;
        }
        // Not past the end.
        let room = self.area.h - 100.0;
        let (mut i, mut have) = (self.blocks.len(), 0.0);
        while i > self.top && have < room + self.off {
            i -= 1;
            have += self.height(st, i);
        }
        if i == self.top && have - self.off < room {
            self.off = (have - room).max(0.0);
            self.rest = self.rest.min(0.0);
            // What is above may have to come in to fill the page.
            while self.top > 0 && have < room {
                self.top -= 1;
                have += self.height(st, self.top);
                self.off = (have - room).max(0.0);
            }
        }
    }

    fn left(&self) -> f32 {
        (self.area.x + (self.area.w - self.form.0) / 2.0).round()
    }

    /// Which letter lies under a point. Only for what is on the screen, which is all a hand can reach.
    fn spot(&self, x: f32, y: f32) -> Spot {
        let mut top = self.area.y + 24.0 - self.off;
        let mut i = self.top;
        while i + 1 < self.blocks.len() && y >= top + self.heights[i] && top < self.area.bottom() {
            top += self.heights[i];
            i += 1;
        }
        let Some((l, lx, ly)) = self.laid.get(&i).and_then(|l| l.parts.first()) else { return (i, 0) };
        if matches!(self.blocks[i], Block::Table(_)) {
            let half = y > top + self.heights[i] / 2.0;
            return (i, if half { self.words[i].encode_utf16().count() } else { 0 });
        }
        let (mut tail, mut inside, mut m) =
            (Default::default(), Default::default(), DWRITE_HIT_TEST_METRICS::default());
        unsafe {
            let _ = l.HitTestPoint(x - self.left() - lx, y - top - ly, &mut tail, &mut inside, &mut m);
        }
        (i, m.textPosition as usize + if tail.as_bool() { m.length as usize } else { 0 })
    }

    fn picked(&self) -> Option<(Spot, Spot)> {
        let (a, b) = (self.from.min(self.to), self.from.max(self.to));
        (a != b).then_some((a, b))
    }

    fn find(&mut self) {
        self.found.clear();
        if !self.field.text.is_empty() {
            for (i, w) in self.words.iter().enumerate() {
                self.found.extend(find_all(w.as_bytes(), &self.field.text, 10_000).into_iter().map(|b| (i, b)));
            }
        }
        self.at = self.found.partition_point(|f| f.0 < self.top).min(self.found.len().saturating_sub(1));
        self.go_to_found();
    }

    fn go_to_found(&mut self) {
        if let Some((i, b)) = self.found.get(self.at).copied() {
            let u = |n: usize| self.words[i].get(..n).map_or(0, |s| s.encode_utf16().count());
            (self.from, self.to) = ((i, u(b)), (i, u(b + self.field.text.len())));
            self.look = Some(i);
        }
    }

    fn picture(&mut self, st: &mut Stage, i: usize, r: Rect) {
        if let Some(b) = self.bitmaps.get(&i) {
            unsafe {
                st.pen.p.dc.DrawBitmap(b, Some(&r.d2d()), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None);
            }
            return;
        }
        st.pen.p.round(r, 4.0, st.pen.t.control);
        if self.asked.insert(i) {
            let Block::Picture(d) = &self.blocks[i] else { return };
            let (d, to) = (d.clone(), self.decoded.clone());
            rayon::spawn(move || {
                let p = std::panic::catch_unwind(|| decode::memory(d)).ok().flatten();
                to.lock().unwrap().insert(i, p);
                crate::app::wake();
            });
        }
        let Some(p) = self.decoded.lock().unwrap().remove(&i) else { return };
        if let Some(p) = p {
            let props = pixel_props(D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_BITMAP_OPTIONS_NONE);
            let size = D2D_SIZE_U { width: p.w, height: p.h };
            if let Ok(b) = unsafe { st.pen.p.dc.CreateBitmap(size, Some(p.data.as_ptr() as *const _), p.w * 4, &props) }
            {
                self.bitmaps.insert(i, b);
                st.pen.ui.again = true;
            }
        }
    }
}

impl View for DocumentView {
    fn paint(&mut self, st: &mut Stage) {
        self.area = st.area;
        let z = st.s.number("text-size") / 14.0;
        let w = (WIDE * z.max(1.0)).min(st.area.w - 48.0).max(80.0).floor();
        let form = (w, z, st.pen.t.dark);
        if form != self.form || self.brushes.is_empty() {
            let t = st.pen.t;
            self.brushes = [t.comment, t.string, t.number, t.keyword, t.name, t.accent]
                .into_iter()
                .filter_map(|c| unsafe {
                    st.pen.p.dc.CreateSolidColorBrush(&D2D1_COLOR_F { r: c.r, g: c.g, b: c.b, a: c.a }, None).ok()
                })
                .collect();
            if self.brushes.len() < 6 {
                return;
            }
            // The same words stay at the top.
            let part = self.off / self.heights.get(self.top).copied().unwrap_or(1.0).max(1.0);
            self.form = form;
            self.laid.clear();
            for i in 0..self.blocks.len() {
                self.heights[i] = self.guess(i);
            }
            self.off = part * self.height(st, self.top);
        }
        if let Some(i) = self.look.take() {
            let seen = (self.top..=i).map(|j| self.heights[j]).sum::<f32>() - self.off;
            if i < self.top || seen > self.area.h - 80.0 || seen < 0.0 {
                (self.top, self.off, self.rest) = (i, 0.0, 0.0);
                self.scroll(st, -self.area.h / 3.0);
            }
        }
        if self.selecting {
            let (x, y) = self.mouse;
            let out = if y < st.area.y { y - st.area.y } else { (y - st.area.bottom()).max(0.0) };
            if out != 0.0 {
                self.scroll(st, out * st.pen.ui.dt * 12.0);
                st.pen.ui.again = true;
            }
            self.to = self.spot(x, y);
        }
        let by = if st.pen.ui.glide { self.rest * (1.0 - (-st.pen.ui.dt * 38.0).exp()) } else { self.rest };
        let by = if self.rest.abs() < 0.5 { self.rest } else { by };
        self.rest -= by;
        self.scroll(st, by);
        st.pen.ui.again |= self.rest != 0.0;

        let t = st.pen.t;
        let left = self.left();
        let picked = self.picked();
        st.pen.p.clip(st.area);
        let mut y = (st.area.y + 24.0 - self.off).round();
        let mut i = self.top;
        let mut over = None;
        while i < self.blocks.len() && y < st.area.bottom() {
            self.lay(st, i);
            let l = &self.laid[&i];
            let h = l.height;
            for (r, kind) in &l.boxes {
                let r = rect(left + r.x, y + r.y, r.w, r.h);
                match kind {
                    0 => st.pen.p.round(r, 4.0, t.control),
                    1 => st.pen.p.round(r, 1.5, t.accent),
                    _ => st.pen.p.fill(r, t.line.alpha(1.6)),
                }
            }
            let mark = |st: &Stage, a: usize, b: usize, c| {
                let Some((l, x, ly)) = l.parts.first() else { return };
                let mut boxes = [DWRITE_HIT_TEST_METRICS::default(); 128];
                let mut n = 0;
                if b > a
                    && unsafe {
                        l.HitTestTextRange(a as u32, (b - a) as u32, left + x, y + ly, Some(&mut boxes), &mut n)
                    }
                    .is_ok()
                {
                    for b in &boxes[..n as usize] {
                        st.pen.p.fill(rect(b.left, b.top, b.width, b.height), c);
                    }
                }
            };
            let table = matches!(self.blocks[i], Block::Table(_));
            if self.finding && !table {
                let from = self.found.partition_point(|f| f.0 < i);
                for f in self.found[from..].iter().take_while(|f| f.0 == i) {
                    let u = |n: usize| self.words[i].get(..n).map_or(0, |s| s.encode_utf16().count());
                    mark(st, u(f.1), u(f.1 + self.field.text.len()), t.mark);
                }
            }
            if let Some((a, b)) = picked
                && a.0 <= i
                && b.0 >= i
            {
                let end = if b.0 == i { b.1 } else { self.words[i].encode_utf16().count() };
                let start = if a.0 == i { a.1 } else { 0 };
                let c = t.accent.alpha(0.35);
                if table {
                    st.pen.p.fill(rect(left, y, w, h - 14.0 * z), c);
                } else {
                    mark(st, start, end, c);
                }
            }
            let ink = if matches!(self.blocks[i], Block::Quote(_)) { t.quiet } else { t.text };
            for (l, x, ly) in &l.parts {
                st.pen.p.layout(l, left + x, y + ly, ink);
            }
            let (mx, my) = (st.pen.ui.x - left, st.pen.ui.y - y);
            if st.pen.ui.hot == 0 && !self.selecting {
                over = over.or(l.links.iter().find(|l| l.0.has(mx, my)).map(|l| l.1.clone()));
            }
            if matches!(self.blocks[i], Block::Picture(_)) && h > 0.0 {
                let (pw, ph) = self.picture_size(i);
                self.picture(st, i, rect(left, y, pw, ph));
            }
            y += h;
            i += 1;
        }
        st.pen.p.unclip();
        if let Some(to) = &over {
            st.pen.ui.cursor = Cursor::Hand;
            let r = rect(st.pen.ui.x - 1.0, st.pen.ui.y - 8.0, 2.0, 16.0);
            st.pen.ui.tip = Some((r, to.chars().take(90).collect()));
        } else if st.pen.ui.hot == 0
            && st.area.has(st.pen.ui.x, st.pen.ui.y)
            && st.pen.ui.x > left - 24.0
            && st.pen.ui.x < left + w + 24.0
        {
            st.pen.ui.cursor = Cursor::Text;
        }
        self.pressed_link = over;
        let mut at = self.heights[..self.top].iter().sum::<f32>() + self.off;
        let all = self.heights.iter().sum::<f32>() + 100.0;
        if st.pen.scrollbar("document scroll", st.area, &mut at, all) {
            self.top = 0;
            while self.top + 1 < self.blocks.len() && at >= self.heights[self.top] {
                at -= self.heights[self.top];
                self.top += 1;
            }
            (self.off, self.rest) = (at, 0.0);
            self.scroll(st, 0.0);
            st.pen.ui.again = true;
        }
        if self.finding {
            let count = if self.found.is_empty() { 0 } else { self.at + 1 };
            let many = self.found.len();
            match find_bar(st, &mut self.field, count, many) {
                Some(Find::Changed) => self.find(),
                Some(Find::Step(d)) if many > 0 => {
                    self.at = (self.at as i64 + d as i64).rem_euclid(many as i64) as usize;
                    self.go_to_found();
                    st.pen.ui.again = true;
                }
                Some(Find::Close) => self.finding = false,
                _ => {}
            }
        }
    }

    fn bar(&mut self, st: &mut Stage) {
        let sizes = ["12", "14", "16", "18", "20", "24"]
            .iter()
            .map(|s| Item {
                on: st.s.text("text-size") == *s,
                ..item(' ', s, "", Cmd::SetText("text-size".into(), s.to_string()))
            })
            .collect();
        let mut tools = vec![
            tool(icons::LEFT, "Previous (Left)", Cmd::Step(-1)),
            tool(icons::RIGHT, "Next (Right)", Cmd::Step(1)),
            Tool::Line,
        ];
        if self.writes {
            tools.push(Tool::Words { text: "Edit".into(), width: 44.0, name: "Write in it (E)", cmd: Cmd::Edit });
        }
        tools.push(tool(icons::SEARCH, "Find (Ctrl+F)", Cmd::Find));
        let heads: Vec<(usize, u8)> = self
            .blocks
            .iter()
            .enumerate()
            .filter_map(|(i, b)| if let Block::Heading(n, _) = b { Some((i, *n)) } else { None })
            .collect();
        if heads.len() > 2 {
            // With hundreds of them, only the large ones.
            let most = (1..=4).rev().find(|n| heads.iter().filter(|h| h.1 <= *n).count() <= 60).unwrap_or(1);
            let now = heads.iter().rposition(|h| h.0 <= self.top && h.1 <= most);
            let items = heads
                .iter()
                .enumerate()
                .filter(|(_, h)| h.1 <= most)
                .take(300)
                .map(|(j, h)| {
                    let words: String = self.words[h.0].chars().take(60).collect();
                    let text =
                        format!("{}{}", "    ".repeat(h.1.saturating_sub(1).min(3) as usize), words.replace('\n', " "));
                    Item { on: now == Some(j), ..item(' ', &text, "", Cmd::Page(h.0 as i32)) }
                })
                .collect();
            tools.push(tool(icons::CONTENTS, "Contents", Cmd::Menu(items, Rect::default())));
        }
        tools.push(Tool::Words {
            text: st.s.text("text-size").to_string(),
            width: 40.0,
            name: "Text size",
            cmd: Cmd::Menu(sizes, Rect::default()),
        });
        tools.push(tool(icons::MORE, "More", Cmd::More(Rect::default())));
        st.tools(tools);
    }

    fn press(&mut self, x: f32, y: f32, m: Mods, clicks: u32) {
        self.mouse = (x, y);
        self.rest = 0.0;
        let s = self.spot(x, y);
        let u16s: Vec<u16> = self.words[s.0].encode_utf16().collect();
        match clicks {
            2 => {
                let is = |c: u16| char::from_u32(c as u32).is_none_or(|c| c.is_alphanumeric() || c == '_');
                let (mut a, mut b) = (s.1.min(u16s.len()), s.1.min(u16s.len()));
                while a > 0 && is(u16s[a - 1]) {
                    a -= 1;
                }
                while b < u16s.len() && is(u16s[b]) {
                    b += 1;
                }
                (self.from, self.to) = ((s.0, a), (s.0, b));
            }
            3 => (self.from, self.to) = ((s.0, 0), (s.0, u16s.len())),
            _ => {
                if !m.shift {
                    self.from = s;
                }
                self.to = s;
                self.selecting = true;
            }
        }
    }

    fn drag(&mut self, x: f32, y: f32) {
        self.mouse = (x, y);
        self.pressed_link = None;
    }

    fn release(&mut self) {
        if std::mem::take(&mut self.selecting)
            && self.picked().is_none()
            && let Some(to) = self.pressed_link.take()
        {
            crate::app::post(move |a| a.run(Cmd::Link(to)));
        }
    }

    fn wheel(&mut self, _x: f32, _y: f32, _dx: f32, dy: f32, m: Mods, s: &Settings) -> Option<Cmd> {
        if m.ctrl {
            return Some(Cmd::SetText("text-size".into(), super::text::other_size(s, dy > 0.0)));
        }
        self.rest -= dy * 90.0;
        None
    }

    fn spot(&self) -> Option<(f64, f64)> {
        Some((self.top as f64, self.off as f64))
    }

    fn here(&self) -> Option<Here> {
        let picked = self.picked().filter(|(a, b)| a.0 == b.0);
        let i = picked.map_or(self.top, |p| p.0.0);
        let words = match picked {
            Some((a, b)) => String::from_utf16_lossy(&self.words[i].encode_utf16().collect::<Vec<_>>()[a.1..b.1]),
            // The first ones that are there. A picture has none.
            None => self.words[i..].iter().find(|w| !w.trim().is_empty()).cloned().unwrap_or_default(),
        };
        let all: usize = self.words.iter().map(|w| w.len()).sum();
        let before: usize = self.words[..i].iter().map(|w| w.len()).sum();
        Some(Here { words, part: before as f64 / all.max(1) as f64, picked: picked.is_some() })
    }

    fn go_here(&mut self, h: &Here) {
        let all = self.words.join("\n");
        let Some(p) = h.find(&all) else { return };
        let mut end = 0;
        self.top = self.words.iter().position(|w| (end += w.len() + 1, end > p.start).1).unwrap_or(0);
        self.off = 0.0;
    }

    fn go_to_spot(&mut self, spot: (f64, f64)) {
        (self.top, self.off) = ((spot.0 as usize).min(self.blocks.len().saturating_sub(1)), spot.1 as f32);
    }

    fn key(&mut self, key: u16, m: Mods) -> bool {
        let page = self.area.h - 80.0;
        match key {
            0x26 => self.rest -= 60.0,
            0x28 => self.rest += 60.0,
            0x21 => self.rest -= page,
            0x22 => self.rest += page,
            0x20 => self.rest += if m.shift { -page } else { page },
            0x24 => (self.top, self.off, self.rest) = (0, 0.0, 0.0),
            0x23 => (self.top, self.off, self.rest) = (self.blocks.len() - 1, 1.0e6, 0.0),
            0x41 if m.ctrl => {
                let last = self.blocks.len() - 1;
                (self.from, self.to) = ((0, 0), (last, self.words[last].encode_utf16().count()));
            }
            0x1b if self.finding => self.finding = false,
            0x1b if self.picked().is_some() => self.from = self.to,
            _ => return false,
        }
        true
    }

    fn cmd(&mut self, c: &Cmd, _hwnd: HWND, s: &mut Settings) -> bool {
        match c {
            Cmd::Copy => {
                let Some((a, b)) = self.picked() else { return false };
                let mut out = vec![];
                for i in a.0..=b.0 {
                    let w: Vec<u16> = self.words[i].encode_utf16().collect();
                    let from = if i == a.0 { a.1.min(w.len()) } else { 0 };
                    let to = if i == b.0 { b.1.min(w.len()) } else { w.len() };
                    out.push(String::from_utf16_lossy(&w[from..to.max(from)]));
                }
                crate::files::copy_text(&out.join("\n\n"));
                crate::app::post(|a| a.say("Copied"));
            }
            Cmd::Find => {
                self.finding = true;
                self.field.anchor = 0;
                self.field.caret = self.field.text.len();
                crate::app::post(|a| a.ui.focus = id("find"));
            }
            Cmd::FindNext(d) if !self.found.is_empty() => {
                self.at = (self.at as i64 + *d as i64).rem_euclid(self.found.len() as i64) as usize;
                self.go_to_found();
            }
            Cmd::Page(i) => (self.top, self.off, self.rest) = ((*i).max(0) as usize, 0.0, 0.0),
            Cmd::Zoom(z) => drop(s.set("text-size", &super::text::other_size(s, *z > 1.0))),
            Cmd::Fit => drop(s.set("text-size", "14")),
            _ => return false,
        }
        true
    }

    fn menu(&self) -> Vec<Item> {
        let mut m = vec![];
        if self.writes {
            m.push(item(icons::EDIT, "Edit", "E", Cmd::Edit));
        }
        m.push(item(icons::SEARCH, "Find...", "Ctrl+F", Cmd::Find));
        m.push(item(icons::CODE, "Show it as text", "", Cmd::AsText));
        m
    }

    fn facts(&self) -> Vec<(String, String)> {
        let n: usize = self.words.iter().map(|w| w.split_whitespace().count()).sum();
        vec![("Words".into(), crate::files::number_words(n as u64))]
    }

    fn hides_bar(&self) -> bool {
        false
    }

    fn renew(&mut self, carry: Carry) {
        self.brushes.clear();
        let all = std::mem::take(&mut self.bitmaps);
        self.bitmaps = all.into_iter().filter_map(|(i, b)| Some((i, carry(&b)?))).collect();
        // What could not be carried over is asked for again.
        self.asked.retain(|i| self.bitmaps.contains_key(i));
    }

    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }
}
