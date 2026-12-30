//! Kinds of files that are less common. Each one becomes blocks, a table, or a picture, so no view has to know them.
//! What a file says about itself is never believed: every number is checked, and everything has a limit.

pub mod books;
pub mod cards;
pub mod cfb;
pub mod drawing;
pub mod mails;
pub mod pages;
pub mod parquet;
pub mod pictures;
pub mod plist;
pub mod ppt;
pub mod program;
pub mod shortcut;
pub mod sqlite;
pub mod torrent;
pub mod word;

use crate::doc::{Block, Run, Style};
use crate::files::{Kind, ends_with, in_list};
use crate::picture::decode::{DAMAGED, why};
use std::os::windows::fs::FileExt;
use std::path::Path;

/// These endings mean two things, so the first bytes say which one it is.
pub const EITHER: &str =
    "doc dot ppt pps pot msg key db vhd plist prc msi msp gcode gco res fig sys exe dll lnk pages numbers";

/// Programs and shortcuts. They are not in the lists of `files`, or the arrow keys would lead from a PDF to a setup.
const PROGRAMS: &str = "exe dll sys ocx cpl scr efi drv mui com lnk msi msp";

/// What the first bytes mean together with the name. Nothing when the first bytes are enough.
pub fn kind_of(ext: &str, head: &[u8]) -> Option<Kind> {
    let old = head.starts_with(cfb::SIGN);
    let zip = head.starts_with(b"PK\x03\x04");
    match ext {
        "doc" | "dot" => (old || zip || head.starts_with(b"{\\rtf") || pages::is_page(head)).then_some(Kind::Document),
        "ppt" | "pps" | "pot" => (old || zip).then_some(Kind::Document),
        "msg" | "msi" | "msp" => old.then_some(Kind::Document),
        "key" | "pages" | "numbers" | "fig" => zip.then_some(Kind::Picture),
        "gcode" | "gco" => {
            memchr::memmem::find(head, b"thumbnail").filter(|_| !head.contains(&0)).map(|_| Kind::Document)
        }
        _ => None,
    }
}

/// The first bytes alone.
pub fn kind_by_content(head: &[u8]) -> Option<Kind> {
    let has = |at: usize, what: &[u8]| head.get(at..at + what.len()) == Some(what);
    if has(0, sqlite::SIGN) || (has(0, b"PAR1") && !crate::files::looks_like_text(head)) {
        return Some(Kind::Table);
    }
    if (has(0, b"MZ") && head.len() >= 64 && head.contains(&0))
        || has(0, shortcut::SIGN)
        || has(0, b"bplist00")
        || has(60, b"BOOKMOBI")
        || has(60, b"TEXtREAd")
        || (has(0, b"d") && memchr::memmem::find(head, b"4:info").is_some() && head.contains(&0))
        || has(0, b"d8:announce")
    {
        return Some(Kind::Document);
    }
    if has(0, b"icns") || (has(0, b"RIFF") && has(8, b"ACON")) || has(0, b"BLENDER") {
        return Some(Kind::Picture);
    }
    None
}

/// Reads the documents that this part knows. Nothing when it is one of the others.
pub fn document(path: &Path) -> Option<Result<Vec<Block>, String>> {
    let ext = ends_with(path);
    let head = crate::files::head(path, 4096).ok()?;
    let made = if head.starts_with(b"MZ") {
        program::read(path)
    } else if head.starts_with(shortcut::SIGN) {
        crate::files::head(path, 1 << 20).map_err(|e| why(&e)).and_then(|d| shortcut::link(&d))
    } else if in_list(PROGRAMS, &ext) && head.starts_with(cfb::SIGN) {
        Source::open(path).and_then(|s| cfb::about(&s))
    } else {
        let data = || std::fs::read(path).map_err(|e| why(&e));
        let good = |b: Option<Vec<Block>>| b.ok_or_else(|| DAMAGED.to_string());
        let folder = path.parent();
        match ext.as_str() {
            "doc" | "dot" | "wiz" => data().and_then(|d| word::any(d, folder)),
            "ppt" | "pps" | "pot" => data().and_then(ppt::any),
            "msg" | "oft" => data().and_then(|d| good(mails::outlook(d))),
            "mbox" => data().and_then(|d| good(mails::mailbox(&d))),
            "emlx" => data().and_then(|d| good(mails::apple(&d))),
            "fb2" | "fbz" => data().and_then(|d| good(books::fiction(d))),
            "html" | "htm" | "xhtml" | "shtml" | "xht" => data().map(|d| pages::page(d, folder)),
            "mht" | "mhtml" => data().and_then(|d| good(pages::saved(&d))),
            "vcf" | "vcard" => data().and_then(|d| good(cards::contacts(d))),
            "ics" | "ical" | "ifb" | "vcs" => data().and_then(|d| good(cards::calendar(d))),
            "url" | "webloc" | "website" => data().and_then(|d| good(shortcut::web(d))),
            "gcode" | "gco" => data().and_then(|d| good(pictures::print(&d))),
            "fodt" | "fodp" | "fodg" => {
                data().and_then(|d| good(flat(&d).and_then(|z| crate::doc::office::open_document(&z))))
            }
            _ if head.starts_with(b"bplist00") => data().and_then(|d| good(plist::blocks(&d))),
            _ if head.get(60..68).is_some_and(|m| m == b"BOOKMOBI" || m == b"TEXtREAd") => {
                data().and_then(books::kindle)
            }
            "mobi" | "azw" | "azw3" | "prc" => data().and_then(books::kindle),
            _ if ext == "torrent" || head.starts_with(b"d8:announce") => data().and_then(|d| good(torrent::read(&d))),
            _ => return None,
        }
    };
    Some(match made {
        Ok(b) if b.is_empty() => Err("There is nothing written in it.".into()),
        m => m,
    })
}

