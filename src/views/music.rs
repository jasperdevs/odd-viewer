//! How a song is shown: its cover, and under it or beside it all that belongs to it, between the same two edges.

use crate::files::time_words;
use crate::gfx::*;
use crate::mpv::Now;
use crate::ui::*;
use crate::view::*;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;

/// A square picture, in blue, green, red, and one more that is not used.
struct Square {
    side: u32,
    data: Vec<u8>,
}

/// Not looked for yet, none there, or there.
enum Cover {
    Unknown,
    None,
    Some(Square),
}

pub struct Music {
    found: Arc<Mutex<Option<Cover>>>,
    cover: Cover,
    bitmap: Option<ID2D1Bitmap1>,
    since: Instant,
}

/// What was moved with the mouse, from 0 to 1.
#[derive(Default)]
pub struct Moved {
    pub line: Option<f32>,
    pub volume: Option<f32>,
}

/// The middle of it, because covers are square. Those of videos have bars at both sides.
fn square(w: u32, h: u32, d: &[u8]) -> Option<Square> {
    const MOST: u32 = 1200;
    let side = w.min(h);
    if side == 0 || d.len() < w as usize * h as usize * 4 {
        return None;
    }
    let (x, y) = ((w - side) / 2, (h - side) / 2);
    let mut data = Vec::with_capacity(side as usize * side as usize * 4);
    for row in y..y + side {
        let from = (row as usize * w as usize + x as usize) * 4;
        data.extend_from_slice(&d[from..from + side as usize * 4]);
    }
    if side <= MOST {
        return Some(Square { side, data });
    }
    let i = image::RgbaImage::from_raw(side, side, data)?;
    let i = image::imageops::resize(&i, MOST, MOST, image::imageops::FilterType::Triangle);
    Some(Square { side: MOST, data: i.into_raw() })
}

/// A thin line that fills up. It gets thicker under the mouse. Says where it was taken to while it is held.
fn line(pen: &mut Pen, key: &str, at: f32, r: Rect, name: &str) -> Option<f32> {
    let key = id(key);
    pen.ui.add(key, r, Role::Slider, name);
    pen.ui.state(None, at);
    let held = pen.ui.active == key;
    let to = ((pen.ui.x - r.x) / r.w.max(1.0)).clamp(0.0, 1.0);
    let at = if held { to } else { at.clamp(0.0, 1.0) };
    let over = held || (pen.ui.hot == key && pen.ui.active == 0);
    let h = if over { 8.0 } else { 5.0 };
    let l = rect(r.x, r.y + (r.h - h) / 2.0, r.w, h);
    pen.p.round(l, h / 2.0, pen.t.text.alpha(0.2));
    if at > 0.0 {
        let c = if pen.t.contrast { pen.t.accent } else { pen.t.text.alpha(if over { 1.0 } else { 0.8 }) };
        pen.p.round(rect(l.x, l.y, (l.w * at).max(h), h), h / 2.0, c);
    }
    pen.ring(key, r, 4.0);
    held.then_some(to)
}

/// A large sign without a ground of its own.
fn sign(st: &mut Stage, icon: char, size: f32, r: Rect, name: &str, c: Cmd) {
    let key = id(("song", name));
    let pen = &mut st.pen;
    pen.ui.add(key, r, Role::Button, name);
    if pen.ui.hot == key {
        pen.p.round(r, 8.0, pen.t.hover);
    }
    let down = pen.ui.active == key;
    let ink = pen.t.text.alpha(if down { 0.6 } else { 1.0 });
    if matches!(icon, icons::BEFORE | icons::AFTER) {
        // Two full arrows, one after the other. Windows only has an outline for this.
        let (x, y) = r.center();
        if icon == icons::BEFORE {
            pen.p.mirror(x);
        }
        for by in [-size * 0.42, size * 0.42] {
            pen.p.icon(pen.g, icons::PLAY_FULL, size, rect(x + by - size, y - size, size * 2.0, size * 2.0), ink);
        }
        pen.p.shift(0.0, 0.0);
    } else {
        pen.p.icon(pen.g, icon, size, r, ink);
    }
    pen.ring(key, r, 8.0);
    pen.ui.tip(key, r, name);
    if pen.ui.was_clicked(key) {
        st.cmds.push(c);
    }
}

