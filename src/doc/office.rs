//! Word, PowerPoint, and the files of LibreOffice: what is written in them, with their pictures and tables.

use super::web::{open, picture, text, tidy};
use super::xml::{Node, read_from};
use super::*;
use std::collections::HashMap;

type Links = HashMap<String, String>;

/// Which name belongs to which file in the archive.
fn links(z: &web::Zip, of: &str) -> Links {
    let (folder, name) = of.rsplit_once('/').unwrap_or(("", of));
    let Some(s) = text(z, &format!("{folder}/_rels/{name}.rels")) else { return Links::new() };
    let mut all = vec![];
    let n = read_from(&s, false);
    n.all("Relationship", &mut all);
    all.iter()
        .filter_map(|r| {
            let to = r.attr("Target")?;
            let out = r.attr("TargetMode") == Some("External");
            let to = if out {
                to.to_string()
            } else if to.starts_with('/') {
                tidy(to)
            } else {
                tidy(&format!("{folder}/{to}"))
            };
            Some((r.attr("Id")?.to_string(), to))
        })
        .collect()
}

struct Word<'a> {
    z: &'a web::Zip<'a>,
    room: Room,
    links: Links,
    /// The level of a heading for each style.
    headings: HashMap<String, u8>,
    /// For each list and depth: is it a list with numbers?
    numbers: HashMap<(String, String), bool>,
    counts: HashMap<(String, u8), u32>,
    out: Vec<Block>,
}

fn on(n: &Node, name: &str) -> bool {
    n.kid(name).is_some_and(|k| !matches!(k.attr("val"), Some("0" | "false" | "none")))
}

impl Word<'_> {
    fn runs(&mut self, n: &Node, runs: &mut Runs, link: Option<&str>) {
        for k in &n.kids {
            match &*k.name {
                "r" => {
                    let mut s = Style::default();
                    if let Some(p) = k.kid("rPr") {
                        if on(p, "vanish") {
                            continue;
                        }
                        s = Style {
                            bold: on(p, "b"),
                            italic: on(p, "i"),
                            strike: on(p, "strike"),
                            under: on(p, "u"),
                            code: false,
                        };
                    }
                    for t in &k.kids {
                        match &*t.name {
                            "t" => runs.add(&t.words(), s, link),
                            "tab" => runs.add("\t", s, link),
                            "br" | "cr" => runs.add("\n", s, link),
                            "noBreakHyphen" => runs.add("-", s, link),
                            "drawing" | "pict" | "object" => self.picture(t, runs),
                            "AlternateContent" => {
                                if let Some(c) = t.kid("Choice").or(t.kid("Fallback")) {
                                    self.picture(c, runs);
                                }
                            }
                            _ => {}
                        }
                    }
                }
                "hyperlink" => {
                    let to = k.attr("id").and_then(|i| self.links.get(i)).cloned();
                    self.runs(k, runs, to.as_deref().or(link));
                }
                "ins" | "smartTag" | "sdt" | "sdtContent" | "fldSimple" => self.runs(k, runs, link),
                _ => {}
            }
        }
    }

    fn picture(&mut self, n: &Node, runs: &mut Runs) {
        let to = n.find("blip").and_then(|b| b.attr("embed")).or(n.find("imagedata").and_then(|b| b.attr("id")));
        if let Some(d) = to.and_then(|t| self.links.get(t)).and_then(|p| picture(self.z, p, &self.room)) {
            self.end(runs, None);
            self.out.push(Block::Picture(d));
        }
        // Words in a box
        let mut boxes = vec![];
        n.outer("txbxContent", &mut boxes);
        for b in boxes {
            self.body(b);
        }
    }

    fn end(&mut self, runs: &mut Runs, props: Option<&Node>) {
        if runs.is_empty() {
            runs.0.clear();
            return;
        }
        let r = runs.take();
        let style = props.and_then(|p| p.kid("pStyle")).and_then(|s| s.attr("val")).unwrap_or("");
        let outline =
            props.and_then(|p| p.kid("outlineLvl")).and_then(|l| l.attr("val")).and_then(|v| v.parse::<u8>().ok());
        if let Some(l) = self.headings.get(style).copied().or(outline.filter(|l| *l < 9).map(|l| l + 1)) {
            return self.out.push(Block::Heading(l.min(4), r));
        }
        let list = props.and_then(|p| p.kid("numPr"));
        if let Some(l) = list {
            let val = |n: &str| l.kid(n).and_then(|k| k.attr("val")).unwrap_or("0").to_string();
            let (id, level) = (val("numId"), val("ilvl"));
            if id != "0" {
                let deep = level.parse::<u8>().unwrap_or(0).min(8);
                let mark = if self.numbers.get(&(id.clone(), level)).copied().unwrap_or(false) {
                    self.counts.retain(|k, _| k.0 != id || k.1 <= deep);
                    let n = self.counts.entry((id, deep)).or_insert(0);
                    *n += 1;
                    format!("{n}.")
                } else {
                    "\u{2022}".into()
                };
                return self.out.push(Block::Text(deep + 1, mark, r));
            }
        }
        if style.to_lowercase().contains("quote") {
            return self.out.push(Block::Quote(r));
        }
        let mark = if style.starts_with("ListNumber") {
            let n = self.counts.entry(("style".into(), 0)).or_insert(0);
            *n += 1;
            format!("{n}.")
        } else {
            self.counts.remove(&("style".into(), 0));
            if style.starts_with("List") { "\u{2022}".into() } else { String::new() }
        };
        self.out.push(Block::Text(!mark.is_empty() as u8, mark, r));
    }

    fn body(&mut self, n: &Node) {
        for k in &n.kids {
            match &*k.name {
                "p" => {
                    let mut runs = Runs::default();
                    self.runs(k, &mut runs, None);
                    self.end(&mut runs, k.kid("pPr"));
                }
                "tbl" => {
                    let mut rows = vec![];
                    for r in k.kids.iter().filter(|r| r.name == "tr") {
                        let mut row = vec![];
                        for c in r.kids.iter().filter(|c| c.name == "tc") {
                            let before = self.out.len();
                            self.body(c);
                            row.push(joined(self.out.drain(before..)));
                        }
                        rows.push(row);
                    }
                    self.out.push(Block::Table(rows));
                }
                "sdt" | "sdtContent" | "ins" | "body" => self.body(k),
                _ => {}
            }
        }
    }
}

