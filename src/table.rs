//! Tables from Excel, LibreOffice, and files with commas. A file with commas is not taken apart as a whole:
//! only where each row begins is kept, so millions of rows need little memory.

use crate::views::text::find_all;
use calamine::{Data, DataRef, Reader, Sheets, Xlsx};
use rayon::prelude::*;
use std::ops::Range;
use std::path::Path;

pub enum Sheet {
    Cells(calamine::Range<Data>),
    Rows {
        data: Vec<u8>,
        starts: Vec<u32>,
        cut: u8,
        wide: usize,
    },
    /// Read from the file only when it is looked at.
    Far(Box<dyn Far>),
}

/// A table that is too large for the memory. Row 0 are the names of the columns.
pub trait Far: Send + Sync {
    fn height(&self) -> usize;
    fn width(&self) -> usize;
    fn row(&self, i: usize) -> Vec<String>;
    fn is_number(&self, i: usize, c: usize) -> bool;

    /// One cell alone, for somebody who goes through all rows.
    fn cell(&self, i: usize, c: usize) -> String {
        self.row(i).into_iter().nth(c).unwrap_or_default()
    }

    /// A row for somebody who goes through all of them, so it need not be kept.
    fn once(&self, i: usize) -> Vec<String> {
        self.row(i)
    }

    /// Is it quicker when several threads read at different places?
    fn apart(&self) -> bool {
        false
    }
}

/// Large files are cut into pieces of this size, and several threads take one each.
const SHARE: usize = 1 << 20;

/// Which row starts where. A row can go over several lines when it is in quotes.
fn rows_of(d: &[u8]) -> Vec<u32> {
    // Each piece ends after a line. Whether that is inside quotes, only the piece before knows.
    let mut cuts = vec![0];
    while let Some(end) = cuts.last().map(|c| c + SHARE).filter(|c| *c < d.len())
        && let Some(n) = memchr::memchr(b'\n', &d[end..]).filter(|n| end + n + 1 < d.len())
    {
        cuts.push(end + n + 1);
    }
    let piece = |i: usize| cuts[i]..cuts.get(i + 1).copied().unwrap_or(d.len());
    let all = |quotes: bool| -> Vec<(Vec<u32>, bool)> {
        (0..cuts.len()).into_par_iter().map(|i| rows_in(d, piece(i), false, quotes)).collect()
    };
    let join = |all: Vec<(Vec<u32>, bool)>| {
        let mut starts = Vec::with_capacity(1 + all.iter().map(|a| a.0.len()).sum::<usize>());
        starts.push(0);
        all.iter().for_each(|a| starts.extend_from_slice(&a.0));
        starts
    };
    let mut parts = all(true);
    let mut inside = false;
    for (i, p) in parts.iter_mut().enumerate() {
        if inside {
            *p = rows_in(d, piece(i), true, true);
        }
        inside = p.1;
    }
    // A quote without its end. Then each line is a row.
    join(if inside { all(false) } else { parts })
}

/// The rows after each line end in this piece, and whether it ends inside quotes.
fn rows_in(d: &[u8], r: Range<usize>, mut inside: bool, quotes: bool) -> (Vec<u32>, bool) {
    let part = &d[r.clone()];
    if !inside && (!quotes || memchr::memchr(b'"', part).is_none()) {
        let mut starts = Vec::with_capacity(memchr::memchr_iter(b'\n', part).count());
        let ends = memchr::memchr_iter(b'\n', part).map(|i| r.start + i + 1);
        starts.extend(ends.filter(|i| *i < d.len()).map(|i| i as u32));
        return (starts, false);
    }
    let mut starts = vec![];
    let mut pair = None;
    for i in memchr::memchr2_iter(b'"', b'\n', part).map(|i| r.start + i) {
        if d[i] == b'"' {
            if inside {
                if pair == Some(i) {
                    continue;
                }
                // Two of them are one that belongs to the words.
                if d.get(i + 1) == Some(&b'"') {
                    pair = Some(i + 1);
                } else {
                    inside = false;
                }
            } else {
                // Only at the beginning of a cell. In 5" it is an inch.
                inside = i == 0 || matches!(d[i - 1], b',' | b';' | b'\t' | b'|' | b'\n');
            }
        } else if !inside && i + 1 < d.len() {
            starts.push(i as u32 + 1);
        }
    }
    (starts, inside)
}

