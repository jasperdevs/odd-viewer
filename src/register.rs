//! Tells Windows which files OddViewer opens. Only for this person, so it needs no admin rights,
//! and never takes a file away from another app: which app opens what, the person chooses in Windows.
//! What no app opens at all goes to OddViewer, so that nobody has to choose hundreds of times.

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

/// Scripts that Windows or a language runs by the class of their ending. OddViewer is one of the apps to choose for
/// them, but never their class: "OddViewer.js" has no script engine, so no .js would run any more.
fn runs(e: &str) -> bool {
    files::in_list("js jse wsh ps1 psc1 py pyw pyc pyz pyzw pl rb rbw tcl lua php sh", e)
}

/// Every ending once, with its kind: the first list that has it counts, as in files::kind_by_name.
fn endings() -> Vec<(Kind, &'static str)> {
    let mut seen = std::collections::HashSet::new();
    let all = files::all_endings().into_iter().flat_map(|(k, list)| list.into_iter().map(move |e| (k, e)));
    all.filter(|(_, e)| seen.insert(*e)).collect()
}

/// The text that a key of this person has.
fn text(key: &str) -> Option<String> {
    text_in(HKEY_CURRENT_USER, key)
}

/// Some app, for this person or for all, has given these files a class of its own, and that class is still there.
/// Both places are asked by themselves: together, what this person has hides what all have, so a class that OddViewer
/// once wrote would look as if nobody else had these files.
fn has_owner(e: &str) -> bool {
    let key = format!("{CLASSES}\\.{e}");
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE]
        .into_iter()
        .filter_map(|of| text_in(of, &key))
        .any(|c| !c.is_empty() && !is_own(&c) && is_class(&c))
}

fn is_own(class: &str) -> bool {
    class.get(..10).is_some_and(|c| c.eq_ignore_ascii_case("OddViewer."))
}

/// An app that is gone often leaves its name at an ending, but not the class.
fn is_class(name: &str) -> bool {
    let mut key = HKEY::default();
    unsafe {
        let there = RegOpenKeyExW(HKEY_CLASSES_ROOT, &HSTRING::from(name), None, KEY_READ, &mut key).is_ok();
        if there {
            let _ = RegCloseKey(key);
        }
        there
    }
}

/// Whether OddViewer may be the class of an ending. `class` is what Windows uses now.
fn is_free(e: &str, class: Option<&str>, owned: bool) -> bool {
    !starts(e) && !runs(e) && !owned && class.is_none_or(is_own)
}

/// Gives an ending back to whoever had it before OddViewer wrote its own class there. True when there was one.
fn give_back(e: &str) -> bool {
    let ending = format!("{CLASSES}\\.{e}");
    text(&ending).is_some_and(|c| is_own(&c))
        && unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(ending), w!("")).is_ok() }
}

fn text_in(of: HKEY, key: &str) -> Option<String> {
    let mut n = 0u32;
    let key = HSTRING::from(key);
    unsafe {
        RegGetValueW(of, &key, None, RRF_RT_REG_SZ, None, None, Some(&mut n)).ok().ok()?;
        let mut b = vec![0u16; n as usize / 2 + 1];
        n = b.len() as u32 * 2;
        let to = Some(b.as_mut_ptr() as *mut _);
        RegGetValueW(of, &key, None, RRF_RT_REG_SZ, None, to, Some(&mut n)).ok().ok()?;
        Some(String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())]))
    }
}

pub fn is_there() -> bool {
    let exe = std::env::current_exe().unwrap_or_default().to_string_lossy().to_lowercase();
    text(&format!("{CLASSES}\\OddViewer.Picture\\shell\\open\\command"))
        .is_some_and(|c| c.to_lowercase().contains(&exe))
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
    // One for each kind: 0.1.0 had only these, so that is what Windows may have written down as the choice.
    for (kind, _) in files::all_endings() {
        let class = format!("{CLASSES}\\{}", class_of(kind));
        ok &= put(&class, "", words(kind));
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
        ok &= sign(&name, e);
        ok &= put(&format!("{class}\\shell\\open\\command"), "", &command);
        put(&format!("{ABOUT}\\FileAssociations"), &format!(".{e}"), &name);
        put(&format!("{app}\\SupportedTypes"), &format!(".{e}"), "");
        put(&format!("{CLASSES}\\.{e}\\OpenWithProgids"), &name, "");
    }
    let all = all_chosen();
    for (e, class) in &all {
        // Once OddViewer is in the list for an ending that nobody has, Windows already names it here.
        let owned = has_owner(e);
        if is_free(e, class.as_deref(), owned) {
            put(&format!("{CLASSES}\\.{e}"), "", &format!("OddViewer.{e}"));
        } else if owned || starts(e) || runs(e) {
            give_back(e);
        }
    }
    sign_older(&all);
    tell();
    ok
}

/// Gives a class the icon with this name.
fn sign(class: &str, name: &str) -> bool {
    let exe = std::env::current_exe().unwrap_or_default();
    icon(name).is_some_and(|n| put(&format!("{CLASSES}\\{class}\\DefaultIcon"), "", &format!("{},-{n}", exe.display())))
}

const OPEN_WITH: &str = "Applications\\OddViewer.exe";

/// The class that Windows uses for such files now.
fn chosen(e: &str) -> Option<String> {
    let mut b = [0u16; 260];
    let mut n = b.len() as u32;
    let ending = HSTRING::from(format!(".{e}"));
    unsafe { AssocQueryStringW(ASSOCF_NONE, ASSOCSTR_PROGID, &ending, None, Some(PWSTR(b.as_mut_ptr())), &mut n) }
        .ok()
        .ok()?;
    let class = String::from_utf16_lossy(&b[..(n as usize).saturating_sub(1).min(b.len())]);
    // This is what Windows says for a file that nothing opens.
    Some(class).filter(|c| !c.is_empty() && !c.eq_ignore_ascii_case("Unknown"))
}

