//! Pages of the web that lie on this PC. Only what lies beside a page is shown with it, and nothing is ever fetched.

use super::*;
use crate::doc::{mail, markdown::unbase64, web};
use std::cell::Cell;

/// All pictures of a page together. A page can name the same large one a thousand times.
const MOST: u64 = 400 << 20;

/// Do these first bytes begin a page?
pub fn is_page(head: &[u8]) -> bool {
    let s = String::from_utf8_lossy(&head[..head.len().min(1024)]).to_lowercase();
    let s = s.trim_start_matches(['\u{feff}', '\u{fffd}']).trim_start();
    s.starts_with("<!doctype html") || s.starts_with("<html") || (s.starts_with('<') && s.contains("<html"))
}

/// "data:image/png;base64,..." is a picture that is written into the page itself.
pub fn written(src: &str) -> Option<Vec<u8>> {
    let (kind, data) = src.strip_prefix("data:")?.split_once(',')?;
    Some(if kind.ends_with(";base64") { unbase64(&web::unpercent(data)) } else { web::unpercent(data).into_bytes() })
}

pub fn page(d: Vec<u8>, folder: Option<&Path>) -> Vec<Block> {
    let room = Cell::new(MOST);
    let picture = |src: &str| {
        if src.starts_with("data:") {
            return written(src);
        }
        let p = crate::files::named_in(folder?, src.split(['?', '#']).next()?, true)?;
        let n = std::fs::metadata(&p).ok().filter(|m| m.is_file())?.len();
        room.set(room.get().checked_sub(n)?);
        std::fs::read(p).ok()
    };
    web::blocks(&declared(d), &picture)
}

/// A page that a browser saved with everything in one file. It is written like a mail.
pub fn saved(d: &[u8]) -> Option<Vec<Block>> {
    let f = mail::parts(d);
    let picture = |src: &str| {
        if src.starts_with("data:") {
            return written(src);
        }
        let id = src.strip_prefix("cid:").unwrap_or(src);
        // Most name the whole address, and some only the end of it.
        let exact = f.pictures.iter().find(|p| p.0 == id || p.1 == src);
        exact.or_else(|| f.pictures.iter().find(|p| src.len() > 4 && p.1.ends_with(src))).map(|p| p.2.clone())
    };
    let all = web::blocks(&f.web?, &picture);
    Some(all)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{abuse, file, words};
    use super::*;

    #[test]
    fn a_page_with_pictures() {
        file("beside.png", b"PNG");
        let d = b"<!doctype html><html><head><title>x</title><style>p{}</style><script>a<b</script></head><body><nav hidden>no</nav><h1>Hi</h1><img src='beside.png?1'><img src='//server/x.png'><img src='https://a.b/c.png'><img src='data:image/gif;base64,aGk='><p style='display: none'>no</p><dl><dt>term<dd>words</dl><button>x</button></body></html>";
        let p = file("page.html", d);
        let b = document(&p).unwrap().unwrap();
        assert_eq!(words(&b), "Hi\n\nterm\n\nwords", "{b:?}");
        let pictures: Vec<_> =
            b.iter().filter_map(|b| if let Block::Picture(d) = b { Some(d.as_slice()) } else { None }).collect();
        assert_eq!(pictures, [b"PNG".as_slice(), b"hi"]);
        abuse(d, |b| drop(page(b, None)));
    }

    #[test]
    fn many_scripts_take_no_time() {
        let d = format!("<html>{}", "<script>x</script><p>a".repeat(60_000));
        let from = std::time::Instant::now();
        assert_eq!(page(d.into_bytes(), None).len(), 60_000);
        assert!(from.elapsed().as_secs() < 5);
    }

    #[test]
    fn a_saved_page() {
        let d = b"From: <Saved by Blink>\r\nContent-Type: multipart/related; type=\"text/html\"; boundary=\"b\"\r\n\r\n--b\r\nContent-Type: text/html\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n<h1>A=\r\nB</h1><img src=3D\"https://a.b/c.png\">\r\n--b\r\nContent-Type: image/png\r\nContent-Transfer-Encoding: base64\r\nContent-Location: https://a.b/c.png\r\n\r\naGk=\r\n--b--\r\n";
        let b = saved(d).unwrap();
        assert_eq!(b[1], Block::Picture(b"hi".to_vec()), "{b:?}");
        assert_eq!(words(&b), "AB");
        abuse(d, |b| drop(saved(&b)));
    }
}
