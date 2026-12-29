# Speed

Nothing on the website or in the README about speed is from anywhere else.

<!-- speed -->
| | Time |
|---|---|
| Open a photo of 4000 x 2667 pixels | 30 ms |
| Show the next photo | 2 ms |
| Open a log of 126 MB | 88 ms |
| Open a CSV with 3 million rows | 76 ms |

Measured on December 29, 2026, inside the app, on a PC with Windows 11 and an RTX 5070. A 4K video with 60 pictures per second played there without a dropped one.
<!-- /speed -->

The PC has an RTX 5070 and Windows 11. The build was `cargo build --profile trial`, which is a release build without the last step across all crates. The app measured itself, with its window on a desktop that nobody sees. Each number is the time from asking for the file to having it ready to draw. The files were in the memory of Windows already, so the drive did not count.

| | |
|---|---|
| From starting the program to the first picture | about 215 ms |
| A photo of 130 megapixels | 301 ms |
| Drawing the window once, the middle | 0.3 to 1.0 ms |
| 4K video, 60 pictures per second | 0 dropped |

Nothing was compared with other apps. Don't write that OddViewer is faster than one until somebody has measured it.

To measure again, run a script on the hidden desktop and read the log:

```
python scripts/hidden.py steps.txt photo.jpg
```
