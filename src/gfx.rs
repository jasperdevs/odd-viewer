//! The graphics card: one device for all windows, and for each window one picture that Windows puts on the screen
//! without copying it. A video lies under that picture, so the buttons over it never slow it down.

use crate::theme::Color;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::*;
use windows_numerics::{Matrix3x2, Vector2};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}

impl Rect {
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn has(&self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.right() && y < self.bottom()
    }
    pub fn inset(&self, by: f32) -> Rect {
        self.inset2(by, by)
    }
    pub fn inset2(&self, x: f32, y: f32) -> Rect {
        rect(self.x + x, self.y + y, (self.w - 2.0 * x).max(0.0), (self.h - 2.0 * y).max(0.0))
    }
    pub fn times(&self, by: f32) -> Rect {
        rect(self.x * by, self.y * by, self.w * by, self.h * by)
    }
    pub fn center(&self) -> (f32, f32) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
    pub fn overlap(&self, o: &Rect) -> Rect {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        rect(x, y, (self.right().min(o.right()) - x).max(0.0), (self.bottom().min(o.bottom()) - y).max(0.0))
    }
    pub fn d2d(&self) -> D2D_RECT_F {
        D2D_RECT_F { left: self.x, top: self.y, right: self.right(), bottom: self.bottom() }
    }
}

/// How a text looks. The sizes are only those of the family: 12, 14, 20, 28, and what the person chose for code.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Font {
    pub size: f32,
    pub weight: i32,
    pub kind: FontKind,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum FontKind {
    Text,
    Mono,
    Icon,
}

pub const SMALL: Font = Font { size: 12.0, weight: 400, kind: FontKind::Text };
pub const TEXT: Font = Font { size: 14.0, weight: 400, kind: FontKind::Text };
pub const STRONG: Font = Font { size: 14.0, weight: 600, kind: FontKind::Text };
pub const SUBTITLE: Font = Font { size: 20.0, weight: 600, kind: FontKind::Text };
pub const TITLE: Font = Font { size: 28.0, weight: 600, kind: FontKind::Text };

impl Font {
    pub const fn icon(size: f32) -> Font {
        Font { size, weight: 400, kind: FontKind::Icon }
    }
    pub const fn mono(size: f32) -> Font {
        // The usual weight looks bold on a dark ground.
        Font { size, weight: 350, kind: FontKind::Mono }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
}

pub struct Gfx {
    pub d3d: ID3D11Device,
    pub dxgi: IDXGIDevice1,
    pub d2d: ID2D1Device,
    pub comp: IDCompositionDevice,
    pub write: IDWriteFactory5,
    formats: RefCell<HashMap<(FontKind, u32, i32, bool), IDWriteTextFormat>>,
    layouts: RefCell<HashMap<LayoutKey, (IDWriteTextLayout, u64)>>,
    turn: Cell<u64>,
    dots: IDWriteInlineObject,
    mono_family: HSTRING,
    icon_family: HSTRING,
    text_family: HSTRING,
}

#[derive(PartialEq, Eq, Hash)]
struct LayoutKey {
    text: String,
    font: (FontKind, u32, i32),
    width: u32,
    wrap: bool,
    align: u8,
}

fn has_family(all: &IDWriteFontCollection1, name: &str) -> bool {
    let (mut index, mut found) = (0, BOOL(0));
    unsafe { all.FindFamilyName(&HSTRING::from(name), &mut index, &mut found).is_ok() && found.as_bool() }
}

struct Letters {
    write: IDWriteFactory5,
    dots: IDWriteInlineObject,
    text_family: HSTRING,
    mono_family: HSTRING,
    icon_family: HSTRING,
}

/// The parts for letters may be made on one thread and used on another.
pub struct Over<T>(pub T);
unsafe impl<T> Send for Over<T> {}

impl<T> Over<T> {
    pub fn take(self) -> T {
        self.0
    }
}

impl Letters {
    fn new() -> Result<Letters> {
        unsafe {
            let write: IDWriteFactory5 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let mut all = None;
            write.GetSystemFontCollection(false, &mut all, false)?;
            let all = all.unwrap();
            let pick = |names: &[&str]| {
                HSTRING::from(*names.iter().find(|n| has_family(&all, n)).unwrap_or(names.last().unwrap()))
            };
            let text_family = pick(&["Segoe UI Variable Text", "Segoe UI Variable", "Segoe UI"]);
            let mono_family = pick(&["Cascadia Mono", "Consolas"]);
            let icon_family = pick(&["Segoe Fluent Icons", "Segoe MDL2 Assets"]);
            let format = write.CreateTextFormat(
                &text_family,
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                14.0,
                w!("en-us"),
            )?;
            let dots = write.CreateEllipsisTrimmingSign(&format)?;
            Ok(Letters { write, dots, text_family, mono_family, icon_family })
        }
    }
}

impl Gfx {
    /// A graphics card needs 150 to 200 ms until it is ready. The processor can draw after 20, so it does the first
    /// moment alone.
    pub fn begin() -> std::thread::JoinHandle<Result<Over<Gfx>>> {
        std::thread::spawn(|| Gfx::new(false).or_else(|_| Gfx::new(true)).map(Over))
    }

