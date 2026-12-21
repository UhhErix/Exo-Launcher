from __future__ import annotations

import math
import subprocess
import sys
from pathlib import Path

from PIL import Image, ImageDraw

BOX = 64
SHEAR_DEG = 11
ANGLE = math.radians(SHEAR_DEG)
TAN = math.tan(ANGLE)

REPO = Path(__file__).resolve().parent.parent

PAGE = (0, 0, 0)
INK = (255, 255, 255)
INK_HOVER = (232, 232, 232)
TRACK = (44, 44, 44)
KNOB_OFF = (157, 157, 157)
SCALES = (100, 125, 150, 175, 200, 250, 300)


def _n(value: float) -> str:
    return f"{value:.5f}".rstrip("0").rstrip(".")


def _point(x: float, y: float) -> str:
    return f"{_n(x)} {_n(y)}"


class Outline:
    """One closed contour, as SVG commands and points for the Pillow mask."""

    def __init__(self, x: float, y: float):
        self.d = "M" + _point(x, y)
        self.points = [(x, y)]

    def line(self, x, y, compact=False):
        u, v = self.points[-1]
        if compact and y == v:
            self.d += "H" + _n(x)
        elif compact and x == u:
            self.d += "V" + _n(y)
        else:
            self.d += "L" + _point(x, y)
        self.points.append((x, y))

    def arc(self, cx, cy, radius, start, end, ry=None):
        """Angles in degrees, increasing clockwise in screen coordinates."""
        ry = ry or radius
        steps = math.ceil(abs(end - start) / 3)
        for i in range(1, steps + 1):
            t = math.radians(start + (end - start) * i / steps)
            self.points.append((cx + radius * math.cos(t), cy + ry * math.sin(t)))
        self.d += (f"A{_point(radius, ry)} 0 {int(abs(end - start) >= 180)} {int(end > start)} "
                   + _point(*self.points[-1]))

    def cubic(self, p, q, end):
        self.d += "C" + " ".join(_point(*a) for a in (p, q, end))
        start = self.points[-1]
        for i in range(1, 17):
            t = i / 16
            s = 1 - t
            self.points.append(tuple(s**3*a + 3*s*s*t*b + 3*s*t*t*c + t**3*d
                                     for a, b, c, d in zip(start, p, q, end)))


def lettering() -> list[Outline]:
    """Intersect the x arms in the upright 512 layout before applying the shared shear."""
    x, y = 254, 275
    rise, fall = 0.77, 0.73
    k = fall - TAN
    half = 12 / math.hypot(1, k)
    left, right = 210 - rise * (y - 313), 225 - rise * (y - 336)

    def cross(edge, side):
        dy = (edge - x - side * half * (1 + k*k)) / (rise + fall)
        return edge - rise*dy, y + dy

    def end(tip, side):
        return x + fall*tip*49 + side*half*(1 - TAN*k), y + tip*49 - side*half*k

    upper, lower = left + rise * (y - 242), right + rise * (y - 260)
    outer = Outline(106, 168)
    for point in ((197, 168), (197, 191), (130, 191), (130, 240.5), (182, 240.5), (182, 263.5),
                  (130, 263.5), (130, 313), (210, 313), cross(left, -1), end(-1, -1), end(-1, 1),
                  cross(left, 1), (upper, 242)):
        outer.line(*point, compact=True)
    outer.cubic((upper + 25*rise, 217), (321, 210), (357, 210))
    outer.arc(357, 274, 61, -90, 180 + math.degrees(0.74), 64)
    sx, sy = outer.points[-1]
    outer.cubic((sx - 12, sy + 3), (lower + 10*rise, 250), (lower, 260))
    for point in (cross(right, 1), end(1, 1), end(1, -1), cross(right, -1), (225, 336), (106, 336)):
        outer.line(*point, compact=True)
    counter = Outline(357, 233)
    counter.arc(357, 274, 37, -90, 90, 41)
    counter.arc(357, 274, 37, 90, 270, 41)
    return [outer, counter]


WORD_X = TAN * 252 - (106 - 84*TAN + 357 - 22*TAN + math.hypot(61, 64*TAN)) / 2


