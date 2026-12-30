//! What is in a folder or an archive, as a list. Enter goes in, Backspace goes out.

use crate::archive::{self, Entry};
use crate::files::{self, Kind};
use crate::gfx::*;
use crate::settings::Settings;
use crate::ui::*;
use crate::view::*;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::HWND;

const ROW: f32 = 36.0;

struct Line {
    name: String,
    icon: char,
    size: String,
    changed: String,
    folder: bool,
    /// The whole name in the archive.
    full: String,
}

pub struct ListView {
    path: PathBuf,
    /// Nothing for a real folder.
    all: Option<Vec<Entry>>,
    inside: String,
    lines: Vec<Line>,
    chosen: Option<usize>,
    at: f32,
    rest: f32,
    area: Rect,
    typed: (String, std::time::Instant),
    busy: Option<String>,
    size: u64,
}

fn icon(name: &str, folder: bool) -> char {
    if folder {
        return icons::FOLDER;
    }
    match files::kind_by_name(Path::new(name)) {
        Some(Kind::Picture) => icons::PICTURE,
        Some(Kind::Video) => icons::VIDEO,
        Some(Kind::Audio) => icons::MUSIC,
        Some(Kind::Archive) => icons::PACKAGE,
        Some(Kind::Font) => icons::FONT,
        Some(Kind::Table) => icons::TABLE,
        Some(Kind::Text) => icons::CODE,
        _ => icons::FILE,
    }
}

impl ListView {
    pub fn folder(path: &Path) -> Result<ListView, String> {
        let mut lines = vec![];
        for e in std::fs::read_dir(path).map_err(|e| crate::picture::decode::why(&e))?.flatten() {
            let Ok(m) = e.metadata() else { continue };
            // Hidden files stay hidden.
            if std::os::windows::fs::MetadataExt::file_attributes(&m) & 2 != 0 {
                continue;
            }
            let name = e.file_name().to_string_lossy().into_owned();
            lines.push(Line {
                icon: icon(&name, m.is_dir()),
                size: if m.is_dir() { String::new() } else { files::size_words(m.len()) },
                changed: m.modified().map(files::date_words).unwrap_or_default(),
                folder: m.is_dir(),
                full: e.path().to_string_lossy().into_owned(),
                name,
            });
        }
        let mut v = Self::with(path, None);
        v.lines = lines;
        v.sort();
        Ok(v)
    }

    pub fn archive(path: &Path) -> Result<ListView, String> {
        let all = archive::list(path)?;
        let mut v = Self::with(path, Some(all));
        v.fill();
        Ok(v)
    }

    fn with(path: &Path, all: Option<Vec<Entry>>) -> ListView {
        ListView {
            path: path.to_owned(),
            size: all.iter().flatten().map(|e| e.size).sum(),
            all,
            inside: String::new(),
            lines: vec![],
            chosen: None,
            at: 0.0,
            rest: 0.0,
            area: Rect::default(),
            typed: (String::new(), std::time::Instant::now()),
            busy: None,
        }
    }

    fn sort(&mut self) {
        self.lines
            .sort_by(|a, b| b.folder.cmp(&a.folder).then_with(|| files::natural(a.name.as_ref(), b.name.as_ref())));
    }

    /// The lines of the folder we are in. Not every archive names its folders, so they are taken from the files.
    fn fill(&mut self) {
        let Some(all) = &self.all else { return };
        let before = if self.inside.is_empty() { String::new() } else { format!("{}/", self.inside) };
        let mut seen = HashSet::new();
        let mut lines = vec![];
        for e in all {
            let Some(rest) = e.name.strip_prefix(&before).filter(|r| !r.is_empty()) else { continue };
            let (name, deeper) = rest.split_once('/').map_or((rest, false), |r| (r.0, true));
            let folder = deeper || e.folder;
            if folder && !seen.insert(name.to_string()) {
                continue;
            }
            lines.push(Line {
                name: name.into(),
                icon: icon(name, folder),
                size: if folder || (e.size == 0 && e.changed.is_empty()) {
                    String::new()
                } else {
                    files::size_words(e.size)
                },
                changed: if deeper { String::new() } else { e.changed.clone() },
                folder,
                full: format!("{before}{name}"),
            });
        }
        self.lines = lines;
        self.sort();
        (self.at, self.rest) = (0.0, 0.0);
        self.chosen = None;
    }

