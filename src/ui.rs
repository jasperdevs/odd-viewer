//! Buttons, switches, lists, and fields. They are drawn anew each time and answer at once: `if ui.button(...)`.
//! What was drawn last time says what lies under the pointer, the topmost first.

use crate::gfx::*;
use crate::theme::*;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::time::Instant;

pub type Id = u64;

pub fn id(name: impl Hash) -> Id {
    let mut h = std::hash::DefaultHasher::new();
    name.hash(&mut h);
    h.finish() | 1
}

pub mod icons {
    pub const CLOSE: char = '\u{E8BB}';
    pub const MINIMIZE: char = '\u{E921}';
    pub const MAXIMIZE: char = '\u{E922}';
    pub const RESTORE: char = '\u{E923}';
    pub const LEFT: char = '\u{E76B}';
    pub const RIGHT: char = '\u{E76C}';
    pub const UP: char = '\u{E70E}';
    pub const DOWN: char = '\u{E70D}';
    pub const PLUS: char = '\u{E710}';
    pub const MINUS: char = '\u{E738}';
    pub const ROTATE: char = '\u{E7AD}';
    pub const DELETE: char = '\u{E74D}';
    pub const MORE: char = '\u{E712}';
    pub const PLAY: char = '\u{E768}';
    pub const PLAY_FULL: char = '\u{F5B0}';
    pub const PAUSE_FULL: char = '\u{F8AE}';
    pub const BEFORE: char = '\u{E892}';
    pub const AFTER: char = '\u{E893}';
    pub const PAUSE: char = '\u{E769}';
    pub const VOLUME: char = '\u{E767}';
    pub const MUTE: char = '\u{E74F}';
    pub const FULL: char = '\u{E740}';
    pub const WINDOW: char = '\u{E73F}';
    pub const SEARCH: char = '\u{E721}';
    pub const SETTINGS: char = '\u{E713}';
    pub const COPY: char = '\u{E8C8}';
    pub const FOLDER: char = '\u{E838}';
    pub const OPEN_WITH: char = '\u{E7AC}';
    pub const INFO: char = '\u{E946}';
    pub const CAPTIONS: char = '\u{ED1E}';
    /// Drawn by `Painter::icon`, because the font has none.
    pub const LYRICS: char = '\u{F0001}';
    pub const REPEAT: char = '\u{E8EE}';
    pub const SPEED: char = '\u{EC57}';
    pub const EDIT: char = '\u{E70F}';
    pub const SAVE: char = '\u{E74E}';
    pub const WRAP: char = '\u{E751}';
    pub const FILE: char = '\u{E8A5}';
    pub const CROP: char = '\u{E7A8}';
    pub const GALLERY: char = '\u{F0E2}';
    pub const WORDS: char = '\u{E8C1}';
    pub const SHUFFLE: char = '\u{E8B1}';
    pub const RENAME: char = '\u{E8AC}';
    pub const PICTURE: char = '\u{E8B9}';
    pub const VIDEO: char = '\u{E714}';
    pub const MUSIC: char = '\u{E8D6}';
    pub const PACKAGE: char = '\u{E7B8}';
    pub const FONT: char = '\u{E8D2}';
    pub const TABLE: char = '\u{E80A}';
    pub const CHECK: char = '\u{E73E}';
    pub const WALLPAPER: char = '\u{E771}';
    pub const PRINT: char = '\u{E749}';
    pub const LINK: char = '\u{E71B}';
    pub const PIN: char = '\u{E718}';
    pub const SLIDES: char = '\u{E786}';
    pub const CONTENTS: char = '\u{E8FD}';
    pub const CODE: char = '\u{E943}';
    pub const FIT: char = '\u{E9A6}';
    pub const KEYBOARD: char = '\u{E765}';
    pub const SLIDERS: char = '\u{E9E9}';
    pub const FLIP: char = '\u{E8AB}';
    pub const MOUSE: char = '\u{E962}';
    pub const CLOCK: char = '\u{E81C}';
    pub const THEME: char = '\u{E793}';
    pub const RESET: char = '\u{E777}';
    pub const UPDATE: char = '\u{E895}';
    pub const HEART: char = '\u{EB51}';
    pub const FRAME: char = '\u{E722}';
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Role {
    Button,
    Switch,
    Slider,
    Field,
    Row,
    Menu,
    Page,
    Link,
    Text,
    /// Only keeps the pointer from what lies under it.
    Ground,
}

#[derive(Clone, Debug)]
pub struct Widget {
    pub id: Id,
    pub rect: Rect,
    pub name: String,
    pub role: Role,
    pub on: Option<bool>,
    pub value: f32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Cursor {
    Arrow,
    Hand,
    Text,
    Move,
    Across,
    Down,
    Falling,
    Rising,
    Hidden,
}

pub struct Ui {
    pub x: f32,
    pub y: f32,
    pub inside: bool,
    pub down: bool,
    pub shown: Vec<Widget>,
    next: Vec<Widget>,
    pub hot: Id,
    pub active: Id,
    pub focus: Id,
    pub ring: bool,
    clicked: Id,
    double: bool,
    fades: HashMap<Id, f32>,
    pub dt: f32,
    pub animate: bool,
    /// Zooming and scrolling glide for a moment, so that the eye can follow. This is no decoration.
    pub glide: bool,
    /// Something still moves: draw again.
    pub again: bool,
    pub cursor: Cursor,
    tip_since: Instant,
    tip_for: Id,
    pub tip: Option<(Rect, String)>,
    scroll_grab: f32,
    /// Everything a widget does not get: keys for a field.
    pub typed: Vec<Typed>,
    pub modal: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Typed {
    Char(char),
    Key(u16, bool, bool),
}

impl Ui {
    pub fn new() -> Ui {
        Ui {
            x: -1.0,
            y: -1.0,
            inside: false,
            down: false,
            shown: vec![],
            next: vec![],
            hot: 0,
            active: 0,
            focus: 0,
            ring: false,
            clicked: 0,
            double: false,
            fades: HashMap::new(),
            dt: 0.0,
            animate: true,
            glide: crate::theme::animations_wanted(),
            again: false,
            cursor: Cursor::Arrow,
            tip_since: Instant::now(),
            tip_for: 0,
            tip: None,
            scroll_grab: 0.0,
            typed: vec![],
            modal: false,
        }
    }

