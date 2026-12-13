#!/usr/bin/env python3
"""Generate FlairCon title art (hero/icon/screenshot) for every game.

Art-first, no slop: one family -- deep night blue, baby sky blue
(#87CEFA), softened fiery orange (#FF8C42) -- big simple shapes,
one motif per game, clean title text. Everything is drawn at 2x
and downscaled so edges stay smooth.

Outputs (declared in each packaging/package.json "images"):
  games/<game>/packaging/files/share/images/{hero.png,icon.png,shot1.png}
    hero 1280x720, icon 512x512, shot1 1280x720 (real gameplay)
  Luanti art is composed from Luanti's own bundled assets and also
  written to games/luanti/images/ (checked in; package.sh copies it
  into the payload, since packaging/files is assembled from Debian).

Luanti art sources (inside the luanti payload):
  share/luanti/games/minetest_game/screenshot.png  (Minetest Game)
  share/luanti/textures/base/pack/logo.png         (Luanti logo)
Licenses: Luanti LGPL-2.1-or-later; its textures/screenshot are
CC-BY-SA-3.0 (see files/share/doc/luanti/copyright in the package).
The composed hero/icon/shot are adaptations of those assets, so
they carry the same CC-BY-SA-3.0 terms with attribution to the
Luanti/Minetest contributors. Ember game art is original (MIT,
like the games).

Run: python3 scripts/make_title_art.py   (needs Pillow)
"""

from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter, ImageFont

ROOT = Path(__file__).resolve().parent.parent
GAMES = ROOT / "games"
SS = 2  # supersample factor

# OpenFiddles palette: baby sky blue + softened fiery orange on night.
NIGHT_TOP = (8, 19, 38)
NIGHT_BOT = (18, 41, 77)
SKY = (135, 206, 250)       # #87CEFA
SKY_DEEP = (74, 144, 217)
EMBER = (255, 140, 66)      # #FF8C42
EMBER_SOFT = (255, 183, 110)
WHITE = (244, 248, 255)
MUTED = (168, 196, 228)
SLATE = (30, 52, 86)

FONT_DIR = Path("/usr/share/fonts/truetype/dejavu")


def font(size, bold=True):
    name = "DejaVuSans-Bold.ttf" if bold else "DejaVuSans.ttf"
    return ImageFont.truetype(str(FONT_DIR / name), size * SS)


