//! What is done with a file from its window: another name, a part of it, its words, and the song after it.

use crate::app::{App, Question, post};
use crate::files::{self, Kind};
use crate::ui::{Field, icons, id};
use crate::view::*;
use crate::views::gallery::GalleryView;
use crate::views::picture::PictureView;
use crate::views::video::VideoView;
use std::hash::{BuildHasher, RandomState};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::{MSG, PM_REMOVE, PeekMessageW, WM_CHAR};

const IN_ARCHIVE: &str = "This file is inside an archive";

fn is_song(p: &Path) -> bool {
    files::kind_by_name(p) == Some(Kind::Audio)
}

/// Why a file can't be called this.
fn bad_name(name: &str) -> Option<&'static str> {
    if name.is_empty() || name.chars().all(|c| c == '.') {
        Some("A file needs a name.")
    } else if name.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']) || name.chars().any(|c| c < ' ') {
        Some("A name can't have any of these: \\ / : * ? \" < > |")
    } else if name.ends_with(['.', ' ']) {
        Some("A name can't end with a dot or a space.")
    } else {
        None
    }
}

/// Does another file have this name already? The same name with other large letters is the same file, but not always:
/// some folders keep them apart, and Windows does not take every letter for the same that Unicode does.
fn is_taken(from: &Path, to: &Path) -> bool {
    let lower = |p: &Path| p.to_string_lossy().to_lowercase();
    let same =
        || lower(from) == lower(to) && matches!((from.canonicalize(), to.canonicalize()), (Ok(a), Ok(b)) if a == b);
    to.symlink_metadata().is_ok() && !same()
}

fn give_name(from: &Path, to: &Path) -> Result<(), String> {
    if is_taken(from, to) {
        return Err("There is already a file with this name.".into());
    }
    let mut tried = std::fs::rename(from, to);
    // A video needs a moment until it is let go.
    for _ in 0..10 {
        match &tried {
            Err(e) if matches!(e.raw_os_error(), Some(5 | 32)) => {
                std::thread::sleep(Duration::from_millis(50));
                tried = std::fs::rename(from, to);
            }
            _ => break,
        }
    }
    tried.map_err(|e| match e.raw_os_error() {
        Some(32) => "Not renamed. Another program uses the file.".into(),
        Some(5) => "Not renamed. This folder can't be written to.".into(),
        _ => "Not renamed. Windows does not take this name.".to_string(),
    })
}

impl App {
    pub fn in_gallery(&mut self) -> Option<&mut GalleryView> {
        self.view.as_mut()?.as_any().downcast_mut()
    }

    pub fn picture(&mut self) -> Option<&mut PictureView> {
        self.view.as_mut()?.as_any().downcast_mut()
    }

    /// The keys that are different in a preview from the Explorer.
    pub fn peek_key(&mut self, k: VIRTUAL_KEY, again: bool) -> bool {
        let cuts = self.picture().is_some_and(|v| v.crop.is_some());
        if self.in_gallery().is_some() || cuts || self.question.is_some() || self.ui.ring {
            return false;
        }
        if self.view.as_ref().is_some_and(|v| v.edits()) {
            // Whoever begins to write goes on writing.
            self.touched |= matches!(k.0, 0x30..=0x5a | 0x60..=0x6f | 0xba..=0xe2) || k == VK_RETURN;
            if self.touched {
                return false;
            }
        }
        if k == VK_SPACE {
            // Windows has already made a letter of it, and that would be written into a text.
            let mut m = MSG::default();
            let _ = unsafe { PeekMessageW(&mut m, Some(self.hwnd), WM_CHAR, WM_CHAR, PM_REMOVE) };
        }
        let by = match k {
            VK_SPACE if again => return true,
            VK_SPACE => {
                self.run(Cmd::Close);
                return true;
            }
            VK_LEFT | VK_UP => -1,
            VK_RIGHT | VK_DOWN => 1,
            _ => return false,
        };
        if !(again && self.pending.is_some()) {
            self.run(Cmd::Step(by));
        }
        true
    }

    pub fn has_gallery(&self) -> bool {
        // One photo is enough. Beside a song there may be some, too.
        self.path.is_some()
            && match self.kind {
                Kind::Picture | Kind::Video => true,
                Kind::Audio => self.list.iter().any(|p| crate::views::gallery::belongs(p)),
                _ => false,
            }
    }

    /// All photos and videos at once, and from there back to the one before.
    pub fn gallery(&mut self) {
        if self.in_gallery().is_some() {
            return self.leave_gallery(None);
        }
        if !self.has_gallery() {
            if self.path.is_some() {
                self.say("There are no photos or videos to show here");
            }
            return;
        }
        // The folder may still be being read. What is found comes in later.
        let own: Vec<PathBuf> = self.path.iter().cloned().collect();
        let v = GalleryView::new(if self.list.is_empty() { &own } else { &self.list }, self.path.as_deref());
        self.slides_end();
        self.leave_view();
        // What is still being read would take its place.
        self.turn += 1;
        self.show(Box::new(v));
        self.make_room();
        self.set_title();
    }