    pub fn at(&self, x: f32, y: f32) -> Id {
        self.shown.iter().rev().find(|w| w.rect.has(x, y) && w.role != Role::Text).map_or(0, |w| w.id)
    }

    pub fn moved(&mut self, x: f32, y: f32) {
        (self.x, self.y, self.inside) = (x, y, true);
        let hot = self.at(x, y);
        if hot != self.hot {
            (self.hot, self.tip_for, self.tip_since) = (hot, hot, Instant::now());
        }
    }

    pub fn left(&mut self) {
        if !self.down {
            (self.inside, self.hot, self.tip_for, self.x, self.y) = (false, 0, 0, -1.0, -1.0);
        }
    }

    /// Says if a widget took it. If not, it is for the page.
    pub fn press(&mut self, x: f32, y: f32) -> bool {
        self.moved(x, y);
        self.down = true;
        self.ring = false;
        self.tip_for = 0;
        self.active = self.hot;
        let field = self.shown.iter().any(|w| w.id == self.hot && w.role == Role::Field);
        self.focus = if field { self.hot } else { 0 };
        self.hot != 0
    }

    pub fn release(&mut self, x: f32, y: f32) {
        self.moved(x, y);
        self.down = false;
        if self.active != 0 && self.active == self.hot {
            self.clicked = self.active;
        }
        self.active = 0;
    }

    pub fn cancel(&mut self) {
        (self.down, self.active) = (false, 0);
    }

    pub fn double(&mut self) {
        self.double = true;
    }

    /// Tab, in the order you read.
    pub fn tab(&mut self, back: bool) {
        let all: Vec<Id> =
            self.shown.iter().filter(|w| !matches!(w.role, Role::Ground | Role::Text)).map(|w| w.id).collect();
        if all.is_empty() {
            return;
        }
        let n = all.len();
        let i = match all.iter().position(|i| *i == self.focus) {
            Some(i) if back => (i + n - 1) % n,
            Some(i) => (i + 1) % n,
            None if back => n - 1,
            None => 0,
        };
        self.focus = all[i];
        self.ring = true;
    }

    pub fn press_focused(&mut self) -> bool {
        let is = self.focus != 0
            && self.shown.iter().any(|w| w.id == self.focus && !matches!(w.role, Role::Field | Role::Ground));
        if is {
            self.clicked = self.focus;
        }
        is
    }

    pub fn click(&mut self, id: Id) {
        self.clicked = id;
    }

