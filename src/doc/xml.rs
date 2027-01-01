//! Reads tags. It takes XML as it should be and web pages as they are, and never gives up in the middle.

use std::borrow::Cow;

/// Its words are those of the file itself, and only what has to be changed is copied.
#[derive(Debug, Default, PartialEq)]
pub struct Node<'a> {
    /// Without what stands before a colon. Empty for a piece of text.
    pub name: Cow<'a, str>,
    pub text: Cow<'a, str>,
    pub attrs: Vec<(Cow<'a, str>, Cow<'a, str>)>,
    pub kids: Vec<Node<'a>>,
}

const VOID: &[&str] = &["br", "img", "hr", "meta", "link", "input", "col", "area", "base", "wbr", "source"];

impl<'n> Node<'n> {
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|a| a.0 == name).map(|a| &*a.1)
    }

    pub fn kid(&self, name: &str) -> Option<&Node<'n>> {
        self.kids.iter().find(|k| k.name == name)
    }

    /// The first with this name, however deep.
    pub fn find(&self, name: &str) -> Option<&Node<'n>> {
        self.kids.iter().find_map(|k| if k.name == name { Some(k) } else { k.find(name) })
    }

    pub fn all<'a>(&'a self, name: &str, out: &mut Vec<&'a Node<'n>>) {
        for k in &self.kids {
            if k.name == name {
                out.push(k);
            }
            k.all(name, out);
        }
    }

    /// Those with this name that are not inside another one of them.
    pub fn outer<'a>(&'a self, name: &str, out: &mut Vec<&'a Node<'n>>) {
        for k in &self.kids {
            if k.name == name { out.push(k) } else { k.outer(name, out) }
        }
    }

    pub fn words(&self) -> String {
        let mut out = String::new();
        self.words_to(&mut out);
        out
    }

    fn words_to(&self, out: &mut String) {
        *out += &self.text;
        self.kids.iter().for_each(|k| k.words_to(out));
    }

    fn add(&mut self, n: Node<'n>) {
        // Most have only one, and by itself the list would begin with room for four.
        if self.kids.capacity() == 0 {
            self.kids.reserve_exact(1);
        }
        self.kids.push(n);
    }
}

fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

/// `web` is for pages of the web: the names are small, and some tags have no end.
/// What comes out needs `s` as long as it lives.
pub fn read_from(s: &str, web: bool) -> Node<'_> {
    parse(s, web, |w| w)
}

/// The same with words of its own.
pub fn read(s: &str, web: bool) -> Node<'static> {
    parse(s, web, |w| Cow::Owned(w.into_owned()))
}

