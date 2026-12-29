//! A font: what it looks like in every size, and all the letters it has. Nothing gets installed.

use crate::gfx::*;
use crate::settings::Settings;
use crate::ui::*;
use crate::view::*;
use std::collections::HashMap;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::DirectWrite::*;
use windows::core::*;

const SAYS: [&str; 3] = [
    "ABCDEFGHIJKLMNOPQRSTUVWXYZ\nabcdefghijklmnopqrstuvwxyz\n1234567890 .:,;'\"(!?) +-*/=",
    "The quick brown fox jumps over the lazy dog",
    "Whereas recognition of the inherent dignity",
];
const SIZES: [f32; 7] = [12.0, 16.0, 20.0, 28.0, 40.0, 56.0, 80.0];

struct Face {
    name: String,
    face: IDWriteFontFace3,
    collection: IDWriteFontCollection1,
    family: String,
    weight: DWRITE_FONT_WEIGHT,
    style: DWRITE_FONT_STYLE,
    stretch: DWRITE_FONT_STRETCH,
    letters: Vec<char>,
    facts: Vec<(String, String)>,
}

pub struct FontView {
    faces: Vec<Face>,
    now: usize,
    at: f32,
    rest: f32,
    layouts: HashMap<(usize, u32, u32), IDWriteTextLayout>,
    field: Field,
    area: Rect,
    chosen: Option<char>,
}

// DirectWrite may be used from any thread.
unsafe impl Send for FontView {}

fn words(s: &IDWriteLocalizedStrings) -> String {
    unsafe {
        let (mut i, mut found) = (0, BOOL(0));
        let _ = s.FindLocaleName(w!("en-us"), &mut i, &mut found);
        let i = if found.as_bool() { i } else { 0 };
        let n = s.GetStringLength(i).unwrap_or(0) as usize;
        let mut v = vec![0u16; n + 1];
        let _ = s.GetString(i, &mut v);
        String::from_utf16_lossy(&v[..n])
    }
}

impl FontView {
    pub fn new(data: Vec<u8>) -> std::result::Result<FontView, String> {
        unsafe { Self::read(&data) }
            .ok()
            .filter(|f| !f.faces.is_empty())
            .ok_or_else(|| crate::picture::decode::DAMAGED.to_string())
    }

    unsafe fn read(data: &[u8]) -> Result<FontView> {
        let write: IDWriteFactory5 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let loader = write.CreateInMemoryFontFileLoader()?;
        write.RegisterFontFileLoader(&loader)?;
        let out = Self::faces(&write, &loader, data);
        let _ = write.UnregisterFontFileLoader(&loader);
        out
    }

    unsafe fn faces(write: &IDWriteFactory5, loader: &IDWriteInMemoryFontFileLoader, data: &[u8]) -> Result<FontView> {
        let unpacked: Vec<u8>;
        let mut data = data;
        if data.starts_with(b"wOF") {
            let kind = if data.starts_with(b"wOF2") { DWRITE_CONTAINER_TYPE_WOFF2 } else { DWRITE_CONTAINER_TYPE_WOFF };
            let s = write.UnpackFontFile(kind, data.as_ptr() as *const _, data.len() as u32)?;
            let n = s.GetFileSize()?;
            let (mut p, mut with) = (std::ptr::null_mut(), std::ptr::null_mut());
            s.ReadFileFragment(&mut p, 0, n, &mut with)?;
            unpacked = std::slice::from_raw_parts(p as *const u8, n as usize).to_vec();
            s.ReleaseFileFragment(with);
            data = &unpacked;
        }
        let file = loader.CreateInMemoryFontFileReference(write, data.as_ptr() as *const _, data.len() as u32, None)?;
        let build = write.CreateFontSetBuilder()?;
        build.AddFontFile(&file)?;
        let set = build.CreateFontSet()?;
        let collection = write.CreateFontCollectionFromFontSet(&set)?;
        let mut faces = vec![];
        for i in 0..collection.GetFontFamilyCount() {
            let family = collection.GetFontFamily(i)?;
            let name = words(&family.GetFamilyNames()?);
            for j in 0..family.GetFontCount() {
                let f: IDWriteFont3 = family.GetFont(j)?.cast()?;
                if f.GetSimulations() != DWRITE_FONT_SIMULATIONS_NONE {
                    continue;
                }
                let face = f.CreateFontFace()?;
                let mut n = 0;
                let _ = face.GetUnicodeRanges(None, &mut n);
                let mut ranges = vec![DWRITE_UNICODE_RANGE::default(); n as usize];
                face.GetUnicodeRanges(Some(&mut ranges), &mut n)?;
                let letters: Vec<char> = ranges
                    .iter()
                    .flat_map(|r| (r.first..=r.last).filter_map(char::from_u32))
                    .filter(|c| !c.is_control() && !c.is_whitespace())
                    .collect();
                let mut facts = vec![];
                for (what, id) in [
                    ("Version", DWRITE_INFORMATIONAL_STRING_VERSION_STRINGS),
                    ("Made by", DWRITE_INFORMATIONAL_STRING_DESIGNER),
                    ("Rights", DWRITE_INFORMATIONAL_STRING_COPYRIGHT_NOTICE),
                ] {
                    let (mut s, mut there) = (None, BOOL(0));
                    if f.GetInformationalStrings(id, &mut s, &mut there).is_ok()
                        && let Some(s) = s
                    {
                        facts.push((what.to_string(), words(&s)));
                    }
                }
                facts.push(("Letters".into(), crate::files::number_words(letters.len() as u64)));
                facts.push(("Glyphs".into(), crate::files::number_words(face.GetGlyphCount() as u64)));
                faces.push(Face {
                    name: format!("{name} {}", words(&f.GetFaceNames()?)),
                    face,
                    collection: collection.clone(),
                    family: name.clone(),
                    weight: f.GetWeight(),
                    style: f.GetStyle(),
                    stretch: f.GetStretch(),
                    letters,
                    facts,
                });
            }
        }
        Ok(FontView {
            faces,
            now: 0,
            at: 0.0,
            rest: 0.0,
            layouts: HashMap::new(),
            field: Field::default(),
            area: Rect::default(),
            chosen: None,
        })
    }

