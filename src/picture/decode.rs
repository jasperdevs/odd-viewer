//! From a file to a picture. The fast ways in Rust come first, then what Windows can read.

use super::*;
use crate::files;
use image::{AnimationDecoder, ImageDecoder};
use moxcms::{ColorProfile, Layout, TransformOptions};
use std::io::Cursor;
use std::path::Path;
use std::sync::OnceLock;
use std::sync::mpsc::sync_channel;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::core::*;

pub const DAMAGED: &str = "The file is damaged, or it is not what its name says.";

pub enum Trouble {
    /// The file can't be opened, with the words why.
    File(String),
    /// Nothing here knows it. The video part may still.
    Unknown,
    /// Longer than the graphics card or the memory allows.
    TooLarge,
}

type Answer = std::result::Result<Picture, Trouble>;

/// The largest side of a picture in a drawing program. Above it the numbers no longer fit.
const MOST: usize = 1 << 31;

/// Is there memory for a picture of this size, with so many bytes for each point? Asked before it is taken, because
/// a program that asks for more than there is ends at once. A tiny file can say that it is as large as a city.
pub fn room(w: usize, h: usize, each: usize) -> Option<()> {
    w.checked_mul(h)?.checked_mul(4).filter(|b| *b <= MOST)?;
    Vec::<u8>::new().try_reserve_exact(w.checked_mul(h)?.checked_mul(each)?).ok()
}

/// How large the file says it is, for the kinds that say it at the start.
fn says(data: &[u8]) -> Option<(u32, u32)> {
    if data.starts_with(b"\xff\xd8") {
        return jpeg_size(data);
    }
    image::ImageReader::new(Cursor::new(data)).with_guessed_format().ok()?.into_dimensions().ok()
}

pub fn file(path: &Path, wanted: &dyn Fn() -> bool) -> Answer {
    if let Some(d) = crate::more::pictures::inside(path) {
        let mut p = bytes(d?, Path::new(""))?;
        p.add_levels();
        return Ok(p);
    }
    let data = std::fs::read(path).map_err(|e| Trouble::File(why(&e)))?;
    if data.is_empty() {
        return Err(Trouble::File("The file is empty.".into()));
    }
    if !wanted() {
        return Err(Trouble::Unknown);
    }
    let mut p = bytes(data, path)?;
    if p.levels[0].bytes() > MOST {
        return Err(Trouble::TooLarge);
    }
    p.add_levels();
    Ok(p)
}

/// A picture that is inside a document. Not larger than a page needs it.
pub fn memory(data: Vec<u8>) -> Option<Pixels> {
    let p = bytes(data, Path::new("")).ok()?;
    let mut now = crate::views::picture::turned(p.levels.first()?, p.turn);
    while now.w.max(now.h) > 3000 {
        now = now.half();
    }
    Some(now)
}

/// An icon that is one of many in a file.
pub fn icon_file(data: Vec<u8>) -> Option<Picture> {
    let (w, h) = says(&data)?;
    room(w as usize, h as usize, 8)?;
    icon(&data).or_else(|| common(Arc::new(data), "ico"))
}

/// Asks only the first bytes.
pub fn size_of(data: &[u8]) -> Option<(u32, u32)> {
    if data.starts_with(b"\xff\xd8") {
        let (w, h) = jpeg_size(data)?;
        let turned = facts_of(data).1.is_some_and(|t| t.quarter % 2 == 1);
        return Some(if turned { (h, w) } else { (w, h) });
    }
    let known =
        image::ImageReader::new(Cursor::new(data)).with_guessed_format().ok().and_then(|r| r.into_dimensions().ok());
    known.or_else(|| {
        let p = bytes(data.to_vec(), Path::new("")).ok()?;
        Some(if p.turn.quarter % 2 == 1 { (p.h, p.w) } else { (p.w, p.h) })
    })
}

pub fn why(e: &std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::NotFound => "It is no longer there. Maybe it was moved or renamed.".into(),
        std::io::ErrorKind::PermissionDenied => "You have no permission to open it.".into(),
        _ if e.raw_os_error() == Some(32) => "Another program has it open.".into(),
        _ => "Windows can't read it.".into(),
    }
}

