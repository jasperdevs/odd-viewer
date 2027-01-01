//! A 3D model that you can turn.

use crate::gfx::*;
use crate::model::{Corner, Model};
use crate::settings::Settings;
use crate::ui::*;
use crate::view::*;
use windows::Win32::Foundation::{E_FAIL, HWND};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::Fxc::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::IDXGISurface;
use windows::core::*;

const SHADER: &str = r#"
cbuffer With : register(b0) { float4x4 all; float4 right; float4 up; float4 back; float4 how; };
struct In { float3 at : POSITION; float3 normal : NORMAL; float2 uv : TEXCOORD; float4 color : COLOR; };
struct Mid { float4 at : SV_Position; float3 normal : NORMAL; float2 uv : TEXCOORD; float4 color : COLOR; };
Texture2D picture : register(t0);
SamplerState smooth_ : register(s0);
Mid corner(In i) {
    Mid o; o.at = mul(float4(i.at, 1), all); o.uv = i.uv; o.color = i.color;
    o.normal = float3(dot(i.normal, right.xyz), dot(i.normal, up.xyz), dot(i.normal, back.xyz));
    return o;
}
float4 dot_(Mid i) : SV_Target {
    float4 c = i.color;
    if (how.x > 0.5) c *= picture.Sample(smooth_, i.uv);
    if (c.a < 0.3) discard;
    if (how.y > 0.5) return float4(c.rgb, 1);
    float3 n = normalize(i.normal);
    if (n.z < 0) n = -n;
    float light = 0.34 + 0.52 * saturate(dot(n, normalize(float3(-0.4, 0.7, 0.75)))) + 0.2 * saturate(dot(n, normalize(float3(0.8, 0.1, 0.5))));
    return float4(saturate(c.rgb * light), 1);
}
"#;

struct Card {
    corners: ID3D11Buffer,
    with: ID3D11Buffer,
    layout: ID3D11InputLayout,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    sampler: ID3D11SamplerState,
    raster: ID3D11RasterizerState,
    depth: ID3D11DepthStencilState,
    pictures: Vec<Option<ID3D11ShaderResourceView>>,
    target: Option<Target>,
}

struct Target {
    size: (u32, u32),
    many: ID3D11Texture2D,
    view: ID3D11RenderTargetView,
    deep: ID3D11DepthStencilView,
    one: ID3D11Texture2D,
    bitmap: ID2D1Bitmap1,
}

pub struct ModelView {
    m: Model,
    middle: [f32; 3],
    round: f32,
    card: Option<std::result::Result<Card, ()>>,
    side: f32,
    tilt: f32,
    zoom: f32,
    shift: (f32, f32),
    mouse: Option<(f32, f32, bool)>,
    drawn: Option<[f32; 8]>,
    triangles: usize,
}

unsafe impl Send for ModelView {}

unsafe fn compile(name: PCSTR, kind: PCSTR) -> Result<Vec<u8>> {
    let mut out = None;
    D3DCompile(
        SHADER.as_ptr() as *const _,
        SHADER.len(),
        None,
        None,
        None,
        name,
        kind,
        D3DCOMPILE_OPTIMIZATION_LEVEL3,
        0,
        &mut out,
        None,
    )?;
    let b = out.unwrap();
    Ok(std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize()).to_vec())
}

/// What the card runs for each corner and each point. It is the same for every model, so it is made only once.
fn programs() -> Option<&'static (Vec<u8>, Vec<u8>)> {
    static MADE: std::sync::OnceLock<Option<(Vec<u8>, Vec<u8>)>> = std::sync::OnceLock::new();
    let made = MADE.get_or_init(|| {
        let (v, p) = rayon::join(
            || unsafe { compile(s!("corner"), s!("vs_4_0")).ok() },
            || unsafe { compile(s!("dot_"), s!("ps_4_0")).ok() },
        );
        v.zip(p)
    });
    made.as_ref()
}

