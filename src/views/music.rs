//! How a song is shown: its cover, and under it or beside it all that belongs to it, between the same two edges.

use crate::files::time_words;
use crate::gfx::*;
use crate::lyrics::Lyrics;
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

/// What the thread finds that looks into the file.
type Found = (crate::tags::Tags, Option<Square>);

pub struct Music {
    found: Arc<Mutex<Option<Found>>>,
    tags: crate::tags::Tags,
    cover: Cover,
    bitmap: Option<ID2D1Bitmap1>,
    since: Instant,
    pub lyrics: Lyrics,
    /// MIDI files have no voice in them.
    pub sings: bool,
    /// Why there are no lyrics.
    pub words: String,
    /// Where the lyrics are drawn, and how far they are scrolled.
    page: Rect,
    at: f32,
    /// The hand has scrolled. For a moment they stay there.
    own: Option<Instant>,
    glides: bool,
    /// The height of each line, for this width and this state of the words.
    high: Vec<f32>,
    form: (u32, usize, usize),
}

/// What was moved with the mouse, from 0 to 1, and the second to go to.
#[derive(Default)]
pub struct Moved {
    pub line: Option<f32>,
    pub volume: Option<f32>,
    pub jump: Option<f64>,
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
    pub fn new(path: &Path, sings: bool) -> Music {
        let found = Arc::new(Mutex::new(None));
        let (f, p): (_, PathBuf) = (found.clone(), path.into());
        std::thread::spawn(move || {
            let mut tags = crate::tags::read(&p);
            let own = tags.cover.take().and_then(crate::picture::decode::memory);
            let mut cover = own.and_then(|c| square(c.w, c.h, &c.data));
            // The player knows more kinds of files, but it takes its time.
            if cover.is_none() && !tags.sure {
                cover = crate::preview::cover(&p).and_then(|(w, h, d)| square(w, h, &d));
            }
            *f.lock().unwrap() = Some((tags, cover));
            crate::app::wake();
        });
        Music {
            found,
            tags: Default::default(),
            cover: Cover::Unknown,
            bitmap: None,
            since: Instant::now(),
            lyrics: Lyrics::default(),
            sings,
            words: String::new(),
            page: Rect::default(),
            at: 0.0,
            own: None,
            glides: false,
            high: vec![],
            form: (0, 0, 0),
        }
    }

    pub fn renew(&mut self) {
        self.bitmap = None;
    }

    fn look(&mut self) {
        if let Some((t, c)) = self.found.lock().unwrap().take() {
            if let Some(w) = &t.words {
                self.lyrics = Lyrics::new(w);
            }
            (self.tags, self.cover) = (t, c.map_or(Cover::None, Cover::Some));
        }
    }

    /// Whether there is a cover is not known yet, so it is looked at again soon.
    pub fn waits(&mut self) -> bool {
        self.look();
        self.looks()
    }

    pub fn looks(&self) -> bool {
        matches!(self.cover, Cover::Unknown) && self.since.elapsed().as_secs() < 10
    }

    /// The player says the name of the song a little later than it could be known.
    pub fn fill(&mut self, n: &mut Now, file: &str) {
        self.look();
        // Until it knows better it says the name of the file.
        if n.title == file {
            n.title.clear();
        }
        for (to, from) in
            [(&mut n.title, &self.tags.title), (&mut n.artist, &self.tags.artist), (&mut n.album, &self.tags.album)]
        {
            if to.is_empty() {
                to.clone_from(from);
            }
        }
    }

    /// How soon it has to be drawn again because of the lyrics.
    pub fn moves(&self, playing: bool) -> Option<f64> {
        if self.page.w <= 0.0 {
            return None;
        }
        if self.glides { Some(0.0) } else { (playing || self.own.is_some()).then_some(0.05) }
    }