/// Several paragraphs in one cell.
fn joined(blocks: impl Iterator<Item = Block>) -> Vec<Run> {
    let mut out: Vec<Run> = vec![];
    for b in blocks {
        if let Block::Text(_, _, r) | Block::Heading(_, r) | Block::Quote(r) = b {
            if let Some(l) = out.last_mut() {
                l.text.push('\n');
            }
            out.extend(r);
        }
    }
    out
}

pub fn docx(data: &[u8]) -> Option<Vec<Block>> {
    let z = open(data)?;
    let main = "word/document.xml";
    let doc = text(&z, main)?;
    let doc = read_from(&doc, false);
    let mut headings = HashMap::new();
    if let Some(s) = text(&z, "word/styles.xml") {
        let s = read_from(&s, false);
        let mut all = vec![];
        s.all("style", &mut all);
        for s in all {
            let name = s.kid("name").and_then(|n| n.attr("val")).unwrap_or("").to_lowercase();
            let level = if name == "title" {
                Some(1)
            } else {
                name.strip_prefix("heading ").and_then(|n| n.parse::<u8>().ok())
            };
            if let (Some(l), Some(id)) = (level, s.attr("styleId")) {
                headings.insert(id.to_string(), l);
            }
        }
    }
    let mut numbers = HashMap::new();
    if let Some(s) = text(&z, "word/numbering.xml") {
        let s = read_from(&s, false);
        let (mut forms, mut lists) = (vec![], vec![]);
        s.all("abstractNum", &mut forms);
        s.all("num", &mut lists);
        for l in lists {
            let of = l.kid("abstractNumId").and_then(|a| a.attr("val"));
            let Some(f) = forms.iter().find(|f| f.attr("abstractNumId") == of) else { continue };
            for v in f.kids.iter().filter(|k| k.name == "lvl") {
                let kind = v.kid("numFmt").and_then(|n| n.attr("val")).unwrap_or("bullet");
                let key = (l.attr("numId").unwrap_or("").to_string(), v.attr("ilvl").unwrap_or("0").to_string());
                numbers.insert(key, !matches!(kind, "bullet" | "none"));
            }
        }
    }
    let mut w = Word {
        links: links(&z, main),
        z: &z,
        room: Room::default(),
        headings,
        numbers,
        counts: HashMap::new(),
        out: vec![],
    };
    w.body(doc.kid("document")?);
    Some(w.out)
}

