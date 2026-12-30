//! Shows a picture. Moving it only moves what the graphics card already has, so it can't stutter.

use crate::gfx::*;
use crate::picture::*;
use crate::settings::Settings;
use crate::ui::{Cursor, icons};
use crate::view::*;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows_numerics::Matrix3x2;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode {
    Fit,
    Free,
}

/// Where a picture lies: how large, and its upper left corner, in points of the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub zoom: f32,
    pub x: f32,
    pub y: f32,
}

pub struct PictureView {
    pub picture: Arc<Picture>,
    /// Only a small one, until the real one is there.
    pub quick: bool,
    turn: Turn,
    mode: Mode,
    place: Place,
    to: f32,
    /// Stays where it is while the size changes: a point of the window, and what of the picture is there.
    anchor: Option<(f32, f32, f32, f32)>,
    room: (f32, f32),
    scale: f32,
    grab: Option<(f32, f32, Place)>,
    tiles: HashMap<(usize, u32, u32), (ID2D1Bitmap1, u64)>,
    turn_no: u64,
    frame: Option<(Arc<Pixels>, Instant, Duration)>,
    frame_bitmap: Option<ID2D1Bitmap1>,
    close_up: Option<CloseUp>,
    pub paused: bool,
    first: bool,
    /// Where the picture has its place in the window.
    origin: (f32, f32),
    pub crop: Option<crate::views::crop::Crop>,
    /// The size was changed. For a moment it is there in words.
    told: Option<Instant>,
}

/// A part of a drawing, drawn again so that it is sharp.
struct CloseUp {
    place: Place,
    from: std::sync::mpsc::Receiver<Option<Pixels>>,
    bitmap: Option<ID2D1Bitmap1>,
}

const SIDE: u32 = 2048;
const EDGE: u32 = 8;

fn upload(st: &Stage, w: u32, h: u32, data: &[u8], pitch: u32, opaque: bool) -> windows::core::Result<ID2D1Bitmap1> {
    let alpha = if opaque { D2D1_ALPHA_MODE_IGNORE } else { D2D1_ALPHA_MODE_PREMULTIPLIED };
    let props = pixel_props(alpha, D2D1_BITMAP_OPTIONS_NONE);
    unsafe {
        st.pen.p.dc.CreateBitmap(D2D_SIZE_U { width: w, height: h }, Some(data.as_ptr() as *const _), pitch, &props)
    }
}

impl PictureView {
    pub fn new(picture: Arc<Picture>, quick: bool) -> PictureView {
        PictureView {
            turn: picture.turn,
            picture,
            quick,
            mode: Mode::Fit,
            place: Place { zoom: 1.0, x: 0.0, y: 0.0 },
            to: 1.0,
            anchor: None,
            room: (0.0, 0.0),
            scale: 1.0,
            grab: None,
            tiles: HashMap::new(),
            turn_no: 0,
            frame: None,
            frame_bitmap: None,
            close_up: None,
            paused: false,
            first: true,
            origin: (0.0, 0.0),
            crop: None,
            told: None,
        }
    }

    pub fn start(&mut self, s: &Settings) {
        if s.text("zoom") == "actual" {
            (self.mode, self.to) = (Mode::Free, 1.0);
        }
    }

    /// The same part of the next picture, for comparing. Only where both have the same size.
    pub fn keep_place(&mut self, old: &PictureView) {
        if old.picture.size() == self.picture.size() {
            (self.mode, self.place, self.to, self.first) = (old.mode, old.place, old.to, false);
            self.room = old.room;
        }
    }

    /// The real one is ready: takes the place of the small one without a jump.
    pub fn sharpen(&mut self, picture: Arc<Picture>) {
        let same = self.quick;
        let old = self.picture.size();
        self.picture = picture;
        self.quick = false;
        self.tiles.clear();
        if same && self.mode == Mode::Free {
            let by = old.0 / self.picture.size().0;
            self.place.zoom *= by;
            self.to *= by;
        }
        self.turn = self.picture.turn;
    }

    fn size(&self) -> (f32, f32) {
        let (w, h) = (self.picture.w as f32, self.picture.h as f32);
        if self.turn.quarter % 2 == 1 { (h, w) } else { (w, h) }
    }

    fn fit(&self) -> f32 {
        let (w, h) = self.size();
        let ((l, t), (r, b)) = self.margins();
        let fit = ((self.room.0 - l - r).max(40.0) / w).min((self.room.1 - t - b).max(40.0) / h);
        // A small picture stays as small as it is. A drawing has no size of its own.
        if self.picture.drawing.is_some() { fit * 0.9 } else { fit.min(self.scale.max(1.0)) }
    }

