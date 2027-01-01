//! Books: FictionBook, and those for a Kindle that nobody locked.

use super::*;
use crate::doc::xml::{Node, read_from};
use crate::doc::{Runs, markdown::unbase64, web};
use std::collections::HashMap;

// ------------------------------------------------------------ FictionBook

pub fn fiction(d: Vec<u8>) -> Option<Vec<Block>> {
    let d = if d.starts_with(b"PK") {
        let z = web::open(&d)?;
        let name =
            z.borrow().file_names().filter_map(|n| n.ok()).find(|n| n.to_lowercase().ends_with(".fb2"))?.to_string();
        web::part(&z, &name)?
    } else {
        d
    };
    let all = declared(d);
    let all = read_from(&all, false);
    let book = all.kid("FictionBook")?;
    let pictures: HashMap<&str, &Node> =
        book.kids.iter().filter(|k| k.name == "binary").filter_map(|k| Some((k.attr("id")?, k))).collect();
    let mut f = Fiction { pictures, out: vec![], runs: Runs::default(), used: 0 };
    if let Some(about) = book.kid("description").and_then(|d| d.kid("title-info")) {
        if let Some(c) = about.kid("coverpage") {
            f.blocks(c, 1);
        }
        let title = about.kid("book-title").map(|t| t.words()).unwrap_or_default();
        if !title.trim().is_empty() {
            f.out.push(heading(1, title.trim()));
        }
        let name = |a: &Node| {
            let part = |n: &str| a.kid(n).map(|k| k.words().trim().to_string()).filter(|w| !w.is_empty());
            let all = ["first-name", "middle-name", "last-name"].into_iter().filter_map(part).collect::<Vec<_>>();
            if all.is_empty() { part("nickname").unwrap_or_default() } else { all.join(" ") }
        };
        let who: Vec<String> =
            about.kids.iter().filter(|k| k.name == "author").map(name).filter(|n| !n.is_empty()).collect();
        if !who.is_empty() {
            f.out.push(Block::Text(
                0,
                String::new(),
                vec![Run { text: who.join(", "), style: Style { italic: true, ..Default::default() }, link: None }],
            ));
        }
        if let Some(a) = about.kid("annotation") {
            f.blocks(a, 1);
        }
    }
    for b in book.kids.iter().filter(|k| k.name == "body") {
        if !f.out.is_empty() {
            f.out.push(Block::Line);
        }
        f.blocks(b, 1);
    }
    Some(f.out)
}

struct Fiction<'a> {
    pictures: HashMap<&'a str, &'a Node<'a>>,
    out: Vec<Block>,
    runs: Runs,
    /// How many bytes all pictures have. A book can show the same one again and again.
    used: usize,
}

impl Fiction<'_> {
    fn blocks(&mut self, n: &Node, level: u8) {
        for k in &n.kids {
            match &*k.name {
                "section" => self.blocks(k, (level + 1).min(4)),
                "title" => {
                    let lines: Vec<String> = k
                        .kids
                        .iter()
                        .map(|p| p.words().split_whitespace().collect::<Vec<_>>().join(" "))
                        .filter(|w| !w.is_empty())
                        .collect();
                    if !lines.is_empty() {
                        self.out.push(heading(level, &lines.join("\n")));
                    }
                }
                "subtitle" => self.out.push(heading(4, k.words().trim())),
                "p" | "text-author" | "date" => self.line(k, |r| Block::Text(0, String::new(), r)),
                "poem" | "stanza" | "annotation" | "epigraph" | "cite" => {
                    let from = self.out.len();
                    if k.kids.iter().any(|v| v.name == "v") {
                        for v in k.kids.iter().filter(|v| v.name == "v") {
                            self.words(v, Style::default(), None);
                            self.runs.add("\n", Style::default(), None);
                        }
                        self.end(|r| Block::Text(1, String::new(), r));
                    } else {
                        self.blocks(k, level);
                    }
                    if k.name == "cite" || k.name == "epigraph" {
                        for b in &mut self.out[from..] {
                            if let Block::Text(_, _, r) = b {
                                *b = Block::Quote(std::mem::take(r));
                            }
                        }
                    }
                }
                "image" => self.picture(k),
                "table" => {
                    let mut rows = vec![];
                    for r in k.kids.iter().filter(|r| r.name == "tr") {
                        let cells = r.kids.iter().filter(|c| c.name == "td" || c.name == "th");
                        rows.push(cells.map(|c| runs(c.words().trim())).collect());
                    }
                    self.out.push(Block::Table(rows));
                }
                _ => {}
            }
        }
    }

    fn picture(&mut self, k: &Node) {
        let Some(p) = k.attr("href").and_then(|h| self.pictures.get(h.trim_start_matches('#'))) else { return };
        let d = unbase64(&p.words());
        self.used += d.len();
        if !d.is_empty() && self.used < 500 << 20 {
            self.out.push(Block::Picture(d));
        }
    }

    fn line(&mut self, k: &Node, make: impl Fn(Vec<Run>) -> Block) {
        self.words(k, Style::default(), None);
        self.end(make);
    }

    fn end(&mut self, make: impl Fn(Vec<Run>) -> Block) {
        if self.runs.is_empty() {
            self.runs.0.clear();
        } else {
            self.out.push(make(self.runs.take()));
        }
    }

    fn words(&mut self, n: &Node, style: Style, link: Option<&str>) {
        for k in &n.kids {
            let mut s = style;
            match &*k.name {
                "" => {
                    self.runs.add(&k.text.replace(['\r', '\n'], " "), style, link);
                    continue;
                }
                "strong" => s.bold = true,
                "emphasis" => s.italic = true,
                "strikethrough" => s.strike = true,
                "code" => s.code = true,
                "image" => {
                    self.picture(k);
                    continue;
                }
                "a" => {
                    self.words(k, s, k.attr("href").filter(|h| h.starts_with("http")).or(link));
                    continue;
                }
                _ => {}
            }
            self.words(k, s, link);
        }
    }
}

