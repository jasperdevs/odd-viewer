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

Nothing was compared with other apps. Don't write that OddViewer is faster than one until somebody has measured it.

To measure again, run a script on the hidden desktop and read the log:

```
python scripts/hidden.py steps.txt photo.jpg
```
