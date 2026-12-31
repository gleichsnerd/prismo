# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""The opening: Prismo's logo on a board of dots. Light comes in from the left, the prism lights up and splits it,
and the colours roll out over the board and leave the name behind. The app loads behind it; the logo stays, its
sparkles glinting, for as long as that takes. Any button goes straight to the app once it's there.

Everything's drawn on a surface with a pixel for each dot, then blown up and cut into dots, so a frame is a few
small copies and no loop over the dots. The logo is splash.png, which `make splash` draws from brand/.
"""
import logging
import math
import os
import sys
import threading
import time
from pathlib import Path

import pygame

log = logging.getLogger("pocketry")
DOT = 4                                          # the screen's pixels to a dot, and the gap after it
COLS, ROWS = 128, 96
PARTS = ("mark", "name", "big", "small", "dot")  # down splash.png
LENGTH = 3.0
STAY = LENGTH - .3                               # it waits here, before the dots shrink away
AGAIN = 1.8                                      # seconds between glints while it waits
NIGHT, UNLIT = (3, 4, 9), (17, 19, 30)
SPECTRUM = ((255, 92, 138), (255, 158, 100), (255, 226, 120), (120, 240, 176), (110, 200, 255), (170, 130, 255))
HIT, OUT = (53, 34), (72, 34)                    # where light meets the prism, and where it leaves
HEART = (63, 38)                                 # what the colours roll out from
REACH = 100                                      # from there to the board's far corners
SPARKLES = {"big": ((78, 18), 1.62), "small": ((85, 30), 1.78), "dot": ((49, 66), 1.94)}     # its middle, and when


def ease(t: float, start: float, length: float) -> float:
    """0 before `start`, 1 once `length` has passed, and slowing down on the way."""
    x = min(1.0, max(0.0, (t - start) / length))
    return 1 - (1 - x) ** 3


def shade(c, k: float) -> tuple:
    k = min(1.0, max(0.0, k))
    return tuple(int(v * k) for v in c)


def since_start() -> float:
    """Seconds since this process started; 0 where that can't be told."""
    try:
        ticks = float(Path("/proc/self/stat").read_text().rsplit(")", 1)[1].split()[19])
        return time.clock_gettime(time.CLOCK_BOOTTIME) - ticks / os.sysconf("SC_CLK_TCK")
    except (OSError, AttributeError, ValueError, IndexError):
        return 0.0


