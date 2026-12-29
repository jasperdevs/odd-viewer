"""Puts several pictures on one sheet, to look at them together: sheet.py out.png width a.png b.png ..."""
import sys, pathlib
from PIL import Image, ImageDraw
out, cols, *files = sys.argv[1:]
cols = int(cols); cell = 1800 // cols; ims = []
for f in files:
    i = Image.open(f).convert("RGB"); i.thumbnail((cell - 8, cell)); ims.append((pathlib.Path(f).stem, i))
rows = [ims[i:i + cols] for i in range(0, len(ims), cols)]
hs = [max(i.height for _, i in r) + 22 for r in rows]
s = Image.new("RGB", (1800, sum(hs)), (255, 0, 255)); d = ImageDraw.Draw(s); y = 0
for r, h in zip(rows, hs):
    for c, (n, i) in enumerate(r):
        s.paste(i, (c * cell + 4, y + 18)); d.text((c * cell + 6, y + 3), n, fill=(255, 255, 255))
    y += h
s.save(out)
