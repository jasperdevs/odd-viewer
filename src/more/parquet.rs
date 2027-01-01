//! Tables of programs that work with large data. They are stored column by column in pages, and only the pages with
//! the rows on the screen are read.

use super::*;
use crate::table::{Far, Sheet};
use rayon::prelude::*;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// The description of the table, with all its parts, is not larger.
const MOST_ABOUT: usize = 64 << 20;
const MOST_PAGE: usize = 256 << 20;
const MOST_VALUES: usize = 4_000_000;
/// More columns than anybody looks through.
const MOST_COLUMNS: usize = 1000;

// ------------------------------------------------------------ how it is described

/// Numbers, words, and lists of them, each with a number for what it means.
#[derive(Debug)]
enum Thing {
    Number(i64),
    Words(Vec<u8>),
    List(Vec<Thing>),
    Parts(Vec<(i16, Thing)>),
}

struct Reader<'a> {
    d: &'a [u8],
    at: usize,
    left: usize,
}

impl Reader<'_> {
    fn byte(&mut self) -> Option<u8> {
        let b = *self.d.get(self.at)?;
        self.at += 1;
        Some(b)
    }

    fn number(&mut self) -> Option<u64> {
        let mut v = 0;
        for shift in (0..64).step_by(7) {
            let b = self.byte()?;
            v |= ((b & 0x7f) as u64) << shift;
            if b < 0x80 {
                return Some(v);
            }
        }
        None
    }

    fn signed(&mut self) -> Option<i64> {
        let v = self.number()?;
        Some((v >> 1) as i64 ^ -((v & 1) as i64))
    }

    fn thing(&mut self, kind: u8, deep: u8) -> Option<Thing> {
        self.left = self.left.checked_sub(1)?;
        Some(match kind {
            1 => Thing::Number(1),
            2 => Thing::Number(0),
            3 => Thing::Number(self.byte()? as i8 as i64),
            4..=6 => Thing::Number(self.signed()?),
            7 => {
                self.at += 8;
                Thing::Number(0)
            }
            8 => {
                let n = self.number()? as usize;
                let w = cut(self.d, self.at, n)?.to_vec();
                self.at += n;
                Thing::Words(w)
            }
            9 | 10 if deep < 20 => {
                let h = self.byte()?;
                let n = if h >> 4 == 15 { self.number()? as usize } else { (h >> 4) as usize };
                let mut all = vec![];
                for _ in 0..n {
                    // In a list yes and no are a byte each.
                    all.push(if h & 15 <= 2 {
                        Thing::Number(self.byte()? as i64 & 1)
                    } else {
                        self.thing(h & 15, deep + 1)?
                    });
                }
                Thing::List(all)
            }
            12 if deep < 20 => {
                let mut all = vec![];
                let mut id = 0i16;
                loop {
                    let h = self.byte()?;
                    if h == 0 {
                        break;
                    }
                    id = if h >> 4 == 0 { self.signed()? as i16 } else { id.checked_add((h >> 4) as i16)? };
                    all.push((id, self.thing(h & 15, deep + 1)?));
                }
                Thing::Parts(all)
            }
            _ => return None,
        })
    }
}

impl Thing {
    fn get(&self, id: i16) -> Option<&Thing> {
        let Thing::Parts(p) = self else { return None };
        p.iter().find(|p| p.0 == id).map(|p| &p.1)
    }

    fn number(&self, id: i16) -> Option<i64> {
        if let Some(Thing::Number(n)) = self.get(id) { Some(*n) } else { None }
    }

    fn size(&self, id: i16) -> Option<usize> {
        self.number(id).and_then(|n| usize::try_from(n).ok())
    }

    fn words(&self, id: i16) -> Option<String> {
        if let Some(Thing::Words(w)) = self.get(id) { Some(String::from_utf8_lossy(w).into_owned()) } else { None }
    }

    fn list(&self, id: i16) -> &[Thing] {
        if let Some(Thing::List(l)) = self.get(id) { l } else { &[] }
    }
}

// ------------------------------------------------------------ what a value means

#[derive(Clone, Copy, PartialEq)]
enum Means {
    Itself,
    Text,
    Unsigned,
    Decimal(i32),
    Day,
    /// How many of them are a second.
    Clock(i64),
    Moment(i64),
    Id,
}

