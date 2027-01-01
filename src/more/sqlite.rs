//! Databases of SQLite: each table is a sheet. Only the pages with the rows on the screen are read, so a large one
//! opens at once, and nothing is ever written.

use super::*;
use crate::table::{Far, Sheet};
use std::borrow::Cow;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, OnceLock};

pub const SIGN: &[u8] = b"SQLite format 3\0";

/// Counting more pages than this for one table would take too long.
const MOST_PAGES: usize = 200_000;
/// A cell can hold a whole file. Nobody reads more of it than this.
const MOST_BYTES: usize = 256 << 10;

struct Base {
    from: Source,
    /// What was changed last and is not in the file itself yet, and where each page lies in it.
    late: Option<(Source, HashMap<u32, u64>)>,
    page: usize,
    usable: usize,
    letters: u32,
    kept: Mutex<VecDeque<(u32, Arc<Vec<u8>>)>>,
}

/// A part of the file that was read together.
#[derive(Default)]
struct Near {
    at: u64,
    data: Vec<u8>,
    last: u32,
    /// So many pages came one after the other.
    run: u32,
}

const AHEAD: usize = 256 << 10;

/// Rows that follow each other: in which page, from which cell on, and which number the first has.
struct Stretch {
    page: u32,
    cell: u32,
    first: usize,
}

type Cell = (String, bool);

fn varint(d: &[u8], at: &mut usize) -> Option<i64> {
    let mut v = 0u64;
    for i in 0..9 {
        let b = *d.get(*at)?;
        *at += 1;
        if i == 8 {
            return Some((v << 8 | b as u64) as i64);
        }
        v = v << 7 | (b & 0x7f) as u64;
        if b < 0x80 {
            break;
        }
    }
    Some(v as i64)
}

impl Base {
    fn open(path: &Path) -> Result<Base, String> {
        let from = Source::open(path)?;
        let mut beside = path.as_os_str().to_owned();
        beside.push("-wal");
        let late = Source::open(Path::new(&beside)).ok();
        Base::new(from, late).ok_or_else(|| DAMAGED.to_string())
    }

    fn new(from: Source, late: Option<Source>) -> Option<Base> {
        let h = from.get(0, 100)?;
        let page = match be16(&h, 16)? {
            1 => 65536,
            n => n as usize,
        };
        if !h.starts_with(SIGN) || !page.is_power_of_two() || page < 512 {
            return None;
        }
        let late = late.and_then(|l| newest(l, page));
        let usable = page - h[20] as usize;
        let mut b = Base { from, late, page, usable, letters: 1, kept: Default::default() };
        // The words can be written in three ways.
        b.letters = be32(&b.read(1)?, 56)?;
        (usable >= 480).then_some(b)
    }

    fn place(&self, n: u32) -> Option<(&Source, u64)> {
        if let Some((s, all)) = &self.late
            && let Some(at) = all.get(&n)
        {
            return Some((s, *at));
        }
        Some((&self.from, (n as u64).checked_sub(1)? * self.page as u64))
    }

    fn read(&self, n: u32) -> Option<Arc<Vec<u8>>> {
        let find = |kept: &mut VecDeque<(u32, Arc<Vec<u8>>)>| {
            let i = kept.iter().position(|k| k.0 == n)?;
            if i > 0 {
                let k = kept.remove(i)?;
                kept.push_front(k);
            }
            Some(kept[0].1.clone())
        };
        if let Some(d) = find(&mut *self.kept.lock().ok()?) {
            return Some(d);
        }
        // Nobody else has to wait while it is read.
        let (s, at) = self.place(n)?;
        let d = Arc::new(s.get(at, self.page)?);
        let mut kept = self.kept.lock().ok()?;
        if let Some(d) = find(&mut kept) {
            return Some(d);
        }
        kept.push_front((n, d.clone()));
        kept.truncate(64);
        Some(d)
    }

