//! A video or a sound. The picture itself is drawn by the player, under the window. Here is only what lies over it.

use crate::files::{Kind, time_words};
use crate::gfx::*;
use crate::mpv::{Now, Player};
use crate::settings::Settings;
use crate::theme::*;
use crate::ui::*;
use crate::view::*;
use crate::views::music::Music;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Instant;
use windows::Win32::Foundation::HWND;

pub struct VideoView {
    pub player: Rc<Player>,
    path: PathBuf,
    kind: Kind,
    now: Now,
    number: u64,
    /// Where the hand is on the line, until the player is there too.
    wanted: Option<(f64, Instant)>,
    dragging: bool,
    was_playing: bool,
    last_jump: Instant,
    zoom: f64,
    pan: (f64, f64),
    grab: Option<(f32, f32, (f64, f64))>,
    room: (f32, f32),
    turn: i32,
    shown: Option<(String, Instant)>,
    /// What it begins with, until the player itself has a picture.
    first: Option<crate::preview::Shot>,
    first_bitmap: Option<windows::Win32::Graphics::Direct2D::ID2D1Bitmap1>,
    preview: Option<crate::preview::Preview>,
    preview_bitmap: Option<(f64, windows::Win32::Graphics::Direct2D::ID2D1Bitmap1)>,
    remember: bool,
    subtitles_off: bool,
    words_up: bool,
    /// What the player was asked for last while the line is held, and if it is the very picture.
    asked: Option<(f64, bool)>,
    /// The button went down on the video, and the mouse has not moved since.
    clicked: bool,
    /// Twice as fast while it is held: the speed before, and if it was paused.
    fast: Option<(f64, bool)>,
    moved: Instant,
    /// Captions in the making, and how far they are.
    captions: Option<(crate::captions::Job, f64)>,
    captions_read: Instant,
    looked: bool,
    music: Option<Music>,
    /// What Windows says about its size, until the player knows.
    pub guess: Option<(f32, f32)>,
}

/// What the captions are called in the list.
const MADE: &str = "Made from the sound";

const SPEEDS: [f64; 8] = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0];

impl VideoView {
    pub fn new(player: Rc<Player>, path: &Path, sound: Option<&Path>, kind: Kind, s: &Settings) -> VideoView {
        let start = if s.yes("remember") { s.place_of(path) } else { 0.0 };
        player.set_text("vid", "auto");
        // A cover is drawn here, with everything around it.
        player.set_text("audio-display", if kind == Kind::Audio { "no" } else { "embedded-first" });
        player.set_text("sid", if s.yes("subtitles") { "auto" } else { "no" });
        player.set_text("aid", "auto");
        player.set_number("video-zoom", 0.0);
        player.set_number("video-pan-x", 0.0);
        player.set_number("video-pan-y", 0.0);
        player.set_text("video-rotate", "0");
        player.set_text("loop-file", if s.yes("repeat") { "inf" } else { "no" });
        player.set_number("speed", 1.0);
        let (top, bottom) = if kind == Kind::Audio { (0.1, 0.34) } else { (0.0, 0.0) };
        player.set_number("video-margin-ratio-top", top);
        player.set_number("video-margin-ratio-bottom", bottom);
        let number = player.open(sound.unwrap_or(path), start);
        VideoView {
            now: player.now(),
            player,
            path: path.to_owned(),
            kind,
            number,
            wanted: None,
            dragging: false,
            was_playing: false,
            last_jump: Instant::now(),
            zoom: 0.0,
            pan: (0.0, 0.0),
            grab: None,
            room: (1.0, 1.0),
            turn: 0,
            shown: None,
            first: None,
            first_bitmap: None,
            preview: None,
            preview_bitmap: None,
            remember: s.yes("remember"),
            subtitles_off: !s.yes("subtitles"),
            words_up: false,
            captions: None,
            captions_read: Instant::now(),
            looked: false,
            music: (kind == Kind::Audio).then(|| Music::new(path, sound.is_none())),
            asked: None,
            clicked: false,
            fast: None,
            moved: Instant::now(),
            guess: None,
        }
    }

    fn time(&self) -> f64 {
        match self.wanted {
            Some((t, _)) => t,
            None => self.player.time(),
        }
    }

    /// Where it was left, if that is worth going back to.
    pub fn place(&self) -> Option<(PathBuf, f64)> {
        let (n, t) = (self.player.now(), self.player.time());
        if !self.remember || n.length < 120.0 || n.number != self.number {
            return None;
        }
        let worth = t > 15.0 && t < n.length - 15.0 && !n.ended;
        Some((self.path.clone(), if worth { t } else { 0.0 }))
    }

    pub fn playing(&self) -> bool {
        // Asked directly, because nothing is drawn while the window is minimized.
        let n = self.player.now();
        !n.paused && !n.ended && !n.idle && n.trouble.is_none()
    }

