//! Makes what Setup has put on the drive small. Windows reads a compressed program as quickly as before.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use windows::Win32::System::Registry::*;
use windows::core::{HSTRING, w};

const NO_WINDOW: u32 = 0x0800_0000;
const APPS: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\JasperDevs.OddViewer";

/// Setup only waits a short time, so another OddViewer without a window does it.
pub fn later() {
    let mut c = Command::new(std::env::current_exe().unwrap_or_default());
    c.args(["--shrink", "wait"]).creation_flags(NO_WINDOW);
    let _ = c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
}

pub fn called() -> Option<i32> {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() != Some("--shrink") {
        return None;
    }
    if args.next().as_deref() == Some("wait") {
        // Setup may still need its package.
        std::thread::sleep(std::time::Duration::from_secs(8));
    }
    Some(shrink().is_none() as i32)
}

fn shrink() -> Option<()> {
    let app = std::env::current_exe().ok()?.parent()?.to_owned();
    let home = app.parent()?.to_owned();
    // Only what Setup has installed. A copy somebody unpacked is theirs.
    if !home.join("Update.exe").is_file() || !app.join("sq.version").is_file() {
        return None;
    }
    let windows = std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into());
    let _ = Command::new(PathBuf::from(windows).join("System32\\compact.exe"))
        .args(["/c", "/s", "/a", "/i", "/exe:lzx", "*.exe", "*.dll"])
        .current_dir(&app)
        .creation_flags(NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    // Setup keeps the whole package it came from. An update gets all of the new one instead.
    let about = std::fs::read_to_string(app.join("sq.version")).ok()?;
    let version = version_of(&about)?;
    for e in std::fs::read_dir(home.join("packages")).into_iter().flatten().flatten() {
        if is_old(&e.file_name().to_string_lossy(), version) {
            let _ = std::fs::remove_file(e.path());
        }
    }
    say_size((on_drive(&home) / 1024) as u32);
    Some(())
}

fn version_of(about: &str) -> Option<&str> {
    let (v, _) = about.split_once("<version>")?.1.split_once("</version>")?;
    Some(v.trim()).filter(|v| !v.is_empty())
}

/// The package of the version that is installed. One that waits to be installed stays.
fn is_old(name: &str, version: &str) -> bool {
    name.starts_with("JasperDevs.OddViewer-") && name.ends_with(&format!("-{version}-full.nupkg"))
        || name == format!("OddViewer-Update-{version}-win-x64-full.nupkg")
}

/// How much room it really takes.
fn on_drive(folder: &Path) -> u64 {
    use windows::Win32::Storage::FileSystem::GetCompressedFileSizeW;
    let mut sum = 0;
    for e in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        match e.file_type() {
            Ok(t) if t.is_dir() => sum += on_drive(&e.path()),
            Ok(t) if t.is_file() => {
                let mut high = 0;
                let low = unsafe { GetCompressedFileSizeW(&HSTRING::from(e.path().as_path()), Some(&mut high)) };
                if low != u32::MAX {
                    sum += (high as u64) << 32 | low as u64;
                }
            }
            _ => {}
        }
    }
    sum
}

/// The list of apps in Windows shows the size that is written here.
fn say_size(kb: u32) {
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(APPS), None, KEY_SET_VALUE, &mut key).is_ok() {
            let _ = RegSetValueExW(key, w!("EstimatedSize"), None, REG_DWORD, Some(&kb.to_le_bytes()));
            let _ = RegCloseKey(key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_installed_package_goes() {
        let v = version_of("<id>x</id>\n<version>0.1.0</version>").unwrap();
        assert!(is_old("JasperDevs.OddViewer-0.1.0-full.nupkg", v));
        assert!(is_old("OddViewer-Update-0.1.0-win-x64-full.nupkg", v));
        assert!(!is_old("JasperDevs.OddViewer-0.1.1-full.nupkg", v));
        assert!(!is_old("JasperDevs.OddViewer-10.1.0-full.nupkg", v));
        assert!(!is_old("JasperDevs.OddViewer-0.1.0-full.nupkg.partial", v));
        assert_eq!(version_of("nothing"), None);
    }
}
