//! Plays MIDI files, which hold notes and no sound. The sounds of the instruments come from the ones that Windows
//! has itself, and the whole song is written as a WAV that the player can play like every other.

use rayon::prelude::*;
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

pub const ENDINGS: &str = "mid midi kar rmi";

const RATE: f64 = 44100.0;
/// The volume and the pitch are worked out once for so many samples.
const STEP: usize = 64;
/// So much is made at once, with all processors.
const PART: usize = 1024 * STEP;
const LONGEST: f64 = 3600.0;
/// The sound after the last note.
const TAIL: f64 = 6.0;
const LARGEST: u64 = 32 << 20;
const MOST_NOTES: usize = 2_000_000;
/// All notes together may take so many samples. A song of an hour then has fewer at the same time.
const MOST_WORK: u64 = 4 << 30;
/// How long a sound takes that is cut off, in samples.
const CUT: u64 = 256;
const NEVER: u64 = u64::MAX;

pub fn is_midi(path: &Path) -> bool {
    let Ok(h) = crate::files::head(path, 64) else { return false };
    let named = crate::files::in_list(ENDINGS, &crate::files::ends_with(path));
    starts_like_one(&h) || (named && crate::files::kind_by_content(&h) != crate::files::Kind::Audio)
}

pub fn starts_like_one(head: &[u8]) -> bool {
    head.starts_with(b"MThd") || (head.starts_with(b"RIFF") && head.get(8..12) == Some(b"RMID"))
}

/// Writes the song as a WAV into the temporary folder and says where it is.
pub fn to_wav(path: &Path) -> Result<PathBuf, String> {
    // The last few are kept, for going back and forth.
    static MADE: Mutex<VecDeque<PathBuf>> = Mutex::new(VecDeque::new());
    static NUMBER: AtomicU32 = AtomicU32::new(0);
    let folder = crate::archive::folder_for(path);
    let to = folder.join("song.wav");
    if to.is_file() {
        return Ok(to);
    }
    let data = read(path)?;
    let half = folder.join(format!("{}.half", NUMBER.fetch_add(1, Ordering::Relaxed)));
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let made = safely(|| {
        let bank = Bank::of_windows();
        let song = plan(&data, &bank)?;
        let trouble = |e: std::io::Error| match e.raw_os_error() {
            Some(112) => "There is not enough room on the drive.".to_string(),
            _ => "The sound can't be written into the temporary folder.".to_string(),
        };
        std::fs::create_dir_all(&folder).map_err(trouble)?;
        let f = File::create(&half).map_err(trouble)?;
        render(&song, &bank, &name, BufWriter::with_capacity(1 << 20, f)).map_err(trouble)
    });
    if let Err(why) = made {
        let _ = std::fs::remove_file(&half);
        return Err(why);
    }
    if std::fs::rename(&half, &to).is_err() {
        // It was made twice at the same time, and the other one plays already.
        let _ = std::fs::remove_file(&half);
        if !to.is_file() {
            return Err("The sound can't be written into the temporary folder.".into());
        }
    }
    let mut made = MADE.lock().unwrap_or_else(|e| e.into_inner());
    made.retain(|p| *p != to);
    made.push_back(to.clone());
    if made.len() > 4
        && let Some(old) = made.pop_front()
    {
        let _ = std::fs::remove_file(old);
    }
    Ok(to)
}

/// How long it is, without making the sound.
pub fn seconds(path: &Path) -> Result<f64, String> {
    let data = read(path)?;
    safely(|| Ok(plan(&data, &Bank::of_windows())?.length as f64 / RATE))
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    let why = |e: std::io::Error| crate::picture::decode::why(&e);
    if std::fs::metadata(path).map_err(why)?.len() > LARGEST {
        return Err("The song is too large to play.".into());
    }
    std::fs::read(path).map_err(why)
}

fn safely<T>(what: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(what))
        .unwrap_or_else(|_| Err(crate::picture::decode::DAMAGED.into()))
}

// ------------------------------------------------------------ the notes in the file

#[derive(Clone, Copy, Debug, PartialEq)]
enum What {
    /// The first byte and the two after it.
    Say(u8, u8, u8),
    /// Millionths of a second for a quarter.
    Tempo(u32),
    /// Volume of everything, 0 to 127.
    Master(u8),
    /// Whether a channel has drums.
    Drums(u8, bool),
    Reset,
}

struct Score {
    events: Vec<(u64, What)>,
    /// Ticks in a quarter, or in a second.
    ticks: f64,
    by_clock: bool,
    title: Option<String>,
}

struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn byte(&mut self) -> Option<u8> {
        let (b, rest) = self.0.split_first()?;
        self.0 = rest;
        Some(*b)
    }
    /// Less than asked for when the file is cut off.
    fn take(&mut self, n: usize) -> &'a [u8] {
        let (a, b) = self.0.split_at(n.min(self.0.len()));
        self.0 = b;
        a
    }
    /// A number that has as many bytes as it needs.
    fn number(&mut self) -> Option<u32> {
        let mut v = 0;
        for _ in 0..4 {
            let b = self.byte()?;
            v = v << 7 | (b & 127) as u32;
            if b < 128 {
                break;
            }
        }
        Some(v)
    }
}

fn big(b: &[u8]) -> usize {
    b.iter().fold(0, |v, c| v << 8 | *c as usize)
}

fn score(data: &[u8]) -> Result<Score, String> {
    let damaged = || crate::picture::decode::DAMAGED.to_string();
    // It can lie in a RIFF, or behind what an old Mac put in front.
    let at = memchr::memmem::find(data, b"MThd").ok_or_else(damaged)?;
    let mut b = Bytes(&data[at + 4..]);
    let long = big(b.take(4));
    let head = b.take(long);
    if head.len() < 6 {
        return Err(damaged());
    }
    let (one_by_one, d) = (big(&head[..2]) == 2, big(&head[4..6]));
    let by_clock = d & 0x8000 != 0;
    let ticks = if by_clock { (256 - (d >> 8)) as f64 * (d & 255).max(1) as f64 } else { d.max(1) as f64 };
    let mut s = Score { events: vec![], ticks, by_clock, title: None };
    let mut from = 0;
    while b.0.len() > 8 {
        let name = b.take(4);
        let long = big(b.take(4));
        let part = b.take(long);
        if name == b"MTrk" {
            let end = track(part, from, &mut s);
            if one_by_one {
                from = end;
            }
        }
    }
    // Those at the same time stay in the order of the file.
    s.events.sort_by_key(|e| e.0);
    Ok(s)
}