    fn set(&mut self, g: &Gfx, text: &str, size: f32, width: f32) -> IDWriteTextLayout {
        let key = (id(text) as usize, size.to_bits(), width.to_bits());
        if self.layouts.len() > 100 {
            self.layouts.clear();
        }
        let f = &self.faces[self.now];
        self.layouts
            .entry(key)
            .or_insert_with(|| unsafe {
                let wide: Vec<u16> = text.encode_utf16().collect();
                g.write
                    .CreateTextFormat(
                        &HSTRING::from(&f.family),
                        &f.collection,
                        f.weight,
                        f.style,
                        f.stretch,
                        size,
                        w!("en-us"),
                    )
                    .and_then(|t| g.write.CreateTextLayout(&wide, &t, width, 1.0e5))
                    .unwrap_or_else(|_| g.fresh_layout(text, Font { size, ..TEXT }, width, true))
            })
            .clone()
    }

    fn glyph(&self, st: &Stage, c: char, size: f32, r: Rect) {
        let f = &self.faces[self.now].face;
        unsafe {
            let (mut index, mut m) = ([0u16], DWRITE_FONT_METRICS::default());
            let point = c as u32;
            if f.GetGlyphIndices(&point, 1, index.as_mut_ptr()).is_err() {
                return;
            }
            IDWriteFontFace::GetMetrics(f, &mut m);
            let mut g = [DWRITE_GLYPH_METRICS::default()];
            let _ = f.GetDesignGlyphMetrics(index.as_ptr(), 1, g.as_mut_ptr(), false);
            let unit = size / m.designUnitsPerEm.max(1) as f32;
            let wide = g[0].advanceWidth as f32 * unit;
            let (up, down) = (m.ascent as f32 * unit, m.descent as f32 * unit);
            let run = DWRITE_GLYPH_RUN {
                fontFace: std::mem::ManuallyDrop::new(f.cast().ok()),
                fontEmSize: size,
                glyphCount: 1,
                glyphIndices: index.as_ptr(),
                ..Default::default()
            };
            let at = windows_numerics::Vector2 { X: r.x + (r.w - wide) / 2.0, Y: r.y + (r.h + up - down) / 2.0 };
            st.pen.p.dc.DrawGlyphRun(at, &run, None, st.pen.p.ink(st.pen.t.text), DWRITE_MEASURING_MODE_NATURAL);
            drop(std::mem::ManuallyDrop::into_inner(run.fontFace));
        }
    }
}