def wordmark_svg() -> str:
    d = " ".join(path.d + "Z" for path in lettering())
    return (f'<svg xmlns="http://www.w3.org/2000/svg" width="336" height="180" viewBox="0 0 336 180">\n'
            f'<path fill="#ffffff" fill-rule="evenodd" transform="translate(168 90) '
            f'translate({_n(WORD_X)} -253) skewX({-SHEAR_DEG})" d="{d}"/>\n</svg>\n')


def _mask(size: int, outlines: list[Outline], dy: float = 0) -> Image.Image:
    """Sample even-odd spans on a 4×4 grid, excluding the right and bottom edges."""
    px = 4 * size
    rows = [[] for _ in range(px)]
    for outline in outlines:
        points = [(x * px / BOX, (y + dy) * px / BOX) for x, y in outline.points]
        for (x, y), (u, v) in zip(points, points[1:] + points[:1]):
            if y > v:
                x, y, u, v = u, v, x, y
            for row in range(round(y), round(v)):
                rows[row].append(round(x + (row + 0.5 - y) * (u - x) / (v - y)))
    mask = Image.new("L", (px, px))
    draw = ImageDraw.Draw(mask)
    for y, row in enumerate(rows):
        row.sort()
        for a, b in zip(row[::2], row[1::2]):
            if a < b:
                draw.line((a, y, b - 1, y), fill=255)
    return mask.resize((size, size), Image.Resampling.BOX)


def wordmark() -> Image.Image:
    img = Image.new("RGBA", (512, 512), PAGE)
    paths = lettering()
    for path in paths:
        path.points = [(32 + (x - TAN*y + WORD_X) / 8, 32 + (y - 253) / 8) for x, y in path.points]
    img.paste(INK, (0, 0, 512, 512), _mask(512, paths))
    return img


def capsule(w: int, h: int, fill: tuple) -> Image.Image:
    ss = 8
    img = Image.new("RGB", (w * ss, h * ss), PAGE)
    ImageDraw.Draw(img).rounded_rectangle([0, 0, w * ss - 1, h * ss - 1], radius=h * ss / 2, fill=fill)
    return img.resize((w, h), Image.LANCZOS)


def switch(scale: float, on: bool) -> Image.Image:
    """Exo's switch: a white track with a black knob when on, the track gray
    with a muted knob when off."""
    w, h = round(36 * scale), round(20 * scale)
    ss = 8
    img = Image.new("RGB", (w * ss, h * ss), PAGE)
    d = ImageDraw.Draw(img)
    d.rounded_rectangle([0, 0, w * ss - 1, h * ss - 1], radius=h * ss / 2, fill=INK if on else TRACK)
    pad = 2 * scale * ss
    knob = h * ss - 2 * pad
    x = (w * ss - pad - knob) if on else pad
    d.ellipse([x, pad, x + knob, pad + knob], fill=PAGE if on else KNOB_OFF)
    return img.resize((w, h), Image.LANCZOS)


def main() -> None:
    generator = REPO / "native-ui" / "crates" / "exo-kit" / "tools" / "app-icons.mjs"
    subprocess.run(["node", str(generator), *sys.argv[1:]], check=True)
    if "--check" in sys.argv:
        return
    (REPO / "brand" / "exo-wordmark.svg").write_text(wordmark_svg(), encoding="utf-8")
    wordmark().save(REPO / ".github" / "discord" / "exo-logo-512.png", optimize=True)

    ui = REPO / "tools" / "installer" / "ui"
    ui.mkdir(parents=True, exist_ok=True)
    for s in SCALES:
        k = s / 100
        w, h = round(232 * k), round(44 * k)
        for name, img in (
            ("button", capsule(w, h, INK)),
            ("button-hover", capsule(w, h, INK_HOVER)),
            ("switch-on", switch(k, True)),
            ("switch-off", switch(k, False)),
        ):
            # A 256-color palette holds them all: a third of the size.
            img.quantize(256).save(ui / f"{name}-{s}.bmp")
    print(f"setup        {ui} (scales {list(SCALES)})")


if __name__ == "__main__":
    main()
