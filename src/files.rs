//! What a file is, what lies beside it, and what Windows can do with it.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Kind {
    Picture,
    Video,
    Audio,
    Pdf,
    Text,
    Document,
    Table,
    Archive,
    Folder,
    Font,
    Model,
    Other,
}

const PICTURES: &str = "jpg jpeg jpe jfif jif png apng gif webp bmp dib ico cur tif tiff tga dds pnm pbm pgm ppm pam qoi exr hdr ff \
    farbfeld svg svgz jxl avif avifs heic heif hif jp2 j2k jpf jpx jpm j2c jpc psd psb jxr wdp hdp kra ora pcx sgi rgb bw xbm xpm xwd dpx cin jls pgx ras sun wbmp fits fit \
    cr2 cr3 crw nef nrw arw srf sr2 dng raf orf rw2 pef srw x3f erf mrw mef mos iiq 3fr fff rwl kdc dcr gpr raw \
    ani icns emf wmf emz wmz eps epsf epsi ps dxf dwg sketch fig xd blend blend1 afphoto afdesign afpub af procreate cdr clip skp indd \
    pages key numbers odg otg xmind mscz ggb";
const VIDEOS: &str = "mp4 m4v mov mkv webm avi wmv asf flv f4v mpg mpeg m2v mpe m1v ts m2ts mts mt2s vob ogv ogm 3gp 3g2 rm rmvb divx xvid \
    mxf dv y4m ivf nut wtv amv m4s h264 h265 264 265 hevc obu bik mjpeg mjpg";
const AUDIOS: &str = "mp3 m4a m4b aac flac wav wave ogg oga opus wma aif aiff aifc alac ape wv mka ac3 eac3 dts amr au snd caf mp2 mpc tta \
    spx tak dsf dff ra mod xm it s3m w64 thd mid midi kar rmi";
const DOCUMENTS: &str = "md markdown mdown mkd mdx docx docm dotx dotm odt ott fodt epub pptx pptm ppsx ppsm potx potm \
    odp otp fodp rtf ipynb eml emlx mbox msg oft doc dot ppt pps pot fb2 fbz mobi azw azw3 prc html htm xhtml shtml xht mht mhtml \
    vcf vcard ics ical ifb vcs torrent url webloc website";
const TABLES: &str = "csv tsv xlsx xlsm xlsb xls ods xltx xltm xlam xlt xla ots fods db sqlite sqlite3 db3 parquet";
const ARCHIVES: &str = "zip 7z rar tar gz tgz bz2 tbz tbz2 xz txz zst tzst lz lzma cab iso cbz cbr cb7 cbt jar apk xpi nupkg whl vsix \
    appx msix msixbundle appxbundle xapk ipa crx deb rpm cpio lha lzh ar war ear aar pak3";
const FONTS: &str = "ttf otf ttc otc woff woff2";
const MODELS: &str = "stl obj ply glb gltf 3mf";
/// Ends with these are text, whatever is in them. Everything else that looks like text is shown as text too.
const TEXTS: &str = "txt log ini cfg conf json jsonc json5 xml yml yaml toml rs c h cpp cc cxx hpp hh cs js mjs cjs ts tsx jsx py pyw \
    java kt kts go rb php swift lua luau sh bash zsh fish ps1 psm1 psd1 bat cmd css scss sass less sql r jl dart scala clj ex exs erl hs ml fs \
    vb pas asm s zig nim v vue svelte astro tex bib srt vtt ass ssa sub lrc nfo diff patch gradle cmake make mk dockerfile gitignore \
    gitattributes editorconfig env properties reg inf desktop plist graphql proto tf hcl glsl hlsl wgsl vert frag shader gd rst adoc org";