/// One cell of a row, without making all the others.
fn cell(row: &[u8], cut: u8, n: usize) -> String {
    if memchr::memchr2(b'"', b'\r', row).is_none() {
        return String::from_utf8_lossy(row.split(|b| *b == cut).nth(n).unwrap_or_default()).into_owned();
    }
    cells(row, cut).into_iter().nth(n).unwrap_or_default()
}

/// Are these words in the cell? They are in small letters already.
fn has(cell: &str, what: &str) -> bool {
    if cell.is_ascii() {
        return what.is_ascii() && !find_all(cell.as_bytes(), what, 1).is_empty();
    }
    cell.to_lowercase().contains(what)
}

pub fn cells(row: &[u8], cut: u8) -> Vec<String> {
    let mut out = vec![];
    let mut now: Vec<u8> = vec![];
    let (mut inside, mut i) = (false, 0);
    while i < row.len() {
        match row[i] {
            b'"' if inside && row.get(i + 1) == Some(&b'"') => {
                now.push(b'"');
                i += 1;
            }
            b'"' if inside || now.is_empty() => inside = !inside,
            c if c == cut && !inside => out.push(String::from_utf8_lossy(&std::mem::take(&mut now)).into_owned()),
            b'\r' if !inside => {}
            c => now.push(c),
        }
        i += 1;
    }
    out.push(String::from_utf8_lossy(&now).into_owned());
    out
}

impl Sheet {
    pub fn from_text(data: Vec<u8>, tabs: bool) -> Sheet {
        let starts = rows_of(&data);
        // Which sign is between the cells: the one that is in the first row most often.
        let first = &data[..starts.get(1).map_or(data.len(), |s| *s as usize)];
        let many = |c: u8| cells(first, c).len();
        let cut =
            if tabs { b'\t' } else { [b',', b';', b'\t', b'|'].into_iter().rev().max_by_key(|c| many(*c)).unwrap() };
        let mut s = Sheet::Rows { data, starts, cut, wide: 0 };
        let most = (0..s.height().min(1000)).map(|i| s.row(i).len()).max().unwrap_or(1);
        if let Sheet::Rows { wide, .. } = &mut s {
            *wide = most;
        }
        s
    }

    pub fn height(&self) -> usize {
        match self {
            Sheet::Cells(r) => r.end().map_or(0, |e| e.0 as usize + 1),
            Sheet::Rows { starts, data, .. } => {
                if data.is_empty() {
                    0
                } else {
                    starts.len()
                }
            }
            Sheet::Far(f) => f.height(),
        }
    }

    pub fn width(&self) -> usize {
        match self {
            Sheet::Cells(r) => r.end().map_or(0, |e| e.1 as usize + 1),
            Sheet::Rows { wide, .. } => *wide,
            Sheet::Far(f) => f.width(),
        }
    }

    pub fn row(&self, i: usize) -> Vec<String> {
        match self {
            Sheet::Cells(r) => {
                (0..self.width()).map(|c| r.get_value((i as u32, c as u32)).map_or(String::new(), words)).collect()
            }
            Sheet::Rows { cut, .. } => {
                let raw = self.raw(i..i + 1);
                cells(raw.strip_suffix(b"\n").unwrap_or(raw), *cut)
            }
            Sheet::Far(f) => f.row(i),
        }
    }

    fn raw(&self, rows: Range<usize>) -> &[u8] {
        let Sheet::Rows { data, starts, .. } = self else { return &[] };
        &data[starts[rows.start] as usize..starts.get(rows.end).map_or(data.len(), |b| *b as usize)]
    }

    /// The same as from `row`, but the rest of the row is left alone.
    pub fn cell(&self, i: usize, c: usize) -> String {
        match self {
            Sheet::Cells(r) => r.get_value((i as u32, c as u32)).map_or(String::new(), words),
            Sheet::Rows { cut, .. } => {
                let raw = self.raw(i..i + 1);
                cell(raw.strip_suffix(b"\n").unwrap_or(raw), *cut, c)
            }
            Sheet::Far(f) => f.cell(i, c),
        }
    }

    /// Is it quicker when several threads read at different places?
    pub fn apart(&self) -> bool {
        if let Sheet::Far(f) = self { f.apart() } else { true }
    }

