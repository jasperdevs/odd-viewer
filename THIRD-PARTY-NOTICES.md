# Third-party notices

OddViewer is free software under the [GNU General Public License, version 3](LICENSE). It contains the work of others,
under these licenses. All of them may be used in a program under the GPL 3. Setup puts their full texts beside the app, in
`LICENSES.txt`.

## Beside the program

| What | For | License | Copyright |
|---|---|---|---|
| [mpv](https://github.com/mpv-player/mpv) v0.42.0-316-g79b602564, as `libmpv-2.dll`, with [FFmpeg](https://ffmpeg.org) and more inside | Video, sound, and rare kinds of pictures | LGPL-2.1 or later | The mpv, FFmpeg, and other contributors |
| [PDFium](https://pdfium.googlesource.com/pdfium/) 162.0.8230, as `pdfium.dll` | PDFs | BSD-3-Clause and Apache-2.0 | The PDFium Authors |
| [Velopack](https://github.com/velopack/velopack) 0.0.1298 | Setup and updates | MIT | Velopack Ltd. |

You can put your own build of both libraries in their place.

- `libmpv-2.dll` is built by [scripts/mpv/Dockerfile](scripts/mpv/Dockerfile), with only what OddViewer needs. That file
  names the exact sources of mpv, FFmpeg, and all that is inside: dav1d, FreeType, FriBidi, HarfBuzz, libass, Little CMS,
  uchardet, win-iconv, libopenmpt, SPIRV-Cross, shaderc, libplacebo, zimg, and zlib. Their licenses are in `LICENSES.txt`.
- `pdfium.dll` is from [bblanchon/pdfium-binaries](https://github.com/bblanchon/pdfium-binaries), version 162.0.8230.

## Fetched only when you ask for captions

| What | For | License | Copyright |
|---|---|---|---|
| [whisper.cpp](https://github.com/ggml-org/whisper.cpp) b5907, with ggml | Captions from speech | MIT | The ggml authors |
| [Whisper small](https://huggingface.co/ggerganov/whisper.cpp), as `ggml-small-q5_1.bin` | What it knows about languages | MIT | OpenAI |
| [Whisper large v3 turbo](https://huggingface.co/ggerganov/whisper.cpp), as `ggml-large-v3-turbo-q5_0.bin` | The same, for good graphics cards | MIT | OpenAI |
| [Silero VAD](https://huggingface.co/ggml-org/whisper-vad) 6.2.0, as `ggml-silero-v6.2.0.bin` | Finds where somebody speaks | MIT | Silero Team |

## In the program

<!-- crates -->

| Library | License |
|---|---|
| [adler2](https://github.com/oyvindln/adler2) 2.0.1 | 0BSD OR MIT OR Apache-2.0 |
| [adler32furious](https://github.com/srijs/adler32furious) 0.1.2 | MIT OR Apache-2.0 |
| [aes](https://github.com/RustCrypto/block-ciphers) 0.9.4 | MIT OR Apache-2.0 |
| [aho-corasick](https://github.com/BurntSushi/aho-corasick) 1.1.5 | Unlicense OR MIT |
| [alloc-no-stdlib](https://github.com/dropbox/rust-alloc-no-stdlib) 2.0.4 | BSD-3-Clause |
| [alloc-stdlib](https://github.com/dropbox/rust-alloc-no-stdlib) 0.2.4 | BSD-3-Clause |
| [arrayref](https://github.com/droundy/arrayref) 0.3.9 | BSD-2-Clause |
| [arrayvec](https://github.com/bluss/arrayvec) 0.7.9 | MIT OR Apache-2.0 |
| [atoi_simd](https://github.com/RoDmitry/atoi_simd) 0.18.1 | MIT OR Apache-2.0 |
| [aws-lc-rs](https://github.com/aws/aws-lc-rs) 1.20.0 | ISC AND (Apache-2.0 OR ISC) |
| [aws-lc-sys](https://github.com/aws/aws-lc-rs) 0.48.0 | ISC AND (Apache-2.0 OR ISC) AND Apache-2.0 AND MIT AND BSD-3-Clause AND (Apache-2.0 OR ISC OR MIT) AND (Apache-2.0 OR ISC OR MIT-0) |
| [base64](https://github.com/marshallpierce/rust-base64) 0.23.1 | MIT OR Apache-2.0 |
| [bit_field](https://github.com/phil-opp/rust-bit-field) 0.10.4 | MIT OR Apache-2.0 |
| [bitflags](https://github.com/bitflags/bitflags) 2.13.3 | MIT OR Apache-2.0 |
| [block-buffer](https://github.com/RustCrypto/utils) 0.10.4 | MIT OR Apache-2.0 |
| [block-buffer](https://github.com/RustCrypto/utils) 0.12.3 | MIT OR Apache-2.0 |
| [block-padding](https://github.com/RustCrypto/utils) 0.4.2 | MIT OR Apache-2.0 |
| [brotli-decompressor](https://github.com/dropbox/rust-brotli-decompressor) 5.0.3 | BSD-3-Clause or MIT |
| [bumpalo](https://github.com/fitzgen/bumpalo) 3.20.4 | MIT OR Apache-2.0 |
| [bytemuck](https://github.com/Lokathor/bytemuck) 1.25.2 | Zlib OR Apache-2.0 OR MIT |
| [bytemuck_derive](https://github.com/Lokathor/bytemuck) 1.12.1 | Zlib OR Apache-2.0 OR MIT |
| [byteorder](https://github.com/BurntSushi/byteorder) 1.5.1 | Unlicense OR MIT |
| [byteorder-lite](https://github.com/image-rs/byteorder-lite) 0.1.0 | Unlicense OR MIT |
| [bytes](https://github.com/tokio-rs/bytes) 1.12.2 | MIT |
| [bzip2](https://github.com/trifectatechfoundation/bzip2-rs) 0.6.1 | MIT OR Apache-2.0 |
| [calamine](https://github.com/tafia/calamine) 0.41.0 | MIT |
| [cbc](https://github.com/RustCrypto/block-modes) 0.2.1 | MIT OR Apache-2.0 |
| [cfb](https://github.com/mdsteele/rust-cfb) 0.17.0 | MIT |
| [cfg-if](https://github.com/rust-lang/cfg-if) 1.0.5 | MIT OR Apache-2.0 |
| [chacha20](https://github.com/RustCrypto/stream-ciphers) 0.10.2 | MIT OR Apache-2.0 |
| [cipher](https://github.com/RustCrypto/traits) 0.5.3 | MIT OR Apache-2.0 |
| [cmov](https://github.com/RustCrypto/utils) 0.5.4 | Apache-2.0 OR MIT |
| [codepage](https://github.com/hsivonen/codepage) 0.1.3 | Apache-2.0 OR MIT |
| [color_quant](https://github.com/image-rs/color_quant.git) 1.1.0 | MIT |
| [const-oid](https://github.com/RustCrypto/formats) 0.10.3 | Apache-2.0 OR MIT |
| [constant_time_eq](https://codeberg.org/cesarb/constant_time_eq) 0.6.2 | CC0-1.0 OR MIT-0 OR Apache-2.0 |
| [core_detect](https://github.com/thomcc/core_detect) 1.0.0 | MIT or Apache-2.0 |
| [cpubits](https://github.com/RustCrypto/utils) 0.1.1 | MIT OR Apache-2.0 |
| [cpufeatures](https://github.com/RustCrypto/utils) 0.2.17 | MIT OR Apache-2.0 |
| [cpufeatures](https://github.com/RustCrypto/utils) 0.3.2 | MIT OR Apache-2.0 |
| [crc32fast](https://github.com/srijs/rust-crc32fast) 1.5.6 | MIT OR Apache-2.0 |
| [crossbeam-deque](https://github.com/crossbeam-rs/crossbeam) 0.8.8 | MIT OR Apache-2.0 |
| [crossbeam-epoch](https://github.com/crossbeam-rs/crossbeam) 0.9.21 | MIT OR Apache-2.0 |
| [crossbeam-utils](https://github.com/crossbeam-rs/crossbeam) 0.8.23 | MIT OR Apache-2.0 |
| [crypto-common](https://github.com/RustCrypto/traits) 0.1.7 | MIT OR Apache-2.0 |
| [crypto-common](https://github.com/RustCrypto/traits) 0.2.2 | MIT OR Apache-2.0 |
| [ctutils](https://github.com/RustCrypto/utils) 0.4.9 | Apache-2.0 OR MIT |
| [data-url](https://github.com/servo/rust-url) 0.3.2 | MIT OR Apache-2.0 |
| [debug_unsafe](https://github.com/RoDmitry/debug_unsafe) 0.1.4 | MIT OR Apache-2.0 |
| [deflate64](https://github.com/anatawa12/deflate64-rs) 0.1.12 | MIT |
| [derivative](https://github.com/mcarton/rust-derivative) 2.2.0 | MIT or Apache-2.0 |
| [digest](https://github.com/RustCrypto/traits) 0.10.7 | MIT OR Apache-2.0 |
| [digest](https://github.com/RustCrypto/traits) 0.11.3 | MIT OR Apache-2.0 |
| [displaydoc](https://github.com/yaahc/displaydoc) 0.2.7 | MIT OR Apache-2.0 |
| [either](https://github.com/rayon-rs/either) 1.19.0 | MIT OR Apache-2.0 |
| [encoding_rs](https://github.com/hsivonen/encoding_rs) 0.8.44 | (Apache-2.0 OR MIT) AND BSD-3-Clause |
| [equivalent](https://github.com/indexmap-rs/equivalent) 1.0.3 | Apache-2.0 OR MIT |
| [euclid](https://github.com/servo/euclid) 0.22.14 | MIT OR Apache-2.0 |
| [exr](https://github.com/johannesvollmer/exrs) 1.74.3 | BSD-3-Clause |
| [fast-float2](https://github.com/Alexhuszagh/fast-float-rust) 0.2.4 | MIT OR Apache-2.0 |
| [fax](https://github.com/pdf-rs/fax) 0.2.7 | MIT |
| [fdeflate](https://github.com/image-rs/fdeflate) 0.3.7 | MIT OR Apache-2.0 |
| [fearless_simd](https://github.com/linebender/fearless_simd) 1.4.0 | Apache-2.0 OR MIT |
| [filtra](https://github.com/LaurenzV/filtra) 0.1.1 | Apache-2.0 OR MIT |
| [filtra_core](https://github.com/LaurenzV/filtra) 0.1.1 | Apache-2.0 OR MIT |
| [filtra_kernels](https://github.com/LaurenzV/filtra) 0.1.1 | Apache-2.0 OR MIT |
| [filtra_types](https://github.com/LaurenzV/filtra) 0.1.1 | Apache-2.0 OR MIT |
| [flate2](https://github.com/rust-lang/flate2-rs) 1.2.0 | MIT OR Apache-2.0 |
| [float-cmp](https://github.com/mikedilger/float-cmp) 0.9.0 | MIT |
| [fnv](https://github.com/servo/rust-fnv) 1.0.7 | Apache-2.0  or  MIT |
| [foldhash](https://github.com/orlp/foldhash) 0.2.0 | Zlib |
| [font-types](https://github.com/googlefonts/fontations) 0.12.7 | MIT OR Apache-2.0 |
| [fontdb](https://github.com/RazrFalcon/fontdb) 0.24.0 | MIT |
| [form_urlencoded](https://github.com/servo/rust-url) 1.2.3 | MIT OR Apache-2.0 |
| [generic-array](https://github.com/fizyk20/generic-array.git) 0.14.7 | MIT |
| [getrandom](https://github.com/rust-random/getrandom) 0.2.17 | MIT OR Apache-2.0 |
| [getrandom](https://github.com/rust-random/getrandom) 0.3.4 | MIT OR Apache-2.0 |
| [getrandom](https://github.com/rust-random/getrandom) 0.4.4 | MIT OR Apache-2.0 |
| [gif](https://github.com/image-rs/image-gif) 0.14.2 | MIT OR Apache-2.0 |
| [glob](https://github.com/rust-lang/glob) 0.3.4 | MIT OR Apache-2.0 |
| [half](https://github.com/VoidStarKat/half-rs) 2.7.1 | MIT OR Apache-2.0 |
| [harfrust](https://github.com/harfbuzz/harfrust) 0.16.2 | MIT |
| [hashbrown](https://github.com/rust-lang/hashbrown) 0.17.2 | MIT OR Apache-2.0 |
| [hayro-jpeg2000](https://github.com/LaurenzV/hayro) 0.6.0 | Apache-2.0 OR MIT |
| [hmac](https://github.com/RustCrypto/MACs) 0.13.0 | MIT OR Apache-2.0 |
| [http](https://github.com/hyperium/http) 1.6.0 | MIT OR Apache-2.0 |
| [httparse](https://github.com/seanmonstar/httparse) 1.10.1 | MIT OR Apache-2.0 |
| [hybrid-array](https://github.com/RustCrypto/hybrid-array) 0.4.16 | MIT OR Apache-2.0 |
| [icu_collections](https://github.com/unicode-org/icu4x) 2.4.0 | Unicode-3.0 |
| [icu_locale_core](https://github.com/unicode-org/icu4x) 2.4.0 | Unicode-3.0 |
| [icu_normalizer](https://github.com/unicode-org/icu4x) 2.4.0 | Unicode-3.0 |
| [icu_normalizer_data](https://github.com/unicode-org/icu4x) 2.4.0 | Unicode-3.0 |
| [icu_properties](https://github.com/unicode-org/icu4x) 2.4.0 | Unicode-3.0 |
| [icu_properties_data](https://github.com/unicode-org/icu4x) 2.4.0 | Unicode-3.0 |
| [icu_provider](https://github.com/unicode-org/icu4x) 2.4.0 | Unicode-3.0 |
| [idna](https://github.com/servo/rust-url/) 1.1.0 | MIT OR Apache-2.0 |
| [idna_adapter](https://github.com/hsivonen/idna_adapter) 1.2.2 | Apache-2.0 OR MIT |
| [image](https://github.com/image-rs/image) 0.25.10 | MIT OR Apache-2.0 |
| [image-webp](https://github.com/image-rs/image-webp) 0.2.5 | MIT OR Apache-2.0 |
| [imagesize](https://github.com/Roughsketch/imagesize) 0.15.0 | MIT |
| [indexmap](https://github.com/indexmap-rs/indexmap) 2.15.0 | Apache-2.0 OR MIT |
| [inout](https://github.com/RustCrypto/utils) 0.2.6 | MIT OR Apache-2.0 |
| [itoa](https://github.com/dtolnay/itoa) 1.0.19 | MIT OR Apache-2.0 |
| [jxl-bitstream](https://github.com/tirr-c/jxl-oxide.git) 1.1.0 | MIT OR Apache-2.0 |
| [jxl-coding](https://github.com/tirr-c/jxl-oxide.git) 1.0.1 | MIT OR Apache-2.0 |
| [jxl-color](https://github.com/tirr-c/jxl-oxide.git) 0.11.0 | MIT OR Apache-2.0 |
| [jxl-frame](https://github.com/tirr-c/jxl-oxide.git) 0.13.3 | MIT OR Apache-2.0 |
| [jxl-grid](https://github.com/tirr-c/jxl-oxide.git) 0.6.2 | MIT OR Apache-2.0 |
| [jxl-image](https://github.com/tirr-c/jxl-oxide.git) 0.13.0 | MIT OR Apache-2.0 |
| [jxl-jbr](https://github.com/tirr-c/jxl-oxide.git) 0.2.1 | MIT OR Apache-2.0 |
| [jxl-modular](https://github.com/tirr-c/jxl-oxide.git) 0.11.3 | MIT OR Apache-2.0 |
| [jxl-oxide](https://github.com/tirr-c/jxl-oxide.git) 0.12.6 | MIT OR Apache-2.0 |
| [jxl-oxide-common](https://github.com/tirr-c/jxl-oxide.git) 1.0.0 | MIT OR Apache-2.0 |
| [jxl-render](https://github.com/tirr-c/jxl-oxide.git) 0.12.4 | MIT OR Apache-2.0 |
| [jxl-threadpool](https://github.com/tirr-c/jxl-oxide.git) 1.0.0 | MIT OR Apache-2.0 |
| [jxl-vardct](https://github.com/tirr-c/jxl-oxide.git) 0.11.1 | MIT OR Apache-2.0 |
| [kamadak-exif](https://github.com/kamadak/exif-rs) 0.6.2 | BSD-2-Clause |
| [kurbo](https://github.com/linebender/kurbo) 0.13.2 | Apache-2.0 OR MIT |
| [lazy_static](https://github.com/rust-lang-nursery/lazy-static.rs) 1.5.1 | MIT OR Apache-2.0 |
| [lebe](https://github.com/johannesvollmer/lebe) 0.5.3 | BSD-3-Clause |
| [libbz2-rs-sys](https://github.com/trifectatechfoundation/libbzip2-rs) 0.2.8 | bzip2-1.0.6 |
| [litemap](https://github.com/unicode-org/icu4x) 0.8.3 | Unicode-3.0 |
| [log](https://github.com/rust-lang/log) 0.4.35 | MIT OR Apache-2.0 |
| [lzma-rust2](https://github.com/hasenbanck/lzma-rust2/) 0.26.1 | Apache-2.0 |
| [lzma-rust2](https://github.com/hasenbanck/lzma-rust2/) 0.27.0 | Apache-2.0 |
| [memchr](https://github.com/BurntSushi/memchr) 2.8.4 | Unlicense OR MIT |
| [memmap2](https://github.com/RazrFalcon/memmap2-rs) 0.9.12 | MIT OR Apache-2.0 |
| [miniz_oxide](https://github.com/Frommi/miniz_oxide/tree/master/miniz_oxide) 0.8.9 | MIT OR Zlib OR Apache-2.0 |
| [miniz_oxide](https://github.com/Frommi/miniz_oxide/tree/master/miniz_oxide) 0.9.1 | MIT OR Zlib OR Apache-2.0 |
| [moxcms](https://github.com/awxkee/moxcms.git) 0.8.2 | BSD-3-Clause OR Apache-2.0 |
| [moxcms](https://github.com/awxkee/moxcms.git) 0.9.3 | BSD-3-Clause OR Apache-2.0 |
| [multiversion](https://github.com/calebzulawski/multiversion) 0.8.1 | MIT OR Apache-2.0 |
| [multiversion-macros](https://github.com/calebzulawski/multiversion) 0.8.1 | MIT OR Apache-2.0 |
| [multiversion_no_op](https://github.com/hsivonen/multiversion_no_op) 1.0.0 | Apache-2.0 OR MIT |
| [mutate_once](https://github.com/kamadak/mutate_once-rs) 0.1.2 | BSD-2-Clause |
| [normpath](https://github.com/dylni/normpath) 1.5.2 | MIT OR Apache-2.0 |
| [num-traits](https://github.com/rust-num/num-traits) 0.2.19 | MIT OR Apache-2.0 |
| [once_cell](https://github.com/matklad/once_cell) 1.21.4 | MIT OR Apache-2.0 |
| [pbkdf2](https://github.com/RustCrypto/password-hashes) 0.13.0 | MIT OR Apache-2.0 |
| [percent-encoding](https://github.com/servo/rust-url/) 2.3.2 | MIT OR Apache-2.0 |
| [pico-args](https://github.com/RazrFalcon/pico-args) 0.5.0 | MIT |
| [pin-project-lite](https://github.com/taiki-e/pin-project-lite) 0.2.19 | Apache-2.0 OR MIT |
| [png](https://github.com/image-rs/image-png) 0.18.1 | MIT OR Apache-2.0 |
| [polycool](https://github.com/linebender/kurbo) 0.4.0 | MIT OR Apache-2.0 |
| [potential_utf](https://github.com/unicode-org/icu4x) 0.1.6 | Unicode-3.0 |
| [ppv-lite86](https://github.com/cryptocorrosion/cryptocorrosion) 0.2.21 | MIT OR Apache-2.0 |
| [proc-macro2](https://github.com/dtolnay/proc-macro2) 1.0.113 | MIT OR Apache-2.0 |
| [pulldown-cmark](https://github.com/raphlinus/pulldown-cmark) 0.13.6 | MIT |
| [pxfm](https://github.com/awxkee/pxfm) 0.2.5 | BSD-3-Clause OR Apache-2.0 |
| [qoi](https://github.com/aldanor/qoi-rust) 0.4.1 | MIT or Apache-2.0 |
| [quick-error](http://github.com/tailhook/quick-error) 2.0.1 | MIT or Apache-2.0 |
| [quick-xml](https://github.com/tafia/quick-xml) 0.42.0 | MIT |
| [quote](https://github.com/dtolnay/quote) 1.0.47 | MIT OR Apache-2.0 |
| [rand](https://github.com/rust-random/rand) 0.9.5 | MIT OR Apache-2.0 |
| [rand](https://github.com/rust-random/rand) 0.10.5 | MIT OR Apache-2.0 |
| [rand_chacha](https://github.com/rust-random/rand) 0.9.0 | MIT OR Apache-2.0 |
| [rand_core](https://github.com/rust-random/rand) 0.9.5 | MIT OR Apache-2.0 |
| [rand_core](https://github.com/rust-random/rand_core) 0.10.1 | MIT OR Apache-2.0 |
| [rayon](https://github.com/rayon-rs/rayon) 1.12.0 | MIT OR Apache-2.0 |
| [rayon-core](https://github.com/rayon-rs/rayon) 1.13.0 | MIT OR Apache-2.0 |
| [read-fonts](https://github.com/googlefonts/fontations) 0.47.0 | MIT OR Apache-2.0 |
| [regex](https://github.com/rust-lang/regex) 1.13.2 | MIT OR Apache-2.0 |
| [regex-automata](https://github.com/rust-lang/regex) 0.4.19 | MIT OR Apache-2.0 |
| [regex-syntax](https://github.com/rust-lang/regex) 0.8.12 | MIT OR Apache-2.0 |
| [resvg](https://github.com/linebender/resvg) 0.51.0 | Apache-2.0 OR MIT |
| [rgb](https://github.com/kornelski/rust-rgb) 0.8.53 | MIT |
| [ring](https://github.com/briansmith/ring) 0.17.14 | Apache-2.0 AND ISC |
| [roxmltree](https://github.com/RazrFalcon/roxmltree) 0.21.3 | MIT OR Apache-2.0 |
| [rustls](https://github.com/rustls/rustls) 0.23.49 | Apache-2.0 OR ISC OR MIT |
| [rustls-pki-types](https://github.com/rustls/pki-types) 1.16.0 | MIT OR Apache-2.0 |
| [rustls-webpki](https://github.com/rustls/webpki) 0.103.17 | ISC |
| [rustversion](https://github.com/dtolnay/rustversion) 1.0.23 | MIT OR Apache-2.0 |
| [ruzstd](https://github.com/KillingSpark/zstd-rs) 0.9.1 | MIT |
| [scopeguard](https://github.com/bluss/scopeguard) 1.2.0 | MIT OR Apache-2.0 |
| [semver](https://github.com/dtolnay/semver) 1.0.28 | MIT OR Apache-2.0 |
| [serde](https://github.com/serde-rs/serde) 1.0.230 | MIT OR Apache-2.0 |
| [serde_core](https://github.com/serde-rs/serde) 1.0.230 | MIT OR Apache-2.0 |
| [serde_derive](https://github.com/serde-rs/serde) 1.0.230 | MIT OR Apache-2.0 |
| [serde_json](https://github.com/serde-rs/json) 1.0.157 | MIT OR Apache-2.0 |
| [sevenz-rust2](https://github.com/hasenbanck/sevenz-rust) 0.30.0 | Apache-2.0 |
| [sha1](https://github.com/RustCrypto/hashes) 0.10.7 | MIT OR Apache-2.0 |
| [sha1](https://github.com/RustCrypto/hashes) 0.11.0 | MIT OR Apache-2.0 |
| [sha2](https://github.com/RustCrypto/hashes) 0.10.9 | MIT OR Apache-2.0 |
| [sha2](https://github.com/RustCrypto/hashes) 0.11.3 | MIT OR Apache-2.0 |
| [simd-adler32](https://github.com/mcountryman/simd-adler32) 0.3.10 | MIT |
| [simdutf8](https://github.com/rusticstuff/simdutf8) 0.1.5 | MIT OR Apache-2.0 |
| [simplecss](https://github.com/linebender/simplecss) 0.2.2 | Apache-2.0 OR MIT |
| [siphasher](https://github.com/jedisct1/rust-siphash) 1.0.6 | MIT OR Apache-2.0 |
| [sirocco](https://github.com/srijs/sirocco) 0.4.3 | MIT OR Apache-2.0 |
| [skrifa](https://github.com/googlefonts/fontations) 0.50.0 | MIT OR Apache-2.0 |
| [slotmap](https://github.com/orlp/slotmap) 1.1.1 | Zlib |
| [smallvec](https://github.com/smallvec/smallvec) 1.16.7 | MIT OR Apache-2.0 |
| [stable_deref_trait](https://github.com/storyyeller/stable_deref_trait) 1.2.1 | MIT OR Apache-2.0 |
| [strict-num](https://github.com/RazrFalcon/strict-num) 0.1.1 | MIT |
| [subtle](https://github.com/dalek-cryptography/subtle) 2.6.1 | BSD-3-Clause |
| [svgtypes](https://github.com/linebender/svgtypes) 0.16.2 | Apache-2.0 OR MIT |
| [syn](https://github.com/dtolnay/syn) 1.0.109 | MIT OR Apache-2.0 |
| [syn](https://github.com/dtolnay/syn) 2.0.119 | MIT OR Apache-2.0 |
| [syn](https://github.com/dtolnay/syn) 3.0.12 | MIT OR Apache-2.0 |
| [synstructure](https://github.com/mystor/synstructure) 0.14.0 | MIT |
| [target-features](https://github.com/calebzulawski/target-features) 0.1.6 | MIT OR Apache-2.0 |
| [thiserror](https://github.com/dtolnay/thiserror) 2.0.27 | MIT OR Apache-2.0 |
| [thiserror-impl](https://github.com/dtolnay/thiserror) 2.0.27 | MIT OR Apache-2.0 |
| [tiff](https://github.com/image-rs/image-tiff) 0.11.3 | MIT |
| [tiny-skia](https://github.com/linebender/tiny-skia) 0.12.0 | BSD-3-Clause |
| [tiny-skia-path](https://github.com/linebender/tiny-skia/tree/master/path) 0.12.0 | BSD-3-Clause |
| [tinystr](https://github.com/unicode-org/icu4x) 0.8.5 | Unicode-3.0 |
| [tinyvec](https://github.com/Lokathor/tinyvec) 1.13.3 | Zlib OR Apache-2.0 OR MIT |
| [tracing](https://github.com/tokio-rs/tracing) 0.1.45 | MIT |
| [tracing-core](https://github.com/tokio-rs/tracing) 0.1.37 | MIT |
| [typed-path](https://github.com/chipsenkbeil/typed-path) 0.13.0 | MIT OR Apache-2.0 |
| [typenum](https://github.com/paholg/typenum) 1.20.1 | MIT OR Apache-2.0 |
| [unicase](https://github.com/seanmonstar/unicase) 2.10.0 | MIT OR Apache-2.0 |
| [unicode-bidi](https://github.com/servo/unicode-bidi) 0.3.18 | MIT OR Apache-2.0 |
| [unicode-ident](https://github.com/dtolnay/unicode-ident) 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 |
| [unicode-script](https://github.com/unicode-rs/unicode-script) 0.5.9 | MIT OR Apache-2.0 |
| [unicode-vo](https://github.com/RazrFalcon/unicode-vo) 0.1.0 | MIT or Apache-2.0 |
| [untrusted](https://github.com/briansmith/untrusted) 0.9.0 | ISC |
| [ureq](https://github.com/algesten/ureq) 3.6.1 | MIT OR Apache-2.0 |
| [ureq-proto](https://github.com/algesten/ureq-proto) 0.7.3 | MIT OR Apache-2.0 |
| [url](https://github.com/servo/rust-url) 2.5.9 | MIT OR Apache-2.0 |
| [usvg](https://github.com/linebender/resvg) 0.51.0 | Apache-2.0 OR MIT |
| [utf8-zero](https://github.com/algesten/utf8-zero) 0.8.1 | MIT OR Apache-2.0 |
| [utf8_iter](https://github.com/hsivonen/utf8_iter) 1.1.0 | Apache-2.0 OR MIT |
| [utf_types](https://github.com/hsivonen/utf_types) 1.0.0 | Apache-2.0 OR MIT |
| [uuid](https://github.com/uuid-rs/uuid) 1.30.0 | Apache-2.0 OR MIT |
| [velopack](https://github.com/velopack/velopack) 0.0.1298 | MIT |
| [web-time](https://github.com/daxpedda/web-time) 1.1.0 | MIT OR Apache-2.0 |
| [webpki-roots](https://github.com/rustls/webpki-roots) 1.0.12 | CDLA-Permissive-2.0 |
| [weezl](https://github.com/image-rs/weezl) 0.1.12 | MIT OR Apache-2.0 |
| [windows](https://github.com/microsoft/windows-rs) 0.61.3 | MIT OR Apache-2.0 |
| [windows](https://github.com/microsoft/windows-rs) 0.62.2 | MIT OR Apache-2.0 |
| [windows-collections](https://github.com/microsoft/windows-rs) 0.2.0 | MIT OR Apache-2.0 |
| [windows-collections](https://github.com/microsoft/windows-rs) 0.3.2 | MIT OR Apache-2.0 |
| [windows-core](https://github.com/microsoft/windows-rs) 0.61.2 | MIT OR Apache-2.0 |
| [windows-core](https://github.com/microsoft/windows-rs) 0.62.2 | MIT OR Apache-2.0 |
| [windows-future](https://github.com/microsoft/windows-rs) 0.2.1 | MIT OR Apache-2.0 |
| [windows-future](https://github.com/microsoft/windows-rs) 0.3.2 | MIT OR Apache-2.0 |
| [windows-implement](https://github.com/microsoft/windows-rs) 0.60.2 | MIT OR Apache-2.0 |
| [windows-interface](https://github.com/microsoft/windows-rs) 0.59.3 | MIT OR Apache-2.0 |
| [windows-link](https://github.com/microsoft/windows-rs) 0.1.3 | MIT OR Apache-2.0 |
| [windows-link](https://github.com/microsoft/windows-rs) 0.2.1 | MIT OR Apache-2.0 |
| [windows-link](https://github.com/microsoft/windows-rs) 0.101.0 | MIT OR Apache-2.0 |
| [windows-numerics](https://github.com/microsoft/windows-rs) 0.2.0 | MIT OR Apache-2.0 |
| [windows-numerics](https://github.com/microsoft/windows-rs) 0.3.1 | MIT OR Apache-2.0 |
| [windows-result](https://github.com/microsoft/windows-rs) 0.3.4 | MIT OR Apache-2.0 |
| [windows-result](https://github.com/microsoft/windows-rs) 0.4.1 | MIT OR Apache-2.0 |
| [windows-strings](https://github.com/microsoft/windows-rs) 0.4.2 | MIT OR Apache-2.0 |
| [windows-strings](https://github.com/microsoft/windows-rs) 0.5.1 | MIT OR Apache-2.0 |
| [windows-sys](https://github.com/microsoft/windows-rs) 0.61.2 | MIT OR Apache-2.0 |
| [windows-sys](https://github.com/microsoft/windows-rs) 0.101.0 | MIT OR Apache-2.0 |
| [windows-threading](https://github.com/microsoft/windows-rs) 0.1.0 | MIT OR Apache-2.0 |
| [windows-threading](https://github.com/microsoft/windows-rs) 0.2.1 | MIT OR Apache-2.0 |
| [writeable](https://github.com/unicode-org/icu4x) 0.6.4 | Unicode-3.0 |
| [xml](https://github.com/kornelski/xml-rs) 0.8.20 | MIT |
| [xml-rs](https://github.com/kornelski/xml-rs) 0.8.29 | MIT |
| [xmlwriter](https://github.com/RazrFalcon/xmlwriter) 0.1.0 | MIT |
| [yoke](https://github.com/unicode-org/icu4x) 0.8.4 | Unicode-3.0 |
| [yoke-derive](https://github.com/unicode-org/icu4x) 0.8.4 | Unicode-3.0 |
| [zerocopy](https://github.com/google/zerocopy) 0.8.66 | BSD-2-Clause OR Apache-2.0 OR MIT |
| [zerocopy-derive](https://github.com/google/zerocopy) 0.8.66 | BSD-2-Clause OR Apache-2.0 OR MIT |
| [zerofrom](https://github.com/unicode-org/icu4x) 0.1.8 | Unicode-3.0 |
| [zerofrom-derive](https://github.com/unicode-org/icu4x) 0.1.8 | Unicode-3.0 |
| [zeroize](https://github.com/RustCrypto/utils) 1.9.2 | Apache-2.0 OR MIT |
| [zeroize_derive](https://github.com/RustCrypto/utils) 1.5.0 | Apache-2.0 OR MIT |
| [zerotrie](https://github.com/unicode-org/icu4x) 0.2.5 | Unicode-3.0 |
| [zerovec](https://github.com/unicode-org/icu4x) 0.11.9 | Unicode-3.0 |
| [zerovec-derive](https://github.com/unicode-org/icu4x) 0.11.7 | Unicode-3.0 |
| [zip](https://github.com/zip-rs/zip2.git) 3.0.0 | MIT |
| [zip](https://github.com/zip-rs/zip2) 9.10.1 | MIT |
| [zlib-rs](https://github.com/trifectatechfoundation/zlib-rs) 0.6.10 | Zlib |
| [zmij](https://github.com/dtolnay/zmij) 1.0.23 | MIT |
| [zopfli](https://github.com/zopfli-rs/zopfli) 0.8.4 | Apache-2.0 |
| [zune-core](https://github.com/etemesi254/zune-image) 0.5.6 | MIT OR Apache-2.0 OR Zlib |
| [zune-inflate](https://github.com/etemesi254/zune-image/tree/dev/crates/zune-inflate) 0.2.56 | MIT OR Apache-2.0 OR Zlib |
| [zune-jpeg](https://github.com/etemesi254/zune-image/tree/dev/crates/zune-jpeg) 0.5.19 | MIT OR Apache-2.0 OR Zlib |

<!-- end -->

The colors of code, the icons in the windows, and the text come from fonts that are part of Windows.

## On the website

[Onest](https://fonts.google.com/specimen/Onest) (SIL Open Font License 1.1), and React, React Router, and Vite (MIT).
The letters of the name come from Oddface, the font of the [Odd family](https://github.com/jasperdevs/odd-suite) (SIL Open
Font License 1.1).
