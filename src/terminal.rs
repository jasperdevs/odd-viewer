//! `oddviewer` in the terminal: what the window knows about a file, for scripts.
//! Results go to the normal output and nothing else does. How it behaves is the same in every Odd app.

use crate::files::{self, Kind};
use crate::settings::{ALL, Settings};
use serde_json::{Value, json};
use std::io::Write;
use std::path::{Path, PathBuf};

struct Command {
    name: &'static str,
    takes: &'static str,
    does: &'static str,
    more: &'static str,
    options: &'static [(&'static str, &'static str)],
    examples: &'static [&'static str],
}

const JSON: (&str, &str) = ("--json", "one JSON object on each line");

const COMMANDS: &[Command] = &[
    Command {
        name: "open",
        takes: "[FILE...]",
        does: "Opens files in the window.",
        more: "With several files, the arrow keys go through these.",
        options: &[],
        examples: &["oddviewer open beach.jpg", "oddviewer open *.png"],
    },
    Command {
        name: "info",
        takes: "FILE...",
        does: "Says what a file is, how large, and how long.",
        more: "Fields: file, kind, bytes, width, height, seconds, pages, words, rows,\ncolumns, files. Only those that the kind of file has. A file that does not\nwork has error and message instead.",
        options: &[JSON],
        examples: &["oddviewer info talk.mp4", "oddviewer info *.jpg --json"],
    },
    Command {
        name: "text",
        takes: "FILE...",
        does: "Writes the text of PDFs, documents, and code.",
        more: "Pages, cells, and lines stay apart. Always UTF-8, whatever the file has.\nFields: file, text.",
        options: &[JSON],
        examples: &["oddviewer text paper.pdf", "oddviewer text report.docx > report.txt"],
    },
    Command {
        name: "list",
        takes: "ARCHIVE...",
        does: "Shows what is in a ZIP, 7z, RAR, or TAR.",
        more: "Fields: file, name, bytes, folder.",
        options: &[JSON],
        examples: &["oddviewer list photos.zip", "oddviewer list photos.zip --json"],
    },
    Command {
        name: "settings",
        takes: "[NAME [VALUE]]",
        does: "Shows all settings, shows one, or changes one.",
        more: "An open window takes the change over when you go back to it.",
        options: &[JSON],
        examples: &["oddviewer settings", "oddviewer settings theme dark"],
    },
    Command {
        name: "completions",
        takes: "SHELL",
        does: "Writes what a shell needs to finish your words.",
        more: "For powershell, bash, zsh, and fish.",
        options: &[],
        examples: &["oddviewer completions powershell >> $PROFILE"],
    },
    Command {
        name: "help",
        takes: "[COMMAND]",
        does: "Shows this, or all about one command.",
        more: "",
        options: &[],
        examples: &["oddviewer help info"],
    },
];

struct Wrong(String, Option<&'static str>);

fn say(s: &str) {
    // The next program in the pipe may have had enough. That is no mistake.
    let mut o = std::io::stdout().lock();
    if o.write_all(s.as_bytes()).and_then(|_| o.write_all(b"\n")).is_err() {
        std::process::exit(0);
    }
}

fn note(s: &str) {
    let _ = writeln!(std::io::stderr(), "oddviewer: {s}");
}

pub fn run() -> i32 {
    unsafe {
        use windows::Win32::System::Com::*;
        // A program with windows has no terminal of its own, so it joins the one it was called from.
        let _ = windows::Win32::System::Console::AttachConsole(u32::MAX);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let _ = windows::Win32::System::Console::SetConsoleOutputCP(65001);
    }
    let words: Vec<String> = std::env::args_os().skip(2).map(|a| a.to_string_lossy().into_owned()).collect();
    match go(&words) {
        Ok(code) => code,
        Err(Wrong(why, of)) => {
            note(&why);
            let of = of.map_or(String::new(), |c| format!(" {c}"));
            let _ = writeln!(std::io::stderr(), "See: oddviewer{of} --help");
            2
        }
    }
}

/// How many letters have to be changed to get from one word to the other.
fn apart(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, c) in a.chars().enumerate() {
        let mut before = row[0];
        row[0] = i + 1;
        for j in 0..b.len() {
            let now = (before + (c != b[j]) as usize).min(row[j] + 1).min(row[j + 1] + 1);
            before = row[j + 1];
            row[j + 1] = now;
        }
    }
    row[b.len()]
}

