//! The small picture over the line of a video. A second, quiet player finds it, so the video itself is not disturbed.

use crate::mpv::{Lib, RenderParam, lib};
use std::ffi::{CString, c_int, c_void};
use std::path::Path;
use std::sync::mpsc::*;

type Shot = (f64, u32, u32, Vec<u8>);

pub struct Preview {
    ask: Sender<f64>,
    shots: Receiver<Shot>,
    last: f64,
}

impl Preview {
    pub fn new(path: &Path) -> Preview {
        let ((ask, asked), (send, shots)) = (channel(), channel());
        let path = path.to_string_lossy().into_owned();
        let _ = std::thread::Builder::new().name("preview".into()).spawn(move || work(path, asked, send));
        Preview { ask, shots, last: -10.0 }
    }

    pub fn want(&mut self, at: f64) {
        if (at - self.last).abs() > 0.02 {
            self.last = at;
            let _ = self.ask.send(at);
        }
    }

    pub fn take(&self) -> Option<Shot> {
        self.shots.try_iter().last()
    }
}

#[repr(C)]
struct Event {
    id: c_int,
    error: c_int,
    reply: u64,
    data: *mut c_void,
}

/// A player without a window, whose pictures come into memory.
struct Quiet {
    l: &'static Lib,
    h: *mut c_void,
    draw: *mut c_void,
}

fn c(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap()
}

impl Quiet {
    fn new(fast: bool) -> Option<Quiet> {
        let l = lib()?;
        unsafe {
            let h = (l.create)();
            if h.is_null() {
                return None;
            }
            for (n, v) in [
                ("config", "no"),
                ("load-scripts", "no"),
                // A video can name addresses in the web. Nothing is ever fetched.
                ("access-references", "no"),
                ("ytdl", "no"),
                ("vo", "libmpv"),
                ("aid", "no"),
                ("sid", "no"),
                ("pause", "yes"),
                ("hr-seek", "no"),
                ("hwdec", "no"),
                ("vd-lavc-threads", "4"),
                ("vd-lavc-skiploopfilter", if fast { "all" } else { "default" }),
                ("vd-lavc-fast", if fast { "yes" } else { "no" }),
                ("keep-open", "yes"),
                ("image-display-duration", "inf"),
                ("idle", "yes"),
                ("demuxer-readahead-secs", "0"),
                ("demuxer-max-bytes", if fast { "4MiB" } else { "400MiB" }),
                ("sws-fast", if fast { "yes" } else { "no" }),
                ("autoload-files", "no"),
                ("osd-level", "0"),
            ] {
                (l.set_option_string)(h, c(n).as_ptr(), c(v).as_ptr());
            }
            let mut draw: *mut c_void = std::ptr::null_mut();
            let sw = c("sw");
            let mut with = [
                RenderParam { kind: 1, data: sw.as_ptr() as *mut _ },
                RenderParam { kind: 0, data: std::ptr::null_mut() },
            ];
            if (l.initialize)(h) < 0 || (l.render_context_create)(&mut draw, h, with.as_mut_ptr()) < 0 {
                (l.terminate_destroy)(h);
                return None;
            }
            Some(Quiet { l, h, draw })
        }
    }

    fn tell(&self, words: &[&str]) {
        let words: Vec<CString> = words.iter().map(|w| c(w)).collect();
        let mut list: Vec<_> = words.iter().map(|w| w.as_ptr()).collect();
        list.push(std::ptr::null());
        unsafe { (self.l.command_async)(self.h, 0, list.as_ptr()) };
    }

    /// Waits until there is a picture. False when there won't be one.
    fn ready(&self, until: f64) -> bool {
        let from = std::time::Instant::now();
        loop {
            let e = unsafe { &*((self.l.wait_event)(self.h, 0.05) as *const Event) };
            match e.id {
                21 => return true,
                1 | 7 => return false,
                _ if from.elapsed().as_secs_f64() > until => return false,
                _ => {}
            }
        }
    }

    fn size(&self) -> Option<(f64, f64)> {
        let number = |n: &str| {
            let mut v = 0i64;
            unsafe { (self.l.get_property)(self.h, c(n).as_ptr(), 4, &mut v as *mut _ as *mut _) };
            v as f64
        };
        let (w, h) = (number("dwidth"), number("dheight"));
        (w >= 1.0 && h >= 1.0).then_some((w, h))
    }

