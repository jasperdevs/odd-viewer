//! Text and code. Only the lines you see are set, so a file of a hundred megabytes scrolls like one of a page.

use crate::edit::{self, History, How};
use crate::gfx::*;
use crate::highlight::{self, Class, Language};
use crate::settings::Settings;
use crate::ui::*;
use crate::view::*;
use rayon::prelude::*;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush;
use windows::Win32::Graphics::DirectWrite::*;

/// Longer lines are cut into pieces, or one line of a whole program would stop everything.
const PIECE: usize = 4000;

pub struct Lines {
    pub text: Arc<Vec<u8>>,
    starts: Vec<u32>,
    /// Pieces that go on with the line before, in order.
    pieces: Vec<u32>,
    pub encoding: &'static str,
    longest: usize,
}

/// Large texts are cut into pieces of this size, and several threads take one each.
const SHARE: usize = 1 << 20;

/// What the lines of one piece of a text are.
#[derive(Default)]
struct Part {
    starts: Vec<u32>,
    pieces: Vec<u32>,
    longest: usize,
}

/// Where each line starts that begins in this piece. The piece itself begins with a line, and ends after one or with the text.
fn lines_of(t: &[u8], piece: std::ops::Range<usize>) -> Part {
    let mut l = Part::default();
    l.starts.reserve_exact(memchr::memchr_iter(b'\n', &t[piece.clone()]).count() + 1);
    let mut from = piece.start;
    l.starts.push(from as u32);
    let last = piece.end == t.len();
    let ends = memchr::memchr_iter(b'\n', &t[piece.clone()]).map(|e| piece.start + e).map(|e| (e, e + 1));
    for (end, next) in ends.chain(last.then_some((t.len(), usize::MAX))) {
        l.longest = l.longest.max((end - from).min(PIECE));
        while end - from > PIECE {
            from += PIECE;
            while from < t.len() && t[from] & 0xc0 == 0x80 {
                from += 1;
            }
            l.pieces.push(l.starts.len() as u32);
            l.starts.push(from as u32);
        }
        if next == usize::MAX || (next == piece.end && !last) {
            break;
        }
        l.starts.push(next as u32);
        from = next;
    }
    l
}

impl Lines {
    pub fn new(text: Vec<u8>, encoding: &'static str) -> Lines {
        let t = &text[..];
        let mut cuts = vec![0];
        while let Some(end) = cuts.last().map(|c| c + SHARE).filter(|c| *c < t.len())
            && let Some(n) = memchr::memchr(b'\n', &t[end..]).filter(|n| end + n + 1 < t.len())
        {
            cuts.push(end + n + 1);
        }
        let share = |i: usize| lines_of(t, cuts[i]..cuts.get(i + 1).copied().unwrap_or(t.len()));
        let (starts, pieces, longest);
        if cuts.len() == 1 {
            Part { starts, pieces, longest } = share(0);
        } else {
            let all: Vec<Part> = (0..cuts.len()).into_par_iter().map(share).collect();
            let (mut s, mut p) = (Vec::with_capacity(all.iter().map(|a| a.starts.len()).sum()), vec![]);
            for a in &all {
                p.extend(a.pieces.iter().map(|i| i + s.len() as u32));
                s.extend_from_slice(&a.starts);
            }
            (starts, pieces) = (s, p);
            longest = all.iter().map(|a| a.longest).max().unwrap_or(0);
        }
        Lines { text: Arc::new(text), starts, pieces, encoding, longest }
    }

    pub fn len(&self) -> usize {
        self.starts.len()
    }

    /// Puts something else in a place, and finds the lines anew only there. Says the first line that is different.
    fn replace(&mut self, r: std::ops::Range<usize>, new: &[u8]) -> usize {
        let is_piece = |s: &Self, i: usize| s.pieces.binary_search(&(i as u32)).is_ok();
        let (mut first, mut last) = (self.line_of(r.start), self.line_of(r.end) + 1);
        while is_piece(self, first) {
            first -= 1;
        }
        while last < self.starts.len() && is_piece(self, last) {
            last += 1;
        }
        let from = self.starts[first] as usize;
        let to = self.starts.get(last).map(|s| *s as usize);
        let by = new.len() as i64 - r.len() as i64;
        let text = Arc::make_mut(&mut self.text);
        if text.capacity() - text.len() < new.len() {
            // By itself it would take twice the memory for one more letter in a large file.
            text.reserve_exact(new.len() + (text.len() / 16).max(4096));
        }
        text.splice(r, new.iter().copied());
        let end = to.map_or(self.text.len(), |t| (t as i64 + by) as usize);
        let mut part = Lines::new(self.text[from..end].to_vec(), "");
        if to.is_some() {
            // After the last line end comes the line that is there already.
            part.starts.pop();
        }
        self.longest = self.longest.max(part.longest);
        let more = part.starts.len() as i64 - (last - first) as i64;
        for s in &mut self.starts[last..] {
            *s = (*s as i64 + by) as u32;
        }
        self.starts.splice(first..last, part.starts.iter().map(|s| s + from as u32));
        let (a, b) = (
            self.pieces.partition_point(|p| (*p as usize) < first),
            self.pieces.partition_point(|p| (*p as usize) < last),
        );
        for p in &mut self.pieces[b..] {
            *p = (*p as i64 + more) as u32;
        }
        self.pieces.splice(a..b, part.pieces.iter().map(|p| p + first as u32));
        first
    }

    fn range(&self, i: usize) -> std::ops::Range<usize> {
        let a = self.starts[i] as usize;
        let mut b = self.starts.get(i + 1).map_or(self.text.len(), |b| *b as usize);
        while b > a && matches!(self.text[b - 1], b'\n' | b'\r') {
            b -= 1;
        }
        a..b
    }

    fn number(&self, i: usize) -> Option<usize> {
        let n = self.pieces.partition_point(|p| *p <= i as u32);
        if n > 0 && self.pieces[n - 1] == i as u32 { None } else { Some(i + 1 - n) }
    }

    fn line_of(&self, at: usize) -> usize {
        self.starts.partition_point(|s| *s as usize <= at) - 1
    }
}

