//! What is inside an archive. ZIP files are read here. For the others Windows brings a program of its own.

use std::fs::File;
use std::io::{BufReader, Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// With / between the folders, and without one at the end.
    pub name: String,
    pub size: u64,
    pub folder: bool,
    pub changed: String,
}

/// The pages of a comic are all taken out at once, but not more than this.
const MOST: u64 = 8 << 30;

const NO_WINDOW: u32 = 0x0800_0000;

fn tar() -> Command {
    let root = std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into());
    let mut c = Command::new(PathBuf::from(root).join("System32\\tar.exe"));
    c.creation_flags(NO_WINDOW).stdin(Stdio::null()).stderr(Stdio::null());
    c
}

fn is_zip(path: &Path) -> bool {
    let mut b = [0; 4];
    File::open(path).and_then(|mut f| f.read_exact(&mut b)).is_ok() && (&b == b"PK\x03\x04" || &b == b"PK\x05\x06")
}

fn open_zip(path: &Path) -> Option<zip::ZipArchive<BufReader<File>>> {
    zip::ZipArchive::new(BufReader::new(File::open(path).ok()?)).ok()
}

pub fn list(path: &Path) -> Result<Vec<Entry>, String> {
    let damaged = || crate::picture::decode::DAMAGED.to_string();
    if is_zip(path) {
        let mut z = open_zip(path).ok_or_else(damaged)?;
        let mut out = vec![];
        for i in 0..z.len() {
            let Ok(f) = z.by_index_raw(i) else { continue };
            let changed = f
                .last_modified()
                .map(|d| format!("{}-{:02}-{:02} {:02}:{:02}", d.year(), d.month(), d.day(), d.hour(), d.minute()));
            out.push(Entry {
                name: f.name().unwrap_or_default().replace('\\', "/").trim_matches('/').to_string(),
                size: f.size(),
                folder: f.is_dir(),
                changed: changed.unwrap_or_default(),
            });
        }
        return Ok(out);
    }
    let said = tar().arg("-tvf").arg(path).output().map_err(|_| damaged())?;
    let text = String::from_utf8_lossy(&said.stdout).into_owned();
    let out: Vec<Entry> = text.lines().filter_map(line).collect();
    if !out.is_empty() {
        return Ok(out);
    }
    // One file that is only packed, such as a .gz, is no archive.
    if let Some(n) = path
        .file_stem()
        .filter(|_| matches!(crate::files::ends_with(path).as_str(), "gz" | "bz2" | "xz" | "zst" | "lz" | "lzma"))
    {
        return Ok(vec![Entry {
            name: n.to_string_lossy().into_owned(),
            size: 0,
            folder: false,
            changed: String::new(),
        }]);
    }
    if said.status.success() { Ok(out) } else { Err(damaged()) }
}

/// "-rw-rw-rw-  0 0      0         120 Dec 29 10:21 a folder/readme.md"
fn line(s: &str) -> Option<Entry> {
    let mut rest = s;
    let mut parts = [""; 8];
    for p in &mut parts {
        rest = rest.trim_start();
        let n = rest.find(' ')?;
        *p = &rest[..n];
        rest = &rest[n..];
    }
    let name = rest.strip_prefix(' ')?;
    // What only points to another place is left out. It could lead out of the archive.
    if s.starts_with('l') {
        return None;
    }
    Some(Entry {
        name: name.trim_start_matches("./").trim_end_matches('/').replace('\\', "/"),
        size: parts[4].parse().unwrap_or(0),
        folder: s.starts_with('d'),
        // An archive that has no date says the first day of 1970, and west of London that is 1969.
        changed: if matches!(parts[7], "1969" | "1970") {
            String::new()
        } else {
            format!("{} {} {}", parts[5], parts[6], parts[7])
        },
    })
    .filter(|e| !e.name.is_empty())
}

/// A folder for what is taken out. It is gone when the window closes.
pub fn place() -> PathBuf {
    std::env::temp_dir().join(format!("OddViewer-{}", std::process::id()))
}

/// Removes what is left of windows that did not end as they should.
pub fn tidy(all: bool) {
    if all {
        let _ = std::fs::remove_dir_all(place());
        return;
    }
    let day = std::time::Duration::from_secs(86400);
    for e in std::fs::read_dir(std::env::temp_dir()).into_iter().flatten().flatten() {
        let ours = e
            .file_name()
            .to_string_lossy()
            .strip_prefix("OddViewer-")
            .is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()));
        // Another window may be open for days.
        let id = e.file_name().to_string_lossy().strip_prefix("OddViewer-").and_then(|n| n.parse().ok());
        let old = !id.is_some_and(runs)
            && e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|a| a > day));
        if ours && old {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

fn runs(process: u32) -> bool {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).map(|h| CloseHandle(h)).is_ok() }
}

