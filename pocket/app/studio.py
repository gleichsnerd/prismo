# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""The Studio's thinking, from Prismo's (daw/src/studio.rs): a sound seen as a
few pages of four dials. A dial may be one of the engine's controls or
several moved together ("Thick" is voices and detune). A sound is a dict of
the controls that aren't at their defaults, and turning a dial gives the ones
it changes, so nothing in here plays or draws.
"""
from __future__ import annotations

import math
from dataclasses import dataclass
from pathlib import Path

WAVE, LIGHT, SHAPE, MOTION, SPACE, BLEND, PLAYER = PAGES = ("Wave", "Light", "Shape", "Motion", "Space", "Blend",
                                                          "Player")
HUES = {WAVE: (0x19, 0xe8, 0xff), LIGHT: (0xa6, 0x6b, 0xff), SHAPE: (0xff, 0x2d, 0x78), MOTION: (0x2b, 0xff, 0x9a),
        SPACE: (0x5b, 0x8c, 0xff), BLEND: (0xff, 0x4b, 0xe1), PLAYER: (0xff, 0xe6, 0x00)}

WAVES = (WAVE, "Wave B", "Wave C")           # a sound's second and third waves have a page each, when it has them
HUES.update({page: HUES[WAVE] for page in WAVES[1:]})

ENV2, LFO1, CUTOFF = 2, 4, 17
REVERB, DELAY, CHORUS = 1, 2, 3
# what Motion can move: its name, the engine's number for it, how far is far
MOVES = (("Brightness", CUTOFF, 0.6), ("Pitch", 31, 0.02), ("Loudness", 29, 0.9), ("Wave", 4, 0.6))
TWISTS = (("Bend", 1), ("Pinch", 3), ("Mirror", 5), ("Growl", 9), ("Fold", 13), ("Crush", 7))
FILTERS = (("All of it", 0), ("Keep lows", 2), ("Keep middle", 5), ("Keep highs", 4), ("Hollow", 6), ("Comb", 7),
           ("Vowel", 13))
LIKE = {1: 1, 2: 1, 8: 1, 9: 1, 14: 1, 5: 2, 10: 2, 11: 2, 3: 3, 4: 3, 6: 4, 7: 5, 15: 5, 13: 6}  # filter kind -> FILTERS
ECHOES = ((3, 0.25, "1/4 beat"), (6, 0.5, "1/2 beat"), (8, 0.75, "3/4 beat"), (9, 1.0, "1 beat"),
          (11, 1.5, "1.5 beats"), (12, 2.0, "2 beats"))
LEVEL, FAR = (1, 8, 32), 24     # the engine's numbers for how loud A, B and C are; and how far Pitch goes, in semitones
SYNC_BEATS = (0, .125, 1 / 6, .25, 1 / 3, .375, .5, 2 / 3, .75, 1, 4 / 3, 1.5, 2, 4, 8, 16)


@dataclass
class Dial:
    name: str
    at: float      # 0..1
    says: str
    middle: bool = False   # rests in the middle, not at the left


def percent(x: float) -> str:
    return "Off" if x < 0.005 else f"{x * 100:.0f}%"


def norm(spec, v: float) -> float:
    if spec.log and spec.min > 0:
        return math.log(max(v, spec.min) / spec.min) / math.log(spec.max / spec.min)
    return (v - spec.min) / (spec.max - spec.min)


def from_norm(spec, x: float) -> float:
    if spec.log and spec.min > 0:
        return spec.min * (spec.max / spec.min) ** x
    return spec.min + (spec.max - spec.min) * x


def expand(line: str) -> dict:
    """A library line's values: "id=value", "m=2>17*.4" (the next free
    modulation) and "fx=1:.3:.5,.4" (the next free effect, its mix, its knobs)."""
    out, m, fx = {}, 0, 0
    for word in line.split():
        k, v = word.split("=", 1)
        if k == "m":
            m += 1
            source, rest = v.split(">")
            dest, amount = rest.split("*")
            out.update({f"mod{m}_source": float(source), f"mod{m}_dest": float(dest), f"mod{m}_amount": float(amount)})
        elif k == "fx":
            fx += 1
            kind, mix, *knobs = v.split(":")
            out.update({f"fx{fx}_type": float(kind), f"fx{fx}_mix": float(mix)})
            for i, x in enumerate(knobs[0].split(",") if knobs else ()):
                out[f"fx{fx}_{'abcdefgh'[i]}"] = float(x)
        else:
            out[k] = float(v)
    return out


def library(path=None) -> list:
    """[(group, name, values)] from library.txt."""
    rows = []
    for line in (path or Path(__file__).resolve().parent / "library.txt").read_text().splitlines():
        if line and not line.startswith("#"):
            group, name, spec = line.split("|", 2)
            rows.append((group, name, expand(spec)))
    return rows


class Studio:
    """The dials over one engine's controls. `specs`: id -> ParamSpec."""

    def __init__(self, specs: dict):
        self.specs = specs
        self.dests = list(specs["mod1_dest"].choices or ())

    def at(self, sound: dict, pid: str) -> float:
        return sound.get(pid, self.specs[pid].default)

    def clean(self, values: dict) -> dict:
        """Only real controls, in range, that differ from their defaults."""
        out = {}
        for k, v in values.items():
            s = self.specs.get(k)
            if s is not None:
                v = min(s.max, max(s.min, float(v)))
                if abs(v - s.default) > 1e-6:
                    out[k] = v
        return out

    # -- modulations and effects, found or made ------------------------------------
    def route(self, sound, source, dest):
        return next((n for n in range(1, 65) if self.at(sound, f"mod{n}_source") == source
                     and self.at(sound, f"mod{n}_dest") == dest), None)

    def set_route(self, sound, source, dest, amount) -> dict:
        n = self.route(sound, source, dest)
        if n:
            return {f"mod{n}_amount": amount}
        if amount <= 0:
            return {}
        n = next((n for n in range(1, 65) if self.at(sound, f"mod{n}_source") == 0 or self.at(sound, f"mod{n}_dest") == 0),
                 None)
        if n is None:
            return {}
        return {f"mod{n}_source": source, f"mod{n}_dest": dest, f"mod{n}_amount": amount, f"mod{n}_aux": 0,
                f"mod{n}_curve": 0, f"mod{n}_bipolar": 0}

    def effect(self, sound, kind):
        return next((n for n in range(1, 13) if self.at(sound, f"fx{n}_type") == kind), None)

    def mix_of(self, sound, kind) -> float:
        n = self.effect(sound, kind)
        return self.at(sound, f"fx{n}_mix") if n else 0.0

    def set_effect(self, sound, kind, mix) -> dict:
        n = self.effect(sound, kind)
        if n:
            return {f"fx{n}_mix": mix}
        n = next((n for n in range(1, 13) if self.at(sound, f"fx{n}_type") == 0), None)
        if n is None or mix <= 0:
            return {}
        knobs = {DELAY: (.5, .5, .4, .5, .5, ECHOES[2][0] / 15), REVERB: (.6, .55, .5, .08, 1, .5)}.get(
            kind, (.4, .5, .5, 0, .5, .8))
        return {f"fx{n}_type": kind, f"fx{n}_mix": mix, **{f"fx{n}_{'abcdef'[i]}": x for i, x in enumerate(knobs)}}

    def _echo(self, sound) -> int | None:
        n = self.effect(sound, DELAY)
        if n is None:
            return None
        v = round(self.at(sound, f"fx{n}_f") * 15)
        return min(range(len(ECHOES)), key=lambda i: abs(ECHOES[i][0] - v))

    def echo_beats(self, sound) -> float:
        i = self._echo(sound)
        return ECHOES[2 if i is None else i][1]

    def moves(self, sound) -> int:
        """What Motion moves now (an index in MOVES)."""
        for i, (_name, dest, _far) in enumerate(MOVES):
            n = self.route(sound, LFO1, dest)
            if n and self.at(sound, f"mod{n}_amount") != 0:
                return i
        return 0

    def moving(self, sound) -> float:
        _name, dest, far = MOVES[self.moves(sound)]
        n = self.route(sound, LFO1, dest)
        return min(1.0, abs(self.at(sound, f"mod{n}_amount")) / far) if n else 0.0

    def speed(self, sound, bpm: float) -> float:
        """Motion's turns a second."""
        n = int(self.at(sound, "lfo1_sync"))
        return bpm / 60 / SYNC_BEATS[n] if n else self.at(sound, "lfo1_rate")

    # -- the dials --------------------------------------------------------------------
    def there(self, sound: dict, o: int) -> bool:
        """Whether a wave (0: A, 1: B, 2: C) is part of the sound: A always is, and one that something turns up."""
        if o == 0 or self.at(sound, f"{'abc'[o]}_level") > 0:
            return True
        if LEVEL[o] not in sound.values():            # (asked every frame, and that's nearly always the end of it)
            return False
        mods = [k[:-5] for k, x in sound.items() if x == LEVEL[o] and k.endswith("_dest")]
        return any(self.at(sound, f"{m}_source") and self.at(sound, f"{m}_amount") > 0 for m in mods)

    def _plain(self, sound, pid, name, middle=False) -> Dial:
        s, v = self.specs[pid], self.at(sound, pid)
        if s.min == 0 and s.max == 1:
            says = percent(v)
        elif s.unit == "ms":
            says = f"{v / 1000:.1f} s" if v >= 1000 else f"{v:.0f} ms"
        elif s.unit == "Hz":
            says = f"{v / 1000:.1f} kHz" if v >= 1000 else f"{v:.1f} Hz" if v < 20 else f"{v:.0f} Hz"
        else:
            says = f"{v:g}"
        return Dial(name, norm(s, v), says, middle)

    def dials(self, sound: dict, page: str) -> list:
        p, at = self._plain, lambda pid: self.at(sound, pid)
        if page in WAVES[1:]:
            o = "abc"[WAVES.index(page)]
            wave, twist = p(sound, f"{o}_position", "Wave"), p(sound, f"{o}_warp", "Twist", True)
            wave.says, warp = f"{at(f'{o}_position') * 100:.0f}%", at(f"{o}_warp")
            twist.says = "Straight" if abs(warp) < .005 else f"{warp * 100:+.0f}%"
            up = at(f"{o}_octave") * 12 + at(f"{o}_semi")
            return [wave, twist, p(sound, f"{o}_level", "Loudness"),
                    Dial("Pitch", min(1.0, max(0.0, (up / FAR + 1) / 2)),
                         {0: "The same", 12: "An octave up", -12: "An octave down"}.get(round(up), f"{up:+.0f}"), True)]
        if page == WAVE:
            voices, detune, warp = round(at("a_unison")), at("a_detune"), at("a_warp")
            twist = p(sound, "a_warp", "Twist", True)
            twist.says = "Straight" if abs(warp) < .005 else f"{warp * 100:+.0f}%"
            wave = p(sound, "a_position", "Wave")
            wave.says = f"{at('a_position') * 100:.0f}%"
            return [wave, twist,
                    Dial("Thick", 0.0 if voices < 2 else min(1.0, max(.02, (detune - 4) / 36)),
                         "One voice" if voices < 2 else f"{voices} voices"),
                    p(sound, "sub_level", "Deep")]
        if page == LIGHT:
            n = self.route(sound, ENV2, CUTOFF)
            pluck = min(1.0, max(0.0, at(f"mod{n}_amount"))) if n else 0.0
            d = [p(sound, "f1_cutoff", "Brightness"), p(sound, "f1_reso", "Edge"), p(sound, "f1_drive", "Grit"),
                 Dial("Pluck", pluck, percent(pluck))]
            if at("f1_type") == 0:
                d[0].at, d[0].says = 1.0, "All of it"
            return d
        if page == SHAPE:
            return [p(sound, "env_attack", "Fade in"), p(sound, "env_decay", "Settle"), p(sound, "env_sustain", "Hold"),
                    p(sound, "env_release", "Fade out")]
        if page == MOTION:
            speed = p(sound, "lfo1_rate", "Speed")
            sync = int(at("lfo1_sync"))
            if sync:
                speed.says = (self.specs["lfo1_sync"].choices[sync] + " note").replace("BAR note", "bar")
            far, creep = self.moving(sound), p(sound, "lfo1_rise", "Creep in")
            creep.at = math.sqrt(max(0.0, creep.at))
            return [speed, Dial("How far", far, percent(far)), creep, p(sound, "lfo1_smooth", "Soften")]
        if page == SPACE:
            i, mixes = self._echo(sound), [self.mix_of(sound, k) for k in (DELAY, REVERB, CHORUS)]
            return [Dial("Echo", mixes[0], percent(mixes[0])), Dial("Room", mixes[1], percent(mixes[1])),
                    Dial("Echo time", (2 if i is None else i) / 5, "No echo" if i is None else ECHOES[i][2]),
                    Dial("Swirl", mixes[2], percent(mixes[2]))]
        return []

    def turn(self, sound: dict, page: str, i: int, x: float) -> dict:
        """What turning dial `i` to `x` (0..1) sets. Turned from nothing, a
        dial brings along what it needs to be heard."""
        x, first = min(1.0, max(0.0, x)), {}
        if page == MOTION and i != 1 and self.moving(sound) < .005:
            _n, dest, far = MOVES[self.moves(sound)]
            first = self.set_route(sound, LFO1, dest, .3 * far)
        elif page == SHAPE and i == 1 and self.at(sound, "env_sustain") > .99:
            first = {"env_sustain": .5}
        elif page == LIGHT and self.at(sound, "f1_type") == 0:
            first = {"f1_type": 2, **({"f1_cutoff": 3000} if i == 1 else {"f1_cutoff": 900} if i > 1 else {})}
        return {**first, **self._turn({**sound, **first}, page, i, x)}

    def _turn(self, sound, page, i, x) -> dict:
        def one(pid, x=x):
            return {pid: from_norm(self.specs[pid], x)}
        if page in WAVES[1:]:
            o = "abc"[WAVES.index(page)]
            if i == 1:
                out = one(f"{o}_warp", .5 if abs(x - .5) < .012 else x)
                return out if self.at(sound, f"{o}_warp_mode") else {**out, f"{o}_warp_mode": 1}
            if i == 2:                        # as quiet as it goes, it's still there to turn up
                return {f"{o}_level": max(.001 if self.at(sound, f"{o}_level") > 0 else 0.0, x)}
            if i == 3:
                up = round((x * 2 - 1) * FAR)
                octave = int(up / 12)
                return {f"{o}_octave": octave, f"{o}_semi": up - octave * 12}
            return one(f"{o}_position")
        if page == WAVE:
            if i == 1:
                out = one("a_warp", .5 if abs(x - .5) < .012 else x)
                return out if self.at(sound, "a_warp_mode") else {**out, "a_warp_mode": 1}
            if i == 2:
                return {"a_unison": 1} if x < .02 else {"a_unison": 2 + round(x * 5), "a_detune": 4 + x * 36}
            return one("a_position" if i == 0 else "sub_level")
        if page == LIGHT:
            return self.set_route(sound, ENV2, CUTOFF, x) if i == 3 else one(("f1_cutoff", "f1_reso", "f1_drive")[i])
        if page == SHAPE:
            return one(("env_attack", "env_decay", "env_sustain", "env_release")[i])
        if page == MOTION:
            if i == 0:
                return {**one("lfo1_rate"), "lfo1_sync": 0}
            if i == 1:
                _n, dest, far = MOVES[self.moves(sound)]
                return self.set_route(sound, LFO1, dest, x * far)
            return one("lfo1_rise", x * x) if i == 2 else one("lfo1_smooth")
        if page == SPACE:
            if i == 2:
                new = {} if self.effect(sound, DELAY) else self.set_effect(sound, DELAY, .3)
                n = self.effect({**sound, **new}, DELAY)
                return {**new, f"fx{n}_f": ECHOES[round(x * 5)][0] / 15} if n else {}
            return self.set_effect(sound, (DELAY, REVERB, 0, CHORUS)[i], x)
        return {}

    # -- a page's kinds: what SELECT steps through ----------------------------------------
    def kinds(self, sound: dict, page: str) -> tuple:
        """(names, which one it is now)"""
        if page in WAVES:
            mode = self.at(sound, f"{'abc'[WAVES.index(page)]}_warp_mode")
            return [n for n, _ in TWISTS], next((i for i, k in enumerate(TWISTS) if k[1] == mode), None)
        if page == LIGHT:
            return [n for n, _ in FILTERS], LIKE.get(int(self.at(sound, "f1_type")), 0)
        if page == MOTION:
            return [m[0] for m in MOVES], self.moves(sound)
        return [], None

    def choose(self, sound: dict, page: str, k: int) -> dict:
        if page in WAVES:
            # straight, every twist sounds the same: give it something to twist
            o = "abc"[WAVES.index(page)]
            return {f"{o}_warp_mode": TWISTS[k][1], **({f"{o}_warp": .35} if abs(self.at(sound, f"{o}_warp")) < .02 else {})}
        if page == LIGHT:
            return {"f1_type": FILTERS[k][1]}
        if page == MOTION:
            was = self.moves(sound)
            depth = max(.3, self.moving(sound))
            off = self.set_route(sound, LFO1, MOVES[was][1], 0.0) if k != was else {}
            return {**off, **self.set_route({**sound, **off}, LFO1, MOVES[k][1], depth * MOVES[k][2])}
        return {}

    # -- what the pictures need ---------------------------------------------------------
    def light(self, sound: dict, hz: float) -> float:
        """How much gets through the filter at a frequency: 0 none, 1 all, over 1 at a ringing edge."""
        kind, edge = int(self.at(sound, "f1_type")), self.at(sound, "f1_reso")
        x = math.log2(hz / max(20.0, self.at(sound, "f1_cutoff")))
        ring = edge * edge * .9 * math.exp(-(x * 3.5) ** 2)

        def low(steep):
            return 1 / (1 + math.exp(min(60.0, x * steep)))
        if kind in (0, 12, 16, 17):
            return 1.0
        if kind in (1, 8):
            return low(3.5) + ring
        if kind in (2, 9, 14):
            return low(6) + ring
        if kind in (3, 4):
            return 1 - low(3.5 if kind == 3 else 6) + ring
        if kind in (5, 10):
            return math.exp(-(x * 1.1) ** 2) + ring
        if kind == 6:
            return 1 - math.exp(-(x * 1.8) ** 2)
        if kind in (7, 15):
            return .55 + .45 * math.cos(math.tau * 2 ** x) * (.4 + .6 * edge)
        if kind == 11:
            return .55 + .6 * math.exp(-(x * 1.6) ** 2)
        return min(1.0, sum(math.exp(-((x - c) * 3) ** 2) for c in (-1.2, .4, 1.6)))

    # -- Blend ----------------------------------------------------------------------------
    def blend(self, corners: list, place: tuple) -> dict:
        """A sound between four: what can be between is, what can't is the
        nearest's. Each brings its own movement and effects, as much of them as
        there is of it."""
        w = shares(place)
        near = max(range(4), key=lambda i: w[i])
        if w[near] > .999:
            return dict(corners[near])
        out = {}
        for pid in set().union(*corners):
            if _numbered(pid):
                continue
            s = self.specs[pid]
            whole = s.stepped or bool(s.choices) or pid.endswith(("_octave", "_semi", "_fine"))
            out[pid] = self.at(corners[near], pid) if whole else \
                from_norm(s, sum(w[k] * norm(s, self.at(corners[k], pid)) for k in range(4)))
        order = [k for k in sorted(range(4), key=lambda k: -w[k]) if w[k] > .001]
        # who gets the effects' places: the most of a sound first; and where, whatever the
        # order, so moving the light doesn't swap them about
        had = []
        for k in order:
            had += [(k, n) for n in range(1, 13) if self.at(corners[k], f"fx{n}_type")][:12 - len(had)]
        spot = {kn: i + 1 for i, kn in enumerate(sorted(had))}
        for (k, n), to in spot.items():
            for pid, v in corners[k].items():
                got = _numbered(pid)
                if got and got[:2] == ("fx", n):
                    out[f"fx{to}_{got[2]}"] = v
            out[f"fx{to}_mix"] = self.at(corners[k], f"fx{n}_mix") * w[k]
        m = 0
        for k in (k for k in range(4) if w[k] > .001):
            c = corners[k]
            for n in range(1, 65):
                source, dest, amount = (self.at(c, f"mod{n}_{x}") for x in ("source", "dest", "amount"))
                if not (source and dest and amount) or m == 64:
                    continue
                name = self.dests[int(dest)] if int(dest) < len(self.dests) else ""
                if name.startswith("FX "):    # what moves an effect follows it to its new place
                    _fx, num, what = name.split(" ", 2)
                    to = spot.get((k, int(num)))
                    name = f"FX {to} {what}"
                    if to is None or name not in self.dests:
                        continue
                    dest = self.dests.index(name)
                m += 1
                out.update({f"mod{m}_source": source, f"mod{m}_dest": dest, f"mod{m}_amount": amount * w[k]})
                out.update({f"mod{m}_{x}": self.at(c, f"mod{n}_{x}") for x in ("aux", "curve", "bipolar")})
        return self.clean(out)


def _numbered(pid: str):
    """("fx", 3, "mix") for "fx3_mix"; None for the rest."""
    for g in ("fx", "mod"):
        if pid.startswith(g):
            n, _, what = pid[len(g):].partition("_")
            if n.isdigit():
                return g, int(n), what
    return None


def shares(place: tuple) -> list:
    """How much of each corner: left top, right top, left bottom, right bottom."""
    x, y = place
    return [(1 - x) * (1 - y), x * (1 - y), (1 - x) * y, x * y]


# what a surprise may move: its id, how far as octaves, how far as a part of its range
SURPRISE = (("a_position", 0, .5), ("a_warp", 0, .2), ("a_detune", 1, 0), ("a_width", .5, 0), ("sub_level", 0, .2),
            ("f1_cutoff", 1.5, 0), ("f1_reso", 0, .2), ("f1_drive", 0, .15), ("env_attack", 1, 0), ("env_decay", 1, 0),
            ("env_release", 1, 0), ("env2_decay", 1, 0), ("lfo1_rate", 1, 0))