    pub fn new(card: bool) -> Result<Gfx> {
        let started = std::time::Instant::now();
        unsafe {
            // Letters have nothing to do with the graphics card, so both start at once.
            let letters = std::thread::spawn(|| Letters::new().map(Over));
            let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT;
            let mut d3d = None;
            let make = |kind, d3d: &mut Option<ID3D11Device>| {
                D3D11CreateDevice(None, kind, HMODULE::default(), flags, None, D3D11_SDK_VERSION, Some(d3d), None, None)
            };
            make(if card { D3D_DRIVER_TYPE_HARDWARE } else { D3D_DRIVER_TYPE_WARP }, &mut d3d)?;
            let d3d = d3d.unwrap();
            crate::testing::step(if card { "(card)" } else { "(processor)" }, started);
            if let Ok(threads) = d3d.cast::<ID3D11Multithread>() {
                let _ = threads.SetMultithreadProtected(true);
            }
            let dxgi: IDXGIDevice1 = d3d.cast()?;
            let options = D2D1_FACTORY_OPTIONS { debugLevel: D2D1_DEBUG_LEVEL_NONE };
            let factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_MULTI_THREADED, Some(&options))?;
            let d2d = factory.CreateDevice(&dxgi)?;
            let comp: IDCompositionDevice = DCompositionCreateDevice(&dxgi)?;
            crate::testing::step("(drawing)", started);
            let Over(l) = letters.join().map_err(|_| Error::from(E_FAIL))??;
            crate::testing::step("(letters)", started);
            Ok(Gfx {
                d3d,
                dxgi,
                d2d,
                comp,
                write: l.write,
                formats: Default::default(),
                layouts: Default::default(),
                turn: Cell::new(0),
                dots: l.dots,
                mono_family: l.mono_family,
                icon_family: l.icon_family,
                text_family: l.text_family,
            })
        }
    }

    pub fn format(&self, font: Font, wrap: bool) -> IDWriteTextFormat {
        let key = (font.kind, font.size.to_bits(), font.weight, wrap);
        if let Some(f) = self.formats.borrow().get(&key) {
            return f.clone();
        }
        let family = match font.kind {
            FontKind::Text => &self.text_family,
            FontKind::Mono => &self.mono_family,
            FontKind::Icon => &self.icon_family,
        };
        // Titles have their own cut in Windows 11.
        let display = HSTRING::from("Segoe UI Variable Display");
        let family = if font.kind == FontKind::Text && font.size >= 20.0 && family.to_string().contains("Variable") {
            &display
        } else {
            family
        };
        let f = unsafe {
            let f = self
                .write
                .CreateTextFormat(
                    family,
                    None,
                    DWRITE_FONT_WEIGHT(font.weight),
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    font.size,
                    w!("en-us"),
                )
                .expect("a font");
            let _ = f.SetWordWrapping(if wrap { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP });
            f
        };
        self.formats.borrow_mut().insert(key, f.clone());
        f
    }

