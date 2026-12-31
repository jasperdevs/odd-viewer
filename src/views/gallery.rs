//! All photos and videos of a folder at once, as small squares.

use crate::files::{self, Kind};
use crate::gfx::*;
use crate::settings::Settings;
use crate::theme::*;
use crate::ui::{Role, icons, id};
use crate::view::*;
use crate::views::small::{From, Smalls};
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::HWND;

const GAP: f32 = 6.0;
const EDGE: f32 = 12.0;

pub struct GalleryView {
    files: Vec<PathBuf>,
    chosen: usize,
    small: Smalls,
    scroll: f32,
    most: f32,
    across: usize,
    down: usize,
    /// The chosen one has to come into sight.
    show: bool,
    first: bool,
    go: Option<Cmd>,
}

pub fn belongs(p: &Path) -> bool {
    matches!(files::kind_by_name(p), Some(Kind::Picture | Kind::Video))
}

impl GalleryView {
    pub fn new(all: &[PathBuf], now: Option<&Path>) -> GalleryView {
        let mut v = GalleryView {
            files: vec![],
            chosen: 0,
            small: Smalls::new(From::Gallery),
            scroll: 0.0,
            most: 0.0,
            across: 1,
            down: 1,
            show: true,
            first: true,
            go: None,
        };
        v.take(all, now);
        v
    }

    /// Files came or went.
    pub fn take(&mut self, all: &[PathBuf], now: Option<&Path>) {
        let was = self.files.get(self.chosen).cloned();
        self.files = all.iter().filter(|p| belongs(p)).cloned().collect();
        let at = was.as_deref().or(now).and_then(|p| self.files.iter().position(|q| q == p));
        self.chosen = at.unwrap_or(self.chosen).min(self.files.len().saturating_sub(1));
    }

    pub fn len(&self) -> usize {
        self.files.len()
    }

    fn choose(&mut self, by: i64) {
        self.chosen = (self.chosen as i64 + by).clamp(0, self.files.len().max(1) as i64 - 1) as usize;
        self.show = true;
    }
}

impl View for GalleryView {
    fn paint(&mut self, st: &mut Stage) {
        self.small.take_ready(st);
        let a = st.area;
        st.pen.p.fill(a, st.pen.t.page);
        if self.files.is_empty() {
            return st.say("No photos or videos here", "");
        }
        let wide = a.w - 2.0 * EDGE;
        let want = if a.w > 1500.0 { 220.0 } else { 168.0 };
        self.across = (((wide + GAP) / (want + GAP)).round() as usize).max(2);
        let side = ((wide + GAP) / self.across as f32 - GAP).floor();
        let step = side + GAP;
        let rows = self.files.len().div_ceil(self.across);
        self.down = ((a.h / step) as usize).max(1);
        let all = rows as f32 * step - GAP + 2.0 * EDGE;
        self.most = (all - a.h).max(0.0);
        if std::mem::take(&mut self.show) {
            let top = EDGE + (self.chosen / self.across) as f32 * step;
            if std::mem::take(&mut self.first) {
                self.scroll = top - (a.h - side) / 2.0;
            } else {
                self.scroll = self.scroll.min(top - EDGE).max(top + side + EDGE - a.h);
            }
        }
        self.scroll = self.scroll.clamp(0.0, self.most);
        let first = ((self.scroll - EDGE).max(0.0) / step) as usize * self.across;
        let seen = (((a.h / step) as usize + 2) * self.across).min(self.files.len().saturating_sub(first));
        // Those in sight, then the next ones down, then those above.
        let page = first..first + seen;
        let ahead = (page.end..(page.end + seen).min(self.files.len())).chain(first.saturating_sub(seen)..first);
        self.small.want(page.clone().chain(ahead).map(|i| self.files[i].clone()), side * st.scale);
        if self.small.len() > seen * 6 + 200 {
            let near = first.saturating_sub(seen * 2)..(page.end + seen * 2).min(self.files.len());
            self.small.keep(&self.files[near].iter().collect());
        }
        st.pen.p.clip(a);
        for i in page {
            let (row, column) = (i / self.across, i % self.across);
            let r = rect(
                a.x + EDGE + column as f32 * step,
                (a.y + EDGE + row as f32 * step - self.scroll).round(),
                side,
                side,
            );
            let path = &self.files[i];
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let key = id(("gallery", i));
            st.pen.ui.add(key, r.overlap(&a), Role::Button, &name);
            match self.small.get(path) {
                Some(s) => st.pen.p.picture(&s.picture, r, 4.0),
                _ => st.pen.p.round(r, 4.0, st.pen.t.hover),
            }
            if files::kind_by_name(path) == Some(Kind::Video) {
                let b = rect(r.x + 6.0, r.bottom() - 30.0, 24.0, 24.0);
                st.pen.p.round(b, 12.0, BLACK.alpha(0.6));
                st.pen.p.icon(st.pen.g, icons::PLAY_FULL, 11.0, b, WHITE);
            }
            if st.pen.ui.hot == key {
                st.pen.p.round(r, 4.0, WHITE.alpha(0.12));
            }
            if i == self.chosen {
                st.pen.p.outline(r.inset(-3.0), 6.0, 2.0, st.pen.t.accent);
            }
            st.pen.ring(key, r, 4.0);
            st.pen.ui.tip(key, r, &name);
            if st.pen.ui.was_clicked(key) {
                self.go = Some(Cmd::Show(path.clone()));
            }
        }
        st.pen.p.unclip();
        st.pen.scrollbar("gallery scroll", a, &mut self.scroll, all);
        if let Some(c) = self.go.take() {
            st.cmds.push(c);
        }
    }

    fn bar(&mut self, _st: &mut Stage) {}

    fn hides_bar(&self) -> bool {
        false
    }

    fn is_gallery(&self) -> bool {
        true
    }

    fn wheel(&mut self, _x: f32, _y: f32, _dx: f32, dy: f32, _m: Mods, _s: &Settings) -> Option<Cmd> {
        self.scroll = (self.scroll - dy * 120.0).clamp(0.0, self.most);
        None
    }

    fn key(&mut self, key: u16, m: Mods) -> bool {
        if m.ctrl || m.alt {
            return false;
        }
        let row = self.across as i64;
        match key {
            0x25 => self.choose(-1),
            0x27 => self.choose(1),
            0x26 => self.choose(-row),
            0x28 => self.choose(row),
            0x21 => self.choose(-row * self.down as i64),
            0x22 => self.choose(row * self.down as i64),
            0x24 => self.choose(i64::MIN / 2),
            0x23 => self.choose(i64::MAX / 2),
            0x0d | 0x20 => self.go = self.files.get(self.chosen).cloned().map(Cmd::Show),
            0x1b => self.go = Some(Cmd::Gallery),
            _ => return false,
        }
        true
    }

    /// What is meant for one file does nothing here, because none is open.
    fn cmd(&mut self, c: &Cmd, _hwnd: HWND, _s: &mut Settings) -> bool {
        !matches!(
            c,
            Cmd::Open
                | Cmd::Show(_)
                | Cmd::Gallery
                | Cmd::FullScreen
                | Cmd::Close
                | Cmd::Settings
                | Cmd::Pin
                | Cmd::Menu(..)
                | Cmd::More(_)
                | Cmd::Say(_)
                | Cmd::SetText(..)
        )
    }

    fn renew(&mut self, _carry: Carry) {
        self.small.clear();
    }

    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }
}
