//! Pictures that lie inside other files: the small one that a drawing program puts into its own kind of file, and
//! the kinds that hold several, such as the icons of a Mac.

use super::*;
use crate::doc::markdown::unbase64;
use crate::picture::decode::{self, Trouble, jpeg_size};
use crate::picture::{Moving, Picture, Pixels};
use std::io::Read;
use std::sync::Arc;
use std::time::Duration;

const NONE: &str = "It was saved without a small picture of itself. Open it in the program that made it.";

/// Files that are archives with a picture of themselves in them, and what that is called. The best one comes first.
const IN_ZIP: &[(&str, &[&str])] = &[
    ("sketch", &["previews/preview.png"]),
    ("fig xd", &["preview.png", "thumbnail.png"]),
    ("pages key numbers", &["preview.jpg", "QuickLook/Thumbnail.jpg", "preview-web.jpg", "preview-micro.jpg"]),
    ("procreate", &["QuickLook/Thumbnail.png"]),
    ("odg otg xmind mscz", &["Thumbnails/thumbnail.png"]),
    ("cdr", &["previews/thumbnail.png", "metadata/thumbnails/thumbnail.png", "metadata/thumbnails/thumbnail.bmp"]),
    ("ggb", &["geogebra_thumbnail.png"]),
];

/// The picture in a file that is something else, as a file of its own. Nothing for the usual kinds.
pub fn inside(path: &Path) -> Option<Result<Vec<u8>, Trouble>> {
    let ext = ends_with(path);
    let ext = ext.as_str();
    let all = || std::fs::read(path).map_err(|e| Trouble::File(why(&e)));
    let or_none = |d: Option<Vec<u8>>| d.ok_or_else(|| Trouble::File(NONE.into()));
    if let Some((_, names)) = IN_ZIP.iter().find(|z| in_list(z.0, ext)) {
        return Some(match std::fs::File::open(path) {
            Ok(f) => or_none(from_zip(f, names)),
            Err(e) => Err(Trouble::File(why(&e))),
        });
    }
    Some(match ext {
        "blend" | "blend1" => Source::open(path).map_err(Trouble::File).and_then(|s| or_none(blend(&s))),
        "afphoto" | "afdesign" | "afpub" | "aftemplate" | "af" | "skp" | "clip" | "indd" | "indt" => {
            Source::open(path).map_err(Trouble::File).and_then(|s| or_none(largest(&s)))
        }
        "icns" => all().and_then(|d| icns(&d).ok_or(Trouble::Unknown)),
        "dxf" => all().and_then(|d| drawing::dxf(&d).ok_or(Trouble::Unknown)),
        "dwg" => Source::open(path).map_err(Trouble::File).and_then(|s| or_none(dwg(&s))),
        "emf" | "wmf" | "emz" | "wmz" => all().and_then(|d| metafile(d).ok_or(Trouble::Unknown)),
        "eps" | "epsf" | "epsi" | "ps" => all().and_then(|d| {
            let binary = d.starts_with(b"\xc5\xd0\xd3\xc6");
            // What has no picture is shown as the text it is.
            postscript(&d).ok_or(if binary { Trouble::File(NONE.into()) } else { Trouble::Unknown })
        }),
        _ => return None,
    })
}

fn from_zip(f: std::fs::File, names: &[&str]) -> Option<Vec<u8>> {
    let mut z = zip::ZipArchive::new(std::io::BufReader::new(f)).ok()?;
    let n = names.iter().find_map(|n| z.index_for_name(n))?;
    let mut out = vec![];
    z.by_index(n).ok()?.take(200 << 20).read_to_end(&mut out).ok()?;
    Some(out)
}

const ZSTD: &[u8] = b"\x28\xb5\x2f\xfd";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

/// From the first picture on, wherever it is.
pub fn first_inside(d: &[u8]) -> Option<Vec<u8>> {
    let a = memchr::memmem::find(d, PNG);
    let b = memchr::memmem::find(d, b"\xff\xd8\xff");
    let at = a.into_iter().chain(b).min()?;
    Some(d[at..].to_vec())
}

