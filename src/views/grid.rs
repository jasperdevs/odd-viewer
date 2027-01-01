//! A table. Only the cells you see are looked at, in both directions.

use super::text::{Find, find_bar, other_size};
use crate::gfx::*;
use crate::settings::Settings;
use crate::table::{Sheet, letters};
use crate::ui::*;
use crate::view::*;
use rayon::prelude::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use windows::Win32::Foundation::HWND;

pub struct GridView {
    sheets: Arc<Vec<(String, Sheet)>>,
    now: usize,
    widths: Vec<f32>,
    form: (usize, f32),
    /// In rows, because there can be more of them than points a number can count.
    top: f64,
    rest: f64,
    left: f32,
    rows: f64,
    row: f32,
    head: f32,
    side: f32,
    area: Rect,
    cell: Option<(usize, usize)>,
    to: (usize, usize),
    picking: bool,
    finding: bool,
    field: Field,
    found: Vec<(usize, usize)>,
    at: usize,
    search: Arc<AtomicU64>,
    look: bool,
    /// The column it is sorted by, and whether the largest comes first.
    sort: Option<(usize, bool)>,
    /// Which row of the sheet stands where. Without it they stand as in the file.
    order: Option<Arc<Vec<u32>>>,
    sorting: Arc<AtomicU64>,
    /// The file is text, so it can be changed.
    pub writes: bool,
}

const PAD: f32 = 10.0;
const MOST_SORTED: usize = 3_000_000;

/// What people write as a number, also 1,000 and $5 and 20%.
fn number(cell: &str) -> Option<f64> {
    let s = cell.trim().trim_start_matches(['$', '€', '£']).trim_end_matches('%');
    let n = if s.contains(',') { s.replace(',', "").parse() } else { s.parse::<f64>() };
    n.ok().filter(|n| n.is_finite())
}

/// So that a9 comes before a10: every number in it gets the same length.
fn by_number(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 12);
    let mut rest = s;
    while let Some(a) = rest.find(|c: char| c.is_ascii_digit()) {
        let n = rest[a..].bytes().take_while(|b| b.is_ascii_digit()).count();
        out += &rest[..a];
        out.extend(std::iter::repeat_n('0', 12usize.saturating_sub(n)));
        out += &rest[a..a + n];
        rest = &rest[a + n..];
    }
    out + rest
}

/// The rows in the order of one column. Numbers come before words, and what is empty comes last either way.
fn order_of(s: &Sheet, first: usize, c: usize, down: bool) -> Vec<u32> {
    use std::cmp::Ordering::*;
    enum Key {
        Number(f64),
        Words(String),
        Empty,
    }
    let key = |i: usize| {
        let cell = s.cell(i, c);
        let cell = cell.trim();
        match number(cell) {
            _ if cell.is_empty() => Key::Empty,
            Some(n) => Key::Number(n),
            _ => Key::Words(by_number(&cell.to_lowercase())),
        }
    };
    let all = first..s.height();
    let mut all: Vec<(Key, u32)> = if s.apart() {
        all.into_par_iter().with_min_len(500).map(|i| (key(i), i as u32)).collect()
    } else {
        all.map(|i| (key(i), i as u32)).collect()
    };
    // A sheet from Excel does not say that its first row has the names. It has them when only words are in it.
    let names = first == 0 && all.len() > 1 && {
        let words = s.row(0);
        words.iter().any(|w| !w.is_empty()) && words.iter().all(|w| w.trim().parse::<f64>().is_err())
    };
    all[names as usize..].par_sort_by(|a, b| {
        let by = match (&a.0, &b.0) {
            (Key::Empty, Key::Empty) => Equal,
            (Key::Empty, _) => return Greater,
            (_, Key::Empty) => return Less,
            (Key::Number(a), Key::Number(b)) => a.total_cmp(b),
            (Key::Number(_), _) => Less,
            (_, Key::Number(_)) => Greater,
            (Key::Words(a), Key::Words(b)) => a.cmp(b),
        };
        if down { by.reverse() } else { by }
    });
    all.into_iter().map(|a| a.1).collect()
}

