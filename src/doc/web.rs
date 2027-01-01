//! Pages of the web, as they are in books and mails.

use super::xml::{Node, read_from};
use super::*;
use std::io::{Cursor, Read};

struct Maker<'a> {
    out: Vec<Block>,
    runs: Runs,
    picture: &'a dyn Fn(&str) -> Option<Vec<u8>>,
    depth: u8,
    mark: String,
    quote: bool,
}

impl Maker<'_> {
    fn end(&mut self) {
        if self.runs.is_empty() {
            self.runs.0.clear();
            return;
        }
        let r = self.runs.take();
        let mark = std::mem::take(&mut self.mark);
        self.out.push(if self.quote { Block::Quote(r) } else { Block::Text(self.depth, mark, r) });
    }

    fn walk(&mut self, n: &Node, style: Style, link: Option<&str>) {
        for k in &n.kids {
            self.one(k, style, link);
        }
    }

    fn one(&mut self, k: &Node, style: Style, link: Option<&str>) {
        if k.name.is_empty() {
            let mut t = String::with_capacity(k.text.len());
            let mut gap = self.runs.0.last().is_none_or(|r| r.text.ends_with([' ', '\n']));
            for c in k.text.chars() {
                let space = c.is_ascii_whitespace();
                if !space {
                    t.push(c);
                } else if !gap {
                    t.push(' ');
                }
                gap = space;
            }
            return self.runs.add(&t, style, link);
        }
        let mut s = style;
        // What the page itself hides.
        let hides = |s: &str| s.contains("display:none") || s.contains("display: none");
        if k.attr("hidden").is_some() || k.attr("style").is_some_and(hides) {
            return;
        }
        match &*k.name {
            "b" | "strong" => s.bold = true,
            "i" | "em" | "cite" => s.italic = true,
            "u" | "ins" => s.under = true,
            "s" | "del" | "strike" => s.strike = true,
            "code" | "kbd" | "tt" | "samp" => s.code = true,
            "br" => return self.runs.add("\n", style, link),
            "a" => return self.walk(k, style, k.attr("href").or(link)),
            "hr" => {
                self.end();
                return self.out.push(Block::Line);
            }
            "img" | "image" => {
                if let Some(d) = k.attr("src").or(k.attr("href")).or(k.attr("recindex")).and_then(self.picture) {
                    self.end();
                    self.out.push(Block::Picture(d));
                }
                return;
            }
            "head" | "script" | "style" | "template" | "noscript" | "button" | "select" | "textarea" | "iframe"
            | "object" | "video" | "audio" | "canvas" => return,
            // The cover of a book is often a picture in a drawing.
            "svg" => {
                let mut all = vec![];
                k.all("image", &mut all);
                return all.into_iter().for_each(|i| self.one(i, style, link));
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.end();
                self.walk(k, style, link);
                if !self.runs.is_empty() {
                    let r = self.runs.take();
                    self.out.push(Block::Heading(k.name.as_bytes()[1] - b'0', r));
                }
                return;
            }
            "pre" => {
                self.end();
                return self.out.push(Block::Code(k.words().trim_end().to_string(), String::new()));
            }
            "blockquote" => {
                self.end();
                let was = std::mem::replace(&mut self.quote, true);
                self.walk(k, style, link);
                self.end();
                self.quote = was;
                return;
            }
            "ul" | "ol" => {
                self.end();
                self.depth += 1;
                let mut n = k.attr("start").and_then(|s| s.parse().ok()).unwrap_or(1);
                for li in &k.kids {
                    if li.name == "li" {
                        self.mark = if k.name == "ol" { format!("{n}.") } else { "\u{2022}".into() };
                        n += 1;
                    }
                    self.one(li, style, link);
                    self.end();
                    // An empty one must not give its mark to what comes next.
                    self.mark.clear();
                }
                self.depth -= 1;
                return;
            }
            // Mails use tables to put things side by side. Those are read one after another.
            "table" if !layout_only(k) => {
                self.end();
                let mut rows = vec![];
                let mut all = vec![];
                k.all("tr", &mut all);
                for r in all {
                    let mut row = vec![];
                    for c in r.kids.iter().filter(|c| c.name == "td" || c.name == "th") {
                        let mut m = Maker {
                            out: vec![],
                            runs: Runs::default(),
                            picture: self.picture,
                            depth: 0,
                            mark: String::new(),
                            quote: false,
                        };
                        m.walk(c, Style { bold: c.name == "th", ..Default::default() }, None);
                        m.end();
                        row.push(
                            m.out
                                .into_iter()
                                .flat_map(|b| if let Block::Text(_, _, r) = b { r } else { vec![] })
                                .collect(),
                        );
                    }
                    if !row.is_empty() {
                        rows.push(row);
                    }
                }
                return self.out.push(Block::Table(rows));
            }
            "p" | "div" | "section" | "article" | "li" | "tr" | "td" | "header" | "footer" | "figure"
            | "figcaption" | "dt" | "dd" | "dl" | "center" | "table" | "main" | "aside" | "nav" | "form"
            | "fieldset" | "legend" | "details" | "summary" | "address" | "body" | "html" => {
                self.end();
                self.walk(k, style, link);
                return self.end();
            }
            _ => {}
        }
        self.walk(k, s, link);
    }
}

