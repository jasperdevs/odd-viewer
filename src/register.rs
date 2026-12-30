//! Tells Windows which files OddViewer opens. Only for this person, so it needs no admin rights,
//! and never takes a file away from another app: which app opens what, the person chooses in Windows.

use crate::files::{self, Kind};
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::*;
use windows::core::*;

const CLASSES: &str = "Software\\Classes";
const ABOUT: &str = "Software\\OddViewer\\Capabilities";

fn put(key: &str, name: &str, value: &str) -> bool {
    let wide: Vec<u16> = value.encode_utf16().chain([0]).collect();
    let name = HSTRING::from(name);
    let data = Some(wide.as_ptr() as *const _);
    unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &name, REG_SZ.0, data, wide.len() as u32 * 2).is_ok()
    }
}

fn drop_key(key: &str) {
    unsafe {
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(key));
    }
}

fn words(k: Kind) -> &'static str {
    match k {
        Kind::Picture => "Picture",
        Kind::Video => "Video",
        Kind::Audio => "Sound",
        Kind::Pdf => "PDF",
        Kind::Document => "Document",
        Kind::Table => "Table",
        Kind::Archive => "Archive",
        Kind::Font => "Font",
        Kind::Model => "3D model",
        _ => "Text",
    }
}

/// The icon Windows itself has for such a file. A file should look the same, whatever opens it.
fn icon(k: Kind) -> &'static str {
    match k {
        Kind::Picture => "%SystemRoot%\\System32\\imageres.dll,-72",
        Kind::Video => "%SystemRoot%\\System32\\imageres.dll,-133",
        Kind::Audio => "%SystemRoot%\\System32\\imageres.dll,-131",
        Kind::Document => "%SystemRoot%\\System32\\imageres.dll,-90",
        Kind::Archive => "%SystemRoot%\\System32\\imageres.dll,-174",
        Kind::Font => "%SystemRoot%\\System32\\imageres.dll,-124",
        Kind::Text => "%SystemRoot%\\System32\\imageres.dll,-102",
        _ => "%SystemRoot%\\System32\\imageres.dll,-2",
    }
}

pub fn is_there() -> bool {
    let exe = std::env::current_exe().unwrap_or_default().to_string_lossy().to_lowercase();
    let mut n = 0u32;
    let key = HSTRING::from(format!("{CLASSES}\\OddViewer.Picture\\shell\\open\\command"));
    unsafe {
        if RegGetValueW(HKEY_CURRENT_USER, &key, None, RRF_RT_REG_SZ, None, None, Some(&mut n)).is_err() {
            return false;
        }
        let mut b = vec![0u16; n as usize / 2 + 1];
        let _ = RegGetValueW(
            HKEY_CURRENT_USER,
            &key,
            None,
            RRF_RT_REG_SZ,
            None,
            Some(b.as_mut_ptr() as *mut _),
            Some(&mut n),
        );
        String::from_utf16_lossy(&b).to_lowercase().contains(&exe)
    }
}

pub fn add() -> bool {
    let exe = std::env::current_exe().unwrap_or_default();
    let exe = exe.to_string_lossy();
    let command = format!("\"{exe}\" \"%1\"");
    let mut ok = put(ABOUT, "ApplicationName", "OddViewer");
    ok &= put(ABOUT, "ApplicationDescription", "Opens pictures, videos, PDFs, code, and nearly every other file");
    ok &= put(ABOUT, "ApplicationIcon", &format!("{exe},0"));
    ok &= put("Software\\RegisteredApplications", "OddViewer", ABOUT);
    let app = format!("{CLASSES}\\Applications\\OddViewer.exe");
    ok &= put(&format!("{app}\\shell\\open\\command"), "", &command);
    put(&app, "FriendlyAppName", "OddViewer");
    for (kind, list) in files::all_endings() {
        let name = format!("OddViewer.{}", words(kind).replace(' ', ""));
        let class = format!("{CLASSES}\\{name}");
        ok &= put(&class, "", words(kind));
        let windows = std::env::var("SystemRoot").unwrap_or("C:\\Windows".into());
        put(&format!("{class}\\DefaultIcon"), "", &icon(kind).replace("%SystemRoot%", &windows));
        ok &= put(&format!("{class}\\shell\\open\\command"), "", &command);
        for e in list {
            // These start something. Windows must go on doing that.
            if matches!(
                e,
                "bat"
                    | "cmd"
                    | "reg"
                    | "url"
                    | "inf"
                    | "msix"
                    | "appx"
                    | "msixbundle"
                    | "appxbundle"
                    | "jar"
                    | "vbs"
                    | "vbe"
                    | "wsf"
                    | "hta"
                    | "ahk"
                    | "au3"
                    | "website"
            ) {
                continue;
            }
            put(&format!("{ABOUT}\\FileAssociations"), &format!(".{e}"), &name);
            put(&format!("{app}\\SupportedTypes"), &format!(".{e}"), "");
            put(&format!("{CLASSES}\\.{e}\\OpenWithProgids"), &name, "");
        }
    }
    tell();
    ok
}