fn largest(s: &Source) -> Option<Vec<u8>> {
    let d = if s.len() < 300 << 20 {
        s.get(0, s.len() as usize)?
    } else {
        let mut d = s.some(0, 64 << 20);
        d.extend(s.some(s.len() - (64 << 20), 64 << 20));
        d
    };
    let png = memchr::memmem::find_iter(&d, PNG)
        .filter_map(|i| Some((be32(&d, i + 16)? as u64 * be32(&d, i + 20)? as u64, i)));
    let jpeg = memchr::memmem::find_iter(&d, b"\xff\xd8\xff").filter_map(|i| {
        // Looked for in the first part only, or a file full of beginnings would take forever.
        let (w, h) = jpeg_size(&d[i..(i + 100_000).min(d.len())])?;
        Some((w as u64 * h as u64, i))
    });
    let at = png.chain(jpeg.take(1000)).filter(|p| p.0 > 0 && p.0 < 1 << 28).max_by_key(|p| p.0);
    at.map(|p| d[p.1..].to_vec()).or_else(|| described(&d))
}

/// Adobe writes a small picture as letters into the part that describes a file.
fn described(d: &[u8]) -> Option<Vec<u8>> {
    let at = memchr::memmem::find(d, b"xmpGImg:image>")? + 14;
    let n = memchr::memchr(b'<', &d[at..])?;
    let words = String::from_utf8_lossy(&d[at..at + n]).replace("&#xA;", "");
    Some(unbase64(&words)).filter(|p| p.starts_with(b"\xff\xd8"))
}