fn parse<'a, 'n>(s: &'a str, web: bool, keep: impl Fn(Cow<'a, str>) -> Cow<'n, str>) -> Node<'n> {
    let mut open: Vec<Node> = vec![Node::default()];
    let mut at = 0;
    let b = s.as_bytes();
    let close = |open: &mut Vec<Node<'n>>| {
        if open.len() > 1 {
            let n = open.pop().unwrap();
            open.last_mut().unwrap().add(n);
        }
    };
    let mut alone_quotes = vec![];
    while at < b.len() {
        let next = memchr::memchr(b'<', &b[at..]).map_or(b.len(), |i| at + i);
        if next > at {
            let text = keep(unescaped(&s[at..next]));
            open.last_mut().unwrap().add(Node { text, ..Default::default() });
        }
        if next >= b.len() {
            break;
        }
        let rest = &s[next..];
        let to = |end: &str| rest.find(end).map_or(b.len(), |i| next + i + end.len());
        if rest.starts_with("<!--") {
            at = to("-->");
            continue;
        }
        if rest.starts_with("<![CDATA[") {
            at = to("]]>");
            let text = keep(s[next + 9..at].trim_end_matches("]]>").into());
            open.last_mut().unwrap().add(Node { text, ..Default::default() });
            continue;
        }
        if rest.starts_with("<!") || rest.starts_with("<?") {
            at = to(">");
            continue;
        }
        let after = b.get(next + 1).copied().unwrap_or(0);
        if !(after == b'/' || after.is_ascii_alphabetic() || after == b'_') {
            open.last_mut().unwrap().add(Node { text: "<".into(), ..Default::default() });
            at = next + 1;
            continue;
        }
        // The end of the tag is the first > that is not inside a text.
        let (mut i, mut quote, mut before, mut first) = (next + 1, 0u8, 0u8, None);
        while i < b.len() {
            match b[i] {
                c if quote != 0 && c == quote => quote = 0,
                b'>' if quote != 0 => first = first.or(Some(i)),
                _ if quote != 0 => {}
                // Only a value is in quotes. Anywhere else it is a slip, and has no end.
                c @ (b'"' | b'\'') if before == b'=' && !alone_quotes.contains(&c) => (quote, first) = (c, None),
                b'>' => break,
                _ => {}
            }
            if !b[i].is_ascii_whitespace() {
                before = b[i];
            }
            i += 1;
        }
        if quote != 0 {
            // There is no second one in all that follows, so nobody has to look for it again.
            alone_quotes.push(quote);
            i = first.unwrap_or(i);
        }
        let tag = &s[next + 1..i.min(b.len())];
        at = (i + 1).min(b.len());
        if let Some(name) = tag.strip_prefix('/') {
            let name = local(name.trim());
            let is = |n: &Node<'n>| if web { n.name.eq_ignore_ascii_case(name) } else { n.name == name };
            if let Some(i) = open.iter().skip(1).rposition(is) {
                while open.len() > i + 1 {
                    close(&mut open);
                }
            }
            continue;
        }
        let alone = tag.ends_with('/');
        let tag = tag.trim_end_matches('/');
        let cut = tag.find(|c: char| c.is_ascii_whitespace()).unwrap_or(tag.len());
        let mut name = Cow::Borrowed(local(&tag[..cut]));
        if web {
            small(&mut name);
            // A paragraph ends where the next one begins.
            let ends: &[&str] = match &*name {
                "p" | "div" | "ul" | "ol" | "table" | "h1" | "h2" | "h3" | "h4" | "pre" | "blockquote" => {
                    &["p", "head"]
                }
                "body" => &["head"],
                "li" => &["li", "p"],
                "tr" => &["td", "th", "tr"],
                "td" | "th" => &["td", "th"],
                _ => &[],
            };
            while ends.contains(&&*open.last().unwrap().name) {
                close(&mut open);
            }
        }
        let attrs = attrs(&tag[cut..]).into_iter().map(|(mut name, value)| {
            if web {
                small(&mut name);
            }
            (keep(name), keep(value))
        });
        let node = Node { name: keep(name), attrs: attrs.collect(), ..Default::default() };
        let void = web && VOID.contains(&&*node.name);
        if web && matches!(&*node.name, "script" | "style" | "title") {
            let end = format!("</{}", node.name);
            let is = |i: &usize| b.get(*i..*i + end.len()).is_some_and(|t| t.eq_ignore_ascii_case(end.as_bytes()));
            at = memchr::memchr_iter(b'<', &b[at..]).map(|i| at + i).find(is).unwrap_or(b.len());
            continue;
        }
        // Deeper than any person nests. Without an end it would use up the memory for calls.
        if alone || void || open.len() > 400 {
            open.last_mut().unwrap().add(node);
        } else {
            open.push(node);
        }
    }
    while open.len() > 1 {
        close(&mut open);
    }
    open.pop().unwrap()
}

fn small(name: &mut Cow<str>) {
    if name.bytes().any(|b| b.is_ascii_uppercase()) {
        name.to_mut().make_ascii_lowercase();
    }
}

fn attrs(s: &str) -> Vec<(Cow<'_, str>, Cow<'_, str>)> {
    let mut out = vec![];
    let mut rest = s.trim_start();
    while !rest.is_empty() {
        let n = rest.find(|c: char| c == '=' || c.is_ascii_whitespace()).unwrap_or(rest.len());
        let name = Cow::Borrowed(local(&rest[..n]));
        rest = rest[n..].trim_start();
        let mut value = Cow::Borrowed("");
        if let Some(r) = rest.strip_prefix('=') {
            let r = r.trim_start();
            let q = r.chars().next().unwrap_or(' ');
            if q == '"' || q == '\'' {
                let end = r[1..].find(q).map_or(r.len(), |i| i + 1);
                value = unescaped(&r[1..end]);
                rest = r.get(end + 1..).unwrap_or("").trim_start();
            } else {
                let end = r.find(|c: char| c.is_ascii_whitespace()).unwrap_or(r.len());
                value = unescaped(&r[..end]);
                rest = r[end..].trim_start();
            }
        }
        if n == 0 && value.is_empty() {
            break;
        }
        out.push((name, value));
    }
    out
}

