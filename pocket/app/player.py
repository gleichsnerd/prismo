# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""What plays by itself, from Prismo's (daw/src/selfplay.rs, and the Studio's
tunes): toys, and a few tunes to hear a sound with. Each says what starts
between any two beats, always the same for the same beats, so the notes and
the picture agree and nothing has to be remembered.
"""
from __future__ import annotations

import math

TOYS = DOTS, ORBITS, BOUNCE, RAIN, PENDULUMS, WANDER = ("Dots", "Orbits", "Bounce", "Rain", "Pendulums", "Wander")
SCALES = (("Sad", (0, 3, 5, 7, 10)), ("Dark", (0, 2, 3, 7, 8)), ("Spooky", (0, 1, 5, 7, 8)),
          ("Dreamy", (0, 2, 4, 6, 9, 11)), ("Happy", (0, 2, 4, 7, 9)), ("Minor", (0, 2, 3, 5, 7, 8, 10)),
          ("Major", (0, 2, 4, 5, 7, 9, 11)))
ROWS, STEPS = 8, 16
PACES = (1.0, 2.0, 3.0, 4.0, 6.0, 8.0)   # notes a beat
DROP = 4.0                               # beats before the balls are dropped again
MASK = (1 << 64) - 1

# (key, beat, length) over four beats, for a sound that plays high and for a bass
TUNES = {
    "A tune": (((57, 0, .4), (60, .5, .4), (64, 1, .4), (67, 1.5, .4), (72, 2, .7), (67, 2.75, .2), (64, 3, .4), (60, 3.5, .4)),
               ((33, 0, .7), (33, .75, .2), (45, 1.5, .4), (40, 2, .7), (43, 2.75, .2), (45, 3.25, .5))),
    "Chords": (((57, 0, 1.8), (60, 0, 1.8), (64, 0, 1.8), (53, 2, 1.8), (57, 2, 1.8), (60, 2, 1.8)),
               ((33, 0, 1.8), (40, 0, 1.8), (29, 2, 1.8), (36, 2, 1.8))),
    "One note": (((57, 0, 3.2),), ((33, 0, 3.2),)),
}
TURN = 4.0


def chance(a: int, b: int) -> float:
    """The same number for the same place, 0..1."""
    x = ((a & MASK) * 0x9E3779B97F4A7C15 & MASK) ^ ((b + 1) * 0xD1B54A32D192ED03 & MASK)
    x ^= x >> 31
    x = x * 0x94D049BB133111EB & MASK
    x ^= x >> 29
    return (x >> 40) / (1 << 24)


def _pace(x: float) -> float:
    return PACES[round(x * 5) % 6]


def _memory(x: float):
    """Steps before chance repeats itself (None: it never does)."""
    return (None, 32, 16, 8, 4)[round(x * 4) % 5]


def _share(x: float) -> str:
    return "Off" if x < .005 else f"{x * 100:.0f}%"


class Player:
    def __init__(self):
        self.toy = DOTS
        self.dials = {DOTS: [.5, .4, 0, 0], ORBITS: [.4, .5, .3, .3], BOUNCE: [.4, .5, .7, .3], RAIN: [.4, .6, .7, 0],
                      PENDULUMS: [.8, .4, .5, 0], WANDER: [.4, .5, .2, .5]}
        self.dots = [0] * STEPS     # a column a step, a bit a row (the lowest first)
        for step, row in ((0, 0), (2, 2), (3, 4), (5, 3), (6, 5), (0, 4)):
            self.dots[step] |= 1 << row
        self.scale = 0
        self.keys = [0] * ROWS
        self.tune(57)

    def tune(self, lowest: int) -> None:
        """Its rows to the scale, up from a key."""
        s = SCALES[self.scale][1]
        self.keys = [min(127, lowest + i // len(s) * 12 + s[i % len(s)]) for i in range(ROWS)]

    def to_dict(self) -> dict:
        return {"toy": self.toy, "dials": {k: list(v) for k, v in self.dials.items()}, "dots": list(self.dots),
                "scale": self.scale}

    def load(self, d: dict) -> None:
        if d.get("toy") in TOYS:
            self.toy = d["toy"]
        for k, v in (d.get("dials") or {}).items():
            if k in self.dials and len(v) == 4:
                self.dials[k] = [min(1.0, max(0.0, float(x))) for x in v]
        if len(d.get("dots") or ()) == STEPS:
            self.dots = [int(x) & 255 for x in d["dots"]]
        self.scale = min(len(SCALES) - 1, max(0, int(d.get("scale", 0))))

    # -- what the dials come to -------------------------------------------------------
    @property
    def at(self) -> list:
        return self.dials[self.toy]

    def turn(self, i: int, x: float) -> None:
        self.at[i] = min(1.0, max(0.0, x))

    def steps(self) -> int:
        return 2 + round(self.dials[DOTS][0] * 14)

    def count(self) -> int:
        return 1 + round(self.at[0] * 5)

    def year(self, k: int) -> float:
        """Beats planet k takes to come round."""
        d = self.dials[ORBITS]
        return max(.25, round(8 * .0625 ** d[1] * (1 + k * d[2]) * 8) / 8)

    def plays(self, k: int) -> int:
        return self.keys[self._row(k, self.at[3])]

    @staticmethod
    def _row(k: int, reach: float) -> int:
        return round(k * (1 + reach * 3)) % ROWS

    def swing(self, k: int) -> float:
        """Beats pendulum k takes, there and back."""
        d = self.dials[PENDULUMS]
        return 24 * .125 ** d[1] / (4 + k * round(d[2] * 4) / 4)

    def hop(self) -> float:
        return 1 / _pace(self.dials[WANDER][0])

    def pad(self, n: int) -> int:
        """Where the wanderer is after hop n."""
        _s, daring, _r, memory = self.dials[WANDER]
        m = _memory(memory)
        n = n % m if m else n
        slow = 1 + round((1 - daring) * 5)      # a timid one takes a while to get anywhere
        a, b = chance(n // slow, 90), chance(n // slow + 1, 90)
        return min(ROWS - 1, int((a + (b - a) * (n % slow) / slow) * ROWS))

    def _fall(self) -> float:
        return .2 + 1.3 * self.dials[BOUNCE][1]

    def _spring(self) -> float:
        return .35 + .57 * self.dials[BOUNCE][2]

    def height(self, k: int, beat: float) -> tuple:
        """(how high ball k is, 0..1; how many times it has bounced)"""
        fall, spring = self._fall(), self._spring()
        t = (beat - k * DROP / self.count()) % DROP
        if t < fall:
            return 1 - (t / fall) ** 2, 0
        t, up, n = t - fall, fall * spring, 1
        while up > .03 and n < 40:
            if t < 2 * up:
                return (up / fall) ** 2 * (1 - (t / up - 1) ** 2), n
            t, up, n = t - 2 * up, up * spring, n + 1
        return 0.0, n

    # -- what it plays ------------------------------------------------------------------
    def each(self, start: float, end: float) -> list:
        """[(key, beat, length in beats, velocity)] starting in [start, end)."""
        out = []

        def give(key, at, length, vel):
            if start <= at < end:
                out.append((key, at, length, vel))

        def steps(step):
            return range(max(0, math.floor(start / step) - 1), math.ceil(end / step) + 1)
        if self.toy == DOTS:
            _n, pace, skips, swing = self.dials[DOTS]
            step = 1 / _pace(pace)
            for n in steps(step):
                late = swing * step * .45 if n % 2 else 0
                col = self.dots[n % self.steps()]
                for r in range(ROWS):
                    if col >> r & 1 and chance(n, r) >= skips * .85:     # never quite all of them
                        give(self.keys[r], n * step + late, step * .85, .7 if n % 4 else .9)
        elif self.toy == ORBITS:
            for k in range(self.count()):
                year = self.year(k)
                for n in steps(year):
                    give(self.plays(k), n * year, min(1.0, year * .6), .8)
        elif self.toy == BOUNCE:
            fall, spring = self._fall(), self._spring()
            for k in range(self.count()):
                for rnd in range(math.floor(start / DROP) - 1, math.ceil(end / DROP) + 1):
                    dropped, at, up, n = rnd * DROP + k * DROP / self.count(), fall, fall * spring, 0
                    while up > .03 and at < DROP and n < 40:
                        if dropped + at >= 0:
                            give(self.keys[(self._row(k, self.at[3]) + n) % ROWS], dropped + at,
                                 min(.5, max(.05, up * 1.6)), max(.2, .95 * up / (fall * spring)))
                        at, up, n = at + 2 * up, up * spring, n + 1
        elif self.toy == RAIN:
            much, pace, reach, memory = self.dials[RAIN]
            step, rows, m = 1 / _pace(pace), 2 + round(reach * 6), _memory(memory)
            often = (.25 + much * 1.6) / rows
            for n in steps(step):
                which = n % m if m else n
                for r in range(rows):
                    if chance(which, r + 20) < often:
                        give(self.keys[r], n * step, max(.4, step), .45 + .45 * chance(which, r + 40))
        elif self.toy == PENDULUMS:
            for k in range(self.count()):
                half = self.swing(k) / 2                 # each time it passes the middle
                for n in steps(half):
                    give(self.plays(k), (n + .5) * half, min(.6, half * .7), .75)
        else:
            _s, _d, rests, memory = self.dials[WANDER]
            step, m = self.hop(), _memory(memory)
            for n in steps(step):
                which = n % m if m else n
                if chance(which, 91) >= rests * .8:
                    give(self.keys[self.pad(n)], n * step, step * .8, .6 + .3 * chance(which, 92))
        return out

    def words(self) -> list:
        """[(dial, what it says)] for the toy playing."""
        d = self.at

        def many(what):
            return f"{self.count()} {what}" + ("" if self.count() == 1 else "s")
        m = _memory(d[3])
        again = f"{m} steps" if m else "Never repeats"
        return {
            DOTS: [("Steps", f"{self.steps()} steps"), ("Speed", f"{_pace(d[1]):.0f} a beat"), ("Skips", _share(d[2])),
                   ("Swing", _share(d[3]))],
            ORBITS: [("Points", many("point")), ("Speed", f"{self.year(0) if self.toy == ORBITS else 0:.1f} beats"),
                     ("Drift", _share(d[2])), ("Reach", _share(d[3]))],
            BOUNCE: [("Points", many("point")), ("Height", f"{20 + d[1] * 80:.0f}%"), ("Bounce", f"{self._spring() * 100:.0f}%"),
                     ("Reach", _share(d[3]))],
            RAIN: [("How hard", f"{d[0] * 100:.0f}%"), ("Speed", f"{_pace(d[1]):.0f} a beat"),
                   ("Reach", f"{2 + round(d[2] * 6)} notes"), ("Memory", again)],
            PENDULUMS: [("Pendulums", many("pendulum")), ("Speed", f"{self.swing(0):.1f} beats"),
                        ("Apart", _share(round(d[2] * 4) / 4)), ("Reach", _share(d[3]))],
            WANDER: [("Speed", f"{1 / self.hop():.0f} a beat"), ("Daring", f"{d[1] * 100:.0f}%"), ("Rests", _share(d[2])),
                     ("Memory", again)],
        }[self.toy]


def tune_notes(name: str, low: bool, start: float, end: float) -> list:
    out = []
    for rnd in range(math.floor(start / TURN), math.floor(end / TURN) + 1):
        for key, at, length in TUNES[name][1 if low else 0]:
            if start <= at + rnd * TURN < end:
                out.append((key, at + rnd * TURN, length, .8))
    return out
