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
    // The icons of the files, in the order that src/register.rs counts on. scripts/icons.py makes them.
    println!("cargo:rerun-if-changed=assets/file-icons.res");
    let icons = std::path::absolute("assets/file-icons.res").expect("the icons are there");
    println!("cargo:rustc-link-arg-bin=OddViewer={}", icons.display());
    // Read from the drive when they are first used. Most of them are then read beside the thread that makes the window,
    // and what only waits for Space, or answers in the terminal, never reads them.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        for dll in [
            "d3d11",
            "d2d1",
            "dcomp",
            "dwrite",
            "dxgi",
            "d3dcompiler_47",
            "uiautomationcore",
            "propsys",
            "shlwapi",
            "shell32",
            "oleaut32",
            "ws2_32",
        ] {
            println!("cargo:rustc-link-arg-bin=OddViewer=/DELAYLOAD:{dll}.dll");
        }
        println!("cargo:rustc-link-arg-bin=OddViewer=delayimp.lib");
    }
}
