#!/usr/bin/env python3
"""Draw the picture behind the icons in FireCraft's macOS disk image, in the splash screen's style.

Usage: python3 scripts/dmg/background.py     (needs Pillow; run it after changing the picture)
Writes background.png and background@2x.png (for Retina screens) beside this script.

Its layout goes with settings.py: the icons' places, and the window's size.
"""
import math
import pathlib

from PIL import Image, ImageDraw, ImageFont

HERE = pathlib.Path(__file__).resolve().parent
FONT = HERE.parent.parent / "crates/ui-egui/fonts/Ubuntu-Regular.ttf"
W, H = 640, 510
# The icons' middle (settings.py: icon_locations) and the arrow between them.
ICON_Y = 195
ARROW = (258, 382)
# Finder writes the icons' names in black, or in white in Dark Mode. Behind them the sky is
# MIDDLE, on which both can be read (4.5:1 or better).
TOP, MIDDLE = (13, 13, 41), (123, 105, 190)
MIDDLE_FROM = 235
# Drawn this much larger, then reduced, for smooth edges.
OVER = 4


def mix(a, b, t):
    return tuple(round(p + (q - p) * t) for p, q in zip(a, b))


def sky(y):
    t = min(y / MIDDLE_FROM, 1.0)
    return mix(TOP, MIDDLE, t * t * (3 - 2 * t))


def draw(scale):
    k = scale * OVER
    img = Image.new("RGB", (W * k, H * k))
    d = ImageDraw.Draw(img)
    for y in range(H * k):
        d.line([(0, y), (W * k, y)], fill=sky(y / k))

    # Firework bursts: rays of fading sparks, as on the splash screen.
    sparks = Image.new("RGBA", img.size, (0, 0, 0, 0))
    s = ImageDraw.Draw(sparks)
    for cx, cy, r, c in [
        (560, 62, 58, (255, 158, 38)),
        (612, 128, 30, (255, 217, 89)),
        (72, 72, 46, (242, 89, 115)),
        (28, 136, 24, (255, 158, 38)),
    ]:
        for ray in range(28):
            a = ray / 28 * math.tau
            for step in range(0, r, 3):
                x, y = cx + math.cos(a) * step, cy + math.sin(a) * step + step * step / (r * 6)
                q = 1.0
                s.ellipse([(x - q) * k, (y - q) * k, (x + q) * k, (y + q) * k],
                          fill=(*c, round(255 * (1 - step / r))))
    img.paste(sparks, (0, 0), sparks)

    font = ImageFont.truetype(str(FONT), 24 * k)
    d.text((W / 2 * k, 52 * k), "Drag FireCraft onto Applications", font=font, fill=(255, 255, 255), anchor="mm")
    font = ImageFont.truetype(str(FONT), 14 * k)
    d.text((W / 2 * k, 82 * k), "to install it", font=font, fill=(214, 210, 235), anchor="mm")

    # The arrow from FireCraft to Applications.
    x0, x1 = ARROW
    shaft, head, back = 7, 24, 34
    points = [(x0, ICON_Y - shaft), (x1 - back, ICON_Y - shaft), (x1 - back, ICON_Y - head), (x1, ICON_Y),
              (x1 - back, ICON_Y + head), (x1 - back, ICON_Y + shaft), (x0, ICON_Y + shaft)]
    d.polygon([(x * k, y * k) for x, y in points], fill=(255, 190, 90))
    d.ellipse([(x0 - shaft) * k, (ICON_Y - shaft) * k, (x0 + shaft) * k, (ICON_Y + shaft) * k], fill=(255, 190, 90))
    return img.resize((W * scale, H * scale), Image.Resampling.LANCZOS)


def contrast(a, b):
    def light(c):
        return sum(w * (v / 12.92 if v <= 0.04045 else ((v + 0.055) / 1.055) ** 2.4)
                   for w, v in zip((0.2126, 0.7152, 0.0722), (x / 255 for x in c)))
    hi, lo = sorted((light(a), light(b)), reverse=True)
    return (hi + 0.05) / (lo + 0.05)


if __name__ == "__main__":
    for text in ((0, 0, 0), (255, 255, 255)):
        assert contrast(MIDDLE, text) >= 4.5, (text, contrast(MIDDLE, text))
    draw(1).save(HERE / "background.png", dpi=(72, 72), optimize=True)
    draw(2).save(HERE / "background@2x.png", dpi=(144, 144), optimize=True)
