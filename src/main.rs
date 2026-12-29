//! OddViewer: opens pictures, videos, PDFs, code, and nearly every other file. One small window for all of them.
#![windows_subsystem = "windows"]

fn main() {
    if let Some(code) = odd_viewer::commands::run() {
        std::process::exit(code);
    }
}
