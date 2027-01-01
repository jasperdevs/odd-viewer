//! Tables from Excel, LibreOffice, and files with commas. A file with commas is not taken apart as a whole:
//! only where each row begins is kept, so millions of rows need little memory.

use calamine::{Data, Reader};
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
}

/// Which row starts where. A row can go over several lines when it is in quotes.
fn rows_of(d: &[u8]) -> Vec<u32> {
    let mut starts = vec![0u32];
    let (mut inside, mut pair) = (false, None);
    for i in memchr::memchr2_iter(b'"', b'\n', d) {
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
    if inside {
        // A quote without its end. Then each line is a row.
        starts.truncate(1);
        starts.extend(memchr::memchr_iter(b'\n', d).filter(|i| i + 1 < d.len()).map(|i| i as u32 + 1));
    }
    starts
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
            Sheet::Rows { data, starts, cut, .. } => {
                let a = starts[i] as usize;
                let b = starts.get(i + 1).map_or(data.len(), |b| *b as usize);
                cells(data[a..b].strip_suffix(b"\n").unwrap_or(&data[a..b]), *cut)
            }
            Sheet::Far(f) => f.row(i),
        }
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
        let data = std::fs::read(path).map_err(|e| crate::picture::decode::why(&e))?;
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
    sheets(book)
}

fn sheets<R: std::io::Read + std::io::Seek, B: Reader<R>>(mut book: B) -> Result<Vec<(String, Sheet)>, String> {
    let mut out = vec![];
    for n in book.sheet_names() {
        let Ok(mut cells) = book.worksheet_range(&n) else { continue };
        // Some programs save a formula without what comes out of it. Then the formula is shown.
        if let Ok(f) = book.worksheet_formula(&n)
            && let Some((r, c)) = f.start()
        {
            for (y, x, words) in f.used_cells() {
                let at = (r + y as u32, c + x as u32);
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
        }
        out.push((n, Sheet::Cells(cells)));
    }
    if out.is_empty() { Err("There is no table in it.".into()) } else { Ok(out) }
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

    #[test]
    fn names_of_columns() {
        assert_eq!([0, 25, 26, 701, 702].map(letters), ["A", "Z", "AA", "ZZ", "AAA"]);
    }
}
