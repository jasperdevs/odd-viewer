//! One file for each kind of thing that can be looked at.

pub mod bytes;
pub mod crop;
pub mod document;
pub mod font;
pub mod gallery;
pub mod grid;
pub mod list;
pub mod model;
pub mod music;
pub mod other;
pub mod pdf;
pub mod picture;
pub mod readable;
pub mod settings;
pub mod small;
pub mod text;
pub mod video;

use crate::app::App;
use crate::files::{self, Kind};
use crate::gfx::*;
use crate::picture::decode::why;
use crate::ui::{Field, id};
use crate::view::Stage;
use crate::view::View;
use std::path::Path;

/// The same file can be looked at in another way than its name says.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum As {
    Itself,
    Text,
    Bytes,
}

/// What the thread of the window does with it. Nothing comes back when something else was opened instead.
pub type Made = Result<Box<dyn FnOnce(&mut App) -> Option<Box<dyn View>> + Send>, String>;

fn ready(v: impl View + Send + 'static) -> Made {
    Ok(Box::new(move |_| Some(Box::new(v))))
}

/// More than this is shown as bytes, which needs no memory at all.
const MOST_TEXT: u64 = 1 << 30;

fn read(path: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| why(&e))
}

/// Runs on a thread of its own: reads the file and makes everything ready that takes time.
pub fn load(path: &Path, kind: Kind, how: As) -> Made {
    let about = std::fs::metadata(path).map_err(|e| why(&e))?;
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let bytes = || bytes::BytesView::new(path).map_err(|e| why(&e));
    let text = || -> Made { ready(text::TextView::new(read(path)?, &name).of(path)) };
    match (how, kind) {
        (As::Bytes, _) => ready(bytes()?),
        (As::Text, _) | (_, Kind::Text) if about.len() > MOST_TEXT => ready(bytes()?),
        (As::Text, _) | (_, Kind::Text) => text(),
        (_, Kind::Document) => match crate::doc::read(path) {
            Err(_) if crate::more::better_as_text(path) => text(),
            made => {
                let mut v = document::DocumentView::new(made?);
                v.writes = files::can_write(path);
                ready(v)
            }
        },
        (_, Kind::Pdf) => ready(pdf::PdfView::new(path, None)?),
        (_, Kind::Font) => ready(font::FontView::new(read(path)?)?),
        (_, Kind::Model) => ready(model::ModelView::new(crate::model::read(path)?)),
        (_, Kind::Table) => {
            let mut v = grid::GridView::new(crate::table::read(path)?);
            v.writes = files::can_write(path);
            ready(v)
        }
        (_, Kind::Folder) => ready(list::ListView::folder(path)?),
        (_, Kind::Archive) if matches!(files::ends_with(path).as_str(), "cbz" | "cbr" | "cb7" | "cbt") => {
            let pages = crate::archive::pages(path)?;
            Ok(Box::new(move |a| {
                a.open_pages(pages);
                None
            }))
        }
        (_, Kind::Archive) => ready(list::ListView::archive(path)?),
        _ => ready(other::Other::new(path, files::type_words(path))),
    }
}

/// Asks for the password of a file. Says yes when there is one to try.
pub fn ask_password(st: &mut Stage, f: &mut Field, wrong: bool, trying: bool, asked: &mut bool) -> bool {
    let a = st.area;
    let t = st.pen.t;
    let w = 320f32.min(a.w - 32.0);
    let x = (a.x + (a.w - w) / 2.0).round();
    let y = (a.y + a.h * 0.36).round();
    st.pen.p.text(st.pen.g, "This file is locked", SUBTITLE, rect(a.x, y, a.w, 28.0), Align::Center, t.text);
    let words = if wrong { "That is not the password. Try again." } else { "Type its password to open it." };
    st.pen.p.text(st.pen.g, words, TEXT, rect(a.x, y + 32.0, a.w, 20.0), Align::Center, t.quiet);
    let r = rect(x, y + 68.0, w - 104.0, 32.0);
    if !trying && !*asked {
        *asked = true;
        st.pen.ui.focus = id("password");
        st.pen.ui.again = true;
    }
    let enter = st.pen.field("password", f, r, "Password").enter;
    let press = st.pen.button("unlock", "Open", rect(r.right() + 8.0, r.y, 96.0, 32.0), true);
    (enter || press) && !trying && !f.text.is_empty()
}