/// These are text too, if that is what is in them. Some programs use the same endings for something else.
const SOURCES: &str = "csproj vbproj fsproj vcxproj sqlproj shproj sln slnx props targets nuspec resx xaml axaml cshtml razor vbhtml \
    config manifest user filters rc def idl inl ipp tpp cppm ixx cu cuh ino pde m mm pch metal hlsli fx cginc usf \
    comp geom tesc tese rgen rchit vhdl sv svh cob cbl cpy ada adb ads f f77 f90 f95 f03 f08 for pro lisp lsp cl \
    el scm ss rkt nix prisma sol vy move cairo ejs hbs handlebars mustache twig liquid pug jade haml slim erb \
    jinja j2 njk ftl vm tmpl tpl styl stylus pcss postcss po ndjson jsonl geojson topojson har webmanifest map gpx \
    kml tcx srtx sbv smi vbs vbe wsf hta ahk au3 nsi nsh iss lsl jsh groovy gvy kql cypher cql psql pgsql plsql \
    ddl dml prql cr hx d di mli re rei elm purs idr lean agda coq thy fst fsx fsi raku p6 pl pm pod t tcl tk \
    expect awk sed fishrc bashrc zshrc profile bash_profile vim vimrc nvim ksh csh nu elv xonsh bzl bazel star \
    bara gn gni ninja meson cmakelists mak am ac in m4 pc spec ebuild pkgbuild rake gemspec podfile cabal opam sbt \
    lock sum work npmrc yarnrc nvmrc babelrc eslintrc prettierrc stylelintrc dockerignore npmignore eslintignore \
    helmignore containerfile vagrantfile procfile justfile just jenkinsfile tfvars tfstate bicep nomad pkr rego \
    cue dhall jsonnet libsonnet ron kdl hjson cson edn ion avsc thrift capnp fbs asn asn1 wsdl xsd xsl xslt dtd \
    rng rnc opml rss atom rdf ttl nt n3 owl sparql rq strings stringsdict xliff xlf tmx resw arb pbxproj xcconfig \
    storyboard xib entitlements modulemap gypi gyp wat wast ll s79 asm51 nasm inc lst sym lds icf svd dtsi overlay \
    kicad_pcb kicad_sch kicad_mod net cir sp spice gcode gco nc tap cnc ngc scad jscad mtl pov usda shader_test \
    compute cg cgfx fxh gdshader tres tscn godot import unity prefab meta asset mat anim uxml uss asmdef csx linq \
    dax ps1xml psc1 pssc cdxml clixml rdl rdlc dtsx dsn textile wiki mediawiki creole asciidoc rmd qmd typ sty cls \
    dtx ltx bbl bst aux toc rnw mom troff nroff pdb cif mol sdf xyz fasta fa fna faa fastq fq gff gff3 gtf bed sam \
    nwk newick phy aln pem crt cer csr pub asc service socket timer mount slice network netdev htaccess htpasswd \
    nginx cnf tnsnames sysctl rules fstab crontab pls m3u m3u8 xspf asx wpl zpl ffmetadata edl fcpxml otio ttml \
    dfxp scc cap lrcx out err trace diag readme license copying authors changelog todo notes vmx vmxf vbox ovf qrc \
    ui pri qml qss dpr dpk dfm lfm lpr lpi pp bas vbg vbp bi gml yy yyp squirrel as mxml jsfl es6 es flow coffee \
    litcoffee ls civet imba cts marko riot mjml jsp jspx jspf tag asp aspx ascx asmx ashx master skin php3 php4 \
    php5 phtml phps cfm cfml cfc slang osl rsl sl vfl psh vsh fsh glslv glslf vhd";

pub fn ends_with(path: &Path) -> String {
    path.extension().unwrap_or_default().to_string_lossy().to_lowercase()
}

pub fn in_list(list: &str, ext: &str) -> bool {
    !ext.is_empty() && list.split_ascii_whitespace().any(|e| e == ext)
}

pub fn kind_by_name(path: &Path) -> Option<Kind> {
    // Asked for each file of a folder.
    static ALL: std::sync::OnceLock<std::collections::HashMap<&str, Kind>> = std::sync::OnceLock::new();
    let all = ALL.get_or_init(|| {
        // The first one that has it counts: .ts is a video before it is anything else.
        let each = all_endings().into_iter().rev().flat_map(|(k, all)| all.into_iter().map(move |e| (e, k)));
        each.chain([("ai", Kind::Pdf)]).collect()
    });
    all.get(ends_with(path).as_str()).copied()
}

/// Every ending the app offers to open, by group. For the settings of Windows.
pub fn all_endings() -> Vec<(Kind, Vec<&'static str>)> {
    let list = |s: &'static str| s.split_ascii_whitespace().collect::<Vec<_>>();
    vec![
        (Kind::Picture, list(PICTURES)),
        (Kind::Video, list(VIDEOS)),
        (Kind::Audio, list(AUDIOS)),
        (Kind::Pdf, vec!["pdf"]),
        (Kind::Document, list(DOCUMENTS)),
        (Kind::Table, list(TABLES)),
        (Kind::Archive, list(ARCHIVES)),
        (Kind::Font, list(FONTS)),
        (Kind::Model, list(MODELS)),
        (Kind::Text, [list(TEXTS), list(SOURCES)].concat()),
    ]
}

