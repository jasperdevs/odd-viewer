//! The settings of programs on a Mac, in the form that is not text.

use super::*;

const DEEPEST: u8 = 40;
const MOST: usize = 100_000;
/// How many bytes of it are looked at, also when there is nothing to show for them.
const WORK: usize = 256 << 20;

struct Reader<'a> {
    d: &'a [u8],
    offset: usize,
    wide: usize,
    table: usize,
    many: usize,
    left: usize,
    out: Vec<Block>,
}

fn number(d: &[u8]) -> u64 {
    d.iter().fold(0, |v, b| v << 8 | *b as u64)
}

pub fn blocks(d: &[u8]) -> Option<Vec<Block>> {
    let end = d.len().checked_sub(32).filter(|_| d.starts_with(b"bplist00"))?;
    let t = &d[end..];
    let mut r = Reader {
        d,
        offset: t[6].clamp(1, 8) as usize,
        wide: t[7].clamp(1, 8) as usize,
        table: number(&t[24..32]) as usize,
        many: number(&t[8..16]) as usize,
        left: WORK,
        out: vec![],
    };
    r.show(number(&t[16..24]) as usize, "", 0)?;
    Some(r.out)
}

impl Reader<'_> {
    /// Where a thing begins, and after its first byte how many things are in it.
    fn at(&self, i: usize) -> Option<(u8, usize, usize)> {
        let at = self.table.checked_add(i.checked_mul(self.offset).filter(|_| i < self.many)?)?;
        let at = number(cut(self.d, at, self.offset)?) as usize;
        let b = *self.d.get(at)?;
        if b & 15 != 15 || matches!(b >> 4, 0 | 1 | 2 | 3 | 8) {
            return Some((b, at + 1, (b & 15) as usize));
        }
        let n = 1usize << (self.d.get(at + 1)? & 15).min(3);
        Some((b, at + 2 + n, number(cut(self.d, at + 2, n)?) as usize))
    }

    fn words(&self, i: usize) -> Option<String> {
        let (b, at, n) = self.at(i)?;
        let part = |n: usize| cut(self.d, at, n);
        Some(match b >> 4 {
            0 => match b {
                8 => "No",
                9 => "Yes",
                _ => "Nothing",
            }
            .into(),
            1 => (number(part(1 << (b & 15).min(3))?) as i64).to_string(),
            2 if b & 15 == 2 => f32::from_be_bytes(part(4)?.try_into().ok()?).to_string(),
            2 => f64::from_be_bytes(part(8)?.try_into().ok()?).to_string(),
            // A Mac counts from 2001.
            3 => moment(f64::from_be_bytes(part(8)?.try_into().ok()?) as i64 / 60 * 60 + 978_307_200, true, true),
            4 => {
                let d = part(n)?;
                let some: String = d.iter().take(24).map(|b| format!("{b:02x} ")).collect();
                format!("{some}{}({})", if n > 24 { "... " } else { "" }, crate::files::size_words(n as u64))
            }
            5 | 7 => String::from_utf8_lossy(part(n)?).into_owned(),
            6 => String::from_utf16_lossy(
                &part(n.checked_mul(2)?)?.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect::<Vec<_>>(),
            ),
            8 => number(part((b & 15) as usize + 1)?).to_string(),
            _ => String::new(),
        })
    }

    fn show(&mut self, i: usize, name: &str, deep: u8) -> Option<()> {
        // It can hold itself, or the same thing a million times.
        if deep > DEEPEST || self.out.len() > MOST {
            return None;
        }
        self.left = self.left.checked_sub(64 + name.len())?;
        let (b, at, n) = self.at(i)?;
        let list = matches!(b >> 4, 10 | 12 | 13);
        let mut words = vec![];
        if !name.is_empty() {
            words.push(Run { text: name.into(), style: Style { bold: true, ..Default::default() }, link: None });
        }
        let what = match b >> 4 {
            13 => {
                if n == 0 {
                    "nothing in it".to_string()
                } else {
                    String::new()
                }
            }
            10 | 12 => format!("{n} {}", if n == 1 { "entry" } else { "entries" }),
            _ => self.words(i)?,
        };
        self.left = self.left.checked_sub(what.len())?;
        if !what.is_empty() {
            words.extend(runs(&format!("{}{what}", if name.is_empty() { "" } else { "  " })));
        }
        if !words.is_empty() {
            self.out.push(Block::Text(deep.saturating_sub(1), String::new(), words));
        }
        if !list {
            return Some(());
        }
        let d = self.d;
        let refs = cut(d, at, n.checked_mul(self.wide * if b >> 4 == 13 { 2 } else { 1 })?)?;
        let wide = self.wide;
        let one = |k: usize| number(&refs[k * wide..][..wide]) as usize;
        for k in 0..n {
            let (name, value) =
                if b >> 4 == 13 { (self.words(one(k))?, one(n + k)) } else { ((k + 1).to_string(), one(k)) };
            self.show(value, &name, deep + 1)?;
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{abuse, words};
    use super::*;

    #[test]
    fn settings_of_a_mac() {
        // {"a": 5, "b": [true, "é"]}
        let mut d = b"bplist00".to_vec();
        let parts: [&[u8]; 7] =
            [&[0xd2, 1, 2, 3, 4], b"\x51a", b"\x51b", &[0x10, 5], &[0xa2, 5, 6], &[9], &[0x61, 0, 0xe9]];
        let mut places = vec![];
        for p in parts {
            places.push(d.len() as u8);
            d.extend(p);
        }
        let table = d.len() as u64;
        d.extend(places);
        d.extend([0, 0, 0, 0, 0, 0, 1, 1]);
        for v in [7u64, 0, table] {
            d.extend(v.to_be_bytes());
        }
        assert_eq!(words(&blocks(&d).unwrap()), "a  5\n\nb  2 entries\n\n  1  Yes\n\n  2  \u{e9}");
        abuse(&d, |b| drop(blocks(&b)));
        // A list that is inside itself ends too.
        let mut own = d.clone();
        own[23] = 4;
        blocks(&own);
    }

    #[test]
    fn nothing_in_nothing_ends() {
        // 39 lists, each with the next one in it twice, and not one of them has a name.
        let mut d = b"bplist00".to_vec();
        let mut places = vec![];
        for i in 0..39u8 {
            places.push(d.len() as u8);
            d.extend([0xd2, 39, 39, i + 1, i + 1]);
        }
        places.push(d.len() as u8);
        d.push(0x50);
        let table = d.len() as u64;
        d.extend(&places);
        d.extend([0, 0, 0, 0, 0, 0, 1, 1]);
        for v in [40u64, 0, table] {
            d.extend(v.to_be_bytes());
        }
        assert!(blocks(&d).is_none());
    }
}