/// The whole file. Copying a large one out of the memory of Windows takes longest, so several threads do it.
pub fn read_file(path: &Path) -> std::io::Result<Vec<u8>> {
    use std::io::{Read, Seek};
    use std::os::windows::fs::FileExt;
    use std::os::windows::io::{AsRawHandle, FromRawHandle};
    use windows::Win32::Foundation::{GENERIC_READ, HANDLE};
    use windows::Win32::Storage::FileSystem::*;
    const FIRST: usize = 8 << 20;
    let mut file = std::fs::File::open(path)?;
    let size = usize::try_from(file.metadata()?.len()).unwrap_or(0);
    let mut data = Vec::new();
    if size < FIRST * 2 {
        file.read_to_end(&mut data)?;
        return Ok(data);
    }
    let fill = |f: &std::fs::File, to: &mut [u8], at: usize| -> std::io::Result<usize> {
        let mut have = 0;
        while have < to.len() {
            match f.seek_read(&mut to[have..], (at + have) as u64) {
                Ok(0) => break,
                Ok(n) => have += n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        Ok(have)
    };
    // With room for what may be written into it, or the first letter would copy everything.
    data.try_reserve_exact(size + (1 << 20))?;
    data.resize(FIRST, 0);
    let from = std::time::Instant::now();
    let mut have = fill(&file, &mut data, 0)?;
    // A slow drive reads best from the beginning to the end.
    let quick = from.elapsed().as_millis() < 8;
    if have == FIRST && quick {
        data.resize(size, 0);
        let parts: std::io::Result<Vec<(usize, usize)>> = data[FIRST..]
            .par_chunks_mut(FIRST / 2)
            .enumerate()
            .map(|(i, to)| {
                // One handle reads one thing at a time. This is another one for the same file, whatever its name leads to now.
                let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
                let own = unsafe {
                    ReOpenFile(HANDLE(file.as_raw_handle()), GENERIC_READ.0, share, FILE_FLAGS_AND_ATTRIBUTES(0))
                        .map(|h| std::fs::File::from_raw_handle(h.0))
                };
                let n = fill(own.as_ref().unwrap_or(&file), to, FIRST + i * (FIRST / 2))?;
                Ok((n, to.len()))
            })
            .collect();
        for (n, all) in parts? {
            have += n;
            // It became shorter in the meantime.
            if n < all {
                break;
            }
        }
    }
    data.truncate(have);
    // The rest, and what was written to its end in the meantime.
    file.seek(std::io::SeekFrom::Start(have as u64))?;
    file.read_to_end(&mut data)?;
    Ok(data)
}

fn is_utf8(d: &[u8]) -> bool {
    if d.len() < SHARE * 2 {
        return std::str::from_utf8(d).is_ok();
    }
    // Never cut in the middle of a letter. If all pieces are right, so is the whole.
    let cut = |i: usize| {
        let at = (i * SHARE).min(d.len());
        at + d[at..].iter().take(3).take_while(|b| **b & 0xc0 == 0x80).count()
    };
    (0..d.len().div_ceil(SHARE)).into_par_iter().all(|i| std::str::from_utf8(&d[cut(i)..cut(i + 1)]).is_ok())
}

/// Letters of two bytes. Each is counted first: asking for the most they could need takes three times the memory.
fn from_wide(d: &[u8], e: &'static encoding_rs::Encoding) -> Vec<u8> {
    let unit = |b: &[u8]| {
        if e == encoding_rs::UTF_16LE { u16::from_le_bytes([b[0], b[1]]) } else { u16::from_be_bytes([b[0], b[1]]) }
    };
    let mut cuts = vec![0];
    while let Some(mut at) = cuts.last().map(|c| c + SHARE / 4) {
        // Some letters are made of two halves, which stay together.
        while at < d.len() && unit(&d[at - 2..]) & 0xfc00 == 0xd800 {
            at += 2;
        }
        if at >= d.len() {
            break;
        }
        cuts.push(at);
    }
    let parts: Vec<&[u8]> = (0..cuts.len()).map(|i| &d[cuts[i]..cuts.get(i + 1).copied().unwrap_or(d.len())]).collect();
    let need = |p: &&[u8]| {
        let (two, _) = p.as_chunks::<2>();
        two.iter().map(|b| unit(b)).map(|u| 1 + (u >= 0x80) as usize + (u >= 0x800) as usize).sum::<usize>() + 3
    };
    let mut out = Vec::with_capacity(parts.par_iter().map(need).sum());
    for some in parts.chunks(32) {
        let all: Vec<_> = some.par_iter().map(|p| e.decode_without_bom_handling(p).0).collect();
        all.iter().for_each(|s| out.extend_from_slice(s.as_bytes()));
    }
    out
}

/// The same for all other ways, a piece at a time.
fn from_old(d: &[u8], e: &'static encoding_rs::Encoding) -> Vec<u8> {
    let mut reader = e.new_decoder_without_bom_handling();
    let mut out = Vec::with_capacity(d.len() + d.len() / 8);
    let mut some = vec![0; SHARE];
    let mut from = 0;
    loop {
        let (end, read, n, _) = reader.decode_to_utf8(&d[from..], &mut some, true);
        out.extend_from_slice(&some[..n]);
        from += read;
        if end == encoding_rs::CoderResult::InputEmpty {
            return out;
        }
    }
}

/// Every way a text can be written down becomes the same one.
pub fn read_text(data: Vec<u8>) -> (Vec<u8>, &'static str) {
    let (text, encoding, _) = read_well(data);
    (text, encoding)
}

/// The same as words.
pub fn read_words(data: Vec<u8>) -> String {
    String::from_utf8(read_text(data).0).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}

/// Also says whether writing it down again surely gives the same bytes.
fn read_well(mut data: Vec<u8>) -> (Vec<u8>, &'static str, bool) {
    if let Some((e, skip)) = encoding_rs::Encoding::for_bom(&data) {
        if e == encoding_rs::UTF_8 {
            data.drain(..skip);
            let good = is_utf8(&data);
            return (data, "UTF-8", good);
        }
        return (from_wide(&data[skip..], e), e.name(), false);
    }
    // Two bytes for each letter, but nobody said so.
    let some = &data[..data.len().min(4000)];
    let zeros = |odd: usize| some.iter().skip(odd).step_by(2).filter(|b| **b == 0).count() * 4 > some.len();
    if zeros(1) {
        return (from_wide(&data, encoding_rs::UTF_16LE), "UTF-16LE", false);
    }
    if zeros(0) {
        return (from_wide(&data, encoding_rs::UTF_16BE), "UTF-16BE", false);
    }
    if is_utf8(&data) {
        return (data, "UTF-8", true);
    }
    // What the older programs of this PC write.
    let own = unsafe { windows::Win32::Globalization::GetACP() };
    let page = unsafe {
        use windows::Win32::Globalization::*;
        let mut v = [0u16; 8];
        GetLocaleInfoEx(windows::core::PCWSTR::null(), LOCALE_IDEFAULTANSICODEPAGE, Some(&mut v));
        String::from_utf16_lossy(&v).trim_end_matches('\0').parse::<u32>().unwrap_or(own)
    };
    let e = match page {
        932 => encoding_rs::SHIFT_JIS,
        936 => encoding_rs::GBK,
        949 => encoding_rs::EUC_KR,
        950 => encoding_rs::BIG5,
        1250 => encoding_rs::WINDOWS_1250,
        1251 => encoding_rs::WINDOWS_1251,
        1253 => encoding_rs::WINDOWS_1253,
        1254 => encoding_rs::WINDOWS_1254,
        1255 => encoding_rs::WINDOWS_1255,
        1256 => encoding_rs::WINDOWS_1256,
        1257 => encoding_rs::WINDOWS_1257,
        874 => encoding_rs::WINDOWS_874,
        _ => encoding_rs::WINDOWS_1252,
    };
    // Valid but for a few letters: then it is damaged, and not another way of writing.
    let (mut broken, mut strange) = (0, 0);
    for part in data.utf8_chunks() {
        let bad = !part.invalid().is_empty() as usize;
        broken += bad + part.valid().matches('\u{fffd}').count();
        strange += bad + part.valid().chars().filter(|c| !c.is_ascii()).count();
    }
    if broken * 200 < strange {
        return (String::from_utf8_lossy(&data).into_owned().into_bytes(), "UTF-8", false);
    }
    (from_old(&data, e), e.name(), false)
}

struct Set {
    layout: IDWriteTextLayout,
    height: f32,
    used: u64,
}

/// A place in the text: which line, and how many bytes into it.
type Spot = (usize, usize);

pub struct TextView {
    lines: Lines,
    language: Option<Language>,
    states: Vec<u8>,
    set: HashMap<usize, Set>,
    turn: u64,
    top: usize,
    off: f32,
    left: f32,
    /// How far it still has to go.
    rest: f32,
    form: (f32, f32, bool),
    row: f32,
    letter: f32,
    area: Rect,
    from: Spot,
    to: Spot,
    selecting: bool,
    mouse: (f32, f32),
    brushes: Option<(bool, Vec<ID2D1SolidColorBrush>)>,
    finding: bool,
    field: Field,
    found: Vec<usize>,
    at: usize,
    look: usize,
    name: String,
    path: Option<PathBuf>,
    /// The file began with the sign that says how it is written.
    bom: bool,
    editing: bool,
    /// Whether it can be saved without a change to damaged letters was looked at.
    checked: bool,
    history: History,
    /// How far to the right the caret wants to be, going up and down.
    goal: Option<f32>,
    /// The caret has to be seen.
    follow: bool,
    with: Option<Field>,
}

impl TextView {
    pub fn new(data: Vec<u8>, name: &str) -> TextView {
        let bom = encoding_rs::Encoding::for_bom(&data).is_some();
        let (text, encoding, sure) = read_well(data);
        let lines = Lines::new(text, encoding);
        TextView {
            language: highlight::language(name).or_else(|| guess(&lines.text)),
            lines,
            states: vec![0],
            set: HashMap::new(),
            turn: 0,
            top: 0,
            off: 0.0,
            left: 0.0,
            rest: 0.0,
            form: (0.0, 0.0, false),
            row: 19.0,
            letter: 8.0,
            area: Rect::default(),
            from: (0, 0),
            to: (0, 0),
            selecting: false,
            mouse: (0.0, 0.0),
            brushes: None,
            finding: false,
            field: Field::default(),
            found: vec![],
            at: 0,
            look: 0,
            name: name.to_string(),
            path: None,
            bom,
            editing: false,
            checked: sure,
            history: History::new(),
            goal: None,
            follow: false,
            with: None,
        }
    }

    /// Where it can be written back to. Then the text can be written in at once.
    pub fn of(mut self, path: &Path) -> TextView {
        self.path = Some(path.to_owned());
        self.editing = self.why_not().is_none();
        self
    }

    fn at(&self, s: Spot) -> usize {
        self.lines.range(s.0).start + s.1
    }

    fn spot_of(&self, at: usize) -> Spot {
        let i = self.lines.line_of(at);
        let r = self.lines.range(i);
        (i, at.saturating_sub(r.start).min(r.len()))
    }

    fn caret_to(&mut self, at: usize, keep: bool) {
        self.to = self.spot_of(at);
        if !keep {
            self.from = self.to;
        }
        (self.goal, self.follow, self.rest) = (None, true, 0.0);
    }

    fn put_in(&mut self, r: std::ops::Range<usize>, new: &[u8]) {
        let first = self.lines.replace(r, new);
        self.states.truncate(first + 1);
        self.set.retain(|i, _| *i < first);
        // The button may still be down. What it points at is not the same any more, or not even there.
        self.selecting = false;
        if self.top >= self.lines.len() {
            (self.top, self.off) = (self.lines.len() - 1, 0.0);
        }
        self.found.clear();
        if self.finding && self.lines.text.len() < 8 << 20 {
            self.found = find_all(&self.lines.text, &self.field.text, 100_000);
            self.at = self.at.min(self.found.len().saturating_sub(1));
        }
    }

    fn change(&mut self, r: std::ops::Range<usize>, new: &[u8], how: How) {
        let old = self.lines.text[r.clone()].to_vec();
        let at = r.start;
        if old != new {
            self.check();
            let before = (self.at(self.from), self.at(self.to));
            self.put_in(r, new);
            self.history.add(at, old, new, before, how);
        }
        self.caret_to(at + new.len(), false);
    }

    fn put(&mut self, new: &[u8], how: How) {
        let at = self.at(self.to);
        self.change(self.picked().unwrap_or(at..at), new, how);
    }

    fn again(&mut self, p: Option<edit::Put>) {
        if let Some(p) = p {
            self.put_in(p.range, &p.new);
            self.caret_to(p.picked.1, false);
            self.from = self.spot_of(p.picked.0);
        }
    }

    /// How this file ends its lines.
    fn line_end(&self) -> &'static [u8] {
        match memchr::memchr(b'\n', &self.lines.text) {
            Some(i) if i == 0 || self.lines.text[i - 1] != b'\r' => b"\n",
            _ => b"\r\n",
        }
    }

    /// The same line ends everywhere, whatever comes from another program.
    fn our_ends(&self, s: &str) -> Vec<u8> {
        let one = s.replace("\r\n", "\n").replace('\r', "\n");
        if self.line_end() == b"\r\n" { one.replace('\n', "\r\n").into_bytes() } else { one.into_bytes() }
    }

    /// Why this text can only be read.
    fn why_not(&self) -> Option<&'static str> {
        if self.path.as_ref().is_some_and(|p| p.starts_with(crate::archive::place())) {
            return Some("This file is inside an archive. Take it out to change it");
        }
        (self.lines.text.len() > edit::MOST).then_some("This file is too large to change here")
    }

    fn say_why_not(&self) {
        if let Some(why) = self.why_not() {
            crate::app::post(move |a| a.say(why));
        }
    }

    /// Before the first change. What can't be read right would not be the same after saving.
    fn check(&mut self) {
        if std::mem::replace(&mut self.checked, true) {
            return;
        }
        let (now, _) = edit::encode(&self.lines.text, self.lines.encoding, self.bom);
        if self.path.as_ref().is_some_and(|p| std::fs::read(p).is_ok_and(|d| *d != *now)) {
            crate::app::post(|a| a.say("Some letters in this file are damaged. Saving changes them"));
        }
    }

    fn on_screen(&self) -> usize {
        ((self.area.h - 80.0) / self.row.max(1.0)).max(1.0) as usize
    }

    /// Each picked line a step in or out.
    fn shift_lines(&mut self, out: bool) {
        let step = edit::indent(&self.lines.text);
        let (a, b) = (self.at(self.from.min(self.to)), self.at(self.from.max(self.to)));
        let t = &self.lines.text;
        let start = memchr::memrchr(b'\n', &t[..a]).map_or(0, |i| i + 1);
        // A line of which nothing is picked stays.
        let b = if b > a && t[b - 1] == b'\n' { edit::before(t, b) } else { b };
        let end = memchr::memchr(b'\n', &t[b..]).map_or(t.len(), |i| b + i);
        let mut new = vec![];
        for (i, l) in t[start..end].split(|b| *b == b'\n').enumerate() {
            if i > 0 {
                new.push(b'\n');
            }
            if out {
                let n = if l.first() == Some(&b'\t') {
                    1
                } else {
                    l.iter().take(step.len().max(2)).take_while(|b| **b == b' ').count()
                };
                new.extend(&l[n..]);
            } else if l.is_empty() || l == b"\r" {
                new.extend(l);
            } else {
                new.extend(step);
                new.extend(l);
            }
        }
        let n = new.len();
        self.change(start..end, &new, How::Whole);
        self.from = self.spot_of(start);
        self.to = self.spot_of(start + n);
    }

    fn enter(&mut self) {
        let a = self.picked().map_or(self.at(self.to), |p| p.start);
        let t = &self.lines.text;
        let start = memchr::memrchr(b'\n', &t[..a]).map_or(0, |i| i + 1);
        let deep = t[start..a].iter().take_while(|b| matches!(b, b' ' | b'\t')).count();
        let mut new = [self.line_end(), &t[start..start + deep]].concat();
        // What opens something has its inside a step further in.
        if self.language.is_some() && a > start && matches!(t[a - 1], b'{' | b'[' | b'(') {
            new.extend(edit::indent(t));
        }
        self.history.split();
        self.put(&new, How::Typed);
    }

    /// Where the caret is in its line, in points: x, y, and how high.
    fn caret_in(&self, i: usize, l: &IDWriteTextLayout) -> (f32, f32, f32) {
        let r = self.lines.range(i);
        let bytes = &self.lines.text[r.start..r.start + self.to.1.min(r.len())];
        let n = String::from_utf8_lossy(bytes).encode_utf16().count();
        let (mut x, mut y, mut m) = (0.0, 0.0, DWRITE_HIT_TEST_METRICS::default());
        unsafe {
            let _ = l.HitTestTextPosition(n as u32, false, &mut x, &mut y, &mut m);
        }
        (x, y, m.height)
    }

    fn at_point(&self, i: usize, x: f32, y: f32) -> Option<Spot> {
        let l = &self.set.get(&i)?.layout;
        let (mut tail, mut inside, mut m) =
            (Default::default(), Default::default(), DWRITE_HIT_TEST_METRICS::default());
        unsafe {
            let _ = l.HitTestPoint(x, y, &mut tail, &mut inside, &mut m);
        }
        let n = m.textPosition as usize + if tail.as_bool() { m.length as usize } else { 0 };
        let r = self.lines.range(i);
        let text = String::from_utf8_lossy(&self.lines.text[r.clone()]);
        Some((i, from_utf16(&text, n).min(r.len())))
    }

    /// One row up or down, as it is seen: a long line can have many.
    fn row_step(&mut self, down: bool) {
        let i = self.to.0;
        let x;
        if let Some(s) = self.set.get(&i) {
            let (cx, cy, ch) = self.caret_in(i, &s.layout);
            x = self.goal.unwrap_or(cx);
            let y = if down { cy + ch * 1.5 } else { cy - ch * 0.5 };
            if y > 0.0 && y < metrics(&s.layout).height {
                if let Some(to) = self.at_point(i, x, y) {
                    self.to = to;
                }
                self.goal = Some(x);
                return;
            }
        } else {
            x = self.goal.unwrap_or(self.to.1 as f32 * self.letter);
        }
        let j = if down { i + 1 } else { i.wrapping_sub(1) };
        if j >= self.lines.len() {
            self.to = if down { (i, self.lines.range(i).len()) } else { (0, 0) };
            return;
        }
        let y = if down { 1.0 } else { self.set.get(&j).map_or(0.0, |s| metrics(&s.layout).height - 1.0) };
        self.to = self.at_point(j, x, y).unwrap_or_else(|| {
            // Not on the screen, so not set yet. All letters are as wide as another.
            let r = self.lines.range(j);
            let text = String::from_utf8_lossy(&self.lines.text[r.clone()]);
            let (mut at, mut column) = (0, 0.0);
            for c in text.chars() {
                let w = if c == '\t' { 4.0 - column % 4.0 } else { 1.0 };
                if (column + w / 2.0) * self.letter > x {
                    break;
                }
                column += w;
                at += c.len_utf8();
            }
            (j, at.min(r.len()))
        });
        self.goal = Some(x);
    }

    /// A key while the text is written in. False when it is none of these.
    fn edit_key(&mut self, key: u16, m: Mods) -> bool {
        let t = self.lines.text.clone();
        let at = self.at(self.to);
        let line = self.lines.range(self.to.0);
        let picked = self.picked();
        let to = match key {
            0x25 if picked.is_some() && !m.shift && !m.ctrl => picked.unwrap().start,
            0x27 if picked.is_some() && !m.shift && !m.ctrl => picked.unwrap().end,
            0x25 if m.ctrl => edit::word_before(&t, at),
            0x27 if m.ctrl => edit::word_after(&t, at),
            0x25 => edit::before(&t, at),
            0x27 => edit::after(&t, at),
            0x24 if m.ctrl => 0,
            0x23 if m.ctrl => t.len(),
            0x24 => {
                // First to where the words begin, then to the edge.
                let deep = t[line.clone()].iter().take_while(|b| matches!(b, b' ' | b'\t')).count();
                if self.to.1 == deep { line.start } else { line.start + deep }
            }
            0x23 => line.end,
            0x26 | 0x28 | 0x21 | 0x22 if m.ctrl => return false,
            0x26 | 0x28 | 0x21 | 0x22 => {
                let n = if key < 0x25 { self.on_screen().saturating_sub(1).max(1) } else { 1 };
                for _ in 0..n {
                    self.row_step(matches!(key, 0x28 | 0x22));
                }
                if !m.shift {
                    self.from = self.to;
                }
                (self.follow, self.rest) = (true, 0.0);
                self.history.split();
                return true;
            }
            0x08 | 0x2e => {
                drop(t);
                let r = picked.unwrap_or_else(|| {
                    let t = &self.lines.text;
                    match (key == 8, m.ctrl) {
                        (true, true) => edit::word_before(t, at)..at,
                        (true, false) => edit::before(t, at)..at,
                        (false, true) => at..edit::word_after(t, at),
                        (false, false) => at..edit::after(t, at),
                    }
                });
                self.change(r, b"", if m.ctrl { How::Whole } else { How::Erased });
                return true;
            }
            _ => {
                drop(t);
                match key {
                    0x0d => self.enter(),
                    0x09 if m.ctrl => return false,
                    0x09 if m.shift || self.from.0 != self.to.0 => self.shift_lines(m.shift),
                    0x09 => self.put(edit::indent(&self.lines.text), How::Typed),
                    0x5a if m.ctrl && !m.shift => {
                        let p = self.history.undo();
                        self.again(p);
                    }
                    0x59 | 0x5a if m.ctrl => {
                        let p = self.history.redo();
                        self.again(p);
                    }
                    0x58 if m.ctrl && picked.is_some() => {
                        if crate::files::copy_text(&String::from_utf8_lossy(&self.lines.text[picked.unwrap()])) {
                            self.put(b"", How::Whole);
                        }
                    }
                    0x56 if m.ctrl => {
                        let new = self.our_ends(&crate::files::paste_text().unwrap_or_default());
                        if self.lines.text.len() + new.len() > edit::MOST {
                            crate::app::post(|a| a.say("That is too much for one file here"));
                        } else if !new.is_empty() {
                            self.put(&new, How::Whole);
                        }
                    }
                    0x1b if self.finding => self.finding = false,
                    0x1b if picked.is_some() => self.from = self.to,
                    _ => return false,
                }
                return true;
            }
        };
        self.history.split();
        self.caret_to(to, m.shift);
        true
    }

    /// Moves the text so that the caret is seen.
    fn keep_seen(&mut self, st: &mut Stage) {
        let i = self.to.0;
        let room = (st.area.h - 72.0).max(self.row * 2.0);
        if i > self.top + self.on_screen() * 2 {
            (self.top, self.off) = (i.saturating_sub(self.on_screen() / 2), 0.0);
        } else if i < self.top {
            (self.top, self.off) = (i, 0.0);
        }
        let (l, _) = self.line(st, i);
        let (cx, cy, ch) = self.caret_in(i, &l);
        let mut y = cy - self.off;
        for j in self.top..i {
            y += self.height(st, j);
        }
        if y < 0.0 {
            self.scroll(st, y);
        } else if y + ch > room {
            self.scroll(st, y + ch - room);
        }
        if !self.form.2 {
            let w = self.form.0 - self.letter * 2.0;
            self.left = self.left.min((cx - self.letter * 2.0).max(0.0)).max(cx - w).max(0.0);
        }
    }

    fn replace_one(&mut self) {
        let Some(new) = self.with.as_ref().map(|f| f.text.clone()) else { return };
        if let Some(f) = self.found.get(self.at).copied() {
            let end = (f + self.field.text.len()).min(self.lines.text.len());
            self.change(f..end, new.as_bytes(), How::Whole);
            self.find();
            // On to the next one, and not into what was just put there.
            self.at = self.found.partition_point(|p| *p < f + new.len());
            if self.at >= self.found.len() {
                self.at = 0;
            }
            self.go_to_found();
        }
    }

    fn replace_all(&mut self) {
        let Some(new) = self.with.as_ref().map(|f| f.text.clone()) else { return };
        let all = find_all(&self.lines.text, &self.field.text, usize::MAX);
        let (Some(first), Some(last)) = (all.first().copied(), all.last().copied()) else { return };
        let n = self.field.text.len();
        let t = &self.lines.text;
        if t.len() + all.len() * new.len() > edit::MOST {
            return crate::app::post(|a| a.say("That is too much for one file here"));
        }
        let mut out = vec![];
        let mut from = first;
        for f in &all {
            out.extend(&t[from..*f]);
            out.extend(new.as_bytes());
            from = f + n;
        }
        self.change(first..last + n, &out, How::Whole);
        let many = crate::files::number_words(all.len() as u64);
        crate::app::post(move |a| a.say(&format!("Replaced {many}")));
    }

    fn state(&mut self, line: usize) -> u8 {
        let Some(l) = &self.language else { return 0 };
        // In a very large file a long comment is not worth reading everything before it.
        if self.lines.text.len() > 40_000_000 {
            return 0;
        }
        let (t, end) = (&self.lines.text[..], self.lines.starts[line] as usize);
        // Where the next place is at which something can begin that goes over several lines. Between them nothing has to be read.
        let mut next: Vec<(memchr::memmem::Finder, usize)> =
            l.openers().iter().map(|o| (memchr::memmem::Finder::new(*o), 0)).collect();
        let mut out = vec![];
        while self.states.len() <= line {
            let i = self.states.len() - 1;
            let (from, state) = (self.lines.starts[i] as usize, self.states[i]);
            let look = |f: &memchr::memmem::Finder| f.find(&t[from..end]).map_or(usize::MAX, |p| from + p);
            let place = if state == highlight::NORMAL {
                for (f, at) in next.iter_mut().filter(|n| n.1 < from || n.1 == 0) {
                    *at = look(f);
                }
                next.iter().map(|n| n.1).min().unwrap_or(usize::MAX)
            } else {
                l.end_of(state).map_or(from, |e| look(&memchr::memmem::Finder::new(e)))
            };
            let change = if place == usize::MAX { line } else { self.lines.line_of(place) };
            if change > i {
                self.states.resize(change + 1, state);
                continue;
            }
            out.clear();
            let s = l.state_after(&t[self.lines.range(i)], state, &mut out);
            self.states.push(s);
        }
        self.states[line]
    }

    fn line(&mut self, st: &mut Stage, i: usize) -> (IDWriteTextLayout, f32) {
        self.turn += 1;
        if let Some(s) = self.set.get_mut(&i) {
            s.used = self.turn;
            return (s.layout.clone(), s.height);
        }
        let state = self.state(i);
        let bytes = &self.lines.text[self.lines.range(i)];
        let text = String::from_utf8_lossy(bytes);
        let (width, size, wrap) = self.form;
        let layout = st.pen.g.fresh_layout(&text, Font::mono(size), if wrap { width } else { 1.0e6 }, wrap);
        unsafe {
            let _ = layout.SetIncrementalTabStop(self.letter * 4.0);
        }
        if let Some(l) = &self.language {
            let mut parts = vec![];
            l.read(bytes, state, &mut parts);
            let dark = st.pen.t.dark;
            if self.brushes.as_ref().is_none_or(|b| b.0 != dark) {
                let t = st.pen.t;
                let all = [t.comment, t.string, t.number, t.keyword, t.name].map(|c| unsafe {
                    let c = windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F { r: c.r, g: c.g, b: c.b, a: c.a };
                    st.pen.p.dc.CreateSolidColorBrush(&c, None).unwrap()
                });
                self.brushes = Some((dark, all.to_vec()));
            }
            let brushes = &self.brushes.as_ref().unwrap().1;
            let mut u = 0;
            let mut b = 0;
            for (s, e, c) in parts {
                let count =
                    |from: usize, to: usize| String::from_utf8_lossy(&bytes[from..to]).encode_utf16().count() as u32;
                u += count(b, s);
                let n = count(s, e);
                let which = match c {
                    Class::Comment => 0,
                    Class::String => 1,
                    Class::Number => 2,
                    Class::Keyword => 3,
                    Class::Name => 4,
                };
                unsafe {
                    let _ = layout.SetDrawingEffect(&brushes[which], DWRITE_TEXT_RANGE { startPosition: u, length: n });
                }
                u += n;
                b = e;
            }
        }
        let height = metrics(&layout).height.max(self.row);
        if self.set.len() > 800 {
            let old = self.turn - 400;
            self.set.retain(|_, s| s.used > old);
        }
        self.set.insert(i, Set { layout: layout.clone(), height, used: self.turn });
        (layout, height)
    }

    fn height(&mut self, st: &mut Stage, i: usize) -> f32 {
        if self.form.2 { self.line(st, i).1 } else { self.row }
    }

    fn scroll(&mut self, st: &mut Stage, by: f32) {
        self.off += by;
        while self.off < 0.0 {
            if self.top == 0 {
                (self.off, self.rest) = (0.0, 0.0);
                break;
            }
            self.top -= 1;
            self.off += self.height(st, self.top);
        }
        loop {
            let h = self.height(st, self.top);
            if self.off < h || self.top + 1 >= self.lines.len() {
                break;
            }
            self.off -= h;
            self.top += 1;
        }
        // Not past the end.
        let (mut i, mut have) = (self.lines.len(), 0.0);
        let room = self.area.h - 72.0;
        while i > 0 && have < room {
            i -= 1;
            have += self.height(st, i);
        }
        let over = (have - room).max(0.0);
        if i > self.top {
            return;
        }
        let end = if have < room { (0, 0.0) } else { (i, over) };
        if (self.top, self.off) > end {
            (self.top, self.off) = end;
            if self.rest > 0.0 {
                self.rest = 0.0;
            }
        }
    }

    fn gutter(&self, s: &Settings) -> f32 {
        if s.yes("numbers") && self.language.is_some() || (s.yes("numbers") && self.lines.len() > 1) {
            (self.lines.len().to_string().len().max(2) as f32 * self.letter + 28.0).round()
        } else {
            16.0
        }
    }

    fn spot(&mut self, st: &mut Stage, x: f32, y: f32) -> Spot {
        let x0 = self.area.x + self.gutter(st.s) - self.left;
        let mut top = self.area.y + 8.0 - self.off;
        let mut i = self.top;
        while i + 1 < self.lines.len() {
            let h = self.height(st, i);
            if y < top + h {
                break;
            }
            top += h;
            i += 1;
        }
        let (l, _) = self.line(st, i);
        let (mut tail, mut inside, mut m) =
            (Default::default(), Default::default(), DWRITE_HIT_TEST_METRICS::default());
        unsafe {
            let _ = l.HitTestPoint(x - x0, y - top, &mut tail, &mut inside, &mut m);
        }
        let n = m.textPosition as usize + if tail.as_bool() { m.length as usize } else { 0 };
        let text = String::from_utf8_lossy(&self.lines.text[self.lines.range(i)]);
        (i, from_utf16(&text, n).min(self.lines.range(i).len()))
    }

    fn picked(&self) -> Option<std::ops::Range<usize>> {
        let at = |s: Spot| self.lines.range(s.0).start + s.1;
        let (a, b) = (at(self.from.min(self.to)), at(self.from.max(self.to)));
        (a < b).then_some(a..b)
    }

    fn word(&mut self, s: Spot) {
        let r = self.lines.range(s.0);
        let b = &self.lines.text[r];
        let is = |c: u8| c.is_ascii_alphanumeric() || c == b'_' || c >= 128;
        let (mut a, mut e) = (s.1.min(b.len()), s.1.min(b.len()));
        while a > 0 && is(b[a - 1]) {
            a -= 1;
        }
        while e < b.len() && is(b[e]) {
            e += 1;
        }
        if a == e && e < b.len() {
            e += 1;
            while e < b.len() && b[e] & 0xc0 == 0x80 {
                e += 1;
            }
        }
        (self.from, self.to) = ((s.0, a), (s.0, e));
    }

    fn find(&mut self) {
        // Beside the window when there is a lot, and only the newest search counts.
        if self.lines.text.len() > 8 << 20 {
            let (text, what, name) = (self.lines.text.clone(), self.field.text.clone(), self.name.clone());
            std::thread::spawn(move || {
                let found = find_all(&text, &what, 100_000);
                crate::app::post(move |a| {
                    if let Some(v) = a.view.as_mut().and_then(|v| v.as_any().downcast_mut::<TextView>())
                        && v.field.text == what
                        && v.name == name
                        && Arc::ptr_eq(&v.lines.text, &text)
                    {
                        v.show_found(found);
                    }
                });
            });
            return;
        }
        self.show_found(find_all(&self.lines.text, &self.field.text, 100_000));
    }

    fn show_found(&mut self, found: Vec<usize>) {
        self.found = found;
        let here = self.lines.range(self.top).start;
        self.at = self.found.partition_point(|f| *f < here).min(self.found.len().saturating_sub(1));
        self.go_to_found();
    }

    fn go_to_found(&mut self) {
        if let Some(f) = self.found.get(self.at) {
            let line = self.lines.line_of(*f);
            let s = f - self.lines.range(line).start;
            self.from = (line, s);
            self.to = (line, (s + self.field.text.len()).min(self.lines.range(line).len()));
            self.look = line + 1;
        }
    }
}

