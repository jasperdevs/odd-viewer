//! Drawings of AutoCAD and many other programs, as DXF. They become an SVG, black on white as on paper, and are seen
//! from above.

use super::*;
use std::collections::HashMap;
use std::fmt::Write;

type Pair<'a> = (i32, &'a str);
/// How a point is moved and turned: the same six numbers as in SVG.
type Way = [f64; 6];

/// A block can hold other blocks many times, so a small file could draw forever.
const MOST: usize = 1_500_000;

enum Op {
    Move(f64, f64),
    Line(f64, f64),
    Curve([f64; 6]),
    Close,
}

struct Thing<'a> {
    kind: &'a str,
    with: &'a [Pair<'a>],
}

impl<'a> Thing<'a> {
    fn text(&self, code: i32) -> Option<&'a str> {
        self.with.iter().find(|p| p.0 == code).map(|p| p.1)
    }

    fn number(&self, code: i32) -> Option<f64> {
        self.text(code)?.trim().parse().ok().filter(|v: &f64| v.is_finite() && v.abs() < 1e12)
    }

    fn or(&self, code: i32, other: f64) -> f64 {
        self.number(code).unwrap_or(other)
    }

    /// All points with these numbers, in their order.
    fn points(&self, x: i32) -> Vec<(f64, f64)> {
        let mut out: Vec<(f64, f64)> = vec![];
        for p in self.with {
            let v = || p.1.trim().parse::<f64>().ok().filter(|v| v.is_finite() && v.abs() < 1e12).unwrap_or(0.0);
            if p.0 == x {
                out.push((v(), 0.0));
            } else if p.0 == x + 10
                && let Some(l) = out.last_mut()
            {
                l.1 = v();
            }
        }
        out
    }

    fn all(&self, code: i32) -> Vec<f64> {
        self.with.iter().filter(|p| p.0 == code).map(|p| p.1.trim().parse().unwrap_or(0.0)).collect()
    }
}

struct Words {
    at: Way,
    size: f64,
    /// 0 begins there, 1 has its middle there, 2 ends there.
    side: u8,
    text: String,
    color: u32,
}

struct Paper<'a> {
    blocks: HashMap<&'a str, (f64, f64, Vec<Thing<'a>>)>,
    layers: HashMap<&'a str, (i32, bool)>,
    lines: HashMap<(u32, bool), Vec<Op>>,
    words: Vec<Words>,
    left: usize,
    low: (f64, f64),
    high: (f64, f64),
}

fn join(a: Way, b: Way) -> Way {
    [
        a[0] * b[0] + a[2] * b[1],
        a[1] * b[0] + a[3] * b[1],
        a[0] * b[2] + a[2] * b[3],
        a[1] * b[2] + a[3] * b[3],
        a[0] * b[4] + a[2] * b[5] + a[4],
        a[1] * b[4] + a[3] * b[5] + a[5],
    ]
}

/// The numbers AutoCAD has for colors, made a little darker where they would not be seen on white.
fn color(n: i32) -> u32 {
    let (r, g, b) = match n {
        1 => (255, 0, 0),
        2 => (255, 255, 0),
        3 => (0, 255, 0),
        4 => (0, 255, 255),
        5 => (0, 0, 255),
        6 => (255, 0, 255),
        8 => (128, 128, 128),
        9 => (170, 170, 170),
        10..=249 => {
            let hue = (n / 10 - 1) as f64 / 4.0;
            let light = [1.0, 0.65, 0.5, 0.3, 0.15][(n % 10 / 2) as usize];
            let least = if n % 2 == 1 { 0.5 } else { 0.0 };
            let part = |shift: f64| {
                let v = (2.0 - ((hue + shift).rem_euclid(6.0) - 3.0).abs()).clamp(0.0, 1.0);
                ((1.0 - v) * least + v) * light * 255.0
            };
            // Red is at the top, green a third on, and blue another one.
            (part(3.0) as i32, part(1.0) as i32, part(5.0) as i32)
        }
        250..=254 => ((n - 249) * 34, (n - 249) * 34, (n - 249) * 34),
        _ => (0, 0, 0),
    };
    dim((r << 16 | g << 8 | b) as u32)
}