/// The first bytes say what it is when the name does not, or lies.
pub fn kind_by_content(head: &[u8]) -> Kind {
    let has = |at: usize, what: &[u8]| head.get(at..at + what.len()) == Some(what);
    if has(0, b"\xff\xd8\xff")
        || has(0, b"\x89PNG")
        || has(0, b"GIF8")
        || (has(0, b"RIFF") && has(8, b"WEBP"))
        || (has(0, b"BM") && head.len() > 30 && head[14] < 128 && head[15] == 0)
        || has(0, b"II*\0")
        || has(0, b"MM\0*")
        || has(0, b"8BPS")
        || has(0, b"qoif")
        || has(0, b"\xff\x0a")
        || has(4, b"JXL ")
        || has(0, b"DDS ")
        || has(0, b"\0\0\x01\0")
        || has(0, b"v/1\x01")
        || has(0, b"#?RADIANCE")
    {
        return Kind::Picture;
    }
    if has(4, b"ftyp") {
        return match head.get(8..12) {
            Some(b"heic" | b"heix" | b"mif1" | b"msf1" | b"avif" | b"avis" | b"crx ") => Kind::Picture,
            Some(b"M4A " | b"M4B ") => Kind::Audio,
            _ => Kind::Video,
        };
    }
    if has(0, b"\x1aE\xdf\xa3")
        || (has(0, b"RIFF") && has(8, b"AVI "))
        || has(0, b"FLV\x01")
        || has(0, b"\x30\x26\xb2\x75")
        || has(0, b"\0\0\x01\xba")
        || has(0, b"\0\0\x01\xb3")
        || (has(0, b"G") && has(188, b"G"))
    {
        return Kind::Video;
    }
    if has(0, b"ID3")
        || has(0, b"fLaC")
        || has(0, b"OggS")
        || (has(0, b"RIFF") && has(8, b"WAVE"))
        || crate::midi::starts_like_one(head)
    {
        return Kind::Audio;
    }
    if head[..head.len().min(1024)].windows(5).any(|w| w == b"%PDF-") {
        return Kind::Pdf;
    }
    if has(0, b"PK\x03\x04")
        || has(0, b"7z\xbc\xaf\x27\x1c")
        || has(0, b"Rar!")
        || has(0, b"\x1f\x8b")
        || has(0, b"\xfd7zXZ")
        || has(0, b"\x28\xb5\x2f\xfd")
        || has(257, b"ustar")
        || has(0, b"MSCF")
        || has(0, b"BZh")
    {
        return Kind::Archive;
    }
    if has(0, b"OTTO") || has(0, b"wOFF") || has(0, b"wOF2") || has(0, b"ttcf") || has(0, b"\0\x01\0\0\0") {
        return Kind::Font;
    }
    if has(0, b"glTF") {
        return Kind::Model;
    }
    if let Some(k) = crate::more::kind_by_content(head) {
        return k;
    }
    if looks_like_text(head) { Kind::Text } else { Kind::Other }
}

/// A page or a table that is made from text, which can be changed. In some the text is only for programs.
pub fn can_write(path: &Path) -> bool {
    use std::io::Read;
    if matches!(ends_with(path).as_str(), "pdf" | "rtf" | "ps" | "eps" | "ai") {
        return false;
    }
    let mut head = vec![];
    std::fs::File::open(path).and_then(|f| f.take(4096).read_to_end(&mut head)).is_ok() && looks_like_text(&head)
}

pub fn looks_like_text(head: &[u8]) -> bool {
    if head.starts_with(b"\xff\xfe") || head.starts_with(b"\xfe\xff") || head.starts_with(b"\xef\xbb\xbf") {
        return true;
    }
    let odd = head.iter().filter(|b| **b < 9 || (**b > 13 && **b < 32 && **b != 27)).count();
    odd == 0 || (!head.contains(&0) && odd * 100 < head.len())
}

pub fn kind(path: &Path) -> Kind {
    if path.is_dir() {
        return Kind::Folder;
    }
    // These endings mean two things.
    let ext = ends_with(path);
    let either = in_list(crate::more::EITHER, &ext) || in_list(SOURCES, &ext);
    if let Some(k) = kind_by_name(path).filter(|_| {
        !either && !matches!(ext.as_str(), "ts" | "mts" | "mod" | "ai" | "obj" | "raw" | "it" | "sub" | "pak3")
    }) {
        return k;
    }
    match head(path, 4096) {
        Ok(h) => match crate::more::kind_of(&ext, &h).unwrap_or_else(|| kind_by_content(&h)) {
            Kind::Other if !either => kind_by_name(path).unwrap_or(Kind::Other),
            Kind::Text if ext == "obj" => Kind::Model,
            k => k,
        },
        Err(_) => kind_by_name(path).unwrap_or(Kind::Other),
    }
}

