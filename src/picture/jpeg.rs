//! Reads a JPEG on all cores. Its points are one long row of bits, in which nobody knows where the next block begins
//! before all blocks before it were read. But whoever starts anywhere in it soon falls into step with the real blocks.
//! So each core looks for the blocks in a part of its own, and where two parts meet it is checked that they agree.
//! Then the picture is cut into strips that are JPEGs of their own, and the usual decoder reads them all at once.
//! What is unusual or damaged is not touched here: then there is no answer, and it is read in one piece.

use rayon::prelude::*;
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::options::DecoderOptions;

/// Where a group of blocks begins, in bits, and by how much it changes the brightness of each color.
#[derive(Clone, Copy)]
struct Mark {
    at: u32,
    by: [i16; 3],
}

/// The first bits of a code give how many bits it has together with the number behind it, and what it means.
const FIRST: u32 = 11;

struct Codes {
    /// Bits of code and number, bits of the code, and its meaning. Zero where the code is longer than `FIRST`.
    quick: Vec<[u8; 4]>,
    /// For each length the first code after those of this length, filled up to 16 bits, and where its meaning is.
    ends: [(u32, i32); 17],
    means: Vec<u8>,
    /// The code of each meaning, with its length.
    of: Vec<(u16, u8)>,
}

impl Codes {
    fn new(counts: &[u8], means: &[u8]) -> Option<Codes> {
        let mut c =
            Codes { quick: vec![[0; 4]; 1 << FIRST], ends: [(0, 0); 17], means: means.to_vec(), of: vec![(0, 0); 256] };
        let (mut code, mut n) = (0u32, 0usize);
        for long in 1..=16u32 {
            c.ends[long as usize].1 = n as i32 - code as i32;
            for _ in 0..counts[long as usize - 1] {
                let m = *means.get(n)?;
                if code >= 1 << long {
                    return None;
                }
                if c.of[m as usize].1 == 0 {
                    c.of[m as usize] = (code as u16, long as u8);
                }
                if long <= FIRST {
                    let from = (code << (FIRST - long)) as usize;
                    c.quick[from..from + (1 << (FIRST - long))].fill([long as u8 + (m & 15), long as u8, m, 0]);
                }
                (code, n) = (code + 1, n + 1);
            }
            c.ends[long as usize].0 = code << (16 - long);
            code <<= 1;
        }
        Some(c)
    }

    #[inline(always)]
    fn find(&self, bits: u64) -> Option<[u8; 4]> {
        let q = self.quick[(bits >> (64 - FIRST)) as usize];
        if q[0] != 0 { Some(q) } else { self.long(bits) }
    }

    #[cold]
    fn long(&self, bits: u64) -> Option<[u8; 4]> {
        let top = (bits >> 48) as u32;
        let long = (FIRST + 1..=16).find(|l| top < self.ends[*l as usize].0)?;
        let m = *self.means.get(((top >> (16 - long)) as i32 + self.ends[long as usize].1) as usize)?;
        Some([long as u8 + (m & 15), long as u8, m, 0])
    }
}

/// What the file says before the points begin.
struct Plan {
    w: usize,
    h: usize,
    /// For each color how many blocks it has in a group, and its codes.
    colors: Vec<(usize, usize, usize)>,
    /// How many lines a group is high, and how many groups there are in a row, and rows.
    high: usize,
    across: usize,
    down: usize,
    /// The colors have fewer lines than the brightness, so each strip needs to know those beside it.
    mixed: bool,
    first: [Option<Codes>; 4],
    rest: [Option<Codes>; 4],
    /// After so many groups the bits start anew.
    fresh: usize,
    /// All that the usual decoder needs for a strip, and where in it the height is.
    head: Vec<u8>,
    height_at: usize,
    points: usize,
}