/// One step larger or smaller.
pub fn other_size(s: &Settings, larger: bool) -> String {
    let (all, now) = ([10, 12, 14, 16, 18, 20, 24, 28, 32, 40, 48], s.number("text-size") as i32);
    let next = if larger { all.iter().find(|a| **a > now) } else { all.iter().rfind(|a| **a < now) };
    next.unwrap_or(&now).to_string()
}

/// Everywhere the words are, large and small letters alike.
pub fn find_all(text: &[u8], what: &str, most: usize) -> Vec<usize> {
    let w = what.as_bytes();
    if w.is_empty() || w.len() > text.len() || most == 0 {
        return vec![];
    }
    // The letter that is seldom in this text is looked for, and around it all the others.
    let mut key = 0;
    if text.len() > 1 << 16 && what.is_ascii() {
        let mut many = [0u32; 256];
        for i in 0..16 {
            text[text.len() / 16 * i..][..1024].iter().for_each(|b| many[*b as usize] += 1);
        }
        let both = |b: u8| match (b.to_ascii_lowercase(), b.to_ascii_uppercase()) {
            (a, b) if a == b => many[a as usize],
            (a, b) => many[a as usize] + many[b as usize],
        };
        key = (0..w.len()).min_by_key(|i| both(w[*i])).unwrap_or(0);
    }
    let last = text.len() - w.len() + 1;
    if last <= SHARE * 2 {
        return find_in(text, what, key, 0..last, most);
    }
    let mut out: Vec<usize> = vec![];
    let shares: Vec<_> = (0..last).step_by(SHARE).map(|a| a..(a + SHARE).min(last)).collect();
    // What is everywhere is found often enough right at the beginning, so it starts with a few.
    let (mut rest, mut many) = (&shares[..], 2);
    while !rest.is_empty() {
        let some;
        (some, rest) = rest.split_at(many.min(rest.len()));
        many = (many * 4).min(64);
        let all: Vec<_> = some.par_iter().map(|r| find_in(text, what, key, r.clone(), most)).collect();
        for (r, mut found) in some.iter().zip(all) {
            // One that began in the piece before may reach into this one.
            let free = out.last().map_or(0, |l| l + w.len());
            if found.first().is_some_and(|f| *f < free) {
                found = find_in(text, what, key, free.min(r.end)..r.end, most);
            }
            out.extend(found);
            if out.len() >= most {
                out.truncate(most);
                return out;
            }
        }
    }
    out
}