impl Card {
    unsafe fn new(d: &ID3D11Device, m: &Model) -> Result<Card> {
        let (v, p) = programs().ok_or(E_FAIL)?;
        let (mut vs, mut ps, mut layout, mut corners, mut with) = (None, None, None, None, None);
        d.CreateVertexShader(v, None, Some(&mut vs))?;
        d.CreatePixelShader(p, None, Some(&mut ps))?;
        let field = |name: PCSTR, format, at| D3D11_INPUT_ELEMENT_DESC {
            SemanticName: name,
            Format: format,
            AlignedByteOffset: at,
            InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
            ..Default::default()
        };
        let fields = [
            field(s!("POSITION"), DXGI_FORMAT_R32G32B32_FLOAT, 0),
            field(s!("NORMAL"), DXGI_FORMAT_R32G32B32_FLOAT, 12),
            field(s!("TEXCOORD"), DXGI_FORMAT_R32G32_FLOAT, 24),
            field(s!("COLOR"), DXGI_FORMAT_R32G32B32A32_FLOAT, 32),
        ];
        d.CreateInputLayout(&fields, v, Some(&mut layout))?;
        let about = D3D11_BUFFER_DESC {
            ByteWidth: (m.corners.len() * size_of::<Corner>()) as u32,
            Usage: D3D11_USAGE_IMMUTABLE,
            BindFlags: D3D11_BIND_VERTEX_BUFFER.0 as u32,
            ..Default::default()
        };
        let data = D3D11_SUBRESOURCE_DATA { pSysMem: m.corners.as_ptr() as *const _, ..Default::default() };
        d.CreateBuffer(&about, Some(&data), Some(&mut corners))?;
        let about =
            D3D11_BUFFER_DESC { ByteWidth: 128, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32, ..Default::default() };
        d.CreateBuffer(&about, None, Some(&mut with))?;
        let (mut sampler, mut raster, mut depth) = (None, None, None);
        let about = D3D11_SAMPLER_DESC {
            Filter: D3D11_FILTER_ANISOTROPIC,
            AddressU: D3D11_TEXTURE_ADDRESS_WRAP,
            AddressV: D3D11_TEXTURE_ADDRESS_WRAP,
            AddressW: D3D11_TEXTURE_ADDRESS_WRAP,
            MaxAnisotropy: 8,
            MaxLOD: f32::MAX,
            ..Default::default()
        };
        d.CreateSamplerState(&about, Some(&mut sampler))?;
        let about = D3D11_RASTERIZER_DESC {
            FillMode: D3D11_FILL_SOLID,
            CullMode: D3D11_CULL_NONE,
            DepthClipEnable: true.into(),
            MultisampleEnable: true.into(),
            ..Default::default()
        };
        d.CreateRasterizerState(&about, Some(&mut raster))?;
        let about = D3D11_DEPTH_STENCIL_DESC {
            DepthEnable: true.into(),
            DepthWriteMask: D3D11_DEPTH_WRITE_MASK_ALL,
            DepthFunc: D3D11_COMPARISON_LESS,
            ..Default::default()
        };
        d.CreateDepthStencilState(&about, Some(&mut depth))?;
        let cx = d.GetImmediateContext()?;
        let pictures = m
            .pictures
            .iter()
            .map(|p| {
                let about = D3D11_TEXTURE2D_DESC {
                    Width: p.w,
                    Height: p.h,
                    MipLevels: 0,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
                    MiscFlags: D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32,
                    ..Default::default()
                };
                let (mut t, mut v) = (None, None);
                d.CreateTexture2D(&about, None, Some(&mut t)).ok()?;
                let t = t?;
                cx.UpdateSubresource(&t, 0, None, p.data.as_ptr() as *const _, p.w * 4, 0);
                d.CreateShaderResourceView(&t, None, Some(&mut v)).ok()?;
                cx.GenerateMips(v.as_ref()?);
                v
            })
            .collect();
        Ok(Card {
            corners: corners.unwrap(),
            with: with.unwrap(),
            layout: layout.unwrap(),
            vs: vs.unwrap(),
            ps: ps.unwrap(),
            sampler: sampler.unwrap(),
            raster: raster.unwrap(),
            depth: depth.unwrap(),
            pictures,
            target: None,
        })
    }

    unsafe fn aim(&mut self, d: &ID3D11Device, dc: &ID2D1DeviceContext, size: (u32, u32)) -> Result<()> {
        if self.target.as_ref().is_some_and(|t| t.size == size) {
            return Ok(());
        }
        self.target = None;
        let soft = d.CheckMultisampleQualityLevels(DXGI_FORMAT_B8G8R8A8_UNORM, 4).unwrap_or(0) > 0;
        let sample = DXGI_SAMPLE_DESC { Count: if soft { 4 } else { 1 }, Quality: 0 };
        let make = |format, sample, bind: D3D11_BIND_FLAG| -> Result<ID3D11Texture2D> {
            let about = D3D11_TEXTURE2D_DESC {
                Width: size.0,
                Height: size.1,
                MipLevels: 1,
                ArraySize: 1,
                Format: format,
                SampleDesc: sample,
                BindFlags: bind.0 as u32,
                ..Default::default()
            };
            let mut t = None;
            d.CreateTexture2D(&about, None, Some(&mut t))?;
            Ok(t.unwrap())
        };
        let many = make(DXGI_FORMAT_B8G8R8A8_UNORM, sample, D3D11_BIND_RENDER_TARGET)?;
        let deep = make(DXGI_FORMAT_D32_FLOAT, sample, D3D11_BIND_DEPTH_STENCIL)?;
        let one = make(
            DXGI_FORMAT_B8G8R8A8_UNORM,
            DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET,
        )?;
        let (mut view, mut dv) = (None, None);
        d.CreateRenderTargetView(&many, None, Some(&mut view))?;
        d.CreateDepthStencilView(&deep, None, Some(&mut dv))?;
        let props = pixel_props(D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_BITMAP_OPTIONS_NONE);
        let bitmap = dc.CreateBitmapFromDxgiSurface(&one.cast::<IDXGISurface>()?, Some(&props))?;
        self.target = Some(Target { size, many, view: view.unwrap(), deep: dv.unwrap(), one, bitmap });
        Ok(())
    }

