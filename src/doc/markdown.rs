//! Markdown, and notebooks, which are made of it.

use super::*;
use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use std::path::Path;

pub fn read(s: &str, folder: Option<&Path>) -> Vec<Block> {
    let folder = folder.map(|f| f.to_owned());
    let picture = move |src: &str| {
        // Only what lies on this PC. Nothing is ever fetched, so nobody learns that you read it.
        if src.contains("://") || src.starts_with("data:") {
            return None;
        }
        let p = folder.as_ref()?.join(super::web::unpercent(src.split(['?', '#']).next()?));
        std::fs::read(p).ok()
    };
    // What stands between three lines at the top is about the file and not a part of it.
    let mut out = vec![];
    let mut s = s;
    if let Some(rest) = s.strip_prefix("---\n").or(s.strip_prefix("---\r\n"))
        && let Some(end) = rest.find("\n---")
    {
        out.push(Block::Code(rest[..end].trim_end().to_string(), "yaml".into()));
        s = rest[end + 4..].trim_start_matches('-');
    }
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS | Options::ENABLE_FOOTNOTES;
    let (mut runs, mut style, mut link) = (Runs::default(), Style::default(), None::<String>);
    let mut lists: Vec<Option<u64>> = vec![];
    let mut mark = String::new();
    let (mut quote, mut code) = (0, None::<(String, String)>);
    let (mut rows, mut row) = (vec![], vec![]);
    let mut html = String::new();
    // The words that stand for a picture are not needed beside it.
    let mut seen = false;
    for e in Parser::new_ext(s, options) {
        if !html.is_empty() && !matches!(e, Event::Html(_) | Event::End(TagEnd::HtmlBlock)) {
            out.extend(web::blocks(&std::mem::take(&mut html), &picture));
        }
        let end = |runs: &mut Runs, mark: &mut String, out: &mut Vec<Block>, depth: usize| {
            if !runs.is_empty() {
                let r = runs.take();
                let mark = std::mem::take(mark);
                out.push(if quote > 0 && depth == 0 { Block::Quote(r) } else { Block::Text(depth as u8, mark, r) });
            }
        };
        match e {
            Event::Start(t) => match t {
                Tag::BlockQuote(_) => quote += 1,
                Tag::CodeBlock(k) => {
                    end(&mut runs, &mut mark, &mut out, lists.len());
                    let name = match k {
                        CodeBlockKind::Fenced(l) => l.split([' ', ',', '{']).next().unwrap_or("").to_string(),
                        _ => String::new(),
                    };
                    code = Some((String::new(), name));
                }
                Tag::List(n) => {
                    end(&mut runs, &mut mark, &mut out, lists.len());
                    lists.push(n);
                }
                Tag::Item => {
                    mark = match lists.last_mut() {
                        Some(Some(n)) => {
                            *n += 1;
                            format!("{}.", *n - 1)
                        }
                        _ => "\u{2022}".into(),
                    }
                }
                Tag::Emphasis => style.italic = true,
                Tag::Strong => style.bold = true,
                Tag::Strikethrough => style.strike = true,
                Tag::Link { dest_url, .. } => link = Some(dest_url.to_string()),
                Tag::Image { dest_url, .. } => {
                    if let Some(d) = picture(&dest_url) {
                        end(&mut runs, &mut mark, &mut out, lists.len());
                        out.push(Block::Picture(d));
                        seen = true;
                    }
                }
                Tag::TableHead => style.bold = true,
                _ => {}
            },
            Event::End(t) => match t {
                TagEnd::Heading(l) => {
                    let n = match l {
                        HeadingLevel::H1 => 1,
                        HeadingLevel::H2 => 2,
                        HeadingLevel::H3 => 3,
                        _ => 4,
                    };
                    if !runs.is_empty() {
                        out.push(Block::Heading(n, runs.take()));
                    }
                }
                TagEnd::BlockQuote(_) => {
                    end(&mut runs, &mut mark, &mut out, lists.len());
                    quote -= 1;
                }
                TagEnd::CodeBlock => {
                    if let Some((c, l)) = code.take() {
                        out.push(Block::Code(c.trim_end().to_string(), l));
                    }
                }
                TagEnd::List(_) => drop(lists.pop()),
                TagEnd::Paragraph | TagEnd::Item => end(&mut runs, &mut mark, &mut out, lists.len()),
                TagEnd::Emphasis => style.italic = false,
                TagEnd::Strong => style.bold = false,
                TagEnd::Strikethrough => style.strike = false,
                TagEnd::Link => link = None,
                TagEnd::Image => seen = false,
                TagEnd::TableCell => row.push(runs.take()),
                TagEnd::TableHead => {
                    style.bold = false;
                    rows.push(std::mem::take(&mut row));
                }
                TagEnd::TableRow => rows.push(std::mem::take(&mut row)),
                TagEnd::Table => {
                    out.push(Block::Table(std::mem::take(&mut rows)));
                }
                _ => {}
            },
            Event::Text(_) if seen => {}
            Event::Text(t) => match &mut code {
                Some(c) => c.0 += &t,
                None => runs.add(&t, style, link.as_deref()),
            },
            Event::Code(t) => runs.add(&t, Style { code: true, ..style }, link.as_deref()),
            Event::SoftBreak => runs.add(" ", style, link.as_deref()),
            Event::HardBreak => runs.add("\n", style, link.as_deref()),
            Event::Rule => out.push(Block::Line),
            Event::TaskListMarker(on) => mark = if on { "\u{2611}" } else { "\u{2610}" }.into(),
            Event::Html(h) => html += &h,
            Event::InlineHtml(h) => {
                if h.starts_with("<br") {
                    runs.add("\n", style, None);
                }
            }
            Event::FootnoteReference(n) => runs.add(&format!("[{n}]"), style, None),
            _ => {}
        }
    }
    if !html.is_empty() {
        out.extend(web::blocks(&html, &picture));
    }
    out
}