// ------------------------------------------------------------ Kindle

/// No book is longer. A packed one could be endless.
const MOST: usize = 200 << 20;

pub fn kindle(d: Vec<u8>) -> Result<Vec<Block>, String> {
    let damaged = || DAMAGED.to_string();
    if !d.get(60..68).is_some_and(|k| k == b"BOOKMOBI" || k == b"TEXtREAd") {
        return Err(if d.starts_with(b"\xeaDRMION") || d.starts_with(b"CONT") {
            "This book is in the newest format of Amazon, which only a Kindle can read.".into()
        } else {
            damaged()
        });
    }
    let book = Book::open(&d).ok_or_else(damaged)?;
    let head = book.part(0).ok_or_else(damaged)?;
    if le16_be(head, 12) != 0 {
        return Err("This book is locked by the shop it came from. Only its own app can open it.".into());
    }
    book.read(head).ok_or_else(damaged)
}

fn le16_be(d: &[u8], at: usize) -> u16 {
    be16(d, at).unwrap_or(0)
}

struct Book<'a> {
    d: &'a [u8],
    starts: Vec<usize>,
}

impl<'a> Book<'a> {
    fn open(d: &'a [u8]) -> Option<Book<'a>> {
        let n = be16(d, 76)? as usize;
        let mut starts: Vec<usize> =
            (0..n).map_while(|i| be32(d, 78 + i * 8)).map(|s| (s as usize).min(d.len())).collect();
        starts.push(d.len());
        Some(Book { d, starts })
    }

    fn part(&self, i: usize) -> Option<&'a [u8]> {
        self.d.get(*self.starts.get(i)?..*self.starts.get(i.checked_add(1)?)?)
    }

    fn read(&self, head: &[u8]) -> Option<Vec<Block>> {
        let packed = be16(head, 0)?;
        let many = be16(head, 8)? as usize;
        let mobi = head.get(16..20) == Some(b"MOBI");
        let long = if mobi { be32(head, 20)? as usize } else { 0 };
        let version = if mobi { be32(head, 36)? } else { 0 };
        let tail = if mobi && long >= 0xe4 { be16(head, 242).unwrap_or(0) } else { 0 };
        let huff = if packed == 17480 {
            let (from, n) = (be32(head, 112)? as usize, be32(head, 116)? as usize);
            Some(Huff::new(self.part(from)?, (1..n.min(1000)).map_while(|i| self.part(from.checked_add(i)?)))?)
        } else {
            None
        };
        let mut raw = vec![];
        for i in 1..=many {
            let Some(p) = self.part(i) else { break };
            let p = &p[..p.len() - behind(p, tail).min(p.len())];
            match (&huff, packed) {
                (Some(h), _) => h.unpack(p, &mut raw, 0),
                (_, 2) => unpack(p, &mut raw),
                _ => raw.extend(p),
            }
            if raw.len() > MOST {
                break;
            }
        }
        // Behind the words the newer ones have their looks, which nobody reads.
        if version == 8
            && let Some(f) = be32(head, 192).and_then(|i| self.part(i as usize)).filter(|f| f.starts_with(b"FDST"))
            && let Some(end) = be32(f, 16)
        {
            raw.truncate(end as usize);
        }
        let latin = mobi && be32(head, 28) == Some(1252) || !mobi && std::str::from_utf8(&raw).is_err();
        let words = if latin {
            encoding_rs::WINDOWS_1252.decode_without_bom_handling(&raw).0.into_owned()
        } else {
            String::from_utf8_lossy(&raw).into_owned()
        };
        if !mobi && !words.contains("<p") && !words.contains("<P") {
            return Some(words.split('\n').filter(|l| !l.trim().is_empty()).map(|l| text(l.trim_end())).collect());
        }
        let first = if mobi { be32(head, 108)? as usize } else { usize::MAX };
        let used = std::cell::Cell::new(0);
        let picture = |src: &str| {
            // The older ones count from 1, the newer ones too, but with letters as well.
            let n = match src.strip_prefix("kindle:embed:") {
                Some(r) => r
                    .bytes()
                    .take_while(|b| b.is_ascii_alphanumeric())
                    .take(6)
                    .try_fold(0usize, |v, b| Some(v * 32 + (b as char).to_digit(32)? as usize))?,
                None => src.parse().ok()?,
            };
            let d = self.part(first.checked_add(n.checked_sub(1)?)?)?;
            used.set(used.get() + d.len());
            (used.get() < 500 << 20).then(|| d.to_vec())
        };
        Some(web::blocks(&words, &picture))
    }
}