    unsafe fn draw(&self, d: &ID3D11Device, m: &Model, mut with: [f32; 32]) -> Result<()> {
        let Some(t) = &self.target else { return Ok(()) };
        let cx = d.GetImmediateContext()?;
        cx.ClearRenderTargetView(&t.view, &[0.0; 4]);
        cx.ClearDepthStencilView(&t.deep, D3D11_CLEAR_DEPTH.0, 1.0, 0);
        cx.OMSetRenderTargets(Some(&[Some(t.view.clone())]), &t.deep);
        cx.OMSetDepthStencilState(&self.depth, 0);
        cx.OMSetBlendState(None, None, u32::MAX);
        let port =
            D3D11_VIEWPORT { Width: t.size.0 as f32, Height: t.size.1 as f32, MaxDepth: 1.0, ..Default::default() };
        cx.RSSetViewports(Some(&[port]));
        cx.RSSetState(&self.raster);
        cx.IASetInputLayout(&self.layout);
        cx.IASetPrimitiveTopology(if m.points {
            D3D_PRIMITIVE_TOPOLOGY_POINTLIST
        } else {
            D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST
        });
        let (stride, from) = (size_of::<Corner>() as u32, 0);
        cx.IASetVertexBuffers(0, 1, Some(&Some(self.corners.clone())), Some(&stride), Some(&from));
        cx.VSSetShader(&self.vs, None);
        cx.PSSetShader(&self.ps, None);
        cx.VSSetConstantBuffers(0, Some(&[Some(self.with.clone())]));
        cx.PSSetConstantBuffers(0, Some(&[Some(self.with.clone())]));
        cx.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
        for p in &m.parts {
            let picture = p.picture.and_then(|i| self.pictures.get(i).cloned().flatten());
            with[28] = picture.is_some() as u8 as f32;
            with[29] = m.points as u8 as f32;
            cx.UpdateSubresource(&self.with, 0, None, with.as_ptr() as *const _, 0, 0);
            cx.PSSetShaderResources(0, Some(&[picture]));
            cx.Draw(p.corners.end - p.corners.start, p.corners.start);
        }
        cx.ResolveSubresource(&t.one, 0, &t.many, 0, DXGI_FORMAT_B8G8R8A8_UNORM);
        cx.ClearState();
        Ok(())
    }
}

impl ModelView {
    pub fn new(m: Model) -> ModelView {
        // Made here, so that the window does not have to wait for them.
        let ((middle, round), _) = rayon::join(|| m.bounds(), programs);
        let triangles = m.corners.len() / if m.points { 1 } else { 3 };
        ModelView {
            m,
            middle,
            round,
            card: None,
            side: 0.6,
            tilt: 0.4,
            zoom: 1.0,
            shift: (0.0, 0.0),
            mouse: None,
            drawn: None,
            triangles,
        }
    }

    /// Where the eye is, as rows for the card.
    fn with(&self, wide: f32) -> [f32; 32] {
        let ((s, c), (ts, tc)) = (self.side.sin_cos(), self.tilt.sin_cos());
        // First with Y up, then changed for files where Z is up.
        let (mut r, mut u, mut b) = ([c, 0.0, -s], [-s * ts, tc, -c * ts], [s * tc, ts, c * tc]);
        if self.m.up == 2 {
            for v in [&mut r, &mut u, &mut b] {
                *v = [v[0], -v[2], v[1]];
            }
        }
        let dot = |v: [f32; 3]| v[0] * self.middle[0] + v[1] * self.middle[1] + v[2] * self.middle[2];
        let far = 3.2 * self.round;
        // The view of a lens of about 40 degrees
        let f = 2.6 * self.zoom;
        let (near, end) = (self.round * 0.5, self.round * 6.0);
        let (fx, fy) = if wide > 1.0 { (f / wide, f) } else { (f, f * wide) };
        let z = end / (end - near);
        // x' = fx * (r.p - r.m) + shift * w, w = far - b.(p - m)
        let (sx, sy) = self.shift;
        let mut o = [0.0f32; 32];
        for i in 0..3 {
            let w = -b[i];
            o[i * 4] = fx * r[i] + sx * w;
            o[i * 4 + 1] = fy * u[i] + sy * w;
            o[i * 4 + 2] = z * w;
            o[i * 4 + 3] = w;
        }
        let w = far + dot(b);
        o[12] = -fx * dot(r) + sx * w;
        o[13] = -fy * dot(u) + sy * w;
        o[14] = z * w - near * z;
        o[15] = w;
        // HLSL wants columns first.
        let copy = o;
        for i in 0..4 {
            for j in 0..4 {
                o[i * 4 + j] = copy[j * 4 + i];
            }
        }
        o[16..19].copy_from_slice(&r);
        o[20..23].copy_from_slice(&u);
        o[24..27].copy_from_slice(&b);
        o
    }
}