/// Red, green, blue, and how solid it is, as a file.
fn png(w: u32, h: u32, d: Vec<u8>) -> Option<Vec<u8>> {
    let mut out = std::io::Cursor::new(vec![]);
    image::RgbaImage::from_raw(w, h, d)?.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

fn unzipped(d: Vec<u8>) -> Option<Vec<u8>> {
    let mut out = vec![];
    if d.starts_with(ZSTD) {
        // Blender packs its files in many small pieces.
        let mut rest = d.as_slice();
        while out.len() < 4 << 20 && rest.starts_with(ZSTD) {
            let Ok(mut one) = ruzstd::decoding::StreamingDecoder::new(&mut rest) else { break };
            if one.by_ref().take(64 << 20).read_to_end(&mut out).is_err() {
                break;
            }
        }
        return Some(out);
    }
    if !d.starts_with(b"\x1f\x8b") {
        return Some(d);
    }
    // The end may be missing, when only the beginning was read.
    let _ = flate2::read::GzDecoder::new(d.as_slice()).take(64 << 20).read_to_end(&mut out);
    Some(out)
}

/// Blender puts the small picture into one of the first blocks.
fn blend(s: &Source) -> Option<Vec<u8>> {
    let d = unzipped(s.some(0, 2 << 20))?;
    if !d.starts_with(b"BLENDER") {
        return None;
    }
    // Since Blender 5 the first line says how long it is.
    let new = d.get(7..9)?.iter().all(|b| b.is_ascii_digit());
    let (mut at, wide_one, little) = if new { (17, true, true) } else { (12, d[7] == b'-', *d.get(8)? == b'v') };
    let n32 = |at: usize| if little { le32(&d, at) } else { be32(&d, at) };
    for _ in 0..20 {
        let (n, head) = match (new, wide_one) {
            (true, _) => (le64(&d, at + 16)? as usize, 32),
            (_, true) => (n32(at + 4)? as usize, 24),
            _ => (n32(at + 4)? as usize, 20),
        };
        if cut(&d, at, 4)? == b"TEST" {
            let (w, h) = (n32(at + head)? as usize, n32(at + head + 4)? as usize);
            if w == 0 || h == 0 || w > 4096 || h > 4096 {
                return None;
            }
            let rows = cut(&d, at + head + 8, w * h * 4)?;
            // The lowest line comes first.
            return png(w as u32, h as u32, rows.chunks_exact(w * 4).rev().flatten().copied().collect());
        }
        at = at.checked_add(head)?.checked_add(n)?;
    }
    None
}

fn dwg(s: &Source) -> Option<Vec<u8>> {
    let at = le32(&s.get(0, 32).filter(|h| h.starts_with(b"AC"))?, 13)? as u64;
    let h = s.some(at + 20, 1 + 9 * 8);
    let mut best = None;
    for e in h.get(1..)?.chunks_exact(9).take(*h.first()? as usize) {
        let (from, n) = (le32(e, 1)? as u64, le32(e, 5)? as usize);
        let d = || s.get(from, n.min(64 << 20));
        match e[0] {
            6 => return d(),
            2 => best = d().and_then(bitmap),
            3 if best.is_none() => best = d().and_then(metafile),
            _ => {}
        }
    }
    best
}

/// A bitmap as Windows has it in memory gets the beginning that a file needs.
fn bitmap(d: Vec<u8>) -> Option<Vec<u8>> {
    let bits = le16(&d, 14)?;
    let colors = match le32(&d, 32)? {
        0 if bits <= 8 => 1 << bits,
        n => n.min(256),
    };
    let mut out = b"BM".to_vec();
    out.extend((d.len() as u32 + 14).to_le_bytes());
    out.extend([0; 4]);
    out.extend(le32(&d, 0)?.checked_add(14 + colors * 4)?.to_le_bytes());
    out.extend(d);
    Some(out)
}

fn icns(d: &[u8]) -> Option<Vec<u8>> {
    if !d.starts_with(b"icns") {
        return None;
    }
    let mut all: Vec<(&[u8], &[u8])> = vec![];
    let mut at = 8;
    while let Some(n) = be32(d, at + 4).filter(|n| *n >= 8) {
        // The end of the file may be missing.
        let end = at.checked_add(n as usize)?.min(d.len());
        all.push((&d[at..at + 4], &d[at + 8..end]));
        at = end;
    }
    let get = |k: &[u8]| all.iter().find(|a| a.0 == k).map(|a| a.1);
    // The newer ones are whole files. The longest is the largest.
    let whole = |p: &&[u8]| p.starts_with(PNG) || p.starts_with(b"\0\0\0\x0cjP") || p.starts_with(b"\xff\x4f\xff\x51");
    if let Some(p) = all.iter().filter(|a| a.0 != b"icnV").map(|a| a.1).filter(whole).max_by_key(|p| p.len()) {
        return Some(p.to_vec());
    }
    for (name, mask, side) in [
        ("it32", "t8mk", 128usize),
        ("ic05", "", 32),
        ("ih32", "h8mk", 48),
        ("il32", "l8mk", 32),
        ("ic04", "", 16),
        ("is32", "s8mk", 16),
    ] {
        let Some(p) = get(name.as_bytes()) else { continue };
        let own = p.strip_prefix(b"ARGB");
        let p = own.unwrap_or(if name == "it32" { p.get(4..)? } else { p });
        let points = side * side;
        let planes = if own.is_some() { 4 } else { 3 };
        let all = if p.len() == points * 4 && own.is_none() {
            // Not packed, with an empty byte before each point.
            (1..4).flat_map(|c| p.iter().skip(c).step_by(4).copied()).collect()
        } else {
            spread(p, points * planes)
        };
        if all.len() < points * planes {
            continue;
        }
        let solid =
            if own.is_some() { Some(&all[..points]) } else { get(mask.as_bytes()).filter(|m| m.len() >= points) };
        let first = (planes - 3) * points;
        let out = (0..points).flat_map(|i| {
            [all[first + i], all[first + points + i], all[first + 2 * points + i], solid.map_or(255, |s| s[i])]
        });
        return png(side as u32, side as u32, out.collect());
    }
    None
}

/// A byte that comes many times is written once, with how often.
fn spread(d: &[u8], most: usize) -> Vec<u8> {
    let mut out = vec![];
    let mut i = 0;
    while i < d.len() && out.len() < most {
        let c = d[i] as usize;
        if c < 128 {
            out.extend(&d[i + 1..(i + c + 2).min(d.len())]);
            i += c + 2;
        } else {
            let Some(b) = d.get(i + 1) else { break };
            out.extend(std::iter::repeat_n(*b, c - 125));
            i += 2;
        }
    }
    out
}

/// A cursor that moves: a list of icons, how long each one stays, and in which order they come.
pub fn cursor(d: &[u8]) -> Option<Picture> {
    if !d.starts_with(b"RIFF") || d.get(8..12) != Some(b"ACON") {
        return None;
    }
    let (mut icons, mut rates, mut order, mut rate) = (vec![], vec![], vec![], 6);
    let mut at = 12;
    while let (Some(name), Some(n)) = (cut(d, at, 4), le32(d, at + 4)) {
        let from = at + 8;
        let end = from.checked_add(n as usize)?.min(d.len());
        let part = &d[from..end];
        let numbers = || part.chunks_exact(4).filter_map(|b| le32(b, 0)).take(1000).collect::<Vec<_>>();
        match name {
            b"LIST" if part.starts_with(b"fram") => {
                at = from + 4;
                continue;
            }
            b"anih" => rate = le32(part, 28).filter(|r| *r > 0).unwrap_or(6),
            b"rate" => rates = numbers(),
            b"seq " => order = numbers(),
            b"icon" if icons.len() < 500 => icons.push(part),
            _ => {}
        }
        at = end + (n as usize & 1);
    }
    let one = |i: &[u8]| {
        let mut i = i.to_vec();
        // The same as an icon, but for where its tip is.
        let many = le16(&i, 4)? as usize;
        *i.get_mut(2)? = 1;
        for e in 0..many {
            i.get_mut(6 + e * 16 + 4..6 + e * 16 + 8)?.fill(0);
        }
        decode::icon_file(i)
    };
    let mut pictures: Vec<Option<Picture>> = icons.iter().map(|i| one(i)).collect();
    if order.is_empty() {
        order = (0..icons.len() as u32).collect();
    }
    let first = order.iter().find_map(|i| pictures.get_mut(*i as usize)?.take())?;
    let start = first.levels.first()?.clone();
    let frames: Vec<Option<Arc<Pixels>>> = pictures.into_iter().map(|p| p.map(|p| p.levels[0].clone())).collect();
    let mut steps = vec![];
    for (n, i) in order.iter().enumerate() {
        let time = Duration::from_micros(rates.get(n).copied().unwrap_or(rate).clamp(1, 600) as u64 * 16_667);
        let f = frames.get(*i as usize)?;
        // All of them have to have the same size.
        let f = f.clone().filter(|f| (f.w, f.h) == (start.w, start.h)).unwrap_or(start.clone());
        steps.push((f, time));
    }
    let mut first = first;
    if steps.len() > 1 {
        let (send, next) = std::sync::mpsc::sync_channel(4);
        let go = move || {
            // Ends when nobody looks at it any more.
            while steps.iter().all(|s| send.send(s.clone()).is_ok()) {}
        };
        std::thread::Builder::new().name("cursor".into()).spawn(go).ok()?;
        first.moving = Some(Moving { next: std::sync::Mutex::new(next) });
    }
    first.opaque = false;
    Some(first)
}

/// Only the small picture that some programs put before a drawing. PostScript itself is a language of its own.
fn postscript(d: &[u8]) -> Option<Vec<u8>> {
    if d.starts_with(b"\xc5\xd0\xd3\xc6") {
        let part = |i: usize| cut(d, le32(d, i)? as usize, le32(d, i + 4)? as usize).filter(|p| !p.is_empty());
        if let Some(p) = part(20) {
            return Some(p.to_vec());
        }
        if let Some(p) = part(12).and_then(|p| metafile(p.to_vec())) {
            return Some(p);
        }
    }
    described(d).or_else(|| {
        let at = memchr::memmem::find(d, b"%%BeginPreview:")? + 15;
        let end = at + memchr::memchr(b'\n', &d[at..])?;
        let n: Vec<usize> =
            std::str::from_utf8(&d[at..end]).ok()?.split_whitespace().filter_map(|n| n.parse().ok()).collect();
        let [w, h, bits, ..] = n[..] else { return None };
        if w == 0 || h == 0 || w > 8192 || h > 8192 || !matches!(bits, 1 | 2 | 4 | 8) {
            return None;
        }
        let stop = end + memchr::memmem::find(&d[end..], b"%%EndPreview")?;
        let digits: Vec<u8> = d[end..stop].iter().filter_map(|c| (*c as char).to_digit(16).map(|v| v as u8)).collect();
        let bytes: Vec<u8> = digits.chunks_exact(2).map(|c| c[0] << 4 | c[1]).collect();
        let line = (w * bits).div_ceil(8);
        let mut out = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            for x in 0..w {
                let b = *bytes.get(y * line + x * bits / 8)? as usize;
                let v = b >> (8 - bits - x * bits % 8) & ((1 << bits) - 1);
                // With one bit a 1 is black.
                let v = if bits == 1 { 1 - v } else { v };
                let v = (v * 255 / ((1 << bits) - 1)) as u8;
                out.extend([v, v, v, 255]);
            }
        }
        png(w as u32, h as u32, out)
    })
}