    pub fn in_field(&self) -> bool {
        self.focus != 0 && self.shown.iter().any(|w| w.id == self.focus && w.role == Role::Field)
    }

    pub fn begin(&mut self, dt: f32) {
        self.dt = dt;
        self.again = false;
        self.cursor = Cursor::Arrow;
        self.next.clear();
        self.tip = None;
    }

    pub fn end(&mut self) {
        self.shown = std::mem::take(&mut self.next);
        self.clicked = 0;
        self.double = false;
        self.typed.clear();
        if self.inside && !self.down {
            let hot = self.at(self.x, self.y);
            if hot != self.hot {
                (self.hot, self.tip_for, self.tip_since) = (hot, hot, Instant::now());
                self.again = true;
            }
        }
        if self.focus != 0 && !self.shown.iter().any(|w| w.id == self.focus) {
            self.focus = 0;
        }
    }

    pub fn add(&mut self, id: Id, rect: Rect, role: Role, name: &str) {
        self.next.push(Widget { id, rect, name: name.to_string(), role, on: None, value: 0.0 });
    }

    pub fn state(&mut self, on: Option<bool>, value: f32) {
        if let Some(w) = self.next.last_mut() {
            (w.on, w.value) = (on, value);
        }
    }

    pub fn ground(&mut self, rect: Rect, name: &str) {
        self.add(id(("ground", name)), rect, Role::Ground, name);
    }

    pub fn was_clicked(&self, id: Id) -> bool {
        self.clicked == id
    }

    pub fn was_doubled(&self, id: Id) -> bool {
        self.double && (self.active == id || self.hot == id)
    }

    /// A number that moves to where it should be instead of jumping there.
    pub fn fade(&mut self, id: Id, to: f32, ms: f32) -> f32 {
        let v = self.fades.entry(id).or_insert(to);
        if !self.animate || ms <= 0.0 {
            *v = to;
            return to;
        }
        if *v != to {
            let step = self.dt * 1000.0 / ms;
            *v = if *v < to { (*v + step).min(to) } else { (*v - step).max(to) };
            self.again |= *v != to;
        }
        *v
    }

    pub fn set_fade(&mut self, id: Id, v: f32) {
        self.fades.insert(id, v);
    }

    pub fn tip(&mut self, id: Id, r: Rect, text: &str) {
        if self.tip_for == id && self.hot == id && !self.down && self.tip_since.elapsed().as_millis() > 500 {
            self.tip = Some((r, text.to_string()));
        }
    }

    /// When a tip is still to come, so that somebody wakes up for it.
    pub fn tip_waits(&self) -> bool {
        self.tip_for != 0 && self.hot == self.tip_for && self.tip_since.elapsed().as_millis() <= 520
    }
}

/// What drawing needs, all in one.
pub struct Pen<'a> {
    pub g: &'a Gfx,
    pub p: Painter,
    pub ui: &'a mut Ui,
    pub t: &'a Theme,
}

impl Pen<'_> {
    pub fn ring(&self, id: Id, r: Rect, radius: f32) {
        if self.ui.ring && self.ui.focus == id {
            self.p.outline(r.inset(-2.0), radius + 2.0, 2.0, self.t.text);
        }
    }

    fn ground_of(&mut self, id: Id, r: Rect, radius: f32, rest: Color) {
        let over = self.ui.hot == id && (self.ui.active == 0 || self.ui.active == id);
        let f = self.ui.fade(id, over as u8 as f32, 100.0);
        if rest.a > 0.0 {
            self.p.round(r, radius, rest);
        }
        if f > 0.0 {
            let c = if self.ui.active == id { self.t.hover.alpha(0.6) } else { self.t.hover };
            self.p.round(r, radius, c.alpha(f));
        }
        if self.t.contrast {
            self.p.outline(r, radius, 1.0, self.t.line);
        }
    }

    /// An icon of 16 in a button of 32. It has a name for tips and for screen readers.
    pub fn icon_button(&mut self, key: &str, icon: char, r: Rect, name: &str, on: bool, enabled: bool) -> bool {
        let id = id(key);
        if enabled {
            self.ui.add(id, r, Role::Button, name);
            if on {
                self.ui.state(Some(true), 0.0);
            }
            self.ground_of(id, r, 4.0, if on { self.t.selected } else { Color::default() });
        }
        let c = if !enabled {
            self.t.muted
        } else if on && !self.t.contrast && self.t.accent.contrast(self.t.card) > 4.5 {
            // A gray accent would look as if the button was switched off.
            self.t.accent
        } else {
            self.t.text
        };
        self.p.icon(self.g, icon, 16.0, r, c);
        self.ring(id, r, 4.0);
        self.ui.tip(id, r, name);
        enabled && self.ui.was_clicked(id)
    }