    /// A text that is set, ready to draw and to measure. The same text is set only once.
    pub fn layout(&self, text: &str, font: Font, width: f32, wrap: bool, align: Align) -> IDWriteTextLayout {
        let key = LayoutKey {
            text: text.to_string(),
            font: (font.kind, font.size.to_bits(), font.weight),
            width: width.to_bits(),
            wrap,
            align: align as u8,
        };
        let turn = self.turn.get() + 1;
        self.turn.set(turn);
        let mut layouts = self.layouts.borrow_mut();
        if let Some(l) = layouts.get_mut(&key) {
            l.1 = turn;
            return l.0.clone();
        }
        let layout = self.fresh_layout(text, font, width, wrap);
        unsafe {
            let _ = layout.SetTextAlignment(match align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            });
            if !wrap {
                let trim = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() };
                let _ = layout.SetTrimming(&trim, &self.dots);
            }
        }
        if layouts.len() > 600 {
            layouts.retain(|_, l| l.1 + 300 > turn);
        }
        layouts.insert(key, (layout.clone(), turn));
        layout
    }

    pub fn fresh_layout(&self, text: &str, font: Font, width: f32, wrap: bool) -> IDWriteTextLayout {
        let wide: Vec<u16> = text.encode_utf16().collect();
        self.wide_layout(&wide, font, width, wrap)
    }

    pub fn wide_layout(&self, wide: &[u16], font: Font, width: f32, wrap: bool) -> IDWriteTextLayout {
        unsafe { self.write.CreateTextLayout(wide, &self.format(font, wrap), width.max(0.0), 1.0e6).expect("a text") }
    }

    pub fn width(&self, text: &str, font: Font) -> f32 {
        let l = self.layout(text, font, 1.0e5, false, Align::Left);
        metrics(&l).widthIncludingTrailingWhitespace
    }

    pub fn height(&self, text: &str, font: Font, width: f32) -> f32 {
        metrics(&self.layout(text, font, width, true, Align::Left)).height
    }

    /// Gone when a driver is updated, or when a card is taken out. Everything has to be made new then.
    pub fn lost(&self) -> bool {
        unsafe { self.d3d.GetDeviceRemovedReason().is_err() }
    }
}

pub fn metrics(l: &IDWriteTextLayout) -> DWRITE_TEXT_METRICS {
    let mut m = DWRITE_TEXT_METRICS::default();
    unsafe {
        let _ = l.GetMetrics(&mut m);
    }
    m
}

pub fn pixel_props(alpha: D2D1_ALPHA_MODE, options: D2D1_BITMAP_OPTIONS) -> D2D1_BITMAP_PROPERTIES1 {
    D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: alpha },
        dpiX: 96.0,
        dpiY: 96.0,
        bitmapOptions: options,
        colorContext: std::mem::ManuallyDrop::new(None),
    }
}

/// The same picture for another graphics card. None when the old one is gone.
pub fn carry(from: &ID2D1DeviceContext, to: &ID2D1DeviceContext, b: &ID2D1Bitmap1) -> Option<ID2D1Bitmap1> {
    unsafe {
        let (size, format) = (b.GetPixelSize(), b.GetPixelFormat());
        let props = |o| D2D1_BITMAP_PROPERTIES1 { pixelFormat: format, ..pixel_props(format.alphaMode, o) };
        let read = D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW;
        let open = from.CreateBitmap(size, None, 0, &props(read)).ok()?;
        open.CopyFromBitmap(None, b, None).ok()?;
        let m = open.Map(D2D1_MAP_OPTIONS_READ).ok()?;
        let new = to.CreateBitmap(size, Some(m.bits as *const _), m.pitch, &props(D2D1_BITMAP_OPTIONS_NONE));
        let _ = open.Unmap();
        new.ok()
    }
}

