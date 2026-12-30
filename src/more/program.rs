//! Programs: what they are, who made them, and for which kind of PC. Nothing in them is ever started.

use super::*;
use crate::files::size_words;

struct Program {
    from: Source,
    /// Where each part begins in memory, how long it is, and where it lies in the file.
    parts: Vec<(u32, u32, u32)>,
    /// Where the pictures and the words about it begin in memory.
    things: u32,
}

/// Nothing in a program that is needed here is larger.
const MOST: usize = 4 << 20;

impl Program {
    fn at(&self, place: u32, n: usize) -> Option<Vec<u8>> {
        let p = self.parts.iter().find(|p| place >= p.0 && place - p.0 < p.1)?;
        self.from.get((p.2 as u64) + (place - p.0) as u64, n.min(MOST))
    }

    /// The things in a folder: a number or a name, and where it leads.
    fn list(&self, folder: u32) -> Vec<(u32, u32)> {
        let go = || {
            let at = self.things.checked_add(folder)?;
            let h = self.at(at, 16)?;
            let n = le16(&h, 12)? as usize + le16(&h, 14)? as usize;
            let d = self.at(at.checked_add(16)?, n.min(4096) * 8)?;
            Some(d.chunks_exact(8).filter_map(|e| Some((le32(e, 0)?, le32(e, 4)?))).collect())
        };
        go().unwrap_or_default()
    }

    /// The first thing of a kind, or the one with this number. Each is in three folders: kind, number, language.
    fn thing(&self, kind: u32, number: Option<u32>) -> Option<Vec<u8>> {
        const FOLDER: u32 = 0x8000_0000;
        let all = self.list(0).into_iter().find(|e| e.0 == kind && e.1 & FOLDER != 0)?.1 & !FOLDER;
        let one = self.list(all).into_iter().find(|e| number.is_none_or(|n| n == e.0))?.1;
        let last = if one & FOLDER != 0 { self.list(one & !FOLDER).first()?.1 } else { one };
        let d = self.at(self.things.checked_add(last)?, 16)?;
        self.at(le32(&d, 0)?, le32(&d, 4)? as usize)
    }

    /// The icon as a file of its own: a list of its sizes, and then each one.
    fn icon(&self) -> Option<Vec<u8>> {
        let group = self.thing(14, None)?;
        let n = le16(&group, 4)?.min(64) as usize;
        let one = |i: usize| cut(&group, 6 + i * 14, 14);
        // Only the largest: that is the one to be seen.
        let side = |e: &[u8]| (if e[0] == 0 { 256 } else { e[0] as u32 }, le16(e, 6).unwrap_or(0));
        let best = (0..n).filter_map(one).max_by_key(|e| side(e))?;
        let picture = self.thing(3, Some(le16(best, 12)? as u32))?;
        let mut out = vec![0, 0, 1, 0, 1, 0];
        out.extend(&best[..8]);
        out.extend((picture.len() as u32).to_le_bytes());
        out.extend(22u32.to_le_bytes());
        out.extend(picture);
        Some(out)
    }
}

/// What a program says about itself: pairs of a name and words, in boxes that are in boxes.
fn sayings(d: &[u8], deep: u8, out: &mut Vec<(String, String)>) {
    let mut at = 0;
    while let (Some(n), Some(words)) = (le16(d, at), le16(d, at + 2)) {
        let Some(b) = cut(d, at, n as usize).filter(|b| b.len() > 6) else { return };
        let name = wide(&b[6..]);
        let from = (6 + name.encode_utf16().count() * 2 + 2).next_multiple_of(4);
        match deep {
            3 => {
                let value = b.get(from..).map(|v| wide(&v[..v.len().min(words as usize * 2)])).unwrap_or_default();
                out.push((name, value));
            }
            // The first box has numbers before the next boxes, which are not needed.
            _ => {
                let skip = if deep == 0 { (words as usize).next_multiple_of(4) } else { 0 };
                if name != "VarFileInfo" {
                    sayings(b.get(from + skip..).unwrap_or_default(), deep + 1, out);
                }
            }
        }
        at += (n as usize).next_multiple_of(4);
    }
}

pub fn read(path: &Path) -> Result<Vec<Block>, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    Ok(about(Source::open(path)?, &name))
}

fn about(from: Source, name: &str) -> Vec<Block> {
    let size = size_words(from.len());
    about_new(from, name).unwrap_or_else(|| {
        vec![
            heading(1, name),
            text("This is a program from the time of DOS, or it is damaged. OddViewer never starts it."),
            facts(vec![("Size", size)]),
        ]
    })
}

