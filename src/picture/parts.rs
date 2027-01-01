//! Pictures whose lines can be read from several places at once, because the file says where each part of them is.

use image::DynamicImage;
use std::io::{BufRead, Read, Seek, SeekFrom};

/// Where the points of a plain bitmap are. They need no reading, only another order.
pub struct Rows<'a> {
    data: &'a [u8],
    row: usize,
    each: usize,
    down: bool,
}

impl<'a> Rows<'a> {
    /// Nothing for the kinds that are packed or have colors of their own, and when something is missing.
    pub fn of_bitmap(d: &'a [u8], w: usize, h: usize) -> Option<Rows<'a>> {
        let n2 = |at: usize| d.get(at..at + 2).map(|b| u16::from_le_bytes(b.try_into().unwrap()));
        let n4 = |at: usize| d.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
        let (size, high) = (n4(14)?, n4(22)? as i32);
        let plain = d.starts_with(b"BM") && size >= 40 && n2(26)? == 1 && n4(30)? == 0;
        if !plain || n4(18)? as usize != w || high.unsigned_abs() as usize != h || w == 0 || h == 0 {
            return None;
        }
        let each = match n2(28)? {
            24 => 3,
            32 => 4,
            _ => return None,
        };
        let row = w.checked_mul(each)?.next_multiple_of(4);
        let from = n4(10)? as usize;
        Some(Rows { data: d.get(from..from.checked_add(row.checked_mul(h)?)?)?, row, each, down: high < 0 })
    }

    /// Writes this line as red, green, blue, and solid.
    pub fn read(&self, y: usize, out: &mut [u8]) {
        let y = if self.down { y } else { self.data.len() / self.row - 1 - y };
        for (o, i) in out.chunks_exact_mut(4).zip(self.data[y * self.row..].chunks_exact(self.each)) {
            o.copy_from_slice(&[i[2], i[1], i[0], 255]);
        }
    }
}

/// A TIFF whose lines lie in strips. Each bundle of strips is read as if it were a file of its own.
pub struct Strips<'a> {
    data: &'a [u8],
    little: bool,
    /// What the file says about itself, twelve bytes each.
    about: &'a [u8],
    places: Vec<(u32, u32)>,
    high: usize,
    /// How many lines are in a strip.
    pub rows: usize,
}