    fn enter(&mut self) {
        let Some(l) = self.chosen.and_then(|i| self.lines.get(i)) else { return };
        if self.all.is_none() {
            let p = PathBuf::from(&l.full);
            crate::app::post(move |a| a.run(Cmd::OpenInside(p)));
        } else if l.folder {
            self.inside = l.full.clone();
            self.fill();
        } else if self.busy.is_none() {
            let (path, name) = (self.path.clone(), l.full.clone());
            self.busy = Some(format!("Opening {}", l.name));
            std::thread::spawn(move || {
                let r =
                    std::panic::catch_unwind(|| archive::take(&path, &[name])).unwrap_or(Err("It is damaged.".into()));
                crate::app::post(move |a| {
                    if let Some(v) = a.view.as_mut().and_then(|v| v.as_any().downcast_mut::<ListView>())
                        && v.path == path
                    {
                        v.busy = None;
                        match r {
                            Ok(p) => a.run(Cmd::OpenInside(p[0].clone())),
                            Err(why) => a.say(&why),
                        }
                    }
                });
            });
        }
    }

    fn extract(&mut self) {
        if self.all.is_none() || self.busy.is_some() {
            return;
        }
        self.busy = Some("Extracting...".into());
        let path = self.path.clone();
        std::thread::spawn(move || {
            let r = std::panic::catch_unwind(|| archive::extract(&path)).unwrap_or(Err("It is damaged.".into()));
            crate::app::post(move |a| {
                if let Some(v) = a.view.as_mut().and_then(|v| v.as_any().downcast_mut::<ListView>())
                    && v.path == path
                {
                    v.busy = None;
                }
                match r {
                    Ok(to) => {
                        a.say(&format!("Extracted to {}", to.file_name().unwrap_or_default().to_string_lossy()));
                        if a.test.is_none() {
                            std::thread::spawn(move || files::show_in_folder(&to));
                        }
                    }
                    Err(why) => a.say(&why),
                }
            });
        });
    }

    fn out(&mut self) -> bool {
        if self.inside.is_empty() {
            return false;
        }
        let was = self.inside.clone();
        self.inside = self.inside.rsplit_once('/').map_or(String::new(), |p| p.0.to_string());
        self.fill();
        self.chosen = self.lines.iter().position(|l| l.full == was);
        self.bring_in();
        true
    }

    fn bring_in(&mut self) {
        if let Some(i) = self.chosen {
            let y = i as f32 * ROW;
            let room = self.area.h - 120.0;
            self.at = self.at.min(y).max(y - room);
            self.rest = 0.0;
        }
    }
}