    /// The first bytes of a page: its kind, how many cells it has, and the last page below it.
    /// Most pages lie in a row, so what follows is read with it.
    fn head(&self, n: u32, near: &mut Near) -> Option<(u8, u32, u32)> {
        let (s, at) = self.place(n)?;
        let at = at + if n == 1 { 100 } else { 0 };
        near.run = if near.last.checked_add(1) == Some(n) { near.run + 1 } else { 0 };
        near.last = n;
        let here = |near: &Near| -> Option<[u8; 12]> {
            cut(&near.data, usize::try_from(at.checked_sub(near.at)?).ok()?, 12)?.try_into().ok()
        };
        let main = std::ptr::eq(s, &self.from) && matches!(s, Source::File(..));
        let mut h = if main { here(near) } else { None };
        if h.is_none() && main && near.run > 3 {
            (near.at, near.data) = (at, s.some(at, AHEAD));
            h = here(near);
        }
        let h = match h {
            Some(h) => h.to_vec(),
            None => s.get(at, 12)?,
        };
        Some((h[0], be16(&h, 3)? as u32, be32(&h, 8)?))
    }

    /// Where a cell begins in its page.
    fn cell(&self, d: &[u8], page: u32, i: u32) -> Option<usize> {
        let at = if page == 1 { 100 } else { 0 };
        let long = if d[at] < 8 { 12 } else { 8 };
        be16(d, at + long + i as usize * 2).map(|c| c as usize)
    }

    /// Goes through the tree in the order of the rows. Says how many there are, and whether that is all of them.
    fn walk(&self, root: u32) -> (Vec<Stretch>, usize, bool) {
        let (mut out, mut many, mut pages) = (vec![], 0usize, 0);
        // A page, or one row between two pages.
        let mut open = vec![(root, None::<u32>, 0u8)];
        let mut near = Near::default();
        while let Some((page, cell, deep)) = open.pop() {
            if let Some(cell) = cell {
                out.push(Stretch { page, cell, first: many });
                many += 1;
                continue;
            }
            pages += 1;
            if pages > MOST_PAGES || deep > 30 {
                return (out, many, false);
            }
            let Some((kind, n, last)) = self.head(page, &mut near) else { continue };
            let n = n.min(self.page as u32 / 2);
            match kind {
                10 | 13 if n > 0 => {
                    out.push(Stretch { page, cell: 0, first: many });
                    many += n as usize;
                }
                2 | 5 => {
                    let Some(d) = self.read(page) else { continue };
                    open.push((last, None, deep + 1));
                    for i in (0..n).rev() {
                        if kind == 2 {
                            open.push((page, Some(i), deep));
                        }
                        if let Some(p) = self.cell(&d, page, i).and_then(|c| be32(&d, c)) {
                            open.push((p, None, deep + 1));
                        }
                    }
                }
                _ => {}
            }
        }
        (out, many, true)
    }

    /// The number of a row and what is in it.
    fn row(&self, page: u32, i: u32) -> Option<(i64, Vec<Cell>)> {
        self.part_of_row(page, i, None)
    }

    /// With `only`, all cells but this one are left empty.
    fn part_of_row(&self, page: u32, i: u32, only: Option<usize>) -> Option<(i64, Vec<Cell>)> {
        let d = self.read(page)?;
        let kind = d[if page == 1 { 100 } else { 0 }];
        let mut at = self.cell(&d, page, i)?;
        if kind == 2 {
            at += 4;
        }
        let whole = usize::try_from(varint(&d, &mut at)?).ok()?;
        let id = if kind == 13 { varint(&d, &mut at)? } else { 0 };
        // What does not fit into the page goes on in others.
        let u = self.usable;
        let (most, least) = (if kind == 13 { u - 35 } else { (u - 12) * 64 / 255 - 23 }, (u - 12) * 32 / 255 - 23);
        let here = if whole <= most {
            whole
        } else {
            let k = least + (whole - least) % (u - 4);
            if k <= most { k } else { least }
        };
        let mut data = Cow::Borrowed(cut(&d, at, here)?);
        if whole > here {
            let data = data.to_mut();
            let mut next = be32(&d, at + here)?;
            while next != 0 && data.len() < whole.min(MOST_BYTES) {
                let p = self.read(next)?;
                data.extend(&p[4..u.min(4 + whole - data.len())]);
                next = be32(&p, 0)?;
            }
        }
        Some((id, self.cells(&data, only)))
    }

