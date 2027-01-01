//! Plays a script on the window, for the tests: opens files, presses keys, and saves what is to be seen.
//! `OddViewer --test script.txt`. Nothing is played aloud, and it works on a desktop nobody sees.

use crate::app::App;
use crate::view::Mods;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub struct Test {
    /// Other windows that were started from here. They go with this one.
    second: Vec<std::process::Child>,
    steps: Vec<String>,
    at: usize,
    until: Instant,
    since: Instant,
    shot: Option<(PathBuf, PathBuf, Instant)>,
    log: String,
    out: PathBuf,
}

fn code(name: &str) -> u16 {
    match name {
        "left" => 0x25,
        "up" => 0x26,
        "right" => 0x27,
        "down" => 0x28,
        "home" => 0x24,
        "end" => 0x23,
        "pageup" => 0x21,
        "pagedown" => 0x22,
        "space" => 0x20,
        "enter" => 0x0d,
        "esc" => 0x1b,
        "tab" => 0x09,
        "del" => 0x2e,
        "back" => 0x08,
        "plus" => 0xbb,
        "minus" => 0xbd,
        "comma" => 0xbc,
        "dot" => 0xbe,
        "f2" => 0x71,
        "f3" => 0x72,
        "f5" => 0x74,
        "f11" => 0x7a,
        n => n.to_uppercase().bytes().next().unwrap_or(0) as u16,
    }
}

impl Drop for Test {
    fn drop(&mut self) {
        for c in &mut self.second {
            let _ = c.kill();
        }
    }
}

impl Test {
    pub fn new(script: &Path) -> Test {
        Test {
            steps: std::fs::read_to_string(script).unwrap_or_default().lines().map(|l| l.trim().to_string()).collect(),
            at: 0,
            until: Instant::now(),
            since: Instant::now(),
            shot: None,
            log: String::new(),
            out: script.with_extension("log"),
            second: vec![],
        }
    }

    fn say(&mut self, s: &str) {
        self.log += s;
        self.log.push('\n');
        let _ = std::fs::write(&self.out, &self.log);
    }