fn bytes(data: Vec<u8>, path: &Path) -> Answer {
    let ext = files::ends_with(path);
    let raw = matches!(
        ext.as_str(),
        "cr2"
            | "cr3"
            | "crw"
            | "nef"
            | "nrw"
            | "arw"
            | "srf"
            | "sr2"
            | "dng"
            | "raf"
            | "orf"
            | "rw2"
            | "pef"
            | "srw"
            | "x3f"
            | "erf"
            | "mrw"
            | "mef"
            | "mos"
            | "iiq"
            | "3fr"
            | "fff"
            | "rwl"
            | "kdc"
            | "dcr"
            | "gpr"
            | "raw"
    );
    if !raw
        && let Some((w, h)) = says(&data)
        && room(w as usize, h as usize, 8).is_none()
    {
        return Err(Trouble::TooLarge);
    }
    let data = Arc::new(data);
    let facts: Box<dyn FnOnce() -> Facts> = if matches!(data.get(..4), Some(b"II*\0" | b"MM\0*")) {
        // These are read from a copy of the whole file, which takes a while.
        let d = data.clone();
        let other = std::thread::spawn(move || facts_of(&d));
        Box::new(move || other.join().unwrap_or_default())
    } else {
        let facts = facts_of(&data);
        Box::new(move || facts)
    };
    let mut out = if raw {
        camera(&data, path)
    } else if data.starts_with(b"\xff\xd8") {
        jpeg(&data).or_else(|| windows_way(path, false))
    } else if data.starts_with(b"8BPS") {
        psd::read(&data)
    } else if data.starts_with(b"\xff\x0a") || data.get(4..8) == Some(b"JXL ") {
        jxl(&data)
    } else if data.starts_with(b"\0\0\0\x0cjP") || data.starts_with(b"\xff\x4f\xff\x51") {
        jpeg2000(&data)
    } else if data.get(4..8) == Some(b"ftyp") {
        windows_way(path, true).or_else(|| {
            let mut p = players_way(path)?;
            p.turn = Turn { quarter: heif_turn(&data), mirror: false };
            Some(p)
        })
    } else if matches!(ext.as_str(), "svg" | "svgz") || is_svg(&data) {
        svg(&data, path)
    } else if data.starts_with(b"PK\x03\x04") {
        painting(&data)
    } else if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"ACON") {
        crate::more::pictures::cursor(&data)
    } else {
        None
    };
    if out.is_none() && !raw {
        out = match &data[..data.len().min(4)] {
            b"\0\0\x01\0" => icon(&data),
            b"DDS " => plain_dds(&data),
            b"SDPX" | b"XPDS" => film(&data),
            b"\x59\xa6\x6a\x95" => sun(&data),
            _ => None,
        };
        out = out.or_else(|| common(data, &ext)).or_else(|| windows_way(path, false)).or_else(|| players_way(path));
    }
    let mut p = out.ok_or(Trouble::Unknown)?;
    let (facts, turned) = facts();
    if p.turn.quarter == 4 {
        p.turn = Turn::default();
    } else if p.turn == Turn::default() {
        p.turn = turned.unwrap_or_default();
    }
    p.facts = facts;
    Ok(p)
}

// ------------------------------------------------------------ colors

/// The profile of the screen the app is on. What a picture means by "red" is changed into what that screen shows as it.
static SCREEN: OnceLock<Option<ColorProfile>> = OnceLock::new();

