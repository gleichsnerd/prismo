# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""Draws app/splash.png, the logo as the opening screen's dots: a pixel a dot, from brand/make_brand.py's own
shapes. Its parts are one below the other, on black, in the order of splash.PARTS.

    make splash        (in pocket/)
"""
import io
import os
import re
import sys
from pathlib import Path

os.environ.setdefault("PYGAME_HIDE_SUPPORT_PROMPT", "1")
import pygame  # noqa: E402

POCKET = Path(__file__).resolve().parent.parent
PICTURE = POCKET / "app" / "splash.png"
sys.path[:0] = [str(POCKET.parent / "brand"), str(POCKET / "app")]
import make_brand as brand  # noqa: E402
import splash  # noqa: E402

FINE = 8                          # drawn this much larger, then brought down
MARK, NAME = (39.5, 7, .52), (12, 61, .39)       # where each goes, in dots, and dots to one of its units


def tint(part: pygame.Surface, place, box) -> None:
    """The logo's gradient over a white part, corner to corner of `box` (x, y, w, h, in the part's own units).
    pygame's SVG reader gets a gradient wrong once it's scaled, so it's done here."""
    stops = [pygame.Color(c) for c in re.findall(r'stop-color="([^"]+)"', brand.grad("g"))]
    (px, py, k), (bx, by, bw, bh) = place, box
    for x in range(part.get_width()):
        for y in range(part.get_height()):
            at = (((x + .5 - px) / k - bx) / bw + ((y + .5 - py) / k - by) / bh) / 2 * (len(stops) - 1)
            i = min(len(stops) - 2, max(0, int(at)))
            c, lit = stops[i].lerp(stops[i + 1], min(1.0, max(0.0, at - i))), part.get_at((x, y))
            part.set_at((x, y), tuple(a * b // 255 for a, b in zip(c[:3], lit[:3])))


def picture() -> pygame.Surface:
    """What splash.png should be."""
    def at(place, body):
        x, y, k = place
        return f'<g transform="translate({x} {y}) scale({k})">{body}</g>'

    none, big, small = "none", (74, 22, 14), (88, 44, 6)
    parts = {
        "mark": at(MARK, brand.mark("#ffffff", none)),
        "name": at(NAME, brand.wordmark(brand.INK_DARK, none)),
        "big": at(MARK, brand.sparkle(*big, brand.CREAM)),
        "small": at(MARK, brand.sparkle(*small, brand.CREAM)),
        "dot": at(NAME, brand.sparkle(96, 13, 8, "#ffffff")),
    }
    w, h = splash.COLS, splash.ROWS
    out = pygame.Surface((w, h * len(parts)), 0, 24)
    for i, name in enumerate(splash.PARTS):
        svg = (f'<svg xmlns="http://www.w3.org/2000/svg" width="{w * FINE}" height="{h * FINE}" viewBox="0 0 {w} {h}">'
               f'{parts[name]}</svg>')
        large = pygame.Surface((w * FINE, h * FINE), 0, 24)
        large.blit(pygame.image.load(io.BytesIO(svg.encode()), "logo.svg"), (0, 0))
        out.blit(pygame.transform.smoothscale(large, (w, h)), (0, i * h))
    tint(out.subsurface((0, splash.PARTS.index("mark") * h, w, h)), MARK, (14, 30, 64, 54))
    tint(out.subsurface((0, splash.PARTS.index("dot") * h, w, h)), NAME, (88, 5, 16, 16))
    return out


if __name__ == "__main__":
    pygame.image.save(picture(), str(PICTURE))
    print(PICTURE.relative_to(POCKET))