    pub fn first_picture(&mut self, shot: crate::preview::Shot) {
        if self.is_dark() {
            self.guess = self.guess.or(Some((shot.1 as f32, shot.2 as f32)));
            self.first = Some(shot);
        }
    }

    /// Its first picture is not there yet, and nothing has gone wrong.
    pub fn is_dark(&self) -> bool {
        let n = self.player.now();
        self.first.is_none() && (n.number != self.number || !n.started && n.trouble.is_none())
    }

    /// It has come to its end, and does not start again by itself.
    pub fn over(&self) -> bool {
        let n = self.player.now();
        n.number == self.number && n.started && n.ended && !n.repeat && !self.dragging && n.trouble.is_none()
    }

    /// It only waits while the line is held, so the button stays as it is.
    fn seems_playing(&self) -> bool {
        self.playing() || (self.dragging && self.was_playing)
    }

    fn jump(&mut self, to: f64, exact: bool) {
        let to = to.clamp(0.0, (self.now.length - 0.05).max(0.0));
        self.wanted = Some((to, Instant::now()));
        self.last_jump = Instant::now();
        let how = if exact { "absolute+exact" } else { "absolute+keyframes" };
        self.player.tell(&["seek", &format!("{to:.3}"), how]);
    }

    fn tell(&mut self, words: String) {
        self.shown = Some((words, Instant::now()));
    }

    /// Only sound. Some files with the name of a sound have a real picture in them.
    fn is_music(&self) -> bool {
        self.music.is_some() && !self.now.picture
    }

    pub fn is_fast(&self) -> bool {
        self.fast.is_some()
    }

    /// The button is down on the video, and the mouse has not moved since.
    pub fn is_held(&self) -> bool {
        self.clicked && self.kind == Kind::Video
    }

    /// Twice as fast, and back to how it was.
    pub fn set_fast(&mut self, on: bool) {
        if on {
            self.fast = Some((self.now.speed, self.now.paused));
            // Letting go is no click any more, and moves nothing.
            (self.clicked, self.grab) = (false, None);
            self.player.set_number("speed", self.now.speed.max(2.0));
            self.player.set("pause", false);
        } else if let Some((speed, paused)) = self.fast.take() {
            self.player.set_number("speed", speed);
            // The sign goes with the finger.
            self.shown = None;
            if paused {
                self.player.set("pause", true);
            }
        }
    }

    pub fn is_zoomed(&self) -> bool {
        self.zoom > 0.0
    }

    fn apply_zoom(&mut self) {
        let most = ((2f64.powf(self.zoom) - 1.0) / 2f64.powf(self.zoom) / 2.0).max(0.0);
        self.pan = (self.pan.0.clamp(-most, most), self.pan.1.clamp(-most, most));
        self.player.set_number("video-zoom", self.zoom);
        self.player.set_number("video-pan-x", self.pan.0);
        self.player.set_number("video-pan-y", self.pan.1);
    }

    fn of_kind(&self, kind: &str) -> Vec<crate::mpv::Track> {
        self.now.tracks.iter().filter(|t| t.kind == kind).cloned().collect()
    }

    fn wish(&self) -> crate::captions::Wish {
        let track = self.now.tracks.iter().find(|t| t.kind == "audio" && t.on).map(|t| t.id);
        crate::captions::Wish { track, language: None, song: self.music.is_some() }
    }

    fn made(&self) -> Option<crate::mpv::Track> {
        self.now.tracks.iter().find(|t| t.kind == "sub" && t.name.contains(MADE)).cloned()
    }

    /// Takes what was made before, or starts to listen.
    fn make_captions(&mut self) {
        if !self.now.tracks.iter().any(|t| t.kind == "audio") {
            return self.tell("This video has no sound".into());
        }
        let wish = self.wish();
        if let Some(p) = crate::captions::kept(&self.path, &wish) {
            return self.take_captions(&p, true);
        }
        if !crate::captions::missing().is_empty() {
            return crate::app::post(|a| a.ask_for_captions());
        }
        match self.listen() {
            Ok(()) => self.tell("Listening. The first words come in a few seconds".into()),
            Err(why) => self.tell(why),
        }
    }

    fn listen(&mut self) -> Result<(), String> {
        let number = self.number;
        let news = move |n| {
            crate::app::post(move |a| {
                if let Some(v) = a.view.as_mut().and_then(|v| v.as_any().downcast_mut::<VideoView>())
                    && v.number == number
                {
                    v.hear(n);
                    crate::app::wake();
                }
            });
        };
        let job = crate::captions::start(&self.path, self.time(), &self.wish(), news)?;
        self.captions = Some((job, 0.0));
        Ok(())
    }

