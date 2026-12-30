//! What it takes to change a text: going back and forth, and writing it down the way it was.

use std::borrow::Cow;
use std::ops::Range;
use std::path::Path;
use std::time::Instant;

/// Larger files can be read here, but not changed.
pub const MOST: usize = 200 << 20;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum How {
    Typed,
    Erased,
    Whole,
}

struct Change {
    at: usize,
    old: Vec<u8>,
    new: Vec<u8>,
    before: (usize, usize),
    how: How,
    when: Instant,
}

/// Every change, so all of them can be taken back.
#[derive(Default)]
pub struct History {
    done: Vec<Change>,
    undone: Vec<Change>,
    /// How many changes the file on the disk has. None when it can't be reached any more by going back.
    saved: Option<usize>,
    apart: bool,
}

/// What has to be put where, and what is picked after it.
pub struct Put {
    pub range: Range<usize>,
    pub new: Vec<u8>,
    pub picked: (usize, usize),
}

impl History {
    pub fn new() -> History {
        History { saved: Some(0), ..Default::default() }
    }

    pub fn unsaved(&self) -> bool {
        self.saved != Some(self.done.len())
    }

    pub fn is_saved(&mut self) {
        self.saved = Some(self.done.len());
        self.apart = true;
    }

    /// The next letter is a change of its own.
    pub fn split(&mut self) {
        self.apart = true;
    }

    pub fn add(&mut self, at: usize, old: Vec<u8>, new: &[u8], before: (usize, usize), how: How) {
        if self.saved.is_some_and(|s| s > self.done.len()) {
            self.saved = None;
        }
        self.undone.clear();
        let apart = std::mem::take(&mut self.apart);
        // Letters typed in one go are one step back.
        if !apart
            && how != How::Whole
            && self.saved != Some(self.done.len())
            && let Some(last) = self.done.last_mut()
            && last.how == how
            && last.when.elapsed().as_millis() < 1500
        {
            last.when = Instant::now();
            if how == How::Typed && old.is_empty() && at == last.at + last.new.len() && !new.contains(&b'\n') {
                last.new.extend(new);
                return;
            }
            if how == How::Erased && at + old.len() == last.at {
                last.at = at;
                last.old.splice(0..0, old);
                return;
            }
            if how == How::Erased && at == last.at {
                last.old.extend(old);
                return;
            }
        }
        self.done.push(Change { at, old, new: new.to_vec(), before, how, when: Instant::now() });
    }

    pub fn undo(&mut self) -> Option<Put> {
        let c = self.done.pop()?;
        let put = Put { range: c.at..c.at + c.new.len(), new: c.old.clone(), picked: c.before };
        self.undone.push(c);
        self.apart = true;
        Some(put)
    }

    pub fn redo(&mut self) -> Option<Put> {
        let c = self.undone.pop()?;
        let end = c.at + c.new.len();
        let put = Put { range: c.at..c.at + c.old.len(), new: c.new.clone(), picked: (end, end) };
        self.done.push(c);
        self.apart = true;
        Some(put)
    }
}

/// The text as the file had it. False when that way of writing has no sign for some letter.
pub fn encode<'a>(text: &'a [u8], encoding: &str, bom: bool) -> (Cow<'a, [u8]>, bool) {
    let units = |little: bool| {
        let mut out = Vec::with_capacity(text.len() * 2 + 2);
        let mut put = |u: u16| out.extend(if little { u.to_le_bytes() } else { u.to_be_bytes() });
        if bom {
            put(0xfeff);
        }
        String::from_utf8_lossy(text).encode_utf16().for_each(put);
        (Cow::Owned(out), true)
    };
    match encoding {
        "UTF-8" if bom => (Cow::Owned([b"\xef\xbb\xbf", text].concat()), true),
        "UTF-8" => (Cow::Borrowed(text), true),
        "UTF-16LE" => units(true),
        "UTF-16BE" => units(false),
        e => {
            let e = encoding_rs::Encoding::for_label(e.as_bytes()).unwrap_or(encoding_rs::UTF_8);
            let s = String::from_utf8_lossy(text);
            let (out, _, bad) = e.encode(&s);
            (Cow::Owned(out.into_owned()), !bad)
        }
    }
}

