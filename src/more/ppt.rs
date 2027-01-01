//! PowerPoint files from before 2007: the words of each slide, and its pictures.

use super::cfb::Cfb;
use super::*;
use crate::doc::{Room, office};
use std::collections::HashMap;

pub fn any(d: Vec<u8>) -> Result<Vec<Block>, String> {
    let damaged = || DAMAGED.to_string();
    if d.starts_with(b"PK") {
        return office::pptx(&d).or_else(|| office::open_document(&d)).ok_or_else(damaged);
    }
    let s = Source::Memory(d);
    let c = Cfb::open(&s).ok_or_else(damaged)?;
    let user = c.named(0, "Current User").unwrap_or_default();
    if c.find(0, "EncryptedPackage").is_some() || le32(&user, 12) == Some(0xf3d1_c4df) {
        return Err(word::LOCKED.into());
    }
    let main = c.named(0, "PowerPoint Document").ok_or_else(damaged)?;
    read(&main, &user, &c.named(0, "Pictures").unwrap_or_default()).ok_or_else(damaged)
}

struct Part<'a> {
    more: u16,
    kind: u16,
    d: &'a [u8],
}

/// The records that follow each other. Each says what it is and how long.
fn parts(d: &[u8]) -> impl Iterator<Item = Part<'_>> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let (more, kind, n) = (le16(d, at)?, le16(d, at + 2)?, le32(d, at + 4)? as usize);
        let from = at + 8;
        at = from.checked_add(n)?.min(d.len());
        Some(Part { more, kind, d: d.get(from..at)? })
    })
}

fn one(d: &[u8], at: usize, kind: u16) -> Option<&[u8]> {
    parts(d.get(at..)?).next().filter(|p| p.kind == kind).map(|p| p.d)
}

type Words = (u32, String);

/// Which place in the file each part has. Each time it was saved, a new list was added.
fn places(d: &[u8], user: &[u8]) -> Option<(HashMap<u32, usize>, u32)> {
    let mut at = le32(user, 16)? as usize;
    let mut all = HashMap::new();
    let mut first = None;
    for _ in 0..1000 {
        let e = one(d, at, 4085)?;
        first = first.or(le32(e, 16));
        let list = one(d, le32(e, 12)? as usize, 6002)?;
        let mut i = 0;
        while let Some(h) = le32(list, i) {
            i += 4;
            for n in 0..h >> 20 {
                let Some(to) = le32(list, i) else { break };
                all.entry((h & 0xf_ffff) + n).or_insert(to as usize);
                i += 4;
            }
        }
        match le32(e, 8)? as usize {
            0 => break,
            before if before < at => at = before,
            _ => break,
        }
    }
    Some((all, first?))
}

fn read(d: &[u8], user: &[u8], pictures: &[u8]) -> Option<Vec<Block>> {
    let known = places(d, user);
    let book = known.as_ref().and_then(|(all, first)| one(d, *all.get(first)?, 1000));
    let book = book.or_else(|| parts(d).filter(|p| p.kind == 1000).last().map(|p| p.d))?;
    // Where each picture lies in the stream of pictures.
    let mut blips = vec![];
    if let Some(g) = parts(book).find(|p| p.kind == 1035)
        && let Some(s) = parts(g.d).find(|p| p.kind == 0xf000).and_then(|g| parts(g.d).find(|p| p.kind == 0xf001))
    {
        blips.extend(parts(s.d).filter(|p| p.kind == 0xf007).map(|p| le32(p.d, 28).unwrap_or(u32::MAX) as usize));
    }
    // What is written in the outline, for each slide.
    let mut slides: Vec<(u32, Vec<Words>)> = vec![];
    for p in parts(book).filter(|p| p.kind == 4080 && p.more >> 4 == 0) {
        let mut kind = 4;
        for a in parts(p.d) {
            match a.kind {
                1011 => slides.push((le32(a.d, 0)?, vec![])),
                3999 => kind = le32(a.d, 0).unwrap_or(4),
                _ => {
                    if let (Some(t), Some(s)) = (letters(&a), slides.last_mut()) {
                        s.1.push((kind, t));
                    }
                }
            }
        }
    }
    let mut out = vec![];
    let room = Room::default();
    for (i, (id, outline)) in slides.iter().enumerate() {
        if i > 0 {
            out.push(Block::Line);
        }
        out.push(heading(4, &format!("Slide {}", i + 1)));
        let page = known.as_ref().and_then(|k| one(d, *k.0.get(id)?, 1006));
        let mut m = Maker { outline, blips: &blips, pictures, room: &room, out: vec![], kind: 4 };
        match page {
            Some(p) => m.walk(p, 0),
            None => outline.iter().for_each(|w| m.words(w.0, &w.1)),
        }
        // The title comes first, whatever was drawn first.
        m.out.sort_by_key(|b| !matches!(b, Block::Heading(..)));
        out.extend(m.out);
    }
    Some(out)
}

