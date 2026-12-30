//! Captions for videos and sounds that have none, made from the speech on this computer alone.
//!
//! libmpv takes the sound out of the file and whisper.cpp turns it into words. Both happen in a second OddViewer without
//! a window: the video goes on undisturbed, stopping is immediate, and a crash there closes nothing here.
//! whisper.cpp and what it has learned are not part of the program. They are fetched once, when somebody asks for it.

// The buttons for this come later.
#![allow(dead_code)]

use crate::mpv::{Lib, lib};
use sha2::{Digest, Sha256};
use std::ffi::{CStr, CString, OsString, c_char, c_int, c_void};
use std::io::{BufRead, Read, Seek, SeekFrom, Write};
use std::ops::Range;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::System::LibraryLoader::*;
use windows::core::{HSTRING, PCSTR};

// What is needed

pub struct Part {
    pub name: &'static str,
    pub url: &'static str,
    pub size: u64,
    pub sha256: &'static str,
}

const ENGINE: &str = "whisper-b5907";
/// Made from the same source as the engine. Another version does not fit to it.
const CARD: &str = "graphics-b12359";
const MODEL: &str = "ggml-small-q5_1.bin";
/// Much better at singing, but only a good graphics card is fast enough for it.
const BIG: &str = "ggml-large-v3-turbo-q5_0.bin";
const SPEECH: &str = "ggml-silero-v6.2.0.bin";

/// The engine, what it knows about 99 languages, and a small one that finds where somebody speaks. All are MIT.
/// The last one lets the graphics card do the work, whoever made it. It comes from llama.cpp, which has the same core.
/// The addresses name one version, so what lies there does not change.
pub const PARTS: [Part; 4] = [
    Part {
        name: "whisper-bin-x64.zip",
        url: "https://github.com/ggml-org/whisper.cpp/releases/download/b5907/whisper-bin-x64.zip",
        size: 9_168_428,
        sha256: "ecca07b277d943e9b9f4712856a144b857271a6b333104e511e1988e80db582b",
    },
    Part {
        name: MODEL,
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-small-q5_1.bin",
        size: 190_085_487,
        sha256: "ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb",
    },
    Part {
        name: SPEECH,
        url: "https://huggingface.co/ggml-org/whisper-vad/resolve/9ffd54a1e1ee413ddf265af9913beaf518d1639b/ggml-silero-v6.2.0.bin",
        size: 885_098,
        sha256: "2aa269b785eeb53a82983a20501ddf7c1d9c48e33ab63a41391ac6c9f7fb6987",
    },
    Part {
        name: "llama-b12359-bin-win-vulkan-x64.zip",
        url: "https://github.com/ggml-org/llama.cpp/releases/download/b12359/llama-b12359-bin-win-vulkan-x64.zip",
        size: 38_090_643,
        sha256: "e8d18c6e4210cca87e7307c2ea78363ac8d158e4e1397358ec96ab70b53a0d5e",
    },
];

const BIG_PART: Part = Part {
    name: BIG,
    url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-large-v3-turbo-q5_0.bin",
    size: 574_041_195,
    sha256: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
};

fn folder() -> PathBuf {
    #[cfg(test)]
    if let Some(p) = std::env::var_os("ODDVIEWER_CAPTIONS") {
        return p.into();
    }
    crate::settings::folder().join("captions")
}

/// Where a zip goes to, and what has to be in it.
fn inside(p: &Part) -> (&'static str, &'static str) {
    if p.name.contains("vulkan") { (CARD, "ggml-vulkan.dll") } else { (ENGINE, "whisper.dll") }
}

/// The driver of every newer graphics card brings this.
fn has_card() -> bool {
    let windows = std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into());
    Path::new(&windows).join("System32\\vulkan-1.dll").exists() && cards().is_some()
}

fn is_there(dir: &Path, p: &Part) -> bool {
    if p.name.ends_with(".zip") {
        let (place, file) = inside(p);
        return dir.join(place).join(file).exists();
    }
    std::fs::metadata(dir.join(p.name)).is_ok_and(|m| m.len() == p.size)
}

/// What still has to be fetched. Nothing when captions can be made.
pub fn missing() -> Vec<&'static Part> {
    let dir = folder();
    PARTS.iter().filter(|p| !is_there(&dir, p) && (inside(p).0 != CARD || has_card())).collect()
}

/// Whether the large model makes sense here, and is not there yet.
fn wants_big() -> bool {
    has_card() && memory() >= 4_000_000_000 && !is_there(&folder(), &BIG_PART)
}

/// How many bytes it takes, with the large model where that fits.
pub fn size() -> u64 {
    missing().iter().map(|p| p.size).sum::<u64>() + if wants_big() { BIG_PART.size } else { 0 }
}

/// Fetches what is missing and gets the graphics card ready. `tell` hears how many bytes are there of how many, and
/// says whether to go on.
pub fn get(mut tell: impl FnMut(u64, u64) -> bool) -> Result<(), String> {
    let (dir, all) = (folder(), size());
    let parts = missing();
    let first: u64 = parts.iter().map(|p| p.size).sum();
    get_all(&dir, &parts, |n, _| tell(n, all))?;
    prepare();
    // Without it all works too, only not as well. So it is no reason to say that something went wrong.
    if wants_big()
        && cards_state(&dir) == Some(true)
        && get_all(&dir, &[&BIG_PART], |n, _| tell(first + n, all)).is_ok()
    {
        let _ = std::fs::remove_file(dir.join(CARD).join("tried.txt"));
        prepare();
    }
    Ok(())
}

fn get_all(dir: &Path, parts: &[&Part], mut tell: impl FnMut(u64, u64) -> bool) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let all = parts.iter().map(|p| p.size).sum();
    let mut before = 0;
    for p in parts {
        let new = dir.join(format!("{}.{}.new", p.name, std::process::id()));
        let done = fetch(p, &new, |n| tell(before + n, all)).and_then(|()| take_in(dir, p, &new));
        let _ = std::fs::remove_file(&new);
        done?;
        before += p.size;
    }
    Ok(())
}

fn fetch(p: &Part, to: &Path, mut tell: impl FnMut(u64) -> bool) -> Result<(), String> {
    let no_answer = |_| "The download did not work. Is there internet?".to_string();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .build()
        .into();
    let mut answer = agent.get(p.url).call().map_err(no_answer)?;
    // One byte more than expected is enough to see that it is something else.
    let mut from = answer.body_mut().with_config().limit(p.size + 1).reader();
    let mut file = std::fs::File::create(to).map_err(|e| e.to_string())?;
    let (mut part, mut n) = (vec![0; 1 << 16], 0);
    loop {
        if !tell(n) {
            return Err("Stopped.".into());
        }
        match from.read(&mut part).map_err(|_| "The download broke off.".to_string())? {
            0 => return Ok(()),
            k => file.write_all(&part[..k]).map_err(|e| e.to_string())?,
        }
        n = file.stream_position().unwrap_or(n);
    }
}

/// Checks a fetched file and puts it in its place. What is not exactly the right one is refused.
fn take_in(dir: &Path, p: &Part, new: &Path) -> Result<(), String> {
    let words = |e: std::io::Error| e.to_string();
    let mut sum = Sha256::new();
    let mut file = std::fs::File::open(new).map_err(words)?;
    let size = std::io::copy(&mut file, &mut sum).map_err(words)?;
    if size != p.size || format!("{:x}", sum.finalize()) != p.sha256 {
        return Err(format!("{} is not what it should be, so it was thrown away.", p.name));
    }
    if !p.name.ends_with(".zip") {
        drop(file);
        return std::fs::rename(new, dir.join(p.name)).map_err(words);
    }
    let half = dir.join(format!("{}.{}.new", inside(p).0, std::process::id()));
    let _ = std::fs::remove_dir_all(&half);
    std::fs::create_dir_all(&half).map_err(words)?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).map_err(|e| e.to_string())?;
        let name = f.name().map_err(|e| e.to_string())?.rsplit(['/', '\\']).next().unwrap_or("").to_string();
        // The tools and tests in it are of no use here.
        let engine = inside(p).0 == ENGINE && name.starts_with("ggml") && name.ends_with(".dll");
        if name == inside(p).1 || engine {
            std::io::copy(&mut f, &mut std::fs::File::create(half.join(name)).map_err(words)?).map_err(words)?;
        }
    }
    let place = dir.join(inside(p).0);
    let _ = std::fs::remove_dir_all(&place);
    std::fs::rename(&half, place).map_err(words)
}

// Asking for captions

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub from: f64,
    pub to: f64,
    pub text: String,
}

#[derive(Debug)]
pub enum News {
    /// One more line. It is in the file of the job already.
    Line(Line),
    /// How many seconds of the sound are done, in all.
    Heard(f64),
    /// All is done. The file stays, and `kept` finds it from now on. Without speech it is empty.
    Done(PathBuf),
    Failed(String),
}