/// Tables that this part knows.
pub fn table(path: &Path) -> Option<Result<Vec<(String, crate::table::Sheet)>, String>> {
    let ext = ends_with(path);
    let head = crate::files::head(path, 100).ok()?;
    if head.starts_with(sqlite::SIGN) {
        return Some(sqlite::read(path));
    }
    if in_list("db sqlite sqlite3 db3", &ext) {
        return Some(Err(if head.is_empty() {
            "The file is empty.".into()
        } else {
            "It is no SQLite database, or it is encrypted.".into()
        }));
    }
    if head.starts_with(b"PAR1") || ext == "parquet" {
        return Some(parquet::read(path));
    }
    None
}

/// LibreOffice can write a document as one XML file. In an archive it is what the other readers know.
pub fn flat(d: &[u8]) -> Option<Vec<u8>> {
    use std::io::Write;
    if !d[..d.len().min(4096)].windows(16).any(|w| w == b"office:document ") {
        return None;
    }
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
    let plain = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    z.start_file("mimetype", plain).ok()?;
    z.write_all(b"application/vnd.oasis.opendocument.spreadsheet").ok()?;
    z.start_file("META-INF/manifest.xml", plain).ok()?;
    z.write_all(b"<manifest/>").ok()?;
    z.start_file("content.xml", plain).ok()?;
    z.write_all(d).ok()?;
    Some(z.finish().ok()?.into_inner())
}

/// A page without words, made by a script when it is opened in a browser, or a drawing without a preview.
/// It is shown as the text it is.
pub fn better_as_text(path: &Path) -> bool {
    in_list("html htm xhtml shtml xht dxf eps epsf epsi ps", &ends_with(path))
}

// ------------------------------------------------------------ blocks

pub fn runs(text: &str) -> Vec<Run> {
    vec![Run { text: text.into(), ..Default::default() }]
}

pub fn heading(level: u8, text: &str) -> Block {
    Block::Heading(level, runs(text))
}

pub fn text(text: &str) -> Block {
    Block::Text(0, String::new(), runs(text))
}

/// Names at the left and what they say at the right. What is empty is left out.
pub fn facts(all: Vec<(&str, String)>) -> Block {
    let bold = Style { bold: true, ..Default::default() };
    let rows = all.into_iter().filter(|f| !f.1.trim().is_empty()).map(|(name, words)| {
        let link = ["http://", "https://", "mailto:"]
            .iter()
            .any(|s| words.starts_with(s) && !words.contains(char::is_whitespace));
        let link = link.then(|| words.clone());
        let words = words.trim().trim_start_matches("mailto:").to_string();
        vec![
            vec![Run { text: name.into(), style: bold, link: None }],
            vec![Run { text: words, link, ..Default::default() }],
        ]
    });
    Block::Table(rows.collect())
}

/// As text, with an empty line between the parts.
pub fn parts(all: &str) -> impl Iterator<Item = Block> {
    all.replace('\r', "")
        .split("\n\n")
        .map(|p| p.trim_matches('\n').trim_end().to_string())
        .filter(|p| !p.trim().is_empty())
        .map(|p| text(&p))
        .collect::<Vec<_>>()
        .into_iter()
}

// ------------------------------------------------------------ bytes

/// A file of any size, of which only a few parts are needed.
pub enum Source {
    Memory(Vec<u8>),
    File(std::fs::File, u64),
}

impl Source {
    pub fn open(path: &Path) -> Result<Source, String> {
        let f = std::fs::File::open(path).map_err(|e| why(&e))?;
        let n = f.metadata().map_err(|e| why(&e))?.len();
        if n > 8 << 20 {
            return Ok(Source::File(f, n));
        }
        std::fs::read(path).map(Source::Memory).map_err(|e| why(&e))
    }