fn layout_only(t: &Node) -> bool {
    let mut inner = vec![];
    for n in ["table", "img", "p", "div"] {
        t.all(n, &mut inner);
    }
    !inner.is_empty()
}

pub fn blocks(page: &str, picture: &dyn Fn(&str) -> Option<Vec<u8>>) -> Vec<Block> {
    let n = read_from(page, true);
    let mut m = Maker { out: vec![], runs: Runs::default(), picture, depth: 0, mark: String::new(), quote: false };
    m.walk(&n, Style::default(), None);
    m.end();
    m.out
}

/// "a/b/../c" becomes "a/c".
pub fn tidy(path: &str) -> String {
    let mut out: Vec<&str> = vec![];
    for p in path.split('/') {
        match p {
            "." | "" => {}
            ".." => drop(out.pop()),
            p => out.push(p),
        }
    }
    out.join("/")
}

pub fn unpercent(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| s.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub type Zip<'a> = std::cell::RefCell<zip::ZipArchive<Cursor<&'a [u8]>>>;

/// No file in a document is larger than this. A small archive can hold an endless one.
const MOST: u64 = 300 << 20;

pub fn open(data: &[u8]) -> Option<Zip<'_>> {
    Some(std::cell::RefCell::new(zip::ZipArchive::new(Cursor::new(data)).ok()?))
}

pub fn part(z: &Zip, name: &str) -> Option<Vec<u8>> {
    let mut z = z.borrow_mut();
    let f = z.by_name(name).ok()?;
    // What it says about its size is believed only so far.
    let mut out = Vec::with_capacity(f.size().min(32 << 20) as usize);
    f.take(MOST).read_to_end(&mut out).ok()?;
    Some(out)
}

/// A picture, as long as there is room. Its size is asked first, so that nothing large is unpacked in vain.
pub fn picture(z: &Zip, name: &str, room: &Room) -> Option<Vec<u8>> {
    let mut z = z.borrow_mut();
    let f = z.by_name(name).ok()?;
    if f.size() > room.left() {
        return None;
    }
    let mut out = vec![];
    f.take(MOST.min(room.left())).read_to_end(&mut out).ok()?;
    room.take(out.len() as u64)?;
    Some(out)
}

pub fn text(z: &Zip, name: &str) -> Option<String> {
    Some(crate::views::text::read_words(part(z, name)?))
}

pub fn epub(data: &[u8]) -> Option<Vec<Block>> {
    let z = open(data)?;
    let start = text(&z, "META-INF/container.xml")?;
    let start = read_from(&start, false);
    let book = start.find("rootfile")?.attr("full-path")?.to_string();
    let base = book.rsplit_once('/').map_or("", |b| b.0).to_string();
    let book = text(&z, &book)?;
    let book = read_from(&book, false);
    let mut items = vec![];
    book.all("item", &mut items);
    let mut order = vec![];
    book.all("itemref", &mut order);
    let mut out = vec![];
    let room = Room::default();
    for r in order {
        let Some(href) = items.iter().find(|i| i.attr("id") == r.attr("idref")).and_then(|i| i.attr("href")) else {
            continue;
        };
        let name = tidy(&format!("{base}/{}", unpercent(href)));
        let folder = name.rsplit_once('/').map_or("", |b| b.0).to_string();
        let Some(page) = text(&z, &name) else { continue };
        let picture = |src: &str| picture(&z, &tidy(&format!("{folder}/{}", unpercent(src))), &room);
        if !out.is_empty() {
            out.push(Block::Line);
        }
        out.extend(blocks(&page, &picture));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page() {
        let b = blocks(
            "<h1>A</h1><p>one <b>two</b>\n three<ul><li>x<li>y</ul><table><tr><th>1<td>2</table><pre>a\n b</pre>",
            &|_| None,
        );
        assert_eq!(b.len(), 6, "{b:?}");
        assert!(matches!(&b[0], Block::Heading(1, r) if plain(r) == "A"));
        assert!(matches!(&b[1], Block::Text(0, _, r) if plain(r) == "one two three"));
        assert!(matches!(&b[2], Block::Text(1, m, _) if m == "\u{2022}"));
        assert!(matches!(&b[4], Block::Table(t) if t[0].len() == 2));
        assert!(matches!(&b[5], Block::Code(c, _) if c == "a\n b"));
    }

    #[test]
    fn paths() {
        assert_eq!(tidy("a/b/../c.png"), "a/c.png");
        assert_eq!(tidy("../../x"), "x");
        assert_eq!(unpercent("a%20b%"), "a b%");
    }
}