fn about_new(from: Source, name: &str) -> Option<Vec<Block>> {
    let size = from.len();
    let start = le32(&from.get(0, 64)?, 60)? as u64;
    let h = from.get(start, 24)?;
    if !h.starts_with(b"PE\0\0") {
        return None;
    }
    let (many, long, flags) = (le16(&h, 6)?.min(96) as usize, le16(&h, 20)? as usize, le16(&h, 22)?);
    let o = from.get(start + 24, long)?;
    let wide_one = le16(&o, 0)? == 0x20b;
    let table = if wide_one { 112 } else { 96 };
    let folder = |i: usize| (le32(&o, table + i * 8).unwrap_or(0), le32(&o, table + 4 + i * 8).unwrap_or(0));
    let parts = from.get(start + 24 + long as u64, many * 40)?;
    let parts = parts
        .chunks_exact(40)
        .filter_map(|p| Some((le32(p, 12)?, le32(p, 8)?.max(le32(p, 16)?), le32(p, 20)?)))
        .collect();
    let kind = match le16(&h, 4)? {
        0x14c => "32-bit (x86)",
        0x8664 => "64-bit (x64)",
        0xaa64 => "64-bit for ARM (ARM64)",
        0x1c0 | 0x1c4 => "32-bit for ARM",
        0x200 => "64-bit for Itanium",
        _ => "",
    };
    let library = flags & 0x2000 != 0;
    let what = match le16(&o, 68)? {
        1 => "Driver, or a part of Windows itself",
        _ if library => "Library, which other programs use",
        2 => "Program with a window",
        3 => "Program for the terminal",
        10..=13 => "Starts before Windows does (EFI)",
        _ => "Program",
    };
    let signed = folder(4).1 > 0;
    let net = folder(14).1 > 0;
    // Builds that always come out the same put a made-up number where the day should be.
    let made = le32(&h, 8)? as i64;
    let made = if (631_152_000..1_900_000_000).contains(&made) { moment(made, false, true) } else { String::new() };
    let p = Program { from, parts, things: folder(2).0 };
    let mut says = vec![];
    if let Some(v) = p.thing(16, None) {
        sayings(&v, 0, &mut says);
    }
    let get = |n: &str| says.iter().find(|s| s.0 == n).map(|s| s.1.trim().to_string()).unwrap_or_default();
    let title = [get("FileDescription"), get("ProductName"), name.to_string()].into_iter().find(|t| !t.is_empty())?;
    let mut out = vec![];
    out.extend(p.icon().map(Block::Picture));
    out.push(heading(1, &title));
    out.push(text("OddViewer only says what it is and never starts it."));
    let product = Some(get("ProductName")).filter(|n| *n != title).unwrap_or_default();
    let version = |s: String| s.replace(", ", ".");
    let (v, whole) = (version(get("FileVersion")), version(get("ProductVersion")));
    out.push(facts(vec![
        ("Version", v.clone()),
        ("Belongs to", product),
        ("Version of that", if whole == v { String::new() } else { whole }),
        ("Made by", get("CompanyName")),
        ("Kind", what.into()),
        ("For", kind.into()),
        ("Made with", if net { ".NET".into() } else { String::new() }),
        ("Signed", if signed { "Yes, but OddViewer does not check by whom".into() } else { "No".into() }),
        ("Built on", made),
        ("Original name", Some(get("OriginalFilename")).filter(|n| !n.eq_ignore_ascii_case(name)).unwrap_or_default()),
        ("Rights", get("LegalCopyright")),
        ("Note", get("Comments")),
        ("Size", size_words(size)),
    ]));
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{abuse, words};
    use super::*;

    fn boxed(name: &str, words: u16, value: &[u8]) -> Vec<u8> {
        let mut b = vec![0u8; 2];
        b.extend(words.to_le_bytes());
        b.extend([1, 0]);
        b.extend(name.encode_utf16().chain([0]).flat_map(|c| c.to_le_bytes()));
        b.resize(b.len().next_multiple_of(4), 0);
        b.extend(value);
        let n = b.len() as u16;
        b[..2].copy_from_slice(&n.to_le_bytes());
        b.resize(b.len().next_multiple_of(4), 0);
        b
    }

    fn sample() -> Vec<u8> {
        let w = |s: &str| s.encode_utf16().chain([0]).flat_map(|c| c.to_le_bytes()).collect::<Vec<u8>>();
        let all = [boxed("CompanyName", 4, &w("Ann")), boxed("FileVersion", 4, &w("1.2"))].concat();
        let v = boxed(
            "VS_VERSION_INFO",
            52,
            &[vec![0; 52], boxed("StringFileInfo", 0, &boxed("040904b0", 0, &all))].concat(),
        );
        let mut d = b"MZ".to_vec();
        d.resize(60, 0);
        d.extend(64u32.to_le_bytes());
        d.extend(b"PE\0\0\x64\x86\x01\0\0\0\0\x60\0\0\0\0\0\0\0\0\xf0\0\x22\0");
        let mut o = vec![0u8; 240];
        o[..2].copy_from_slice(&0x20bu16.to_le_bytes());
        o[68] = 3;
        o[128..132].copy_from_slice(&0x1000u32.to_le_bytes());
        d.extend(o);
        let mut s = b".rsrc\0\0\0".to_vec();
        for n in [0x1000u32, 0x1000, 0x1000, 0x200] {
            s.extend(n.to_le_bytes());
        }
        s.resize(40, 0);
        d.extend(s);
        d.resize(0x200, 0);
        // Three folders in each other, and then the words.
        for (id, to) in [(16u32, 0x8000_0018u32), (1, 0x8000_0030), (1033, 0x48)] {
            d.extend([0; 12]);
            d.extend([0, 0, 1, 0]);
            d.extend(id.to_le_bytes());
            d.extend(to.to_le_bytes());
        }
        for n in [0x1058u32, v.len() as u32, 0, 0] {
            d.extend(n.to_le_bytes());
        }
        d.extend(v);
        d.resize(0x1200, 0);
        d
    }

    #[test]
    fn a_program() {
        let d = sample();
        let t = words(&about(Source::Memory(d.clone()), "x.exe"));
        for w in ["x.exe", "Version\t1.2", "Made by\tAnn", "64-bit (x64)", "terminal", "Signed\tNo"] {
            assert!(t.contains(w), "{w}: {t}");
        }
        abuse(&d, |b| drop(about(Source::Memory(b), "x")));
    }

    #[test]
    fn a_real_one() {
        let root = std::env::var("SystemRoot").unwrap_or("C:\\Windows".into());
        let b = read(&Path::new(&root).join("explorer.exe")).unwrap();
        assert!(words(&b).contains("Microsoft"));
        assert!(matches!(&b[0], Block::Picture(d) if crate::picture::decode::memory(d.clone()).is_some()));
    }
}