    pub fn leave_gallery(&mut self, to: Option<PathBuf>) {
        self.from_gallery = true;
        if let Some(p) = to.or_else(|| self.path.clone()) {
            self.open(p);
        }
    }

    pub fn ask_name(&mut self) {
        let Some(path) = self.path.clone().filter(|_| self.kind != Kind::Folder) else { return };
        if path.starts_with(crate::archive::place()) || self.book.is_some() {
            return self.say(IN_ARCHIVE);
        }
        if self.unsaved() {
            return self.say("Save your changes first");
        }
        let mut f = Field::default();
        f.set(&self.name());
        // The ending stays, unless you go there.
        f.caret = path.file_stem().map_or(0, |s| s.to_string_lossy().len()).min(f.text.len());
        self.question =
            Some(Question::with_field("Rename this file", "Rename", Cmd::SetText("rename".into(), "".into()), f, path));
        self.ui.focus = id("answer field");
        self.dirty = true;
    }

    pub fn rename(&mut self) {
        let Some(q) = &mut self.question else { return };
        let from = q.path.clone();
        let Some(name) = q.field.as_ref().map(|f| f.text.trim().to_string()) else { return };
        if self.path.as_ref() != Some(&from) || from.file_name().is_some_and(|n| *n == *name) {
            return self.question = None;
        }
        let to = from.with_file_name(&name);
        let why = bad_name(&name).or_else(|| is_taken(&from, &to).then_some("There is already a file with this name."));
        if let Some(why) = why {
            q.text = why.into();
            self.ui.focus = id("answer field");
            return;
        }
        self.question = None;
        // A picture is not read any more. Everything else is let go first, and comes back where it was.
        let still = self.picture().is_some();
        let spot = self.view.as_ref().and_then(|v| v.spot());
        let at = self.view.as_mut().and_then(|v| v.as_any().downcast_ref::<VideoView>()).map(|v| v.player.time());
        self.leave_view();
        if !still {
            self.view = None;
        }
        let turn = self.turn;
        std::thread::spawn(move || {
            let done = give_name(&from, &to);
            post(move |a| {
                if let Err(why) = done {
                    a.say(&why);
                    if a.turn == turn && a.view.is_none() {
                        a.reopen();
                    }
                    return;
                }
                a.list.iter_mut().filter(|p| **p == from).for_each(|p| *p = to.clone());
                a.store.forget(&from);
                a.say("Renamed");
                if a.turn != turn {
                    return;
                }
                if still {
                    a.changed = crate::picture::store::changed(&to).map(|w| (to.clone(), w));
                    a.path = Some(to);
                    a.look_at_folder_again();
                    return a.set_title();
                }
                if let Some(t) = at.filter(|_| a.s.yes("remember")) {
                    a.s.set_place(&from, 0.0);
                    a.s.set_place(&to, t);
                }
                if a.how == crate::views::As::Itself {
                    a.open(to);
                } else {
                    a.path = Some(to);
                    a.look_at_folder_again();
                    a.set_title();
                    a.open_as(a.how);
                }
                a.spot = spot;
            });
        });
    }

    /// Writes what is left of the picture. While that takes a moment, it goes on showing it.
    pub fn save_crop(&mut self, replace: bool) {
        let Some(path) = self.path.clone() else { return };
        let Some(v) = self.picture().filter(|v| v.crop.is_some()) else { return };
        if replace && !crate::views::crop::can_replace(&path) {
            return self.say("This kind of file can't be written. Save a copy.");
        }
        if path.starts_with(crate::archive::place()) {
            return self.say(IN_ARCHIVE);
        }
        let (from, mirrored, part) = v.cut_out();
        v.stop_crop();
        let turn = self.turn;
        std::thread::spawn(move || {
            unsafe {
                use windows::Win32::System::Com::*;
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            }
            let done = crate::views::crop::write(&path, &from, mirrored, part, replace);
            post(move |a| match done {
                Ok(to) => {
                    a.store.forget(&path);
                    let name = to.file_name().unwrap_or_default().to_string_lossy().into_owned();
                    a.say(&if to == path {
                        "Replaced. The one before is in the Recycle Bin.".into()
                    } else {
                        format!("Saved as {name}")
                    });
                    if to != path
                        && !a.list.contains(&to)
                        && let Some(i) = a.list.iter().position(|p| *p == path)
                    {
                        a.list.insert(i + 1, to.clone());
                    }
                    if a.turn == turn {
                        a.open(to);
                    }
                }
                Err(why) => a.say(&why),
            });
        });
    }