#[derive(Clone)]
struct Column {
    name: String,
    kind: i64,
    long: usize,
    means: Means,
    /// How deep a value can be missing, and how deep it can be repeated.
    levels: (u32, u32),
}

fn meaning(e: &Thing) -> Means {
    let unit = |t: &Thing| match t.get(2) {
        Some(u) if u.get(1).is_some() => 1000,
        Some(u) if u.get(2).is_some() => 1_000_000,
        _ => 1_000_000_000,
    };
    if let Some(l) = e.get(10) {
        let scale = |t: &Thing| t.number(1).unwrap_or(0).clamp(0, 60) as i32;
        match l {
            Thing::Parts(p) => match p.first() {
                Some((1 | 4 | 12, _)) => return Means::Text,
                Some((5, t)) => return Means::Decimal(scale(t)),
                Some((6, _)) => return Means::Day,
                Some((7, t)) => return Means::Clock(unit(t)),
                Some((8, t)) => return Means::Moment(unit(t)),
                Some((10, t)) if t.number(2) == Some(0) => return Means::Unsigned,
                Some((14, _)) => return Means::Id,
                _ => {}
            },
            _ => return Means::Itself,
        }
    }
    match e.number(6) {
        Some(0 | 4 | 19) => Means::Text,
        Some(5) => Means::Decimal(e.number(7).unwrap_or(0).clamp(0, 60) as i32),
        Some(6) => Means::Day,
        Some(7) => Means::Clock(1000),
        Some(8) => Means::Clock(1_000_000),
        Some(9) => Means::Moment(1000),
        Some(10) => Means::Moment(1_000_000),
        Some(11..=14) => Means::Unsigned,
        _ => Means::Itself,
    }
}

fn day(z: i64) -> String {
    let z = z.clamp(-100_000_000, 100_000_000) + 719_468;
    let (era, d) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let y = (d - d / 1460 + d / 36524 - d / 146_096) / 365;
    let n = d - (365 * y + y / 4 - y / 100);
    let m = (5 * n + 2) / 153;
    let month = if m < 10 { m + 3 } else { m - 9 };
    format!("{}-{month:02}-{:02}", y + era * 400 + (month <= 2) as i64, n - (153 * m + 2) / 5 + 1)
}

fn clock(v: i64, unit: i64) -> String {
    let (s, rest) = (v.div_euclid(unit), v.rem_euclid(unit));
    let base = format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60);
    if rest == 0 {
        return base;
    }
    let digits = unit.ilog10() as usize;
    format!("{base}.{rest:0digits$}").trim_end_matches('0').to_string()
}

fn point(digits: String, scale: i32) -> String {
    let (sign, d) = digits.strip_prefix('-').map_or(("", digits.as_str()), |d| ("-", d));
    let n = scale as usize;
    if n == 0 {
        return digits;
    }
    let d = format!("{d:0>width$}", width = n + 1);
    format!("{sign}{}.{}", &d[..d.len() - n], &d[d.len() - n..])
}

impl Column {
    fn whole(&self, v: i64) -> String {
        match self.means {
            Means::Unsigned if self.kind == 1 => (v as u32).to_string(),
            Means::Unsigned => (v as u64).to_string(),
            Means::Decimal(s) => point(v.to_string(), s),
            Means::Day => day(v),
            Means::Clock(u) => clock(v, u),
            Means::Moment(u) => {
                let long = u * 86400;
                format!("{} {}", day(v.div_euclid(long)), clock(v.rem_euclid(long), u))
            }
            _ => v.to_string(),
        }
    }

