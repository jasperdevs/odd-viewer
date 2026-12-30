//! What a song says about itself: its name, its cover, and its words. Read from the file at once, without the player.
//! What a file says is never believed: every length is checked.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// No cover is larger than this.
const MOST: u64 = 40 << 20;

#[derive(Default, Debug)]
pub struct Tags {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub cover: Option<Vec<u8>>,
    /// The words. With times in front of the lines, as in an .lrc file, or without.
    pub words: Option<String>,
    /// The kind of file is known here, so what is missing is not there.
    pub sure: bool,
}

pub fn read(path: &Path) -> Tags {
    let mut t = Tags::default();
    if let Ok(mut f) = File::open(path) {
        let _ = all(&mut f, &mut t);
    }
    if t.cover.is_none() {
        // A picture beside it that has the same name.
        t.cover = ["jpg", "jpeg", "png", "webp"]
            .iter()
            .map(|e| path.with_extension(e))
            .find(|p| std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.len() < MOST))
            .and_then(|p| std::fs::read(p).ok());
    }
    // Words in a file of their own were put there by somebody, so they count more.
    if let Ok(w) = std::fs::read(path.with_extension("lrc")) {
        t.words = Some(String::from_utf8_lossy(&w).trim_start_matches('\u{feff}').to_string());
    }
    t
}

fn part(f: &mut File, n: u64) -> Option<Vec<u8>> {
    let left = f.metadata().ok()?.len().checked_sub(f.stream_position().ok()?)?;
    if n > left || n > MOST {
        return None;
    }
    let mut v = vec![0; n as usize];
    f.read_exact(&mut v).ok()?;
    Some(v)
}

fn all(f: &mut File, t: &mut Tags) -> Option<()> {
    let head = part(f, 12)?;
    f.seek(SeekFrom::Start(0)).ok()?;
    if head.starts_with(b"ID3") {
        t.sure = true;
        id3(f, t)?;
        // Some FLAC files have one in front of their own.
        if part(f, 4)? == b"fLaC" {
            flac(f, t)?;
        }
    } else if head.starts_with(b"fLaC") {
        t.sure = true;
        f.seek(SeekFrom::Start(4)).ok()?;
        flac(f, t)?;
    } else if head.starts_with(b"OggS") {
        t.sure = true;
        ogg(f, t)?;
    } else if &head[4..8] == b"ftyp" {
        t.sure = true;
        let end = f.metadata().ok()?.len();
        mp4(f, 0, end, 0, t)?;
    } else if head.starts_with(b"RIFF") || head.starts_with(b"FORM") {
        t.sure = true;
        let big = head.starts_with(b"FORM");
        f.seek(SeekFrom::Start(12)).ok()?;
        loop {
            let h = part(f, 8)?;
            let b: [u8; 4] = h[4..8].try_into().ok()?;
            let n = if big { u32::from_be_bytes(b) } else { u32::from_le_bytes(b) } as u64;
            let next = f.stream_position().ok()? + n + n % 2;
            if h[..4].eq_ignore_ascii_case(b"id3 ") {
                return id3(f, t);
            }
            f.seek(SeekFrom::Start(next)).ok()?;
        }
    } else if head[0] == 0xff && head[1] & 0xe0 == 0xe0 {
        // Bare MP3 or AAC. An old kind of tag at the end has no cover.
        t.sure = true;
    }
    Some(())
}

fn be(b: &[u8]) -> usize {
    b.iter().fold(0, |n, v| n << 8 | *v as usize)
}

/// Seven bits in each byte.
fn seven(b: &[u8]) -> usize {
    b.iter().fold(0, |n, v| n << 7 | (*v & 0x7f) as usize)
}

/// A 0xff that is followed by a 0 is meant alone.
fn whole(b: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(b.len());
    let mut after = false;
    for &c in b {
        if !(after && c == 0) {
            v.push(c);
        }
        after = c == 0xff;
    }
    v
}

fn words(kind: u8, b: &[u8]) -> String {
    let wide = |b: &[u8], big: bool| {
        let u = b
            .chunks_exact(2)
            .map(|c| if big { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) });
        String::from_utf16_lossy(&u.collect::<Vec<_>>())
    };
    let s = match kind {
        1 | 2 if b.starts_with(&[0xff, 0xfe]) => wide(&b[2..], false),
        1 | 2 if b.starts_with(&[0xfe, 0xff]) => wide(&b[2..], true),
        1 => wide(b, false),
        2 => wide(b, true),
        3 => String::from_utf8_lossy(b).into_owned(),
        // It should be Latin, but many programs wrote what they had.
        _ => std::str::from_utf8(b).map_or_else(|_| b.iter().map(|c| *c as char).collect(), str::to_string),
    };
    s.trim_matches(['\0', ' ', '\n', '\r']).replace('\0', ", ")
}