    /// The words of this song. The ones it brings along come first, then what was heard before, and then it listens.
    pub fn begin_lyrics(&mut self, ask: bool) {
        let wish = self.wish();
        let Some(m) = &mut self.music else { return };
        if m.lyrics.exact || m.lyrics.done || self.captions.is_some() || !m.sings {
            return;
        }
        if let Some(p) = crate::captions::kept(&self.path, &wish) {
            m.lyrics.finish(crate::captions::read(&p));
        } else if !crate::captions::missing().is_empty() {
            m.words = "Lyrics need the parts for captions. Press C twice to get them".into();
            if ask {
                crate::app::post(|a| a.ask_for_captions());
            }
        } else if let Err(why) = self.listen()
            && let Some(m) = &mut self.music
        {
            m.words = why;
        }
    }

    fn hear_song(&mut self, n: crate::captions::News) {
        use crate::captions::News::*;
        let (Some(m), Some((_, done))) = (&mut self.music, &mut self.captions) else { return };
        match n {
            Heard(s) => *done = s,
            Line(l) => m.lyrics.add(l),
            Done(p) => {
                m.lyrics.finish(crate::captions::read(&p));
                self.captions = None;
            }
            Failed(why) => {
                m.words = why;
                self.captions = None;
            }
        }
    }

    pub fn waits_for_cover(&mut self) -> bool {
        self.music.as_mut().is_some_and(|m| m.waits())
    }

    fn take_captions(&mut self, p: &Path, show: bool) {
        if std::fs::metadata(p).is_ok_and(|m| m.len() == 0) {
            return self.tell("Nobody speaks in this video".into());
        }
        if let Some(old) = self.made() {
            self.player.tell(&["sub-remove", &old.id.to_string()]);
        }
        self.player.tell(&["sub-add", &p.to_string_lossy(), if show { "select" } else { "auto" }, MADE]);
    }

    fn hear(&mut self, n: crate::captions::News) {
        if self.music.is_some() {
            return self.hear_song(n);
        }
        use crate::captions::News::*;
        let Some((job, done)) = &mut self.captions else { return };
        match n {
            Heard(s) => *done = s,
            Line(_) => {
                let file = job.file.clone();
                self.now = self.player.now();
                match self.made() {
                    // The player says a little later that it has them.
                    None if self.captions_read.elapsed().as_millis() > 1500 => {
                        self.captions_read = Instant::now();
                        self.take_captions(&file, true);
                    }
                    Some(t) if t.on && self.captions_read.elapsed().as_millis() > 700 => {
                        self.captions_read = Instant::now();
                        self.player.tell(&["sub-reload", &t.id.to_string()]);
                    }
                    _ => {}
                }
            }
            Done(p) => {
                self.captions = None;
                self.now = self.player.now();
                let show = self.made().is_none_or(|t| t.on);
                self.take_captions(&p, show);
            }
            Failed(why) => {
                self.captions = None;
                self.tell(why);
            }
        }
    }

    fn subtitle_items(&self) -> Vec<Item> {
        let subs = self.of_kind("sub");
        let none = !subs.iter().any(|t| t.on);
        let mut m = vec![Item { on: none, ..item(' ', "No subtitles", "", Cmd::Subtitle(0)) }];
        m.extend(subs.into_iter().map(|t| Item { on: t.on, ..item(' ', &t.name, "", Cmd::Subtitle(t.id)) }));
        m.push(line());
        m.push(match &self.captions {
            Some((_, done)) => {
                let percent = (done / self.now.length.max(1.0) * 100.0).min(99.0);
                item(icons::CLOSE, &format!("Stop making captions, {percent:.0}%"), "", Cmd::Captions)
            }
            None => item(icons::CAPTIONS, "Make captions from the sound", "", Cmd::Captions),
        });
        m.push(item(icons::FOLDER, "Choose a file...", "", Cmd::SubtitleFile));
        let sounds = self.of_kind("audio");
        if sounds.len() > 1 {
            m.push(line());
            m.extend(sounds.into_iter().map(|t| Item { on: t.on, ..item(' ', &t.name, "", Cmd::Sound(t.id)) }));
        }
        m
    }

    fn timeline(&mut self, st: &mut Stage, r: Rect) {
        let long = self.now.length.max(0.001);
        let hour = if long >= 3600.0 { 58.0 } else { 40.0 };
        let t = self.time().min(long);
        let quiet = st.pen.t.text;
        st.pen.p.text(st.pen.g, &time_words(t), SMALL, rect(r.x, r.y, hour, r.h), Align::Center, quiet);
        st.pen.p.text(
            st.pen.g,
            &time_words(self.now.length),
            SMALL,
            rect(r.right() - hour, r.y, hour, r.h),
            Align::Center,
            quiet,
        );
        let line = rect(r.x + hour + 6.0, r.y, r.w - 2.0 * hour - 12.0, r.h);
        if line.w < 30.0 {
            return;
        }
        let key = id("timeline");
        let moved = st.pen.slider("timeline", (t / long) as f32, line, "Position", 4.0);
        self.follow(st, moved, t, long);
        // What is there, before you go there.
        if st.pen.ui.hot == key || self.dragging {
            let x = st.pen.ui.x.clamp(line.x, line.right());
            st.pen.p.round(rect(x - 1.0, line.y + line.h / 2.0 - 7.0, 2.0, 14.0), 1.0, st.pen.t.text.alpha(0.7));
            let at = ((x - line.x) / line.w) as f64 * long;
            self.show_preview(st, x, line.y, at);
        }
    }