/// Every cell with these words, in the order the rows are seen in. Nothing when nobody needs it any more.
/// After a hundred thousand it ends with the row it is in.
fn look(
    s: &Sheet,
    what: &str,
    real: Option<&(dyn Fn(usize) -> usize + Sync)>,
    wanted: &(dyn Fn() -> bool + Sync),
) -> Option<Vec<(usize, usize)>> {
    const SHARE: usize = 1000;
    const MOST: usize = 100_000;
    let high = s.height();
    let share = |n: usize| {
        let rows = n * SHARE..((n + 1) * SHARE).min(high);
        match real {
            _ if !wanted() => vec![],
            None => s.find(rows, what),
            Some(real) => {
                rows.flat_map(|i| s.find(real(i)..real(i) + 1, what).into_iter().map(move |f| (i, f.1))).collect()
            }
        }
    };
    let (all, mut found) = (high.div_ceil(SHARE), vec![]);
    for from in (0..all).step_by(64) {
        let some = from..(from + 64).min(all);
        let parts: Vec<_> =
            if s.apart() { some.into_par_iter().map(share).collect() } else { some.map(share).collect() };
        if !wanted() {
            return None;
        }
        found.extend(parts.into_iter().flatten());
        if let Some((last, _)) = found.get(MOST).copied() {
            found.truncate(found.partition_point(|f| f.0 <= last));
            break;
        }
    }
    Some(found)
}

impl GridView {
    pub fn new(sheets: Vec<(String, Sheet)>) -> GridView {
        GridView {
            now: sheets.iter().position(|s| s.1.height() > 0).unwrap_or(0),
            sheets: Arc::new(sheets),
            widths: vec![],
            form: (usize::MAX, 0.0),
            top: 0.0,
            rest: 0.0,
            left: 0.0,
            rows: 1.0,
            row: 28.0,
            head: 28.0,
            side: 40.0,
            area: Rect::default(),
            cell: None,
            to: (0, 0),
            picking: false,
            finding: false,
            field: Field::default(),
            found: vec![],
            at: 0,
            search: Default::default(),
            look: false,
            sort: None,
            order: None,
            sorting: Default::default(),
            writes: false,
        }
    }

    fn sheet(&self) -> &Sheet {
        &self.sheets[self.now].1
    }

    fn first(&self) -> usize {
        self.sheet().has_head() as usize
    }

    /// The row of the sheet that is seen at this place.
    fn real(&self, i: usize) -> usize {
        match &self.order {
            Some(o) if i >= self.first() => o.get(i - self.first()).map_or(i, |r| *r as usize),
            _ => i,
        }
    }

    /// The smallest first, then the largest first, then as in the file.
    fn sort_by(&mut self, c: usize) {
        let next = match self.sort {
            Some((b, false)) if b == c => Some((c, true)),
            Some((b, true)) if b == c => None,
            _ => Some((c, false)),
        };
        if next.is_some() && self.many() > MOST_SORTED {
            return crate::app::post(|a| a.say("This table is too long to sort"));
        }
        let turn = self.sorting.fetch_add(1, Ordering::SeqCst) + 1;
        let Some((c, down)) = next else {
            (self.sort, self.order) = (None, None);
            return self.sorted();
        };
        let (sheets, now, first) = (self.sheets.clone(), self.now, self.first());
        std::thread::spawn(move || {
            let order = Arc::new(order_of(&sheets[now].1, first, c, down));
            crate::app::post(move |a| {
                if let Some(g) = a.view.as_mut().and_then(|v| v.as_any().downcast_mut::<GridView>())
                    && g.sorting.load(Ordering::SeqCst) == turn
                    && g.now == now
                {
                    (g.sort, g.order) = (Some((c, down)), Some(order));
                    g.sorted();
                }
            });
        });
    }

    fn sorted(&mut self) {
        (self.cell, self.top, self.rest) = (None, 0.0, 0.0);
        if self.finding {
            self.find();
        }
    }

    fn many(&self) -> usize {
        self.sheet().height().saturating_sub(self.first())
    }

    fn most(&self) -> f64 {
        (self.many() as f64 + 2.5 - self.rows).max(0.0)
    }

    fn at(&self, x: f32, y: f32) -> Option<(usize, usize)> {
        let r = self.top + ((y - self.area.y - self.head) / self.row) as f64;
        if y < self.area.y + self.head || r < 0.0 || r as usize >= self.many() {
            return None;
        }
        let mut cx = self.area.x + self.side - self.left;
        for (c, w) in self.widths.iter().enumerate() {
            cx += w;
            if x < cx {
                return Some((r as usize + self.first(), c));
            }
        }
        None
    }

