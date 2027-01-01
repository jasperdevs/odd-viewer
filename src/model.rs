//! Reads 3D models: STL, OBJ, PLY, glTF, and 3MF. What comes out are triangles with a color.

use crate::doc::{markdown::unbase64, web, xml};
use crate::picture::{Pixels, decode};
use serde_json::Value;
use std::borrow::Cow;
use std::collections::HashMap;
use std::path::Path;

#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct Corner {
    pub at: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub color: [f32; 4],
}

pub struct Part {
    pub corners: std::ops::Range<u32>,
    pub picture: Option<usize>,
}

#[derive(Default)]
pub struct Model {
    /// How much was read for it, so that a small file can't ask for endless work.
    work: usize,
    pub corners: Vec<Corner>,
    pub parts: Vec<Part>,
    pub pictures: Vec<Pixels>,
    /// Only points and no faces, as a scanner makes them.
    pub points: bool,
    /// Which way is up in this kind of file: 1 is Y, 2 is Z.
    pub up: usize,
}

const GREY: [f32; 4] = [0.72, 0.74, 0.78, 1.0];
/// So much fits into one buffer of a graphics card.
const MOST: usize = 40_000_000;

type M = [[f32; 4]; 4];
const ONE: M = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];

/// Columns first, as glTF writes them.
fn times(a: &M, b: &M) -> M {
    let mut o = [[0.0; 4]; 4];
    for c in 0..4 {
        for r in 0..4 {
            o[c][r] = (0..4).map(|k| a[k][r] * b[c][k]).sum();
        }
    }
    o
}

fn moved(m: &M, p: [f32; 3], w: f32) -> [f32; 3] {
    std::array::from_fn(|r| m[0][r] * p[0] + m[1][r] * p[1] + m[2][r] * p[2] + m[3][r] * w)
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn minus(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn unit(a: [f32; 3]) -> [f32; 3] {
    let l = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
    if l > 0.0 { a.map(|v| v / l) } else { [0.0, 0.0, 1.0] }
}

impl Model {
    fn flat(&mut self, p: [[f32; 3]; 3], color: [f32; 4]) {
        let normal = unit(cross(minus(p[1], p[0]), minus(p[2], p[0])));
        self.corners.extend(p.map(|at| Corner { at, normal, uv: [0.0; 2], color }));
    }

    fn end_part(&mut self, picture: Option<usize>) {
        let from = self.parts.last().map_or(0, |p| p.corners.end);
        let to = self.corners.len() as u32;
        if to > from {
            self.parts.push(Part { corners: from..to, picture });
        }
    }

    /// The middle, and how far the farthest corner is from it.
    pub fn bounds(&self) -> ([f32; 3], f32) {
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for c in &self.corners {
            for i in 0..3 {
                lo[i] = lo[i].min(c.at[i]);
                hi[i] = hi[i].max(c.at[i]);
            }
        }
        let mid: [f32; 3] = std::array::from_fn(|i| (lo[i] + hi[i]) / 2.0);
        let d = minus(hi, mid);
        (mid, (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-9))
    }
}

impl Model {
    /// A triangle with a corner that is nowhere becomes one that nobody sees. If only the corner went, all that come
    /// after it would be put together wrong.
    fn leave_out_broken(&mut self) {
        let good = |c: &Corner| c.at.iter().all(|v| v.is_finite());
        if self.points || self.corners.iter().all(good) {
            return;
        }
        let Some(one) = self.corners.iter().copied().find(good) else { return self.corners.clear() };
        for t in self.corners.chunks_mut(3).filter(|t| !t.iter().all(good)) {
            t.fill(one);
        }
    }
}

pub fn read(path: &Path) -> Result<Model, String> {
    let data = std::fs::read(path).map_err(|e| decode::why(&e))?;
    let mut m = match crate::files::ends_with(path).as_str() {
        "stl" => stl(&data),
        "obj" => obj(&data, path),
        "ply" => ply(&data),
        "3mf" => threemf(&data),
        _ => gltf(&data, path),
    }
    .ok_or(decode::DAMAGED)?;
    m.leave_out_broken();
    if m.corners.is_empty() {
        return Err("There is nothing to see in it.".into());
    }
    if m.corners.len() > MOST {
        return Err("It has more triangles than fit on the graphics card.".into());
    }
    let from = m.parts.last().map_or(0, |p| p.corners.end) as usize;
    if from < m.corners.len() {
        m.end_part(None);
    }
    Ok(m)
}

fn f32_at(d: &[u8], i: usize) -> f32 {
    d.get(i..i + 4).map_or(0.0, |b| f32::from_le_bytes(b.try_into().unwrap()))
}

fn u32_at(d: &[u8], i: usize) -> u32 {
    d.get(i..i + 4).map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap()))
}