    pub fn step(&mut self, a: &mut App) {
        if let Some((to, film, since)) = self.shot.clone() {
            if image::open(&film).is_err() && since.elapsed().as_millis() < 3000 {
                return;
            }
            self.save(a, &to, Some(&film));
            self.shot = None;
        }
        while Instant::now() >= self.until {
            let Some(line) = self.steps.get(self.at).cloned() else { return };
            let (what, rest) = line.split_once(' ').unwrap_or((&line, ""));
            let n: Vec<f32> = rest.split(' ').filter_map(|v| v.parse().ok()).collect();
            let s = a.scale();
            let px = |v: f32| (v * s).round() as i32;
            if what == "ready" {
                if a.pending.is_some() && self.since.elapsed().as_secs() < 20 {
                    return;
                }
                let took = self.since.elapsed().as_secs_f32() * 1000.0;
                self.say(&format!("ready after {took:.1} ms: {} as {:?}", a.name(), a.kind));
                self.at += 1;
                return;
            }
            self.at += 1;
            a.redraw();
            match what {
                "" | "#" => continue,
                "open" => {
                    self.since = Instant::now();
                    a.open(PathBuf::from(rest));
                }
                "key" => {
                    let mut m = Mods::default();
                    let mut last = "";
                    for k in rest.split('+') {
                        match k {
                            "ctrl" => m.ctrl = true,
                            "shift" => m.shift = true,
                            "alt" => m.alt = true,
                            k => last = k,
                        }
                    }
                    self.since = Instant::now();
                    a.key(code(last), m, false);
                    a.key_up(code(last));
                }
                "hold" => drop(a.key(code("space"), Mods::default(), false)),
                "let-go" => a.key_up(code("space")),
                // The way it really comes, with the letter that Windows makes of it.
                "press" => unsafe {
                    use windows::Win32::Foundation::{LPARAM, WPARAM};
                    use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_KEYDOWN};
                    let _ = PostMessageW(Some(a.hwnd), WM_KEYDOWN, WPARAM(code(rest) as usize), LPARAM(0x0039_0001));
                },
                "type" => a.type_text(rest),
                "move" => a.mouse("move", px(n[0]), px(n[1])),
                "down" => a.mouse("press", px(n[0]), px(n[1])),
                "up" => a.mouse("release", px(n[0]), px(n[1])),
                "click" => {
                    for w in ["move", "press", "release"] {
                        a.mouse(w, px(n[0]), px(n[1]));
                    }
                }
                "replace" => a.run(crate::view::Cmd::CropSave(true)),
                "wheel" => a.turn_wheel(px(n[0]), px(n[1]), n[2]),
                "lose" => a.make_new(),
                "leave" => a.leave(),
                "away" => a.click_away(true),
                "tabs" => self.say(&format!("tabs {}", a.tabs_in_words())),
                "drop" => a.dropped(rest.split('|').map(PathBuf::from).collect()),
                // Like a double-click in a folder while this window is open.
                "second" => {
                    let exe = std::env::current_exe().unwrap();
                    self.second.extend(std::process::Command::new(exe).arg(rest).spawn());
                }
                "seconds" => {
                    let open = self.second.iter_mut().filter_map(|c| c.try_wait().ok()).filter(|c| c.is_none());
                    let n = open.count();
                    self.say(&format!("{n} more windows"));
                }
                "wait" => {
                    self.until = Instant::now() + Duration::from_millis(n[0] as u64);
                    return;
                }
                "size" => unsafe {
                    use windows::Win32::UI::WindowsAndMessaging::*;
                    let f = SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE;
                    let _ = SetWindowPos(a.hwnd, None, 0, 0, px(n[0]), px(n[1]), f);
                },
                "max" => unsafe {
                    use windows::Win32::UI::WindowsAndMessaging::*;
                    let _ = ShowWindow(a.hwnd, if rest == "off" { SW_RESTORE } else { SW_MAXIMIZE });
                },
                "place" => {
                    let (w, h) = crate::window::client(a.hwnd);
                    let max = unsafe { windows::Win32::UI::WindowsAndMessaging::IsZoomed(a.hwnd).as_bool() };
                    let top = crate::window::on_top(a.hwnd);
                    self.say(&format!("place {w} x {h}, max {max}, full {}, top {top}", a.full.on.get()));
                }
                "scale" => {
                    crate::window::TRY_SCALE.store(n[0] as u32, std::sync::atomic::Ordering::Relaxed);
                    a.restyle();
                }
                "set" => {
                    let (k, v) = rest.split_once(' ').unwrap_or((rest, ""));
                    a.run(crate::view::Cmd::SetText(k.into(), v.into()));
                }
                "settings" => {
                    crate::views::settings::shoot(rest, a.gfx());
                    return;
                }
                "times" => {
                    let mut t = std::mem::take(&mut a.paint_times);
                    t.sort_by(f32::total_cmp);
                    if !t.is_empty() {
                        let p = |q: f32| t[((t.len() - 1) as f32 * q) as usize];
                        let first = a.first_picture.unwrap_or_default().as_secs_f32() * 1000.0;
                        let list = a.list_len();
                        let needed = std::mem::take(&mut a.needed);
                        let pause = std::mem::take(&mut a.pause);
                        self.say(&format!(
                            "{rest}: {} paints, {needed} needed, longest pause {pause:.1} ms, middle {:.2} ms, 95 % {:.2} ms, most {:.2} ms, first picture {first:.0} ms, list {list}",
                            t.len(),
                            p(0.5),
                            p(0.95),
                            p(1.0)
                        ));
                    }
                }
                "start" => self.log.push_str(&format!("start in ms: {}\n", steps())),
                "now" => {
                    let n = a.player().map(|p| (p.time(), p.now()));
                    if let Some((t, n)) = n {
                        self.say(&format!(
                            "{rest}: {t:.2} of {:.2} s, {}x{}, {} frames, {} dropped, {}, {:?}",
                            n.length, n.w, n.h, n.frames, n.dropped, n.hardware, n.trouble
                        ));
                    }
                }
                "shot" => {
                    let to = PathBuf::from(rest);
                    if a.view.as_ref().is_some_and(|v| v.has_hole())
                        && let Some(p) = a.player()
                    {
                        let film = to.with_extension("film.png");
                        let _ = std::fs::remove_file(&film);
                        p.tell(&["screenshot-to-file", &film.to_string_lossy(), "window"]);
                        self.shot = Some((to, film, Instant::now()));
                        return;
                    }
                    self.save(a, &to, None);
                }
                "names" => {
                    let all: Vec<String> =
                        a.ui.shown.iter().map(|w| format!("  {:?} {} {:?}", w.role, w.name, w.rect)).collect();
                    self.say(&all.join("\n"));
                }
                "quit" => {
                    if let Some(v) = &mut a.view {
                        v.forget();
                    }
                    a.run(crate::view::Cmd::Close);
                    return;
                }
                _ => self.say(&format!("unknown step: {line}")),
            }
            // Each step is drawn before the next one.
            return;
        }
    }

    fn save(&mut self, a: &mut App, to: &Path, film: Option<&Path>) {
        let Ok(Some(mut top)) = a.try_paint(false) else { return self.say("nothing drawn") };
        let (w, h) = a.window_size();
        let under = film.and_then(|f| image::open(f).ok()).map(|i| i.to_rgb8());
        let (ox, oy) = a.video_offset();
        for (i, p) in top.chunks_exact_mut(4).enumerate() {
            let (x, y) = ((i % w as usize) as i32 - ox, (i / w as usize) as i32 - oy);
            let mut below = [0u8; 3];
            if let Some(u) = &under
                && x >= 0
                && y >= 0
                && (x as u32) < u.width()
                && (y as u32) < u.height()
            {
                below = u.get_pixel(x as u32, y as u32).0;
            }
            let rest = 255 - p[3] as u32;
            let mix = |c: u8, b: u8| (c as u32 + b as u32 * rest / 255).min(255) as u8;
            let (b, g, r) = (p[0], p[1], p[2]);
            p.copy_from_slice(&[mix(r, below[0]), mix(g, below[1]), mix(b, below[2]), 255]);
        }
        if let Some(f) = film {
            let _ = std::fs::remove_file(f);
        }
        let ok = image::RgbaImage::from_raw(w, h, top).is_some_and(|i| i.save(to).is_ok());
        self.say(&format!("{} {}", if ok { "saved" } else { "NOT saved" }, to.display()));
    }
}

static STEPS: std::sync::Mutex<Vec<(&str, f32)>> = std::sync::Mutex::new(vec![]);

/// Writes down how long the start took until here. The step `start` puts it into the log.
pub fn step(name: &'static str, started: Instant) {
    STEPS.lock().unwrap().push((name, started.elapsed().as_secs_f32() * 1000.0));
}

/// The same from anywhere, and only the first time.
pub fn seen(name: &'static str) {
    static BEGAN: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    let began = *BEGAN.get_or_init(Instant::now);
    if !name.is_empty() && !STEPS.lock().unwrap().iter().any(|s| s.0 == name) {
        step(name, began);
    }
}

fn steps() -> String {
    STEPS.lock().unwrap().iter().map(|(n, t)| format!("{n} {t:.1}")).collect::<Vec<_>>().join(", ")
}

/// Takes away what a test made. The virus scanner of Windows may still look at it, and then it is busy for a moment.
#[cfg(test)]
pub fn clear(what: &std::path::Path) {
    for _ in 0..100 {
        let gone = if what.is_dir() { std::fs::remove_dir_all(what) } else { std::fs::remove_file(what) };
        if gone.is_ok() || !what.exists() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    panic!("{what:?} stays busy");
}