    /// Every cell in these rows that has the words, as row and column. They have to be in small letters.
    pub fn find(&self, rows: Range<usize>, what: &str) -> Vec<(usize, usize)> {
        let mut out = vec![];
        let mut look = |i: usize| match self {
            Sheet::Cells(r) => {
                let all = (0..self.width()).filter_map(|c| Some((c, r.get_value((i as u32, c as u32))?)));
                let has = |d: &Data| match d {
                    Data::String(s) => has(s, what),
                    Data::Empty => false,
                    d => has(&words(d), what),
                };
                out.extend(all.filter(|(_, d)| has(d)).map(|(c, _)| (i, c)));
            }
            _ => {
                let row = if let Sheet::Far(f) = self { f.once(i) } else { self.row(i) };
                out.extend(row.iter().enumerate().filter(|(_, s)| has(s, what)).map(|(c, _)| (i, c)));
            }
        };
        let raw = self.raw(rows.clone());
        // Without quotes, what is in a cell stands in the file just so. Then only rows with the words are taken apart.
        let plain = raw.is_ascii()
            && memchr::memchr(b'"', raw).is_none()
            && memchr::memchr_iter(b'\r', raw).all(|i| matches!(raw.get(i + 1), None | Some(b'\n')));
        let starts = if let Sheet::Rows { starts, .. } = self { &starts[..] } else { &[] };
        if starts.is_empty() || !plain {
            rows.for_each(look);
        } else if what.is_ascii() {
            let (mut next, from) = (rows.start, starts[rows.start] as usize);
            for at in find_all(raw, what, usize::MAX) {
                let i = rows.start + starts[rows.clone()].partition_point(|s| *s as usize <= from + at) - 1;
                if i >= next {
                    look(i);
                    next = i + 1;
                }
            }
        }
        out
    }

    /// Numbers stand at the right.
    pub fn is_number(&self, i: usize, c: usize) -> Option<bool> {
        match self {
            Sheet::Cells(r) => r
                .get_value((i as u32, c as u32))
                .map(|v| matches!(v, Data::Int(_) | Data::Float(_) | Data::DateTime(_))),
            Sheet::Far(f) => Some(f.is_number(i, c)),
            _ => None,
        }
    }

    /// In a file with commas the first row says what the columns are.
    pub fn has_head(&self) -> bool {
        !matches!(self, Sheet::Cells(_))
    }
}

fn words(d: &Data) -> String {
    match d {
        Data::Float(f) => {
            // 0.30000000000000004 is not what anybody typed.
            let s = format!("{f:.10}");
            s.trim_end_matches('0').trim_end_matches('.').to_string()
        }
        Data::DateTime(t) => {
            if t.is_duration() {
                let s = (t.as_f64() * 86400.0).round() as i64;
                return format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60);
            }
            let (y, mo, da, h, mi, s, _) = t.to_ymd_hms_milli();
            match (h, mi, s) {
                (0, 0, 0) => format!("{y}-{mo:02}-{da:02}"),
                _ if t.as_f64() < 1.0 => format!("{h}:{mi:02}"),
                _ => format!("{y}-{mo:02}-{da:02} {h:02}:{mi:02}"),
            }
        }
        Data::Bool(b) => if *b { "TRUE" } else { "FALSE" }.into(),
        Data::Empty => String::new(),
        d => d.to_string(),
    }
}

pub fn read(path: &Path) -> Result<Vec<(String, Sheet)>, String> {
    if let Some(all) = crate::more::table(path) {
        return all;
    }
    let ext = crate::files::ends_with(path);
    if ext == "csv" || ext == "tsv" {
        let data = crate::views::text::read_file(path).map_err(|e| crate::picture::decode::why(&e))?;
        if data.len() > u32::MAX as usize {
            return Err("It is larger than four gigabytes.".into());
        }
        let (text, _) = crate::views::text::read_text(data);
        return Ok(vec![(String::new(), Sheet::from_text(text, ext == "tsv"))]);
    }
    let head = crate::files::head(path, 8).map_err(|e| crate::picture::decode::why(&e))?;
    let damaged = |_| crate::picture::decode::DAMAGED.to_string();
    if ext == "fods" {
        let data = std::fs::read(path).map_err(|e| crate::picture::decode::why(&e))?;
        let data = std::io::Cursor::new(crate::more::flat(&data).ok_or(crate::picture::decode::DAMAGED)?);
        return sheets(calamine::Ods::new(data).map_err(|_| crate::picture::decode::DAMAGED.to_string())?);
    }
    let book = calamine::open_workbook_auto(path).map_err(|e| {
        if ext.starts_with("xlsx") && head.starts_with(b"\xd0\xcf\x11\xe0") {
            "It has a password. Open it in Excel to see it.".to_string()
        } else {
            damaged(e)
        }
    })?;
    match book {
        Sheets::Xlsx(b) => excel(b),
        b => sheets(b),
    }
}

