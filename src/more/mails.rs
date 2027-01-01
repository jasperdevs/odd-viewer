//! Mails from Outlook and Apple, and whole mailboxes.

use super::cfb::Cfb;
use super::*;
use crate::doc::{Room, mail, rtf, web};

/// A mailbox can hold many years. More mails than this nobody reads in one page.
const MOST: usize = 2000;

pub fn mailbox(d: &[u8]) -> Option<Vec<Block>> {
    if !d.starts_with(b"From ") {
        return mail::read(d);
    }
    let mut starts = vec![0];
    starts.extend(memchr::memmem::find_iter(d, b"\nFrom ").map(|i| i + 1));
    let all = starts.len();
    starts.push(d.len());
    let mut out = vec![];
    for w in starts.windows(2).take(MOST) {
        let one = &d[w[0]..w[1]];
        let one = &one[memchr::memchr(b'\n', one).map_or(one.len(), |i| i + 1)..];
        if let Some(b) = mail::read(one) {
            if !out.is_empty() {
                out.push(Block::Line);
            }
            out.extend(b);
        }
    }
    if all > MOST {
        out.push(Block::Line);
        out.push(text(&format!("There are {} more mails in it.", crate::files::number_words((all - MOST) as u64))));
    }
    (!out.is_empty()).then_some(out)
}

/// The first line says how long the mail is. Behind it comes something only Apple needs.
pub fn apple(d: &[u8]) -> Option<Vec<Block>> {
    let at = memchr::memchr(b'\n', d)?;
    let n: usize = std::str::from_utf8(&d[..at]).ok()?.trim().parse().ok()?;
    let rest = &d[at + 1..];
    mail::read(&rest[..n.min(rest.len())])
}

struct Folder<'a> {
    c: &'a Cfb<'a>,
    all: Vec<usize>,
    /// Which letters it uses when they have one byte.
    page: &'static encoding_rs::Encoding,
}

impl<'a> Folder<'a> {
    fn new(c: &'a Cfb<'a>, at: usize) -> Folder<'a> {
        Folder { c, all: c.inside(at), page: encoding_rs::WINDOWS_1252 }
    }

    fn data(&self, id: &str) -> Option<Vec<u8>> {
        let name = format!("__substg1.0_{id}");
        self.all.iter().find(|i| self.c.entries[**i].name.eq_ignore_ascii_case(&name)).map(|i| self.c.data(*i))
    }

    /// The same text can be there with letters of two bytes or of one.
    fn text(&self, id: &str) -> Option<String> {
        self.data(&format!("{id}001F"))
            .map(|d| wide(&d))
            .or_else(|| {
                self.data(&format!("{id}001E"))
                    .map(|d| self.page.decode_without_bom_handling(&d).0.trim_end_matches('\0').to_string())
            })
            .filter(|t| !t.trim().is_empty())
    }
}

pub fn outlook(d: Vec<u8>) -> Option<Vec<Block>> {
    let s = Source::Memory(d);
    let c = Cfb::open(&s)?;
    let mut m = Folder::new(&c, 0);
    let numbers = c.named(0, "__properties_version1.0")?;
    let number = |id: u32| {
        // Each has 16 bytes: which one it is, some flags, and what it says.
        numbers.get(32..)?.chunks_exact(16).find(|p| le32(p, 0) == Some(id)).and_then(|p| le64(p, 8))
    };
    let page = number(0x3fde_0003).or(number(0x3ffd_0003)).map(|n| n as u32);
    m.page = match page {
        Some(932) => encoding_rs::SHIFT_JIS,
        Some(936) => encoding_rs::GBK,
        Some(949) => encoding_rs::EUC_KR,
        Some(950) => encoding_rs::BIG5,
        Some(1250) => encoding_rs::WINDOWS_1250,
        Some(1251) => encoding_rs::WINDOWS_1251,
        Some(1253) => encoding_rs::WINDOWS_1253,
        Some(1254) => encoding_rs::WINDOWS_1254,
        Some(65001) => encoding_rs::UTF_8,
        _ => encoding_rs::WINDOWS_1252,
    };
    let mut names = vec![];
    let mut pictures = vec![];
    for i in m.all.iter().filter(|i| c.entries[**i].name.starts_with("__attach")) {
        let a = Folder { page: m.page, ..Folder::new(&c, *i) };
        let name = a.text("3707").or(a.text("3704")).or(a.text("3001")).unwrap_or("a file".into());
        match a.text("3712") {
            Some(id) => pictures.push((id, a.data("37010102").unwrap_or_default())),
            None => names.push(name),
        }
    }
    let from = match (m.text("0C1A"), m.text("5D01").or(m.text("0C1F")).filter(|a| a.contains('@'))) {
        (Some(n), Some(a)) if n != a => format!("{n} <{a}>"),
        (n, a) => n.or(a).unwrap_or_default(),
    };
    let when = number(0x0039_0040).or(number(0x0e06_0040)).map(file_time).unwrap_or_default();
    let mut about = vec![];
    for (n, w) in [
        ("From", from),
        ("To", m.text("0E04").unwrap_or_default()),
        ("Copy", m.text("0E03").unwrap_or_default()),
        ("Date", when),
        ("Attached", names.join(", ")),
    ] {
        if !w.trim_matches(['\0', ' ']).is_empty() {
            about.push(format!("{n}: {}", w.trim_matches(['\0', ' '])));
        }
    }
    let mut out = vec![heading(1, m.text("0037").unwrap_or("No subject".into()).trim())];
    if !about.is_empty() {
        out.push(text(&about.join("\n")));
    }
    out.push(Block::Line);
    let web = m.data("10130102").map(declared).or(m.text("1013")).filter(|w| !w.trim().is_empty());
    let room = Room::default();
    let picture = |src: &str| {
        let id = src.strip_prefix("cid:")?;
        pictures.iter().find(|p| p.0.trim_matches(['<', '>', '\0']) == id).and_then(|p| room.copy(&p.1))
    };
    let mut body = web.map(|w| web::blocks(&w, &picture)).unwrap_or_default();
    if body.is_empty() {
        body = m.text("1000").map(|t| parts(&t).collect()).unwrap_or_default();
    }
    if body.is_empty() {
        body = m.data("10090102").and_then(|d| rtf::read(&unpack(&d)?)).unwrap_or_default();
    }
    out.extend(body);
    Some(out)
}