fn dim(c: u32) -> u32 {
    let p = [c >> 16 & 255, c >> 8 & 255, c & 255];
    let light = (p[0] * 3 + p[1] * 6 + p[2]) / 10;
    if light < 150 {
        return c;
    }
    p.iter().fold(0, |v, p| (v << 8) | (p * 150 / light))
}

impl<'a> Paper<'a> {
    fn put(&mut self, w: &Way, color: u32, fill: bool, ops: impl IntoIterator<Item = Op>) {
        let to = |x: f64, y: f64| (w[0] * x + w[2] * y + w[4], w[1] * x + w[3] * y + w[5]);
        let mut all = vec![];
        for o in ops {
            if self.left == 0 {
                break;
            }
            self.left -= 1;
            all.push(match o {
                Op::Move(x, y) => {
                    let p = to(x, y);
                    self.seen(p);
                    Op::Move(p.0, p.1)
                }
                Op::Line(x, y) => {
                    let p = to(x, y);
                    self.seen(p);
                    Op::Line(p.0, p.1)
                }
                Op::Curve(c) => {
                    let (a, b, p) = (to(c[0], c[1]), to(c[2], c[3]), to(c[4], c[5]));
                    self.seen(p);
                    Op::Curve([a.0, a.1, b.0, b.1, p.0, p.1])
                }
                Op::Close => Op::Close,
            });
        }
        self.lines.entry((color, fill)).or_default().extend(all);
    }

    fn seen(&mut self, p: (f64, f64)) {
        self.low = (self.low.0.min(p.0), self.low.1.min(p.1));
        self.high = (self.high.0.max(p.0), self.high.1.max(p.1));
    }

