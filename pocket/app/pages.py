# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""What's on the screen: the five pages, the bar over them, and the dials and hints under them."""
from functools import lru_cache

import pygame

import akai
import caps
import flags
import kits
import models
import pictures
import tapes
from band import CLOSE, GRID, MIX, NOTES, PAGES, SONG, SOUND, WINDOW, letter
from pictures import GREY, WHITE, dim
from studio import WAVES

from pocketry.audio.host.mixer import fader_position
from pocketry.core.ui import Column, Draw, component, use_app, use_theme, use_watch

HAND = ("LEFT", "DOWN", "UP", "RIGHT", "Y", "B", "X", "A")      # lowest note first
BENT = ("DOWN", "UP", "B", "X", "A")      # those that still play with SELECT held, for the sticks to bend
ARROWS = {"LEFT": "<", "DOWN": "v", "UP": "^", "RIGHT": ">"}
SOFT = (190, 196, 212)
LINE, RAISED, SLOT = (44, 48, 64), (15, 18, 30), (30, 34, 47)      # edges, what's under the cursor's track, an empty meter
WARN = (0xff, 0x2d, 0x78)
PAGE_TINT = {SONG: (0xff, 0xe6, 0x00), GRID: (0x19, 0xe8, 0xff), CLOSE: (0x2b, 0xff, 0x9a), SOUND: (0xa6, 0x6b, 0xff),
             MIX: WARN}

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
        val = lambda k: v.sound.get(f"p{n + 1}_{k}", d.kit_specs[f"p{n + 1}_{k}"].default)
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


@component
def Main(d, pad):
    use_watch(lambda: (d.page, d.hands, d.col == 0))
    return Column(Column(Top(d), Body(d), Dials(d), Foot(d), padding=[8, 10], gap="sm", flex=1), style="screen",
                  width=512, height=384, on_button=pad)