/// The picture of one window.
pub struct Surface {
    pub swap: IDXGISwapChain2,
    pub dc: ID2D1DeviceContext,
    brush: ID2D1SolidColorBrush,
    target: IDCompositionTarget,
    /// A window can have two, one over the other. So the new one is there before the old one goes.
    pub top: bool,
    _root: IDCompositionVisual,
    pub video: IDCompositionVisual,
    ui: IDCompositionVisual,
    pub wait: HANDLE,
    pub w: u32,
    pub h: u32,
}

const FLAGS: DXGI_SWAP_CHAIN_FLAG = DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT;

impl Surface {
    pub fn new(g: &Gfx, hwnd: HWND, w: u32, h: u32, top: bool) -> Result<Surface> {
        unsafe {
            let (w, h) = (w.max(1), h.max(1));
            let factory: IDXGIFactory2 = g.dxgi.GetAdapter()?.GetParent()?;
            let about = DXGI_SWAP_CHAIN_DESC1 {
                Width: w,
                Height: h,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                Flags: FLAGS.0 as u32,
                ..Default::default()
            };
            let swap: IDXGISwapChain2 = factory.CreateSwapChainForComposition(&g.d3d, &about, None)?.cast()?;
            swap.SetMaximumFrameLatency(1)?;
            let wait = swap.GetFrameLatencyWaitableObject();
            let target = g.comp.CreateTargetForHwnd(hwnd, top)?;
            let (root, video, ui) = (g.comp.CreateVisual()?, g.comp.CreateVisual()?, g.comp.CreateVisual()?);
            ui.SetContent(&swap)?;
            root.AddVisual(&video, false, None)?;
            root.AddVisual(&ui, true, &video)?;
            target.SetRoot(&root)?;
            g.comp.Commit()?;
            let dc = g.d2d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let brush = dc.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?;
            Ok(Surface { swap, dc, brush, target, top, _root: root, video, ui, wait, w, h })
        }
    }

    pub fn resize(&mut self, w: u32, h: u32) -> Result<()> {
        let (w, h) = (w.max(1), h.max(1));
        if (w, h) != (self.w, self.h) {
            unsafe {
                self.dc.SetTarget(None);
                self.swap.ResizeBuffers(0, w, h, DXGI_FORMAT_UNKNOWN, FLAGS)?;
            }
            (self.w, self.h) = (w, h);
        }
        Ok(())
    }

    /// Off the window.
    pub fn leave(&self, g: &Gfx) {
        unsafe {
            let _ = self.target.SetRoot(None);
            let _ = g.comp.Commit();
        }
    }

    /// Takes the turn of the screen before anything is drawn, so that what is drawn is as new as it can be.
    pub fn wait_turn(&self) {
        unsafe {
            windows::Win32::System::Threading::WaitForSingleObjectEx(self.wait, 100, true);
        }
    }

    pub fn begin(&self) -> Result<Painter> {
        unsafe {
            let back: IDXGISurface = self.swap.GetBuffer(0)?;
            let props = pixel_props(
                D2D1_ALPHA_MODE_PREMULTIPLIED,
                D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            );
            let target = self.dc.CreateBitmapFromDxgiSurface(&back, Some(&props))?;
            self.dc.SetTarget(&target);
            self.dc.BeginDraw();
            self.dc.SetTransform(&Matrix3x2::identity());
            self.dc.Clear(None);
            Ok(Painter { dc: self.dc.clone(), brush: self.brush.clone(), opacity: Cell::new(1.0), scale: 1.0 })
        }
    }

    pub fn end(&self, show: bool) -> Result<()> {
        unsafe {
            self.dc.EndDraw(None, None)?;
            self.dc.SetTarget(None);
            if show {
                self.swap.Present(0, DXGI_PRESENT(0)).ok()?;
            }
        }
        Ok(())
    }

    /// What was drawn last, for the tests. Has to be asked before it is shown.
    pub fn read(&self, g: &Gfx) -> Result<Vec<u8>> {
        unsafe { read_texture(g, &self.swap.GetBuffer::<ID3D11Texture2D>(0)?) }
    }
}

