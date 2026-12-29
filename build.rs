fn main() {
    println!("cargo:rerun-if-changed=assets/oddviewer.ico");
    println!("cargo:rerun-if-changed=assets/app.manifest");
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/oddviewer.ico");
    res.set_manifest_file("assets/app.manifest");
    res.set("ProductName", "OddViewer");
    res.set("FileDescription", "OddViewer");
    res.set("LegalCopyright", "GPL-3.0, jasperdevs");
    res.compile().expect("the icon and the manifest go into the program");
}