thread_local! {
    /// It is read to be written into a file, for any screen.
    static PLAIN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Somebody waits for what this thread reads.
    pub static HURRY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The same picture in the colors every program expects.
pub fn to_keep(path: &Path) -> Option<Picture> {
    PLAIN.set(true);
    let p = std::panic::catch_unwind(|| file(path, &|| true).ok()).ok().flatten();
    PLAIN.set(false);
    p
}

pub fn set_screen_profile(data: Option<Vec<u8>>) {
    let p = data.and_then(|d| ColorProfile::new_from_slice(&d).ok()).filter(|p| !is_srgb(p));
    let _ = SCREEN.set(p);
}

fn is_srgb(p: &ColorProfile) -> bool {
    let s = ColorProfile::new_srgb();
    let near = |a: moxcms::Xyzd, b: moxcms::Xyzd| {
        (a.x - b.x).abs() < 0.004 && (a.y - b.y).abs() < 0.004 && (a.z - b.z).abs() < 0.004
    };
    if !(near(p.red_colorant, s.red_colorant)
        && near(p.green_colorant, s.green_colorant)
        && near(p.blue_colorant, s.blue_colorant))
    {
        return false;
    }
    // The same colors, but is the curve the same too?
    let opts = TransformOptions::default();
    let Ok(t) = p.create_transform_8bit(Layout::Rgb, &s, Layout::Rgb, opts) else { return true };
    let from = [32u8, 32, 32, 96, 96, 96, 160, 160, 160, 224, 224, 224];
    let mut to = [0u8; 12];
    t.transform(&from, &mut to).is_ok() && from.iter().zip(&to).all(|(a, b)| a.abs_diff(*b) <= 2)
}

/// From red, green, blue, alpha to what the graphics card wants.
fn finish(w: u32, h: u32, mut data: Vec<u8>, profile: Option<&[u8]>, opaque: bool) -> Picture {
    let paint = Paint::new(profile, opaque);
    let solid: Vec<bool> = data.par_chunks_mut(w as usize * 4 * LINES).map(|c| paint.over(c)).collect();
    Picture::new(Pixels { w, h, data }, solid.iter().all(|s| *s))
}

/// The same, for what becomes red, green, blue, alpha only now: `fill` writes the lines from `y` on.
/// So nothing has to be in memory twice, and all is done while it is close to the processor.
fn finish_from(
    (w, h): (u32, u32),
    profile: Option<&[u8]>,
    opaque: bool,
    fill: impl Fn(usize, &mut [u8]) -> Option<()> + Sync,
) -> Option<Picture> {
    let paint = Paint::new(profile, opaque);
    let mut data = vec![0u8; w as usize * h as usize * 4];
    let solid: Option<Vec<bool>> = data
        .par_chunks_mut((w as usize * 4 * LINES).max(1))
        .enumerate()
        .map(|(i, c)| {
            fill(i * LINES, c)?;
            Some(paint.over(c))
        })
        .collect();
    Some(Picture::new(Pixels { w, h, data }, solid?.iter().all(|s| *s)))
}

/// So many lines are changed at once.
const LINES: usize = 16;

struct Paint {
    change: Option<Arc<dyn moxcms::TransformExecutor<u8> + Send + Sync>>,
    opaque: bool,
}

impl Paint {
    fn new(profile: Option<&[u8]>, opaque: bool) -> Paint {
        let from = profile.and_then(|d| ColorProfile::new_from_slice(d).ok());
        let screen = SCREEN.get().and_then(|s| s.as_ref()).filter(|_| !PLAIN.get());
        let from = match from {
            Some(p) if p.color_space != moxcms::DataColorSpace::Rgb => None,
            Some(p) if is_srgb(&p) => None,
            p => p,
        };
        let mut change = None;
        if from.is_some() || screen.is_some() {
            let srgb = ColorProfile::new_srgb();
            let (a, b) = (from.as_ref().unwrap_or(&srgb), screen.unwrap_or(&srgb));
            change = a.create_transform_8bit(Layout::Rgba, b, Layout::Rgba, TransformOptions::default()).ok();
        }
        Paint { change, opaque }
    }

    /// Says whether nothing in it is see-through.
    fn over(&self, c: &mut [u8]) -> bool {
        if let Some(t) = &self.change {
            let copy = c.to_vec();
            let _ = t.transform(&copy, c);
        }
        if self.opaque {
            c.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
            return true;
        }
        let mut least = 255;
        for p in c.chunks_exact_mut(4) {
            let a = p[3] as u32;
            least = least.min(p[3]);
            let m = |c: u8| ((c as u32 * a + 127) / 255) as u8;
            let (r, g, b) = (p[0], p[1], p[2]);
            (p[0], p[1], p[2]) = (m(b), m(g), m(r));
        }
        least == 255
    }
}

// ------------------------------------------------------------ kinds of pictures

fn jpeg(data: &[u8]) -> Option<Picture> {
    use zune_jpeg::JpegDecoder;
    use zune_jpeg::zune_core::bytestream::ZCursor;
    use zune_jpeg::zune_core::colorspace::ColorSpace;
    use zune_jpeg::zune_core::options::DecoderOptions;
    let options = DecoderOptions::default()
        .set_strict_mode(false)
        .set_max_width(1 << 16)
        .set_max_height(1 << 16)
        .jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut d = JpegDecoder::new_with_options(ZCursor::new(data), options);
    d.decode_headers().ok()?;
    let profile = d.icc_profile();
    let about = d.info()?;
    let plain = SCREEN.get().is_none_or(|s| s.is_none())
        && profile.as_ref().is_none_or(|p| {
            ColorProfile::new_from_slice(p)
                .map_or(true, |p| is_srgb(&p) || p.color_space != moxcms::DataColorSpace::Rgb)
        });
    let (w, h) = (about.width as u32, about.height as u32);
    room(w as usize, h as usize, 8)?;
    // To use all cores takes more work in all. That is only worth it while somebody waits.
    let large = HURRY.get() && w as usize * h as usize >= 2_000_000;
    let at_once = |data, options| if large { jpeg::read(data, options) } else { None };
    if plain {
        let options = options.jpeg_set_out_colorspace(ColorSpace::BGRA);
        d.set_options(options);
        let data = at_once(data, options).or_else(|| d.decode().ok())?;
        return (data.len() == w as usize * h as usize * 4).then(|| Picture::new(Pixels { w, h, data }, true));
    }
    let data = at_once(data, options).or_else(|| d.decode().ok())?;
    (data.len() == w as usize * h as usize * 4).then(|| finish(w, h, data, profile.as_deref(), true))
}

/// The small picture a camera puts in front of the large one. Shown until that is ready.
pub fn quick_look(path: &Path) -> Option<Picture> {
    let head = files::head(path, 256 * 1024).ok()?;
    let exif = exif::Reader::new().read_from_container(&mut Cursor::new(&head)).ok()?;
    let at = |t| exif.get_field(t, exif::In::THUMBNAIL)?.value.get_uint(0);
    let (from, n) =
        (at(exif::Tag::JPEGInterchangeFormat)? as usize, at(exif::Tag::JPEGInterchangeFormatLength)? as usize);
    let mut p = jpeg(exif.buf().get(from..from + n)?)?;
    let turn = exif.get_field(exif::Tag::Orientation, exif::In::PRIMARY).and_then(|f| f.value.get_uint(0));
    p.turn = Turn::from_exif(turn.unwrap_or(1));
    Some(p)
}

/// The part of a JPEG before its points begin.
fn jpeg_head(data: &[u8]) -> &[u8] {
    let mut i = 2;
    while let (Some([0xff, m]), Some([a, b])) = (data.get(i..i + 2), data.get(i + 2..i + 4)) {
        i += if *m == 0xff { 1 } else { 2 + ((*a as usize) << 8 | *b as usize) };
        if *m == 0xda {
            return &data[..i.min(data.len())];
        }
    }
    data
}

/// How large a picture is, without reading all of it.
pub fn jpeg_size(data: &[u8]) -> Option<(u32, u32)> {
    let mut i = 2;
    loop {
        while *data.get(i)? != 0xff {
            i += 1;
        }
        while *data.get(i)? == 0xff {
            i += 1;
        }
        let m = data[i];
        i += 1;
        if matches!(m, 0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb) {
            let n = |a: usize| Some((*data.get(a)? as u32) << 8 | *data.get(a + 1)? as u32);
            return Some((n(i + 5)?, n(i + 3)?));
        }
        if m == 0xda || m == 0xd9 {
            return None;
        }
        if !(0xd0..=0xd8).contains(&m) && m != 1 {
            i += (*data.get(i)? as usize) << 8 | *data.get(i + 1)? as usize;
        }
    }
}

/// Every camera puts a finished JPEG into its raw file. It is what the photographer saw, and it is there at once.
fn camera(data: &[u8], path: &Path) -> Option<Picture> {
    let mut best: Option<(u64, usize)> = None;
    for at in memchr::memmem::find_iter(data, b"\xff\xd8\xff") {
        if let Some((w, h)) = jpeg_size(&data[at..]).filter(|s| s.0 > 300 && s.1 > 200) {
            let area = w as u64 * h as u64;
            if best.is_none_or(|b| area > b.0) {
                best = Some((area, at));
            }
        }
    }
    let quick = best.filter(|b| b.0 > 1_500_000).and_then(|b| jpeg(&data[b.1..]));
    quick.or_else(|| windows_way(path, false)).or_else(|| best.and_then(|b| jpeg(&data[b.1..])))
}

fn jxl(data: &[u8]) -> Option<Picture> {
    let mut image = jxl_oxide::JxlImage::builder().read(Cursor::new(data)).ok()?;
    image.request_color_encoding(jxl_oxide::EnumColourEncoding::srgb(jxl_oxide::RenderingIntent::Relative));
    room(image.width() as usize, image.height() as usize, 40)?;
    let frame = image.render_frame(0).ok()?;
    let mut s = frame.stream();
    let (w, h, c) = (s.width(), s.height(), s.channels() as usize);
    let mut all = vec![0f32; w as usize * h as usize * c];
    s.write_to_buffer(&mut all);
    drop(s);
    drop(frame);
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    let mut p = finish_from((w, h), None, c % 2 == 1, |y, out| {
        for (o, i) in out.chunks_exact_mut(4).zip(all[y * w as usize * c..].chunks_exact(c)) {
            match c {
                1 | 2 => o[..3].fill(b(i[0])),
                _ => (o[0], o[1], o[2]) = (b(i[0]), b(i[1]), b(i[2])),
            }
            o[3] = if c == 2 || c == 4 { b(i[c - 1]) } else { 255 };
        }
        Some(())
    })?;
    // It has already been turned the right way.
    p.turn = Turn { quarter: 4, mirror: false };
    Some(p)
}

fn jpeg2000(data: &[u8]) -> Option<Picture> {
    let image = hayro_jpeg2000::Image::new(data, &Default::default()).ok()?;
    let (w, h, alpha) = (image.width(), image.height(), image.has_alpha());
    room(w as usize, h as usize, 24)?;
    let mut with = hayro_jpeg2000::DecoderContext::default();
    let data = image.decode(&mut with).ok()?.data_u8().ok()?;
    let n = (data.len() / (w as usize * h as usize).max(1)).max(1);
    finish_from((w, h), None, !alpha, |y, out| {
        // Lines that are missing at the end stay white.
        out.fill(255);
        for (o, i) in out.chunks_exact_mut(4).zip(data.get(y * w as usize * n..).unwrap_or(&[]).chunks_exact(n)) {
            match n {
                1 | 2 => o[..3].fill(i[0]),
                4 if !alpha => {
                    let k = i[3] as u32;
                    (0..3).for_each(|c| o[c] = ((255 - i[c] as u32) * (255 - k) / 255) as u8);
                }
                _ => o[..3].copy_from_slice(&i[..3]),
            }
            if alpha {
                o[3] = i[n - 1];
            }
        }
        Some(())
    })
}

fn is_svg(data: &[u8]) -> bool {
    let head = &data[..data.len().min(1024)];
    let s = String::from_utf8_lossy(head);
    s.contains("<svg") && s.trim_start_matches('\u{feff}').trim_start().starts_with('<')
}

fn svg(data: &[u8], path: &Path) -> Option<Picture> {
    use resvg::usvg::{FontResolver, FontdbResolver, ImageHrefResolver, Options, Resolvers, Tree};
    let mut options = Options { resources_dir: path.parent().map(|p| p.to_owned()), ..Default::default() };
    options.font_family = "Segoe UI".into();
    static FONTS: OnceLock<Box<dyn FontResolver>> = OnceLock::new();
    let font = &**FONTS.get_or_init(|| match super::fonts::Fonts::new() {
        Some(f) => Box::new(f),
        None => Box::new(FontdbResolver::default()),
    });
    let image_href = ImageHrefResolver {
        resolve_data: Box::new(|kind, data, o, r| {
            if let Some((w, h)) = says(&data) {
                room(w as usize, h as usize, 8)?;
            }
            (ImageHrefResolver::default_data_resolver())(kind, data, o, r)
        }),
        // Only what lies beside it, never from the network.
        resolve_string: Box::new(|name, o, r| {
            let folder = o.resources_dir.as_ref().filter(|f| !f.as_os_str().is_empty())?;
            let data = std::fs::read(files::named_in(folder, name, true)?).ok()?;
            if let Some((w, h)) = says(&data) {
                room(w as usize, h as usize, 8)?;
            }
            (ImageHrefResolver::default_data_resolver())("text/plain", Arc::new(data), o, r)
        }),
    };
    let tree = Tree::from_data(data, &options, &Resolvers { font, image_href }).ok()?;
    let (w, h) = (tree.size().width(), tree.size().height());
    let d = Arc::new(Drawing { tree });
    // Sharp on a large screen from the start, whatever size the file says it has.
    let scale = (2048.0 / w.max(h)).min(64.0);
    let first = d.draw(0.0, 0.0, scale, (w * scale).ceil() as u32, (h * scale).ceil() as u32)?;
    let opaque = first.data.par_chunks(1 << 16).all(|c| c.chunks_exact(4).all(|p| p[3] == 255));
    let mut p = Picture::new(first, opaque);
    (p.w, p.h) = (w.ceil() as u32, h.ceil() as u32);
    p.drawing = Some(d);
    Some(p)
}

fn u32_at(d: &[u8], at: usize) -> Option<u32> {
    d.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()))
}

