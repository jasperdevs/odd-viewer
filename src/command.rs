//! `oddviewer` in the terminal. It lies in `command`, because Windows takes OddViewer.exe for the same name.
//! All it does is start OddViewer.exe, which knows how to answer in the terminal.

fn main() {
    let own = std::env::current_exe().unwrap_or_default();
    let above = own.parent().and_then(|p| p.parent()).map(|p| p.join("OddViewer.exe"));
    let app = above.filter(|p| p.is_file()).unwrap_or(own.with_file_name("OddViewer.exe"));
    match std::process::Command::new(app).arg("--terminal").args(std::env::args_os().skip(1)).status() {
        Ok(s) => std::process::exit(s.code().unwrap_or(1)),
        Err(_) => {
            eprintln!("oddviewer: OddViewer.exe is not where it should be. Get it again from GitHub.");
            std::process::exit(1);
        }
    }
}