fn plan(d: &[u8]) -> Option<Plan> {
    let n2 = |at: usize| Some((*d.get(at)? as usize) << 8 | *d.get(at + 1)? as usize);
    let mut head = vec![0xff, 0xd8];
    let (mut first, mut rest) = ([const { None }; 4], [const { None }; 4]);
    let mut frame: Option<(usize, usize, Vec<[u8; 3]>, usize)> = None;
    let mut fresh = 0;
    let mut at = 2;
    loop {
        if *d.get(at)? != 0xff {
            return None;
        }
        let kind = *d.get(at + 1)?;
        if kind == 0xff {
            at += 1;
            continue;
        }
        let end = at + 2 + n2(at + 2)?;
        let part = d.get(at + 4..end)?;
        match kind {
            0xc0 | 0xc1 => {
                let n = *part.get(5)? as usize;
                if frame.is_some() || part[0] != 8 || n != 3 || part.len() != 6 + n * 3 {
                    return None;
                }
                let colors = part[6..].chunks_exact(3).map(|c| [c[0], c[1] >> 4, c[1] & 15]).collect();
                frame = Some((n2(at + 7)?, n2(at + 5)?, colors, head.len() + 5));
            }
            0xc4 => {
                let mut p = part;
                while !p.is_empty() {
                    let (counts, all) = (p.get(1..17)?, p.get(17..)?);
                    let n = counts.iter().map(|c| *c as usize).sum();
                    let to = if p[0] >> 4 == 0 { &mut first } else { &mut rest };
                    *to.get_mut(p[0] as usize & 15)? = Some(Codes::new(counts, all.get(..n)?)?);
                    p = &all[n..];
                }
            }
            0xdd => fresh = n2(at + 4)?,
            0xdb | 0xe0 | 0xee => {}
            // What the camera wrote down, and words.
            0xe1..=0xef | 0xfe => {
                at = end;
                continue;
            }
            0xda => {
                let (w, h, sizes, height_at) = frame?;
                let n = sizes.len();
                if part.len() != 4 + n * 2 || part[0] as usize != n || part[1 + n * 2..] != [0, 63, 0] {
                    return None;
                }
                if w == 0 || h == 0 || sizes.iter().any(|s| !matches!(s[1], 1 | 2 | 4) || !matches!(s[2], 1 | 2 | 4)) {
                    return None;
                }
                let mut colors = vec![];
                for (s, c) in sizes.iter().zip(part[1..].chunks_exact(2)) {
                    if s[0] != c[0] {
                        return None;
                    }
                    colors.push(((s[1] * s[2]) as usize, (c[1] >> 4) as usize, (c[1] & 15) as usize));
                }
                let most = |i: usize| sizes.iter().map(|s| s[i] as usize).max().unwrap_or(1);
                let (wide, high) = (most(1) * 8, most(2) * 8);
                head.extend(&d[at..end]);
                return Some(Plan {
                    w,
                    h,
                    colors,
                    high,
                    across: w.div_ceil(wide),
                    down: h.div_ceil(high),
                    mixed: high > 8,
                    first,
                    rest,
                    fresh,
                    head,
                    height_at,
                    points: end,
                });
            }
            _ => return None,
        }
        // Each strip is a whole without such starts, or has the same ones.
        head.extend(&d[at..end]);
        at = end;
    }
}

/// Goes through the bits from block to block.
struct Walk<'a> {
    d: &'a [u8],
    colors: Vec<(usize, &'a Codes, &'a Codes)>,
    bits: u64,
    left: u32,
    next: usize,
}

/// So many empty bytes lie behind the bits, so that the last ones can be read like all others.
const BEHIND: usize = 16;

