//! What the person chose. A small file that can be read, written in one go so that it is never half there.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Name, start value, and what else it can be. An empty list means any text.
pub const ALL: &[(&str, &str, &[&str])] = &[
    ("theme", "system", &["system", "light", "dark"]),
    ("animations", "no", &["yes", "no"]),
    ("window-fits", "yes", &["yes", "no"]),
    ("glass", "no", &["yes", "no"]),
    ("photo-bar", "no", &["yes", "no"]),
    ("bar", "rests", &["rests", "always"]),
    ("click-away", "yes", &["yes", "no"]),
    ("on-top", "yes", &["yes", "no"]),
    ("space-preview", "no", &["yes", "no"]),
    ("one-window", "no", &["yes", "no"]),
    ("tabs", "yes", &["yes", "no"]),
    ("around", "yes", &["yes", "no"]),
    ("ask-delete", "no", &["yes", "no"]),
    ("zoom", "fit", &["fit", "actual"]),
    ("wheel", "zoom", &["zoom", "next"]),
    ("keep-zoom", "no", &["yes", "no"]),
    ("sharp", "yes", &["yes", "no"]),
    ("checkers", "yes", &["yes", "no"]),
    ("slide-seconds", "4", &["2", "4", "7", "10", "20"]),
    ("video-arrows", "seek", &["seek", "next"]),
    ("remember", "yes", &["yes", "no"]),
    ("repeat", "no", &["yes", "no"]),
    ("next-song", "yes", &["yes", "no"]),
    ("shuffle", "no", &["yes", "no"]),
    ("subtitles", "yes", &["yes", "no"]),
    ("lyrics", "no", &["yes", "no"]),
    ("hardware", "yes", &["yes", "no"]),
    ("volume", "100", &[]),
    ("wrap", "yes", &["yes", "no"]),
    ("numbers", "yes", &["yes", "no"]),
    ("text-size", "14", &["10", "12", "14", "16", "18", "20", "24", "28", "32", "40", "48"]),
    ("welcomed", "no", &["yes", "no"]),
    ("window", "", &[]),
    ("size-picture", "", &[]),
    ("size-video", "", &[]),
    ("size-sound", "", &[]),
    ("size-page", "", &[]),
];

/// What the app remembers by itself. Nobody sets it by hand.
pub fn is_quiet(name: &str) -> bool {
    matches!(name, "window" | "welcomed") || name.starts_with("size-")
}

#[derive(Default)]
pub struct Settings {
    values: BTreeMap<String, String>,
    places: Vec<(String, f64)>,
    pub changed: u64,
    file: Option<std::time::SystemTime>,
    /// The file is there, but nobody can read it.
    locked: bool,
}

pub fn folder() -> PathBuf {
    if let Some(p) = std::env::var_os("ODDVIEWER_DATA") {
        return p.into();
    }
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("OddViewer")
}

fn write(name: &str, text: &str) -> std::io::Result<()> {
    let dir = folder();
    std::fs::create_dir_all(&dir)?;
    let new = dir.join(format!("{name}.{}.new", std::process::id()));
    std::fs::write(&new, text)?;
    std::fs::rename(&new, dir.join(name)).inspect_err(|_| {
        let _ = std::fs::remove_file(&new);
    })
}

/// What is in a file, and false when it is there but can't be read. A damaged one is kept beside it with another name.
fn read(name: &str) -> (serde_json::Value, bool) {
    let p = folder().join(name);
    match std::fs::read(&p) {
        Ok(b) => match serde_json::from_str(String::from_utf8_lossy(&b).trim_start_matches('\u{feff}')) {
            Ok(v) => (v, true),
            Err(_) => (Default::default(), std::fs::rename(&p, folder().join(format!("{name}.bad"))).is_ok()),
        },
        Err(e) => (Default::default(), e.kind() == std::io::ErrorKind::NotFound),
    }
}

impl Settings {
    pub fn load() -> Settings {
        let mut s = Settings::default();
        let (all, readable) = read("settings.json");
        s.locked = !readable;
        for (k, v) in all.as_object().into_iter().flatten() {
            if let Some(v) = v.as_str().filter(|v| allowed(k, v)) {
                s.values.insert(k.clone(), v.to_string());
            }
        }
        s.read_places();
        s.file = Self::saved_at();
        s
    }