#[derive(Clone, Default)]
pub struct Wish {
    /// The number of the sound track, as the player counts them. None is the one it would take itself.
    pub track: Option<i64>,
    /// Two letters like "de". None finds it out from the sound.
    pub language: Option<String>,
    /// Somebody sings. That is harder to find, and the lines are shorter.
    pub song: bool,
}

/// Captions in the making. They stop when this is dropped.
pub struct Job {
    /// Has all lines so far, in order. It grows, so the player has to read it again after each line. It is gone after
    /// the end, when `News::Done` names the finished one.
    pub file: PathBuf,
    child: Arc<Mutex<Option<Child>>>,
    over: Arc<AtomicBool>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.over.store(true, Ordering::SeqCst);
        if let Some(c) = self.child.lock().unwrap().as_mut() {
            let _ = c.kill();
        }
    }
}

/// The same file with the same track has the same name here, until it is changed.
fn name(file: &Path, wish: &Wish) -> Option<String> {
    let m = std::fs::metadata(file).ok()?;
    let time = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos();
    let path = std::path::absolute(file).ok()?.to_string_lossy().to_lowercase();
    let song = if wish.song { "|song 3" } else { "" };
    let all = format!("{path}|{}|{time}|{}{song}", m.len(), wish.track.unwrap_or(0));
    Some(format!("{:x}", Sha256::digest(all))[..24].to_string())
}

/// The captions that were made for this file before.
pub fn kept(file: &Path, wish: &Wish) -> Option<PathBuf> {
    let p = folder().join("made").join(format!("{}.srt", name(file, wish)?));
    p.exists().then_some(p)
}

/// Makes captions, first from `from` to the end and then what is before it. `tell` is called on another thread, and
/// not at all once the job was dropped.
pub fn start(file: &Path, from: f64, wish: &Wish, tell: impl Fn(News) + Send + 'static) -> Result<Job, String> {
    if !missing().is_empty() {
        return Err("The parts for captions are not there yet.".into());
    }
    let name = name(file, wish).ok_or("The file can't be read.")?;
    let made = folder().join("made");
    std::fs::create_dir_all(&made).map_err(|e| e.to_string())?;
    static NUMBER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let own = format!("{}-{}", std::process::id(), NUMBER.fetch_add(1, Ordering::Relaxed));
    let growing = made.join(format!("{name}.{own}.now.srt"));
    let sound = std::env::temp_dir().join(format!("oddviewer-sound-{own}"));
    sweep(&made, ".now.srt");
    sweep(&std::env::temp_dir(), "oddviewer-sound-");
    write_all(&growing, &[]).map_err(|e| e.to_string())?;
    let words: [OsString; 7] = [
        folder().into(),
        std::path::absolute(file).map_err(|e| e.to_string())?.into(),
        format!("{:.3}", from.max(0.0)).into(),
        wish.track.map_or("auto".into(), |t| t.to_string()).into(),
        wish.language.clone().unwrap_or("auto".into()).into(),
        sound.clone().into(),
        if wish.song { "song" } else { "speech" }.into(),
    ];
    let state = cards_state(&folder());
    if state.is_none() {
        // Nobody knows yet what the graphics card is worth here. This time without it, and meanwhile it is tried.
        std::thread::spawn(prepare);
    }
    let run = move |card: bool| {
        let mut words = words.to_vec();
        words.push(if card { "card" } else { "processor" }.into());
        spawn(&words)
    };
    let mut card = state == Some(true);
    let mut child = run(card).map_err(|e| e.to_string())?;
    let mut out = child.stdout.take().unwrap();
    let job = Job { file: growing.clone(), child: Arc::new(Mutex::new(Some(child))), over: Default::default() };
    let (slot, over) = (job.child.clone(), job.over.clone());
    std::thread::spawn(move || {
        let stopped = || over.load(Ordering::SeqCst);
        // What was said before the graphics card gave up is not said again.
        let (told, second) = (std::cell::RefCell::new(Vec::<f64>::new()), std::cell::Cell::new(false));
        let tell = |n: News| {
            if let News::Line(l) = &n {
                if second.get() && told.borrow().iter().any(|t| (t - l.from).abs() < 0.5) {
                    return;
                }
                told.borrow_mut().push(l.from);
            }
            if !stopped() {
                tell(n);
            }
        };
        let end = loop {
            let end = listen(out, &growing, &tell);
            // Its way in stays open until here. When this program ends early, that closes, and the other one ends too.
            let c = slot.lock().unwrap().take();
            if let Some(mut c) = c {
                let _ = c.kill();
                let _ = c.wait();
            }
            if end.is_ok() || !card || stopped() || end.as_ref().is_err_and(|e| e == NO_SOUND) {
                break end;
            }
            // Drivers can fail in many ways. The processor always works.
            card = false;
            second.set(true);
            set_cards_state(&folder(), false);
            match run(false) {
                Ok(mut c) => {
                    out = c.stdout.take().unwrap();
                    *slot.lock().unwrap() = Some(c);
                    if stopped()
                        && let Some(c) = slot.lock().unwrap().as_mut()
                    {
                        let _ = c.kill();
                    }
                }
                Err(e) => break Err(e.to_string()),
            }
        };
        let _ = std::fs::remove_file(&sound);
        let place = made.join(format!("{name}.srt"));
        tell(match end {
            Ok(lines) if !stopped() => match write_all(&place, &lines) {
                Ok(()) => News::Done(place),
                Err(e) => News::Failed(e.to_string()),
            },
            Ok(_) => News::Failed("Stopped.".into()),
            Err(e) => News::Failed(e),
        });
        let _ = std::fs::remove_file(&growing);
    });
    Ok(job)
}

const NO_SOUND: &str = "There is no sound in it that can be played.";

/// Not in the way of the video, and without a black window.
fn spawn(words: &[OsString]) -> std::io::Result<Child> {
    // With the card it needs so little of the processor that it is in nobody's way.
    let light = words.last().is_some_and(|w| w == "card");
    let priority = if light { 0x20 } else { 0x4000 };
    const NO_WINDOW: u32 = 0x0800_0000;
    second_program(words)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(priority | NO_WINDOW)
        .spawn()
}

// The graphics card

/// All graphics cards of this computer with their drivers. None when there is no real one.
fn cards() -> Option<String> {
    use windows::Win32::Graphics::Dxgi::*;
    use windows::core::Interface;
    let mut all = vec![];
    unsafe {
        let f: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        for i in 0.. {
            let Ok(a) = f.EnumAdapters1(i) else { break };
            let Ok(d) = a.GetDesc1() else { continue };
            if d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0 {
                let driver = a.CheckInterfaceSupport(&IDXGIDevice::IID).unwrap_or(0);
                all.push(format!("{:x}:{:x}:{driver:x}", d.VendorId, d.DeviceId));
            }
        }
    }
    all.sort();
    all.dedup();
    (!all.is_empty()).then(|| all.join(" "))
}

/// How many bytes the largest graphics card has for itself.
fn memory() -> u64 {
    use windows::Win32::Graphics::Dxgi::*;
    unsafe {
        let Ok(f) = CreateDXGIFactory1::<IDXGIFactory1>() else { return 0 };
        let all = (0..).map_while(|i| f.EnumAdapters1(i).ok()).filter_map(|a| a.GetDesc1().ok());
        all.map(|d| d.DedicatedVideoMemory as u64).max().unwrap_or(0)
    }
}

/// Whether the graphics card is the better one here. None when that is not known, also after a new driver.
fn cards_state(dir: &Path) -> Option<bool> {
    if !dir.join(CARD).join("ggml-vulkan.dll").exists() {
        return Some(false);
    }
    let Some(cards) = cards() else { return Some(false) };
    let said = std::fs::read_to_string(dir.join(CARD).join("tried.txt")).ok()?;
    let (good, on) = said.split_once('\n')?;
    (on == cards).then_some(good == "yes")
}

fn set_cards_state(dir: &Path, good: bool) {
    let words = format!("{}\n{}", if good { "yes" } else { "no" }, cards().unwrap_or_default());
    let _ = std::fs::write(dir.join(CARD).join("tried.txt"), words);
}

/// Tries the graphics card, once for each driver. The first time the driver has to get ready, which can take a while.
pub fn prepare() {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap();
    let dir = folder();
    if cards_state(&dir).is_some() {
        return;
    }
    let Ok(mut child) = spawn(&[dir.clone().into(), "try".into()]) else { return };
    let out = child.stdout.take().unwrap();
    let (send, answer) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let good = std::io::BufReader::new(out).lines().map_while(Result::ok).any(|l| l == "good");
        let _ = send.send(good);
    });
    let good = answer.recv_timeout(Duration::from_secs(180)).unwrap_or(false);
    let _ = child.kill();
    let _ = child.wait();
    set_cards_state(&dir, good);
}

