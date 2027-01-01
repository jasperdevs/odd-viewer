//! Several files in one window. The one on the screen is in `App` itself, and `App::tabs` has the others.

use crate::app::{App, Before, TITLE_FREE};
use crate::files::{self, Kind};
use crate::gfx::*;
use crate::ui::*;
use crate::view::{Cmd, Item, View, item};
use crate::views::As;
use crate::window::{BUTTON, TITLE_BAR};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

/// More than these are gone through one after the other.
const MOST: usize = 30;
/// The least of the title bar that stays free, to take the window by.
const FREE: f32 = 48.0;

/// A file that is open, but not on the screen.
pub struct Tab {
    key: u64,
    pub path: PathBuf,
    kind: Kind,
    how: As,
    /// Nothing when it was not read yet, or has to be read again.
    pub view: Option<Box<dyn View>>,
    list: Vec<PathBuf>,
    list_folder: Option<PathBuf>,
    changed: Option<(PathBuf, std::time::SystemTime)>,
    pub back: Vec<Before>,
    from_page: bool,
}

/// What the title bar shows of one.
pub struct Label {
    key: u64,
    name: String,
    path: String,
    unsaved: bool,
}

/// What is read or written, and not only looked at.
pub fn is_paper(k: Kind) -> bool {
    matches!(k, Kind::Text | Kind::Document | Kind::Table | Kind::Pdf)
}

fn new_key() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

fn name_of(p: &Path) -> String {
    p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned()
}

impl App {
    /// Another file can stand beside the one that is open.
    pub fn takes_tabs(&self) -> bool {
        let paper = is_paper(self.kind) || self.how == As::Text;
        self.s.yes("tabs") && self.path.is_some() && (paper || !self.tabs.is_empty())
    }

    /// Takes the files that belong into tabs. Says no when they are something else.
    pub fn take_as_tabs(&mut self, all: &[PathBuf]) -> bool {
        let several = all.len() > 1;
        if !self.s.yes("tabs") || all.is_empty() || all.len() > MOST || !(several || self.takes_tabs()) {
            return false;
        }
        if self.tabs.is_empty() && !all.iter().all(|p| is_paper(files::kind(p))) {
            return false;
        }
        if self.takes_tabs() {
            self.open_beside(all[0].clone());
        } else {
            self.back.clear();
            self.open(all[0].clone());
        }
        for p in &all[1..] {
            let path = std::path::absolute(p).unwrap_or(p.clone());
            if self.path.as_ref() != Some(&path) && self.tab_of(&path).is_none() {
                self.tabs.push(Tab {
                    key: new_key(),
                    path,
                    kind: Kind::Other,
                    how: As::Itself,
                    view: None,
                    list: vec![],
                    list_folder: None,
                    changed: None,
                    back: vec![],
                    from_page: false,
                });
            }
        }
        true
    }

    /// In a tab of its own, or in the one that has it already.
    pub fn open_beside(&mut self, path: PathBuf) {
        let path = std::path::absolute(&path).unwrap_or(path);
        if self.path.as_ref() == Some(&path) {
            return;
        }
        if self.tab_of(&path).is_none() {
            let t = self.put_away();
            self.tabs.insert(self.tab, t);
            (self.tab, self.tab_key) = (self.tabs.len(), new_key());
        }
        self.open(path);
    }

    /// Its place among the others.
    pub fn tab_of(&self, path: &Path) -> Option<usize> {
        self.tabs.iter().position(|t| t.path == path)
    }

    fn put_away(&mut self) -> Tab {
        self.leave_view();
        // What is still being read for it is thrown away.
        self.turn += 1;
        if self.pending.take().is_some() && !self.unsaved() {
            // What is on the screen is still the file before. This one is read when its tab is.
            (self.view, self.changed) = (None, None);
        }
        (self.menu, self.question, self.leaving) = (None, None, None);
        (self.spot, self.here, self.then) = (None, None, None);
        (self.ui.focus, self.ui.ring) = (0, false);
        self.book = None;
        self.folder_changed = None;
        if let Some(v) = &mut self.view {
            v.release();
        }
        Tab {
            key: self.tab_key,
            path: self.path.take().unwrap_or_default(),
            kind: self.kind,
            how: std::mem::replace(&mut self.how, As::Itself),
            view: self.view.take(),
            list: std::mem::take(&mut self.list),
            list_folder: self.list_folder.take(),
            changed: self.changed.take(),
            back: std::mem::take(&mut self.back),
            from_page: std::mem::take(&mut self.from_page),
        }
    }