/// An icon holds several sizes. The largest is often a PNG of its own.
fn icon(data: &[u8]) -> Option<Picture> {
    let n = u16::from_le_bytes(data.get(4..6)?.try_into().ok()?) as usize;
    let one = |i: usize| {
        let e = data.get(6 + i * 16..22 + i * 16)?;
        let side = if e[0] == 0 { 256 } else { e[0] as u32 };
        Some((side, u16::from_le_bytes([e[6], e[7]]), u32_at(e, 8)? as usize, u32_at(e, 12)? as usize))
    };
    let (_, _, size, at) = (0..n).filter_map(one).max_by_key(|e| (e.0, e.1))?;
    let inside = data.get(at..at.checked_add(size)?.min(data.len()))?;
    if inside.starts_with(b"\x89PNG") { common(Arc::new(inside.to_vec()), "png") } else { None }
}

/// Textures that are not compressed: each point has its bits where the file says.
fn plain_dds(d: &[u8]) -> Option<Picture> {
    let (h, w, flags, bits) = (u32_at(d, 12)?, u32_at(d, 16)?, u32_at(d, 80)?, u32_at(d, 88)?);
    if flags & 4 != 0 || !matches!(bits, 8 | 16 | 24 | 32) {
        return None;
    }
    let masks = [u32_at(d, 92)?, u32_at(d, 96)?, u32_at(d, 100)?, if flags & 1 != 0 { u32_at(d, 104)? } else { 0 }];
    let n = bits as usize / 8;
    let size = (w as usize).checked_mul(h as usize)?.checked_mul(n)?;
    let points = d.get(128..128usize.checked_add(size)?)?;
    room(w as usize, h as usize, 4)?;
    let part = |v: u32, m: u32| {
        if m == 0 { 0 } else { (((v & m) >> m.trailing_zeros()) as u64 * 255 / (m >> m.trailing_zeros()) as u64) as u8 }
    };
    let mut out = Vec::with_capacity(size / n * 4);
    for p in points.chunks_exact(n) {
        let mut b = [0u8; 4];
        b[..n].copy_from_slice(p);
        let v = u32::from_le_bytes(b);
        let c = masks.map(|m| part(v, m));
        let gray = masks[1] == 0 && masks[2] == 0;
        out.extend([
            c[0],
            if gray { c[0] } else { c[1] },
            if gray { c[0] } else { c[2] },
            if masks[3] == 0 { 255 } else { c[3] },
        ]);
    }
    Some(finish(w, h, out, None, masks[3] == 0))
}