/// Those that begin in this piece. `key` says which of the letters is looked for.
fn find_in(text: &[u8], what: &str, key: usize, r: std::ops::Range<usize>, most: usize) -> Vec<usize> {
    let w = what.as_bytes();
    if !what.is_ascii() {
        let part = &text[r.start..(r.end + w.len() - 1).min(text.len())];
        return memchr::memmem::find_iter(part, w).take(most).map(|i| r.start + i).collect();
    }
    let (mut out, mut next) = (vec![], 0);
    let mut look = |at: usize| {
        let i = r.start + at;
        if i >= next && text[i..i + w.len()].eq_ignore_ascii_case(w) {
            out.push(i);
            next = i + w.len();
        }
        out.len() < most
    };
    let (a, b) = (w[key].to_ascii_lowercase(), w[key].to_ascii_uppercase());
    let part = &text[r.start + key..r.end + key];
    if a == b {
        memchr::memchr_iter(a, part).all(&mut look);
    } else {
        memchr::memchr2_iter(a, b, part).all(&mut look);
    }
    out
}

fn guess(t: &[u8]) -> Option<Language> {
    let head = String::from_utf8_lossy(&t[..t.len().min(300)]).trim_start().to_string();
    let name = if head.starts_with("#!") {
        if head.contains("python") {
            "a.py"
        } else if head.contains("node") {
            "a.js"
        } else {
            "a.sh"
        }
    } else if head.starts_with("<?xml") || head.starts_with("<!DOCTYPE") || head.starts_with("<html") {
        "a.xml"
    } else if (head.starts_with('{') || head.starts_with('[')) && head.contains('"') {
        "a.json"
    } else {
        return None;
    };
    highlight::language(name)
}

