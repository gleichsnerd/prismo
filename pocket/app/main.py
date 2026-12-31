# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""Prismo -- sounds and whole songs in your hands, on Prismo's engines: a tracker's
grid under your thumbs, four dials under the sticks, and a mixer, Prismo's
Studio and Prismo's drums behind them.

    L1 R1    the pages: Song, Grid, Notes, Sound, Mix
    sticks   the four dials along the bottom, whatever page it is
    START    play the part you're in, round and round; on Song, the song from here
    SELECT   held, the other half of the buttons (MENU, "What the buttons do")
    MENU     this track, the song, files and the rest, a tab each

    make run        (in pocket/)
"""
import logging
import sys
import time
from functools import lru_cache
from pathlib import Path

HERE = Path(__file__).resolve().parent
if not (HERE / "pocketry").is_dir():  # running from the repo, not a packaged port
    sys.path.insert(0, str(HERE.parent / "build" / "pocketry"))
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import pygame  # noqa: E402

import akai  # noqa: E402
import flags  # noqa: E402
import caps  # noqa: E402
import kits  # noqa: E402
import models  # noqa: E402
import pictures  # noqa: E402
import prismo_set  # noqa: E402
import starter  # noqa: E402
import tables  # noqa: E402
import check  # noqa: E402
import splash  # noqa: E402
import tapes  # noqa: E402
from desk import CLOSE, GRID, MIX, NOTES, PAGES, SONG, SOUND, WINDOW, Desk, letter  # noqa: E402
from pictures import GREY, WHITE, dim  # noqa: E402
from player import SCALES  # noqa: E402
from studio import WAVES  # noqa: E402

from pocketry.audio.host.mixer import fader_position  # noqa: E402
from pocketry.core import App  # noqa: E402
from pocketry.prismo import instruments  # noqa: E402
from pocketry.core.ui import (Column, Draw, List, Row, TextEntry, component, use_app, use_state, use_theme,  # noqa: E402
                              use_watch)

log = logging.getLogger("pocketry")
HAND = ("LEFT", "DOWN", "UP", "RIGHT", "Y", "B", "X", "A")      # lowest note first
BENT = ("DOWN", "UP", "B", "X", "A")      # those that still play with SELECT held, for the sticks to bend
ARROWS = {"LEFT": "<", "DOWN": "v", "UP": "^", "RIGHT": ">"}
MOVES = {"LEFT": (-1, 0), "RIGHT": (1, 0), "UP": (0, -1), "DOWN": (0, 1)}
SOFT = (190, 196, 212)
LINE, RAISED, SLOT = (44, 48, 64), (15, 18, 30), (30, 34, 47)      # edges, what's under the cursor's track, an empty meter
WARN = (0xff, 0x2d, 0x78)
PAGE_TINT = {SONG: (0xff, 0xe6, 0x00), GRID: (0x19, 0xe8, 0xff), CLOSE: (0x2b, 0xff, 0x9a), SOUND: (0xa6, 0x6b, 0xff),
             MIX: WARN}


# ---- drawing ------------------------------------------------------------------------------------------
_words: dict = {}


def words(surf, font, text, x, y, c, side=1):
    """`say`, remembering what it has drawn: the grids say the same few hundred things over and over."""
    key = (id(font), text, c)
    t = _words.get(key)
    if t is None:
        if len(_words) > 1500:
            _words.clear()
        t = _words[key] = font.render(text, True, c)
    surf.blit(t, (x if side > 0 else x - t.get_width() if side < 0 else x - t.get_width() // 2, y - t.get_height() // 2))


def fit(font, name: str, wide: float) -> str:
    """A name in the room there is: whole, or its first words, or as much of the first as goes in."""
    return _fit(font, name, int(wide))


@lru_cache(1024)
def _fit(font, name, wide):
    said = name
    while font.size(said)[0] > wide and " " in said:
        said = said.rsplit(" ", 1)[0]
    if font.size(said)[0] > wide:
        while said and font.size(said + ".")[0] > wide:
            said = said[:-1]
        said = said.rstrip() + "."
    return said


def strip(surf, font, names, at, right, y, tints) -> int:
    """Names side by side up to `right`, the one at `at` lit and underlined. Gives back where they begin."""
    x = right
    for i in range(len(names) - 1, -1, -1):
        w, on = font.size(names[i])[0], i == at
        words(surf, font, names[i], x, y, tints[i] if on else dim(GREY, .8), -1)
        if on:
            pygame.draw.rect(surf, tints[i], (x - w, y + 8, w, 2))
        x -= w + 11
    return x + 11


def cell_text(d, voice, hits) -> str:
    if voice.drums:
        return " ".join(kits.SHORT[n] for n, _s in hits[:3])
    notes = sorted(hits[0][1].notes)
    if voice.chopped:
        return " ".join(str(n - tapes.FIRST + 1) for n in notes[:3])
    return f"{NOTES[notes[0] % 12]}{notes[0] // 12 - 1}" + (f" +{len(notes) - 1}" if len(notes) > 1 else "")


def frost(d, v) -> str:
    """What to say of a track that's frozen."""
    if v.freezing is not None:
        return f"   freezing {v.freezing}"
    return "" if not v.ready else "   partly frozen" if d.warmed(v) else "   frozen"


@component
def Top(d):
    t = use_theme()

    def watch():
        return d.version, d.music.playing, d.now_part

    def painter(surf, r, states):
        light, small = t.font("lg", "light"), t.font("xs")
        if d.page == SONG:
            title, under = d.app.project_name, f"{len(d.seq.song)} part{'s' * (len(d.seq.song) > 1)}   {d.seq.song_beats() * 60 / d.music.transport.bpm:.0f} s"
        elif d.page == MIX and d.col == 7:
            title, under = "All of it", "echo, room and glue"
        else:
            v = d.voice
            title = v.name + (" *" if v.edited else "")
            under = f"track {v.i + 1}   part {d.part + 1}   pattern {letter(d.pattern_of(v))}" + \
                ("   silent here" if d.muted(v) else "") + frost(d, v)
            if d.page in (GRID, CLOSE) and v.length > WINDOW:
                win = d.row // WINDOW * WINDOW
                under += f"   steps {win + 1}-{min(v.length, win + WINDOW)} of {v.length}"
            if d.page == SOUND:
                k = d.kind()
                under = f"track {v.i + 1}   {'Drums' if v.drums else v.group}   {k}" + ("   getting it..." if v.slot in d.audio.loading else "")
        live = d.page == SONG and d.live.on
        names = ["Live" if live and p == SONG else p for p in PAGES]
        left = strip(surf, small, names, PAGES.index(d.page), r.right, r.y + 8, [PAGE_TINT[p] for p in PAGES])
        clip = surf.get_clip()
        surf.set_clip(pygame.Rect(r.x, r.y - 4, left - r.x - 14, r.h + 4).clip(clip))
        words(surf, light, title, r.x, r.y + 9, WHITE if d.page == SONG or (d.page == MIX and d.col == 7) else d.tint())
        surf.set_clip(clip)
        words(surf, small, under, r.x, r.bottom - 6, GREY)
        if d.page == SOUND and not d.voice.drums:      # its pictures: which there are, and this one's name
            x = r.right
            for view in reversed(d.views()):
                on = view == d.view
                pygame.draw.rect(surf, d.hue(view) if on else dim(GREY, .5), (x - (14 if on else 6), r.bottom - 7, 14 if on else 6, 3))
                x -= (14 if on else 6) + 4
            words(surf, small, d.view, x - 4, r.bottom - 6, d.hue(d.view), -1)
    return Draw(painter, watch=watch, height=40)