impl View for ModelView {
    fn paint(&mut self, st: &mut Stage) {
        let a = st.area;
        let size = ((a.w * st.scale).round().max(1.0) as u32, (a.h * st.scale).round().max(1.0) as u32);
        let g = st.pen.g;
        let card = self.card.take().unwrap_or_else(|| unsafe { Card::new(&g.d3d, &self.m).map_err(|_| ()) });
        self.card = Some(card);
        let with = self.with(a.w / a.h.max(1.0));
        let now = [self.side, self.tilt, self.zoom, self.shift.0, self.shift.1, size.0 as f32, size.1 as f32, 0.0];
        let m = &self.m;
        let Some(Ok(card)) = &mut self.card else {
            return st.say("", "The graphics card can't show this model.");
        };
        unsafe {
            if card.aim(&g.d3d, &st.pen.p.dc, size).is_err() {
                return;
            }
            if self.drawn != Some(now) {
                let _ = card.draw(&g.d3d, m, with);
                self.drawn = Some(now);
            }
            if let Some(t) = &card.target {
                let r = rect(a.x, a.y, size.0 as f32 / st.scale, size.1 as f32 / st.scale);
                st.pen.p.dc.DrawBitmap(
                    &t.bitmap,
                    Some(&r.d2d()),
                    1.0,
                    D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                    None,
                    None,
                );
            }
        }
    }

    fn bar(&mut self, st: &mut Stage) {
        st.tools(vec![
            tool(icons::LEFT, "Previous (Left)", Cmd::Step(-1)),
            tool(icons::RIGHT, "Next (Right)", Cmd::Step(1)),
            Tool::Line,
            tool(icons::MINUS, "Smaller (Ctrl+-)", Cmd::Zoom(1.0 / 1.25)),
            tool(icons::PLUS, "Larger (Ctrl++)", Cmd::Zoom(1.25)),
            tool(icons::FIT, "As at the start (Ctrl+0)", Cmd::Fit),
            tool(icons::MORE, "More", Cmd::More(Rect::default())),
        ]);
    }

    fn press(&mut self, x: f32, y: f32, m: Mods, _clicks: u32) {
        self.mouse = Some((x, y, m.shift));
    }

    fn drag(&mut self, x: f32, y: f32) {
        if let Some((a, b, shift)) = self.mouse {
            if shift {
                self.shift = (self.shift.0 + (x - a) * 0.003, self.shift.1 - (y - b) * 0.003);
            } else {
                self.side -= (x - a) * 0.008;
                self.tilt = (self.tilt + (y - b) * 0.008).clamp(-1.57, 1.57);
            }
            self.mouse = Some((x, y, shift));
        }
    }

    fn release(&mut self) {
        self.mouse = None;
    }

    fn wheel(&mut self, _x: f32, _y: f32, _dx: f32, dy: f32, _m: Mods, _s: &Settings) -> Option<Cmd> {
        self.zoom = (self.zoom * 1.15f32.powf(dy)).clamp(0.2, 40.0);
        None
    }

    fn key(&mut self, key: u16, _m: Mods) -> bool {
        match key {
            0x26 => self.tilt = (self.tilt + 0.15).min(1.57),
            0x28 => self.tilt = (self.tilt - 0.15).max(-1.57),
            _ => return false,
        }
        true
    }

    fn cmd(&mut self, c: &Cmd, _hwnd: HWND, _s: &mut Settings) -> bool {
        match c {
            Cmd::Zoom(z) => self.zoom = (self.zoom * z).clamp(0.2, 40.0),
            Cmd::Turn(d) => self.side += *d as f32 * std::f32::consts::FRAC_PI_2,
            Cmd::Fit => (self.side, self.tilt, self.zoom, self.shift) = (0.6, 0.4, 1.0, (0.0, 0.0)),
            _ => return false,
        }
        true
    }

    fn facts(&self) -> Vec<(String, String)> {
        let what = if self.m.points { "Points" } else { "Triangles" };
        vec![(what.into(), crate::files::number_words(self.triangles as u64))]
    }

    fn renew(&mut self, _carry: Carry) {
        (self.card, self.drawn) = (None, None);
    }

    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }
}