/// Outlook packs rich text in a way of its own. Both sides begin with the same words.
fn unpack(d: &[u8]) -> Option<Vec<u8>> {
    const BEFORE: &[u8] = b"{\\rtf1\\ansi\\mac\\deff0\\deftab720{\\fonttbl;}{\\f0\\fnil \\froman \\fswiss \\fmodern \\fscript \\fdecor MS Sans SerifSymbolArialTimes New RomanCourier{\\colortbl\\red0\\green0\\blue0\r\n\\par \\pard\\plain\\f0\\fs20\\b\\i\\u\\tab\\tx";
    let size = (le32(d, 4)? as usize).min(200 << 20);
    match le32(d, 8)? {
        0x414c_454d => return Some(d.get(16..)?.to_vec()),
        0x7546_5a4c => {}
        _ => return None,
    }
    let mut ring = [b' '; 4096];
    ring[..BEFORE.len()].copy_from_slice(BEFORE);
    let mut put = BEFORE.len();
    let mut out = vec![];
    let mut at = 16;
    'all: while out.len() < size {
        let Some(flags) = d.get(at) else { break };
        at += 1;
        for bit in 0..8 {
            if flags >> bit & 1 == 0 {
                let Some(b) = d.get(at) else { break 'all };
                at += 1;
                out.push(*b);
                ring[put] = *b;
                put = (put + 1) % 4096;
            } else {
                let Some(v) = be16(d, at) else { break 'all };
                at += 2;
                let from = (v >> 4) as usize;
                if from == put {
                    break 'all;
                }
                for i in 0..(v & 15) as usize + 2 {
                    let b = ring[(from + i) % 4096];
                    out.push(b);
                    ring[put] = b;
                    put = (put + 1) % 4096;
                }
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{abuse, words};
    use super::*;

    fn sample() -> Vec<u8> {
        let w = |s: &str| s.encode_utf16().flat_map(|c| c.to_le_bytes()).collect::<Vec<u8>>();
        let mut numbers = vec![0; 32];
        numbers.extend(0x0039_0040u32.to_le_bytes());
        numbers.extend([0; 4]);
        numbers.extend(133_000_000_000_000_000u64.to_le_bytes());
        cfb::tests::make(&[
            ("__properties_version1.0", numbers),
            ("__substg1.0_0037001F", w("Lunch")),
            ("__substg1.0_0C1A001F", w("Ann")),
            ("__substg1.0_0E04001E", b"Bob".to_vec()),
            ("__substg1.0_10130102", b"<p>At <b>noon</b><img src='cid:x'>".to_vec()),
            ("__attach_version1.0_#00000000/__substg1.0_3707001F", w("menu.pdf")),
            ("__attach_version1.0_#00000001/__substg1.0_3712001F", w("x")),
            ("__attach_version1.0_#00000001/__substg1.0_37010102", vec![1, 2, 3]),
        ])
    }

    #[test]
    fn a_mail_from_outlook() {
        let d = sample();
        let b = outlook(d.clone()).unwrap();
        let t = words(&b);
        assert!(
            t.starts_with("Lunch\n\nFrom: Ann\nTo: Bob\nDate: ") && t.contains("Attached: menu.pdf\n\nAt noon"),
            "{t}"
        );
        assert_eq!(b.last(), Some(&Block::Picture(vec![1, 2, 3])));
        abuse(&d, |b| drop(outlook(b)));
    }

    #[test]
    fn packed_rich_text() {
        // The sample of the description of the format.
        let d = b"\x2d\0\0\0\x2b\0\0\0LZFu\xf1\xc5\xc7\xa7\x03\0\x0a\0rcpg125\x42\x32\x0a\xf3 hel\x09\0 bw\x05\xb0ld}\x0a\x80\x0f\xa0";
        assert_eq!(unpack(d).unwrap(), b"{\\rtf1\\ansi\\ansicpg1252\\pard hello world}\r\n");
        abuse(d, |b| drop(unpack(&b)));
    }

    #[test]
    fn mailboxes() {
        let m = b"From a@b Mon\nSubject: One\nFrom: a@b\n\nfirst\n\nFrom a@b Tue\nSubject: Two\nFrom: c@d\n\nsecond\n";
        let t = words(&mailbox(m).unwrap());
        assert!(t.contains("One") && t.contains("Two") && t.contains("second"));
        assert!(words(&apple(b"29\nSubject: One\nFrom: a@b\n\nhello<?xml").unwrap()).ends_with("hello"));
    }
}