    pub fn len(&self) -> u64 {
        match self {
            Source::Memory(d) => d.len() as u64,
            Source::File(_, n) => *n,
        }
    }

    /// Exactly so many bytes, or nothing.
    pub fn get(&self, at: u64, n: usize) -> Option<Vec<u8>> {
        if at.checked_add(n as u64)? > self.len() {
            return None;
        }
        match self {
            Source::Memory(d) => Some(d[at as usize..at as usize + n].to_vec()),
            Source::File(f, _) => {
                let mut out = vec![0; n];
                let mut have = 0;
                while have < n {
                    match f.seek_read(&mut out[have..], at + have as u64) {
                        Ok(0) | Err(_) => return None,
                        Ok(m) => have += m,
                    }
                }
                Some(out)
            }
        }
    }

    /// Up to so many bytes: fewer at the end of the file.
    pub fn some(&self, at: u64, n: usize) -> Vec<u8> {
        let n = (n as u64).min(self.len().saturating_sub(at)) as usize;
        self.get(at, n).unwrap_or_default()
    }
}

macro_rules! number {
    ($name:ident, $type:ty, $from:ident) => {
        pub fn $name(d: &[u8], at: usize) -> Option<$type> {
            let b = d.get(at..at.checked_add(size_of::<$type>())?)?;
            Some(<$type>::$from(b.try_into().ok()?))
        }
    };
}
number!(le16, u16, from_le_bytes);
number!(le32, u32, from_le_bytes);
number!(le64, u64, from_le_bytes);
number!(be16, u16, from_be_bytes);
number!(be32, u32, from_be_bytes);

/// So many bytes from a place in memory. Both numbers may be nonsense.
pub fn cut(d: &[u8], at: usize, n: usize) -> Option<&[u8]> {
    d.get(at..at.checked_add(n)?)
}

/// 0.30000000000000004 is not what anybody typed.
pub fn real(v: f64) -> String {
    let v = format!("{v:.14e}").parse().unwrap_or(v);
    if v != 0.0 && v.is_finite() && !(1e-5..1e16).contains(&v.abs()) { format!("{v:e}") } else { v.to_string() }
}

/// Letters of two bytes, up to the first zero.
pub fn wide(d: &[u8]) -> String {
    let all: Vec<u16> = d.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
    String::from_utf16_lossy(&all)
}

/// Letters of one byte, up to the first zero, as older programs in the west wrote them.
pub fn narrow(d: &[u8]) -> String {
    let n = memchr::memchr(0, d).unwrap_or(d.len());
    match std::str::from_utf8(&d[..n]) {
        Ok(s) => s.into(),
        Err(_) => encoding_rs::WINDOWS_1252.decode_without_bom_handling(&d[..n]).0.into_owned(),
    }
}

/// A web page or an XML file says itself in which way its letters are written.
pub fn declared(d: Vec<u8>) -> String {
    let head = String::from_utf8_lossy(&d[..d.len().min(2048)]).to_lowercase();
    let name = ["encoding=", "charset="].iter().find_map(|k| {
        let rest = head[head.find(k)? + k.len()..].trim_start_matches(['"', '\'', ' ']);
        Some(rest[..rest.find(|c: char| !(c.is_ascii_alphanumeric() || "-_:".contains(c)))?].to_string())
    });
    let marked = encoding_rs::Encoding::for_bom(&d).is_some();
    if let Some(e) = name.and_then(|n| encoding_rs::Encoding::for_label(n.as_bytes())).filter(|_| !marked)
        && !(e == encoding_rs::UTF_8 || e == encoding_rs::UTF_16LE || e == encoding_rs::UTF_16BE)
    {
        return e.decode_without_bom_handling(&d).0.into_owned();
    }
    String::from_utf8_lossy(&crate::views::text::read_text(d).0).into_owned()
}

// ------------------------------------------------------------ days and times