/// The second program asks here whether the graphics card is faster and hears the same.
fn try_card(dir: &Path) -> Result<bool, String> {
    // Some tones that come and go. What it is does not matter, only that both find the same in it.
    let sound: Vec<f32> = (0..10 * RATE as usize)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let wave = |f: f32| (t * f * std::f32::consts::TAU).sin();
            (wave(140.0) + wave(420.0) * 0.6 + wave(1260.0) * 0.3) * (0.5 + 0.5 * wave(3.0)) * 0.2
        })
        .collect();
    let mut card = Whisper::new(dir, "en", true, false)?;
    let (_, first) = card.languages(&sound)?;
    let (fast, again) = card.languages(&sound)?;
    card.warm(&sound);
    let mut slow = Whisper::new(dir, "en", false, false)?;
    let (time, right) = slow.languages(&sound)?;
    let same = |a: &[f32]| a.iter().zip(&right).all(|(a, b)| (a - b).abs() < 0.1);
    let good = fast < time && same(&first) && same(&again);
    if good && dir.join(BIG).exists() {
        drop((card, slow));
        Whisper::new(dir, "en", true, true)?.warm(&sound);
    }
    Ok(good)
}

#[cfg(not(test))]
fn second_program(words: &[OsString]) -> Command {
    let mut c = Command::new(std::env::current_exe().unwrap_or_default());
    c.arg(CALL).args(words);
    c
}

/// In a test this is the program with the tests, and one of them plays the part.
#[cfg(test)]
fn second_program(words: &[OsString]) -> Command {
    let mut c = Command::new(std::env::current_exe().unwrap());
    c.args(["captions::tests::second_program", "--exact", "--ignored", "--nocapture"]);
    for (i, w) in words.iter().enumerate() {
        c.env(format!("{CALL}{i}"), w);
    }
    c
}

/// Leftovers of a program that ended early.
fn sweep(dir: &Path, part: &str) {
    for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let old =
            || f.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e.as_secs() > 86400));
        if f.file_name().to_string_lossy().contains(part) && old() {
            let _ = std::fs::remove_file(f.path());
        }
    }
}

/// Takes in what the second program says, until its end.
fn listen(out: impl Read, growing: &Path, tell: &impl Fn(News)) -> Result<Vec<Line>, String> {
    let mut lines: Vec<Line> = vec![];
    for said in std::io::BufReader::new(out).lines().map_while(Result::ok) {
        let mut w = said.splitn(4, '\t');
        let (kind, first) = (w.next(), w.next().unwrap_or(""));
        match kind {
            Some("line") => {
                let (Ok(from), Some(Ok(to)), Some(text)) = (first.parse(), w.next().map(str::parse), w.next()) else {
                    continue;
                };
                let line = Line { from, to, text: text.into() };
                let at = lines.partition_point(|l| l.from <= from);
                lines.insert(at, line.clone());
                // When the player reads it at this very moment it may refuse. The next line brings all again.
                let _ = write_all(growing, &lines);
                tell(News::Line(line));
            }
            Some("heard") => tell(News::Heard(first.parse().unwrap_or(0.0))),
            Some("failed") => return Err(first.into()),
            Some("done") => return Ok(lines),
            _ => {}
        }
    }
    Err("Making the captions ended early.".into())
}

fn write_all(p: &Path, lines: &[Line]) -> std::io::Result<()> {
    let new = p.with_extension("new");
    std::fs::write(&new, srt(lines))?;
    std::fs::rename(&new, p).inspect_err(|_| {
        let _ = std::fs::remove_file(&new);
    })
}