fn near<'a>(word: &str, all: impl Iterator<Item = &'a str>) -> String {
    let best = all.map(|a| (apart(word, a), a)).min();
    best.filter(|b| b.0 <= 2 && b.0 < word.len()).map_or(String::new(), |b| format!(" Did you mean {}?", b.1))
}

fn go(words: &[String]) -> Result<i32, Wrong> {
    let Some(first) = words.first() else {
        say(&help());
        return Ok(0);
    };
    if first == "--version" {
        say(&format!("oddviewer {}", env!("CARGO_PKG_VERSION")));
        return Ok(0);
    }
    if first == "--help" || first == "-h" {
        say(&help());
        return Ok(0);
    }
    let names = || COMMANDS.iter().map(|c| c.name);
    let Some(c) = COMMANDS.iter().find(|c| c.name == first) else {
        if first.starts_with('-') {
            return Err(Wrong(
                format!("There is no option {first}.{}", near(first, ["--help", "--version"].into_iter())),
                None,
            ));
        }
        // One main job may do without a verb.
        if Path::new(first).exists() || first.contains(['*', '\\', '/', '.']) {
            return open(&files_of(words)?);
        }
        return Err(Wrong(format!("There is no command {first}.{}", near(first, names())), None));
    };
    let (mut plain, mut json, mut only) = (vec![], false, false);
    for w in &words[1..] {
        match w.as_str() {
            _ if only => plain.push(w.clone()),
            "--" => only = true,
            "--help" | "-h" => {
                say(&help_of(c));
                return Ok(0);
            }
            "--json" if c.options.contains(&JSON) => json = true,
            w if w.starts_with('-') && w.len() > 1 => {
                let all = c.options.iter().map(|o| o.0).chain(["--help"]);
                return Err(Wrong(format!("There is no option {w}.{}", near(w, all)), Some(c.name)));
            }
            _ => plain.push(w.clone()),
        }
    }
    if plain.is_empty() && (c.takes.starts_with(|l: char| l.is_uppercase())) {
        let what = c.takes.trim_end_matches("...").to_lowercase();
        return Err(Wrong(format!("Which {what}?"), Some(c.name)));
    }
    match c.name {
        "open" => open(&files_of(&plain)?),
        "info" => Ok(each(&files_of(&plain)?, json, |p| {
            let v = info(p)?;
            let mut text = vec![p.display().to_string()];
            for (k, v) in v.as_object().into_iter().flatten().filter(|v| v.0 != "file") {
                text.push(format!("  {k:<9} {}", v.as_str().map_or_else(|| v.to_string(), |s| s.to_string())));
            }
            Ok((v, text.join("\n")))
        })),
        "text" => Ok(each(&files_of(&plain)?, json, |p| {
            let t = text(p)?;
            Ok((json!({ "file": p, "text": t }), t))
        })),
        "list" => {
            let mut code = 0;
            for p in files_of(&plain)? {
                let all = there(&p).and_then(|_| crate::archive::list(&p).map_err(|w| ("damaged", w)));
                match all {
                    Ok(all) => {
                        for e in all {
                            say(&if json {
                                json!({ "file": p, "name": e.name, "bytes": e.size, "folder": e.folder }).to_string()
                            } else {
                                e.name + if e.folder { "/" } else { "" }
                            });
                        }
                    }
                    Err(e) => code = trouble(&p, json, e),
                }
            }
            Ok(code)
        }
        "settings" => settings(&plain, json),
        "completions" => completions(&plain[0]),
        _ => match plain.first() {
            None => {
                say(&help());
                Ok(0)
            }
            Some(n) => match COMMANDS.iter().find(|c| c.name == n) {
                Some(c) => {
                    say(&help_of(c));
                    Ok(0)
                }
                None => Err(Wrong(format!("There is no command {n}.{}", near(n, names())), None)),
            },
        },
    }
}