fn stl(d: &[u8]) -> Option<Model> {
    let mut m = Model { up: 2, ..Default::default() };
    let n = u32_at(d, 80) as usize;
    let as_text = d.trim_ascii_start().starts_with(b"solid") && d.len() != 84 + n * 50;
    if as_text {
        let mut p = vec![];
        for l in String::from_utf8_lossy(d).lines() {
            if let Some(r) = l.trim().strip_prefix("vertex") {
                p.push(three(r)?);
            }
        }
        for t in p.chunks_exact(3) {
            m.flat([t[0], t[1], t[2]], GREY);
        }
    } else {
        for t in d.get(84..)?.chunks_exact(50).take(n) {
            let p = |i: usize| [f32_at(t, i), f32_at(t, i + 4), f32_at(t, i + 8)];
            m.flat([p(12), p(24), p(36)], GREY);
        }
    }
    Some(m)
}

fn three(s: &str) -> Option<[f32; 3]> {
    let mut i = s.split_ascii_whitespace().map(|v| v.parse::<f32>().unwrap_or(0.0));
    Some([i.next()?, i.next()?, i.next()?])
}

fn obj(d: &[u8], path: &Path) -> Option<Model> {
    let text = String::from_utf8_lossy(d);
    let mut m = Model { up: 1, ..Default::default() };
    let (mut at, mut uv, mut normal, mut tint) = (vec![], vec![], vec![], vec![]);
    let mut looks: HashMap<String, ([f32; 4], Option<usize>)> = HashMap::new();
    let mut now = (GREY, None);
    let folder = path.parent()?;
    for l in text.lines() {
        let l = l.trim();
        let (what, rest) = l.split_once(char::is_whitespace).unwrap_or((l, ""));
        match what {
            "v" => {
                let v: Vec<f32> = rest.split_ascii_whitespace().filter_map(|v| v.parse().ok()).collect();
                at.push([*v.first()?, *v.get(1)?, *v.get(2)?]);
                tint.push(if v.len() >= 6 { Some([v[3], v[4], v[5], 1.0]) } else { None });
            }
            "vt" => {
                let mut i = rest.split_ascii_whitespace().map(|v| v.parse().unwrap_or(0.0));
                uv.push([i.next().unwrap_or(0.0), 1.0 - i.next().unwrap_or(0.0)]);
            }
            "vn" => normal.push(three(rest).unwrap_or_default()),
            "usemtl" => {
                m.end_part(now.1);
                now = looks.get(rest.trim()).copied().unwrap_or((GREY, None));
            }
            "mtllib" => {
                let mut name = String::new();
                // Without its colors it can still be seen.
                for l in beside(folder, rest.trim())
                    .and_then(|p| std::fs::read(p).ok())
                    .map(|b| String::from_utf8_lossy(&b).into_owned())
                    .unwrap_or_default()
                    .lines()
                {
                    let (what, rest) = l.trim().split_once(char::is_whitespace).unwrap_or(("", ""));
                    match what {
                        "newmtl" => {
                            name = rest.trim().into();
                            looks.insert(name.clone(), (GREY, None));
                        }
                        "Kd" => {
                            if let (Some(c), Some(l)) = (three(rest), looks.get_mut(&name)) {
                                l.0 = [c[0], c[1], c[2], 1.0];
                            }
                        }
                        "map_Kd" => {
                            let p = beside(folder, rest.trim())
                                .and_then(|p| std::fs::read(p).ok())
                                .and_then(decode::memory);
                            if let (Some(p), Some(l)) = (p, looks.get_mut(&name)) {
                                m.pictures.push(p);
                                *l = ([1.0; 4], Some(m.pictures.len() - 1));
                            }
                        }
                        _ => {}
                    }
                }
            }
            "f" => {
                let index = |s: Option<&str>, n: usize| -> Option<usize> {
                    let i: i64 = s?.parse().ok()?;
                    let i = if i < 0 { n as i64 + i } else { i - 1 };
                    usize::try_from(i).ok().filter(|i| *i < n)
                };
                let mut face: Vec<Corner> = vec![];
                let mut smooth = true;
                for c in rest.split_ascii_whitespace() {
                    let mut p = c.split('/');
                    let Some(i) = index(p.next(), at.len()) else { continue };
                    let t = index(p.next(), uv.len()).map_or([0.0; 2], |i| uv[i]);
                    let n = index(p.next(), normal.len()).map(|i| normal[i]);
                    smooth &= n.is_some();
                    face.push(Corner {
                        at: at[i],
                        normal: n.unwrap_or_default(),
                        uv: t,
                        color: tint[i].unwrap_or(now.0),
                    });
                }
                for k in 2..face.len() {
                    let mut t = [face[0], face[k - 1], face[k]];
                    if !smooth {
                        let n = unit(cross(minus(t[1].at, t[0].at), minus(t[2].at, t[0].at)));
                        t.iter_mut().for_each(|c| c.normal = n);
                    }
                    m.corners.extend(t);
                }
            }
            _ => {}
        }
    }
    m.end_part(now.1);
    if m.corners.is_empty() && !at.is_empty() {
        m.points = true;
        m.corners = at
            .iter()
            .zip(&tint)
            .map(|(p, t)| Corner { at: *p, color: t.unwrap_or(GREY), ..Default::default() })
            .collect();
    }
    Some(m)
}

