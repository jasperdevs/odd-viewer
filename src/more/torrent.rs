//! Torrents: what would be loaded, and from whom. OddViewer never asks anybody for it.

use super::*;
use crate::files::{number_words, size_words};

enum Thing<'a> {
    Number(i64),
    Words(&'a [u8]),
    List(Vec<Thing<'a>>),
    Names(Vec<(&'a [u8], Thing<'a>)>),
}

fn thing<'a>(d: &'a [u8], at: &mut usize, deep: u8) -> Option<Thing<'a>> {
    let c = *d.get(*at)?;
    let until = |at: &mut usize, end: u8| {
        let n = memchr::memchr(end, d.get(*at..(*at + 24).min(d.len()))?)?;
        let v = std::str::from_utf8(&d[*at..*at + n]).ok()?.parse::<i64>().ok();
        *at += n + 1;
        v
    };
    match c {
        b'i' => {
            *at += 1;
            Some(Thing::Number(until(at, b'e')?))
        }
        b'l' | b'd' if deep < 60 => {
            *at += 1;
            let (mut list, mut names) = (vec![], vec![]);
            while *d.get(*at)? != b'e' {
                let a = thing(d, at, deep + 1)?;
                if c == b'l' {
                    list.push(a);
                } else if let Thing::Words(name) = a {
                    names.push((name, thing(d, at, deep + 1)?));
                } else {
                    return None;
                }
            }
            *at += 1;
            Some(if c == b'l' { Thing::List(list) } else { Thing::Names(names) })
        }
        b'0'..=b'9' => {
            let n = usize::try_from(until(at, b':')?).ok()?;
            let w = cut(d, *at, n)?;
            *at += n;
            Some(Thing::Words(w))
        }
        _ => None,
    }
}

impl<'a> Thing<'a> {
    fn get(&self, name: &str) -> Option<&Thing<'a>> {
        let Thing::Names(n) = self else { return None };
        n.iter().find(|n| n.0 == name.as_bytes()).map(|n| &n.1)
    }

    fn words(&self) -> Option<String> {
        let Thing::Words(w) = self else { return None };
        Some(String::from_utf8_lossy(w).into_owned())
    }

    fn number(&self) -> Option<i64> {
        if let Thing::Number(n) = self { Some(*n) } else { None }
    }

    fn list(&self) -> &[Thing<'a>] {
        if let Thing::List(l) = self { l } else { &[] }
    }
}

/// In the newer kind the files are a tree of folders. A file has one entry without a name.
fn tree(t: &Thing, path: &str, out: &mut Vec<(String, u64)>) {
    let Thing::Names(all) = t else { return };
    for (name, t) in all {
        if name.is_empty() {
            out.push((path.to_string(), t.get("length").and_then(|n| n.number()).unwrap_or(0).max(0) as u64));
        } else {
            let gap = if path.is_empty() { "" } else { "/" };
            tree(t, &format!("{path}{gap}{}", String::from_utf8_lossy(name)), out);
        }
    }
}

pub fn read(d: &[u8]) -> Option<Vec<Block>> {
    let all = thing(d, &mut 0, 0)?;
    let info = all.get("info")?;
    let name = info.get("name.utf-8").or(info.get("name")).and_then(|n| n.words()).unwrap_or_default();
    let mut files = vec![];
    for f in info.get("files").map_or(&[][..], |f| f.list()) {
        let path = f.get("path.utf-8").or(f.get("path"))?;
        let path: Vec<String> = path.list().iter().filter_map(|p| p.words()).collect();
        // Empty space between the files, for programs that need it.
        if path.first().is_none_or(|p| p != ".pad") {
            files.push((path.join("/"), f.get("length").and_then(|n| n.number()).unwrap_or(0).max(0) as u64));
        }
    }
    if files.is_empty() {
        info.get("file tree").into_iter().for_each(|t| tree(t, "", &mut files));
    }
    if let Some(n) = info.get("length").and_then(|n| n.number()).filter(|_| files.is_empty()) {
        files.push((name.clone(), n.max(0) as u64));
    }
    let mut from: Vec<String> = all.get("announce").and_then(|a| a.words()).into_iter().collect();
    from.extend(
        all.get("announce-list").map_or(&[][..], |l| l.list()).iter().flat_map(|l| l.list()).filter_map(|a| a.words()),
    );
    let mut seen = std::collections::HashSet::new();
    from.retain(|f| seen.insert(f.clone()));
    let more = from.len().saturating_sub(12);
    from.truncate(12);
    if more > 0 {
        from.push(format!("and {more} more"));
    }
    let size = files.iter().fold(0u64, |a, f| a.saturating_add(f.1));
    let get = |n: &str| all.get(n).and_then(|w| w.words()).unwrap_or_default();
    let private = info.get("private").and_then(|p| p.number()) == Some(1);
    let mut out = vec![
        heading(1, if name.is_empty() { "Torrent" } else { &name }),
        text("This file only says what can be loaded. OddViewer does not load it."),
        facts(vec![
            ("Files", number_words(files.len() as u64)),
            ("Size", size_words(size)),
            (
                "Made on",
                all.get("creation date").and_then(|n| n.number()).map(|t| moment(t, true, true)).unwrap_or_default(),
            ),
            ("Made with", get("created by")),
            ("Note", get("comment")),
            ("Private", if private { "Yes".into() } else { String::new() }),
            ("Trackers", from.join("\n")),
        ]),
        heading(3, "Files"),
    ];
    const SHOWN: usize = 2000;
    for part in files[..files.len().min(SHOWN)].chunks(100) {
        out.push(Block::Table(part.iter().map(|f| vec![runs(&f.0), runs(&size_words(f.1))]).collect()));
    }
    if files.len() > SHOWN {
        out.push(text(&format!("and {} more", number_words((files.len() - SHOWN) as u64))));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{abuse, words};
    use super::*;

    #[test]
    fn a_torrent() {
        let d = b"d8:announce11:udp://a.b:113:creation datei1700000000e4:infod5:filesld6:lengthi1500e4:pathl1:a5:b.txteed6:lengthi5e4:pathl4:.pad1:5eee4:name4:Showee";
        let t = words(&read(d).unwrap());
        assert!(
            t.starts_with("Show\n\n")
                && t.contains("udp://a.b:1")
                && t.contains("a/b.txt\t2 KB")
                && !t.contains(".pad"),
            "{t}"
        );
        abuse(d, |b| drop(read(&b)));
        read(&b"l".repeat(100_000));
        let new = b"d4:infod9:file treed1:ad5:c.txtd0:d6:lengthi7eeeee4:name1:xee";
        assert!(words(&read(new).unwrap()).contains("a/c.txt\t7 bytes"));
    }
}
