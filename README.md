<p align="center">
  <img src="assets/readme/banner.webp" alt="OddViewer, one free viewer for every file on Windows" width="100%" />
</p>

<p align="center">
  Opens pictures, videos, PDFs, code, and nearly every other file in one window.
  <br />
  OddViewer is fast, free, open source, and modern. No account, no ads.
</p>

<p align="center">
  <a href="https://jasperdevs.github.io/odd-viewer/downloads/"><img src="assets/readme/windows.svg" alt="Download for Windows" height="48" /></a>
  &nbsp;
  <a href="https://jasperdevs.github.io/odd-viewer/"><img src="assets/readme/website.png" alt="Website" height="48" /></a>
</p>

## Install

<p align="center">
  <img src="site/public/assets/site/all-three.webp" alt="OddViewer with a photo, a PDF, and a video" width="100%" />
</p>

<p>
  <a href="https://github.com/jasperdevs/odd-viewer/releases/latest/download/App-OddViewer-Setup-x64.exe"><img src="assets/readme/windows-x64.svg" alt="Windows: most PCs (x64)" height="48" /></a>
</p>

For Windows 11, and Windows 10 from version 2004. OddViewer has no certificate yet, so Windows may say that it protected your PC. Choose **More info**, then **Run anyway**.

Don't want to install it? Take the [portable ZIP](https://github.com/jasperdevs/odd-viewer/releases/latest/download/App-OddViewer-Portable-x64.zip).

To open your files with it by default, go to **Settings**, then **General**. Windows asks you which files it may open.

## Everything it does

<table>
  <tr>
    <td width="33%" valign="top">
      <img src="site/public/assets/site/photos.webp" alt="Your photos, at once" width="100%" />
      <br /><b>Your photos, at once</b><br />
      The next one is read ahead, so an arrow key shows it right away.
    </td>
    <td width="33%" valign="top">
      <img src="site/public/assets/site/zoom.webp" alt="Zoom to the last pixel" width="100%" />
      <br /><b>Zoom to the last pixel</b><br />
      Turn the wheel, and it grows where the mouse is.
    </td>
    <td width="33%" valign="top">
      <img src="site/public/assets/site/video.webp" alt="Nearly every video" width="100%" />
      <br /><b>Nearly every video</b><br />
      Point at the bar to see any moment before you go there.
    </td>
  </tr>
  <tr>
    <td width="33%" valign="top">
      <img src="site/public/assets/site/pdf.webp" alt="PDFs with search" width="100%" />
      <br /><b>PDFs with search</b><br />
      Find a word in every page, and copy the text.
    </td>
    <td width="33%" valign="top">
      <img src="site/public/assets/site/document.webp" alt="Documents without Office" width="100%" />
      <br /><b>Documents without Office</b><br />
      Word, OpenDocument, EPUB, PowerPoint, and Markdown open as pages to read.
    </td>
    <td width="33%" valign="top">
      <img src="site/public/assets/site/code.webp" alt="Code in color" width="100%" />
      <br /><b>Code in color</b><br />
      A log of 126 MB opens in 88 milliseconds.
    </td>
  </tr>
  <tr>
    <td width="33%" valign="top">
      <img src="site/public/assets/site/table.webp" alt="Tables with millions of rows" width="100%" />
      <br /><b>Tables with millions of rows</b><br />
      CSV and Excel files open without Excel.
    </td>
    <td width="33%" valign="top">
      <img src="site/public/assets/site/zip.webp" alt="A look into archives" width="100%" />
      <br /><b>A look into archives</b><br />
      See and open what is in a ZIP, 7z, RAR, or TAR. Nothing has to be unpacked first.
    </td>
    <td width="33%" valign="top">
      <img src="site/public/assets/site/model.webp" alt="3D models" width="100%" />
      <br /><b>3D models</b><br />
      Turn STL, OBJ, glTF, and 3MF with the mouse.
    </td>
  </tr>
  <tr>
    <td width="33%" valign="top">
      <img src="site/public/assets/site/font.webp" alt="Fonts, before you install them" width="100%" />
      <br /><b>Fonts, before you install them</b><br />
      See every size of a TTF, OTF, or WOFF, with your own text or its letters.
    </td>
    <td width="33%" valign="top">
      <img src="site/public/assets/site/details.webp" alt="What is in a photo" width="100%" />
      <br /><b>What is in a photo</b><br />
      Size, camera, lens, and date, when the file has them.
    </td>
    <td width="33%" valign="top">
      <img src="site/public/assets/site/bytes.webp" alt="And any other file" width="100%" />
      <br /><b>And any other file</b><br />
      A file it does not know is shown as text, or byte by byte.
    </td>
  </tr>
</table>

[Every file type, key, and setting](docs/FEATURES.md).

## How fast it is

| | Time |
|---|---|
| Open a photo of 4000 x 2667 pixels | 30 ms |
| Show the next photo | 2 ms |
| Open a log of 126 MB | 88 ms |
| Open a CSV with 3 million rows | 76 ms |

Measured on December 29, 2026, inside the app, on a PC with Windows 11 and an RTX 5070. A 4K video with 60 pictures per second played there without a dropped one. [How it was measured](docs-internal/SPEED.md)

## It stays on your PC

OddViewer sends nothing. It only goes online when you ask it to look for a new version, or to get what it needs for captions. Captions are made on your PC, and the sound never leaves it. A file that points to something on the internet does not get it.

## In the terminal too

The command is `oddviewer`. Turn it on in **Settings**, and it works in every new terminal.

Open some pictures, and go through them with the arrow keys:

```bash
oddviewer open *.png
```

See how large and how long files are, for your scripts:

```bash
oddviewer info *.mp4 --json
```

Take the text out of a PDF:

```bash
oddviewer text paper.pdf > paper.txt
```

See what is in an archive:

```bash
oddviewer list photos.zip
```

[All commands](docs/COMMANDS.md).

## Build from source

You need [Rust](https://rustup.rs) with the C++ build tools of Visual Studio, and [Git for Windows](https://git-scm.com).

```bash
git clone https://github.com/jasperdevs/odd-viewer
cd odd-viewer
scripts/get-libs.sh
cargo run --release
```

OddViewer is written in Rust and draws its own window with Direct2D. No browser is inside. Two libraries in C and C++ do what Rust can't do as well yet: [libmpv](https://mpv.io) plays videos, and [PDFium](https://pdfium.googlesource.com/pdfium/) draws PDFs. [ARCHITECTURE.md](docs-internal/ARCHITECTURE.md) explains the rest, and [RESEARCH.md](docs-internal/RESEARCH.md) what went wrong in similar apps and how it is done here.

## Help

Ask a question or report a bug in the [Issues](https://github.com/jasperdevs/odd-viewer/issues/new/choose).

## Contributing

Pull requests are welcome. For a larger change, please open an issue first. Donations help keep OddViewer free.

<p>
  <a href="https://github.com/jasperdevs/odd-viewer/issues/new/choose"><img src="assets/readme/report.png" alt="Report a problem" height="48" /></a>
  &nbsp;
  <a href="https://ko-fi.com/T6T71X9ZAM"><img src="assets/readme/kofi.png" alt="Donate on Ko-fi" height="48" /></a>
  &nbsp;
  <a href="https://www.paypal.com/paypalme/9KGFX"><img src="assets/readme/paypal.png" alt="Donate with PayPal" height="48" /></a>
</p>

## License

[GNU General Public License, version 3](LICENSE). What others made is in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