/// Scans of film. The usual ones, red, green and blue in one piece. The player takes the others, but slowly.
fn film(d: &[u8]) -> Option<Picture> {
    let big = d.starts_with(b"SDPX");
    let n4 = |at: usize| u32_at(d, at).map(|v| if big { v.swap_bytes() } else { v });
    let (from, w, h) = (n4(4)? as usize, n4(772)?, n4(776)?);
    if w == 0 || h == 0 {
        return None;
    }
    let n = match d.get(800)? {
        50 => 3,
        51 => 4,
        _ => return None,
    };
    let packed = n4(804)?;
    let packed = if big { packed >> 16 } else { packed & 0xffff };
    let count = (w as usize).checked_mul(h as usize)?;
    room(w as usize, h as usize, 4)?;
    let data = d.get(from..)?;
    let mut out = vec![255u8; count.checked_mul(4)?];
    let to = out.par_chunks_exact_mut(4);
    match d.get(803)? {
        8 if (w as usize * n).is_multiple_of(4) => {
            to.zip(data.get(..count * n)?.par_chunks_exact(n)).for_each(|(o, i)| o[..n].copy_from_slice(i));
        }
        10 if n == 3 && packed == 1 => to.zip(data.get(..count * 4)?.par_chunks_exact(4)).for_each(|(o, i)| {
            let v = u32::from_le_bytes(i.try_into().unwrap());
            let v = if big { v.swap_bytes() } else { v };
            o[..3].copy_from_slice(&[(v >> 24) as u8, (v >> 14) as u8, (v >> 4) as u8]);
        }),
        16 if (w as usize * n).is_multiple_of(2) => {
            to.zip(data.get(..count * n * 2)?.par_chunks_exact(n * 2))
                .for_each(|(o, i)| (0..n).for_each(|c| o[c] = i[c * 2 + !big as usize]));
        }
        _ => return None,
    }
    Some(finish(w, h, out, None, n == 3))
}

/// Pictures of old Sun computers, with all colors.
fn sun(d: &[u8]) -> Option<Picture> {
    let n4 = |i: usize| u32_at(d, i * 4).map(u32::swap_bytes);
    let (w, h, bits, how) = (n4(1)?, n4(2)?, n4(3)?, n4(5)?);
    if !matches!(bits, 24 | 32) || how > 3 || w == 0 || h == 0 {
        return None;
    }
    room(w as usize, h as usize, 8)?;
    let n = bits as usize / 8;
    let row = (w as usize * n).next_multiple_of(2);
    let mut data = std::borrow::Cow::Borrowed(d.get(32usize.checked_add(n4(7)? as usize)?..)?);
    if how == 2 {
        let all = row * h as usize;
        let mut out = Vec::with_capacity(all);
        let mut i = data.iter().copied();
        while out.len() < all {
            match i.next()? {
                0x80 => match i.next()? {
                    0 => out.push(0x80),
                    many => {
                        let v = i.next()?;
                        out.extend(std::iter::repeat_n(v, many as usize + 1));
                    }
                },
                v => out.push(v),
            }
        }
        data = out.into();
    }
    let mut out = vec![255u8; w as usize * h as usize * 4];
    let rows = data.get(..row * h as usize)?.par_chunks_exact(row.max(1));
    out.par_chunks_exact_mut((w as usize * 4).max(1)).zip(rows).for_each(|(o, i)| {
        for (o, i) in o.chunks_exact_mut(4).zip(i.chunks_exact(n)) {
            o[..3].copy_from_slice(&i[n - 3..]);
            if how != 3 {
                o.swap(0, 2);
            }
        }
    });
    Some(finish(w, h, out, None, true))
}

