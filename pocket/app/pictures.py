# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""The Studio's living pictures, after Prismo's (daw/src/ui/pictures.rs), drawn
for a small screen: light on black, one colour a page, and only what's chosen,
turned or sounding lit. Each is a function of the app's Desk, a surface and
a rectangle; nothing here changes anything.
"""
from __future__ import annotations

import math
from collections import OrderedDict

import pygame

from player import BOUNCE, DOTS, ORBITS, PENDULUMS, RAIN, ROWS
from studio import BLEND, HUES, LIGHT, MOTION, PLAYER, SHAPE, SPACE, WAVE, WAVES, shares

NIGHT, WHITE, GREY = (3, 4, 9), (244, 247, 255), (138, 145, 166)
TAU = math.tau
POINTS = 48            # to one turn of the wave


def dim(c, k):
    k = max(0.0, min(1.0, k))
    return tuple(int(NIGHT[i] + (c[i] - NIGHT[i]) * k) for i in range(3))


def tube(surf, pts, c, k=1.0):
    """A lit line: a soft halo with a bright core."""
    if len(pts) > 1:
        pygame.draw.lines(surf, dim(c, .16 * k), False, pts, 7)
        pygame.draw.lines(surf, dim(c, .42 * k), False, pts, 4)
        pygame.draw.lines(surf, dim(tuple((a + b) // 2 for a, b in zip(c, WHITE)), k), False, pts, 2)


def trace(surf, pts, c, k=1.0):
    if len(pts) > 1:
        pygame.draw.lines(surf, dim(c, .22 * k), False, pts, 3)
        pygame.draw.aalines(surf, dim(c, k), False, pts)


def spark(surf, p, c, r=4.0, k=1.0):
    for s, a in ((3.0, .12), (2.0, .26), (1.3, .6)):
        pygame.draw.circle(surf, dim(c, a * k), p, r * s)
    pygame.draw.circle(surf, dim(WHITE, k), p, r * .7)


def grip(surf, p, c):
    pygame.draw.circle(surf, NIGHT, p, 6)
    pygame.draw.circle(surf, c, p, 6, 1)
    pygame.draw.circle(surf, WHITE, p, 2)


def hair(surf, a, b, k=.2):
    pygame.draw.line(surf, dim(WHITE, k), a, b)


def say(surf, font, words, at, c=GREY, side=0):
    """Words centred on a point, or to its right (1) or left (-1)."""
    t = font.render(str(words), True, c)
    surf.blit(t, (at[0] - (t.get_width() // 2 if side == 0 else t.get_width() if side < 0 else 0), at[1] - t.get_height() // 2))


def oval(at, r, flat, n=28):
    return [(at[0] + math.cos(TAU * i / n) * r, at[1] + math.sin(TAU * i / n) * r * flat) for i in range(n + 1)]


def rings(surf, at, t, c, flat, size=46):
    """Rings going out from where a note has just been, t seconds ago."""
    for late in (0, .15):
        u = t - late
        if 0 <= u < .8:
            trace(surf, oval(at, 5 + u * size, flat), c, (1 - u / .8) ** 2)


_layers: OrderedDict = OrderedDict()       # what's been drawn lately, by what it was drawn from
LAYERS = 40                                 # as many as are kept: a few MB


def kept(surf, r, key, paint) -> None:
    """What `paint(surface, rectangle)` draws, drawn once for as long as `key` (all that it depends on) comes round
    again. It fills its rectangle. A page is drawn thirty times a second, and most of it is as it was."""
    key = (r.w, r.h, key)
    layer = _layers.get(key)
    if layer is None:
        layer = pygame.Surface(r.size).convert(surf)
        layer.fill(NIGHT)
        paint(layer, layer.get_rect())
        _layers[key] = layer
        while len(_layers) > LAYERS:
            _layers.popitem(last=False)
    else:
        _layers.move_to_end(key)
    surf.blit(layer, r)


def loud(p) -> float:
    """How loud it all is, in steps finer than can be seen in a picture that swells with it."""
    return round(p.level * 16) / 16


# ---- the pages ----------------------------------------------------------------------------------
def wave(p, surf, r, font, c):
    """Every wave the dial goes through, one behind another; where it is now, lit."""
    lines, now = p.waves.lines, p.waves.now
    if not any(lines) or now is None:
        return
    key = ("wave", p.page, c, p.waves.version, loud(p), *(x.at for x in p.dials()))
    kept(surf, r, key, lambda s, q: _wave(p, s, q, c))


def _wave(p, surf, r, c):
    lines, now = p.waves.lines, p.waves.now
    d, first = p.dials(), p.page == WAVE      # (the others have other dials)
    high, n = r.h * .19 * (1 + .25 * loud(p)), POINTS * 2

    def place(z, w):
        near = z ** 1.15
        y, wide = r.y + r.h * (.2 + .6 * near), r.w * .94 * (.6 + .4 * near)
        k = high * (.6 + .4 * z)
        x0, dx = r.centerx - wide / 2, wide / n
        return [(x0 + dx * j, y - w[j % POINTS] * k) for j in range(n + 1)]
    at, rows, shown = d[0].at, len(lines), False

    def lit():
        pts = place(at, now)
        if first and d[2].at > 0:             # how many voices: the same again, to either side
            for k in (1, 2):
                by = k * (2 + d[2].at * 5)
                for s in (-by, by):
                    pygame.draw.aalines(surf, dim(c, .42 / k), False, [(x + s, y) for x, y in pts])
        tube(surf, pts, c)
        return pts
    for k, w in enumerate(lines):
        z = k / (rows - 1)
        if not shown and z > at:
            lit()
            shown = True
        if w is None:
            continue
        pts = place(z, w)
        if not shown:                         # what's further off is hidden behind it
            pygame.draw.polygon(surf, NIGHT, pts + [(pts[-1][0], r.bottom), (pts[0][0], r.bottom)])
        near = math.exp(-((z - at) * 7) ** 2)
        pygame.draw.aalines(surf, dim(c, (.2 + .14 * z + .3 * near) * (.75 if shown else 1)), False, pts)
    if not shown:
        lit()
    if first and d[3].at > 0:                 # the note below, a slow swell under it all
        trace(surf, [(r.x + r.w * (.04 + .92 * j / 60), r.bottom - 8 - math.sin(TAU * j / 60) * d[3].at * r.h * .045)
                     for j in range(61)], c, .25 + .7 * d[3].at)


def light(p, surf, r, font, c):
    floor, d = r.y + r.h * .9, p.dials()
    x = lambda t: r.x + r.w * (.01 + .98 * t)      # noqa: E731
    kept(surf, r, ("light", c, id(font), loud(p), d[2].at, tuple(p.sound.items())), lambda s, q: _light(p, s, q, font, c))
    hx, hy = x(d[0].at), r.y + r.h * (.86 - .42 * d[1].at)
    for _key, age, _held in p.heard():        # notes push it open
        spread = math.exp(-age * 5) * d[3].at
        if spread > .03:
            spark(surf, (min(x(1), hx + spread * r.w * .3), hy), c, 3, spread)
    hair(surf, (hx, floor), (hx, r.y + 6), .32)
    grip(surf, (hx, hy), c)


def _light(p, surf, r, font, c):
    """All of it but what the notes do."""
    floor, d = r.y + r.h * .9, p.dials()
    x = lambda t: r.x + r.w * (.01 + .98 * t)      # noqa: E731
    y = lambda v: floor - min(1.75, max(0, v)) * r.h * .47      # noqa: E731
    for hz, name in ((100, "100"), (1000, "1k"), (10000, "10k")):
        t = math.log10(hz / 20) / 3
        hair(surf, (x(t), r.y + 6), (x(t), floor), .09)
        say(surf, font, name, (x(t), floor + 9))
    hair(surf, (x(0), floor), (x(1), floor), .25)
    n, pts = 84, []
    for k in range(n + 1):
        t = k / n
        v = p.studio.light(p.sound, 20 * 1000 ** t)
        top = y(v)
        pygame.draw.line(surf, dim(c, .1 + .22 * min(1.4, v) + .4 * loud(p) * min(1, v)), (x(t), floor), (x(t), top))
        rough = d[2].at * 4 * (1 if k % 2 else -1) * min(1, v)     # rougher, the more grit there is
        pts.append((x(t), top + rough))
    tube(surf, pts, c)


def _slope(p, r):
    """Where the shape's corners are, and how it falls between them."""
    d = p.dials()
    left, floor, high, w = r.x + r.w * .02, r.y + r.h * .87, r.h * .7, r.w * .96
    top = left + (.01 + d[0].at * .27) * w
    shoulder = top + (.03 + d[1].at * .24) * w
    hold = shoulder + .14 * w
    end = hold + (.02 + d[3].at * .29) * w
    y = lambda v: floor - v * high      # noqa: E731

    def bend(a, b, n):
        return [(a[0] + (b[0] - a[0]) * i / n, a[1] + (b[1] - a[1]) * (1 - (1 - i / n) ** 3)) for i in range(n + 1)]
    a, b, s, e = (top, y(1)), (shoulder, y(d[2].at)), (hold, y(d[2].at)), (end, floor)
    return left, floor, high, top, shoulder, hold, end, y, bend, a, b, s, e