/// Reads until something is wrong. What was before that still plays.
fn track(data: &[u8], from: u64, s: &mut Score) -> u64 {
    let mut b = Bytes(data);
    let (mut at, mut last) = (from, 0u8);
    let mut one = || -> Option<bool> {
        at += b.number()? as u64;
        let mut first = b.byte()?;
        let mut data = None;
        if first < 128 {
            // The same command as before is not written again.
            data = Some(first);
            first = last;
        }
        match first {
            0..128 => return None,
            128..0xf0 => {
                last = first;
                let one = data.or_else(|| b.byte())? & 127;
                let two = if matches!(first >> 4, 0xc | 0xd) { 0 } else { b.byte()? & 127 };
                s.events.push((at, What::Say(first, one, two)));
            }
            0xff => {
                let kind = b.byte()?;
                let n = b.number()? as usize;
                let t = b.take(n);
                match kind {
                    0x2f => return Some(false),
                    0x51 if t.len() >= 3 => s.events.push((at, What::Tempo(big(&t[..3]) as u32))),
                    // A karaoke file has its title in a line that begins with @T.
                    1 if s.title.is_none() && t.starts_with(b"@T") => s.title = words(&t[2..]),
                    _ => {}
                }
            }
            0xf0 | 0xf7 => {
                let n = b.number()? as usize;
                match b.take(n) {
                    [0x7e, _, 9, 1..=3, ..]
                    | [0x43, _, 0x4c, 0, 0, 0x7e, ..]
                    | [0x41, _, 0x42, 0x12, 0x40, 0, 0x7f, ..] => s.events.push((at, What::Reset)),
                    [0x7f, _, 4, 1, _, v, ..] => s.events.push((at, What::Master(v & 127))),
                    [0x41, _, 0x42, 0x12, 0x40, p @ 0x10..=0x1f, 0x15, on, ..] => {
                        // Roland counts the tenth channel first.
                        let c = match p & 15 {
                            0 => 9,
                            n @ 1..=9 => n - 1,
                            n => n,
                        };
                        s.events.push((at, What::Drums(c, *on != 0)));
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        Some(true)
    };
    while one() == Some(true) {}
    at
}

fn words(b: &[u8]) -> Option<String> {
    let t = match std::str::from_utf8(b) {
        Ok(t) => t.to_string(),
        Err(_) => encoding_rs::WINDOWS_1252.decode(b).0.into_owned(),
    };
    let t: String = t.chars().filter(|c| !c.is_control()).take(200).collect();
    Some(t.trim().to_string()).filter(|t| !t.is_empty())
}

// ------------------------------------------------------------ the instruments

/// How a recorded sound is played.
#[derive(Clone, Copy, Debug)]
struct Sample {
    /// The key it was recorded at, and by how many hundredths of a key it is off.
    key: f64,
    tune: f64,
    /// In decibels.
    gain: f64,
    /// Where the part begins that is played again and again, and how long it is.
    again: Option<(usize, usize)>,
}

#[derive(Clone, Debug)]
struct Wave {
    /// Where its samples are, of 16 bits each unless `small`.
    at: std::ops::Range<usize>,
    small: bool,
    /// How many bytes from one sample to the next.
    apart: usize,
    rate: f64,
    sample: Sample,
}

/// Times are in the unit of these files: 1200 for each doubling of a second. A long way below means none.
#[derive(Clone, Copy, Debug)]
struct Shape {
    attack: f64,
    attack_by_force: f64,
    decay: f64,
    decay_by_key: f64,
    /// From 0 to 1.
    hold: f64,
    release: f64,
}

const NONE: f64 = -32768.0;
const PLAIN: Shape =
    Shape { attack: NONE, attack_by_force: 0.0, decay: NONE, decay_by_key: 0.0, hold: 1.0, release: NONE };

#[derive(Clone, Copy, Debug)]
struct Art {
    loud: Shape,
    high: Shape,
    /// What the second shape does to the pitch, in hundredths of a key.
    high_by: f64,
    /// The trembling: how often, after how long, and how much, also with the wheel.
    wave_hz: f64,
    wave_wait: f64,
    wave_pitch: f64,
    wave_pitch_wheel: f64,
    wave_gain: f64,
    /// How far apart the keys are, times 128.
    keys: f64,
    pitch: f64,
    gain: f64,
    /// -1 is left, 1 is right.
    pan: f64,
}

const NO_ART: Art = Art {
    loud: PLAIN,
    high: PLAIN,
    high_by: 0.0,
    wave_hz: 5.0,
    wave_wait: 0.0,
    wave_pitch: 0.0,
    wave_pitch_wheel: 0.0,
    wave_gain: 0.0,
    keys: 12800.0,
    pitch: 0.0,
    gain: 0.0,
    pan: 0.0,
};

#[derive(Clone, Debug)]
struct Region {
    keys: (u8, u8),
    force: (u8, u8),
    /// One of a group ends the others, as a closed hi-hat does with an open one.
    group: u8,
    wave: usize,
    sample: Sample,
    art: Art,
}

struct Bank {
    data: Vec<u8>,
    waves: Vec<Wave>,
    regions: Vec<Region>,
    /// By drums or not, bank, and number: which regions.
    instruments: HashMap<(bool, u8, u8), std::ops::Range<usize>>,
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn i32_at(b: &[u8], at: usize) -> Option<f64> {
    u32_at(b, at).map(|v| v as i32 as f64)
}

/// The boxes in a RIFF: name, where it begins, and what is in it. A list has the name of what it lists.
fn boxes(b: &[u8], mut at: usize) -> impl Iterator<Item = ([u8; 4], usize, &[u8])> {
    std::iter::from_fn(move || {
        let start = at;
        let mut name: [u8; 4] = b.get(at..at + 4)?.try_into().ok()?;
        let long = u32_at(b, at + 4)? as usize;
        at += 8;
        let mut inside = &b[at..at.saturating_add(long).min(b.len())];
        let mut first = at;
        at = at.saturating_add(long).saturating_add(long & 1);
        if &name == b"LIST" {
            name = inside.get(..4)?.try_into().ok()?;
            inside = &inside[4..];
            first += 4;
        }
        debug_assert!(first > start);
        Some((name, first, inside))
    })
}

impl Sample {
    fn read(b: &[u8]) -> Option<Sample> {
        let again = match u32_at(b, 16)? {
            0 => None,
            _ => {
                let at = u32_at(b, 0)? as usize;
                Some((u32_at(b, at.checked_add(8)?)? as usize, u32_at(b, at.checked_add(12)?)? as usize))
            }
        };
        Some(Sample {
            key: u16_at(b, 4)? as f64,
            tune: u16_at(b, 6)? as i16 as f64,
            gain: i32_at(b, 8)? / 655360.0,
            again,
        })
    }
}

impl Art {
    fn read(list: &[u8]) -> Art {
        let mut a = NO_ART;
        for (_, _, b) in boxes(list, 0).filter(|b| &b.0 == b"art1") {
            let first = u32_at(b, 0).unwrap_or(8) as usize;
            for c in b.get(first..).unwrap_or_default().chunks_exact(12) {
                let word = |i: usize| u16::from_le_bytes([c[i], c[i + 1]]);
                let v = i32_at(c, 8).unwrap_or(0.0) / 65536.0;
                match (word(0), word(2), word(4)) {
                    (0, 0, 0x104) => a.wave_hz = hertz(v).clamp(0.01, 50.0),
                    (0, 0, 0x105) => a.wave_wait = secs(v),
                    (0, 0, 0x206) => a.loud.attack = v,
                    (0, 0, 0x207) => a.loud.decay = v,
                    (0, 0, 0x209) => a.loud.release = v,
                    (0, 0, 0x20a) => a.loud.hold = (v / 1000.0).clamp(0.0, 1.0),
                    (2, 0, 0x206) => a.loud.attack_by_force = v,
                    (3, 0, 0x207) => a.loud.decay_by_key = v,
                    (0, 0, 0x30a) => a.high.attack = v,
                    (0, 0, 0x30b) => a.high.decay = v,
                    (0, 0, 0x30d) => a.high.release = v,
                    (0, 0, 0x30e) => a.high.hold = (v / 1000.0).clamp(0.0, 1.0),
                    (2, 0, 0x30a) => a.high.attack_by_force = v,
                    (3, 0, 0x30b) => a.high.decay_by_key = v,
                    (5, 0, 3) => a.high_by = v,
                    (1, 0, 3) => a.wave_pitch = v,
                    (1, 0x81, 3) => a.wave_pitch_wheel = v,
                    (1, 0, 1) => a.wave_gain = v / 10.0,
                    (3, 0, 3) => a.keys = v,
                    (0, 0, 3) => a.pitch = v,
                    (0, 0, 1) => a.gain = v / 10.0,
                    (0, 0, 4) => a.pan = (v / 500.0).clamp(-1.0, 1.0),
                    _ => {}
                }
            }
        }
        a
    }
}

/// The unit of these files into seconds.
fn secs(v: f64) -> f64 {
    if v < -16000.0 { 0.0 } else { (v / 1200.0).exp2().min(300.0) }
}

fn hertz(v: f64) -> f64 {
    440.0 * ((v - 6900.0) / 1200.0).exp2()
}

impl Bank {
    fn of_windows() -> Bank {
        let root = std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into());
        let data = std::fs::read(PathBuf::from(root).join("System32\\drivers\\gm.dls"));
        data.ok().and_then(Bank::read).unwrap_or_else(Bank::simple)
    }

    fn empty() -> Bank {
        Bank { data: vec![], waves: vec![], regions: vec![], instruments: HashMap::new() }
    }

    /// Downloadable Sounds, level 1.
    fn read(data: Vec<u8>) -> Option<Bank> {
        if !data.starts_with(b"RIFF") || data.get(8..12) != Some(b"DLS ") {
            return None;
        }
        let mut bank = Bank::empty();
        let all: Vec<_> = boxes(&data, 12).collect();
        let find = |n: &[u8; 4]| all.iter().find(|b| b.0 == *n);
        // The regions name a line in this table, and that says where the sound is.
        let mut places = HashMap::new();
        let (_, pool, inside) = find(b"wvpl")?;
        for (name, first, w) in boxes(inside, 0) {
            if &name != b"wave" {
                continue;
            }
            // The place is that of the box, which begins 12 bytes before what is in it.
            if let Some(wave) = Bank::wave(w, pool + first) {
                places.insert(first - 12, bank.waves.len());
                bank.waves.push(wave);
            }
        }
        let (_, _, table) = find(b"ptbl")?;
        let first = u32_at(table, 0)? as usize;
        let cues: Vec<Option<usize>> = table
            .get(first..)?
            .chunks_exact(4)
            .map(|c| places.get(&(u32::from_le_bytes(c.try_into().unwrap()) as usize)).copied())
            .collect();
        for (name, _, ins) in boxes(find(b"lins")?.2, 0) {
            if &name == b"ins " {
                bank.instrument(ins, &cues);
            }
        }
        bank.data = data;
        (!bank.instruments.is_empty()).then_some(bank)
    }

    fn wave(b: &[u8], start: usize) -> Option<Wave> {
        let get = |n: &[u8; 4]| boxes(b, 0).find(|x| x.0 == *n);
        let f = get(b"fmt ")?.2;
        let (kind, rate, apart, bits) = (u16_at(f, 0)?, u32_at(f, 4)?, u16_at(f, 12)? as usize, u16_at(f, 14)?);
        if kind != 1 || !matches!(bits, 8 | 16) || apart < bits as usize / 8 || !(1000..=400_000).contains(&rate) {
            return None;
        }
        let (_, at, d) = get(b"data")?;
        let plain = Sample { key: 60.0, tune: 0.0, gain: 0.0, again: None };
        let sample = get(b"wsmp").and_then(|s| Sample::read(s.2)).unwrap_or(plain);
        Some(Wave { at: start + at..start + at + d.len(), small: bits == 8, apart, rate: rate as f64, sample })
    }

    fn instrument(&mut self, b: &[u8], cues: &[Option<usize>]) -> Option<()> {
        let get = |b, n: &[u8; 4]| boxes(b, 0).find(|x| x.0 == *n).map(|x| x.2);
        let head = get(b, b"insh")?;
        let (bank, number) = (u32_at(head, 4)?, u32_at(head, 8)?);
        let art = get(b, b"lart").map(Art::read);
        let from = self.regions.len();
        for (_, _, r) in boxes(get(b, b"lrgn")?, 0).filter(|r| &r.0 == b"rgn ") {
            let mut one = || -> Option<()> {
                let h = get(r, b"rgnh")?;
                let word = |i: usize| u16_at(h, i * 2);
                let small = |i| word(i).map(|v| v.min(127) as u8);
                let wave = (*cues.get(u32_at(get(r, b"wlnk")?, 8)? as usize)?)?;
                self.regions.push(Region {
                    keys: (small(0)?, small(1)?),
                    force: (small(2)?, small(3)?),
                    group: word(5)?.min(15) as u8,
                    wave,
                    sample: get(r, b"wsmp").and_then(Sample::read).unwrap_or(self.waves[wave].sample),
                    art: get(r, b"lart").map(Art::read).or(art).unwrap_or(NO_ART),
                });
                Some(())
            };
            one();
        }
        if self.regions.len() > from {
            let key = (bank >> 31 == 1, (bank >> 8) as u8 & 127, number as u8 & 127);
            self.instruments.entry(key).or_insert(from..self.regions.len());
        }
        Some(())
    }

    /// Sounds worked out here, for a Windows that has none.
    fn simple() -> Bank {
        let mut b = Bank::empty();
        const LONG: usize = 1024;
        let add = |b: &mut Bank, s: Vec<f64>, rate: f64, key: f64, again: bool| {
            let most = s.iter().fold(1e-9f64, |a, v| a.max(v.abs()));
            let from = b.data.len();
            b.data.extend(s.iter().flat_map(|v| ((v / most * 20000.0) as i16).to_le_bytes()));
            let again = again.then_some((0, s.len()));
            let sample = Sample { key, tune: 0.0, gain: -10.0, again };
            b.waves.push(Wave { at: from..b.data.len(), small: false, apart: 2, rate, sample });
            b.waves.len() - 1
        };
        // One turn of each, from the overtones that it has.
        let tones: [fn(f64) -> f64; 5] = [
            |n| 1.0 / (n * n),
            |n| 1.0 / n,
            |n| if n % 2.0 == 1.0 { 1.0 / n } else { 0.0 },
            |n| if n == 1.0 { 1.0 } else { 0.0 },
            |n| if [1.0, 2.0, 3.0, 4.0, 6.0, 8.0].contains(&n) { 1.0 / n.sqrt() } else { 0.0 },
        ];
        let turn = std::f64::consts::TAU;
        for t in tones {
            let s = (0..LONG)
                .map(|i| (1..=16).map(|n| t(n as f64) * (turn * (n * i) as f64 / LONG as f64).sin()).sum::<f64>());
            add(&mut b, s.collect(), LONG as f64 * 440.0, 69.0, true);
        }
        let time = |s: f64| 1200.0 * s.log2();
        let plucked = |s: f64| Shape { decay: time(s), hold: 0.0, release: time(0.8), ..PLAIN };
        let held = |a: f64| Shape { attack: time(a), release: time(0.8), ..PLAIN };
        // For each eight instruments: which tone, and how it swells and fades.
        let families = [
            (0, plucked(9.0)),
            (3, plucked(6.0)),
            (4, held(0.01)),
            (0, plucked(7.0)),
            (0, plucked(8.0)),
            (1, held(0.12)),
            (1, held(0.2)),
            (1, held(0.03)),
            (2, held(0.03)),
            (3, held(0.04)),
            (2, held(0.005)),
            (1, held(0.3)),
            (0, held(0.2)),
            (1, plucked(5.0)),
            (3, plucked(3.0)),
            (3, plucked(3.0)),
        ];
        for (i, (wave, loud)) in families.into_iter().enumerate() {
            let art = Art { loud, wave_wait: 0.3, wave_pitch_wheel: 50.0, ..NO_ART };
            let from = b.regions.len();
            let sample = b.waves[wave].sample;
            b.regions.push(Region { keys: (0, 127), force: (0, 127), group: 0, wave, sample, art });
            for n in 0..8 {
                b.instruments.insert((false, 0, (i * 8 + n) as u8), from..from + 1);
            }
        }
        // Drums: how long, how high at the start and the end, and how much of it is noise.
        let drums: [(u8, u8, f64, f64, f64, f64); 12] = [
            (0, 36, 0.35, 150.0, 45.0, 0.02),
            (37, 37, 0.06, 900.0, 700.0, 0.3),
            (38, 38, 0.22, 240.0, 170.0, 0.7),
            (39, 39, 0.18, 900.0, 900.0, 0.95),
            (40, 40, 0.2, 280.0, 190.0, 0.7),
            (41, 41, 0.4, 110.0, 70.0, 0.05),
            (42, 42, 0.07, 6000.0, 6000.0, 0.98),
            (43, 45, 0.4, 150.0, 90.0, 0.05),
            (46, 46, 0.5, 6000.0, 6000.0, 0.98),
            (47, 48, 0.35, 220.0, 130.0, 0.05),
            (49, 59, 1.5, 5000.0, 5000.0, 0.97),
            (60, 127, 0.2, 420.0, 330.0, 0.1),
        ];
        let from = b.regions.len();
        for (low, high, long, first, last, noise) in drums {
            let (mut seed, mut phase, mut before) = (1u32, 0.0, 0.0);
            let s = (0..(long * RATE) as usize).map(|i| {
                let t = i as f64 / RATE / long;
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let white = seed as i32 as f64 / 2f64.powi(31);
                // Only what is high in the noise.
                let hiss = white - before;
                before = white;
                phase += (last + (first - last) * (-8.0 * t).exp()) / RATE;
                ((turn * phase).sin() * (1.0 - noise) + hiss * 0.7 * noise) * (-6.0 * t).exp() * (1.0 - t)
            });
            let key = (low.max(35) + high.min(75)) as f64 / 2.0;
            let wave = add(&mut b, s.collect(), RATE, key, false);
            let group = matches!(low, 42 | 46) as u8;
            let art = Art { keys: if low == high { 0.0 } else { 6400.0 }, ..NO_ART };
            // With keys that are closer together, the middle one has to stay where it was.
            let sample = Sample { key: key * art.keys / 12800.0, ..b.waves[wave].sample };
            let art = Art { loud: Shape { release: time(20.0), ..PLAIN }, ..art };
            b.regions.push(Region { keys: (low, high), force: (0, 127), group, wave, sample, art });
        }
        b.instruments.insert((true, 0, 0), from..b.regions.len());
        b
    }

    /// The nearest that there is, when it has not the one that is asked for.
    fn find(&self, drums: bool, bank: u8, number: u8) -> Option<std::ops::Range<usize>> {
        let ways =
            if drums { [(0, number), (0, number & 0x78), (0, 0)] } else { [(bank, number), (0, number), (0, 0)] };
        ways.iter().find_map(|w| self.instruments.get(&(drums, w.0, w.1)).cloned())
    }

    /// The sound in memory as it is played: up to the end of what is repeated, and a little of the start behind it.
    fn sound(&self, wave: usize, again: Option<(usize, usize)>) -> Sound {
        let w = &self.waves[wave];
        let raw = self.data.get(w.at.clone()).unwrap_or_default();
        let long = raw.len() / w.apart;
        let again = again.filter(|a| a.1 > 0 && a.0.checked_add(a.1).is_some_and(|e| e <= long));
        let end = again.map_or(long, |a| a.0 + a.1);
        // One before the first, because the line through the points looks back.
        let mut data = Vec::with_capacity(end + 5);
        data.push(0.0);
        data.extend(raw.chunks(w.apart).take(end).map(|c| match c {
            [a, b, ..] if !w.small => i16::from_le_bytes([*a, *b]) as f32 / 32768.0,
            [a, ..] if w.small => (*a as f32 - 128.0) / 128.0,
            _ => 0.0,
        }));
        for i in 0..4 {
            data.push(again.map_or(0.0, |a| data[1 + a.0 + i % a.1]));
        }
        Sound { data, end, again: again.map(|a| a.1) }
    }
}

struct Sound {
    data: Vec<f32>,
    end: usize,
    /// How far to go back at the end.
    again: Option<usize>,
}

// ------------------------------------------------------------ which note plays when

struct Note {
    /// In samples from the start: when it is pressed, let go, and cut off.
    start: u64,
    off: u64,
    cut: u64,
    region: u32,
    channel: u8,
    key: u8,
    force: u8,
}

/// How a channel is set from a certain time on.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Point {
    at: u64,
    gain: f32,
    pan: f32,
    /// In hundredths of a key.
    pitch: f32,
    wheel: f32,
}

struct Song {
    notes: Vec<Note>,
    channels: Vec<Vec<Point>>,
    /// In samples.
    length: u64,
    title: Option<String>,
}

#[derive(Clone)]
struct Channel {
    drums: bool,
    bank: u8,
    number: u8,
    volume: u8,
    expression: u8,
    pan: u8,
    bend: f64,
    bend_most: f64,
    fine: f64,
    coarse: f64,
    wheel: u8,
    pedal: bool,
    asked: (u8, u8),
    /// The note that each key holds, and those that only the pedal holds.
    held: Vec<Option<usize>>,
    by_pedal: Vec<usize>,
    /// The last note of a key began at the moment when an older one still had to end.
    late: Vec<bool>,
    groups: [Option<usize>; 16],
}

impl Channel {
    fn new(i: usize) -> Channel {
        Channel {
            drums: i == 9,
            bank: 0,
            number: 0,
            volume: 100,
            expression: 127,
            pan: 64,
            bend: 0.0,
            bend_most: 200.0,
            fine: 0.0,
            coarse: 0.0,
            wheel: 0,
            pedal: false,
            asked: (127, 127),
            held: vec![None; 128],
            by_pedal: vec![],
            late: vec![false; 128],
            groups: [None; 16],
        }
    }

    fn point(&self, at: u64, master: u8) -> Point {
        let part = |v: u8| v as f32 / 127.0;
        let g = part(self.volume) * part(self.expression) * part(master);
        Point {
            at,
            gain: g * g,
            pan: ((self.pan as f32 - 64.0) / 63.0).max(-1.0),
            pitch: (self.bend * self.bend_most + self.fine + if self.drums { 0.0 } else { self.coarse }) as f32,
            wheel: part(self.wheel),
        }
    }

    fn let_go(&mut self, i: usize, at: u64, notes: &mut [Note]) {
        if self.pedal {
            self.by_pedal.push(i);
        } else {
            notes[i].off = at;
        }
    }

    fn pedal_up(&mut self, at: u64, notes: &mut [Note]) {
        self.pedal = false;
        for i in self.by_pedal.drain(..) {
            notes[i].off = at;
        }
    }

    fn all_off(&mut self, at: u64, notes: &mut [Note]) {
        for k in 0..128 {
            if let Some(i) = self.held[k].take() {
                self.let_go(i, at, notes);
            }
        }
    }
}

fn plan(data: &[u8], bank: &Bank) -> Result<Song, String> {
    let s = score(data)?;
    let mut channels: Vec<Channel> = (0..16).map(Channel::new).collect();
    let mut points: Vec<Vec<Point>> = channels.iter().map(|c| vec![c.point(0, 127)]).collect();
    let mut notes: Vec<Note> = vec![];
    let mut master = 127;
    let mut tick_long = if s.by_clock { 1.0 / s.ticks } else { 0.5 / s.ticks };
    let (mut tick, mut time) = (0, 0.0);
    for (at, what) in s.events {
        time += (at - tick) as f64 * tick_long;
        tick = at;
        if time > LONGEST || notes.len() >= MOST_NOTES {
            time = time.min(LONGEST);
            break;
        }
        let now = (time * RATE) as u64;
        let mut changed = 0u16;
        match what {
            What::Tempo(t) if t > 0 && !s.by_clock => tick_long = t as f64 / 1e6 / s.ticks,
            What::Tempo(_) => {}
            What::Master(v) => (master, changed) = (v, !0),
            What::Drums(c, on) => channels[c as usize].drums = on,
            What::Reset => {
                for (i, c) in channels.iter_mut().enumerate() {
                    c.pedal_up(now, &mut notes);
                    c.all_off(now, &mut notes);
                    *c = Channel::new(i);
                }
                (master, changed) = (127, !0);
            }
            What::Say(first, a, b) => {
                let n = (first & 15) as usize;
                let c = &mut channels[n];
                match first >> 4 {
                    9 if b > 0 => {
                        let k = a as usize;
                        c.late[k] = false;
                        if let Some(old) = c.held[k].take() {
                            c.let_go(old, now, &mut notes);
                            c.late[k] = true;
                        }
                        let Some(all) = bank.find(c.drums, c.bank, c.number) else { continue };
                        let fits =
                            |r: &Region| (r.keys.0..=r.keys.1).contains(&a) && (r.force.0..=r.force.1).contains(&b);
                        let Some(i) = all.clone().find(|i| fits(&bank.regions[*i])) else { continue };
                        let group = bank.regions[i].group as usize;
                        if group > 0
                            && let Some(old) = c.groups[group].replace(notes.len())
                        {
                            notes[old].cut = notes[old].cut.min(now);
                        }
                        c.held[k] = Some(notes.len());
                        notes.push(Note {
                            start: now,
                            off: NEVER,
                            cut: NEVER,
                            region: i as u32,
                            channel: n as u8,
                            key: a,
                            force: b,
                        });
                    }
                    8 | 9 => {
                        // Some files begin a note again before they end the one before, at the same moment.
                        let k = a as usize;
                        let late = std::mem::take(&mut c.late[k]);
                        if let Some(i) = c.held[k]
                            && !(late && notes[i].start == now)
                        {
                            c.held[k] = None;
                            c.let_go(i, now, &mut notes);
                        }
                    }
                    0xb => {
                        changed = 1 << n;
                        match a {
                            0 => {
                                // Yamaha says with the bank that a channel has drums.
                                if b >= 126 || c.bank >= 126 {
                                    c.drums = b >= 126 || n == 9;
                                }
                                c.bank = b;
                            }
                            1 => c.wheel = b,
                            6 => match c.asked {
                                (0, 0) => c.bend_most = b.min(48) as f64 * 100.0,
                                (0, 1) => c.fine = (b as f64 - 64.0) / 64.0 * 100.0,
                                (0, 2) => c.coarse = (b as f64 - 64.0) * 100.0,
                                _ => {}
                            },
                            38 if c.asked == (0, 0) => {
                                c.bend_most = (c.bend_most / 100.0).floor() * 100.0 + b.min(99) as f64
                            }
                            7 => c.volume = b,
                            10 => c.pan = b,
                            11 => c.expression = b,
                            64 if b >= 64 => c.pedal = true,
                            64 => c.pedal_up(now, &mut notes),
                            98 | 99 => c.asked = (127, 127),
                            100 => c.asked.1 = b,
                            101 => c.asked.0 = b,
                            120 => {
                                for m in notes.iter_mut().rev().take(4096).filter(|m| m.channel == n as u8) {
                                    m.cut = m.cut.min(now);
                                }
                            }
                            121 => {
                                (c.expression, c.wheel, c.bend, c.asked) = (127, 0, 0.0, (127, 127));
                                c.pedal_up(now, &mut notes);
                            }
                            123..=127 => c.all_off(now, &mut notes),
                            _ => {}
                        }
                    }
                    0xc => c.number = a,
                    0xe => {
                        c.bend = ((b as i32) << 7 | a as i32) as f64 / 8192.0 - 1.0;
                        changed = 1 << n;
                    }
                    _ => {}
                }
            }
        }
        for n in (0..16).filter(|n| changed >> n & 1 == 1) {
            let p = channels[n].point(now, master);
            let list = &mut points[n];
            let last = list.last_mut().unwrap();
            // The sound is only made anew every few samples. What changes faster is not heard.
            if last.at / STEP as u64 == now / STEP as u64 {
                *last = Point { at: last.at, ..p };
            } else if (Point { at: last.at, ..p }) != *last {
                list.push(p);
            }
        }
    }
    if notes.is_empty() {
        return Err("There are no notes in it.".into());
    }
    // What is still held ends with the song.
    let last = (time * RATE) as u64;
    for n in &mut notes {
        n.off = n.off.min(last).max(n.start + STEP as u64);
    }
    let ends: Vec<u64> = notes.iter().map(|n| n.end(bank)).collect();
    let length = ends.iter().max().copied().unwrap_or(0).min(last + (TAIL * RATE) as u64) + RATE as u64 / 10;
    let most = (MOST_WORK / length).clamp(48, 256) as usize;
    thin(&mut notes, &ends, most);
    Ok(Song { notes, channels: points, length, title: s.title })
}

/// When too many would sound at the same time, the oldest ends.
fn thin(notes: &mut [Note], ends: &[u64], most: usize) {
    let mut now: BTreeSet<(u64, usize)> = BTreeSet::new();
    let mut old = VecDeque::new();
    for i in 0..notes.len() {
        let start = notes[i].start;
        while now.first().is_some_and(|f| f.0 <= start) {
            now.pop_first();
        }
        while now.len() >= most {
            let Some(o) = old.pop_front() else { break };
            if now.remove(&(ends[o], o)) {
                notes[o].cut = notes[o].cut.min(start);
            }
        }
        now.insert((ends[i], i));
        old.push_back(i);
    }
}

// ------------------------------------------------------------ the sound

/// How a note swells and fades, in seconds.
#[derive(Clone, Copy)]
struct Envelope {
    attack: f64,
    /// Decibels in a second, or all of it for the pitch.
    decay: f64,
    hold: f64,
    release: f64,
}

/// What these files mean by silence.
const SILENT: f64 = 96.0;
/// What nobody hears any more.
const UNHEARD: f64 = -75.0;

impl Envelope {
    fn new(s: &Shape, key: u8, force: u8) -> Envelope {
        let (key, force) = (key as f64 / 128.0, force as f64 / 128.0);
        Envelope {
            attack: secs(s.attack + s.attack_by_force * force),
            decay: secs(s.decay + s.decay_by_key * key).max(0.002),
            hold: s.hold,
            release: secs(s.release).max(0.01),
        }
    }

    /// In decibels, while the key is held.
    fn held(&self, t: f64) -> f64 {
        if t < self.attack {
            return 20.0 * (t / self.attack).max(1e-5).log10();
        }
        -(SILENT * (t - self.attack) / self.decay).min(SILENT * (1.0 - self.hold))
    }

    fn loud(&self, t: f64, off: f64) -> f64 {
        if t < off { self.held(t) } else { self.held(off) - SILENT * (t - off) / self.release }
    }

    /// From 0 to 1, for the pitch.
    fn part(&self, t: f64, off: f64) -> f64 {
        let h = t.min(off);
        let v = if h < self.attack { h / self.attack } else { (1.0 - (h - self.attack) / self.decay).max(self.hold) };
        (v - (t - off).max(0.0) / self.release).max(0.0)
    }

    /// When it can't be heard any more.
    fn end(&self, off: f64) -> f64 {
        if SILENT * (1.0 - self.hold) >= -UNHEARD {
            let faded = self.attack + self.decay * -UNHEARD / SILENT;
            if faded < off {
                return faded;
            }
        }
        off + self.release * ((self.held(off) - UNHEARD) / SILENT).max(0.0)
    }
}

impl Note {
    /// How many samples of the recording go by with each one that is heard.
    fn speed(&self, bank: &Bank) -> f64 {
        let r = &bank.regions[self.region as usize];
        let cents = r.art.keys * self.key as f64 / 128.0 - r.sample.key * 100.0 + r.sample.tune + r.art.pitch;
        (cents / 1200.0).exp2() * bank.waves[r.wave].rate / RATE
    }

    fn end(&self, bank: &Bank) -> u64 {
        let r = &bank.regions[self.region as usize];
        let e = Envelope::new(&r.art.loud, self.key, self.force);
        let mut end = self.start + (e.end((self.off - self.start) as f64 / RATE) * RATE) as u64;
        if r.sample.again.is_none() {
            let w = &bank.waves[r.wave];
            end = end.min(self.start + (w.at.len() as f64 / w.apart as f64 / self.speed(bank)) as u64);
        }
        end.min(self.cut.saturating_add(CUT)) + STEP as u64
    }
}

struct Voice<'a> {
    sound: &'a Sound,
    points: &'a [Point],
    art: &'a Art,
    loud: Envelope,
    high: Envelope,
    /// Where it is in `points`.
    which: usize,
    start: u64,
    /// In samples since the start.
    age: u64,
    off: f64,
    cut: u64,
    speed: f64,
    gain: f64,
    /// Where it is in the sound. The lower half is what comes after the point.
    at: u64,
    sides: (f32, f32),
    last: (f32, f32),
    over: bool,
}

/// 1, 2, 3, and so on.
const COUNT: [f32; STEP] = {
    let mut c = [0.0; STEP];
    let mut i = 0;
    while i < STEP {
        c[i] = (i + 1) as f32;
        i += 1;
    }
    c
};

/// Left and right, with the same strength in all places.
fn sides(pan: f32) -> (f32, f32) {
    let a = (pan.clamp(-1.0, 1.0) + 1.0) * std::f32::consts::FRAC_PI_4;
    (a.cos(), a.sin())
}

impl<'a> Voice<'a> {
    fn new(n: &Note, bank: &'a Bank, sound: &'a Sound, points: &'a [Point]) -> Voice<'a> {
        let r = &bank.regions[n.region as usize];
        let which = points.partition_point(|p| p.at <= n.start).max(1) - 1;
        let force = n.force as f64 / 127.0;
        let mut v = Voice {
            sound,
            points,
            art: &r.art,
            loud: Envelope::new(&r.art.loud, n.key, n.force),
            high: Envelope::new(&r.art.high, n.key, n.force),
            which,
            start: n.start,
            age: 0,
            off: (n.off - n.start) as f64 / RATE,
            cut: n.cut,
            speed: n.speed(bank),
            gain: force * force * 10f64.powf((r.sample.gain + r.art.gain) / 20.0),
            at: 0,
            sides: sides(points[which].pan + r.art.pan as f32),
            last: (0.0, 0.0),
            over: sound.end == 0,
        };
        v.last = v.strength(0.0, 0.0);
        v
    }

    fn strength(&self, t: f64, wave: f64) -> (f32, f32) {
        let db = self.loud.loud(t, self.off) + wave * self.art.wave_gain;
        let mut g = self.gain * (db * (std::f64::consts::LOG2_10 / 20.0)).exp2();
        let now = self.start + self.age;
        if now > self.cut {
            g *= 1.0 - ((now - self.cut) as f64 / CUT as f64).min(1.0);
        }
        let g = g as f32 * self.points[self.which].gain;
        (g * self.sides.0, g * self.sides.1)
    }

    /// Adds its sound to what is there: first all of the left side, then all of the right one.
    fn play(&mut self, out: &mut [f32], from: u64) {
        let mut at = self.start.saturating_sub(from) as usize;
        if self.age > 0 {
            at = 0;
        }
        let frames = out.len() / 2;
        let (left, right) = out.split_at_mut(frames);
        let mut line = [0f32; STEP];
        while at < frames && !self.over {
            // After the first time it is always in step with the parts.
            let n = (STEP - (from as usize + at) % STEP).min(frames - at);
            self.age += n as u64;
            let now = self.start + self.age;
            while self.points.get(self.which + 1).is_some_and(|p| p.at < now) {
                self.which += 1;
                self.sides = sides(self.points[self.which].pan + self.art.pan as f32);
            }
            let p = self.points[self.which];
            let t = self.age as f64 / RATE;
            let deep = self.art.wave_pitch + self.art.wave_pitch_wheel * p.wheel as f64;
            let wave = if t > self.art.wave_wait && (deep != 0.0 || self.art.wave_gain != 0.0) {
                (std::f64::consts::TAU * self.art.wave_hz * (t - self.art.wave_wait)).sin()
            } else {
                0.0
            };
            let mut cents = p.pitch as f64 + wave * deep;
            if self.art.high_by != 0.0 {
                cents += self.art.high_by * self.high.part(t, self.off);
            }
            let speed = if cents == 0.0 { self.speed } else { self.speed * (cents / 1200.0).exp2() };
            self.fill(&mut line[..n], speed);
            let to = self.strength(t, wave);
            let mix = |out: &mut [f32], first: f32, last: f32| {
                let by = (last - first) / n as f32;
                for ((o, s), k) in out[at..at + n].iter_mut().zip(&line).zip(&COUNT) {
                    *o += s * (first + by * k);
                }
            };
            mix(left, self.last.0, to.0);
            mix(right, self.last.1, to.1);
            self.last = to;
            at += n;
            self.over |=
                now >= self.cut.saturating_add(CUT) || (t > self.loud.attack && self.loud.loud(t, self.off) < UNHEARD);
        }
    }

    fn fill(&mut self, line: &mut [f32], speed: f64) {
        let by = ((speed.clamp(1e-4, 256.0)) * (1u64 << 32) as f64) as u64;
        let end = (self.sound.end as u64) << 32;
        let (mut near, mut part) = ([[0f32; STEP]; 4], [0f32; STEP]);
        let [a, b, c, d] = &mut near;
        let mut done = 0;
        while done < line.len() {
            if self.at >= end {
                let Some(back) = self.sound.again else {
                    line[done..].fill(0.0);
                    self.over = true;
                    return;
                };
                let back = (back as u64) << 32;
                self.at -= ((self.at - end) / back + 1) * back;
            }
            let n = ((end - self.at).div_ceil(by) as usize).min(line.len() - done).min(STEP);
            let mut at = self.at;
            // Apart from each other, because then the second part is done for several at once.
            for k in 0..n {
                let i = (at >> 32) as usize;
                let from = self.sound.data[i..].first_chunk::<4>().unwrap();
                (a[k], b[k], c[k], d[k]) = (from[0], from[1], from[2], from[3]);
                part[k] = (at as u32 >> 1) as i32 as f32 * (1.0 / (1u32 << 31) as f32);
                at += by;
            }
            // A smooth line through four points.
            for (k, o) in line[done..done + n].iter_mut().enumerate() {
                let f = part[k];
                let (p, q) = ((c[k] - a[k]) * 0.5, (d[k] - b[k]) * 0.5);
                let (u, v) = (b[k] - c[k], p + q);
                *o = (((2.0 * u + v) * f - 3.0 * u - p - v) * f + p) * f + b[k];
            }
            self.at = at;
            done += n;
        }
    }
}

/// Makes loud places quieter before they come, so that nothing is ever cut off.
struct Limiter {
    /// The part before, which waits until the next one is known.
    held: Vec<f32>,
    want: Vec<f32>,
    slow: f32,
    ring: [f32; Limiter::AHEAD],
    gain: f32,
}

impl Limiter {
    const AHEAD: usize = 6;
    const MOST: f32 = 0.97;
    const LOUDER: f32 = 1.0;

    fn new() -> Limiter {
        Limiter { held: vec![], want: vec![], slow: 1.0, ring: [1.0; Limiter::AHEAD], gain: 1.0 }
    }

    /// Takes the next part and gives back the one before.
    fn next(&mut self, part: Vec<f32>) -> Vec<f32> {
        let want: Vec<f32> = part
            .chunks(STEP * 2)
            .map(|c| Self::MOST / c.iter().fold(Self::MOST, |a, v| a.max(v.abs() * Self::LOUDER)))
            .collect();
        let mut out = std::mem::replace(&mut self.held, part);
        let mine = std::mem::replace(&mut self.want, want);
        for (i, c) in out.chunks_mut(STEP * 2).enumerate() {
            let soon = mine[i..].iter().chain(&self.want).take(Self::AHEAD + 1);
            let least = soon.fold(1.0f32, |a, v| a.min(*v));
            self.slow = least.min(self.slow + 0.002);
            self.ring.rotate_left(1);
            self.ring[Self::AHEAD - 1] = self.slow;
            let to = self.ring.iter().sum::<f32>() / Self::AHEAD as f32;
            let by = (to - self.gain) / (c.len() / 2) as f32;
            for (k, f) in c.chunks_exact_mut(2).enumerate() {
                let g = (self.gain + by * k as f32) * Self::LOUDER;
                f[0] *= g;
                f[1] *= g;
            }
            self.gain = to;
        }
        out
    }
}

fn head(song: &Song, name: &str) -> Vec<u8> {
    // The player shows this name. Without one it would show that of the WAV.
    let mut name = song.title.as_deref().unwrap_or(name).as_bytes().to_vec();
    name.push(0);
    if name.len() % 2 == 1 {
        name.push(0);
    }
    let sound = song.length as u32 * 4;
    let mut h = b"RIFF".to_vec();
    let mut add = |b: &[u8]| h.extend_from_slice(b);
    add(&(4 + 24 + 20 + name.len() as u32 + 8 + sound).to_le_bytes());
    add(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
    add(&(RATE as u32).to_le_bytes());
    add(&(RATE as u32 * 4).to_le_bytes());
    add(b"\x04\0\x10\0LIST");
    add(&(12 + name.len() as u32).to_le_bytes());
    add(b"INFOINAM");
    add(&(name.len() as u32).to_le_bytes());
    add(&name);
    add(b"data");
    add(&sound.to_le_bytes());
    h
}

fn render(song: &Song, bank: &Bank, name: &str, mut to: impl Write + Send) -> std::io::Result<()> {
    to.write_all(&head(song, name))?;
    // One thread writes what was made while the others make the next part.
    std::thread::scope(|s| {
        let (send, parts) = std::sync::mpsc::sync_channel::<Vec<f32>>(2);
        let writer = s.spawn(move || {
            let mut limiter = Limiter::new();
            let mut bytes = vec![];
            // The last one is empty, and brings out the one before.
            for part in parts.into_iter().chain([vec![]]) {
                let (left, right) = part.split_at(part.len() / 2);
                let mut both = vec![0f32; part.len()];
                for ((b, l), r) in both.chunks_exact_mut(2).zip(left).zip(right) {
                    (b[0], b[1]) = (*l, *r);
                }
                let both = limiter.next(both);
                bytes.resize(both.len() * 2, 0);
                for (b, v) in bytes.chunks_exact_mut(2).zip(&both) {
                    b.copy_from_slice(&((v * 32767.0) as i32 as i16).to_le_bytes());
                }
                to.write_all(&bytes)?;
            }
            to.flush()
        });
        mix(song, bank, |part| send.send(part).is_ok());
        drop(send);
        writer.join().unwrap_or_else(|_| Err(std::io::ErrorKind::Other.into()))
    })
}

/// Makes one part after the other: first all of the left side, then all of the right one.
fn mix(song: &Song, bank: &Bank, mut give: impl FnMut(Vec<f32>) -> bool) {
    // Only the sounds that are needed.
    let mut sounds = HashMap::new();
    let which = |n: &Note| {
        let r = &bank.regions[n.region as usize];
        (r.wave, r.sample.again)
    };
    for n in &song.notes {
        let k = which(n);
        sounds.entry(k).or_insert_with(|| bank.sound(k.0, k.1));
    }
    let hands = rayon::current_num_threads().clamp(1, 16);
    let mut mixes = vec![vec![0f32; PART * 2]; hands];
    let mut voices: Vec<Voice> = vec![];
    let mut coming = song.notes.iter().peekable();
    let mut from = 0;
    while from < song.length {
        let frames = PART.min((song.length - from) as usize);
        while let Some(n) = coming.next_if(|n| n.start < from + frames as u64) {
            voices.push(Voice::new(n, bank, &sounds[&which(n)], &song.channels[n.channel as usize]));
        }
        let mut sum = vec![0f32; frames * 2];
        if !voices.is_empty() {
            let each = voices.len().div_ceil(hands).max(2);
            let used = voices.len().div_ceil(each);
            voices.par_chunks_mut(each).zip(mixes.par_iter_mut()).for_each(|(some, mix)| {
                let mix = &mut mix[..frames * 2];
                mix.fill(0.0);
                some.iter_mut().for_each(|v| v.play(mix, from));
            });
            for m in &mixes[..used] {
                sum.iter_mut().zip(m).for_each(|(a, b)| *a += b);
            }
            voices.retain(|v| !v.over);
        }
        from += frames as u64;
        if from >= song.length {
            // The last notes may still sound a little.
            let n = frames.min(4096);
            for side in sum.chunks_mut(frames) {
                for (i, v) in side[frames - n..].iter_mut().enumerate() {
                    *v *= 1.0 - i as f32 / n as f32;
                }
            }
        }
        if !give(sum) {
            // The drive is full.
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file with these tracks, each a list of bytes with the times in between.
    fn file(kind: u8, ticks: u16, tracks: &[Vec<u8>]) -> Vec<u8> {
        let mut f = b"MThd\0\0\0\x06\0".to_vec();
        f.extend([kind, 0, tracks.len() as u8]);
        f.extend(ticks.to_be_bytes());
        for t in tracks {
            f.extend(b"MTrk");
            f.extend((t.len() as u32 + 4).to_be_bytes());
            f.extend(t);
            f.extend([0, 0xff, 0x2f, 0]);
        }
        f
    }

    fn time(v: usize) -> Vec<u8> {
        let mut b = vec![(v & 127) as u8];
        let mut v = v >> 7;
        while v > 0 {
            b.insert(0, (v & 127) as u8 | 128);
            v >>= 7;
        }
        b
    }

    /// A song for a whole band: drums, bass, chords, and a tune, with everything that is understood.
    fn band(bars: usize) -> Vec<u8> {
        let mut tracks = vec![[&b"\0\xff\x51\x03\x07\xa1\x20\0\xff\x01\x0c@TThe B\xc3\xa4nd!"[..]].concat()];
        let mut line = |c: u8, number: u8, keys: &[(u8, usize)], chord: &[u8], pan: u8| {
            let mut t = vec![0, 0xc0 | c, number, 0, 0xb0 | c, 10, pan, 0, 0xb0 | c, 7, 90];
            for i in 0..bars * keys.len() {
                let (k, long) = keys[i % keys.len()];
                let k = k + [0, 5, 7, 3][i / keys.len() % 4] * (c != 9) as u8;
                for d in chord {
                    t.extend([0, 0x90 | c, k + d, 70 + (i % 4 * 12) as u8]);
                }
                if c == 4 {
                    t.extend([0, 0xe4, 0, 72, 0, 0xb4, 1, 60, 0, 0xb4, 64, 127]);
                }
                for (j, d) in chord.iter().enumerate() {
                    t.extend(time(if j == 0 { long } else { 0 }));
                    t.extend([0x80 | c, k + d, 0]);
                }
                if c == 4 {
                    t.extend([0, 0xe4, 0, 64, 0, 0xb4, 64, 0]);
                }
            }
            tracks.push(t);
        };
        line(0, 0, &[(48, 48); 8], &[0, 4, 7, 12], 40);
        line(1, 33, &[(36, 96), (36, 48), (43, 48), (36, 96), (40, 96)], &[0], 64);
        line(2, 48, &[(60, 384)], &[0, 4, 7, 11], 90);
        line(3, 25, &[(60, 24); 16], &[0, 7], 20);
        line(4, 73, &[(72, 96), (76, 96), (79, 144), (77, 48)], &[0], 70);
        line(5, 61, &[(60, 192), (64, 192)], &[0, 3, 7], 100);
        line(9, 0, &[(42, 48); 8], &[0], 64);
        line(9, 0, &[(36, 96), (38, 96), (36, 96), (38, 96)], &[0], 64);
        file(1, 96, &tracks)
    }

    fn sound(data: &[u8], bank: &Bank) -> (Vec<f32>, Vec<u8>) {
        let mut out = vec![];
        render(&plan(data, bank).unwrap(), bank, "x.mid", &mut out).unwrap();
        let at = memchr::memmem::find(&out, b"data").unwrap() + 8;
        let s = out[at..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0).collect();
        (s, out)
    }

    fn loudness(s: &[f32]) -> f32 {
        (s.iter().map(|v| v * v).sum::<f32>() / s.len().max(1) as f32).sqrt()
    }

    /// The pitch of the left side, from how well it fits on itself.
    fn pitch(s: &[f32], near: f64) -> f64 {
        let s: Vec<f32> = s.iter().step_by(2).copied().take(12000).collect();
        let fit = |lag: f64| {
            let (i, f) = (lag as usize, lag.fract() as f32);
            (0..8000).map(|k| s[k] * (s[k + i] * (1.0 - f) + s[k + i + 1] * f)).sum::<f32>()
        };
        let middle = RATE / near;
        let all = (0..400).map(|i| middle * (0.94 + 0.12 * i as f64 / 400.0));
        RATE / all.max_by(|a, b| fit(*a).total_cmp(&fit(*b))).unwrap()
    }

    #[test]
    fn a_band_plays_with_both_banks() {
        for bank in [Bank::of_windows(), Bank::simple()] {
            let data = band(4);
            let song = plan(&data, &bank).unwrap();
            assert_eq!(song.title.as_deref(), Some("The Bänd!"));
            let (s, wav) = sound(&data, &bank);
            // Four bars of two seconds.
            let long = s.len() as f64 / 2.0 / RATE;
            assert!((8.0..15.0).contains(&long), "{long}");
            assert_eq!(u32_at(&wav, 4).unwrap() as usize, wav.len() - 8);
            assert!(memchr::memmem::find(&wav, "The Bänd!".as_bytes()).is_some());
            let l = loudness(&s[..s.len() / 2]);
            assert!((0.03..0.4).contains(&l), "{l}");
        }
    }

    #[test]
    fn keys_have_the_right_pitch() {
        for bank in [Bank::of_windows(), Bank::simple()] {
            for number in [19, 80, 73] {
                for (key, bend, hz) in [(69, 64, 440.0), (57, 64, 220.0), (69, 96, 466.16), (84, 64, 1046.5)] {
                    let t = vec![0, 0xc0, number, 0, 0xe0, 0, bend, 0, 0x90, key, 100, 0x81, 0x40, 0x80, key, 0];
                    let (s, _) = sound(&file(0, 96, &[t]), &bank);
                    let is = pitch(&s[20000..], hz);
                    assert!((is / hz - 1.0).abs() < 0.012, "{number} {key}: {is} and not {hz}");
                }
            }
        }
    }

    #[test]
    fn every_instrument_and_drum_is_heard() {
        for bank in [Bank::of_windows(), Bank::simple()] {
            let one = |c: u8, number: u8, key: u8| {
                let t = vec![0, 0xc0 | c, number, 0, 0x90 | c, key, 110, 0x81, 0x40, 0x80 | c, key, 0];
                let s = sound(&file(0, 96, &[t]), &bank).0;
                loudness(&s[..s.len().min(40000)])
            };
            let all = (0..128).flat_map(|n| [(0, n, 48), (0, n, 72)]).chain((35..=81).map(|k| (9, 0, k)));
            for (c, n, k) in all {
                let l = one(c, n, k);
                assert!((0.0008..0.4).contains(&l), "channel {c}, number {n}, key {k}: {l}");
            }
        }
    }

    #[test]
    fn volume_side_pedal_and_tempo() {
        let bank = Bank::of_windows();
        let one = |extra: &[u8]| {
            let mut t = vec![0, 0xc0, 19];
            t.extend(extra);
            t.extend([0, 0x90, 60, 100, 96, 0x80, 60, 0, 0x83, 0, 0xb0, 64, 0]);
            sound(&file(0, 96, &[t]), &bank).0
        };
        let plain = one(&[]);
        assert!(loudness(&one(&[0, 0xb0, 7, 50])[..40000]) < loudness(&plain[..40000]) * 0.4);
        let left = one(&[0, 0xb0, 10, 0]);
        let side = |k: usize| loudness(&left.iter().skip(k).step_by(2).copied().collect::<Vec<_>>());
        assert!(side(0) > side(1) * 20.0);
        // Half a second pressed, and two seconds until the pedal is up.
        let after = 2 * RATE as usize * 2..2 * RATE as usize * 2 + 20000;
        assert!(loudness(&one(&[0, 0xb0, 64, 127])[after.clone()]) > 0.01);
        assert!(plain.get(after).is_none_or(|s| loudness(s) < 0.001));
        let twice = plan(&file(0, 96, &[vec![0, 0xff, 0x51, 3, 15, 66, 64, 0, 0x90, 60, 9, 96, 0x80, 60, 0]]), &bank);
        assert_eq!(twice.unwrap().notes[0].off, RATE as u64);
    }

    #[test]
    fn a_note_begun_again_at_once_stays() {
        let bank = Bank::simple();
        let t = vec![0, 0x90, 60, 90, 96, 0x90, 60, 90, 0, 0x80, 60, 0, 96, 0x80, 60, 0];
        let s = plan(&file(0, 96, &[t]), &bank).unwrap();
        assert_eq!(s.notes.iter().map(|n| (n.start, n.off)).collect::<Vec<_>>(), [(0, 22050), (22050, 44100)]);
    }

    #[test]
    fn loud_is_never_cut_off() {
        let mut t = vec![0, 0xc0, 61, 0, 0xb0, 7, 127];
        for k in 30..90 {
            t.extend([0, 0x90, k, 127]);
        }
        t.extend([0x83, 0, 0x80, 60, 0]);
        let (s, _) = sound(&file(0, 96, &[t]), &Bank::of_windows());
        let most = s.iter().fold(0f32, |a, v| a.max(v.abs()));
        assert!((0.5..0.985).contains(&most), "{most}");
    }

    #[test]
    fn damaged_files_never_fail_hard() {
        let whole = band(1);
        let bank = Bank::simple();
        let mut seed = 7u32;
        let mut next = |n: usize| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as usize % n
        };
        let _ = score(b"");
        for n in 0..whole.len() {
            let _ = plan(&whole[..n], &bank);
        }
        for i in 0..3000 {
            let mut d = whole.clone();
            for _ in 0..1 + next(12) {
                let at = next(d.len());
                d[at] = next(256) as u8;
            }
            if let Ok(s) = plan(&d, &bank) {
                assert!(s.length <= ((LONGEST + TAIL + 1.0) * RATE) as u64);
                if i % 20 == 0 && s.length < 60 * RATE as u64 {
                    render(&s, &bank, "x", std::io::sink()).unwrap();
                }
            }
        }
        // The instruments of Windows are believed no more than the song.
        let simple = std::env::var("SystemRoot").map(|r| std::fs::read(r + "\\System32\\drivers\\gm.dls"));
        if let Ok(Ok(dls)) = simple {
            for _ in 0..60 {
                let mut d = dls[..dls.len() - next(2) * next(dls.len())].to_vec();
                for _ in 0..200 {
                    // Nearly all of the first part says how to play, and the rest is sound.
                    let at = next(300_000.min(d.len()));
                    d[at] = next(256) as u8;
                }
                if let Some(b) = Bank::read(d)
                    && let Ok(s) = plan(&whole, &b)
                {
                    render(&s, &b, "x", std::io::sink()).unwrap();
                }
            }
        }
    }

    #[test]
    fn a_song_without_end_is_cut() {
        let bank = Bank::simple();
        let far = vec![0, 0x90, 60, 90, 0xff, 0xff, 0xff, 0x7f, 0x80, 60, 0, 0, 0x90, 60, 90];
        let s = plan(&file(0, 1, &[far]), &bank).unwrap();
        assert!(s.length <= ((LONGEST + TAIL + 1.0) * RATE) as u64);
        assert!(plan(&file(0, 96, &[vec![]]), &bank).is_err());
        // Thousands of notes at once.
        let t: Vec<u8> = (0..40_000usize).flat_map(|i| [(i % 50 == 0) as u8, 0x90, (i % 128) as u8, 99]).collect();
        let s = plan(&file(0, 96, &[t]), &bank).unwrap();
        render(&s, &bank, "x", std::io::sink()).unwrap();
    }

    #[test]
    fn it_is_found_and_written_once() {
        let d = std::env::temp_dir().join(format!("oddviewer-midi-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let mut riff = b"RIFF\0\0\0\0RMIDdata\0\0\0\0".to_vec();
        riff.extend(band(1));
        for (name, data) in [("a.mid", band(1)), ("b.rmi", riff), ("without", band(1))] {
            let p = d.join(name);
            std::fs::write(&p, data).unwrap();
            assert_eq!(crate::files::kind(&p), crate::files::Kind::Audio);
            assert!(is_midi(&p));
            let wav = to_wav(&p).unwrap();
            let is = std::fs::metadata(&wav).unwrap().len() as f64 / RATE / 4.0;
            assert!((is - seconds(&p).unwrap()).abs() < 0.01);
            assert_eq!(to_wav(&p).unwrap(), wav);
        }
        std::fs::write(d.join("bad.mid"), b"MThd but no more").unwrap();
        assert!(to_wav(&d.join("bad.mid")).is_err());
        let _ = std::fs::remove_dir_all(&d);
        crate::archive::tidy(true);
    }

    /// `cargo test --profile trial midi -- --ignored --nocapture`, with a folder in ODDVIEWER_SONG to keep the files.
    #[test]
    #[ignore]
    fn how_quick_it_is() {
        let keep = std::env::var_os("ODDVIEWER_SONG").map(PathBuf::from);
        let data = band(90);
        let of = std::time::Instant::now();
        let bank = Bank::of_windows();
        let read = of.elapsed();
        let song = plan(&data, &bank).unwrap();
        let planned = of.elapsed();
        let mut out = vec![];
        render(&song, &bank, "song.mid", &mut out).unwrap();
        println!(
            "{} notes, {:.0} s of sound: instruments {read:?}, notes {:?}, sound {:?}",
            song.notes.len(),
            song.length as f64 / RATE,
            planned - read,
            of.elapsed() - planned
        );
        let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
        let of = std::time::Instant::now();
        one.install(|| render(&song, &bank, "song.mid", std::io::sink())).unwrap();
        println!("with one processor {:?}", of.elapsed());
        let s: Vec<f32> =
            out[200..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0).collect();
        println!("loudness {:.3}, most {:.3}", loudness(&s), s.iter().fold(0f32, |a, v| a.max(v.abs())));
        if let Some(k) = keep {
            std::fs::write(k.join("song.mid"), data).unwrap();
            std::fs::write(k.join("song.wav"), out).unwrap();
        }
    }
}
