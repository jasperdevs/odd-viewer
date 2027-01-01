//! Saved mails.

use super::markdown::unbase64;
use super::*;

fn split(d: &[u8]) -> (Vec<(String, String)>, &[u8]) {
    let mut heads: Vec<(String, String)> = vec![];
    let mut rest = d;
    loop {
        let n = memchr::memchr(b'\n', rest).map_or(rest.len(), |i| i + 1);
        let line = rest[..n].trim_ascii_end();
        rest = &rest[n..];
        if line.is_empty() || n == 0 {
            return (heads, rest);
        }
        let s = String::from_utf8_lossy(line).into_owned();
        if s.starts_with([' ', '\t']) {
            if let Some(h) = heads.last_mut() {
                h.1 = format!("{} {}", h.1, s.trim());
            }
        } else if let Some((a, b)) = s.split_once(':') {
            heads.push((a.to_lowercase(), b.trim().to_string()));
        }
    }
}

fn unquote(d: &[u8], head: bool) -> Vec<u8> {
    let mut out = vec![];
    let mut i = 0;
    while i < d.len() {
        if d[i] == b'=' {
            let hex = d
                .get(i + 1..i + 3)
                .and_then(|h| std::str::from_utf8(h).ok())
                .and_then(|h| u8::from_str_radix(h, 16).ok());
            if let Some(h) = hex {
                out.push(h);
                i += 3;
                continue;
            }
            // The line goes on.
            i += if d[i + 1..].starts_with(b"\r\n") { 3 } else { 2 };
            continue;
        }
        out.push(if head && d[i] == b'_' { b' ' } else { d[i] });
        i += 1;
    }
    out
}

fn decode(d: &[u8], charset: &str) -> String {
    encoding_rs::Encoding::for_label(charset.as_bytes()).unwrap_or(encoding_rs::UTF_8).decode(d).0.into_owned()
}

/// "=?utf-8?Q?Gr=C3=BC=C3=9Fe?=" is how a mail writes "Grüße".
fn words(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find("=?") {
        let mut p = rest[i + 2..].splitn(4, '?');
        let (Some(set), Some(how), Some(text), Some(after)) = (p.next(), p.next(), p.next(), p.next()) else { break };
        let Some(after) = after.strip_prefix('=') else { break };
        if !rest[..i].trim().is_empty() || out.is_empty() {
            out += &rest[..i];
        }
        let raw = if how.eq_ignore_ascii_case("b") { unbase64(text) } else { unquote(text.as_bytes(), true) };
        out += &decode(&raw, set.split('*').next().unwrap_or(set));
        rest = after;
    }
    out + rest
}

fn field(s: &str, name: &str) -> Option<String> {
    s.split(';').skip(1).find_map(|p| {
        let (a, b) = p.split_once('=')?;
        a.trim().eq_ignore_ascii_case(name).then(|| b.trim().trim_matches('"').to_string())
    })
}

#[derive(Default)]
pub struct Found {
    text: Option<String>,
    pub web: Option<String>,
    files: Vec<String>,
    /// What the mail calls it, where it came from, and the picture.
    pub pictures: Vec<(String, String, Vec<u8>)>,
}

pub fn parts(d: &[u8]) -> Found {
    let mut f = Found::default();
    part(d, &mut f, 0);
    f
}

fn part(d: &[u8], f: &mut Found, deep: u8) -> Vec<(String, String)> {
    let (heads, body) = split(d);
    let get = |n: &str| heads.iter().find(|h| h.0 == n).map_or("", |h| h.1.as_str()).to_string();
    let kind = get("content-type");
    let small = kind.to_lowercase();
    if small.starts_with("multipart/") && deep < 20 {
        if let Some(b) = field(&kind, "boundary") {
            let b = format!("--{b}");
            let places: Vec<usize> = memchr::memmem::find_iter(body, b.as_bytes()).collect();
            for (i, p) in places.iter().enumerate() {
                let end = places.get(i + 1).copied().unwrap_or(body.len());
                let inner = &body[p + b.len()..end];
                if inner.starts_with(b"--") {
                    break;
                }
                let inner = inner.strip_prefix(b"\r\n").or(inner.strip_prefix(b"\n")).unwrap_or(inner);
                part(inner, f, deep + 1);
            }
        }
        return heads;
    }
    let raw = match get("content-transfer-encoding").to_lowercase().as_str() {
        "base64" => unbase64(&String::from_utf8_lossy(body)),
        "quoted-printable" => unquote(body, false),
        _ => body.to_vec(),
    };
    let with = get("content-disposition");
    if let Some(n) =
        field(&with, "filename").or(field(&kind, "name")).filter(|_| with.to_lowercase().starts_with("attachment"))
    {
        f.files.push(words(&n));
    } else if small.starts_with("image/") {
        f.pictures.push((get("content-id").trim_matches(['<', '>']).to_string(), get("content-location"), raw));
    } else if !small.starts_with("text/css") {
        let t = decode(&raw, &field(&kind, "charset").unwrap_or("utf-8".into()));
        let to = if small.starts_with("text/html") { &mut f.web } else { &mut f.text };
        to.get_or_insert(t);
    }
    heads
}

pub fn read(d: &[u8]) -> Option<Vec<Block>> {
    let mut f = Found::default();
    let heads = part(d, &mut f, 0);
    let get = |n: &str| heads.iter().find(|h| h.0 == n).map(|h| words(&h.1));
    let run = |t: &str| vec![Run { text: t.into(), ..Default::default() }];
    let mut out =
        vec![Block::Heading(1, run(&get("subject").filter(|s| !s.is_empty()).unwrap_or("No subject".into())))];
    let mut about = vec![];
    for (n, w) in [("from", "From"), ("to", "To"), ("cc", "Copy"), ("date", "Date")] {
        if let Some(v) = get(n) {
            about.push(format!("{w}: {v}"));
        }
    }
    if !f.files.is_empty() {
        about.push(format!("Attached: {}", f.files.join(", ")));
    }
    if about.is_empty() && f.text.is_none() && f.web.is_none() {
        return None;
    }
    out.push(Block::Text(0, String::new(), run(&about.join("\n"))));
    out.push(Block::Line);
    if let Some(w) = f.web {
        let room = Room::default();
        let picture = |src: &str| {
            let id = src.strip_prefix("cid:")?;
            f.pictures.iter().find(|p| p.0 == id).and_then(|p| room.copy(&p.2))
        };
        out.extend(web::blocks(&w, &picture));
    } else if let Some(t) = f.text {
        out.extend(
            t.replace('\r', "")
                .split("\n\n")
                .filter(|p| !p.trim().is_empty())
                .map(|p| Block::Text(0, String::new(), run(p.trim_end()))),
        );
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mail() {
        let m = b"Subject: =?utf-8?Q?Gr=C3=BC=C3=9Fe?=\r\nFrom: a@b.c\r\nContent-Type: multipart/mixed; boundary=\"x\"\r\n\r\n--x\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: base64\r\n\r\naGVsbG8=\r\n--x\r\nContent-Disposition: attachment; filename=\"a.pdf\"\r\n\r\nzz\r\n--x--\r\n";
        let b = read(m).unwrap();
        assert!(matches!(&b[0], Block::Heading(1, r) if plain(r) == "Gr\u{fc}\u{df}e"));
        assert!(matches!(&b[1], Block::Text(_, _, r) if plain(r) == "From: a@b.c\nAttached: a.pdf"));
        assert!(matches!(&b[3], Block::Text(_, _, r) if plain(r) == "hello"));
        for cut in 0..m.len() {
            read(&m[..cut]);
        }
    }
}
