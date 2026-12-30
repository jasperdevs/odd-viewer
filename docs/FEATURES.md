# What OddViewer opens and does

Made from the program itself. Change the source, not this page.

## Files

It looks into a file before it believes the name. A file it does not know is shown as text, or byte by byte.

| Kind | Endings |
|---|---|
| picture | jpg jpeg jpe jfif jif png apng gif webp bmp dib ico cur tif tiff tga dds pnm pbm pgm ppm pam qoi exr hdr ff farbfeld svg svgz jxl avif avifs heic heif hif jp2 j2k jpf jpx jpm j2c jpc psd psb jxr wdp hdp kra ora pcx sgi rgb bw xbm xpm xwd dpx cin jls pgx ras sun wbmp fits fit cr2 cr3 crw nef nrw arw srf sr2 dng raf orf rw2 pef srw x3f erf mrw mef mos iiq 3fr fff rwl kdc dcr gpr raw |
| video | mp4 m4v mov mkv webm avi wmv asf flv f4v mpg mpeg m2v mpe m1v ts m2ts mts mt2s vob ogv ogm 3gp 3g2 rm rmvb divx xvid mxf dv y4m ivf nut wtv amv m4s h264 h265 264 265 hevc obu bik mjpeg mjpg |
| sound | mp3 m4a m4b aac flac wav wave ogg oga opus wma aif aiff aifc alac ape wv mka ac3 eac3 dts amr au snd caf mp2 mpc tta spx tak dsf dff ra mod xm it s3m w64 thd mid midi kar rmi |
| pdf | pdf |
| document | md markdown mdown mkd mdx docx docm dotx odt epub pptx pptm ppsx odp rtf ipynb eml |
| table | csv tsv xlsx xlsm xlsb xls ods |
| archive | zip 7z rar tar gz tgz bz2 tbz tbz2 xz txz zst tzst lz lzma cab iso cbz cbr cb7 cbt jar apk xpi nupkg whl vsix appx msix msixbundle appxbundle xapk ipa crx deb rpm cpio lha lzh ar war ear aar pak3 |
| font | ttf otf ttc otc woff woff2 |
| model | stl obj ply glb gltf 3mf |
| text | txt log ini cfg conf json jsonc json5 xml yml yaml toml rs c h cpp cc cxx hpp hh cs js mjs cjs ts tsx jsx py pyw java kt kts go rb php swift lua luau sh bash zsh fish ps1 psm1 psd1 bat cmd html htm xhtml css scss sass less sql r jl dart scala clj ex exs erl hs ml fs vb pas asm s zig nim v vue svelte astro tex bib srt vtt ass ssa sub lrc nfo diff patch gradle cmake make mk dockerfile gitignore gitattributes editorconfig env properties reg inf url desktop plist graphql proto tf hcl glsl hlsl wgsl vert frag shader gd rst adoc org |

## What you can do, in the window and in the terminal

| | Window | Terminal |
|---|---|---|
| Open files | Ctrl+O, or drop them | `oddviewer open FILE...` |
| See size, length, pages | I | `oddviewer info FILE...` |
| Take the text out | Ctrl+A, Ctrl+C | `oddviewer text FILE...` |
| See what is in an archive | Open it | `oddviewer list ARCHIVE...` |
| Change a setting | Ctrl+, | `oddviewer settings NAME VALUE` |

## Settings

| | | In the terminal |
|---|---|---|
| One window | A file you open takes the place of the one before. | `one-window` |
| Look | Light, dark, or the same as Windows. | `theme` |
| Animations | Menus and pages move softly. | `animations` |
| Bar with the tools | Over videos, and over photos if they have one. | `bar` |
| Bar under photos | Without it, a right-click has everything. | `photo-bar` |
| Window fits the picture | It takes the shape of each picture and video. | `window-fits` |
| See-through window | Around a small picture you see what is behind, and not black. | `glass` |
| Go around | After the last file comes the first one again. | `around` |
| Ask before deleting | Files go to the Recycle Bin either way. | `ask-delete` |
| Size | How large a picture is when it opens. | `zoom` |
| Keep the size | The next picture opens at the same size and place. | `keep-zoom` |
| Mouse wheel | With Ctrl it always changes the size. | `wheel` |
| Sharp points | Small pictures stay sharp when they are made very large. | `sharp` |
| Checkers | Show where a picture is see-through. | `checkers` |
| Time for each picture | Press S or F5 to start. | `slide-seconds` |
| Go on where you stopped | Long videos start where you left them. | `remember` |
| Repeat | Start again at the end. | `repeat` |
| Subtitles | Show them when a video has some. | `subtitles` |
| Left and right keys | What they do in a video. | `video-arrows` |
| Use the graphics card | Turn this off if videos look broken. | `hardware` |
| Text size | Also for documents and tables. | `text-size` |
| Wrap long lines | Nothing goes past the edge of the window. | `wrap` |
| Line numbers | At the left of text and code. | `numbers` |

## Keys

### Everywhere

| | |
|---|---|
| Next and previous file | Right, Left |
| Full screen | F, F11, or a double-click |
| Larger, smaller | Ctrl++, Ctrl+- |
| Fit the window | Ctrl+0 |
| Full size | Ctrl+1 |
| Find | Ctrl+F |
| Details | I |
| Open, copy | Ctrl+O, Ctrl+C |
| Copy the path | Ctrl+Shift+C |
| Show in folder | Ctrl+E |
| Delete | Del |
| Stay on top | Ctrl+T |
| Close | Esc |

### Pictures

| | |
|---|---|
| Turn | R, Shift+R |
| Mirror | M |
| Start the slides | S, F5 |

### Videos and sounds

| | |
|---|---|
| Play and pause | Space, K |
| Skip 5 seconds | Right, Left |
| Skip 10 seconds | L, J |
| One picture on, one back | Dot, comma |
| Louder, quieter | Up, Down |
| Sound off | M |
| Subtitles, or make captions | C |

### Text

| | |
|---|---|
| Write in it, and stop | E, Esc |
| Save, save as | Ctrl+S, Ctrl+Shift+S |
| Undo, redo | Ctrl+Z, Ctrl+Y |
| Find and replace | Ctrl+H |

### PDFs

| | |
|---|---|
| Next and previous page | Page Down, Page Up |
| Go to a page | Ctrl+G |