    pub fn button(&mut self, key: &str, text: &str, r: Rect, main: bool) -> bool {
        self.button_in(key, text, r, main.then_some((self.t.accent, self.t.on_accent)))
    }

    pub fn button_in(&mut self, key: &str, text: &str, r: Rect, colors: Option<(Color, Color)>) -> bool {
        let id = id(key);
        self.ui.add(id, r, Role::Button, text);
        let (ground, ink) = colors.unwrap_or((self.t.control, self.t.text));
        if colors.is_some() {
            let over = self.ui.fade(id, (self.ui.hot == id) as u8 as f32, 100.0);
            self.p.round(r, 4.0, ground.alpha(1.0 - 0.1 * over));
        } else {
            self.ground_of(id, r, 4.0, ground);
        }
        self.p.text(self.g, text, TEXT, r, Align::Center, ink);
        self.ring(id, r, 4.0);
        self.ui.was_clicked(id)
    }

    /// The one switch of Windows, with its word at the left.
    pub fn switch(&mut self, key: &str, on: bool, right: f32, y: f32, name: &str) -> bool {
        let id = id(key);
        let r = rect(right - 40.0, y - 10.0, 40.0, 20.0);
        self.ui.add(id, r.inset2(-34.0, -6.0), Role::Switch, name);
        self.ui.state(Some(on), 0.0);
        let f = self.ui.fade(id, on as u8 as f32, 120.0);
        let over = self.ui.hot == id;
        if f < 1.0 {
            self.p.outline(r, 10.0, 1.0, self.t.quiet);
        }
        if f > 0.0 {
            self.p.round(r, 10.0, self.t.accent.alpha(f));
        }
        let ink = self.t.quiet.mix(self.t.on_accent, f);
        self.p.dot(r.x + 10.0 + 20.0 * f, y, if over { 7.0 } else { 6.0 }, ink);
        let word = if on { "On" } else { "Off" };
        self.p.text(self.g, word, TEXT, rect(right - 90.0, y - 10.0, 40.0, 20.0), Align::Right, self.t.text);
        self.ring(id, r, 10.0);
        self.ui.was_clicked(id)
    }

    /// Shows what is chosen, and opens a list. Says when it was pressed.
    pub fn choice(&mut self, key: &str, text: &str, r: Rect, name: &str) -> bool {
        let id = id(key);
        self.ui.add(id, r, Role::Menu, &format!("{name}, {text}"));
        self.ground_of(id, r, 4.0, self.t.control);
        let inner = rect(r.x + 12.0, r.y, r.w - 40.0, r.h);
        self.p.text(self.g, text, TEXT, inner, Align::Left, self.t.text);
        self.p.icon(self.g, icons::DOWN, 10.0, rect(r.right() - 28.0, r.y, 20.0, r.h), self.t.quiet);
        self.ring(id, r, 4.0);
        self.ui.was_clicked(id)
    }

    /// Goes from 0 to 1. Says the new value while it is dragged.
    pub fn slider(&mut self, key: &str, value: f32, r: Rect, name: &str, thick: f32) -> Option<f32> {
        let id = id(key);
        self.ui.add(id, r, Role::Slider, name);
        self.ui.state(None, value);
        let held = self.ui.active == id;
        let over = self.ui.fade(id, (self.ui.hot == id || held) as u8 as f32, 100.0);
        let mut v = value.clamp(0.0, 1.0);
        let mut out = None;
        if held {
            v = ((self.ui.x - r.x) / r.w.max(1.0)).clamp(0.0, 1.0);
            out = Some(v);
        }
        let h = thick + 2.0 * over;
        let line = rect(r.x, r.y + (r.h - h) / 2.0, r.w, h);
        self.p.round(line, h / 2.0, self.t.text.alpha(0.22));
        self.p.round(rect(line.x, line.y, line.w * v, h), h / 2.0, self.t.accent);
        self.p.dot(r.x + r.w * v, r.y + r.h / 2.0, 5.0 + 2.0 * over, self.t.accent);
        self.ring(id, r, 4.0);
        out
    }