/// So much fits into one table, for what the cells are and for the formulas alike.
const MOST_CELLS: u64 = calamine::MAX_CELLS as u64;

type Place = (u32, u32);

/// The smallest table that holds all of them. Nothing when there are none.
#[derive(Default)]
struct Bounds(Option<(Place, Place)>);

impl Bounds {
    fn add(&mut self, p: Place) {
        let (s, e) = self.0.get_or_insert((p, p));
        *s = (s.0.min(p.0), s.1.min(p.1));
        *e = (e.0.max(p.0), e.1.max(p.1));
    }

    fn fits(&self) -> bool {
        self.0.is_none_or(|(s, e)| ((e.0 - s.0) as u64 + 1) * ((e.1 - s.1) as u64 + 1) <= MOST_CELLS)
    }
}

/// A book of Excel. What the cells are and their formulas stand in the same file, so it is unpacked and read once for both.
fn excel<R: std::io::Read + std::io::Seek>(mut book: Xlsx<R>) -> Result<Vec<(String, Sheet)>, String> {
    let mut out = vec![];
    for n in book.sheet_names() {
        let made = excel_sheet(&mut book, &n).or_else(|| sheet(&mut book, &n));
        out.extend(made.map(|c| (n, Sheet::Cells(c))));
    }
    if out.is_empty() { Err("There is no table in it.".into()) } else { Ok(out) }
}

/// Nothing when anything is unusual. Then it is read in the slower way, which knows what to leave out.
fn excel_sheet<R: std::io::Read + std::io::Seek>(book: &mut Xlsx<R>, name: &str) -> Option<calamine::Range<Data>> {
    let mut from = book.worksheet_cells_reader(name).ok()?;
    // In small pieces, because one list that grows would need its memory twice.
    let mut all: Vec<Vec<(Place, Data)>> = vec![];
    let (mut bounds, mut wide) = (Bounds::default(), Bounds::default());
    let mut formulas: Vec<(Place, String)> = vec![];
    while let Some(c) = from.next_cell_with_formula().ok()? {
        if let Some(f) = c.formula.filter(|f| !f.is_empty()) {
            wide.add(c.pos);
            if c.value == DataRef::Empty {
                formulas.push((c.pos, f));
            }
        }
        if c.value == DataRef::Empty {
            continue;
        }
        bounds.add(c.pos);
        if all.last().is_none_or(|l| l.len() == l.capacity()) {
            all.push(Vec::with_capacity(if all.is_empty() { 256 } else { 16384 }));
        }
        all.last_mut()?.push((c.pos, c.value.into()));
    }
    if !bounds.fits() {
        return None;
    }
    let Some((start, end)) = bounds.0 else { return Some(calamine::Range::empty()) };
    let mut cells = calamine::Range::new(start, end);
    for (at, v) in all.into_iter().flatten() {
        cells.set_value(at, v);
    }
    if wide.fits() {
        // By place, and of two for the same one only the last.
        formulas.sort_by_key(|f| f.0);
        for (i, (at, words)) in formulas.iter().enumerate() {
            if formulas.get(i + 1).is_none_or(|n| n.0 != *at) {
                put_formula(&mut cells, *at, words);
            }
        }
    }
    Some(cells)
}

/// Some programs save a formula without what comes out of it. Then the formula is shown.
fn put_formula(cells: &mut calamine::Range<Data>, at: Place, words: &str) {
    if matches!(cells.get_value(at), None | Some(Data::Empty)) {
        // One formula far away would make the table larger than the memory.
        let inside = cells.start().zip(cells.end()).is_some_and(|(s, e)| {
            let (rows, columns) = (at.0.max(e.0) as u64 + 1, at.1.max(e.1) as u64 + 1);
            at.0 >= s.0 && at.1 >= s.1 && rows * columns <= 5_000_000
        });
        if inside {
            cells.set_value(at, Data::String(format!("={words}")));
        }
    }
}