    fn draw(&mut self, all: &[Thing<'a>], w: &Way, own: u32, deep: u8, paper: bool) {
        let mut i = 0;
        while i < all.len() && self.left > 0 {
            let t = &all[i];
            i += 1;
            // What belongs to a printed page and not to the drawing.
            if deep == 0 && (t.text(67).is_some_and(|v| v.trim() == "1")) != paper {
                continue;
            }
            let layer = self.layers.get(t.text(8).unwrap_or("0").trim()).copied().unwrap_or((7, true));
            if !layer.1 || t.text(60).is_some_and(|v| v.trim() == "1") {
                continue;
            }
            let c = match (t.number(420), t.or(62, 256.0) as i32) {
                (Some(rgb), _) => dim(rgb as u32 & 0xff_ffff),
                (_, 0) => own,
                (_, 256) => color(layer.0),
                (_, n) => color(n),
            };
            // Drawn from below: left and right change places.
            let turned = if t.or(230, 1.0) < 0.0 { join(*w, [-1.0, 0.0, 0.0, 1.0, 0.0, 0.0]) } else { *w };
            let (x, y) = (t.or(10, 0.0), t.or(20, 0.0));
            match t.kind {
                "LINE" => self.put(w, c, false, [Op::Move(x, y), Op::Line(t.or(11, 0.0), t.or(21, 0.0))]),
                "POINT" => self.put(w, c, false, [Op::Move(x, y), Op::Line(x, y)]),
                "CIRCLE" | "ARC" => {
                    let r = t.or(40, 0.0);
                    let (a, b) = if t.kind == "ARC" {
                        (t.or(50, 0.0).to_radians(), t.or(51, 360.0).to_radians())
                    } else {
                        (0.0, std::f64::consts::TAU)
                    };
                    self.put(&turned, c, false, arc([r, 0.0, 0.0, r, x, y], a, b));
                }
                "ELLIPSE" => {
                    let (mx, my, k) =
                        (t.or(11, 1.0), t.or(21, 0.0), t.or(40, 1.0) * if t.or(230, 1.0) < 0.0 { -1.0 } else { 1.0 });
                    self.put(
                        w,
                        c,
                        false,
                        arc([mx, my, -my * k, mx * k, x, y], t.or(41, 0.0), t.or(42, std::f64::consts::TAU)),
                    );
                }
                "LWPOLYLINE" => {
                    let mut at: Vec<(f64, f64, f64)> = vec![];
                    for p in t.with {
                        let v = || {
                            p.1.trim().parse::<f64>().ok().filter(|v| v.is_finite() && v.abs() < 1e12).unwrap_or(0.0)
                        };
                        match (p.0, at.last_mut()) {
                            (10, _) => at.push((v(), 0.0, 0.0)),
                            (20, Some(l)) => l.1 = v(),
                            (42, Some(l)) => l.2 = v(),
                            _ => {}
                        }
                    }
                    self.put(&turned, c, false, bent(&at, t.or(70, 0.0) as i32 & 1 != 0));
                }
                "POLYLINE" => {
                    let mut at = vec![];
                    while all.get(i).is_some_and(|v| v.kind == "VERTEX") {
                        let v = &all[i];
                        i += 1;
                        // Bit 16 are only the handles of a curve, and 128 without 64 are the sides of a body.
                        let kind = v.or(70, 0.0) as i32;
                        if kind & 16 == 0 && (kind & 128 == 0 || kind & 64 != 0) {
                            at.push((v.or(10, 0.0), v.or(20, 0.0), v.or(42, 0.0)));
                        }
                    }
                    let kind = t.or(70, 0.0) as i32;
                    let (many, rows) = (t.or(71, 0.0).max(0.0) as usize, t.or(72, 0.0).max(0.0) as usize);
                    if kind & 16 != 0 && rows > 1 && many > 1 && at.len() >= many.saturating_mul(rows) {
                        // A net of points.
                        for l in at.chunks_exact(rows) {
                            self.put(w, c, false, bent(l, kind & 32 != 0));
                        }
                        for n in 0..rows {
                            let l: Vec<_> = at.iter().skip(n).step_by(rows).copied().collect();
                            self.put(w, c, false, bent(&l, kind & 1 != 0));
                        }
                    } else {
                        self.put(if kind & 8 != 0 { w } else { &turned }, c, false, bent(&at, kind & 1 != 0));
                    }
                }
                "LEADER" => {
                    let at: Vec<_> = t.points(10).into_iter().map(|p| (p.0, p.1, 0.0)).collect();
                    self.put(w, c, false, bent(&at, false));
                }
                "SPLINE" => {
                    let at = spline(t);
                    self.put(w, c, false, bent(&at, false));
                }
                "SOLID" | "TRACE" | "3DFACE" => {
                    let p = |n: i32| Some((t.number(10 + n)?, t.number(20 + n)?, 0.0));
                    let mut at: Vec<_> = (0..4).filter_map(p).collect();
                    let face = t.kind == "3DFACE";
                    // These go in the shape of a Z.
                    if !face && at.len() == 4 {
                        at.swap(2, 3);
                    }
                    self.put(if face { w } else { &turned }, c, !face, bent(&at, true));
                }
                "TEXT" | "ATTRIB" | "MTEXT" => self.write(t, if t.kind == "MTEXT" { w } else { &turned }, c),
                "INSERT" | "DIMENSION" | "ACAD_TABLE" if deep < 16 => {
                    let Some((bx, by, inner)) =
                        t.text(2).and_then(|n| self.blocks.remove_entry(n.trim())).map(|(k, v)| {
                            // Taken away while it is drawn, so it can't hold itself.
                            (v.0, v.1, (k, v.2))
                        })
                    else {
                        continue;
                    };
                    let (k, things) = inner;
                    if t.kind == "INSERT" {
                        let (sin, cos) = t.or(50, 0.0).to_radians().sin_cos();
                        let (sx, sy) = (t.or(41, 1.0), t.or(42, 1.0));
                        let (cols, rows) =
                            (t.or(70, 1.0).clamp(1.0, 500.0) as usize, t.or(71, 1.0).clamp(1.0, 500.0) as usize);
                        for n in 0..cols * rows {
                            let (dx, dy) = ((n % cols) as f64 * t.or(44, 0.0), (n / cols) as f64 * t.or(45, 0.0));
                            let place = join([cos, sin, -sin, cos, x, y], [sx, 0.0, 0.0, sy, dx, dy]);
                            let place = join(turned, join(place, [1.0, 0.0, 0.0, 1.0, -bx, -by]));
                            self.left = self.left.saturating_sub(1);
                            self.draw(&things, &place, c, deep + 1, paper);
                        }
                    } else {
                        self.draw(&things, w, c, deep + 1, paper);
                    }
                    self.blocks.insert(k, (bx, by, things));
                }
                _ => {}
            }
        }
    }

    fn write(&mut self, t: &Thing, w: &Way, color: u32) {
        let long = t.kind == "MTEXT";
        let mut words: String = t.with.iter().filter(|p| p.0 == 3 && long).map(|p| p.1).collect();
        words += t.text(1).unwrap_or("");
        let words = if long { unformat(&words) } else { words };
        let words = words
            .replace("%%d", "°")
            .replace("%%D", "°")
            .replace("%%c", "Ø")
            .replace("%%C", "Ø")
            .replace("%%p", "±")
            .replace("%%P", "±")
            .replace("%%u", "")
            .replace("%%U", "");
        let size = t.or(40, 1.0).abs();
        let (mut x, mut y) = (t.or(10, 0.0), t.or(20, 0.0));
        let mut turn = t.or(50, 0.0).to_radians();
        let lines: Vec<&str> = words.lines().collect();
        let many = lines.len() as f64;
        let (side, mut down);
        if long {
            if let (Some(a), Some(b)) = (t.number(11), t.number(21)) {
                turn = b.atan2(a);
            }
            let place = (t.or(71, 1.0) as i32).clamp(1, 9) - 1;
            side = (place % 3) as u8;
            let high = size * (1.0 + (many - 1.0) * 1.6);
            down = size - [0.0, high / 2.0, high][(place / 3) as usize];
        } else {
            let (h, v) = (t.or(72, 0.0) as i32, t.or(73, 0.0) as i32);
            if (h != 0 || v != 0) && h != 3 && h != 5 {
                (x, y) = (t.or(11, x), t.or(21, y));
            }
            side = match h {
                1 | 4 => 1,
                2 => 2,
                _ => 0,
            };
            down = if h == 4 || v == 2 {
                size / 2.0
            } else if v == 3 {
                size
            } else {
                0.0
            };
        }
        let (sin, cos) = turn.sin_cos();
        for l in lines {
            // Letters are tall about seven tenths of what a font calls its size.
            let at = join(*w, [cos, sin, -sin, cos, x + sin * down, y - cos * down]);
            down += size * 1.6;
            if l.trim().is_empty() || self.left == 0 || at.iter().any(|v| !v.is_finite()) {
                continue;
            }
            self.left -= 1;
            let long = l.chars().count() as f64 * size * 0.75;
            let from = [0.0, -long / 2.0, -long][side as usize];
            for (px, py) in [(from, 0.0), (from + long, size)] {
                self.seen((at[0] * px + at[2] * py + at[4], at[1] * px + at[3] * py + at[5]));
            }
            self.words.push(Words { at, size: size / 0.72, side, text: l.chars().take(2000).collect(), color });
        }
    }

    fn svg(self) -> Option<Vec<u8>> {
        let (w, h) = (self.high.0 - self.low.0, self.high.1 - self.low.1);
        if !(w.is_finite() && h.is_finite()) || (self.lines.is_empty() && self.words.is_empty()) {
            return None;
        }
        // Everything is brought to the same size, because a drawing can be of a screw or of a town.
        let z = 2000.0 / w.max(h).max(1e-9);
        let edge = 40.0;
        let (w, h) = ((w * z).max(1.0) + 2.0 * edge, (h * z).max(1.0) + 2.0 * edge);
        let to = |x: f64, y: f64| ((x - self.low.0) * z + edge, (self.high.1 - y) * z + edge);
        let mut s = format!(
            "<svg xmlns='http://www.w3.org/2000/svg' width='{w:.0}' height='{h:.0}'><rect width='100%' height='100%' fill='#fff'/><g stroke-width='1.4' stroke-linecap='round' stroke-linejoin='round'>"
        );
        let mut all: Vec<_> = self.lines.into_iter().collect();
        // Filled ones below, and always in the same order.
        all.sort_by_key(|l| (!l.0.1, l.0.0));
        for ((c, fill), ops) in all {
            let look = if fill { format!("fill='#{c:06x}'") } else { format!("fill='none' stroke='#{c:06x}'") };
            let _ = write!(s, "<path {look} d='");
            for o in ops {
                let _ = match o {
                    Op::Move(x, y) => {
                        let p = to(x, y);
                        write!(s, "M{:.2} {:.2}", p.0, p.1)
                    }
                    Op::Line(x, y) => {
                        let p = to(x, y);
                        write!(s, "L{:.2} {:.2}", p.0, p.1)
                    }
                    Op::Curve(c) => {
                        let (a, b, p) = (to(c[0], c[1]), to(c[2], c[3]), to(c[4], c[5]));
                        write!(s, "C{:.2} {:.2} {:.2} {:.2} {:.2} {:.2}", a.0, a.1, b.0, b.1, p.0, p.1)
                    }
                    Op::Close => write!(s, "Z"),
                };
            }
            s += "'/>";
        }
        s += "</g>";
        for t in &self.words {
            let p = to(t.at[4], t.at[5]);
            let m = t.at;
            let side = ["start", "middle", "end"][t.side as usize];
            // Up is down in an SVG.
            let _ = write!(
                s,
                "<text transform='matrix({:.5} {:.5} {:.5} {:.5} {:.2} {:.2})' font-size='{:.3}' text-anchor='{side}' fill='#{:06x}' xml:space='preserve'>",
                m[0],
                -m[1],
                -m[2],
                m[3],
                p.0,
                p.1,
                t.size * z,
                t.color
            );
            for c in t.text.chars().filter(|c| *c >= ' ') {
                match c {
                    '<' => s += "&lt;",
                    '&' => s += "&amp;",
                    c => s.push(c),
                }
            }
            s += "</text>";
        }
        s += "</svg>";
        Some(s.into_bytes())
    }
}

/// A part of a circle, which was moved and made longer by `w`.
fn arc(w: Way, from: f64, to: f64) -> Vec<Op> {
    let tau = std::f64::consts::TAU;
    let mut long = (to - from).rem_euclid(tau);
    if long < 1e-9 {
        long = tau;
    }
    let n = (long / (tau / 4.0) - 1e-9).ceil().max(1.0);
    let (step, k) = (long / n, 4.0 / 3.0 * (long / n / 4.0).tan());
    let at = |x: f64, y: f64| (w[0] * x + w[2] * y + w[4], w[1] * x + w[3] * y + w[5]);
    let first = at(from.cos(), from.sin());
    let mut out = vec![Op::Move(first.0, first.1)];
    for i in 0..n as usize {
        let (a, b) = (from + step * i as f64, from + step * (i + 1) as f64);
        let ((sa, ca), (sb, cb)) = (a.sin_cos(), b.sin_cos());
        let (p, q, r) = (at(ca - k * sa, sa + k * ca), at(cb + k * sb, sb - k * cb), at(cb, sb));
        out.push(Op::Curve([p.0, p.1, q.0, q.1, r.0, r.1]));
    }
    out
}

/// A line through points. The third number says how much the way to the next point is bent.
fn bent(at: &[(f64, f64, f64)], closed: bool) -> Vec<Op> {
    let Some(first) = at.first() else { return vec![] };
    let mut out = vec![Op::Move(first.0, first.1)];
    let ends = at.iter().skip(1).chain(closed.then_some(first));
    for (a, b) in at.iter().zip(ends) {
        let (dx, dy, k) = (b.0 - a.0, b.1 - a.1, a.2);
        let long = dx.hypot(dy);
        if k.abs() < 1e-6 || long < 1e-12 || k.abs() > 1e6 {
            out.push(Op::Line(b.0, b.1));
            continue;
        }
        let turn = 4.0 * k.atan();
        let r = long * (1.0 + k * k) / (4.0 * k);
        // The middle of the circle is beside the middle of the line.
        let m = (1.0 - k * k) / (4.0 * k);
        let (cx, cy) = ((a.0 + b.0) / 2.0 - dy * m, (a.1 + b.1) / 2.0 + dx * m);
        let from = (a.1 - cy).atan2(a.0 - cx);
        let r = r.abs();
        let mut part = if turn > 0.0 {
            arc([r, 0.0, 0.0, r, cx, cy], from, from + turn)
        } else {
            arc([r, 0.0, 0.0, -r, cx, cy], -from, -from - turn)
        };
        out.extend(part.drain(1..));
    }
    if closed {
        out.push(Op::Close);
    }
    out
}

/// Curves of some points that pull on them, walked in small steps.
fn spline(t: &Thing) -> Vec<(f64, f64, f64)> {
    let n = t.or(71, 3.0).clamp(1.0, 10.0) as usize;
    let (pull, knots, mut heavy) = (t.points(10), t.all(40), t.all(41));
    if pull.len() <= n || knots.len() < pull.len() + n + 1 || pull.len() > 100_000 {
        let way = if pull.is_empty() { t.points(11) } else { pull };
        return way.into_iter().map(|p| (p.0, p.1, 0.0)).collect();
    }
    heavy.resize(pull.len(), 1.0);
    let steps = (pull.len() * 10).clamp(32, 20_000);
    let (a, b) = (knots[n], knots[pull.len()]);
    let mut out = vec![];
    for s in 0..=steps {
        let u = a + (b - a) * s as f64 / steps as f64;
        let k = (knots[..pull.len()].partition_point(|k| *k <= u)).clamp(n + 1, pull.len()) - 1;
        let mut d: Vec<[f64; 3]> = (0..=n)
            .map(|j| {
                let (p, w) = (pull[j + k - n], heavy[j + k - n]);
                [p.0 * w, p.1 * w, w]
            })
            .collect();
        for r in 1..=n {
            for j in (r..=n).rev() {
                let (l, h) = (knots[j + k - n], knots[j + 1 + k - r]);
                let v = if h > l { (u - l) / (h - l) } else { 0.0 };
                d[j] = std::array::from_fn(|c| d[j - 1][c] * (1.0 - v) + d[j][c] * v);
            }
        }
        let p = d[n];
        if p[2].abs() > 1e-12 && p[0].is_finite() && p[1].is_finite() {
            out.push((p[0] / p[2], p[1] / p[2], 0.0));
        }
    }
    out
}

/// "{\fArial|b1;Hello}\Pthere" has the words "Hello" and "there".
fn unformat(s: &str) -> String {
    let mut out = String::new();
    let mut all = s.chars();
    while let Some(c) = all.next() {
        match c {
            '{' | '}' => {}
            '\\' => match all.next() {
                Some('P' | 'N' | 'X') => out.push('\n'),
                Some('~') => out.push(' '),
                Some(c @ ('\\' | '{' | '}')) => out.push(c),
                Some('S') => out.extend(
                    all.by_ref().take_while(|c| *c != ';').map(|c| if matches!(c, '^' | '#') { '/' } else { c }),
                ),
                Some('L' | 'l' | 'O' | 'o' | 'K' | 'k') | None => {}
                Some(_) => drop(all.by_ref().find(|c| *c == ';')),
            },
            c => out.push(c),
        }
    }
    out
}

/// The form without letters is written out as the one with letters.
fn spelled(d: &[u8]) -> Option<String> {
    let mut at = 22;
    let mut out = String::new();
    while let Some(code) = le16(d, at) {
        at += 2;
        let _ = writeln!(out, "{code}");
        let n = match code {
            290..=299 => {
                let _ = writeln!(out, "{}", d.get(at)?);
                1
            }
            60..=79 | 170..=179 | 270..=289 | 370..=389 | 400..=409 | 1060..=1070 => {
                let _ = writeln!(out, "{}", le16(d, at)? as i16);
                2
            }
            90..=99 | 420..=429 | 440..=459 | 1071 => {
                let _ = writeln!(out, "{}", le32(d, at)? as i32);
                4
            }
            160..=169 => {
                let _ = writeln!(out, "{}", le64(d, at)? as i64);
                8
            }
            10..=59 | 110..=149 | 210..=239 | 460..=469 | 1010..=1059 => {
                let _ = writeln!(out, "{}", f64::from_bits(le64(d, at)?));
                8
            }
            310..=319 | 1004 => {
                out.push('\n');
                *d.get(at)? as usize + 1
            }
            _ => {
                let n = memchr::memchr(0, d.get(at..)?)?;
                let _ = writeln!(out, "{}", narrow(&d[at..at + n]).replace(['\n', '\r'], " "));
                n + 1
            }
        };
        at += n;
    }
    Some(out)
}

pub fn dxf(d: &[u8]) -> Option<Vec<u8>> {
    let all = if d.starts_with(b"AutoCAD Binary DXF") {
        spelled(d)?
    } else {
        String::from_utf8_lossy(&crate::views::text::read_text(d.to_vec()).0).into_owned()
    };
    let mut lines = all.lines();
    let mut pairs: Vec<Pair> = vec![];
    while let (Some(a), Some(b)) = (lines.next(), lines.next()) {
        // Where a number should be is something else: damaged from here on.
        let Ok(code) = a.trim().parse() else { break };
        pairs.push((code, b));
    }
    // Everything begins with a 0 and its kind.
    let starts: Vec<usize> = pairs.iter().enumerate().filter(|p| p.1.0 == 0).map(|p| p.0).collect();
    let mut p = Paper {
        blocks: HashMap::new(),
        layers: HashMap::new(),
        lines: HashMap::new(),
        words: vec![],
        left: MOST,
        low: (f64::MAX, f64::MAX),
        high: (f64::MIN, f64::MIN),
    };
    let mut part = "";
    let mut block: Option<(&str, f64, f64, Vec<Thing>)> = None;
    let mut top = vec![];
    for (i, s) in starts.iter().enumerate() {
        let end = starts.get(i + 1).copied().unwrap_or(pairs.len());
        let t = Thing { kind: pairs[*s].1.trim(), with: &pairs[s + 1..end] };
        match (t.kind, part) {
            ("SECTION", _) => part = t.text(2).unwrap_or("").trim(),
            ("ENDSEC", _) => part = "",
            ("LAYER", "TABLES") => {
                let c = t.or(62, 7.0) as i32;
                let on = c >= 0 && t.or(70, 0.0) as i32 & 1 == 0;
                p.layers.insert(t.text(2).unwrap_or("").trim(), (c.abs(), on));
            }
            ("BLOCK", "BLOCKS") => block = Some((t.text(2).unwrap_or("").trim(), t.or(10, 0.0), t.or(20, 0.0), vec![])),
            ("ENDBLK", _) => {
                if let Some((n, x, y, all)) = block.take() {
                    p.blocks.insert(n, (x, y, all));
                }
            }
            (_, "BLOCKS") => {
                if let Some(b) = &mut block {
                    b.3.push(t);
                }
            }
            (_, "ENTITIES") => top.push(t),
            _ => {}
        }
    }
    let same = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    p.draw(&top, &same, 0, 0, false);
    if p.lines.values().all(|l| l.is_empty()) && p.words.is_empty() {
        p.draw(&top, &same, 0, 0, true);
    }
    p.svg()
}

#[cfg(test)]
mod tests {
    use super::super::tests::{abuse, file};
    use super::*;