    fn cells(&self, d: &[u8], only: Option<usize>) -> Vec<Cell> {
        let mut out = vec![];
        let mut at = 0;
        let Some(end) = varint(d, &mut at).and_then(|n| usize::try_from(n).ok()) else { return out };
        let mut body = end;
        while at < end && out.len() < 2000 {
            let Some(kind) = varint(d, &mut at).and_then(|k| usize::try_from(k).ok()) else { break };
            let n = match kind {
                0..=4 => kind,
                5 => 6,
                6 | 7 => 8,
                8..=11 => 0,
                n => (n - 12) / 2,
            };
            let part = d.get(body.min(d.len())..body.saturating_add(n).min(d.len())).unwrap_or_default();
            body = body.saturating_add(n);
            if only.is_some_and(|o| o != out.len()) {
                out.push(Cell::default());
                continue;
            }
            out.push(match kind {
                0 | 10 | 11 => (String::new(), false),
                1..=6 => {
                    let first = if part.first().is_some_and(|b| b & 0x80 != 0) { -1i64 } else { 0 };
                    (part.iter().fold(first, |v, b| v << 8 | *b as i64).to_string(), true)
                }
                7 => (real(part.try_into().map(f64::from_be_bytes).unwrap_or(0.0)), true),
                8 | 9 => ((kind - 8).to_string(), true),
                _ if kind % 2 == 1 => {
                    let mut t = match self.letters {
                        2 => encoding_rs::UTF_16LE.decode_without_bom_handling(part).0.into_owned(),
                        3 => encoding_rs::UTF_16BE.decode_without_bom_handling(part).0.into_owned(),
                        _ => String::from_utf8_lossy(part).into_owned(),
                    };
                    if part.len() < n {
                        t.push('\u{2026}');
                    }
                    (t, false)
                }
                _ => {
                    let what = if part.starts_with(b"\x89PNG") || part.starts_with(b"\xff\xd8\xff") {
                        "picture"
                    } else {
                        "data"
                    };
                    (format!("({what}, {})", crate::files::size_words(n as u64)), false)
                }
            });
        }
        out
    }
}

/// The pages beside the file that a program wrote last. Only what was written to its end counts.
fn newest(s: Source, page: usize) -> Option<(Source, HashMap<u32, u64>)> {
    let h = s.get(0, 32)?;
    if be32(&h, 0)? & !1 != 0x377f_0682 || be32(&h, 8)? as usize != page {
        return None;
    }
    let (mut all, mut some) = (HashMap::new(), vec![]);
    let mut at = 32;
    while let Some(f) = s.get(at, 24).filter(|f| f[8..16] == h[16..24]) {
        some.push((be32(&f, 0)?, at + 24));
        if be32(&f, 4)? != 0 {
            all.extend(some.drain(..));
        }
        at += 24 + page as u64;
        if at > 4 << 30 {
            break;
        }
    }
    (!all.is_empty()).then_some((s, all))
}

struct Rows {
    base: Arc<Base>,
    root: u32,
    names: Vec<String>,
    /// For each column where it stands in the row as it is stored. Nothing for the number of the row itself.
    from: Vec<Option<usize>>,
    /// The third says whether these are all rows.
    parts: OnceLock<(Vec<Stretch>, usize, bool)>,
    kept: Mutex<HashMap<usize, Arc<Vec<Cell>>>>,
}

impl Rows {
    fn parts(&self) -> &(Vec<Stretch>, usize, bool) {
        self.parts.get_or_init(|| self.base.walk(self.root))
    }

    /// What the last row says when there are more than were counted.
    fn more(&self) -> String {
        format!("There are more rows. These are the first {}.", crate::files::number_words(self.parts().1 as u64))
    }