pub fn remove() {
    set_command(false);
    drop_key("Software\\OddViewer");
    drop_key(&format!("{CLASSES}\\Applications\\OddViewer.exe"));
    unsafe {
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, w!("Software\\RegisteredApplications"), w!("OddViewer"));
    }
    for (kind, list) in files::all_endings() {
        let name = format!("OddViewer.{}", words(kind).replace(' ', ""));
        drop_key(&format!("{CLASSES}\\{name}"));
        for e in list {
            let key = HSTRING::from(format!("{CLASSES}\\.{e}\\OpenWithProgids"));
            unsafe {
                let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &key, &HSTRING::from(&name));
            }
        }
    }
    tell();
}

fn tell() {
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) }
}

/// The page of Windows where the person says what opens what.
pub fn choose() {
    files::run("ms-settings:defaultapps?registeredAppUser=OddViewer", "");
}

// ------------------------------------------------------------ the command in the terminal

const PLACE: PCWSTR = w!("Environment");

fn command_folder() -> std::path::PathBuf {
    std::env::current_exe().unwrap_or_default().with_file_name("command")
}

/// The path of this person, as it is written: names such as %USERPROFILE% stay in it.
/// Nothing when Windows can't say it. Then it must not be written either, or the rest of it would be lost.
fn own_path() -> Option<String> {
    let mut n = 0u32;
    let how = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND;
    unsafe {
        let e = RegGetValueW(HKEY_CURRENT_USER, PLACE, w!("Path"), how, None, None, Some(&mut n));
        if e == windows::Win32::Foundation::ERROR_FILE_NOT_FOUND {
            return Some(String::new());
        }
        e.ok().ok()?;
        let mut b = vec![0u16; n as usize / 2 + 1];
        n = b.len() as u32 * 2;
        RegGetValueW(HKEY_CURRENT_USER, PLACE, w!("Path"), how, None, Some(b.as_mut_ptr() as *mut _), Some(&mut n))
            .ok()
            .ok()?;
        let end = b.iter().position(|c| *c == 0).unwrap_or(b.len());
        String::from_utf16(&b[..end]).ok()
    }
}

fn same(a: &str, folder: &std::path::Path) -> bool {
    a.trim().trim_end_matches('\\').eq_ignore_ascii_case(folder.to_string_lossy().trim_end_matches('\\'))
}

pub fn has_command() -> bool {
    let f = command_folder();
    own_path().unwrap_or_default().split(';').any(|p| same(p, &f))
}

/// True when it is as it was asked for.
pub fn set_command(on: bool) -> bool {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::*;
    let f = command_folder();
    if on && !f.join("oddviewer.exe").exists() {
        return false;
    }
    let Some(old) = own_path() else { return false };
    if old.split(';').any(|p| same(p, &f)) == on {
        return true;
    }
    let mut all: Vec<&str> = old.split(';').filter(|p| !p.is_empty() && !same(p, &f)).collect();
    let own = f.to_string_lossy().into_owned();
    if on {
        all.push(&own);
    }
    let wide: Vec<u16> = all.join(";").encode_utf16().chain([0]).collect();
    unsafe {
        let data = Some(wide.as_ptr() as *const _);
        let ok =
            RegSetKeyValueW(HKEY_CURRENT_USER, PLACE, w!("Path"), REG_EXPAND_SZ.0, data, wide.len() as u32 * 2).is_ok();
        // New terminals ask Windows, and Windows has to know.
        let l = LPARAM(w!("Environment").as_ptr() as isize);
        SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), l, SMTO_ABORTIFHUNG, 1000, None);
        ok
    }
}
