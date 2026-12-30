//! Pages of a PDF, one below the other. They come in squares, sharp at every size.

use super::text::{Find, find_bar};
use crate::gfx::*;
use crate::pdf::{Pdf, Place, Spot, TILE, Tile, To, Trouble, Words};
use crate::settings::Settings;
use crate::ui::*;
use crate::view::*;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;

const GAP: f64 = 12.0;
/// As many squares as are kept. Each needs one megabyte.
const KEPT: usize = 160;

#[derive(Clone, Copy, PartialEq)]
enum Fit {
    Width,
    Page,
    Free,
}

pub struct PdfView {
    path: PathBuf,
    pdf: Option<Pdf>,
    /// Asks for the word that opens it.
    lock: Field,
    wrong: bool,
    trying: bool,
    focused: bool,
    turn: u8,
    fit: Fit,
    /// Where to stand once it is known how large the pages are.
    come_back: Option<f64>,
    zoom: f32,
    /// From the top of the first page, and from the middle, in units of the window.
    y: f64,
    x: f32,
    rest: f64,
    area: Rect,
    tops: Vec<f64>,
    laid: (f32, u8),
    tiles: HashMap<Tile, (ID2D1Bitmap1, u64)>,
    count: u64,
    words: HashMap<usize, Words>,
    from: Spot,
    to: Spot,
    selecting: bool,
    holding: Option<(f32, f32)>,
    mouse: (f32, f32),
    over: Option<To>,
    finding: bool,
    field: Field,
    at: usize,
    asked_for: usize,
    asking: bool,
    number: Field,
}

unsafe impl Send for PdfView {}

fn turned(p: Place, (w, h): (f32, f32), turn: u8) -> Place {
    match turn {
        1 => Place { x: h - p.y - p.h, y: p.x, w: p.h, h: p.w },
        2 => Place { x: w - p.x - p.w, y: h - p.y - p.h, w: p.w, h: p.h },
        3 => Place { x: p.y, y: w - p.x - p.w, w: p.h, h: p.w },
        _ => p,
    }
}

fn secret() -> Field {
    let mut f = Field::default();
    f.secret = true;
    f
}

/// Letters side by side become one stripe.
fn stripes(places: &[Place]) -> Vec<Place> {
    let mut out: Vec<Place> = vec![];
    for p in places.iter().filter(|p| p.w > 0.0 && p.h > 0.0) {
        match out.last_mut() {
            Some(l)
                if (l.y + l.h / 2.0 - p.y - p.h / 2.0).abs() < l.h.max(p.h) * 0.4
                    && p.x >= l.x - 1.0
                    && p.x < l.x + l.w + p.h * 2.0 =>
            {
                let (r, b) = ((l.x + l.w).max(p.x + p.w), (l.y + l.h).max(p.y + p.h));
                l.y = l.y.min(p.y);
                (l.w, l.h) = (r - l.x, b - l.y);
            }
            _ => out.push(*p),
        }
    }
    out
}

impl PdfView {
    pub fn new(path: &Path, password: Option<&str>) -> Result<PdfView, String> {
        let pdf = match Pdf::open(path, password) {
            Ok(p) => Some(p),
            Err(Trouble::Locked) => None,
            Err(Trouble::Other(why)) => return Err(why),
        };
        Ok(PdfView {
            path: path.to_owned(),
            pdf,
            lock: secret(),
            wrong: password.is_some(),
            trying: false,
            focused: false,
            come_back: None,
            turn: 0,
            fit: Fit::Width,
            zoom: 1.0,
            y: 0.0,
            x: 0.0,
            rest: 0.0,
            area: Rect::default(),
            tops: vec![],
            laid: (0.0, 0),
            tiles: HashMap::new(),
            count: 0,
            words: HashMap::new(),
            from: (0, 0),
            to: (0, 0),
            selecting: false,
            holding: None,
            mouse: (0.0, 0.0),
            over: None,
            finding: false,
            field: Field::default(),
            at: 0,
            asked_for: 0,
            asking: false,
            number: Field::default(),
        })
    }