/// A file that a model names. Only from its own folder: a model must not reach into the network or other places.
fn beside(folder: &Path, name: &str) -> Option<std::path::PathBuf> {
    crate::files::named_in(folder, name, false)
}

fn ply(d: &[u8]) -> Option<Model> {
    let end = memchr::memmem::find(d, b"end_header")?;
    let body = end + memchr::memchr(b'\n', &d[end..])? + 1;
    let head = String::from_utf8_lossy(&d[..end]).into_owned();
    // Name, how many, and its values: (name, kind, kind of the count if it is a list)
    type Values = Vec<(String, String, Option<String>)>;
    let mut parts: Vec<(String, usize, Values)> = vec![];
    let mut format = "";
    for l in head.lines() {
        let w: Vec<&str> = l.split_ascii_whitespace().collect();
        match w.as_slice() {
            ["format", f, ..] => format = f,
            ["element", n, many] => parts.push((n.to_string(), many.parse().ok()?, vec![])),
            ["property", "list", c, k, n] => {
                parts.last_mut()?.2.push((n.to_string(), k.to_string(), Some(c.to_string())))
            }
            ["property", k, n] => parts.last_mut()?.2.push((n.to_string(), k.to_string(), None)),
            _ => {}
        }
    }
    let (as_text, large_first) = (format == "ascii", format.ends_with("big_endian"));
    let mut at = body;
    let mut take = |kind: &str| -> Option<f64> {
        if as_text {
            while d.get(at)?.is_ascii_whitespace() {
                at += 1;
            }
            let n = d[at..].iter().position(|b| b.is_ascii_whitespace()).unwrap_or(d.len() - at);
            let v = std::str::from_utf8(&d[at..at + n]).ok()?.parse().ok();
            at += n;
            return v;
        }
        let n = match kind {
            "char" | "uchar" | "int8" | "uint8" => 1,
            "short" | "ushort" | "int16" | "uint16" => 2,
            "double" | "float64" => 8,
            _ => 4,
        };
        let mut b = [0u8; 8];
        b[..n].copy_from_slice(d.get(at..at + n)?);
        at += n;
        if large_first {
            b[..n].reverse();
        }
        let two = u16::from_le_bytes([b[0], b[1]]);
        let four = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        Some(match kind {
            "char" | "int8" => b[0] as i8 as f64,
            "uchar" | "uint8" => b[0] as f64,
            "short" | "int16" => two as i16 as f64,
            "ushort" | "uint16" => two as f64,
            "int" | "int32" => four as i32 as f64,
            "uint" | "uint32" => four as f64,
            "double" | "float64" => f64::from_le_bytes(b),
            _ => f32::from_bits(four) as f64,
        })
    };
    let mut points: Vec<Corner> = vec![];
    let mut m = Model { up: 2, ..Default::default() };
    for (name, many, values) in &parts {
        // Without values nothing would be read, and it would never end.
        if values.is_empty() && *many > 0 {
            return None;
        }
        let has_normal = values.iter().any(|v| v.0 == "nx");
        for _ in 0..*many {
            let mut c = Corner { color: GREY, ..Default::default() };
            let mut face: Vec<usize> = vec![];
            for (n, kind, list) in values {
                if let Some(count) = list {
                    let k = take(count)? as usize;
                    for _ in 0..k {
                        let v = take(kind)?;
                        if n.starts_with("vertex_ind") {
                            face.push(v as usize);
                        }
                    }
                    continue;
                }
                let v = take(kind)?;
                let tint =
                    if matches!(kind.as_str(), "float" | "float32" | "double") { v as f32 } else { v as f32 / 255.0 };
                match n.as_str() {
                    "x" => c.at[0] = v as f32,
                    "y" => c.at[1] = v as f32,
                    "z" => c.at[2] = v as f32,
                    "nx" => c.normal[0] = v as f32,
                    "ny" => c.normal[1] = v as f32,
                    "nz" => c.normal[2] = v as f32,
                    "red" | "r" => c.color[0] = tint,
                    "green" | "g" => c.color[1] = tint,
                    "blue" | "b" => c.color[2] = tint,
                    _ => {}
                }
            }
            if points.len().max(m.corners.len()) > MOST {
                break;
            }
            if name == "vertex" {
                if !has_normal {
                    c.normal = [0.0; 3];
                }
                points.push(c);
            }
            for k in 2..face.len() {
                let mut t = [*points.get(face[0])?, *points.get(face[k - 1])?, *points.get(face[k])?];
                if t.iter().any(|c| c.normal == [0.0; 3]) {
                    let n = unit(cross(minus(t[1].at, t[0].at), minus(t[2].at, t[0].at)));
                    t.iter_mut().for_each(|c| c.normal = n);
                }
                m.corners.extend(t);
            }
        }
    }
    if m.corners.is_empty() {
        m.points = true;
        m.corners = points;
    }
    Some(m)
}