/// Cuts after the end of a text. In UTF-16 that is two zeros.
fn text_end(kind: u8, b: &[u8]) -> Option<(&[u8], &[u8])> {
    if matches!(kind, 1 | 2) {
        let n = b.chunks_exact(2).position(|c| c == [0, 0])? * 2;
        Some((&b[..n], &b[n + 2..]))
    } else {
        let n = b.iter().position(|c| *c == 0)?;
        Some((&b[..n], &b[n + 1..]))
    }
}

fn id3(f: &mut File, t: &mut Tags) -> Option<()> {
    let h = part(f, 10)?;
    if &h[..3] != b"ID3" {
        return None;
    }
    let (version, flags) = (h[3], h[5]);
    let mut b = part(f, seven(&h[6..10]) as u64)?;
    if flags & 0x80 != 0 && version < 4 {
        b = whole(&b);
    }
    let mut b = &b[..];
    if flags & 0x40 != 0 && version > 2 {
        let n = if version == 4 { seven(b.get(..4)?) } else { be(b.get(..4)?) + 4 };
        b = b.get(n..)?;
    }
    let short = version == 2;
    while let Some(h) = b.get(..if short { 6 } else { 10 }).filter(|h| h[0] != 0) {
        let n = match version {
            2 => be(&h[3..6]),
            // Some programs write it the old way in the new version.
            4 if h[4..8].iter().all(|c| *c < 0x80) => seven(&h[4..8]),
            _ => be(&h[4..8]),
        };
        let mut data = b.get(h.len()..h.len().checked_add(n)?)?.to_vec();
        if version == 4 {
            if h[9] & 1 != 0 {
                data.drain(..4.min(data.len()));
            }
            if h[9] & 2 != 0 {
                data = whole(&data);
            }
        }
        let name = &h[..if short { 3 } else { 4 }];
        frame(name, &data, t);
        b = &b[h.len() + n..];
    }
    Some(())
}

fn frame(name: &[u8], d: &[u8], t: &mut Tags) -> Option<()> {
    let (kind, rest) = d.split_first()?;
    match name {
        b"TIT2" | b"TT2" => t.title = words(*kind, rest),
        b"TPE1" | b"TP1" => t.artist = words(*kind, rest),
        b"TALB" | b"TAL" => t.album = words(*kind, rest),
        b"APIC" | b"PIC" => {
            let rest = if name.len() == 3 { rest.get(3..)? } else { text_end(0, rest)?.1 };
            let (what, rest) = rest.split_first()?;
            // The front counts. Another picture only when there is no front.
            if t.cover.is_none() || *what == 3 {
                t.cover = Some(text_end(*kind, rest)?.1.to_vec());
            }
        }
        b"USLT" | b"ULT" if t.words.is_none() => {
            t.words = Some(words(*kind, text_end(*kind, rest.get(3..)?)?.1));
        }
        b"SYLT" | b"SLT" => {
            // The language, how time is counted (2 is milliseconds), and what it is.
            let (&[.., time, _], rest) = rest.split_first_chunk::<5>()?;
            let mut rest = text_end(*kind, rest)?.1;
            let (mut lines, mut line, mut from) = (String::new(), String::new(), 0);
            while let Some((w, after)) = text_end(*kind, rest) {
                let (at, w) = (
                    be(after.get(..4)?),
                    if matches!(kind, 1 | 2) { words(*kind, w) } else { String::from_utf8_lossy(w).into() },
                );
                // Each may be a line or only one word. A new line begins with a line break.
                if line.is_empty() || w.starts_with(['\n', '\r']) {
                    if !line.is_empty() {
                        lines += &format!("[{}:{:05.2}]{line}\n", from / 60000, (from % 60000) as f64 / 1000.0);
                    }
                    (line, from) = (String::new(), at);
                }
                line += w.trim_matches(['\n', '\r']);
                rest = &after[4..];
            }
            lines += &format!("[{}:{:05.2}]{line}\n", from / 60000, (from % 60000) as f64 / 1000.0);
            if time == 2 && lines.lines().count() > 3 {
                t.words = Some(lines);
            }
        }
        _ => {}
    }
    Some(())
}

