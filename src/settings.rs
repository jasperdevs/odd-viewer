//! What the person chose. A small file that can be read, written in one go so that it is never half there.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Name, start value, and what else it can be. An empty list means any text.
pub const ALL: &[(&str, &str, &[&str])] = &[
    ("theme", "system", &["system", "light", "dark"]),
    ("animations", "yes", &["yes", "no"]),
    ("bar", "rests", &["rests", "always"]),
    ("one-window", "no", &["yes", "no"]),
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
    ("subtitles", "yes", &["yes", "no"]),
    ("hardware", "yes", &["yes", "no"]),
    ("volume", "100", &[]),
    ("wrap", "yes", &["yes", "no"]),
    ("numbers", "yes", &["yes", "no"]),
    ("text-size", "14", &["12", "14", "16", "18", "20", "24"]),
    ("welcomed", "no", &["yes", "no"]),
    ("window", "", &[]),
];

#[derive(Default)]
pub struct Settings {
    values: BTreeMap<String, String>,
    places: Vec<(String, f64)>,
    pub changed: u64,
    file: Option<std::time::SystemTime>,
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

impl Settings {
    pub fn load() -> Settings {
        let read = |n: &str| -> serde_json::Value {
            std::fs::read_to_string(folder().join(n))
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default()
        };
        let mut s = Settings::default();
        for (k, v) in read("settings.json").as_object().into_iter().flatten() {
            if let Some(v) = v.as_str().filter(|v| allowed(k, v)) {
                s.values.insert(k.clone(), v.to_string());
            }
        }
        for p in read("places.json").as_array().into_iter().flatten() {
            if let (Some(k), Some(v)) = (p[0].as_str(), p[1].as_f64()) {
                s.places.push((k.to_string(), v));
            }
        }
        s.file = Self::saved_at();
        s
    }

    fn saved_at() -> Option<std::time::SystemTime> {
        std::fs::metadata(folder().join("settings.json")).and_then(|m| m.modified()).ok()
    }

    /// Reads the file again if somebody else has written it.
    pub fn look_again(&mut self) -> bool {
        let new = Self::saved_at() != self.file;
        if new {
            let changed = self.changed + 1;
            *self = Settings { changed, ..Settings::load() };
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
        self.values = good;
        self.changed += 1;
        self.save();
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

    pub fn set(&mut self, name: &str, value: &str) -> bool {
        if !allowed(name, value) {
            return false;
        }
        if self.text(name) != value {
            // Another window may have changed something else in the meantime.
            self.look_again();
            self.values.insert(name.to_string(), value.to_string());
            self.changed += 1;
            self.save();
        }
        true
    }

    fn save(&mut self) {
        let _ = write("settings.json", &self.to_text());
        self.file = Self::saved_at();
    }

    pub fn reset(&mut self) {
        self.values.retain(|k, _| k == "welcomed" || k == "window");
        self.changed += 1;
        self.save();
    }

    pub fn place_of(&self, path: &Path) -> f64 {
        let p = path.to_string_lossy();
        self.places.iter().find(|x| x.0 == p).map_or(0.0, |x| x.1)
    }

    pub fn set_place(&mut self, path: &Path, at: f64) {
        let p = path.to_string_lossy().into_owned();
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
