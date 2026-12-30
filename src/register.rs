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

/// The names of the icons in the program, in order. scripts/icons.py draws them and writes both files.
const ICONS: &str = include_str!("../assets/file-icons.txt");

/// The number of an icon inside the program.
fn icon(name: &str) -> Option<usize> {
    ICONS.lines().position(|l| l == name).map(|n| 1001 + n)
}

/// What Windows calls the files of one kind.
fn class_of(k: Kind) -> String {
    format!("OddViewer.{}", words(k).replace(' ', ""))
}

/// These start something. Windows must go on doing that.
fn starts(e: &str) -> bool {
    const ALL: &str = "bat cmd reg url inf msix appx msixbundle appxbundle jar vbs vbe wsf hta ahk au3 website";
    files::in_list(ALL, e)
}

/// Every ending once, with its kind: the first list that has it counts, as in files::kind_by_name.
fn endings() -> Vec<(Kind, &'static str)> {
    let mut seen = std::collections::HashSet::new();
    let all = files::all_endings().into_iter().flat_map(|(k, list)| list.into_iter().map(move |e| (k, e)));
    all.filter(|(_, e)| seen.insert(*e)).collect()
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
    // For a file that was given to the program itself with "Open with". Without this it gets the logo of the app.
    let sign = |class: &str, name: &str| {
        icon(name).is_some_and(|n| put(&format!("{class}\\DefaultIcon"), "", &format!("{exe},-{n}")))
    };
    ok &= sign(&app, "KIND-Any");
    // One for each kind: 0.1.0 had only these, so that is what Windows may have written down as the choice.
    for (kind, _) in files::all_endings() {
        let class = format!("{CLASSES}\\{}", class_of(kind));
        ok &= put(&class, "", words(kind));
        ok &= sign(&class, &class_of(kind).replace("OddViewer.", "KIND-"));
        ok &= put(&format!("{class}\\shell\\open\\command"), "", &command);
    }
    // And one for each ending, as Windows takes the icon from here.
    for (kind, e) in endings() {
        if starts(e) {
            continue;
        }
        let name = format!("OddViewer.{e}");
        let class = format!("{CLASSES}\\{name}");
        ok &= put(&class, "", &format!("{} ({})", words(kind), e.to_uppercase()));
        ok &= sign(&class, e);
        ok &= put(&format!("{class}\\shell\\open\\command"), "", &command);
        put(&format!("{ABOUT}\\FileAssociations"), &format!(".{e}"), &name);
        put(&format!("{app}\\SupportedTypes"), &format!(".{e}"), "");
        put(&format!("{CLASSES}\\.{e}\\OpenWithProgids"), &name, "");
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
    let forget = |e: &str, name: &str| unsafe {
        let key = HSTRING::from(format!("{CLASSES}\\.{e}\\OpenWithProgids"));
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &key, &HSTRING::from(name));
    };
    for (kind, list) in files::all_endings() {
        let name = class_of(kind);
        drop_key(&format!("{CLASSES}\\{name}"));
        for e in list {
            forget(e, &name);
            forget(e, &format!("OddViewer.{e}"));
            drop_key(&format!("{CLASSES}\\OddViewer.{e}"));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_has_an_icon() {
        let missing: Vec<_> = endings().into_iter().filter(|(_, e)| icon(e).is_none()).collect();
        assert!(missing.is_empty(), "run scripts/icons.py: {missing:?}");
        for (kind, _) in files::all_endings() {
            assert!(icon(&class_of(kind).replace("OddViewer.", "KIND-")).is_some());
        }
        assert!(icon("KIND-Any").is_some());
    }
}