pub fn read_texture(g: &Gfx, from: &ID3D11Texture2D) -> Result<Vec<u8>> {
    unsafe {
        let mut about = D3D11_TEXTURE2D_DESC::default();
        from.GetDesc(&mut about);
        let (w, h) = (about.Width as usize, about.Height as usize);
        about.Usage = D3D11_USAGE_STAGING;
        about.BindFlags = 0;
        about.MiscFlags = 0;
        about.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        let mut copy = None;
        g.d3d.CreateTexture2D(&about, None, Some(&mut copy))?;
        let (copy, cx) = (copy.unwrap(), g.d3d.GetImmediateContext()?);
        cx.CopyResource(&copy, from);
        let mut map = D3D11_MAPPED_SUBRESOURCE::default();
        cx.Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
        let mut out = vec![0u8; w * h * 4];
        for y in 0..h {
            let line = std::slice::from_raw_parts((map.pData as *const u8).add(y * map.RowPitch as usize), w * 4);
            out[y * w * 4..][..w * 4].copy_from_slice(line);
        }
        cx.Unmap(&copy, 0);
        Ok(out)
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            let _ = self.video.SetContent(None);
            let _ = self.ui.SetContent(None);
            let _ = CloseHandle(self.wait);
        }
    }
}

/// Draws. Its numbers are those of the design at 100 %, unless `pixels` was called.
pub struct Painter {
    pub dc: ID2D1DeviceContext,
    brush: ID2D1SolidColorBrush,
    pub opacity: Cell<f32>,
    pub scale: f32,
}

impl Painter {
    pub fn units(&mut self, scale: f32) {
        self.scale = scale;
        self.shift(0.0, 0.0);
    }

    /// From here on a number is a real point of the screen. For pictures, which must not be smeared.
    pub fn pixels(&self) {
        unsafe { self.dc.SetTransform(&Matrix3x2::identity()) }
    }

    pub fn shift(&self, x: f32, y: f32) {
        let s = self.scale;
        unsafe { self.dc.SetTransform(&Matrix3x2 { M11: s, M12: 0.0, M21: 0.0, M22: s, M31: x * s, M32: y * s }) }
    }

    /// Left becomes right, around this line. Ends with `shift`.
    pub fn mirror(&self, x: f32) {
        let s = self.scale;
        unsafe { self.dc.SetTransform(&Matrix3x2 { M11: -s, M12: 0.0, M21: 0.0, M22: s, M31: 2.0 * x * s, M32: 0.0 }) }
    }

    pub fn ink(&self, c: Color) -> &ID2D1SolidColorBrush {
        unsafe {
            let a = c.a * self.opacity.get();
            self.brush.SetColor(&D2D1_COLOR_F { r: c.r, g: c.g, b: c.b, a });
        }
        &self.brush
    }

    pub fn fill(&self, r: Rect, c: Color) {
        unsafe { self.dc.FillRectangle(&r.d2d(), self.ink(c)) }
    }

    /// Takes away what is there, within the clip. Unlike `fill`, which lies over it.
    pub fn replace(&self, c: Color) {
        unsafe { self.dc.Clear(Some(&D2D1_COLOR_F { r: c.r, g: c.g, b: c.b, a: c.a })) }
    }