def shape(p, surf, r, font, c):
    left, floor, _high, top, shoulder, hold, end, y, _bend, a, b, _s, e = _slope(p, r)
    kept(surf, r, ("shape", c, id(font), *(x.at for x in p.dials())), lambda s, q: _shape(p, s, q, font, c))
    at = p.studio.at
    A, D, R = (at(p.sound, f"env_{k}") / 1000 for k in ("attack", "decay", "release"))
    for _key, age, held in p.heard():             # each note, on its way over
        t = min(age, held)
        if t < A:
            q = (left + (top - left) * t / A, floor + (y(1) - floor) * t / A)
        elif t < A + D:
            u = 1 - (1 - (t - A) / D) ** 3
            q = (top + (shoulder - top) * (t - A) / D, a[1] + (b[1] - a[1]) * u)
        else:
            q = (shoulder + (hold - shoulder) * (1 - math.exp(-(t - A - D) * .8)), b[1])
        if age > held:
            u = (age - held) / max(.001, R)
            if u >= 1:
                continue
            q = (hold + (end - hold) * u, q[1] + (floor - q[1]) * (1 - (1 - u) ** 3))
        hair(surf, (q[0], floor), q, .5)
        spark(surf, q, c)
    for q in (a, b, e):
        grip(surf, q, c)


