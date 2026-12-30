//! What stands behind the name of the program. `command/oddviewer.exe` is the one for the terminal.

use std::path::PathBuf;
use std::time::Instant;

pub fn run() -> Option<i32> {
    let started = Instant::now();
    if std::env::args_os().nth(1).is_some_and(|a| a == "--terminal") {
        return Some(crate::terminal::run());
    }
    if crate::update::called_by_setup() {
        return None;
    }
    if let Some(code) = crate::captions::called().or_else(crate::shrink::called).or_else(crate::peek::called) {
        return Some(code);
    }
    let mut args = std::env::args_os().skip(1);
    let mut first = args.next();
    let mut test = None;
    if first.as_deref() == Some("--test".as_ref()) {
        test = args.next().map(PathBuf::from);
        first = args.next();
    }
    let settings = first.as_deref() == Some("--settings".as_ref());
    if first.as_deref() == Some("--remove".as_ref()) {
        crate::register::remove();
        return None;
    }
    // Makes it one of the apps to choose from, and opens the page of Windows where that is done.
    if first.as_deref() == Some("--default".as_ref()) {
        if !crate::register::add() {
            return Some(1);
        }
        crate::register::choose();
        return None;
    }
    // From the Explorer, with Space.
    let peek = first.as_deref() == Some(crate::peek::SHOW.as_ref());
    if peek || settings || first.as_deref() == Some("--".as_ref()) {
        first = args.next();
    }
    let paths: Vec<PathBuf> = first.into_iter().chain(args).filter(|p| !p.is_empty()).map(PathBuf::from).collect();
    if test.is_none()
        && !peek
        && let [p] = &paths[..]
    {
        let s = crate::settings::Settings::load();
        let tab = || s.yes("tabs") && crate::tabs::is_paper(crate::files::kind(p)) && crate::app::hand_over(p, true);
        if tab() || s.yes("one-window") && crate::app::hand_over(p, false) {
            return None;
        }
    }
    crate::app::run(paths, test, settings, peek, started).err().map(|_| 1)
}
