//! Where a shortcut leads. It is only read and never followed: just asking for a file on another computer would tell
//! that computer who you are.

use super::*;

pub const SIGN: &[u8] = b"\x4c\0\0\0\x01\x14\x02\0\0\0\0\0\xc0\0\0\0\0\0\0\x46";

const NEVER: &str = "OddViewer only says where it leads and never opens it.";

pub fn link(d: &[u8]) -> Result<Vec<Block>, String> {
    read(d).ok_or_else(|| DAMAGED.to_string())
}

fn read(d: &[u8]) -> Option<Vec<Block>> {
    let flags = le32(d, 20)?;
    let mut at = 76usize;
    let mut to = String::new();
    if flags & 1 != 0 {
        let n = le16(d, at)? as usize;
        to = shell_path(cut(d, at + 2, n).unwrap_or_default());
        at += 2 + n;
    }
    if flags & 2 != 0 {
        let n = le32(d, at)? as usize;
        let i = cut(d, at, n)?;
        let long = le32(i, 4)? >= 0x24;
        let part = |old: usize, new: usize| {
            let wide_one =
                long.then(|| le32(i, new)).flatten().filter(|o| *o > 0).and_then(|o| i.get(o as usize..)).map(wide);
            wide_one
                .or_else(|| le32(i, old).filter(|o| *o > 0).and_then(|o| i.get(o as usize..)).map(narrow))
                .unwrap_or_default()
        };
        let mut base = part(16, 28);
        // A place on another computer is written down apart.
        if base.is_empty()
            && let Some(net) = le32(i, 20).filter(|o| *o > 0).and_then(|o| i.get(o as usize..))
        {
            base = le32(net, 8).and_then(|o| net.get(o as usize..)).map(narrow).unwrap_or_default();
            if !base.is_empty() && !base.ends_with('\\') {
                base.push('\\');
            }
        }
        let whole = base + &part(24, 32);
        if !whole.is_empty() {
            to = whole;
        }
        at += n;
    }
    // Then come the words, each with its length before it.
    let mut words = |bit: u32| {
        if flags & bit == 0 {
            return Some(String::new());
        }
        let n = le16(d, at)? as usize;
        let two = flags & 0x80 != 0;
        let w = cut(d, at + 2, if two { n * 2 } else { n })?;
        at += 2 + w.len();
        Some(if two { wide(w) } else { narrow(w) })
    };
    let mut go = || Some([words(4)?, words(8)?, words(16)?, words(32)?, words(64)?]);
    let [about, near, start, with, _] = go().unwrap_or_default();
    // Some only have a name with a variable in it, such as %windir%.
    let mut more = at;
    while let Some(n) = le32(d, more).filter(|n| *n >= 8) {
        if to.is_empty() && le32(d, more + 4) == Some(0xa000_0001) {
            to = cut(d, more + 268, 520).map(wide).unwrap_or_default();
        }
        more = more.checked_add(n as usize)?;
    }
    if to.is_empty() {
        to = near;
    }
    // Windows Installer keeps where these lead to itself, and what stands here is only the icon.
    let kept = flags & 0x1000 != 0;
    if kept {
        to.clear();
    }
    let away = to.starts_with("\\\\");
    let folder = le32(d, 24)? & 0x10 != 0;
    let last = to.trim_end_matches('\\').rsplit('\\').next().unwrap_or("").to_string();
    let mut out = vec![
        heading(1, if last.is_empty() { "Shortcut" } else { &last }),
        text(&format!("This is a shortcut. {NEVER}")),
    ];
    out.push(facts(vec![
        (
            "Leads to",
            if to.is_empty() {
                if kept {
                    "A program that Windows Installer keeps track of"
                } else {
                    "A place that only Windows knows, such as an app from the Store"
                }
                .into()
            } else {
                to
            },
        ),
        (
            "Which is",
            if away {
                "On another computer".into()
            } else if folder {
                "A folder".into()
            } else {
                String::new()
            },
        ),
        ("With", with),
        ("Starts in", start),
        ("About", about),
        ("Made on", le64(d, 28).map(file_time).unwrap_or_default()),
    ]));
    Some(out)
}

