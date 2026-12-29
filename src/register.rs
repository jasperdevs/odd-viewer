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
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &name, REG_SZ.0, data, wide.len() as u32 * 2).is_ok() }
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

pub fn is_there() -> bool {
    let exe = std::env::current_exe().unwrap_or_default().to_string_lossy().to_lowercase();
    let mut n = 0u32;
    let key = HSTRING::from(format!("{CLASSES}\\OddViewer.Picture\\shell\\open\\command"));
    unsafe {
        if RegGetValueW(HKEY_CURRENT_USER, &key, None, RRF_RT_REG_SZ, None, None, Some(&mut n)).is_err() {
            return false;
        }
        let mut b = vec![0u16; n as usize / 2 + 1];
        let _ = RegGetValueW(HKEY_CURRENT_USER, &key, None, RRF_RT_REG_SZ, None, Some(b.as_mut_ptr() as *mut _), Some(&mut n));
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
        put(&format!("{class}\\DefaultIcon"), "", &format!("{exe},0"));
        ok &= put(&format!("{class}\\shell\\open\\command"), "", &command);
        for e in list {
            // These start something. Windows must go on doing that.
            if matches!(e, "bat" | "cmd" | "reg" | "url" | "inf" | "msix" | "appx" | "msixbundle" | "appxbundle" | "jar") {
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