impl<'a> Walk<'a> {
    fn new(p: &'a Plan, d: &'a [u8], at: usize) -> Option<Walk<'a>> {
        let codes = |c: &(usize, usize, usize)| Some((c.0, p.first.get(c.1)?.as_ref()?, p.rest.get(c.2)?.as_ref()?));
        let colors = p.colors.iter().map(codes).collect::<Option<_>>()?;
        let mut w = Walk { d, colors, bits: 0, left: 0, next: 0 };
        w.go(at);
        Some(w)
    }

    fn go(&mut self, at: usize) {
        (self.bits, self.left, self.next) = (0, 0, at / 8);
        if self.fill().is_some() {
            self.bits <<= at % 8;
            self.left -= at as u32 % 8;
        }
    }

    fn at(&self) -> usize {
        self.next * 8 - self.left as usize
    }

    #[inline(always)]
    fn fill(&mut self) -> Option<()> {
        let b = self.d.get(self.next..self.next + 8)?;
        self.bits |= u64::from_be_bytes(b.try_into().unwrap()) >> self.left;
        self.next += (63 - self.left as usize) >> 3;
        self.left |= 56;
        Some(())
    }

    /// One group of blocks. Nothing when it can't be one.
    #[inline(always)]
    fn group(&mut self) -> Option<[i16; 3]> {
        let mut by = [0i16; 3];
        for (c, by) in by.iter_mut().enumerate().take(self.colors.len()) {
            let (blocks, first, rest) = self.colors[c];
            for _ in 0..blocks {
                self.fill()?;
                let [all, code, size, _] = first.find(self.bits)?;
                if size > 11 {
                    return None;
                }
                if size > 0 {
                    let v = (self.bits << code >> (64 - size)) as i32;
                    let v = if v >> (size - 1) == 0 { v - (1 << size) + 1 } else { v };
                    *by = by.wrapping_add(v as i16);
                }
                self.bits <<= all;
                self.left -= all as u32;
                let mut k = 1;
                while k < 64 {
                    if self.left < 32 {
                        self.fill()?;
                    }
                    let [all, _, m, _] = rest.find(self.bits)?;
                    self.bits <<= all;
                    self.left -= all as u32;
                    if m & 15 == 0 {
                        match m {
                            0 => break,
                            0xf0 if k < 48 => k += 16,
                            _ => return None,
                        }
                    } else {
                        k += (m >> 4) as u32 + 1;
                        if k > 64 {
                            return None;
                        }
                    }
                }
            }
        }
        Some(by)
    }
}

/// The groups that one core found in its part, and where it stopped.
struct Found {
    marks: Vec<Mark>,
    end: usize,
}

/// From a place on, all groups that begin before `to`. In the middle of the bits it may have to start again.
fn look(p: &Plan, d: &[u8], from: usize, to: usize, last: bool) -> Option<Found> {
    let mut w = Walk::new(p, d, from)?;
    let end = (d.len() - BEHIND) * 8;
    let mut f = Found { marks: vec![], end: from };
    while f.end < to {
        match w.group() {
            Some(by) if w.at() <= end => {
                f.marks.push(Mark { at: f.end as u32, by });
                f.end = w.at();
            }
            // The last byte is filled up with bits that mean nothing.
            _ if last && end - f.end < 8 => break,
            _ if from == 0 => return None,
            _ => {
                f.marks.clear();
                f.end = f.end / 8 * 8 + 8;
                w.go(f.end);
            }
        }
    }
    Some(f)
}

/// All groups of the picture, and where the last one ends.
fn groups(p: &Plan, d: &[u8]) -> Option<(Vec<Mark>, usize)> {
    let long = d.len() - BEHIND;
    let parts = (long >> 15).clamp(1, rayon::current_num_threads() * 3);
    let from = |i: usize| long * i / parts * 8;
    let mut all: Vec<Found> =
        (0..parts).into_par_iter().map(|i| look(p, d, from(i), from(i + 1), i + 1 == parts)).collect::<Option<_>>()?;
    // Each goes on from its end until it meets a group that the next one found too.
    let meet = |i: usize| {
        let next = &all[i + 1].marks;
        let mut w = Walk::new(p, d, all[i].end)?;
        let (mut more, mut at, mut n) = (vec![], all[i].end, 0);
        loop {
            while (next.get(n)?.at as usize) < at {
                n += 1;
            }
            if next[n].at as usize == at {
                return Some((more, n));
            }
            let by = w.group()?;
            more.push(Mark { at: at as u32, by });
            at = w.at();
        }
    };
    let joints: Vec<(Vec<Mark>, usize)> = (0..parts - 1).into_par_iter().map(meet).collect::<Option<_>>()?;
    let end = all[parts - 1].end;
    let many = p.across * p.down;
    let mut marks = Vec::with_capacity(many + 8);
    let mut skip = 0;
    for (i, f) in all.iter_mut().enumerate() {
        marks.extend_from_slice(f.marks.get(skip..)?);
        f.marks = vec![];
        if let Some((more, n)) = joints.get(i) {
            marks.extend_from_slice(more);
            skip = *n;
        }
    }
    let end = marks.get(many).map_or(end, |m| m.at as usize);
    (marks.len() >= many && long * 8 - end < 8).then(|| {
        marks.truncate(many);
        (marks, end)
    })
}

