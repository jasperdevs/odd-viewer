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
}

static STATE: Mutex<State> = Mutex::new(State::Quiet);
static FOUND: Mutex<Option<Box<UpdateInfo>>> = Mutex::new(None);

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
    let Some(u) = FOUND.lock().unwrap().take() else { return };
    set(State::Getting);
    std::thread::spawn(move || {
        let done = manager().and_then(|m| {
            m.download_updates(&u, None)?;
            crate::peek::stop();
            m.wait_exit_then_apply_updates(&*u, false, true, ["--settings"])
        });
        match done {
            // The normal way out, so that settings and places are saved.
            Ok(()) => crate::app::close_all(),
            Err(_) => set(State::NoAnswer),
        }
    });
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
                // The one that waited had to end for the update.
                if crate::settings::Settings::load().yes(crate::peek::SETTING) {
                    crate::peek::set(true);
                }
            })
            .on_before_uninstall_fast_callback(|_| crate::register::remove())
            .run();
    }
    is
}