    fn size(&self, i: usize) -> (f32, f32) {
        let s = self.pdf.as_ref().map_or((1.0, 1.0), |p| p.sizes[i]);
        if self.turn % 2 == 1 { (s.1, s.0) } else { s }
    }

    fn many(&self) -> usize {
        self.pdf.as_ref().map_or(0, |p| p.sizes.len())
    }

    fn lay(&mut self) {
        if self.laid == (self.zoom, self.turn) && !self.tops.is_empty() {
            return;
        }
        self.laid = (self.zoom, self.turn);
        let mut y = GAP;
        self.tops.clear();
        for i in 0..self.many() {
            self.tops.push(y);
            y += self.size(i).1 as f64 * self.zoom as f64 + GAP;
        }
        self.tops.push(y);
    }

    /// The page at this height, and how far into it, as a part of it.
    fn anchor(&self, y: f64) -> (usize, f64) {
        let i = self.tops.partition_point(|t| *t <= y).clamp(1, self.many().max(1)) - 1;
        (i, (y - self.tops[i]) / (self.size(i).1 as f64 * self.zoom as f64))
    }

    fn zoom_to(&mut self, z: f32, x: f32, y: f32) {
        if self.tops.is_empty() {
            return;
        }
        let z = z.clamp(0.1, 16.0);
        let dy = (y - self.area.y) as f64;
        let (i, part) = self.anchor(self.y + dy);
        let dx = x - self.area.x - self.area.w / 2.0;
        self.x = (self.x + dx) * z / self.zoom - dx;
        self.zoom = z;
        self.lay();
        self.y = self.tops[i] + part * self.size(i).1 as f64 * z as f64 - dy;
        self.rest = 0.0;
    }

    fn wanted_zoom(&self) -> Option<f32> {
        let most = (0..self.many()).map(|i| self.size(i).0).fold(1.0, f32::max);
        let now = if self.tops.is_empty() { 0 } else { self.now() };
        let wide = (self.area.w - 40.0) / most;
        match self.fit {
            // Not so large that a line of text is as wide as the screen.
            Fit::Width => Some(wide.min(1.5)),
            Fit::Page => {
                let s = self.size(now);
                Some(((self.area.w - 24.0) / s.0).min((self.area.h - 24.0) / s.1))
            }
            Fit::Free => None,
        }
        .map(|z| z.clamp(0.1, 16.0))
    }

    /// The page you are looking at: the one in the upper third.
    fn now(&self) -> usize {
        self.anchor(self.y + self.area.h as f64 / 3.0).0
    }

    fn page_rect(&self, i: usize) -> Rect {
        let s = self.size(i);
        let w = s.0 * self.zoom;
        let x = self.area.x + (self.area.w - w) / 2.0 - self.x;
        rect(x, self.area.y + (self.tops[i] - self.y) as f32, w, s.1 * self.zoom)
    }

    fn place_rect(&self, i: usize, p: Place) -> Rect {
        let r = self.page_rect(i);
        let p = turned(p, self.pdf.as_ref().unwrap().sizes[i], self.turn);
        rect(r.x + p.x * self.zoom, r.y + p.y * self.zoom, p.w * self.zoom, p.h * self.zoom)
    }

    /// The letter nearest to the mouse. True when it is right over it.
    fn spot(&self, x: f32, y: f32) -> (Spot, bool) {
        if self.tops.is_empty() {
            return ((0, 0), false);
        }
        let (i, _) = self.anchor(self.y + (y - self.area.y) as f64);
        let Some(w) = self.words.get(&i) else { return ((i, 0), false) };
        let mut best = (f32::MAX, 0, false);
        for (n, p) in w.places.iter().enumerate().filter(|p| p.1.w > 0.0) {
            let r = self.place_rect(i, *p);
            let dx = (r.x - x).max(x - r.right()).max(0.0);
            let dy = (r.y - y).max(y - r.bottom()).max(0.0);
            // A line above or below counts more than the end of this one.
            let far = dx + dy * 8.0;
            if far < best.0 {
                best = (far, n + (x > r.x + r.w / 2.0) as usize, far == 0.0);
            }
        }
        ((i, best.1), best.2)
    }

