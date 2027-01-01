//! Reads 3D models: STL, OBJ, PLY, glTF, and 3MF. What comes out are triangles with a color.

use crate::doc::{markdown::unbase64, web, xml};
use crate::picture::{Pixels, decode};
use rayon::prelude::*;
use serde_json::Value;
use std::borrow::Cow;
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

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

/// A triangle that has one direction.
fn flat(p: [[f32; 3]; 3], color: [f32; 4]) -> [Corner; 3] {
    let normal = unit(cross(minus(p[1], p[0]), minus(p[2], p[0])));
    p.map(|at| Corner { at, normal, uv: [0.0; 2], color })
}

/// Text in pieces of whole lines, so that many threads can read it.
fn pieces(d: &[u8]) -> Vec<&[u8]> {
    let each = (d.len() / (rayon::current_num_threads() * 4)).max(64 << 10);
    let (mut out, mut rest) = (vec![], d);
    while !rest.is_empty() {
        let n = rest.get(each..).and_then(|r| memchr::memchr(b'\n', r)).map_or(rest.len(), |n| each + n + 1);
        let (a, b) = rest.split_at(n);
        out.push(a);
        rest = b;
    }
    out
}

/// What many threads have made, one after another. It is as large as it has to be and not more.
fn joined<T: Copy + Send + Sync>(mut all: Vec<Vec<T>>) -> Vec<T> {
    if all.len() < 2 {
        return all.pop().unwrap_or_default();
    }
    let n = all.iter().map(|a| a.len()).sum();
    let mut out = Vec::with_capacity(n);
    let (mut rest, mut to) = (&mut out.spare_capacity_mut()[..n], vec![]);
    for a in &all {
        let (now, later) = rest.split_at_mut(a.len());
        to.push(now);
        rest = later;
    }
    to.into_par_iter().zip(all).for_each(|(to, a)| {
        to.write_copy_of_slice(&a);
    });
    // All of them together are exactly as many.
    unsafe { out.set_len(n) };
    out
}

impl Model {
    fn end_part(&mut self, picture: Option<usize>) {
        self.end_part_at(self.corners.len(), picture);
    }

    fn end_part_at(&mut self, to: usize, picture: Option<usize>) {
        let from = self.parts.last().map_or(0, |p| p.corners.end);
        let to = to as u32;
        if to > from {
            self.parts.push(Part { corners: from..to, picture });
        }
    }

