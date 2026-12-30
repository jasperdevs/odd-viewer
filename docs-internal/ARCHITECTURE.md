# How OddViewer works

One program, one window, no web page inside. `src/main.rs` starts the window and `src/command.rs` the command for the terminal. All the rest is the library in `src/lib.rs`.

| Part | What it does |
|---|---|
| `app.rs` | One window with one file. It never does anything slow itself |
| `tabs.rs` | The other files in the window, and the tabs in the title bar |
| `gfx.rs` | The graphics card: one device for all windows |
| `ui.rs`, `theme.rs` | Buttons, fields, and colors. Drawn anew each time, only when something changed |
| `view.rs`, `views/` | One file for each kind of thing that can be shown |
| `picture/`, `doc/`, `pdf.rs`, `table.rs`, `archive.rs`, `model.rs`, `midi.rs`, `mpv.rs` | Read files, and know nothing of the window |
| `captions.rs` | Makes captions from the speech, in a second OddViewer without a window. `whisper.cpp` and its model are fetched only when asked for |
| `files.rs` | Which kind a file is, what lies beside it, and what Windows does with it |
| `settings.rs`, `register.rs`, `update.rs` | What the person chose, what Windows is told, and new versions |
| `shrink.rs` | Compresses what Setup installed, and removes the package it came from |
| `terminal.rs`, `command.rs` | The command `oddviewer`. The second one is tiny and only calls the first |
| `testing.rs` | Plays a script on the window, for tests and pictures |

## Why it is quick

- Every slow thing happens on another thread, which hands in what it made with `post`. The window answers in the meantime.
- The pictures before and after are read before somebody asks for them.
- The processor draws the first picture, because a graphics card needs about 200 ms until it is ready. Then `App::move_to` gives the window to the card. Every view that keeps something on the card has to take part in `View::renew`.
- Moving and zooming a picture only moves what the graphics card has already.
- Text, tables, bytes, and documents only look at what is on the screen. A file of 100 MB scrolls like one of a page.
- A video is drawn by the player into its own layer under the window. The bar above it never makes it wait.
- Nothing is drawn while nothing changes.

## Files that want to harm

- A file is looked into before its name is believed.
- What a file claims about its size has a limit before memory is taken. A damaged picture gives a message and never closes the window.
- Nothing that a file points to is fetched, not from the internet and not from another computer.
- What an archive is called inside can't lead out of the temporary folder.
- Deleting always means the Recycle Bin. A drive without one says no.

`src/lib.rs` has tests with such files in `hostile`.

## A new kind of file

1. Add its ending in `files.rs`, and its first bytes if they are always the same.
2. Read it in a part of its own that knows nothing of the window.
3. Show it with a `View` from `views/`, or a new one.
4. Run `UPDATE_COMMANDS=1 cargo test` once, which writes the pages in `docs/`, and add a test.

## Try it without seeing it

`python scripts/hidden.py steps.txt file` runs it on a desktop of its own. The steps are in `testing.rs`.