def _shape(p, surf, r, font, c):
    """All of it but the notes on their way over it."""
    left, floor, high, _top, _shoulder, hold, end, y, bend, a, b, s, e = _slope(p, r)
    line = [(left, floor), *bend(a, b, 16), *bend(s, e, 20)]
    seg = 0
    for i in range(int((end - left) // 4)):       # as bright under it as it's loud
        px = left + 2 + i * 4
        while seg + 2 < len(line) and line[seg + 1][0] <= px:
            seg += 1
        (x0, y0), (x1, y1) = line[seg], line[seg + 1]
        py = y0 + (y1 - y0) * min(1, max(0, (px - x0) / max(.01, x1 - x0)))
        pygame.draw.line(surf, dim(c, .07 + .26 * (floor - py) / high), (px, floor), (px, py))
    hair(surf, (left, floor), (r.right - 6, floor), .25)
    hair(surf, (hold, y(1) - 6), (hold, floor), .3)
    say(surf, font, "press", (left + 12, floor + 11), side=1)
    say(surf, font, "let go", (hold + 4, floor + 11), side=1)
    tube(surf, line, c)


def motion(p, surf, r, font, c):
    d = p.dials()
    pivot, long, far = (r.centerx, r.y + r.h * .08), r.h * (.82 - .42 * d[0].at), d[1].at * 1.1
    kind = int(p.studio.at(p.sound, "lfo1_shape"))

    def go(t):
        t %= 1
        return (1 - 4 * abs(t - .5) if kind == 1 else 2 * t - 1 if kind == 2 else 1 - 2 * t if kind == 3 else
                (1 if t < .5 else -1) if kind == 4 else math.sin(TAU * t))
    tip = lambda a, k=1.0: (pivot[0] + math.sin(a) * long * k, pivot[1] + math.cos(a) * long * k)      # noqa: E731
    pygame.draw.aalines(surf, dim(WHITE, .14), False, [tip(1.1 * (i / 15 - 1)) for i in range(31)])
    if far > .01:
        trace(surf, [tip(far * (i / 15 - 1)) for i in range(31)], c, .6)
    for s in (-1, 1):
        pygame.draw.line(surf, c, tip(far * s, .95), tip(far * s, 1.05))
    turn = p.swing
    for k in range(9, 0, -1):                     # where it's just been
        pygame.draw.aaline(surf, dim(c, .22 * (1 - k / 10)), pivot, tip(far * go(turn - k * .018)))
    q = tip(far * go(turn))
    pygame.draw.aaline(surf, WHITE, pivot, q)
    pygame.draw.circle(surf, WHITE, pivot, 2)
    spark(surf, q, c, 5)
    for s in (-1, 1):                             # and over time, trailing off to either side
        pts = [(r.centerx + s * r.w * (.27 + .22 * i / 40), r.centery - go(turn - i / 20) * d[1].at * r.h * .17)
               for i in range(41)]
        for part in range(4):
            tube(surf, pts[part * 10:part * 10 + 11], c, .95 - part * .24)


def space(p, surf, r, font, c):
    echo, room, _t, swirl = (x.at for x in p.dials())
    mid = r.center
    kept(surf, r, ("space", c, room), lambda s, q: _room(s, q, c, room))
    gap = p.studio.echo_beats(p.sound) * 60 / p.transport.bpm
    notes = p.heard() or [(0, p.now % 3, .1)]
    for _key, age, _held in notes[-5:]:           # each note is a ring let go in it, and comes back fainter
        for k in range(5):
            t = age - k * gap
            strong = .7 if k == 0 else echo * .9 ** k * .9
            a = strong * (1 - t / 1.3)
            if t > 0 and a > .02:
                rad = t * r.h * .46
                pts = []
                for i in range(41):
                    u = TAU * i / 40
                    rr = rad * (1 + swirl * .16 * math.sin(u * 5 + p.now * 3))
                    pts.append((mid[0] + math.cos(u) * 1.5 * rr, mid[1] + math.sin(u) * .8 * rr))
                trace(surf, pts, c if k else WHITE, min(1, a * 1.5))
    spark(surf, mid, c, 3 + 4 * p.level)


def _room(surf, r, c, room):
    mid, w, h, end = r.center, r.w * .49, r.h * .48, .8 - .66 * room
    wall = lambda k: pygame.Rect(mid[0] - w * k, mid[1] - h * k, 2 * w * k, 2 * h * k)      # noqa: E731
    n = 4 + int(room * 8)
    for i in range(n):
        pygame.draw.rect(surf, dim(WHITE, .09 + .12 * i / n), wall(1 / (1 + i / n * (1 / end - 1))), 1)
    for x, y in ((-1, -1), (1, -1), (1, 1), (-1, 1)):
        hair(surf, (mid[0] + w * x, mid[1] + h * y), (mid[0] + w * x * end, mid[1] + h * y * end), .16)
    pygame.draw.rect(surf, dim(c, .3), wall(end).inflate(4, 4), 3)
    pygame.draw.rect(surf, c, wall(end), 1)


def blend(p, surf, r, font, c):
    names = tuple(x[0] for x in p.corners)
    kept(surf, r, ("blend", c, id(font), loud(p), tuple(p.light), p.corner, names), lambda s, q: _blend(p, s, q, font, c))


def _blend(p, surf, r, font, c):
    b = r.inflate(-16, -46)
    place = lambda x, y: (b.x + b.w * x, b.y + b.h * y)      # noqa: E731
    at = place(*p.light)
    for i in range(25):
        for j in range(9):
            q = place(i / 24, j / 8)
            far = math.hypot(q[0] - at[0], q[1] - at[1]) / b.h
            near = max(0, 1 - far * 1.4)
            live = loud(p) * near
            pygame.draw.circle(surf, dim(c if near else GREY, .3 + .7 * near), q, 1 + 1.5 * near * near + 2.5 * live)
    for i, s in enumerate(shares(p.light)):
        x, y = i % 2, i // 2
        q = place(x, y)
        trace(surf, [at, q], c, .12 + .88 * s)
        spark(surf, q, c, 2 + 2.5 * s, .3 + .7 * s)
        name = ("> " if i == p.corner else "") + p.corners[i][0]
        say(surf, font, name, (q[0], q[1] + (13 if y else -13)), WHITE if i == p.corner else GREY, -1 if x else 1)
    spark(surf, at, c, 5 + 3 * loud(p))
    pygame.draw.circle(surf, c, at, 11, 1)


def player(p, surf, r, font, c):
    toy, beat, keys = p.player, p.beat(), p.player.keys
    heard = p.heard()

    def ago(key):
        return min((a for k, a, _h in heard if k == key), default=9.0)
    across = lambda k, n: r.x + r.w * (.02 + .96 * (k + .5) / n)      # noqa: E731

    def name(key):
        return p.key_name(key)
    if toy.toy == DOTS:
        steps = toy.steps()
        now = int(beat * (1, 2, 3, 4, 6, 8)[round(toy.at[1] * 5) % 6]) % steps
        w, h = r.w * .96 / steps, r.h * .94 / ROWS
        size = min(w, h) * .34
        for s in range(steps):
            here = p.playing and s == now
            x = r.x + r.w * .02 + w * (s + .5)
            if here:
                trace(surf, [(x, r.y + 2), (x, r.bottom - 2)], c, .6)
            for row in range(ROWS):
                q = (x, r.bottom - r.h * .03 - h * (row + .5))
                if toy.dots[s] >> row & 1:
                    hit = math.exp(-ago(keys[row]) * 6) if here else 0
                    pygame.draw.circle(surf, dim(c, .2 + .6 * hit), q, size)
                    pygame.draw.circle(surf, c, q, size, 1)
                    if hit > .1:
                        spark(surf, q, c, size * .5, hit)
                else:
                    pygame.draw.circle(surf, WHITE if here else dim(GREY, .6), q, 1)
    elif toy.toy == ORBITS:
        mid, n, flat = (r.centerx, r.y + r.h * .53), toy.count(), (r.h * .43) / (r.w * .47)
        far = lambda k: r.w * .47 * (.2 + .8 * (k + 1) / n)      # noqa: E731
        at = lambda rad, t: (mid[0] + math.sin(TAU * t) * rad, mid[1] - math.cos(TAU * t) * rad * flat)      # noqa: E731
        for k in range(n):
            pygame.draw.aalines(surf, dim(WHITE, .17), False, [at(far(k), i / 48) for i in range(49)])
        hair(surf, (mid[0], mid[1] - 6), (mid[0], at(far(n - 1), 0)[1] - 6), .5)
        for k in range(n):
            rad, year = far(k), toy.year(k)
            phase = beat / year % 1
            since = phase * year
            if p.playing:
                rings(surf, at(rad, 0), since * .7, c, .4)
            for j in range(10):
                pygame.draw.aaline(surf, dim(c, (j / 10) ** 2), at(rad, phase - .15 * (1 - j / 10)), at(rad, phase - .15 * (.9 - j / 10)))
            hit = math.exp(-since * 2.5) if p.playing else 0
            spark(surf, at(rad, phase), c, 3 + 2 * hit)
            say(surf, font, name(toy.plays(k)), (mid[0] + 8, at(rad, 0)[1] - 6), c if hit > .2 else GREY, 1)
    elif toy.toy == BOUNCE:
        n, floor, high = toy.count(), r.y + r.h * .86, r.h * .76
        hair(surf, (r.x + 6, floor), (r.right - 6, floor), .3)
        y = lambda v: floor - 4 - v * high      # noqa: E731
        for k in range(n):
            x, (v, bounced) = across(k, n), toy.height(k, beat)
            key = keys[(keys.index(toy.plays(k)) + max(0, bounced - 1)) % ROWS]
            hair(surf, (x, floor), (x, y(1)), .1)
            hair(surf, (x - 6, y(1)), (x + 6, y(1)), .5)
            if bounced:
                rings(surf, (x, floor), ago(key), c, .25)
            spark(surf, (x, y(v)), c, 3.6)
            say(surf, font, name(key), (x, floor + 11), c if bounced and ago(key) < .3 else GREY)
    elif toy.toy == RAIN:
        floor, top = r.y + r.h * .84, r.y + r.h * .03
        for row, key in enumerate(keys):
            q, a = (across(row, ROWS), floor), ago(key)
            pygame.draw.aalines(surf, dim(WHITE, .2), False, oval(q, 19, .26, 20))
            rings(surf, q, a, c, .26, 34)
            say(surf, font, name(key), (q[0], floor + 13), c if a < .3 else GREY)
        if p.playing:
            for key, start, _l, vel in toy.each(beat, beat + 1.5):
                t = 1 - (start - beat) / 1.5
                q = (across(keys.index(key) if key in keys else 0, ROWS), top + (floor - top) * t * t)
                long = 10 + 40 * t
                for j in range(4):
                    pygame.draw.line(surf, dim(c, .9 * (1 - j / 4) ** 2), (q[0], q[1] - long * j / 4), (q[0], q[1] - long * (j + 1) / 4))
                spark(surf, q, c, 1.6 + 1.2 * vel)
    elif toy.toy == PENDULUMS:
        n, pivot = toy.count(), (r.centerx, r.y + r.h * .04)
        hair(surf, pivot, (pivot[0], r.bottom), .3)
        for k in range(n):
            long, turn = r.h * (.92 - .62 * k / max(2, n)), beat / toy.swing(k) % 1
            at = lambda a, L=long: (pivot[0] + math.sin(a) * L, pivot[1] + math.cos(a) * L)      # noqa: E731
            pygame.draw.aalines(surf, dim(WHITE, .1), False, [at(1.05 * (i / 12 - 1)) for i in range(25)])
            q, since = at(1.05 * math.cos(TAU * turn)), (turn - .25) % .5 * toy.swing(k)
            pygame.draw.aaline(surf, dim(c, .45), pivot, q)
            if p.playing:
                rings(surf, at(0), since * .7, c, .4)
            hit = math.exp(-since * 3) if p.playing else 0
            spark(surf, q, c, 3.4 + 2 * hit)
            say(surf, font, name(toy.plays(k)), (at(0)[0] + 8, at(0)[1] - 7), c if hit > .2 else GREY, 1)
    else:
        floor = r.y + r.h * .82
        at = lambda row: (across(row, ROWS), floor)      # noqa: E731
        hair(surf, (r.x + 6, floor), (r.right - 6, floor), .16)
        for row, key in enumerate(keys):
            a = ago(key)
            rings(surf, at(row), a, c, .26, 34)
            pygame.draw.circle(surf, NIGHT, at(row), 4)
            pygame.draw.circle(surf, c if a < .4 else dim(WHITE, .5), at(row), 4, 1)
            say(surf, font, name(key), (at(row)[0], floor + 13), c if a < .3 else GREY)
        step = beat / toy.hop()
        n, t = int(step), min(1, max(0, (step % 1 - .35) / .65))

        def leap(n, t):
            a, b = at(toy.pad(n))[0], at(toy.pad(n + 1))[0]
            up = min(r.h * .74, r.h * .14 + abs(b - a) * .55)
            return a + (b - a) * t, floor - 4 * t * (1 - t) * up
        for k in range(4, 0, -1):
            if n - k >= 0:
                trace(surf, [leap(n - k, i / 16) for i in range(17)], c, .5 * max(0, 1 - (k - 1 + t) / 4.5) ** 1.5)
        if t > 0:
            tube(surf, [leap(n, t * i / 16) for i in range(17)], c, .9)
        spark(surf, leap(n, t), c, 4)


PICTURES = {**dict.fromkeys(WAVES, wave), LIGHT: light, SHAPE: shape, MOTION: motion, SPACE: space, BLEND: blend, PLAYER: player}


def draw(p, surf, rect, font) -> None:
    """On NIGHT, which is what the theme's background is."""
    PICTURES[p.page](p, surf, rect, font, HUES[p.page])
