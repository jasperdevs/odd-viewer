//! Documents as a list of blocks: headings, paragraphs, lists, tables, pictures. The view only knows these,
//! and one reader for each kind of file makes them.

pub mod mail;
pub mod markdown;
pub mod office;
pub mod rtf;
pub mod web;
pub mod xml;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub strike: bool,
    pub under: bool,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Run {
    pub text: String,
    pub style: Style,
    pub link: Option<String>,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Block {
    Heading(u8, Vec<Run>),
    /// How far in, and what stands before it, such as a dot or a number.
    Text(u8, String, Vec<Run>),
    Quote(Vec<Run>),
    /// The words, and the ending that says which language.
    Code(String, String),
    Picture(Vec<u8>),
    Table(Vec<Vec<Vec<Run>>>),
    Line,
}

pub fn plain(runs: &[Run]) -> String {
    runs.iter().map(|r| r.text.as_str()).collect()
}

/// Collects runs, and joins those that look the same.
#[derive(Default)]
pub struct Runs(pub Vec<Run>);

impl Runs {
    pub fn add(&mut self, text: &str, style: Style, link: Option<&str>) {
        if text.is_empty() {
            return;
        }
        if let Some(l) = self.0.last_mut()
            && l.style == style
            && l.link.as_deref() == link
        {
            l.text += text;
            return;
        }
        self.0.push(Run { text: text.into(), style, link: link.map(|l| l.to_string()) });
    }

    pub fn is_empty(&self) -> bool {
        self.0.iter().all(|r| r.text.trim().is_empty())
    }

    pub fn take(&mut self) -> Vec<Run> {
        let mut v = std::mem::take(&mut self.0);
        if let Some(l) = v.last_mut() {
            l.text.truncate(l.text.trim_end().len());
        }
        v
    }
}

/// Reads a document. The error is a sentence for the person.
pub fn read(path: &std::path::Path) -> Result<Vec<Block>, String> {
    use crate::files::ends_with;
    if let Some(made) = crate::more::document(path) {
        return made;
    }
    let data = std::fs::read(path).map_err(|e| crate::picture::decode::why(&e))?;
    if data.starts_with(b"\xd0\xcf\x11\xe0") {
        return Err("It has a password, or it was made with a very old Office. Open it in Office to see it.".into());
    }
    let text = |d: Vec<u8>| String::from_utf8_lossy(&crate::views::text::read_text(d).0).into_owned();
    let made = match ends_with(path).as_str() {
        "docx" | "docm" | "dotx" | "dotm" => office::docx(&data),
        "pptx" | "pptm" | "ppsx" | "ppsm" | "potx" | "potm" => office::pptx(&data),
        "odt" | "odp" | "ott" | "otp" => office::open_document(&data),
        "epub" => web::epub(&data),
        "rtf" => rtf::read(&data),
        "ipynb" => markdown::notebook(&text(data)),
        "eml" => mail::read(&data),
        _ => Some(markdown::read(&text(data), path.parent())),
    };
    match made {
        Some(b) if b.is_empty() => Err("There is nothing written in it.".into()),
        Some(b) => Ok(b),
        None => Err(crate::picture::decode::DAMAGED.into()),
    }
}

/// Only the words, with an empty line between the parts.
pub fn to_text(all: &[Block]) -> String {
    let part = |b: &Block| match b {
        Block::Heading(_, r) | Block::Quote(r) => plain(r),
        Block::Text(deep, before, r) => {
            let gap = if before.is_empty() { "" } else { " " };
            format!("{}{before}{gap}{}", "  ".repeat(*deep as usize), plain(r))
        }
        Block::Code(text, _) => text.trim_end().to_string(),
        Block::Table(rows) => rows
            .iter()
            .map(|r| r.iter().map(|c| plain(c)).collect::<Vec<_>>().join("\t"))
            .collect::<Vec<_>>()
            .join("\n"),
        Block::Picture(_) | Block::Line => String::new(),
    };
    all.iter().map(part).filter(|p| !p.is_empty()).collect::<Vec<_>>().join("\n\n")
}

/// How much all pictures of one document may take. It can name the same large one a hundred thousand times.
pub struct Room(std::cell::Cell<u64>);

impl Default for Room {
    fn default() -> Room {
        Room(std::cell::Cell::new(400 << 20))
    }
}

impl Room {
    pub fn left(&self) -> u64 {
        self.0.get()
    }

    /// Says no when there is not so much left.
    pub fn take(&self, n: u64) -> Option<()> {
        self.0.set(self.0.get().checked_sub(n)?);
        Some(())
    }

    pub fn copy(&self, d: &[u8]) -> Option<Vec<u8>> {
        self.take(d.len() as u64)?;
        Some(d.to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_end_somewhere() {
        let room = Room(std::cell::Cell::new(5));
        assert_eq!(room.copy(b"abc"), Some(b"abc".to_vec()));
        assert_eq!(room.copy(b"abc"), None);
        assert_eq!(room.copy(b"ab"), Some(b"ab".to_vec()));
        assert_eq!(room.left(), 0);
    }
}