/// Writes bits the way a JPEG has them.
struct Bits {
    out: Vec<u8>,
    bits: u64,
    n: u32,
}

impl Bits {
    /// At most 32 of them.
    #[inline(always)]
    fn put(&mut self, v: u64, n: u32) {
        self.bits = self.bits << n | v;
        self.n += n;
        if self.n >= 32 {
            self.n -= 32;
            let four = ((self.bits >> self.n) as u32).to_be_bytes();
            if four.contains(&0xff) {
                four.iter().for_each(|b| self.byte(*b));
            } else {
                self.out.extend_from_slice(&four);
            }
        }
    }

    fn byte(&mut self, b: u8) {
        self.out.push(b);
        if b == 0xff {
            self.out.push(0);
        }
    }

    fn copy(&mut self, d: &[u8], from: usize, to: usize) {
        let mut at = from;
        while at < to {
            let n = (to - at).min(32);
            let b = u64::from_be_bytes(d[at / 8..at / 8 + 8].try_into().unwrap());
            self.put(b << (at % 8) >> (64 - n), n as u32);
            at += n;
        }
    }

    fn end(mut self) -> Vec<u8> {
        while !self.n.is_multiple_of(8) {
            (self.bits, self.n) = (self.bits << 1 | 1, self.n + 1);
        }
        while self.n > 0 {
            self.n -= 8;
            self.byte((self.bits >> self.n) as u8);
        }
        self.out.extend([0xff, 0xd9]);
        self.out
    }
}

/// A row of plain groups, after which each color is as bright as it is where the strip begins.
fn lead(p: &Plan, to: [i32; 3], b: &mut Bits) -> Option<()> {
    let mut left = to;
    for _ in 0..p.across {
        for (c, (blocks, first, rest)) in p.colors.iter().enumerate() {
            let (first, rest) = (p.first[*first].as_ref()?, p.rest[*rest].as_ref()?);
            for _ in 0..*blocks {
                let d = left[c];
                // The largest step there is a code for. Where all are too large, one too far and then back.
                let least = |s: u32| if s == 0 { 0 } else { 1 << (s - 1) };
                let has = |s: &u32| first.of[*s as usize].1 > 0;
                let size = (0..=11).rev().filter(has).find(|s| least(*s) <= d.abs());
                let size = size.filter(|s| *s > 0 || d == 0).or_else(|| (1..=11).find(has))?;
                let step = if size == 0 { 0 } else { d.abs().clamp(least(size), (1 << size) - 1) };
                let step = if least(size) > d.abs() { least(size) + d.abs() } else { step };
                if step >= 1 << size && size > 0 {
                    return None;
                }
                let (code, long) = first.of[size as usize];
                b.put(code as u64, long as u32);
                let step = if d < 0 { -step } else { step };
                if size > 0 {
                    let v = if step < 0 { step + (1 << size) - 1 } else { step };
                    b.put(v as u64, size);
                }
                left[c] -= step;
                let (code, long) = rest.of[0];
                if long == 0 {
                    return None;
                }
                b.put(code as u64, long as u32);
            }
        }
    }
    (left == [0; 3]).then_some(())
}