    /// A bar at the right that shows where you are. `at` and `all` are in the same units as `r`.
    pub fn scrollbar(&mut self, key: &str, r: Rect, at: &mut f32, all: f32) -> bool {
        let page = r.h;
        if all <= page + 0.5 {
            return false;
        }
        let id = id(key);
        let track = rect(r.right() - 14.0, r.y, 14.0, r.h);
        self.ui.add(id, track, Role::Ground, "Scroll bar");
        let held = self.ui.active == id;
        let wide = self.ui.fade(id, (held || self.ui.hot == id) as u8 as f32, 100.0);
        let inner = track.h - 8.0;
        let size = (inner * page / all).max(28.0).min(inner);
        let most = all - page;
        let mut top = track.y + 4.0 + (inner - size) * (*at / most).clamp(0.0, 1.0);
        let mut moved = false;
        if held {
            let grab = id_of(id, "grab");
            if self.ui.fade(grab, 1.0, 0.0) == 1.0 && self.ui.scroll_grab < 0.0 {
                // First moment: where on the bar it was taken.
                self.ui.scroll_grab =
                    if self.ui.y >= top && self.ui.y < top + size { self.ui.y - top } else { size / 2.0 };
            }
            let to = ((self.ui.y - self.ui.scroll_grab - track.y - 4.0) / (inner - size).max(1.0)).clamp(0.0, 1.0);
            if (to * most - *at).abs() > 0.01 {
                *at = to * most;
                moved = true;
            }
            top = track.y + 4.0 + (inner - size) * to;
        } else if self.ui.active == 0 {
            self.ui.scroll_grab = -1.0;
        }
        let w = 3.0 + 4.0 * wide;
        let bar = rect(track.right() - 3.0 - w, top, w, size);
        self.p.round(bar, w / 2.0, self.t.text.alpha(0.35 + 0.2 * wide));
        moved
    }

    /// A small text that says what lies under the pointer. Comes last, above everything.
    pub fn draw_tip(&mut self, whole: Rect) {
        let Some((r, text)) = self.ui.tip.clone() else { return };
        let w = self.g.width(&text, SMALL) + 16.0;
        let x = (r.x + r.w / 2.0 - w / 2.0).clamp(whole.x + 4.0, (whole.right() - w - 4.0).max(whole.x + 4.0));
        let y = if r.y > whole.y + 40.0 { r.y - 34.0 } else { r.bottom() + 6.0 };
        let b = rect(x.round(), y.round(), w, 26.0);
        self.p.round(b, 4.0, self.t.popup);
        if self.t.contrast {
            self.p.outline(b, 4.0, 1.0, self.t.line);
        }
        self.p.text(self.g, &text, SMALL, b, Align::Center, self.t.text);
    }