    fn picked(&self) -> Option<(std::ops::RangeInclusive<usize>, std::ops::RangeInclusive<usize>)> {
        let a = self.cell?;
        let b = self.to;
        Some((a.0.min(b.0)..=a.0.max(b.0), a.1.min(b.1)..=a.1.max(b.1)))
    }

    fn find(&mut self) {
        self.found.clear();
        let what = self.field.text.to_lowercase();
        let turn = self.search.fetch_add(1, Ordering::SeqCst) + 1;
        if what.is_empty() {
            return;
        }
        // A large table takes a while. It is looked through beside, and the newest search is the only one that counts.
        let (sheets, now, search) = (self.sheets.clone(), self.now, self.search.clone());
        let (order, first) = (self.order.clone(), self.first());
        std::thread::spawn(move || {
            let s = &sheets[now].1;
            let real = |i: usize| order.as_ref().filter(|_| i >= first).map_or(i, |o| o[i - first] as usize);
            let Some(found) =
                look(s, &what, order.is_some().then_some(&real), &|| search.load(Ordering::SeqCst) == turn)
            else {
                return;
            };
            crate::app::post(move |a| {
                if let Some(g) = a.view.as_mut().and_then(|v| v.as_any().downcast_mut::<GridView>())
                    && g.search.load(Ordering::SeqCst) == turn
                {
                    g.found = found;
                    let from = g.top as usize;
                    g.at = g.found.partition_point(|f| f.0 < from).min(g.found.len().saturating_sub(1));
                    g.go_to_found();
                }
            });
        });
    }

    fn go_to_found(&mut self) {
        if let Some(f) = self.found.get(self.at) {
            (self.cell, self.to, self.look) = (Some(*f), *f, true);
        }
    }

    fn bring_in(&mut self) {
        let (r, c) = self.to;
        let r = r.saturating_sub(self.first()) as f64;
        let whole = self.rows - 2.5;
        if r < self.top {
            self.top = r;
        } else if r > self.top + whole - 1.0 {
            self.top = (r - whole + 1.0).max(0.0);
        }
        self.rest = 0.0;
        let x: f32 = self.widths[..c.min(self.widths.len())].iter().sum();
        let w = self.widths.get(c).copied().unwrap_or(0.0);
        let room = self.area.w - self.side - 20.0;
        self.left = self.left.min(x).max((x + w - room).min(x)).max(0.0);
    }
}