    fn picked(&self) -> Option<(Spot, Spot)> {
        let (a, b) = (self.from.min(self.to), self.from.max(self.to));
        (a != b).then_some((a, b))
    }

    fn go(&mut self, page: usize, y: f32) {
        if !self.tops.is_empty() {
            let i = page.min(self.many() - 1);
            self.y = self.tops[i] - GAP + (y * self.zoom) as f64;
            self.rest = 0.0;
        }
    }

    fn go_to_found(&mut self) {
        let Some(p) = &self.pdf else { return };
        let Some((i, n, long)) = p.done().found.get(self.at).copied() else { return };
        (self.from, self.to) = ((i, n), (i, n + long));
        let place = self.words.get(&i).and_then(|w| w.places.get(n)).copied();
        match place {
            Some(p) => {
                let r = self.place_rect(i, p);
                if r.y < self.area.y + 60.0 || r.bottom() > self.area.bottom() - 80.0 {
                    self.y += (r.y - self.area.y - self.area.h / 3.0) as f64;
                    self.rest = 0.0;
                }
                self.asked_for = usize::MAX;
            }
            // First the page has to be read. Then we come here again.
            None => {
                self.go(i, 0.0);
                self.asked_for = i;
            }
        }
    }

    fn locked(&mut self, st: &mut Stage) {
        let a = st.area;
        let t = st.pen.t;
        let w = 320f32.min(a.w - 32.0);
        let x = (a.x + (a.w - w) / 2.0).round();
        let y = (a.y + a.h * 0.36).round();
        st.pen.p.text(st.pen.g, "This file is locked", SUBTITLE, rect(a.x, y, a.w, 28.0), Align::Center, t.text);
        let words = if self.wrong { "That is not the password. Try again." } else { "Type its password to open it." };
        st.pen.p.text(st.pen.g, words, TEXT, rect(a.x, y + 32.0, a.w, 20.0), Align::Center, t.quiet);
        let f = rect(x, y + 68.0, w - 104.0, 32.0);
        if !self.trying && !self.focused {
            self.focused = true;
            st.pen.ui.focus = id("password");
            st.pen.ui.again = true;
        }
        let enter = st.pen.field("password", &mut self.lock, f, "Password").enter;
        let press = st.pen.button("unlock", "Open", rect(f.right() + 8.0, f.y, 96.0, 32.0), true);
        if (enter || press) && !self.trying && !self.lock.text.is_empty() {
            self.trying = true;
            let (path, word) = (self.path.clone(), self.lock.text.clone());
            std::thread::spawn(move || {
                let new = PdfView::new(&path, Some(&word));
                crate::app::post(move |a| {
                    let v = a.view.as_mut().and_then(|v| v.as_any().downcast_mut::<PdfView>());
                    if let Some(v) = v.filter(|v| v.path == path) {
                        v.trying = false;
                        match new {
                            Ok(n) => {
                                let done = n.pdf.is_some();
                                *v = n;
                                if done {
                                    a.ui.focus = 0;
                                }
                            }
                            Err(why) => a.say(&why),
                        }
                    }
                });
            });
        }
    }

