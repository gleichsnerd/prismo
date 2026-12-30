# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""An engine of its own, off to the side, that sounds are drawn and measured with."""
from __future__ import annotations

import ctypes
import math

import tables
from pictures import POINTS
from studio import WAVE, WAVES

from pocketry.audio.host.native import Engine


class Waves:
    """The oscillator's wave as the engine really makes it, at every place
    along the Wave dial, played on an engine of its own a line a frame."""
    ROWS = 14
    BARE = {"a_unison": 1, "a_random": 0, "a_phase": 0, "b_level": 0, "c_level": 0, "noise_level": 0, "a_octave": 0,
            "a_semi": 0, "a_fine": 0, "a_level": .8, "sub_octave": 0, "f1_type": 0, "f2_type": 0, "env_attack": .5,
            "env_sustain": 1, "env_release": 5, "glide": 0, "out_gain": 0, "drift": 0}

    def __init__(self, studio):
        self.studio = studio
        self.engine = e = Engine(48000, 1024)
        e.load_plugin("pk_prism")
        self.slot = e.add("prism", "bench")
        self.set: dict = {}
        self.tables = tables.NONE
        self.buf = (ctypes.c_float * 2048)()
        self.lines, self.now, self.peak = [None] * self.ROWS, None, 1e-4
        self.todo, self.like, self.version = [], None, 0

    def put(self, values: dict, own: tuple = tables.NONE) -> None:
        tables.give(self.engine, self.slot.index, self.tables, own)
        self.tables = own
        specs = self.studio.specs
        for pid in set(values) | set(self.set):
            v = values.get(pid, specs[pid].default)
            if self.set.get(pid, specs[pid].default) != v:
                self.engine.set_param(self.slot.index, specs[pid].index, v)
        self.set = dict(values)

    def play(self, note: int, held: int, frames: int) -> list:
        """The left side of a note held for `held` of `frames` frames."""
        out, done = [], 0
        self.engine.note_on(note, 1.0, slot=self.slot.index)
        while done < frames:
            n = min(1024, frames - done, held - done if done < held else frames)
            self.engine.render_f32(self.buf, n)
            out += self.buf[0:2 * n:2]
            done += n
            if done == held:
                self.engine.note_off(note, slot=self.slot.index)
        return out

    def _turn(self, bare: dict, position: float, own: tuple) -> list:
        self.put({**bare, "a_position": position}, own)
        turn, points = 48000 / 110, POINTS      # one turn of a low A, the fourth, once it has settled
        a = self.play(45, 1800, 1800 + 1024)
        out = []
        for j in range(points):
            i = turn * 3 + j / points * turn
            k, f = int(i), i % 1
            out.append(a[k] * (1 - f) + a[k + 1] * f)
        return out

    def step(self, sound: dict, own: tuple = tables.NONE, page: str = WAVE) -> None:
        """Bring the picture a little nearer to the sound, or to one of its waves: call every frame it shows."""
        bare = {k: v for k, v in sound.items() if not k.startswith(("mod", "fx"))}
        o = WAVES.index(page)
        if o:                                   # it's drawn as the first is
            its = {k[2:]: v for k, v in bare.items() if k.startswith(f"{'abc'[o]}_")}
            bare = {**{k: v for k, v in bare.items() if not k.startswith(("a_", "sub_"))}, **{f"a_{k}": v for k, v in its.items() if f"a_{k}" in self.studio.specs}}
        own = (own[o], None, None)
        bare.update(self.BARE)
        at = self.studio.at(bare, "a_position")
        like = tuple(sorted((k, round(v, 3)) for k, v in bare.items()
                            if k.startswith(("a_warp", "sub_")) or k in ("a_type",))) + own
        if like != self.like:
            self.like, self.todo, self.peak = like, list(range(self.ROWS)), 1e-4
            self._at = None
        if getattr(self, "_at", None) != at:
            self._at = at
            self.now = self._scaled(self._turn(bare, at, own))
        elif self.todo:
            k = self.todo.pop(len(self.todo) // 2)
            self.lines[k] = self._scaled(self._turn(bare, k / (self.ROWS - 1), own))

    def _scaled(self, w: list) -> list:
        self.version += 1
        self.peak = max(self.peak, max(abs(x) for x in w))
        return [x / self.peak for x in w]

    def loudness(self, sound: dict, own: tuple = tables.NONE) -> float:
        """How loud held notes are, from silence: long enough for a slow sound to have
        come in, and three of them, since where a voice's waves start is by chance."""
        self.put(sound, own)
        total = 0.0
        for note in (52, 57, 64):
            self.engine.reset()
            a = self.play(note, 33600, 38400)
            total += sum(x * x for x in a[::7]) / (len(a) / 7)
        self.engine.reset()
        self.like = None
        return math.sqrt(total / 3)