/// All of it or nothing: a new file is written beside the old one and takes its place.
pub fn write_over(path: &Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use windows::Win32::Storage::FileSystem::*;
    use windows::core::{HSTRING, PCWSTR};
    // A link stays a link.
    let path = std::fs::canonicalize(path).unwrap_or(path.to_owned());
    if std::fs::metadata(&path).is_ok_and(|m| m.permissions().readonly()) {
        return Err(std::io::ErrorKind::PermissionDenied.into());
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let beside = path.with_file_name(format!("~{name}.{}.tmp", std::process::id()));
    let new = || -> std::io::Result<()> {
        let mut f = std::fs::File::create_new(&beside)?;
        f.write_all(data)?;
        f.sync_all()
    };
    if new().is_ok() {
        let (to, from) = (HSTRING::from(path.as_os_str()), HSTRING::from(beside.as_os_str()));
        let done = unsafe { ReplaceFileW(&to, &from, PCWSTR::null(), REPLACEFILE_IGNORE_MERGE_ERRORS, None, None) };
        if done.is_ok() {
            return Ok(());
        }
        if !path.exists() {
            return std::fs::rename(&beside, &path);
        }
    }
    let _ = std::fs::remove_file(&beside);
    // The folder takes no new files, or another program holds this one a little.
    let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(false).open(&path)?;
    f.write_all(data)?;
    f.set_len(data.len() as u64)?;
    f.sync_all()
}

/// The letter before a place. A line end of two signs is one.
pub fn before(t: &[u8], at: usize) -> usize {
    let mut a = at;
    loop {
        if a == 0 {
            return 0;
        }
        a -= 1;
        while a > 0 && t[a] & 0xc0 == 0x80 {
            a -= 1;
        }
        if t[a] == b'\n' {
            return if a > 0 && t[a - 1] == b'\r' { a - 1 } else { a };
        }
        // What belongs to the letter before it, like the color of a hand or an accent.
        let more = joins(letter(t, a)) || (a > 0 && letter(t, one_back(t, a)) == '\u{200d}');
        if !more {
            return a;
        }
    }
}

pub fn after(t: &[u8], at: usize) -> usize {
    if at >= t.len() {
        return t.len();
    }
    if t[at..].starts_with(b"\r\n") {
        return at + 2;
    }
    let mut a = at + letter_size(t, at);
    while a < t.len() && (joins(letter(t, a)) || letter(t, one_back(t, a)) == '\u{200d}') {
        a += letter_size(t, a);
    }
    a
}

fn one_back(t: &[u8], mut a: usize) -> usize {
    a = a.saturating_sub(1);
    while a > 0 && t[a] & 0xc0 == 0x80 {
        a -= 1;
    }
    a
}

fn letter_size(t: &[u8], at: usize) -> usize {
    1 + t[at + 1..].iter().take(3).take_while(|b| **b & 0xc0 == 0x80).count()
}

fn letter(t: &[u8], at: usize) -> char {
    std::str::from_utf8(&t[at..at + letter_size(t, at)]).ok().and_then(|s| s.chars().next()).unwrap_or('\u{fffd}')
}

fn joins(c: char) -> bool {
    matches!(c as u32, 0x300..=0x36f | 0x200d | 0x20d0..=0x20ff | 0xfe00..=0xfe0f | 0x1f3fb..=0x1f3ff | 0xe0020..=0xe007f)
}

fn sort(b: u8) -> u8 {
    match b {
        b' ' | b'\t' | b'\r' | b'\n' => 0,
        b if b.is_ascii_alphanumeric() || b == b'_' || b >= 128 => 1,
        _ => 2,
    }
}

pub fn word_before(t: &[u8], at: usize) -> usize {
    let mut a = at;
    while a > 0 && sort(t[a - 1]) == 0 {
        a = before(t, a);
        if t[a] == b'\n' || t[a] == b'\r' {
            return a;
        }
    }
    let s = if a > 0 { sort(t[a - 1]) } else { 0 };
    while a > 0 && s != 0 && sort(t[a - 1]) == s {
        a -= 1;
    }
    a
}

pub fn word_after(t: &[u8], at: usize) -> usize {
    let mut a = at;
    if a < t.len() && matches!(t[a], b'\r' | b'\n') {
        return after(t, a);
    }
    let s = t.get(a).map_or(0, |b| sort(*b));
    while a < t.len() && s != 0 && sort(t[a]) == s {
        a += 1;
    }
    while a < t.len() && matches!(t[a], b' ' | b'\t') {
        a += 1;
    }
    a
}

/// What a press of Tab puts in, as the file does it itself.
pub fn indent(t: &[u8]) -> &'static [u8] {
    let mut least = 9;
    for l in t[..t.len().min(1 << 16)].split(|b| *b == b'\n') {
        if l.first() == Some(&b'\t') {
            return b"\t";
        }
        let n = l.iter().take_while(|b| **b == b' ').count();
        // One space is most often the middle of a comment.
        if n > 1 && n < l.len() {
            least = least.min(n);
        }
    }
    match least {
        9 => b"\t",
        2 | 3 => b"  ",
        _ => b"    ",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn back_and_forth() {
        let mut h = History::new();
        assert!(!h.unsaved());
        h.add(0, vec![], b"a", (0, 0), How::Typed);
        h.add(1, vec![], b"b", (1, 1), How::Typed);
        assert!(h.unsaved());
        h.is_saved();
        h.add(2, vec![], b"c", (2, 2), How::Typed);
        let p = h.undo().unwrap();
        assert_eq!((p.range, p.new.len()), (2..3, 0));
        assert!(!h.unsaved());
        assert_eq!(h.undo().unwrap().range, 0..2);
        assert!(h.unsaved() && h.undo().is_none());
        // Another way from here: the saved one is gone.
        h.add(0, vec![], b"x", (0, 0), How::Typed);
        assert!(h.redo().is_none());
        h.undo();
        h.add(0, vec![], b"yy", (0, 0), How::Whole);
        assert!(h.unsaved());
    }

    #[test]
    fn as_it_was() {
        for (raw, bom) in [
            (&b"\xff\xfea\0\n\0"[..], true),
            (b"a\0b\0c\0d\0", false),
            (b"\xef\xbb\xbfhi", true),
            (b"caf\xe9 caf\xe9", false),
        ] {
            let (t, e) = crate::views::text::read_text(raw.to_vec());
            assert_eq!(&*encode(&t, e, bom).0, raw);
        }
        assert!(!encode("日".as_bytes(), "windows-1252", false).1);
    }

    #[test]
    fn letters_and_words() {
        let t = "a\r\ne\u{301}👍🏽 to_do(x)".as_bytes();
        assert_eq!((after(t, 1), before(t, 3)), (3, 1));
        assert_eq!((after(t, 3), before(t, 6)), (6, 3));
        assert_eq!((after(t, 6), before(t, 14)), (14, 6));
        assert_eq!((word_after(t, 15), word_before(t, 20)), (20, 15));
        assert_eq!((after(t, t.len()), before(t, 0)), (t.len(), 0));
        assert_eq!(indent(b"a\n  b\n    c"), b"  ");
        assert_eq!(indent(b"plain"), b"\t");
    }

    #[test]
    fn all_or_nothing() {
        let f = std::env::temp_dir().join(format!("oddviewer-edit-{}.txt", std::process::id()));
        std::fs::write(&f, "a longer text").unwrap();
        write_over(&f, b"short").unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"short");
        let mut p = std::fs::metadata(&f).unwrap().permissions();
        p.set_readonly(true);
        std::fs::set_permissions(&f, p.clone()).unwrap();
        assert!(write_over(&f, b"no").is_err());
        assert_eq!(std::fs::read(&f).unwrap(), b"short");
        #[allow(clippy::permissions_set_readonly_false)]
        p.set_readonly(false);
        std::fs::set_permissions(&f, p).unwrap();
        std::fs::remove_file(&f).unwrap();
    }
}