    /// Goes where the line was moved to.
    fn follow(&mut self, st: &mut Stage, moved: Option<f32>, t: f64, long: f64) {
        if let Some(v) = moved {
            let to = v as f64 * long;
            let first = !self.dragging;
            if first {
                self.dragging = true;
                self.asked = None;
                self.was_playing = self.playing();
                self.player.set("pause", true);
            }
            let far = self.wanted.is_none_or(|(w, _)| (w - to).abs() > 0.01);
            if far {
                self.moved = Instant::now();
            }
            self.wanted = Some((to, Instant::now()));
            // While the hand moves, near is enough and never waits. Where it rests, it is the very picture.
            let exact = first || self.moved.elapsed().as_millis() > 90;
            let new = self.asked.is_none_or(|(t, e)| (t - to).abs() > 0.01 || (exact && !e));
            if new && !self.now.seeking && (first || self.last_jump.elapsed().as_millis() > 30) {
                self.jump(to, exact);
                self.asked = Some((to, exact));
            }
            st.pen.ui.again = true;
        } else if self.dragging {
            self.dragging = false;
            let to = self.wanted.map_or(t, |w| w.0);
            if self.asked.take().is_none_or(|(a, e)| !e || (a - to).abs() > 0.01) {
                self.jump(to, true);
            }
            if self.was_playing {
                self.player.set("pause", false);
            }
        }
    }

    /// A song has a look of its own, for all kinds of files with only sound in them.
    fn paint_music(&mut self, st: &mut Stage) {
        let Some(mut music) = self.music.take() else { return };
        if st.s.yes("lyrics") && !self.looked && self.of_kind("audio").iter().any(|t| t.on) && !music.waits() {
            self.looked = true;
            self.music = Some(music);
            self.begin_lyrics(false);
            music = self.music.take().unwrap();
        }
        let name = self.path.file_name().unwrap_or_default().to_string_lossy();
        music.fill(&mut self.now, &name);
        let title = if self.now.title.is_empty() || self.now.title == *name || self.path_is_other() {
            self.path.file_stem().unwrap_or_default().to_string_lossy().into_owned()
        } else {
            self.now.title.clone()
        };
        let (t, long) = (self.time().min(self.now.length), self.now.length.max(0.001));
        let (now, playing) = (self.now.clone(), self.seems_playing());
        let heard = self.captions.as_ref().map(|c| c.1 / long);
        let moved = music.draw(st, &now, &title, t, playing, self.speeds(), heard);
        self.follow(st, moved.line, t, long);
        if let Some(v) = moved.volume {
            self.player.set("mute", false);
            self.player.set_number("volume", (v * 100.0).round() as f64);
            st.pen.ui.again = true;
        }
        self.music = Some(music);
        if let Some(to) = moved.jump {
            self.jump(to, true);
            if self.now.ended {
                self.player.set("pause", false);
            }
            st.pen.ui.again = true;
        }
    }

    fn speeds(&self) -> Vec<Item> {
        let one = |s: &f64| Item { on: *s == self.now.speed, ..item(' ', &speed(*s), "", Cmd::Speed(*s)) };
        SPEEDS.iter().map(one).collect()
    }

    /// The made sound of a MIDI file has a name of its own that says nothing.
    fn path_is_other(&self) -> bool {
        self.now.title == "song.wav"
    }

    fn draw_first(&mut self, st: &mut Stage) {
        use windows::Win32::Graphics::Direct2D::Common::*;
        use windows::Win32::Graphics::Direct2D::*;
        let Some((_, w, h, data)) = self.first.as_ref().filter(|_| self.now.trouble.is_none()) else { return };
        if self.first_bitmap.is_none() {
            let props = pixel_props(D2D1_ALPHA_MODE_IGNORE, D2D1_BITMAP_OPTIONS_NONE);
            let size = D2D_SIZE_U { width: *w, height: *h };
            let made = unsafe { st.pen.p.dc.CreateBitmap(size, Some(data.as_ptr() as *const _), w * 4, &props) };
            self.first_bitmap = made.ok();
        }
        let Some(b) = &self.first_bitmap else { return };
        let a = st.area;
        let k = (a.w / *w as f32).min(a.h / *h as f32);
        let (bw, bh) = (*w as f32 * k, *h as f32 * k);
        let to = rect(a.x + (a.w - bw) / 2.0, a.y + (a.h - bh) / 2.0, bw, bh);
        let how = D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC;
        unsafe { st.pen.p.dc.DrawBitmap(b, Some(&to.d2d()), 1.0, how, None, None) };
    }

