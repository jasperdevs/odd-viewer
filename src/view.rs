//! What every kind of file can do in the window, and the bar at the bottom that all of them share.

use crate::gfx::*;
use crate::settings::Settings;
use crate::theme::Color;
use crate::ui::*;
use std::path::PathBuf;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;

#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    Open,
    /// Something from inside an archive: opens in this window, and Back returns.
    OpenInside(PathBuf),
    Back,
    Step(i32),
    First,
    Last,
    FullScreen,
    Close,
    Copy,
    CopyPath,
    ShowInFolder,
    OpenWith,
    Delete,
    DeleteForGood,
    Print,
    Wallpaper,
    Info,
    Settings,
    Pin,
    Slides,
    Zoom(f32),
    ZoomTo(f32),
    Fit,
    Turn(i32),
    Flip,
    SaveCopy,
    Edit,
    Replace,
    Play,
    Seek(f64),
    Frame(i32),
    Volume(f32),
    Mute,
    Speed(f64),
    Sound(i64),
    Subtitle(i64),
    SubtitleFile,
    Captions,
    Repeat,
    SaveFrame,
    Find,
    FindNext(i32),
    Wrap,
    Page(i32),
    GoToPage,
    Sheet(usize),
    AsText,
    AsBytes,
    AsPicture,
    Link(String),
    Menu(Vec<Item>, Rect),
    More(Rect),
    Say(String),
    SetText(String, String),
    Tab(crate::tabs::TabCmd),
    /// Everything in an archive, into a folder beside it.
    Extract,
    /// One file or folder of it, by its name in there.
    ExtractOne(String),
    StopExtract,
    /// All photos and videos of the folder at once, and back.
    Gallery,
    /// One of them.
    Show(PathBuf),
    Rename,
    /// Cut the picture. Once more, and it stops.
    Crop,
    CropShape(f32),
    /// True: in place of the file. False: beside it.
    CropSave(bool),
    /// What is written in the picture goes to the clipboard.
    CopyWords,
    Shuffle,
    Nothing,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub icon: char,
    pub text: String,
    pub keys: &'static str,
    pub on: bool,
    pub cmd: Cmd,
}

pub fn item(icon: char, text: &str, keys: &'static str, cmd: Cmd) -> Item {
    Item { icon, text: text.into(), keys, on: false, cmd }
}

pub fn line() -> Item {
    item(' ', "", "", Cmd::Nothing)
}

pub enum Tool {
    Button { icon: char, name: &'static str, on: bool, enabled: bool, cmd: Cmd },
    Words { text: String, width: f32, name: &'static str, cmd: Cmd },
    Line,
}

pub fn tool(icon: char, name: &'static str, cmd: Cmd) -> Tool {
    Tool::Button { icon, name, on: false, enabled: true, cmd }
}

pub struct Stage<'a> {
    pub pen: Pen<'a>,
    /// Where the file is shown.
    pub area: Rect,
    pub scale: f32,
    pub s: &'a Settings,
    pub cmds: &'a mut Vec<Cmd>,
    /// How much of the bar can be seen, from 0 to 1.
    pub bar: f32,
    pub full: bool,
    /// The picture goes to the edges of the window, and everything else lies over it.
    pub over: bool,
    /// What is behind a picture that does not fill the window.
    pub ground: Color,
}

pub const BAR: f32 = 40.0;

impl Stage<'_> {
    /// The place of a bar of this size: in the middle, 12 above the edge.
    pub fn bar_ground(&mut self, width: f32, height: f32) -> Rect {
        let w = width.min(self.area.w - 16.0).max(0.0);
        let r = rect(
            (self.area.x + (self.area.w - w) / 2.0).round(),
            (self.area.bottom() - height - 12.0).round(),
            w,
            height,
        );
        let seen = if self.over && !self.pen.t.contrast { 0.86 } else { 1.0 };
        self.pen.p.round(r, 8.0, self.pen.t.popup.alpha(seen));
        if self.pen.t.contrast {
            self.pen.p.outline(r, 8.0, 1.0, self.pen.t.line);
        }
        self.pen.ui.ground(r, "Tools");
        r
    }