/// A file that a document or a model names. Never from the network or another drive: reading such a name would tell a
/// server who you are. `up` allows the folders above.
pub fn named_in(folder: &Path, name: &str, up: bool) -> Option<PathBuf> {
    let name = crate::doc::web::unpercent(name).replace('\\', "/");
    let bad = name.starts_with('/') || name.contains([':', '\0']) || (!up && name.split('/').any(|p| p == ".."));
    (!bad && !name.is_empty()).then(|| folder.join(name.trim_start_matches("./")))
}

pub fn head(path: &Path, n: usize) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let mut out = Vec::with_capacity(n);
    std::fs::File::open(path)?.take(n as u64).read_to_end(&mut out)?;
    Ok(out)
}

/// Files that belong together when you press the arrow keys: what you look at and listen to, or what you read.
pub fn same_group(a: Kind, b: Kind) -> bool {
    let media = |k| matches!(k, Kind::Picture | Kind::Video | Kind::Audio);
    media(a) == media(b)
}

pub fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}

pub fn natural(a: &OsStr, b: &OsStr) -> std::cmp::Ordering {
    let (a, b) = (wide(a), wide(b));
    unsafe { StrCmpLogicalW(PCWSTR(a.as_ptr()), PCWSTR(b.as_ptr())) }.cmp(&0)
}

/// What lies beside a file, in the order of names as Explorer has it.
/// With `all` of every kind, otherwise those that are looked at together.
pub fn beside(path: &Path, kind: Kind, all_kinds: bool) -> Vec<PathBuf> {
    let Some(folder) = path.parent() else { return vec![] };
    let Ok(all) = std::fs::read_dir(if folder.as_os_str().is_empty() { Path::new(".") } else { folder }) else {
        return vec![];
    };
    let mut names: Vec<_> = all
        .flatten()
        .filter(|e| {
            use std::os::windows::fs::MetadataExt;
            let hidden = e.metadata().is_ok_and(|m| m.is_dir() || m.file_attributes() & 6 != 0);
            let name = e.file_name();
            name == path.file_name().unwrap_or_default()
                || (!hidden && (all_kinds || kind_by_name(Path::new(&name)).is_some_and(|k| same_group(k, kind))))
        })
        .map(|e| e.file_name())
        .collect();
    names.sort_by(|a, b| natural(a, b));
    names.into_iter().map(|n| folder.join(n)).collect()
}

/// The order of the Explorer window that shows this file: by date, by size, or the result of a search.
pub fn explorer_order(path: &Path, kind: Kind, all_kinds: bool) -> Option<Vec<PathBuf>> {
    unsafe {
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok()?;
        let name = path.file_name()?;
        for i in 0..windows.Count().ok()? {
            let found = (|| -> Option<Vec<PathBuf>> {
                let one = windows.Item(&windows::Win32::System::Variant::VARIANT::from(i)).ok()?;
                let provider: IServiceProvider = one.cast().ok()?;
                let browser: IShellBrowser = provider.QueryService(&SID_STopLevelBrowser).ok()?;
                let view: IFolderView = browser.QueryActiveShellView().ok()?.cast().ok()?;
                let items: IShellItemArray = view.Items(SVGIO_ALLVIEW | SVGIO_FLAG_VIEWORDER).ok()?;
                let count = items.GetCount().ok()?;
                if count > 20_000 {
                    return None;
                }
                let each = items.EnumItems().ok()?;
                let mut out = Vec::new();
                let mut here = false;
                let mut batch: [Option<IShellItem>; 64] = [const { None }; 64];
                loop {
                    let mut got = 0;
                    let _ = each.Next(&mut batch, Some(&mut got));
                    if got == 0 {
                        break;
                    }
                    for item in batch.iter_mut().take(got as usize).filter_map(|i| i.take()) {
                        let Ok(text) = item.GetDisplayName(SIGDN_FILESYSPATH) else { continue };
                        let p = PathBuf::from(text.to_hstring().to_os_string());
                        CoTaskMemFree(Some(text.0 as *const _));
                        if p.file_name() == Some(name) && p == path {
                            here = true;
                            out.push(p);
                        } else if all_kinds && p.is_file() || kind_by_name(&p).is_some_and(|k| same_group(k, kind)) {
                            out.push(p);
                        }
                    }
                }
                here.then_some(out)
            })();
            if found.is_some() {
                return found;
            }
        }
        None
    }
}