    /// The middle, and how far the farthest corner is from it.
    pub fn bounds(&self) -> ([f32; 3], f32) {
        let none = || ([f32::MAX; 3], [f32::MIN; 3]);
        let wider = |(mut lo, mut hi): ([f32; 3], [f32; 3]), (a, b): ([f32; 3], [f32; 3])| {
            for i in 0..3 {
                lo[i] = lo[i].min(a[i]);
                hi[i] = hi[i].max(b[i]);
            }
            (lo, hi)
        };
        let part = self.corners.par_chunks(1 << 14).map(|c| c.iter().fold(none(), |b, c| wider(b, (c.at, c.at))));
        let (lo, hi) = part.reduce(none, wider);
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
        if self.points || self.corners.par_chunks(1 << 14).all(|c| c.iter().all(good)) {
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
    let n = u32_at(d, 80) as usize;
    let as_text = d.trim_ascii_start().starts_with(b"solid") && d.len() != 84 + n * 50;
    let all: Vec<[Corner; 3]> = if as_text {
        let text = String::from_utf8_lossy(d);
        let points = pieces(text.as_bytes()).into_par_iter().map(|p| {
            let p = std::str::from_utf8(p).ok()?;
            p.lines().filter_map(|l| l.trim().strip_prefix("vertex")).map(three).collect::<Option<Vec<_>>>()
        });
        let points = joined(points.collect::<Option<Vec<_>>>()?);
        points.par_chunks_exact(3).map(|t| flat([t[0], t[1], t[2]], GREY)).collect()
    } else {
        let one = |t: &[u8]| {
            let p = |i: usize| [f32_at(t, i), f32_at(t, i + 4), f32_at(t, i + 8)];
            flat([p(12), p(24), p(36)], GREY)
        };
        d.get(84..)?.par_chunks_exact(50).take(n).map(one).collect()
    };
    Some(Model { up: 2, corners: all.into_flattened(), ..Default::default() })
}

fn three(s: &str) -> Option<[f32; 3]> {
    let mut i = s.split_ascii_whitespace().map(|v| v.parse::<f32>().unwrap_or(0.0));
    Some([i.next()?, i.next()?, i.next()?])
}

/// What comes before the faces in one piece of an OBJ.
#[derive(Default)]
struct Points<'a> {
    at: Vec<[f32; 3]>,
    /// Empty when none has a color.
    tint: Vec<Option<[f32; 4]>>,
    uv: Vec<[f32; 2]>,
    normal: Vec<[f32; 3]>,
    /// The colors that are chosen, and the files they are in.
    looks: Vec<(bool, &'a str)>,
}

fn words(l: &str) -> (&str, &str) {
    let l = l.trim();
    l.split_once(char::is_whitespace).unwrap_or((l, ""))
}

fn points(text: &str) -> Option<Points<'_>> {
    let mut o = Points::default();
    for (what, rest) in text.lines().map(words) {
        match what {
            "v" => {
                let (mut v, mut n) = ([0f32; 6], 0);
                for k in rest.split_ascii_whitespace().filter_map(|v| v.parse().ok()).take(6) {
                    v[n] = k;
                    n += 1;
                }
                if n < 3 {
                    return None;
                }
                if n == 6 && o.tint.is_empty() {
                    o.tint.resize(o.at.len(), None);
                }
                if n == 6 || !o.tint.is_empty() {
                    o.tint.push((n == 6).then_some([v[3], v[4], v[5], 1.0]));
                }
                o.at.push([v[0], v[1], v[2]]);
            }
            "vt" => {
                let mut i = rest.split_ascii_whitespace().map(|v| v.parse().unwrap_or(0.0));
                o.uv.push([i.next().unwrap_or(0.0), 1.0 - i.next().unwrap_or(0.0)]);
            }
            "vn" => o.normal.push(three(rest).unwrap_or_default()),
            "usemtl" => o.looks.push((true, rest.trim())),
            "mtllib" => o.looks.push((false, rest.trim())),
            _ => {}
        }
    }
    Some(o)
}

type Look = ([f32; 4], Option<usize>);

/// The colors of an OBJ, which are in a file beside it.
fn add_looks(folder: &Path, name: &str, looks: &mut HashMap<String, Look>, pictures: &mut Vec<Pixels>) {
    let mut name_of = String::new();
    // Without its colors it can still be seen.
    let text = beside(folder, name)
        .and_then(|p| std::fs::read(p).ok())
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
    for l in text.lines() {
        let (what, rest) = l.trim().split_once(char::is_whitespace).unwrap_or(("", ""));
        match what {
            "newmtl" => {
                name_of = rest.trim().into();
                looks.insert(name_of.clone(), (GREY, None));
            }
            "Kd" => {
                if let (Some(c), Some(l)) = (three(rest), looks.get_mut(&name_of)) {
                    l.0 = [c[0], c[1], c[2], 1.0];
                }
            }
            "map_Kd" => {
                let p = beside(folder, rest.trim()).and_then(|p| std::fs::read(p).ok()).and_then(decode::memory);
                if let (Some(p), Some(l)) = (p, looks.get_mut(&name_of)) {
                    pictures.push(p);
                    *l = ([1.0; 4], Some(pictures.len() - 1));
                }
            }
            _ => {}
        }
    }
}

/// First all points are read, by many threads, and then all faces. A face only knows the points that come before it in
/// the file, and it may count them backwards from where it stands, so each piece is told how many there are before it.
fn obj(d: &[u8], path: &Path) -> Option<Model> {
    let text = String::from_utf8_lossy(d);
    let folder = path.parent()?;
    let parts: Vec<&str> =
        pieces(text.as_bytes()).into_iter().map(std::str::from_utf8).collect::<Result<_, _>>().ok()?;
    let mut read: Vec<Points> = parts.par_iter().map(|p| points(p)).collect::<Option<_>>()?;
    let mut m = Model { up: 1, ..Default::default() };
    let mut looks: HashMap<String, Look> = HashMap::new();
    let (mut now, mut before) = ((GREY, None), [0; 3]);
    // For each piece: how much there is before it, the look it begins with, and those that follow.
    let mut starts = vec![];
    for p in &read {
        let mut own = vec![now];
        for (chosen, name) in &p.looks {
            if *chosen {
                now = looks.get(*name).copied().unwrap_or((GREY, None));
                own.push(now);
            } else {
                add_looks(folder, name, &mut looks, &mut m.pictures);
            }
        }
        starts.push((before, own));
        before = [before[0] + p.at.len(), before[1] + p.uv.len(), before[2] + p.normal.len()];
    }
    let tinted = read.iter().any(|p| !p.tint.is_empty());
    if tinted {
        read.iter_mut().for_each(|p| p.tint.resize(p.at.len(), None));
    }
    let tint = joined(read.iter_mut().map(|p| std::mem::take(&mut p.tint)).collect());
    let uv = joined(read.iter_mut().map(|p| std::mem::take(&mut p.uv)).collect());
    let normal = joined(read.iter_mut().map(|p| std::mem::take(&mut p.normal)).collect());
    let at = joined(read.into_iter().map(|p| p.at).collect());
    let tint = |i: usize| tint.get(i).copied().flatten();

    let faces = |(text, (before, looks)): (&&str, &([usize; 3], Vec<Look>))| {
        let [mut ats, mut uvs, mut normals] = *before;
        let (mut out, mut ends, mut look) = (Vec::<Corner>::new(), vec![], 0);
        let mut face: Vec<Corner> = vec![];
        for (what, rest) in text.lines().map(words) {
            match what {
                "v" => ats += 1,
                "vt" => uvs += 1,
                "vn" => normals += 1,
                "usemtl" => {
                    ends.push(out.len());
                    look += 1;
                }
                "f" => {
                    let index = |s: Option<&str>, n: usize| -> Option<usize> {
                        let i: i64 = s?.parse().ok()?;
                        let i = if i < 0 { n as i64 + i } else { i - 1 };
                        usize::try_from(i).ok().filter(|i| *i < n)
                    };
                    face.clear();
                    let mut smooth = true;
                    for c in rest.split_ascii_whitespace() {
                        let mut p = c.split('/');
                        let Some(i) = index(p.next(), ats) else { continue };
                        let t = index(p.next(), uvs).map_or([0.0; 2], |i| uv[i]);
                        let n = index(p.next(), normals).map(|i| normal[i]);
                        smooth &= n.is_some();
                        face.push(Corner {
                            at: at[i],
                            normal: n.unwrap_or_default(),
                            uv: t,
                            color: tint(i).unwrap_or(looks[look].0),
                        });
                    }
                    for k in 2..face.len() {
                        let mut t = [face[0], face[k - 1], face[k]];
                        if !smooth {
                            let n = unit(cross(minus(t[1].at, t[0].at), minus(t[2].at, t[0].at)));
                            t.iter_mut().for_each(|c| c.normal = n);
                        }
                        out.extend(t);
                    }
                }
                _ => {}
            }
        }
        (out, ends)
    };
    let (corners, ends): (Vec<_>, Vec<_>) = parts.par_iter().zip(&starts).map(faces).unzip();
    let mut from = 0;
    for ((c, ends), (_, looks)) in corners.iter().zip(ends).zip(&starts) {
        for (end, look) in ends.into_iter().zip(looks) {
            m.end_part_at(from + end, look.1);
        }
        from += c.len();
    }
    m.corners = joined(corners);
    m.end_part(now.1);
    if m.corners.is_empty() && !at.is_empty() {
        m.points = true;
        let one = |(i, p): (usize, &[f32; 3])| Corner { at: *p, color: tint(i).unwrap_or(GREY), ..Default::default() };
        m.corners = at.par_iter().enumerate().map(one).collect();
    }
    Some(m)
}

/// A file that a model names. Only from its own folder: a model must not reach into the network or other places.
fn beside(folder: &Path, name: &str) -> Option<std::path::PathBuf> {
    crate::files::named_in(folder, name, false)
}

/// What a number in a PLY is for.
#[derive(Clone, Copy, PartialEq)]
enum For {
    At(usize),
    Normal(usize),
    Color(usize),
    Faces,
    Nothing,
}

#[derive(Clone, Copy, PartialEq)]
enum Number {
    I8,
    U8,
    I16,
    U16,
    I32,
    U32,
    F32,
    F64,
}

impl Number {
    fn of(name: &str) -> Number {
        match name {
            "char" | "int8" => Number::I8,
            "uchar" | "uint8" => Number::U8,
            "short" | "int16" => Number::I16,
            "ushort" | "uint16" => Number::U16,
            "int" | "int32" => Number::I32,
            "uint" | "uint32" => Number::U32,
            "double" | "float64" => Number::F64,
            _ => Number::F32,
        }
    }
}

struct Field {
    what: For,
    kind: Number,
    /// The kind of the count, if it is a list.
    list: Option<Number>,
    /// A color is from 0 to 1 and not to 255.
    small: bool,
}

/// Takes one number after another out of a PLY.
struct Numbers<'a> {
    d: &'a [u8],
    at: usize,
    as_text: bool,
    large_first: bool,
}