    fn bytes(&self, b: &[u8]) -> String {
        match self.means {
            Means::Decimal(s) if b.len() <= 16 => {
                let first = if b.first().is_some_and(|b| b & 0x80 != 0) { -1i128 } else { 0 };
                point(b.iter().fold(first, |v, b| v << 8 | *b as i128).to_string(), s)
            }
            Means::Id if b.len() == 16 => {
                let h: String = b.iter().map(|b| format!("{b:02x}")).collect();
                format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..])
            }
            Means::Text => String::from_utf8_lossy(b).into_owned(),
            _ => match std::str::from_utf8(b) {
                Ok(s) if !s.contains('\0') => s.into(),
                _ => format!("(data, {})", crate::files::size_words(b.len() as u64)),
            },
        }
    }

    fn is_number(&self) -> bool {
        self.levels.1 == 0
            && (matches!(self.means, Means::Decimal(_) | Means::Unsigned)
                || (self.means == Means::Itself && matches!(self.kind, 1 | 2 | 4 | 5)))
    }

    /// Values one after another, as they are.
    fn plain(&self, d: &[u8], n: usize) -> Option<Vec<String>> {
        let each = |size: usize, make: &dyn Fn(&[u8]) -> String| {
            Some(cut(d, 0, n.checked_mul(size)?)?.chunks_exact(size.max(1)).map(make).collect())
        };
        match self.kind {
            0 => (0..n).map(|i| d.get(i / 8).map(|b| yes(b >> (i % 8) & 1 != 0))).collect(),
            1 => each(4, &|b| self.whole(i32::from_le_bytes(b.try_into().unwrap()) as i64)),
            2 => each(8, &|b| self.whole(i64::from_le_bytes(b.try_into().unwrap()))),
            // An old way to write a moment: the time of the day, and the day counted from very long ago.
            3 => each(12, &|b| {
                let (t, z) = (le64(b, 0).unwrap_or(0) as i64, le32(b, 8).unwrap_or(0) as i64);
                format!("{} {}", day(z - 2_440_588), clock(t, 1_000_000_000))
            }),
            4 => each(4, &|b| f32::from_le_bytes(b.try_into().unwrap()).to_string()),
            5 => each(8, &|b| real(f64::from_le_bytes(b.try_into().unwrap()))),
            7 if self.long > 0 => each(self.long, &|b| self.bytes(b)),
            6 => {
                let mut at = 0;
                let mut out = vec![];
                for _ in 0..n {
                    let long = le32(d, at)? as usize;
                    out.push(self.bytes(cut(d, at + 4, long)?));
                    at += 4 + long;
                }
                Some(out)
            }
            _ => None,
        }
    }

    fn values(&self, d: &[u8], n: usize, how: i64, words: &Option<Arc<Vec<String>>>) -> Option<Vec<String>> {
        match how {
            0 => self.plain(d, n),
            2 | 8 => {
                let words = words.as_ref()?;
                if n == 0 {
                    return Some(vec![]);
                }
                let at = levels(d.get(1..)?, *d.first()? as u32, n)?;
                at.into_iter().map(|i| words.get(i as usize).cloned()).collect()
            }
            3 if self.kind == 0 => {
                let long = le32(d, 0)? as usize;
                Some(levels(cut(d, 4, long)?, 1, n)?.into_iter().map(|v| yes(v != 0)).collect())
            }
            5 => {
                let all = steps(d, n)?.0;
                Some(all.into_iter().map(|v| self.whole(if self.kind == 1 { v as i32 as i64 } else { v })).collect())
            }
            6 => {
                let (long, mut at) = steps(d, n)?;
                let mut out = vec![];
                for l in long {
                    let l = usize::try_from(l).ok()?;
                    out.push(self.bytes(cut(d, at, l)?));
                    at += l;
                }
                Some(out)
            }
            // Each begins like the one before.
            7 => {
                let (same, at) = steps(d, n)?;
                let rest = d.get(at..)?;
                let (long, mut at) = steps(rest, n)?;
                let (mut last, mut out, mut room) = (vec![], vec![], MOST_PAGE);
                for (s, l) in same.into_iter().zip(long) {
                    let l = usize::try_from(l).ok()?;
                    last.truncate(usize::try_from(s).ok()?);
                    last.extend(cut(rest, at, l)?);
                    at += l;
                    room = room.checked_sub(last.len())?;
                    out.push(self.bytes(&last));
                }
                Some(out)
            }
            // All first bytes, then all second ones.
            9 => {
                let size = match self.kind {
                    1 | 4 => 4,
                    2 | 5 => 8,
                    7 => self.long,
                    _ => return None,
                };
                let d = cut(d, 0, n.checked_mul(size)?)?;
                let mixed: Vec<u8> = (0..n).flat_map(|i| (0..size).map(move |b| d[b * n + i])).collect();
                self.plain(&mixed, n)
            }
            _ => None,
        }
    }
}

