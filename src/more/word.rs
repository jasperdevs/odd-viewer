//! Word documents from before 2007: headings, bold and italic, lists, tables, links, and pictures.

use super::cfb::Cfb;
use super::*;
use crate::doc::{Room, Runs, office, rtf};
use std::collections::HashMap;

/// More letters than the longest book. A damaged file can ask for more.
const MOST: usize = 12_000_000;

/// What is called .doc is not always from Word.
pub fn any(d: Vec<u8>, folder: Option<&Path>) -> Result<Vec<Block>, String> {
    let damaged = || DAMAGED.to_string();
    if d.starts_with(b"{\\rtf") {
        return rtf::read(&d).ok_or_else(damaged);
    }
    if d.starts_with(b"PK") {
        return office::docx(&d).or_else(|| office::open_document(&d)).ok_or_else(damaged);
    }
    if pages::is_page(&d[..d.len().min(4096)]) {
        return Ok(pages::page(d, folder));
    }
    let s = Source::Memory(d);
    let c = Cfb::open(&s).ok_or_else(damaged)?;
    let Some(main) = c.named(0, "WordDocument") else {
        return Err(if c.find(0, "EncryptedPackage").is_some() { LOCKED } else { DAMAGED }.into());
    };
    let flags = le16(&main, 10).ok_or_else(damaged)?;
    if flags & 0x100 != 0 {
        return Err(LOCKED.into());
    }
    read(&c, &main, flags).ok_or_else(damaged)
}

pub const LOCKED: &str = "It has a password. Open it in Office to see it.";

/// What a stretch of the file looks like, in the order of the file.
struct Looks<T> {
    from: Vec<(u32, u32, T)>,
}

impl<T> Looks<T> {
    fn at(&self, place: u32) -> Option<&T> {
        let i = self.from.partition_point(|r| r.0 <= place).checked_sub(1)?;
        self.from.get(i).filter(|r| place < r.1).map(|r| &r.2)
    }
}

#[derive(Default, Clone, Copy)]
struct Para {
    level: u8,
    in_table: bool,
    row_end: bool,
    list: u16,
    deep: u8,
}

#[derive(Default, Clone, Copy, PartialEq)]
struct Char {
    style: Style,
    hidden: bool,
    picture: Option<u32>,
}

/// Goes over a list of changes: the number of each, and what it says.
fn changes(d: &[u8], mut each: impl FnMut(u16, &[u8])) {
    let mut at = 0;
    while let Some(op) = le16(d, at) {
        at += 2;
        let n = match op >> 13 {
            0 | 1 => 1,
            2 | 4 | 5 => 2,
            3 => 4,
            7 => 3,
            _ if op == 0xd608 => le16(d, at).map_or(2, |n| n as usize + 1),
            _ => d.get(at).map_or(1, |n| *n as usize + 1),
        };
        let Some(words) = cut(d, at, n) else { return };
        each(op, words);
        at += n;
    }
}

/// The pages of 512 bytes that say how the text looks. `each` gets the page and where the entry of a stretch lies.
fn pages_of<T>(
    main: &[u8],
    table: &[u8],
    (at, n): (usize, usize),
    each: impl Fn(&[u8], usize, usize) -> T,
) -> Looks<T> {
    let mut from = vec![];
    if let Some(list) = cut(table, at, n) {
        let many = n.saturating_sub(4) / 8;
        for i in 0..many {
            let Some(page) = le32(list, (many + 1) * 4 + i * 4) else { break };
            let Some(page) = cut(main, (page & 0x3f_ffff) as usize * 512, 512) else { continue };
            let runs = page[511] as usize;
            for r in 0..runs {
                let (Some(a), Some(b)) = (le32(page, r * 4), le32(page, r * 4 + 4)) else { break };
                if a < b {
                    from.push((a, b, each(page, runs, r)));
                }
            }
        }
    }
    from.sort_by_key(|r| r.0);
    Looks { from }
}

