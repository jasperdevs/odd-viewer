//! Text and code. Only the lines you see are set, so a file of a hundred megabytes scrolls like one of a page.

use crate::gfx::*;
use crate::highlight::{self, Class, Language};
use crate::settings::Settings;
use crate::ui::*;
use crate::view::*;
use std::collections::HashMap;
use std::sync::Arc;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush;
use windows::Win32::Graphics::DirectWrite::*;

/// Longer lines are cut into pieces, or one line of a whole program would stop everything.
const PIECE: usize = 4000;

pub struct Lines {
    pub text: Arc<Vec<u8>>,
    starts: Vec<u32>,
    /// Pieces that go on with the line before, in order.
    pieces: Vec<u32>,
    pub encoding: &'static str,
    longest: usize,
}

impl Lines {
    pub fn new(text: Vec<u8>, encoding: &'static str) -> Lines {
        let mut l = Lines { text: Arc::new(text), starts: vec![0], pieces: vec![], encoding, longest: 0 };
        let t = &l.text;
        let mut from = 0;
        let ends = memchr::memchr_iter(b'\n', t).map(|e| (e, e + 1)).chain([(t.len(), usize::MAX)]);
        for (end, next) in ends {
            l.longest = l.longest.max((end - from).min(PIECE));
            while end - from > PIECE {
                from += PIECE;
                while from < t.len() && t[from] & 0xc0 == 0x80 {
                    from += 1;
                }
                l.pieces.push(l.starts.len() as u32);
                l.starts.push(from as u32);
            }
            if next == usize::MAX {
                break;
            }
            l.starts.push(next as u32);
            from = next;
        }
        l
    }

    pub fn len(&self) -> usize {
        self.starts.len()
    }

    fn range(&self, i: usize) -> std::ops::Range<usize> {
        let a = self.starts[i] as usize;
        let mut b = self.starts.get(i + 1).map_or(self.text.len(), |b| *b as usize);
        while b > a && matches!(self.text[b - 1], b'\n' | b'\r') {
            b -= 1;
        }
        a..b
    }

    fn number(&self, i: usize) -> Option<usize> {
        let n = self.pieces.partition_point(|p| *p <= i as u32);
        if n > 0 && self.pieces[n - 1] == i as u32 { None } else { Some(i + 1 - n) }
    }

    fn line_of(&self, at: usize) -> usize {
        self.starts.partition_point(|s| *s as usize <= at) - 1
    }
}

/// Every way a text can be written down becomes the same one.
pub fn read_text(data: Vec<u8>) -> (Vec<u8>, &'static str) {
    if let Some((e, skip)) = encoding_rs::Encoding::for_bom(&data) {
        if e == encoding_rs::UTF_8 {
            return (data[skip..].to_vec(), "UTF-8");
        }
        return (e.decode_without_bom_handling(&data[skip..]).0.into_owned().into_bytes(), e.name());
    }
    // Two bytes for each letter, but nobody said so.
    let some = &data[..data.len().min(4000)];
    let zeros = |odd: usize| some.iter().skip(odd).step_by(2).filter(|b| **b == 0).count() * 4 > some.len();
    if zeros(1) {
        return (encoding_rs::UTF_16LE.decode_without_bom_handling(&data).0.into_owned().into_bytes(), "UTF-16LE");
    }
    if zeros(0) {
        return (encoding_rs::UTF_16BE.decode_without_bom_handling(&data).0.into_owned().into_bytes(), "UTF-16BE");
    }
    if std::str::from_utf8(&data).is_ok() {
        return (data, "UTF-8");
    }
    // What the older programs of this PC write.
    let own = unsafe { windows::Win32::Globalization::GetACP() };
    let page = unsafe {
        use windows::Win32::Globalization::*;
        let mut v = [0u16; 8];
        GetLocaleInfoEx(windows::core::PCWSTR::null(), LOCALE_IDEFAULTANSICODEPAGE, Some(&mut v));
        String::from_utf16_lossy(&v).trim_end_matches('\0').parse::<u32>().unwrap_or(own)
    };
    let e = match page {
        932 => encoding_rs::SHIFT_JIS,
        936 => encoding_rs::GBK,
        949 => encoding_rs::EUC_KR,
        950 => encoding_rs::BIG5,
        1250 => encoding_rs::WINDOWS_1250,
        1251 => encoding_rs::WINDOWS_1251,
        1253 => encoding_rs::WINDOWS_1253,
        1254 => encoding_rs::WINDOWS_1254,
        1255 => encoding_rs::WINDOWS_1255,
        1256 => encoding_rs::WINDOWS_1256,
        1257 => encoding_rs::WINDOWS_1257,
        874 => encoding_rs::WINDOWS_874,
        _ => encoding_rs::WINDOWS_1252,
    };
    // Valid but for a few letters: then it is damaged, and not another way of writing.
    let bad = String::from_utf8_lossy(&data);
    let broken = bad.matches('\u{fffd}').count();
    if broken * 200 < bad.chars().filter(|c| !c.is_ascii()).count() {
        return (bad.into_owned().into_bytes(), "UTF-8");
    }
    (e.decode_without_bom_handling(&data).0.into_owned().into_bytes(), e.name())
}