    fn bring(&mut self, t: Tab) {
        self.tab_key = t.key;
        self.path = Some(t.path.clone());
        (self.kind, self.how, self.from_page) = (t.kind, t.how, t.from_page);
        (self.list, self.list_folder, self.back) = (t.list, t.list_folder, t.back);
        self.set_title();
        self.dirty = true;
        match t.view {
            Some(v) => {
                self.show(v);
                self.changed = t.changed;
                // It may have been changed by another program in the meantime.
                self.last_check = Instant::now() - Duration::from_secs(9);
            }
            None => self.reopen(),
        }
    }

    /// The other one at this place, counted without the one on the screen.
    pub fn go_to_other(&mut self, i: usize) {
        let now = self.put_away();
        let t = self.tabs.remove(i);
        self.tabs.insert(if i < self.tab { self.tab - 1 } else { self.tab }, now);
        self.tab = if i < self.tab { i } else { i + 1 };
        self.bring(t);
    }

    /// Counted from the left, with the one on the screen.
    fn go_to_tab(&mut self, i: usize) {
        if i != self.tab && i <= self.tabs.len() {
            self.go_to_other(if i < self.tab { i } else { i - 1 });
        }
    }

    pub fn any_unsaved(&self) -> bool {
        self.unsaved() || self.tabs.iter().any(|t| t.view.as_ref().is_some_and(|v| v.unsaved()))
    }

    /// Before the window goes. It asks for each file that was not saved, and what is answered is closed.
    pub fn keeps_window(&mut self) -> bool {
        if !self.unsaved() {
            let Some(i) = self.tabs.iter().position(|t| t.view.as_ref().is_some_and(|v| v.unsaved())) else {
                return false;
            };
            self.go_to_other(i);
        }
        self.keeps_open(|a| {
            if !a.tabs.is_empty() {
                a.close_tab();
            }
            a.run(Cmd::Close);
        })
    }

    pub fn close_tab(&mut self) {
        if self.tabs.is_empty() {
            return self.run(Cmd::Close);
        }
        if self.keeps_open(|a| a.close_tab()) {
            return;
        }
        let gone = self.put_away();
        self.closed.push(gone.path);
        let i = self.tab.min(self.tabs.len() - 1);
        let t = self.tabs.remove(i);
        self.tab = i;
        self.bring(t);
    }

    fn close_at(&mut self, i: usize) {
        if i == self.tab {
            return self.close_tab();
        }
        let other = if i < self.tab { i } else { i - 1 };
        if self.tabs.get(other).is_none() {
            return;
        }
        if self.tabs[other].view.as_ref().is_some_and(|v| v.unsaved()) {
            self.go_to_other(other);
            return self.close_tab();
        }
        self.closed.push(self.tabs.remove(other).path);
        self.tab -= (i < self.tab) as usize;
    }

    fn close_others(&mut self) {
        let (stay, go): (Vec<Tab>, Vec<Tab>) =
            std::mem::take(&mut self.tabs).into_iter().partition(|t| t.view.as_ref().is_some_and(|v| v.unsaved()));
        self.closed.extend(go.into_iter().map(|t| t.path));
        self.tab = stay.len();
        if !stay.is_empty() {
            self.say("What is not saved stays open");
        }
        self.tabs = stay;
    }

    /// The file is gone, and its tab with it.
    pub fn forget_tab(&mut self, path: &Path) {
        if let Some(i) = self.tab_of(path) {
            self.tabs.remove(i);
            self.tab -= (i < self.tab) as usize;
        }
    }