impl View for FontView {
    fn paint(&mut self, st: &mut Stage) {
        self.area = st.area;
        let a = st.area;
        let t = st.pen.t;
        let w = (a.w - 64.0).min(1000.0);
        let x = (a.x + (a.w - w) / 2.0).round();
        let by = if st.pen.ui.animate { self.rest * (1.0 - (-st.pen.ui.dt * 24.0).exp()) } else { self.rest };
        let by = if self.rest.abs() < 0.5 { self.rest } else { by };
        self.rest -= by;
        self.at = (self.at + by).max(0.0);
        st.pen.p.clip(a);
        let top = a.y + 20.0 - self.at.round();
        let mut y = top;
        let name = self.faces[self.now].name.clone();
        st.pen.p.text(st.pen.g, &name, SUBTITLE, rect(x, y, w, 28.0), Align::Left, t.text);
        y += 44.0;
        // Your own words, in this font
        if y > a.y - 40.0 {
            st.pen.field("own words", &mut self.field, rect(x, y, w.min(400.0), 32.0), "Type your own words");
        }
        y += 52.0;
        let own = self.field.text.clone();
        let says = if own.is_empty() { SAYS[1].to_string() } else { own.clone() };
        if own.is_empty() {
            let l = self.set(st.pen.g, SAYS[0], 28.0, w);
            st.pen.p.layout(&l, x, y, t.text);
            y += metrics(&l).height + 24.0;
        }
        for s in SIZES {
            let l = self.set(st.pen.g, &says, s, w - 40.0);
            let h = metrics(&l).height;
            if y < a.bottom() && y + h > a.y {
                st.pen.p.text(st.pen.g, &s.to_string(), SMALL, rect(x, y, 32.0, h), Align::Left, t.quiet);
                st.pen.p.layout(&l, x + 40.0, y, t.text);
            }
            y += h + 12.0;
        }
        y += 20.0;
        // All letters
        st.pen.p.text(st.pen.g, "All letters", STRONG, rect(x, y, w, 20.0), Align::Left, t.text);
        y += 32.0;
        let cell = 56.0;
        let many = ((w / cell) as usize).max(1);
        let total = self.faces[self.now].letters.len();
        let first = ((a.y - y) / cell).max(0.0) as usize;
        let last = (((a.bottom() - y) / cell).ceil().max(0.0) as usize).min(total.div_ceil(many));
        for row in first..last {
            for col in 0..many {
                let Some(c) = self.faces[self.now].letters.get(row * many + col).copied() else { break };
                let r = rect(x + col as f32 * cell, y + row as f32 * cell, cell - 4.0, cell - 4.0);
                let key = id(("letter", c));
                st.pen.ui.add(key, r.overlap(&a), Role::Button, &format!("{c}, U+{:04X}", c as u32));
                let hot = st.pen.ui.hot == key;
                let ground = if self.chosen == Some(c) {
                    t.selected
                } else if hot {
                    t.hover
                } else {
                    t.card
                };
                st.pen.p.round(r, 4.0, ground);
                self.glyph(st, c, 26.0, r);
                st.pen.ring(key, r, 4.0);
                if hot {
                    st.pen.ui.tip = Some((r, format!("U+{:04X}. Press to copy.", c as u32)));
                }
                if st.pen.ui.was_clicked(key) {
                    self.chosen = Some(c);
                    crate::files::copy_text(&c.to_string());
                    st.cmds.push(Cmd::Say("Copied".into()));
                }
            }
        }
        y += total.div_ceil(many) as f32 * cell + 80.0;
        st.pen.p.unclip();
        let all = y - top + 20.0;
        let most = (all - a.h).max(0.0);
        if self.at > most {
            (self.at, self.rest) = (most, 0.0);
            st.pen.ui.again = true;
        }
        st.pen.ui.again |= self.rest != 0.0;
        let mut at = self.at;
        if st.pen.scrollbar("font scroll", a, &mut at, all) {
            (self.at, self.rest) = (at, 0.0);
            st.pen.ui.again = true;
        }
    }

    fn bar(&mut self, st: &mut Stage) {
        let mut tools = vec![
            tool(icons::LEFT, "Previous (Left)", Cmd::Step(-1)),
            tool(icons::RIGHT, "Next (Right)", Cmd::Step(1)),
            Tool::Line,
        ];
        if self.faces.len() > 1 {
            let items = self
                .faces
                .iter()
                .enumerate()
                .map(|(i, f)| Item { on: i == self.now, ..item(' ', &f.name, "", Cmd::Sheet(i)) });
            let text = self.faces[self.now].name.clone();
            let width = (st.pen.g.width(&text, SMALL) + 24.0).min(220.0);
            tools.push(Tool::Words { text, width, name: "Style", cmd: Cmd::Menu(items.collect(), Rect::default()) });
        }
        tools.push(tool(icons::MORE, "More", Cmd::More(Rect::default())));
        st.tools(tools);
    }

    fn wheel(&mut self, _x: f32, _y: f32, _dx: f32, dy: f32, _m: Mods, _s: &Settings) -> Option<Cmd> {
        self.rest -= dy * 100.0;
        None
    }

    fn key(&mut self, key: u16, _m: Mods) -> bool {
        let page = self.area.h - 80.0;
        match key {
            0x26 => self.rest -= 60.0,
            0x28 => self.rest += 60.0,
            0x21 => self.rest -= page,
            0x22 | 0x20 => self.rest += page,
            0x24 => (self.at, self.rest) = (0.0, 0.0),
            0x23 => (self.at, self.rest) = (1.0e7, 0.0),
            _ => return false,
        }
        true
    }

    fn cmd(&mut self, c: &Cmd, _hwnd: HWND, _s: &mut Settings) -> bool {
        match c {
            Cmd::Sheet(i) if *i < self.faces.len() => {
                self.now = *i;
                self.layouts.clear();
                (self.at, self.rest) = (0.0, 0.0);
            }
            _ => return false,
        }
        true
    }

    fn facts(&self) -> Vec<(String, String)> {
        self.faces[self.now].facts.clone()
    }

    fn hides_bar(&self) -> bool {
        false
    }

    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }
}