struct Set {
    layout: IDWriteTextLayout,
    height: f32,
    used: u64,
}

/// A place in the text: which line, and how many bytes into it.
type Spot = (usize, usize);

pub struct TextView {
    lines: Lines,
    language: Option<Language>,
    states: Vec<u8>,
    set: HashMap<usize, Set>,
    turn: u64,
    top: usize,
    off: f32,
    left: f32,
    /// How far it still has to go.
    rest: f32,
    form: (f32, f32, bool),
    row: f32,
    letter: f32,
    area: Rect,
    from: Spot,
    to: Spot,
    selecting: bool,
    mouse: (f32, f32),
    brushes: Option<(bool, Vec<ID2D1SolidColorBrush>)>,
    finding: bool,
    field: Field,
    found: Vec<usize>,
    at: usize,
    look: usize,
    name: String,
}

impl TextView {
    pub fn new(data: Vec<u8>, name: &str) -> TextView {
        let (text, encoding) = read_text(data);
        let lines = Lines::new(text, encoding);
        TextView {
            language: highlight::language(name).or_else(|| guess(&lines.text)),
            lines,
            states: vec![0],
            set: HashMap::new(),
            turn: 0,
            top: 0,
            off: 0.0,
            left: 0.0,
            rest: 0.0,
            form: (0.0, 0.0, false),
            row: 19.0,
            letter: 8.0,
            area: Rect::default(),
            from: (0, 0),
            to: (0, 0),
            selecting: false,
            mouse: (0.0, 0.0),
            brushes: None,
            finding: false,
            field: Field::default(),
            found: vec![],
            at: 0,
            look: 0,
            name: name.to_string(),
        }
    }

    fn state(&mut self, line: usize) -> u8 {
        let Some(l) = &self.language else { return 0 };
        // In a very large file a long comment is not worth reading everything before it.
        if self.lines.text.len() > 40_000_000 {
            return 0;
        }
        let mut out = vec![];
        while self.states.len() <= line {
            let i = self.states.len() - 1;
            out.clear();
            let s = l.read(&self.lines.text[self.lines.range(i)], self.states[i], &mut out);
            self.states.push(s);
        }
        self.states[line]
    }