/// The parts at the start of a FLAC file.
fn flac(f: &mut File, t: &mut Tags) -> Option<()> {
    loop {
        let h = part(f, 4)?;
        let n = be(&h[1..4]) as u64;
        match h[0] & 0x7f {
            4 => comments(&part(f, n)?, t),
            6 => picture(&part(f, n)?, t),
            _ => f.seek(SeekFrom::Current(n as i64)).ok().map(|_| ()),
        };
        if h[0] & 0x80 != 0 {
            return Some(());
        }
    }
}

fn picture(b: &[u8], t: &mut Tags) -> Option<()> {
    let long = |at: usize| Some(be(b.get(at..at + 4)?));
    let mut at = 8usize.checked_add(long(4)?)?;
    at = at.checked_add(4)?.checked_add(long(at)?)?.checked_add(16)?;
    let n = long(at)?;
    if t.cover.is_none() || long(0)? == 3 {
        t.cover = Some(b.get(at + 4..(at + 4).checked_add(n)?)?.to_vec());
    }
    Some(())
}

/// Name=value, as in FLAC, Vorbis, and Opus.
fn comments(b: &[u8], t: &mut Tags) -> Option<()> {
    let long = |at: usize| Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?) as usize);
    let mut at = 4usize.checked_add(long(0)?)?;
    let many = long(at)?;
    at += 4;
    for _ in 0..many.min(100_000) {
        let n = long(at)?;
        let c = b.get(at + 4..(at + 4).checked_add(n)?)?;
        at += 4 + n;
        let Some(cut) = c.iter().position(|c| *c == b'=') else { continue };
        let (name, v) = (c[..cut].to_ascii_uppercase(), &c[cut + 1..]);
        let words = || String::from_utf8_lossy(v).trim().to_string();
        match &name[..] {
            b"TITLE" => t.title = words(),
            b"ARTIST" if t.artist.is_empty() => t.artist = words(),
            b"ARTIST" => t.artist = format!("{}, {}", t.artist, words()),
            b"ALBUM" => t.album = words(),
            b"LYRICS" | b"SYNCEDLYRICS" | b"UNSYNCEDLYRICS" if t.words.as_ref().is_none_or(|w| !w.starts_with('[')) => {
                t.words = Some(words());
            }
            b"METADATA_BLOCK_PICTURE" => {
                picture(&crate::doc::markdown::unbase64(&String::from_utf8_lossy(v)), t);
            }
            _ => {}
        }
    }
    Some(())
}

/// The second packet has the comments. It may go over many pages.
fn ogg(f: &mut File, t: &mut Tags) -> Option<()> {
    let (mut packet, mut number) = (vec![], 0);
    loop {
        let h = part(f, 27)?;
        if !h.starts_with(b"OggS") {
            return None;
        }
        for n in part(f, h[26] as u64)? {
            packet.extend(part(f, n as u64)?);
            if packet.len() as u64 > MOST {
                return None;
            }
            if n < 255 {
                if number == 1 {
                    let skip = if packet.starts_with(b"OpusTags") {
                        8
                    } else if packet.starts_with(b"\x03vorbis") {
                        7
                    } else {
                        return flac_in_ogg(&packet, t);
                    };
                    return comments(&packet[skip..], t);
                }
                number += 1;
                packet.clear();
            }
        }
    }
}

fn flac_in_ogg(packet: &[u8], t: &mut Tags) -> Option<()> {
    (packet.first()? & 0x7f == 4).then(|| comments(packet.get(4..)?, t))?
}

fn mp4(f: &mut File, mut at: u64, end: u64, deep: u8, t: &mut Tags) -> Option<()> {
    while at + 8 <= end {
        f.seek(SeekFrom::Start(at)).ok()?;
        let h = part(f, 8)?;
        let (mut n, mut head) = (be(&h[..4]) as u64, 8);
        if n == 1 {
            (n, head) = (be(&part(f, 8)?) as u64, 16);
        } else if n == 0 {
            n = end - at;
        }
        if n < head || at.checked_add(n)? > end {
            return None;
        }
        let (from, to, name) = (at + head, at + n, &h[4..8]);
        match (deep, name) {
            (0, b"moov") | (1, b"udta") | (3, b"ilst") => mp4(f, from, to, deep + 1, t),
            (2, b"meta") => mp4(f, from + 4, to, 3, t),
            (4, b"covr" | b"\xa9nam" | b"\xa9ART" | b"\xa9alb" | b"\xa9lyr") => part(f, to - from).and_then(|b| {
                // One "data" box: its head, what it is, and the country.
                let v = b.get(16..be(b.get(..4)?).min(b.len()))?;
                let words = || String::from_utf8_lossy(v).trim().replace('\r', "\n");
                match name {
                    b"covr" => t.cover = Some(v.to_vec()),
                    b"\xa9nam" => t.title = words(),
                    b"\xa9ART" => t.artist = words(),
                    b"\xa9alb" => t.album = words(),
                    _ => t.words = Some(words()),
                }
                Some(())
            }),
            _ => None,
        };
        at = to;
    }
    Some(())
}

