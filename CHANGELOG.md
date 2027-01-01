# What's new

## 0.1.5

### Better

- Large files open much sooner: JPEG photos in about half the time, TIFF about 6 times and complex SVG drawings about 13 times as fast, and tables, 3D models, databases, and documents up to 3 times as fast
- The first photo is there sooner after the start, with less than half the memory
- A folder full of photos takes less than half the work, and a third less memory
- Searching a long text takes a few milliseconds, also when nothing is found
- Large files come out of archives faster

## 0.1.4

### Fixed

- Scripts run again: OddViewer had put itself in front of Windows for `.js`, `.pyw`, and others, so programs that start them failed. It gives those back as soon as it is updated
- OddViewer only offers itself for files that no other app opens. Where another app was, such as for `.blend` or `.sln`, Windows kept asking what to open them with. You can still choose OddViewer for them
- An update waits until you have answered what to do with unsaved text, and does not begin while another OddViewer window is open
- An archive inside another archive is extracted beside the outer one, and no longer to a place that is emptied when the window closes
- "Save as" never saves another file that came to the front in the meantime
- Deleting text while the mouse still selects it, and moving the frame of a crop after choosing a shape, no longer end the program
- What you type while the next file is loading is not lost, and a tab never shows the file before
- Renaming never replaces a file whose name only looks the same
- Two files in an archive whose names differ only in large and small letters each open as themselves
- An archive that was extracting while you looked at a file in it can be used again afterwards
- Tables with inches such as 5" in them have all their rows
- Pages and mails with > inside an attribute are read right
- 3D models open without their colors when those lie elsewhere, and one broken corner no longer spoils the rest
- Small files that are made to fill the memory or never to end are stopped

## 0.1.3

### New

- In a folder or an archive, photos, videos, and drawings show what is in them, and not only an icon
- Open and extract ZIP and 7z files that have a password
- Right-click a file or folder in an archive to take out only that one
- Extracting shows how far it is, and you can stop it with Esc. When you close the window, it goes on to the end

### Performance

- Extracting is much faster: a ZIP with 860 MB takes 0.4 seconds and no longer 2.3, and one with 5,000 small files less than 2 seconds and no longer 3.8
- The gallery shows new photos and videos much sooner

### Fixed

- TAR files with Japanese names, emoji, and the like in them can be read and extracted
- A damaged file in a ZIP is noticed when you extract it
- ZIP files packed with bzip2 or LZMA can be extracted
- On an older Windows, XZ, BZ2, and ZST archives open too
- Two files whose names differ only in large and small letters are both kept

## 0.1.2

### New

- The logo, the icon, and the website are sky blue, and no longer olive

## 0.1.1

### New