    /// A card over the line: the picture, and under it the time. Its middle is where the mouse is.
    fn show_preview(&mut self, st: &mut Stage, x: f32, y: f32, at: f64) {
        use windows::Win32::Graphics::Direct2D::Common::*;
        use windows::Win32::Graphics::Direct2D::*;
        if self.now.picture && self.kind == Kind::Video {
            let p = self.preview.get_or_insert_with(|| crate::preview::Preview::new(&self.path));
            p.want(at);
            if let Some((t, w, h, data)) = p.take() {
                let props = pixel_props(D2D1_ALPHA_MODE_IGNORE, D2D1_BITMAP_OPTIONS_NONE);
                let size = D2D_SIZE_U { width: w, height: h };
                let b = unsafe { st.pen.p.dc.CreateBitmap(size, Some(data.as_ptr() as *const _), w * 4, &props) };
                self.preview_bitmap = b.ok().map(|b| (t, b));
            }
        }
        let words = if self.now.length < 60.0 { format!("0:{at:04.1}") } else { time_words(at) };
        let (mut w, mut h) = (st.pen.g.width(&words, SMALL) + 20.0, 26.0);
        let mut picture = None;
        if let Some((_, b)) = &self.preview_bitmap {
            let s = unsafe { b.GetSize() };
            // Not larger than a third of a small window.
            let k = (st.area.w * 0.4 / s.width).min(st.area.h * 0.34 / s.height).min(0.5);
            let (pw, ph) = ((s.width * k).round(), (s.height * k).round());
            (w, h) = (w.max(pw + 8.0), ph + 4.0 + h);
            picture = Some((b.clone(), pw, ph));
        }
        let left = (x - w / 2.0).clamp(st.area.x + 8.0, (st.area.right() - w - 8.0).max(st.area.x + 8.0));
        let card = rect(left.round(), (y - 12.0 - h).round(), w, h);
        st.pen.p.round(card, 8.0, st.pen.t.popup);
        if let Some((b, pw, ph)) = picture {
            let r = rect((card.x + (w - pw) / 2.0).round(), card.y + 4.0, pw, ph);
            st.pen.p.picture(&b, r, 5.0);
        }
        let under = rect(card.x, card.bottom() - 26.0, card.w, 26.0);
        st.pen.p.text(st.pen.g, &words, SMALL, under, Align::Center, st.pen.t.text);
    }
}

impl View for VideoView {
    fn paint(&mut self, st: &mut Stage) {
        self.now = self.player.now();
        if self.now.number != self.number {
            self.now = Now { volume: self.now.volume, ..Default::default() };
        }
        self.room = (st.area.w, st.area.h);
        // Captions that were made another time come back by themselves.
        if self.now.started && !self.looked && self.kind == Kind::Video {
            self.looked = true;
            if st.s.yes("subtitles")
                && self.of_kind("sub").is_empty()
                && let Some(p) = crate::captions::kept(&self.path, &self.wish())
                && std::fs::metadata(&p).is_ok_and(|m| m.len() > 0)
            {
                self.take_captions(&p, true);
            }
        }
        if let Some((_, since)) = self.wanted
            && !self.dragging
            && ((!self.now.seeking && since.elapsed().as_millis() > 150) || since.elapsed().as_secs() > 3)
        {
            self.wanted = None;
        }
        if !self.has_hole() {
            let c = if self.kind == Kind::Audio { st.pen.t.page } else { BLACK };
            st.pen.p.fill(st.area, c);
            self.draw_first(st);
        } else {
            (self.first, self.first_bitmap) = (None, None);
        }
        if let Some(t) = &self.now.trouble {
            st.say("This file can't be played", &t.clone());
            return;
        }
        if self.is_music() {
            self.paint_music(st);
        }
        // Volume, speed, and such, for a moment.
        if self.fast.is_some() {
            self.tell(speed(self.now.speed.max(2.0)));
        }
        if let Some((words, since)) = self.shown.clone() {
            if since.elapsed().as_millis() < 900 {
                let w = st.pen.g.width(&words, STRONG) + 32.0;
                let r = rect((st.area.x + (st.area.w - w) / 2.0).round(), st.area.y + 16.0, w, 36.0);
                st.pen.p.round(r, 8.0, st.pen.t.popup);
                st.pen.p.text(st.pen.g, &words, STRONG, r, Align::Center, st.pen.t.text);
            } else {
                self.shown = None;
            }
        }
        if self.now.waiting {
            st.say("", "Loading...");
        }
    }