    /// True when the wheel was over the lyrics.
    pub fn scroll(&mut self, x: f32, y: f32, dy: f32) -> bool {
        let on = self.page.has(x, y) && !self.high.is_empty();
        if on {
            self.at -= dy * 90.0;
            self.own = Some(Instant::now());
        }
        on
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        st: &mut Stage,
        n: &Now,
        title: &str,
        t: f64,
        playing: bool,
        speeds: Vec<Item>,
        heard: Option<f64>,
    ) -> Moved {
        self.look();
        let a = st.area;
        let under = [&n.artist, &n.album].into_iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>();
        let under = under.join(" \u{2014} ");
        let mut moved = Moved::default();
        // The words, the line with its times, the buttons, and the volume.
        let words = if under.is_empty() { 30.0 } else { 52.0 };
        let rest = |volume: bool| 20.0 + 18.0 + 8.0 + 52.0 + if volume { 32.0 } else { 0.0 };
        let all = |volume: bool| words + 10.0 + rest(volume);
        let edge = if a.w < 420.0 { 20.0 } else { 32.0 };
        let below = a.h - all(true) - 24.0 - 8.0 - 24.0;
        let sung = self.sings && st.s.yes("lyrics");
        self.page = Rect::default();
        // With lyrics the cover with all that belongs to it is a column at the left, or a line at the top.
        let column = sung && a.w >= 760.0 && below >= 96.0;
        if sung && !column {
            let wide = (a.w - 2.0 * edge).min(640.0).round();
            let x = (a.x + (a.w - wide) / 2.0).round();
            let small = if a.h > 380.0 { 56.0 } else { 0.0 };
            let top = a.y + 8.0;
            if small > 0.0 {
                self.draw_cover(st, rect(x, top, small, small), 6.0);
            }
            let left = if small > 0.0 { x + small + 14.0 } else { x };
            let y = if small > 0.0 { top + (small - words) / 2.0 } else { top };
            self.draw_names(st, title, &under, rect(left, y, x + wide - left, words));
            let volume = a.h > 480.0;
            let foot = a.bottom() - rest(volume) - 14.0;
            self.draw_controls(st, n, rect(x, foot, wide, 0.0), t, playing, speeds, volume, &mut moved);
            let from = top + small.max(words) + 14.0;
            moved.jump = self.draw_lyrics(st, rect(x, from, wide, foot - from - 12.0), t, heard, 24.0);
            return moved;
        }
        let beside = !sung && a.w > 600.0 && a.w > a.h * 1.25;
        let (cover, wide, x, y, volume);
        if beside {
            let side = (a.h - 2.0 * edge).min(a.w * 0.46).min(520.0).round();
            wide = (a.w - side - edge * 2.0 - 40.0).min(440.0).round();
            let left = (a.x + (a.w - side - 40.0 - wide) / 2.0).round();
            cover = rect(left, (a.y + (a.h - side) / 2.0).round(), side, side);
            (x, volume) = (cover.right() + 40.0, all(true) <= a.h - 16.0);
            y = (a.y + (a.h - all(volume)) / 2.0).round();
        } else {
            // Everything has the width of the cover, but never so little that the buttons don't fit.
            let most = if column { (a.w * 0.4).min(440.0) } else { (a.w - 2.0 * edge).min(560.0) };
            let side = below.min(most).round();
            wide = side.max(320.0).min(a.w - 2.0 * edge).round();
            x = if column { a.x + edge + 8.0 } else { (a.x + (a.w - wide) / 2.0).round() };
            let seen = side >= 96.0;
            volume = seen || all(true) <= a.h - 16.0;
            let high = all(volume) + if seen { side + 24.0 } else { 0.0 };
            let top = (a.y + (a.h - high) / 2.0).round();
            cover = rect((x + (wide - side) / 2.0).round(), top, if seen { side } else { 0.0 }, side);
            y = if seen { cover.bottom() + 24.0 } else { top };
        }
        if cover.w >= 96.0 {
            self.draw_cover(st, cover, 10.0);
        }
        self.draw_names(st, title, &under, rect(x, y, wide, words));
        self.draw_controls(st, n, rect(x, y + words + 10.0, wide, 0.0), t, playing, speeds, volume, &mut moved);
        if column {
            let left = x + wide + 56.0;
            let page = rect(left, a.y + 8.0, (a.right() - left - edge).min(760.0), a.h - 24.0);
            moved.jump = self.draw_lyrics(st, page, t, heard, if a.w > 1100.0 { 32.0 } else { 26.0 });
        }
        moved
    }