/// The lines of an .lrc file with the second at which each begins. Empty when there are no times in it.
pub fn timed(words: &str) -> Vec<(f64, String)> {
    let mut all = vec![];
    let mut later = 0.0;
    for l in words.lines() {
        let (mut rest, mut times) = (l.trim(), vec![]);
        while let Some((tag, after)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
            if let Some(ms) = tag.strip_prefix("offset:") {
                later = ms.trim().parse::<f64>().unwrap_or(0.0) / 1000.0;
            }
            let time = tag.split_once(':').and_then(|(m, s)| {
                Some(m.trim().parse::<u32>().ok()? as f64 * 60.0 + s.trim().replace(':', ".").parse::<f64>().ok()?)
            });
            let Some(time) = time.filter(|t| t.is_finite()) else { break };
            times.push(time);
            rest = after.trim();
        }
        // Times of single words inside a line are left out.
        let mut text = String::new();
        let mut inside = false;
        for c in rest.chars() {
            match c {
                '<' => inside = true,
                '>' if inside => inside = false,
                c if !inside => text.push(c),
                _ => {}
            }
        }
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        all.extend(times.into_iter().map(|t| ((t - later).max(0.0), text.clone())));
    }
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(data: &[u8], name: &str) -> Tags {
        let p = std::env::temp_dir().join(format!("oddviewer-tags-{}-{name}", std::process::id()));
        std::fs::write(&p, data).unwrap();
        let t = read(&p);
        let _ = std::fs::remove_file(&p);
        t
    }

    fn id3(frames: &[(&str, Vec<u8>)]) -> Vec<u8> {
        let all: Vec<u8> = frames
            .iter()
            .flat_map(|(n, d)| [n.as_bytes(), &(d.len() as u32).to_be_bytes(), &[0, 0], d].concat())
            .collect();
        let n = all.len() as u32;
        let size = [(n >> 21) as u8, (n >> 14 & 127) as u8, (n >> 7 & 127) as u8, (n & 127) as u8];
        [&b"ID3\x03\0\0"[..], &size, &all, &[0xff, 0xfb, 0, 0]].concat()
    }

    #[test]
    fn an_mp3_says_what_it_is() {
        let wide: Vec<u8> = "\u{feff}Söng".encode_utf16().flat_map(u16::to_le_bytes).collect();
        let sync =
            [&b"\0eng\x02\x01\0"[..], b"a\0\0\0\0\0\nb\0\0\0\x03\xe8\nc\0\0\x01\x11\x70\nd\0\0\x01\x24\xf8"].concat();
        let d = id3(&[
            ("TIT2", [&[1][..], &wide].concat()),
            ("TPE1", b"\0Me".to_vec()),
            ("APIC", b"\0image/png\0\x04\0back".to_vec()),
            ("APIC", b"\0image/png\0\x03\0front".to_vec()),
            ("SYLT", sync),
        ]);
        let t = of(&d, "a.mp3");
        assert_eq!(
            (&t.title[..], &t.artist[..], t.cover.as_deref(), t.sure),
            ("Söng", "Me", Some(&b"front"[..]), true)
        );
        let w = timed(&t.words.unwrap());
        assert_eq!(
            w.iter().map(|w| (w.0, &w.1[..])).collect::<Vec<_>>(),
            [(0.0, "a"), (1.0, "b"), (70.0, "c"), (75.0, "d")]
        );
        // Cut off anywhere, it says less but never falls over.
        for n in 0..d.len() {
            of(&d[..n], "cut.mp3");
        }
    }

    #[test]
    fn words_with_times() {
        let t = timed("[ti:x]\n[00:12.50]One <00:13.0>two\n[01:02.00][00:20.1] again\nno time\n[00:30.00]\n");
        assert_eq!(
            t,
            [(12.5, "One two".into()), (20.1, "again".into()), (30.0, String::new()), (62.0, "again".into())]
        );
        assert!(timed("Only\nwords").is_empty());
    }
}