/// A name in an archive can be anything, also "../../Windows". Only its harmless parts are used.
fn safe(name: &str) -> PathBuf {
    let mut out = PathBuf::new();
    for p in name.split(['/', '\\']) {
        let p: String = p.chars().map(|c| if c < ' ' || "<>:\"|?*".contains(c) { '_' } else { c }).collect();
        let p = p.trim_end_matches(['.', ' ']);
        let stem = p.split('.').next().unwrap_or("").to_uppercase();
        let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")));
        if !p.is_empty() {
            out.push(if device { format!("_{p}") } else { p.to_string() });
        }
    }
    if out.as_os_str().is_empty() { "file".into() } else { out }
}

pub(crate) fn folder_for(path: &Path) -> PathBuf {
    use std::hash::{Hash, Hasher};
    let mut h = std::hash::DefaultHasher::new();
    path.hash(&mut h);
    std::fs::metadata(path).ok().and_then(|m| m.modified().ok()).hash(&mut h);
    place().join(format!("{:x}", h.finish()))
}

/// Takes files out and says where they are, in the same order.
pub fn take(path: &Path, names: &[String]) -> Result<Vec<PathBuf>, String> {
    let folder = folder_for(path);
    let trouble = |e: std::io::Error| match e.raw_os_error() {
        Some(112) => "There is not enough room on the drive.".to_string(),
        _ => "It is damaged, or it has a password.".to_string(),
    };
    let mut zip = if is_zip(path) { open_zip(path) } else { None };
    let mut out = vec![];
    for n in names {
        let to = folder.join(safe(n));
        if to.is_file() {
            out.push(to);
            continue;
        }
        std::fs::create_dir_all(to.parent().unwrap()).map_err(trouble)?;
        let half = to.with_extension("half");
        let mut f = File::create(&half).map_err(trouble)?;
        let done = match &mut zip {
            Some(z) => {
                let i = (0..z.len()).find(|i| {
                    z.name_for_index(*i)
                        .is_some_and(|x| x.unwrap_or_default().replace('\\', "/").trim_matches('/') == n)
                });
                let mut from = i.and_then(|i| z.by_index(i).ok()).ok_or("It is damaged, or it has a password.")?;
                // Not more than it says it is.
                let size = from.size();
                std::io::copy(&mut (&mut from).take(size), &mut f).map(|_| ())
            }
            None => {
                let mut c = tar();
                // These letters have a meaning for tar.
                let plain: String =
                    n.chars().flat_map(|c| if "*?[]\\".contains(c) { vec!['\\', c] } else { vec![c] }).collect();
                c.arg("-xOf").arg(path).arg("--").arg(plain).stdout(Stdio::piped());
                c.spawn().and_then(|mut p| {
                    let n = std::io::copy(p.stdout.as_mut().unwrap(), &mut f)?;
                    if p.wait()?.success() || n > 0 { Ok(()) } else { Err(std::io::ErrorKind::InvalidData.into()) }
                })
            }
        };
        let done = done.and_then(|_| f.flush());
        drop(f);
        if let Err(e) = done.and_then(|_| std::fs::rename(&half, &to)) {
            let _ = std::fs::remove_file(&half);
            return Err(trouble(e));
        }
        out.push(to);
    }
    Ok(out)
}

/// Takes everything out into a new folder beside the archive, and says where that is.
pub fn extract(path: &Path) -> Result<PathBuf, String> {
    let all = list(path)?;
    let size = all.iter().fold(0u64, |a, e| a.saturating_add(e.size));
    let beside = path.parent().ok_or("It has no folder.")?;
    if room(beside).is_some_and(|r| size > r) {
        return Err("There is not enough room on the drive.".into());
    }
    // One folder in it that has everything needs no other one around it.
    let top = all.first().and_then(|e| e.name.split('/').next()).unwrap_or_default().to_string();
    let inside = |e: &Entry| e.name.strip_prefix(&top).is_some_and(|r| r.starts_with('/') || r.is_empty() && e.folder);
    let one = !top.is_empty() && all.iter().all(inside);
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    let name = if one { top.clone() } else { name.strip_suffix(".tar").unwrap_or(&name).to_string() };
    let name = safe(&name);
    let mut to = beside.join(&name);
    for i in 2.. {
        // Never into a folder that is there already.
        match std::fs::create_dir(&to) {
            Ok(()) => break,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && i < 1000 => {
                to = beside.join(format!("{} ({i})", name.display()));
            }
            Err(_) => return Err("Nothing can be written into this folder.".into()),
        }
    }
    let done = extract_to(path, &to, if one { &top } else { "" });
    if done.is_err() {
        // It was made a moment ago, and only has what came out of the archive.
        let _ = std::fs::remove_dir_all(&to);
    }
    done.map(|_| to)
}