/// Which level of heading each style is. A style can be made from a heading.
fn levels(table: &[u8], (at, n): (usize, usize)) -> Vec<u8> {
    let Some(d) = cut(table, at, n) else { return vec![] };
    let head = le16(d, 0).unwrap_or(0) as usize;
    let many = le16(d, 2).unwrap_or(0).min(4096);
    let mut at = 2 + head;
    let mut all = vec![];
    for _ in 0..many {
        let Some(n) = le16(d, at) else { break };
        let (a, b) =
            (le16(d, at + 2).filter(|_| n > 0).unwrap_or(0xfff), le16(d, at + 4).filter(|_| n > 0).unwrap_or(0));
        all.push((a & 0xfff, b >> 4));
        at += 2 + (n as usize).next_multiple_of(2);
    }
    let level = |i: usize| {
        let mut i = i;
        for _ in 0..12 {
            match all.get(i)? {
                (n @ 1..=9, _) => return Some(*n as u8),
                (62, _) => return Some(1),
                (74, _) => return Some(3),
                (_, base) => i = *base as usize,
            }
        }
        None
    };
    (0..all.len()).map(|i| level(i).unwrap_or(0)).collect()
}

/// For each list and depth: how it counts, and where it starts.
fn lists(table: &[u8], (at, n): (usize, usize), (over, m): (usize, usize)) -> Option<Vec<Vec<(u8, u32)>>> {
    let d = table.get(at..)?;
    let many = le16(d, 0)?.min(4096) as usize;
    let mut at = n;
    let mut all = HashMap::new();
    for i in 0..many {
        let one = cut(d, 2 + i * 28, 28)?;
        let mut levels = vec![];
        for _ in 0..if one[26] & 1 != 0 { 1 } else { 9 } {
            let l = cut(d, at, 28)?;
            levels.push((l[4], le32(l, 0)?));
            at += 28 + l[24] as usize + l[25] as usize;
            at += 2 + le16(d, at)? as usize * 2;
        }
        all.insert(le32(one, 0)?, levels);
    }
    let d = cut(table, over, m)?;
    let many = le32(d, 0)?.min(8192) as usize;
    Some((0..many).map_while(|i| le32(d, 4 + i * 16)).map(|id| all.get(&id).cloned().unwrap_or_default()).collect())
}

struct Maker {
    out: Vec<Block>,
    runs: Runs,
    /// The cells of the row, and the rows before.
    row: Vec<Vec<Run>>,
    rows: Vec<Vec<Vec<Run>>>,
    lists: Vec<Vec<(u8, u32)>>,
    counts: HashMap<(u16, u8), u32>,
}

impl Maker {
    fn mark(&mut self, p: &Para) -> String {
        let deep = p.deep.min(8);
        let level = self.lists.get(p.list as usize - 1).and_then(|l| l.get(deep as usize)).copied();
        let Some((kind, start)) = level.filter(|l| !matches!(l.0, 23 | 255)) else { return "\u{2022}".into() };
        let n = self.counts.entry((p.list, deep)).and_modify(|n| *n = n.saturating_add(1)).or_insert(start.min(9999));
        let n = *n;
        self.counts.retain(|k, _| k.0 != p.list || k.1 <= deep);
        let letter = |a: u8| ((a + (n.max(1) - 1) as u8 % 26) as char).to_string();
        match kind {
            3 => format!("{}.", letter(b'A')),
            4 => format!("{}.", letter(b'a')),
            1 | 2 => format!("{}.", if kind == 1 { roman(n) } else { roman(n).to_lowercase() }),
            _ => format!("{n}."),
        }
    }

    fn paragraph(&mut self, p: Para) {
        if p.in_table {
            // A cell can hold several paragraphs.
            return self.runs.add("\n", Style::default(), None);
        }
        self.table();
        if self.runs.is_empty() {
            return self.runs.0.clear();
        }
        let r = self.runs.take();
        let b = match p {
            Para { level: 1..=9, .. } => Block::Heading(p.level.min(5), r),
            Para { list: 1.., .. } => {
                let mark = self.mark(&p);
                Block::Text(p.deep.min(8) + 1, mark, r)
            }
            _ => Block::Text(0, String::new(), r),
        };
        self.out.push(b);
    }

    fn cell(&mut self, p: Para) {
        if p.row_end {
            self.runs.0.clear();
            if !self.row.is_empty() {
                self.rows.push(std::mem::take(&mut self.row));
            }
            // One block is set as a whole, so a very long table is several.
            if self.rows.len() >= 200 {
                self.table();
            }
        } else if self.row.len() < 100 {
            let r = self.runs.take();
            self.row.push(r);
        }
    }

    fn table(&mut self) {
        if !self.row.is_empty() {
            self.rows.push(std::mem::take(&mut self.row));
        }
        if !self.rows.is_empty() {
            self.out.push(Block::Table(std::mem::take(&mut self.rows)));
        }
    }
}