    fn line(&mut self, st: &mut Stage, i: usize) -> (IDWriteTextLayout, f32) {
        self.turn += 1;
        if let Some(s) = self.set.get_mut(&i) {
            s.used = self.turn;
            return (s.layout.clone(), s.height);
        }
        let state = self.state(i);
        let bytes = &self.lines.text[self.lines.range(i)];
        let text = String::from_utf8_lossy(bytes);
        let (width, size, wrap) = self.form;
        let layout = st.pen.g.fresh_layout(&text, Font::mono(size), if wrap { width } else { 1.0e6 }, wrap);
        unsafe {
            let _ = layout.SetIncrementalTabStop(self.letter * 4.0);
        }
        if let Some(l) = &self.language {
            let mut parts = vec![];
            l.read(bytes, state, &mut parts);
            let dark = st.pen.t.dark;
            if self.brushes.as_ref().is_none_or(|b| b.0 != dark) {
                let t = st.pen.t;
                let all = [t.comment, t.string, t.number, t.keyword, t.name].map(|c| unsafe {
                    let c = windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F { r: c.r, g: c.g, b: c.b, a: c.a };
                    st.pen.p.dc.CreateSolidColorBrush(&c, None).unwrap()
                });
                self.brushes = Some((dark, all.to_vec()));
            }
            let brushes = &self.brushes.as_ref().unwrap().1;
            let mut u = 0;
            let mut b = 0;
            for (s, e, c) in parts {
                let count =
                    |from: usize, to: usize| String::from_utf8_lossy(&bytes[from..to]).encode_utf16().count() as u32;
                u += count(b, s);
                let n = count(s, e);
                let which = match c {
                    Class::Comment => 0,
                    Class::String => 1,
                    Class::Number => 2,
                    Class::Keyword => 3,
                    Class::Name => 4,
                };
                unsafe {
                    let _ = layout.SetDrawingEffect(&brushes[which], DWRITE_TEXT_RANGE { startPosition: u, length: n });
                }
                u += n;
                b = e;
            }
        }
        let height = metrics(&layout).height.max(self.row);
        if self.set.len() > 800 {
            let old = self.turn - 400;
            self.set.retain(|_, s| s.used > old);
        }
        self.set.insert(i, Set { layout: layout.clone(), height, used: self.turn });
        (layout, height)
    }

    fn height(&mut self, st: &mut Stage, i: usize) -> f32 {
        if self.form.2 { self.line(st, i).1 } else { self.row }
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
        loop {
            let h = self.height(st, self.top);
            if self.off < h || self.top + 1 >= self.lines.len() {
                break;
            }
            self.off -= h;
            self.top += 1;
        }
        // Not past the end.
        let (mut i, mut have) = (self.lines.len(), 0.0);
        let room = self.area.h - 72.0;
        while i > 0 && have < room {
            i -= 1;
            have += self.height(st, i);
        }
        let over = (have - room).max(0.0);
        if i > self.top {
            return;
        }
        let end = if have < room { (0, 0.0) } else { (i, over) };
        if (self.top, self.off) > end {
            (self.top, self.off) = end;
            if self.rest > 0.0 {
                self.rest = 0.0;
            }
        }
    }

    fn gutter(&self, s: &Settings) -> f32 {
        if s.yes("numbers") && self.language.is_some() || (s.yes("numbers") && self.lines.len() > 1) {
            (self.lines.len().to_string().len().max(2) as f32 * self.letter + 28.0).round()
        } else {
            16.0
        }
    }

    fn spot(&mut self, st: &mut Stage, x: f32, y: f32) -> Spot {
        let x0 = self.area.x + self.gutter(st.s) - self.left;
        let mut top = self.area.y + 8.0 - self.off;
        let mut i = self.top;
        while i + 1 < self.lines.len() {
            let h = self.height(st, i);
            if y < top + h {
                break;
            }
            top += h;
            i += 1;
        }
        let (l, _) = self.line(st, i);
        let (mut tail, mut inside, mut m) =
            (Default::default(), Default::default(), DWRITE_HIT_TEST_METRICS::default());
        unsafe {
            let _ = l.HitTestPoint(x - x0, y - top, &mut tail, &mut inside, &mut m);
        }
        let n = m.textPosition as usize + if tail.as_bool() { m.length as usize } else { 0 };
        let text = String::from_utf8_lossy(&self.lines.text[self.lines.range(i)]);
        (i, from_utf16(&text, n).min(self.lines.range(i).len()))
    }