fn yes(b: bool) -> String {
    if b { "TRUE" } else { "FALSE" }.into()
}

// ------------------------------------------------------------ ways of packing

/// Small numbers: either one that comes many times, or groups of eight with only as many bits as they need.
fn levels(d: &[u8], bits: u32, n: usize) -> Option<Vec<u32>> {
    if bits > 32 {
        return None;
    }
    let mut r = Reader { d, at: 0, left: 0 };
    let mut out = Vec::with_capacity(n.min(1 << 20));
    let size = bits.div_ceil(8) as usize;
    while out.len() < n {
        let h = r.number()?;
        let many = (h >> 1) as usize;
        if h & 1 == 0 {
            let v = cut(d, r.at, size)?.iter().rev().fold(0u32, |v, b| v << 8 | *b as u32);
            r.at += size;
            if many == 0 {
                return None;
            }
            out.extend(std::iter::repeat_n(v, many.min(n - out.len())));
        } else {
            let part = d.get(r.at..)?;
            // The last group may be cut off behind the last number that is needed.
            let part = &part[..part.len().min(many.checked_mul(bits as usize)?)];
            let need = many.checked_mul(8)?.min(n - out.len());
            for i in 0..need {
                out.push(bit_number(part, i * bits as usize, bits)? as u32);
            }
            if many == 0 {
                return None;
            }
            r.at += part.len();
        }
    }
    Some(out)
}

/// The number that begins at a bit. The lowest bits come first.
fn bit_number(d: &[u8], at: usize, bits: u32) -> Option<u64> {
    if bits == 0 {
        return Some(0);
    }
    let from = at / 8;
    let mut b = [0u8; 16];
    let n = (at % 8 + bits as usize).div_ceil(8);
    b[..n].copy_from_slice(cut(d, from, n)?);
    let v = u128::from_le_bytes(b) >> (at % 8);
    Some((v & ((1u128 << bits) - 1)) as u64)
}

/// Only the steps from each number to the next are stored. Says also where they end.
fn steps(d: &[u8], n: usize) -> Option<(Vec<i64>, usize)> {
    let mut r = Reader { d, at: 0, left: 0 };
    let (block, parts, all) = (r.number()? as usize, r.number()? as usize, r.number()? as usize);
    let mut now = r.signed()?;
    if parts == 0
        || block == 0
        || block > 1 << 20
        || !block.is_multiple_of(parts)
        || !(block / parts).is_multiple_of(8)
        || all < n
    {
        return None;
    }
    let mut out = vec![];
    if all > 0 {
        out.push(now);
    }
    let each = block / parts;
    while out.len() < all {
        if all > MOST_VALUES {
            return None;
        }
        let least = r.signed()?;
        let bits = cut(d, r.at, parts)?;
        r.at += parts;
        for b in bits {
            if out.len() >= all {
                break;
            }
            let b = *b as u32;
            if b > 64 {
                return None;
            }
            let part = cut(d, r.at, each * b as usize / 8)?;
            r.at += part.len();
            for i in 0..each.min(all - out.len()) {
                now = now.wrapping_add(least).wrapping_add(bit_number(part, i * b as usize, b)? as i64);
                out.push(now);
            }
        }
    }
    out.truncate(n);
    Some((out, r.at))
}

fn snappy(d: &[u8], size: usize) -> Option<Vec<u8>> {
    let mut r = Reader { d, at: 0, left: 0 };
    if r.number()? as usize != size {
        return None;
    }
    let mut out = Vec::with_capacity(size.min(1 << 24));
    while out.len() < size {
        let t = r.byte()? as usize;
        let little =
            |r: &mut Reader, n: usize| (0..n).try_fold(0usize, |v, i| Some(v | (r.byte()? as usize) << (8 * i)));
        let (back, n) = match t & 3 {
            0 => {
                let n = match t >> 2 {
                    n @ 0..60 => n,
                    n => little(&mut r, n - 59)?,
                } + 1;
                out.extend(cut(d, r.at, n)?);
                r.at += n;
                continue;
            }
            1 => ((t >> 5) << 8 | r.byte()? as usize, (t >> 2 & 7) + 4),
            2 => (little(&mut r, 2)?, (t >> 2) + 1),
            _ => (little(&mut r, 4)?, (t >> 2) + 1),
        };
        again(&mut out, back, n)?;
    }
    (out.len() == size).then_some(out)
}