fn letters(p: &Part) -> Option<String> {
    match p.kind {
        4000 => Some(String::from_utf16_lossy(
            &p.d.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>(),
        )),
        4008 => Some(p.d.iter().map(|c| *c as char).collect()),
        _ => None,
    }
}

struct Maker<'a> {
    outline: &'a [Words],
    blips: &'a [usize],
    pictures: &'a [u8],
    room: &'a Room,
    out: Vec<Block>,
    kind: u32,
}

impl Maker<'_> {
    fn walk(&mut self, d: &[u8], deep: u8) {
        for p in parts(d) {
            match p.kind {
                3999 => self.kind = le32(p.d, 0).unwrap_or(4),
                4000 | 4008 => {
                    let t = letters(&p).unwrap_or_default();
                    self.words(self.kind, &t);
                }
                // Points to the words in the outline.
                3998 => {
                    let outline = self.outline;
                    if let Some((kind, t)) = le32(p.d, 0).and_then(|i| outline.get(i as usize)) {
                        self.words(*kind, t);
                    }
                }
                0xf00b => {
                    let many = (p.more >> 4) as usize;
                    let which = (0..many)
                        .filter_map(|i| cut(p.d, i * 6, 6))
                        .find(|f| le16(f, 0).unwrap_or(0) & 0x3fff == 0x104);
                    let picture = which.and_then(|f| {
                        let at = *self.blips.get((le32(f, 2)? as usize).checked_sub(1)?)?;
                        let p = pictures::first_inside(parts(self.pictures.get(at..)?).next()?.d)?;
                        self.room.take(p.len() as u64)?;
                        Some(p)
                    });
                    self.out.extend(picture.map(Block::Picture));
                }
                _ if p.more & 15 == 15 && deep < 40 => {
                    if p.kind == 0xf00d {
                        self.kind = 4;
                    }
                    self.walk(p.d, deep + 1)
                }
                _ => {}
            }
        }
    }

    fn words(&mut self, kind: u32, t: &str) {
        for line in t.split('\r').map(|l| l.replace('\u{b}', "\n")).filter(|l| !l.trim().is_empty() && l.trim() != "*")
        {
            self.out.push(match kind {
                0 | 6 => heading(2, &line),
                1 | 5 | 7 | 8 => Block::Text(1, "\u{2022}".into(), runs(&line)),
                _ => text(&line),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{abuse, words};
    use super::*;

    fn part(more: u16, kind: u16, d: &[u8]) -> Vec<u8> {
        let mut v = more.to_le_bytes().to_vec();
        v.extend(kind.to_le_bytes());
        v.extend((d.len() as u32).to_le_bytes());
        v.extend(d);
        v
    }

    fn sample() -> Vec<u8> {
        let n = |v: u32| v.to_le_bytes();
        let wide = |s: &str| s.encode_utf16().flat_map(|c| c.to_le_bytes()).collect::<Vec<u8>>();
        let outline = [
            part(0, 1011, &[n(2), n(0)].concat()),
            part(0, 3999, &n(0)),
            part(0, 4000, &wide("Hello \u{416}")),
            part(0, 3999, &n(1)),
            part(0, 4008, b"one\rtwo"),
        ];
        let book = part(15, 1000, &part(15, 4080, &outline.concat()));
        let boxes = [
            part(15, 0xf00d, &part(0, 3998, &n(1))),
            part(15, 0xf00d, &part(0, 3998, &n(0))),
            part(15, 0xf00d, &part(0, 4008, b"free")),
        ];
        let shapes: Vec<u8> = boxes.iter().flat_map(|b| part(15, 0xf004, b)).collect();
        let slide = part(15, 1006, &part(15, 1036, &shapes));
        let mut d = book;
        let slide_at = d.len() as u32;
        d.extend(slide);
        let list_at = d.len() as u32;
        d.extend(part(0, 6002, &[n(2 << 20 | 1), n(0), n(slide_at)].concat()));
        let edit = d.len() as u32;
        d.extend(part(0, 4085, &[n(0), n(0), n(0), n(list_at), n(1)].concat()));
        let user = [n(0), n(0), n(20), n(0xe391_c05f), n(edit)].concat();
        cfb::tests::make(&[("PowerPoint Document", d), ("Current User", user)])
    }

    #[test]
    fn an_old_show() {
        let d = sample();
        assert_eq!(
            words(&any(d.clone()).unwrap()),
            "Slide 1\n\nHello \u{416}\n\n  \u{2022} one\n\n  \u{2022} two\n\nfree"
        );
        abuse(&d, |b| drop(any(b)));
    }
}