fn sheets<R: std::io::Read + std::io::Seek, B: Reader<R>>(mut book: B) -> Result<Vec<(String, Sheet)>, String> {
    let mut out = vec![];
    for n in book.sheet_names() {
        out.extend(sheet(&mut book, &n).map(|c| (n, Sheet::Cells(c))));
    }
    if out.is_empty() { Err("There is no table in it.".into()) } else { Ok(out) }
}

fn sheet<R: std::io::Read + std::io::Seek, B: Reader<R>>(book: &mut B, name: &str) -> Option<calamine::Range<Data>> {
    let mut cells = book.worksheet_range(name).ok()?;
    if let Ok(f) = book.worksheet_formula(name)
        && let Some((r, c)) = f.start()
    {
        for (y, x, words) in f.used_cells() {
            put_formula(&mut cells, (r + y as u32, c + x as u32), words);
        }
    }
    Some(cells)
}

/// 0 is A, 26 is AA.
pub fn letters(mut n: usize) -> String {
    let mut s = vec![];
    loop {
        s.push(b'A' + (n % 26) as u8);
        if n < 26 {
            break;
        }
        n = n / 26 - 1;
    }
    s.reverse();
    String::from_utf8(s).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sheet_in_one_piece() {
        let t = r#"<office:document xmlns:office="o" xmlns:table="t" xmlns:text="x"><office:body><office:spreadsheet>
            <table:table table:name="One"><table:table-row><table:table-cell office:value-type="string"><text:p>Road</text:p></table:table-cell>
            <table:table-cell office:value-type="float" office:value="12.5"/></table:table-row></table:table>
            </office:spreadsheet></office:body></office:document>"#;
        let path = std::env::temp_dir().join("oddviewer-test.fods");
        std::fs::write(&path, t).unwrap();
        let s = read(&path);
        let _ = std::fs::remove_file(&path);
        let s = s.unwrap();
        assert_eq!((s[0].0.as_str(), s[0].1.row(0)), ("One", vec!["Road".to_string(), "12.5".into()]));
    }

    #[test]
    fn commas() {
        let s = Sheet::from_text(b"a;b\n\"x\"\"y\n;\";2\r\n3;4".to_vec(), false);
        assert_eq!((s.height(), s.width()), (3, 2));
        assert_eq!(s.row(1), ["x\"y\n;", "2"]);
        assert_eq!(s.row(2), ["3", "4"]);
        let s = Sheet::from_text(b"size,name\n5\" pipe,a\n6\" pipe,b\n".to_vec(), false);
        assert_eq!((s.height(), s.row(1)), (3, vec!["5\" pipe".to_string(), "a".into()]));
        let s = Sheet::from_text(b"a,b\n\"\"\"x\n\"\"\",\"\"\n3,4".to_vec(), false);
        assert_eq!((s.height(), s.row(1)), (3, vec!["\"x\n\"".to_string(), "".into()]));
        let s = Sheet::from_text(b"a,b\n\"x,1\n2,3".to_vec(), false);
        assert_eq!(s.height(), 3);
        assert_eq!(Sheet::from_text(vec![], false).height(), 0);
    }

    fn rows_slowly(d: &[u8]) -> Vec<u32> {
        let mut starts = vec![0u32];
        let (mut inside, mut i) = (false, 0);
        while i < d.len() {
            match d[i] {
                b'"' if inside && d.get(i + 1) == Some(&b'"') => i += 1,
                b'"' if inside => inside = false,
                b'"' => inside = i == 0 || b",;\t|\n".contains(&d[i - 1]),
                b'\n' if !inside && i + 1 < d.len() => starts.push(i as u32 + 1),
                _ => {}
            }
            i += 1;
        }
        if inside {
            starts.truncate(1);
            starts.extend((1..d.len()).filter(|i| d[i - 1] == b'\n').map(|i| i as u32));
        }
        starts
    }

    fn some(n: usize, parts: &[&str], mut seed: usize) -> Vec<u8> {
        let mut out = vec![];
        while out.len() < n {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            out.extend(parts[(seed >> 33) % parts.len()].bytes());
        }
        out
    }

    #[test]
    fn several_threads_find_the_same_rows() {
        let plain = ["a,", "12", "\n", "word\r\n"];
        let quotes = ["a,", "\"x\ny\",", "\"\"", "\n", "\"", "\n\"", "5\" b", "\r\n", "long words without any end, "];
        for seed in 0..12 {
            for d in [some(SHARE * 3 + seed, &plain, seed), some(SHARE * 2 + 9 * seed, &quotes, seed)] {
                assert!(rows_of(&d) == rows_slowly(&d), "{seed}");
                let even = [&d[..], if rows_in(&d, 0..d.len(), false, true).1 { b"\"\n1" } else { b"\n1" }].concat();
                assert!(rows_of(&even) == rows_slowly(&even), "{seed}");
            }
        }
    }

    #[test]
    fn finding_is_the_same_as_reading_every_row() {
        let far = crate::more::sqlite::tests::sample();
        let mut all = vec![far];
        for parts in [
            &["ab,", "AB", "12", "\n", "x y"][..],
            &["ab,", "AB", "12", "\r\n", "\n", "x y", "\n"],
            &["ab,", "a\rb", "A", "\n"],
            &["ab,", "\u{212a}", "É", "kK", "\n", "é"],
            &["ab,", "a\"b", "\"a\"b", "\"\"", "\n", "b"],
        ] {
            all.push(Sheet::from_text(some(30_000, parts, 5), false));
        }
        let mut r = calamine::Range::new((2, 1), (40, 3));
        for i in 0..90u32 {
            let d = match i % 5 {
                0 => Data::String("aB \u{212a}".into()),
                1 => Data::Float(i as f64 / 3.0),
                2 => Data::Bool(true),
                3 => Data::String("AB12".into()),
                _ => Data::Empty,
            };
            r.set_value((2 + i % 38, 1 + i % 3), d);
        }
        all.push(Sheet::Cells(r));
        for (n, s) in all.iter().enumerate() {
            let rows: Vec<_> = (0..s.height()).map(|i| s.row(i)).collect();
            for (i, r) in rows.iter().enumerate().take(300) {
                for c in 0..r.len() + 2 {
                    assert_eq!(s.cell(i, c), r.get(c).cloned().unwrap_or_default(), "{n} {i} {c}");
                }
            }
            for what in ["ab", "b", "k", "é", "1", "\"", "ba", "b,a", "true", "3.3", "name", "\r", "x y"] {
                let mut slow = vec![];
                for (i, r) in rows.iter().enumerate() {
                    slow.extend(
                        r.iter().enumerate().filter(|(_, c)| c.to_lowercase().contains(what)).map(|(c, _)| (i, c)),
                    );
                }
                assert!(s.find(0..s.height(), what) == slow, "{n} {what}");
                let parts: Vec<_> =
                    (0..s.height()).step_by(7).flat_map(|i| s.find(i..(i + 7).min(s.height()), what)).collect();
                assert!(parts == slow, "{n} {what}");
            }
        }
    }

    /// A book with one sheet, from what stands between the tags of its rows.
    fn book(rows: &str) -> Vec<u8> {
        use std::io::Write;
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
        let r = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
        let m = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
        let p = "http://schemas.openxmlformats.org/package/2006/relationships";
        let link = |to: &str, kind: &str| {
            format!(
                "<Relationships xmlns='{p}'><Relationship Id='r1' Type='{r}/{kind}' Target='{to}'/><Relationship Id='r2' Type='{r}/sharedStrings' Target='sharedStrings.xml'/><Relationship Id='r3' Type='{r}/styles' Target='styles.xml'/></Relationships>"
            )
        };
        for (n, t) in [
            (
                "[Content_Types].xml",
                "<Types xmlns='http://schemas.openxmlformats.org/package/2006/content-types'/>".into(),
            ),
            ("_rels/.rels", link("xl/workbook.xml", "officeDocument")),
            ("xl/_rels/workbook.xml.rels", link("worksheets/sheet1.xml", "worksheet")),
            (
                "xl/workbook.xml",
                format!(
                    "<workbook xmlns='{m}' xmlns:r='{r}'><sheets><sheet name='a' sheetId='1' r:id='r1'/></sheets></workbook>"
                ),
            ),
            (
                "xl/sharedStrings.xml",
                format!("<sst xmlns='{m}'><si><t>one</t></si><si><t>two &amp; three</t></si></sst>"),
            ),
            (
                "xl/styles.xml",
                format!(
                    "<styleSheet xmlns='{m}'><cellXfs count='2'><xf numFmtId='0'/><xf numFmtId='14'/></cellXfs></styleSheet>"
                ),
            ),
            ("xl/worksheets/sheet1.xml", format!("<worksheet xmlns='{m}'><sheetData>{rows}</sheetData></worksheet>")),
        ] {
            z.start_file(n, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(t.as_bytes()).unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    #[test]
    fn reading_once_is_the_same_as_twice() {
        let parts = [
            "<c r='B2'><v>1.5</v></c>",
            "<c r='C3' t='s'><v>1</v></c>",
            "<c r='D2' s='1'><v>45000</v></c>",
            "<c r='C4'><f>B2*2</f></c>",
            "<c r='C4'><f>SUM(A1:B2)</f><v>9</v></c>",
            "<c r='E5'><f>1+1</f><v></v></c>",
            "<c><v>7</v></c>",
            "<c t='inlineStr'><is><t>in</t></is></c>",
            "<c r='A1'><f t='shared' si='0' ref='A1:A9'>B1+1</f></c>",
            "<c r='A3'><f t='shared' si='0'/></c>",
            "<c r='B6'><f t='shared' si='0'/><v>3</v></c>",
            "<c r='D7' t='b'><v>1</v></c>",
            "<c r='D8' t='e'><v>#REF!</v></c>",
            "<c r='F2'><f t='array' ref='F2:F4'>X</f></c>",
            "<c r='F3'/>",
            "<c r='F4'><v>2</v></c>",
            "</row><row>",
            "</row><row r='9'>",
            "</row><row r='3'>",
            "<c r='Z90'><f>A1</f></c>",
            "<c r='C3'/>",
        ];
        let strange = [
            "<c r='XFD1048576'><f>A1</f></c>",
            "<c r='B2' t='s'><v>99</v></c>",
            "<c r='B2'><f t='shared'>x</f></c>",
            "<c r='?'><v>1</v></c>",
            "<c r='B2'><x/></c>",
            "<c r='B2' t='?'><v>1</v></c>",
            "<c",
            "<c r='A1'><f t='array' ref='?'>x</f><v>1</v></c>",
            "<c r='XFD1048576'><v>1</v></c>",
        ];
        let mut full = 0;
        for seed in 0..600 {
            let mut body = String::from_utf8(some(seed, &parts, seed)).unwrap();
            if seed % 4 == 0 {
                body += strange[seed / 4 % strange.len()];
                body += std::str::from_utf8(&some(seed / 2, &parts, seed + 1)).unwrap();
            }
            let d = book(&format!("<row r='1'>{body}</row>"));
            let open = || Xlsx::new(std::io::Cursor::new(&d[..])).unwrap();
            let slow = sheet(&mut open(), "a");
            if let Some(c) = excel_sheet(&mut open(), "a") {
                let slow = slow.as_ref().expect(&body);
                assert_eq!((c.start(), c.end()), (slow.start(), slow.end()), "{body}");
                // Where the rows are out of order, reading twice loses some formulas.
                let (from, to) = (c.start().unwrap_or_default(), c.end().unwrap_or_default());
                for at in (from.0..=to.0).flat_map(|y| (from.1..=to.1).map(move |x| (y, x))) {
                    let (new, old) = (c.get_value(at), slow.get_value(at));
                    let found = matches!((new, old), (Some(Data::String(f)), Some(Data::Empty)) if f.starts_with('='));
                    assert!(new == old || found, "{at:?} {body}");
                }
                full += 1;
            }
            let (a, b) = (excel(open()), sheets(open()));
            assert_eq!(a.map(|a| a.len()), b.map(|b| b.len()));
        }
        assert!(full > 450, "{full}");
    }

    #[test]
    fn names_of_columns() {
        assert_eq!([0, 25, 26, 701, 702].map(letters), ["A", "Z", "AA", "ZZ", "AAA"]);
    }
}