/// What was there a while ago comes once more. It can run into itself.
fn again(out: &mut Vec<u8>, back: usize, n: usize) -> Option<()> {
    let from = out.len().checked_sub(back).filter(|_| back > 0)?;
    for i in from..from + n {
        out.push(out[i]);
    }
    Some(())
}

fn lz4(d: &[u8], size: usize) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(size.min(1 << 24));
    let mut at = 0;
    while at < d.len() && out.len() <= size {
        let t = d[at] as usize;
        at += 1;
        let more = |at: &mut usize, n: usize| {
            let mut n = n;
            if n == 15 {
                loop {
                    let b = *d.get(*at)?;
                    *at += 1;
                    n += b as usize;
                    if b < 255 {
                        break;
                    }
                }
            }
            Some(n)
        };
        let n = more(&mut at, t >> 4)?;
        out.extend(cut(d, at, n)?);
        at += n;
        if at >= d.len() {
            break;
        }
        let back = le16(d, at)? as usize;
        at += 2;
        let n = more(&mut at, t & 15)? + 4;
        if n > size {
            return None;
        }
        again(&mut out, back, n)?;
    }
    (out.len() == size).then_some(out)
}

fn unpack(d: &[u8], how: i64, size: usize) -> Option<Vec<u8>> {
    use std::io::Read;
    let read = |r: &mut dyn Read| {
        let mut out = vec![];
        r.take(size as u64 + 1).read_to_end(&mut out).ok()?;
        (out.len() == size).then_some(out)
    };
    match how {
        0 => Some(d.to_vec()),
        1 => snappy(d, size),
        2 => read(&mut flate2::read::MultiGzDecoder::new(d)),
        6 => read(&mut ruzstd::decoding::StreamingDecoder::new(d).ok()?),
        7 => lz4(d, size),
        _ => None,
    }
}

// ------------------------------------------------------------ the table

/// The pages of one column in one group of rows.
struct Chunk {
    how: i64,
    from: u64,
    to: u64,
}

/// A page: which row of the group it begins with, where its beginning is, and where what is in it.
#[derive(Clone)]
struct Page {
    row: usize,
    head: Arc<Thing>,
    at: u64,
}

struct Known {
    pages: Vec<Page>,
    words: Option<Arc<Vec<String>>>,
}

/// Which group, column and page.
type Place = (usize, usize, usize);

struct Table {
    from: Source,
    columns: Vec<Column>,
    /// The first row of each group, and its columns.
    groups: Vec<(usize, Vec<Option<Chunk>>)>,
    many: usize,
    #[allow(clippy::type_complexity)]
    known: Mutex<HashMap<(usize, usize), Option<Arc<Known>>>>,
    #[allow(clippy::type_complexity)]
    /// Pages that were read, with a number for when they were used last.
    kept: Mutex<(u64, HashMap<Place, (u64, Arc<Vec<String>>)>)>,
}

fn collect(
    all: &[Thing],
    at: &mut usize,
    path: &str,
    levels: (u32, u32),
    deep: u8,
    out: &mut Vec<Column>,
) -> Option<()> {
    let e = all.get(*at)?;
    *at += 1;
    let name = e.words(4)?;
    let levels = match e.number(3) {
        Some(1) => (levels.0 + 1, levels.1),
        Some(2) => (levels.0 + 1, levels.1 + 1),
        _ => levels,
    };
    // How a list is written has boxes with names that say nothing.
    let dull = matches!(name.as_str(), "list" | "element" | "item" | "array" | "bag" | "key_value");
    let path = match (path.is_empty(), dull) {
        (true, _) => name,
        (_, true) => path.to_string(),
        _ => format!("{path}.{name}"),
    };
    match e.size(5).filter(|n| *n > 0) {
        Some(n) if deep < 30 => {
            for _ in 0..n {
                collect(all, at, &path, levels, deep + 1, out)?;
            }
        }
        Some(_) => return None,
        None => {
            out.push(Column { name: path, kind: e.number(1)?, long: e.size(2).unwrap_or(0), means: meaning(e), levels })
        }
    }
    Some(())
}