    pub fn field(&mut self, key: &str, f: &mut Field, r: Rect, hint: &str) -> FieldAnswer {
        let id = id(key);
        self.ui.add(id, r, Role::Field, hint);
        if self.ui.hot == id {
            self.ui.cursor = Cursor::Text;
        }
        let focused = self.ui.focus == id;
        self.p.round(r, 4.0, self.t.control);
        if focused || self.t.contrast {
            let c = if focused { self.t.accent } else { self.t.line };
            self.p.fill(rect(r.x + 2.0, r.bottom() - 2.0, r.w - 4.0, 2.0), c);
        }
        let mut answer = FieldAnswer::default();
        if focused {
            for t in std::mem::take(&mut self.ui.typed) {
                match t {
                    Typed::Key(0x0D, shift, _) => (answer.enter, answer.back) = (true, shift),
                    t => answer.changed |= f.take(t),
                }
            }
        }
        let inner = r.inset2(10.0, 0.0);
        if f.text.is_empty() {
            self.p.text(self.g, hint, TEXT, inner, Align::Left, self.t.quiet);
        }
        let shown: String = if f.secret { "\u{2022}".repeat(f.text.chars().count()) } else { f.text.clone() };
        let l = self.g.layout(&shown, TEXT, 1.0e5, false, Align::Left);
        let place = |i: usize| -> f32 {
            let n = if f.secret { f.text[..i].chars().count() } else { f.text[..i].encode_utf16().count() };
            let (mut x, mut y, mut m) = (0.0, 0.0, Default::default());
            unsafe {
                let _ = l.HitTestTextPosition(n as u32, false, &mut x, &mut y, &mut m);
            }
            x
        };
        let caret = place(f.caret);
        f.scroll = f.scroll.min(caret).max(caret - inner.w + 2.0).max(0.0);
        if self.ui.active == id && self.ui.down {
            let (mut tail, mut in_, mut m) = (Default::default(), Default::default(), Default::default());
            unsafe {
                let _ = l.HitTestPoint(self.ui.x - inner.x + f.scroll, 5.0, &mut tail, &mut in_, &mut m);
            }
            let n = m.textPosition as usize + tail.as_bool() as usize;
            f.caret = if f.secret {
                f.text.char_indices().nth(n).map_or(f.text.len(), |c| c.0)
            } else {
                from_utf16(&f.text, n)
            };
            if !f.dragging {
                f.anchor = f.caret;
            }
            f.dragging = true;
        } else {
            f.dragging = false;
        }
        self.p.clip(inner);
        let y = (r.y + (r.h - metrics(&l).height) / 2.0).round();
        if focused && f.caret != f.anchor {
            let (a, b) = (place(f.caret.min(f.anchor)), place(f.caret.max(f.anchor)));
            self.p.fill(rect(inner.x + a - f.scroll, y, b - a, metrics(&l).height), self.t.accent.alpha(0.35));
        }
        self.p.layout(&l, inner.x - f.scroll, y, self.t.text);
        if focused {
            self.p.fill(rect((inner.x + place(f.caret) - f.scroll).round(), y + 1.0, 1.0, 17.0), self.t.text);
        }
        self.p.unclip();
        answer
    }
}

fn id_of(a: Id, b: &str) -> Id {
    id((a, b))
}

pub fn from_utf16(s: &str, n: usize) -> usize {
    let mut u = 0;
    for (i, c) in s.char_indices() {
        if u >= n {
            return i;
        }
        u += c.len_utf16();
    }
    s.len()
}

#[derive(Default)]
pub struct FieldAnswer {
    pub changed: bool,
    pub enter: bool,
    pub back: bool,
}

#[derive(Default)]
pub struct Field {
    pub text: String,
    pub caret: usize,
    pub anchor: usize,
    pub scroll: f32,
    pub secret: bool,
    dragging: bool,
}

impl Field {
    pub fn set(&mut self, text: &str) {
        self.text = text.to_string();
        (self.anchor, self.caret) = (0, self.text.len());
    }

    fn chosen(&self) -> std::ops::Range<usize> {
        self.caret.min(self.anchor)..self.caret.max(self.anchor)
    }

    fn put(&mut self, s: &str) {
        let r = self.chosen();
        self.text.replace_range(r.clone(), s);
        self.caret = r.start + s.len();
        self.anchor = self.caret;
    }

    fn take(&mut self, t: Typed) -> bool {
        let before = |s: &Self| s.text[..s.caret].char_indices().last().map_or(0, |c| c.0);
        let after = |s: &Self| s.text[s.caret..].chars().next().map_or(s.caret, |c| s.caret + c.len_utf8());
        match t {
            Typed::Char(c) if c >= ' ' && c != '\u{7f}' => {
                self.put(c.encode_utf8(&mut [0; 4]));
                true
            }
            Typed::Key(key, shift, ctrl) => {
                let mut changed = false;
                match key {
                    0x08 | 0x2E => {
                        if self.caret == self.anchor {
                            self.anchor = if key == 8 { before(self) } else { after(self) };
                        }
                        self.put("");
                        return true;
                    }
                    0x25 if !shift && self.caret != self.anchor => self.caret = self.chosen().start,
                    0x27 if !shift && self.caret != self.anchor => self.caret = self.chosen().end,
                    0x25 => self.caret = before(self),
                    0x27 => self.caret = after(self),
                    0x24 => self.caret = 0,
                    0x23 => self.caret = self.text.len(),
                    0x41 if ctrl => {
                        (self.anchor, self.caret) = (0, self.text.len());
                        return false;
                    }
                    0x43 | 0x58 if ctrl => {
                        if !self.secret && self.caret != self.anchor {
                            crate::files::copy_text(&self.text[self.chosen()]);
                            if key == 0x58 {
                                self.put("");
                                changed = true;
                            }
                        }
                        return changed;
                    }
                    0x56 if ctrl => {
                        let s = crate::files::paste_text().unwrap_or_default();
                        self.put(s.lines().next().unwrap_or_default());
                        return true;
                    }
                    _ => return false,
                }
                if !shift {
                    self.anchor = self.caret;
                }
                changed
            }
            _ => false,
        }
    }
}
