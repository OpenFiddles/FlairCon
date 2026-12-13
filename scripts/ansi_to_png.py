#!/usr/bin/env python3
"""Render an ANSI truecolor frame (from --screenshot) to PNG faithfully."""
import re, sys
from PIL import Image, ImageDraw, ImageFont

src, dst = sys.argv[1], sys.argv[2]
data = open(src, "rb").read().decode("utf-8", "replace")
# strip cursor-home, split lines
data = data.replace("\x1b[H", "")
lines = data.split("\r\n")
if len(lines) == 1:
    lines = data.split("\n")

SGR = re.compile(r"\x1b\[([0-9;]*)m")
cells = []  # rows of (char, fg, bg)
for line in lines:
    row, fg, bg, pos = [], (240, 248, 255), (13, 20, 36), 0
    for m in SGR.finditer(line):
        for ch in line[pos:m.start()]:
            row.append((ch, fg, bg))
        parts = [int(p) if p else 0 for p in m.group(1).split(";")]
        i = 0
        while i < len(parts):
            if parts[i] == 0:
                fg, bg = (240, 248, 255), (13, 20, 36); i += 1
            elif parts[i] in (38, 48) and i + 4 < len(parts) and parts[i + 1] == 2:
                rgb = tuple(parts[i + 2:i + 5])
                if parts[i] == 38: fg = rgb
                else: bg = rgb
                i += 5
            else:
                i += 1
        pos = m.end()
    for ch in line[pos:]:
        if ch not in "\r\n":
            row.append((ch, fg, bg))
    if row:
        cells.append(row)

cols = max(len(r) for r in cells)
rows = len(cells)
CW, CH = 11, 22
img = Image.new("RGB", (cols * CW, rows * CH), (13, 20, 36))
d = ImageDraw.Draw(img)
font = ImageFont.truetype("/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf", 17)
for y, row in enumerate(cells):
    for x, (ch, fg, bg) in enumerate(row):
        d.rectangle([x * CW, y * CH, (x + 1) * CW - 1, (y + 1) * CH - 1], fill=bg)
        if ch != " ":
            d.text((x * CW + 1, y * CH + 2), ch, font=font, fill=fg)
img.save(dst)
print(f"{dst}: {cols}x{rows} cells -> {img.size[0]}x{img.size[1]}px")
