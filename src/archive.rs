//! What is inside an archive, and where what is taken out of it lies for a while.

use crate::unpack::{Archive, DAMAGED};
pub use crate::unpack::{Entry, LOCKED, STOPPED, Work, extract, unlock};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};

/// The pages of a comic are all taken out at once, but not more than this.
const MOST: u64 = 8 << 30;

pub fn list(path: &Path) -> Result<Vec<Entry>, String> {
    Archive::open(path).map(|a| a.all)
}

/// How many are being extracted right now.
static BUSY: (Mutex<usize>, Condvar) = (Mutex::new(0), Condvar::new());

/// Takes everything out, or only one file or folder of it, and then calls `then`. It goes on when the window is closed.
pub fn start(
    path: PathBuf,
    only: Option<String>,
    work: Arc<Work>,
    then: impl FnOnce(Result<PathBuf, String>) + Send + 'static,
) {
    *BUSY.0.lock().unwrap() += 1;
    std::thread::spawn(move || {
        let made = std::panic::catch_unwind(|| extract(&path, only.as_deref(), &work));
        let made = made.unwrap_or(Err(DAMAGED.into()));
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| then(made)));
        *BUSY.0.lock().unwrap() -= 1;
        BUSY.1.notify_all();
    });
}

/// The window is closed, but what was begun is brought to its end.
pub fn finish() {
    let mut n = BUSY.0.lock().unwrap();
    while *n > 0 {
        n = BUSY.1.wait(n).unwrap();
    }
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

pub(crate) fn folder_for(path: &Path) -> PathBuf {
    use std::hash::{Hash, Hasher};
    let mut h = std::hash::DefaultHasher::new();
    path.hash(&mut h);
    std::fs::metadata(path).ok().and_then(|m| m.modified().ok()).hash(&mut h);
    let folder = place().join(format!("{:x}", h.finish()));
    FROM.lock().unwrap().entry(folder.clone()).or_insert_with(|| path.to_owned());
    folder
}

/// Which archive each folder in our place is for.
static FROM: Mutex<BTreeMap<PathBuf, PathBuf>> = Mutex::new(BTreeMap::new());

/// For an archive that was inside another one: the one that really lies in a folder of this person.
pub fn outermost(path: &Path) -> PathBuf {
    let from = FROM.lock().unwrap();
    let mut path = path.to_owned();
    while let Some(outer) = path.ancestors().find_map(|p| from.get(p)) {
        path = outer.clone();
    }
    path
}

/// Takes files out and says where they are, in the same order.
pub fn take(path: &Path, names: &[String]) -> Result<Vec<PathBuf>, String> {
    let (all, done) = Archive::open(path)?.take(names, &folder_for(path));
    done?;
    if all.iter().all(|p| p.is_file()) { Ok(all) } else { Err(DAMAGED.into()) }
}

/// The pages of a comic, in the order you read them.
pub fn pages(path: &Path) -> Result<Vec<PathBuf>, String> {
    let a = Archive::open(path)?;
    let all = a.all.clone();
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
    let (mut out, done) = a.take(&names, &folder_for(path));
    // A damaged page does not keep you from the others.
    out.retain(|p| p.is_file());
    if out.is_empty() { Err(done.err().unwrap_or(DAMAGED.into())) } else { Ok(out) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::unpack::safe;
    use std::fs::File;
    use std::io::Write;

    #[test]
    fn names_that_lie() {
        assert_eq!(safe("../../Windows/x.dll"), PathBuf::from("Windows/x.dll"));
        assert_eq!(safe("C:\\a\\b"), PathBuf::from("C_/a/b"));
        assert_eq!(safe("a/con.txt"), PathBuf::from("a/_con.txt"));
        assert_eq!(safe(".."), PathBuf::from("file"));
    }

    #[test]
    fn an_archive_in_an_archive() {
        let dir = std::env::temp_dir().join(format!("oddviewer-nested-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let pack = |files: &[(&str, &[u8])]| {
            let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
            for (n, d) in files {
                z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
                z.write_all(d).unwrap();
            }
            z.finish().unwrap().into_inner()
        };
        let outer = dir.join("outer.zip");
        let inner = pack(&[("a.txt", b"one"), ("b.txt", b"two")]);
        std::fs::write(&outer, pack(&[("inner.zip", &inner), ("Read.txt", b"large"), ("read.txt", b"small")])).unwrap();
        // Two names that Windows takes for one are still two files.
        for (name, is) in [("Read.txt", "large"), ("read.txt", "small"), ("Read.txt", "large")] {
            let p = take(&outer, &[name.to_string()]).unwrap();
            assert_eq!(std::fs::read_to_string(&p[0]).unwrap(), is);
        }
        // What comes out of the inner one lies beside the outer one, and not where all is removed at the end.
        let p = take(&outer, &["inner.zip".to_string()]).unwrap();
        assert!(p[0].starts_with(place()));
        let to = extract(&p[0], None, &Work::default()).unwrap();
        assert_eq!(to, dir.join("inner"));
        assert_eq!(std::fs::read_to_string(to.join("b.txt")).unwrap(), "two");
        std::fs::remove_dir_all(&dir).unwrap();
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
        assert_eq!(extract(&a, None, &Work::default()).unwrap(), dir.join("a"));
        assert_eq!((read(dir.join("a/x.txt")), read(dir.join("a/in/y.txt"))), ("x".into(), "y".into()));
        assert!(dir.join("a/out.txt").exists() && !dir.join("../out.txt").exists());
        // A second time beside the first one, and nothing is written over.
        std::fs::write(dir.join("a/x.txt"), "mine").unwrap();
        assert_eq!(extract(&a, None, &Work::default()).unwrap(), dir.join("a (2)"));
        assert_eq!(read(dir.join("a/x.txt")), "mine");
        // One folder with everything is not put into another one. And the mark of the internet stays.
        let b = make("b.zip", &[("top/x.txt", "x"), ("top/in/y.txt", "y")]);
        std::fs::write(format!("{}:Zone.Identifier", b.display()), "[ZoneTransfer]\r\nZoneId=3\r\n").unwrap();
        assert_eq!(extract(&b, None, &Work::default()).unwrap(), dir.join("top"));
        assert_eq!(read(dir.join("top/in/y.txt")), "y");
        assert!(read(format!("{}:Zone.Identifier", dir.join("top/x.txt").display()).into()).contains("ZoneId=3"));
        // With the program of Windows
        let made = std::process::Command::new("C:/Windows/System32/tar.exe")
            .current_dir(&dir)
            .args(["-czf", "c.tar.gz", "top"])
            .status()
            .unwrap();
        assert!(made.success());
        assert_eq!(extract(&dir.join("c.tar.gz"), None, &Work::default()).unwrap(), dir.join("top (2)"));
        assert_eq!(read(dir.join("top (2)/in/y.txt")), "y");
        std::fs::write(dir.join("d.zip"), b"PK\x03\x04 nothing").unwrap();
        assert!(extract(&dir.join("d.zip"), None, &Work::default()).is_err() && !dir.join("d").exists());
        // Damage is noticed, and nothing half stays behind.
        let mut d = std::fs::read(make("e.zip", &[("x.txt", &"hello ".repeat(900))])).unwrap();
        let n = d.len() / 3;
        d[n] ^= 0xff;
        std::fs::write(dir.join("e.zip"), d).unwrap();
        assert!(extract(&dir.join("e.zip"), None, &Work::default()).is_err() && !dir.join("e").exists());
        // Two names that are one in Windows
        let f = make("f.zip", &[("Read.txt", "1"), ("read.txt", "2")]);
        extract(&f, None, &Work::default()).unwrap();
        assert_eq!((read(dir.join("f/Read.txt")), read(dir.join("f/read (2).txt"))), ("1".into(), "2".into()));
        // Only a part of it
        let one = |n| extract(&a, Some(n), &Work::default()).unwrap();
        assert_eq!((one("in/y.txt"), read(dir.join("y.txt"))), (dir.join("y.txt"), "y".into()));
        assert_eq!((one("in"), one("in/y.txt")), (dir.join("in"), dir.join("y (2).txt")));
        assert_eq!(read(dir.join("in/y.txt")), "y");
        // Told to stop
        let w = Work::default();
        w.stop();
        assert_eq!(extract(&f, None, &w), Err(STOPPED.into()));
        assert!(!dir.join("f (2)").exists());
        // Cut off in the middle, and only packed
        let whole = std::fs::read(dir.join("c.tar.gz")).unwrap();
        let tar = |n: &str, d: &[u8]| std::fs::write(dir.join(n), d).unwrap();
        let mut plain = vec![];
        std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(&whole[..]), &mut plain).unwrap();
        tar("h.tar", &plain[..plain.len() / 2 / 512 * 512 - 100]);
        assert!(extract(&dir.join("h.tar"), None, &Work::default()).is_err() && !dir.join("top (3)").exists());
        tar("song.txt.gz", &whole);
        let mut gz = flate2::write::GzEncoder::new(vec![], flate2::Compression::fast());
        gz.write_all(b"la la").unwrap();
        tar("song.txt.gz", &gz.finish().unwrap());
        assert_eq!(read(extract(&dir.join("song.txt.gz"), None, &Work::default()).unwrap().join("song.txt")), "la la");
        // One bad page of a comic
        let mut d = std::fs::read(make("i.cbz", &[("1.png", &"one ".repeat(900)), ("2.png", "two")])).unwrap();
        d[60] ^= 0xff;
        tar("i.cbz", &d);
        let all = pages(&dir.join("i.cbz")).unwrap();
        assert_eq!((all.len(), read(all[0].clone())), (1, "two".into()));
        // A password
        let mut z = zip::ZipWriter::new(File::create(dir.join("g.zip")).unwrap());
        let how = zip::write::SimpleFileOptions::default().with_aes_encryption(zip::AesMode::Aes256, "word");
        z.start_file("x.txt", how).unwrap();
        z.write_all(b"secret").unwrap();
        z.finish().unwrap();
        let g = dir.join("g.zip");
        assert_eq!(extract(&g, None, &Work::default()), Err(LOCKED.into()));
        assert_eq!((unlock(&g, "no"), unlock(&g, "word")), (Ok(false), Ok(true)));
        assert_eq!(read(extract(&g, None, &Work::default()).unwrap().join("x.txt")), "secret");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// ODDVIEWER_ZIPS=folder cargo test --lib --profile trial measure -- --ignored --nocapture
    #[test]
    #[ignore]
    fn measure() {
        let Some(dir) = std::env::var_os("ODDVIEWER_ZIPS") else { return };
        for e in std::fs::read_dir(dir).unwrap().flatten().filter(|e| e.path().is_file()) {
            let t = std::time::Instant::now();
            let r = extract(&e.path(), None, &Work::default());
            println!(
                "{:?} {} ms: {:?}",
                e.file_name(),
                t.elapsed().as_millis(),
                r.as_ref().map(|p| p.file_name().unwrap())
            );
            if let Ok(p) = r {
                for f in std::fs::read_dir(&p).unwrap().flatten().take(3) {
                    println!("    {:?}", f.file_name());
                }
                std::fs::remove_dir_all(p).unwrap();
            }
        }
    }

    /// From 16 MB on, one thread unpacks and another one writes.
    #[test]
    fn a_large_file_comes_out_whole() {
        let dir = std::env::temp_dir().join(format!("oddviewer-long-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut seed = 1u64;
        let data: Vec<u8> = (0..(40 << 20) + 77)
            .map(|i| {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                if i % 5 == 0 { (seed >> 60) as u8 } else { b'a' }
            })
            .collect();
        let zip_file = dir.join("long.zip");
        let mut z = zip::ZipWriter::new(File::create(&zip_file).unwrap());
        z.start_file("long.bin", zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(&data).unwrap();
        z.finish().unwrap();
        let take = |to: &str| {
            let to = dir.join(to);
            std::fs::create_dir_all(&to).unwrap();
            let (files, how) = crate::unpack::Archive::open(&zip_file).unwrap().take(&["long.bin".to_string()], &to);
            (files, how, to)
        };
        let (files, how, _) = take("good");
        assert!(how.is_ok() && std::fs::read(&files[0]).unwrap() == data);
        // With an error in the middle there is a message, and nothing that looks finished.
        let mut bad = std::fs::read(&zip_file).unwrap();
        let middle = bad.len() / 2;
        bad[middle..middle + 9].fill(0x55);
        std::fs::write(&zip_file, bad).unwrap();
        let (_, how, to) = take("bad");
        assert!(how.is_err() && !to.join("long.bin").exists() && !to.join("0/long.bin").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