    fn draw_pages(&mut self, st: &mut Stage) {
        let Some(pdf) = &self.pdf else { return };
        self.count += 1;
        let scale = st.scale;
        // What has come in since
        let (tiles, words) = {
            let mut d = pdf.done();
            let n = d.tiles.len().min(12);
            (d.tiles.drain(..n).collect::<Vec<_>>(), std::mem::take(&mut d.words))
        };
        st.pen.ui.again |= tiles.len() == 12;
        self.words.extend(words);
        for (t, p) in tiles {
            let props = pixel_props(D2D1_ALPHA_MODE_IGNORE, D2D1_BITMAP_OPTIONS_NONE);
            let size = D2D_SIZE_U { width: p.w, height: p.h };
            if let Ok(b) = unsafe { st.pen.p.dc.CreateBitmap(size, Some(p.data.as_ptr() as *const _), p.w * 4, &props) }
            {
                self.tiles.insert(t, (b, self.count));
            }
        }
        let a = st.area;
        let first = self.anchor(self.y).0;
        let last = self.anchor(self.y + a.h as f64).0;
        let (mut want, mut later, mut read) = (vec![], vec![], vec![]);
        let whole = |i: usize, z: f32| {
            let s = pdf.sizes[i];
            (((s.0 * z).round() as u32).max(1), ((s.1 * z).round() as u32).max(1))
        };
        // A small one of each page, so that there is always something while the sharp one is made.
        let small = |i: usize| {
            let s = pdf.sizes[i];
            let (w, h) = whole(i, (400.0 / s.0.max(s.1)).min(1.0));
            Tile { page: i, w, h, turn: self.turn, x: 0, y: 0 }
        };
        let mut used = HashSet::new();
        for i in first.saturating_sub(1)..=(last + 1).min(self.many() - 1) {
            let near = i < first || i > last;
            if !near && !self.words.contains_key(&i) {
                read.push(i);
            }
            let r = self.page_rect(i);
            // On whole points of the screen, or the letters would be soft.
            let (px, py) = ((r.x * scale).round(), (r.y * scale).round());
            let (w, h) = whole(i, self.zoom * scale);
            let page = Tile { page: i, w, h, turn: self.turn, x: 0, y: 0 };
            let (pw, ph) = page.page_size();
            let on = rect(px / scale, py / scale, pw as f32 / scale, ph as f32 / scale);
            if !near {
                st.pen.p.fill(on, crate::theme::WHITE);
            }
            let s = small(i);
            let direct = pw <= TILE && ph <= TILE;
            match self.tiles.get_mut(&s) {
                Some((b, n)) => {
                    *n = self.count;
                    if !near && !direct {
                        unsafe {
                            st.pen.p.dc.DrawBitmap(
                                &*b,
                                Some(&on.d2d()),
                                1.0,
                                D2D1_INTERPOLATION_MODE_LINEAR,
                                None,
                                None,
                            );
                        }
                    }
                }
                None if near => later.push(s),
                None if !direct => want.insert(0, s),
                None => {}
            }
            // The squares that can be seen, and one more in the way you go.
            let ahead = 200.0 * scale;
            let y0 = ((a.y * scale - py - ahead) / TILE as f32).floor().max(0.0) as u32;
            let y1 = (((a.bottom() * scale - py + ahead) / TILE as f32).ceil().max(0.0) as u32).min(ph.div_ceil(TILE));
            let x0 = ((a.x * scale - px) / TILE as f32).floor().max(0.0) as u32;
            let x1 = (((a.right() * scale - px) / TILE as f32).ceil().max(0.0) as u32).min(pw.div_ceil(TILE));
            for y in y0..y1 {
                for x in x0..x1 {
                    let t = Tile { x, y, ..page };
                    used.insert(t);
                    let Some((b, n)) = self.tiles.get_mut(&t) else {
                        if near {
                            later.push(t)
                        } else {
                            want.push(t)
                        }
                        continue;
                    };
                    *n = self.count;
                    let (tw, th) = t.size();
                    let r = rect(
                        (px + (x * TILE) as f32) / scale,
                        (py + (y * TILE) as f32) / scale,
                        tw as f32 / scale,
                        th as f32 / scale,
                    );
                    unsafe {
                        st.pen.p.dc.DrawBitmap(
                            &*b,
                            Some(&r.d2d()),
                            1.0,
                            D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                            None,
                            None,
                        );
                    }
                }
            }
        }
        want.extend(later);
        want.dedup();
        pdf.want(want, read);
        if self.tiles.len() > KEPT.max(used.len() + 40) {
            let mut ages: Vec<u64> = self.tiles.values().map(|t| t.1).collect();
            ages.sort_unstable();
            let old = ages[ages.len() / 4];
            let now = self.count;
            self.tiles.retain(|_, t| t.1 > old || t.1 == now);
        }
        // Marks: what is found, and what is chosen
        let picked = self.picked();
        for i in first..=last {
            let Some(w) = self.words.get(&i) else { continue };
            let mark = |a: usize, b: usize, c| {
                for s in stripes(&w.places[a.min(w.places.len())..b.min(w.places.len()).max(a.min(w.places.len()))]) {
                    st.pen.p.fill(self.place_rect(i, s), c);
                }
            };
            if self.finding && !self.field.text.is_empty() {
                let d = pdf.done();
                let from = d.found.partition_point(|f| f.0 < i);
                for f in d.found[from..].iter().take_while(|f| f.0 == i) {
                    mark(f.1, f.1 + f.2, crate::theme::rgb(0xffc800).alpha(0.4));
                }
            }
            if let Some((a, b)) = picked
                && a.0 <= i
                && b.0 >= i
            {
                let start = if a.0 == i { a.1 } else { 0 };
                let end = if b.0 == i { b.1 } else { usize::MAX };
                mark(start, end, st.pen.t.accent.alpha(0.35));
            }
        }
    }
}