/// The bits without what keeps them apart from the marks of the file, and where in them they start anew.
fn bare(d: &[u8], fresh: bool) -> Option<(Vec<u8>, Vec<usize>)> {
    let mut out = Vec::with_capacity(d.len() + BEHIND);
    let mut starts = vec![0];
    let mut at = 0;
    for i in memchr::memchr_iter(0xff, d) {
        match *d.get(i + 1)? {
            0 => {
                out.extend_from_slice(&d[at..=i]);
                at = i + 2;
            }
            m @ 0xd0..=0xd7 if fresh => {
                if m as usize & 7 != (starts.len() - 1) % 8 {
                    return None;
                }
                out.extend_from_slice(&d[at..i]);
                out.extend([0; BEHIND]);
                starts.push(out.len());
                at = i + 2;
            }
            0xd9 => {
                out.extend_from_slice(&d[at..i]);
                out.extend([0; BEHIND]);
                return (out.len() < 1 << 28).then_some((out, starts));
            }
            _ => return None,
        }
    }
    None
}

/// The points of a whole picture, four bytes each, exactly as the usual decoder gives them for `how`.
pub fn read(d: &[u8], how: DecoderOptions) -> Option<Vec<u8>> {
    // Smaller strips have more edges than they save.
    const LEAST: usize = 64;
    // With two cores the looking takes as long as it saves.
    let cores = rayon::current_num_threads();
    if cores < 3 {
        return None;
    }
    let p = plan(d)?;
    let (bits, starts) = bare(&d[p.points..], p.fresh > 0)?;
    let line = p.w * 4;
    // A strip can begin at every so many rows.
    let (mut marks, mut end, mut unit) = (vec![], 0, 1);
    let mut levels: Vec<[i32; 3]> = vec![];
    if p.fresh > 0 {
        let all = p.across * p.down;
        if starts.len() != all.div_ceil(p.fresh) {
            return None;
        }
        unit = if p.fresh.is_multiple_of(p.across) { p.fresh / p.across } else { 1 };
        if !p.fresh.is_multiple_of(p.across) && !p.across.is_multiple_of(p.fresh) {
            return None;
        }
        let right = (0..starts.len()).into_par_iter().all(|i| {
            let part = &bits[starts[i]..starts.get(i + 1).copied().unwrap_or(bits.len())];
            let many = p.fresh.min(all - i * p.fresh);
            let Some(mut w) = Walk::new(&p, part, 0) else { return false };
            let end = (part.len() - BEHIND) * 8;
            (0..many).all(|_| w.group().is_some()) && w.at() <= end && end - w.at() < 8
        });
        if !right {
            return None;
        }
    } else {
        (marks, end) = groups(&p, &bits)?;
        // How bright each color is where a row begins.
        let mut now = [0i32; 3];
        for row in marks.chunks(p.across) {
            levels.push(now);
            for m in row {
                for (n, b) in now.iter_mut().zip(m.by) {
                    *n += b as i32;
                }
                if now.iter().any(|n| n.abs() > 2047) {
                    return None;
                }
            }
        }
    }
    let rows = p.down.div_ceil(cores * 3).max(LEAST / p.high).next_multiple_of(unit);
    let mut out = vec![0u8; line * p.h];
    let good = out.par_chunks_mut(line * p.high * rows).enumerate().map_init(Vec::new, |room, (i, out)| {
        let from = i * rows;
        let to = (from + rows).min(p.down);
        // With the rows beside it, where its edges need to know them.
        let (a, b) = if p.mixed { (from.saturating_sub(unit), (to + unit).min(p.down)) } else { (from, to) };
        let mut to = Bits { out: p.head.clone(), bits: 0, n: 0 };
        let mut above = (from - a) * p.high;
        let mut high = (b * p.high).min(p.h) - a * p.high;
        let strip = if p.fresh > 0 {
            let each = |row: usize| (row * p.across).div_ceil(p.fresh);
            for (n, i) in (each(a)..each(b)).enumerate() {
                let part = &bits[starts[i]..starts.get(i + 1).copied().unwrap_or(bits.len())];
                if n > 0 {
                    to.out.extend([0xff, 0xd0 + (n as u8 - 1) % 8]);
                }
                part[..part.len() - BEHIND].iter().for_each(|b| to.byte(*b));
            }
            to.end()
        } else {
            if a > 0 {
                lead(&p, levels[a], &mut to)?;
                (above, high) = (above + p.high, high + p.high);
            }
            let end = marks.get(b * p.across).map_or(end, |m| m.at as usize);
            to.copy(&bits, marks[a * p.across].at as usize, end);
            to.end()
        };
        let mut strip = strip;
        strip[p.height_at..p.height_at + 2].copy_from_slice(&u16::try_from(high).ok()?.to_be_bytes());
        room.resize(line * high, 0);
        let mut d = JpegDecoder::new_with_options(ZCursor::new(&strip), how);
        d.decode_headers().ok()?;
        if d.output_buffer_size()? != room.len() {
            return None;
        }
        d.decode_into(room).ok()?;
        out.copy_from_slice(&room[line * above..][..out.len()]);
        Some(())
    });
    good.all(|g| g.is_some()).then_some(out)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use zune_jpeg::zune_core::colorspace::ColorSpace;

    /// Numbers that look like chance, the same ones each time.
    struct Dice(u64);

    impl Dice {
        fn roll(&mut self, n: u64) -> u64 {
            self.0 = self.0.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(0x1405_7b7e_f767_814f);
            (self.0 >> 33) % n
        }
    }

    /// A JPEG of blocks that nobody painted, with all that `read` has to get right.
    fn make(w: usize, h: usize, sizes: &[(u8, u8)], fresh: usize, dice: &mut Dice) -> Vec<u8> {
        let (mut d, mut codes) = (vec![0xff, 0xd8], vec![]);
        let part = |d: &mut Vec<u8>, kind: u8, body: &[u8]| {
            d.extend([0xff, kind, ((body.len() + 2) >> 8) as u8, (body.len() + 2) as u8]);
            d.extend(body);
        };
        part(&mut d, 0xdb, &[vec![0], vec![3; 64]].concat());
        let mut frame = vec![8, (h >> 8) as u8, h as u8, (w >> 8) as u8, w as u8, sizes.len() as u8];
        let mut scan = vec![sizes.len() as u8];
        for (i, (x, y)) in sizes.iter().enumerate() {
            frame.extend([i as u8 + 1, x << 4 | y, 0]);
            scan.extend([i as u8 + 1, if i == 0 { 0 } else { 0x11 }]);
        }
        part(&mut d, 0xc0, &frame);
        let brightness: Vec<u8> = (0..12).collect();
        let rest = [0x01, 0x00, 0x02, 0x11, 0x03, 0x21, 0x12, 0x31, 0xf0, 0x04, 0x41, 0x05, 0x51, 0x13, 0x61, 0x71];
        for id in 0..2u8 {
            let mut first = brightness.clone();
            first.rotate_left(id as usize * 2);
            let counts = [0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0];
            codes.push(Codes::new(&counts, &first).unwrap());
            part(&mut d, 0xc4, &[&[id], &counts[..], &first].concat());
            let mut rest = rest.to_vec();
            rest.swap(0, id as usize);
            let counts = [0, 2, 1, 2, 2, 1, 1, 1, 0, 0, 0, 1, 1, 1, 1, 2];
            codes.push(Codes::new(&counts, &rest).unwrap());
            part(&mut d, 0xc4, &[&[0x10 | id], &counts[..], &rest].concat());
        }
        if fresh > 0 {
            part(&mut d, 0xdd, &[(fresh >> 8) as u8, fresh as u8]);
        }
        scan.extend([0, 63, 0]);
        part(&mut d, 0xda, &scan);
        let most = |f: fn(&(u8, u8)) -> u8| sizes.iter().map(f).max().unwrap() as usize * 8;
        let groups = w.div_ceil(most(|s| s.0)) * h.div_ceil(most(|s| s.1));
        let mut now = [0i32; 3];
        let mut b = Bits { out: d, bits: 0, n: 0 };
        for g in 0..groups {
            if fresh > 0 && g > 0 && g % fresh == 0 {
                let mut out = b.end();
                out.truncate(out.len() - 2);
                out.extend([0xff, 0xd0 + ((g / fresh - 1) % 8) as u8]);
                (b, now) = (Bits { out, bits: 0, n: 0 }, [0; 3]);
            }
            for (c, (x, y)) in sizes.iter().enumerate() {
                let (first, rest) = (&codes[(c > 0) as usize * 2], &codes[(c > 0) as usize * 2 + 1]);
                for _ in 0..x * y {
                    let to = if dice.roll(3) == 0 { dice.roll(600) as i32 - 300 } else { now[c] };
                    let by = to - now[c];
                    now[c] = to;
                    let size = 32 - by.unsigned_abs().leading_zeros();
                    let (code, long) = first.of[size as usize];
                    b.put(code as u64, long as u32);
                    b.put(if by < 0 { by + (1 << size) - 1 } else { by } as u64, size);
                    let mut k = 1;
                    while k < 64 {
                        let m = rest.means[dice.roll(rest.means.len() as u64) as usize];
                        let m = if k + (m >> 4) as u32 > 62 { 0 } else { m };
                        let (code, long) = rest.of[m as usize];
                        b.put(code as u64, long as u32);
                        b.put(dice.roll(1 << (m & 15)), m as u32 & 15);
                        k += (m >> 4) as u32 + 1;
                        if m == 0 {
                            break;
                        }
                    }
                }
            }
        }
        b.end()
    }

    /// One with soft colors, for those who make it smaller.
    pub fn soft(w: usize, h: usize) -> Vec<u8> {
        make(w, h, &[(2, 2), (1, 1), (1, 1)], 0, &mut Dice(5))
    }

    fn whole(d: &[u8], how: DecoderOptions) -> Option<Vec<u8>> {
        JpegDecoder::new_with_options(ZCursor::new(d), how).decode().ok()
    }

    /// In strips or in one piece: no point may differ, also where a file is damaged.
    #[test]
    fn strips_are_the_same_as_the_whole() {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(4).build().unwrap();
        let how = DecoderOptions::default().set_strict_mode(false).jpeg_set_out_colorspace(ColorSpace::BGRA);
        let mut dice = Dice(7);
        let all: [&[(u8, u8)]; 5] = [
            &[(1, 1), (1, 1), (1, 1)],
            &[(2, 1), (1, 1), (1, 1)],
            &[(2, 2), (1, 1), (1, 1)],
            &[(1, 2), (1, 1), (1, 1)],
            &[(4, 1), (1, 1), (1, 1)],
        ];
        for sizes in all {
            for (w, h) in [(799usize, 1003usize), (1600, 640)] {
                let across = w.div_ceil(sizes[0].0 as usize * 8);
                for fresh in [0, across, across * 3] {
                    let d = make(w, h, sizes, fresh, &mut dice);
                    let about = format!("{sizes:?} {w} {h} {fresh}");
                    let new = pool.install(|| read(&d, how));
                    assert!(new.is_some(), "{about}");
                    assert!(new == whole(&d, how), "{about}");
                    for _ in 0..6 {
                        let mut d = d.clone();
                        for _ in 0..1 + dice.roll(3) {
                            let at = dice.roll(d.len() as u64) as usize;
                            d[at] ^= 1 << dice.roll(8);
                        }
                        d.truncate(d.len() - dice.roll(3) as usize * 1000);
                        if let Some(new) = pool.install(|| read(&d, how)) {
                            assert!(whole(&d, how) == Some(new), "damaged {about}");
                        }
                    }
                }
            }
        }
    }
}
