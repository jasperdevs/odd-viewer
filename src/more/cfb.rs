//! The container of the old Office, of Outlook, and of installers: a small file system in one file.

use super::*;

pub const SIGN: &[u8] = b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1";

const END: u32 = 0xffff_fffa;
const NONE: u32 = 0xffff_ffff;

pub struct Entry {
    pub name: String,
    /// 1 is a folder, 2 a file, 5 the root.
    pub kind: u8,
    left: u32,
    right: u32,
    child: u32,
    start: u32,
    pub size: u64,
}

pub struct Cfb<'a> {
    from: &'a Source,
    sector: usize,
    small: usize,
    limit: u64,
    fat: Vec<u32>,
    small_fat: Vec<u32>,
    pub entries: Vec<Entry>,
    root: Vec<u8>,
}

/// The sectors that follow each other. One that comes twice would never end.
fn chain(fat: &[u32], start: u32) -> Vec<u32> {
    let mut out = vec![];
    let mut now = start;
    while now < END && out.len() <= fat.len() {
        out.push(now);
        now = fat.get(now as usize).copied().unwrap_or(NONE);
    }
    out
}

impl<'a> Cfb<'a> {
    pub fn open(from: &'a Source) -> Option<Cfb<'a>> {
        let head = from.get(0, 512)?;
        if !head.starts_with(SIGN) {
            return None;
        }
        let sector = 1usize << le16(&head, 30).filter(|s| *s == 9 || *s == 12)?;
        let small = 1usize << le16(&head, 32).filter(|s| (4..=9).contains(s))?;
        let most = (from.len() / sector as u64) as usize + 1;
        let mut c = Cfb {
            from,
            sector,
            small,
            limit: le32(&head, 56)? as u64,
            fat: vec![],
            small_fat: vec![],
            entries: vec![],
            root: vec![],
        };
        let mut places: Vec<u32> = head[76..512].chunks_exact(4).filter_map(|b| le32(b, 0)).collect();
        let (mut more, mut seen) = (le32(&head, 68)?, 0);
        while more < END && seen < most {
            let s = c.read(more, 1)?;
            places.extend(s[..sector - 4].chunks_exact(4).filter_map(|b| le32(b, 0)));
            more = le32(&s, sector - 4)?;
            seen += 1;
        }
        for p in places.into_iter().filter(|p| *p < END).take(most / (sector / 4) + 1) {
            let s = c.read(p, 1)?;
            c.fat.extend(s.chunks_exact(4).filter_map(|b| le32(b, 0)));
        }
        let small = c.stream(le32(&head, 60)?, u64::MAX);
        c.small_fat = small.chunks_exact(4).filter_map(|b| le32(b, 0)).collect();
        for e in c.stream(le32(&head, 48)?, u64::MAX).chunks_exact(128) {
            let n = (le16(e, 64)? as usize).min(64);
            c.entries.push(Entry {
                name: wide(&e[..n]),
                kind: e[66],
                left: le32(e, 68)?,
                right: le32(e, 72)?,
                child: le32(e, 76)?,
                start: le32(e, 116)?,
                // The upper half is not always clean in files with small sectors.
                size: if sector == 512 { le32(e, 120)? as u64 } else { le64(e, 120)? },
            });
        }
        let r = c.entries.first()?;
        c.root = c.stream(r.start, r.size);
        Some(c)
    }

    fn read(&self, sector: u32, many: usize) -> Option<Vec<u8>> {
        // The last one may be cut off.
        let mut d = self.from.some((sector as u64 + 1) * self.sector as u64, many * self.sector);
        (!d.is_empty()).then(|| {
            d.resize(many * self.sector, 0);
            d
        })
    }

    fn stream(&self, start: u32, size: u64) -> Vec<u8> {
        let size = size.min(self.from.len());
        let all = chain(&self.fat, start);
        let need = (size as usize).div_ceil(self.sector).min(all.len());
        let mut out = Vec::new();
        let mut i = 0;
        while i < need {
            // Most lie side by side and are read at once.
            let mut n = 1;
            while i + n < need && all[i + n] == all[i] + n as u32 && n < 4096 {
                n += 1;
            }
            let Some(d) = self.read(all[i], n) else { break };
            out.extend(d);
            i += n;
        }
        out.truncate(size as usize);
        out
    }

    pub fn data(&self, entry: usize) -> Vec<u8> {
        let Some(e) = self.entries.get(entry).filter(|e| e.kind == 2) else { return vec![] };
        if e.size >= self.limit {
            return self.stream(e.start, e.size);
        }
        let mut out = vec![];
        for s in chain(&self.small_fat, e.start) {
            let Some(d) = cut(&self.root, s as usize * self.small, self.small) else { break };
            out.extend(d);
            if out.len() as u64 >= e.size {
                break;
            }
        }
        out.truncate(e.size as usize);
        out
    }

    /// What is in a folder. 0 is the root.
    pub fn inside(&self, folder: usize) -> Vec<usize> {
        let mut seen = vec![false; self.entries.len()];
        let mut open = vec![self.entries.get(folder).map_or(NONE, |e| e.child)];
        let mut out = vec![];
        while let Some(i) = open.pop() {
            let i = i as usize;
            if i < seen.len() && !std::mem::replace(&mut seen[i], true) {
                out.push(i);
                open.extend([self.entries[i].left, self.entries[i].right]);
            }
        }
        out.sort();
        out
    }

    pub fn find(&self, folder: usize, name: &str) -> Option<usize> {
        self.inside(folder).into_iter().find(|i| self.entries[*i].name.eq_ignore_ascii_case(name))
    }

    pub fn named(&self, folder: usize, name: &str) -> Option<Vec<u8>> {
        self.find(folder, name).map(|i| self.data(i))
    }
}

/// The title, the author, and more that every such file can say about itself, by number.
pub fn summary(c: &Cfb) -> Vec<(u32, String)> {
    let go = || {
        let d = c.named(0, "\u{5}SummaryInformation")?;
        let at = le32(&d, 44)? as usize;
        let set = d.get(at..)?;
        let mut out = vec![];
        for i in 0..le32(set, 4)?.min(100) as usize {
            let (id, off) = (le32(set, 8 + i * 8)?, le32(set, 12 + i * 8)? as usize);
            let words = match le32(set, off) {
                Some(30) => cut(set, off.saturating_add(8), le32(set, off + 4)? as usize).map(narrow),
                Some(31) => cut(set, off.saturating_add(8), le32(set, off + 4)? as usize * 2).map(wide),
                Some(64) => le64(set, off + 4).map(file_time),
                _ => None,
            };
            out.extend(words.map(|w| (id, w)).filter(|w| !w.1.trim().is_empty()));
        }
        Some(out)
    };
    go().unwrap_or_default()
}

/// An installer: what it says it installs.
pub fn about(s: &Source) -> Result<Vec<Block>, String> {
    let c = Cfb::open(s).ok_or(DAMAGED)?;
    let all = summary(&c);
    let get = |n: u32| all.iter().find(|a| a.0 == n).map(|a| a.1.clone()).unwrap_or_default();
    let title = [get(3), get(2)].into_iter().find(|t| !t.is_empty()).unwrap_or("Installer".into());
    // "x64;1033" are the kind of PC and the languages.
    let made_for = get(7).split(';').next().unwrap_or("").to_string();
    let made_for = match made_for.as_str() {
        "x64" | "AMD64" => "64-bit Windows (x64)".to_string(),
        "Intel" => "32-bit Windows (x86)".into(),
        "Arm64" => "Windows on ARM (ARM64)".into(),
        _ => made_for,
    };
    Ok(vec![
        heading(1, &title),
        text("This is an installer. OddViewer only says what it is and never starts it."),
        facts(vec![
            ("Made by", get(4)),
            ("About", get(6)),
            ("For", made_for),
            ("Made on", get(12)),
            ("Made with", get(18)),
            ("Size", crate::files::size_words(s.len())),
        ]),
    ])
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Writes a small file of this kind. A name with a / is in a folder.
    pub fn make(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
        struct E(String, u8, u32, u32, u32, usize);
        let mut all = vec![E("Root Entry".into(), 5, NONE, NONE, 0xffff_fffe, 0)];
        let mut data: Vec<u8> = vec![];
        let mut fat: Vec<u32> = vec![];
        let hang = |all: &mut Vec<E>, parent: usize, e: E| {
            let n = all.len() as u32;
            all.push(e);
            // As a chain to the right, which is a poor tree but a valid one.
            let mut at = all[parent].3;
            if at == NONE {
                all[parent].3 = n;
                return n as usize;
            }
            while all[at as usize].2 != NONE {
                at = all[at as usize].2;
            }
            all[at as usize].2 = n;
            n as usize
        };
        for (name, d) in files {
            let (folder, name) = name.rsplit_once('/').unwrap_or(("", name));
            let mut parent = 0;
            if !folder.is_empty() {
                parent = all
                    .iter()
                    .position(|e| e.0 == folder)
                    .unwrap_or_else(|| hang(&mut all, 0, E(folder.into(), 1, NONE, NONE, 0, 0)));
            }
            let n = d.len().div_ceil(512);
            let start = if n == 0 { 0xffff_fffe } else { fat.len() as u32 };
            for i in 0..n {
                fat.push(if i + 1 == n { 0xffff_fffe } else { fat.len() as u32 + 1 });
            }
            data.extend(d);
            data.resize(data.len().next_multiple_of(512), 0);
            hang(&mut all, parent, E(name.into(), 2, NONE, NONE, start, d.len()));
        }
        let folder_at = fat.len() as u32;
        let n = (all.len() * 128).div_ceil(512);
        for i in 0..n {
            fat.push(if i + 1 == n { 0xffff_fffe } else { fat.len() as u32 + 1 });
        }
        for e in &all {
            let mut b: Vec<u8> = e.0.encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
            let n = b.len() + 2;
            b.resize(64, 0);
            b.extend((n as u16).to_le_bytes());
            b.extend([e.1, 1]);
            for v in [NONE, e.2, e.3] {
                b.extend(v.to_le_bytes());
            }
            b.resize(116, 0);
            b.extend(e.4.to_le_bytes());
            b.extend((e.5 as u64).to_le_bytes());
            data.extend(b);
        }
        data.resize(data.len().next_multiple_of(512), 0);
        let fat_at = fat.len();
        let n = (fat.len() + 4).div_ceil(127);
        fat.extend(std::iter::repeat_n(0xffff_fffd, n));
        fat.resize(n * 128, NONE);
        data.extend(fat.iter().flat_map(|f| f.to_le_bytes()));
        let mut head = SIGN.to_vec();
        head.resize(24, 0);
        for v in [0x3eu16, 3, 0xfffe, 9, 6] {
            head.extend(v.to_le_bytes());
        }
        head.resize(44, 0);
        // How many tables, where the folder is, nothing, from which size on it is in large sectors.
        for v in [n as u32, folder_at, 0, 0, 0xffff_fffe, 0, 0xffff_fffe, 0] {
            head.extend(v.to_le_bytes());
        }
        for i in 0..109 {
            head.extend(if i < n { (fat_at + i) as u32 } else { NONE }.to_le_bytes());
        }
        head.extend(data);
        head
    }

    #[test]
    fn a_container() {
        let d = make(&[("a", b"one".to_vec()), ("in/b", vec![7; 1500]), ("c", vec![])]);
        let s = Source::Memory(d.clone());
        let c = Cfb::open(&s).unwrap();
        assert_eq!(c.named(0, "A").unwrap(), b"one");
        assert_eq!(c.named(c.find(0, "in").unwrap(), "b").unwrap(), [7; 1500]);
        assert_eq!(c.named(0, "b"), None);
        abuse(&d, |b| {
            let s = Source::Memory(b);
            if let Some(c) = Cfb::open(&s) {
                (0..c.entries.len()).for_each(|i| drop((c.data(i), c.inside(i))));
                summary(&c);
            }
        });
    }

    use super::super::tests::abuse;
}