    /// The name with who made it, and at the right the buttons for the lyrics and for more.
    fn draw_names(&self, st: &mut Stage, title: &str, under: &str, r: Rect) {
        let (ink, quiet) = (st.pen.t.text, st.pen.t.quiet);
        let mut tools = vec![tool(icons::MORE, "More", Cmd::More(Rect::default()))];
        if self.sings {
            let on = st.s.yes("lyrics");
            tools.insert(
                0,
                Tool::Button { icon: icons::LYRICS, name: "Lyrics (C)", on, enabled: true, cmd: Cmd::Captions },
            );
        }
        let room = tools.len() as f32 * 32.0 - 4.0;
        let wide = r.w - room - 8.0;
        st.pen.p.text(st.pen.g, title, SUBTITLE, rect(r.x, r.y, wide, 28.0), Align::Left, ink);
        st.pen.p.text(st.pen.g, under, TEXT, rect(r.x, r.y + 28.0, wide, 22.0), Align::Left, quiet);
        st.row(tools, r.right() - room, r.y + (r.h - 34.0) / 2.0);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_controls(
        &self,
        st: &mut Stage,
        n: &Now,
        r: Rect,
        t: f64,
        playing: bool,
        speeds: Vec<Item>,
        volume: bool,
        moved: &mut Moved,
    ) {
        let (x, mut y, wide) = (r.x, r.y, r.w);
        let quiet = st.pen.t.quiet;
        let long = n.length;
        moved.line = line(&mut st.pen, "timeline", (t / long.max(0.001)) as f32, rect(x, y, wide, 20.0), "Position");
        // While it is held the time is the one it would go to.
        let t = moved.line.map_or(t, |v| v as f64 * long);
        y += 20.0;
        st.pen.p.text(st.pen.g, &time_words(t.min(long)), SMALL, rect(x, y, 80.0, 18.0), Align::Left, quiet);
        let left = if long > 0.0 { format!("-{}", time_words((long - t).max(0.0))) } else { String::new() };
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
        sign(st, icons::BEFORE, 19.0, side(middle - 74.0), "Previous song (Page up)", Cmd::Step(-1));
        sign(st, icons::AFTER, 19.0, side(middle + 74.0), "Next song (Page down)", Cmd::Step(1));
        let words = Tool::Words {
            text: format!("{}x", n.speed.max(0.01)),
            width: 40.0,
            name: "Speed",
            cmd: Cmd::Menu(speeds, Rect::default()),
        };
        let on = st.s.yes("shuffle");
        let any = Tool::Button { icon: icons::SHUFFLE, name: "Shuffle", on, enabled: true, cmd: Cmd::Shuffle };
        st.row(vec![words, any], x - 10.0, y + 10.0);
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
    }

    /// The words of the song. The line that is sung is bright. A click on one goes there.
    fn draw_lyrics(&mut self, st: &mut Stage, r: Rect, t: f64, heard: Option<f64>, size: f32) -> Option<f64> {
        if r.h < 40.0 {
            return None;
        }
        self.page = r;
        let font = Font { size, weight: 700, kind: FontKind::Text };
        let plain = self.lyrics.plain().to_vec();
        let ink = st.pen.t.text;
        let many = if plain.is_empty() { self.lyrics.lines.len() } else { plain.len() };
        if many == 0 {
            self.high.clear();
            self.glides = false;
            let words = match heard {
                Some(p) if p > 0.0 => format!("Listening to the song, {:.0}%", (p * 100.0).min(99.0)),
                Some(_) => "Listening to the song".into(),
                None if !self.words.is_empty() => self.words.clone(),
                None if self.lyrics.done => "No words were heard in this song".into(),
                None => return None,
            };
            st.pen.p.lines(
                st.pen.g,
                &words,
                Font { weight: 600, ..font },
                rect(r.x, r.y + r.h * 0.3, r.w, r.h),
                Align::Left,
                ink.alpha(0.4),
            );
            return None;
        }
        let gap = (size * 0.75).round();
        let form = (r.w.to_bits() ^ size.to_bits(), self.lyrics.changes, many);
        if self.form != form {
            let of = |s: &str| if s.is_empty() { size * 1.2 } else { st.pen.g.height(s, font, r.w).ceil() };
            self.high = if plain.is_empty() {
                self.lyrics.lines.iter().map(|l| of(&l.text)).collect()
            } else {
                plain.iter().map(|l| of(l)).collect()
            };
        }
        let now = if plain.is_empty() { self.lyrics.now(t) } else { None };
        let tops: Vec<f32> = self.high.iter().scan(0.0, |y, h| Some(std::mem::replace(y, *y + h + gap))).collect();
        let last = tops.last().copied().unwrap_or(0.0);
        // The line that is sung stays a little above the middle.
        let start = r.h * 0.32;
        if self.own.is_some_and(|o| !plain.is_empty() || o.elapsed().as_secs_f32() < 3.0) {
            self.glides = false;
        } else {
            self.own = None;
            let to = if plain.is_empty() { now.map_or(0.0, |n| tops[n]) } else { start - 12.0 };
            let rest = to - self.at;
            // The first time, after new lines, and after a jump over many it is there at once.
            let near = self.form == form && rest.abs() < r.h * 1.2 && st.pen.ui.glide;
            self.at += if near && rest.abs() > 0.5 { rest * (1.0 - (-st.pen.ui.dt * 14.0).exp()) } else { rest };
            self.glides = (to - self.at).abs() > 0.5;
        }
        self.form = form;
        self.at = self.at.clamp(0.0, if plain.is_empty() { last } else { last.max(start - 12.0) });
        let mut jump = None;
        st.pen.p.clip(r);
        for (i, (top, high)) in tops.iter().zip(&self.high).enumerate() {
            let y = (r.y + start + top - self.at).round();
            if y + high < r.y || y > r.bottom() {
                continue;
            }
            // It fades out at the upper and lower edge, and is not cut.
            let edge = ((y + high * 0.5 - r.y) / 48.0).min((r.bottom() - y - high * 0.5) / 48.0).clamp(0.0, 1.0);
            let Some(l) = self.lyrics.lines.get(i).filter(|_| plain.is_empty()) else {
                st.pen.p.lines(
                    st.pen.g,
                    &plain[i],
                    font,
                    rect(r.x, y, r.w, *high),
                    Align::Left,
                    ink.alpha(0.85 * edge),
                );
                continue;
            };
            let key = id(("lyric", i));
            let hit = rect(r.x - 10.0, y - gap * 0.3, r.w + 10.0, high + gap * 0.6).overlap(&r);
            if hit.h > 4.0 {
                st.pen.ui.add(key, hit, Role::Button, if l.text.is_empty() { "Music" } else { &l.text });
            }
            let on = now == Some(i);
            let much = if on {
                1.0
            } else if st.pen.ui.hot == key {
                0.7
            } else {
                0.32
            };
            if l.text.is_empty() {
                // Three dots that fill up until somebody sings again.
                let part = if on { ((t - l.from) / (l.to - l.from).max(0.1)) as f32 } else { 0.0 };
                for k in 0..3 {
                    let full = (part * 3.0 - k as f32).clamp(0.0, 1.0);
                    let x = r.x + size * (0.2 + 0.55 * k as f32);
                    st.pen.p.dot(x, y + high / 2.0, size * 0.17, ink.alpha((0.32 + 0.68 * full) * edge));
                }
            } else {
                st.pen.p.lines(st.pen.g, &l.text, font, rect(r.x, y, r.w, *high), Align::Left, ink.alpha(much * edge));
            }
            st.pen.ring(key, hit, 6.0);
            if st.pen.ui.was_clicked(key) {
                jump = Some(l.from);
                self.own = None;
            }
        }
        st.pen.p.unclip();
        jump
    }

    fn draw_cover(&mut self, st: &mut Stage, r: Rect, round: f32) {
        if let Cover::Some(c) = &self.cover {
            if self.bitmap.is_none() {
                let props = pixel_props(D2D1_ALPHA_MODE_IGNORE, D2D1_BITMAP_OPTIONS_NONE);
                let size = D2D_SIZE_U { width: c.side, height: c.side };
                let b =
                    unsafe { st.pen.p.dc.CreateBitmap(size, Some(c.data.as_ptr() as *const _), c.side * 4, &props) };
                self.bitmap = b.ok();
            }
            if let Some(b) = &self.bitmap {
                st.pen.p.picture(b, r, round);
            }
        } else {
            st.pen.p.round(r, round, st.pen.t.card);
            // Before it is known, a note would only flicker.
            if matches!(self.cover, Cover::None) {
                st.pen.p.icon(st.pen.g, icons::MUSIC, (r.w * 0.3).round(), r, st.pen.t.muted);
            }
        }
        // So that a cover in the color of the page still has an edge.
        st.pen.p.outline(r, round, 1.0, st.pen.t.text.alpha(0.08));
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
