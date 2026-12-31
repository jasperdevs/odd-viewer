"""Draws an icon for every ending that OddViewer opens: the color and the sign say what it is, the word says which.

    python scripts/icons.py      needs Pillow

It reads the endings from src/files.rs, and writes assets/file-icons.res, which goes into the program as it is, and
assets/file-icons.txt with their names. The first name has the icon 1001 (FIRST), and so on.
"""
import io, math, pathlib, re, struct
from PIL import Image, ImageDraw, ImageFont

root = pathlib.Path(__file__).resolve().parents[1]
FIRST, PLAIN, NAMED = 1001, (16, 20, 24), (32, 40, 64, 256)
BOLD, SEMI = "C:/Windows/Fonts/segoeuib.ttf", "C:/Windows/Fonts/seguisb.ttf"

# What it looks like: the color, and the endings. The first one that has an ending counts, and the kind is for the rest.
LOOKS = {
    "camera": ("#0a7d8c", "cr2 cr3 crw nef nrw arw srf sr2 dng raf orf rw2 pef srw x3f erf mrw mef mos iiq 3fr fff rwl kdc dcr gpr raw"),
    "curve": ("#d9591c", "svg svgz eps epsf epsi ps emf wmf emz wmz cdr odg otg dxf dwg sketch fig xd afdesign skp ai storyboard xib"),
    "layers": ("#1f5fbf", "psd psb kra ora clip afphoto procreate afpub af indd blend blend1 xmind"),
    "piano": ("#a63bb0", "mid midi kar rmi"),
    "wave": ("#c2314f", "mod xm it s3m wav wave aif aiff aifc snd au caf"),
    "captions": ("#4b6a88", "srt vtt ass ssa sub lrc lrcx sbv smi srtx tcx ttml dfxp scc cap otio edl fcpxml ffmetadata"),
    "list": ("#b0406a", "m3u m3u8 pls xspf wpl zpl asx"),
    "book": ("#8a5a2b", "epub fb2 fbz mobi azw azw3 prc cbz cbr cb7 cbt"),
    "letter": ("#1c7ec2", "eml emlx mbox msg oft"),
    "person": ("#2f8f8b", "vcf vcard"),
    "calendar": ("#c8452f", "ics ical ifb vcs"),
    "slides": ("#cc4a22", "pptx pptm ppsx ppsm potx potm ppt pps pot odp otp fodp key"),
    "globe": ("#2478cc", "html htm xhtml shtml xht mht mhtml url webloc website webmanifest har rss atom opml torrent"),
    "disc": ("#66707a", "iso vhd vmx vmxf vbox ovf"),
    "database": ("#3b6fa0", "db sqlite sqlite3 db3 parquet sql psql pgsql cql plsql ddl dml prql cypher kql gql sparql rq"),
    "box": ("#a8691f", "apk xpi nupkg whl vsix appx msix msixbundle appxbundle xapk ipa crx deb rpm jar war ear aar"),
    "terminal": ("#30383f", "sh bash zsh fish ksh csh nu elv xonsh bat cmd ps1 psm1 psd1 ps1xml psc1 pssc awk sed expect vbs vbe wsf hta ahk au3 bashrc zshrc fishrc profile bash_profile justfile just procfile"),
    "pin": ("#2e9150", "gpx kml geojson topojson"),
    "flask": ("#4d8f2c", "pdb cif mol sdf xyz fasta fa fna faa fastq fq gff gff3 gtf bed sam nwk newick phy aln"),
    "seal": ("#94751a", "pem crt cer csr pub asc"),
    "cube": ("#d5651c", "scad jscad mtl pov usda gcode gco nc tap cnc ngc prefab unity asset mat meta anim"),
    "spark": ("#7a3fc0", "glsl hlsl wgsl vert frag shader hlsli fx cginc usf comp geom tesc tese rgen rchit metal cg cgfx fxh gdshader compute osl rsl sl vfl psh vsh fsh glslv glslf slang shader_test"),
    "sliders": ("#5a6b5d", "ini cfg conf toml yml yaml env properties reg inf desktop plist editorconfig config props targets manifest user filters lock npmrc yarnrc nvmrc babelrc eslintrc prettierrc stylelintrc dockerignore npmignore eslintignore helmignore gitignore gitattributes tfvars service socket timer mount slice network netdev htaccess htpasswd nginx cnf tnsnames sysctl rules fstab crontab xcconfig entitlements ron kdl hcl tf tfstate bicep nomad"),
    "braces": ("#a07a12", "json jsonc json5 ndjson jsonl hjson cson jsonnet libsonnet edn avsc xml xsd xsl xslt dtd rng rnc wsdl xaml axaml resx tmx rdf ttl nt n3 owl clixml cdxml"),
    "clock": ("#6d6a62", "log out err trace diag changelog todo"),
}
# Code has its sign, and each language its color.
CODE = {
    "#a8461f": "rs swift scala html", "#b58900": "js mjs cjs jsx es es6", "#2b6cb8": "ts tsx cts", "#2f6a9e": "py pyw pyi c h",
    "#1d5f96": "cpp cc cxx hpp hh cppm ixx ipp tpp inl", "#68217a": "cs csx cshtml razor csproj sln slnx", "#c0392b": "java rb erb rake gemspec jsp jspx",
    "#7346c4": "kt kts php php3 php4 php5 phtml phps ex exs hs", "#0a8bb0": "go dart r rmd jl", "#c2417c": "css scss sass less styl pcss postcss",
    "#2f9466": "vue svelte astro lua luau vim nim v", "#d07a12": "zig ml mli asm s elm m mm",
}
KINDS = {  # The color and the sign when nothing above fits
    "PICTURES": ("#0b8f83", "picture"), "VIDEOS": ("#6f4fd6", "video"), "AUDIOS": ("#d23b74", "sound"), "DOCUMENTS": ("#2a6fd4", "document"),
    "TABLES": ("#2c8a45", "table"), "ARCHIVES": ("#c5860c", "archive"), "FONTS": ("#3f4a9e", "font"), "MODELS": ("#d5651c", "cube"),
    "TEXTS": ("#5c6873", "text"), "SOURCES": ("#4a5fa8", "code"),
}
PLAINTEXT = "txt nfo tex bib rst adoc org textile wiki mediawiki creole asciidoc qmd typ sty cls dtx ltx bbl bst aux toc rnw mom troff nroff readme license copying authors notes diff patch po strings stringsdict xliff xlf resw arb".split()
OWN = {"KIND-Picture": KINDS["PICTURES"], "KIND-Video": KINDS["VIDEOS"], "KIND-Sound": KINDS["AUDIOS"], "KIND-PDF": ("#cf3a2e", "pdf"),
       "KIND-Document": KINDS["DOCUMENTS"], "KIND-Table": KINDS["TABLES"], "KIND-Archive": KINDS["ARCHIVES"], "KIND-Font": KINDS["FONTS"],
       "KIND-3Dmodel": KINDS["MODELS"], "KIND-Text": KINDS["TEXTS"], "KIND-Any": ("#0a72cf", "logo")}