    /// While it is cut, its edges lie away from those of the window, so that they can be taken.
    fn margins(&self) -> ((f32, f32), (f32, f32)) {
        let s = self.scale;
        if self.crop.is_some() { ((28.0 * s, 44.0 * s), (28.0 * s, 72.0 * s)) } else { Default::default() }
    }

    fn most(&self) -> f32 {
        64.0f32.max(self.fit() * 4.0)
    }

    fn settle(&mut self) {
        let (w, h) = self.size();
        let ((l, t), (r, b)) = self.margins();
        let p = &mut self.place;
        let hold = |at: f32, size: f32, room: f32, before: f32, after: f32| {
            let free = room - before - after;
            if size <= free + 0.5 { before + (free - size) / 2.0 } else { at.clamp(room - after - size, before) }
        };
        p.x = hold(p.x, w * p.zoom, self.room.0, l, r);
        p.y = hold(p.y, h * p.zoom, self.room.1, t, b);
    }

    fn zoom_at(&mut self, to: f32, x: f32, y: f32) {
        let least = (self.fit() * 0.5).min(0.1).max(8.0 / self.size().0.max(self.size().1));
        self.to = to.clamp(least, self.most());
        self.mode = Mode::Free;
        self.anchor = Some((x, y, (x - self.place.x) / self.place.zoom, (y - self.place.y) / self.place.zoom));
    }

    /// Larger or smaller. Every step is as large as the one before. Only one that ends close to the real size ends there.
    fn zoom_by(&mut self, by: f32, x: f32, y: f32) {
        let (now, fit) = (self.to, self.fit());
        let mut to = now * by;
        let near = |z: f32| (z.ln()).abs() < by.ln().abs() * 0.4;
        if near(to) && !near(now) {
            to = 1.0;
        }
        // Smaller than the whole picture there is nothing to see.
        let least = fit.min(1.0).min(now);
        self.zoom_at(to.max(least), x, y);
        if self.to <= fit * 1.001 && by < 1.0 && now >= fit {
            (self.to, self.mode) = (fit, Mode::Fit);
        }
        self.told = Some(Instant::now());
    }

    /// A double-click: close up where it was, and the next time back to the whole picture.
    fn close_up_at(&mut self, x: f32, y: f32) {
        let fit = self.fit();
        self.told = Some(Instant::now());
        if self.to > fit * 1.01 {
            self.zoom_at(fit, x, y);
            return self.mode = Mode::Fit;
        }
        // To its real size, if that is clearly closer.
        self.zoom_at(if fit < 0.67 { 1.0 } else { fit * 2.5 }, x, y);
    }

    /// From the window to the points of the screen this view counts in.
    fn at(&self, x: f32, y: f32) -> (f32, f32) {
        (x * self.scale - self.origin.0, y * self.scale - self.origin.1)
    }

    /// The point of the picture at this place of the window.
    fn inside(&self, x: f32, y: f32) -> (f32, f32) {
        let (x, y) = self.at(x, y);
        ((x - self.place.x) / self.place.zoom, (y - self.place.y) / self.place.zoom)
    }

    /// How far beside an edge of the frame it can still be taken, in points of the picture.
    fn near(&self) -> f32 {
        14.0 * self.scale / self.place.zoom
    }

    /// Everything that is needed to write down what is cut, or all of it.
    pub fn cut_out(&self) -> (Arc<Pixels>, Turn, [u32; 4]) {
        let from = self.frame.as_ref().map(|f| f.0.clone()).unwrap_or_else(|| self.picture.levels[0].clone());
        let (w, h) = if self.turn.quarter % 2 == 1 { (from.h, from.w) } else { (from.w, from.h) };
        (from, self.turn, self.crop.as_ref().map_or([0, 0, w, h], |c| c.part()))
    }

    pub fn stop_crop(&mut self) {
        if self.crop.take().is_some() {
            (self.mode, self.anchor) = (Mode::Fit, None);
        }
    }

    /// How large it is now, for a moment after that has changed.
    fn tell_size(&mut self, st: &mut Stage) {
        if self.told.is_some_and(|t| t.elapsed().as_millis() >= 900) {
            self.told = None;
        }
        if self.told.is_none() {
            return;
        }
        let words = percent(self.to);
        let w = st.pen.g.width(&words, STRONG) + 32.0;
        let r = rect((st.area.x + (st.area.w - w) / 2.0).round(), st.area.y + 16.0, w, 36.0);
        st.pen.p.round(r, 8.0, st.pen.t.popup);
        st.pen.p.text(st.pen.g, &words, STRONG, r, Align::Center, st.pen.t.text);
    }

