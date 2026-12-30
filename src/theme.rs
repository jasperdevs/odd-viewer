//! The colors, taken from design/tokens.json of OddSuite. The accent is the person's own.

use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

/// 0xRRGGBB
pub const fn rgb(c: u32) -> Color {
    rgba(c << 8 | 0xff)
}

/// 0xRRGGBBAA, as in the tokens
pub const fn rgba(c: u32) -> Color {
    Color {
        r: (c >> 24 & 255) as f32 / 255.0,
        g: (c >> 16 & 255) as f32 / 255.0,
        b: (c >> 8 & 255) as f32 / 255.0,
        a: (c & 255) as f32 / 255.0,
    }
}

impl Color {
    pub fn alpha(self, a: f32) -> Color {
        Color { a: self.a * a, ..self }
    }
    pub fn mix(self, to: Color, t: f32) -> Color {
        let m = |a: f32, b: f32| a + (b - a) * t;
        Color { r: m(self.r, to.r), g: m(self.g, to.g), b: m(self.b, to.b), a: m(self.a, to.a) }
    }
    fn light(self) -> f32 {
        let f = |c: f32| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
        0.2126 * f(self.r) + 0.7152 * f(self.g) + 0.0722 * f(self.b)
    }
    pub fn contrast(self, with: Color) -> f32 {
        let (a, b) = (self.light(), with.light());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }
}

pub const WHITE: Color = rgb(0xffffff);
pub const BLACK: Color = rgb(0x000000);

#[derive(Clone, PartialEq)]
pub struct Theme {
    pub dark: bool,
    pub contrast: bool,
    pub page: Color,
    pub popup: Color,
    pub card: Color,
    pub control: Color,
    pub hover: Color,
    pub selected: Color,
    pub text: Color,
    pub quiet: Color,
    pub muted: Color,
    pub line: Color,
    pub danger: Color,
    pub accent: Color,
    pub on_accent: Color,
    pub mark: Color,
    // For code.
    pub comment: Color,
    pub string: Color,
    pub number: Color,
    pub keyword: Color,
    pub name: Color,
}

fn number(key: PCWSTR, name: PCWSTR) -> Option<u32> {
    let (mut value, mut size) = (0u32, 4u32);
    let ok = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            name,
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut _ as *mut _),
            Some(&mut size),
        )
    };
    ok.is_ok().then_some(value)
}

pub fn system_is_dark() -> bool {
    number(w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"), w!("AppsUseLightTheme")) == Some(0)
}

/// Windows keeps the accent in eight shades. The dark look takes the second, the light one the fifth.
fn accent(dark: bool) -> Option<Color> {
    let (mut shades, mut size) = ([0u8; 32], 32u32);
    let ok = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Accent"),
            w!("AccentPalette"),
            RRF_RT_REG_BINARY,
            None,
            Some(shades.as_mut_ptr() as *mut _),
            Some(&mut size),
        )
    };
    let c = &shades[if dark { 4 } else { 16 }..];
    (ok.is_ok() && size == 32).then(|| rgb((c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32))
}

pub fn animations_wanted() -> bool {
    let mut on = BOOL(1);
    unsafe {
        let _ =
            SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut _ as *mut _), Default::default());
    }
    on.as_bool()
}

fn high_contrast() -> bool {
    // For the tests, because the real switch would change the whole PC.
    if std::env::var_os("ODDVIEWER_CONTRAST").is_some() {
        return true;
    }
    let mut h = HIGHCONTRASTW { cbSize: size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
    unsafe {
        let _ =
            SystemParametersInfoW(SPI_GETHIGHCONTRAST, h.cbSize, Some(&mut h as *mut _ as *mut _), Default::default());
    }
    h.dwFlags.contains(HCF_HIGHCONTRASTON)
}

fn system(i: SYS_COLOR_INDEX) -> Color {
    let c = unsafe { GetSysColor(i) };
    rgb((c & 255) << 16 | (c & 0xff00) | c >> 16 & 255)
}

impl Theme {
    pub fn load(choice: &str) -> Theme {
        if high_contrast() {
            return Theme::contrast();
        }
        let dark = match choice {
            "light" => false,
            "dark" => true,
            _ => system_is_dark(),
        };
        let mut t = if dark { Theme::dark() } else { Theme::light() };
        if let Some(mut a) = accent(dark) {
            // Nudged until the text on it can be read.
            let to = if dark { WHITE } else { BLACK };
            for _ in 0..20 {
                if a.contrast(t.on_accent) >= 5.0 {
                    break;
                }
                a = a.mix(to, 0.05);
            }
            t.accent = a;
        }
        t
    }

    /// For words that lie over a picture, whatever look the rest has.
    pub fn over(&self) -> Theme {
        if self.contrast { self.clone() } else { Theme { text: WHITE, quiet: rgb(0xd8d8d8), ..Theme::dark() } }
    }

    fn dark() -> Theme {
        Theme {
            dark: true,
            contrast: false,
            page: rgb(0x1f1f1f),
            popup: rgb(0x383838),
            card: rgb(0x2d2d2d),
            control: rgba(0xffffff0f),
            hover: rgba(0xffffff15),
            selected: rgba(0xffffff15),
            text: rgb(0xf5f5f5),
            quiet: rgb(0xa2a2a2),
            muted: rgb(0x6e6e6e),
            line: rgba(0xffffff10),
            danger: rgb(0xff99a4),
            accent: rgb(0x4cc2ff),
            on_accent: BLACK,
            mark: rgba(0xffd43b66),
            comment: rgb(0x7f8b7a),
            string: rgb(0xd7a98c),
            number: rgb(0xb8d3a5),
            keyword: rgb(0x8ab4f8),
            name: rgb(0xe0d08d),
        }
    }

    fn light() -> Theme {
        Theme {
            dark: false,
            contrast: false,
            page: rgb(0xf3f3f3),
            popup: rgb(0xe4e4e4),
            card: rgb(0xffffff),
            control: rgba(0x0000000d),
            hover: rgba(0x00000016),
            selected: rgba(0x0000000f),
            text: rgb(0x1a1a1a),
            quiet: rgb(0x606060),
            muted: rgb(0x808080),
            line: rgba(0x0000000a),
            danger: rgb(0xc42b1c),
            accent: rgb(0x005fb8),
            on_accent: WHITE,
            mark: rgba(0xffc80080),
            comment: rgb(0x5c6b57),
            string: rgb(0xa1401d),
            number: rgb(0x2b6e3f),
            keyword: rgb(0x1a4fb4),
            name: rgb(0x7a5b00),
        }
    }

    fn contrast() -> Theme {
        let (page, text) = (system(COLOR_WINDOW), system(COLOR_WINDOWTEXT));
        let (accent, on_accent) = (system(COLOR_HIGHLIGHT), system(COLOR_HIGHLIGHTTEXT));
        let gray = system(COLOR_GRAYTEXT);
        Theme {
            dark: page.light() < 0.3,
            contrast: true,
            page,
            popup: page,
            card: page,
            control: page,
            hover: accent.alpha(0.35),
            selected: accent.alpha(0.35),
            text,
            quiet: text,
            muted: gray,
            line: text,
            danger: text,
            accent,
            on_accent,
            mark: accent.alpha(0.5),
            comment: gray,
            string: text,
            number: text,
            keyword: system(COLOR_HOTLIGHT),
            name: text,
        }
    }
}