/// The way through the folders of Explorer: a drive, then one name after another.
fn shell_path(mut d: &[u8]) -> String {
    let mut out = String::new();
    while let Some(n) = le16(d, 0).filter(|n| *n >= 3) {
        let Some(one) = d.get(..n as usize) else { break };
        match one[2] & 0x70 {
            0x20 if one.len() > 4 => out = narrow(&one[3..]),
            0x30 if one.len() > 14 => {
                // The long name is in a part at the end, whose place is in the last two bytes.
                let long = le16(one, one.len() - 2)
                    .and_then(|o| one.get(o as usize..))
                    .filter(|b| le32(b, 4) == Some(0xbeef_0004));
                let long = long.and_then(|b| {
                    let at = match le16(b, 2)? {
                        3 => 20,
                        7 => 38,
                        8 => 42,
                        9.. => 46,
                        _ => return None,
                    };
                    Some(wide(b.get(at..)?))
                });
                let name = long
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| if one[2] & 4 != 0 { wide(&one[14..]) } else { narrow(&one[14..]) });
                if !out.is_empty() && !out.ends_with('\\') {
                    out.push('\\');
                }
                out += &name;
            }
            _ => {}
        }
        d = &d[n as usize..];
    }
    out
}

/// A shortcut to a page of the web, from Windows or from a Mac.
pub fn web(d: Vec<u8>) -> Option<Vec<Block>> {
    let s = if d.starts_with(b"bplist00") { crate::doc::to_text(&plist::blocks(&d)?) } else { declared(d) };
    let get = |n: &str| {
        s.lines().find_map(|l| {
            l.trim().split_once('=').filter(|p| p.0.trim().eq_ignore_ascii_case(n)).map(|p| p.1.trim().to_string())
        })
    };
    let to = get("URL").or_else(|| {
        let n = crate::doc::xml::read_from(&s, false);
        n.find("string").map(|n| n.words().trim().to_string())
    });
    let to = to.or_else(|| s.strip_prefix("URL").map(|u| u.trim().to_string())).filter(|t| !t.is_empty())?;
    Some(vec![
        heading(1, "Link to a website"),
        text(if to.starts_with("http") {
            "It opens in your browser when you click on it."
        } else {
            "It does not lead to a website, so it can't be clicked here."
        }),
        facts(vec![("Leads to", to), ("Icon from", get("IconFile").unwrap_or_default())]),
    ])
}

#[cfg(test)]
mod tests {
    use super::super::tests::{abuse, words};
    use super::*;

    fn sample(server: bool) -> Vec<u8> {
        let mut d = SIGN.to_vec();
        d.extend((2u32 | 8 | 32 | 128).to_le_bytes());
        d.resize(76, 0);
        let path: &[u8] = b"C:\\Apps\\a.exe\0";
        let net: &[u8] = b"\\\\server\\share\0";
        let mut i = vec![0u8; 28];
        let mut set = |at: usize, v: usize| i[at..at + 4].copy_from_slice(&(v as u32).to_le_bytes());
        set(4, 28);
        if server {
            set(0, 28 + 20 + net.len() + 6);
            set(20, 28);
            set(24, 28 + 20 + net.len());
            let mut n = vec![0u8; 20];
            n[8] = 20;
            i.extend(n);
            i.extend(net);
            i.extend(b"x.exe\0");
        } else {
            set(0, 28 + path.len() + 1);
            set(16, 28);
            set(24, 28 + path.len());
            i.extend(path);
            i.push(0);
        }
        d.extend(i);
        for w in ["..\\a.exe", "--now"] {
            d.extend((w.len() as u16).to_le_bytes());
            d.extend(w.encode_utf16().flat_map(|c| c.to_le_bytes()));
        }
        d.extend([0; 4]);
        d
    }

    #[test]
    fn shortcuts() {
        let d = sample(false);
        let t = words(&link(&d).unwrap());
        assert!(t.starts_with("a.exe\n") && t.contains("Leads to\tC:\\Apps\\a.exe\nWith\t--now"), "{t}");
        let t = words(&link(&sample(true)).unwrap());
        assert!(t.contains("\\\\server\\share\\x.exe\nWhich is\tOn another computer"), "{t}");
        abuse(&d, |b| drop(link(&b)));
        abuse(&sample(true), |b| drop(link(&b)));
    }

    #[test]
    fn links_to_the_web() {
        let t = words(&web(b"[InternetShortcut]\r\nURL=https://a.b/\r\n".to_vec()).unwrap());
        assert!(t.contains("Leads to\thttps://a.b/"));
        assert!(web(b"<plist><dict><key>URL</key><string>https://a.b</string></dict></plist>".to_vec()).is_some());
        let file = web(b"[InternetShortcut]\nURL=file://server/x.exe\n".to_vec()).unwrap();
        assert!(!format!("{file:?}").contains("link: Some"));
    }
}
