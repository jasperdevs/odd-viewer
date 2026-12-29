//! `oddviewer` in the terminal. It lies in `command`, because Windows takes OddViewer.exe for the same name.

fn main() {
    std::process::exit(odd_viewer::terminal::run());
}
