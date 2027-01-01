//! What no part of OddViewer can show: its picture from Explorer, what it is, and a way on.

use crate::files;
use crate::gfx::*;
use crate::ui::*;
use crate::view::*;
use std::path::Path;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;

pub struct Message {
    title: String,
    why: String,
}

impl Message {
    pub fn new(title: &str, why: &str) -> Message {
        Message { title: title.into(), why: why.into() }
    }
}

fn bar(st: &mut Stage) {
    st.tools(vec![
        tool(icons::LEFT, "Previous (Left)", Cmd::Step(-1)),
        tool(icons::RIGHT, "Next (Right)", Cmd::Step(1)),
        Tool::Line,
        tool(icons::MORE, "More", Cmd::More(Rect::default())),
    ]);
}

/// Two buttons side by side in the middle.
fn ways_on(st: &mut Stage, y: f32) {
    let x = (st.area.x + st.area.w / 2.0 - 144.0).round();
    if st.pen.button("bytes", "Show the bytes", rect(x, y, 140.0, 32.0), false) {
        st.cmds.push(Cmd::AsBytes);
    }
    if st.pen.button("with", "Open with...", rect(x + 148.0, y, 140.0, 32.0), false) {
        st.cmds.push(Cmd::OpenWith);
    }
}

impl View for Message {
    fn paint(&mut self, st: &mut Stage) {
        let a = st.area;
        let (g, t) = (st.pen.g, st.pen.t);
        let w = (a.w - 32.0).min(420.0);
        let x = (a.x + (a.w - w) / 2.0).round();
        let mut y = (a.y + a.h * 0.32).round();
        y += st.pen.p.lines(g, &self.title, SUBTITLE, rect(x, y, w, 60.0), Align::Center, t.text) + 8.0;
        y += st.pen.p.lines(g, &self.why, TEXT, rect(x, y, w, 100.0), Align::Center, t.quiet) + 20.0;
        ways_on(st, y.round());
    }

    fn bar(&mut self, st: &mut Stage) {
        bar(st)
    }

    fn hides_bar(&self) -> bool {
        false
    }

    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

pub struct Other {
    name: String,
    kind: String,
    size: u64,
    picture: Option<(u32, u32, Vec<u8>)>,
    bitmap: Option<ID2D1Bitmap1>,
}

impl Other {
    pub fn new(path: &Path, kind: String) -> Other {
        Other {
            name: path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            kind,
            size: std::fs::metadata(path).map_or(0, |m| m.len()),
            picture: files::shell_picture(path, 512),
            bitmap: None,
        }
    }
}

impl View for Other {
    fn paint(&mut self, st: &mut Stage) {
        let a = st.area;
        let (g, t) = (st.pen.g, st.pen.t);
        if self.bitmap.is_none()
            && let Some((w, h, data)) = self.picture.take()
        {
            let props = pixel_props(D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_BITMAP_OPTIONS_NONE);
            let size = D2D_SIZE_U { width: w, height: h };
            self.bitmap =
                unsafe { st.pen.p.dc.CreateBitmap(size, Some(data.as_ptr() as *const _), w * 4, &props).ok() };
        }
        // Small ones stay small: Explorer has no larger one, and it would only be blurred.
        let room = (a.h - 230.0).clamp(48.0, 320.0);
        let mut high = 0.0;
        let mut size = (0.0, 0.0);
        if let Some(b) = &self.bitmap {
            let s = unsafe { b.GetSize() };
            let z = (room / s.height).min((a.w - 32.0) / s.width).min(1.0 / st.scale.max(0.1));
            size = (s.width * z, s.height * z);
            high = size.1 + 16.0;
        }
        let mut y = (a.y + (a.h - high - 150.0) / 2.0 - 10.0).max(a.y + 8.0).round();
        if let Some(b) = &self.bitmap {
            let r = rect((a.x + (a.w - size.0) / 2.0).round(), y, size.0, size.1);
            unsafe {
                st.pen.p.dc.DrawBitmap(b, Some(&r.d2d()), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None);
            }
            y += high;
        }
        st.pen.p.text(g, &self.name, SUBTITLE, rect(a.x + 16.0, y, a.w - 32.0, 28.0), Align::Center, t.text);
        let words = format!("{}, {}", self.kind, files::size_words(self.size));
        st.pen.p.text(g, &words, TEXT, rect(a.x + 16.0, y + 32.0, a.w - 32.0, 20.0), Align::Center, t.quiet);
        ways_on(st, (y + 72.0).round());
    }

    fn bar(&mut self, st: &mut Stage) {
        bar(st)
    }

    fn hides_bar(&self) -> bool {
        false
    }

    fn facts(&self) -> Vec<(String, String)> {
        vec![("Kind".into(), self.kind.clone())]
    }

    fn renew(&mut self, carry: Carry) {
        self.bitmap = self.bitmap.take().and_then(|b| carry(&b));
    }

    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

// The bitmap is only ever made and used on the thread of the window.
unsafe impl Send for Other {}