impl View for TextView {
    fn paint(&mut self, st: &mut Stage) {
        self.area = st.area;
        let size = st.s.number("text-size");
        self.letter = st.pen.g.width("0000000000", Font::mono(size)) / 10.0;
        self.row = metrics(&st.pen.g.layout("0", Font::mono(size), 100.0, false, Align::Left)).height;
        let gutter = self.gutter(st.s);
        let form = ((st.area.w - gutter - 20.0).max(40.0).floor(), size, st.s.yes("wrap"));
        if form != self.form || self.brushes.as_ref().is_some_and(|b| b.0 != st.pen.t.dark) {
            self.form = form;
            self.set.clear();
            self.left = 0.0;
        }
        if self.look > 0 {
            let line = std::mem::take(&mut self.look) - 1;
            let below = self.top + (self.area.h / self.row * 0.8) as usize;
            if line < self.top || line >= below {
                (self.top, self.off, self.rest) =
                    (line.saturating_sub((self.area.h / self.row / 3.0) as usize), 0.0, 0.0);
            }
        }
        if self.selecting {
            let (x, y) = self.mouse;
            let out = if y < st.area.y { y - st.area.y } else { (y - st.area.bottom()).max(0.0) };
            if out != 0.0 {
                self.scroll(st, out * st.pen.ui.dt * 12.0);
                st.pen.ui.again = true;
            }
            self.to = self.spot(st, x, y);
        }
        if std::mem::take(&mut self.follow) && !self.selecting {
            self.keep_seen(st);
        }
        let by = if st.pen.ui.glide { self.rest * (1.0 - (-st.pen.ui.dt * 38.0).exp()) } else { self.rest };
        let by = if self.rest.abs() < 0.5 { self.rest } else { by };
        self.rest -= by;
        self.scroll(st, by);
        if self.rest != 0.0 {
            st.pen.ui.again = true;
        }
        if self.lines.text.is_empty() && !self.editing {
            st.say("", "The file is empty.");
        }
        let picked = self.picked();
        st.pen.p.clip(st.area);
        let mut y = st.area.y + 8.0 - self.off;
        let x = st.area.x + gutter - self.left;
        let mut i = self.top;
        while i < self.lines.len() && y < st.area.bottom() {
            let (l, h) = self.line(st, i);
            let r = self.lines.range(i);
            let mark = |st: &Stage, a: usize, b: usize, c| {
                let text = String::from_utf8_lossy(&self.lines.text[r.clone()]).into_owned();
                let u = |n: usize| text.get(..n).unwrap_or(&text).encode_utf16().count() as u32;
                let (a, b) = (u(a), u(b));
                let mut boxes = [DWRITE_HIT_TEST_METRICS::default(); 64];
                let mut n = 0;
                if unsafe { l.HitTestTextRange(a, b - a, x, y, Some(&mut boxes), &mut n) }.is_ok() {
                    for b in &boxes[..n as usize] {
                        st.pen.p.fill(rect(b.left, b.top, b.width.max(1.0), b.height), c);
                    }
                }
            };
            if self.finding && !self.field.text.is_empty() {
                let n = self.field.text.len();
                let from = self.found.partition_point(|f| f + n <= r.start);
                for f in self.found[from..].iter().take_while(|f| **f < r.end) {
                    mark(st, f.saturating_sub(r.start), (f + n - r.start).min(r.len()), st.pen.t.mark);
                }
            }
            if let Some(p) = &picked {
                let end = self.lines.starts.get(i + 1).map_or(self.lines.text.len(), |s| *s as usize);
                if p.start < end && p.end > r.start {
                    let (a, b) = (p.start.max(r.start) - r.start, p.end.min(r.end).max(r.start) - r.start);
                    let c = st.pen.t.accent.alpha(0.35);
                    if b > a {
                        mark(st, a, b, c);
                    } else {
                        // An empty line that is picked too
                        st.pen.p.fill(rect(x, y, self.letter, self.row), c);
                    }
                }
            }
            st.pen.p.layout(&l, x, y, st.pen.t.text);
            if self.editing && i == self.to.0 {
                let (cx, cy, ch) = self.caret_in(i, &l);
                let wide = (1.5 * st.pen.p.scale).round().max(1.0) / st.pen.p.scale;
                if cx >= self.left - 1.0 {
                    st.pen.p.fill(rect((x + cx).round(), y + cy, wide, ch.max(self.row * 0.8)), st.pen.t.text);
                }
            }
            if gutter > 20.0
                && let Some(n) = self.lines.number(i)
            {
                if self.left > 0.0 {
                    st.pen.p.fill(rect(st.area.x, y, gutter - 6.0, h), st.pen.t.page);
                }
                let r = rect(st.area.x, y, gutter - 16.0, self.row);
                st.pen.p.text(st.pen.g, &n.to_string(), Font::mono(size), r, Align::Right, st.pen.t.muted);
            }
            y += h;
            i += 1;
        }
        st.pen.p.unclip();
        // By lines, because how high all of them are nobody knows before they were set.
        let fits = self.top == 0 && self.off == 0.0 && i == self.lines.len() && y <= st.area.bottom();
        let shown = ((i - self.top) as f32 - 1.0).max(1.0);
        let h = self.height(st, self.top);
        let mut at = (self.top as f32 + self.off / h) * st.area.h / shown;
        let all = (self.lines.len() as f32 + 1.0) * st.area.h / shown;
        if !fits && st.pen.scrollbar("text scroll", st.area, &mut at, all) {
            let line = at * shown / st.area.h;
            self.top = (line as usize).min(self.lines.len() - 1);
            self.off = line.fract() * self.height(st, self.top);
            self.rest = 0.0;
            self.scroll(st, 0.0);
        }
        if self.selecting
            || (st.pen.ui.hot == 0 && st.pen.ui.x > st.area.x + gutter && st.area.has(st.pen.ui.x, st.pen.ui.y))
        {
            st.pen.ui.cursor = Cursor::Text;
        }
        if self.finding {
            let count = if self.found.is_empty() { 0 } else { self.at + 1 };
            let many = self.found.len();
            match find_bar(st, &mut self.field, count, many) {
                Some(Find::Changed) => self.find(),
                Some(Find::Step(d)) if many > 0 => {
                    self.at = (self.at as i64 + d as i64).rem_euclid(many as i64) as usize;
                    self.go_to_found();
                    st.pen.ui.again = true;
                }
                Some(Find::Close) => {
                    self.finding = false;
                    st.pen.ui.focus = 0;
                }
                _ => {}
            }
            if self.editing && self.with.is_some() {
                self.replace_bar(st);
            }
        }
    }

