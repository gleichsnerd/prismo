# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""What the buttons do, said with pictures of the buttons.

A hint is a line such as "A put, hold + ^v change   SELECT+<> track": things to do, three spaces apart. In each,
the names of buttons are drawn as the buttons themselves, and < > ^ v as the arms of the pad.
"""
import re
from functools import lru_cache

import pygame

from pictures import NIGHT, WHITE, dim

FACE = ("A", "B", "X", "Y")
WIDE = ("L1", "R1", "L2", "R2", "START", "SELECT", "MENU")
PARTS = re.compile(r"(?<![\w'])(" + "|".join(WIDE + FACE) + r"|[<>^v]+)(?![\w'])")
HIGH, GAP, APART = 13, 4, 9        # a button's height, between it and its words, and between things to do
ARMS = {"<": (-1, 0), ">": (1, 0), "^": (0, -1), "v": (0, 1)}


@lru_cache(512)
def pieces(line: str) -> tuple:
    """A hint as ((kind, words), ...): "key", "pad", "text", or "next" between one thing to do and another."""
    out = []
    for k, item in enumerate(x for x in re.split(r"\s{3,}", line.strip()) if x):
        if k:
            out.append(("next", ""))
        for i, part in enumerate(PARTS.split(item.replace("L1R1", "L1 R1").replace("L2R2", "L2 R2"))):
            if i % 2:
                out.append(("pad" if part[0] in ARMS else "key", part))
            elif part.strip():
                out.append(("text", part.strip()))
    return tuple(out)


def arrow(surf, c, x, y, way, size=3) -> None:
    """A small triangle pointing left, right, up or down."""
    dx, dy = ARMS[way]
    pygame.draw.polygon(surf, c, [(x + dx * size, y + dy * size), (x - dx * (size - 1) + dy * size, y - dy * (size - 1) + dx * size),
                                  (x - dx * (size - 1) - dy * size, y - dy * (size - 1) - dx * size)])


def pad(surf, c, x, y, ways) -> None:
    """The pad, with the arms that are meant lit."""
    for way, (dx, dy) in ARMS.items():
        pygame.draw.rect(surf, c if way in ways else dim(c, .3), (x + dx * 4 - 1, y + dy * 4 - 1, 4, 4))
    pygame.draw.rect(surf, dim(c, .3), (x - 1, y - 1, 4, 4))


@lru_cache(256)
def picture(font, line: str, lit: bool, ground: tuple = NIGHT) -> pygame.Surface:
    """A whole hint, drawn once and kept. `lit` is for what can be done now that SELECT's held."""
    words, edge = dim(WHITE, .78 if lit else .56), dim(WHITE, .95 if lit else .8)
    out, x, was = [], 0, "next"
    for kind, part in pieces(line):
        if kind == "next":
            x, was = x + APART, kind
            continue
        if was != "next":
            x += 2 if was == kind == "key" else GAP
        if kind == "text":
            t = font.render(part, True, words)
            wide = t.get_width()
        elif kind == "key":
            t = font.render(part, True, edge)
            wide = HIGH if part in FACE else t.get_width() + 6
        else:
            t, wide = None, HIGH
        out.append((kind, part, x, wide, t))
        x, was = x + wide, kind
    surf = pygame.Surface((max(1, x), HIGH + 1))
    surf.fill(ground)
    mid = HIGH // 2
    for kind, part, x, wide, t in out:
        if kind == "key":
            pygame.draw.rect(surf, dim(WHITE, .16), (x, 0, wide, HIGH), border_radius=6 if part in FACE else 3)
            pygame.draw.rect(surf, dim(WHITE, .34), (x, 0, wide, HIGH), 1, border_radius=6 if part in FACE else 3)
        if kind == "pad":
            pad(surf, edge, x + mid - 1, mid, part)
        else:
            surf.blit(t, (x + (wide - t.get_width() + 1) // 2, mid - t.get_height() // 2))
    return surf


def hint(surf, font, line: str, x, y, lit: bool = False) -> None:
    """A hint, from x, centred on y."""
    if line:
        t = picture(font, line, lit)
        surf.blit(t, (x, y - HIGH // 2))