    fn read_places(&mut self) {
        let (all, _) = read("places.json");
        self.places = all
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| Some((p[0].as_str()?.to_string(), p[1].as_f64()?)))
            .collect();
    }

    fn saved_at() -> Option<std::time::SystemTime> {
        std::fs::metadata(folder().join("settings.json")).and_then(|m| m.modified()).ok()
    }

    /// Reads the file again if somebody else has written it.
    pub fn look_again(&mut self) -> bool {
        let new = Self::saved_at() != self.file;
        if new {
            let now = Settings::load();
            // Another program holds it at this moment: what is known stays.
            if now.locked {
                self.locked = true;
                return false;
            }
            *self = Settings { changed: self.changed + 1, ..now };
        }
        new
    }

    pub fn to_text(&self) -> String {
        let all: serde_json::Map<_, _> = self.values.iter().map(|(k, v)| (k.clone(), v.clone().into())).collect();
        serde_json::to_string_pretty(&all).unwrap_or_default()
    }

    /// Takes over a copy that was saved before. Nothing of it when it is something else.
    pub fn take_text(&mut self, text: &str) -> bool {
        let Ok(serde_json::Value::Object(all)) = serde_json::from_str(text) else { return false };
        let good: BTreeMap<String, String> = all
            .into_iter()
            .filter_map(|(k, v)| Some((k.clone(), v.as_str().filter(|v| allowed(&k, v))?.to_string())))
            .collect();
        if good.is_empty() && text.trim() != "{}" {
            return false;
        }
        let before = self.yes(crate::peek::SETTING);
        self.values = good;
        self.changed += 1;
        self.save();
        self.follow(before);
        true
    }

    pub fn text(&self, name: &str) -> &str {
        match self.values.get(name) {
            Some(v) => v,
            None => ALL.iter().find(|a| a.0 == name).map_or("", |a| a.1),
        }
    }

    pub fn yes(&self, name: &str) -> bool {
        self.text(name) == "yes"
    }

    pub fn number(&self, name: &str) -> f32 {
        self.text(name).parse().unwrap_or(0.0)
    }

    /// Something outside of the window belongs to this one, and has to follow it.
    fn follow(&self, before: bool) {
        let now = self.yes(crate::peek::SETTING);
        if now != before {
            crate::peek::set(now);
        }
    }

    pub fn set(&mut self, name: &str, value: &str) -> bool {
        if !allowed(name, value) {
            return false;
        }
        if self.text(name) != value {
            // Another window may have changed something else in the meantime.
            self.look_again();
            let before = self.yes(crate::peek::SETTING);
            self.values.insert(name.to_string(), value.to_string());
            self.changed += 1;
            self.save();
            self.follow(before);
        }
        true
    }

    fn save(&mut self) {
        // What can't be read must not be written over.
        if self.locked && !read("settings.json").1 {
            return;
        }
        self.locked = false;
        let _ = write("settings.json", &self.to_text());
        self.file = Self::saved_at();
    }

    pub fn reset(&mut self) {
        let before = self.yes(crate::peek::SETTING);
        self.values.retain(|k, _| is_quiet(k));
        self.changed += 1;
        self.save();
        self.follow(before);
    }

    pub fn place_of(&self, path: &Path) -> f64 {
        let p = path.to_string_lossy();
        self.places.iter().find(|x| x.0 == p).map_or(0.0, |x| x.1)
    }

    pub fn set_place(&mut self, path: &Path, at: f64) {
        let p = path.to_string_lossy().into_owned();
        // Another window may have added its own.
        self.read_places();
        let had = self.places.len();
        self.places.retain(|x| x.0 != p);
        if at > 0.0 {
            self.places.insert(0, (p, at));
            self.places.truncate(200);
        } else if had == self.places.len() {
            return;
        }
        let _ = write("places.json", &serde_json::to_string(&self.places).unwrap_or_default());
    }
}

pub fn allowed(name: &str, value: &str) -> bool {
    ALL.iter().any(|(n, _, v)| *n == name && (v.is_empty() || v.contains(&value)))
}