    /// The number of a row and its cells in the order they are stored in. `i` begins at one.
    fn stored(&self, i: usize, only: Option<usize>) -> (i64, Vec<Cell>) {
        let parts = &self.parts().0;
        let row = parts.partition_point(|p| p.first < i).checked_sub(1).and_then(|n| {
            let p = &parts[n];
            self.base.part_of_row(p.page, p.cell + (i - 1 - p.first) as u32, only)
        });
        row.unwrap_or_default()
    }

    fn cells(&self, i: usize) -> Arc<Vec<Cell>> {
        if i == 0 {
            return Arc::new(self.names.iter().map(|n| (n.clone(), false)).collect());
        }
        if let Some(r) = self.kept.lock().unwrap().get(&i) {
            return r.clone();
        }
        if i > self.parts().1 {
            return Arc::new(vec![(self.more(), false)]);
        }
        let (id, mut stored) = self.stored(i, None);
        let cells = self.from.iter().map(|f| match f {
            Some(f) => stored.get_mut(*f).map(std::mem::take).unwrap_or_default(),
            None => (id.to_string(), true),
        });
        let r = Arc::new(cells.collect::<Vec<_>>());
        let mut kept = self.kept.lock().unwrap();
        if kept.len() > 1000 {
            kept.clear();
        }
        kept.insert(i, r.clone());
        r
    }
}

impl Far for Rows {
    fn height(&self) -> usize {
        // The last row says that there would be more.
        let (_, many, all) = self.parts();
        many + 1 + !all as usize
    }

    fn width(&self) -> usize {
        self.names.len()
    }

    fn row(&self, i: usize) -> Vec<String> {
        self.cells(i).iter().map(|c| c.0.clone()).collect()
    }

    fn is_number(&self, i: usize, c: usize) -> bool {
        self.cells(i).get(c).is_some_and(|c| c.1)
    }

    fn cell(&self, i: usize, c: usize) -> String {
        if i == 0 || i > self.parts().1 {
            return self.row(i).into_iter().nth(c).unwrap_or_default();
        }
        match self.from.get(c) {
            Some(Some(f)) => self.stored(i, Some(*f)).1.into_iter().nth(*f).unwrap_or_default().0,
            Some(None) => self.stored(i, Some(usize::MAX)).0.to_string(),
            None => String::new(),
        }
    }

    fn once(&self, i: usize) -> Vec<String> {
        if i == 0 || i > self.parts().1 {
            return self.row(i);
        }
        let (id, mut stored) = self.stored(i, None);
        let cell = |f: &Option<usize>| match f {
            Some(f) => stored.get_mut(*f).map(|c| std::mem::take(&mut c.0)).unwrap_or_default(),
            None => id.to_string(),
        };
        self.from.iter().map(cell).collect()
    }

    fn apart(&self) -> bool {
        true
    }
}

/// The words of a sentence in SQL. What was in quotes keeps a mark, so that a column can be called "check".
fn tokens(s: &str) -> Vec<(String, bool)> {
    let mut out = vec![];
    let mut all = s.chars().peekable();
    while let Some(c) = all.next() {
        match c {
            '-' if all.peek() == Some(&'-') => drop(all.by_ref().find(|c| *c == '\n')),
            '/' if all.peek() == Some(&'*') => {
                let mut last = ' ';
                for c in all.by_ref().skip(1) {
                    if last == '*' && c == '/' {
                        break;
                    }
                    last = c;
                }
            }
            '"' | '\'' | '`' | '[' => {
                let end = if c == '[' { ']' } else { c };
                let mut t = String::new();
                while let Some(c) = all.next() {
                    if c == end {
                        if end != ']' && all.peek() == Some(&end) {
                            all.next();
                        } else {
                            break;
                        }
                    }
                    t.push(c);
                }
                out.push((t, true));
            }
            '(' | ')' | ',' => out.push((c.to_string(), false)),
            c if c.is_whitespace() => {}
            c => {
                let mut t = c.to_string();
                while let Some(c) = all.next_if(|c| !c.is_whitespace() && !"(),\"'`[".contains(*c)) {
                    t.push(c);
                }
                out.push((t, false));
            }
        }
    }
    out
}