    fn bar(&mut self, st: &mut Stage) {
        if self.is_music() && self.now.trouble.is_none() {
            return;
        }
        if self.now.trouble.is_some() {
            return st.tools(vec![
                tool(icons::LEFT, "Previous (Left)", Cmd::Step(-1)),
                tool(icons::RIGHT, "Next (Right)", Cmd::Step(1)),
                Tool::Line,
                tool(icons::MORE, "More", Cmd::More(Rect::default())),
            ]);
        }
        // The words move up while the bar would lie over them.
        let up = st.bar > 0.0 && st.area.h > 0.0;
        if up != self.words_up && self.now.started {
            self.words_up = up;
            let covered = (BAR + 16.0) / st.area.h * 100.0;
            self.player.set_number("sub-pos", if up { (100.0 - covered as f64).round() } else { 100.0 });
        }
        if st.bar <= 0.0 && !crate::views::readable::asked() {
            return;
        }
        st.pen.p.opacity.set(st.bar);
        let wide = (st.area.w - 16.0).min(1000.0);
        let r = st.bar_ground(wide, BAR);
        let y = r.y + 4.0;
        let play = if self.now.ended {
            tool(icons::PLAY, "Play again (Space)", Cmd::Play)
        } else if self.seems_playing() {
            tool(icons::PAUSE, "Pause (Space)", Cmd::Play)
        } else {
            tool(icons::PLAY, "Play (Space)", Cmd::Play)
        };
        let mut left = vec![play];
        if wide > 520.0 {
            left.insert(0, tool(icons::LEFT, "Previous file (Page up)", Cmd::Step(-1)));
            left.push(tool(icons::RIGHT, "Next file (Page down)", Cmd::Step(1)));
        }
        let x = st.row(left, r.x + 4.0, y);
        let has_words = self.now.tracks.iter().any(|t| t.kind == "sub")
            || self.now.tracks.iter().filter(|t| t.kind == "audio").count() > 1
            || self.kind == Kind::Video;
        let mut right = vec![];
        if wide > 420.0 && has_words {
            let on = self.now.tracks.iter().any(|t| t.kind == "sub" && t.on);
            right.push(Tool::Button {
                icon: icons::CAPTIONS,
                name: "Subtitles and sound (C)",
                on,
                enabled: true,
                cmd: Cmd::Menu(self.subtitle_items(), Rect::default()),
            });
        }
        if wide > 420.0 {
            let speeds = self.speeds();
            right.push(Tool::Words {
                text: speed(self.now.speed.max(0.01)),
                width: 40.0,
                name: "Speed",
                cmd: Cmd::Menu(speeds, Rect::default()),
            });
        }
        if self.kind == Kind::Video {
            right.push(tool(
                if st.full { icons::WINDOW } else { icons::FULL },
                if st.full { "Leave full screen (F)" } else { "Full screen (F)" },
                Cmd::FullScreen,
            ));
        }
        right.push(tool(icons::MORE, "More", Cmd::More(Rect::default())));
        let wide_right: f32 = right.iter().map(|t| if let Tool::Words { width, .. } = t { *width } else { 32.0 }).sum();
        let volume = if wide > 640.0 { 88.0 } else { 0.0 };
        let from = r.right() - 4.0 - wide_right - volume - 32.0;
        st.row(right, r.right() - 4.0 - wide_right, y);
        let silent = self.now.muted || self.now.volume < 0.5;
        st.row(vec![tool(if silent { icons::MUTE } else { icons::VOLUME }, "Mute (M)", Cmd::Mute)], from, y);
        if volume > 0.0 {
            let v = if self.now.muted { 0.0 } else { self.now.volume as f32 / 100.0 };
            let line = rect(from + 36.0, y, volume - 12.0, 32.0);
            if let Some(v) = st.pen.slider("volume", v.min(1.0), line, "Volume", 3.0) {
                self.player.set("mute", false);
                self.player.set_number("volume", (v * 100.0).round() as f64);
                st.pen.ui.again = true;
            }
        }
        self.timeline(st, rect(x + 4.0, y, from - x - 8.0, 32.0));
        st.pen.p.opacity.set(1.0);
    }

    fn hides_bar(&self) -> bool {
        self.kind == Kind::Video && !self.now.ended && self.now.trouble.is_none()
    }

    fn shape(&self) -> Option<Shape> {
        let n = self.player.now();
        if self.kind != Kind::Video || n.trouble.is_some() {
            return None;
        }
        // Nothing is known about it yet.
        let known = n.number == self.number && n.w > 0 && n.h > 0 && n.turned.is_some();
        let (w, h) = if known { (n.w as f32, n.h as f32) } else { self.guess.unwrap_or_default() };
        Some(if known && n.turned.unwrap_or(0) % 180 == 90 {
            Shape { w: h, h: w, grows: true }
        } else {
            Shape { w, h, grows: true }
        })
    }

    fn press(&mut self, x: f32, y: f32, _m: Mods, _clicks: u32) {
        self.grab = Some((x, y, self.pan));
        self.clicked = true;
    }