class Splash:
    def __init__(self):
        sheet = pygame.image.load(str(Path(__file__).with_name("splash.png"))).convert()
        self.parts = {name: sheet.subsurface((0, i * ROWS, COLS, ROWS)) for i, name in enumerate(PARTS)}
        self.board, self.layer, self.light = (pygame.Surface((COLS, ROWS)).convert() for _ in range(3))
        self.large = pygame.Surface((COLS * DOT, ROWS * DOT)).convert()
        self.holes = [self._holes(size) for size in (3, 2, 1)]

    def _holes(self, size: int) -> pygame.Surface:
        """White where a dot shows and black between them."""
        s = pygame.Surface(self.large.get_size()).convert()
        for x in range(0, s.get_width(), DOT):
            s.fill((255, 255, 255), (x, 0, size, size))
            if size == 3:                        # rounded off
                for corner in ((0, 0), (2, 0), (0, 2), (2, 2)):
                    s.set_at((x + corner[0], corner[1]), (120, 120, 120))
        for y in range(DOT, s.get_height(), DOT):
            s.blit(s, (0, y), (0, 0, s.get_width(), DOT))
        return s

    def _add(self, part: str, light=None) -> None:
        """A part of the logo on the board, as lit by a colour or by `self.light`."""
        self.layer.blit(self.parts[part], (0, 0))
        if light is None:
            self.layer.blit(self.light, (0, 0), special_flags=pygame.BLEND_MULT)
        else:
            self.layer.fill(light, special_flags=pygame.BLEND_MULT)
        self.board.blit(self.layer, (0, 0), special_flags=pygame.BLEND_ADD)

    def _rings(self, front: float, inside, k: float) -> None:
        """Rings of the spectrum on `self.light`, the first of them `front` dots out, around a disc of `inside`."""
        self.light.fill((0, 0, 0))
        for i, c in enumerate(SPECTRUM + (inside,)):
            r = int(front - i * 6)
            if r > 0:
                pygame.draw.circle(self.light, shade(c, k) if c is not inside else c, HEART, r)

    def paint(self, surf, t: float, waited: float = 0.0) -> None:
        """The opening `t` seconds in, over all of `surf`, having `waited` at STAY for the app."""
        board = self.board
        board.fill(shade(UNLIT, .35 + .65 * ease(t, 0, .4)))
        front = REACH * 1.4 * min(1.0, max(0.0, (t - .95) / .95))
        if 0 < front < REACH * 1.4:              # the colours passing under everything
            self._rings(front, (0, 0, 0), .34)
            board.blit(self.light, (0, 0), special_flags=pygame.BLEND_ADD)

        fade = 1 - ease(t, 1.2, .5)              # the beam, and what it's split into
        if fade > 0:
            self.layer.fill((0, 0, 0))
            tip = HIT[0] * min(1.0, max(0.0, (t - .15) / .35))
            if tip > 0:
                pygame.draw.line(self.layer, shade((255, 255, 255), fade), (0, 46), (tip, 46 - 12 * tip / HIT[0]), 2)
            far = ease(t, .7, .4)
            if far > 0:
                self.layer.set_clip((OUT[0], 0, int((COLS - OUT[0]) * far) + 1, ROWS))
                for i, c in enumerate(SPECTRUM):
                    top, bottom = 24 + i * 6, 30 + i * 6
                    pygame.draw.polygon(self.layer, shade(c, fade * .85), (OUT, (COLS, top), (COLS, bottom)))
                self.layer.set_clip(None)
            board.blit(self.layer, (0, 0), special_flags=pygame.BLEND_ADD)

        lit = ease(t, .5, .4)                    # the prism, filling from where it was hit
        if lit > 0:
            self.light.fill((0, 0, 0))
            pygame.draw.circle(self.light, (255, 255, 255), HIT, int(62 * lit) + 1)
            self.layer.blit(self.parts["mark"], (0, 0))
            self.layer.blit(self.light, (0, 0), special_flags=pygame.BLEND_MULT)
            board.blit(self.layer, (0, 0), special_flags=pygame.BLEND_MAX)
            flash = 1 - ease(t, .55, .7)
            if flash > 0:
                self._add("mark", shade((255, 255, 255), flash * .6))
        if front > 0:
            self._rings(front, (255, 255, 255), 1)
            self._add("name")
        for name, ((x, y), start) in SPARKLES.items():
            open_ = ease(t, start, .3)
            if open_ > 0:                        # it opens from its middle, and glints
                self.light.fill((0, 0, 0))
                pygame.draw.circle(self.light, (255, 255, 255), (x, y), int(1 + 10 * open_))
                self._add(name)
                since = (waited - (start - 1.62)) % AGAIN if waited > start - 1.62 else t - start - .1
                glint = 1 - ease(since, 0, .5)
                if glint > 0:
                    arm = int(12 * open_)
                    self.layer.fill((0, 0, 0))
                    for a, b in (((x - arm, y), (x + arm, y)), ((x, y - arm), (x, y + arm))):
                        pygame.draw.line(self.layer, shade((255, 244, 230), glint * .7), a, b)
                    board.blit(self.layer, (0, 0), special_flags=pygame.BLEND_ADD)

        gone = max(0.0, (t - STAY) / (LENGTH - STAY))          # the dots shrink away
        if gone > 0:
            board.fill(shade((255, 255, 255), 1 - gone), special_flags=pygame.BLEND_MULT)
        pygame.transform.scale(board, self.large.get_size(), self.large)
        self.large.blit(self.holes[min(2, math.ceil(gone * 2))], (0, 0), special_flags=pygame.BLEND_MULT)
        surf.fill(NIGHT)
        surf.blit(self.large, (0, 0), special_flags=pygame.BLEND_MAX)


def play(app, load):
    """Play the opening while `load()` runs beside it, and return what that made: None if the window was closed.
    What the app had to say as it loaded is said once the opening's over."""
    made, wrong, picture, clock = [], [], Splash(), pygame.time.Clock()

    def work():
        try:
            made.append(load())
        except BaseException as exc:  # it's raised below, where the app can end
            wrong.append(exc)
        made.append(time.monotonic())

    worker = threading.Thread(target=work, name="loading", daemon=True)
    t = waited = 0.0
    skip = closed = False
    began = time.monotonic()
    sys.setswitchinterval(0.001)       # the picture gets its turn promptly
    while True:
        picture.paint(app.canvas, t, waited)
        app._present([app.canvas.get_rect()])
        if worker.ident is None:       # only once there's something to look at
            log.info("opening: on screen %.2f s after Python started", since_start())
            worker.start()
        # what holds a frame up makes the opening wait, not jump
        dt = min(.05, clock.tick(60) / 1000)
        events = pygame.event.get()
        closed = closed or any(e.type == pygame.QUIT for e in events)
        skip = skip or any(ev.kind == "press" for ev in app.input.poll(events, time.monotonic()))
        loaded = not worker.is_alive()
        if loaded and (skip or closed or wrong or t >= LENGTH):
            break
        if waited or t >= STAY and not loaded:
            waited += dt
        t = min(t + dt, LENGTH if loaded else STAY)
    if wrong:
        log.error("loading failed", exc_info=wrong[0])
        app.shutdown()
        raise wrong[0]
    desk, at = made
    log.info("opening: loaded in %.2f s, over in %.2f s", at - began, time.monotonic() - began)
    if closed:
        app.shutdown()
        return None
    said, until = app._toast
    if said and until > at:
        app.toast(said, until - at)
    return desk
