//! The letters in a drawing. Windows knows where each font is, so only the one that is needed is read, and not all of
//! them.

use resvg::usvg::*;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use windows::Win32::Graphics::DirectWrite::*;
use windows::core::*;

/// A face of the PC: the file, and which one in it.
type Place = (String, u32);

#[derive(Default)]
struct Known {
    places: Vec<Place>,
    data: HashMap<String, Arc<Vec<u8>>>,
}

pub struct Fonts {
    all: IDWriteFontCollection,
    known: Mutex<Known>,
}

// What DirectWrite gives when it is shared may be used from any thread.
unsafe impl Send for Fonts {}
unsafe impl Sync for Fonts {}

/// Tried first for a letter that the wanted font does not have. Then all others.
const OTHERS: [&str; 12] = [
    "Segoe UI",
    "Segoe UI Symbol",
    "Segoe UI Emoji",
    "Microsoft YaHei",
    "Yu Gothic",
    "Malgun Gothic",
    "Microsoft JhengHei",
    "Nirmala UI",
    "Leelawadee UI",
    "Ebrima",
    "Gadugi",
    "Segoe UI Historic",
];

impl Fonts {
    pub fn new() -> Option<Fonts> {
        unsafe {
            let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
            let mut all = None;
            write.GetSystemFontCollection(&mut all, false).ok()?;
            Some(Fonts { all: all?, known: Default::default() })
        }
    }

    fn find(&self, family: &str, like: &Font) -> Option<IDWriteFont> {
        unsafe {
            let (mut i, mut is) = (0, Default::default());
            self.all.FindFamilyName(&HSTRING::from(family), &mut i, &mut is).ok()?;
            is.as_bool().then(|| self.like(i, like)).flatten()
        }
    }

    fn like(&self, family: u32, f: &Font) -> Option<IDWriteFont> {
        let slant = match f.style() {
            FontStyle::Normal => DWRITE_FONT_STYLE_NORMAL,
            FontStyle::Italic => DWRITE_FONT_STYLE_ITALIC,
            FontStyle::Oblique => DWRITE_FONT_STYLE_OBLIQUE,
        };
        let wide = DWRITE_FONT_STRETCH(f.stretch() as i32 + 1);
        unsafe {
            let family = self.all.GetFontFamily(family).ok()?;
            family.GetFirstMatchingFont(DWRITE_FONT_WEIGHT(f.weight() as i32), wide, slant).ok()
        }
    }

    fn key(&self, f: &IDWriteFont) -> Option<FontKey> {
        let place = unsafe { place(f) }?;
        let mut k = self.known.lock().unwrap();
        let i = k.places.iter().position(|p| *p == place).unwrap_or_else(|| {
            k.places.push(place);
            k.places.len() - 1
        });
        Some(FontKey(i as u64))
    }
}

unsafe fn place(f: &IDWriteFont) -> Option<Place> {
    unsafe {
        let face = f.CreateFontFace().ok()?;
        let mut n = 1;
        let mut file = [None];
        face.GetFiles(&mut n, Some(file.as_mut_ptr())).ok()?;
        let file: IDWriteFontFile = file[0].take()?;
        let (mut key, mut size) = (std::ptr::null_mut(), 0);
        file.GetReferenceKey(&mut key, &mut size).ok()?;
        let loader: IDWriteLocalFontFileLoader = file.GetLoader().ok()?.cast().ok()?;
        let n = loader.GetFilePathLengthFromKey(key, size).ok()?;
        let mut path = vec![0u16; n as usize + 1];
        loader.GetFilePathFromKey(key, size, &mut path).ok()?;
        Some((String::from_utf16_lossy(&path[..n as usize]), face.GetIndex()))
    }
}

impl FontResolver for Fonts {
    fn select_font(&self, font: &Font) -> Option<FontKey> {
        let names = font.families().iter().map(|f| match f {
            FontFamily::Serif => "Times New Roman",
            FontFamily::SansSerif => "Arial",
            FontFamily::Cursive => "Comic Sans MS",
            FontFamily::Fantasy => "Impact",
            FontFamily::Monospace => "Courier New",
            FontFamily::Named(s) => s.as_str(),
        });
        names.chain(["Times New Roman", "Segoe UI"]).find_map(|n| self.key(&self.find(n, font)?))
    }

    fn select_fallback(&self, c: char, font: &Font, used: &[FontKey]) -> Option<FontKey> {
        let has = |f: IDWriteFont| {
            let has = unsafe { f.HasCharacter(c as u32).is_ok_and(|b| b.as_bool()) };
            has.then(|| self.key(&f)).flatten().filter(|k| !used.contains(k))
        };
        let first = OTHERS.iter().find_map(|n| has(self.find(n, font)?));
        first.or_else(|| {
            let n = unsafe { self.all.GetFontFamilyCount() };
            (0..n).find_map(|i| has(self.like(i, font)?))
        })
    }

    fn load(&self, key: FontKey) -> Option<FontData> {
        let mut k = self.known.lock().unwrap();
        let (path, index) = k.places.get(key.0 as usize)?.clone();
        let data = match k.data.get(&path) {
            Some(d) => d.clone(),
            None => {
                let d = Arc::new(std::fs::read(&path).ok()?);
                // Some fonts have twenty megabytes. A handful stays.
                if k.data.len() > 7 {
                    k.data.clear();
                }
                k.data.insert(path, d.clone());
                d
            }
        };
        Some(FontData { data, index })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_in_a_drawing() {
        let f = Fonts::new().unwrap();
        let image_href = ImageHrefResolver::default();
        let how = Resolvers { font: &f, image_href };
        for (words, style) in [("Odd", "font-family='Arial' font-weight='bold'"), ("日本 ☃", "font-family='none such'")]
        {
            let s = format!(
                "<svg xmlns='http://www.w3.org/2000/svg' width='90' height='40'><text y='30' {style}>{words}</text></svg>"
            );
            let t = Tree::from_data(s.as_bytes(), &Options::default(), &how).unwrap();
            assert!(t.root().abs_bounding_box().unwrap().width() > 15.0);
        }
        let k = f.known.lock().unwrap();
        assert!(k.places[0].0.to_lowercase().ends_with("arialbd.ttf") && k.places.len() > 2, "{:?}", k.places);
    }
}