/// What the columns are called, and where each stands in a row.
fn columns(sql: &str) -> (Vec<String>, Vec<Option<usize>>) {
    let all = tokens(sql);
    let is = |t: &(String, bool), w: &str| !t.1 && t.0.eq_ignore_ascii_case(w);
    let from = all.iter().position(|t| is(t, "(")).map_or(all.len(), |i| i + 1);
    let (mut parts, mut deep, mut now) = (vec![], 1, vec![]);
    let mut end = all.len();
    for (i, t) in all.iter().enumerate().skip(from) {
        if is(t, "(") {
            deep += 1;
        } else if is(t, ")") {
            deep -= 1;
        }
        if deep == 0 || (deep == 1 && is(t, ",")) {
            parts.push(std::mem::take(&mut now));
            if deep == 0 {
                end = i;
                break;
            }
        } else {
            now.push(t);
        }
    }
    let apart = all[end.min(all.len())..].windows(2).any(|w| is(&w[0], "without") && is(&w[1], "rowid"));
    let (mut names, mut keys, mut own) = (vec![], vec![], None);
    for p in &parts {
        let Some(first) = p.first() else { continue };
        let has = |a: &str, b: &str| p.windows(2).any(|w| is(w[0], a) && is(w[1], b));
        if ["constraint", "primary", "unique", "check", "foreign"].iter().any(|w| is(first, w)) {
            if has("primary", "key") {
                let inside = p.iter().skip_while(|t| !is(t, "(")).skip(1).take_while(|t| !is(t, ")"));
                let mut fresh = true;
                for t in inside {
                    if is(t, ",") {
                        fresh = true;
                    } else if std::mem::replace(&mut fresh, false) {
                        keys.push(t.0.to_lowercase());
                    }
                }
            }
            continue;
        }
        // Made from others each time it is read, and not stored.
        if has("as", "(") && !p.iter().any(|t| is(t, "stored")) {
            continue;
        }
        let whole =
            p.get(1).is_some_and(|t| t.0.eq_ignore_ascii_case("integer")) && p.get(2).is_none_or(|t| !is(t, "("));
        if has("primary", "key") {
            keys.push(first.0.to_lowercase());
            if p.iter().any(|t| is(t, "desc")) {
                keys.push(String::new());
            }
        }
        names.push((first.0.clone(), whole));
    }
    if !apart && keys.len() == 1 {
        own = names.iter().position(|n| n.1 && n.0.to_lowercase() == keys[0]);
    }
    let mut order: Vec<Option<usize>> = (0..names.len()).map(|i| (Some(i) != own).then_some(i)).collect();
    if apart {
        // Those that find the row are stored first.
        let place = |n: &str| keys.iter().position(|k| *k == n.to_lowercase());
        let mut stored: Vec<usize> = (0..names.len()).collect();
        stored.sort_by_key(|i| place(&names[*i].0).unwrap_or(usize::MAX));
        stored.iter().enumerate().for_each(|(at, i)| order[*i] = Some(at));
    }
    (names.into_iter().map(|n| n.0).collect(), order)
}

pub fn read(path: &Path) -> Result<Vec<(String, Sheet)>, String> {
    sheets(Arc::new(Base::open(path)?))
}