pub fn size_words(bytes: u64) -> String {
    let b = bytes as f64;
    match bytes {
        0..1000 => format!("{bytes} bytes"),
        1000..1_000_000 => format!("{:.0} KB", b / 1e3),
        1_000_000..1_000_000_000 => format!("{:.1} MB", b / 1e6),
        _ => format!("{:.2} GB", b / 1e9),
    }
}

pub fn number_words(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub fn time_words(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// MKV and WebM are boxes in boxes: a name, a length, and what is inside. Windows does not know all of them.
fn matroska_size(b: &[u8]) -> Option<(f32, f32)> {
    // The first bit that is set says how many bytes a number has.
    fn number(b: &[u8], at: &mut usize, keep: bool) -> Option<u64> {
        let first = *b.get(*at)?;
        let n = first.leading_zeros() as usize + 1;
        let rest = b.get(*at + 1..*at + n).filter(|_| n <= 8)?;
        let start = if keep { first as u64 } else { first as u64 & ((1u64 << (8 - n)) - 1) };
        *at += n;
        Some(rest.iter().fold(start, |v, c| v << 8 | *c as u64))
    }
    fn walk(b: &[u8], deep: u8, found: &mut [u64; 4]) {
        let mut at = 0;
        while let (Some(name), Some(long)) = (number(b, &mut at, true), number(b, &mut at, false)) {
            // A box may go on past what was read, or not say where it ends.
            let end = at.saturating_add(long.min(b.len() as u64) as usize).min(b.len());
            let inside = &b[at..end];
            let which = match name {
                0x1853_8067 | 0x1654_ae6b | 0xae | 0xe0 if deep < 4 => {
                    walk(inside, deep + 1, found);
                    None
                }
                0xb0 => Some(0),
                0xba => Some(1),
                0x54b0 => Some(2),
                0x54ba => Some(3),
                _ => None,
            };
            if let Some(i) = which.filter(|i| found[*i] == 0) {
                found[i] = inside.iter().take(8).fold(0, |v, c| v << 8 | *c as u64);
            }
            if found[1] > 0 && name == 0xe0 {
                return;
            }
            at = end;
        }
    }
    let mut f = [0; 4];
    walk(b, 0, &mut f);
    // The second pair is the shape it is shown in, if that is another one.
    let (w, h) = if f[2] > 0 && f[3] > 0 { (f[2], f[3]) } else { (f[0], f[1]) };
    (w > 0 && h > 0 && w < 100_000 && h < 100_000).then_some((w as f32, h as f32))
}

/// How large a video is when it is shown. Windows reads that from the file long before a player has started.
pub fn video_size(path: &Path) -> Option<(f32, f32)> {
    if matches!(ends_with(path).as_str(), "mkv" | "webm") {
        return matroska_size(&head(path, 1 << 18).ok()?);
    }
    use windows::Win32::Foundation::PROPERTYKEY;
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::Shell::PropertiesSystem::*;
    let key = |pid| PROPERTYKEY { fmtid: GUID::from_u128(0x64440491_4c8b_11d1_8b70_080036b11a03), pid };
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let s: IPropertyStore =
            SHGetPropertyStoreFromParsingName(&HSTRING::from(path.as_os_str()), None, GPS_DEFAULT).ok()?;
        let number = |pid| s.GetValue(&key(pid)).ok().and_then(|v| u32::try_from(&v).ok());
        let (w, h) = (number(3)? as f32, number(4)? as f32);
        let turned = number(42).unwrap_or(0) % 180 == 90;
        (w > 0.0 && h > 0.0).then_some(if turned { (h, w) } else { (w, h) })
    }
}

/// In the way the person set it up in Windows.
pub fn date_words(t: std::time::SystemTime) -> String {
    use windows::Win32::Globalization::*;
    use windows::Win32::System::Time::*;
    let since =
        t.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() / 100) as u64 + 116_444_736_000_000_000;
    let ft = FILETIME { dwLowDateTime: since as u32, dwHighDateTime: (since >> 32) as u32 };
    unsafe {
        let (mut utc, mut st) = (SYSTEMTIME::default(), SYSTEMTIME::default());
        let _ = FileTimeToSystemTime(&ft, &mut utc);
        let _ = SystemTimeToTzSpecificLocalTime(None, &utc, &mut st);
        let (mut d, mut c) = ([0u16; 80], [0u16; 80]);
        let a = GetDateFormatEx(PCWSTR::null(), DATE_SHORTDATE, Some(&st), None, Some(&mut d), None);
        let b = GetTimeFormatEx(PCWSTR::null(), TIME_NOSECONDS, Some(&st), None, Some(&mut c));
        let cut = |s: &[u16], n: i32| String::from_utf16_lossy(&s[..(n.max(1) - 1) as usize]);
        format!("{} {}", cut(&d, a), cut(&c, b))
    }
}

