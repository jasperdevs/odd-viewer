# What went wrong in similar apps

Read in December 2026, before and while OddViewer was made: the issues of Screenbox, ImageGlass, qView, nomacs, JPEGView, and QuickLook. Each became a rule here.

| The trouble | The rule here | Checked |
|---|---|---|
| [Starts slowly](https://github.com/d2phap/ImageGlass/issues/794) | No web page inside. Video and PDF parts load only when needed | Measured: about 215 ms to the first picture |
| [Switching gets slower in large folders](https://github.com/jurplel/qView/issues/476) | The folder is read once, on another thread | Tried with 8,000 files |
| [Very large photos take seconds](https://github.com/d2phap/ImageGlass/issues/2075) | Read on another thread, the window goes on | Measured: 130 megapixels in 301 ms |
| [Holding an arrow key does not keep up](https://github.com/jurplel/qView/issues/310) | The next ones are read ahead, old wishes are dropped | Tried: 120 photos, longest pause 20 ms |
| [HDR looks washed out](https://github.com/huynhsontung/Screenbox/issues/407) | HDR videos are made to fit the screen | Tried on a normal screen, where the colors stay. **Not tried on an HDR screen** |
| [Colors are too strong](https://github.com/jurplel/qView/issues/283) | The color profile in the picture is used | In the source. Only the profile of the main screen |
| [Turning a picture changes the file](https://github.com/nomacs/nomacs/issues/799) | Turning is only for looking | In the source |
| [The file stays locked](https://github.com/QL-Win/QuickLook/issues/603) | Files are opened so that others may change and delete them | In the source |
| [The order is not that of Explorer](https://github.com/nomacs/nomacs/issues/1101) | Asks Explorer for its order, or sorts as it does | In the source |
| [Nothing is seen until the next file](https://github.com/d2phap/ImageGlass/issues/1019) | The file is shown before the folder is read | Tried |
| [A damaged video closes the app](https://github.com/huynhsontung/Screenbox/issues/992) | What a file says is never believed | Tried with damaged and half files |
| [Moving a large picture stutters](https://github.com/sylikc/jpegview/issues/153) | Moving only moves what the graphics card has | Tried: longest pause 16 ms |
| [Pictures wider than 65,535 do not open](https://github.com/sylikc/jpegview/issues/141) | A wide picture is made to fit the graphics card | Tried with 70,000 |
| [Full size is wrong on sharp screens](https://github.com/jurplel/qView/issues/374) | 100 % is one point of the picture on one of the screen | Tried at 125 and 200 % |
| [The window moves at each start](https://github.com/nomacs/nomacs/issues/1304) | Windows itself says where the window was | In the source |
| [Settings are lost](https://github.com/d2phap/ImageGlass/issues/1958) | Written in one go, and a broken file is kept as a copy | Has tests |
| [Videos from a phone lie on their side](https://github.com/QL-Win/QuickLook/issues/762) | Videos and photos are turned as they say | Tried |
| [Subtitles beside the video are not found](https://github.com/huynhsontung/Screenbox/issues/736) | Found by the name of the file | Tried |
| [Deleting on a drive without a Recycle Bin](https://github.com/nomacs/nomacs/issues/1106) | It says no, and deletes nothing | **Not tried on such a drive** |
| [Long paths show nothing](https://github.com/d2phap/ImageGlass/issues/530) | Long paths are allowed | Tried with more than 400 letters |
| [High contrast can not be read](https://github.com/huynhsontung/Screenbox/issues/1127) | The colors of Windows, and a line around each button | Tried |

"In the source" means that it is built that way, but was not tried by itself.

## Used hard

The longest time between two pictures of the window, on a PC with an RTX 5070 and Windows 11, on December 29, 2026. The test itself draws about every 16 ms, so 16 is the best that can come out.

| | Longest pause | Longest drawing |
|---|---|---|
| Going through 120 photos, in a folder of 8,000 files | 20 ms | 4 ms |
| Zooming a photo in and out | 23 ms | 8 ms |
| Scrolling a PDF | 18 ms | 1 ms |
| Scrolling a log of 126 MB, and jumping to its end | 18 ms | 5 ms |
| Scrolling a CSV with 3 million rows | 17 ms | 2 ms |
| Jumping through a video | 19 ms | 1 ms |
| Changing the size of the window | 19 ms | 3 ms |
| Opening a photo of 130 megapixels | 18 ms | 5 ms |

## What can't be

- **Every file.** Nobody can show what is inside every file. What OddViewer does not know, it shows as text or byte by byte. A film with copy protection does not play.
- **All in Rust.** Everything written for OddViewer is Rust, but libmpv and PDFium are not. In Rust there is no player yet that plays as many kinds of video.