    fn middle(&self) -> (f32, f32) {
        (self.room.0 / 2.0, self.room.1 / 2.0)
    }

    pub fn is_zoomed(&self) -> bool {
        let (w, h) = self.size();
        self.mode == Mode::Free && (w * self.to > self.room.0 + 1.0 || h * self.to > self.room.1 + 1.0)
    }

    fn animate(&mut self, dt: f32, smooth: bool) -> bool {
        if self.mode == Mode::Fit {
            self.to = self.fit();
            if self.first || self.anchor.is_none() {
                self.place.zoom = self.to;
            }
        }
        if self.first {
            self.place.zoom = self.to;
            self.first = false;
        }
        let mut more = false;
        if self.place.zoom != self.to {
            let left = (self.to / self.place.zoom).ln();
            if smooth && left.abs() > 0.002 {
                self.place.zoom *= (left * (1.0 - (-dt * 38.0).exp())).exp();
                more = true;
            } else {
                self.place.zoom = self.to;
            }
            if let Some((x, y, ix, iy)) = self.anchor {
                self.place.x = x - ix * self.place.zoom;
                self.place.y = y - iy * self.place.zoom;
            }
        }
        if !more {
            self.anchor = None;
        }
        self.settle();
        more
    }

    fn draw(&mut self, st: &mut Stage) {
        let area = st.area.times(st.scale);
        let (w, h) = (self.picture.w as f32, self.picture.h as f32);
        let z = self.place.zoom;
        let (sw, sh) = ((w * z).round().max(1.0), (h * z).round().max(1.0));
        let (x, y) = ((area.x + self.place.x).round(), (area.y + self.place.y).round());
        let dc = st.pen.p.dc.clone();
        let (tw, th) = if self.turn.quarter % 2 == 1 { (sh, sw) } else { (sw, sh) };
        let whole = rect(x, y, tw, th);
        st.pen.p.pixels();
        st.pen.p.clip(area);
        if !self.picture.opaque && st.s.yes("checkers") {
            checkers(st, whole.overlap(&area), whole.x, whole.y, st.scale);
        }
        // From the stored picture, already in the right size, to where it is on the screen.
        let mirror = if self.turn.mirror { (-1.0, sw) } else { (1.0, 0.0) };
        let (m, t) = mirror;
        let to = match self.turn.quarter % 4 {
            0 => Matrix3x2 { M11: m, M12: 0.0, M21: 0.0, M22: 1.0, M31: x + t, M32: y },
            1 => Matrix3x2 { M11: 0.0, M12: m, M21: -1.0, M22: 0.0, M31: x + sh, M32: y + t },
            2 => Matrix3x2 { M11: -m, M12: 0.0, M21: 0.0, M22: -1.0, M31: x + sw - t, M32: y + sh },
            _ => Matrix3x2 { M11: 0.0, M12: -m, M21: 1.0, M22: 0.0, M31: x, M32: y + sw - t },
        };
        // What of it can be seen, in the same space.
        let back = |px: f32, py: f32| {
            let (dx, dy) = (px - to.M31, py - to.M32);
            (dx * to.M11 + dy * to.M12, dx * to.M21 + dy * to.M22)
        };
        let ((ax, ay), (bx, by)) = (back(area.x, area.y), back(area.right(), area.bottom()));
        let seen = rect(ax.min(bx), ay.min(by), (ax - bx).abs(), (ay - by).abs()).overlap(&rect(0.0, 0.0, sw, sh));
        unsafe { dc.SetTransform(&to) };
        if let Some((pixels, ..)) = &self.frame {
            if self.frame_bitmap.is_none() {
                self.frame_bitmap = upload(st, pixels.w, pixels.h, &pixels.data, pixels.w * 4, false).ok();
            }
            if let Some(b) = &self.frame_bitmap {
                let how = how(z, st.s);
                unsafe { dc.DrawBitmap(b, Some(&rect(0.0, 0.0, sw, sh).d2d()), 1.0, how, None, None) };
            }
        } else {
            self.draw_tiles(st, &dc, sw, sh, seen);
        }
        st.pen.p.unclip();
    }

