# Speed

Nothing on the website or in the README about speed is from anywhere else.

<!-- speed -->
| Opening a photo of 4000 x 2667 pixels | Time |
|---|---|
| OddViewer 0.1.0 | 30 ms |

Measured on December 29, 2026, inside the app, on a PC with Windows 11 and an RTX 5070.
<!-- /speed -->

The PC has an RTX 5070 and Windows 11. The build was `cargo build --profile trial`, which is a release build without the last step across all crates. The app measured itself, with its window on a desktop that nobody sees. Each number is the time from asking for the file to having it ready to draw. The files were in the memory of Windows already, so the drive did not count.

| | |
|---|---|
| Showing the next photo | 2 ms |
| Opening a log of 126 MB | 88 ms |
| Opening a CSV with 3 million rows | 76 ms |
| From starting the program to the first picture | about 45 ms |
| From starting the program to a moving video | about 270 ms, the first time about 410 ms |
| A photo of 130 megapixels | 301 ms |
| Drawing the window once, the middle | 0.3 to 1.0 ms |
| 4K video, 60 pictures per second | 0 dropped |

On January 1, 2027, 0.1.4 and what became 0.1.5 were measured in turns on the same PC, while other programs used it too. Each is the best of four, in milliseconds. 0.1.5 was a full release build, and 0.1.4 the one that was released.

| | 0.1.4 | 0.1.5 |
|---|---|---|
| From starting the program to the first picture | 78 | 58 |
| A JPEG of a camera | 43 | 24 |
| A JPEG of 130 megapixels | 524 | 179 |
| TIFF | 216 | 37 |
| BMP | 59 | 19 |
| An SVG with many shapes | 1985 | 156 |
| A log of 126 MB | 65 | 51 |
| A large CSV | 73 | 34 |
| A large XLSX | 335 | 186 |
| DOCX | 88 | 66 |
| A 3D model, OBJ | 69 | 33 |
| SQLite | 16 | 8 |

Seen from outside, the window with a photo is there about 100 ms after the program was started, and it was about 130 ms before.

What did not help, so that nobody tries it again: reading the DLLs of Windows only when they are used, letting Windows read WebP (its decoder is faster, but loading it takes as long as it saves), and drawing several squares of a PDF at once (no faster, and its photos become grainy).

Nearly the same as before: PNG, WebP, progressive JPEG, PDF, Markdown, ZIP, showing the next photo, and drawing the window. The JPEG of 130 megapixels takes about one second more of all cores together, because they all work on it at once.

Nothing was compared with other apps. Don't write that OddViewer is faster than one until somebody has measured it.

To measure again, run a script on the hidden desktop and read the log:

```
python scripts/hidden.py steps.txt photo.jpg
```