    pub fn tools(&mut self, tools: Vec<Tool>) {
        if self.bar <= 0.0 && !crate::views::readable::asked() {
            return;
        }
        let wide = |t: &Tool| match t {
            Tool::Button { .. } => 32.0,
            Tool::Words { width, .. } => *width,
            Tool::Line => 9.0,
        };
        let mut tools = tools;
        // In a narrow window the least needed goes first. The rest is in the menu.
        while tools.len() > 4 && tools.iter().map(wide).sum::<f32>() + 8.0 > self.area.w - 16.0 {
            tools.remove(tools.len() - 3);
        }
        let all: f32 = tools.iter().map(wide).sum::<f32>() + 8.0;
        self.pen.p.opacity.set(self.bar);
        let r = self.bar_ground(all, BAR);
        self.row(tools, r.x + 4.0, r.y + 4.0);
        self.pen.p.opacity.set(1.0);
    }

    pub fn row(&mut self, tools: Vec<Tool>, mut x: f32, y: f32) -> f32 {
        for t in tools {
            match t {
                Tool::Button { icon, name, on, enabled, cmd } => {
                    let r = rect(x, y, 32.0, 32.0);
                    if self.pen.icon_button(name, icon, r, name, on, enabled) {
                        self.cmds.push(match cmd {
                            Cmd::More(_) => Cmd::More(r),
                            Cmd::Menu(items, _) => Cmd::Menu(items, r),
                            c => c,
                        });
                    }
                    x += 32.0;
                }
                Tool::Words { text, width, name, cmd } => {
                    let r = rect(x, y, width, 32.0);
                    if cmd == Cmd::Nothing {
                        self.pen.p.text(self.pen.g, &text, SMALL, r, Align::Center, self.pen.t.text);
                    } else if self.words(name, &text, r) {
                        self.cmds.push(match cmd {
                            Cmd::Menu(items, _) => Cmd::Menu(items, r),
                            c => c,
                        });
                    }
                    x += width;
                }
                Tool::Line => {
                    self.pen.p.fill(rect(x + 4.0, y + 8.0, 1.0, 16.0), self.pen.t.line.alpha(2.0));
                    x += 9.0;
                }
            }
        }
        x
    }

    pub fn words(&mut self, name: &str, text: &str, r: Rect) -> bool {
        let key = id(name);
        self.pen.ui.add(key, r, Role::Button, &format!("{name}, {text}"));
        let f = self.pen.ui.fade(key, (self.pen.ui.hot == key) as u8 as f32, 100.0);
        self.pen.p.round(r, 4.0, self.pen.t.hover.alpha(f));
        self.pen.p.text(self.pen.g, text, SMALL, r, Align::Center, self.pen.t.text);
        self.pen.ring(key, r, 4.0);
        self.pen.ui.was_clicked(key)
    }