impl Table {
    fn new(from: Source) -> Option<Table> {
        let n = from.len();
        let end = from.get(n.checked_sub(8)?, 8).filter(|e| e.ends_with(b"PAR1"))?;
        let long = le32(&end, 0)? as usize;
        let d = from.get(n.checked_sub(8 + long as u64)?, long).filter(|_| long < MOST_ABOUT)?;
        let about = Reader { d: &d, at: 0, left: 5_000_000 }.thing(12, 0)?;
        let schema = about.list(2);
        let mut columns = vec![];
        let mut at = 1;
        for _ in 0..schema.first()?.size(5)? {
            collect(schema, &mut at, "", (0, 0), 0, &mut columns)?;
        }
        columns.truncate(MOST_COLUMNS);
        let (mut groups, mut many) = (vec![], 0usize);
        for g in about.list(4) {
            let chunk = |c: &Thing| {
                let m = c.get(3)?;
                let data = m.number(9)?;
                let from = m.number(11).filter(|d| *d > 0 && *d < data).unwrap_or(data);
                Some(Chunk {
                    how: m.number(4)?,
                    from: from.try_into().ok()?,
                    to: (from.checked_add(m.number(7)?)?).try_into().ok()?,
                })
            };
            groups.push((many, g.list(1).iter().take(columns.len()).map(chunk).collect()));
            many = many.checked_add(g.size(3)?)?;
        }
        (!columns.is_empty() && many < 1 << 40).then(|| Table {
            from,
            columns,
            groups,
            many,
            known: Default::default(),
            kept: Default::default(),
        })
    }

    /// Reads the beginnings of all pages of a column in a group.
    fn known(&self, group: usize, column: usize) -> Option<Arc<Known>> {
        if let Some(k) = self.known.lock().ok()?.get(&(group, column)) {
            return k.clone();
        }
        let look = || {
            let c = self.groups[group].1.get(column)?.as_ref()?;
            let (mut at, mut row) = (c.from, 0);
            let (mut pages, mut words) = (vec![], None);
            while at < c.to && pages.len() < 100_000 {
                let d = self.from.some(at, 4096);
                let mut r = Reader { d: &d, at: 0, left: 10_000 };
                let mut head = r.thing(12, 0);
                // The smallest and the largest value stand there too, and they can be long.
                let big;
                if head.is_none() {
                    big = self.from.some(at, 4 << 20);
                    r = Reader { d: &big, at: 0, left: 10_000 };
                    head = r.thing(12, 0);
                }
                let head = head?;
                let body = at + r.at as u64;
                at = body.checked_add(head.size(3)? as u64)?;
                match head.number(1)? {
                    2 => {
                        let n = head.get(7)?.size(1).filter(|n| *n <= MOST_VALUES)?;
                        let d = self.from.get(body, head.size(3).filter(|n| *n <= MOST_PAGE)?)?;
                        let d = unpack(&d, c.how, head.size(2).filter(|n| *n <= MOST_PAGE)?)?;
                        words = Some(Arc::new(self.columns[column].plain(&d, n)?));
                    }
                    0 | 3 => {
                        let v2 = head.get(8);
                        let n = v2.or(head.get(5))?.size(1)?;
                        let rows = v2.and_then(|h| h.size(3)).unwrap_or(n);
                        pages.push(Page { row, head: Arc::new(head), at: body });
                        row = row.checked_add(rows)?;
                    }
                    _ => {}
                }
            }
            Some(Arc::new(Known { pages, words }))
        };
        let k = look();
        self.known.lock().ok()?.insert((group, column), k.clone());
        k
    }

    fn page(&self, group: usize, column: usize, k: &Known, page: usize) -> Option<Arc<Vec<String>>> {
        let name = (group, column, page);
        {
            let mut kept = self.kept.lock().ok()?;
            kept.0 += 1;
            let now = kept.0;
            if let Some(p) = kept.1.get_mut(&name) {
                p.0 = now;
                return Some(p.1.clone());
            }
        }
        let c = self.groups[group].1.get(column)?.as_ref()?;
        let made = Arc::new(self.decode(&self.columns[column], c, k, k.pages.get(page)?).unwrap_or_default());
        let mut kept = self.kept.lock().ok()?;
        let now = kept.0;
        kept.1.insert(name, (now, made.clone()));
        // Enough for two places in the table with all columns.
        let most = (self.columns.len() * 3).max(60);
        if kept.1.len() > most {
            let mut times: Vec<u64> = kept.1.values().map(|v| v.0).collect();
            times.sort();
            let old = times[times.len() / 2];
            kept.1.retain(|_, v| v.0 > old);
        }
        Some(made)
    }