    fn click(&mut self) -> Option<Cmd> {
        (std::mem::take(&mut self.clicked) && self.kind == Kind::Video).then_some(Cmd::Play)
    }

    fn drag(&mut self, x: f32, y: f32) {
        self.clicked &= self.grab.is_some_and(|(gx, gy, _)| (x - gx).abs() + (y - gy).abs() < 4.0);
        if let Some((gx, gy, p)) = self.grab
            && self.zoom > 0.0
        {
            let big = 2f64.powf(self.zoom);
            self.pan =
                (p.0 + (x - gx) as f64 / self.room.0 as f64 / big, p.1 + (y - gy) as f64 / self.room.1 as f64 / big);
            self.apply_zoom();
        }
    }

    fn release(&mut self) {
        self.grab = None;
    }

    fn wheel(&mut self, x: f32, y: f32, _dx: f32, dy: f32, m: Mods, _s: &Settings) -> Option<Cmd> {
        if m.ctrl {
            let before = 2f64.powf(-self.zoom);
            self.zoom = (self.zoom + dy as f64 * 0.3).clamp(0.0, 4.0);
            // What is under the mouse stays there.
            let by = 2f64.powf(-self.zoom) - before;
            self.pan.0 += ((x / self.room.0.max(1.0)) as f64 - 0.5) * by;
            self.pan.1 += ((y / self.room.1.max(1.0)) as f64 - 0.5) * by;
            self.apply_zoom();
            return None;
        }
        if self.music.as_mut().is_some_and(|m| m.scroll(x, y, dy)) {
            return None;
        }
        Some(Cmd::Volume(dy * 5.0))
    }

    fn key(&mut self, key: u16, m: Mods) -> bool {
        // The numbers go to that tenth of the video.
        if !m.ctrl && !m.alt && (0x30..=0x39).contains(&key) && self.now.length > 0.0 {
            self.jump(self.now.length * (key - 0x30) as f64 / 10.0, true);
            return true;
        }
        false
    }

    fn cmd(&mut self, c: &Cmd, hwnd: HWND, s: &mut Settings) -> bool {
        match c {
            Cmd::Play => {
                if self.now.ended {
                    self.jump(0.0, true);
                    self.player.set("pause", false);
                } else {
                    self.player.set("pause", self.playing());
                }
            }
            Cmd::Seek(by) => {
                let to = (self.time() + by).clamp(0.0, self.now.length);
                self.jump(to, true);
                self.tell(time_words(to));
            }
            Cmd::Frame(n) => {
                self.player.tell(&[if *n > 0 { "frame-step" } else { "frame-back-step" }]);
                self.wanted = None;
            }
            Cmd::Volume(by) => {
                let v = (self.now.volume + *by as f64).clamp(0.0, 100.0);
                self.now.volume = v;
                self.player.now.lock().unwrap().volume = v;
                self.player.set("mute", false);
                self.player.set_number("volume", v);
                self.tell(format!("Volume {v:.0}%"));
            }
            Cmd::Mute => {
                self.player.set("mute", !self.now.muted);
                self.tell(if self.now.muted { format!("Volume {:.0}%", self.now.volume) } else { "Muted".into() });
            }
            Cmd::Speed(v) => {
                let v = match *v {
                    // One step faster or slower.
                    -1.0 => SPEEDS.iter().rev().find(|x| **x < self.now.speed).copied().unwrap_or(0.25),
                    0.0 => SPEEDS.iter().find(|x| **x > self.now.speed).copied().unwrap_or(3.0),
                    v => v,
                };
                self.player.set_number("speed", v);
                self.tell(speed(v));
            }
            Cmd::Sound(i) => self.player.set_text("aid", &i.to_string()),
            Cmd::Subtitle(-1) | Cmd::Captions if self.is_music() => {
                let on = !s.yes("lyrics");
                s.set("lyrics", if on { "yes" } else { "no" });
                if on {
                    self.begin_lyrics(true);
                } else {
                    self.captions = None;
                }
            }
            Cmd::Subtitle(-1) => {
                let subs = self.of_kind("sub");
                if subs.is_empty() && self.captions.is_none() && self.kind == Kind::Video {
                    self.make_captions();
                } else if subs.is_empty() {
                    self.tell("No subtitles".into());
                } else {
                    let next = subs.iter().position(|t| t.on).map_or(0, |i| i + 1);
                    let (id, words) = subs
                        .get(next)
                        .map_or(("no".into(), "No subtitles".into()), |t| (t.id.to_string(), t.name.clone()));
                    self.player.set_text("sid", &id);
                    self.tell(words);
                }
            }
            Cmd::Subtitle(i) => {
                self.player.set_text("sid", &if *i == 0 { "no".to_string() } else { i.to_string() });
                self.subtitles_off = *i == 0;
            }
            Cmd::Captions if self.captions.take().is_some() => self.tell("Stopped making captions".into()),
            Cmd::Captions => self.make_captions(),
            Cmd::SubtitleFile => {
                let hwnd = hwnd.0 as isize;
                crate::app::post_outside(move || {
                    let all = crate::files::ask_for_files(HWND(hwnd as *mut _));
                    crate::app::post(move |a| {
                        if let (Some(p), Some(v)) = (all.first(), a.player()) {
                            v.tell(&["sub-add", &p.to_string_lossy(), "select"]);
                        }
                    });
                });
            }
            Cmd::Repeat => {
                let on = !self.now.repeat;
                self.player.set_text("loop-file", if on { "inf" } else { "no" });
                s.set("repeat", if on { "yes" } else { "no" });
                self.tell(if on { "Loops".into() } else { "Plays once".into() });
            }
            Cmd::Turn(n) => {
                self.turn = (self.turn + n).rem_euclid(4);
                self.player.set_text("video-rotate", &(self.turn * 90).to_string());
            }
            Cmd::Zoom(by) => {
                self.zoom = (self.zoom + by.log2() as f64).clamp(0.0, 4.0);
                self.apply_zoom();
            }
            Cmd::Fit | Cmd::ZoomTo(_) => {
                (self.zoom, self.pan) = (0.0, (0.0, 0.0));
                self.apply_zoom();
            }
            Cmd::SaveFrame => {
                let name = self.path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                let at = time_words(self.time()).replace(':', ".");
                // The picture you see now, not the one that is there when you have found a folder.
                let hwnd = hwnd.0 as isize;
                let first = std::env::temp_dir().join(format!("oddviewer-frame-{}.png", std::process::id()));
                let _ = std::fs::remove_file(&first);
                self.player.tell(&["screenshot-to-file", &first.to_string_lossy(), "video"]);
                crate::app::post_outside(move || {
                    let to = crate::files::ask_where_to_save(HWND(hwnd as *mut _), &format!("{name} {at}.png"));
                    let ok = to.map(|mut to| {
                        if to.extension().is_none() {
                            to.set_extension("png");
                        }
                        std::fs::copy(&first, &to).is_ok()
                    });
                    let _ = std::fs::remove_file(&first);
                    if let Some(ok) = ok {
                        let words = if ok { "Picture saved" } else { "Not saved. Choose another folder." };
                        crate::app::post(move |a| a.say(words));
                    }
                });
            }
            _ => return false,
        }
        true
    }