impl Music {
    pub fn new(path: &Path) -> Music {
        let found = Arc::new(Mutex::new(None));
        let (f, p): (_, PathBuf) = (found.clone(), path.into());
        std::thread::spawn(move || {
            let c = crate::preview::cover(&p).and_then(|(w, h, d)| square(w, h, &d));
            *f.lock().unwrap() = Some(c.map_or(Cover::None, Cover::Some));
            crate::app::wake();
        });
        Music { found, cover: Cover::Unknown, bitmap: None, since: Instant::now() }
    }

    pub fn renew(&mut self) {
        self.bitmap = None;
    }

    /// Whether there is a cover is not known yet, so it is looked at again soon.
    pub fn waits(&self) -> bool {
        matches!(self.cover, Cover::Unknown) && self.since.elapsed().as_secs() < 10
    }

    pub fn draw(&mut self, st: &mut Stage, n: &Now, title: &str, t: f64, playing: bool, speeds: Vec<Item>) -> Moved {
        if let Some(c) = self.found.lock().unwrap().take() {
            self.cover = c;
        }
        let a = st.area;
        let under = [&n.artist, &n.album].into_iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>();
        let under = under.join(" \u{2014} ");
        // The words, the line with its times, the buttons, and the volume.
        let words = if under.is_empty() { 30.0 } else { 52.0 };
        let all = |volume: bool| words + 10.0 + 20.0 + 18.0 + 8.0 + 52.0 + if volume { 32.0 } else { 0.0 };
        let edge = if a.w < 420.0 { 20.0 } else { 32.0 };
        let below = a.h - all(true) - 24.0 - 8.0 - 24.0;
        let beside = a.w > 600.0 && a.w > a.h * 1.25;
        let (cover, wide, x, mut y, volume);
        if beside {
            let side = (a.h - 2.0 * edge).min(a.w * 0.46).min(520.0).round();
            wide = (a.w - side - edge * 2.0 - 40.0).min(440.0).round();
            let left = (a.x + (a.w - side - 40.0 - wide) / 2.0).round();
            cover = rect(left, (a.y + (a.h - side) / 2.0).round(), side, side);
            (x, volume) = (cover.right() + 40.0, all(true) <= a.h - 16.0);
            y = (a.y + (a.h - all(volume)) / 2.0).round();
        } else {
            // Everything has the width of the cover, but never so little that the buttons don't fit.
            let side = below.min(a.w - 2.0 * edge).min(560.0).round();
            wide = side.max(320.0).min(a.w - 2.0 * edge).round();
            x = (a.x + (a.w - wide) / 2.0).round();
            let seen = side >= 96.0;
            volume = seen || all(true) <= a.h - 16.0;
            let high = all(volume) + if seen { side + 24.0 } else { 0.0 };
            let top = (a.y + (a.h - high) / 2.0).round();
            cover = rect((a.x + (a.w - side) / 2.0).round(), top, if seen { side } else { 0.0 }, side);
            y = if seen { cover.bottom() + 24.0 } else { top };
        }
        if cover.w >= 96.0 {
            self.draw_cover(st, cover);
        }
        let (ink, quiet) = (st.pen.t.text, st.pen.t.quiet);
        let room = wide - 40.0;
        st.pen.p.text(st.pen.g, title, SUBTITLE, rect(x, y, room, 28.0), Align::Left, ink);
        st.pen.p.text(st.pen.g, &under, TEXT, rect(x, y + 28.0, room, 22.0), Align::Left, quiet);
        let more = tool(icons::MORE, "More", Cmd::More(Rect::default()));
        st.row(vec![more], x + wide - 28.0, y + (words - 34.0) / 2.0);
        y += words + 10.0;

        let mut moved = Moved::default();
        let long = n.length;
        moved.line = line(&mut st.pen, "timeline", (t / long.max(0.001)) as f32, rect(x, y, wide, 20.0), "Position");
        // While it is held the time is the one it would go to.
        let t = moved.line.map_or(t, |v| v as f64 * long);
        y += 20.0;
        st.pen.p.text(st.pen.g, &time_words(t.min(long)), SMALL, rect(x, y, 80.0, 18.0), Align::Left, quiet);
        let left = format!("-{}", time_words((long - t).max(0.0)));
        let end = rect(x + wide - 80.0, y, 80.0, 18.0);
        st.pen.p.text(st.pen.g, &left, SMALL, end, Align::Right, quiet);
        y += 18.0 + 8.0;

        let middle = (x + wide / 2.0).round();
        let (icon, name) = match (n.ended, playing) {
            (true, _) => (icons::PLAY_FULL, "Play again (Space)"),
            (_, true) => (icons::PAUSE_FULL, "Pause (Space)"),
            _ => (icons::PLAY_FULL, "Play (Space)"),
        };
        sign(st, icon, 34.0, rect(middle - 26.0, y, 52.0, 52.0), name, Cmd::Play);
        let side = |at: f32| rect(at - 22.0, y + 4.0, 44.0, 44.0);
        sign(st, icons::BEFORE, 19.0, side(middle - 74.0), "Previous file (Page up)", Cmd::Step(-1));
        sign(st, icons::AFTER, 19.0, side(middle + 74.0), "Next file (Page down)", Cmd::Step(1));
        let words = Tool::Words {
            text: format!("{}x", n.speed.max(0.01)),
            width: 40.0,
            name: "Speed",
            cmd: Cmd::Menu(speeds, Rect::default()),
        };
        st.row(vec![words], x - 10.0, y + 10.0);
        let again = Tool::Button { icon: icons::REPEAT, name: "Loop", on: n.repeat, enabled: true, cmd: Cmd::Repeat };
        st.row(vec![again], x + wide - 28.0, y + 10.0);
        y += 52.0;
        if volume {
            let silent = n.muted || n.volume < 0.5;
            let sound = tool(if silent { icons::MUTE } else { icons::VOLUME }, "Mute (M)", Cmd::Mute);
            st.row(vec![sound], x - 8.0, y);
            let v = if silent { 0.0 } else { n.volume as f32 / 100.0 };
            moved.volume = line(&mut st.pen, "volume", v.min(1.0), rect(x + 32.0, y, wide - 32.0, 32.0), "Volume");
        }
        moved
    }