/// Each part can have something behind its words. How long that is stands at its end.
fn behind(d: &[u8], flags: u16) -> usize {
    let mut n = 0;
    for _ in 0..(flags >> 1).count_ones() {
        let rest = &d[..d.len().saturating_sub(n)];
        let (mut v, mut shift) = (0usize, 0);
        for b in rest.iter().rev() {
            v |= (*b as usize & 0x7f) << shift;
            shift += 7;
            if b & 0x80 != 0 || shift >= 28 {
                break;
            }
        }
        n += v;
    }
    if flags & 1 != 0
        && let Some(b) = d.len().checked_sub(n + 1).and_then(|i| d.get(i))
    {
        n += (*b as usize & 3) + 1;
    }
    n
}

fn unpack(d: &[u8], out: &mut Vec<u8>) {
    let from = out.len();
    let mut i = 0;
    while i < d.len() {
        let c = d[i];
        i += 1;
        match c {
            1..=8 => {
                let end = (i + c as usize).min(d.len());
                out.extend(&d[i..end]);
                i = end;
            }
            0x80..=0xbf => {
                let Some(b) = d.get(i) else { return };
                i += 1;
                let v = (c as usize) << 8 | *b as usize;
                let (back, n) = ((v >> 3) & 0x7ff, (v & 7) + 3);
                if back == 0 || back > out.len() - from {
                    return;
                }
                for _ in 0..n {
                    out.push(out[out.len() - back]);
                }
            }
            0xc0.. => out.extend([b' ', c ^ 0x80]),
            _ => out.push(c),
        }
    }
}

/// The other way of packing: each code stands for a piece, and pieces are packed again.
struct Huff<'a> {
    short: Vec<(u32, bool, u64)>,
    long: Vec<(u64, u64)>,
    pieces: Vec<(&'a [u8], bool)>,
    /// How many codes are still read. Pieces can stand for each other again and again without a single letter.
    left: std::cell::Cell<u32>,
}