def night_bg(w, h, glow=(SKY, EMBER)):
    """Deep-night vertical gradient with two faint color glows."""
    strip = Image.new("RGB", (1, h * SS))
    strip.putdata([tuple(round(NIGHT_TOP[i] + (NIGHT_BOT[i] - NIGHT_TOP[i])
                                * y / (h * SS - 1)) for i in range(3))
                   for y in range(h * SS)])
    img = strip.resize((w * SS, h * SS))
    overlay = Image.new("RGB", img.size, (0, 0, 0))
    d = ImageDraw.Draw(overlay)
    # sky glow top-left, ember glow bottom-right, both very faint
    d.ellipse([-w * SS * 0.35, -h * SS * 0.55, w * SS * 0.45, h * SS * 0.45],
              fill=tuple(c // 6 for c in glow[0]))
    d.ellipse([w * SS * 0.55, h * SS * 0.45, w * SS * 1.3, h * SS * 1.45],
              fill=tuple(c // 7 for c in glow[1]))
    overlay = overlay.filter(ImageFilter.GaussianBlur(90 * SS))
    from PIL import ImageChops
    return ImageChops.add(img, overlay)


def finish(img, w, h):
    return img.resize((w, h), Image.LANCZOS)


def tracked(draw, xy, text, fnt, fill, tracking=10):
    """Draw letter-spaced text; returns width."""
    x, y = xy
    for ch in text:
        draw.text((x, y), ch, font=fnt, fill=fill)
        x += draw.textlength(ch, font=fnt) + tracking * SS
    return x - xy[0] - tracking * SS


def title_block(img, eyebrow, title, tagline, x=84, baseline=578):
    """Eyebrow + big title + tagline, bottom-left. baseline = title bottom."""
    d = ImageDraw.Draw(img)
    d.text((x * SS, (baseline - 118) * SS), title, font=font(104), fill=WHITE)
    tracked(d, ((x + 4) * SS, (baseline - 168) * SS), eyebrow,
            font(30), SKY, tracking=12)
    # ember rule between eyebrow and title
    d.rounded_rectangle([(x + 4) * SS, (baseline - 128) * SS,
                         (x + 76) * SS, (baseline - 120) * SS],
                        radius=4 * SS, fill=EMBER)
    d.text(((x + 4) * SS, (baseline + 22) * SS), tagline,
           font=font(30, bold=False), fill=MUTED)


def tile(draw, cx, cy, size, color, text, text_color):
    half = size / 2
    draw.rounded_rectangle(
        [(cx - half) * SS, (cy - half) * SS, (cx + half) * SS, (cy + half) * SS],
        radius=size * 0.16 * SS, fill=color)
    fnt = font(round(size * 0.34))
    draw.text((cx * SS, cy * SS), text, font=fnt, fill=text_color,
              anchor="mm")


# ------------------------------------------------------------- Ember 2048

def art_2048_hero():
    img = night_bg(1280, 720)
    d = ImageDraw.Draw(img)
    # Merged-tile motif: tiles climb toward the ember 2048 tile.
    tile(d, 810, 228, 215, SKY_DEEP, "512", WHITE)
    tile(d, 1028, 352, 255, SKY, "1024", NIGHT_TOP)
    tile(d, 918, 528, 300, EMBER, "2048", WHITE)
    title_block(img, "EMBER", "2048", "Slide, merge, chase the ember tile.")
    return finish(img, 1280, 720)


def art_2048_icon():
    img = night_bg(512, 512)
    d = ImageDraw.Draw(img)
    tile(d, 128, 128, 196, SKY, "1024", NIGHT_TOP)
    tile(d, 328, 338, 296, EMBER, "2048", WHITE)
    return finish(img, 512, 512)


# ------------------------------------------------------------- Ember Snake

def snake_path(draw, points, width=54):
    """Thick rounded polyline: sky body, lighter head with an eye."""
    pts = [(x * SS, y * SS) for x, y in points]
    draw.line(pts, fill=SKY, width=width * SS, joint="curve")
    for x, y in pts:
        r = width * SS / 2
        draw.ellipse([x - r, y - r, x + r, y + r], fill=SKY)
    hx, hy = pts[-1]
    r = width * SS * 0.72
    draw.ellipse([hx - r, hy - r, hx + r, hy + r], fill=SKY_DEEP)
    er = 11 * SS
    ex, ey = hx + 12 * SS, hy - 13 * SS
    draw.ellipse([ex - er, ey - er, ex + er, ey + er], fill=WHITE)
    pr = 5.5 * SS
    draw.ellipse([ex - pr, ey - pr, ex + pr, ey + pr], fill=NIGHT_TOP)


def ember_dot(draw, cx, cy, r=22):
    draw.ellipse([(cx - r) * SS, (cy - r) * SS, (cx + r) * SS, (cy + r) * SS],
                 fill=EMBER)
    draw.ellipse([(cx - r * 0.38) * SS, (cy - r * 0.38) * SS,
                  (cx + r * 0.38) * SS, (cy + r * 0.38) * SS], fill=EMBER_SOFT)


def art_snake_hero():
    img = night_bg(1280, 720)
    d = ImageDraw.Draw(img)
    # One clean S-path across the right side, embers waiting ahead.
    snake_path(d, [(700, 560), (700, 400), (880, 400), (880, 240),
                   (1080, 240), (1080, 130)])
    ember_dot(d, 1150, 130, 24)
    ember_dot(d, 1080, 520, 18)
    ember_dot(d, 1180, 620, 13)
    title_block(img, "EMBER", "Snake", "Eat embers. Grow. Don't bite yourself.")
    return finish(img, 1280, 720)


def art_snake_icon():
    img = night_bg(512, 512)
    d = ImageDraw.Draw(img)
    snake_path(d, [(130, 400), (130, 270), (270, 270), (270, 140), (370, 140)],
               width=62)
    ember_dot(d, 440, 140, 27)
    return finish(img, 512, 512)


# ------------------------------------------------------------- Ember Mines

def mine(draw, cx, cy, r=34):
    """Ember mine: spiked orange disc, soft core."""
    import math
    for i in range(8):
        a = i * math.pi / 4
        x2, y2 = cx + math.cos(a) * r * 1.45, cy + math.sin(a) * r * 1.45
        draw.line([(cx * SS, cy * SS), (x2 * SS, y2 * SS)],
                  fill=EMBER, width=11 * SS)
        sr = 9
        draw.ellipse([(x2 - sr) * SS, (y2 - sr) * SS,
                      (x2 + sr) * SS, (y2 + sr) * SS], fill=EMBER)
    draw.ellipse([(cx - r) * SS, (cy - r) * SS, (cx + r) * SS, (cy + r) * SS],
                 fill=EMBER)
    draw.ellipse([(cx - r * 0.42) * SS, (cy - r * 0.42) * SS,
                  (cx + r * 0.42) * SS, (cy + r * 0.42) * SS], fill=EMBER_SOFT)


def mines_grid(draw, ox, oy, cell, cols, rows, revealed, flag_at, mine_at):
    gap = cell * 0.09
    for row in range(rows):
        for col in range(cols):
            x, y = ox + col * cell, oy + row * cell
            num = revealed.get((col, row))
            color = (22, 44, 76) if num is not None else SLATE
            draw.rounded_rectangle(
                [(x + gap / 2) * SS, (y + gap / 2) * SS,
                 (x + cell - gap / 2) * SS, (y + cell - gap / 2) * SS],
                radius=cell * 0.14 * SS, fill=color)
            cx, cy = x + cell / 2, y + cell / 2
            if num:
                draw.text((cx * SS, cy * SS), str(num),
                          font=font(round(cell * 0.46)),
                          fill=SKY if num == 1 else EMBER_SOFT, anchor="mm")
            if (col, row) == flag_at:
                draw.line([(cx * SS, (cy + cell * 0.28) * SS),
                           (cx * SS, (cy - cell * 0.30) * SS)],
                          fill=WHITE, width=6 * SS)
                draw.polygon([(cx * SS, (cy - cell * 0.30) * SS),
                              ((cx + cell * 0.34) * SS, (cy - cell * 0.14) * SS),
                              (cx * SS, (cy + cell * 0.02) * SS)], fill=EMBER)
            if (col, row) == mine_at:
                mine(draw, cx, cy, r=cell * 0.30)


def art_mines_hero():
    img = night_bg(1280, 720)
    d = ImageDraw.Draw(img)
    revealed = {(0, 0): 1, (1, 0): 1, (0, 1): 2, (1, 1): 3, (2, 1): 2,
                (3, 2): 1, (4, 3): 1, (0, 3): 0, (1, 3): 1}
    mines_grid(d, 700, 105, 108, 5, 5, revealed, flag_at=(4, 0), mine_at=(2, 2))
    title_block(img, "EMBER", "Mines", "Nine by nine. Ten ember mines. No guessing.")
    return finish(img, 1280, 720)


def art_mines_icon():
    img = night_bg(512, 512)
    d = ImageDraw.Draw(img)
    revealed = {(0, 0): 1, (1, 0): 2, (0, 1): 1, (2, 2): 1}
    mines_grid(d, 56, 56, 133, 3, 3, revealed, flag_at=(2, 0), mine_at=(1, 1))
    return finish(img, 512, 512)


# ------------------------------------------------------------------ Luanti

def luanti_assets():
    base = GAMES / "luanti/packaging/files/share/luanti"
    shot = Image.open(base / "games/minetest_game/screenshot.png").convert("RGB")
    logo = Image.open(base / "textures/base/pack/logo.png").convert("RGBA")
    return shot, logo


def cover(img, w, h):
    scale = max(w / img.width, h / img.height)
    resized = img.resize((round(img.width * scale), round(img.height * scale)),
                         Image.LANCZOS)
    x = (resized.width - w) // 2
    y = (resized.height - h) // 2
    return resized.crop((x, y, x + w, y + h))


def art_luanti_hero():
    shot, logo = luanti_assets()
    # 350x233 source upscaled to hero size: soften honestly, then a
    # night gradient from the left/bottom carries the title.
    img = cover(shot, 1280, 720).filter(
        ImageFilter.UnsharpMask(radius=2, percent=60, threshold=2))
    from PIL import ImageChops
    left = Image.linear_gradient("L").rotate(-90, expand=True).resize((1280, 720))
    left = left.point(lambda v: round(215 * 0.92 * max(0.0, 1 - (255 - v) / 255 * 1280 / 900)))
    bottom = Image.linear_gradient("L").resize((1280, 720))
    bottom = bottom.point(lambda v: round(215 * 0.85 * max(0.0, (v / 255 * 720 - 380) / 340)))
    shade = ImageChops.lighter(left, bottom)
    night = Image.new("RGB", (1280, 720), (6, 14, 28))
    img = Image.composite(night, img, shade)
    big = img.resize((1280 * SS, 720 * SS), Image.LANCZOS)
    mark = logo.resize((132 * SS, 132 * SS), Image.NEAREST)
    big.paste(mark, (84 * SS, 238 * SS), mark)
    title_block(big, "OPEN VOXEL SANDBOX", "Luanti",
                "Build, dig, explore — Minetest Game included.",
                baseline=578)
    return finish(big, 1280, 720)


def art_luanti_icon():
    _, logo = luanti_assets()
    img = night_bg(512, 512)
    mark = logo.resize((400 * SS, 400 * SS), Image.NEAREST)
    img.paste(mark, (56 * SS, 56 * SS), mark)
    return finish(img, 512, 512)


def art_luanti_shot():
    shot, _ = luanti_assets()
    return cover(shot, 1280, 720).filter(
        ImageFilter.UnsharpMask(radius=2, percent=60, threshold=2))


# ------------------------------------------------------------------- main

def save(img, path):
    path.parent.mkdir(parents=True, exist_ok=True)
    img.save(path, optimize=True)
    print(f"  {path.relative_to(ROOT)}  {img.width}x{img.height}  "
          f"{path.stat().st_size} bytes")


def ember_game(name, hero, icon):
    print(name)
    out = GAMES / name / "packaging/files/share/images"
    save(hero(), out / "hero.png")
    save(icon(), out / "icon.png")
    shot = Image.open(GAMES / name / "screenshot.png").convert("RGB")
    save(cover(shot, 1280, 720), out / "shot1.png")


def main():
    ember_game("ember-2048", art_2048_hero, art_2048_icon)
    ember_game("ember-snake", art_snake_hero, art_snake_icon)
    ember_game("ember-mines", art_mines_hero, art_mines_icon)
    print("luanti")
    checked_in = GAMES / "luanti/images"
    payload = GAMES / "luanti/packaging/files/share/images"
    for name, make in [("hero.png", art_luanti_hero),
                       ("icon.png", art_luanti_icon),
                       ("shot1.png", art_luanti_shot)]:
        img = make()
        save(img, checked_in / name)   # source of truth for package.sh
        save(img, payload / name)      # what goes in the .airp now


if __name__ == "__main__":
    main()