pub fn roman(n: u32) -> String {
    let mut n = n.min(3999);
    let mut out = String::new();
    for (v, s) in [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ] {
        while n >= v {
            out += s;
            n -= v;
        }
    }
    out
}

fn read(c: &Cfb, main: &[u8], flags: u16) -> Option<Vec<Block>> {
    if le16(main, 2)? < 0xc1 {
        // Word 95 and before: only the words.
        let (a, b) = (le32(main, 24)? as usize, le32(main, 28)? as usize);
        let words = encoding_rs::WINDOWS_1252.decode_without_bom_handling(main.get(a..b.min(main.len()))?).0;
        let clean: String = words
            .chars()
            .map(|c| if c == '\r' { '\n' } else { c })
            .filter(|c| *c >= ' ' || *c == '\n' || *c == '\t')
            .collect();
        return Some(clean.split('\n').filter(|l| !l.trim().is_empty()).map(text).collect());
    }
    let table = c.named(0, if flags & 0x200 != 0 { "1Table" } else { "0Table" })?;
    let data = c.named(0, "Data").unwrap_or_default();
    let pair = |i: usize| {
        let at = 0x9a + i * 8;
        Some((le32(main, at)? as usize, le32(main, at + 4)? as usize))
    };
    let most = (le32(main, 0x4c)? as usize).min(MOST);
    let levels = levels(&table, pair(1)?);
    let paras = pages_of(main, &table, pair(13)?, |page, runs, r| {
        let mut p = Para::default();
        let at = page[((runs + 1) * 4 + r * 13).min(511)] as usize * 2;
        if at == 0 {
            return p;
        }
        let (from, n) = if page[at] == 0 {
            (at + 2, page.get(at + 1).map_or(0, |n| *n as usize * 2))
        } else {
            (at + 1, page[at] as usize * 2 - 1)
        };
        let d = page.get(from..(from + n).min(512)).unwrap_or_default();
        p.level = le16(d, 0).and_then(|s| levels.get(s as usize)).copied().unwrap_or(0);
        changes(d.get(2..).unwrap_or_default(), |op, w| match op {
            0x2416 => p.in_table = w[0] != 0,
            0x2417 => p.row_end = w[0] != 0,
            0x460b => p.list = u16::from_le_bytes([w[0], w[1]]) & 0x7fff,
            0x260a => p.deep = w[0],
            0x2640 if w[0] < 9 => p.level = w[0] + 1,
            _ => {}
        });
        // A list that is taken away again has the number 0x7ff.
        if p.list >= 0x7ff {
            p.list = 0;
        }
        p
    });
    let chars = pages_of(main, &table, pair(12)?, |page, runs, r| {
        let mut c = Char::default();
        let at = page[((runs + 1) * 4 + r).min(511)] as usize * 2;
        if at > 0 {
            let d = page.get(at + 1..(at + 1 + page[at] as usize).min(512)).unwrap_or_default();
            changes(d, |op, w| match op {
                0x0835 => c.style.bold = w[0] & 1 != 0,
                0x0836 => c.style.italic = w[0] & 1 != 0,
                0x0837 => c.style.strike = w[0] & 1 != 0,
                0x2a3e => c.style.under = w[0] != 0,
                0x083c => c.hidden = w[0] & 1 != 0,
                0x6a03 => c.picture = le32(w, 0),
                _ => {}
            });
        }
        c
    });
    let room = Room::default();
    let mut m = Maker {
        out: vec![],
        runs: Runs::default(),
        row: vec![],
        rows: vec![],
        lists: lists(&table, pair(73)?, pair(74)?).unwrap_or_default(),
        counts: HashMap::new(),
    };
    // The pieces of the text, in the order they are read.
    let clx = pair(33).and_then(|(a, n)| cut(&table, a, n))?;
    let mut at = 0;
    while clx.get(at) == Some(&1) {
        at += 3 + le16(clx, at + 1)? as usize;
    }
    let n = le32(clx, at + 1)? as usize;
    let list = cut(clx, at + 5, n)?;
    let many = n.checked_sub(4)? / 12;
    // Fields: what is asked for, and whether what came out of it has begun.
    let mut fields: Vec<(String, bool)> = vec![];
    let mut wide: Vec<u16> = vec![];
    let mut now = Char::default();
    let mut done = 0;
    let mut place = 0u32;
    for i in 0..many {
        let (a, b) = (le32(list, i * 4)? as usize, le32(list, i * 4 + 4)? as usize);
        let from = le32(list, (many + 1) * 4 + i * 8 + 2)?;
        let single = from & 0x4000_0000 != 0;
        let from = if single { (from & 0x3fff_ffff) / 2 } else { from & 0x3fff_ffff };
        for j in 0..b.checked_sub(a)?.min(most.saturating_sub(done)) as u32 {
            place = if single { from.checked_add(j)? } else { from.checked_add(j.checked_mul(2)?)? };
            let letter = if single {
                let Some(c) = main.get(place as usize) else { break };
                if *c >= 0x80 { cp1252(*c) } else { *c as u16 }
            } else {
                let Some(c) = le16(main, place as usize) else { break };
                c
            };
            done += 1;
            let look = chars.at(place).copied().unwrap_or_default();
            let hidden = fields.iter().any(|f| !f.1);
            if hidden && letter >= 32 {
                let f = fields.iter_mut().rfind(|f| !f.1).unwrap();
                f.0.extend(char::from_u32(letter as u32).filter(|_| f.0.len() < 2000));
                continue;
            }
            if letter < 32 || look.style != now.style || look.hidden != now.hidden {
                flush(&mut m.runs, &mut wide, &now, &fields);
                now = look;
            }
            match letter {
                32.. => wide.push(letter),
                9 => m.runs.add("\t", look.style, None),
                11 => m.runs.add("\n", look.style, None),
                30 => m.runs.add("-", look.style, None),
                12 | 13 => m.paragraph(paras.at(place).copied().unwrap_or_default()),
                7 => m.cell(paras.at(place).copied().unwrap_or_default()),
                19 if fields.len() < 50 => fields.push((String::new(), false)),
                20 => {
                    if let Some(f) = fields.last_mut() {
                        f.1 = true;
                    }
                }
                21 => drop(fields.pop()),
                1 => {
                    let picture = look.picture.and_then(|p| {
                        let d = data.get(p as usize..)?;
                        let n = le32(d, 0)? as usize;
                        let p = pictures::first_inside(d.get(..n.min(d.len()))?)?;
                        room.take(p.len() as u64)?;
                        Some(p)
                    });
                    m.out.extend(picture.map(Block::Picture));
                }
                _ => {}
            }
        }
    }
    flush(&mut m.runs, &mut wide, &now, &fields);
    let last = Para { in_table: false, ..paras.at(place).copied().unwrap_or_default() };
    m.paragraph(last);
    Some(m.out)
}