fn extract_to(path: &Path, to: &Path, top: &str) -> Result<(), String> {
    let trouble = |e: std::io::Error| match e.raw_os_error() {
        Some(112) => "There is not enough room on the drive.".to_string(),
        _ => "It is damaged, or it has a password.".to_string(),
    };
    // Windows warns about files from the internet, and also about what was in them.
    let mark = std::fs::read(format!("{}:Zone.Identifier", path.display())).ok();
    let sign = |p: &Path| {
        if let Some(m) = &mark {
            let _ = std::fs::write(format!("{}:Zone.Identifier", p.display()), m);
        }
    };
    if let Some(mut z) = open_zip(path).filter(|_| is_zip(path)) {
        for i in 0..z.len() {
            let mut f = z.by_index(i).map_err(|_| "It is damaged, or it has a password.")?;
            let name = f.name().unwrap_or_default().replace('\\', "/");
            let name = name.trim_matches('/');
            let name = name.strip_prefix(top).unwrap_or(name).trim_matches('/');
            if name.is_empty() {
                continue;
            }
            let p = to.join(safe(name));
            if f.is_dir() {
                std::fs::create_dir_all(&p).map_err(trouble)?;
                continue;
            }
            std::fs::create_dir_all(p.parent().unwrap()).map_err(trouble)?;
            let size = f.size();
            let when = f.last_modified();
            let mut out = File::create(&p).map_err(trouble)?;
            std::io::copy(&mut (&mut f).take(size), &mut out).map_err(trouble)?;
            drop(out);
            sign(&p);
            if let Some(t) = when.and_then(local_time)
                && let Ok(f) = File::options().write(true).open(&p)
            {
                let _ = f.set_modified(t);
            }
        }
        return Ok(());
    }
    // It refuses names that lead out of the folder by itself.
    let mut c = tar();
    c.arg("-xf").arg(path).arg("-C").arg(to);
    if !top.is_empty() {
        c.args(["--strip-components", "1"]);
    }
    let good = c.status().is_ok_and(|s| s.success());
    let empty = || std::fs::read_dir(to).is_ok_and(|mut d| d.next().is_none());
    if !good && empty() {
        // One file that is only packed.
        let names: Vec<String> = list(path)?.into_iter().map(|e| e.name).collect();
        let [name] = &names[..] else { return Err("It is damaged, or it has a password.".into()) };
        let from = take(path, &names)?.remove(0);
        std::fs::copy(from, to.join(safe(name))).map_err(trouble)?;
    } else if !good {
        return Err("It is damaged, or it has a password.".into());
    }
    if mark.is_some() {
        let mut left = vec![to.to_owned()];
        while let Some(d) = left.pop() {
            for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
                match e.file_type() {
                    Ok(t) if t.is_dir() => left.push(e.path()),
                    Ok(t) if t.is_file() => sign(&e.path()),
                    _ => {}
                }
            }
        }
    }
    Ok(())
}

