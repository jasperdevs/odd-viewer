//! One file for each kind of thing that can be looked at.

pub mod bytes;
pub mod other;
pub mod picture;
pub mod readable;
pub mod settings;
pub mod text;
pub mod video;

use crate::app::App;
use crate::files::{self, Kind};
use crate::picture::decode::why;
use crate::view::View;
use std::path::Path;

/// The same file can be looked at in another way than its name says.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum As {
    Itself,
    Text,
    Bytes,
}

pub type Made = Result<Box<dyn FnOnce(&mut App) -> Box<dyn View> + Send>, String>;

fn ready(v: impl View + Send + 'static) -> Made {
    Ok(Box::new(move |_| Box::new(v)))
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
    let text = || -> Made { ready(text::TextView::new(read(path)?, &name)) };
    match (how, kind) {
        (As::Bytes, _) => ready(bytes()?),
        (As::Text, _) | (_, Kind::Text) if about.len() > MOST_TEXT => ready(bytes()?),
        (As::Text, _) | (_, Kind::Text) => text(),
        _ => ready(other::Other::new(path, files::type_words(path))),
    }
}