// ------------------------------------------------------------ clipboard

unsafe fn put(format: u32, bytes: &[u8]) -> Result<()> {
    unsafe {
        let mem = GlobalAlloc(GMEM_MOVEABLE, bytes.len())?;
        let to = GlobalLock(mem) as *mut u8;
        if to.is_null() {
            return Err(Error::from_thread());
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), to, bytes.len());
        let _ = GlobalUnlock(mem);
        SetClipboardData(format, Some(HANDLE(mem.0)))?;
        Ok(())
    }
}

fn with_clipboard<T>(what: impl FnOnce() -> Result<T>) -> Result<T> {
    unsafe {
        // Another program can hold it for a moment.
        let mut tries = 0;
        while let Err(e) = OpenClipboard(None) {
            tries += 1;
            if tries > 20 {
                return Err(e);
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let out = what();
        let _ = CloseClipboard();
        out
    }
}

fn bytes_of(w: &[u16]) -> Vec<u8> {
    w.iter().flat_map(|c| c.to_le_bytes()).collect()
}

pub fn copy_text(s: &str) -> bool {
    let w = bytes_of(&wide(s));
    with_clipboard(|| unsafe {
        EmptyClipboard()?;
        put(CF_UNICODETEXT.0 as u32, &w)
    })
    .is_ok()
}

pub fn paste_text() -> Option<String> {
    with_clipboard(|| unsafe {
        let h = GetClipboardData(CF_UNICODETEXT.0 as u32)?;
        let mem = HGLOBAL(h.0);
        let p = GlobalLock(mem) as *const u16;
        if p.is_null() {
            return Err(Error::from_thread());
        }
        let most = GlobalSize(mem) / 2;
        let n = (0..most).take_while(|i| *p.add(*i) != 0).count();
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
        let _ = GlobalUnlock(mem);
        Ok(s)
    })
    .ok()
}

/// The file itself, for Explorer and for messages, and its picture for everything that takes pictures.
pub fn copy_file(path: &Path, picture: Option<(u32, u32, &[u8])>) -> bool {
    let name = wide(path);
    let mut drop = vec![0u8; 20];
    drop[0] = 20;
    drop[16] = 1;
    drop.extend(bytes_of(&name));
    drop.extend([0, 0]);
    let dib = picture.and_then(|(w, h, bgra)| {
        let size = (w as usize).checked_mul(h as usize)?.checked_mul(4).filter(|s| *s < 1 << 30)?;
        let mut d = Vec::with_capacity(size + 124);
        // A header of version 5, so that what is see-through stays so.
        for v in
            [124u32, w, h, 1 | 32 << 16, 3, size as u32, 0, 0, 0, 0, 0xff0000, 0xff00, 0xff, 0xff000000, 0x73524742]
        {
            d.extend(v.to_le_bytes());
        }
        d.resize(124, 0);
        d[108] = 4;
        for y in (0..h as usize).rev() {
            for p in bgra[y * w as usize * 4..][..w as usize * 4].chunks_exact(4) {
                let a = p[3] as u32;
                if a == 255 || a == 0 {
                    d.extend_from_slice(p);
                } else {
                    let un = |c: u8| (c as u32 * 255 / a).min(255) as u8;
                    d.extend([un(p[0]), un(p[1]), un(p[2]), p[3]]);
                }
            }
        }
        Some(d)
    });
    with_clipboard(|| unsafe {
        EmptyClipboard()?;
        put(CF_HDROP.0 as u32, &drop)?;
        if let Some(d) = &dib {
            put(CF_DIBV5.0 as u32, d)?;
        }
        Ok(())
    })
    .is_ok()
}

// ------------------------------------------------------------ Windows

pub fn run(file: &str, words: &str) -> bool {
    let (f, a) = (HSTRING::from(file), HSTRING::from(words));
    unsafe { ShellExecuteW(None, None, &f, &a, None, SW_SHOWNORMAL).0 as usize > 32 }
}

pub fn show_in_folder(path: &Path) {
    unsafe {
        let w = wide(path);
        let mut pidl = std::ptr::null_mut();
        if SHParseDisplayName(PCWSTR(w.as_ptr()), None, &mut pidl, 0, None).is_ok() {
            let _ = SHOpenFolderAndSelectItems(pidl, None, 0);
            CoTaskMemFree(Some(pidl as *const _));
        }
    }
}

pub fn open_with(hwnd: HWND, path: &Path) {
    unsafe {
        let w = wide(path);
        let about = OPENASINFO {
            pcszFile: PCWSTR(w.as_ptr()),
            pcszClass: PCWSTR::null(),
            oaifInFlags: OAIF_EXEC | OAIF_ALLOW_REGISTRATION,
        };
        let _ = SHOpenWithDialog(Some(hwnd), &about);
    }
}

#[derive(PartialEq, Debug)]
pub enum Deleted {
    Yes,
    /// There is no Recycle Bin on that drive.
    NoBin,
    No,
}

/// Stops Windows before it deletes something that can't come back from the Recycle Bin.
#[implement(IFileOperationProgressSink)]
struct OnlyToTheBin;

#[allow(non_snake_case)]
impl IFileOperationProgressSink_Impl for OnlyToTheBin_Impl {
    fn PreDeleteItem(&self, flags: u32, _: Ref<IShellItem>) -> Result<()> {
        let bin = flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 != 0;
        if bin { Ok(()) } else { Err(windows::Win32::Foundation::E_ABORT.into()) }
    }
    fn StartOperations(&self) -> Result<()> {
        Ok(())
    }
    fn FinishOperations(&self, _: HRESULT) -> Result<()> {
        Ok(())
    }
    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> Result<()> {
        Ok(())
    }
    fn PreMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostMoveItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> Result<()> {
        Ok(())
    }
    fn PreCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostCopyItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> Result<()> {
        Ok(())
    }
    fn PostDeleteItem(&self, _: u32, _: Ref<IShellItem>, _: HRESULT, _: Ref<IShellItem>) -> Result<()> {
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostNewItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: &PCWSTR,
        _: u32,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> Result<()> {
        Ok(())
    }
    fn UpdateProgress(&self, _: u32, _: u32) -> Result<()> {
        Ok(())
    }
    fn ResetTimer(&self) -> Result<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> Result<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> Result<()> {
        Ok(())
    }
}

pub fn delete(path: &Path, for_good: bool) -> Deleted {
    unsafe {
        let go = || -> Result<Deleted> {
            let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
            // Asks nothing itself. Where nothing can be put back, it must stop, and then the app asks.
            let mut flags = FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI;
            if !for_good {
                flags |= FOF_ALLOWUNDO;
            }
            op.SetOperationFlags(FILEOPERATION_FLAGS(flags.0 | if for_good { 0 } else { FOFX_RECYCLEONDELETE.0 }))?;
            let w = wide(path);
            let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(w.as_ptr()), None)?;
            let guard: IFileOperationProgressSink = OnlyToTheBin.into();
            op.DeleteItem(&item, (!for_good).then_some(&guard))?;
            op.PerformOperations()?;
            // Sometimes Windows says it went well, and the file is still there.
            if path.exists() { Err(windows::Win32::Foundation::E_FAIL.into()) } else { Ok(Deleted::Yes) }
        };
        match go() {
            Ok(d) => d,
            Err(_) if !path.exists() => Deleted::Yes,
            Err(_) if for_good => Deleted::No,
            Err(_) => {
                // In use, or no bin? A file that is in use can't be opened for deleting.
                use std::os::windows::fs::OpenOptionsExt;
                let free = std::fs::OpenOptions::new().access_mode(0x10000).share_mode(7).open(path).is_ok();
                if free { Deleted::NoBin } else { Deleted::No }
            }
        }
    }
}

pub fn set_wallpaper(path: &Path) -> bool {
    unsafe {
        let go = || -> Result<()> {
            let desk: IDesktopWallpaper = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)?;
            let w = wide(path);
            desk.SetWallpaper(PCWSTR::null(), PCWSTR(w.as_ptr()))
        };
        go().is_ok()
    }
}

pub fn ask_for_files(hwnd: HWND) -> Vec<PathBuf> {
    unsafe {
        let go = || -> Result<Vec<PathBuf>> {
            let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL)?;
            dialog.SetOptions(dialog.GetOptions()? | FOS_ALLOWMULTISELECT | FOS_FORCEFILESYSTEM)?;
            dialog.Show(Some(hwnd))?;
            let items = dialog.GetResults()?;
            let mut out = vec![];
            for i in 0..items.GetCount()? {
                let text = items.GetItemAt(i)?.GetDisplayName(SIGDN_FILESYSPATH)?;
                out.push(PathBuf::from(text.to_hstring().to_os_string()));
                CoTaskMemFree(Some(text.0 as *const _));
            }
            Ok(out)
        };
        go().unwrap_or_default()
    }
}