def mix(a, b, t):
    a, b = [[int(c[i:i + 2], 16) for i in (1, 3, 5)] for c in (a, b)]
    return tuple(round(x + (y - x) * t) for x, y in zip(a, b))


def sign(im, d, what, color, cx, cy, k, small):
    """White, in a square from -25 to 25."""
    W, X, Y = "#ffffff", lambda x: cx + x * k, lambda y: cy + y * k
    P = lambda *q: [(X(x), Y(y)) for x, y in q]
    box = lambda x, y, a, b: (X(x), Y(y), X(a), Y(b))
    rect = lambda *b, fill=W: d.rectangle(box(*b), fill=fill)
    oval = lambda *b, fill=W: d.ellipse(box(*b), fill=fill)
    soft = lambda *b, r=4, fill=W: d.rounded_rectangle(box(*b), r * k, fill=fill)
    t = 6.5 if small else 5

    def line(*q, w=t):
        d.line(P(*q), fill=W, width=max(1, round(w * k)), joint="curve")
        for x, y in q:
            oval(x - w / 2, y - w / 2, x + w / 2, y + w / 2)

    def word(s, high, font=BOLD, fill=W, y=0):
        d.text((X(0), Y(y)), s, font=ImageFont.truetype(font, max(1, int(high * k))), fill=fill, anchor="mm")

    if what == "picture":
        d.polygon(P((-26, 18), (-8, -8), (3, 7), (10, -1), (26, 18)), fill=W)
        oval(6, -20, 18, -8)
    elif what == "camera":
        soft(-25, -13, 25, 20)
        d.polygon(P((-11, -12), (-7, -21), (7, -21), (11, -12)), fill=W)
        oval(-12, -9, 12, 15, fill=color)
        oval(-6.5, -3.5, 6.5, 9.5)
    elif what == "curve":
        d.arc(box(-18, -14, 18, 34), 180, 360, fill=W, width=round(t * k))
        line((-22, -14), (22, -14), w=3)
        for x, y in ((0, -14), (-16, 12), (16, 12)):
            rect(x - 6, y - 6, x + 6, y + 6)
    elif what == "layers":
        for y, f in ((10, .5), (1, .75), (-8, 1)):
            d.polygon(P((0, y - 13), (25, y), (0, y + 13), (-25, y)), fill=mix(color, "#ffffff", f), outline=color, width=max(1, round(1.6 * k)))
    elif what == "video":
        d.polygon(P((-15, -22), (23, 0), (-15, 22)), fill=W)
    elif what == "sound":
        oval(-20, 6, -2, 21); oval(6, 1, 24, 16)
        rect(-8, -18, -2, 14); rect(18, -23, 24, 9)
        d.polygon(P((-8, -18), (24, -24), (24, -13), (-8, -7)), fill=W)
    elif what == "piano":
        soft(-25, -19, 25, 19, r=3)
        for x in (-8.5, 8.5):
            rect(x - 1.2, -19, x + 1.2, 19, fill=color)
            rect(x - 5, -19, x + 5, 5, fill=color)
    elif what == "wave":
        for n, h in enumerate((8, 18, 25, 13, 21, 9)) if not small else enumerate((10, 24, 14, 20)):
            x = -22.5 + n * (9 if not small else 14)
            line((x, -h + 3), (x, h - 3), w=5 if not small else 7)
    elif what == "captions":
        soft(-26, -19, 26, 19)
        for y, a, b in ((-3, -19, 3), (-3, 9, 19), (8, -19, -8), (8, -2, 19)):
            rect(a, y, b, y + 5, fill=color)
    elif what == "list":
        for y in (-16, -3, 10):
            rect(-24, y, (4 if y < 10 else -4), y + 5.5)
        d.polygon(P((6, 2), (25, 13), (6, 24)), fill=W)
    elif what == "book":
        d.polygon(P((-26, -17), (-2, -11), (-2, 21), (-26, 14)), fill=W)
        d.polygon(P((26, -17), (2, -11), (2, 21), (26, 14)), fill=W)
    elif what == "letter":
        soft(-25, -17, 25, 18, r=3)
        d.line(P((-24, -15), (0, 5), (24, -15)), fill=color, width=round(4.5 * k), joint="curve")
    elif what == "person":
        oval(-10, -24, 10, -4)
        d.pieslice(box(-21, 0, 21, 42), 180, 360, fill=W)
    elif what == "calendar":
        soft(-23, -19, 23, 22, r=3)
        rect(-23, -9, 23, -5.5, fill=color)
        for x in (-12, 12):
            rect(x - 2.5, -25, x + 2.5, -14)
        for x in (-13, 0, 13):
            for y in (2, 12):
                rect(x - 3.5, y - 1, x + 3.5, y + 5, fill=color)
    elif what == "slides":
        rect(-26, -22, 26, -17); rect(-22, -17, 22, 12)
        for x, y in ((-14, 0), (-3, -6), (8, -11)):
            rect(x, y, x + 7, 7, fill=color)
        line((-9, 23), (0, 12), (9, 23), w=4)
    elif what == "globe":
        w = max(1, round((4.5 if small else 3.6) * k))
        d.ellipse(box(-24, -24, 24, 24), outline=W, width=w)
        d.ellipse(box(-11, -24, 11, 24), outline=W, width=w)
        d.line(P((-23, 0), (23, 0)), fill=W, width=w)
        if not small:
            for y in (-12, 12):
                d.line(P((-20, y), (20, y)), fill=W, width=w)
    elif what == "disc":
        oval(-24, -24, 24, 24); oval(-8, -8, 8, 8, fill=color); oval(-3.5, -3.5, 3.5, 3.5)
    elif what == "database":
        rect(-20, -16, 20, 16); oval(-20, 8, 20, 24)
        for y in (-16, -4, 8):
            d.arc(box(-20, y - 8, 20, y + 8), 0, 180, fill=color, width=round(3.4 * k))
        oval(-20, -24, 20, -8)
    elif what == "box":
        rect(-24, -20, 24, -8); rect(-21, -5, 21, 21)
        soft(-8, 0, 8, 5.5, r=2, fill=color)
    elif what == "terminal":
        line((-20, -15), (-4, 0), (-20, 15), w=t + 1); line((3, 16), (21, 16), w=t + 1)
    elif what == "pin":
        oval(-17, -25, 17, 9)
        d.polygon(P((-15.5, -1), (15.5, -1), (0, 25)), fill=W)
        oval(-6.5, -14.5, 6.5, -1.5, fill=color)
    elif what == "flask":
        rect(-10, -25, 10, -20)
        d.polygon(P((-6, -20), (6, -20), (6, -7), (21, 22), (-21, 22), (-6, -7)), fill=W)
        d.polygon(P((-7, 4), (7, 4), (13, 16), (-13, 16)), fill=color)
    elif what == "seal":
        d.polygon(P((-13, 5), (13, 5), (13, 27), (0, 19), (-13, 27)), fill=W)
        oval(-18, -25, 18, 11); oval(-9.5, -16.5, 9.5, 2.5, fill=color)
    elif what == "cube":
        d.polygon(P((0, -25), (22, -13), (0, -1), (-22, -13)), fill=W)
        d.polygon(P((-22, -9), (-2, 2), (-2, 25), (-22, 14)), fill=mix(color, "#ffffff", .78))
        d.polygon(P((22, -9), (2, 2), (2, 25), (22, 14)), fill=mix(color, "#ffffff", .55))
    elif what == "spark":
        for x, y, r in ((-5, 3, 21), (16, -15, 10)):
            d.polygon([(X(x + math.sin(i * math.pi / 4) * (r if i % 2 == 0 else r * .3)), Y(y - math.cos(i * math.pi / 4) * (r if i % 2 == 0 else r * .3))) for i in range(8)], fill=W)
    elif what == "sliders":
        for y, x in ((-15, 9), (0, -10), (15, 4)):
            rect(-24, y - 2, 24, y + 2); oval(x - 7, y - 7, x + 7, y + 7); oval(x - 3, y - 3, x + 3, y + 3, fill=color)
    elif what == "braces":
        word("{ }" if not small else "{}", 46, SEMI, y=-3)
    elif what == "code":
        line((-11, -15), (-24, 0), (-11, 15)); line((11, -15), (24, 0), (11, 15))
        if not small:
            line((5, -19), (-5, 19), w=4)
    elif what == "clock":
        oval(-24, -24, 24, 24)
        d.line(P((0, -15), (0, 1), (11, 9)), fill=color, width=round(5 * k), joint="curve")
    elif what in ("text", "document"):
        rows = [(-16, 23), (-3, 23), (10, 6)] if small else [(-18, 23), (-7, 23), (4, 23), (15, 4)]
        for n, (y, end) in enumerate(rows):
            rect(-23, y - (3 if what == "document" and not n else 0), end, y + (6 if small or what == "document" and not n else 5))
    elif what == "table":
        rect(-24, -19, 24, 19)
        gap = 5 if small else 3.5
        for x in ((0,) if small else (-8, 8)):
            rect(x - gap / 2, -8, x + gap / 2, 14.5, fill=color)
        for y in ((-8, 4) if small else (-9, 3)):
            rect(-19.5, y, 19.5, y + gap, fill=color)
    elif what == "archive":
        for n, y in enumerate(range(-34, 0, 8)):
            rect(-8 if n % 2 else 0, y, 0 if n % 2 else 8, y + 5.5)
        soft(-9, 0, 9, 24); rect(-3.5, 10, 3.5, 19, fill=color)
    elif what == "font":
        word("Aa", 42, SEMI, y=-2)
    elif what == "pdf":
        word("PDF", 26)
    elif what == "logo":
        logo = Image.open(root / "assets/logo/built/app/oddviewer_on_dark.png").convert("RGBA").resize((int(54 * k),) * 2, Image.LANCZOS)
        im.alpha_composite(logo, (int(X(-27)), int(Y(-27))))
    else:
        raise ValueError(what)


