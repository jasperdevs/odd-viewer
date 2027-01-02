"""
Makes the pictures and films of the website and the README from pictures of the real app.

    python scripts/site/pictures.py <folder with the pictures of the app>

The app takes them itself, on a desktop that nobody sees. README.md beside this file says how.

What this adds is the ground with the logo, the shadow, and the mouse. Needs Pillow, numpy, and Playwright.
"""
import base64
import io
import json
import math
import re
import sys
from functools import lru_cache
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw, ImageFilter
from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parents[2]
OUT, DATA = ROOT / "site/public/assets/site", ROOT / "site/src/data/films.json"
SHOTS = Path(sys.argv[1])
SOLID, LIGHT = (0x0A, 0x6F, 0xCB), (0x15, 0x77, 0xD2)  # --brand-solid and --brand-light
FPS, WIDTH, HEIGHT, WIDE = 30, 1200, 800, 1000


def with_corners(picture, radius):
    mask = Image.new("L", (picture.width * 2, picture.height * 2))
    ImageDraw.Draw(mask).rounded_rectangle((0, 0, mask.width - 1, mask.height - 1), radius * 2, fill=255)
    picture = picture.convert("RGBA")
    picture.putalpha(ImageChops.multiply(picture.getchannel("A"), mask.resize(picture.size, Image.Resampling.LANCZOS)))
    return picture


@lru_cache(maxsize=64)
def shot(name, width):
    """A window with the round corners that Windows gives it, as wide as it is needed."""
    picture = with_corners(Image.open(SHOTS / f"{name}.png").convert("RGB"), 16)
    return picture.resize((width, round(width * picture.height / picture.width)), Image.Resampling.LANCZOS)


def put(back, window, at, blur=34):
    shape = window.getchannel("A").point(lambda alpha: 255 if alpha > 200 else alpha)
    shade = Image.new("L", back.size)
    shade.paste(shape.point(lambda alpha: round(alpha * 0.5)), (round(at[0]), round(at[1] + blur * 0.6)))
    back.paste((8, 11, 16), (0, 0), shade.filter(ImageFilter.GaussianBlur(blur * 0.7)))
    back.paste(window.convert("RGB"), tuple(map(round, at)), window.getchannel("A"))


@lru_cache
def pointer(size):
    points = [(1, 1), (1, 17), (4.8, 13.4), (7.3, 19.3), (9.8, 18.2), (7.3, 12.5), (12.5, 12.5)]
    big = Image.new("RGBA", (size * 3, size * 3))
    at = [(x * size * 3 / 21, y * size * 3 / 21) for x, y in points]
    ImageDraw.Draw(big).polygon([(x + size * 0.06, y + size * 0.16) for x, y in at], fill=(0, 0, 0, 110))
    big = big.filter(ImageFilter.GaussianBlur(size * 0.1))
    draw = ImageDraw.Draw(big)
    draw.polygon(at, fill=(0, 0, 0, 255))
    draw.line([*at, at[0], at[1]], fill=(255, 255, 255, 255), width=round(size * 0.19), joint="curve")
    return big.resize((size, size), Image.Resampling.LANCZOS)