- Photos and videos fill the whole window, without a title bar or a border
- The buttons and the name lie over the picture, and go away when the mouse rests or leaves
- The window takes the shape of each picture and video, also when you turn it
- Take a picture or video anywhere to move the window. With Ctrl you pull the file out
- Around a small picture it is black. A setting lets what is behind shine through
- Photos have no bar any more, only arrows at the sides. A right-click has everything, and a setting brings the bar back
- Write in text and code at once, like in any editor. With undo, find and replace, and Ctrl+S, in the encoding the file has
- The small picture over the line of a video shows the exact moment you point at
- A click on a video pauses it
- Captions for a video that has none: press C. They are made on your PC from the sound, in 99 languages, while you watch
- Captions and lyrics are made on the graphics card, from NVIDIA, AMD, or Intel. Where that does not work or is slower, the processor does it
- Edit web pages, Markdown, and CSV tables too: click Edit, and you write at the place you were reading. Esc brings the finished page back
- A click outside closes the window. Not in full screen, or when something is not saved. A setting turns it off
- Photos and videos open as large as they are, songs in a small player, and documents as a page. When you make the window another size, the next file of that kind takes it over, and also when you left it maximized or in full screen
- The window stays on top of all others, but not when it is maximized or in full screen. Ctrl+T or a setting turns that off
- Songs have a look of their own: a large cover, and under it or beside it the name, the time that is left, and large buttons
- Lyrics: press C in a song. They move along with the voice, and a click on a line goes there. They come from the song or an .lrc file beside it. If there are none, they are made on your PC from the sound
- On a graphics card with 4 GB or more, a larger speech model writes lyrics and captions. It hears quiet singing much better, and is fetched once, 574 MB
- Hold Space or the mouse on a video, and it plays twice as fast until you let go. The sign for it goes at the same moment
- Ctrl and the wheel zoom into a video where the mouse is
- Tabs for text, documents, tables, and PDFs. The next file you open joins the window, and Ctrl+Tab goes through them. Ctrl+Shift+T brings a closed one back. A setting turns tabs off
- Click the name of a column to sort a table by it, once more for the other way round, and a third time for the order of the file
- Take everything out of an archive with Extract. It goes into a new folder beside it, and nothing is written over
- PDFs and books open where you stopped reading
- Crop photos: press C, pull the edges, or choose a shape such as 16:9. Save a copy, or replace the file. The one before goes to the Recycle Bin
- A gallery of all photos and videos in the folder: the button at the upper left, or G. It also works from a song
- Preview files from the Explorer: choose one and press Space. Space or Esc closes it, and the arrows go to the next file. It is off until you turn it on in Settings
- When a song ends, the next one in the folder starts. Shuffle plays them in any order. A setting turns it off
- Rename a file with F2
- Copy the words in a photo or a screenshot with T. Windows reads them on your PC. In the terminal it is `oddviewer text photo.jpg`
- A double-click on a photo goes close up at that place, and back. F, F11, or a click with the wheel fill the screen
- Up and Down make a photo larger and smaller, 1 shows it at its real size, and 0 shows all of it
- Text can be as large as 48
- MIDI files play, with the instruments of Windows
- Every kind of file has its own icon, more than 900 in all, with its name on it
- Many more kinds of files: old Word and PowerPoint, web pages, Kindle and FB2 books, Outlook mail, contacts, calendars, databases, Parquet tables, DXF drawings, programs, shortcuts, and more

### Performance

- OddViewer takes about 32 MB on the drive after Setup, and not 201. It opens files as quickly as before
- OddViewer starts in about 45 ms, and not in 215
- A video opens with its first picture right away, and no longer with a black window. On a busy PC that took about 110 ms, and not 460
- OddViewer goes first while it opens a file, so a busy PC slows it down less
- Nothing fades or slides any more, so everything is there at once. The buttons go the moment the mouse leaves. A setting brings the animations back
- The first drawing with words in it opens in about 12 ms, and not in 3 seconds
- DPX and Sun pictures open in under 20 ms, and not in 200 to 400

### Fixed

- Zooming out stops at the whole picture
- Every step of the wheel is as large as the one before
- With the details open, a photo gets larger where the mouse is, and not a little above it
- When the window gets another size, the part of the photo you look at stays in the middle
- Next and Previous in a song go to a song, and not to the picture of its cover
- A thin line at the edges of the window
- Lyrics go on to the end of the song, also when you turn them on in the middle of it
- The small picture over the line of a video is upright for videos from phones, and has the right colors
- No more stripes in the dark part behind the name at the top
- When the driver of the graphics card is updated, what you wrote stays
- Letting go of the line of a video lands exactly where you let go
- The back button of the mouse leaves a folder or an archive
- Recordings from TV (.ts) and bare H.264 and H.265 files no longer stay black
- Numbers such as 1,000 and $5 stand at the right in a CSV table
- A file in an archive without a date no longer says 1969
- Setup makes OddViewer one of the apps Windows offers for your files, and files that no app opens go to it right away

## 0.1.0

The first version.

### New

- Opens pictures, videos, sounds, PDFs, documents, tables, archives, comics, fonts, 3D models, code, and text in one window
- A file it does not know is shown as text, or byte by byte
- The arrow keys go through the folder, in the order you see in Explorer
- HEIC photos from an iPhone open without the paid extension of Windows
- Looks into ZIP, 7z, RAR, and TAR without unpacking them first
- Search in text, documents, tables, and PDFs
- Light, dark, and high contrast, and screen readers can read the windows
- The command `oddviewer` for the terminal and for scripts

### Requirements

- Windows 11, or Windows 10 from version 2004, with an x64 processor