impl View for ListView {
    fn paint(&mut self, st: &mut Stage) {
        self.area = st.area;
        let a = st.area;
        let t = st.pen.t;
        let w = (a.w - 32.0).min(860.0);
        let x = (a.x + (a.w - w) / 2.0).round();
        let mut top = a.y + 4.0;
        if self.all.is_some() || !self.inside.is_empty() {
            // Where we are. A press goes back to that folder.
            let name = self.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let mut parts = vec![(name, String::new())];
            let mut so_far = String::new();
            for p in self.inside.split('/').filter(|p| !p.is_empty()) {
                so_far = if so_far.is_empty() { p.into() } else { format!("{so_far}/{p}") };
                parts.push((p.into(), so_far.clone()));
            }
            let mut px = x;
            let last = parts.len() - 1;
            let mut go = None;
            for (i, (n, full)) in parts.iter().enumerate() {
                let font = if i == last { STRONG } else { TEXT };
                let pw = (st.pen.g.width(n, font) + 17.0).min(260.0);
                if px + pw > x + w {
                    break;
                }
                let r = rect(px, top, pw, 32.0);
                let key = id(("part", i));
                if i < last {
                    st.pen.ui.add(key, r, Role::Button, n);
                    let f = st.pen.ui.fade(key, (st.pen.ui.hot == key) as u8 as f32, 100.0);
                    st.pen.p.round(r, 4.0, t.hover.alpha(f));
                    st.pen.ring(key, r, 4.0);
                    if st.pen.ui.was_clicked(key) {
                        go = Some(full.clone());
                    }
                    st.pen.p.icon(st.pen.g, icons::RIGHT, 10.0, rect(px + pw, top, 16.0, 32.0), t.muted);
                }
                st.pen.p.text(
                    st.pen.g,
                    n,
                    font,
                    r.inset2(8.0, 0.0),
                    Align::Left,
                    if i == last { t.text } else { t.quiet },
                );
                px += pw + 16.0;
            }
            if let Some(to) = go {
                self.inside = to;
                self.fill();
                st.pen.ui.again = true;
            }
            top += 36.0;
        }
        let page = rect(a.x, top, a.w, a.bottom() - top);
        if self.lines.is_empty() {
            st.say("", if self.all.is_some() { "The archive is empty." } else { "The folder is empty." });
        }
        let all = self.lines.len() as f32 * ROW + 76.0;
        let by = if st.pen.ui.glide { self.rest * (1.0 - (-st.pen.ui.dt * 38.0).exp()) } else { self.rest };
        let by = if self.rest.abs() < 0.5 { self.rest } else { by };
        self.rest -= by;
        let want = self.at + by;
        self.at = want.clamp(0.0, (all - page.h).max(0.0));
        if want != self.at {
            self.rest = 0.0;
        }
        st.pen.ui.again |= self.rest != 0.0;
        st.pen.p.clip(page);
        let first = (self.at / ROW) as usize;
        let mut y = (page.y + first as f32 * ROW - self.at).round();
        let when = if w > 560.0 { 170.0 } else { 0.0 };
        let mut open = false;
        for i in first..self.lines.len() {
            if y > page.bottom() {
                break;
            }
            let l = &self.lines[i];
            let r = rect(x, y, w, ROW);
            let key = id(("line", i));
            st.pen.ui.add(
                key,
                r.overlap(&page),
                Role::Row,
                &format!("{}, {}", l.name, if l.folder { "folder" } else { &l.size }),
            );
            let on = self.chosen == Some(i);
            if on {
                st.pen.p.round(r, 4.0, t.selected);
            } else if st.pen.ui.hot == key {
                st.pen.p.round(r, 4.0, t.hover);
            }
            st.pen.p.icon(
                st.pen.g,
                l.icon,
                16.0,
                rect(x + 8.0, y, 24.0, ROW),
                if l.folder { t.accent } else { t.quiet },
            );
            let room = w - 44.0 - 90.0 - when;
            st.pen.p.text(st.pen.g, &l.name, TEXT, rect(x + 44.0, y, room, ROW), Align::Left, t.text);
            if when > 0.0 {
                st.pen.p.text(
                    st.pen.g,
                    &l.changed,
                    SMALL,
                    rect(x + w - 90.0 - when, y, when, ROW),
                    Align::Left,
                    t.quiet,
                );
            }
            st.pen.p.text(st.pen.g, &l.size, SMALL, rect(x + w - 90.0, y, 78.0, ROW), Align::Right, t.quiet);
            st.pen.ring(key, r, 4.0);
            if st.pen.ui.was_doubled(key) {
                self.chosen = Some(i);
                open = true;
            } else if st.pen.ui.was_clicked(key) {
                // By key it opens at once.
                open = st.pen.ui.ring;
                self.chosen = Some(i);
            }
            y += ROW;
        }
        st.pen.p.unclip();
        if open {
            self.enter();
        }
        if let Some(words) = &self.busy {
            let bw = (st.pen.g.width(words, TEXT) + 32.0).min(w);
            let r = rect((a.x + (a.w - bw) / 2.0).round(), a.bottom() - 108.0, bw, 40.0);
            st.pen.p.round(r, 8.0, t.popup);
            st.pen.p.text(st.pen.g, words, TEXT, r.inset2(16.0, 0.0), Align::Center, t.text);
        }
        let mut at = self.at;
        if st.pen.scrollbar("list scroll", page, &mut at, all) {
            (self.at, self.rest) = (at, 0.0);
        }
    }