    fn draw_cover(&mut self, st: &mut Stage, r: Rect) {
        const ROUND: f32 = 10.0;
        if let Cover::Some(c) = &self.cover {
            if self.bitmap.is_none() {
                let props = pixel_props(D2D1_ALPHA_MODE_IGNORE, D2D1_BITMAP_OPTIONS_NONE);
                let size = D2D_SIZE_U { width: c.side, height: c.side };
                let b =
                    unsafe { st.pen.p.dc.CreateBitmap(size, Some(c.data.as_ptr() as *const _), c.side * 4, &props) };
                self.bitmap = b.ok();
            }
            if let Some(b) = &self.bitmap {
                st.pen.p.picture(b, r, ROUND);
            }
        } else {
            st.pen.p.round(r, ROUND, st.pen.t.card);
            // Before it is known, a note would only flicker.
            if matches!(self.cover, Cover::None) {
                st.pen.p.icon(st.pen.g, icons::MUSIC, (r.w * 0.3).round(), r, st.pen.t.muted);
            }
        }
        // So that a cover in the color of the page still has an edge.
        st.pen.p.outline(r, ROUND, 1.0, st.pen.t.text.alpha(0.08));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wide_cover_becomes_square() {
        let d: Vec<u8> = (0..4 * 2).flat_map(|i| [i as u8, 0, 0, 255]).collect();
        let s = square(4, 2, &d).unwrap();
        assert_eq!((s.side, s.data[0], s.data[4], s.data[8]), (2, 1, 2, 5));
        assert!(square(0, 5, &[]).is_none());
    }
}
