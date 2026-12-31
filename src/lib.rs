//! Everything of OddViewer. The window and the command in the terminal are two small programs around it.

mod app;
mod archive;
mod captions;
pub mod commands;
mod deeds;
mod doc;
mod edit;
mod files;
mod gfx;
mod highlight;
mod lyrics;
mod midi;
mod model;
mod more;
mod mpv;
mod ocr;
mod pdf;
mod peek;
mod picture;
mod preview;
mod register;
mod settings;
mod shrink;
mod table;
mod tabs;
pub mod tags;
pub mod terminal;
mod testing;
mod theme;
mod ui;
mod unpack;
mod update;
mod view;
mod views;
mod window;

/// Files that want to do harm: small ones that ask for endless memory or time, and names that lead into the network.
#[cfg(test)]
mod hostile {
    use crate::{doc, files, model, picture::decode, table};
    use std::path::{Path, PathBuf};
    use std::time::Instant;

    fn file(name: &str, data: &[u8]) -> PathBuf {
        let d = std::env::temp_dir().join(format!("oddviewer-tests-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join(name), data).unwrap();
        d.join(name)
    }

    fn picture(name: &str, data: &[u8]) -> bool {
        decode::file(&file(name, data), &|| true).is_ok()
    }

    #[test]
    fn names_that_lead_away() {
        let f = Path::new("C:/a");
        for n in ["//server/x.png", "\\\\server\\x.png", "%2F%2Fserver/x", "C:/x", "https://a.b/c", "/x", "data:x", ""]
        {
            assert!(files::named_in(f, n, true).is_none(), "{n}");
        }
        assert!(files::named_in(f, "../b/x.png", true).is_some() && files::named_in(f, "../x", false).is_none());
    }

    #[test]
    fn tiny_pictures_that_say_they_are_huge() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        png.extend([0, 4, 0x93, 0xe0, 0, 4, 0x93, 0xe0, 8, 6, 0, 0, 0]);
        png.extend(crc(&png[12..29]).to_be_bytes());
        png.extend(b"\0\0\0\0IDAT\x35\xaf\x06\x1e\0\0\0\0IEND\xae\x42\x60\x82");
        assert!(!picture("huge.png", &png));
        let mut psd = b"8BPS\0\x01\0\0\0\0\0\0\0\x03".to_vec();
        psd.extend([0, 0, 0x75, 0x30, 0, 0, 0x75, 0x30, 0, 8, 0, 3]);
        psd.extend([0; 14]);
        assert!(!picture("huge.psd", &psd));
        // A drawing can be as large as it likes. It is only drawn as large as a screen.
        let svg = b"<svg xmlns='http://www.w3.org/2000/svg' width='300000' height='300000'><path d='M0 0h9v9z'/></svg>";
        assert!(picture("huge.svg", svg));
    }

    fn crc(d: &[u8]) -> u32 {
        !d.iter().fold(!0u32, |c, b| (0..8).fold(c ^ *b as u32, |c, _| (c >> 1) ^ (0xedb88320 * (c & 1))))
    }

    #[test]
    fn models_that_never_end() {
        let from = Instant::now();
        let ply = b"ply\nformat ascii 1.0\nelement vertex 999999999999\nend_header\n";
        assert!(model::read(&file("endless.ply", ply)).is_err());
        let nodes: Vec<String> = (0..60).map(|i| format!("{{\"children\":[{0},{0}]}}", i + 1)).collect();
        let gltf = format!("{{\"scenes\":[{{\"nodes\":[0]}}],\"nodes\":[{},{{}}]}}", nodes.join(","));
        assert!(model::read(&file("tree.gltf", gltf.as_bytes())).is_err());
        assert!(from.elapsed().as_secs() < 60);
    }

    #[test]
    fn a_table_with_one_formula_far_away() {
        use std::io::Write;
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
        let mut add = |n: &str, t: &str| {
            z.start_file(n, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(t.as_bytes()).unwrap();
        };
        add("[Content_Types].xml", "<Types xmlns='http://schemas.openxmlformats.org/package/2006/content-types'/>");
        let r = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
        let m = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
        add(
            "_rels/.rels",
            &format!(
                "<Relationships xmlns='http://schemas.openxmlformats.org/package/2006/relationships'><Relationship Id='r1' Type='{r}/officeDocument' Target='xl/workbook.xml'/></Relationships>"
            ),
        );
        add(
            "xl/workbook.xml",
            &format!(
                "<workbook xmlns='{m}' xmlns:r='{r}'><sheets><sheet name='a' sheetId='1' r:id='r1'/></sheets></workbook>"
            ),
        );
        add(
            "xl/_rels/workbook.xml.rels",
            &format!(
                "<Relationships xmlns='http://schemas.openxmlformats.org/package/2006/relationships'><Relationship Id='r1' Type='{r}/worksheet' Target='worksheets/sheet1.xml'/></Relationships>"
            ),
        );
        add(
            "xl/worksheets/sheet1.xml",
            &format!(
                "<worksheet xmlns='{m}'><sheetData><row r='1'><c r='A1'><v>1</v></c></row><row r='1048576'><c r='XFD1048576'><f>A1</f></c></row></sheetData></worksheet>"
            ),
        );
        let d = z.finish().unwrap().into_inner();
        let t = table::read(&file("far.xlsx", &d)).unwrap();
        assert_eq!(t[0].1.row(0)[0], "1");
    }

    #[test]
    fn deep_documents() {
        let from = Instant::now();
        let deep = format!("{}x{}", "<div>".repeat(100_000), "</div>".repeat(100_000));
        assert!(doc::read(&file("deep.md", deep.as_bytes())).is_ok());
        assert!(from.elapsed().as_secs() < 20);
    }
}