fn unescaped(s: &str) -> Cow<'_, str> {
    if !s.contains('&') {
        return Cow::Borrowed(s);
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out += &rest[..i];
        rest = &rest[i..];
        let end = rest.as_bytes()[1..].iter().take(12).position(|c| *c == b';').map(|e| e + 1);
        let c = end.and_then(|e| {
            let name = &rest[1..e];
            if let Some(n) = name.strip_prefix('#') {
                let hex = n.strip_prefix(['x', 'X']);
                let v = hex.map_or_else(|| n.parse().ok(), |h| u32::from_str_radix(h, 16).ok())?;
                return char::from_u32(v);
            }
            NAMES.iter().find(|x| x.0 == name).map(|x| x.1)
        });
        match (c, end) {
            (Some(c), Some(e)) => {
                out.push(c);
                rest = &rest[e + 1..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    Cow::Owned(out + rest)
}

const NAMES: &[(&str, char)] = &[
    ("amp", '&'),
    ("lt", '<'),
    ("gt", '>'),
    ("quot", '"'),
    ("apos", '\''),
    ("nbsp", '\u{a0}'),
    ("copy", '©'),
    ("reg", '®'),
    ("trade", '™'),
    ("mdash", '—'),
    ("ndash", '–'),
    ("hellip", '…'),
    ("lsquo", '‘'),
    ("rsquo", '’'),
    ("ldquo", '“'),
    ("rdquo", '”'),
    ("laquo", '«'),
    ("raquo", '»'),
    ("bull", '•'),
    ("middot", '·'),
    ("deg", '°'),
    ("times", '×'),
    ("euro", '€'),
    ("pound", '£'),
    ("sect", '§'),
    ("para", '¶'),
    ("auml", 'ä'),
    ("ouml", 'ö'),
    ("uuml", 'ü'),
    ("Auml", 'Ä'),
    ("Ouml", 'Ö'),
    ("Uuml", 'Ü'),
    ("szlig", 'ß'),
    ("eacute", 'é'),
    ("egrave", 'è'),
    ("ecirc", 'ê'),
    ("agrave", 'à'),
    ("aacute", 'á'),
    ("acirc", 'â'),
    ("ccedil", 'ç'),
    ("iacute", 'í'),
    ("oacute", 'ó'),
    ("uacute", 'ú'),
    ("ntilde", 'ñ'),
    ("larr", '←'),
    ("rarr", '→'),
    ("uarr", '↑'),
    ("darr", '↓'),
    ("shy", '\u{ad}'),
    ("zwnj", '\u{200c}'),
    ("frac12", '½'),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_xml() {
        let n = read("<?xml version='1.0'?><w:a x:b=\"1 &amp; 2\"><c/>t&#101;xt<![CDATA[<&]]></w:a>", false);
        let a = n.kid("a").unwrap();
        assert_eq!(a.attr("b"), Some("1 & 2"));
        assert_eq!(a.words(), "text<&");
    }

    #[test]
    fn reads_the_web_as_it_is() {
        let n = read("<P>one<br>two<p class=x>three<ul><li>a<li>b</ul>1 < 2 & 3</span>", true);
        assert_eq!(n.kids.iter().filter(|k| k.name == "p").count(), 2);
        assert_eq!(n.kid("ul").unwrap().kids.len(), 2);
        assert!(n.words().contains("1 < 2 & 3"));
    }

    #[test]
    fn a_tag_does_not_end_inside_quotes() {
        let n = read("<a title=\"Next > it's\" href='x>y'>go</a><p class=\"[&>svg]\">z</p>", true);
        let a = n.kid("a").unwrap();
        assert_eq!((a.attr("title"), a.attr("href"), a.words().as_str()), (Some("Next > it's"), Some("x>y"), "go"));
        assert_eq!(n.kid("p").unwrap().words(), "z");
        // A slip of the pen does not take the rest of the page with it.
        let n = read("<p class=\"a>one</p><p title=it's>two</p><p '>three</p>", true);
        let all: Vec<_> = n.kids.iter().map(|k| k.words()).collect();
        assert_eq!(all, ["one", "two", "three"]);
    }

    #[test]
    fn never_stops() {
        for s in [
            "<",
            "<a",
            "<a b",
            "<a b=",
            "<a b='",
            "</",
            "<!--",
            "<![CDATA[",
            "&",
            "&#;",
            "&#xffffffff;",
            "<a =>",
            "é<é>",
            "<a/",
            "<script>x",
        ] {
            read(s, true);
            read(s, false);
        }
        read(&"<b>".repeat(100_000), false);
    }
}