    /// Dark at the top and nothing at the bottom, so that white words can be read over any picture.
    pub fn shade(&self, r: Rect, most: f32) {
        // In one piece. Made of thin lines, it has stripes on a screen where a unit is not a whole number of points.
        let stops: [D2D1_GRADIENT_STOP; 9] = std::array::from_fn(|i| {
            let at = i as f32 / 8.0;
            let a = most * (1.0 - at) * (1.0 - at) * self.opacity.get();
            D2D1_GRADIENT_STOP { position: at, color: D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a } }
        });
        let line = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: Vector2 { X: r.x, Y: r.y },
            endPoint: Vector2 { X: r.x, Y: r.bottom() },
        };
        unsafe {
            let to: &ID2D1RenderTarget = &self.dc;
            if let Ok(all) = to.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
                && let Ok(brush) = to.CreateLinearGradientBrush(&line, None, &all)
            {
                self.dc.FillRectangle(&r.d2d(), &brush);
            }
        }
    }

    pub fn round(&self, r: Rect, radius: f32, c: Color) {
        let shape = D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius, radiusY: radius };
        unsafe { self.dc.FillRoundedRectangle(&shape, self.ink(c)) }
    }

    /// A picture with round corners.
    pub fn picture(&self, b: &ID2D1Bitmap1, r: Rect, radius: f32) {
        unsafe {
            let s = b.GetSize();
            let to = Matrix3x2 { M11: r.w / s.width, M12: 0.0, M21: 0.0, M22: r.h / s.height, M31: r.x, M32: r.y };
            let how = D2D1_BRUSH_PROPERTIES { opacity: self.opacity.get(), transform: to };
            if let Ok(brush) = self.dc.CreateBitmapBrush(b, None, Some(&how)) {
                brush.SetInterpolationMode1(D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC);
                let shape = D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius, radiusY: radius };
                self.dc.FillRoundedRectangle(&shape, &brush);
            }
        }
    }

    pub fn outline(&self, r: Rect, radius: f32, width: f32, c: Color) {
        let r = r.inset(width / 2.0);
        let shape = D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius, radiusY: radius };
        unsafe { self.dc.DrawRoundedRectangle(&shape, self.ink(c), width, None) }
    }

    pub fn dot(&self, x: f32, y: f32, radius: f32, c: Color) {
        let e = D2D1_ELLIPSE { point: Vector2 { X: x, Y: y }, radiusX: radius, radiusY: radius };
        unsafe { self.dc.FillEllipse(&e, self.ink(c)) }
    }

    pub fn clip(&self, r: Rect) {
        unsafe { self.dc.PushAxisAlignedClip(&r.d2d(), D2D1_ANTIALIAS_MODE_ALIASED) }
    }

    pub fn unclip(&self) {
        unsafe { self.dc.PopAxisAlignedClip() }
    }

    pub fn layout(&self, l: &IDWriteTextLayout, x: f32, y: f32, c: Color) {
        unsafe {
            self.dc.DrawTextLayout(Vector2 { X: x, Y: y }, l, self.ink(c), D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT)
        }
    }

    /// One line, in the middle of the height, cut with three dots where it doesn't fit.
    pub fn text(&self, g: &Gfx, text: &str, font: Font, r: Rect, align: Align, c: Color) {
        let l = g.layout(text, font, r.w.max(0.0), false, align);
        let y = r.y + (r.h - metrics(&l).height) / 2.0;
        self.layout(&l, r.x, y.round(), c);
    }

    /// As many lines as it needs. Says how high they are.
    pub fn lines(&self, g: &Gfx, text: &str, font: Font, r: Rect, align: Align, c: Color) -> f32 {
        let l = g.layout(text, font, r.w.max(0.0), true, align);
        self.layout(&l, r.x, r.y, c);
        metrics(&l).height
    }

    /// Lines of words and a note.
    fn lyrics(&self, size: f32, r: Rect, c: Color) {
        let k = size / 16.0;
        let (x, y) = ((r.x + (r.w - size) / 2.0).round(), (r.y + (r.h - size) / 2.0).round());
        let bar = |a: f32, b: f32, w: f32, h: f32| {
            self.round(rect(x + a * k, y + b * k, w * k, h * k), w.min(h) * k / 2.0, c);
        };
        bar(1.0, 2.4, 14.0, 1.2);
        bar(1.0, 6.4, 7.5, 1.2);
        bar(1.0, 10.4, 5.0, 1.2);
        // The stem, its flag, and the head
        bar(11.4, 6.4, 1.2, 7.0);
        bar(11.4, 6.4, 3.9, 1.7);
        self.dot(x + 10.5 * k, y + 13.0 * k, 2.1 * k, c);
    }

    pub fn icon(&self, g: &Gfx, icon: char, size: f32, r: Rect, c: Color) {
        if icon == crate::ui::icons::LYRICS {
            return self.lyrics(size, r, c);
        }
        let mut b = [0u8; 4];
        self.text(g, icon.encode_utf8(&mut b), Font::icon(size), r, Align::Center, c);
    }
}