type Chosen = Vec<(&'static str, Option<String>)>;

/// Windows takes nearly a millisecond for each, so several are asked at once.
fn all_chosen() -> Chosen {
    let all: Vec<_> = endings().into_iter().map(|(_, e)| e).collect();
    std::thread::scope(|s| {
        let ask = |part: &[&'static str]| part.iter().map(|e| (*e, chosen(e))).collect::<Chosen>();
        let parts: Vec<_> = all.chunks(128).map(|part| s.spawn(move || ask(part))).collect();
        parts.into_iter().flat_map(|p| p.join().unwrap_or_default()).collect()
    })
}

/// Which icon each class for more than one ending gets. Windows keeps a choice as it was made, and only the person can
/// make it again. So a class that is used for one ending gets the icon of that ending, and else the one of the kind.
fn older(chosen: &Chosen) -> Vec<(String, String)> {
    let kinds = files::all_endings().into_iter().map(|(k, _)| class_of(k));
    let mut all: Vec<(String, Vec<&str>)> = kinds.chain([OPEN_WITH.into()]).map(|c| (c, vec![])).collect();
    for (e, class) in chosen {
        if let Some(class) = class
            && let Some(c) = all.iter_mut().find(|c| c.0.eq_ignore_ascii_case(class))
        {
            c.1.push(e);
        }
    }
    let name = |class: &str, used: &[&str]| match used {
        [one] => one.to_string(),
        _ if class == OPEN_WITH => "KIND-Any".into(),
        _ => class.replace("OddViewer.", "KIND-"),
    };
    all.into_iter().map(|(c, used)| (name(&c, &used), c)).map(|(n, c)| (c, n)).collect()
}

fn sign_older(chosen: &Chosen) {
    for (class, name) in older(chosen) {
        sign(&class, &name);
    }
}

/// Somebody may have given one more kind of file to a class that had the icon of another. Asked after a file is opened.
pub fn look_again(e: &str) {
    // An app that came after OddViewer has these files now.
    if is_there() && has_owner(e) && give_back(e) {
        tell();
    }
    let Some(class) = chosen(e) else { return };
    let shared = class.eq_ignore_ascii_case(OPEN_WITH)
        || files::all_endings().iter().any(|(k, _)| class_of(*k).eq_ignore_ascii_case(&class));
    if !shared || !is_there() {
        return;
    }
    let is = text(&format!("{CLASSES}\\{class}\\DefaultIcon")).unwrap_or_default();
    let ends = |name: &str| icon(name).is_some_and(|n| is.ends_with(&format!(",-{n}")));
    let plain = ends("KIND-Any")
        || files::all_endings().iter().any(|(k, _)| ends(&class_of(*k).replace("OddViewer.", "KIND-")));
    if !ends(e) && !plain {
        sign_older(&all_chosen());
        tell();
    }
}

/// OddViewer starts with Windows and this word, or no longer.
pub fn start_with_windows(word: Option<&str>) {
    const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    match (word, std::env::current_exe()) {
        (Some(w), Ok(exe)) => {
            put(RUN, "OddViewer", &format!("\"{}\" {w}", exe.display()));
        }
        _ => unsafe {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(RUN), w!("OddViewer"));
        },
    }
}

pub fn remove() {
    crate::peek::set(false);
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
            let ending = format!("{CLASSES}\\.{e}");
            if text(&ending).is_some_and(|c| c.eq_ignore_ascii_case(&format!("OddViewer.{e}"))) {
                unsafe {
                    let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(ending), w!(""));
                }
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

    #[test]
    fn never_the_class_of_what_others_have() {
        assert!(is_free("geojson", None, false));
        assert!(is_free("geojson", Some("OddViewer.geojson"), false));
        assert!(!is_free("geojson", Some("Another.App"), false));
        // What an older OddViewer took: Windows names OddViewer, but somebody else has it.
        assert!(!is_free("blend", Some("OddViewer.blend"), true));
        assert!(!is_free("css", None, true));
        // Scripts must go on running, also when nothing runs them yet.
        for e in ["js", "pyw", "ps1", "bat", "vbs"] {
            assert!(!is_free(e, None, false) && !is_free(e, Some(&format!("OddViewer.{e}")), false), "{e}");
        }
        assert!(is_own("oddviewer.js") && !is_own("JSFile") && !is_own("OddViewer"));
    }

    #[test]
    fn windows_still_has_its_scripts() {
        // Windows has this for all, whatever an OddViewer on this computer wrote for this person.
        assert!(has_owner("js"));
        assert!(!has_owner("no-app-has-this-ending"));
        assert!(is_class("JSFile") && !is_class("OddViewer.no-such-class"));
    }

    #[test]
    fn a_class_for_one_ending_has_its_icon() {
        let set = |e: &str| match e {
            "mid" => Some(OPEN_WITH.to_string()),
            "mp3" => Some("OddViewer.Sound".into()),
            "txt" | "html" => Some("OddViewer.Text".into()),
            "zip" => Some("Another.App".into()),
            _ => None,
        };
        let all = older(&endings().into_iter().map(|(_, e)| (e, set(e))).collect());
        let of = |class: &str| all.iter().find(|a| a.0 == class).unwrap().1.clone();
        assert_eq!(of(OPEN_WITH), "mid");
        assert_eq!(of("OddViewer.Sound"), "mp3");
        assert_eq!(of("OddViewer.Text"), "KIND-Text");
        assert_eq!(of("OddViewer.Archive"), "KIND-Archive");
        assert!(all.iter().all(|a| icon(&a.1).is_some()));
    }
}