    pub fn tab_cmd(&mut self, c: TabCmd) {
        let n = self.tabs.len() + 1;
        match c {
            TabCmd::Next(by) => self.go_to_tab((self.tab as i32 + by).rem_euclid(n as i32) as usize),
            TabCmd::To(i) => self.go_to_tab(i),
            TabCmd::Close => self.close_tab(),
            TabCmd::CloseAt(i) => self.close_at(i),
            TabCmd::Others => self.close_others(),
            TabCmd::Reopen => {
                if let Some(p) = self.closed.pop() {
                    self.open_beside(p);
                }
            }
            TabCmd::Move(i) => self.tab = i.min(n - 1),
        }
    }

    /// Which tab is under the mouse, counted from the left.
    pub fn tab_at(&self, x: f32, y: f32) -> Option<usize> {
        let hot = self.ui.at(x, y);
        self.keys().iter().position(|k| hot == id(("tab", *k)) || hot == id(("close tab", *k)))
    }

    fn keys(&self) -> Vec<u64> {
        let mut all: Vec<u64> = self.tabs.iter().map(|t| t.key).collect();
        all.insert(self.tab, self.tab_key);
        all
    }

    pub fn labels(&self) -> Vec<Label> {
        let label = |key, path: &Path, unsaved| Label {
            key,
            name: name_of(path),
            path: path.to_string_lossy().into_owned(),
            unsaved,
        };
        let others = self.tabs.iter();
        let mut all: Vec<Label> =
            others.map(|t| label(t.key, &t.path, t.view.as_ref().is_some_and(|v| v.unsaved()))).collect();
        all.insert(self.tab, label(self.tab_key, self.path.as_deref().unwrap_or(Path::new("")), self.unsaved()));
        all
    }