/// The lines as they stand in an .srt file.
pub fn srt(lines: &[Line]) -> String {
    let time = |s: f64| {
        let ms = (s.max(0.0) * 1000.0).round() as u64;
        format!("{:02}:{:02}:{:02},{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
    };
    let one = |(i, l): (usize, &Line)| format!("{}\n{} --> {}\n{}\n\n", i + 1, time(l.from), time(l.to), l.text);
    lines.iter().enumerate().map(one).collect()
}

/// The lines of a file that was made here.
pub fn read(file: &Path) -> Vec<Line> {
    let time = |s: &str| {
        let n: Vec<f64> = s.trim().split([':', ',']).filter_map(|n| n.parse().ok()).collect();
        (n.len() == 4).then(|| n[0] * 3600.0 + n[1] * 60.0 + n[2] + n[3] / 1000.0)
    };
    let all = std::fs::read_to_string(file).unwrap_or_default();
    let one = |b: &str| {
        let mut l = b.lines().skip(1);
        let (from, to) = l.next()?.split_once("-->")?;
        Some(Line { from: time(from)?, to: time(to)?, text: l.collect::<Vec<_>>().join(" ") })
    };
    all.split("\n\n").filter_map(one).collect()
}

// The second program

const CALL: &str = "--captions";

/// Does the work when this program was started for it. None for a normal start.
pub fn called() -> Option<i32> {
    let mut args = std::env::args_os().skip(1);
    (args.next()? == CALL).then(|| work(&args.collect::<Vec<_>>()))
}

fn say(words: &str) {
    let mut out = std::io::stdout().lock();
    if writeln!(out, "{words}").and_then(|()| out.flush()).is_err() {
        // Nobody listens any more.
        std::process::exit(1);
    }
}

fn work(words: &[OsString]) -> i32 {
    std::thread::spawn(|| {
        let _ = std::io::stdin().read(&mut [0]);
        std::process::exit(1);
    });
    if let [folder, what] = words
        && what == "try"
    {
        say(if try_card(Path::new(folder)) == Ok(true) { "good" } else { "bad" });
        // What a driver does at the end is not waited for.
        std::process::exit(0);
    }
    let done = hear(words);
    match &done {
        Ok(()) => say("done"),
        Err(e) => say(&format!("failed\t{e}")),
    }
    std::process::exit(done.is_err() as i32)
}

fn hear(words: &[OsString]) -> Result<(), String> {
    let [folder, file, from, track, language, sound, what, card] = words else { return Err("Wrong call.".into()) };
    let song = what == "song";
    let (track, from) = (track.to_string_lossy(), from.to_string_lossy().parse::<f64>().unwrap_or(0.0));
    let (dir, card) = (PathBuf::from(folder), card == "card");
    let mut w = Whisper::new(&dir, &language.to_string_lossy(), card, card && !song)?;
    if song {
        w.for_song(card);
        if card && dir.join(BIG).exists() {
            // It takes a moment to load, and there is enough to do until then.
            w.large = Some(Large::Loads(std::thread::spawn(move || {
                let mut w = Whisper::new(&dir, "en", true, true)?;
                w.for_song(true);
                Ok(Own(Box::new(w)))
            })));
        }
    }
    let mut heard = 0.0;
    // A song is short and has to be heard as a whole: the end alone can sound as if nobody sings in it. Parts that
    // come after this moment go first.
    w.first = from;
    let from = if song { 0.0 } else { from };
    let mut one = |from: f64, to: Option<f64>, quick: bool| -> Result<(), String> {
        let mut s = Sound::open(Path::new(file), Path::new(sound), &track, from, to)?;
        // A short piece first, so that the first line is there at once.
        let mut long = if quick && !song { 30.0 } else { LONG };
        while let Some((at, piece)) = s.next(long) {
            if song {
                w.hear_song(&piece, from + at)?;
            } else {
                w.hear(&piece, from + at)?;
            }
            heard += piece.len() as f64 / RATE;
            say(&format!("heard\t{heard:.1}"));
            long = LONG;
        }
        if s.failed && !s.any {
            return Err(NO_SOUND.into());
        }
        Ok(())
    };
    // At the very end there may be nothing left to hear, and that is no reason to give up on the rest.
    let first = one(from, None, true);
    if from < 0.5 { first } else { one(0.0, Some(from), first.is_err()) }
}

// The sound

const RATE: f64 = 16000.0;
const LONG: f64 = 300.0;

#[repr(C)]
struct Event {
    id: c_int,
    error: c_int,
    reply: u64,
    data: *mut c_void,
}

fn c(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap()
}

/// A player without picture and loudspeaker. It writes the sound into a file, much faster than it would be heard.
struct Sound {
    l: &'static Lib,
    h: *mut c_void,
    file: std::fs::File,
    path: PathBuf,
    /// How many samples come before the place where it should start.
    skip: usize,
    /// How many samples were taken out before `rest`.
    taken: usize,
    rest: Vec<f32>,
    failed: bool,
    any: bool,
}

impl Sound {
    fn open(file: &Path, to: &Path, track: &str, from: f64, until: Option<f64>) -> Result<Sound, String> {
        let l = lib().ok_or("The player is not there.")?;
        // The sound can begin later than the picture. After a jump the player knows that, but at the start it does not.
        // So a place near the start is not jumped to.
        let (from, skip) = if from < 60.0 { (0.0, (from * RATE) as usize) } else { (from, 0) };
        let first = if from == 0.0 { ":first_pts=0" } else { "" };
        std::fs::write(to, []).map_err(|e| e.to_string())?;
        let out = std::fs::File::open(to).map_err(|e| e.to_string())?;
        unsafe {
            let h = (l.create)();
            if h.is_null() {
                return Err("The player does not start.".into());
            }
            for (n, v) in [
                ("config", "no"),
                ("terminal", "no"),
                ("load-scripts", "no"),
                // A video can name addresses in the web. Nothing is ever fetched.
                ("access-references", "no"),
                ("ytdl", "no"),
                ("autoload-files", "no"),
                ("idle", "yes"),
                ("vid", "no"),
                ("sid", "no"),
                ("aid", track),
                ("ao", "pcm"),
                ("ao-pcm-file", &to.to_string_lossy()),
                ("ao-pcm-waveheader", "no"),
                ("audio-format", "s16"),
                ("audio-samplerate", "16000"),
                ("audio-channels", "mono"),
                // Holes in the sound become silence, also one at the start, or all after them would come too early.
                ("af", &format!("lavfi=[aresample=16000:async=1:min_hard_comp=0.05{first}]")),
                ("hr-seek", "yes"),
                ("start", &if from > 0.0 { format!("{from:.3}") } else { "none".into() }),
                ("end", &until.map_or("none".into(), |t| format!("{t:.3}"))),
                ("demuxer-max-bytes", "50MiB"),
                ("demuxer-max-back-bytes", "0"),
            ] {
                (l.set_option_string)(h, c(n).as_ptr(), c(v).as_ptr());
            }
            if (l.initialize)(h) < 0 {
                (l.terminate_destroy)(h);
                return Err("The player does not start.".into());
            }
            let words = [c("loadfile"), c(&file.to_string_lossy())];
            (l.command_async)(h, 0, [words[0].as_ptr(), words[1].as_ptr(), std::ptr::null()].as_ptr());
            Ok(Sound { l, h, file: out, path: to.into(), skip, taken: 0, rest: vec![], failed: false, any: false })
        }
    }

    fn pause(&self, on: bool) {
        let v = c(if on { "yes" } else { "no" });
        let mut p = v.as_ptr();
        unsafe { (self.l.set_property_async)(self.h, 0, c("pause").as_ptr(), 1, &mut p as *mut _ as *mut _) };
    }

    fn read(&mut self) {
        let mut b = vec![];
        let _ = self.file.read_to_end(&mut b);
        if b.len() % 2 == 1 {
            b.pop();
            let _ = self.file.seek(SeekFrom::Current(-1));
        }
        self.any |= !b.is_empty();
        self.rest.extend(b.chunks_exact(2).map(|s| i16::from_le_bytes([s[0], s[1]]) as f32 / 32768.0));
        let n = self.skip.min(self.rest.len());
        self.rest.drain(..n);
        self.skip -= n;
    }

    /// The next piece of about that many seconds, and where it starts. It ends where it is quiet, not within a word.
    fn next(&mut self, long: f64) -> Option<(f64, Vec<f32>)> {
        let want = (long * RATE) as usize;
        if !self.h.is_null() && self.rest.len() < want {
            self.pause(false);
        }
        while !self.h.is_null() && self.rest.len() < want {
            let e = unsafe { &*((self.l.wait_event)(self.h, 0.02) as *const Event) };
            if e.id == 1 || e.id == 7 {
                // The first number in what comes with the end says why, and 4 is an error.
                self.failed = e.id == 1 || unsafe { *(e.data as *const c_int) } == 4;
                self.close();
            }
            self.read();
        }
        // It would read the whole film otherwise, while the disk is needed for playing it.
        if !self.h.is_null() {
            self.pause(true);
        }
        let n = if self.rest.len() > want { quiet_place(&self.rest[..want]) } else { self.rest.len() };
        let at = self.taken as f64 / RATE;
        self.taken += n;
        let piece: Vec<f32> = self.rest.drain(..n).collect();
        (!piece.is_empty()).then_some((at, piece))
    }

    /// Only after this the last bit is in the file.
    fn close(&mut self) {
        if !self.h.is_null() {
            unsafe { (self.l.terminate_destroy)(self.h) };
            self.h = std::ptr::null_mut();
        }
    }
}

impl Drop for Sound {
    fn drop(&mut self) {
        self.close();
        let _ = std::fs::remove_file(&self.path);
    }
}

/// The middle of the quietest 0.3 seconds in the last part.
fn quiet_place(s: &[f32]) -> usize {
    const STEP: usize = 800;
    let from = s.len() - (s.len() / 5).min(10 * RATE as usize);
    let loud: Vec<f32> = s[from..].chunks_exact(STEP).map(|p| p.iter().map(|v| v * v).sum()).collect();
    let sums = loud.windows(6).map(|w| w.iter().sum::<f32>()).enumerate();
    sums.min_by(|a, b| a.1.total_cmp(&b.1)).map_or(s.len(), |(i, _)| from + (i + 3) * STEP)
}

// whisper.cpp

/// The same as `whisper_full_params` in whisper.h of the version above. It has to be looked at again for a newer one.
#[repr(C)]
#[derive(Clone, Copy)]
struct Params {
    strategy: c_int,
    threads: c_int,
    max_text_ctx: c_int,
    offset_ms: c_int,
    duration_ms: c_int,
    translate: bool,
    no_context: bool,
    no_timestamps: bool,
    single_segment: bool,
    print_special: bool,
    print_progress: bool,
    print_realtime: bool,
    print_timestamps: bool,
    token_timestamps: bool,
    thold_pt: f32,
    thold_ptsum: f32,
    max_len: c_int,
    split_on_word: bool,
    max_tokens: c_int,
    debug_mode: bool,
    audio_ctx: c_int,
    tdrz_enable: bool,
    suppress_regex: *const c_char,
    initial_prompt: *const c_char,
    carry_initial_prompt: bool,
    prompt_tokens: *const c_int,
    prompt_n_tokens: c_int,
    language: *const c_char,
    detect_language: bool,
    suppress_blank: bool,
    suppress_nst: bool,
    temperature: f32,
    max_initial_ts: f32,
    length_penalty: f32,
    temperature_inc: f32,
    entropy_thold: f32,
    logprob_thold: f32,
    no_speech_thold: f32,
    best_of: c_int,
    beam_size: c_int,
    patience: f32,
    new_segment: Option<unsafe extern "C" fn(*mut c_void, *mut c_void, c_int, *mut c_void)>,
    new_segment_data: *mut c_void,
    progress: *const c_void,
    progress_data: *mut c_void,
    encoder_begin: *const c_void,
    encoder_begin_data: *mut c_void,
    abort: *const c_void,
    abort_data: *mut c_void,
    logits_filter: *const c_void,
    logits_filter_data: *mut c_void,
    grammar_rules: *const c_void,
    n_grammar_rules: usize,
    i_start_rule: usize,
    grammar_penalty: f32,
    vad: bool,
    vad_model: *const c_char,
    vad_threshold: f32,
    vad_min_speech_ms: c_int,
    vad_min_silence_ms: c_int,
    vad_max_speech_s: f32,
    vad_speech_pad_ms: c_int,
    vad_samples_overlap: f32,
}

/// Gets a function out of a library, with the type of the place it goes to.
unsafe fn function<F: Copy>(m: HMODULE, name: &CStr) -> Result<F, String> {
    let f = unsafe { GetProcAddress(m, PCSTR(name.as_ptr() as *const u8)) };
    let f = f.ok_or_else(|| format!("whisper.cpp has no {}.", name.to_string_lossy()))?;
    Ok(unsafe { std::mem::transmute_copy(&f) })
}

/// How many cores have nothing to do right now, but at least two.
fn free_cores() -> usize {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::GetSystemTimes;
    let times = || {
        let mut t = [FILETIME::default(); 3];
        let [idle, kernel, user] = &mut t;
        let _ = unsafe { GetSystemTimes(Some(idle), Some(kernel), Some(user)) };
        t.map(|t| (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64)
    };
    let a = times();
    std::thread::sleep(Duration::from_millis(150));
    let b = times();
    let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
    // The time without work is a part of the first of the other two.
    let all = (b[1] - a[1] + b[2] - a[2]).max(1) as f64;
    (((b[0] - a[0]) as f64 / all * cores as f64).round() as usize).max(2)
}

type Ctx = *mut c_void;

const WRONG: &str = "The speech could not be understood.";

/// The same as in whisper.h, too.
#[repr(C)]
#[derive(Clone, Copy)]
struct VadParams {
    threshold: f32,
    min_speech_ms: c_int,
    min_silence_ms: c_int,
    max_speech_s: f32,
    speech_pad_ms: c_int,
    samples_overlap: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct VadStart {
    threads: c_int,
    gpu: bool,
    gpu_device: c_int,
}

struct Whisper {
    full: unsafe extern "C" fn(Ctx, Params, *const f32, c_int) -> c_int,
    to_mel: unsafe extern "C" fn(Ctx, *const f32, c_int, c_int) -> c_int,
    detect: unsafe extern "C" fn(Ctx, c_int, c_int, *mut f32) -> c_int,
    lang_str: unsafe extern "C" fn(c_int) -> *const c_char,
    ctx: Ctx,
    params: Params,
    vad: Vad,
    /// What `params` points to.
    language: CString,
    sure: bool,
    /// It has the large model.
    big: bool,
    /// It has time for more than what is needed most.
    card: bool,
    /// The one that writes the words of a song, when this one has found that somebody sings.
    large: Option<Large>,
    /// Somebody sang in it before.
    sang: bool,
    /// Where the song is played now.
    first: f64,
    to: Box<Saying>,
}

enum Large {
    Loads(std::thread::JoinHandle<Result<Own, String>>),
    There(Box<Whisper>),
}

/// It goes from the thread that loads it to the one that uses it, and is never in two at once.
struct Own(Box<Whisper>);

unsafe impl Send for Own {}

/// Finds where somebody speaks.
struct Vad {
    find: unsafe extern "C" fn(Ctx, VadParams, *const f32, c_int) -> *mut c_void,
    count: unsafe extern "C" fn(*mut c_void) -> c_int,
    t0: unsafe extern "C" fn(*mut c_void, c_int) -> f32,
    t1: unsafe extern "C" fn(*mut c_void, c_int) -> f32,
    free: unsafe extern "C" fn(*mut c_void),
    ctx: Ctx,
    params: VadParams,
}

struct Saying {
    t0: unsafe extern "C" fn(Ctx, c_int) -> i64,
    t1: unsafe extern "C" fn(Ctx, c_int) -> i64,
    text: unsafe extern "C" fn(Ctx, c_int) -> *const c_char,
    count: unsafe extern "C" fn(Ctx) -> c_int,
    /// Where the part starts that is being heard, and where it ends.
    at: (f64, f64),
    last: Vec<String>,
    /// How many letters a line may have.
    most: usize,
    tokens: unsafe extern "C" fn(Ctx, c_int) -> c_int,
    token_p: unsafe extern "C" fn(Ctx, c_int, c_int) -> f32,
    song: bool,
    /// It was made to write words even where it hears none, so only good ones count.
    strict: bool,
    /// It only counts.
    quiet: bool,
    /// From when to when the lines of a song are.
    found: Vec<(f64, f64)>,
}

unsafe extern "C" fn silent(_: c_int, _: *const c_char, _: *mut c_void) {}

unsafe extern "C" fn new_lines(ctx: Ctx, _: *mut c_void, new: c_int, s: *mut c_void) {
    let s = unsafe { &mut *(s as *mut Saying) };
    let n = unsafe { (s.count)(ctx) };
    for i in (n - new).max(0)..n {
        let (t0, t1, text) = unsafe { ((s.t0)(ctx, i), (s.t1)(ctx, i), CStr::from_ptr((s.text)(ctx, i))) };
        let text = clean(&text.to_string_lossy());
        if s.song {
            let k = unsafe { (s.tokens)(ctx, i) };
            let sum: f32 = (0..k).map(|j| unsafe { (s.token_p)(ctx, i, j) }.max(1e-9).ln()).sum();
            let sure = (sum / k.max(1) as f32).exp();
            // One line for half a minute is a guess, and so is one that it is all too sure of after saying it before.
            let long = t1 - t0 > 2400;
            let again = sure > 0.95 && s.last.last() == Some(&text);
            if !is_sung(&text) || long || again || s.strict && (sure < 0.4 || text.split_whitespace().count() < 4) {
                continue;
            }
        }
        // A mishearing that does not stop shows itself by saying the same again and again.
        if text.is_empty() || s.last.iter().all(|l| *l == text) {
            continue;
        }
        s.last.remove(0);
        s.last.push(text.clone());
        let time = |t: i64| (s.at.0 + t as f64 / 100.0).min(s.at.1);
        let (mut from, to) = (time(t0), time(t1).max(time(t0) + 0.3));
        if s.song {
            from = later(from, to, &text);
            s.found.push((from, to));
            if s.quiet {
                continue;
            }
        }
        for l in short(Line { from, to, text }, s.most) {
            say(&format!("line\t{:.3}\t{:.3}\t{}", l.from, l.to, l.text));
        }
    }
}

impl Whisper {
    fn new(folder: &Path, language: &str, card: bool, big: bool) -> Result<Whisper, String> {
        let dir = folder.join(ENGINE);
        unsafe {
            let load = |n: &str| {
                let p = HSTRING::from(dir.join(n).as_os_str());
                LoadLibraryExW(&p, None, LOAD_WITH_ALTERED_SEARCH_PATH)
                    .map_err(|_| "Captions need the Visual C++ Runtime of Microsoft.".to_string())
            };
            let (ggml, w) = (load("ggml.dll")?, load("whisper.dll")?);
            let quiet: unsafe extern "C" fn(unsafe extern "C" fn(c_int, *const c_char, *mut c_void), *mut c_void) =
                function(w, c"whisper_log_set")?;
            quiet(silent, std::ptr::null_mut());
            // There is one for each kind of processor. It takes the best that runs here.
            static FOUND: std::sync::Once = std::sync::Once::new();
            let find: unsafe extern "C" fn(*const c_char) = function(ggml, c"ggml_backend_load_all_from_path")?;
            let one: unsafe extern "C" fn(*const c_char) -> *mut c_void = function(ggml, c"ggml_backend_load")?;
            FOUND.call_once(|| {
                if card {
                    one(c(&folder.join(CARD).join("ggml-vulkan.dll").to_string_lossy()).as_ptr());
                }
                find(c(&dir.to_string_lossy()).as_ptr());
            });
            // One that can compute, alone or as a part of the processor
            let by_type: unsafe extern "C" fn(c_int) -> *mut c_void = function(ggml, c"ggml_backend_dev_by_type")?;
            if card && by_type(1).is_null() && by_type(2).is_null() {
                return Err("The graphics card can't be used.".into());
            }
            let count: unsafe extern "C" fn() -> usize = function(ggml, c"ggml_backend_dev_count")?;
            if count() == 0 {
                return Err("Captions need the Visual C++ Runtime of Microsoft.".into());
            }
            // These are larger than what fits into a register, so they go by address, as Windows does it in C.
            let defaults: unsafe extern "C" fn() -> *mut c_void =
                function(w, c"whisper_context_default_params_by_ref")?;
            let init: unsafe extern "C" fn(*const c_char, *mut c_void) -> Ctx =
                function(w, c"whisper_init_from_file_with_params")?;
            // The first thing in there is whether to use the graphics card.
            let how = defaults();
            *(how as *mut bool) = card;
            let load = |model: &str| init(c(&folder.join(model).to_string_lossy()).as_ptr(), how);
            let mut big = big && folder.join(BIG).exists();
            let mut ctx = if big { load(BIG) } else { load(MODEL) };
            if big && ctx.is_null() {
                (ctx, big) = (load(MODEL), false);
            }
            if ctx.is_null() {
                return Err("What was fetched for captions can't be read.".into());
            }
            let defaults: unsafe extern "C" fn(c_int) -> *const Params =
                function(w, c"whisper_full_default_params_by_ref")?;
            let mut params = *defaults(0);
            let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
            // They wait for each other all the time. With the card, more of them only stand in the way, above all while
            // something else keeps the processor busy.
            params.threads = if card { 2 } else { (cores / 2).min(free_cores()).clamp(1, 12) as c_int };
            // What it wrote before leads it astray more often than it helps.
            params.max_text_ctx = 0;
            params.print_progress = false;
            params.print_timestamps = false;
            params.new_segment = Some(new_lines);
            let start: unsafe extern "C" fn(*const c_char, VadStart) -> Ctx =
                function(w, c"whisper_vad_init_from_file_with_params")?;
            let defaults: unsafe extern "C" fn() -> VadParams = function(w, c"whisper_vad_default_params")?;
            let vad = Vad {
                find: function(w, c"whisper_vad_segments_from_samples")?,
                count: function(w, c"whisper_vad_segments_n_segments")?,
                t0: function(w, c"whisper_vad_segments_get_segment_t0")?,
                t1: function(w, c"whisper_vad_segments_get_segment_t1")?,
                free: function(w, c"whisper_vad_free_segments")?,
                ctx: start(
                    c(&folder.join(SPEECH).to_string_lossy()).as_ptr(),
                    VadStart { threads: 1, gpu: false, gpu_device: 0 },
                ),
                params: VadParams { speech_pad_ms: 200, ..defaults() },
            };
            if vad.ctx.is_null() {
                return Err("What was fetched for captions can't be read.".into());
            }
            let to = Box::new(Saying {
                t0: function(w, c"whisper_full_get_segment_t0")?,
                t1: function(w, c"whisper_full_get_segment_t1")?,
                text: function(w, c"whisper_full_get_segment_text")?,
                count: function(w, c"whisper_full_n_segments")?,
                at: (0.0, 0.0),
                last: vec![String::new(); 2],
                most: 84,
                tokens: function(w, c"whisper_full_n_tokens")?,
                token_p: function(w, c"whisper_full_get_token_p")?,
                song: false,
                strict: false,
                quiet: false,
                found: vec![],
            });
            Ok(Whisper {
                full: function(w, c"whisper_full")?,
                to_mel: function(w, c"whisper_pcm_to_mel")?,
                detect: function(w, c"whisper_lang_auto_detect")?,
                lang_str: function(w, c"whisper_lang_str")?,
                ctx,
                params,
                language: c(language),
                vad,
                sure: language != "auto",
                big,
                card,
                large: None,
                sang: false,
                first: 0.0,
                to,
            })
        }
    }

    /// How likely each language is, and how many seconds it took to find out.
    fn languages(&mut self, sound: &[f32]) -> Result<(f64, Vec<f32>), String> {
        let (began, threads) = (std::time::Instant::now(), self.params.threads);
        // More room than there are languages
        let mut all = vec![0.0; 256];
        let found = unsafe {
            (self.to_mel)(self.ctx, sound.as_ptr(), sound.len() as c_int, threads) == 0
                && (self.detect)(self.ctx, 0, threads, all.as_mut_ptr()) >= 0
        };
        if found && all.iter().all(|p| p.is_finite()) {
            Ok((began.elapsed().as_secs_f64(), all))
        } else {
            Err(WRONG.into())
        }
    }

    /// The driver keeps what it makes ready here for the next time.
    fn warm(&mut self, sound: &[f32]) {
        let (language, mut p) = (c("en"), self.params);
        (p.language, p.new_segment, p.max_tokens) = (language.as_ptr(), None, 24);
        for size in [768, 0] {
            p.audio_ctx = size;
            unsafe { (self.full)(self.ctx, p, sound.as_ptr(), sound.len() as c_int) };
        }
    }

    fn hear(&mut self, sound: &[f32], at: f64) -> Result<(), String> {
        // Without looking for speech first it makes up words where there is only music or silence.
        let speech = self.vad.speech(sound).ok_or(WRONG)?;
        self.hear_there(sound, at, speech)
    }

    fn hear_there(&mut self, sound: &[f32], at: f64, speech: Vec<Range<usize>>) -> Result<(), String> {
        let wrong = || WRONG.to_string();
        if speech.is_empty() {
            return Ok(());
        }
        if !self.sure {
            let some: Vec<f32> =
                speech.iter().flat_map(|r| &sound[r.clone()]).take(30 * RATE as usize).copied().collect();
            let (_, all) = self.languages(&some)?;
            let best = (0..all.len()).max_by(|a, b| all[*a].total_cmp(&all[*b])).unwrap_or(0);
            let l = unsafe { (self.lang_str)(best as c_int) };
            if l.is_null() {
                return Err(wrong());
            }
            // Two pieces that agree settle the language, or one without a doubt. Otherwise it may be a few foreign words.
            let l = unsafe { CStr::from_ptr(l) }.to_owned();
            self.sure = l == self.language || all[best] > 0.9;
            self.language = l;
        }
        self.params.language = self.language.as_ptr();
        let mut parts = together(speech, 2 * RATE as usize);
        // Outside of songs `first` is 0, and nothing changes its place.
        parts.sort_by_key(|r| at + r.end as f64 / RATE <= self.first && self.to.song);
        for r in parts {
            let part = &sound[r.clone()];
            self.to.at = (at + r.start as f64 / RATE, at + r.end as f64 / RATE);
            self.params.new_segment_data = &mut *self.to as *mut Saying as *mut c_void;
            // It always looks at 30 seconds. For a few words half of that is enough and twice as fast, but with more
            // words it begins to make mistakes.
            self.params.audio_ctx = if part.len() < 8 * RATE as usize { 768 } else { 0 };
            if unsafe { (self.full)(self.ctx, self.params, part.as_ptr(), part.len() as c_int) } != 0 {
                return Err(wrong());
            }
        }
        Ok(())
    }
}

impl Whisper {
    fn for_song(&mut self, card: bool) {
        self.to.song = true;
        // A chorus says the same again and again.
        self.to.last = vec![String::new(); 5];
        self.to.most = 44;
        self.params.max_tokens = 160;
        self.params.temperature_inc = if card { 0.5 } else { 0.0 };
        self.card = card;
        // It follows a few ways to understand it and takes the best. That finds much more of what is sung.
        (self.params.strategy, self.params.beam_size) = (1, if card { 5 } else { 4 });
    }

    /// Whether somebody sings in it. It begins where that is most likely, and stops when it is sure.
    fn sings(&mut self, sound: &[f32]) -> Result<bool, String> {
        const WINDOW: usize = 30 * RATE as usize;
        self.to.found.clear();
        self.to.quiet = true;
        let before = std::mem::replace(&mut self.params.temperature_inc, 0.0);
        let n = sound.len().div_ceil(WINDOW);
        for i in (0..n).map(|i| (i + n / 4) % n) {
            self.listen_to(&sound[i * WINDOW..sound.len().min((i + 1) * WINDOW)], 0.0, false)?;
            if self.to.found.len() > 1 {
                break;
            }
        }
        (self.to.quiet, self.params.temperature_inc) = (false, before);
        self.to.last.fill(String::new());
        Ok(self.to.found.len() > 1)
    }

    /// Singing is too different from speech to look for it first. So it listens to everything, and what it makes up
    /// where nobody sings is left out.
    fn hear_song(&mut self, sound: &[f32], at: f64) -> Result<(), String> {
        const WINDOW: usize = 30 * RATE as usize;
        let clear = self.vad.speech(sound).ok_or(WRONG)?;
        let speech: usize = clear.iter().map(|r| r.len()).sum();
        // The processor has no time for the rest when most of the voice is clear anyway, and one way to
        // understand it is enough then.
        if !self.card && speech * 5 > sound.len() {
            self.params.strategy = 0;
            let done = self.hear_there(sound, at, clear);
            self.params.strategy = 1;
            return done;
        }
        if !self.sure {
            // The first seconds are often only music, so it asks at three places.
            let mut all = vec![0.0; 256];
            for part in [0.25, 0.5, 0.75] {
                let from = ((sound.len() as f64 * part) as usize).min(sound.len().saturating_sub(WINDOW));
                let (_, l) = self.languages(&sound[from..sound.len().min(from + WINDOW)])?;
                all.iter_mut().zip(l).for_each(|(a, b)| *a += b / 3.0);
            }
            // They stand in the order of how much it knows of each. In music without words it likes to hear the last ones.
            let best = (0..35).max_by(|a, b| all[*a].total_cmp(&all[*b])).unwrap_or(0);
            let l = unsafe { (self.lang_str)(best as c_int) };
            self.sure = all[best] > 0.5 && !l.is_null();
            self.language = if self.sure { unsafe { CStr::from_ptr(l) }.to_owned() } else { c("en") };
        }
        self.params.language = self.language.as_ptr();
        let Some(large) = self.large.take() else { return self.write_song(sound, at, clear) };
        // The large model makes up words for music without any. The small one does not, so it is asked first.
        if speech <= 5 * RATE as usize && !self.sang && !self.sings(sound)? {
            self.large = Some(large);
            return Ok(());
        }
        let mut w = match large {
            Large::There(w) => w,
            Large::Loads(t) => match t.join() {
                Ok(Ok(w)) => w.0,
                _ => return self.write_song(sound, at, clear),
            },
        };
        self.sang = true;
        w.first = self.first;
        w.language = self.language.clone();
        w.params.language = w.language.as_ptr();
        let done = w.write_song(sound, at, clear);
        self.large = Some(Large::There(w));
        done
    }

    fn write_song(&mut self, sound: &[f32], at: f64, mut clear: Vec<Range<usize>>) -> Result<(), String> {
        self.to.found.clear();
        let first = self.first;
        clear.sort_by_key(|r| at + r.end as f64 / RATE <= first);
        let gaps = |found: &[(f64, f64)], from, to| {
            let mut all = gaps(found, from, to);
            all.sort_by_key(|g| g.1 <= first);
            all
        };
        let place = |t: f64| (((t - at) * RATE) as usize).min(sound.len());
        let end = at + sound.len() as f64 / RATE;
        // Where a voice is clear the times are best, then everything else.
        for r in clear {
            if r.len() > RATE as usize {
                self.listen_to(&sound[r.clone()], at + r.start as f64 / RATE, false)?;
            }
        }
        for (from, to) in gaps(&self.to.found, at, end) {
            self.listen_to(&sound[place(from)..place(to)], from, false)?;
        }
        if self.to.found.len() < 3 || self.big || !self.card {
            return Ok(());
        }
        // Somebody sings here. Where it wrote nothing for a while it listens once more, harder.
        for (from, to) in gaps(&self.to.found, at, end) {
            self.listen_to(&sound[place(from)..place(to)], from, true)?;
        }
        Ok(())
    }

    fn listen_to(&mut self, part: &[f32], at: f64, strict: bool) -> Result<(), String> {
        self.to.at = (at, at + part.len() as f64 / RATE);
        self.to.strict = strict;
        self.params.suppress_nst = strict;
        self.params.audio_ctx = 0;
        self.params.new_segment_data = &mut *self.to as *mut Saying as *mut c_void;
        let done = unsafe { (self.full)(self.ctx, self.params, part.as_ptr(), part.len() as c_int) };
        if done == 0 { Ok(()) } else { Err(WRONG.into()) }
    }
}

/// The parts of a song where no line was found for long.
fn gaps(found: &[(f64, f64)], from: f64, to: f64) -> Vec<(f64, f64)> {
    let mut found = found.to_vec();
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (mut all, mut at) = (vec![], from);
    for (a, b) in found.into_iter().chain([(to, to)]) {
        if a - at > 7.0 {
            all.push((at, a));
        }
        at = b.max(at);
    }
    all
}

/// After a part without words a line often begins too early. Nobody takes that long for so few letters.
fn later(from: f64, to: f64, text: &str) -> f64 {
    let usual = 1.5 + text.chars().count() as f64 * 0.09;
    if to - from > usual * 1.8 { to - usual } else { from }
}

/// Not what is made up out of music: the same few words over and over, and what stands under many videos.
fn is_sung(text: &str) -> bool {
    let low = text.to_lowercase();
    let all: Vec<&str> = low.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let mut some = all.clone();
    some.sort();
    some.dedup();
    let text = all.join(" ");
    let whole = ["thank you", "thank you very much", "music playing", "upbeat music", "music", "you", "bye", "the end"];
    let parts = [
        "next video",
        "next episode",
        "see you next time",
        "see you in the next",
        "be right back",
        "to be continued",
        "for watching",
        "subscribe",
        "transcription by",
        "transcribed by",
        "subtitles by",
        "captions by",
        "this video",
        "this is a production",
        "department of",
        "for more information",
        "amara org",
        "www",
    ];
    // One word that never ends. Japanese and Chinese have long ones too, but not from the same few letters.
    let endless = all.iter().any(|w| {
        let some: std::collections::HashSet<char> = w.chars().collect();
        w.chars().count() > 30 && some.len() < 6
    });
    let same = all.len() >= 8 && some.len() * 4 <= all.len();
    !(all.is_empty() || endless || same || whole.contains(&&*text) || parts.iter().any(|p| text.contains(p)))
}

impl Vad {
    fn speech(&self, sound: &[f32]) -> Option<Vec<Range<usize>>> {
        unsafe {
            let all = (self.find)(self.ctx, self.params, sound.as_ptr(), sound.len() as c_int);
            if all.is_null() {
                return None;
            }
            // In hundredths of a second
            let place = |t: f32| ((t.max(0.0) as f64 / 100.0 * RATE) as usize).min(sound.len());
            let found = (0..(self.count)(all)).map(|i| place((self.t0)(all, i))..place((self.t1)(all, i)));
            let found = found.filter(|r| r.len() > RATE as usize / 5).collect();
            (self.free)(all);
            Some(found)
        }
    }
}

/// Speech with only a short pause between is heard as one. Over a long pause a line would stay until the next words.
fn together(speech: Vec<Range<usize>>, pause: usize) -> Vec<Range<usize>> {
    let mut all: Vec<Range<usize>> = vec![];
    for r in speech {
        match all.last_mut() {
            Some(l) if r.start < l.end + pause => l.end = r.end.max(l.end),
            _ => all.push(r),
        }
    }
    all
}

/// Without signs that could not be read, and nothing when it only names a noise, like "[Music]".
fn clean(text: &str) -> String {
    let text = text.replace(['\u{fffd}', '♪', '♫'], "").split_whitespace().collect::<Vec<_>>().join(" ");
    let around = |a, b| text.starts_with(a) && text.ends_with(b) && text.matches(a).count() == 1;
    let noise = around('[', ']') || around('(', ')') || !text.chars().any(char::is_alphanumeric);
    if noise { String::new() } else { text }
}

/// Cuts a long line into ones that can be read, best after a sentence. Each gets time for its share of the letters.
fn short(l: Line, most: usize) -> Vec<Line> {
    // Signs of Chinese, Japanese, and Korean are twice as wide, and many have no spaces between them.
    let wide = |c: char| {
        if matches!(c as u32, 0x1100..0x1200 | 0x2e80..0xd7b0 | 0xf900..0xfb00 | 0xff00..0xff61) { 2 } else { 1 }
    };
    let all: usize = l.text.chars().map(wide).sum();
    let count = all.div_ceil(most);
    if count < 2 {
        return vec![l];
    }
    let (goal, each) = (all / count, (l.to - l.from) / all as f64);
    let (mut lines, mut text, mut n, mut from) = (vec![], String::new(), 0, l.from);
    for ch in l.text.chars() {
        text.push(ch);
        n += wide(ch);
        let end = text.trim_end().ends_with(['.', '?', '!', ',', ';', ':', '。', '、', '？', '！', '，']);
        let gap = ch == ' ' || wide(ch) == 2;
        if gap && (n >= goal || end && n * 2 >= goal) {
            let to = from + each * n as f64;
            lines.push(Line { from, to, text: text.trim().into() });
            (text, n, from) = (String::new(), 0, to);
        }
    }
    if !text.trim().is_empty() {
        lines.push(Line { from, to: l.to, text: text.trim().into() });
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("oddviewer-captions-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Not a test. `start` runs this as the second program.
    #[test]
    #[ignore]
    fn second_program() {
        let words: Vec<OsString> = (0..8).map_while(|i| std::env::var_os(format!("{CALL}{i}"))).collect();
        if words.len() == 8 || words.len() == 2 {
            println!();
            std::process::exit(work(&words));
        }
    }

    #[test]
    fn times_and_order() {
        let l = |from, to, text: &str| Line { from, to, text: text.into() };
        assert_eq!(srt(&[l(3661.5, 3662.0, "a")]), "1\n01:01:01,500 --> 01:01:02,000\na\n\n");
        let d = scratch("order");
        let said = "noise\nline\t9\t10\tb\nheard\t30\nline\t1.5\t2\ta\tc\nline\tx\ndone\n";
        let lines = listen(said.as_bytes(), &d.join("a.srt"), &|_| {}).unwrap();
        assert_eq!(lines, [l(1.5, 2.0, "a\tc"), l(9.0, 10.0, "b")]);
        assert_eq!(std::fs::read_to_string(d.join("a.srt")).unwrap(), srt(&lines));
        assert_eq!(read(&d.join("a.srt")), lines);
        assert!(listen("line\t1\t2\ta\n".as_bytes(), &d.join("a.srt"), &|_| {}).is_err());
        assert_eq!(listen("failed\tno\n".as_bytes(), &d.join("a.srt"), &|_| {}).unwrap_err(), "no");
    }

    #[test]
    fn noises_are_left_out() {
        assert_eq!([" [Music]", "(sighs) ", "♪ ♪", "..."].map(clean), [""; 4]);
        assert_eq!(clean(" \u{fffd}Yes,  (no) \n maybe (so)"), "Yes, (no) maybe (so)");
        assert_eq!(clean("(a) or (b)"), "(a) or (b)");
    }

    #[test]
    fn songs() {
        assert_eq!(clean("♪ I am here ♪"), "I am here");
        assert!(is_sung("Oh oh oh oh oh oh") && is_sung("Thank you for the light"));
        assert!(!is_sung("Thank you.") && !is_sung(&"nini ".repeat(12)));
        assert!(!is_sung("We'll see you next time!") && !is_sung(&format!("N{}", "a".repeat(40))));
        assert!(is_sung(&('あ'..='ん').take(40).collect::<String>()));
        assert_eq!(gaps(&[(30.0, 32.0), (10.0, 12.0), (34.0, 36.0)], 5.0, 50.0), [(12.0, 30.0), (36.0, 50.0)]);
        assert_eq!(later(10.0, 14.0, "I left the light on in the kitchen"), 10.0);
        assert!(later(0.0, 22.0, "I left the light on in the kitchen") > 16.0);
    }

    #[test]
    fn long_lines() {
        let text = "One two three four five, six seven eight nine ten. ".repeat(5);
        let l = short(Line { from: 10.0, to: 30.0, text: text.trim().into() }, 84);
        assert!(l.len() > 2 && l.iter().all(|l| l.text.len() < 95 && l.to > l.from), "{l:?}");
        assert!(l[0].from == 10.0 && l.last().unwrap().to == 30.0 && l.windows(2).all(|w| w[0].to == w[1].from));
        assert_eq!(l.iter().map(|l| &l.text[..]).collect::<Vec<_>>().join(" "), text.trim());
        assert!(short(Line { from: 0.0, to: 9.0, text: "日本語".repeat(40) }, 84).len() > 2);
        assert_eq!(short(Line { from: 0.0, to: 1.0, text: "a".into() }, 84).len(), 1);
    }

    #[test]
    fn short_pauses_do_not_part() {
        assert_eq!(together(vec![0..5, 7..9, 20..30], 3), [0..9, 20..30]);
    }

    #[test]
    fn cuts_where_it_is_quiet() {
        let mut s = vec![0.5; 30 * 16000];
        s[27 * 16000..27 * 16000 + 8000].fill(0.0);
        let at = quiet_place(&s);
        assert!((27 * 16000..27 * 16000 + 8000).contains(&at), "{at}");
    }

    #[test]
    fn names_follow_the_file() {
        let f = scratch("names").join("a.mp4");
        std::fs::write(&f, "1").unwrap();
        let one = name(&f, &Wish::default()).unwrap();
        assert_eq!(one, name(&f, &Wish::default()).unwrap());
        assert_ne!(one, name(&f, &Wish { track: Some(2), ..Default::default() }).unwrap());
        std::fs::write(&f, "22").unwrap();
        assert_ne!(one, name(&f, &Wish::default()).unwrap());
    }

    /// Answers each call with these bytes, on this computer only.
    fn server(data: Vec<u8>) -> &'static str {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}/a", l.local_addr().unwrap());
        std::thread::spawn(move || {
            for s in l.incoming() {
                let mut s = s.unwrap();
                let _ = s.read(&mut [0; 4096]);
                let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", data.len());
                let _ = s.write_all(&data);
            }
        });
        at.leak()
    }

    fn part(name: &'static str, data: Vec<u8>) -> Part {
        let sum: &'static str = format!("{:x}", Sha256::digest(&data)).leak();
        Part { name, size: data.len() as u64, sha256: sum, url: server(data) }
    }

    #[test]
    fn fetches_and_checks() {
        let d = scratch("get");
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
        for n in ["Release/whisper.dll", "Release/ggml-cpu-x64.dll", "Release/SDL2.dll", "../../ggml-bad.dll"] {
            z.start_file(n, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(n.as_bytes()).unwrap();
        }
        let engine = part("whisper-bin-x64.zip", z.finish().unwrap().into_inner());
        let model = part("model.bin", vec![7; 300_000]);
        assert!(!is_there(&d, &engine) && !is_there(&d, &model));
        let mut last = (0, 0);
        get_all(&d, &[&engine, &model], |n, all| {
            assert!(n >= last.0);
            last = (n, all);
            true
        })
        .unwrap();
        assert_eq!(last, (engine.size + model.size, engine.size + model.size));
        assert!(is_there(&d, &engine) && is_there(&d, &model));
        let mut names: Vec<_> =
            std::fs::read_dir(d.join(ENGINE)).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        assert_eq!(names, ["ggml-bad.dll", "ggml-cpu-x64.dll", "whisper.dll"]);
        // Of the part for the graphics card only one file is taken, and it stays apart from the engine.
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
        for n in ["ggml-vulkan.dll", "ggml-base.dll", "llama.dll"] {
            z.start_file(n, zip::write::SimpleFileOptions::default()).unwrap();
        }
        let card = part("llama-win-vulkan-x64.zip", z.finish().unwrap().into_inner());
        assert_eq!((is_there(&d, &card), cards_state(&d)), (false, Some(false)));
        get_all(&d, &[&card], |_, _| true).unwrap();
        assert!(is_there(&d, &card) && std::fs::read_dir(d.join(CARD)).unwrap().count() == 1);
        if cards().is_some() {
            // Not tried yet, tried, and tried with another driver
            assert_eq!(cards_state(&d), None);
            for good in [true, false] {
                set_cards_state(&d, good);
                assert_eq!(cards_state(&d), Some(good));
            }
            std::fs::write(d.join(CARD).join("tried.txt"), "yes\nanother").unwrap();
            assert_eq!(cards_state(&d), None);
        }
        // Another file than the promised one, one that is too long, and one nobody wants any more
        let wrong = Part { name: "b.bin", sha256: PARTS[0].sha256, ..part("b.bin", vec![1; 10]) };
        let longer = Part { name: "c.bin", size: 9, ..part("c.bin", vec![1; 10]) };
        assert!(get_all(&d, &[&wrong], |_, _| true).is_err() && get_all(&d, &[&longer], |_, _| true).is_err());
        assert_eq!(get_all(&d, &[&model], |n, _| n == 0).unwrap_err(), "Stopped.");
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 3);
    }

    /// A beep at 1 second and one at 40, with silence around them.
    fn beeps(p: &Path) {
        let mut s = vec![0i16; 50 * 8000];
        for at in [1, 40] {
            for i in 0..4000 {
                s[at * 8000 + i] = if i / 10 % 2 == 0 { 9000 } else { -9000 };
            }
        }
        let data: Vec<u8> = s.iter().flat_map(|v| v.to_le_bytes()).collect();
        let mut w = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x80\x3e\0\0\x02\0\x10\0data".to_vec();
        w.extend((data.len() as u32).to_le_bytes());
        w.extend(data);
        std::fs::write(p, w).unwrap();
    }

    #[test]
    fn sound_comes_out_in_time() {
        let d = scratch("sound");
        let (wav, pcm) = (d.join("ä b.wav"), d.join("pcm"));
        beeps(&wav);
        if lib().is_none() {
            return;
        }
        let first = |s: &[f32]| s.iter().position(|v| v.abs() > 0.1).map(|i| i as f64 / RATE);
        let mut s = Sound::open(&wav, &pcm, "auto", 0.0, None).unwrap();
        let (at, a) = s.next(20.0).unwrap();
        assert!(at == 0.0 && a.len() <= 320_000 && (first(&a).unwrap() - 1.0).abs() < 0.02, "{:?}", first(&a));
        let (at, b) = s.next(300.0).unwrap();
        assert!((at + first(&b).unwrap() - 40.0).abs() < 0.02);
        assert!(((a.len() + b.len()) as f64 / RATE - 50.0).abs() < 0.05 && s.next(300.0).is_none());
        drop(s);
        // From the middle, and only up to there
        let mut s = Sound::open(&wav, &pcm, "auto", 39.5, None).unwrap();
        assert!((first(&s.next(300.0).unwrap().1).unwrap() - 0.5).abs() < 0.02);
        drop(s);
        let mut s = Sound::open(&wav, &pcm, "auto", 0.0, Some(39.5)).unwrap();
        assert!((s.next(300.0).unwrap().1.len() as f64 / RATE - 39.5).abs() < 0.05);
        drop(s);
        assert!(!pcm.exists());
        std::fs::write(&wav, "no sound").unwrap();
        let mut s = Sound::open(&wav, &pcm, "auto", 0.0, None).unwrap();
        assert!(s.next(30.0).is_none() && s.failed);
    }

    /// Needs the real parts: ODDVIEWER_CAPTIONS=folder with them, and TALK=file with speech in it. FROM is where to start.
    #[test]
    #[ignore]
    fn real_speech() {
        let file = PathBuf::from(std::env::var_os("TALK").unwrap());
        let from = std::env::var("FROM").map_or(0.0, |f| f.parse().unwrap());
        let wish = Wish { language: std::env::var("SPOKEN").ok(), ..Default::default() };
        let (send, news) = std::sync::mpsc::channel();
        let began = Instant::now();
        let job = start(&file, from, &wish, move |n| send.send(n).unwrap()).unwrap();
        for n in news {
            eprintln!("{:6.2} {n:?}", began.elapsed().as_secs_f64());
            if let News::Done(p) = n {
                assert_eq!(kept(&file, &wish), Some(p));
            }
        }
        std::thread::sleep(Duration::from_millis(100));
        assert!(!job.file.exists());
    }

    /// Needs the same as `real_speech`.
    #[test]
    #[ignore]
    fn stops_at_once() {
        let file = PathBuf::from(std::env::var_os("TALK").unwrap());
        let (send, news) = std::sync::mpsc::channel();
        let job = start(&file, 0.0, &Wish::default(), move |n| send.send(n).unwrap()).unwrap();
        let growing = job.file.clone();
        assert!(matches!(news.recv().unwrap(), News::Line(_)) && growing.exists());
        let began = Instant::now();
        drop(job);
        while news.recv().is_ok() {}
        eprintln!("stopped after {:?}", began.elapsed());
        std::thread::sleep(Duration::from_millis(100));
        assert!(began.elapsed().as_secs() < 2 && !growing.exists());
    }
}
