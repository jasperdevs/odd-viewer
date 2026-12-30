//! Reads the words in a picture. Windows does it itself, on this PC and without the internet.

use crate::picture::Pixels;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Security::Cryptography::CryptographicBuffer;

pub const NOTHING: &str = "No words were found in this picture";

/// Everything that is written in it, line by line. What it says when there is nothing is for the person.
pub fn read(p: &Pixels) -> Result<String, String> {
    let missing = |_| "Windows has no language to read with. Add one in its settings under Language.".to_string();
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()
        .or_else(|_| OcrEngine::TryCreateFromLanguage(&OcrEngine::AvailableRecognizerLanguages()?.GetAt(0)?))
        .map_err(missing)?;
    let most = OcrEngine::MaxImageDimension().unwrap_or(2600);
    let go = |p: &Pixels| -> windows::core::Result<String> {
        let data = CryptographicBuffer::CreateFromByteArray(&p.data)?;
        let b = SoftwareBitmap::CreateCopyFromBuffer(&data, BitmapPixelFormat::Bgra8, p.w as i32, p.h as i32)?;
        let mut out = String::new();
        for l in engine.RecognizeAsync(&b)?.join()?.Lines()? {
            out += &l.Text()?.to_string_lossy();
            out.push('\n');
        }
        Ok(out.trim_end().to_string())
    };
    match go(&prepared(p, most)) {
        Ok(s) if s.is_empty() => Err(NOTHING.into()),
        Ok(s) => Ok(s),
        Err(_) => Err("Windows could not read this picture".into()),
    }
}

/// On a plain ground, and in a size in which small letters are large enough.
fn prepared(p: &Pixels, most: u32) -> Pixels {
    let long = p.w.max(p.h).max(1) as f32;
    // Twice as large helps with the letters of a screen. More than that does not.
    let by = (most as f32 / long).min(if long < 2200.0 { 2.0 } else { 1.0 });
    let (w, h) = (((p.w as f32 * by) as u32).max(40), ((p.h as f32 * by) as u32).max(40));
    let mut data = p.data.clone();
    // White letters without a ground can only be read on black.
    let (mut light, mut solid) = (0u64, 0u64);
    for c in data.chunks_exact(4) {
        light += c[1] as u64;
        solid += c[3] as u64;
    }
    let ground = if solid < data.len() as u64 / 4 * 250 && light * 2 > solid { 0 } else { 255u32 };
    for c in data.chunks_exact_mut(4) {
        let rest = (255 - c[3] as u32) * ground / 255;
        c[..3].iter_mut().for_each(|v| *v = (*v as u32 + rest).min(255) as u8);
        c[3] = 255;
    }
    let Some(image) = image::RgbaImage::from_raw(p.w, p.h, data) else {
        return Pixels { w: 1, h: 1, data: vec![255; 4] };
    };
    if (w, h) == (p.w, p.h) {
        return Pixels { w, h, data: image.into_raw() };
    }
    Pixels { w, h, data: image::imageops::resize(&image, w, h, image::imageops::FilterType::Triangle).into_raw() }
}