def draw_song(d, surf, r, t):
    small, mid = t.font("xs"), t.font("md")
    x0, w, h = r.x + 44, (r.w - 44) / 7, 26
    for v in d.voices:
        x = x0 + v.i * w
        words(surf, small, fit(small, v.name, w - 8), x + 2, r.y + 7, v.tint if v.i == d.col else dim(v.tint, .7))
    many = (r.h - 16) // h
    first = max(0, min(d.part - many // 2, len(d.seq.song) - many))
    now, live = d.now_part, d.live
    if live.on:
        for v in d.voices:                             # who's out, who's about to change
            out, x = live.out(v), x0 + v.i * w
            if live.waiting(v):
                pygame.draw.rect(surf, WHITE, (x, r.y, w - 4, 14), 1)
            elif out:
                pygame.draw.line(surf, WARN, (x, r.y + 7), (x + w - 6, r.y + 7), 2)
    for k in range(first, min(len(d.seq.song), first + many)):
        e, y = d.seq.song[k], r.y + 16 + (k - first) * h
        here = k == d.part
        if k == now:
            pygame.draw.rect(surf, dim(PAGE_TINT[SONG], .22), (r.x, y, r.w, h - 3))
        words(surf, mid, str(k + 1), r.x + 20, y + 11, WHITE if here else GREY, -1)
        if live.on and live.coming == k:               # it's next
            pygame.draw.polygon(surf, PAGE_TINT[MIX], [(r.x + 29, y + 6), (r.x + 38, y + 11), (r.x + 29, y + 16)])
        elif live.on and live.hold == k:               # it goes round
            pygame.draw.circle(surf, PAGE_TINT[MIX], (r.x + 34, y + 11), 5, 2)
        elif e.repeats > 1:
            words(surf, small, f"x{e.repeats}", r.x + 23, y + 12, PAGE_TINT[SONG] if here else dim(PAGE_TINT[SONG], .6))
        for v in d.voices:
            p, x = d.pattern_of(v, k), x0 + v.i * w
            quiet, used = d.muted(v, k), v.used(p)
            box = pygame.Rect(x, y, w - 4, h - 3)
            if used and not quiet:
                pygame.draw.rect(surf, dim(v.tint, .16 if k != now else .34), box)
                pygame.draw.rect(surf, v.tint, (box.x, box.y, 2, box.h))
            else:
                pygame.draw.rect(surf, RAISED, box, 1)
            c = dim(GREY, .5) if quiet or not used else v.tint
            words(surf, mid, letter(p), x + 6, y + 11, c)
            n = v.lanes[0].pattern_length(p)
            if used:                                   # the shape of what's in it
                left, wide = int(x) + 21, 2
                for i, high in enumerate(d.shape(v, p)):
                    if high:
                        pygame.draw.rect(surf, dim(c, .85), (left + i * wide + i // 4, y + 17 - int(high * 13), 2, 3))
            if n % 16:                                 # an odd length is worth knowing about
                words(surf, small, str(n), box.right - 2, y + 5, dim(c, .7), -1)
            if quiet:
                pygame.draw.line(surf, dim(GREY, .7), (x + 22, y + 12), (box.right - 4, y + 12))
            if here and v.i == d.col:
                pygame.draw.rect(surf, WHITE, box, 1)
    if first + many < len(d.seq.song):
        words(surf, small, f"{len(d.seq.song) - first - many} more", r.right, r.bottom - 2, GREY, -1)


_grid: dict = {"key": None, "layer": None, "bars": []}


def draw_grid(d, surf, r, t):
    """The tracks side by side. What doesn't move is drawn once and kept: each step, only where the music has got to is new."""
    win = d.row // WINDOW * WINDOW
    heads = [d.playhead(v) for v in d.voices]
    # the others go by as they play; the one being worked on stays where the cursor is
    bases = [h // WINDOW * WINDOW if h is not None and v.i != d.col else win if win < v.length else 0 for v, h in zip(d.voices, heads)]
    x0, w, top, h = r.x + 24, (r.w - 24) / 7, r.y + 16, (r.h - 16) / WINDOW
    sel = set(d.rows()) if d.mark is not None else ()
    small, mono = t.font("xs"), t.font("sm", "mono")

    def shade(v, hits):
        loud = max(st.velocity * (.55 + .45 * st.chance) for _n, st in hits)
        return dim(GREY, .7) if d.muted(v) else dim(v.tint, .35 + .65 * loud)

    def carried(v):
        """The bar of the note held longest from the steps before these, as bar gives one: [] or [it]."""
        held = v.held_into(d.pattern_of(v), bases[v.i])
        if not held:
            return []
        s, st = max(held, key=lambda one: one[0] + one[1].gate)
        return [(top, top + min(WINDOW, max(.4, s + st.gate - bases[v.i])) * h - 2, shade(v, [(0, st)]))]

    def bar(v, i):
        """The block a step fills for as long as it lasts: (top, bottom, colour), or None."""
        hits, y = v.hits(d.pattern_of(v), bases[v.i] + i), top + i * h
        return (y + 1, y + (1 if v.drums else min(WINDOW - i, max(.4, hits[0][1].gate))) * h - 2, shade(v, hits)) if hits else None

    def cell(v, i, lit=False):
        """One step's words."""
        x, y, hits = x0 + v.i * w, top + i * h, v.hits(d.pattern_of(v), bases[v.i] + i)
        if hits:
            c = WHITE if lit else shade(v, hits)
            words(surf, small if v.drums else mono, cell_text(d, v, hits), x + 6, y + h / 2, c)
            if any(st.comps or st.locks or st.chance < 1 for _n, st in hits):
                pygame.draw.rect(surf, c, (x + w - 9, y + h / 2 - 1, 3, 3))
        elif not lit:
            pygame.draw.rect(surf, dim(GREY, .4 if (bases[v.i] + i) % 4 == 0 else .22), (x + 8, y + h / 2 - 1, 2, 2))

    key = (d.version, d.row, d.col, d.part, d.mark, tuple(bases), tuple(r), id(t))
    if _grid["key"] != key:
        for i in range(WINDOW):
            y = top + i * h
            if i % 4 == 0:
                pygame.draw.rect(surf, RAISED, (r.x, y, r.w, h - 1))
            words(surf, small, str(win + i + 1), x0 - 6, y + h / 2, SOFT if win + i == d.row else dim(GREY, .9 if i % 4 == 0 else .55), -1)
        bars = []
        for v in d.voices:
            x, here = x0 + v.i * w, v.i == d.col
            if here:                                    # its column, so the eye keeps to it
                pygame.draw.rect(surf, dim(v.tint, .3), (x, r.y - 1, w - 3, 14))
                for i in range(min(WINDOW, v.length - bases[v.i])):
                    pygame.draw.rect(surf, dim(v.tint, .24 if bases[v.i] + i in sel else .1 if i % 4 == 0 else .06), (x, top + i * h, w - 3, h - 1))
            words(surf, small, fit(small, v.name, w - 21), x + 4, r.y + 6, v.tint if here else dim(v.tint, .7))
            words(surf, small, letter(d.pattern_of(v)), x + w - 7, r.y + 6, WHITE if here else GREY, -1)
            steps = range(min(WINDOW, v.length - bases[v.i]))
            bars.append(carried(v) + [b for i in steps if (b := bar(v, i))])
            for a, b, c in bars[-1]:
                pygame.draw.rect(surf, dim(c, .26), (x, a, w - 3, max(h - 3, b - a)))         # (the words need a whole step)
                pygame.draw.rect(surf, c, (x, a, 2, max(2, b - a)))
            for i in steps:
                cell(v, i)
        _grid.update(key=key, layer=surf.subsurface(r).copy(), bars=bars)
    else:
        surf.blit(_grid["layer"], r)
    for v, head in zip(d.voices, heads):
        i = -1 if head is None else head - bases[v.i]
        if 0 <= i < WINDOW:
            x, y = x0 + v.i * w, top + i * h
            on = [c for a, b, c in _grid["bars"][v.i] if a < y + h - 2 and b > y + 2]        # what's sounding there
            pygame.draw.rect(surf, dim(on[-1], .62) if on else dim(v.tint, .2), (x, y, w - 3, h - 1))
            cell(v, i, True)
    i = d.row - bases[min(d.col, 6)]
    if 0 <= i < WINDOW:
        pygame.draw.rect(surf, WARN if d.hands and d.writing else WHITE, (x0 + min(d.col, 6) * w - 1, top + i * h - 1, w - 2, h + 1), 1)


def note_rows(d) -> list:
    """What the roll's rows are: pads, or the notes of the key and any others the pattern has."""
    v = d.voice
    if v.drums:
        return [kits.FIRST + n for n in range(16)]
    used = {n for st in v.lanes[0].steps[:v.length] if st.on for n in st.notes}
    return sorted(set(d.keys(v)) | used)


def draw_close(d, surf, r, t):
    small, v = t.font("xs"), d.voice
    x0, rows = r.x + 62, note_rows(d)
    many = min(len(rows), 15)
    w, h = (r.w - 62) / WINDOW, r.h / many
    at = v.lane if v.drums else rows.index(d.pitch) if d.pitch in rows else 0
    d.look_at_notes(rows, many)
    d.bottom = max(0, min(len(rows) - many, min(max(d.bottom, at - many + 1), at)))
    shown = rows[d.bottom:d.bottom + many]
    y_of = {n: r.bottom - (i + 1) * h for i, n in enumerate(shown)}
    win, head = d.row // WINDOW * WINDOW, d.playhead(v)
    sel = set(d.rows()) if d.mark is not None else ()
    for i, n in enumerate(shown):
        y, root = y_of[n], not v.drums and n % 12 == d.key
        if root or (v.drums and i % 4 == 0):
            pygame.draw.rect(surf, RAISED, (x0, y, r.right - x0, h - 1))
        on = d.bottom + i == at
        words(surf, small, kits.PADS[n - kits.FIRST] if v.drums else d.key_name(n), x0 - 7, y + h / 2,
              v.tint if on else SOFT if root else dim(GREY, .8), -1)
        pygame.draw.line(surf, (22, 25, 37), (x0, y + h - 1), (r.right, y + h - 1))
    for i in range(WINDOW):
        x, s = x0 + i * w, win + i
        pygame.draw.line(surf, (44, 48, 64) if i % 4 == 0 else (20, 23, 34), (x, r.y), (x, r.bottom))
        if s == head:
            pygame.draw.rect(surf, dim(v.tint, .2), (x, r.y, w, r.h))
        if s in sel:
            pygame.draw.rect(surf, dim(v.tint, .16), (x, r.y, w, r.h))
        if s >= v.length:
            pygame.draw.rect(surf, (8, 9, 15), (x + 1, r.y, w, r.h))
    p, off = d.pattern_of(v), [0, 0]

    def shade(st):
        return dim(GREY, .7) if d.muted(v) else dim(v.tint, (.35 + .65 * st.velocity) * (.5 + .5 * st.chance))

    for s, st in v.held_into(p, win):                  # begun on the steps before these, and still going
        for key in st.notes:
            if key in y_of:
                pygame.draw.rect(surf, shade(st), (x0, y_of[key] + 1, min(r.right - x0, max(3, (s + st.gate - win) * w - 1)), h - 3))
            else:
                off[key > shown[-1]] += 1
    for s in range(win, min(v.length, win + WINDOW)):
        for _n, st in v.hits(p, s):
            c = shade(st)
            for key in st.notes:
                x = x0 + (s - win) * w
                if key not in y_of:
                    off[key > shown[-1]] += 1
                    continue
                y, times = y_of[key], int(st.comps.get("repeat", 1))
                wide = w - 2 if v.drums else min(r.right - x - 1, max(5, st.gate * w - 2))
                for k in range(times):
                    pygame.draw.rect(surf, c, (x + 1 + k * (w - 1) / times, y + 1, max(2, (w - 1) / times - 1) if times > 1 else wide, h - 3))
                if st.locks or [k for k in st.comps if k != "repeat"]:
                    pygame.draw.rect(surf, WHITE, (x + 3, y + 3, 3, 3))
    for k, y, word in ((1, r.y + 7, "above"), (0, r.bottom - 8, "below")):
        if off[k]:
            words(surf, small, f"{off[k]} {word}", r.right - 3, y, WHITE, -1)
    y = y_of[shown[at - d.bottom]]
    pygame.draw.rect(surf, WARN if d.hands and d.writing else WHITE, (x0 + (d.row - win) * w, y - 1, w + 1, h + 1), 1)


def draw_pads(d, surf, r, t):
    """The kit: sixteen pads, lit as they're hit."""
    v = d.voice
    kick, kit = d.audio.engine.slot("kick").index, d.audio.engine.slot("kit").index

    def pad(surf, r, n, hit):
        w, h = r.w / 4, r.h / 4
        x, y = r.x + n % 4 * w, r.bottom - (n // 4 + 1) * h
        box, on = pygame.Rect(x + 3, y + 3, w - 6, h - 6), n == v.pad
        pygame.draw.rect(surf, dim(v.tint, .06 + .5 * hit), box)
        pygame.draw.rect(surf, v.tint if on else (44, 48, 64), box, 2 if on else 1)
        words(surf, t.font("sm"), kits.PADS[n], box.x + 8, box.y + 12, WHITE if on else SOFT)
        # its shape: how fast it dies away, brighter with more tone
        val = lambda k: v.sound.get(f"p{n + 1}_{k}", d.kit_specs[f"p{n + 1}_{k}"].default)      # noqa: E731
        long, high = min(1.0, .15 + val("decay") ** .5 * .6), (h - 34) * (.55 + .45 * (val("tune") + 24) / 48)
        pts = [(box.x + 8 + k / 20 * (w - 24), box.bottom - 6 - high * max(0.0, 1 - k / 20 / long) ** 2) for k in range(21)]
        pygame.draw.aalines(surf, dim(v.tint, .4 + .6 * max(hit, .4 * on)), False, pts)

    def quiet(surf, r):
        for n in range(16):
            pad(surf, r, n, 0.0)
    pictures.kept(surf, r, ("pads", v.pad, v.tint, id(t), tuple(v.sound.items())), quiet)
    for n in range(16):
        hit = max(0.0, min(1.0, d.audio.engine.readout(kick if n == 0 else kit, n)))
        if hit > .004:
            pygame.draw.rect(surf, pictures.NIGHT, pygame.Rect(r.x + n % 4 * r.w / 4 + 3, r.bottom - (n // 4 + 1) * r.h / 4 + 3, r.w / 4 - 6, r.h / 4 - 6))
            pad(surf, r, n, hit)


_shapes: dict = {}


def tape_shape(sound, wide: int) -> list:
    """How loud a recording is along its length, looked at here and there."""
    got = _shapes.get(id(sound))
    if got is None or len(got) != wide:
        if len(_shapes) > 30:
            _shapes.clear()
        n = len(sound.data)
        got = _shapes[id(sound)] = [max((abs(sound.data[min(n - 1, int((i + k / 24) / wide * n))]) for k in range(24)), default=0.0) for i in range(wide)]
    return got


def draw_tape(d, surf, r, t):
    """A recording: its shape along the middle, its pieces, and what's playing lit."""
    v, small, c = d.voice, t.font("xs"), d.tint()
    source = v.source
    kept = d.tapes.kept.get(d.tapes.key(source, d.app.resolve))
    mid, high = r.centery - 6, r.h * .4
    on = [k for k, age, held in d.heard() if age <= held + .3]
    if kept is None:
        pygame.draw.line(surf, dim(c, .4), (r.x, mid), (r.right, mid))
        words(surf, small, "Getting it..." if v.slot in d.audio.loading else "", r.centerx, mid - 14, GREY, 0)
        return
    if source["kind"] != "mine":                     # the recording that's nearest what's playing
        note = on[-1] if on else 60
        zone = min(kept, key=lambda z: (not z.lo <= note <= z.hi, abs(z.root - note)))
        sound, said = zone.sound, f"{len(kept)} recordings   this one's {d.key_name(round(zone.root))}"
    else:
        sound = kept
        said = f"{kept.seconds:.1f} s   " + (f"{len(source['chops'])} pieces" if source.get("chops") else f"it sounds {d.key_name(round(source.get('note', 60)))}")
    wide = r.w // 2
    lit = c if on else dim(c, .55)
    for i, x in enumerate(tape_shape(sound, wide)):
        y = max(1, min(1.0, x * 1.3) ** .7 * high)
        pygame.draw.line(surf, lit, (r.x + i * 2, mid - y), (r.x + i * 2, mid + y))
    begun = v.sound.get("start", 0.0) / max(.01, sound.seconds)
    if begun > .003:
        pygame.draw.rect(surf, pictures.NIGHT, (r.x, r.y, r.w * min(1, begun), r.h))
        pygame.draw.line(surf, WHITE, (r.x + r.w * begun, r.y + 8), (r.x + r.w * begun, r.bottom - 22))
    for i, at in enumerate(source.get("chops") or ()):
        x = r.x + r.w * at / max(.01, sound.seconds)
        here = tapes.FIRST + i in on
        pygame.draw.line(surf, WHITE if here else GREY, (x, r.y + 10), (x, r.bottom - 24), 2 if here else 1)
        words(surf, small, str(i + 1), x + 3, r.y + 8, WHITE if here else GREY)
    if source.get("hold"):
        for a in (.35, .85):
            pygame.draw.line(surf, WHITE, (r.x + r.w * a, mid - high), (r.x + r.w * a, mid + high))
        words(surf, small, "goes round", r.x + r.w * .6, r.bottom - 26, GREY, 0)
    words(surf, small, said, r.x, r.bottom - 8, GREY)


def draw_knobs(d, surf, r, t):
    """An Akai plugin or one of Prismo Instruments: all its controls, four to a row, the four the sticks turn lit."""
    v, small, c = d.voice, t.font("xs"), d.tint()
    p, at = d.plugin(), d.knobs()
    if v.model:
        specs, pages = d.model_specs[v.model], models.pages(v.model)
    elif p is not None:
        pages = p.pages
    else:
        words(surf, small, "It isn't on this machine" if d.rack.known.is_set() else "Looking for it...", r.centerx, r.centery, GREY, 0)
        return
    rows, high = max(1, r.h // 32), 32
    top = max(0, min(len(pages) - rows, at - rows // 2))
    for k, four in enumerate(pages[top:top + rows]):
        y, on = r.y + k * high, top + k == at
        if on:
            pygame.draw.rect(surf, (14, 16, 27), (r.x, y, r.w, high - 3))
            pygame.draw.line(surf, c, (r.x, y), (r.x, y + high - 4), 2)
        for i, (n, dial) in enumerate(zip(four, models.dials(specs, v.model, v.sound, top + k) if v.model else akai.dials(p, v.sound, top + k))):
            x, wide = r.x + 8 + i * r.w / 4, r.w / 4 - 18
            clip = surf.get_clip()
            surf.set_clip(pygame.Rect(x, y, wide, high).clip(clip))
            words(surf, small, dial.name, x, y + 8, SOFT if on else dim(GREY, .9))
            surf.set_clip(clip)
            pygame.draw.line(surf, (38, 42, 56), (x, y + 21), (x + wide, y + 21), 3)
            pygame.draw.line(surf, c if on else dim(c, .5), (x, y + 21), (x + wide * dial.at, y + 21), 3)


SENDS = {"Echo": ("send_a", "Space"), "Room": ("send_b", "Light")}      # each with its colour, a picture's


def draw_mix(d, surf, r, t):
    small, w = t.font("xs"), r.w / 8
    top, tall = r.y + 38, r.h - 90
    for i in range(8):
        x, here = r.x + i * w, i == d.col
        box = pygame.Rect(x + 2, r.y, w - 4, r.h)
        c = WHITE if i == 7 else d.voices[i].tint
        if here:
            pygame.draw.rect(surf, dim(c, .1), box)
            pygame.draw.rect(surf, c, (box.x, box.y, box.w, 2))
        words(surf, small, "All of it" if i == 7 else fit(small, d.voices[i].name, box.w - 9), box.x + 5, r.y + 12, c if here else dim(c, .75))
        rail, slots, wide = box.x + 15, box.x + 28, 9
        if i == 7:                                   # it has no fader: it's only as loud as they are
            slots, wide = box.x + 8, 20
        else:
            pygame.draw.rect(surf, SLOT, (rail - 1, top, 3, tall))
        if i == 7:
            got = [min(1.0, x_) for x_ in d.outlet.peaks()]
            place, off, solo = None, False, False
        else:
            v = d.voices[i]
            place = fader_position(d._ch(v, "level"))
            got = [max(m) for m in zip(*(d.audio.mixer.strip(s).meter() for s in v.strips))]
            off, solo = d._ch(v, "mute") > .5, d._ch(v, "solo") > .5
        for k, m in enumerate(got[:2]):
            m = max(0.0, min(1.0, m)) ** .5
            pygame.draw.rect(surf, SLOT, (slots + k * (wide + 2), top, wide, tall))
            pygame.draw.rect(surf, dim(c, .85) if m < .97 else WARN, (slots + k * (wide + 2), top + tall * (1 - m), wide, tall * m))
        if i == 7:                                   # what the two lines at the foot of the others are
            for k, named in enumerate(SENDS):
                words(surf, small, named, box.x + 5, r.bottom - 21 + k * 13, pictures.HUES[SENDS[named][1]])
            continue
        y = top + tall * (1 - place)
        pygame.draw.rect(surf, dim(c, .3), (rail - 1, y, 3, top + tall - y))
        pygame.draw.rect(surf, dim(WHITE, .35) if off else c, (rail - 9, y - 5, 18, 10), border_radius=2)
        pygame.draw.line(surf, pictures.NIGHT, (rail - 6, y), (rail + 5, y))
        db, pan, mid = d._ch(v, "level"), d._ch(v, "pan"), r.bottom - 38
        said = "silent" if off else "alone" if solo else "frozen" if v.ready else "off" if db < -60 else f"{db:+.0f} dB"
        words(surf, small, said, box.x + 5, r.y + 26, WARN if off else PAGE_TINT[SONG] if solo else (0x9a, 0xe4, 0xff) if v.ready else GREY)
        if v.fx:
            words(surf, small, fit(small, v.fx["name"], box.w - 9), box.x + 5, top + tall - 7, SOFT)
        pygame.draw.rect(surf, SLOT, (box.x + 6, mid - 1, box.w - 12, 3))
        pygame.draw.rect(surf, WHITE if here else SOFT, (box.centerx + pan * (box.w / 2 - 8) - 1, mid - 4, 3, 9))
        for k, (what, hue) in enumerate(SENDS.values()):
            y = r.bottom - 22 + k * 13
            pygame.draw.rect(surf, SLOT, (box.x + 6, y, box.w - 12, 3))
            pygame.draw.rect(surf, pictures.HUES[hue], (box.x + 6, y, d._ch(v, what) * (box.w - 12), 3))


class StudioView:
    """The desk, as the Studio's pictures know it: their page is its view."""

    def __init__(self, d):
        self._d = d

    def __getattr__(self, name):
        return self._d.view if name == "page" else getattr(self._d, name)


@component
def Body(d):
    app, t = use_app(), use_theme()

    def watch():
        if d.page == SOUND and d.view in WAVES and not d.voice.drums and not d.voice.source:
            d.waves.step(d.sound, d.voice.tables, d.view)
        if d.page == SOUND:
            live = d.music.playing or d.held or d.level > .004 or d.view in ("Motion", "Space", "Player") or bool(d.waves.todo)
            return d.version, d.waves.version, app.frame_no // 2 if live else -1
        if d.page == MIX:
            return d.version, app.frame_no // 3 if d.level > .002 else -1
        heads = tuple(d.playhead(v) for v in d.voices) if d.page != SONG else ()
        return d.version, heads, d.now_part, d.live.coming, sum(d.live.waiting(v) for v in d.voices)

    def painter(surf, r, states):
        clip = surf.get_clip()
        surf.set_clip(r.clip(clip))
        if d.page == SOUND and (d.voice.akai or d.voice.model) and d.view != "Player":
            draw_knobs(d, surf, r, t)
        elif d.page == SOUND and d.voice.source and not d.voice.drums and d.view != "Player":
            draw_tape(d, surf, r, t)
        elif d.page == SOUND and not d.voice.drums:
            pictures.draw(StudioView(d), surf, r, t.font("xs"))
        else:
            {SONG: draw_song, GRID: draw_grid, CLOSE: draw_close, SOUND: draw_pads, MIX: draw_mix}[d.page](d, surf, r, t)
        surf.set_clip(clip)
    return Draw(painter, watch=watch, flex=1)


@component
def Dials(d):
    """The four dials, and which stick turns each."""
    t = use_theme()

    def watch():
        return d.version, tuple(sorted(d._turning)), d._bent

    def painter(surf, r, states):
        c = d.hue(d.view) if d.page == SOUND and not d.voice.drums else WHITE if d.page == MIX and d.col == 7 else d.tint()
        wide, small = (r.w - 3 * 14) / 4, t.font("xs")
        bending = d.bending()                    # SELECT's held, and the sticks play the sound
        shown = bending or d.dials()
        if not any(dial.says for dial in shown):
            words(surf, small, EMPTY.get(d.page, "Nothing to turn here"), r.x, r.y + 23, GREY)
        for i, dial in enumerate(shown):
            x, on = r.x + i * (wide + 14), bool(d._bent[i % 2]) if bending else i in d._turning
            words(surf, t.font("sm"), fit(t.font("sm"), dial.name, wide - 20), x, r.y + 8, WHITE if on else SOFT if dial.says else dim(GREY, .7))
            words(surf, small, "LR"[i // 2] + "\u2194\u2195"[i % 2], x + wide, r.y + 8, c if on else dim(GREY, .75), -1)
            words(surf, small, dial.says, x, r.y + 23, c if on else GREY)
            y = r.y + 34
            pygame.draw.rect(surf, SLOT, (x, y, wide, 3))
            if not dial.says:
                continue
            a, b = sorted((x + wide * (.5 if dial.middle else 0), x + wide * dial.at))
            pygame.draw.rect(surf, c if on else dim(c, .8), (a, y, b - a, 3))
            pygame.draw.rect(surf, WHITE, (min(x + wide - 3, max(x, x + wide * dial.at - 1)), y - (5 if on else 3), 3, 13 if on else 9))
    return Draw(painter, watch=watch, height=42)


EMPTY = {GRID: "Nothing on this step. Put a note there with A.", CLOSE: "Nothing on this step. Put a note there with A."}
HINTS = {SONG: "A open   hold A ^v pattern   X add part   B remove   Y live",
         GRID: "A put   hold A ^v<> change   B clear   Y play   X dials: {}",
         CLOSE: "A put, take   hold A ^v<> move   B clear   Y play   X dials: {}",
         MIX: "A alone   B silent   ^v level   X dials: {}"}
MORE = {SONG: "^v move the part",
        GRID: "^v mark   A copy   B cut   X paste   Y undo   L1R1 sound   START song",
        CLOSE: "<> mark   A copy   B cut   X paste   Y undo   L1R1 sound   START song",
        SOUND: "<> track   L1R1 sound   L2R2 octave   sticks bend and open it",
        "Blend": "<> track   L1R1 this corner's sound   L2R2 octave",
        "Player": "START into the pattern   <> track   L1R1 sound   L2R2 octave",
        MIX: "START song   X freeze"}


HINT_AT = 78        # where the line of hints begins, after what's playing


@component
def Foot(d):
    """What's playing, what the buttons do here, and how hard the Brick is working."""
    t = use_theme()
    use_watch(lambda: (d.page, d.hands, d.col == 0))       # with keys to show, it's taller

    def sounding():
        return tuple(sorted({k for k, age, held in d.heard() if age <= held + .06})) if keyed() else ()

    def keyed():
        return (d.page == SOUND and not d.voice.drums) or (d.hands and d.page in (GRID, CLOSE))

    def busy():
        """Whether to say how hard it's working: when it's near too much, or always if that's asked for."""
        return d._load_said > .75 or flags.on(d.app, flags.LOAD)

    def watch():
        pos = int(d.music.transport.position() * 4) if d.music.playing else -1
        return d.version, d.select is not None, pos, round(d._load_said, 2) if busy() else 0, d.watch.late, sounding()

    def painter(surf, r, states):
        small = t.font("xs")
        late = d.watch.late                      # blocks that came late in the last second: what's heard as a crackle
        if late or (d.select is None and busy()):             # (with SELECT held, what it does takes the whole line)
            words(surf, small, f"{late} late" if late else f"{d._load_said * 100:.0f}%", r.right, r.bottom - 6,
                    WARN if late or d._load_said > .75 else dim(GREY, .8), -1)
        x, y = r.x, r.bottom - 6
        if d.music.playing:
            pygame.draw.polygon(surf, PAGE_TINT[MIX] if d.writing and d.hands else PAGE_TINT[CLOSE], [(x, y - 5), (x + 8, y), (x, y + 5)])
            bar = d.music.transport.position() / 4
            where = f"part {(d.now_part or 0) + 1}" if d.whole else "round"
            words(surf, small, f"{where}  {int(bar) + 1}.{int(bar % 1 * 4) + 1}", x + 13, y, SOFT)
        else:
            pygame.draw.rect(surf, dim(GREY, .7), (x, y - 4, 8, 8))
        if keyed():
            on, c, w = sounding(), d.tint(), (r.w - 76) / 8
            for i, (b, key) in enumerate(zip(HAND, d.hand_keys())):
                box, lit = pygame.Rect(r.x + 80 + i * w, r.y, w - 4, 26), key in on
                if lit:
                    pygame.draw.rect(surf, dim(c, .3), box)
                pygame.draw.rect(surf, c if lit else (44, 48, 64), box, 1)
                off = d.select is not None and not d.hands and b not in BENT
                c_key = WHITE if lit else dim(GREY, .5) if off else SOFT
                if b in ARROWS:
                    caps.arrow(surf, c_key, box.x + 10, box.centery, ARROWS[b])
                else:
                    words(surf, small, b, box.x + 6, box.centery, c_key)
                words(surf, small, kits.SHORT[key - 36] if d.voice.drums else d.key_name(key).replace("Cut ", ""), box.right - 4, box.centery, c if lit else GREY, -1)
            if d.hands:
                words(surf, small, "Writing" if d.writing else "Playing", r.x, r.y + 7, PAGE_TINT[MIX] if d.writing else SOFT)
                hint = "SELECT write or just play   SELECT+<> step   MENU done"
            else:
                what = {"Blend": "corner   sticks move it", "Player": "toy   START play"}.get(d.view, "its next program" if d.voice.akai else "next sound" if d.voice.model else "next one" if d.voice.source and d.voice.source["kind"] != "mine" else "way to play it" if d.voice.source else "kind")
                hint = MORE.get(d.view, MORE[SOUND]) if d.select is not None else f"SELECT {what}   L2R2 picture   hold SELECT more"
        elif d.page == SOUND:
            hint = "^v<> pad   A hit   L2R2 dials   SELECT next kit   SELECT+<> track"
        elif d.page == SONG and d.live.on:
            hint = "A part next   Y track in, out   X run on   L2 fill   R2 stutter"
        elif d.select is not None:
            hint = MORE[d.page]
        else:
            sets = d.set_names()
            hint = "^v<> move" if d.page == MIX and d.col == 7 else HINTS[d.page].format(sets[(d.dialset.get(d.page, 0) + 1) % len(sets)].lower())
        caps.hint(surf, small, hint, r.x + HINT_AT, r.bottom - 6, d.select is not None)
    return Draw(painter, watch=watch, height=42 if keyed() else 14)


# ---- MENU -----------------------------------------------------------------------------------------------
@component
def Sheet(*children, title, under="", hints="", tabs=(), tab=0, tint=PAGE_TINT[GRID], on_button=None):
    """A screen over the pages, laid out as they are: what it is, its tabs if it has any, and what the buttons do."""
    app, t = use_app(), use_theme()
    count = use_watch(lambda: len(app.status_items))

    def top(surf, r, states):
        small = t.font("xs")
        left = strip(surf, small, tabs, tab, r.right, r.y + 8, [tint] * len(tabs)) if tabs else r.right
        clip = surf.get_clip()
        surf.set_clip(pygame.Rect(r.x, r.y - 4, left - r.x - 14, r.h + 4).clip(clip))
        words(surf, t.font("lg", "light"), title, r.x, r.y + 9, tint)
        surf.set_clip(clip)
        words(surf, small, under, r.x, r.bottom - 6, GREY)

    def foot(surf, r, states):
        caps.hint(surf, t.font("xs"), hints, r.x, r.bottom - 7)
    return Column(Column(Row(Draw(top, watch=lambda: (title, under, tabs, tab, tint), height=40, flex=1), [app.status_items[i]() for i in range(count)]),
                         Column(*children, flex=1), Draw(foot, watch=lambda: hints, height=14), padding=[8, 10], gap="sm", flex=1),
                  style="screen", width=512, height=384, on_button=on_button)


def Kinds(names, at, tint, font):
    """The kinds there are in a long list, side by side with the one it's at in the middle."""
    def painter(surf, r, states):
        spots, x = [], 0
        for n in names:
            spots.append(x)
            x += font.size(n)[0] + 14
        by = max(0, min(x - 14 - r.w, spots[at] + font.size(names[at])[0] // 2 - r.w // 2))
        for i, n in enumerate(names):
            words(surf, font, n, r.x + spots[i] - by, r.y + 7, tint if i == at else dim(GREY, .8))
        pygame.draw.rect(surf, tint, (r.x + spots[at] - by, r.y + 15, font.size(names[at])[0], 2))
    return Draw(painter, watch=lambda: (names, at, tint), height=20)


@component
def Sounds(d, only=None):
    """Every sound (or `only` some), heard as you come to it. A keeps it, B goes back."""
    app, v = use_app(), d.voice
    rows, _ = use_state(lambda: only or (d.all_kits() if v.drums else d.all_sounds()))
    here = next((i for i, s in enumerate(rows) if s[1] == v.name and s[0] == v.group), 0)
    at, set_at = use_state(here)
    before, _ = use_state(lambda: (d.state_of(v), v.octave, v.frozen))

    def hear(i):
        set_at(i)
        g, n, _v = rows[i]
        d._turning.clear()
        values, source = d.sound_of(rows[i])
        d.put_state(v, (values, n, g, False, source, d.tables_of(rows[i])))

        def listen():
            if d.music.playing:
                return
            if v.drums:
                for k, key in enumerate((36, 40, 38, 40)):
                    e = d.audio.engine
                    e.note_on(key, .85, slot=e.slot(d.slot_for(v, key)).index, when=e.frames + int(k * .16 * e.sample_rate))
            else:
                d.audio.engine.all_notes_off(slot=d.audio.engine.slot(v.slot).index)
                d.hear(v, [d.hand_keys(v)[0] if v.chopped else d.key + 12 * (2 if g == "Bass" else 4)], .9 if source else .7)
        if v.slot in d.audio.loading:
            d.when_in = listen                       # it's being read: heard when it's here
        else:
            listen()

    def done(keep: bool):
        now = d.state_of(v)
        d.when_in = None
        if not keep or now != before[0]:
            d.put_state(v, before[0])
        v.octave = before[1]
        if keep:
            v.octave = d.octave_for(now[2], now[1], v, now[4])
            d.become(v, now[0], f"to {now[1]}", name=now[1], group=now[2], edited=now[3], source=now[4], own=now[5])
        elif before[2] and not v.frozen:
            d.freeze(v)
        d.view = d.view if d.view in d.views(v) else d.views(v)[0]
        app.pop()

    def on_button(ev):
        if ev.kind == "release":
            return False
        if ev.button in ("L1", "R1", "LEFT", "RIGHT"):          # the kind before, or the next
            by = 1 if ev.button in ("R1", "RIGHT") else -1
            starts = [i for i, s in enumerate(rows) if i == 0 or rows[i - 1][0] != s[0]]
            hear(starts[(max(j for j, i in enumerate(starts) if i <= at) + by) % len(starts)])
        elif ev.button in ("B", "MENU") and ev.kind == "press":
            done(False)
        elif ev.button == "START" and ev.kind == "press":
            d.toggle(False)
        else:
            return False
        return True
    groups = tuple(dict.fromkeys(g for g, _n, _v in rows))
    g, n, _v = rows[at]
    return Sheet(Kinds(groups, groups.index(g), v.tint, use_theme().font("xs")),
                 List([(n, "" if g == rows[at][0] else g) for g, n, _v in rows], index=at, on_change=hear, on_select=lambda i: done(True)),
                 title=n, under=f"track {v.i + 1}   sound {at + 1} of {len(rows)}", tint=v.tint,
                 hints="A keep it   B go back   <> kind   START play", on_button=on_button)


GUIDE = (("L1  R1", "the pages: Song, Grid, Notes, Sound, Mix"), ("Sticks", "the four dials at the bottom"),
         ("L2  R2", "pattern before, next; pictures on Sound"), ("START", "play this part; on Song, the song"),
         ("SELECT + START", "play the song from this part"), ("A", "put a note; hold it and push ← → ↑ ↓ to change it"),
         ("B", "clear"), ("X", "the next four dials: Step, Moves, Colour, Pattern"),
         ("Y", "play notes with the eight buttons"), ("  then SELECT", "write what you play, or stop writing"),
         ("SELECT + ↑ ↓", "mark steps"), ("SELECT + A  B  X", "copy, cut, paste (nothing marked: all of it)"),
         ("SELECT + Y", "undo"), ("On Mix: SELECT + X", "freeze the track, or let it play live"),
         ("On Song: Y", "play it live: parts and tracks change on the bar"), ("SELECT + L1  R1", "another sound for this track"), ("SELECT", "silence the track in this part"),
         ("On Sound: SELECT", "the picture's other kinds, corners or toys"),
         ("  hold it, and the sticks", "sideways bends the sound, up and down opens and closes it"),
         ("  and A  B  X  ↑ ↓", "notes to bend"),
         ("On Sound: MENU, Wavetables", "a wavetable file of yours for wave A, B or C"),
         ("On Player: SELECT + START", "put what the toy plays in the pattern"))


@component
def Guide():
    app = use_app()
    at, set_at = use_state(0)
    return Sheet(List(list(GUIDE), index=at, on_change=set_at, on_select=lambda i: app.pop()), title="What the buttons do", hints="A back",
                 on_button=lambda ev: ev.kind == "press" and ev.button in ("B", "MENU") and (app.pop(), True)[1])


@component
def Extras():
    """What's off until it's switched on here (flags.py)."""
    app = use_app()
    at, set_at = use_state(0)
    use_watch(lambda: [flags.on(app, f.key) for f in flags.FLAGS])

    def on_button(ev):
        if ev.kind != "press" or ev.button not in ("LEFT", "RIGHT", "B", "MENU"):
            return False
        app.pop() if ev.button in ("B", "MENU") else flags.switch(app, flags.FLAGS[at].key)
        return True
    return Sheet(List([(f.name, "on" if flags.on(app, f.key) else "off") for f in flags.FLAGS], index=at, on_change=set_at,
                      on_select=lambda i: flags.switch(app, flags.FLAGS[i].key)),
                 title="Early features and testing", under=flags.FLAGS[at].does, hints="A on or off   B back", on_button=on_button)


def places(d) -> list:
    """Where to look for files: [(name, folder)]."""
    found = [("What you've brought", d.app.user_dir / "recordings"), ("Instruments", d.shelf_dir), ("Sets from Prismo", d.app.user_dir / "prismo"),
             ("The Brick's card", Path("/userdata")), ("Home", Path.home())]
    return [(n, p) for n, p in found if p.is_dir()]


@component
def Files(d, title, kinds, take):
    """Find a file: A opens a folder or takes a file, B goes up."""
    app = use_app()
    where, set_where = use_state(None)
    at, set_at = use_state(0)

    def look(p):
        try:
            inside = sorted((x for x in p.iterdir() if not x.name.startswith(".")), key=lambda x: (not x.is_dir(), x.name.lower()))
        except OSError:
            return []
        return [x for x in inside if x.is_dir() or x.suffix.lower() in kinds]
    here = [p for _n, p in places(d)] if where is None else look(where)
    rows = [(n, "") for n, _p in places(d)] if where is None else [(p.name + ("/" if p.is_dir() else ""), "") for p in here]

    def go(i):
        if i >= len(here):
            return
        if here[i].is_dir():
            set_where(here[i])
            set_at(0)
        else:
            app.pop()
            take(here[i])

    def on_button(ev):
        if ev.kind == "press" and ev.button in ("B", "LEFT"):
            tops = [p for _n, p in places(d)]
            if where is None:
                app.pop()
            else:
                set_where(None if where in tops else where.parent)
                set_at(0)
            return True
        return False
    return Sheet(List(rows or [("Nothing here it can use", "")], index=at, on_change=set_at, on_select=go), title=title,
                  hints="A open   B up", on_button=on_button)


@component
def Given(d):
    """The recordings in the track's drone, for its layers to play."""
    app, v = use_app(), d.voice
    use_watch(lambda: d.version)
    at, set_at = use_state(0)
    have = {g["n"]: g for g in models.given(v.source)}
    rows = []
    for n in range(1, models.TAKES[v.model] + 1):
        g = have.get(n)
        rows.append((f"{n}  {Path(g['path']).stem}", f"sounds {d.key_name(round(g['note']))}") if g else (f"{n}", "choose a file"))

    def go(i):
        app.push(Files(d, f"Recording {i + 1}", tapes.KINDS, lambda path: d.give(path, i + 1)))

    def on_button(ev):
        if ev.kind == "release":
            return False
        if ev.button in ("LEFT", "RIGHT") and at + 1 in have:
            d.tune_given(at + 1, 1 if ev.button == "RIGHT" else -1)
        elif ev.button == "X" and ev.kind == "press" and at + 1 in have:
            d.take_given(at + 1)
        elif ev.button in ("B", "MENU") and ev.kind == "press":
            app.pop()
        elif ev.button == "START" and ev.kind == "press":
            d.toggle(False)
        else:
            return False
        return True
    return Sheet(List(rows, index=at, on_change=set_at, on_select=go), title="Recordings in the drone",
                  hints="A choose   <> its note   X take out   B back", on_button=on_button)


@component
def Tables(d):
    """The wavetables the track's sound plays, one for each of its three waves."""
    app, v = use_app(), d.voice
    use_watch(lambda: d.version)
    at, set_at = use_state(0)
    level = [d.studio.at(v.sound, f"{o}_level") for o in tables.OSCS]

    def named(k, o, own):
        if d.studio.at(v.sound, f"{o}_type") > .5 and tables.recorded(v.tables, k):
            return Path(next(g["path"] for g in tables.rest(v.tables)["samples"] if g["n"] == k + 1)).stem
        return tables.name_of(own) if own else "the usual waves"
    rows = [(f"{o.upper()}  {named(k, o, own)}", f"{x * 100:.0f}%" if d.studio.there(v.sound, k) else "silent")
            for k, (o, own, x) in enumerate(zip(tables.OSCS, v.tables, level))]

    def go(i):
        app.push(Files(d, f"A wavetable for {tables.OSCS[i].upper()}", tables.KINDS, lambda path: d.give_table(path, i)))

    def on_button(ev):
        if ev.kind == "release":
            return False
        if ev.button in ("LEFT", "RIGHT"):
            x = min(1.0, max(0.0, round(level[at] + (.05 if ev.button == "RIGHT" else -.05), 2)))
            d.become(v, {**v.sound, f"{tables.OSCS[at]}_level": x}, "loudness", merge=("table", v.i, at))
        elif ev.button == "X" and ev.kind == "press" and v.tables[at]:
            d.take_table(at)
        elif ev.button in ("B", "MENU") and ev.kind == "press":
            app.pop()
        elif ev.button == "START" and ev.kind == "press":
            d.toggle(False)
        else:
            return False
        return True
    return Sheet(List(rows, index=at, on_change=set_at, on_select=go), title="Wavetables",
                  hints="A choose a file   <> loudness   X take out   B back", on_button=on_button)


@component
def Effects(d):
    """Akai effects and their programs, one to go after this track."""
    app, v = use_app(), d.voice
    rows = [("None", "", None, 0)] + [(q["name"], p.name, p.uid, n) for p in d.rack.all(True) for n, q in enumerate(p.programs)]
    at, set_at = use_state(next((i for i, x in enumerate(rows) if v.fx and x[2:] == (v.fx["uid"], v.fx["program"])), 0))

    def go(i):
        d.use_fx(v, rows[i][2], rows[i][3])
        app.pop()
    return Sheet(List([(x[0], x[1]) for x in rows], index=at, on_change=set_at, on_select=go), title=f"An effect after track {v.i + 1}",
                  hints="A put it there   B back   its dials are on Mix")


def songs(app) -> list:
    """The songs there are, the last one changed first: [(name, how it's kept)]."""
    kept = {f.stem: f.stat().st_mtime for f in app.projects_dir.glob("*.json")}
    loose = {f.stem: f.stat().st_mtime for f in app.autosave.dir.glob("*.json")}
    names = sorted({**loose, **kept}, key=lambda n: -max(kept.get(n, 0), loose.get(n, 0)))
    return [(n, "not saved yet" if n not in kept else "with changes not saved" if loose.get(n, 0) > kept[n] else "") for n in names]


@component
def Songs(d):
    app = use_app()
    rows, _ = use_state(lambda: songs(app))         # as they were when it opened: saving one meanwhile doesn't move them
    at, set_at = use_state(0)

    def go(i):
        name = rows[i][0]
        d.stop()
        app.autosave.save()                     # what's open now can be come back to, and may be what's asked for
        app.autosave.settle()
        kept = app.projects_dir / f"{name}.json"
        if kept.is_file():
            app._load_guarded(kept)
        auto = app.autosave.newer_than(kept)
        if auto is not None:
            app.project_name = name
            app.autosave.recover(auto)
        app.pop()
        app.pop()
    return Sheet(List(rows or [("No songs kept yet", "")], index=at, on_change=set_at, on_select=go if rows else lambda i: app.pop()),
                  title="Open a song", hints="A open   B back")


MENU_TABS = ("Track", "Song", "Files", "Prismo")


@component
def Settings(d):
    """MENU: L1 and R1 go between its tabs, left and right change a line, A does it."""
    app = use_app()
    use_watch(lambda: (d.version, app.history.undo_label, app.history.redo_label, app.project_name))
    tab, set_tab = use_state(0)
    at, set_at = use_state(0)
    v = d.voices[min(d.col, 6)]

    def key(by):
        d.change("key", lambda: d.key, lambda x: setattr(d, "key", x), (d.key + by) % 12, ("key",))

    def scale(by):
        d.change("scale", lambda: d.scale, lambda x: setattr(d, "scale", x), (d.scale + by) % len(SCALES), ("scale",))

    def tempo(by):
        d.change("tempo", lambda: d.music.transport.bpm, d.music.set_bpm, min(180.0, max(60.0, d.music.transport.bpm + by)), ("tempo",))

    def follow(_by):
        d.follows = not d.follows

    def leave(fn):
        def go():
            app.pop()
            fn()
        return go

    def new():
        app.autosave.save()                     # what's open now can be come back to
        d.fresh()
        app.history.clear()
        app.project_name = unused(app, "New song")
        app.pop()

    def demo():
        app.autosave.save()
        starter.write(d)
        app.history.clear()
        app.project_name = unused(app, "Night bus")
        app.pop()

    def test():
        check.start(d)
        app.project_name = unused(app, check.NAME)

    def opened(path):
        app.pop()
        open_set(d, path)

    def sound(fn):
        def go():
            d.col = v.i
            fn()
        return go

    def instrument(path):
        got = d.bring_instrument(path)
        if len(got) > 1:
            app.push(Sounds(d, got))
        elif got:
            if v.source != got[0][2]["source"]:
                values, source = d.sound_of(got[0])
                d.become(v, values, f"to {got[0][1]}", name=got[0][1], group=got[0][0], edited=False, source=source)
                d.view = d.view if d.view in d.views(v) else d.views(v)[0]
            app.pop()

    def effects():
        if d.rack.all(True):
            app.push(Effects(d))
        else:
            app.toast("Put MPC plugins in user/VST2 Plugins" if d.rack.known.is_set() else "Still looking at the plugins", 5)
    track = [("Sounds", v.name, sound(lambda: app.push(Sounds(d))), None),
             ("A SoundFont, SFZ or MPC kit" if v.drums else "A SoundFont, SFZ or MPC program", "", sound(lambda: app.push(Files(d, "An instrument", instruments.KINDS, instrument))), None),
             *([("Recordings in the drone", f"{len(models.given(v.source))} of {models.TAKES[v.model]}", sound(lambda: app.push(Given(d))), None)]
               if v.model in models.TAKES else []),
             *([("Wavetables", ", ".join(tables.name_of(x) for x in v.tables[:3] if x) or "the usual waves", sound(lambda: app.push(Tables(d))), None)]
               if not v.drums and not v.source else []),
             *([] if v.drums else [("A recording of yours", "WAV, FLAC, MP3 or OGG", sound(lambda: app.push(Files(d, "A recording", tapes.KINDS, d.bring))), None),
                                   ("Unfreeze it" if v.frozen else "Freeze it", "plays live again" if v.frozen else "for less work",
                                    sound(leave(lambda: d.thaw(v) if v.frozen else d.freeze(v))), None)]),
             *([("An Akai effect", v.fx["name"] if v.fx else "none", sound(effects), None)] if not v.drums and (v.fx or flags.on(app, flags.AKAI)) else []),
             ("Surprise me", "a new sound, by chance", sound(leave(d.surprise)), None),
             *([] if v.drums else [("Keep this sound", "", sound(lambda: app.push(TextEntry("Keep this sound", v.name if v.group == "Yours" else f"{v.name} 2", d.keep))), None)])]
    song = [("Key", NOTES[d.key], lambda: key(1), key), ("Scale", SCALES[d.scale][0], lambda: scale(1), scale),
            ("Tempo", f"{d.music.transport.bpm:.0f}", lambda: tempo(1), tempo),
            ("Undo", app.history.undo_label or "nothing", app.undo, None), ("Redo", app.history.redo_label or "nothing", app.redo, None),
            *([("The test song", "plays, and notes what it costs", leave(test), None)] if flags.on(app, flags.TEST_SONG) else [])]
    files = [("Save the song", app.project_name, lambda: app.push(TextEntry("Save as", app.project_name, app.save)), None),
             ("Open a song", "", lambda: app.push(Songs(d)), None), ("New song", "", new, None), ("The song it came with", "", demo, None),
             ("Make a WAV", "the whole song", leave(lambda: render(d)), None),
             ("Open in Prismo on a computer", "makes a .prismo", leave(lambda: to_prismo(d)), None),
             ("Open a set from Prismo", "a .prismo", lambda: app.push(Files(d, "A set from Prismo", (".prismo",), opened)), None)]
    prismo = [("What the buttons do", "", lambda: app.push(Guide()), None),
              ("Grid and Notes follow the music", "yes" if d.follows else "no", lambda: follow(1), follow),
              ("MIDI and the rest", "", app.open_menu, None), ("Early features and testing", "", lambda: app.push(Extras()), None),
              ("Quit", "", app.quit, None)]
    rows = (track, song, files, prismo)[tab]
    at = min(at, len(rows) - 1)

    def on_button(ev):
        if ev.kind == "release":
            return False
        if ev.button in ("L1", "R1"):
            set_tab((tab + (1 if ev.button == "R1" else -1)) % len(MENU_TABS))
            set_at(0)
        elif ev.button in ("LEFT", "RIGHT") and rows[at][3]:
            rows[at][3](1 if ev.button == "RIGHT" else -1)
        elif ev.button in ("B", "MENU") and ev.kind == "press":
            app.pop()
        elif ev.button == "START" and ev.kind == "press":
            d.toggle(False)
        else:
            return False
        return True
    return Sheet(List([(r[0], f"\u2190   {r[1]}   \u2192" if r[3] and i == at else r[1]) for i, r in enumerate(rows)], index=at, on_change=set_at,
                      on_select=lambda i: rows[i][2]()),
                 title=v.name if tab == 0 else app.project_name, under=f"track {v.i + 1}" if tab == 0 else "", tabs=MENU_TABS, tab=tab,
                 tint=v.tint if tab == 0 else WHITE, hints="A choose" + ("   <> change" if rows[at][3] else "") + "   L1R1 more   B back", on_button=on_button)


def unused(app, name: str) -> str:
    """A name no song has, saved or not."""
    n, out = 2, name
    while (app.projects_dir / f"{out}.json").exists() or app.autosave.path(out).exists():
        out, n = f"{name} {n}", n + 1
    return out


def open_set(d, path) -> None:
    app = d.app
    d.stop()
    app.autosave.save()
    was, dirty = app._doc(), app.autosave.dirty
    try:
        lost = prismo_set.read(d, path)
    except Exception as exc:  # noqa: BLE001 -- a set may be wrong in any way, and what's open mustn't suffer for it
        log.warning("set: %s: %r", path.name, exc)
        with app.history.paused():
            for key, (_dump, load) in app._project_parts.items():
                load(was[key])
        app.history.clear()                     # (what it would undo was the song before it was put back)
        app.autosave.dirty = dirty
        app.toast(f"That set can't be opened: {exc}" if isinstance(exc, (OSError, ValueError)) else "That set can't be opened: it's damaged", 5)
        return
    app.history.clear()
    app.project_name = unused(app, path.stem)
    d.touch()
    app.toast(f"Opened {path.stem}" + (f" (without {', '.join(lost)})" if lost else ""), 6)


def render(d) -> None:
    """The whole song into a WAV, faster than it plays."""
    d.stop()
    d.app.toast("Making the WAV...", 30)
    d.outlet.stand_aside(True)

    def done(result):
        d.outlet.stand_aside(False)
        d.app.toast(f"Made {Path(result[0]).name} in user/bounces" if result and not isinstance(result, BaseException) else "The WAV couldn't be made", 5)
    d.seq.song_mode = True
    for t in d.seq.tracks:
        t.mute = False                          # as the song has it: not as the part on screen does, or a toy
    try:
        d.music.bounce(background=True, done=done, tail=4.0)       # (it plays a copy, taken now)
    except BaseException:
        d.outlet.stand_aside(False)
        raise
    finally:
        d.seq.song_mode = False
        d.sync()


def to_prismo(d) -> None:
    folder = d.app.user_dir / "prismo"
    folder.mkdir(parents=True, exist_ok=True)
    try:
        path, lost = prismo_set.save(d, folder / f"{d.app.project_name}.prismo")
    except OSError as exc:
        d.app.toast(f"It couldn't be written: {exc}", 5)
        return
    d.app.toast(f"Made {path.name} in user/prismo" + (f" (without {', '.join(lost)})" if lost else ""), 6)


# ---- the buttons ------------------------------------------------------------------------------------------
class Pad:
    """What each button does, page by page."""

    def __init__(self, desk):
        self.d = desk
        self.a = None            # A is down: whether anything's been done with it
        self.pressing = set()    # L2 a fill, R2 a stutter: those held
        self.was_on = False      # and whether there was a note there already

    def __call__(self, ev) -> bool:
        d, b, press = self.d, ev.button, ev.kind == "press"
        if b not in ("START", "L1", "R1", "MENU"):        # (those don't change what's under the cursor)
            d.busy_at = time.monotonic()
        if b == "SELECT":
            return self.select(ev)
        hands = d.select is None and ((d.page == SOUND and not d.voice.drums) or (d.hands and d.page in (GRID, CLOSE)))
        if b in HAND and (hands or b in d.held):
            if ev.kind != "repeat":
                d.note(b, HAND.index(b), press)
            return True
        if b in ("L2", "R2") and (b in self.pressing or (ev.kind != "release" and d.page == SONG and d.live.on and d.select is None)):
            if ev.kind != "repeat":
                self.hold(b, press)
            return True
        if ev.kind == "release":
            if b == "A" and self.a is not None:
                used, self.a = self.a, None
                self.a_up(used)
            return b == "A"
        if b == "START" and press:
            if d.select is not None:
                d.select = True
                if d.page == SOUND and d.toying:
                    d.write_toy()
                else:
                    d.play(True)
            else:
                d.toggle()
            return True
        if b == "MENU" and press:
            if d.hands and d.page in (GRID, CLOSE):
                d.let_go()
                d.hands = d.writing = False
                d.version += 1
                return True
            if d.page == SONG and d.live.on:
                d.live.on = False
                d.live.clear()
                d.version += 1
                return True
            d.let_go()
            for held in list(self.pressing):    # it won't be here to be told when they're let go
                self.hold(held, False)
            d.select = self.a = None
            d.app.push(Settings(d))
            return True
        if d.select is not None:
            d.select = True
            if b in BENT and d.page == SOUND and not d.voice.drums:
                if press:
                    d.note(b, HAND.index(b), True)
                return True
            return self.with_select(b, press)
        if b in ("L1", "R1") and press:
            d.let_go()
            d.hands = d.writing = False
            self.a = None
            if d.live.on:
                d.live.on = False
            d.page = PAGES[(PAGES.index(d.page) + (1 if b == "R1" else -1)) % len(PAGES)]
            if d.page != MIX:
                d.col = min(d.col, 6)
            d.settle()
            return True
        if b in ("L2", "R2"):
            self.shoulder(1 if b == "R2" else -1)
            return True
        return getattr(self, {SONG: "song", GRID: "grid", CLOSE: "close", SOUND: "pads", MIX: "mix"}[d.page])(b, press)

    def hold(self, b, press) -> None:
        (self.pressing.add if press else self.pressing.discard)(b)
        (self.d.live.fill if b == "L2" else self.d.live.stutter)(press)

    def select(self, ev) -> bool:
        d = self.d
        if ev.kind == "press":
            d.select = False
        elif ev.kind == "release" and d.select is not None:
            used, d.select = d.select, None
            if not used:
                if d.page == SOUND:
                    d.next_kind()
                elif d.hands and d.page in (GRID, CLOSE):
                    d.writing = not d.writing
                elif d.page in (GRID, CLOSE, SONG):
                    d.mark = None
                    d.set_mute(d.voice, not d.muted(d.voice))
        d.version += 1
        return True

    def with_select(self, b, press) -> bool:
        d = self.d
        x, y = MOVES.get(b, (0, 0))
        if b in ("L1", "R1"):
            if d.page == SOUND and d.view == "Blend" and not d.voice.drums and not d.voice.source:
                d.step_corner(1 if b == "R1" else -1)
            elif d.col < 7:
                d.step_sound(1 if b == "R1" else -1)
        elif b in ("L2", "R2"):
            self.octave(1 if b == "R2" else -1)
        elif d.page == MIX and b == "X" and press:
            v = d.voice
            if d.col < 7:
                d.thaw(v) if v.frozen else d.freeze(v)
        elif d.page == SONG and y:
            d.move_part(y)
        elif d.page == SOUND and x:
            d.col = (d.col + x) % 7
            d.settle()
        elif d.hands and d.page in (GRID, CLOSE):
            if x or y:
                d.row = (d.row + (x or y)) % d.voice.length
            elif b == "B":
                d.take()
            d.version += 1
        elif d.page in (GRID, CLOSE):
            if x or y:
                if d.mark is None:
                    d.mark = d.row
                by = y if d.page == GRID else x
                d.row = max(0, min(d.voice.length - 1, d.row + by))
            elif press and b == "A":
                d.copy()
            elif press and b == "B":
                if d.mark is None:
                    d.mark, d.row = 0, d.voice.length - 1
                rows = d.mark
                d.copy_quiet()
                d.take()
                d.row = min(rows, d.row)
            elif press and b == "X":
                d.paste()
            elif press and b == "Y":
                d.app.undo()
            d.version += 1
        elif press and b == "Y":
            d.app.undo()
        return True

    def octave(self, by: int) -> None:
        v = self.d.voices[min(self.d.col, 6)]
        self.d.let_go()
        v.octave = min(6, max(0, v.octave + by))
        self.d.touch()

    def shoulder(self, by: int) -> None:
        d = self.d
        if d.page == SOUND:
            if d.voice.drums:
                d.kitview = (d.kitview + 1) % len(kits.DIALS)
            else:
                views = d.views()
                d.view = views[((views.index(d.view) if d.view in views else 0) + by) % len(views)]
            d._turning.clear()
        elif d.page == MIX:
            d.dialset[MIX] = (d.dialset[MIX] + 1) % len(d.set_names())
        elif d.hands and d.page in (GRID, CLOSE):
            self.octave(by)
        else:
            d.set_pattern(d.voice, d.pattern_of(d.voice) + by)
        d.version += 1

    # -- one page each
    def song(self, b, press) -> bool:
        d = self.d
        x, y = MOVES.get(b, (0, 0))
        if d.live.on:
            if x or y:
                d.col = (d.col + x) % 7
                d.part = max(0, min(len(d.seq.song) - 1, d.part + y))
                d.sync()
            elif press and b == "A":
                d.live.cue(d.part)
            elif press and b == "X":
                d.live.carry_on()
            elif press and b == "Y":
                d.live.flip(d.voice)
            d.version += 1
            return True
        if x or y:
            if self.a is not None:
                self.a = True
                d.set_pattern(d.voice, d.pattern_of(d.voice) - y if y else d.pattern_of(d.voice) + x)
            else:
                d.col = (d.col + x) % 7
                d.part = max(0, min(len(d.seq.song) - 1, d.part + y))
                d.sync()
        elif not press:
            return True
        elif b == "A":
            self.a = False
        elif b == "X":
            d.add_part()
        elif b == "B":
            d.drop_part()
        elif b == "Y":
            d.live.on = True
        d.version += 1
        return True

    def a_up(self, used: bool) -> None:
        d = self.d
        if d.page == SONG and not used:
            d.page = GRID
        elif d.page == CLOSE and not used and self.was_on:
            d.toggle_note(d.pitch if not d.voice.drums else kits.FIRST + d.voice.lane)
        d.version += 1

    def grid(self, b, press) -> bool:
        d, v = self.d, self.d.voice
        x, y = MOVES.get(b, (0, 0))
        if x or y:
            if self.a is not None:
                self.a = True
                d.nudge(-y or x, octave=bool(x))
            else:
                if x:
                    d.mark = None
                    d.col = (d.col + x) % 7
                    d.settle()
                else:
                    d.row = (d.row + y) % v.length
                if d.voice.drums:                 # the cursor's on whatever is hit there
                    hits = d.voice.hits(d.pattern_of(d.voice), min(d.row, d.voice.length - 1))
                    if hits and d.voice.lane not in [n for n, _s in hits]:
                        d.voice.lane = d.voice.pad = hits[0][0]
        elif not press:
            return True
        elif b == "A":
            self.a = False
            if v.drums or not d.step().on:
                if not d.step().on:
                    d.put()
                else:
                    d.hear(v, d.step().notes)
            else:
                v.last = list(d.step().notes)
                d.hear(v, v.last)
        elif b == "B":
            d.take()
        else:
            return self.both(b)
        d.version += 1
        return True

    def close(self, b, press) -> bool:
        d, v = self.d, self.d.voice
        x, y = MOVES.get(b, (0, 0))
        key = kits.FIRST + v.lane if v.drums else d.pitch
        if x or y:
            if self.a is not None:
                self.a = True
                d.nudge(-y) if y else d.stretch(x)
            else:
                d.row = (d.row + x) % v.length
                if y and v.drums:
                    v.lane = v.pad = (v.lane - y) % 16
                elif y:
                    rows = note_rows(d)
                    i = rows.index(d.pitch) if d.pitch in rows else 0
                    d.pitch = rows[max(0, min(len(rows) - 1, i - y))]
        elif not press:
            return True
        elif b == "A":
            self.a = False
            st = d.step()
            self.was_on = st.on and key in st.notes
            if self.was_on:
                d.hear(v, st.notes)
            else:
                d.toggle_note(key)
        elif b == "B":
            d.take()
        else:
            return self.both(b)
        d.version += 1
        return True

    def both(self, b) -> bool:
        d = self.d
        if b == "X":
            d.dialset[d.page] = (d.dialset[d.page] + 1) % 4
            d._turning.clear()
        elif b == "Y":
            d.hands, d.mark, self.a = True, None, None
        else:
            return False
        d.version += 1
        return True

    def pads(self, b, press) -> bool:
        d, v = self.d, self.d.voice
        x, y = MOVES.get(b, (0, 0))
        if x or y:
            v.pad = v.lane = (v.pad // 4 - y) % 4 * 4 + (v.pad % 4 + x) % 4
            d._turning.clear()
        elif press and b == "A":
            key = kits.FIRST + v.pad
            d.audio.note_on(key, .85, slot=d.slot_for(v, key))
        d.version += 1
        return True

    def mix(self, b, press) -> bool:
        d = self.d
        x, y = MOVES.get(b, (0, 0))
        if x:
            d.col = (d.col + x) % 8
            d.dialset[MIX] = min(d.dialset[MIX], len(d.set_names()) - 1)
            d._turning.clear()
        elif y and d.col < 7:
            db = d._ch(d.voice, "level")
            d._set_ch(d.voice, "level", max(-70.0, min(6.0, (db if db > -60 else -36) - y)))
        elif press and b in ("A", "B") and d.col < 7:
            what = "solo" if b == "A" else "mute"
            d._set_ch(d.voice, what, 0.0 if d._ch(d.voice, what) > .5 else 1.0)
        elif press and b == "X":
            d.dialset[MIX] = (d.dialset[MIX] + 1) % len(d.set_names())
            d._turning.clear()
        d.touch()
        return True


@component
def Main(d, pad):
    use_watch(lambda: (d.page, d.hands, d.col == 0))
    return Column(Column(Top(d), Body(d), Dials(d), Foot(d), padding=[8, 10], gap="sm", flex=1), style="screen",
                  width=512, height=384, on_button=pad)


FULL_SPEED = True          # (tools/package_port.py: the processor's clocks are held up while this runs)


def make_app():
    app = App("Prismo", HERE)
    app.undo_buttons = {}      # undo is SELECT+Y here, and in the menu
    desk = Desk(app)
    starter.write(desk)
    app.history.clear()
    app.project_name = "Night bus"
    app.autosave.dirty = False      # nobody's changed it yet
    return app, desk


def main() -> None:
    app, desk = make_app()
    if not app.headless:
        app.on_start(lambda: splash.show(app))
    app.run(Main(desk, Pad(desk)))


if __name__ == "__main__":
    main()