    const SAMPLE: &str = "0 SECTION|2 TABLES|0 LAYER|2 walls|62 1|70 0|0 LAYER|2 off|62 -3|70 0|0 ENDSEC|\
        0 SECTION|2 BLOCKS|0 BLOCK|2 door|10 1|20 0|0 LINE|8 0|62 0|10 1|20 0|11 2|21 0|0 INSERT|2 door|0 ENDBLK|0 ENDSEC|\
        0 SECTION|2 ENTITIES|0 LINE|8 walls|10 0|20 0|11 100|21 0|0 LINE|8 off|10 0|20 0|11 9999|21 0|\
        0 INSERT|8 walls|2 door|10 50|20 50|41 10|42 10|50 90|0 CIRCLE|8 0|10 50|20 25|40 5|\
        0 LWPOLYLINE|70 1|10 0|20 0|42 1|10 10|20 0|0 SPLINE|71 2|40 0|40 0|40 0|40 1|40 1|40 1|10 0|20 0|10 5|20 10|10 10|20 0|\
        0 MTEXT|10 0|20 50|40 5|71 1|1 {\\fArial;a<b}\\Ptwo %%c|0 TEXT|10 0|20 0|40 4|1 word|0 ENDSEC|0 EOF|";

    fn text() -> Vec<u8> {
        SAMPLE
            .split('|')
            .filter(|l| !l.is_empty())
            .flat_map(|l| {
                let (a, b) = l.split_once(' ').unwrap();
                format!("{a}\n{b}\n").into_bytes()
            })
            .collect()
    }