    fn decode(&self, c: &Column, chunk: &Chunk, k: &Known, p: &Page) -> Option<Vec<String>> {
        let small = |n: &usize| *n <= MOST_PAGE;
        let (packed, size) = (p.head.size(3).filter(small)?, p.head.size(2).filter(small)?);
        let mut d = self.from.get(p.at, packed)?;
        let bits = |most: u32| 32 - most.leading_zeros();
        let (missing_most, again_most) = c.levels;
        let (n, how, again, missing);
        if let Some(h) = p.head.get(8) {
            (n, how) = (h.size(1).filter(|n| *n <= MOST_VALUES)?, h.number(4)?);
            let (m, a) = (h.size(5)?, h.size(6)?);
            again = if again_most > 0 { Some(levels(cut(&d, 0, a)?, bits(again_most), n)?) } else { None };
            missing = if missing_most > 0 { Some(levels(cut(&d, a, m)?, bits(missing_most), n)?) } else { None };
            let head = a.checked_add(m)?;
            let rest = d.get(head..)?;
            d = if h.number(7) == Some(0) {
                rest.to_vec()
            } else if rest.is_empty() {
                vec![]
            } else {
                unpack(rest, chunk.how, size.checked_sub(head)?)?
            };
        } else {
            let h = p.head.get(5)?;
            (n, how) = (h.size(1).filter(|n| *n <= MOST_VALUES)?, h.number(2)?);
            d = unpack(&d, chunk.how, size)?;
            let mut at = 0;
            let mut read = |most: u32| {
                if most == 0 {
                    return Some(None);
                }
                let long = le32(&d, at)? as usize;
                let l = levels(cut(&d, at + 4, long)?, bits(most), n)?;
                at += 4 + long;
                Some(Some(l))
            };
            again = read(again_most)?;
            missing = read(missing_most)?;
            d.drain(..at);
        }
        let there = missing.as_ref().map_or(n, |m| m.iter().filter(|v| **v == missing_most).count());
        let mut values = c.values(&d, there, how, &k.words)?.into_iter();
        let one = |i: usize, values: &mut std::vec::IntoIter<String>| {
            let is = missing.as_ref().is_none_or(|m| m[i] == missing_most);
            if is { values.next() } else { None }
        };
        let Some(again) = again else {
            return Some((0..n).map(|i| one(i, &mut values).unwrap_or_default()).collect());
        };
        // Several values belong to one row.
        let mut rows: Vec<Vec<String>> = vec![];
        for (i, a) in again.iter().enumerate() {
            if *a == 0 || rows.is_empty() {
                rows.push(vec![]);
            }
            rows.last_mut().unwrap().extend(one(i, &mut values));
        }
        Some(rows.into_iter().map(|r| r.join(", ")).collect())
    }

    fn cell(&self, group: usize, column: usize, row: usize) -> Option<String> {
        let k = self.known(group, column)?;
        if self.columns[column].levels.1 > 0 && k.pages.iter().any(|p| p.head.get(8).is_none()) {
            // Nobody wrote down how many rows each of these pages has.
            let mut left = row;
            for i in 0..k.pages.len() {
                let p = self.page(group, column, &k, i)?;
                if left < p.len() {
                    return p.get(left).cloned();
                }
                left -= p.len();
            }
            return None;
        }
        let i = k.pages.partition_point(|p| p.row <= row).checked_sub(1)?;
        self.page(group, column, &k, i)?.get(row - k.pages[i].row).cloned()
    }
}

impl Far for Table {
    fn height(&self) -> usize {
        self.many + 1
    }

    fn width(&self) -> usize {
        self.columns.len()
    }