    fn draw_tiles(&mut self, st: &Stage, dc: &ID2D1DeviceContext, sw: f32, sh: f32, seen: Rect) {
        self.turn_no += 1;
        // The smallest copy that still has a point for every point of the screen.
        let n = self.picture.levels.iter().rposition(|l| l.w as f32 >= sw - 0.5).unwrap_or(0);
        let level = self.picture.levels[n].clone();
        let (zx, zy) = (sw / level.w as f32, sh / level.h as f32);
        let side = if level.w.max(level.h) <= 2 * SIDE { 2 * SIDE } else { SIDE };
        let how = how(zx, st.s);
        let last = |s: f32, z: f32, most: u32| ((s / z).ceil() as u32).min(most).saturating_sub(1) / side;
        for ty in (seen.y / zy) as u32 / side..=last(seen.bottom(), zy, level.h) {
            for tx in (seen.x / zx) as u32 / side..=last(seen.right(), zx, level.w) {
                let (l, t) = (tx * side, ty * side);
                let (r, b) = ((l + side).min(level.w), (t + side).min(level.h));
                if l >= r || t >= b {
                    continue;
                }
                // A little more than its part, so that there is no seam.
                let (ol, ot) = (l.saturating_sub(EDGE), t.saturating_sub(EDGE));
                let (or, ob) = ((r + EDGE).min(level.w), (b + EDGE).min(level.h));
                let key = (n, tx, ty);
                let bitmap = match self.tiles.get_mut(&key) {
                    Some(b) => {
                        b.1 = self.turn_no;
                        b.0.clone()
                    }
                    None => {
                        let from = (ot as usize * level.w as usize + ol as usize) * 4;
                        let Ok(b) = upload(st, or - ol, ob - ot, &level.data[from..], level.w * 4, self.picture.opaque)
                        else {
                            continue;
                        };
                        self.tiles.insert(key, (b.clone(), self.turn_no));
                        b
                    }
                };
                // On whole points of the screen, and back from there to the picture.
                let (dl, dt) = ((l as f32 * zx).round(), (t as f32 * zy).round());
                let dr = if r == level.w { sw } else { (r as f32 * zx).round() };
                let db = if b == level.h { sh } else { (b as f32 * zy).round() };
                let from = D2D_RECT_F {
                    left: dl / zx - ol as f32,
                    top: dt / zy - ot as f32,
                    right: dr / zx - ol as f32,
                    bottom: db / zy - ot as f32,
                };
                let to = D2D_RECT_F { left: dl, top: dt, right: dr, bottom: db };
                unsafe { dc.DrawBitmap(&bitmap, Some(&to), 1.0, how, Some(&from), None) };
            }
        }
        if self.tiles.len() > 48 {
            let now = self.turn_no;
            self.tiles.retain(|_, t| t.1 + 1 >= now);
        }
    }

    /// A drawing gets sharp again where you look, as soon as it rests.
    fn draw_close_up(&mut self, st: &mut Stage) {
        let Some(d) = self.picture.drawing.clone() else { return };
        let z = self.place.zoom;
        let sharp = self.picture.levels[0].w as f32 >= self.picture.w as f32 * z;
        if self.turn != Turn::default() || sharp {
            self.close_up = None;
            return;
        }
        let area = st.area.times(st.scale);
        if let Some(c) = &mut self.close_up {
            if c.bitmap.is_none()
                && let Ok(Some(p)) = c.from.try_recv()
            {
                c.bitmap = upload(st, p.w, p.h, &p.data, p.w * 4, false).ok();
            }
            if c.place == self.place
                && let Some(b) = &c.bitmap
            {
                st.pen.p.pixels();
                let to = rect(area.x.round(), area.y.round(), area.w.round(), area.h.round());
                // In place of the blurred one, not on top of it.
                st.pen.p.clip(to);
                st.pen.p.replace(st.ground);
                if !self.picture.opaque && st.s.yes("checkers") {
                    let (x, y) = ((area.x + self.place.x).round(), (area.y + self.place.y).round());
                    let whole = rect(x, y, self.picture.w as f32 * z, self.picture.h as f32 * z);
                    checkers(st, whole.overlap(&area), x, y, st.scale);
                }
                unsafe {
                    st.pen.p.dc.DrawBitmap(
                        b,
                        Some(&to.d2d()),
                        1.0,
                        D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                        None,
                        None,
                    )
                };
                st.pen.p.unclip();
                return;
            }
            if c.place == self.place {
                return;
            }
        }
        if self.to == z && self.grab.is_none() {
            let (send, from) = std::sync::mpsc::channel();
            let (p, w, h) = (self.place, area.w.round() as u32, area.h.round() as u32);
            std::thread::spawn(move || {
                let _ = send.send(d.draw(-p.x / z, -p.y / z, z, w, h));
                crate::app::wake();
            });
            self.close_up = Some(CloseUp { place: p, from, bitmap: None });
        }
    }