impl View for PdfView {
    fn paint(&mut self, st: &mut Stage) {
        self.area = st.area;
        if self.pdf.is_none() {
            return self.locked(st);
        }
        if let Some(z) = self.wanted_zoom()
            && (z != self.zoom || self.tops.is_empty())
        {
            let first = self.tops.is_empty();
            self.lay();
            let (i, part) = self.anchor(self.y);
            self.zoom = z;
            self.lay();
            self.x = 0.0;
            self.y = if first { 0.0 } else { self.tops[i] + part * self.size(i).1 as f64 * z as f64 };
        }
        self.lay();
        if let Some(y) = self.come_back.take() {
            self.y = y * self.zoom as f64;
        }
        if self.selecting {
            let (x, y) = self.mouse;
            let out = if y < st.area.y { y - st.area.y } else { (y - st.area.bottom()).max(0.0) };
            if out != 0.0 {
                self.y += (out * st.pen.ui.dt * 12.0) as f64;
                st.pen.ui.again = true;
            }
            self.to = self.spot(x, y).0;
        }
        let by = if st.pen.ui.animate { self.rest * (1.0 - (-st.pen.ui.dt as f64 * 24.0).exp()) } else { self.rest };
        let by = if self.rest.abs() < 0.5 { self.rest } else { by };
        self.rest -= by;
        let all = *self.tops.last().unwrap();
        let most = (all - st.area.h as f64).max(0.0);
        let want = self.y + by;
        self.y = want.clamp(0.0, most);
        if all < st.area.h as f64 {
            // One page alone stands in the middle.
            self.y = -((st.area.h as f64 - all) / 2.0).round();
        }
        if want < 0.0 || want > most {
            self.rest = 0.0;
        }
        st.pen.ui.again |= self.rest != 0.0;
        let widest = (0..self.many()).map(|i| self.size(i).0).fold(0.0, f32::max) * self.zoom + 24.0;
        let side = ((widest - st.area.w) / 2.0).max(0.0);
        self.x = self.x.clamp(-side, side);

        st.pen.p.clip(st.area);
        self.draw_pages(st);
        st.pen.p.unclip();
        if self.words.contains_key(&self.asked_for) && self.finding {
            self.go_to_found();
            st.pen.ui.again = true;
        }
        self.over = None;
        let (mx, my) = (st.pen.ui.x, st.pen.ui.y);
        if st.pen.ui.hot == 0 && st.area.has(mx, my) && self.holding.is_none() {
            let ((i, _), on) = self.spot(mx, my);
            let link = self.words.get(&i).and_then(|w| w.links.iter().find(|l| self.place_rect(i, l.0).has(mx, my)));
            if let Some((_, to)) = link.filter(|_| !self.selecting) {
                st.pen.ui.cursor = Cursor::Hand;
                if let To::Web(s) = to {
                    st.pen.ui.tip = Some((rect(mx - 1.0, my - 8.0, 2.0, 16.0), s.chars().take(90).collect()));
                }
                self.over = Some(to.clone());
            } else if on || self.selecting {
                st.pen.ui.cursor = Cursor::Text;
            }
        }
        let mut at = self.y as f32;
        if all > st.area.h as f64 && st.pen.scrollbar("pdf scroll", st.area, &mut at, all as f32) {
            (self.y, self.rest) = (at as f64, 0.0);
            st.pen.ui.again = true;
        }
        if self.finding {
            let (many, looked) = self.pdf.as_ref().map_or((0, 0), |p| {
                let d = p.done();
                (d.found.len(), d.looked_at)
            });
            if self.asked_for == usize::MAX - 1 && many > 0 {
                // The first that is on this page or after it
                let now = self.now();
                self.at = self.pdf.as_ref().unwrap().done().found.iter().position(|f| f.0 >= now).unwrap_or(0);
                self.go_to_found();
                st.pen.ui.again = true;
            }
            let at = if many == 0 && looked < self.many() { usize::MAX } else { self.at + 1 };
            match find_bar(st, &mut self.field, at, many) {
                Some(Find::Changed) => {
                    self.pdf.as_ref().unwrap().find(&self.field.text);
                    self.asked_for = usize::MAX - 1;
                    (self.at, self.to) = (0, self.from);
                }
                Some(Find::Step(d)) if many > 0 => {
                    self.at = (self.at as i64 + d as i64).rem_euclid(many as i64) as usize;
                    self.go_to_found();
                    st.pen.ui.again = true;
                }
                Some(Find::Close) => self.finding = false,
                _ => {}
            }
        }
        if self.asking {
            let r = rect((st.area.x + st.area.w / 2.0 - 100.0).round(), st.area.bottom() - 100.0, 200.0, 40.0);
            st.pen.p.round(r, 8.0, st.pen.t.popup);
            st.pen.ui.ground(r, "Go to page");
            let a = st.pen.field("page", &mut self.number, rect(r.x + 4.0, r.y + 4.0, 124.0, 32.0), "Page");
            if st.pen.button("go", "Go", rect(r.right() - 68.0, r.y + 4.0, 64.0, 32.0), true) || a.enter {
                if let Ok(n) = self.number.text.trim().parse::<usize>() {
                    self.go(n.saturating_sub(1), 0.0);
                }
                self.asking = false;
                st.pen.ui.focus = 0;
                st.pen.ui.again = true;
            }
        }
    }