/// A ZIP has the time of the clock on the wall.
fn local_time(d: zip::DateTime) -> Option<std::time::SystemTime> {
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::Time::{SystemTimeToFileTime, TzSpecificLocalTimeToSystemTime};
    let wall = SYSTEMTIME {
        wYear: d.year(),
        wMonth: d.month() as u16,
        wDay: d.day() as u16,
        wHour: d.hour() as u16,
        wMinute: d.minute() as u16,
        wSecond: d.second() as u16,
        ..Default::default()
    };
    let (mut world, mut t) = (SYSTEMTIME::default(), FILETIME::default());
    unsafe {
        TzSpecificLocalTimeToSystemTime(None, &wall, &mut world).ok()?;
        SystemTimeToFileTime(&world, &mut t).ok()?;
    }
    // In tenths of a millionth of a second since 1601.
    let n = (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64;
    let since = n.checked_sub(116_444_736_000_000_000)?;
    Some(std::time::UNIX_EPOCH + std::time::Duration::from_micros(since / 10))
}

/// How many bytes still fit on the drive.
fn room(folder: &Path) -> Option<u64> {
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let w = crate::files::wide(folder);
    let mut free = 0;
    unsafe { GetDiskFreeSpaceExW(windows::core::PCWSTR(w.as_ptr()), Some(&mut free), None, None).ok()? };
    Some(free)
}

/// The pages of a comic, in the order you read them.
pub fn pages(path: &Path) -> Result<Vec<PathBuf>, String> {
    let all = list(path)?;
    // A small file can say that it holds more than the drive.
    if all.iter().fold(0u64, |a, e| a.saturating_add(e.size)) > MOST {
        return Err("Unpacked it would take more than 8 GB.".into());
    }
    let mut names: Vec<String> = all
        .into_iter()
        .filter(|e| !e.folder && !e.name.contains("__MACOSX"))
        .map(|e| e.name)
        .filter(|n| crate::files::kind_by_name(Path::new(n)) == Some(crate::files::Kind::Picture))
        .collect();
    names.sort_by(|a, b| crate::files::natural(a.as_ref(), b.as_ref()));
    if names.is_empty() {
        return Err("There are no pictures in it.".into());
    }
    if is_zip(path) {
        return take(path, &names);
    }
    // One call for all of them. Each on its own would begin at the start again.
    let folder = folder_for(path);
    if !folder.is_dir() {
        std::fs::create_dir_all(&folder).map_err(|e| crate::picture::decode::why(&e))?;
        let _ = tar().arg("-xf").arg(path).arg("-C").arg(&folder).status();
    }
    let out: Vec<PathBuf> = names.iter().map(|n| folder.join(safe(n))).filter(|p| p.is_file()).collect();
    if out.is_empty() { Err("It is damaged, or it has a password.".into()) } else { Ok(out) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_that_lie() {
        assert_eq!(safe("../../Windows/x.dll"), PathBuf::from("Windows/x.dll"));
        assert_eq!(safe("C:\\a\\b"), PathBuf::from("C_/a/b"));
        assert_eq!(safe("a/con.txt"), PathBuf::from("a/_con.txt"));
        assert_eq!(safe(".."), PathBuf::from("file"));
    }

    #[test]
    fn takes_all_out() {
        let dir = std::env::temp_dir().join(format!("oddviewer-extract-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let make = |name: &str, files: &[(&str, &str)]| {
            let mut z = zip::ZipWriter::new(File::create(dir.join(name)).unwrap());
            for (n, t) in files {
                z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
                z.write_all(t.as_bytes()).unwrap();
            }
            z.finish().unwrap();
            dir.join(name)
        };
        let read = |p: PathBuf| std::fs::read_to_string(p).unwrap();
        let a = make("a.zip", &[("x.txt", "x"), ("in/y.txt", "y"), ("../../out.txt", "z")]);
        assert_eq!(extract(&a).unwrap(), dir.join("a"));
        assert_eq!((read(dir.join("a/x.txt")), read(dir.join("a/in/y.txt"))), ("x".into(), "y".into()));
        assert!(dir.join("a/out.txt").exists() && !dir.join("../out.txt").exists());
        // A second time beside the first one, and nothing is written over.
        std::fs::write(dir.join("a/x.txt"), "mine").unwrap();
        assert_eq!(extract(&a).unwrap(), dir.join("a (2)"));
        assert_eq!(read(dir.join("a/x.txt")), "mine");
        // One folder with everything is not put into another one. And the mark of the internet stays.
        let b = make("b.zip", &[("top/x.txt", "x"), ("top/in/y.txt", "y")]);
        std::fs::write(format!("{}:Zone.Identifier", b.display()), "[ZoneTransfer]\r\nZoneId=3\r\n").unwrap();
        assert_eq!(extract(&b).unwrap(), dir.join("top"));
        assert_eq!(read(dir.join("top/in/y.txt")), "y");
        assert!(read(format!("{}:Zone.Identifier", dir.join("top/x.txt").display()).into()).contains("ZoneId=3"));
        // With the program of Windows
        let made = tar().current_dir(&dir).args(["-czf", "c.tar.gz", "top"]).status().unwrap();
        assert!(made.success());
        assert_eq!(extract(&dir.join("c.tar.gz")).unwrap(), dir.join("top (2)"));
        assert_eq!(read(dir.join("top (2)/in/y.txt")), "y");
        std::fs::write(dir.join("d.zip"), b"PK\x03\x04 nothing").unwrap();
        assert!(extract(&dir.join("d.zip")).is_err() && !dir.join("d").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_line_of_tar() {
        let e = line("-rw-rw-rw-  0 0      0         120 Dec 29 10:21 a folder/read me.md").unwrap();
        assert_eq!((e.name.as_str(), e.size, e.folder), ("a folder/read me.md", 120, false));
        assert!(line("drwxrwxrwx  0 0      0           0 Dec 29  2025 x/").unwrap().folder);
        assert!(line("nonsense").is_none());
    }
}