    fn step_frame(&mut self) {
        let Some(m) = &self.picture.moving else { return };
        let due = self.frame.as_ref().is_none_or(|f| f.1.elapsed() >= f.2);
        if !due || self.paused {
            return;
        }
        if let Ok((p, wait)) = m.next.lock().unwrap().try_recv() {
            // Keeps its beat, also when one came late.
            let start = match &self.frame {
                Some(f) if f.1.elapsed() < f.2 + Duration::from_millis(100) => f.1 + f.2,
                _ => Instant::now(),
            };
            self.frame = Some((p, start, wait));
            self.frame_bitmap = None;
        }
    }

    pub fn pixels_as_seen(&self) -> Pixels {
        let from = self.frame.as_ref().map(|f| f.0.clone()).unwrap_or_else(|| self.picture.levels[0].clone());
        turned(&from, self.turn)
    }
}

pub fn turned(from: &Pixels, turn: Turn) -> Pixels {
    let (w, h) = (from.w as usize, from.h as usize);
    let (nw, nh) = if turn.quarter % 2 == 1 { (h, w) } else { (w, h) };
    let mut data = vec![0u8; from.data.len()];
    use rayon::prelude::*;
    data.par_chunks_mut(nw * 4).enumerate().for_each(|(y, row)| {
        for (x, o) in row.chunks_exact_mut(4).enumerate() {
            let (sx, sy) = match turn.quarter % 4 {
                0 => (x, y),
                1 => (y, h - 1 - x),
                2 => (w - 1 - x, h - 1 - y),
                _ => (w - 1 - y, x),
            };
            let sx = if turn.mirror { w - 1 - sx } else { sx };
            o.copy_from_slice(&from.data[(sy * w + sx) * 4..][..4]);
        }
    });
    Pixels { w: nw as u32, h: nh as u32, data }
}

fn how(z: f32, s: &Settings) -> D2D1_INTERPOLATION_MODE {
    if z == 1.0 || (z >= 3.0 && s.yes("sharp")) {
        D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR
    } else if z < 1.0 {
        D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC
    } else {
        D2D1_INTERPOLATION_MODE_CUBIC
    }
}

/// Two greys under what is see-through.
fn checkers(st: &Stage, r: Rect, x0: f32, y0: f32, scale: f32) {
    let dark = st.pen.t.dark;
    let (a, b) = if dark { (0x2a2a2a, 0x353535) } else { (0xffffff, 0xe9e9e9) };
    st.pen.p.fill(r, crate::theme::rgb(a));
    let c = crate::theme::rgb(b);
    let side = (8.0 * scale).round();
    let (mut y, mut row) = (((r.y - y0) / side).floor() * side + y0, ((r.y - y0) / side).floor() as i64);
    while y < r.bottom() {
        let first = ((r.x - x0) / side).floor() as i64;
        let mut n = first + (first + row).rem_euclid(2);
        loop {
            let x = x0 + n as f32 * side;
            if x >= r.right() {
                break;
            }
            st.pen.p.fill(rect(x, y, side, side).overlap(&r), c);
            n += 2;
        }
        (y, row) = (y + side, row + 1);
    }
}

pub fn percent(z: f32) -> String {
    if z < 0.1 { format!("{:.1}%", z * 100.0) } else { format!("{:.0}%", z * 100.0) }
}

impl View for PictureView {
    fn shape(&self) -> Option<Shape> {
        let (w, h) = self.size();
        // The small copy that comes first does not know how large the real one is.
        Some(Shape { w, h, grows: self.quick || self.picture.drawing.is_some() })
    }

    fn paint(&mut self, st: &mut Stage) {
        let room = (st.area.w * st.scale, st.area.h * st.scale);
        if self.mode == Mode::Free && !self.first && room != self.room {
            // The window has another size: what was in its middle stays there.
            self.place.x += (room.0 - self.room.0) / 2.0;
            self.place.y += (room.1 - self.room.1) / 2.0;
            self.anchor = None;
        }
        self.room = room;
        self.origin = (st.area.x * st.scale, st.area.y * st.scale);
        self.scale = st.scale;
        self.step_frame();
        let smooth = st.pen.ui.glide;
        if self.animate(st.pen.ui.dt, smooth) {
            st.pen.ui.again = true;
        }
        self.draw(st);
        self.draw_close_up(st);
        st.pen.p.units(st.scale);
        if let Some(c) = &self.crop {
            let s = self.scale;
            let (x, y) = ((self.place.x + self.origin.0) / s, (self.place.y + self.origin.1) / s);
            c.draw(st, x, y, self.place.zoom / s);
            if st.pen.ui.hot == 0 && st.pen.ui.inside {
                let (x, y) = self.inside(st.pen.ui.x, st.pen.ui.y);
                st.pen.ui.cursor = c.cursor(x, y, self.near());
            }
        } else if !st.s.yes("photo-bar") {
            self.tell_size(st);
        }
        if self.crop.is_none() && self.is_zoomed() && st.pen.ui.hot == 0 {
            st.pen.ui.cursor = if self.grab.is_some() { Cursor::Move } else { Cursor::Hand };
        }
    }