impl Numbers<'_> {
    fn take(&mut self, kind: Number) -> Option<f64> {
        let (d, mut at) = (self.d, self.at);
        if self.as_text {
            while d.get(at)?.is_ascii_whitespace() {
                at += 1;
            }
            let n = d[at..].iter().position(|b| b.is_ascii_whitespace()).unwrap_or(d.len() - at);
            self.at = at + n;
            let word = &d[at..at + n];
            // Most are whole, and those are read much faster this way.
            if n < 16 && word.iter().all(|b| b.is_ascii_digit()) {
                return Some(word.iter().fold(0u64, |a, b| a * 10 + (b - b'0') as u64) as f64);
            }
            return std::str::from_utf8(word).ok()?.parse().ok();
        }
        let n = match kind {
            Number::I8 | Number::U8 => 1,
            Number::I16 | Number::U16 => 2,
            Number::F64 => 8,
            _ => 4,
        };
        let mut b = [0u8; 8];
        b[..n].copy_from_slice(d.get(at..at + n)?);
        self.at = at + n;
        if self.large_first {
            b[..n].reverse();
        }
        let two = u16::from_le_bytes([b[0], b[1]]);
        let four = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        Some(match kind {
            Number::I8 => b[0] as i8 as f64,
            Number::U8 => b[0] as f64,
            Number::I16 => two as i16 as f64,
            Number::U16 => two as f64,
            Number::I32 => four as i32 as f64,
            Number::U32 => four as f64,
            Number::F64 => f64::from_le_bytes(b),
            Number::F32 => f32::from_bits(four) as f64,
        })
    }

    /// One point, or the numbers of the points of one face.
    fn one(&mut self, values: &[Field], face: &mut Vec<usize>) -> Option<Corner> {
        let mut c = Corner { color: GREY, ..Default::default() };
        face.clear();
        for v in values {
            if let Some(count) = v.list {
                for _ in 0..self.take(count)? as usize {
                    let n = self.take(v.kind)?;
                    if v.what == For::Faces {
                        face.push(n as usize);
                    }
                }
                continue;
            }
            let n = self.take(v.kind)? as f32;
            match v.what {
                For::At(i) => c.at[i] = n,
                For::Normal(i) => c.normal[i] = n,
                For::Color(i) => c.color[i] = if v.small { n } else { n / 255.0 },
                _ => {}
            }
        }
        Some(c)
    }
}