pub fn ask_where_to_save(hwnd: HWND, name: &str) -> Option<PathBuf> {
    unsafe {
        let go = || -> Result<PathBuf> {
            let dialog: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_ALL)?;
            dialog.SetFileName(&HSTRING::from(name))?;
            dialog.Show(Some(hwnd))?;
            let text = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
            let p = PathBuf::from(text.to_hstring().to_os_string());
            CoTaskMemFree(Some(text.0 as *const _));
            Ok(p)
        };
        go().ok()
    }
}

/// The words Windows has for a type of file: "Blender Document".
pub fn type_words(path: &Path) -> String {
    unsafe {
        let w = wide(path);
        let mut about = SHFILEINFOW::default();
        SHGetFileInfoW(
            PCWSTR(w.as_ptr()),
            Default::default(),
            Some(&mut about),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_TYPENAME,
        );
        let n = about.szTypeName.iter().position(|c| *c == 0).unwrap_or(0);
        String::from_utf16_lossy(&about.szTypeName[..n])
    }
}

/// The small picture that Explorer has of a file, or else its icon. Works for everything a program on this PC knows.
pub fn shell_picture(path: &Path, size: i32) -> Option<(u32, u32, Vec<u8>)> {
    shell_small(path, size, Ask::Any)
}

pub enum Ask {
    /// Its icon when there is no picture.
    Any,
    Picture,
    /// Only one that Windows has made before. This takes no time.
    Ready,
}

