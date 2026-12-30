# Commands

Made from the program itself. Change `src/terminal.rs`, not this page.

```
oddviewer opens files, and tells scripts what is in them.

  open [FILE...]            Opens files in the window.
  info FILE...              Says what a file is, how large, and how long.
  text FILE...              Writes the text of PDFs, documents, and code.
  list ARCHIVE...           Shows what is in a ZIP, 7z, RAR, or TAR.
  settings [NAME [VALUE]]   Shows all settings, shows one, or changes one.
  completions SHELL         Writes what a shell needs to finish your words.
  help [COMMAND]            Shows this, or all about one command.

Options:
  -h, --help                about a command, such as oddviewer info --help
  --version                 which version this is

Examples:
  oddviewer beach.jpg
  oddviewer info *.mp4
  oddviewer text paper.pdf > paper.txt
```

## open

```
oddviewer open [FILE...]

Opens files in the window.
With several files, the arrow keys go through these.

Options:
  -h, --help   this text

Examples:
  oddviewer open beach.jpg
  oddviewer open *.png
```

## info

```
oddviewer info FILE...

Says what a file is, how large, and how long.
Fields: file, kind, bytes, width, height, seconds, pages, words, rows,
columns, files. Only those that the kind of file has. A file that does not
work has error and message instead.

Options:
  --json       one JSON object on each line
  -h, --help   this text

Examples:
  oddviewer info talk.mp4
  oddviewer info *.jpg --json
```

## text

```
oddviewer text FILE...

Writes the text of PDFs, documents, and code.
Pages, cells, and lines stay apart. Always UTF-8, whatever the file has.
Fields: file, text.

Options:
  --json       one JSON object on each line
  -h, --help   this text

Examples:
  oddviewer text paper.pdf
  oddviewer text report.docx > report.txt
```

## list

```
oddviewer list ARCHIVE...

Shows what is in a ZIP, 7z, RAR, or TAR.
Fields: file, name, bytes, folder.

Options:
  --json       one JSON object on each line
  -h, --help   this text

Examples:
  oddviewer list photos.zip
  oddviewer list photos.zip --json
```

## settings

```
oddviewer settings [NAME [VALUE]]

Shows all settings, shows one, or changes one.
An open window takes the change over when you go back to it.

Names and what they can be:
  theme         system, light, dark
  animations    yes, no
  window-fits   yes, no
  glass         yes, no
  photo-bar     yes, no
  bar           rests, always
  click-away    yes, no
  on-top        yes, no
  space-preview yes, no
  one-window    yes, no
  tabs          yes, no
  around        yes, no
  ask-delete    yes, no
  zoom          fit, actual
  wheel         zoom, next
  keep-zoom     yes, no
  sharp         yes, no
  checkers      yes, no
  slide-seconds 2, 4, 7, 10, 20
  video-arrows  seek, next
  remember      yes, no
  repeat        yes, no
  next-song     yes, no
  shuffle       yes, no
  subtitles     yes, no
  lyrics        yes, no
  hardware      yes, no
  volume        0 to 100
  wrap          yes, no
  numbers       yes, no
  text-size     10, 12, 14, 16, 18, 20, 24, 28, 32, 40, 48

Options:
  --json       one JSON object on each line
  -h, --help   this text

Examples:
  oddviewer settings
  oddviewer settings theme dark
```

## completions

```
oddviewer completions SHELL

Writes what a shell needs to finish your words.
For powershell, bash, zsh, and fish.

Options:
  -h, --help   this text

Examples:
  oddviewer completions powershell >> $PROFILE
```

## help

```
oddviewer help [COMMAND]

Shows this, or all about one command.

Options:
  -h, --help   this text

Examples:
  oddviewer help info
```

## How it ends

| Code | |
|---|---|
| 0 | Done |
| 1 | A file did not work |
| 2 | The command is wrong. Nothing was done |

With `--json`, `error` is one of `not-found`, `in-use`, `damaged`, `locked`, `no-text`.