    fn bar(&mut self, st: &mut Stage) {
        let sizes = ["12", "14", "16", "18", "20", "24"]
            .iter()
            .map(|s| Item {
                on: st.s.text("text-size") == *s,
                ..item(' ', s, "", Cmd::SetText("text-size".into(), s.to_string()))
            })
            .collect();
        let wrap = st.s.yes("wrap");
        let mut tools = vec![
            tool(icons::LEFT, "Previous (Ctrl+Page up)", Cmd::Step(-1)),
            tool(icons::RIGHT, "Next (Ctrl+Page down)", Cmd::Step(1)),
            Tool::Line,
            tool(icons::SEARCH, "Find (Ctrl+F)", Cmd::Find),
            Tool::Button { icon: icons::WRAP, name: "Break long lines (W)", on: wrap, enabled: true, cmd: Cmd::Wrap },
            Tool::Words {
                text: st.s.text("text-size").to_string(),
                width: 40.0,
                name: "Text size",
                cmd: Cmd::Menu(sizes, Rect::default()),
            },
        ];
        if crate::files::kind_by_name(std::path::Path::new(&self.name))
            .is_some_and(|k| !matches!(k, crate::files::Kind::Text))
        {
            tools.push(tool(icons::PICTURE, "Show it as it is meant", Cmd::AsPicture));
        }
        if self.history.unsaved() {
            tools.push(tool(icons::SAVE, "Save (Ctrl+S)", Cmd::SaveCopy));
        }
        tools.push(tool(icons::MORE, "More", Cmd::More(Rect::default())));
        st.tools(tools);
    }

    fn press(&mut self, x: f32, y: f32, m: Mods, clicks: u32) {
        self.mouse = (x, y);
        (self.rest, self.goal) = (0.0, None);
        self.history.split();
        // Without drawing, the place is only known the next time. So it is worked out from what is set.
        let s = self.quick_spot(x, y);
        match clicks {
            2 => self.word(s),
            3 => (self.from, self.to) = ((s.0, 0), (s.0, self.lines.range(s.0).len())),
            _ => {
                if !m.shift {
                    self.from = s;
                }
                self.to = s;
                self.selecting = true;
            }
        }
    }

    fn drag(&mut self, x: f32, y: f32) {
        self.mouse = (x, y);
    }

    fn release(&mut self) {
        self.selecting = false;
    }

    fn wheel(&mut self, _x: f32, _y: f32, dx: f32, dy: f32, m: Mods, s: &Settings) -> Option<Cmd> {
        if m.ctrl {
            return Some(Cmd::SetText("text-size".into(), other_size(s, dy > 0.0)));
        }
        let across = if m.shift { dy } else { dx };
        if across != 0.0 && !self.form.2 {
            let most = (self.lines.longest as f32 * self.letter - self.form.0 + 40.0).max(0.0);
            self.left = (self.left - across * 80.0).clamp(0.0, most);
            return None;
        }
        self.rest -= dy * self.row * 4.0;
        None
    }

    fn spot(&self) -> Option<(f64, f64)> {
        // A log that is read at its end stays at its end.
        let end = self.top + (self.area.h / self.row.max(1.0)) as usize + 2 >= self.lines.len();
        Some((if end && self.top > 0 { f64::MAX } else { self.top as f64 }, self.off as f64))
    }

    fn go_to_spot(&mut self, spot: (f64, f64)) {
        (self.top, self.off) = ((spot.0 as usize).min(self.lines.len() - 1), spot.1 as f32);
        self.to = (self.top, 0);
        self.from = self.to;
    }

    fn here(&self) -> Option<Here> {
        let at = |s: Spot| self.lines.range(s.0).start + s.1;
        let (from, to) = self.picked().map_or((at((self.top, 0)), None), |p| (p.start, Some(p.end)));
        let end = to.unwrap_or(from + 600).min(self.lines.text.len());
        let words = String::from_utf8_lossy(&self.lines.text[from..end]).into_owned();
        Some(Here { words, part: from as f64 / self.lines.text.len().max(1) as f64, picked: to.is_some() })
    }

    fn go_here(&mut self, h: &Here) {
        let r = h.find(&String::from_utf8_lossy(&self.lines.text)).unwrap_or_else(|| {
            let at = (h.part * self.lines.text.len() as f64) as usize;
            at..at
        });
        self.to = self.spot_of(r.end);
        self.from = self.spot_of(r.start);
        if !h.picked {
            self.to = self.from;
        }
        self.top = self.from.0.saturating_sub(if h.picked { 5 } else { 0 });
        self.off = 0.0;
    }