/// Drawings for Windows are a list of what to draw. Windows itself does it, on white paper.
fn metafile(d: Vec<u8>) -> Option<Vec<u8>> {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::System::DataExchange::{METAFILEPICT, SetWinMetaFileBits};
    let d = unzipped(d)?;
    unsafe {
        let whole = le32(&d, 0) == Some(1) && d.get(40..44) == Some(b" EMF");
        let file = if whole {
            SetEnhMetaFileBits(&d)
        } else {
            let placed = le32(&d, 0) == Some(0x9ac6_cdd7);
            let body = if placed { d.get(22..)? } else { &d[..] };
            // The first number is the kind, the next how long the beginning is.
            if !matches!(le16(body, 0), Some(1 | 2)) || le16(body, 2) != Some(9) || body.len() < 24 {
                return None;
            }
            let mut size = METAFILEPICT { mm: 8, xExt: 0, yExt: 0, ..Default::default() };
            if placed {
                let n = |at: usize| le16(&d, at).map(|v| v as i16 as i32);
                let inch = le16(&d, 14).filter(|n| *n > 0)? as i32;
                size.xExt = (n(10)? - n(6)?).abs() * 2540 / inch;
                size.yExt = (n(12)? - n(8)?).abs() * 2540 / inch;
            }
            SetWinMetaFileBits(body, None, (size.xExt > 0 && size.yExt > 0).then_some(&size as *const _))
        };
        if file.is_invalid() {
            return None;
        }
        let mut h = ENHMETAHEADER::default();
        let known = GetEnhMetaFileHeader(file, size_of::<ENHMETAHEADER>() as u32, Some(&mut h));
        let (w, t) = ((h.rclFrame.right - h.rclFrame.left) as f64, (h.rclFrame.bottom - h.rclFrame.top) as f64);
        let mut out = None;
        if known > 0 && w >= 1.0 && t >= 1.0 && w / t < 1000.0 && t / w < 1000.0 {
            let z = 1600.0 / w.max(t);
            let (w, t) = ((w * z).ceil().max(1.0) as i32, (t * z).ceil().max(1.0) as i32);
            let head = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -t,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            };
            let about = BITMAPINFO { bmiHeader: head, ..Default::default() };
            let dc = CreateCompatibleDC(None);
            let mut bits = std::ptr::null_mut();
            if let Ok(b) = CreateDIBSection(Some(dc), &about, DIB_RGB_COLORS, &mut bits, None, 0) {
                let n = (w * t * 4) as usize;
                let old = SelectObject(dc, b.into());
                std::slice::from_raw_parts_mut(bits as *mut u8, n).fill(255);
                let _ = PlayEnhMetaFile(dc, file, &RECT { left: 0, top: 0, right: w, bottom: t });
                let _ = GdiFlush();
                let mut data = std::slice::from_raw_parts(bits as *const u8, n).to_vec();
                data.chunks_exact_mut(4).for_each(|p| {
                    p.swap(0, 2);
                    p[3] = 255;
                });
                out = png(w as u32, t as u32, data);
                SelectObject(dc, old);
                let _ = DeleteObject(b.into());
            }
            let _ = DeleteDC(dc);
        }
        let _ = DeleteEnhMetaFile(Some(file));
        out
    }
}