fn threemf(d: &[u8]) -> Option<Model> {
    let z = web::open(d)?;
    let names: Vec<String> = z
        .borrow()
        .file_names()
        .flatten()
        .map(|n| n.to_string())
        .filter(|n| n.to_lowercase().ends_with(".model"))
        .collect();
    let name = names.iter().find(|n| !n.contains("/Objects/"))?.clone();
    let mut roots = vec![];
    let main = xml::read(&web::text(&z, &name)?, false);
    for o in names.iter().filter(|n| **n != name) {
        roots.push((format!("/{o}"), xml::read(&web::text(&z, o)?, false)));
    }
    roots.insert(0, (String::new(), main));
    let mut m = Model { up: 2, ..Default::default() };
    let mut items = vec![];
    roots[0].1.all("item", &mut items);
    let mut objects = HashMap::new();
    for (file, root) in &roots {
        let mut all = vec![];
        root.all("object", &mut all);
        for o in all {
            objects.entry((file.as_str(), o.attr("id").unwrap_or(""))).or_insert(o);
        }
    }
    for i in items {
        add_3mf(
            &objects,
            i.attr("path").or(i.attr("p:path")).unwrap_or(""),
            i.attr("objectid")?,
            &place(i.attr("transform")),
            &mut m,
            0,
        );
    }
    Some(m)
}

fn place(s: Option<&str>) -> M {
    let v: Vec<f32> = s.unwrap_or("").split_ascii_whitespace().filter_map(|v| v.parse().ok()).collect();
    if v.len() != 12 {
        return ONE;
    }
    let c = |i: usize, w: f32| [v[i], v[i + 1], v[i + 2], w];
    [c(0, 0.0), c(3, 0.0), c(6, 0.0), c(9, 1.0)]
}

