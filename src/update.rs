//! Looks for a newer version, but only when somebody asks. Setup and the updates themselves are done by Velopack.

use std::sync::Mutex;
use velopack::sources::HttpSource;
use velopack::{UpdateCheck, UpdateInfo, UpdateManager, VelopackApp};

const PLACE: &str = "https://github.com/jasperdevs/odd-viewer/releases/latest/download";

#[derive(Clone, PartialEq)]
pub enum State {
    Quiet,
    Looking,
    Newest,
    /// There is one, with its version.
    There(String),
    Getting,
    /// Unpacked by hand, so there is nothing that could put a new one in its place.
    Alone,
    NoAnswer,
    /// The update ends every OddViewer, and another one may have something that is not saved.
    Others,
}

static STATE: Mutex<State> = Mutex::new(State::Quiet);
static FOUND: Mutex<Option<Box<UpdateInfo>>> = Mutex::new(None);
/// It is here, and takes the place of this one as soon as the window has agreed to close.
static READY: Mutex<Option<Box<UpdateInfo>>> = Mutex::new(None);

pub fn state() -> State {
    STATE.lock().unwrap().clone()
}

fn set(s: State) {
    *STATE.lock().unwrap() = s;
    crate::views::settings::later(crate::views::settings::again);
}

fn manager() -> Result<UpdateManager, velopack::Error> {
    UpdateManager::new(HttpSource::new(PLACE), None, None)
}

pub fn look() {
    set(State::Looking);
    std::thread::spawn(|| {
        set(match manager() {
            Err(_) => State::Alone,
            Ok(m) => match m.check_for_updates() {
                Ok(UpdateCheck::UpdateAvailable(u)) => {
                    let v = u.TargetFullRelease.Version.clone();
                    *FOUND.lock().unwrap() = Some(Box::new(u));
                    State::There(v)
                }
                Ok(_) => State::Newest,
                Err(_) => State::NoAnswer,
            },
        });
    });
}

/// Gets it, closes this one, and starts the new one.
pub fn get() {
    if crate::window::others() {
        return set(State::Others);
    }
    let Some(u) = FOUND.lock().unwrap().clone() else { return };
    set(State::Getting);
    std::thread::spawn(move || {
        match manager().and_then(|m| m.download_updates(&u, None)) {
            // The normal way out, so that settings and places are saved.
            Ok(()) => {
                let version = u.TargetFullRelease.Version.clone();
                *READY.lock().unwrap() = Some(u);
                // The window may ask about something that is not saved, and stay.
                set(State::There(version));
                crate::app::close_all();
            }
            Err(_) => set(State::NoAnswer),
        }
    });
}

/// The window has nothing more to ask and is about to go. From here on the update waits only a minute, and then ends
/// what still runs, so it must not begin sooner. Says no when the window should stay, and never twice.
pub fn may_go() -> bool {
    let Some(u) = READY.lock().unwrap().take() else { return true };
    if crate::window::others() {
        set(State::Others);
        return false;
    }
    crate::peek::stop();
    if manager().and_then(|m| m.wait_exit_then_apply_updates(&*u, false, true, ["--settings"])).is_ok() {
        return true;
    }
    if crate::settings::Settings::load().yes(crate::peek::SETTING) {
        crate::peek::start();
    }
    set(State::NoAnswer);
    false
}

/// Setup calls the program at certain moments. A normal start does not come here, so it loses no time.
pub fn called_by_setup() -> bool {
    let is = std::env::args().nth(1).is_some_and(|a| a.starts_with("--veloapp-"));
    if is {
        VelopackApp::build()
            .set_auto_apply_on_startup(false)
            .on_after_install_fast_callback(|_| {
                crate::register::add();
                crate::shrink::later();
            })
            .on_after_update_fast_callback(|_| {
                if crate::register::is_there() {
                    crate::register::add();
                }
                crate::shrink::later();
            })
            .on_before_uninstall_fast_callback(|_| crate::register::remove())
            .run();
    }
    is
}
