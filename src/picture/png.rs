//! Reads the usual kinds of PNG on two cores: one unpacks the lines, and the other makes points of them.
//! What is rare or damaged gets no answer here, and is read by the crate for it.

use flate2::{Crc, Decompress, FlushDecompress, Status};
use std::sync::mpsc::{Receiver, Sender, channel, sync_channel};

/// So many bytes of lines are handed on at once.
const PIECE: usize = 128 << 10;

struct Plan<'a> {
    w: usize,
    h: usize,
    /// Bytes for each point.
    each: usize,
    packed: Vec<&'a [u8]>,
}

fn plan(d: &[u8]) -> Option<Plan<'_>> {
    let n4 = |at: usize| d.get(at..at + 4).map(|b| u32::from_be_bytes(b.try_into().unwrap()) as usize);
    if d.get(..16)? != b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR" {
        return None;
    }
    let each = match d.get(24..29)? {
        [8, 0, 0, 0, 0] => 1,
        [8, 4, 0, 0, 0] => 2,
        [8, 2, 0, 0, 0] => 3,
        [8, 6, 0, 0, 0] => 4,
        _ => return None,
    };
    let mut p = Plan { w: n4(16)?, h: n4(20)?, each, packed: vec![] };
    let (mut at, mut over) = (33usize, false);
    loop {
        let end = at.checked_add(8)?.checked_add(n4(at)?)?;
        let part = d.get(at + 4..end)?;
        match &part[..4] {
            b"IDAT" => {
                let mut sum = Crc::new();
                sum.update(part);
                if over || sum.sum() as usize != n4(end)? {
                    return None;
                }
                p.packed.push(&part[4..]);
            }
            b"IEND" => break,
            // One color that is see-through, or a picture that moves.
            b"tRNS" | b"acTL" | b"fcTL" | b"fdAT" => return None,
            _ => over = !p.packed.is_empty(),
        }
        at = end + 4;
    }
    (p.w > 0 && p.h > 0 && !p.packed.is_empty()).then_some(p)
}

/// The points as red, green, blue, and alpha.
pub fn read(d: &[u8]) -> Option<Vec<u8>> {
    let p = plan(d)?;
    let row = p.w.checked_mul(p.each)?.checked_add(1)?;
    let lines = (PIECE / row).max(1);
    let mut out = vec![0u8; p.w * p.h * 4];
    let (send, next) = sync_channel(4);
    // Those that were used come back to be filled again.
    let (back, used) = channel();
    std::thread::scope(|s| {
        let out = &mut out;
        let points = s.spawn(move || match p.each {
            1 => points::<1>(out, p.w, next, back),
            2 => points::<2>(out, p.w, next, back),
            3 => points::<3>(out, p.w, next, back),
            _ => points::<4>(out, p.w, next, back),
        });
        let mut z = Decompress::new(true);
        let mut left = p.h;
        let mut packed = p.packed.iter();
        let mut from: &[u8] = &[];
        let mut over = false;
        // All bytes that fit, and whether there were enough.
        let mut fill = |to: &mut [u8]| {
            let mut n = 0;
            while n < to.len() && !over {
                if from.is_empty() {
                    from = packed.next()?;
                }
                let (a, b) = (z.total_in(), z.total_out());
                let state = z.decompress(from, &mut to[n..], FlushDecompress::None).ok()?;
                let (a, b) = ((z.total_in() - a) as usize, (z.total_out() - b) as usize);
                if a == 0 && b == 0 && !from.is_empty() && state != Status::StreamEnd {
                    return None;
                }
                (from, n, over) = (&from[a..], n + b, state == Status::StreamEnd);
            }
            Some(n)
        };
        while left > 0 {
            let n = left.min(lines);
            let mut piece: Vec<u8> = used.try_recv().unwrap_or_default();
            piece.resize(n * row, 0);
            if fill(&mut piece)? < piece.len() || send.send(piece).is_err() {
                return None;
            }
            left -= n;
        }
        // It has to end here too. Then nothing is missing.
        let right = fill(&mut [0]) == Some(0);
        drop(send);
        points.join().ok()?.filter(|_| right)
    })?;
    Some(out)
}

fn points<const N: usize>(out: &mut [u8], w: usize, next: Receiver<Vec<u8>>, back: Sender<Vec<u8>>) -> Option<()> {
    let mut above = vec![0u8; w * N];
    let mut out = out.chunks_exact_mut(w * 4);
    while let Ok(mut piece) = next.recv() {
        for row in piece.chunks_exact_mut(1 + w * N) {
            let (how, row) = row.split_first_mut()?;
            line::<N>(*how, row, &above)?;
            above.copy_from_slice(row);
            for (o, i) in out.next()?.chunks_exact_mut(4).zip(row.as_chunks::<N>().0) {
                o.copy_from_slice(&match N {
                    1 => [i[0], i[0], i[0], 255],
                    2 => [i[0], i[0], i[0], i[1]],
                    3 => [i[0], i[1], i[2], 255],
                    _ => [i[0], i[1], i[2], i[3]],
                });
            }
        }
        let _ = back.send(piece);
    }
    Some(())
}

/// Each point is stored as what it differs from those to its left and above.
fn line<const N: usize>(how: u8, row: &mut [u8], above: &[u8]) -> Option<()> {
    let mut a = [0u8; N];
    let row_points = row.as_chunks_mut::<N>().0.iter_mut().zip(above.as_chunks::<N>().0);
    match how {
        0 => {}
        1 => row_points.for_each(|(x, _)| {
            (0..N).for_each(|i| x[i] = x[i].wrapping_add(a[i]));
            a = *x;
        }),
        2 => row.iter_mut().zip(above).for_each(|(x, b)| *x = x.wrapping_add(*b)),
        3 => row_points.for_each(|(x, b)| {
            (0..N).for_each(|i| x[i] = x[i].wrapping_add(((a[i] as u16 + b[i] as u16) / 2) as u8));
            a = *x;
        }),
        4 => {
            let mut c = [0u8; N];
            row_points.for_each(|(x, b)| {
                for i in 0..N {
                    // The same as in the rules for PNG, without a branch. It is from stb_image.
                    let (a, b, c) = (a[i] as i16, b[i] as i16, c[i] as i16);
                    let edge = c * 3 - (a + b);
                    let (low, high) = (a.min(b), a.max(b));
                    let v = if high <= edge { low } else { c };
                    x[i] = x[i].wrapping_add(if edge <= low { high } else { v } as u8);
                }
                (a, c) = (*x, *b);
            });
        }
        _ => return None,
    }
    Some(())
}