fn add_3mf(objects: &HashMap<(&str, &str), &xml::Node>, file: &str, id: &str, by: &M, m: &mut Model, deep: u8) {
    let Some(o) = objects.get(&(file, id)) else { return };
    // Parts can be made of parts that are made of parts. A small file could ask for more of them than there is time.
    m.work += 1;
    if deep > 8 || m.corners.len() > MOST || m.work > MOST {
        return;
    }
    if let Some(mesh) = o.kid("mesh") {
        let number = |n: &xml::Node, a: &str| n.attr(a).and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
        let points: Vec<[f32; 3]> = mesh
            .kid("vertices")
            .into_iter()
            .flat_map(|v| &v.kids)
            .filter(|v| v.name == "vertex")
            .map(|v| moved(by, [number(v, "x"), number(v, "y"), number(v, "z")], 1.0))
            .collect();
        m.work += points.len();
        for t in mesh.kid("triangles").into_iter().flat_map(|t| &t.kids).filter(|t| t.name == "triangle") {
            let p = |a: &str| t.attr(a).and_then(|v| v.parse::<usize>().ok()).and_then(|i| points.get(i)).copied();
            if let (Some(a), Some(b), Some(c)) = (p("v1"), p("v2"), p("v3")) {
                m.flat([a, b, c], GREY);
            }
        }
    }
    for c in o.kid("components").into_iter().flat_map(|c| &c.kids).filter(|c| c.name == "component") {
        let to = times(by, &place(c.attr("transform")));
        add_3mf(
            objects,
            c.attr("path").or(c.attr("p:path")).unwrap_or(file),
            c.attr("objectid").unwrap_or(""),
            &to,
            m,
            deep + 1,
        );
    }
}