type Trouble = (&'static str, String);

fn trouble(p: &Path, json: bool, (short, why): Trouble) -> i32 {
    if json {
        say(&json!({ "file": p, "error": short, "message": why }).to_string());
    } else {
        note(&format!("{}: {why}", p.display()));
    }
    1
}

/// One file that doesn't work never stops the others.
fn each(
    all: &[PathBuf],
    json: bool,
    f: impl Fn(&Path) -> Result<(Value, String), Trouble> + std::panic::RefUnwindSafe,
) -> i32 {
    std::panic::set_hook(Box::new(|_| {}));
    let mut code = 0;
    for p in all {
        let r = there(p).and_then(|_| {
            std::panic::catch_unwind(|| f(p))
                .unwrap_or_else(|_| Err(("damaged", crate::picture::decode::DAMAGED.into())))
        });
        match r {
            Ok((v, t)) => say(&if json { v.to_string() } else { t }),
            Err(e) => code = trouble(p, json, e),
        }
    }
    code
}

fn there(p: &Path) -> Result<(), Trouble> {
    match std::fs::metadata(p) {
        Ok(_) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(("not-found", "There is no such file.".into())),
        Err(e) => Err(("in-use", crate::picture::decode::why(&e))),
    }
}

fn fits(name: &[char], mask: &[char]) -> bool {
    match mask.first() {
        None => name.is_empty(),
        Some('*') => (0..=name.len()).any(|i| fits(&name[i..], &mask[1..])),
        Some('?') => !name.is_empty() && fits(&name[1..], &mask[1..]),
        Some(c) => name.first() == Some(c) && fits(&name[1..], &mask[1..]),
    }
}

/// `*` and `?` work, also where the terminal doesn't fill them in.
fn files_of(words: &[String]) -> Result<Vec<PathBuf>, Wrong> {
    let mut out = vec![];
    for w in words {
        let p = std::path::absolute(w).unwrap_or(w.into());
        let last = Path::new(w).file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        if !last.contains(['*', '?']) {
            out.push(p);
            continue;
        }
        let folder = Path::new(w).parent().filter(|f| !f.as_os_str().is_empty()).unwrap_or(Path::new("."));
        let mask: Vec<char> = last.chars().collect();
        let mut some: Vec<PathBuf> = std::fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| {
                e.path().is_file()
                    && fits(&e.file_name().to_string_lossy().to_lowercase().chars().collect::<Vec<_>>(), &mask)
            })
            .map(|e| std::path::absolute(e.path()).unwrap_or(e.path()))
            .collect();
        some.sort_by(|a, b| files::natural(a.as_os_str(), b.as_os_str()));
        if some.is_empty() {
            return Err(Wrong(format!("No file is like {w}."), None));
        }
        out.extend(some);
    }
    Ok(out)
}

fn open(all: &[PathBuf]) -> Result<i32, Wrong> {
    let mut good = vec![];
    let mut code = 0;
    for p in all {
        match there(p) {
            Ok(()) => good.push(p.clone()),
            Err(e) => code = trouble(p, false, e),
        }
    }
    if good.is_empty() && !all.is_empty() {
        return Ok(1);
    }
    let first = if good.is_empty() { None } else { Some("--") };
    if std::process::Command::new(std::env::current_exe().unwrap_or_default()).args(first).args(good).spawn().is_err() {
        note("OddViewer.exe is not where it should be. Get it again from GitHub.");
        return Ok(1);
    }
    Ok(code)
}

fn name_of(k: Kind) -> &'static str {
    match k {
        Kind::Picture => "picture",
        Kind::Video => "video",
        Kind::Audio => "sound",
        Kind::Pdf => "pdf",
        Kind::Document => "document",
        Kind::Table => "table",
        Kind::Archive => "archive",
        Kind::Font => "font",
        Kind::Model => "model",
        Kind::Text => "text",
        Kind::Folder => "folder",
        _ => "other",
    }
}

/// A page or a drawing with nothing to show is still text, in the window too.
fn is_only_text(p: &Path) -> bool {
    crate::more::better_as_text(p) && files::head(p, 4096).is_ok_and(|h| !h.contains(&0))
}

fn info(p: &Path) -> Result<Value, Trouble> {
    info_as(p, files::kind(p)).or_else(|e| if is_only_text(p) { info_as(p, Kind::Text) } else { Err(e) })
}