/// The triangles of a face.
fn add_face(face: &[usize], points: &[Corner], out: &mut Vec<Corner>) -> Option<()> {
    for k in 2..face.len() {
        let mut t = [*points.get(face[0])?, *points.get(face[k - 1])?, *points.get(face[k])?];
        if t.iter().any(|c| c.normal == [0.0; 3]) {
            let n = unit(cross(minus(t[1].at, t[0].at), minus(t[2].at, t[0].at)));
            t.iter_mut().for_each(|c| c.normal = n);
        }
        out.extend(t);
    }
    Some(())
}

struct Element {
    name: String,
    many: usize,
    values: Vec<Field>,
}

fn ply(d: &[u8]) -> Option<Model> {
    let end = memchr::memmem::find(d, b"end_header")?;
    let body = end + memchr::memchr(b'\n', &d[end..])? + 1;
    let head = String::from_utf8_lossy(&d[..end]).into_owned();
    let mut parts: Vec<Element> = vec![];
    let mut format = "";
    for l in head.lines() {
        let w: Vec<&str> = l.split_ascii_whitespace().collect();
        match w.as_slice() {
            ["format", f, ..] => format = f,
            ["element", n, many] => {
                parts.push(Element { name: n.to_string(), many: many.parse().ok()?, values: vec![] })
            }
            ["property", "list", c, k, n] => {
                let what = if n.starts_with("vertex_ind") { For::Faces } else { For::Nothing };
                let v = Field { what, kind: Number::of(k), list: Some(Number::of(c)), small: false };
                parts.last_mut()?.values.push(v)
            }
            ["property", k, n] => {
                let what = match *n {
                    "x" => For::At(0),
                    "y" => For::At(1),
                    "z" => For::At(2),
                    "nx" => For::Normal(0),
                    "ny" => For::Normal(1),
                    "nz" => For::Normal(2),
                    "red" | "r" => For::Color(0),
                    "green" | "g" => For::Color(1),
                    "blue" | "b" => For::Color(2),
                    _ => For::Nothing,
                };
                let small = matches!(*k, "float" | "float32" | "double");
                parts.last_mut()?.values.push(Field { what, kind: Number::of(k), list: None, small })
            }
            _ => {}
        }
    }
    // Without nx what else is said of a direction does not count.
    for p in &mut parts {
        if !p.values.iter().any(|v| v.what == For::Normal(0)) {
            p.values.iter_mut().filter(|v| matches!(v.what, For::Normal(_))).for_each(|v| v.what = For::Nothing);
        }
    }
    let from = Numbers { d, at: body, as_text: format == "ascii", large_first: format.ends_with("big_endian") };
    ply_at_once(&from, &parts).or_else(|| ply_in_turn(from, &parts))
}