    fn shot(&self, w: u32, h: u32) -> Option<Vec<u8>> {
        let mut size = [w as c_int, h as c_int];
        let mut stride: usize = (w as usize * 4).next_multiple_of(64);
        let mut data = vec![0u8; stride * h as usize];
        let format = c("bgr0");
        let mut wait: c_int = 0;
        let mut with = [
            RenderParam { kind: 17, data: size.as_mut_ptr() as *mut _ },
            RenderParam { kind: 18, data: format.as_ptr() as *mut _ },
            RenderParam { kind: 19, data: &mut stride as *mut _ as *mut _ },
            RenderParam { kind: 20, data: data.as_mut_ptr() as *mut _ },
            RenderParam { kind: 12, data: &mut wait as *mut _ as *mut _ },
            RenderParam { kind: 0, data: std::ptr::null_mut() },
        ];
        unsafe {
            (self.l.render_context_update)(self.draw);
            if (self.l.render_context_render)(self.draw, with.as_mut_ptr()) < 0 {
                return None;
            }
        }
        let line = w as usize * 4;
        Some(data.chunks_exact(stride).flat_map(|r| r[..line].iter().copied()).collect())
    }
}

impl Drop for Quiet {
    fn drop(&mut self) {
        unsafe {
            (self.l.render_context_free)(self.draw);
            (self.l.terminate_destroy)(self.h);
        }
    }
}

fn work(path: String, asked: Receiver<f64>, send: Sender<Shot>) {
    let Some(q) = Quiet::new(true) else { return };
    q.tell(&["loadfile", &path]);
    if !q.ready(5.0) {
        return;
    }
    let mut next = asked.recv().ok();
    while let Some(mut at) = next.take() {
        // Only the newest wish counts.
        while let Ok(newer) = asked.try_recv() {
            at = newer;
        }
        // First one that is near and quick to get, then the very one. Where the hand still moves, near is enough.
        for how in ["absolute+keyframes", "absolute+exact"] {
            let exact = how == "absolute+exact";
            q.tell(&["seek", &format!("{at:.3}"), how]);
            if !q.ready(if exact { 4.0 } else { 2.0 }) {
                break;
            }
            let Some((w, h)) = q.size() else { return };
            let scale = (480.0 / w).min(360.0 / h);
            let (w, h) = ((w * scale).round().max(1.0) as u32, (h * scale).round().max(1.0) as u32);
            if let Some(d) = q.shot(w, h) {
                if send.send((at, w, h, d)).is_err() {
                    return;
                }
                crate::app::wake();
            }
            next = asked.try_recv().ok();
            if next.is_some() {
                break;
            }
        }
        if next.is_none() {
            next = asked.recv().ok();
        }
    }
}

/// The cover of a song, out of the file itself or from a picture beside it.
pub fn cover(path: &Path) -> Option<(u32, u32, Vec<u8>)> {
    let q = Quiet::new(false)?;
    q.tell(&["set", "autoload-files", "yes"]);
    q.tell(&["set", "cover-art-auto", "exact"]);
    q.tell(&["loadfile", &path.to_string_lossy()]);
    if !q.ready(8.0) {
        return None;
    }
    let (w, h) = q.size().filter(|s| s.0 * s.1 < 1.0e8)?;
    let d = q.shot(w as u32, h as u32)?;
    Some((w as u32, h as u32, d))
}

/// Rare kinds of pictures that only the player knows, in blue, green, red.
pub fn still(path: &Path) -> Option<(u32, u32, Vec<u8>)> {
    let q = Quiet::new(false)?;
    q.tell(&["loadfile", &path.to_string_lossy()]);
    if !q.ready(8.0) {
        return None;
    }
    let (w, h) = q.size().filter(|s| s.0 * s.1 < 4.0e8)?;
    let d = q.shot(w as u32, h as u32)?;
    Some((w as u32, h as u32, d))
}

/// Width, height, and seconds, without playing anything. For a sound the first two are 0.
pub fn about(path: &Path) -> Option<(u32, u32, f64)> {
    let q = Quiet::new(true)?;
    // A sound needs a way out, or there is nothing to play. This one is silent.
    q.tell(&["set", "ao", "null"]);
    q.tell(&["set", "aid", "auto"]);
    q.tell(&["loadfile", &path.to_string_lossy()]);
    let from = std::time::Instant::now();
    loop {
        let e = unsafe { &*((q.l.wait_event)(q.h, 0.05) as *const Event) };
        match e.id {
            8 => break,
            1 | 7 => return None,
            _ if from.elapsed().as_secs_f64() > 10.0 => return None,
            _ => {}
        }
    }
    let mut v = 0f64;
    unsafe { (q.l.get_property)(q.h, c("duration").as_ptr(), 5, &mut v as *mut _ as *mut _) };
    let n = |name: &str| {
        let mut v = 0i64;
        unsafe { (q.l.get_property)(q.h, c(name).as_ptr(), 4, &mut v as *mut _ as *mut _) };
        v.max(0) as u32
    };
    Some((n("track-list/0/demux-w"), n("track-list/0/demux-h"), v))
}