fn info_as(p: &Path, kind: Kind) -> Result<Value, Trouble> {
    let damaged = |w: String| ("damaged", w);
    let mut v = json!({ "file": p, "kind": name_of(kind) });
    if kind != Kind::Folder {
        v["bytes"] = std::fs::metadata(p).map_or(0, |m| m.len()).into();
    }
    match kind {
        Kind::Picture => {
            let data = std::fs::read(p).map_err(|e| ("in-use", crate::picture::decode::why(&e)))?;
            let (w, h) = match crate::picture::decode::size_of(&data) {
                Some(s) => s,
                None => {
                    use crate::picture::decode::Trouble as T;
                    match crate::picture::decode::file(p, &|| true) {
                        Ok(p) if p.turn.quarter % 2 == 1 => (p.h, p.w),
                        Ok(p) => (p.w, p.h),
                        // The video part knows some more kinds.
                        Err(T::Unknown) => crate::preview::about(p)
                            .map(|a| (a.0, a.1))
                            .ok_or_else(|| damaged(crate::picture::decode::DAMAGED.into()))?,
                        Err(T::File(w)) => return Err(damaged(w)),
                        Err(T::TooLarge) => return Err(damaged("The picture is too large to open.".into())),
                    }
                }
            };
            if w == 0 {
                return Err(damaged(crate::picture::decode::DAMAGED.into()));
            }
            (v["width"], v["height"]) = (w.into(), h.into());
        }
        Kind::Audio if crate::midi::is_midi(p) => {
            let s = crate::midi::seconds(p).map_err(damaged)?;
            v["seconds"] = ((s * 1000.0).round() / 1000.0).into();
        }
        Kind::Video | Kind::Audio => {
            let (w, h, s) = crate::preview::about(p).ok_or_else(|| damaged(crate::picture::decode::DAMAGED.into()))?;
            if kind == Kind::Video && w > 0 {
                (v["width"], v["height"]) = (w.into(), h.into());
            }
            v["seconds"] = ((s * 1000.0).round() / 1000.0).into();
        }
        Kind::Pdf => match crate::pdf::Pdf::open(p, None) {
            Ok(d) => v["pages"] = d.sizes.len().into(),
            Err(e) => return Err(locked(e)),
        },
        Kind::Document => v["words"] = text_as(p, kind)?.split_whitespace().count().into(),
        Kind::Table => {
            let t = crate::table::read(p).map_err(damaged)?;
            (v["rows"], v["columns"]) = (t[0].1.height().into(), t[0].1.width().into());
        }
        Kind::Archive => {
            v["files"] = crate::archive::list(p).map_err(damaged)?.iter().filter(|e| !e.folder).count().into()
        }
        _ => {}
    }
    Ok(v)
}

fn locked(t: crate::pdf::Trouble) -> Trouble {
    match t {
        crate::pdf::Trouble::Locked => ("locked", "It has a password.".into()),
        crate::pdf::Trouble::Other(w) => ("damaged", w),
    }
}

fn text(p: &Path) -> Result<String, Trouble> {
    text_as(p, files::kind(p)).or_else(|e| if is_only_text(p) { text_as(p, Kind::Text) } else { Err(e) })
}

fn text_as(p: &Path, kind: Kind) -> Result<String, Trouble> {
    let damaged = |w: String| ("damaged", w);
    match kind {
        Kind::Pdf => Ok(crate::pdf::all_text(p).map_err(locked)?.join("\n\n")),
        Kind::Document => Ok(crate::doc::to_text(&crate::doc::read(p).map_err(damaged)?)),
        Kind::Table => {
            let all = crate::table::read(p).map_err(damaged)?;
            let sheet =
                |s: &crate::table::Sheet| (0..s.height()).map(|i| s.row(i).join("\t")).collect::<Vec<_>>().join("\n");
            Ok(all.iter().map(|s| sheet(&s.1)).collect::<Vec<_>>().join("\n\n"))
        }
        Kind::Text => {
            let data = std::fs::read(p).map_err(|e| ("in-use", crate::picture::decode::why(&e)))?;
            Ok(String::from_utf8_lossy(&crate::views::text::read_text(data).0).into_owned())
        }
        // What is written in a photo or on a screen.
        Kind::Picture => {
            let damaged = || ("damaged", "This picture can't be read.".to_string());
            let pic = crate::picture::decode::file(p, &|| true).map_err(|_| damaged())?;
            let seen = crate::views::picture::turned(&pic.levels[0], pic.turn);
            crate::ocr::read(&seen).map_err(|w| ("no-text", w))
        }
        _ => Err(("no-text", "There is no text in this kind of file.".into())),
    }
}