    fn bar(&mut self, st: &mut Stage) {
        let more = tool(icons::MORE, "More", Cmd::More(Rect::default()));
        let steps =
            [tool(icons::LEFT, "Previous (Left)", Cmd::Step(-1)), tool(icons::RIGHT, "Next (Right)", Cmd::Step(1))];
        let mut tools: Vec<Tool> = steps.into_iter().collect();
        let Some(pdf) = &self.pdf else {
            tools.push(more);
            return st.tools(tools);
        };
        tools.push(Tool::Line);
        let text = format!("{} of {}", if self.tops.is_empty() { 1 } else { self.now() + 1 }, self.many());
        let width = st.pen.g.width(&text, SMALL) + 20.0;
        tools.push(Tool::Words { text, width: width.max(56.0), name: "Page", cmd: Cmd::GoToPage });
        tools.push(tool(icons::SEARCH, "Find (Ctrl+F)", Cmd::Find));
        if pdf.heads.iter().filter(|h| h.to.is_some()).count() > 0 {
            let most = (0..4).rev().find(|n| pdf.heads.iter().filter(|h| h.deep <= *n).count() <= 60).unwrap_or(0);
            let now = if self.tops.is_empty() { 0 } else { self.now() };
            let on = pdf.heads.iter().rposition(|h| h.deep <= most && h.to.is_some_and(|t| t.0 <= now));
            let items = pdf.heads.iter().enumerate().filter(|h| h.1.deep <= most && h.1.to.is_some()).map(|(i, h)| {
                let text = format!("{}{}", "    ".repeat(h.deep as usize), h.text.chars().take(60).collect::<String>());
                Item { on: on == Some(i), ..item(' ', &text, "", Cmd::Page(i as i32)) }
            });
            tools.push(tool(icons::CONTENTS, "Contents", Cmd::Menu(items.collect(), Rect::default())));
        }
        tools.push(Tool::Line);
        tools.push(tool(icons::MINUS, "Smaller (Ctrl+-)", Cmd::Zoom(1.0 / 1.25)));
        let sizes = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 4.0].map(|z: f32| Item {
            on: self.fit == Fit::Free && (self.zoom - z).abs() < 0.005,
            ..item(' ', &format!("{} %", z * 100.0), "", Cmd::ZoomTo(z))
        });
        let text = format!("{}%", (self.zoom * 100.0).round());
        tools.push(Tool::Words { text, width: 48.0, name: "Size", cmd: Cmd::Menu(sizes.to_vec(), Rect::default()) });
        tools.push(tool(icons::PLUS, "Larger (Ctrl++)", Cmd::Zoom(1.25)));
        tools.push(Tool::Button {
            icon: icons::FIT,
            name: "Whole page (Ctrl+0)",
            on: self.fit == Fit::Page,
            enabled: true,
            cmd: Cmd::Fit,
        });
        tools.push(more);
        st.tools(tools);
    }

    fn press(&mut self, x: f32, y: f32, m: Mods, clicks: u32) {
        self.mouse = (x, y);
        self.rest = 0.0;
        self.asking = false;
        let (s, on) = self.spot(x, y);
        let over_text = on || m.shift;
        if self.over.is_some() || self.pdf.is_none() {
            return;
        }
        if clicks >= 2
            && on
            && let Some(w) = self.words.get(&s.0)
        {
            let l = &w.letters;
            let stop = |c: char| if clicks == 2 { !c.is_alphanumeric() } else { c == '\n' || c == '\r' };
            let mut a = s.1.min(l.len());
            let mut b = a;
            while a > 0 && !stop(l[a - 1]) {
                a -= 1;
            }
            while b < l.len() && !stop(l[b]) {
                b += 1;
            }
            (self.from, self.to) = ((s.0, a), (s.0, b));
        } else if over_text {
            if !m.shift {
                self.from = s;
            }
            self.to = s;
            self.selecting = true;
        } else {
            // Beside the text the page itself is held.
            self.to = self.from;
            self.holding = Some((x, y));
        }
    }

    fn drag(&mut self, x: f32, y: f32) {
        if let Some((a, b)) = self.holding {
            self.x -= x - a;
            self.y -= (y - b) as f64;
            self.holding = Some((x, y));
        }
        self.mouse = (x, y);
    }

    fn release(&mut self) {
        self.holding = None;
        if std::mem::take(&mut self.selecting) {
            return;
        }
        match self.over.take() {
            Some(To::Web(s)) => crate::app::post(move |a| a.run(Cmd::Link(s))),
            Some(To::Page(i, y)) => self.go(i, y),
            None => {}
        }
    }

    fn wheel(&mut self, x: f32, y: f32, dx: f32, dy: f32, m: Mods, _s: &Settings) -> Option<Cmd> {
        if m.ctrl {
            self.fit = Fit::Free;
            self.zoom_to(self.zoom * 1.2f32.powf(dy), x, y);
        } else if m.shift || dx != 0.0 {
            self.x -= if m.shift { dy } else { dx } * 90.0;
        } else {
            self.rest -= dy as f64 * 100.0;
        }
        None
    }

    fn spot(&self) -> Option<(f64, f64)> {
        self.pdf.as_ref().map(|_| (self.y / self.zoom.max(0.01) as f64, self.turn as f64))
    }

    fn go_to_spot(&mut self, spot: (f64, f64)) {
        (self.come_back, self.turn) = (Some(spot.0), spot.1 as u8);
    }

    fn key(&mut self, key: u16, m: Mods) -> bool {
        let page = self.area.h as f64 - 60.0;
        let side = self.zoom * (0..self.many()).map(|i| self.size(i).0).fold(0.0, f32::max) > self.area.w;
        match key {
            0x26 => self.rest -= 80.0,
            0x28 => self.rest += 80.0,
            0x25 if side => self.x -= 80.0,
            0x27 if side => self.x += 80.0,
            0x20 => self.rest += if m.shift { -page } else { page },
            0x21 | 0x22 if !self.tops.is_empty() => {
                let i = self.anchor(self.y + GAP + 1.0).0;
                let to =
                    if key == 0x21 { if self.y > self.tops[i] + 4.0 { i } else { i.saturating_sub(1) } } else { i + 1 };
                self.go(to, 0.0);
            }
            0x24 => (self.y, self.rest) = (0.0, 0.0),
            0x23 => (self.y, self.rest) = (f64::MAX / 4.0, 0.0),
            0x41 if m.ctrl && self.pdf.is_some() => (self.from, self.to) = ((0, 0), (self.many() - 1, usize::MAX)),
            0x1b if self.asking => self.asking = false,
            0x1b if self.finding => self.finding = false,
            0x1b if self.picked().is_some() => self.to = self.from,
            _ => return false,
        }
        true
    }

    fn cmd(&mut self, c: &Cmd, _hwnd: HWND, _s: &mut Settings) -> bool {
        if self.pdf.is_none() {
            return false;
        }
        let (x, y) = self.area.center();
        match c {
            Cmd::Copy => {
                let Some((a, b)) = self.picked() else { return false };
                self.pdf.as_ref().unwrap().copy(a, b);
            }
            Cmd::Find => {
                self.finding = true;
                self.field.anchor = 0;
                self.field.caret = self.field.text.len();
                crate::app::post(|a| a.ui.focus = id("find"));
            }
            Cmd::FindNext(d) => {
                let n = self.pdf.as_ref().unwrap().done().found.len();
                if n > 0 {
                    self.at = (self.at as i64 + *d as i64).rem_euclid(n as i64) as usize;
                    self.go_to_found();
                }
            }
            Cmd::Page(i) => {
                if let Some((p, y)) = self.pdf.as_ref().unwrap().heads.get(*i as usize).and_then(|h| h.to) {
                    self.go(p, y);
                }
            }
            Cmd::GoToPage => {
                self.asking = !self.asking;
                self.number.set(&(self.now() + 1).to_string());
                crate::app::post(|a| a.ui.focus = id("page"));
            }
            Cmd::Zoom(z) => {
                self.fit = Fit::Free;
                self.zoom_to(self.zoom * z, x, y);
            }
            Cmd::ZoomTo(z) => {
                self.fit = Fit::Free;
                self.zoom_to(*z, x, y);
            }
            Cmd::Fit => self.fit = if self.fit == Fit::Page { Fit::Width } else { Fit::Page },
            Cmd::Turn(d) => {
                let now = self.now();
                self.turn = (self.turn as i32 + d).rem_euclid(4) as u8;
                self.lay();
                self.go(now, 0.0);
            }
            _ => return false,
        }
        true
    }

    fn menu(&self) -> Vec<Item> {
        if self.pdf.is_none() {
            return vec![];
        }
        vec![
            item(icons::SEARCH, "Find...", "Ctrl+F", Cmd::Find),
            item(' ', "Go to page...", "Ctrl+G", Cmd::GoToPage),
            item(icons::ROTATE, "Turn", "R", Cmd::Turn(1)),
        ]
    }

    fn facts(&self) -> Vec<(String, String)> {
        let Some(p) = &self.pdf else { return vec![] };
        let mut f = p.facts.clone();
        f.push(("Pages".into(), crate::files::number_words(p.sizes.len() as u64)));
        f
    }

    fn hides_bar(&self) -> bool {
        false
    }

    fn renew(&mut self, carry: Carry) {
        let tiles = std::mem::take(&mut self.tiles);
        self.tiles = tiles.into_iter().filter_map(|(t, (b, n))| Some((t, (carry(&b)?, n)))).collect();
    }

    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stripes_of_letters() {
        let p = |x: f32, y: f32| Place { x, y, w: 5.0, h: 10.0 };
        assert_eq!(stripes(&[p(0.0, 0.0), p(5.0, 0.0), p(0.0, 20.0)]).len(), 2);
    }

    #[test]
    fn four_turns_are_none() {
        let p = Place { x: 1.0, y: 2.0, w: 3.0, h: 4.0 };
        let (a, b) = ((100.0, 200.0), (200.0, 100.0));
        assert_eq!(turned(turned(turned(turned(p, a, 1), b, 1), a, 1), b, 1), p);
        assert_eq!(turned(p, a, 3), turned(turned(p, a, 2), a, 1));
    }
}