/// The player turns a picture that is in one piece, but not one that is put together from tiles.
fn heif_turn(data: &[u8]) -> u8 {
    let head = &data[..data.len().min(1 << 16)];
    let find = |what: &[u8]| memchr::memmem::find(head, what);
    match (find(b"grid\0"), find(b"irot")) {
        (Some(_), Some(at)) => match head.get(at + 4) {
            Some(b) if b & 3 != 0 => 4 - (b & 3),
            _ => 4,
        },
        _ => 4,
    }
}

/// The player knows a hundred rare kinds more.
fn players_way(path: &Path) -> Option<Picture> {
    let (w, h, mut d) = crate::preview::still(path)?;
    room(w as usize, h as usize, 4)?;
    d.chunks_exact_mut(4).for_each(|p| {
        p.swap(0, 2);
        p[3] = 255;
    });
    Some(finish(w, h, d, None, true))
}

/// Krita and OpenRaster files are archives with the finished picture in them.
fn painting(data: &[u8]) -> Option<Picture> {
    use std::io::Read;
    let mut z = zip::ZipArchive::new(Cursor::new(data)).ok()?;
    let name = ["mergedimage.png", "Thumbnails/thumbnail.png", "QuickLook/Thumbnail.png", "preview.png"]
        .into_iter()
        .find(|n| z.index_for_name(n).is_some())?;
    let mut out = vec![];
    z.by_name(name).ok()?.take(300 << 20).read_to_end(&mut out).ok()?;
    common(Arc::new(out), "png")
}

fn common(data: Arc<Vec<u8>>, ext: &str) -> Option<Picture> {
    use image::ImageFormat as F;
    let format = image::guess_format(&data).ok().or_else(|| F::from_extension(ext))?;
    let moves = match format {
        F::Gif => true,
        F::Png => memchr::memmem::find(&data[..data.len().min(4096)], b"acTL").is_some(),
        F::WebP => memchr::memmem::find(&data[..data.len().min(64)], b"ANIM").is_some(),
        _ => false,
    };
    if moves && let Some(p) = moving(data.clone(), format) {
        return Some(p);
    }
    let mut reader = image::ImageReader::with_format(Cursor::new(&**data), format);
    reader.no_limits();
    let mut d = reader.into_decoder().ok()?;
    let profile = d.icc_profile().ok().flatten();
    let turn = d.orientation().map(|o| Turn::from_exif(o.to_exif() as u32)).unwrap_or_default();
    let color = d.color_type();
    let (w, h) = d.dimensions();
    room(w as usize, h as usize, color.bytes_per_pixel() as usize + if color.bytes_per_pixel() > 4 { 16 } else { 4 })?;
    let bright = matches!(format, F::OpenExr | F::Hdr);
    let done = |mut p: Picture| {
        p.turn = turn;
        Some(p)
    };
    let (profile, opaque, line) = (profile.as_deref(), !color.has_alpha(), (w as usize * 4).max(1));
    if format == F::Bmp
        && color == image::ColorType::Rgb8
        && let Some(rows) = parts::Rows::of_bitmap(&data, w as usize, h as usize)
    {
        let fill = |y: usize, out: &mut [u8]| {
            out.chunks_exact_mut(line).enumerate().for_each(|(i, o)| rows.read(y + i, o));
            Some(())
        };
        return done(finish_from((w, h), profile, opaque, fill)?);
    }
    if format == F::Png
        && matches!(color.bytes_per_pixel(), 1..=4)
        && let Some(out) = png::read(&data)
    {
        return done(finish(w, h, out, profile, opaque));
    }
    if format == F::Tiff
        && let Some(strips) = parts::Strips::of(&data, h as usize)
        && strips.rows < h as usize
    {
        // Each bundle is as many lines as are finished at once, or more when the strips are higher.
        let lines = LINES.next_multiple_of(strips.rows);
        let mut out = vec![0u8; line * h as usize];
        let good = out.par_chunks_mut(line * lines).enumerate().all(|(i, out)| {
            let Some(p) = strips.read(i * lines / strips.rows, lines) else { return false };
            let right = p.color() == color && p.width() == w && p.height() as usize == out.len() / line;
            right && to_rgba(&p, 0, out).is_some()
        });
        if good {
            return done(finish(w, h, out, profile, opaque));
        }
    }
    let picture = image::DynamicImage::from_decoder(d).ok()?;
    drop(data);
    if bright {
        return done(finish_from((w, h), profile, opaque, |y, out| calm(&picture, y, out))?);
    }
    if let image::DynamicImage::ImageRgba8(p) = picture {
        return done(finish(w, h, p.into_raw(), profile, opaque));
    }
    done(finish_from((w, h), profile, opaque, |y, out| to_rgba(&picture, y, out))?)
}