fn sheets(base: Arc<Base>) -> Result<Vec<(String, Sheet)>, String> {
    let mut out = vec![];
    // The first tree is the list of all tables.
    let (parts, many, _) = base.walk(1);
    for p in &parts {
        let end = parts.iter().find(|q| q.first > p.first).map_or(many, |q| q.first);
        for i in 0..(end - p.first) as u32 {
            let Some((_, r)) = base.row(p.page, p.cell + i) else { continue };
            let [kind, name, _, root, sql, ..] = &r[..] else { continue };
            let Ok(root) = root.0.parse::<u32>() else { continue };
            if kind.0 != "table" || root == 0 || name.0.starts_with("sqlite_") || out.len() >= 1000 {
                continue;
            }
            let (names, from) = columns(&sql.0);
            let rows = Rows { base: base.clone(), root, names, from, parts: OnceLock::new(), kept: Default::default() };
            out.push((name.0.clone(), Sheet::Far(Box::new(rows))));
        }
    }
    if out.is_empty() { Err("There is no table in it.".into()) } else { Ok(out) }
}

#[cfg(test)]
pub mod tests {
    use super::super::tests::abuse;
    use super::*;

    const SAMPLE: &[u8] = include_bytes!("samples/small.sqlite");

    fn all(d: Vec<u8>, late: Option<Vec<u8>>) -> Result<Vec<(String, Sheet)>, String> {
        let b = Base::new(Source::Memory(d), late.map(Source::Memory)).ok_or("no base")?;
        sheets(Arc::new(b))
    }

    /// A table with words of all kinds.
    pub fn sample() -> Sheet {
        all(SAMPLE.to_vec(), None).unwrap().swap_remove(0).1
    }

    #[test]
    fn a_database() {
        let t = all(SAMPLE.to_vec(), None).unwrap();
        assert_eq!(t.iter().map(|t| t.0.as_str()).collect::<Vec<_>>(), ["people", "words", "none"]);
        let s = &t[0].1;
        assert_eq!((s.height(), s.width()), (62, 5));
        assert_eq!(s.row(0), ["id", "full name", "height", "photo", "big"]);
        assert_eq!(s.row(3), ["6", "Name 3 \u{e9}", "0.75", "(data, 3 bytes)", "-3000"]);
        assert_eq!(s.row(4)[2..4], ["1", ""]);
        assert_eq!(s.row(61)[1], "long ".repeat(300));
        assert!(s.is_number(3, 0) == Some(true) && s.is_number(3, 1) == Some(false));
        // Without numbers for its rows, in the order of its words.
        let w = &t[1].1;
        assert_eq!(w.height(), 81);
        for i in [1usize, 40, 80] {
            assert_eq!(w.row(i), [(i - 1).to_string(), format!("word{:03}", i - 1), ((i - 1) * (i - 1)).to_string()]);
        }
        assert_eq!(t[2].1.height(), 1);
    }

    #[test]
    fn damaged_databases() {
        let look = |b: Vec<u8>, late: Option<Vec<u8>>| {
            for (_, s) in all(b, late).unwrap_or_default() {
                (0..s.height().min(100)).for_each(|i| drop((s.row(i), s.is_number(i, 0))));
            }
        };
        abuse(SAMPLE, |b| look(b, None));
        // What was written last lies beside it: here the first page again.
        let mut late = 0x377f_0682u32.to_be_bytes().to_vec();
        for n in [3_007_000u32, 512, 0, 1, 2, 0, 0, 1, 9, 1, 2, 0, 0] {
            late.extend(n.to_be_bytes());
        }
        late.extend(&SAMPLE[..512]);
        let mut gone = SAMPLE.to_vec();
        gone[100..512].fill(0);
        assert!(all(gone.clone(), None).is_err());
        assert_eq!(all(gone, Some(late.clone())).unwrap().len(), 3);
        abuse(&late, |b| look(SAMPLE.to_vec(), Some(b)));
    }

    #[test]
    fn names_of_columns() {
        let c = |s: &str| columns(s).0;
        assert_eq!(
            c("CREATE TABLE a(b, 'c d' int, [e,f] text default (1,2), \"check\" x, /* , */ g, UNIQUE (b))"),
            ["b", "c d", "e,f", "check", "g"]
        );
        assert_eq!(columns("create table a (x integer primary key, y)").1, [None, Some(1)]);
        assert_eq!(columns("create table a (x int primary key, y)").1, [Some(0), Some(1)]);
        assert!(c("create table a").is_empty());
    }
}