fn settings(words: &[String], json: bool) -> Result<i32, Wrong> {
    // How the window was left is nothing to set.
    let all = || ALL.iter().filter(|a| !crate::settings::is_quiet(a.0));
    let mut s = Settings::load();
    let show = |n: &str, v: &str| {
        say(&if json { json!({ "name": n, "value": v }).to_string() } else { format!("{n:<14} {v}") })
    };
    let Some(name) = words.first() else {
        all().for_each(|a| show(a.0, s.text(a.0)));
        return Ok(0);
    };
    let Some(a) = all().find(|a| a.0 == name) else {
        return Err(Wrong(format!("There is no setting {name}.{}", near(name, all().map(|a| a.0))), Some("settings")));
    };
    let Some(value) = words.get(1) else {
        if json {
            show(a.0, s.text(a.0))
        } else {
            say(s.text(a.0))
        }
        return Ok(0);
    };
    let good =
        if a.0 == "volume" { value.parse::<u8>().is_ok_and(|v| v <= 100) } else { a.2.contains(&value.as_str()) };
    if !good || words.len() > 2 {
        let can = if a.0 == "volume" { "a number from 0 to 100".to_string() } else { a.2.join(", ") };
        return Err(Wrong(format!("{name} can be: {can}."), Some("settings")));
    }
    s.set(a.0, value);
    Ok(0)
}

fn completions(shell: &str) -> Result<i32, Wrong> {
    let names = COMMANDS.iter().map(|c| c.name).collect::<Vec<_>>().join(" ");
    let sets = ALL.iter().filter(|a| !crate::settings::is_quiet(a.0)).map(|a| a.0).collect::<Vec<_>>().join(" ");
    say(&match shell {
        "powershell" => format!(
            "Register-ArgumentCompleter -Native -CommandName oddviewer -ScriptBlock {{\n    param($word, $line, $at)\n    $all = \"$line\".Split(' ')\n    $list = if ($all[1] -eq 'settings') {{ '{sets}' }} elseif ($all.Count -le 2) {{ '{names}' }} else {{ '' }}\n    $list.Split(' ') | Where-Object {{ $_ -and $_ -like \"$word*\" }}\n}}"
        ),
        "bash" => format!(
            "_oddviewer() {{\n    local w=\"${{COMP_WORDS[COMP_CWORD]}}\"\n    if [ \"$COMP_CWORD\" = 1 ]; then COMPREPLY=($(compgen -W \"{names}\" -- \"$w\"))\n    elif [ \"${{COMP_WORDS[1]}}\" = settings ]; then COMPREPLY=($(compgen -W \"{sets}\" -- \"$w\"))\n    fi\n}}\ncomplete -o default -F _oddviewer oddviewer"
        ),
        "zsh" => format!(
            "#compdef oddviewer\n_oddviewer() {{\n    if (( CURRENT == 2 )); then compadd {names}; _files\n    elif [[ $words[2] == settings ]]; then compadd {sets}\n    else _files; fi\n}}\ncompdef _oddviewer oddviewer"
        ),
        "fish" => format!(
            "complete -c oddviewer -n __fish_use_subcommand -a '{names}'\ncomplete -c oddviewer -f -n '__fish_seen_subcommand_from settings' -a '{sets}'"
        ),
        s => {
            return Err(Wrong(
                format!("There are completions for powershell, bash, zsh, and fish, but not for {s}."),
                Some("completions"),
            ));
        }
    });
    Ok(0)
}

fn help() -> String {
    let mut s = "oddviewer opens files, and tells scripts what is in them.\n\n".to_string();
    for c in COMMANDS {
        s += &format!("  {:<25} {}\n", format!("{} {}", c.name, c.takes), c.does);
    }
    s += "\nOptions:\n  -h, --help                about a command, such as oddviewer info --help\n  --version                 which version this is\n\nExamples:\n";
    for e in ["oddviewer beach.jpg", "oddviewer info *.mp4", "oddviewer text paper.pdf > paper.txt"] {
        s += &format!("  {e}\n");
    }
    s.trim_end().to_string()
}