pub fn pptx(data: &[u8]) -> Option<Vec<Block>> {
    let z = open(data)?;
    let main = "ppt/presentation.xml";
    let show = text(&z, main)?;
    let show = read_from(&show, false);
    let to = links(&z, main);
    let mut ids = vec![];
    show.all("sldId", &mut ids);
    let mut out = vec![];
    let room = Room::default();
    for (i, id) in ids.iter().enumerate() {
        // Two attributes are called id. The one with letters leads to the file.
        let Some(name) = id.attrs.iter().filter(|a| a.0 == "id").find_map(|a| to.get(&*a.1)) else { continue };
        let Some(s) = text(&z, name) else { continue };
        let (slide, to) = (read_from(&s, false), links(&z, name));
        if i > 0 {
            out.push(Block::Line);
        }
        let label = Run { text: format!("Slide {}", i + 1), ..Default::default() };
        out.push(Block::Heading(4, vec![label]));
        let mut w = Slide { z: &z, room: &room, links: to, out: vec![] };
        w.shapes(&slide);
        out.extend(w.out);
    }
    Some(out)
}

struct Slide<'a> {
    z: &'a web::Zip<'a>,
    room: &'a Room,
    links: Links,
    out: Vec<Block>,
}

impl Slide<'_> {
    fn shapes(&mut self, n: &Node) {
        for k in &n.kids {
            match &*k.name {
                "sp" => {
                    let kind = k.find("ph").and_then(|p| p.attr("type")).unwrap_or("");
                    if matches!(kind, "sldNum" | "dt" | "ftr") {
                        continue;
                    }
                    if let Some(b) = k.kid("txBody") {
                        self.words(b, kind.to_lowercase().contains("title"), kind == "body" || k.find("ph").is_some());
                    }
                }
                "pic" => {
                    let to = k.find("blip").and_then(|b| b.attr("embed")).and_then(|e| self.links.get(e));
                    if let Some(d) = to.and_then(|p| picture(self.z, p, self.room)) {
                        self.out.push(Block::Picture(d));
                    }
                }
                "tbl" => {
                    let mut rows = vec![];
                    for r in k.kids.iter().filter(|r| r.name == "tr") {
                        let mut row = vec![];
                        for c in r.kids.iter().filter(|c| c.name == "tc") {
                            let before = self.out.len();
                            if let Some(b) = c.kid("txBody") {
                                self.words(b, false, false);
                            }
                            row.push(joined(self.out.drain(before..)));
                        }
                        rows.push(row);
                    }
                    self.out.push(Block::Table(rows));
                }
                "Fallback" => {}
                _ => self.shapes(k),
            }
        }
    }

    fn words(&mut self, b: &Node, title: bool, list: bool) {
        for p in b.kids.iter().filter(|p| p.name == "p") {
            let mut runs = Runs::default();
            for r in &p.kids {
                match &*r.name {
                    "r" | "fld" => {
                        let props = r.kid("rPr");
                        let is = |n: &str| props.and_then(|p| p.attr(n)).is_some_and(|v| v == "1" || v == "true");
                        let link = props
                            .and_then(|p| p.kid("hlinkClick"))
                            .and_then(|h| h.attr("id"))
                            .and_then(|i| self.links.get(i));
                        let s = Style { bold: is("b"), italic: is("i"), ..Default::default() };
                        runs.add(&r.kid("t").map(|t| t.words()).unwrap_or_default(), s, link.map(|l| l.as_str()));
                    }
                    "br" => runs.add("\n", Style::default(), None),
                    _ => {}
                }
            }
            if runs.is_empty() {
                continue;
            }
            let props = p.kid("pPr");
            let deep = props.and_then(|p| p.attr("lvl")).and_then(|l| l.parse::<u8>().ok()).unwrap_or(0);
            let none = props.is_some_and(|p| p.kid("buNone").is_some());
            self.out.push(if title {
                Block::Heading(2, runs.take())
            } else if list && !none {
                Block::Text(deep + 1, "\u{2022}".into(), runs.take())
            } else {
                Block::Text(deep, String::new(), runs.take())
            });
        }
    }
}

