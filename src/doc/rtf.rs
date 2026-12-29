//! Rich text, from WordPad and many older programs.

use super::*;

#[derive(Clone, Copy, Default)]
struct State {
    style: Style,
    hidden: bool,
    /// How many letters stand behind a \u for programs that don't know it.
    skip: u8,
}

pub fn read(d: &[u8]) -> Option<Vec<Block>> {
    if !d.starts_with(b"{\\rtf") {
        return None;
    }
    let mut set = encoding_rs::WINDOWS_1252;
    let mut out = vec![];
    let mut runs = Runs::default();
    let mut stack = vec![State { skip: 1, ..Default::default() }];
    let mut bytes: Vec<u8> = vec![];
    let mut wide: Vec<u16> = vec![];
    let (mut i, mut skip) = (0, 0u8);
    let mut fresh = false;
    macro_rules! flush {
        () => {{
            let s = *stack.last().unwrap();
            if !bytes.is_empty() {
                let t = set.decode_without_bom_handling(&bytes).0.into_owned();
                if !s.hidden {
                    runs.add(&t, s.style, None);
                }
                bytes.clear();
            }
            if !wide.is_empty() {
                if !s.hidden {
                    runs.add(&String::from_utf16_lossy(&wide), s.style, None);
                }
                wide.clear();
            }
        }};
    }
    while i < d.len() {
        match d[i] {
            b'{' => {
                flush!();
                if stack.len() < 5000 {
                    stack.push(*stack.last().unwrap());
                }
                fresh = true;
                i += 1;
                continue;
            }
            b'}' => {
                flush!();
                if stack.len() > 1 {
                    stack.pop();
                }
                i += 1;
            }
            b'\\' => {
                i += 1;
                let Some(c) = d.get(i).copied() else { break };
                if !c.is_ascii_alphabetic() {
                    i += 1;
                    match c {
                        b'\'' => {
                            let h = d
                                .get(i..i + 2)
                                .and_then(|h| std::str::from_utf8(h).ok())
                                .and_then(|h| u8::from_str_radix(h, 16).ok());
                            i = (i + 2).min(d.len());
                            if skip > 0 {
                                skip -= 1;
                            } else if let Some(h) = h {
                                if !wide.is_empty() {
                                    flush!();
                                }
                                bytes.push(h);
                            }
                        }
                        // Only for programs that know what comes.
                        b'*' => stack.last_mut().unwrap().hidden = true,
                        b'~' => bytes.push(b' '),
                        b'\\' | b'{' | b'}' => bytes.push(c),
                        b'\n' | b'\r' => {
                            flush!();
                            end(&mut runs, &mut out);
                        }
                        _ => {}
                    }
                    fresh = false;
                    continue;
                }
                let from = i;
                while i < d.len() && d[i].is_ascii_alphabetic() {
                    i += 1;
                }
                let word = &d[from..i];
                let from = i;
                if d.get(i) == Some(&b'-') {
                    i += 1;
                }
                while i < d.len() && d[i].is_ascii_digit() {
                    i += 1;
                }
                let n: Option<i32> = std::str::from_utf8(&d[from..i]).ok().and_then(|s| s.parse().ok());
                if d.get(i) == Some(&b' ') {
                    i += 1;
                }
                let on = n != Some(0);
                if word != b"u" {
                    flush!();
                }
                let s = stack.last_mut().unwrap();
                match word {
                    b"fonttbl" | b"colortbl" | b"stylesheet" | b"info" | b"pict" | b"header" | b"footer"
                    | b"object" | b"listtable" | b"themedata" | b"datastore" | b"latentstyles" | b"generator"
                        if fresh || word == b"pict" =>
                    {
                        s.hidden = true
                    }
                    b"b" => s.style.bold = on,
                    b"i" => s.style.italic = on,
                    b"ul" => s.style.under = on,
                    b"ulnone" => s.style.under = false,
                    b"strike" => s.style.strike = on,
                    b"plain" => s.style = Style::default(),
                    b"uc" => s.skip = n.unwrap_or(1).clamp(0, 9) as u8,
                    b"ansicpg" => {
                        set = match n {
                            Some(1250) => encoding_rs::WINDOWS_1250,
                            Some(1251) => encoding_rs::WINDOWS_1251,
                            Some(1253) => encoding_rs::WINDOWS_1253,
                            Some(1254) => encoding_rs::WINDOWS_1254,
                            Some(932) => encoding_rs::SHIFT_JIS,
                            Some(936) => encoding_rs::GBK,
                            Some(949) => encoding_rs::EUC_KR,
                            Some(950) => encoding_rs::BIG5,
                            _ => encoding_rs::WINDOWS_1252,
                        }
                    }
                    b"u" => {
                        let skips = s.skip;
                        if !bytes.is_empty() {
                            flush!();
                        }
                        wide.push(n.unwrap_or(63) as u16);
                        skip = skips;
                    }
                    b"par" | b"sect" | b"page" | b"row" => end(&mut runs, &mut out),
                    b"line" => add(&mut runs, s, "\n"),
                    b"tab" | b"cell" => add(&mut runs, s, "\t"),
                    b"bullet" => add(&mut runs, s, "\u{2022}"),
                    b"emdash" => add(&mut runs, s, "\u{2014}"),
                    b"endash" => add(&mut runs, s, "\u{2013}"),
                    b"lquote" => add(&mut runs, s, "\u{2018}"),
                    b"rquote" => add(&mut runs, s, "\u{2019}"),
                    b"ldblquote" => add(&mut runs, s, "\u{201c}"),
                    b"rdblquote" => add(&mut runs, s, "\u{201d}"),
                    // Pictures as bytes can hold brackets that mean nothing.
                    b"bin" => i = i.saturating_add(n.unwrap_or(0).max(0) as usize),
                    _ => {}
                }
                fresh = false;
                continue;
            }
            b'\r' | b'\n' => {
                i += 1;
                continue;
            }
            c => {
                i += 1;
                if skip > 0 {
                    skip -= 1;
                } else {
                    if !wide.is_empty() {
                        flush!();
                    }
                    bytes.push(c);
                }
            }
        }
        fresh = false;
    }
    flush!();
    end(&mut runs, &mut out);
    Some(out)
}

fn add(runs: &mut Runs, s: &State, t: &str) {
    if !s.hidden {
        runs.add(t, s.style, None);
    }
}

fn end(runs: &mut Runs, out: &mut Vec<Block>) {
    if !runs.is_empty() {
        out.push(Block::Text(0, String::new(), runs.take()));
    } else {
        runs.0.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rich_text() {
        let d = b"{\\rtf1\\ansi\\ansicpg1252{\\fonttbl{\\f0 Arial;}}{\\*\\x hidden}\\b Bold\\b0  and \\'e9 \\u8364 ?\\par two\\par}";
        let b = read(d).unwrap();
        assert_eq!(b.len(), 2);
        assert!(
            matches!(&b[0], Block::Text(_, _, r) if plain(r) == "Bold and \u{e9} \u{20ac}" && r[0].style.bold),
            "{b:?}"
        );
        for cut in 0..d.len() {
            read(&d[..cut]);
        }
    }
}