    fn bar(&mut self, st: &mut Stage) {
        let mut tools = vec![
            Tool::Button { icon: icons::UP, name: "Up (Backspace)", on: false, enabled: true, cmd: Cmd::Back },
            Tool::Line,
        ];
        if self.all.is_some() {
            let name = "Take everything out, into a folder beside it";
            tools.push(Tool::Words { text: "Extract".into(), width: 64.0, name, cmd: Cmd::Extract });
        }
        tools.push(tool(icons::MORE, "More", Cmd::More(Rect::default())));
        st.tools(tools);
    }

    fn wheel(&mut self, _x: f32, _y: f32, _dx: f32, dy: f32, _m: Mods, _s: &Settings) -> Option<Cmd> {
        self.rest -= dy * 100.0;
        None
    }

    fn key(&mut self, key: u16, m: Mods) -> bool {
        // Letters look for a name here. And what is inside an archive can't be deleted: it would be the archive.
        if !m.ctrl && !m.alt && (0x30..=0x5a).contains(&key) {
            return true;
        }
        if key == 0x2e {
            crate::app::post(|a| a.say("Files in here can't be deleted from OddViewer"));
            return true;
        }
        let n = self.lines.len();
        if n == 0 {
            return false;
        }
        let page = ((self.area.h - 120.0) / ROW).max(1.0) as usize;
        let now = self.chosen;
        self.chosen = Some(match key {
            0x26 => now.map_or(n - 1, |i| i.saturating_sub(1)),
            0x28 => now.map_or(0, |i| (i + 1).min(n - 1)),
            0x21 => now.unwrap_or(0).saturating_sub(page),
            0x22 => (now.unwrap_or(0) + page).min(n - 1),
            0x24 => 0,
            0x23 => n - 1,
            0x0d | 0x27 if now.is_some() => {
                self.enter();
                return true;
            }
            _ => return false,
        });
        self.bring_in();
        true
    }

    /// The first letters of a name go to it.
    fn typed(&mut self, c: char) {
        if self.typed.1.elapsed().as_millis() > 900 {
            self.typed.0.clear();
        }
        self.typed.0.extend(c.to_lowercase());
        self.typed.1 = std::time::Instant::now();
        let from = self.chosen.unwrap_or(0);
        let from = if self.typed.0.chars().count() == 1 { from + 1 } else { from };
        let n = self.lines.len();
        if let Some(i) =
            (0..n).map(|i| (from + i) % n).find(|i| self.lines[*i].name.to_lowercase().starts_with(&self.typed.0))
        {
            self.chosen = Some(i);
            self.bring_in();
        }
    }

    fn cmd(&mut self, c: &Cmd, _hwnd: HWND, _s: &mut Settings) -> bool {
        match c {
            Cmd::Back => self.out(),
            Cmd::Extract => {
                self.extract();
                true
            }
            _ => false,
        }
    }

    fn menu(&self) -> Vec<Item> {
        if self.all.is_none() {
            return vec![];
        }
        vec![item(icons::PACKAGE, "Extract all", "", Cmd::Extract)]
    }

    fn facts(&self) -> Vec<(String, String)> {
        let n = files::number_words;
        match &self.all {
            Some(a) => vec![
                ("Files".into(), n(a.iter().filter(|e| !e.folder).count() as u64)),
                ("Unpacked".into(), files::size_words(self.size)),
            ],
            None => vec![("Items".into(), n(self.lines.len() as u64))],
        }
    }

    fn hides_bar(&self) -> bool {
        false
    }

    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }
}