    fn row(&self, i: usize) -> Vec<String> {
        let Some(i) = i.checked_sub(1) else { return self.columns.iter().map(|c| c.name.clone()).collect() };
        let Some(g) = self.groups.partition_point(|g| g.0 <= i).checked_sub(1) else { return vec![] };
        let row = i - self.groups[g].0;
        (0..self.columns.len()).into_par_iter().map(|c| self.cell(g, c, row).unwrap_or_default()).collect()
    }

    fn is_number(&self, i: usize, c: usize) -> bool {
        i > 0 && self.columns.get(c).is_some_and(|c| c.is_number())
    }

    fn cell(&self, i: usize, c: usize) -> String {
        let Some(row) = i.checked_sub(1).filter(|_| c < self.columns.len()) else {
            return self.row(i).into_iter().nth(c).unwrap_or_default();
        };
        let Some(g) = self.groups.partition_point(|g| g.0 <= row).checked_sub(1) else { return String::new() };
        Table::cell(self, g, c, row - self.groups[g].0).unwrap_or_default()
    }
}

pub fn read(path: &Path) -> Result<Vec<(String, Sheet)>, String> {
    let t = Table::new(Source::open(path)?).ok_or(DAMAGED)?;
    // One with a way of packing that is not known here would only show empty cells.
    if t.groups.iter().flat_map(|g| g.1.iter().flatten()).any(|c| !matches!(c.how, 0 | 1 | 2 | 6 | 7)) {
        return Err("It is packed in a way that OddViewer does not know.".into());
    }
    // The first page is ready before the window asks for it.
    t.row(1);
    Ok(vec![(String::new(), Sheet::Far(Box::new(t)))])
}

#[cfg(test)]
mod tests {
    use super::super::tests::abuse;
    use super::*;

    const SAMPLE: &[u8] = include_bytes!("samples/small.parquet");

    #[test]
    fn a_table_in_columns() {
        let t = Table::new(Source::Memory(SAMPLE.to_vec())).unwrap();
        assert_eq!(t.row(0), ["id", "name", "price", "day", "at", "tags"]);
        assert_eq!(t.height(), 301);
        assert_eq!(t.row(1), ["0", "name 0", "0", "1970-01-01", "2024-02-29 12:00:00", ""]);
        for i in 0..t.height() {
            let row = t.row(i);
            (0..8).for_each(|c| assert_eq!(Far::cell(&t, i, c), row.get(c).cloned().unwrap_or_default()));
        }
        assert_eq!(t.row(4), ["3", "", "0.75", "1970-01-04", "2024-02-29 12:00:03", "t0, t1, t2"]);
        assert_eq!(t.row(300)[..3], ["299", "name 299", "74.75"]);
        assert!(t.is_number(1, 0) && !t.is_number(1, 1));
        abuse(SAMPLE, |b| {
            if let Some(t) = Table::new(Source::Memory(b)) {
                [0, 1, 150, 300].iter().for_each(|i| drop(t.row(*i)));
            }
        });
    }

    #[test]
    fn ways_of_packing() {
        assert_eq!(snappy(b"\x0a\x08abc\x19\x03", 10), None);
        assert_eq!(snappy(b"\x0a\x08abc\x0d\x03", 10).unwrap(), b"abcabcabca");
        assert_eq!(lz4(b"\x32abc\x03\0\x10z", 10).unwrap(), b"abcabcabcz");
        // The samples of the description of the format.
        assert_eq!(levels(&[3, 0x88, 0xc6, 0xfa], 3, 8).unwrap(), [0, 1, 2, 3, 4, 5, 6, 7]);
        assert_eq!(steps(&[0x80, 1, 4, 5, 2, 2, 0, 0, 0, 0], 5).unwrap().0, [1, 2, 3, 4, 5]);
        for n in 0..200usize {
            let d: Vec<u8> = (0..40).map(|i| (i * n * 7 + n) as u8).collect();
            let _ = (snappy(&d, 1000), lz4(&d, 1000), levels(&d, n as u32 % 40, 1000), steps(&d, 100));
        }
    }

    #[test]
    fn days_and_numbers() {
        assert_eq!([day(0), day(19782), day(-1)], ["1970-01-01", "2024-02-29", "1969-12-31"]);
        assert_eq!([point("5".into(), 2), point("-1234".into(), 2)], ["0.05", "-12.34"]);
        assert_eq!(clock(3_661_500, 1000), "01:01:01.5");
    }
}