    /// For the tests: the names from the left, the one on the screen in brackets, and a star when it was not saved.
    pub fn tabs_in_words(&self) -> String {
        let words = self.labels().into_iter().enumerate().map(|(i, l)| {
            let name = l.name + if l.unsaved { "*" } else { "" };
            if i == self.tab { format!("[{name}]") } else { name }
        });
        words.collect::<Vec<_>>().join(" ")
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TabCmd {
    Next(i32),
    To(usize),
    Close,
    CloseAt(usize),
    /// All but the one on the screen, and what is not saved.
    Others,
    /// The one that was closed last.
    Reopen,
    /// The one on the screen goes to this place.
    Move(usize),
}

/// A part of the title bar that takes clicks and does not move the window.
pub fn keep_free(from: f32, to: f32, scale: f32) {
    TITLE_FREE.0.store((from * scale) as i32, Ordering::Relaxed);
    TITLE_FREE.1.store((to * scale) as i32, Ordering::Relaxed);
}

/// The button for one more. Says where it ends.
pub fn plus(pen: &mut Pen, x: f32, cmds: &mut Vec<Cmd>) -> f32 {
    let r = rect(x, 3.0, 26.0, 26.0);
    let key = id("new tab");
    pen.ui.add(key, r, Role::Button, "Open another file");
    pen.p.round(r, 4.0, pen.t.hover.alpha((pen.ui.hot == key) as u8 as f32));
    pen.p.icon(pen.g, icons::PLUS, 12.0, r, pen.t.quiet);
    pen.ring(key, r.inset(2.0), 4.0);
    pen.ui.tip(key, r, "Open another file (Ctrl+O)");
    if pen.ui.was_clicked(key) {
        cmds.push(Cmd::Open);
    }
    r.right()
}

/// How wide each is, and which ones there is room for. The one on the screen is always among them.
fn layout(room: f32, n: usize, now: usize) -> (f32, std::ops::Range<usize>) {
    const LEAST: f32 = 84.0;
    let fit = ((room / LEAST) as usize).clamp(1, n);
    let first = now.saturating_sub(fit - 1).max(if now < fit { 0 } else { now + 1 - fit }).min(n - fit);
    ((room / fit as f32).min(210.0).floor(), first..first + fit)
}

/// The tabs in the title bar. Says where they end.
pub fn draw(pen: &mut Pen, all: &[Label], now: usize, w: f32, active: bool, cmds: &mut Vec<Cmd>) -> f32 {
    let t = pen.t;
    let room = w - 3.0 * BUTTON - FREE - 62.0;
    let (each, seen) = layout(room.max(84.0), all.len(), now);
    let left = 4.0;
    let first = seen.start;
    pen.ui.ground(rect(0.0, 0.0, left + each * seen.len() as f32, TITLE_BAR), "tabs");
    for i in seen.clone() {
        let l = &all[i];
        let r = rect(left + (i - first) as f32 * each, 3.0, each - 2.0, TITLE_BAR - 6.0);
        let (key, close) = (id(("tab", l.key)), id(("close tab", l.key)));
        let words = if l.unsaved { format!("{}, not saved", l.name) } else { l.name.clone() };
        pen.ui.add(key, r, Role::Button, &words);
        pen.ui.state(Some(i == now), 0.0);
        let x = rect(r.right() - 24.0, r.y + 3.0, 20.0, r.h - 6.0);
        pen.ui.add(close, x, Role::Button, &format!("Close {}", l.name));
        let hot = pen.ui.hot == key || pen.ui.hot == close;
        if i == now {
            pen.p.round(r, 5.0, t.selected);
        } else if hot {
            pen.p.round(r, 5.0, t.hover);
        }
        if t.contrast && i == now {
            pen.p.outline(r, 5.0, 1.0, t.text);
        }
        // A line between two that have no ground of their own.
        if i + 1 < seen.end && i != now && i + 1 != now && !hot {
            pen.p.fill(rect(r.right(), 10.0, 1.0, TITLE_BAR - 20.0), t.line);
        }
        let ink = if i == now && active { t.text } else { t.quiet };
        pen.p.text(pen.g, &l.name, SMALL, rect(r.x + 10.0, r.y, r.w - 36.0, r.h), Align::Left, ink);
        if pen.ui.hot == close {
            pen.p.round(x, 4.0, t.hover);
        }
        if l.unsaved && pen.ui.hot != close {
            pen.p.dot(x.x + x.w / 2.0, x.y + x.h / 2.0, 3.5, ink);
        } else if hot || i == now {
            pen.p.icon(pen.g, icons::CLOSE, 8.0, x, ink);
        }
        pen.ring(key, r.inset(2.0), 4.0);
        pen.ring(close, x.inset(2.0), 4.0);
        pen.ui.tip(key, r, &l.path);
        pen.ui.tip(close, x, "Close (Ctrl+W)");
        // It comes when the mouse goes down, and follows it while it is held.
        if pen.ui.active == key {
            let to = first + (((pen.ui.x - left) / each).max(0.0) as usize).min(seen.len() - 1);
            if i != now {
                cmds.push(Cmd::Tab(TabCmd::To(i)));
            } else if to != now {
                cmds.push(Cmd::Tab(TabCmd::Move(to)));
            }
        } else if pen.ui.was_clicked(key) && i != now {
            cmds.push(Cmd::Tab(TabCmd::To(i)));
        }
        if pen.ui.was_clicked(close) {
            cmds.push(Cmd::Tab(TabCmd::CloseAt(i)));
        }
    }
    let end = left + each * seen.len() as f32;
    if seen.len() == all.len() {
        return end;
    }
    // There is no room for all of them, so a list has the rest.
    let r = rect(end + 2.0, 3.0, 26.0, 26.0);
    let key = id("all tabs");
    pen.ui.add(key, r, Role::Menu, "All tabs");
    pen.p.round(r, 4.0, t.hover.alpha((pen.ui.hot == key) as u8 as f32));
    pen.p.icon(pen.g, icons::DOWN, 10.0, r, t.quiet);
    pen.ring(key, r.inset(2.0), 4.0);
    pen.ui.tip(key, r, "All tabs");
    if pen.ui.was_clicked(key) {
        let row =
            |(i, l): (usize, &Label)| Item { on: i == now, ..item(icons::FILE, &l.name, "", Cmd::Tab(TabCmd::To(i))) };
        cmds.push(Cmd::Menu(all.iter().enumerate().map(row).collect(), r));
    }
    r.right()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_one_on_the_screen_can_be_seen() {
        for n in 1..40 {
            for now in 0..n {
                for room in [84.0, 200.0, 500.0, 1500.0] {
                    let (w, r) = layout(room, n, now);
                    assert!(r.contains(&now) && r.end <= n && w * r.len() as f32 <= room.max(84.0));
                }
            }
        }
        assert_eq!(layout(1000.0, 2, 0), (210.0, 0..2));
    }
}