    fn picked(&self) -> Option<std::ops::Range<usize>> {
        let at = |s: Spot| self.lines.range(s.0).start + s.1;
        let (a, b) = (at(self.from.min(self.to)), at(self.from.max(self.to)));
        (a < b).then_some(a..b)
    }

    fn word(&mut self, s: Spot) {
        let r = self.lines.range(s.0);
        let b = &self.lines.text[r];
        let is = |c: u8| c.is_ascii_alphanumeric() || c == b'_' || c >= 128;
        let (mut a, mut e) = (s.1.min(b.len()), s.1.min(b.len()));
        while a > 0 && is(b[a - 1]) {
            a -= 1;
        }
        while e < b.len() && is(b[e]) {
            e += 1;
        }
        if a == e && e < b.len() {
            e += 1;
            while e < b.len() && b[e] & 0xc0 == 0x80 {
                e += 1;
            }
        }
        (self.from, self.to) = ((s.0, a), (s.0, e));
    }

    fn find(&mut self) {
        // Beside the window when there is a lot, and only the newest search counts.
        if self.lines.text.len() > 8 << 20 {
            let (text, what, name) = (self.lines.text.clone(), self.field.text.clone(), self.name.clone());
            std::thread::spawn(move || {
                let found = find_all(&text, &what, 100_000);
                crate::app::post(move |a| {
                    if let Some(v) = a.view.as_mut().and_then(|v| v.as_any().downcast_mut::<TextView>())
                        && v.field.text == what
                        && v.name == name
                        && Arc::ptr_eq(&v.lines.text, &text)
                    {
                        v.show_found(found);
                    }
                });
            });
            return;
        }
        self.show_found(find_all(&self.lines.text, &self.field.text, 100_000));
    }

    fn show_found(&mut self, found: Vec<usize>) {
        self.found = found;
        let here = self.lines.range(self.top).start;
        self.at = self.found.partition_point(|f| *f < here).min(self.found.len().saturating_sub(1));
        self.go_to_found();
    }

    fn go_to_found(&mut self) {
        if let Some(f) = self.found.get(self.at) {
            let line = self.lines.line_of(*f);
            let s = f - self.lines.range(line).start;
            self.from = (line, s);
            self.to = (line, (s + self.field.text.len()).min(self.lines.range(line).len()));
            self.look = line + 1;
        }
    }
}

/// One step larger or smaller.
pub fn other_size(s: &Settings, larger: bool) -> String {
    let all = [12, 14, 16, 18, 20, 24];
    let i =
        all.iter().position(|a| *a == s.number("text-size") as i32).unwrap_or(1) as i32 + if larger { 1 } else { -1 };
    all[i.clamp(0, 5) as usize].to_string()
}

/// Everywhere the words are, large and small letters alike.
pub fn find_all(text: &[u8], what: &str, most: usize) -> Vec<usize> {
    let w = what.as_bytes();
    let mut out = vec![];
    let Some(first) = w.first() else { return out };
    if !what.is_ascii() {
        out.extend(memchr::memmem::find_iter(text, w).take(most));
        return out;
    }
    let (a, b) = (first.to_ascii_lowercase(), first.to_ascii_uppercase());
    let mut next = 0;
    for i in memchr::memchr2_iter(a, b, text) {
        if i >= next && text.len() - i >= w.len() && text[i..i + w.len()].eq_ignore_ascii_case(w) {
            out.push(i);
            next = i + w.len();
            if out.len() >= most {
                break;
            }
        }
    }
    out
}

fn guess(t: &[u8]) -> Option<Language> {
    let head = String::from_utf8_lossy(&t[..t.len().min(300)]).trim_start().to_string();
    let name = if head.starts_with("#!") {
        if head.contains("python") {
            "a.py"
        } else if head.contains("node") {
            "a.js"
        } else {
            "a.sh"
        }
    } else if head.starts_with("<?xml") || head.starts_with("<!DOCTYPE") || head.starts_with("<html") {
        "a.xml"
    } else if (head.starts_with('{') || head.starts_with('[')) && head.contains('"') {
        "a.json"
    } else {
        return None;
    };
    highlight::language(name)
}