    #[test]
    fn a_drawing() {
        let d = text();
        let s = String::from_utf8(dxf(&d).unwrap()).unwrap();
        assert!(s.starts_with("<svg") && s.contains("width='2080'"), "{s}");
        assert!(s.contains(">a&lt;b</text>") && s.contains(">two Ø</text>") && s.contains(">word</text>"));
        // The door is turned: from 50, 50 up to 50, 60.
        let line = "M1040.00";
        assert!(s.contains(line) && s.contains("stroke='#ff0000'"), "{s}");
        let p = crate::picture::decode::file(&file("a.dxf", &d), &|| true).ok().unwrap();
        assert!(p.drawing.is_some());
        abuse(&d, |b| drop(dxf(&b)));
    }

    #[test]
    fn blocks_in_blocks_end() {
        let mut s = "0 SECTION|2 BLOCKS|".to_string();
        for i in 0..30 {
            s += &format!("0 BLOCK|2 b{i}|0 LINE|10 0|20 0|11 {i}|21 1|");
            s += &format!("0 INSERT|2 b{}|", i + 1).repeat(20);
            s += "0 ENDBLK|";
        }
        s += "0 ENDSEC|0 SECTION|2 ENTITIES|0 INSERT|2 b0|0 ENDSEC";
        let d = s.split('|').map(|l| l.replacen(' ', "\n", 1) + "\n").collect::<String>();
        let from = std::time::Instant::now();
        assert!(dxf(d.as_bytes()).is_some());
        assert!(from.elapsed().as_secs() < 30);
    }

    #[test]
    fn colors() {
        assert_eq!([1, 5, 7, 10].map(color), [0xff0000, 0xff, 0, 0xff0000]);
        // Yellow on white would not be seen.
        assert_eq!(color(2), 0xa7a700);
        assert_eq!(color(170), 0xff);
    }
}