impl<'a> Huff<'a> {
    fn new(d: &[u8], lists: impl Iterator<Item = &'a [u8]>) -> Option<Huff<'a>> {
        if !d.starts_with(b"HUFF") {
            return None;
        }
        let (a, b) = (be32(d, 8)? as usize, be32(d, 12)? as usize);
        let most = |code: u32, n: u32| (((code as u64 + 1) << (32 - n)) - 1).min(u32::MAX as u64);
        let mut short = vec![];
        for i in 0..256 {
            let v = be32(d, a.checked_add(i * 4)?)?;
            let n = (v & 0x1f).max(1);
            short.push((n, v & 0x80 != 0, most(v >> 8, n)));
        }
        let mut long = vec![(0, 0)];
        for i in 0..32u32 {
            let at = b.checked_add(i as usize * 8)?;
            let n = i + 1;
            long.push(((be32(d, at)? as u64) << (32 - n), most(be32(d, at + 4)?, n)));
        }
        let mut pieces = vec![];
        for l in lists {
            if !l.starts_with(b"CDIC") {
                break;
            }
            let (all, bits) = (be32(l, 8)? as usize, be32(l, 12)?.min(20));
            for i in 0..(1usize << bits).min(all.saturating_sub(pieces.len())) {
                let at = 16 + be16(l, 16 + i * 2)? as usize;
                let n = be16(l, at)?;
                pieces.push((cut(l, at + 2, (n & 0x7fff) as usize)?, n & 0x8000 != 0));
            }
        }
        Some(Huff { short, long, pieces, left: std::cell::Cell::new(100_000_000) })
    }

    fn unpack(&self, d: &[u8], out: &mut Vec<u8>, deep: u8) {
        let mut at = 0u64;
        let end = d.len() as u64 * 8;
        while at < end && out.len() <= MOST {
            let Some(left) = self.left.get().checked_sub(1) else { return };
            self.left.set(left);
            let byte = (at / 8) as usize;
            let mut b = [0u8; 8];
            let n = (d.len() - byte).min(8);
            b[..n].copy_from_slice(&d[byte..byte + n]);
            let code = (u64::from_be_bytes(b) << (at % 8)) >> 32;
            let (mut n, whole, mut most) = self.short[(code >> 24) as usize];
            if !whole {
                while n < 32 && code < self.long[n as usize].0 {
                    n += 1;
                }
                most = self.long[n as usize].1;
            }
            at += n as u64;
            if at > end {
                return;
            }
            let Some((piece, plain)) = most.checked_sub(code).and_then(|r| self.pieces.get((r >> (32 - n)) as usize))
            else {
                return;
            };
            if *plain {
                out.extend(*piece);
            } else if deep < 24 {
                self.unpack(piece, out, deep + 1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{abuse, words};
    use super::*;

    #[test]
    fn a_fiction_book() {
        let d = "<?xml version='1.0' encoding='utf-8'?><FictionBook xmlns:l='x'><description><title-info><author><first-name>A</first-name><last-name>B</last-name></author><book-title>Book</book-title><coverpage><image l:href='#c'/></coverpage></title-info></description><body><section><title><p>One</p></title><p>He <emphasis>said</emphasis>\nso.</p><poem><stanza><v>a</v><v>b</v></stanza></poem><cite><p>quoted</p></cite></section></body><binary id='c'>aGk=</binary></FictionBook>".as_bytes().to_vec();
        let b = fiction(d.clone()).unwrap();
        assert_eq!(b[0], Block::Picture(b"hi".to_vec()));
        assert_eq!(words(&b), "Book\n\nA B\n\nOne\n\nHe said so.\n\n  a\nb\n\nquoted");
        assert!(matches!(b.last(), Some(Block::Quote(_))));
        abuse(&d, |b| drop(fiction(b)));
    }

    fn palm(parts: &[Vec<u8>]) -> Vec<u8> {
        let mut d = b"a book".to_vec();
        d.resize(60, 0);
        d.extend(b"BOOKMOBI");
        d.resize(76, 0);
        d.extend((parts.len() as u16).to_be_bytes());
        let mut at = 78 + parts.len() * 8;
        for p in parts {
            d.extend((at as u32).to_be_bytes());
            d.extend([0; 4]);
            at += p.len();
        }
        d.extend(parts.concat());
        d
    }

    fn head(packed: u16, many: u16) -> Vec<u8> {
        let mut h = vec![0u8; 260];
        h[..2].copy_from_slice(&packed.to_be_bytes());
        h[8..10].copy_from_slice(&many.to_be_bytes());
        h[16..20].copy_from_slice(b"MOBI");
        for (at, v) in [(20, 0xe8u32), (28, 65001), (36, 6), (108, 2)] {
            h[at..at + 4].copy_from_slice(&v.to_be_bytes());
        }
        h[242..244].copy_from_slice(&1u16.to_be_bytes());
        h
    }

    #[test]
    fn a_kindle_book() {
        // "abcabc" packed: the second time it is only pointed to. The last byte is not a part of the words.
        let mut one = b"<h1>abc".to_vec();
        one.extend((0x8000u16 | 3 << 3).to_be_bytes());
        one.extend(b"</h1>\xe1<p><img recindex=\"00001\">");
        one.push(0);
        let d = palm(&[head(2, 1), one, b"picture".to_vec()]);
        let b = kindle(d.clone()).unwrap();
        assert_eq!(words(&b), "abcabc\n\na");
        assert_eq!(b.last(), Some(&Block::Picture(b"picture".to_vec())));
        abuse(&d, |b| drop(kindle(b)));
        let mut locked = head(2, 1);
        locked[13] = 2;
        assert!(kindle(palm(&[locked, vec![]])).unwrap_err().contains("locked"));
    }

    #[test]
    fn codes_of_one_byte() {
        // Every code has 8 bits, and the first piece has the highest one.
        let mut h = b"HUFF\0\0\0\x18".to_vec();
        h.extend(24u32.to_be_bytes());
        h.extend((24u32 + 1024).to_be_bytes());
        h.resize(24, 0);
        (0..256).for_each(|_| h.extend((255u32 << 8 | 0x88).to_be_bytes()));
        h.resize(24 + 1024 + 256, 0);
        let mut l = b"CDIC\0\0\0\x10\0\0\0\x02\0\0\0\x01\0\x04\0\x09".to_vec();
        l.extend(b"\x80\x03<p>\x00\x02\xff\xff");
        let u = Huff::new(&h, [l.as_slice()].into_iter()).unwrap();
        let mut out = vec![];
        u.unpack(&[0xff, 0xfe], &mut out, 0);
        assert_eq!(out, b"<p><p><p>");
    }
}