    pub fn copy_words(&mut self) {
        let Some((from, turn, part)) = self.picture().filter(|v| !v.quick).map(|v| v.cut_out()) else { return };
        std::thread::spawn(move || {
            unsafe {
                use windows::Win32::System::Com::*;
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            let words = crate::ocr::read(&crate::views::crop::cut(&from, turn, part));
            post(move |a| match words {
                Ok(w) if files::copy_text(&w) => a.say("Words copied"),
                Ok(_) => a.say("Another program holds the clipboard. Try again."),
                Err(why) => a.say(&why),
            });
        });
    }

    // -------------------------------------------------------- one song after the other

    /// The songs beside this one, in the order in which they play.
    fn songs(&mut self) -> Vec<PathBuf> {
        let mut all: Vec<PathBuf> =
            self.list.iter().filter(|p| is_song(p) || Some(*p) == self.path.as_ref()).cloned().collect();
        if !self.s.yes("shuffle") {
            return all;
        }
        let known = self.any_order.len() == all.len() && all.iter().all(|p| self.any_order.contains(p));
        if !known {
            let by = RandomState::new();
            all.sort_by_key(|p| (Some(p) != self.path.as_ref(), by.hash_one(p)));
            self.any_order = all;
        }
        self.any_order.clone()
    }

    /// Says no when there is none, so that the last one is the end.
    pub fn step_song(&mut self, by: i32, around: bool) -> bool {
        let all = self.songs();
        let n = all.len() as i32;
        let Some(i) = all.iter().position(|p| Some(p) == self.path.as_ref()).filter(|_| n > 1) else { return false };
        let to = i as i32 + by;
        if !around && !(0..n).contains(&to) {
            return false;
        }
        self.open(all[to.rem_euclid(n) as usize].clone());
        true
    }

    pub fn shuffle(&mut self) {
        let on = !self.s.yes("shuffle");
        self.s.set("shuffle", if on { "yes" } else { "no" });
        self.any_order.clear();
        crate::views::settings::refresh();
        self.say(if on { "Songs play in any order" } else { "Songs play in their order" });
    }

    /// When a song is over the next one begins.
    pub fn go_on_playing(&mut self) {
        if self.peek || self.kind != Kind::Audio || self.pending.is_some() || self.pressed || !self.s.yes("next-song") {
            return;
        }
        let over = self.view.as_mut().is_some_and(|v| v.as_any().downcast_ref::<VideoView>().is_some_and(|v| v.over()));
        if !over {
            self.over_since = None;
            return;
        }
        // Only when it has just ended, not each time one looks at a song that is over.
        if self.over_since.replace(Instant::now()).is_none() {
            self.step_song(1, false);
        }
    }

    /// The part of the menu that is about the folder and the name.
    pub fn more_deeds(&self, m: &mut Vec<Item>) {
        if self.has_gallery() {
            m.push(item(icons::GALLERY, "Gallery", "G", Cmd::Gallery));
        }
        m.push(item(icons::RENAME, "Rename", "F2", Cmd::Rename));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        for n in ["", "..", "a/b", "a:b", "what?", "a.", "a "] {
            assert!(bad_name(n).is_some(), "{n}");
        }
        for n in ["a", "a b.jpg", ".gitignore", "é ü 漢字.png"] {
            assert!(bad_name(n).is_none(), "{n}");
        }
    }

    #[test]
    fn letters_that_only_look_the_same() {
        let d = std::env::temp_dir().join(format!("oddviewer-ohm-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        // The sign for ohm and the Greek letter: one small letter, but two files.
        let (a, b) = (d.join("10k\u{2126}.txt"), d.join("10k\u{3a9}.txt"));
        std::fs::write(&a, "a").unwrap();
        std::fs::write(&b, "b").unwrap();
        assert!(give_name(&a, &b).is_err());
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "b");
        let large = d.join("10K\u{2126}.TXT");
        assert!(give_name(&a, &large).is_ok());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_name_that_is_taken_stays() {
        let d = std::env::temp_dir().join(format!("oddviewer-names-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (a, b) = (d.join("a.txt"), d.join("b.txt"));
        std::fs::write(&a, "a").unwrap();
        std::fs::write(&b, "b").unwrap();
        assert!(give_name(&a, &b).is_err());
        assert_eq!(std::fs::read(&b).unwrap(), b"b");
        assert!(give_name(&a, &d.join("A.txt")).is_ok());
        assert!(give_name(&d.join("A.txt"), &d.join("c.txt")).is_ok());
        assert!(d.join("c.txt").exists() && !a.exists());
        std::fs::remove_dir_all(&d).unwrap();
    }
}
