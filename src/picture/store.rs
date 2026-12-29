//! Reads pictures beside the window, keeps the last few, and reads the next ones before you ask for them.

use super::{Picture, decode};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::SystemTime;

pub enum State {
    Ready(Arc<Picture>),
    Trouble(Arc<decode::Trouble>),
}

struct Kept {
    state: State,
    changed: Option<SystemTime>,
    used: u64,
}

#[derive(Default)]
struct Inside {
    /// The first is the one you look at.
    wanted: Vec<PathBuf>,
    working: Vec<PathBuf>,
    kept: HashMap<PathBuf, Kept>,
    turn: u64,
    ended: bool,
}

pub struct Store {
    inside: Mutex<Inside>,
    bell: Condvar,
    done: Box<dyn Fn(&Path) + Send + Sync>,
}

/// How much memory pictures may keep that you don't look at.
const ROOM: usize = 1 << 30;

pub fn changed(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).ok()?.modified().ok()
}

impl Store {
    pub fn new(threads: usize, done: impl Fn(&Path) + Send + Sync + 'static) -> Arc<Store> {
        let s = Arc::new(Store { inside: Default::default(), bell: Condvar::new(), done: Box::new(done) });
        for _ in 0..threads {
            let s = s.clone();
            std::thread::Builder::new().name("pictures".into()).stack_size(8 << 20).spawn(move || s.work()).unwrap();
        }
        s
    }

    /// The one to show now, then those that may come next. What isn't in here is not read any more.
    pub fn want(&self, paths: Vec<PathBuf>) {
        let mut i = self.inside.lock().unwrap();
        i.wanted = paths;
        self.bell.notify_all();
    }

    pub fn get(&self, path: &Path) -> Option<State> {
        let mut i = self.inside.lock().unwrap();
        i.turn += 1;
        let turn = i.turn;
        let k = i.kept.get_mut(path)?;
        k.used = turn;
        Some(match &k.state {
            State::Ready(p) => State::Ready(p.clone()),
            State::Trouble(t) => State::Trouble(t.clone()),
        })
    }

    /// The file was changed by another program: read it again.
    pub fn forget(&self, path: &Path) {
        self.inside.lock().unwrap().kept.remove(path);
    }

    pub fn is_old(&self, path: &Path) -> bool {
        self.inside.lock().unwrap().kept.get(path).is_some_and(|k| {
            let now = changed(path);
            now.is_some() && k.changed != now
        })
    }

    fn work(&self) {
        loop {
            let (path, first) = {
                let mut i = self.inside.lock().unwrap();
                loop {
                    if i.ended {
                        return;
                    }
                    let next = i.wanted.iter().position(|p| !i.kept.contains_key(p) && !i.working.contains(p));
                    if let Some(n) = next {
                        let p = i.wanted[n].clone();
                        i.working.push(p.clone());
                        break (p, n == 0);
                    }
                    i = self.bell.wait(i).unwrap();
                }
            };
            let _ = first;
            let when = changed(&path);
            let wanted = || self.inside.lock().unwrap().wanted.contains(&path);
            let read = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| decode::file(&path, &wanted)));
            let still = wanted();
            let state = match read {
                Ok(Ok(p)) => State::Ready(Arc::new(p)),
                Ok(Err(t)) => State::Trouble(Arc::new(t)),
                Err(_) => State::Trouble(Arc::new(decode::Trouble::Unknown)),
            };
            {
                let mut i = self.inside.lock().unwrap();
                i.working.retain(|p| *p != path);
                if still || matches!(state, State::Ready(_)) {
                    i.turn += 1;
                    let used = i.turn;
                    i.kept.insert(path.clone(), Kept { state, changed: when, used });
                }
                i.tidy();
            }
            (self.done)(&path);
        }
    }
}

impl Inside {
    fn tidy(&mut self) {
        let size = |k: &Kept| if let State::Ready(p) = &k.state { p.bytes() } else { 0 };
        loop {
            let all: usize = self.kept.values().map(size).sum();
            // A moving picture that nobody looks at would hold its thread for nothing.
            if all <= ROOM && self.kept.len() <= 16 {
                return;
            }
            let oldest = self.kept.iter().filter(|(p, _)| !self.wanted.contains(p)).min_by_key(|(_, k)| k.used);
            let Some(p) = oldest.map(|(p, _)| p.clone()) else { return };
            self.kept.remove(&p);
        }
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        self.inside.lock().unwrap().ended = true;
        self.bell.notify_all();
    }
}
