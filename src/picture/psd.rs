//! Photoshop keeps the finished picture at the end of its files. That is all a viewer needs.

use super::{Picture, Pixels};
use rayon::prelude::*;

struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n)?;
        self.0 = b;
        Some(a)
    }
    fn number(&mut self, n: usize) -> Option<usize> {
        Some(self.take(n)?.iter().fold(0, |a, b| a << 8 | *b as usize))
    }
}

pub fn read(data: &[u8]) -> Option<Picture> {
    let mut b = Bytes(data);
    if b.take(4)? != b"8BPS" {
        return None;
    }
    let big = b.number(2)? == 2;
    b.take(6)?;
    let (channels, h, w, depth, mode) = (b.number(2)?, b.number(4)?, b.number(4)?, b.number(2)?, b.number(2)?);
    if w == 0 || h == 0 || channels == 0 || channels > 56 || !matches!(depth, 8 | 16 | 32) {
        return None;
    }
    super::decode::room(w, h, 4 + depth / 8)?;
    let n = b.number(4)?;
    let palette = b.take(n)?;
    let n = b.number(4)?;
    b.take(n)?;
    let n = b.number(if big { 8 } else { 4 })?;
    b.take(n)?;
    let packed = b.number(2)?;
    let bytes = depth / 8;
    let line = w * bytes;
    let used = channels.min(5);
    let lengths: Option<Vec<usize>> = if packed == 1 {
        Some((0..h * channels).map(|_| b.number(if big { 4 } else { 2 })).collect::<Option<_>>()?)
    } else if packed == 0 {
        None
    } else {
        return None;
    };
    // Where each line of each color is, so that all cores can read at once.
    let mut lines = Vec::with_capacity(used * h);
    for i in 0..used * h {
        lines.push(b.take(lengths.as_ref().map_or(line, |l| l[i]))?);
    }
    let mut out = vec![255u8; w * h * 4];
    let color = match mode {
        3 | 4 | 9 if used >= 3 => 3,
        _ => 1,
    };
    let has_alpha = (mode == 3 && used > 3) || (mode == 1 && used > 1);
    let room = || (vec![vec![0u8; line]; used], vec![vec![0u8; w]; used]);
    let one = |(rows, planes): &mut (Vec<Vec<u8>>, Vec<Vec<u8>>), (y, out): (usize, &mut [u8])| {
        for (c, (row, to)) in rows.iter_mut().zip(planes.iter_mut()).enumerate() {
            let from = lines[c * h + y];
            if packed == 1 {
                unpack(from, row);
            } else {
                row.copy_from_slice(from)
            }
            match bytes {
                1 => to.copy_from_slice(row),
                2 => to.iter_mut().zip(row.chunks_exact(2)).for_each(|(o, p)| *o = p[0]),
                _ => to.iter_mut().zip(row.chunks_exact(4)).for_each(|(o, p)| {
                    let v = f32::from_be_bytes(p.try_into().unwrap()).clamp(0.0, 1.0);
                    *o = (v.powf(1.0 / 2.2) * 255.0) as u8;
                }),
            }
        }
        for (i, o) in out.chunks_exact_mut(4).enumerate() {
            let v = planes[0][i];
            let rgb = match mode {
                2 if palette.len() >= 768 => {
                    [palette[v as usize], palette[v as usize + 256], palette[v as usize + 512]]
                }
                4 if used >= 4 => {
                    let k = planes[3][i] as u32;
                    [0, 1, 2].map(|c| (planes[c][i] as u32 * k / 255) as u8)
                }
                9 if used >= 3 => lab(v, planes[1][i], planes[2][i]),
                _ if color == 3 => [v, planes[1][i], planes[2][i]],
                _ => [v; 3],
            };
            let a = if has_alpha { planes[color][i] } else { 255 };
            // The finished picture is stored in front of white.
            let on = |c: u8| if a == 255 { c } else { (c as i32 - (255 - a as i32)).clamp(0, a as i32) as u8 };
            o.copy_from_slice(&[on(rgb[2]), on(rgb[1]), on(rgb[0]), a]);
        }
    };
    // A damaged line that is too short goes on like the one above it, so then they have to come in their order.
    if packed == 0 || lines.par_iter().all(|l| unpacked(l) >= line) {
        out.par_chunks_exact_mut(w * 4).enumerate().for_each_init(room, one);
    } else {
        let mut room = room();
        out.chunks_exact_mut(w * 4).enumerate().for_each(|l| one(&mut room, l));
    }
    Some(Picture::new(Pixels { w: w as u32, h: h as u32, data: out }, !has_alpha))
}

/// How long a line is when it is unpacked.
fn unpacked(from: &[u8]) -> usize {
    let (mut i, mut o) = (0, 0);
    while i < from.len() {
        let n = from[i] as i8 as i32;
        i += 1;
        if n >= 0 {
            let n = (n as usize + 1).min(from.len() - i);
            (i, o) = (i + n, o + n);
        } else if n != -128 && i < from.len() {
            (i, o) = (i + 1, o + (1 - n) as usize);
        }
    }
    o
}

fn unpack(from: &[u8], to: &mut [u8]) {
    let (mut i, mut o) = (0, 0);
    while i < from.len() && o < to.len() {
        let n = from[i] as i8 as i32;
        i += 1;
        if n >= 0 {
            let n = (n as usize + 1).min(from.len() - i).min(to.len() - o);
            to[o..o + n].copy_from_slice(&from[i..i + n]);
            (i, o) = (i + n, o + n);
        } else if n != -128 && i < from.len() {
            let n = (1 - n) as usize;
            let end = (o + n).min(to.len());
            to[o..end].fill(from[i]);
            (i, o) = (i + 1, end);
        }
    }
}

fn lab(l: u8, a: u8, b: u8) -> [u8; 3] {
    let fy = (l as f32 / 2.55 + 16.0) / 116.0;
    let (fx, fz) = (fy + (a as f32 - 128.0) / 500.0, fy - (b as f32 - 128.0) / 200.0);
    let f = |t: f32| if t > 0.2069 { t * t * t } else { (t - 16.0 / 116.0) / 7.787 };
    let (x, y, z) = (0.9642 * f(fx), f(fy), 0.8249 * f(fz));
    let g = |v: f32| {
        let v = v.clamp(0.0, 1.0);
        ((if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }) * 255.0) as u8
    };
    [
        g(3.1339 * x - 1.6169 * y - 0.4906 * z),
        g(-0.9788 * x + 1.9161 * y + 0.0335 * z),
        g(0.0719 * x - 0.2290 * y + 1.4052 * z),
    ]
}