impl<'a> Strips<'a> {
    pub fn of(d: &'a [u8], h: usize) -> Option<Strips<'a>> {
        let little = match d.get(..4)? {
            b"II*\0" => true,
            b"MM\0*" => false,
            _ => return None,
        };
        let n2 = |at: usize| {
            let b = d.get(at..at + 2)?.try_into().unwrap();
            Some(if little { u16::from_le_bytes(b) } else { u16::from_be_bytes(b) })
        };
        let n4 = |at: usize| {
            let b = d.get(at..at + 4)?.try_into().unwrap();
            Some(if little { u32::from_le_bytes(b) } else { u32::from_be_bytes(b) })
        };
        let at = n4(4)? as usize;
        let about = d.get(at + 2..at + 2 + n2(at)? as usize * 12)?;
        // All numbers that are written down under this name.
        let all = |name: u16| {
            let i = (0..about.len() / 12).find(|i| n2(at + 2 + i * 12) == Some(name))?;
            let e = at + 2 + i * 12;
            let size = match n2(e + 2)? {
                3 => 2,
                4 => 4,
                _ => return None,
            };
            let n = n4(e + 4)? as usize;
            let from = if n.checked_mul(size)? <= 4 { e + 8 } else { n4(e + 8)? as usize };
            d.get(from..from.checked_add(n * size)?)?;
            (0..n).map(|i| if size == 2 { n2(from + i * 2).map(u32::from) } else { n4(from + i * 4) }).collect()
        };
        let one = |name: u16| all(name).filter(|v: &Vec<u32>| v.len() == 1).map(|v| v[0] as usize);
        let (rows, from, long): (_, Vec<u32>, Vec<u32>) = (one(278)?, all(273)?, all(279)?);
        // Each color for itself, or in squares: that is rare.
        let whole = all(284).is_none_or(|v| v == [1]) && all(322).is_none() && all(324).is_none();
        if !whole || one(257)? != h || rows == 0 || from.len() != h.div_ceil(rows) || long.len() != from.len() {
            return None;
        }
        // What is missing at the end must be missed, and not read from what is put behind it here.
        let there = |(from, long): (&u32, &u32)| *from as u64 + *long as u64 <= d.len() as u64;
        if !from.iter().zip(&long).all(there) {
            return None;
        }
        Some(Strips { data: d, little, about, places: from.into_iter().zip(long).collect(), high: h, rows })
    }

    /// The strips from this one on, as many as fill so many lines.
    pub fn read(&self, strip: usize, lines: usize) -> Option<DynamicImage> {
        let n4 = |v: usize| if self.little { (v as u32).to_le_bytes() } else { (v as u32).to_be_bytes() };
        let n2 = |v: u16| if self.little { v.to_le_bytes() } else { v.to_be_bytes() };
        let high = lines.min(self.high.checked_sub(strip * self.rows)?);
        let places = self.places.get(strip..strip + high.div_ceil(self.rows))?;
        let from = self.data.len().next_multiple_of(2);
        let lists = from + 2 + self.about.len() + 4;
        let mut tail = vec![0; from - self.data.len()];
        tail.extend(n2((self.about.len() / 12) as u16));
        for e in self.about.chunks_exact(12) {
            let name = if self.little { u16::from_le_bytes([e[0], e[1]]) } else { u16::from_be_bytes([e[0], e[1]]) };
            let (many, value) = match name {
                257 => (1, high),
                273 if places.len() == 1 => (1, places[0].0 as usize),
                279 if places.len() == 1 => (1, places[0].1 as usize),
                273 => (places.len(), lists),
                279 => (places.len(), lists + places.len() * 4),
                _ => {
                    tail.extend(e);
                    continue;
                }
            };
            tail.extend([n2(name), n2(4)].as_flattened());
            tail.extend([n4(many), n4(value)].as_flattened());
        }
        tail.extend([0; 4]);
        places.iter().for_each(|p| tail.extend(n4(p.0 as usize)));
        places.iter().for_each(|p| tail.extend(n4(p.1 as usize)));
        let mut head = [0; 8];
        head.copy_from_slice(&self.data[..8]);
        head[4..].copy_from_slice(&n4(u32::try_from(from).ok()? as usize));
        let file = Joined { parts: [&head, &self.data[8..], &tail], at: 0 };
        DynamicImage::from_decoder(image::codecs::tiff::TiffDecoder::new(file).ok()?).ok()
    }
}

/// Several pieces of memory that are read like one file.
struct Joined<'a> {
    parts: [&'a [u8]; 3],
    at: u64,
}

impl BufRead for Joined<'_> {
    fn fill_buf(&mut self) -> std::io::Result<&[u8]> {
        let mut at = self.at;
        for p in self.parts {
            if at < p.len() as u64 {
                return Ok(&p[at as usize..]);
            }
            at -= p.len() as u64;
        }
        Ok(&[])
    }

    fn consume(&mut self, n: usize) {
        self.at += n as u64;
    }
}

impl Read for Joined<'_> {
    fn read(&mut self, to: &mut [u8]) -> std::io::Result<usize> {
        let n = self.fill_buf()?.read(to)?;
        self.consume(n);
        Ok(n)
    }
}

impl Seek for Joined<'_> {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        let long: usize = self.parts.iter().map(|p| p.len()).sum();
        let at = match to {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::End(n) => (long as u64).checked_add_signed(n),
            SeekFrom::Current(n) => self.at.checked_add_signed(n),
        };
        self.at = at.ok_or(std::io::ErrorKind::InvalidInput)?;
        Ok(self.at)
    }
}