    /// For what can't be shown, or not yet: a title and a sentence in the middle.
    pub fn say(&mut self, title: &str, text: &str) {
        let a = self.area;
        let y = a.y + a.h * 0.42;
        self.pen.p.text(
            self.pen.g,
            title,
            SUBTITLE,
            rect(a.x + 16.0, y - 28.0, a.w - 32.0, 28.0),
            Align::Center,
            self.pen.t.text,
        );
        let w = (a.w - 32.0).min(360.0);
        self.pen.p.lines(
            self.pen.g,
            text,
            TEXT,
            rect(a.x + (a.w - w) / 2.0, y + 4.0, w, 100.0),
            Align::Center,
            self.pen.t.quiet,
        );
    }
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Mods {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub w: f32,
    pub h: f32,
    pub grows: bool,
}

/// A place in a file by its words. They are the same in the finished page and in the text it is made from.
pub struct Here {
    pub words: String,
    /// How far down it is, from 0 to 1.
    pub part: f64,
    /// It was chosen with the mouse, and stays chosen.
    pub picked: bool,
}

impl Here {
    /// Where the words are in another form of the same text, as near to the same place as possible.
    pub fn find(&self, all: &str) -> Option<std::ops::Range<usize>> {
        let near = |w: &str| {
            let at = (self.part * all.len() as f64) as usize;
            memchr::memmem::find_iter(all.as_bytes(), w.as_bytes()).take(5000).min_by_key(|p| p.abs_diff(at))
        };
        let whole = self.words.trim();
        if self.picked
            && let Some(p) = near(whole).filter(|_| !whole.is_empty())
        {
            return Some(p..p + whole.len());
        }
        // Signs for bold, links, and headings stand between the words. So the longest row without them is looked for.
        let words: Vec<&str> = whole.split(|c: char| c.is_whitespace() || "*_`#<>[]()|".contains(c)).take(60).collect();
        let words: Vec<&str> = words.into_iter().filter(|w| !w.is_empty()).collect();
        for n in [6, 4, 3, 2, 1] {
            for w in words.windows(n).take(12) {
                let w = w.join(" ");
                if w.len() >= 4
                    && let Some(p) = near(&w)
                {
                    return Some(p..p + w.len());
                }
            }
        }
        None
    }
}

/// Makes the same picture for the new graphics card.
pub type Carry<'a> = &'a dyn Fn(&ID2D1Bitmap1) -> Option<ID2D1Bitmap1>;

pub trait View {
    fn paint(&mut self, st: &mut Stage);
    fn bar(&mut self, st: &mut Stage);
    /// The bar goes away when the mouse rests.
    fn hides_bar(&self) -> bool {
        true
    }
    fn press(&mut self, _x: f32, _y: f32, _m: Mods, _clicks: u32) {}
    fn drag(&mut self, _x: f32, _y: f32) {}
    fn release(&mut self) {}
    /// The mouse was pressed and let go at the same place.
    fn click(&mut self) -> Option<Cmd> {
        None
    }
    fn wheel(&mut self, _x: f32, _y: f32, _dx: f32, _dy: f32, _m: Mods, _s: &Settings) -> Option<Cmd> {
        None
    }
    fn key(&mut self, _key: u16, _m: Mods) -> bool {
        false
    }
    fn typed(&mut self, _c: char) {}
    /// False when it is nothing for this kind of file.
    fn cmd(&mut self, _c: &Cmd, _hwnd: HWND, _s: &mut Settings) -> bool {
        false
    }
    fn menu(&self) -> Vec<Item> {
        vec![]
    }
    fn facts(&self) -> Vec<(String, String)> {
        vec![]
    }
    /// Has to be drawn again without anybody doing something. In how many seconds.
    fn moves(&self) -> Option<f64> {
        None
    }
    /// Keys write into it. They come here before they do anything else.
    fn edits(&self) -> bool {
        false
    }
    /// Something was changed that is not in the file yet.
    fn unsaved(&self) -> bool {
        false
    }
    /// Writes what was changed into the file, or into another one. What it says is for the person.
    fn save(&mut self, _to: Option<&std::path::Path>) -> Result<&'static str, String> {
        Ok("Saved")
    }
    /// What was changed does not matter any more.
    fn forget(&mut self) {}
    /// Where it stands, for when the file is opened again.
    fn spot(&self) -> Option<(f64, f64)> {
        None
    }
    fn go_to_spot(&mut self, _spot: (f64, f64)) {}
    /// Where you read, for when the same file is shown in another way.
    fn here(&self) -> Option<Here> {
        None
    }
    fn go_here(&mut self, _h: &Here) {}
    /// It shows all files of the folder, and none of them is open.
    fn is_gallery(&self) -> bool {
        false
    }
    /// The picture lies under the window and not in it.
    fn has_hole(&self) -> bool {
        false
    }
    /// For what fills the window up to its edges: its size in points, and whether it may be made larger than that.
    fn shape(&self) -> Option<Shape> {
        None
    }
    /// Another graphics card draws from now on. What was made for the old one goes, or is carried over.
    fn renew(&mut self, _carry: Carry) {}
    fn as_any(&mut self) -> &mut dyn std::any::Any;
}