def draw(what, color, size, label=""):
    up = 8 if size < 100 else 3
    px, small = size * up, size <= 24
    im = Image.new("RGBA", (px, px))
    d = ImageDraw.Draw(im)
    # The edges of the page are on whole pixels.
    left, right, top, bottom = [round(v * size) * up for v in ((.1, .9, 0, 1) if small else (.12, .88, .02, .98))]
    fold = round(size * .22) * up
    d.rounded_rectangle((left, top, right - 1, bottom - 1), px * .06, fill=color)
    d.rectangle((right - fold, top, right, top + fold), fill=(0, 0, 0, 0))
    d.polygon([(right - fold, top), (right - fold, top + fold), (right - 1, top + fold)], fill=mix(color, "#ffffff", .5))
    if label:
        sign(im, d, what, color, px / 2, px * .43, px / 100 * .84, False)
        room, high = (right - left) * .88, px * (.27 if size > 40 else .3)
        while (f := ImageFont.truetype(BOLD, int(high))).getlength(label) > room:
            high *= .96
        d.text((px / 2, px * .82), label, font=f, fill="#ffffff", anchor="mm")
    else:
        sign(im, d, what, color, px / 2, px * .6, px / 100 * (1.15 if small else 1), small)
    return im.resize((size, size), Image.BOX)