/// Seconds since 1970 of a day in our calendar.
pub fn seconds(y: i64, m: i64, d: i64, h: i64, mi: i64, s: i64) -> i64 {
    let y = y.clamp(1, 9999) - (m <= 2) as i64;
    let year = y.rem_euclid(400);
    let days =
        y.div_euclid(400) * 146_097 + year * 365 + year / 4 - year / 100 + (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    (days - 719_468) * 86400 + h * 3600 + mi * 60 + s
}

/// A day, and a time if there is one, in the way the person set it up in Windows. `world` is the time of Greenwich,
/// which is turned into the one of this PC.
pub fn moment(secs: i64, time: bool, world: bool) -> String {
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::Globalization::*;
    use windows::Win32::System::Time::*;
    use windows::core::PCWSTR;
    let ticks = secs.checked_add(11_644_473_600).and_then(|s| s.checked_mul(10_000_000)).filter(|t| *t > 0);
    let Some(ticks) = ticks else { return String::new() };
    let ft = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let (mut st, mut own) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    let (mut day, mut clock) = ([0u16; 100], [0u16; 60]);
    unsafe {
        if FileTimeToSystemTime(&ft, &mut st).is_err() {
            return String::new();
        }
        if world && SystemTimeToTzSpecificLocalTime(None, &st, &mut own).is_ok() {
            st = own;
        }
        GetDateFormatEx(PCWSTR::null(), DATE_LONGDATE, Some(&st), None, Some(&mut day), None);
        GetTimeFormatEx(PCWSTR::null(), TIME_NOSECONDS, Some(&st), None, Some(&mut clock));
    }
    let words = |w: &[u16]| String::from_utf16_lossy(&w[..w.iter().position(|c| *c == 0).unwrap_or(0)]);
    if time { format!("{}, {}", words(&day), words(&clock)) } else { words(&day) }
}

/// Windows counts from 1601 in tenths of a millionth of a second.
pub fn file_time(t: u64) -> String {
    if t == 0 { String::new() } else { moment((t / 10_000_000) as i64 - 11_644_473_600, true, true) }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Cuts a file at many places and turns bits in it. A reader may say anything, but it must not fail or go on forever.
    #[track_caller]
    pub fn abuse(d: &[u8], read: impl Fn(Vec<u8>)) {
        if let Ok(to) = std::env::var("DUMP") {
            let l = std::panic::Location::caller();
            std::fs::write(format!("{to}/{}-{}", l.file().rsplit(['/', '\\']).next().unwrap(), l.line()), d).unwrap();
        }
        let step = (d.len() / 300).max(1);
        for n in (0..d.len()).step_by(step) {
            read(d[..n].to_vec());
        }
        let mut x = 12345u32;
        for round in 0..1500 {
            let mut b = d.to_vec();
            for _ in 0..1 + round % 4 {
                x = x.wrapping_mul(1_103_515_245).wrapping_add(12345);
                let at = (x >> 8) as usize % b.len();
                b[at] = match round % 5 {
                    0 => 0xff,
                    1 => 0,
                    2 => 0x7f,
                    _ => b[at] ^ (1 << (x & 7)),
                };
            }
            read(b);
        }
    }

    pub fn words(all: &[Block]) -> String {
        crate::doc::to_text(all)
    }

    pub fn file(name: &str, data: &[u8]) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("oddviewer-more-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join(name), data).unwrap();
        d.join(name)
    }

    #[test]
    fn days() {
        assert_eq!(seconds(1970, 1, 1, 0, 0, 0), 0);
        assert_eq!(seconds(2024, 2, 29, 12, 0, 1), 1_709_208_001);
        assert!(moment(1_709_208_001, false, false).contains("2024"));
        assert_eq!(moment(i64::MAX, true, true), "");
    }

    #[test]
    fn letters() {
        assert_eq!([0.1 + 0.2, 3.0 * 0.37, -2.5, 1e300, 0.0].map(real), ["0.3", "1.11", "-2.5", "1e300", "0"]);
        assert_eq!(
            declared(b"<?xml version='1.0' encoding='windows-1251'?>\xcf\xf0".to_vec()).chars().last(),
            Some('р')
        );
        assert_eq!(declared("<p>é".as_bytes().to_vec()), "<p>é");
    }

    #[test]
    fn what_a_name_means() {
        let k = |name: &str, d: &[u8]| crate::files::kind(&file(name, d));
        assert_eq!(k("a.pot", b"msgid \"\""), Kind::Text);
        assert_eq!(k("b.pot", cfb::SIGN), Kind::Document);
        assert_eq!(k("a.doc", b"plain words"), Kind::Text);
        assert_eq!(k("a.key", b"-----BEGIN"), Kind::Text);
        assert_eq!(k("b.key", b"PK\x03\x04\0\0"), Kind::Picture);
        assert_eq!(k("a.db", b"SQLite format 3\0"), Kind::Table);
        assert_eq!(k("b.db", b"\x01\x02\0\0"), Kind::Other);
        assert_eq!(k("a.vhd", b"library ieee;"), Kind::Text);
        assert_eq!(k("b.vhd", b"\0\0conectix"), Kind::Other);
        assert_eq!(k("a.sys", b"DEVICE=C:\\HIMEM.SYS"), Kind::Text);
    }

    #[test]
    fn a_flat_document() {
        let d = b"<?xml version='1.0'?><office:document xmlns:office='o' xmlns:text='t' xmlns:table='b'><office:body><office:text><text:h text:outline-level='1'>Top</text:h><text:p>words</text:p></office:text></office:body></office:document>";
        assert_eq!(words(&document(&file("a.fodt", d)).unwrap().unwrap()), "Top\n\nwords");
    }
}