    fn menu(&self) -> Vec<Item> {
        let mut m = vec![Item { on: self.now.repeat, ..item(icons::REPEAT, "Loop", "", Cmd::Repeat) }];
        if self.kind == Kind::Video {
            m.push(item(icons::FRAME, "Save this picture...", "Ctrl+S", Cmd::SaveFrame));
            m.push(item(icons::ROTATE, "Turn right", "R", Cmd::Turn(1)));
        }
        m
    }

    fn facts(&self) -> Vec<(String, String)> {
        let n = self.player.now();
        let mut f = vec![];
        let mut add = |a: &str, b: String| {
            if !b.is_empty() {
                f.push((a.to_string(), b));
            }
        };
        if n.picture {
            add("Size", format!("{} x {}", n.w, n.h));
        }
        add("Length", time_words(n.length));
        if n.picture && n.frames > 0.0 {
            add(
                "Pictures per second",
                format!("{:.2}", n.frames).trim_end_matches('0').trim_end_matches('.').to_string(),
            );
        }
        add(
            "Title",
            if n.title == self.path.file_name().unwrap_or_default().to_string_lossy() {
                String::new()
            } else {
                n.title
            },
        );
        add("Artist", n.artist);
        add("Album", n.album);
        if n.picture {
            add("Video", n.video_codec);
        }
        add("Sound", n.audio_codec);
        if n.picture {
            add(
                "Decoded by",
                if n.hardware.is_empty() || n.hardware == "no" { "Processor".into() } else { "Graphics card".into() },
            );
        }
        f
    }

    fn moves(&self) -> Option<f64> {
        if self.shown.is_some() || self.wanted.is_some() || self.music.as_ref().is_some_and(|m| m.looks()) {
            return Some(0.05);
        }
        if let Some(m) = &self.music
            && let Some(soon) = m.moves(self.playing())
        {
            return Some(soon);
        }
        // Only as often as the line really moves.
        (self.playing() && self.now.length > 0.0)
            .then(|| (self.now.length / 800.0 / self.now.speed.max(0.1)).clamp(0.03, 0.25))
    }

    fn has_hole(&self) -> bool {
        self.now.started && (self.now.picture || (self.now.cover && self.music.is_none()))
    }

    fn renew(&mut self, _carry: Carry) {
        self.preview_bitmap = None;
        self.first_bitmap = None;
        if let Some(m) = &mut self.music {
            m.renew();
        }
    }

    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

fn speed(v: f64) -> String {
    format!("{v}x")
}