impl View for TextView {
    fn paint(&mut self, st: &mut Stage) {
        self.area = st.area;
        let size = st.s.number("text-size");
        self.letter = st.pen.g.width("0000000000", Font::mono(size)) / 10.0;
        self.row = metrics(&st.pen.g.layout("0", Font::mono(size), 100.0, false, Align::Left)).height;
        let gutter = self.gutter(st.s);
        let form = ((st.area.w - gutter - 20.0).max(40.0).floor(), size, st.s.yes("wrap"));
        if form != self.form || self.brushes.as_ref().is_some_and(|b| b.0 != st.pen.t.dark) {
            self.form = form;
            self.set.clear();
            self.left = 0.0;
        }
        if self.look > 0 {
            let line = std::mem::take(&mut self.look) - 1;
            let below = self.top + (self.area.h / self.row * 0.8) as usize;
            if line < self.top || line >= below {
                (self.top, self.off, self.rest) =
                    (line.saturating_sub((self.area.h / self.row / 3.0) as usize), 0.0, 0.0);
            }
        }
        if self.selecting {
            let (x, y) = self.mouse;
            let out = if y < st.area.y { y - st.area.y } else { (y - st.area.bottom()).max(0.0) };
            if out != 0.0 {
                self.scroll(st, out * st.pen.ui.dt * 12.0);
                st.pen.ui.again = true;
            }
            self.to = self.spot(st, x, y);
        }
        let by = if st.pen.ui.animate { self.rest * (1.0 - (-st.pen.ui.dt * 24.0).exp()) } else { self.rest };
        let by = if self.rest.abs() < 0.5 { self.rest } else { by };
        self.rest -= by;
        self.scroll(st, by);
        if self.rest != 0.0 {
            st.pen.ui.again = true;
        }
        if self.lines.text.is_empty() {
            st.say("", "The file is empty.");
        }
        let picked = self.picked();
        st.pen.p.clip(st.area);
        let mut y = st.area.y + 8.0 - self.off;
        let x = st.area.x + gutter - self.left;
        let mut i = self.top;
        while i < self.lines.len() && y < st.area.bottom() {
            let (l, h) = self.line(st, i);
            let r = self.lines.range(i);
            let mark = |st: &Stage, a: usize, b: usize, c| {
                let text = String::from_utf8_lossy(&self.lines.text[r.clone()]).into_owned();
                let u = |n: usize| text.get(..n).unwrap_or(&text).encode_utf16().count() as u32;
                let (a, b) = (u(a), u(b));
                let mut boxes = [DWRITE_HIT_TEST_METRICS::default(); 64];
                let mut n = 0;
                if unsafe { l.HitTestTextRange(a, b - a, x, y, Some(&mut boxes), &mut n) }.is_ok() {
                    for b in &boxes[..n as usize] {
                        st.pen.p.fill(rect(b.left, b.top, b.width.max(1.0), b.height), c);
                    }
                }
            };
            if self.finding && !self.field.text.is_empty() {
                let n = self.field.text.len();
                let from = self.found.partition_point(|f| f + n <= r.start);
                for f in self.found[from..].iter().take_while(|f| **f < r.end) {
                    mark(st, f.saturating_sub(r.start), (f + n - r.start).min(r.len()), st.pen.t.mark);
                }
            }
            if let Some(p) = &picked {
                let end = self.lines.starts.get(i + 1).map_or(self.lines.text.len(), |s| *s as usize);
                if p.start < end && p.end > r.start {
                    let (a, b) = (p.start.max(r.start) - r.start, p.end.min(r.end).max(r.start) - r.start);
                    let c = st.pen.t.accent.alpha(0.35);
                    if b > a {
                        mark(st, a, b, c);
                    } else {
                        // An empty line that is picked too
                        st.pen.p.fill(rect(x, y, self.letter, self.row), c);
                    }
                }
            }
            st.pen.p.layout(&l, x, y, st.pen.t.text);
            if gutter > 20.0
                && let Some(n) = self.lines.number(i)
            {
                if self.left > 0.0 {
                    st.pen.p.fill(rect(st.area.x, y, gutter - 6.0, h), st.pen.t.page);
                }
                let r = rect(st.area.x, y, gutter - 16.0, self.row);
                st.pen.p.text(st.pen.g, &n.to_string(), Font::mono(size), r, Align::Right, st.pen.t.muted);
            }
            y += h;
            i += 1;
        }
        st.pen.p.unclip();
        // By lines, because how high all of them are nobody knows before they were set.
        let fits = self.top == 0 && self.off == 0.0 && i == self.lines.len() && y <= st.area.bottom();
        let shown = ((i - self.top) as f32 - 1.0).max(1.0);
        let h = self.height(st, self.top);
        let mut at = (self.top as f32 + self.off / h) * st.area.h / shown;
        let all = (self.lines.len() as f32 + 1.0) * st.area.h / shown;
        if !fits && st.pen.scrollbar("text scroll", st.area, &mut at, all) {
            let line = at * shown / st.area.h;
            self.top = (line as usize).min(self.lines.len() - 1);
            self.off = line.fract() * self.height(st, self.top);
            self.rest = 0.0;
            self.scroll(st, 0.0);
        }
        if self.selecting
            || (st.pen.ui.hot == 0 && st.pen.ui.x > st.area.x + gutter && st.area.has(st.pen.ui.x, st.pen.ui.y))
        {
            st.pen.ui.cursor = Cursor::Text;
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
        let wrap = st.s.yes("wrap");
        let mut tools = vec![
            tool(icons::LEFT, "Previous (Left)", Cmd::Step(-1)),
            tool(icons::RIGHT, "Next (Right)", Cmd::Step(1)),
            Tool::Line,
            tool(icons::SEARCH, "Find (Ctrl+F)", Cmd::Find),
            Tool::Button { icon: icons::WRAP, name: "Break long lines (W)", on: wrap, enabled: true, cmd: Cmd::Wrap },
            Tool::Words {
                text: st.s.text("text-size").to_string(),
                width: 40.0,
                name: "Text size",
                cmd: Cmd::Menu(sizes, Rect::default()),
            },
        ];
        if crate::files::kind_by_name(std::path::Path::new(&self.name))
            .is_some_and(|k| !matches!(k, crate::files::Kind::Text))
        {
            tools.push(tool(icons::PICTURE, "Show it as it is meant", Cmd::AsPicture));
        }
        tools.push(tool(icons::MORE, "More", Cmd::More(Rect::default())));
        st.tools(tools);
    }

    fn press(&mut self, x: f32, y: f32, m: Mods, clicks: u32) {
        self.mouse = (x, y);
        self.rest = 0.0;
        // Without drawing, the place is only known the next time. So it is worked out from what is set.
        let s = self.quick_spot(x, y);
        match clicks {
            2 => self.word(s),
            3 => (self.from, self.to) = ((s.0, 0), (s.0, self.lines.range(s.0).len())),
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
    }

    fn release(&mut self) {
        self.selecting = false;
    }

    fn wheel(&mut self, _x: f32, _y: f32, dx: f32, dy: f32, m: Mods, s: &Settings) -> Option<Cmd> {
        if m.ctrl {
            return Some(Cmd::SetText("text-size".into(), other_size(s, dy > 0.0)));
        }
        let across = if m.shift { dy } else { dx };
        if across != 0.0 && !self.form.2 {
            let most = (self.lines.longest as f32 * self.letter - self.form.0 + 40.0).max(0.0);
            self.left = (self.left - across * 80.0).clamp(0.0, most);
            return None;
        }
        self.rest -= dy * self.row * 4.0;
        None
    }

    fn spot(&self) -> Option<(f64, f64)> {
        // A log that is read at its end stays at its end.
        let end = self.top + (self.area.h / self.row.max(1.0)) as usize + 2 >= self.lines.len();
        Some((if end && self.top > 0 { f64::MAX } else { self.top as f64 }, self.off as f64))
    }

    fn go_to_spot(&mut self, spot: (f64, f64)) {
        (self.top, self.off) = ((spot.0 as usize).min(self.lines.len() - 1), spot.1 as f32);
    }

    fn key(&mut self, key: u16, m: Mods) -> bool {
        let page = self.area.h - 2.0 * self.row;
        match key {
            0x26 => self.rest -= self.row * 2.0,
            0x28 => self.rest += self.row * 2.0,
            0x21 => self.rest -= page,
            0x22 => self.rest += page,
            0x20 => self.rest += if m.shift { -page } else { page },
            0x24 => (self.top, self.off, self.rest) = (0, 0.0, 0.0),
            0x23 => (self.top, self.off, self.rest) = (self.lines.len() - 1, 0.0, 0.0),
            0x41 if m.ctrl => {
                self.from = (0, 0);
                let last = self.lines.len() - 1;
                self.to = (last, self.lines.range(last).len());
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
                let Some(p) = self.picked() else { return false };
                crate::files::copy_text(&String::from_utf8_lossy(&self.lines.text[p]));
                crate::app::post(|a| a.say("Copied"));
            }
            Cmd::Find => {
                self.finding = true;
                if let Some(p) = self.picked().filter(|p| p.len() < 200) {
                    let t = String::from_utf8_lossy(&self.lines.text[p]).into_owned();
                    if !t.contains('\n') {
                        self.field.set(&t);
                        self.find();
                    }
                }
                self.field.anchor = 0;
                self.field.caret = self.field.text.len();
                crate::app::post(|a| a.ui.focus = id("find"));
            }
            Cmd::FindNext(d) if !self.found.is_empty() => {
                self.at = (self.at as i64 + *d as i64).rem_euclid(self.found.len() as i64) as usize;
                self.go_to_found();
            }
            Cmd::Wrap => {
                s.set("wrap", if s.yes("wrap") { "no" } else { "yes" });
            }
            Cmd::Zoom(z) => {
                s.set("text-size", &other_size(s, *z > 1.0));
            }
            Cmd::Fit => {
                s.set("text-size", "14");
            }
            _ => return false,
        }
        true
    }

    fn menu(&self) -> Vec<Item> {
        vec![
            item(icons::SEARCH, "Find...", "Ctrl+F", Cmd::Find),
            item(icons::TABLE, "Show the bytes", "", Cmd::AsBytes),
        ]
    }

    fn facts(&self) -> Vec<(String, String)> {
        let n = self.lines.len() - self.lines.pieces.len();
        vec![
            ("Lines".into(), crate::files::number_words(n as u64)),
            ("Written in".into(), self.lines.encoding.to_string()),
        ]
    }

    fn hides_bar(&self) -> bool {
        false
    }

    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

impl TextView {
    fn quick_spot(&mut self, x: f32, y: f32) -> Spot {
        let mut top = self.area.y + 8.0 - self.off;
        let mut i = self.top;
        while i + 1 < self.lines.len() {
            let h = self.set.get(&i).map_or(self.row, |s| s.height);
            if y < top + h {
                break;
            }
            top += h;
            i += 1;
        }
        let Some(s) = self.set.get(&i) else { return (i, 0) };
        let (mut tail, mut inside, mut m) =
            (Default::default(), Default::default(), DWRITE_HIT_TEST_METRICS::default());
        let gutter = self.area.w - self.form.0 - 20.0;
        unsafe {
            let _ = s.layout.HitTestPoint(
                x - (self.area.x + gutter.floor() - self.left),
                y - top,
                &mut tail,
                &mut inside,
                &mut m,
            );
        }
        let n = m.textPosition as usize + if tail.as_bool() { m.length as usize } else { 0 };
        let text = String::from_utf8_lossy(&self.lines.text[self.lines.range(i)]);
        (i, from_utf16(&text, n).min(self.lines.range(i).len()))
    }
}

pub enum Find {
    Changed,
    Step(i32),
    Close,
}

/// The same small bar at the top right for everything that has words.
pub fn find_bar(st: &mut Stage, field: &mut Field, at: usize, many: usize) -> Option<Find> {
    let w = 340f32.min(st.area.w - 24.0);
    let r = rect(st.area.right() - w - 20.0, st.area.y + 8.0, w, 40.0);
    st.pen.p.round(r, 8.0, st.pen.t.popup);
    st.pen.ui.ground(r, "Find");
    let words = if field.text.is_empty() {
        String::new()
    } else if many == 0 {
        // It is still looking.
        if at == usize::MAX { "..." } else { "None" }.into()
    } else {
        format!("{at} of {many}")
    };
    let mut out = None;
    let f = rect(r.x + 4.0, r.y + 4.0, w - 8.0 - 96.0 - 68.0, 32.0);
    let a = st.pen.field("find", field, f, "Find");
    if a.changed {
        out = Some(Find::Changed);
    } else if a.enter {
        out = Some(Find::Step(if a.back { -1 } else { 1 }));
    }
    st.pen.p.text(st.pen.g, &words, SMALL, rect(f.right() + 4.0, r.y, 60.0, 40.0), Align::Center, st.pen.t.quiet);
    let x = r.right() - 100.0;
    let some = many > 0;
    if st.pen.icon_button("find up", icons::UP, rect(x, r.y + 4.0, 32.0, 32.0), "Previous (Shift+F3)", false, some) {
        out = Some(Find::Step(-1));
    }
    if st.pen.icon_button("find down", icons::DOWN, rect(x + 32.0, r.y + 4.0, 32.0, 32.0), "Next (F3)", false, some) {
        out = Some(Find::Step(1));
    }
    if st.pen.icon_button("find close", icons::CLOSE, rect(x + 64.0, r.y + 4.0, 32.0, 32.0), "Close (Esc)", false, true)
    {
        out = Some(Find::Close);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_and_pieces() {
        let l = Lines::new(b"a\r\n\nbc".to_vec(), "");
        assert_eq!(l.len(), 3);
        assert_eq!((l.range(0), l.range(1), l.range(2)), (0..1, 3..3, 4..6));
        let long = Lines::new([vec![b'x'; 9000], b"\ny".to_vec()].concat(), "");
        assert_eq!(long.len(), 4);
        assert_eq!((long.number(0), long.number(1), long.number(2), long.number(3)), (Some(1), None, None, Some(2)));
        assert_eq!(Lines::new(vec![], "").len(), 1);
        // Never through the middle of a letter.
        let wide = Lines::new("é".repeat(5000).into_bytes(), "");
        assert!((0..wide.len()).all(|i| std::str::from_utf8(&wide.text[wide.range(i)]).is_ok()));
    }

    #[test]
    fn encodings() {
        assert_eq!(read_text(b"\xff\xfea\0b\0".to_vec()).0, b"ab");
        assert_eq!(read_text("plain é".as_bytes().to_vec()).1, "UTF-8");
        assert_eq!(read_text(b"a\0b\0c\0d\0".to_vec()).0, b"abcd");
        assert_ne!(read_text(b"caf\xe9".to_vec()).1, "UTF-8");
    }

    #[test]
    fn finding() {
        assert_eq!(find_all(b"Aa aA b", "aa", 10), [0, 3]);
        assert_eq!(find_all(b"aaa", "", 10), Vec::<usize>::new());
        assert_eq!(find_all(b"a", "ab", 10), Vec::<usize>::new());
    }
}