fn gltf(d: &[u8], path: &Path) -> Option<Model> {
    let folder = path.parent()?;
    let (json, own): (Value, &[u8]) = if d.starts_with(b"glTF") {
        let n = u32_at(d, 12) as usize;
        let rest = d.get(20 + n..).unwrap_or(&[]);
        (serde_json::from_slice(d.get(20..20 + n)?).ok()?, rest.get(8..).unwrap_or(&[]))
    } else {
        (serde_json::from_slice(d).ok()?, &[])
    };
    let load = |uri: &str| -> Option<Vec<u8>> {
        match uri.strip_prefix("data:") {
            Some(s) => Some(unbase64(s.split_once(',')?.1)),
            None => std::fs::read(beside(folder, uri)?).ok(),
        }
    };
    let list = |v: &Value, n: &str| v[n].as_array().cloned().unwrap_or_default();
    let buffers: Vec<Cow<[u8]>> = list(&json, "buffers")
        .iter()
        .map(|b| {
            b["uri"].as_str().map_or_else(|| Some(Cow::Borrowed(own)), |u| load(u).map(Cow::Owned)).unwrap_or_default()
        })
        .collect();
    let size = |v: &Value, n: &str| v[n].as_u64().unwrap_or(0) as usize;
    let view = |i: usize| -> Option<(&[u8], usize)> {
        let v = json["bufferViews"].get(i)?;
        let from = size(v, "byteOffset");
        Some((
            buffers.get(size(v, "buffer"))?.get(from..from.checked_add(size(v, "byteLength"))?)?,
            size(v, "byteStride"),
        ))
    };
    // A list of numbers in the file, whatever they are stored as.
    let numbers = |i: &Value| -> Option<(Vec<f32>, usize)> {
        let a = json["accessors"].get(i.as_u64()? as usize)?;
        let wide = match a["type"].as_str()? {
            "SCALAR" => 1,
            "VEC2" => 2,
            "VEC3" => 3,
            "VEC4" => 4,
            _ => return None,
        };
        let kind = a["componentType"].as_u64()?;
        let one = match kind {
            5120 | 5121 => 1,
            5122 | 5123 => 2,
            _ => 4,
        };
        let (d, stride) = view(a["bufferView"].as_u64()? as usize)?;
        let stride = if stride == 0 { one * wide } else { stride };
        let (from, many) = (size(a, "byteOffset"), size(a, "count"));
        let part = a["normalized"].as_bool() == Some(true);
        if many > MOST {
            return None;
        }
        let mut out = Vec::with_capacity(many * wide);
        for n in 0..many {
            for c in 0..wide {
                let p = d.get(from + n * stride + c * one..)?.get(..one)?;
                out.push(match kind {
                    5120 => p[0] as i8 as f32 / if part { 127.0 } else { 1.0 },
                    5121 => p[0] as f32 / if part { 255.0 } else { 1.0 },
                    5122 => i16::from_le_bytes([p[0], p[1]]) as f32 / if part { 32767.0 } else { 1.0 },
                    5123 => u16::from_le_bytes([p[0], p[1]]) as f32 / if part { 65535.0 } else { 1.0 },
                    // Numbers of corners up to 16 million are exact in 32 bits.
                    5125 => u32_at(p, 0) as f32,
                    _ => f32_at(p, 0),
                });
            }
        }
        Some((out, wide))
    };
    let mut m = Model { up: 1, ..Default::default() };
    let mut pictures: HashMap<usize, Option<usize>> = HashMap::new();
    let floats =
        |v: &Value| v.as_array().map(|a| a.iter().map(|n| n.as_f64().unwrap_or(0.0) as f32).collect::<Vec<_>>());
    let mut to_do: Vec<(usize, M, u8)> = vec![];
    let scene = json["scenes"].get(size(&json, "scene"));
    let roots =
        scene.map(|s| list(s, "nodes")).unwrap_or_else(|| (0..list(&json, "nodes").len()).map(|i| i.into()).collect());
    to_do.extend(roots.iter().filter_map(|n| Some((n.as_u64()? as usize, ONE, 0))));
    while let Some((n, by, deep)) = to_do.pop() {
        let Some(node) = json["nodes"].get(n) else { continue };
        // Far more to do than for a corner. A million parts are still allowed.
        m.work += 40;
        if deep > 60 {
            continue;
        }
        if m.corners.len() > MOST || m.work > MOST || to_do.len() > 1_000_000 {
            break;
        }
        let own = if let Some(v) = floats(&node["matrix"]).filter(|v| v.len() == 16) {
            std::array::from_fn(|c| std::array::from_fn(|r| v[c * 4 + r]))
        } else {
            let t = floats(&node["translation"]).filter(|v| v.len() == 3).unwrap_or(vec![0.0; 3]);
            let s = floats(&node["scale"]).filter(|v| v.len() == 3).unwrap_or(vec![1.0; 3]);
            let q = floats(&node["rotation"]).filter(|v| v.len() == 4).unwrap_or(vec![0.0, 0.0, 0.0, 1.0]);
            let (x, y, z, w) = (q[0], q[1], q[2], q[3]);
            [
                [(1.0 - 2.0 * (y * y + z * z)) * s[0], 2.0 * (x * y + z * w) * s[0], 2.0 * (x * z - y * w) * s[0], 0.0],
                [2.0 * (x * y - z * w) * s[1], (1.0 - 2.0 * (x * x + z * z)) * s[1], 2.0 * (y * z + x * w) * s[1], 0.0],
                [2.0 * (x * z + y * w) * s[2], 2.0 * (y * z - x * w) * s[2], (1.0 - 2.0 * (x * x + y * y)) * s[2], 0.0],
                [t[0], t[1], t[2], 1.0],
            ]
        };
        let by = times(&by, &own);
        to_do.extend(list(node, "children").iter().filter_map(|c| Some((c.as_u64()? as usize, by, deep + 1))));
        let Some(mesh) = node["mesh"].as_u64().and_then(|i| json["meshes"].get(i as usize)) else { continue };
        for p in mesh["primitives"].as_array().into_iter().flatten() {
            if m.corners.len() > MOST || m.work > MOST {
                break;
            }
            m.work += 1;
            if p["mode"].as_u64().unwrap_or(4) != 4 {
                continue;
            }
            let with = &p["attributes"];
            let Some((at, 3)) = numbers(&with["POSITION"]) else { continue };
            let normal = numbers(&with["NORMAL"]).filter(|n| n.0.len() == at.len());
            let uv = numbers(&with["TEXCOORD_0"]).filter(|n| n.1 == 2);
            let tint = numbers(&with["COLOR_0"]);
            let look = p["material"]
                .as_u64()
                .and_then(|i| json["materials"].get(i as usize))
                .map(|m| &m["pbrMetallicRoughness"]);
            let base =
                look.and_then(|l| floats(&l["baseColorFactor"])).filter(|c| c.len() == 4).unwrap_or(vec![1.0; 4]);
            let picture = look.and_then(|l| l["baseColorTexture"]["index"].as_u64()).and_then(|t| {
                let i = json["textures"].get(t as usize)?["source"].as_u64()? as usize;
                *pictures.entry(i).or_insert_with(|| {
                    let im = json["images"].get(i)?;
                    let data = match im["uri"].as_str() {
                        Some(u) => load(u)?,
                        None => view(im["bufferView"].as_u64()? as usize)?.0.to_vec(),
                    };
                    m.pictures.push(decode::memory(data)?);
                    Some(m.pictures.len() - 1)
                })
            });
            // Colors are stored as light, and shown as a screen shows them.
            let shown = |v: f32| v.max(0.0).powf(1.0 / 2.2);
            let order: Vec<usize> = match numbers(&p["indices"]) {
                Some((i, 1)) => i.into_iter().map(|i| i as usize).collect(),
                _ => (0..at.len() / 3).collect(),
            };
            m.work += order.len() + at.len() / 3;
            for t in order.chunks_exact(3) {
                if t.iter().any(|i| i * 3 + 2 >= at.len()) {
                    continue;
                }
                let mut c = [Corner::default(); 3];
                for (c, i) in c.iter_mut().zip(t) {
                    c.at = moved(&by, [at[i * 3], at[i * 3 + 1], at[i * 3 + 2]], 1.0);
                    if let Some((n, _)) = &normal {
                        c.normal = unit(moved(&by, [n[i * 3], n[i * 3 + 1], n[i * 3 + 2]], 0.0));
                    }
                    if let Some((u, _)) = &uv {
                        c.uv = [u.get(i * 2).copied().unwrap_or(0.0), u.get(i * 2 + 1).copied().unwrap_or(0.0)];
                    }
                    let own = |k: usize| tint.as_ref().and_then(|(v, w)| v.get(i * w + k)).copied().unwrap_or(1.0);
                    c.color = [shown(base[0] * own(0)), shown(base[1] * own(1)), shown(base[2] * own(2)), 1.0];
                }
                if normal.is_none() {
                    let n = unit(cross(minus(c[1].at, c[0].at), minus(c[2].at, c[0].at)));
                    c.iter_mut().for_each(|c| c.normal = n);
                }
                m.corners.extend(c);
            }
            m.end_part(picture);
        }
    }
    Some(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stl_as_text() {
        let s = b"solid x\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 1 0\nendloop\nendfacet\nendsolid";
        let m = stl(s).unwrap();
        assert_eq!((m.corners.len(), m.corners[0].normal), (3, [0.0, 0.0, 1.0]));
    }

    #[test]
    fn ply_with_a_square() {
        let s = b"ply\nformat ascii 1.0\nelement vertex 4\nproperty float x\nproperty float y\nproperty float z\nelement face 1\nproperty list uchar int vertex_indices\nend_header\n0 0 0\n1 0 0\n1 1 0\n0 1 0\n4 0 1 2 3\n";
        assert_eq!(ply(s).unwrap().corners.len(), 6);
        assert!(ply(b"ply\nformat ascii 1.0\nelement vertex 9\nproperty float x\nend_header\n1").is_none());
    }

    #[test]
    fn a_broken_corner_takes_only_its_triangle() {
        let t = |x: f32| [[x, 0.0, 0.0], [x, 1.0, 0.0], [x, 0.0, 1.0]];
        let mut m = Model::default();
        m.flat([t(1.0)[0], [f32::NAN; 3], t(1.0)[2]], GREY);
        m.flat(t(2.0), GREY);
        m.leave_out_broken();
        assert_eq!(m.corners.len(), 6);
        assert!(m.corners[..3].iter().all(|c| c.at == [1.0, 0.0, 0.0]));
        assert!(m.corners[3..].iter().all(|c| c.at[0] == 2.0));
    }

    #[test]
    fn colors_from_elsewhere_are_left_out() {
        let d = b"mtllib C:\\work\\car.mtl\nmtllib ../x.mtl\nv 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n";
        assert_eq!(obj(d, Path::new("C:/a/b.obj")).unwrap().corners.len(), 3);
    }

    #[test]
    fn only_from_its_folder() {
        let f = Path::new("C:/a");
        assert!(beside(f, "../x").is_none() && beside(f, "//server/x").is_none() && beside(f, "C:/x").is_none());
        assert!(beside(f, "x/y.png").is_some());
    }
}