/// Some lines of a picture as red, green, blue, alpha.
fn to_rgba(p: &image::DynamicImage, y: usize, out: &mut [u8]) -> Option<()> {
    use image::DynamicImage as D;
    let w = p.width() as usize;
    let from = y * w;
    let to = out.chunks_exact_mut(4);
    match p {
        D::ImageRgb8(p) => to
            .zip(p.as_raw()[from * 3..].chunks_exact(3))
            .for_each(|(o, i)| o.copy_from_slice(&[i[0], i[1], i[2], 255])),
        D::ImageLuma8(p) => to.zip(&p.as_raw()[from..]).for_each(|(o, i)| o.copy_from_slice(&[*i, *i, *i, 255])),
        D::ImageLumaA8(p) => to
            .zip(p.as_raw()[from * 2..].chunks_exact(2))
            .for_each(|(o, i)| o.copy_from_slice(&[i[0], i[0], i[0], i[1]])),
        D::ImageRgba8(p) => out.copy_from_slice(p.as_raw().get(from * 4..)?.get(..out.len())?),
        _ => {
            let part = p.crop_imm(0, y as u32, w as u32, (out.len() / (w * 4).max(1)) as u32);
            out.copy_from_slice(part.into_rgba8().as_raw().get(..out.len())?);
        }
    }
    Some(())
}

/// Light that is brighter than a screen can show is brought into what it can. Some lines of it.
fn calm(p: &image::DynamicImage, y: usize, out: &mut [u8]) -> Option<()> {
    let (all, n) = match p {
        image::DynamicImage::ImageRgb32F(p) => (p.as_raw(), 3),
        image::DynamicImage::ImageRgba32F(p) => (p.as_raw(), 4),
        _ => return None,
    };
    let f = |v: f32| {
        let v = (v.max(0.0) * 0.8).min(1e6);
        let v = ((v * (2.51 * v + 0.03)) / (v * (2.43 * v + 0.59) + 0.14)).clamp(0.0, 1.0);
        ((if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }) * 255.0 + 0.5) as u8
    };
    for (o, i) in out.chunks_exact_mut(4).zip(all[y * p.width() as usize * n..].chunks_exact(n)) {
        let solid = if n == 4 { (i[3].clamp(0.0, 1.0) * 255.0) as u8 } else { 255 };
        o.copy_from_slice(&[f(i[0]), f(i[1]), f(i[2]), solid]);
    }
    Some(())
}

type Frames = image::Frames<'static>;

fn frames(data: Arc<Vec<u8>>, format: image::ImageFormat) -> Option<Frames> {
    struct Shared(Arc<Vec<u8>>);
    impl AsRef<[u8]> for Shared {
        fn as_ref(&self) -> &[u8] {
            &self.0
        }
    }
    let c = Cursor::new(Shared(data));
    Some(match format {
        image::ImageFormat::Gif => image::codecs::gif::GifDecoder::new(c).ok()?.into_frames(),
        image::ImageFormat::WebP => image::codecs::webp::WebPDecoder::new(c).ok()?.into_frames(),
        _ => image::codecs::png::PngDecoder::new(c).ok()?.apng().ok()?.into_frames(),
    })
}

fn moving(data: Arc<Vec<u8>>, format: image::ImageFormat) -> Option<Picture> {
    let ready = |f: image::Frame| {
        let (n, d) = f.delay().numer_denom_ms();
        let ms = n as f32 / d.max(1) as f32;
        // As browsers do it: who writes 0 did not mean "as fast as you can".
        let ms = if ms <= 10.0 { 100.0 } else { ms };
        let b = f.into_buffer();
        let (w, h) = b.dimensions();
        (finish(w, h, b.into_raw(), None, false), Duration::from_micros((ms * 1000.0) as u64))
    };
    let (send, next) = sync_channel(4);
    let (tell, told) = sync_channel(1);
    std::thread::Builder::new()
        .name("moving picture".into())
        .spawn(move || {
            let one = |p: Picture| p.levels.into_iter().next().unwrap();
            let Some(mut all) = frames(data.clone(), format) else { return };
            let Some(Ok(first)) = all.next() else { return };
            let (first, wait) = ready(first);
            let start = first.levels[0].clone();
            // Only one: it stands still.
            let Some(Ok(second)) = all.next() else {
                let _ = tell.send((first, false));
                return;
            };
            let second = ready(second);
            let gone = tell.send((first, true)).is_err();
            if gone || send.send((start, wait)).is_err() || send.send((one(second.0), second.1)).is_err() {
                return;
            }
            loop {
                let mut n = 0;
                for f in all {
                    // The rest is damaged: go on with what is good.
                    let Ok(f) = f else { break };
                    let (p, d) = ready(f);
                    if send.send((one(p), d)).is_err() {
                        return;
                    }
                    n += 1;
                }
                let Some(again) = frames(data.clone(), format) else { return };
                all = again;
                if n > 100_000 {
                    return;
                }
            }
        })
        .ok()?;
    let (mut first, moves) = told.recv().ok()?;
    if !moves {
        return Some(first);
    }
    first.opaque = false;
    first.moving = Some(Moving { next: std::sync::Mutex::new(next) });
    Some(first)
}