fn ply_model(points: Vec<Corner>, corners: Vec<Corner>) -> Model {
    let only_points = corners.is_empty();
    Model { up: 2, points: only_points, corners: if only_points { points } else { corners }, ..Default::default() }
}

/// Any PLY, one number after another.
fn ply_in_turn(mut from: Numbers, parts: &[Element]) -> Option<Model> {
    let (mut points, mut corners, mut face) = (vec![], vec![], vec![]);
    for Element { name, many, values } in parts {
        // Without values nothing would be read, and it would never end.
        if values.is_empty() && *many > 0 {
            return None;
        }
        for _ in 0..*many {
            let c = from.one(values, &mut face)?;
            if points.len().max(corners.len()) > MOST {
                break;
            }
            if name == "vertex" {
                points.push(c);
            }
            add_face(&face, &points, &mut corners)?;
        }
    }
    Some(ply_model(points, corners))
}

/// The same by many threads. That works when it is known where each point and face begins: in text one stands in each
/// line, and in numbers all are equally long. Whoever reads one sees whether that is so. Nothing when it is not.
fn ply_at_once(from: &Numbers, parts: &[Element]) -> Option<Model> {
    let mut rest = from.d.get(from.at..)?;
    let (mut points, mut corners) = (vec![], vec![]);
    for Element { name, many, values } in parts.iter().filter(|p| p.many > 0) {
        let lists = values.iter().any(|v| v.list.is_some());
        let is_point = name == "vertex";
        if values.is_empty() || *many > MOST || (is_point && lists) {
            return None;
        }
        let of = |d| Numbers { d, at: 0, ..*from };
        // Where each thread begins, and how many it has.
        let mut work: Vec<(&[u8], usize)> = vec![];
        let mut long = 0;
        if from.as_text {
            let all = pieces(rest);
            let lines: Vec<usize> = all.par_iter().map(|p| memchr::memchr_iter(b'\n', p).count()).collect();
            let (mut left, mut end) = (*many, 0);
            for (p, n) in all.into_iter().zip(lines) {
                if n >= left {
                    let n = memchr::memchr_iter(b'\n', p).nth(left - 1)? + 1;
                    work.push((&p[..n], left));
                    (end, left) = (end + n, 0);
                    break;
                }
                work.push((p, n));
                (end, left) = (end + p.len(), left - n);
            }
            if left > 0 {
                // The last line may have no end.
                if left > 1 || rest.ends_with(b"\n") {
                    return None;
                }
                work.last_mut()?.1 += 1;
            }
            rest = &rest[end..];
        } else {
            let mut first = of(rest);
            first.one(values, &mut vec![])?;
            long = first.at;
            let (now, later) = rest.split_at_checked(long.checked_mul(*many)?)?;
            work.extend(now.chunks(long * 4096).map(|c| (c, c.len() / long)));
            rest = later;
        }
        let so_far = AtomicUsize::new(0);
        let made = work.into_par_iter().map(|(d, many)| {
            let (mut out, mut face, mut told) = (Vec::with_capacity(if is_point { many } else { 0 }), vec![], 0);
            let mut left = d;
            for _ in 0..many {
                let (now, later) = if from.as_text {
                    left.split_at(memchr::memchr(b'\n', left).map_or(left.len(), |n| n + 1))
                } else {
                    left.split_at(long)
                };
                left = later;
                let mut n = of(now);
                let c = n.one(values, &mut face)?;
                if !now[n.at..].iter().all(|b| from.as_text && b.is_ascii_whitespace()) {
                    return None;
                }
                if is_point {
                    out.push(c);
                } else {
                    add_face(&face, &points, &mut out)?;
                    // A few long faces can ask for more than there is memory.
                    if out.len() - told > 100_000 {
                        if so_far.fetch_add(out.len() - told, Relaxed) > MOST {
                            return None;
                        }
                        told = out.len();
                    }
                }
            }
            Some(out)
        });
        let made = joined(made.collect::<Option<Vec<_>>>()?);
        match is_point {
            true if points.is_empty() => points = made,
            false if corners.is_empty() => corners = made,
            _ if made.is_empty() => {}
            _ => return None,
        }
    }
    Some(ply_model(points, corners))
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
                m.corners.extend(flat([a, b, c], GREY));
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
            // For each color that is not given the same would come out again and again.
            let plain: [f32; 3] = std::array::from_fn(|k| shown(base[k]));
            let corner = |i: &usize| {
                let mut c =
                    Corner { at: moved(&by, [at[i * 3], at[i * 3 + 1], at[i * 3 + 2]], 1.0), ..Default::default() };
                if let Some((n, _)) = &normal {
                    c.normal = unit(moved(&by, [n[i * 3], n[i * 3 + 1], n[i * 3 + 2]], 0.0));
                }
                if let Some((u, _)) = &uv {
                    c.uv = [u.get(i * 2).copied().unwrap_or(0.0), u.get(i * 2 + 1).copied().unwrap_or(0.0)];
                }
                let own = |k: usize, v: &[f32], w: usize| shown(base[k] * v.get(i * w + k).copied().unwrap_or(1.0));
                let [r, g, b] = tint.as_ref().map_or(plain, |(v, w)| std::array::from_fn(|k| own(k, v, *w)));
                c.color = [r, g, b, 1.0];
                c
            };
            let some = |order: &[usize]| {
                let mut out = Vec::with_capacity(order.len());
                for t in order.chunks_exact(3).filter(|t| t.iter().all(|i| i * 3 + 2 < at.len())) {
                    let mut c = [corner(&t[0]), corner(&t[1]), corner(&t[2])];
                    if normal.is_none() {
                        let n = unit(cross(minus(c[1].at, c[0].at), minus(c[2].at, c[0].at)));
                        c.iter_mut().for_each(|c| c.normal = n);
                    }
                    out.extend(c);
                }
                out
            };
            const EACH: usize = 3 << 12;
            if order.len() <= EACH {
                m.corners.extend(some(&order));
            } else {
                let all = joined(order.par_chunks(EACH).map(some).collect());
                if m.corners.is_empty() { m.corners = all } else { m.corners.extend(all) }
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
        m.corners.extend(flat([t(1.0)[0], [f32::NAN; 3], t(1.0)[2]], GREY));
        m.corners.extend(flat(t(2.0), GREY));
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

    /// Long enough to be read in many pieces.
    #[test]
    fn many_threads_read_the_same_model() {
        let (mut obj_, mut body) = (String::new(), String::new());
        for i in 0..20_000 {
            let v = format!("{} {}.5 -{}\n", i % 97, i % 31, i % 7);
            obj_ += &format!("v {v}");
            body += &v;
            if i > 2 {
                // Counted from the start, and backwards from here.
                obj_ += &if i % 2 == 0 { format!("f {} {} {}\n", i - 2, i, i + 1) } else { "f -4 -2 -1\n".into() };
            }
        }
        let at = |i: i32| [(i % 97) as f32, (i % 31) as f32 + 0.5, -(i % 7) as f32];
        let m = obj(obj_.as_bytes(), Path::new("C:/a/b.obj")).unwrap();
        assert_eq!(m.corners.len(), 19_997 * 3);
        for (t, i) in m.corners.chunks(3).zip(3..) {
            assert_eq!([t[0].at, t[1].at, t[2].at], [at(i - 3), at(i - 1), at(i)], "{i}");
        }
        for i in 0..19_000 {
            let more = if i % 3 == 0 { format!(" {}", i + 3) } else { String::new() };
            body += &format!("{} {} {} {}{more}\n", 3 + !more.is_empty() as u8, i, i + 1, i + 2);
        }
        let d = format!(
            "ply\nformat ascii 1.0\nelement vertex 20000\nproperty float x\nproperty float y\nproperty float z\nelement face 19000\nproperty list uchar int vertex_indices\nend_header\n{body}"
        );
        let point = |what| Field { what, kind: Number::F32, list: None, small: true };
        let list = Field { what: For::Faces, kind: Number::I32, list: Some(Number::U8), small: false };
        let parts = [
            Element { name: "vertex".into(), many: 20_000, values: (0..3).map(|i| point(For::At(i))).collect() },
            Element { name: "face".into(), many: 19_000, values: vec![list] },
        ];
        let from = || Numbers { d: d.as_bytes(), at: d.len() - body.len(), as_text: true, large_first: false };
        let (a, b) = (ply_at_once(&from(), &parts).unwrap(), ply_in_turn(from(), &parts).unwrap());
        assert!(a.corners.len() > 19_000 * 3 && format!("{:?}", a.corners) == format!("{:?}", b.corners));
        assert_eq!(ply(d.as_bytes()).unwrap().corners.len(), a.corners.len());
    }
}