fn help_of(c: &Command) -> String {
    let mut s = format!("oddviewer {} {}\n\n{}\n", c.name, c.takes, c.does);
    if !c.more.is_empty() {
        s += &format!("{}\n", c.more);
    }
    if c.name == "settings" {
        s += "\nNames and what they can be:\n";
        for a in ALL.iter().filter(|a| !crate::settings::is_quiet(a.0)) {
            s += &format!("  {:<13} {}\n", a.0, if a.0 == "volume" { "0 to 100".into() } else { a.2.join(", ") });
        }
    }
    s += "\nOptions:\n";
    for (o, what) in c.options {
        s += &format!("  {o:<12} {what}\n");
    }
    s += "  -h, --help   this text\n\nExamples:\n";
    for e in c.examples {
        s += &format!("  {e}\n");
    }
    s.trim_end().to_string()
}

/// The page docs/FEATURES.md: what the window can do, and beside it the command that does the same.
#[cfg(test)]
fn features() -> String {
    let mut s = "# What OddViewer opens and does\n\nMade from the program itself. Change the source, not this page.\n"
        .to_string();
    s += "\n## Files\n\nIt looks into a file before it believes the name. A file it does not know is shown as text, or byte by byte.\n\n";
    s += "| Kind | Endings |\n|---|---|\n";
    for (k, all) in files::all_endings() {
        s += &format!("| {} | {} |\n", name_of(k), all.join(" "));
    }
    s += "\nOf programs (exe dll sys and others) and installers (msi) it says what they are and who made them, and of shortcuts (lnk) where they lead. It never starts or follows them.\n";
    s += "\n## What you can do, in the window and in the terminal\n\n| | Window | Terminal |\n|---|---|---|\n";
    for (what, window, command) in [
        ("Open files", "Ctrl+O, or drop them", "`oddviewer open FILE...`"),
        ("See size, length, pages", "I", "`oddviewer info FILE...`"),
        ("Take the text out", "Ctrl+A, Ctrl+C", "`oddviewer text FILE...`"),
        ("See what is in an archive", "Open it", "`oddviewer list ARCHIVE...`"),
        ("Change a setting", "Ctrl+,", "`oddviewer settings NAME VALUE`"),
    ] {
        s += &format!("| {what} | {window} | {command} |\n");
    }
    s + &crate::views::settings::as_page()
}

/// The page docs/COMMANDS.md.
#[cfg(test)]
fn page() -> String {
    let mut s =
        "# Commands\n\nMade from the program itself. Change `src/terminal.rs`, not this page.\n\n```\n".to_string();
    s += &help();
    s += "\n```\n";
    for c in COMMANDS {
        s += &format!("\n## {}\n\n```\n{}\n```\n", c.name, help_of(c));
    }
    s += "\n## How it ends\n\n| Code | |\n|---|---|\n| 0 | Done |\n| 1 | A file did not work |\n| 2 | The command is wrong. Nothing was done |\n";
    s += "\nWith `--json`, `error` is one of `not-found`, `in-use`, `damaged`, `locked`, `no-text`.\n";
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_of_commands_is_up_to_date() {
        let at = Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/COMMANDS.md");
        if std::env::var_os("UPDATE_COMMANDS").is_some() {
            std::fs::write(&at, page()).unwrap();
        }
        let is = std::fs::read_to_string(&at).unwrap_or_default().replace("\r\n", "\n");
        assert_eq!(is, page(), "run the tests once with UPDATE_COMMANDS=1");
    }

    #[test]
    fn the_page_of_features_is_up_to_date() {
        let at = Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/FEATURES.md");
        if std::env::var_os("UPDATE_COMMANDS").is_some() {
            std::fs::write(&at, features()).unwrap();
        }
        let is = std::fs::read_to_string(&at).unwrap_or_default().replace("\r\n", "\n");
        assert_eq!(is, features(), "run the tests once with UPDATE_COMMANDS=1");
    }

    #[test]
    fn help_fits_in_80_columns() {
        for l in COMMANDS.iter().map(help_of).chain([help()]).collect::<Vec<_>>().join("\n").lines() {
            assert!(l.chars().count() <= 80, "{l}");
        }
    }

    #[test]
    fn masks_and_mistakes() {
        let f = |a: &str, b: &str| fits(&a.chars().collect::<Vec<_>>(), &b.chars().collect::<Vec<_>>());
        assert!(f("a.jpg", "*.jpg") && f("a1.png", "a?.*") && !f("a.jpg", "*.png"));
        assert_eq!(near("--jsn", ["--json", "--help"].into_iter()), " Did you mean --json?");
        assert_eq!(near("xyz", ["open", "info"].into_iter()), "");
    }
}
