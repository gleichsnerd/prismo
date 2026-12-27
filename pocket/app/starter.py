# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""Night bus: the song it comes with, so START has something to say and the
grid something to take apart. A minor, 104, eight parts of four bars."""
from __future__ import annotations

import kits
from player import SCALES

from pocketry.audio.sequencing.sequencer import SongEntry, Step

_AT = {"C": 0, "D": 2, "E": 4, "F": 5, "G": 7, "A": 9, "B": 11}
CHORDS = (("A", "A3 C4 E4"), ("F", "A3 C4 F4"), ("D", "A3 D4 F4"), ("E", "G3 B3 E4"))
ROOTS = (33, 29, 26, 28)


def n(name: str) -> int:
    return _AT[name[0]] + (name[1] == "#") + 12 * (int(name[-1]) + 1)


def line(text: str) -> dict:
    """"E4:6 . . ." -> {step: Step}: a token a step; a note is NAME:STEPS, then ~ for soft and ! for loud."""
    out = {}
    for i, w in enumerate(text.split()):
        if w != ".":
            name, _, long = w.strip("~!").partition(":")
            out[i] = Step(True, [n(x) for x in name.split("+")], .62 if "~" in w else .95 if "!" in w else .8, float(long or 1))
    return out


def hits(text: str) -> dict:
    """x a hit, X a loud one, o a quiet one, ? one that comes half the time."""
    out = {}
    for i, c in enumerate(text.replace(" ", "")):
        if c != ".":
            out[i] = Step(True, [0], {"x": .75, "X": .95, "o": .4, "?": .5}[c], .5, .5 if c == "?" else 1.0)
    return out


def bass(busy: bool) -> dict:
    out = {}
    for bar, root in enumerate(ROOTS):
        shape = ((0, 0, 1.6, .95), (3, 0, .8, .7), (6, 12, .8, .75), (8, 0, 1.6, .85), (11, 0, .8, .65), (14, 12, .7, .75)) if busy else \
            ((0, 0, 6, .85), (10, 0, 4, .7))
        for at, up, long, loud in shape:
            out[bar * 16 + at] = Step(True, [root + up], loud, long)
    if busy:
        out[62].comps["bend"] = -5.0
    return out


def arp(high: bool) -> dict:
    out = {}
    for bar, (_root, chord) in enumerate(CHORDS):
        c = [n(x) for x in chord.split()]
        run = [c[0], c[1], c[2], c[0] + 12, c[2], c[1], c[2], c[1]]
        for s in range(0, 16, 1 if high else 2):
            key = run[s % 8] + 12 if high else run[s // 2] + 12
            st = out[bar * 16 + s] = Step(True, [key], .8 if s % 4 == 0 else .5 + .1 * (s % 3), .8)
            if high and s % 4 == 3:
                st.chance = .6
            st.locks["t3.f1_cutoff"] = 900.0 * 2 ** (bar * .5 + (s % 8) * .12)       # opening as it goes round
    return out


LEAD = """E5:6! . . . . . D5:2 . C5:4 . . . B4:2~ . C5:2 .  A4:10! . . . . . . . . . . . C5:2~ . D5:2 .
          F5:6! . . . . . E5:2 . D5:4 . . . C5:2~ . D5:2 .  E5:12! . . . . . . . . . . . . . . ."""
ANSWER = """A5:4! . . . G5:2 . E5:6 . . . . . D5:2~ . E5:2 .  C5:8! . . . . . . . A4:2~ . C5:2 . D5:2 . E5:2 .
            F5:4! . . . A5:4 . . . G5:4 . . . F5:2~ . E5:2 .  E5:8! . . . . . . . B4:8~ . . . . . . ."""
DROPS = "E5:1! . . . . . C5:1~ . . . . . A5:1 . . . . . . B4:1~ . . . . . . E5:1 . . . . ."


def write(d) -> None:
    d.fresh()
    d.key, d.scale = 9, [s[0] for s in SCALES].index("Minor")
    seq = d.seq
    with d.app.history.paused(), seq._lock:
        d.music.set_bpm(104)
        d.use(d.voices[0], "Deep")
        for v, (g, name) in zip(d.voices[1:], (("Bass", "Round bass"), ("Pad", "Film strings"), ("Keys", "Glass keys"), ("Lead", "Smooth lead"),
                                               ("Pluck", "Echo pluck"), ("Pad", "Voices"))):
            d.use(v, name, g)

        def put(t, p, steps, length):
            t._patterns[p] = [steps.get(i, Step()) for i in range(64)]
            t._lengths[p] = length

        def drums(p, length=16, **rows):
            for t in d.voices[0].lanes:
                t._lengths[p] = length
            for name, text in rows.items():
                lane = kits.PADS.index(name.replace("_", " "))
                got = hits(text)
                for st in got.values():
                    st.notes = [kits.FIRST + lane]
                put(d.voices[0].lanes[lane], p, got, length)
            return p
        drums(0, 32, Closed_hat="..o...o...o...o. ..o...o...o.o.o.", Rim="............o... ..........?.....")
        drums(1, 32, Kick="X.......X....... X.......X.....x.", Closed_hat="..x...x...x...x. ..x...x...x.o.x.",
              Rim="....x.......x... ....x.......x..?")
        drums(2, 32, Kick="X..x..X...X..... X..x..X...X...x.", Snare="....X.......X... ....X.......X..o", Clap="....o.......o... ....o.......o...",
              Closed_hat="x.xox.xox.xox.x. x.xox.xox.xox.xo", Open_hat="..............x. ..............x.", Boom="X............... ................")
        drums(3, 32, Kick="X..x..X...X..... X..x..X...X.....", Snare="....X.......X... ....X..o....X.xX", Clap="....o.......o... ....o.......o...",
              Closed_hat="x.xox.xox.xox.x. x.xox.xox.......", Crash="X............... ................", Low_tom="................ ............x...",
              Mid_tom="................ ..........x.....", Boom="X............... ................")
        drums(4, 32, Boom="X............... ................", Shaker="o.o.o.o.o.o.o.o. o.o.o.o.o.o.o.o.")
        d.voices[0].lanes[4].pattern_steps(2)[30].comps["repeat"] = 3.0
        lanes = [v.lanes[0] for v in d.voices]
        put(lanes[1], 1, bass(False), 64)
        put(lanes[1], 2, bass(True), 64)
        put(lanes[2], 1, {i * 16: Step(True, [n(x) for x in c.split()], .75, 15.0) for i, (_r, c) in enumerate(CHORDS)}, 64)
        put(lanes[3], 1, arp(False), 64)
        put(lanes[3], 2, arp(True), 64)
        put(lanes[4], 1, line(LEAD), 64)
        put(lanes[4], 2, line(ANSWER), 64)
        for t, p, s in ((lanes[4], 1, 48), (lanes[4], 2, 40)):
            t.pattern_steps(p)[s if t.pattern_steps(p)[s].on else 48].comps["vibrato"] = .25
        put(lanes[5], 1, line(DROPS), 32)
        put(lanes[6], 1, {i * 32: Step(True, [n(x) for x in c.split()], .7, 31.0) for i, c in ((0, "E4 A4"), (1, "D4 A4"))}, 64)

        def part(drum, *rest, times=1):
            got = (drum, *rest)
            return SongEntry({t.name: p for v, p in zip(d.voices, got) for t in v.lanes}, times)
        #               drums bass pad keys lead drops voices
        seq.song = [part(4, 0, 1, 1, 0, 0, 0), part(0, 1, 1, 1, 0, 1, 0), part(1, 2, 1, 1, 0, 1, 0), part(2, 2, 1, 1, 1, 0, 0),
                    part(4, 0, 0, 2, 0, 1, 1), part(3, 2, 1, 2, 1, 0, 1), part(3, 2, 1, 2, 2, 1, 1), part(0, 1, 1, 1, 0, 1, 1)]
        for v, level, pan, echo, room in zip(d.voices, (-4, -5, -9, -9, -8, -9, -10), (0, 0, 0, -.25, .05, .4, 0),
                                             (0, 0, 0, .28, .3, .35, 0), (.12, .02, .4, .22, .35, .25, .5)):
            d._set_ch(v, "level", level)
            d._set_ch(v, "pan", pan)
            d._set_ch(v, "send_a", echo)
            d._set_ch(v, "send_b", room)
        d.set_pump(.6)
        d.part, d.row, d.col = 0, 0, 3
    d.sync()
    d.settle()
    d.touch()