    fn hides_bar(&self) -> bool {
        self.crop.is_none()
    }

    fn bar(&mut self, st: &mut Stage) {
        if let Some(c) = &self.crop {
            return c.bar(st);
        }
        let sizes = [0.25, 0.5, 1.0, 2.0, 4.0, 8.0];
        let mut items = vec![
            item(icons::FIT, "Whole picture", "Ctrl+0", Cmd::Fit),
            item(' ', "Real size", "Ctrl+1", Cmd::ZoomTo(1.0)),
            line(),
        ];
        items.extend(sizes.iter().map(|z| item(' ', &percent(*z), "", Cmd::ZoomTo(*z))));
        let mut tools = vec![
            tool(icons::LEFT, "Previous (Left)", Cmd::Step(-1)),
            tool(icons::RIGHT, "Next (Right)", Cmd::Step(1)),
            Tool::Line,
            tool(icons::MINUS, "Smaller (-)", Cmd::Zoom(0.8)),
            Tool::Words { text: percent(self.to), width: 48.0, name: "Zoom", cmd: Cmd::Menu(items, Rect::default()) },
            tool(icons::PLUS, "Larger (+)", Cmd::Zoom(1.25)),
            Tool::Line,
            tool(icons::ROTATE, "Turn (R)", Cmd::Turn(1)),
            tool(icons::CROP, "Crop (C)", Cmd::Crop),
        ];
        if self.picture.moving.is_some() {
            let (i, n) = if self.paused { (icons::PLAY, "Play (Space)") } else { (icons::PAUSE, "Pause (Space)") };
            tools.push(tool(i, n, Cmd::Play));
        }
        tools.extend([
            tool(icons::DELETE, "Delete (Del)", Cmd::Delete),
            tool(
                if st.full { icons::WINDOW } else { icons::FULL },
                if st.full { "Leave full screen (F)" } else { "Full screen (F)" },
                Cmd::FullScreen,
            ),
            tool(icons::MORE, "More", Cmd::More(Rect::default())),
        ]);
        st.tools(tools);
    }

    fn press(&mut self, x: f32, y: f32, _m: Mods, clicks: u32) {
        let ((ix, iy), near) = (self.inside(x, y), self.near());
        if self.crop.as_mut().is_some_and(|c| c.press(ix, iy, near)) {
            return;
        }
        let (x, y) = self.at(x, y);
        if clicks == 2 && self.crop.is_none() {
            return self.close_up_at(x, y);
        }
        self.grab = Some((x, y, self.place));
    }

    fn drag(&mut self, x: f32, y: f32) {
        let (ix, iy) = self.inside(x, y);
        if self.crop.as_mut().is_some_and(|c| c.drag(ix, iy)) {
            return;
        }
        let (x, y) = self.at(x, y);
        if let Some((gx, gy, p)) = self.grab {
            if self.place.zoom != self.to {
                self.place.zoom = self.to;
            }
            self.anchor = None;
            self.place.x = p.x + x - gx;
            self.place.y = p.y + y - gy;
            self.settle();
        }
    }

    fn release(&mut self) {
        self.grab = None;
        if let Some(c) = &mut self.crop {
            c.release();
        }
    }

    fn wheel(&mut self, x: f32, y: f32, dx: f32, dy: f32, m: Mods, s: &Settings) -> Option<Cmd> {
        if s.text("wheel") == "next" && !m.ctrl {
            return (dy.abs() + dx.abs() > 0.0).then_some(Cmd::Step(if dy + dx > 0.0 { -1 } else { 1 }));
        }
        if m.shift || dx != 0.0 {
            self.place.x += (dx + if m.shift { dy } else { 0.0 }) * 80.0 * self.scale;
            self.settle();
            return None;
        }
        let (x, y) = self.at(x, y);
        self.zoom_by(1.25f32.powf(dy), x, y);
        None
    }