/// What a 3D printer is to do, when the program that made it put a picture into it.
pub fn print(d: &[u8]) -> Option<Vec<Block>> {
    let head = String::from_utf8_lossy(&d[..d.len().min(4 << 20)]);
    let mut best: Option<(usize, String)> = None;
    let mut rest = &head[..];
    while let Some(i) = rest.find("; thumbnail") {
        rest = &rest[i + 11..];
        let Some((first, body)) = rest.split_once('\n') else { break };
        if first.contains("begin")
            && let Some(end) = body.find("; thumbnail")
        {
            let words: String = body[..end].lines().map(|l| l.trim_start_matches(';').trim()).collect();
            if best.as_ref().is_none_or(|b| words.len() > b.0) {
                best = Some((words.len(), words));
            }
            rest = &body[end..];
        }
    }
    let tail = String::from_utf8_lossy(&d[d.len().saturating_sub(200_000)..]);
    let find = |names: &[&str]| {
        let lines = || tail.lines().chain(head.lines().take(3000)).filter_map(|l| l.strip_prefix(';'));
        names.iter().find_map(|n| {
            lines().find_map(|l| {
                let (a, b) = l.split_once(['=', ':'])?;
                a.trim().eq_ignore_ascii_case(n).then(|| b.trim().chars().take(200).collect::<String>())
            })
        })
    };
    let made = head
        .lines()
        .take(20)
        .find_map(|l| l.split_once("enerated by ").or(l.split_once("enerated with ")))
        .map(|m| m.1.to_string());
    let seconds = find(&["TIME"]).and_then(|t| t.parse::<f64>().ok()).map(crate::files::time_words);
    let mut out = vec![];
    out.extend(best.map(|b| unbase64(&b.1)).filter(|p| !p.is_empty()).map(Block::Picture));
    out.push(heading(1, "Print for a 3D printer"));
    out.push(facts(vec![
        (
            "Takes",
            find(&["estimated printing time (normal mode)", "total estimated time", "model printing time"])
                .or(seconds)
                .unwrap_or_default(),
        ),
        ("Printer", find(&["printer_model", "printer_settings_id", "TARGET_MACHINE.NAME"]).unwrap_or_default()),
        ("Material", find(&["filament_type", "filament_settings_id"]).unwrap_or_default()),
        (
            "Needs in grams",
            find(&["total filament used [g]", "filament used [g]", "total filament weight [g]"]).unwrap_or_default(),
        ),
        ("Needs", find(&["Filament used"]).unwrap_or_default()),
        ("Layers", find(&["total layer number", "LAYER_COUNT"]).unwrap_or_default()),
        ("Height of a layer", find(&["layer_height", "Layer height"]).unwrap_or_default()),
        ("Made with", made.unwrap_or_default()),
        ("Size", crate::files::size_words(d.len() as u64)),
    ]));
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{abuse, file, words};
    use super::*;

    fn dot(side: u32) -> Vec<u8> {
        png(side, side, [10, 20, 30, 255].repeat((side * side) as usize)).unwrap()
    }

    fn opens(name: &str, d: &[u8]) -> Option<(u32, u32)> {
        let p = decode::file(&file(name, d), &|| true).ok()?;
        Some((p.w, p.h))
    }

    #[test]
    fn small_pictures_in_large_files() {
        use std::io::Write;
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
        z.start_file("previews/preview.png", zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(&dot(9)).unwrap();
        let z = z.finish().unwrap().into_inner();
        assert_eq!(opens("a.sketch", &z), Some((9, 9)));
        assert!(matches!(inside(&file("b.fig", &z)), Some(Err(Trouble::File(w))) if w == NONE));
        let d = [b"\0\xff\xd8\xff rest".as_slice(), &dot(5), b"between", &dot(20), b"end"].concat();
        assert_eq!(opens("a.afphoto", &d), Some((20, 20)));
        abuse(&d, |b| drop(largest(&Source::Memory(b))));
    }

    #[test]
    fn blender() {
        for new in [false, true] {
            let mut d = if new { b"BLENDER17-01v0500".to_vec() } else { b"BLENDER-v402".to_vec() };
            for (name, body) in
                [(b"REND", vec![7; 5]), (b"TEST", [&3u32.to_le_bytes()[..], &2u32.to_le_bytes(), &[9; 24]].concat())]
            {
                d.extend(name);
                if new {
                    d.extend([0; 12]);
                    d.extend((body.len() as u64).to_le_bytes());
                    d.extend([0; 8]);
                } else {
                    d.extend((body.len() as u32).to_le_bytes());
                    d.extend([0; 16]);
                }
                d.extend(body);
            }
            assert_eq!(opens("a.blend", &d), Some((3, 2)), "{new}");
            abuse(&d, |b| drop(blend(&Source::Memory(b))));
        }
    }

    #[test]
    fn icons_of_a_mac() {
        let part = |n: &[u8], d: &[u8]| [n, &(d.len() as u32 + 8).to_be_bytes(), d].concat();
        let new = part(b"icns", &[part(b"ic11", &dot(4)), part(b"ic07", &dot(64))].concat());
        assert_eq!(opens("a.icns", &new), Some((64, 64)));
        // 256 times the same byte: twice 128 for each color.
        let old = part(b"icns", &[part(b"is32", &[0xfd, 7].repeat(6)), part(b"s8mk", &[255; 256])].concat());
        assert_eq!(opens("b.icns", &old), Some((16, 16)));
        abuse(&old, |b| drop(icns(&b)));
    }

    #[test]
    fn a_cursor_that_moves() {
        let p = dot(32);
        let mut icon = vec![0, 0, 2, 0, 1, 0, 32, 32, 0, 0, 5, 0, 5, 0];
        icon.extend((p.len() as u32).to_le_bytes());
        icon.extend(22u32.to_le_bytes());
        icon.extend(p);
        let part = |n: &[u8], d: &[u8]| {
            let mut v = [n, &(d.len() as u32).to_le_bytes(), d].concat();
            v.resize(v.len().next_multiple_of(2), 0);
            v
        };
        let list = [b"fram".to_vec(), part(b"icon", &icon), part(b"icon", &icon)].concat();
        let d = part(b"RIFF", &[b"ACON".to_vec(), part(b"anih", &[9; 36]), part(b"LIST", &list)].concat());
        let c = cursor(&d).unwrap();
        assert_eq!((c.w, c.h), (32, 32));
        let next = c.moving.unwrap().next.into_inner().unwrap();
        (0..9).for_each(|_| drop(next.recv().unwrap()));
        assert!(opens("a.ani", &d).is_some());
    }

    #[test]
    fn previews_of_postscript() {
        let d = b"%!PS-Adobe-3.0 EPSF-3.0\n%%BeginPreview: 9 2 1 2\n% FF80\n% 0000\n%%EndPreview\n";
        assert_eq!(opens("a.eps", d), Some((9, 2)));
        assert!(matches!(inside(&file("b.eps", b"%!PS\nshowpage")), Some(Err(Trouble::Unknown))));
        abuse(d, |b| drop(postscript(&b)));
        let mut dos = b"\xc5\xd0\xd3\xc6".to_vec();
        for n in [0u32, 0, 0, 0, 32, 5] {
            dos.extend(n.to_le_bytes());
        }
        dos.resize(32, 0);
        dos.extend(b"II*\0x");
        assert_eq!(postscript(&dos).unwrap(), b"II*\0x");
    }

    #[test]
    fn drawings_of_windows() {
        // One line, on a paper of 100 times 50, with 100 points for an inch.
        let mut d = 0x9ac6_cdd7u32.to_le_bytes().to_vec();
        for n in [0u16, 0, 0, 100, 50, 100, 0, 0, 0, 1, 9, 0x300, 0, 0, 0, 5, 0, 0] {
            d.extend(n.to_le_bytes());
        }
        let mut body = vec![];
        for r in [&[5u16, 0, 0x20c, 50, 100][..], &[5, 0, 0x213, 40, 90], &[3, 0, 0]] {
            body.extend(r.iter().flat_map(|n| n.to_le_bytes()));
        }
        let words = (18 + body.len() as u32) / 2;
        d[28..32].copy_from_slice(&words.to_le_bytes());
        d.extend(body);
        assert_eq!(opens("a.wmf", &d), Some((1600, 800)));
        abuse(&d[..], |b| drop(metafile(b)));
    }

    #[test]
    fn a_print() {
        let d = b"; generated by Slicer 1.0\n; thumbnail begin 16x16 4\n; aG\n; k=\n; thumbnail end\nG1 X1\n; estimated printing time (normal mode) = 1h 2m\n";
        let b = print(d).unwrap();
        assert_eq!(b[0], Block::Picture(b"hi".to_vec()));
        assert!(words(&b).contains("Takes\t1h 2m") && words(&b).contains("Slicer 1.0"));
        abuse(d, |b| drop(print(&b)));
    }
}