struct Open<'a> {
    z: &'a web::Zip<'a>,
    room: Room,
    styles: HashMap<String, Style>,
    out: Vec<Block>,
}

impl Open<'_> {
    fn runs(&mut self, n: &Node, runs: &mut Runs, s: Style, link: Option<&str>) {
        for k in &n.kids {
            match &*k.name {
                "" => runs.add(&k.text, s, link),
                "span" => {
                    let s = k.attr("style-name").and_then(|n| self.styles.get(n)).copied().unwrap_or(s);
                    self.runs(k, runs, s, link);
                }
                "a" => self.runs(k, runs, s, k.attr("href").or(link)),
                "s" => runs.add(&" ".repeat(k.attr("c").and_then(|c| c.parse().ok()).unwrap_or(1).min(100)), s, link),
                "tab" => runs.add("\t", s, link),
                "line-break" => runs.add("\n", s, link),
                "frame" => self.frame(k),
                "note" | "annotation" => {}
                _ => self.runs(k, runs, s, link),
            }
        }
    }

    fn frame(&mut self, k: &Node) {
        if let Some(d) = k.kid("image").and_then(|i| i.attr("href")).and_then(|h| picture(self.z, &tidy(h), &self.room))
        {
            self.out.push(Block::Picture(d));
        }
        if let Some(b) = k.kid("text-box") {
            self.body(b, 0);
        }
        if let Some(t) = k.kid("table") {
            self.table(t);
        }
    }

    fn table(&mut self, t: &Node) {
        let (mut rows, mut all) = (vec![], vec![]);
        t.outer("table-row", &mut all);
        for r in all {
            let mut row = vec![];
            for c in r.kids.iter().filter(|c| c.name == "table-cell") {
                let before = self.out.len();
                self.body(c, 0);
                row.push(joined(self.out.drain(before..)));
            }
            rows.push(row);
        }
        self.out.push(Block::Table(rows));
    }

    fn body(&mut self, n: &Node, depth: u8) {
        for k in &n.kids {
            match &*k.name {
                "h" | "p" => {
                    let mut runs = Runs::default();
                    let at = self.out.len();
                    self.runs(k, &mut runs, Style::default(), None);
                    if runs.is_empty() {
                        continue;
                    }
                    let level = k.attr("outline-level").and_then(|l| l.parse::<u8>().ok()).unwrap_or(1).clamp(1, 4);
                    let mark = if depth > 0 { "\u{2022}" } else { "" };
                    let b = if k.name == "h" {
                        Block::Heading(level, runs.take())
                    } else {
                        Block::Text(depth, mark.into(), runs.take())
                    };
                    self.out.insert(at, b);
                }
                "list" => {
                    for i in k.kids.iter().filter(|i| i.name == "list-item") {
                        self.body(i, depth + 1);
                    }
                }
                "table" => self.table(k),
                "page" => {
                    if !self.out.is_empty() {
                        self.out.push(Block::Line);
                    }
                    self.body(k, 0);
                }
                "frame" => self.frame(k),
                "notes" | "tracked-changes" | "forms" | "sequence-decls" => {}
                _ => self.body(k, depth),
            }
        }
    }
}

pub fn open_document(data: &[u8]) -> Option<Vec<Block>> {
    let z = open(data)?;
    let doc = text(&z, "content.xml")?;
    let doc = read_from(&doc, false);
    let mut all = vec![];
    doc.all("style", &mut all);
    let styles = all
        .iter()
        .filter_map(|s| {
            let p = s.kid("text-properties")?;
            let style = Style {
                bold: p.attr("font-weight") == Some("bold"),
                italic: p.attr("font-style") == Some("italic"),
                under: p.attr("text-underline-style").is_some_and(|u| u != "none"),
                strike: p.attr("text-line-through-style").is_some_and(|u| u != "none"),
                code: false,
            };
            Some((s.attr("name")?.to_string(), style))
        })
        .collect();
    let mut o = Open { z: &z, room: Room::default(), styles, out: vec![] };
    o.body(doc.find("body")?, 0);
    Some(o.out)
}