    fn key(&mut self, key: u16, m: Mods) -> bool {
        let (mx, my) = self.middle();
        if let Some(c) = &mut self.crop
            && !m.ctrl
            && !m.alt
        {
            let d = if m.shift { 10.0 } else { 1.0 };
            match key {
                0x25 => c.nudge(-d, 0.0),
                0x27 => c.nudge(d, 0.0),
                0x26 => c.nudge(0.0, -d),
                0x28 => c.nudge(0.0, d),
                0x1b => self.stop_crop(),
                0x0d => crate::app::post(|a| a.run(Cmd::CropSave(false))),
                _ => return false,
            }
            return true;
        }
        if !m.shift && !m.ctrl && !m.alt {
            match key {
                0x26 => self.zoom_by(1.25, mx, my),
                0x28 => self.zoom_by(0.8, mx, my),
                0x30 => {
                    self.zoom_at(self.fit(), mx, my);
                    self.mode = Mode::Fit;
                    self.told = Some(Instant::now());
                }
                0x31 => {
                    self.zoom_at(1.0, mx, my);
                    self.told = Some(Instant::now());
                }
                _ => return false,
            }
            return true;
        }
        // Close up, the arrows with Shift go around in the picture.
        if m.shift && self.is_zoomed() && (0x25..=0x28).contains(&key) {
            let d = 100.0 * self.scale;
            match key {
                0x25 => self.place.x += d,
                0x27 => self.place.x -= d,
                0x26 => self.place.y += d,
                _ => self.place.y -= d,
            }
            self.settle();
            return true;
        }
        false
    }

    fn cmd(&mut self, c: &Cmd, hwnd: HWND, _s: &mut Settings) -> bool {
        let (mx, my) = self.middle();
        match c {
            Cmd::Zoom(by) => self.zoom_by(*by, mx, my),
            Cmd::ZoomTo(z) => {
                self.zoom_at(*z, mx, my);
                self.told = Some(Instant::now());
            }
            Cmd::Fit => {
                // Pressed twice, it goes to the real size and back.
                self.mode = Mode::Fit;
                self.told = Some(Instant::now());
                self.anchor =
                    Some((mx, my, (mx - self.place.x) / self.place.zoom, (my - self.place.y) / self.place.zoom));
            }
            Cmd::Turn(n) => {
                self.turn = self.turn.right(*n);
                self.mode = Mode::Fit;
                self.anchor = None;
                if self.crop.is_some() {
                    self.crop = Some(crate::views::crop::Crop::new(self.size()));
                }
            }
            Cmd::Crop if self.crop.is_some() => self.stop_crop(),
            Cmd::Crop if self.quick => {}
            Cmd::Crop if self.picture.moving.is_some() || self.picture.drawing.is_some() => return false,
            Cmd::Crop => {
                self.crop = Some(crate::views::crop::Crop::new(self.size()));
                (self.mode, self.anchor, self.grab) = (Mode::Fit, None, None);
            }
            Cmd::CropShape(s) => {
                if let Some(c) = &mut self.crop {
                    c.take_shape(*s);
                }
            }
            // Nothing takes the picture away while it is cut.
            Cmd::Step(_)
            | Cmd::First
            | Cmd::Last
            | Cmd::Slides
            | Cmd::Delete
            | Cmd::DeleteForGood
            | Cmd::Rename
            | Cmd::Gallery
            | Cmd::Flip
            | Cmd::SaveCopy
                if self.crop.is_some() => {}
            Cmd::Flip => self.turn = self.turn.flip(),
            Cmd::Play if self.picture.moving.is_some() => self.paused = !self.paused,
            Cmd::SaveCopy => {
                let p = self.pixels_as_seen();
                let hwnd = hwnd.0 as isize;
                crate::app::post_outside(move || {
                    let hwnd = HWND(hwnd as *mut _);
                    let Some(to) = crate::files::ask_where_to_save(hwnd, "Picture.png") else { return };
                    std::thread::spawn(move || {
                        let ok = save(&p, &to);
                        crate::app::post(move |a| {
                            a.say(if ok {
                                "Copy saved"
                            } else {
                                "The copy could not be saved there. The picture is as it was."
                            })
                        });
                    });
                });
            }
            _ => return false,
        }
        true
    }

    fn menu(&self) -> Vec<Item> {
        let mut m = vec![
            item(icons::FIT, "Whole picture", "Ctrl+0", Cmd::Fit),
            item(' ', "Real size", "Ctrl+1", Cmd::ZoomTo(1.0)),
            line(),
            item(icons::ROTATE, "Turn right", "R", Cmd::Turn(1)),
            item(' ', "Turn left", "Shift+R", Cmd::Turn(-1)),
            item(icons::FLIP, "Mirror", "M", Cmd::Flip),
            item(icons::CROP, "Crop", "C", Cmd::Crop),
            item(icons::WORDS, "Copy the words in it", "T", Cmd::CopyWords),
            item(icons::SAVE, "Save a copy as you see it...", "Ctrl+S", Cmd::SaveCopy),
            item(icons::WALLPAPER, "Set as background", "", Cmd::Wallpaper),
            item(icons::SLIDES, "Slideshow", "F5", Cmd::Slides),
        ];
        if self.picture.drawing.is_some() {
            m.push(item(icons::CODE, "Show as text", "", Cmd::AsText));
        }
        m
    }