/// What Windows can read: HEIC and AVIF with its free extensions, raw files, JPEG XR.
fn windows_way(path: &Path, turned: bool) -> Option<Picture> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let make: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let w = files::wide(path);
        let d = make
            .CreateDecoderFromFilename(
                PCWSTR(w.as_ptr()),
                None,
                windows::Win32::Foundation::GENERIC_READ,
                WICDecodeMetadataCacheOnDemand,
            )
            .ok()?;
        let frame = d.GetFrame(0).ok()?;
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h).ok()?;
        let format = frame.GetPixelFormat().ok()?;
        let about: Option<IWICPixelFormatInfo2> = make.CreateComponentInfo(&format).ok().and_then(|i| i.cast().ok());
        let see_through = about.and_then(|a| a.SupportsTransparency().ok()).is_none_or(|b| b.as_bool());
        let to = make.CreateFormatConverter().ok()?;
        to.Initialize(
            &frame,
            &GUID_WICPixelFormat32bppRGBA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )
        .ok()?;
        let bytes = (w as usize).checked_mul(h as usize)?.checked_mul(4).filter(|b| *b <= MOST)?;
        room(w as usize, h as usize, 4)?;
        let mut data = vec![0u8; bytes];
        // In parts, because one call can only take so much.
        let line = w as usize * 4;
        for (i, part) in data.chunks_mut(line * 1024).enumerate() {
            let rows = (part.len() / line) as i32;
            let r = WICRect { X: 0, Y: i as i32 * 1024, Width: w as i32, Height: rows };
            to.CopyPixels(&r, line as u32, part).ok()?;
        }
        let mut profile = None;
        let mut count = 0;
        let _ = frame.GetColorContexts(&mut [], &mut count);
        if count > 0 {
            let mut all: Vec<_> = (0..count).map(|_| make.CreateColorContext().ok()).collect();
            if frame.GetColorContexts(&mut all, &mut count).is_ok() {
                for c in all.into_iter().flatten() {
                    let mut n = 0;
                    let _ = c.GetProfileBytes(&mut [], &mut n);
                    if n > 128 {
                        let mut b = vec![0u8; n as usize];
                        if c.GetProfileBytes(&mut b, &mut n).is_ok() {
                            profile = Some(b);
                        }
                    }
                }
            }
        }
        let mut p = finish(w, h, data, profile.as_deref(), !see_through);
        if turned {
            // HEIC is already the right way round when it comes from Windows.
            p.turn = Turn { quarter: 4, mirror: false };
        }
        Some(p)
    }
}

// ------------------------------------------------------------ what the camera wrote down

type Facts = (Vec<(String, String)>, Option<Turn>);

fn facts_of(data: &[u8]) -> Facts {
    use exif::{In, Tag, Value};
    // Without them it would be looked for in all the points.
    let data = if data.starts_with(b"\xff\xd8") { jpeg_head(data) } else { data };
    let Ok(e) = exif::Reader::new()
        .continue_on_error(true)
        .read_from_container(&mut Cursor::new(data))
        .or_else(|e| e.distill_partial_result(|_| {}))
    else {
        return (vec![], None);
    };
    let words = |t: Tag| {
        let f = e.get_field(t, In::PRIMARY)?;
        let s = match &f.value {
            Value::Ascii(a) => {
                a.iter().map(|a| String::from_utf8_lossy(a).trim().to_string()).collect::<Vec<_>>().join(" ")
            }
            _ => f.display_value().with_unit(&e).to_string(),
        };
        let s = s.trim_matches(|c: char| c == '\0' || c.is_whitespace()).to_string();
        (!s.is_empty()).then_some(s)
    };
    let real = |t: Tag| match &e.get_field(t, In::PRIMARY)?.value {
        Value::Rational(r) => r.first().map(|r| r.to_f64()).filter(|v| v.is_finite()),
        v => v.get_uint(0).map(|v| v as f64),
    };
    let mut out = vec![];
    let mut add = |name: &str, v: Option<String>| {
        if let Some(v) = v {
            out.push((name.to_string(), v));
        }
    };
    add(
        "Taken",
        words(Tag::DateTimeOriginal).map(|d| {
            // 2024:05:01 12:00:00
            let (day, time) = d.split_once(' ').unwrap_or((&d, ""));
            format!("{} {}", day.replace(':', "-"), time.get(..5).unwrap_or(time))
        }),
    );
    let make = words(Tag::Make).unwrap_or_default();
    add(
        "Camera",
        words(Tag::Model)
            .map(|m| if m.starts_with(make.split(' ').next().unwrap_or("")) { m } else { format!("{make} {m}") }),
    );
    add("Lens", words(Tag::LensModel));
    add(
        "Exposure",
        real(Tag::ExposureTime)
            .filter(|t| *t > 0.0)
            .map(|t| if t < 0.4 { format!("1/{:.0} s", 1.0 / t) } else { format!("{t} s") }),
    );
    add("Aperture", real(Tag::FNumber).filter(|t| *t > 0.0).map(|t| format!("f/{t:.1}")));
    add("ISO", words(Tag::PhotographicSensitivity));
    add("Focal length", real(Tag::FocalLength).filter(|t| *t > 0.0).map(|t| format!("{t:.0} mm")));
    let place = |t, r| match &e.get_field(t, In::PRIMARY)?.value {
        Value::Rational(v) if v.len() == 3 => {
            let d = v[0].to_f64() + v[1].to_f64() / 60.0 + v[2].to_f64() / 3600.0;
            let minus = words(r).is_some_and(|s| s.starts_with(['S', 'W']));
            d.is_finite().then_some(if minus { -d } else { d })
        }
        _ => None,
    };
    if let (Some(a), Some(b)) =
        (place(Tag::GPSLatitude, Tag::GPSLatitudeRef), place(Tag::GPSLongitude, Tag::GPSLongitudeRef))
    {
        add("Place", Some(format!("{a:.5}, {b:.5}")));
    }
    let turn = e.get_field(Tag::Orientation, In::PRIMARY).and_then(|f| f.value.get_uint(0)).map(Turn::from_exif);
    (out, turn)
}