def looks():
    """Every ending with its color and sign, in the order of the lists in the program."""
    lists = dict(re.findall(r'^const (\w+): &str = "(.*?)";', (root / "src/files.rs").read_text("utf-8"), re.S | re.M))
    out = {"pdf": ("#cf3a2e", "pdf")}
    special = {e: (c, w) for w, (c, all_) in reversed(LOOKS.items()) for e in all_.split()}
    language = {e: (c, "code") for c, all_ in CODE.items() for e in all_.split()}
    for name, (color, what) in KINDS.items():
        for e in lists[name].replace("\\", " ").split():
            if e not in out:
                plain = ("#5c6873", "text") if e in PLAINTEXT else None
                usual = KINDS["SOURCES"] if name == "TEXTS" else (color, what)
                # "ts" is a video, "ps" a drawing: the list it is in goes first where a language has the same name.
                out[e] = special.get(e) or (language.get(e) if name in ("TEXTS", "SOURCES") else None) or plain or usual
    return out


def png(im):
    b = io.BytesIO()
    im.quantize(24 if im.width > 64 else 40, method=Image.Quantize.FASTOCTREE).save(b, "PNG", optimize=True)
    return b.getvalue()


if __name__ == "__main__":
    out, shared, last = [struct.pack("<IIHHHHIHHII", 0, 32, 0xffff, 0, 0xffff, 0, 0, 0, 0, 0, 0)], {}, 1000

    def put(kind, number, data):
        out.append(struct.pack("<IIHHHHIHHII", len(data), 32, 0xffff, kind, 0xffff, number, 0, 0x1010, 0x409, 0, 0) + data + b"\0" * (-len(data) % 4))

    def picture(key, make):
        """Equal pictures are kept once."""
        global last
        if key not in shared:
            last += 1
            data = png(make())
            put(3, last, data)
            shared[key] = (last, len(data))
        return shared[key]

    all_ = {**OWN, **looks()}
    for n, (name, (color, what)) in enumerate(all_.items()):
        # A long word can't be read on a small one.
        word = lambda s: name.upper() if s in NAMED and what != "pdf" and not name.startswith("KIND-") and (len(name) < 7 or s > 40) else ""
        rows = [(s, picture((what, color, s, word(s)), lambda: draw(what, color, s, word(s)))) for s in PLAIN + NAMED]
        put(14, FIRST + n, struct.pack("<HHH", 0, 1, len(rows)) + b"".join(struct.pack("<BBBBHHIH", s % 256, s % 256, 0, 0, 1, 32, size, i) for s, (i, size) in rows))
    (root / "assets/file-icons.res").write_bytes(b"".join(out))
    (root / "assets/file-icons.txt").write_text("\n".join(all_) + "\n", "utf-8", newline="\n")
    print(len(all_), "icons,", round(sum(map(len, out)) / 1e6, 2), "MB")