pub fn unbase64(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut have, mut n) = (0u32, 0);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            _ => continue,
        };
        have = have << 6 | v as u32;
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((have >> n) as u8);
        }
    }
    out
}

pub fn notebook(s: &str) -> Option<Vec<Block>> {
    let v: serde_json::Value = serde_json::from_str(s).ok()?;
    let words = |v: &serde_json::Value| match v {
        serde_json::Value::Array(a) => a.iter().filter_map(|l| l.as_str()).collect::<String>(),
        v => v.as_str().unwrap_or("").to_string(),
    };
    let language =
        v["metadata"]["language_info"]["file_extension"].as_str().unwrap_or(".py").trim_start_matches('.').to_string();
    let mut out = vec![];
    for c in v["cells"].as_array()? {
        let source = words(&c["source"]);
        if c["cell_type"] == "markdown" {
            out.extend(read(&source, None));
            continue;
        }
        if !source.trim().is_empty() {
            out.push(Block::Code(source, language.clone()));
        }
        for o in c["outputs"].as_array().into_iter().flatten() {
            let data = &o["data"];
            let mut said = words(&o["text"]);
            if let Some(p) = data["image/png"].as_str().or(data["image/jpeg"].as_str()) {
                out.push(Block::Picture(unbase64(p)));
            } else if said.is_empty() {
                said = words(&data["text/plain"]);
            }
            if said.is_empty() && o["output_type"] == "error" {
                said = format!("{}: {}", o["ename"].as_str().unwrap_or(""), o["evalue"].as_str().unwrap_or(""));
            }
            if !said.trim().is_empty() {
                let r =
                    Run { text: said.trim_end().into(), style: Style { code: true, ..Default::default() }, link: None };
                out.push(Block::Text(1, String::new(), vec![r]));
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown() {
        let b = read(
            "# Hi\n\nA *b* `c`\nd\n\n- one\n  - two\n- [x] three\n\n1. a\n2. b\n\n> q\n\n```rust\nfn\n```\n\n|a|b|\n|-|-|\n|1|2|\n\n---\n",
            None,
        );
        assert!(matches!(&b[0], Block::Heading(1, _)));
        assert!(matches!(&b[1], Block::Text(0, _, r) if plain(r) == "A b c d"));
        assert!(matches!(&b[2], Block::Text(1, m, _) if m == "\u{2022}"));
        assert!(matches!(&b[3], Block::Text(2, _, r) if plain(r) == "two"));
        assert!(matches!(&b[4], Block::Text(1, m, _) if m == "\u{2611}"));
        assert!(matches!(&b[6], Block::Text(1, m, _) if m == "2."));
        assert!(matches!(&b[7], Block::Quote(_)));
        assert!(matches!(&b[8], Block::Code(c, l) if c == "fn" && l == "rust"));
        assert!(matches!(&b[9], Block::Table(t) if t.len() == 2 && t[1].len() == 2));
        assert!(matches!(&b[10], Block::Line));
    }

    #[test]
    fn base64() {
        assert_eq!(unbase64("aGVs\nbG8="), b"hello");
    }
}