impl View for GridView {
    fn paint(&mut self, st: &mut Stage) {
        self.area = st.area;
        let a = st.area;
        let z = st.s.number("text-size") / 14.0;
        let font = Font { size: 14.0 * z, ..TEXT };
        let small = Font { size: 12.0 * z, ..TEXT };
        if self.form != (self.now, z) {
            // What the first rows and the last few need says how wide the columns are.
            let n = self.sheet().width().min(16384);
            let mut w = vec![40.0 * z; n];
            let high = self.sheet().height();
            for i in (0..high.min(120)).chain(high.saturating_sub(4).max(120)..high) {
                for (c, cell) in self.sheet().row(i).iter().enumerate().take(n.min(200)) {
                    let long = cell.lines().next().unwrap_or("");
                    let long: String = long.chars().take(80).collect();
                    w[c] = w[c].max((st.pen.g.width(&long, font) + 2.0 * PAD + 2.0).min(340.0 * z));
                }
            }
            self.widths = w;
            self.form = (self.now, z);
            self.row = (28.0 * z).round();
            self.head = self.row;
            self.side = (st.pen.g.width(&self.sheet().height().to_string(), small) + 24.0).max(40.0).round();
        }
        self.rows = ((a.h - self.head) / self.row) as f64;
        if std::mem::take(&mut self.look) {
            self.bring_in();
        }
        let by = if st.pen.ui.glide { self.rest * (1.0 - (-st.pen.ui.dt as f64 * 38.0).exp()) } else { self.rest };
        let by = if self.rest.abs() < 0.03 { self.rest } else { by };
        self.rest -= by;
        let want = self.top + by;
        self.top = want.clamp(0.0, self.most());
        if self.top != want {
            self.rest = 0.0;
        }
        st.pen.ui.again |= self.rest != 0.0;
        let all: f32 = self.widths.iter().sum();
        self.left = self.left.clamp(0.0, (all + self.side + 20.0 - a.w).max(0.0));
        if self.many() == 0 && self.first() == 0 {
            st.say("", "This sheet is empty.");
        }
        let t = st.pen.t;
        let x0 = a.x + self.side - self.left;
        // The columns you see
        let mut shown = vec![];
        let mut x = x0;
        for (c, w) in self.widths.iter().enumerate() {
            if x + w > a.x + self.side && x < a.right() {
                shown.push((c, x, *w));
            }
            x += w;
            if x > a.right() {
                break;
            }
        }
        let picked = self.picked();
        let first = self.first();
        st.pen.p.clip(rect(a.x, a.y + self.head, a.w, a.h - self.head));
        let from = self.top as usize;
        let mut y = (a.y + self.head - (self.top.fract() as f32) * self.row).round();
        for i in from + first..self.sheet().height() {
            if y > a.bottom() {
                break;
            }
            let real = self.real(i);
            let row = self.sheet().row(real);
            if (i - first) % 2 == 1 {
                st.pen.p.fill(
                    rect(a.x + self.side, y, (all - self.left).min(a.w - self.side), self.row),
                    t.control.alpha(0.6),
                );
            }
            for (c, x, w) in &shown {
                let r = rect(*x, y, *w, self.row);
                if let Some((rs, cs)) = &picked
                    && rs.contains(&i)
                    && cs.contains(c)
                {
                    st.pen.p.fill(r, t.accent.alpha(0.3));
                }
                let Some(cell) = row.get(*c).filter(|s| !s.is_empty()) else { continue };
                if self.finding && self.found.binary_search(&(i, *c)).is_ok() {
                    st.pen.p.fill(r, t.mark);
                }
                let number = self.sheet().is_number(real, *c).unwrap_or_else(|| number(cell).is_some());
                let line: String = cell.lines().next().unwrap_or("").chars().take(200).collect();
                let align = if number { Align::Right } else { Align::Left };
                st.pen.p.text(st.pen.g, &line, font, r.inset2(PAD, 0.0), align, t.text);
            }
            st.pen.p.fill(rect(a.x, y, self.side, self.row), t.page);
            let n = (real + 1 - first).to_string();
            st.pen.p.text(st.pen.g, &n, small, rect(a.x, y, self.side - 12.0, self.row), Align::Right, t.muted);
            y += self.row;
        }
        st.pen.p.unclip();
        // The names of the columns stay.
        st.pen.p.fill(rect(a.x, a.y, a.w, self.head), t.page);
        st.pen.p.clip(rect(a.x + self.side, a.y, a.w - self.side, self.head));
        let mut clicked = None;
        let names = if first == 1 && self.sheet().height() > 0 { self.sheet().row(0) } else { vec![] };
        for (c, x, w) in &shown {
            let whole = rect(*x, a.y, *w, self.head);
            let key = id(("column", *c));
            let name = names.get(*c).cloned().unwrap_or_else(|| letters(*c));
            st.pen.ui.add(key, whole, Role::Button, &format!("Sort by {name}"));
            if st.pen.ui.hot == key {
                st.pen.p.round(whole.inset2(1.0, 2.0), 4.0, t.hover);
            }
            st.pen.ring(key, whole.inset(3.0), 4.0);
            if st.pen.ui.was_clicked(key) {
                clicked = Some(*c);
            }
            let mut r = whole.inset2(PAD, 0.0);
            if let Some((_, down)) = self.sort.filter(|s| s.0 == *c) {
                let icon = if down { icons::DOWN } else { icons::UP };
                st.pen.p.icon(st.pen.g, icon, 9.0, rect(whole.right() - 18.0, a.y, 14.0, self.head), t.text);
                r.w -= 10.0;
            }
            match names.get(*c) {
                Some(n) => st.pen.p.text(
                    st.pen.g,
                    n.lines().next().unwrap_or(""),
                    Font { weight: 600, ..font },
                    r,
                    Align::Left,
                    t.text,
                ),
                None => st.pen.p.text(st.pen.g, &letters(*c), small, r, Align::Left, t.quiet),
            }
        }
        st.pen.p.unclip();
        if let Some(c) = clicked {
            self.sort_by(c);
        }
        st.pen.p.fill(rect(a.x, a.y + self.head - 1.0, a.w, 1.0), t.line.alpha(1.6));

        let page = rect(a.x, a.y + self.head, a.w, a.h - self.head);
        let unit = page.h as f64 / self.rows.max(1.0);
        let mut at = (self.top * unit) as f32;
        if st.pen.scrollbar("grid scroll", page, &mut at, ((self.most() + self.rows) * unit) as f32) {
            (self.top, self.rest) = ((at as f64 / unit).clamp(0.0, self.most()), 0.0);
        }
        if self.finding {
            let many = self.found.len();
            match find_bar(st, &mut self.field, if many == 0 { 0 } else { self.at + 1 }, many) {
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
        let mut tools = vec![
            tool(icons::LEFT, "Previous (Page up)", Cmd::Step(-1)),
            tool(icons::RIGHT, "Next (Page down)", Cmd::Step(1)),
            Tool::Line,
        ];
        if self.writes {
            tools.push(Tool::Words { text: "Edit".into(), width: 44.0, name: "Write in it (E)", cmd: Cmd::Edit });
        }
        tools.push(tool(icons::SEARCH, "Find (Ctrl+F)", Cmd::Find));
        if self.sheets.len() > 1 {
            let items = self
                .sheets
                .iter()
                .enumerate()
                .map(|(i, s)| Item { on: i == self.now, ..item(' ', &s.0, "", Cmd::Sheet(i)) });
            let text: String = self.sheets[self.now].0.chars().take(24).collect();
            let width = st.pen.g.width(&text, SMALL) + 24.0;
            tools.push(Tool::Words { text, width, name: "Sheet", cmd: Cmd::Menu(items.collect(), Rect::default()) });
        }
        tools.push(tool(icons::MORE, "More", Cmd::More(Rect::default())));
        st.tools(tools);
    }

    fn press(&mut self, x: f32, y: f32, m: Mods, _clicks: u32) {
        self.rest = 0.0;
        match self.at(x, y) {
            Some(c) => {
                if !m.shift || self.cell.is_none() {
                    self.cell = Some(c);
                }
                self.to = c;
                self.picking = true;
            }
            None => self.cell = None,
        }
    }

    fn drag(&mut self, x: f32, y: f32) {
        if self.picking
            && let Some(c) = self.at(x, y)
        {
            self.to = c;
            self.look = true;
        }
    }

    fn release(&mut self) {
        self.picking = false;
    }

    fn wheel(&mut self, _x: f32, _y: f32, dx: f32, dy: f32, m: Mods, s: &Settings) -> Option<Cmd> {
        if m.ctrl {
            return Some(Cmd::SetText("text-size".into(), other_size(s, dy > 0.0)));
        }
        if m.shift || dx != 0.0 {
            self.left -= if m.shift { dy } else { dx } * 90.0;
        } else {
            self.rest -= dy as f64 * 3.0;
        }
        None
    }

    fn spot(&self) -> Option<(f64, f64)> {
        Some((self.top, self.left as f64))
    }

    fn go_to_spot(&mut self, spot: (f64, f64)) {
        (self.top, self.left) = (spot.0, spot.1 as f32);
    }

    fn key(&mut self, key: u16, m: Mods) -> bool {
        let last = (self.sheet().height().saturating_sub(1), self.widths.len().saturating_sub(1));
        if self.cell.is_none() {
            // Without a chosen cell the arrows only move the page, and left and right go to the next file.
            match key {
                0x26 => self.rest -= 2.0,
                0x28 => self.rest += 2.0,
                0x24 => (self.top, self.rest, self.left) = (0.0, 0.0, 0.0),
                0x23 => (self.top, self.rest) = (self.most(), 0.0),
                0x20 => self.rest += self.rows - 2.0,
                0x41 if m.ctrl => (self.cell, self.to) = (Some((self.first(), 0)), last),
                0x1b if self.finding => self.finding = false,
                _ => return false,
            }
            return true;
        }
        let (r, c) = self.to;
        let to = match key {
            0x26 => (r.saturating_sub(1).max(self.first()), c),
            0x28 | 0x0d => ((r + 1).min(last.0), c),
            0x25 => (r, c.saturating_sub(1)),
            0x27 => (r, (c + 1).min(last.1)),
            0x24 => (if m.ctrl { self.first() } else { r }, 0),
            0x23 => (if m.ctrl { last.0 } else { r }, last.1),
            0x41 if m.ctrl => {
                (self.cell, self.to) = (Some((self.first(), 0)), last);
                return true;
            }
            0x1b if self.finding => {
                self.finding = false;
                return true;
            }
            0x1b => {
                self.cell = None;
                return true;
            }
            _ => return false,
        };
        if !m.shift {
            self.cell = Some(to);
        }
        (self.to, self.look) = (to, true);
        true
    }

    fn cmd(&mut self, c: &Cmd, _hwnd: HWND, s: &mut Settings) -> bool {
        match c {
            Cmd::Copy => {
                let Some((rows, cols)) = self.picked() else { return false };
                let mut out = String::new();
                for i in rows {
                    let row = self.sheet().row(self.real(i));
                    let part: Vec<&str> = cols.clone().map(|c| row.get(c).map_or("", |s| s.as_str())).collect();
                    out += &part.join("\t");
                    out += "\r\n";
                    if out.len() > 100 << 20 {
                        break;
                    }
                }
                crate::files::copy_text(out.trim_end_matches("\r\n"));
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
            Cmd::Sheet(i) if *i < self.sheets.len() => {
                self.now = *i;
                (self.top, self.rest, self.left, self.cell) = (0.0, 0.0, 0.0, None);
                self.found.clear();
                (self.sort, self.order) = (None, None);
                self.sorting.fetch_add(1, Ordering::SeqCst);
            }
            Cmd::Zoom(z) => drop(s.set("text-size", &other_size(s, *z > 1.0))),
            Cmd::Fit => drop(s.set("text-size", "14")),
            _ => return false,
        }
        true
    }

    fn menu(&self) -> Vec<Item> {
        let mut m = vec![item(icons::SEARCH, "Find...", "Ctrl+F", Cmd::Find)];
        if matches!(self.sheet(), Sheet::Rows { .. }) {
            if self.writes {
                m.insert(0, item(icons::EDIT, "Edit", "E", Cmd::Edit));
            }
            m.push(item(icons::CODE, "Show it as text", "", Cmd::AsText));
        }
        m
    }

    fn facts(&self) -> Vec<(String, String)> {
        let n = crate::files::number_words;
        vec![("Rows".into(), n(self.many() as u64)), ("Columns".into(), n(self.sheet().width() as u64))]
    }

    fn hides_bar(&self) -> bool {
        false
    }

    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

unsafe impl Send for GridView {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_as_if_every_row_was_read() {
        let text: String = (0..150_000).map(|i| format!("{i},a{},b\n", i % 7)).collect();
        let s = Sheet::from_text(text.into_bytes(), false);
        let order: Vec<u32> = (0..s.height() as u32 - 1).rev().map(|i| i + 1).collect();
        let real = |i: usize| if i >= 1 { order[i - 1] as usize } else { i };
        for what in ["a", "77", "a3", "nothing"] {
            for real in [None, Some(&real as &(dyn Fn(usize) -> usize + Sync))] {
                let mut slow = vec![];
                for i in 0..s.height() {
                    let row = s.row(real.map_or(i, |r| r(i)));
                    slow.extend(
                        row.iter().enumerate().filter(|(_, c)| c.to_lowercase().contains(what)).map(|(c, _)| (i, c)),
                    );
                    if slow.len() > 100_000 {
                        break;
                    }
                }
                assert!(look(&s, what, real, &|| true).unwrap() == slow, "{what}");
            }
        }
        assert!(look(&s, "a", None, &|| false).is_none());
    }

    #[test]
    fn sorts_numbers_as_numbers() {
        let s = Sheet::from_text(b"a,b\n10,x\n9,\n,b\n\"1,000\",a\nword,a10\nword,a9\n".to_vec(), false);
        assert_eq!(order_of(&s, 1, 0, false), [2, 1, 4, 5, 6, 3]);
        assert_eq!(order_of(&s, 1, 0, true), [5, 6, 4, 1, 2, 3]);
        assert_eq!(order_of(&s, 1, 1, false), [4, 6, 5, 3, 1, 2]);
        let words = |s: &str| {
            let (mut out, mut digits) = (String::new(), String::new());
            for c in s.chars().map(Some).chain([None]) {
                match c {
                    Some(d) if d.is_ascii_digit() => digits.push(d),
                    _ => {
                        if !digits.is_empty() {
                            out += &format!("{digits:0>12}");
                            digits.clear();
                        }
                        out.extend(c);
                    }
                }
            }
            out
        };
        for s in ["", "a9", "10", "é1é22", "1234567890123x0", "a 1.5"] {
            assert_eq!(by_number(s), words(s));
        }
        // The names stay at the top.
        assert_eq!(order_of(&s, 0, 0, true)[0], 0);
    }
}