fn flush(runs: &mut Runs, wide: &mut Vec<u16>, look: &Char, fields: &[(String, bool)]) {
    if !wide.is_empty() && !look.hidden {
        // HYPERLINK "https://..." is what stands before the words of a link.
        let link = fields
            .iter()
            .find_map(|f| f.0.trim().strip_prefix("HYPERLINK")?.split('"').nth(1))
            .filter(|l| l.contains(':'));
        runs.add(&String::from_utf16_lossy(wide), look.style, link);
    }
    wide.clear();
}

fn cp1252(c: u8) -> u16 {
    encoding_rs::WINDOWS_1252.decode_without_bom_handling(&[c]).0.encode_utf16().next().unwrap_or(63)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{abuse, words};
    use super::*;

    /// A document of two pieces: one with letters of one byte and one with letters of two.
    fn sample() -> Vec<u8> {
        let one = b"Title\rSome \x93bold\x94 words\ra\x07b\x07\x07item\r\x13HYPERLINK \"https://a.b\" \x14link\x15\r";
        let two: Vec<u16> = "\u{416}\u{20ac}\r".encode_utf16().collect();
        let mut main = vec![0u8; 512];
        main[..2].copy_from_slice(&0xa5ecu16.to_le_bytes());
        main[2..4].copy_from_slice(&0xc1u16.to_le_bytes());
        main[10..12].copy_from_slice(&0x200u16.to_le_bytes());
        main[0x4c..0x50].copy_from_slice(&((one.len() + two.len()) as u32).to_le_bytes());
        main.resize(1024, 0);
        let start = 1024u32;
        main.extend(one);
        main.resize(1536, 0);
        main.extend(two.iter().flat_map(|c| c.to_le_bytes()));
        main.resize(2048, 0);
        // A page for the paragraphs, and one for the letters.
        let ends: Vec<usize> = one.iter().enumerate().filter(|(_, c)| matches!(**c, 13 | 7)).map(|x| x.0 + 1).collect();
        let kinds: [&[u8]; 7] = [
            &[1, 0],
            &[0, 0],
            &[0, 0, 0x16, 0x24, 1],
            &[0, 0, 0x16, 0x24, 1],
            &[0, 0, 0x16, 0x24, 1, 0x17, 0x24, 1],
            &[0, 0, 0x0b, 0x46, 1, 0, 0x0a, 0x26, 0],
            &[0, 0],
        ];
        let page = |starts: Vec<u32>, each: usize, kinds: Vec<Vec<u8>>| {
            let mut p = vec![0u8; 512];
            starts.iter().enumerate().for_each(|(i, s)| p[i * 4..i * 4 + 4].copy_from_slice(&s.to_le_bytes()));
            let mut at = 510;
            for (i, k) in kinds.iter().enumerate() {
                at = (at - k.len()) & !1;
                p[at..at + k.len()].copy_from_slice(k);
                p[starts.len() * 4 + i * each] = (at / 2) as u8;
            }
            p[511] = kinds.len() as u8;
            p
        };
        let starts = std::iter::once(start).chain(ends.iter().map(|e| start + *e as u32)).collect();
        let with = kinds.iter().map(|k| {
            let mut v = if k.len() % 2 == 1 { vec![(k.len() as u8).div_ceil(2)] } else { vec![0, k.len() as u8 / 2] };
            v.extend(*k);
            v
        });
        main.extend(page(starts, 13, with.collect()));
        let b = start + 11;
        main.extend(page(vec![start, b, b + 6, b + 90], 1, vec![vec![0], vec![3, 0x35, 8, 1], vec![0]]));
        let mut table: Vec<u8> = vec![0; 16];
        let mut put = |main: &mut Vec<u8>, i: usize, d: Vec<u8>| {
            main[0x9a + i * 8..][..4].copy_from_slice(&(table.len() as u32).to_le_bytes());
            main[0x9e + i * 8..][..4].copy_from_slice(&(d.len() as u32).to_le_bytes());
            table.extend(d);
        };
        let le = |v: &[u32]| v.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
        put(&mut main, 13, le(&[start, start + 400, 4]));
        put(&mut main, 12, le(&[start, start + 400, 5]));
        let (n, m) = (one.len() as u32, two.len() as u32);
        let mut clx = vec![2];
        clx.extend(le(&[4 + 24, 0, n, n + m]));
        for from in [(start * 2) | 0x4000_0000, 1536] {
            clx.extend([0, 0]);
            clx.extend(from.to_le_bytes());
            clx.extend([0, 0]);
        }
        put(&mut main, 33, clx);
        // Two styles: a plain one and the first heading.
        let mut styles = vec![2, 0, 2, 0];
        styles.extend([4, 0, 0, 0, 0xf0, 0xff, 4, 0, 1, 0, 1, 0]);
        put(&mut main, 1, styles);
        super::super::cfb::tests::make(&[("WordDocument", main), ("1Table", table)])
    }

    #[test]
    fn an_old_document() {
        let d = sample();
        let b = any(d.clone(), None).unwrap();
        assert!(matches!(&b[0], Block::Heading(1, r) if crate::doc::plain(r) == "Title"), "{b:?}");
        assert!(
            matches!(&b[1], Block::Text(0, _, r) if r.len() == 3 && r[1].style.bold && r[1].text == "\u{201c}bold\u{201d}"),
            "{:?}",
            b[1]
        );
        assert!(matches!(&b[2], Block::Table(t) if t.len() == 1 && t[0].len() == 2), "{:?}", b[2]);
        assert!(matches!(&b[3], Block::Text(1, m, _) if m == "\u{2022}"));
        assert!(
            matches!(&b[4], Block::Text(_, _, r) if r[0].link.as_deref() == Some("https://a.b") && r[0].text == "link")
        );
        assert_eq!(words(&b[5..]), "\u{416}\u{20ac}");
        abuse(&d, |b| drop(any(b, None)));
    }

    #[test]
    fn numbers() {
        assert_eq!([4, 9, 1994].map(roman), ["IV", "IX", "MCMXCIV"]);
    }
}