    fn edits(&self) -> bool {
        self.editing
    }

    fn unsaved(&self) -> bool {
        self.history.unsaved()
    }

    fn forget(&mut self) {
        self.history.is_saved();
    }

    fn save(&mut self, to: Option<&Path>) -> Result<&'static str, String> {
        let Some(path) = to.or(self.path.as_deref()) else { return Err("There is no file to save it in".into()) };
        let (mut data, fits) = edit::encode(&self.lines.text, self.lines.encoding, self.bom);
        if !fits {
            (data, _) = edit::encode(&self.lines.text, "UTF-8", true);
        }
        edit::write_over(path, &data).map_err(|e| match e.raw_os_error() {
            Some(32 | 33) => "Another program has it open. Close it there and save again.".to_string(),
            Some(112) => "There is no room left on this drive.".to_string(),
            _ => "Windows does not let this file be changed. Save it in another place with Ctrl+Shift+S.".to_string(),
        })?;
        if !fits {
            (self.lines.encoding, self.bom) = ("UTF-8", true);
        }
        if to.is_none() {
            self.history.is_saved();
        }
        Ok(if fits { "Saved" } else { "Saved as UTF-8, because it has letters the old way can't write" })
    }

    fn typed(&mut self, c: char) {
        self.say_why_not();
        if self.editing && self.lines.text.len() < edit::MOST {
            if c == ' ' {
                self.history.split();
            }
            self.put(c.encode_utf8(&mut [0; 4]).as_bytes(), How::Typed);
        }
    }

    fn key(&mut self, key: u16, m: Mods) -> bool {
        if self.editing && self.edit_key(key, m) {
            return true;
        }
        let page = self.area.h - 2.0 * self.row;
        match key {
            0x21 | 0x22 if m.ctrl => return false,
            0x26 => self.rest -= self.row * 2.0,
            0x28 => self.rest += self.row * 2.0,
            0x21 => self.rest -= page,
            0x22 => self.rest += page,
            0x20 => self.rest += if m.shift { -page } else { page },
            0x24 => (self.top, self.off, self.rest) = (0, 0.0, 0.0),
            0x23 => (self.top, self.off, self.rest) = (self.lines.len() - 1, 0.0, 0.0),
            0x41 if m.ctrl => {
                self.from = (0, 0);
                let last = self.lines.len() - 1;
                self.to = (last, self.lines.range(last).len());
            }
            0x1b if self.finding => self.finding = false,
            0x1b if self.picked().is_some() => self.from = self.to,
            _ => return false,
        }
        true
    }

    fn cmd(&mut self, c: &Cmd, _hwnd: HWND, s: &mut Settings) -> bool {
        match c {
            Cmd::Copy => {
                let Some(p) = self.picked() else { return false };
                crate::files::copy_text(&String::from_utf8_lossy(&self.lines.text[p]));
                crate::app::post(|a| a.say("Copied"));
            }
            Cmd::Edit => self.say_why_not(),
            Cmd::Replace => {
                self.say_why_not();
                self.with.get_or_insert_default();
                return self.cmd(&Cmd::Find, _hwnd, s);
            }
            Cmd::Find => {
                self.finding = true;
                if let Some(p) = self.picked().filter(|p| p.len() < 200) {
                    let t = String::from_utf8_lossy(&self.lines.text[p]).into_owned();
                    if !t.contains('\n') {
                        self.field.set(&t);
                        self.find();
                    }
                }
                self.field.anchor = 0;
                self.field.caret = self.field.text.len();
                crate::app::post(|a| a.ui.focus = id("find"));
            }
            Cmd::FindNext(d) if !self.found.is_empty() => {
                self.at = (self.at as i64 + *d as i64).rem_euclid(self.found.len() as i64) as usize;
                self.go_to_found();
            }
            Cmd::Wrap => {
                s.set("wrap", if s.yes("wrap") { "no" } else { "yes" });
            }
            Cmd::Zoom(z) => {
                s.set("text-size", &other_size(s, *z > 1.0));
            }
            Cmd::Fit => {
                s.set("text-size", "14");
            }
            _ => return false,
        }
        true
    }

    fn menu(&self) -> Vec<Item> {
        vec![
            item(icons::SAVE, "Save", "Ctrl+S", Cmd::SaveCopy),
            item(' ', "Save as...", "Ctrl+Shift+S", Cmd::SetText("save".into(), "as".into())),
            line(),
            item(icons::SEARCH, "Find...", "Ctrl+F", Cmd::Find),
            item(' ', "Replace...", "Ctrl+H", Cmd::Replace),
            item(icons::TABLE, "Show the bytes", "", Cmd::AsBytes),
        ]
    }

    fn facts(&self) -> Vec<(String, String)> {
        let n = self.lines.len() - self.lines.pieces.len();
        vec![
            ("Lines".into(), crate::files::number_words(n as u64)),
            ("Written in".into(), self.lines.encoding.to_string()),
        ]
    }

    fn hides_bar(&self) -> bool {
        false
    }

    fn renew(&mut self, _carry: Carry) {
        self.set.clear();
        self.brushes = None;
    }

    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

impl TextView {
    /// Under the bar that finds: what to put there instead.
    fn replace_bar(&mut self, st: &mut Stage) {
        let w = 340f32.min(st.area.w - 24.0);
        let r = rect(st.area.right() - w - 20.0, st.area.y + 52.0, w, 40.0);
        st.pen.p.round(r, 8.0, st.pen.t.popup);
        st.pen.ui.ground(r, "Replace");
        let f = rect(r.x + 4.0, r.y + 4.0, w - 8.0 - 148.0, 32.0);
        let mut field = self.with.take().unwrap_or_default();
        let a = st.pen.field("replace with", &mut field, f, "Replace with");
        self.with = Some(field);
        let one = st.pen.button("replace", "Replace", rect(f.right() + 4.0, f.y, 80.0, 32.0), false);
        let all = st.pen.button("replace all", "All", rect(f.right() + 88.0, f.y, 60.0, 32.0), false);
        if a.enter || one {
            self.replace_one();
        } else if all {
            self.replace_all();
        }
        if a.enter || one || all {
            st.pen.ui.again = true;
        }
    }

    fn quick_spot(&mut self, x: f32, y: f32) -> Spot {
        let mut top = self.area.y + 8.0 - self.off;
        let mut i = self.top;
        while i + 1 < self.lines.len() {
            let h = self.set.get(&i).map_or(self.row, |s| s.height);
            if y < top + h {
                break;
            }
            top += h;
            i += 1;
        }
        let Some(s) = self.set.get(&i) else { return (i, 0) };
        let (mut tail, mut inside, mut m) =
            (Default::default(), Default::default(), DWRITE_HIT_TEST_METRICS::default());
        let gutter = self.area.w - self.form.0 - 20.0;
        unsafe {
            let _ = s.layout.HitTestPoint(
                x - (self.area.x + gutter.floor() - self.left),
                y - top,
                &mut tail,
                &mut inside,
                &mut m,
            );
        }
        let n = m.textPosition as usize + if tail.as_bool() { m.length as usize } else { 0 };
        let text = String::from_utf8_lossy(&self.lines.text[self.lines.range(i)]);
        (i, from_utf16(&text, n).min(self.lines.range(i).len()))
    }
}

pub enum Find {
    Changed,
    Step(i32),
    Close,
}

