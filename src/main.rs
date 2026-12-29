//! OddViewer: opens pictures, videos, PDFs, code, and nearly every other file. One small window for all of them.
#![windows_subsystem = "windows"]

mod app;
mod archive;
mod commands;
mod doc;
mod files;
mod gfx;
mod highlight;
mod model;
mod mpv;
mod pdf;
mod picture;
mod preview;
mod register;
mod settings;
mod table;
mod testing;
mod theme;
mod ui;
mod view;
mod views;
mod window;

fn main() {
    if let Some(code) = commands::run() {
        std::process::exit(code);
    }
}