class Film:
    """The window on its ground, and a mouse that shows what is pressed. Places are parts of the window."""

    def __init__(self, id, back, start=None):
        self.id, self.back, self.frames, self.still = id, back, [], 0
        self.mouse = self.place(start) if start else None

    def place(self, at):
        height = WIDE * 680 / 940
        return (WIDTH - WIDE) / 2 + at[0] * WIDE, (HEIGHT - height) / 2 + at[1] * height

    def show(self, name, seconds=0.0):
        window = shot(name, WIDE)
        self.base = self.back.copy()
        put(self.base, window, ((WIDTH - WIDE) / 2, (HEIGHT - window.height) / 2))
        return self.hold(seconds) if seconds else self

    def hold(self, seconds, press=0.0):
        shown = self.base.copy()
        if self.mouse:
            x, y = self.mouse
            if press:
                ring, r = Image.new("L", shown.size), 14 + press * 32
                ImageDraw.Draw(ring).ellipse((x - r, y - r, x + r, y + r), fill=round(110 * (1 - press)))
                shown.paste((255, 255, 255), (0, 0), ring)
            arrow = pointer(58)
            shown.paste(arrow, (round(x - 3), round(y - 3)), arrow)
        self.frames.append((shown, seconds))
        return self

    def move(self, at, seconds=0.6):
        start, to, steps = self.mouse, self.place(at), max(2, round(seconds * FPS))
        for step in range(1, steps + 1):
            t = step / steps
            t = t * t * (3 - 2 * t)
            self.mouse = (start[0] + (to[0] - start[0]) * t, start[1] + (to[1] - start[1]) * t)
            self.hold(1 / FPS)
        return self.hold(0.1)

    def press(self):
        for part in (0.15, 0.4, 0.7, 0.95):
            self.hold(1 / FPS, part)
        return self

    def keep(self, seconds):
        """The picture for people who don't want anything to move."""
        self.hold(seconds)
        self.still = len(self.frames) - 1
        return self

    def save(self):
        kept = [list(self.frames[0])]
        for picture, seconds in self.frames[1:]:
            if ImageChops.difference(picture, kept[-1][0]).getbbox():
                kept.append([picture, seconds])
            else:
                kept[-1][1] += seconds
        self.frames[self.still][0].save(OUT / f"{self.id}-still.webp", quality=88, method=6)
        file = OUT / f"{self.id}.webp"
        times = [round(seconds * 1000) for _, seconds in kept]
        more = dict(save_all=True, append_images=[p for p, _ in kept[1:]], duration=times, loop=0, kmin=200, kmax=400)
        kept[0][0].save(file, quality=84, method=4, **(more if len(kept) > 1 else {}))
        print(self.id, sum(times), "ms,", len(kept), "pictures,", file.stat().st_size // 1000, "KB", flush=True)
        return sum(times)


NEXT = (0.967, 0.522)  # The arrow for the next picture, at the right side.
EYE = (0.58, 0.293)  # What is looked at closely.


def film(id, back):
    if id == "photos":
        made = Film(id, back, (0.6, 0.7)).show("photo-1", 0.9).move(NEXT).press()
        made.show("photo-2", 0.9).press().show("photo-3", 0.9).press().show("photo-4").move((0.62, 0.7), 0.5).keep(1.6)
    elif id == "zoom":
        made = Film(id, back, EYE).show("photo-4", 1.0).show("zoom-1").keep(1.4).show("photo-4", 0.4)
    elif id == "pdf":
        made = Film(id, back).show("pdf-1", 1.4).show("pdf-2").keep(2.4)
    elif id == "settings":
        made = Film(id, back, (0.55, 0.62)).show("settings-1", 1.1).move((0.075, 0.268)).press()
        made.show("settings-2").move((0.6, 0.6), 0.5).keep(2.0)
    elif id == "video":
        made = Film(id, back, (0.532, 0.948)).show("video-1").keep(2.0)
    else:
        made = Film(id, back).show(id).keep(2.0)
    return made.save()


FILMS = ("photos", "zoom", "details", "video", "pdf", "document", "code", "table", "zip", "model", "font", "bytes", "settings")


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    logo = re.search(r'fill-rule="evenodd" d="([^"]+)"', (ROOT / "assets/oddviewer.svg").read_text()).group(1)

    def data(kind, content):
        return f"data:{kind};base64,{base64.b64encode(content).decode()}"

    def png(picture):
        file = io.BytesIO()
        picture.save(file, "PNG")
        return file.getvalue()

    # One very large logo, a shade lighter than the ground and cut off at the edge.
    large = f'<svg viewBox="60 60 904 904" style="position:absolute;width:115%;left:34%;top:50%;translate:0 -46%;rotate:14deg" fill="rgb{LIGHT}"><path fill-rule="evenodd" d="{logo}"/></svg>'
    font = next((ROOT / "site/node_modules/@fontsource-variable/onest/files").glob("onest-latin-wght-normal.woff2"))
    name = re.sub(r"<title>.*?</title>", "", (ROOT / "assets/oddviewer-name.svg").read_text(encoding="utf-8"))
    style = f"""<style>@font-face {{ font-family: Onest; src: url({data("font/woff2", font.read_bytes())}); font-weight: 100 900; }}
        body {{ margin: 0; height: 100vh; overflow: hidden; position: relative; background: rgb{SOLID}; color: #fff; font-family: Onest; }}</style>"""

    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(headless=True)

        def draw(width, height, what=""):
            page = browser.new_page(viewport={"width": width, "height": height})
            page.set_content(style + large + what)
            page.evaluate("document.fonts.ready")
            taken = page.screenshot()
            page.close()
            return Image.open(io.BytesIO(taken)).convert("RGB")

        back = draw(WIDTH, HEIGHT)
        # What there is no new picture for stays as it is.
        times = json.loads(DATA.read_text(encoding="utf-8")) if DATA.exists() else {}
        new = [id for id in FILMS if any(SHOTS.glob(f"{dict(photos='photo', settings='settings').get(id, id)}*.png"))]
        times |= {id: film(id, back) for id in new}
        DATA.write_text(json.dumps(times, indent=2) + "\n", encoding="utf-8", newline="\n")

        # A photo in front, a PDF and a video behind it.
        three = draw(2400, 1240)
        put(three, shot("pdf-2", 1059), (70, 70), 60)
        put(three, shot("video-1", 1059), (1270, 70), 60)
        put(three, shot("photo-1", 1239), (580, 291), 60)
        three.save(OUT / "all-three.webp", quality=86, method=6)

        # The windows for the app at work at the top of the website.
        for i, one in enumerate(("photo-1", "photo-2", "video-1", "pdf-2", "code"), 1):
            if (SHOTS / f"{one}.png").exists():
                shot(one, 1880).convert("RGB").save(OUT / f"demo-{i}.webp", quality=88, method=6)

        app = data("image/png", png(shot("photo-1", 1880)))

        def words(width, height):
            unit = width / 1280
            return f"""<div style="position:absolute;left:{70 * unit}px;top:0;height:100%;width:{560 * unit}px;display:grid;align-content:center;gap:{30 * unit}px;font:600 {42 * unit}px/1.25 Onest">
                {name.replace("<svg ", '<svg style="width:100%;height:auto;display:block" ', 1)}
                <div>One free viewer for every file on Windows</div></div>
                <img src="{app}" style="position:absolute;left:{700 * unit}px;top:{height * 0.14}px;width:{940 * unit}px;box-shadow:0 {20 * unit}px {60 * unit}px rgb(8 11 16 / 0.55);border-radius:{8 * unit}px">"""

        draw(1280, 640, words(1280, 640)).save(OUT / "social.png", optimize=True)
        draw(1920, 720, words(1920, 720)).save(ROOT / "assets/readme/banner.webp", quality=90, method=6)
        browser.close()


if __name__ == "__main__":
    main()