pub fn shell_small(path: &Path, size: i32, ask: Ask) -> Option<(u32, u32, Vec<u8>)> {
    use windows::Win32::Graphics::Gdi::*;
    unsafe {
        let w = wide(path);
        let make: IShellItemImageFactory = SHCreateItemFromParsingName(PCWSTR(w.as_ptr()), None).ok()?;
        let how = SIIGBF_BIGGERSIZEOK
            | match ask {
                Ask::Any => SIIGBF_RESIZETOFIT,
                Ask::Picture => SIIGBF_THUMBNAILONLY,
                Ask::Ready => SIIGBF_THUMBNAILONLY | SIIGBF_INCACHEONLY,
            };
        let bitmap = make.GetImage(SIZE { cx: size, cy: size }, how).ok()?;
        let mut about = BITMAP::default();
        GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some(&mut about as *mut _ as *mut _));
        let (w, h) = (about.bmWidth, about.bmHeight);
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut out = vec![0u8; (w * h * 4) as usize];
        let dc = CreateCompatibleDC(None);
        let n = GetDIBits(dc, bitmap, 0, h as u32, Some(out.as_mut_ptr() as *mut _), &mut info, DIB_RGB_COLORS);
        let _ = DeleteDC(dc);
        let _ = DeleteObject(bitmap.into());
        if n == 0 {
            return None;
        }
        if out.chunks_exact(4).all(|p| p[3] == 0) {
            out.chunks_exact_mut(4).for_each(|p| p[3] = 255);
        }
        for p in out.chunks_exact_mut(4) {
            let a = p[3] as u32;
            for c in &mut p[..3] {
                *c = (*c).min(a as u8);
            }
        }
        Some((w as u32, h as u32, out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_ending_is_there_twice() {
        let mut seen = std::collections::HashMap::new();
        for (kind, all) in all_endings() {
            for e in all {
                // A video, or TypeScript.
                assert!(seen.insert(e, kind).is_none() || e == "ts", "{e}");
                assert_eq!(e, e.to_lowercase());
            }
        }
    }

    #[test]
    fn the_size_of_an_mkv_is_read() {
        let mut b = vec![0x1a, 0x45, 0xdf, 0xa3, 0x80];
        b.extend([0x18, 0x53, 0x80, 0x67, 0x01, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]);
        b.extend([0x16, 0x54, 0xae, 0x6b, 0x8c, 0xae, 0x8a]);
        b.extend([0xe0, 0x88, 0xb0, 0x82, 0x0a, 0x00, 0xba, 0x82, 0x05, 0xa0]);
        assert_eq!(matroska_size(&b), Some((2560.0, 1440.0)));
        // Cut off or damaged anywhere, it may say nothing or something else, but it never fails.
        for n in 0..b.len() {
            matroska_size(&b[..n]);
            for x in 0..=255 {
                let mut d = b.clone();
                d[n] = x;
                matroska_size(&d);
            }
        }
        matroska_size(&[0xae, 0xff].repeat(50_000));
    }
}