/// The same small bar at the top right for everything that has words.
pub fn find_bar(st: &mut Stage, field: &mut Field, at: usize, many: usize) -> Option<Find> {
    let w = 340f32.min(st.area.w - 24.0);
    let r = rect(st.area.right() - w - 20.0, st.area.y + 8.0, w, 40.0);
    st.pen.p.round(r, 8.0, st.pen.t.popup);
    st.pen.ui.ground(r, "Find");
    let words = if field.text.is_empty() {
        String::new()
    } else if many == 0 {
        // It is still looking.
        if at == usize::MAX { "..." } else { "None" }.into()
    } else {
        format!("{at} of {many}")
    };
    let mut out = None;
    let f = rect(r.x + 4.0, r.y + 4.0, w - 8.0 - 96.0 - 68.0, 32.0);
    let a = st.pen.field("find", field, f, "Find");
    if a.changed {
        out = Some(Find::Changed);
    } else if a.enter {
        out = Some(Find::Step(if a.back { -1 } else { 1 }));
    }
    st.pen.p.text(st.pen.g, &words, SMALL, rect(f.right() + 4.0, r.y, 60.0, 40.0), Align::Center, st.pen.t.quiet);
    let x = r.right() - 100.0;
    let some = many > 0;
    if st.pen.icon_button("find up", icons::UP, rect(x, r.y + 4.0, 32.0, 32.0), "Previous (Shift+F3)", false, some) {
        out = Some(Find::Step(-1));
    }
    if st.pen.icon_button("find down", icons::DOWN, rect(x + 32.0, r.y + 4.0, 32.0, 32.0), "Next (F3)", false, some) {
        out = Some(Find::Step(1));
    }
    if st.pen.icon_button("find close", icons::CLOSE, rect(x + 64.0, r.y + 4.0, 32.0, 32.0), "Close (Esc)", false, true)
    {
        out = Some(Find::Close);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_and_pieces() {
        let l = Lines::new(b"a\r\n\nbc".to_vec(), "");
        assert_eq!(l.len(), 3);
        assert_eq!((l.range(0), l.range(1), l.range(2)), (0..1, 3..3, 4..6));
        let long = Lines::new([vec![b'x'; 9000], b"\ny".to_vec()].concat(), "");
        assert_eq!(long.len(), 4);
        assert_eq!((long.number(0), long.number(1), long.number(2), long.number(3)), (Some(1), None, None, Some(2)));
        assert_eq!(Lines::new(vec![], "").len(), 1);
        // Never through the middle of a letter.
        let wide = Lines::new("é".repeat(5000).into_bytes(), "");
        assert!((0..wide.len()).all(|i| std::str::from_utf8(&wide.text[wide.range(i)]).is_ok()));
    }

    #[test]
    fn changed_lines_are_as_if_read_anew() {
        let long = "é".repeat(5000);
        let mut l = Lines::new(format!("one\r\ntwo\n{long}\nend").into_bytes(), "");
        let mut seed = 7usize;
        let mut next = |n: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        for _ in 0..600 {
            let n = l.text.len();
            let mut a = next(n + 1);
            let mut b = (a + if next(9) == 0 { next(9000) } else { next(12) }).min(n);
            let inside = |i: usize| i < n && l.text[i] & 0xc0 == 0x80;
            while inside(a) {
                a -= 1;
            }
            while inside(b) {
                b += 1;
            }
            let new = [&b"x"[..], b"\n", b"", b"\r\n\n", "ü".as_bytes(), &[b'y'; 4100], b"a\nb\nc"][next(7)];
            l.replace(a..b, new);
            let fresh = Lines::new(l.text.to_vec(), "");
            assert_eq!((&l.starts, &l.pieces), (&fresh.starts, &fresh.pieces));
        }
    }

    #[test]
    fn encodings() {
        assert_eq!(read_text(b"\xff\xfea\0b\0".to_vec()).0, b"ab");
        assert_eq!(read_text("plain é".as_bytes().to_vec()).1, "UTF-8");
        assert_eq!(read_text(b"a\0b\0c\0d\0".to_vec()).0, b"abcd");
        assert_ne!(read_text(b"caf\xe9".to_vec()).1, "UTF-8");
    }

    #[test]
    fn finding() {
        assert_eq!(find_all(b"Aa aA b", "aa", 10), [0, 3]);
        assert_eq!(find_all(b"aaa", "", 10), Vec::<usize>::new());
        assert_eq!(find_all(b"a", "ab", 10), Vec::<usize>::new());
    }

    fn some(n: usize, parts: &[&[u8]]) -> Vec<u8> {
        let (mut seed, mut out) = (11usize, vec![]);
        while out.len() < n {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            out.extend_from_slice(parts[(seed >> 33) % parts.len()]);
        }
        out
    }

    #[test]
    fn several_threads_find_the_same_lines() {
        let long = [b'x'; 9000];
        let wide = "é".repeat(3000).into_bytes();
        for (parts, tail) in [
            (vec![&b"word "[..], b"\n", b"\r\n", b"another"], &b""[..]),
            (vec![b"a\n", &long, &wide], b"\n"),
            (vec![&long, &wide], b"z"),
            (vec![b"\n"], b""),
        ] {
            let t = [&some(SHARE * 3 + 77, &parts), tail].concat();
            let (l, one) = (Lines::new(t.clone(), ""), lines_of(&t, 0..t.len()));
            assert!(l.starts == one.starts && l.pieces == one.pieces && l.longest == one.longest);
        }
        // The last piece would be empty.
        let t = [vec![b'a'; SHARE + 5], b"\n".to_vec()].concat();
        assert_eq!(Lines::new(t.clone(), "").starts, lines_of(&t, 0..t.len()).starts);
    }

    #[test]
    fn several_threads_find_the_same_words() {
        fn slow(text: &[u8], what: &str, most: usize) -> Vec<usize> {
            let w = what.as_bytes();
            if !what.is_ascii() {
                return memchr::memmem::find_iter(text, w).take(most).collect();
            }
            let (mut out, mut i) = (vec![], 0);
            while i + w.len() <= text.len() && out.len() < most {
                if text[i..i + w.len()].eq_ignore_ascii_case(w) {
                    out.push(i);
                    i += w.len();
                } else {
                    i += 1;
                }
            }
            out
        }
        let t = some(SHARE * 3 + 99, &[b"ab", b"AB", b"aa", b"Zero 10:59", b"\n", "éé".as_bytes(), b"a"]);
        for what in ["a", "ab", "aaa", "aAaAaAa", "0 10:59", "zero", "éé", "ééé", "b\na", "nothing", "9"] {
            for most in [1, 1000, usize::MAX] {
                assert!(find_all(&t, what, most) == slow(&t, what, most), "{what} {most}");
            }
        }
        let same = vec![b'a'; SHARE * 3 + 5];
        assert!(find_all(&same, "aaaaaaa", usize::MAX) == slow(&same, "aaaaaaa", usize::MAX));
    }

    #[test]
    fn large_files_are_read_as_before() {
        fn before(data: &[u8], e: &'static encoding_rs::Encoding) -> Vec<u8> {
            e.decode_without_bom_handling(data).0.into_owned().into_bytes()
        }
        let words = some(SHARE * 2, &["plain ".as_bytes(), "é".as_bytes(), "日本".as_bytes(), "👍🏽".as_bytes(), b"\n"]);
        let units: Vec<u16> = String::from_utf8_lossy(&words).encode_utf16().collect();
        for (e, little) in [(encoding_rs::UTF_16LE, true), (encoding_rs::UTF_16BE, false)] {
            let mut d: Vec<u8> =
                units.iter().flat_map(|u| if little { u.to_le_bytes() } else { u.to_be_bytes() }).collect();
            assert!(from_wide(&d, e) == words);
            // Halves without the other half, everywhere, and half a letter at the end.
            for i in (1..d.len()).step_by(7001) {
                d[i] = 0xd8 | i as u8 & 7;
            }
            d.push(0xd8);
            assert!(from_wide(&d, e) == before(&d, e));
            let halves = vec![0xd8; SHARE + 1];
            assert!(from_wide(&halves, e) == before(&halves, e));
        }
        let odd = some(SHARE * 2, &[b"abc", b"\xe9", b"\x81", b"\xff", b"\x8f\xa1"]);
        for e in [encoding_rs::WINDOWS_1252, encoding_rs::SHIFT_JIS, encoding_rs::GBK, encoding_rs::EUC_KR] {
            assert!(from_old(&odd, e) == before(&odd, e));
        }
        assert!(is_utf8(&words));
        for at in [SHARE - 1, SHARE, SHARE + 1, words.len() - 1] {
            let mut bad = words.clone();
            bad[at] = 0xff;
            assert!(!is_utf8(&bad));
            bad[at] = 0x80;
            assert_eq!(is_utf8(&bad), std::str::from_utf8(&bad).is_ok());
        }
    }

    #[test]
    fn a_large_file_in_one_piece() {
        let f = std::env::temp_dir().join(format!("oddviewer-large-{}.txt", std::process::id()));
        for n in [0, 5, (8 << 20) + 1, 16 << 20, (25 << 20) + 4321] {
            let d = some(n, &[b"one", b"two\n", b"three 3"]);
            std::fs::write(&f, &d).unwrap();
            assert!(read_file(&f).unwrap() == d);
        }
        std::fs::remove_file(&f).unwrap();
        assert!(read_file(&f).is_err());
    }

    #[test]
    fn jumping_to_a_line_gives_its_colors() {
        let all: [&[u8]; 24] = [
            b"/*", b"*/", b"\"\"\"", b"'''", b"`", b"\"", b"'", b"\\", b"//", b"#", b"--[[", b"]]", b"<!--", b"-->",
            b"<a b", b">", b"--", b"word ", b" ", b"\n", b"\r\n", b"\n", b"{-", b"-}",
        ];
        for name in ["a.rs", "a.py", "a.js", "a.java", "a.lua", "a.html", "a.json", "a.ini", "a.hs", "a.log", "a.diff"]
        {
            let mut t = some(60_000, &all);
            t.extend([b'y'; PIECE - 1]);
            t.extend(b"/*`<!--");
            t.extend([b'y'; PIECE]);
            t.extend(some(5000, &all[17..]));
            let mut v = TextView::new(t, name);
            let l = highlight::language(name).unwrap();
            let mut states = vec![0];
            for i in 0..v.lines.len() {
                states.push(l.read(&v.lines.text[v.lines.range(i)], states[i], &mut vec![]));
            }
            states.pop();
            // A few at a time, and all at once.
            for i in (0..v.lines.len()).step_by(97).chain([v.lines.len() - 1]) {
                assert_eq!(v.state(i), states[i], "{name} {i}");
            }
            assert!(v.states == states, "{name}");
            v.states.truncate(1);
            v.state(states.len() - 1);
            assert!(v.states == states, "{name}");
        }
    }
}