    fn facts(&self) -> Vec<(String, String)> {
        let (w, h) = self.size();
        let mega = w * h / 1e6;
        let size = if mega >= 1.0 { format!("{w} x {h}, {mega:.1} megapixels") } else { format!("{w} x {h}") };
        let mut f = vec![("Size".to_string(), size)];
        f.extend(self.picture.facts.iter().cloned());
        f
    }

    fn moves(&self) -> Option<f64> {
        let told = self.told.map(|t| 0.91 - t.elapsed().as_secs_f64().min(0.9));
        if self.picture.moving.is_none() || self.paused {
            return told;
        }
        Some(self.frame.as_ref().map_or(0.0, |f| f.2.saturating_sub(f.1.elapsed()).as_secs_f64()))
    }

    fn renew(&mut self, carry: Carry) {
        self.tiles.clear();
        self.frame_bitmap = None;
        if let Some(c) = &mut self.close_up {
            c.bitmap = c.bitmap.take().and_then(|b| carry(&b));
        }
    }

    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

/// The ending of the name says which format.
pub fn save(p: &Pixels, to: &std::path::Path) -> bool {
    let mut rgba = p.data.clone();
    for c in rgba.chunks_exact_mut(4) {
        let a = c[3] as u32;
        c.swap(0, 2);
        if a > 0 && a < 255 {
            c[..3].iter_mut().for_each(|v| *v = (*v as u32 * 255 / a).min(255) as u8);
        }
    }
    let Some(image) = image::RgbaImage::from_raw(p.w, p.h, rgba) else { return false };
    let image = image::DynamicImage::ImageRgba8(image);
    let ext = crate::files::ends_with(to);
    let mut out = std::io::Cursor::new(vec![]);
    let made = match ext.as_str() {
        "jpg" | "jpeg" => return windows_jpeg(&image, to),
        "webp" => image.write_to(&mut out, image::ImageFormat::WebP),
        "bmp" => image.to_rgb8().write_to(&mut out, image::ImageFormat::Bmp),
        "tif" | "tiff" => image.write_to(&mut out, image::ImageFormat::Tiff),
        _ => image.write_to(&mut out, image::ImageFormat::Png),
    };
    let to = if ext.is_empty() { to.with_extension("png") } else { to.to_owned() };
    made.is_ok() && std::fs::write(to, out.into_inner()).is_ok()
}

fn windows_jpeg(image: &image::DynamicImage, to: &std::path::Path) -> bool {
    use windows::Win32::Foundation::GENERIC_WRITE;
    use windows::Win32::Graphics::Imaging::*;
    use windows::Win32::System::Com::*;
    use windows::core::*;
    let b = image.to_rgb8();
    let (w, h) = b.dimensions();
    let mut data = b.into_raw();
    data.chunks_exact_mut(3).for_each(|p| p.swap(0, 2));
    let go = || -> Result<()> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let make: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let stream = make.CreateStream()?;
            stream.InitializeFromFilename(&HSTRING::from(to.as_os_str()), GENERIC_WRITE.0)?;
            let e = make.CreateEncoder(&GUID_ContainerFormatJpeg, std::ptr::null())?;
            e.Initialize(&stream, WICBitmapEncoderNoCache)?;
            let (mut f, mut o) = (None, None);
            e.CreateNewFrame(&mut f, &mut o)?;
            let (f, o) = (f.unwrap(), o.unwrap());
            let mut name: Vec<u16> = "ImageQuality\0".encode_utf16().collect();
            let bag = StructuredStorage::PROPBAG2 { pstrName: PWSTR(name.as_mut_ptr()), ..Default::default() };
            o.Write(1, &bag, &windows::Win32::System::Variant::VARIANT::from(0.95f32))?;
            f.Initialize(&o)?;
            f.SetSize(w, h)?;
            let mut format = GUID_WICPixelFormat24bppBGR;
            f.SetPixelFormat(&mut format)?;
            f.WritePixels(h, w * 3, &data)?;
            f.Commit()?;
            e.Commit()
        }
    };
    go().is_ok()
}
