# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""A whole Serum preset as a Prism one."""
from __future__ import annotations

import math

from .library import Library
from .meaning import OSCS, OSC_DEFAULT, clamp, pp
from .measured import FLEVEL_ROUTE
from .oscillators import Oscillators
from .rack import Rack
from .routes import Routes
from .voice import Voice


class Convert(Oscillators, Voice, Rack, Routes):
    """One Serum 2 preset as Prism: `values` every control set, `tables` {osc:
    (samples or Path, frame length, source, path)}, `samples` {osc: [zone dicts
    whose "src" is a Path]}, `noise` (Path or samples) , `lfo_shapes` {n: points},
    `irs` {slot: Path}, `macro_names`, and `notes` on what didn't come across."""

    def __init__(self, doc: dict, lib: Library, defaults: dict | None = None):
        self.doc, self.L = doc, lib
        self.values = dict(defaults or {})
        self.tables, self.samples, self.noise, self.lfo_shapes, self.irs = {}, {}, None, {}, {}
        self.flevel_scale = [FLEVEL_ROUTE, FLEVEL_ROUTE]
        self.sample_release = {}
        self.sample_scale = {}   # an oscillator's samples written this much louder (a multisample's SFZ volume)
        self.boost = {}          # an oscillator wanted this much over the LEVEL it got (make_room)
        self.notes, self.macro_names = [], [""] * 8
        self.bus_send = [0.0, 0.0]   # the most any playing source sends to FX bus 1 and 2
        self.src_send = {}           # (source or filter, bus) -> its own send level, 0-1
        self.name = str(doc.get("presetName") or "Serum preset").replace("_", " ")
        self._dropped = {}
        self.fx_at = {}   # (rack, index in it) -> (our slot 0-7, Serum control -> knob)
        self.level_gain = {}   # a LEVEL whose routes come out louder with it (a spectral oscillator's, 7 dB)
        self.wet_chord = {}   # (rack, index) -> Prism MIX a unit of a route to its wet moves (delay, flanger, phaser)
        self.pitch_push = {}   # osc -> semitones past its knobs, pushed through its PITCH
        self.run()

    def note(self, s: str):
        if s not in self.notes:
            self.notes.append(s)

    def drop(self, kind: str):
        self._dropped[kind] = self._dropped.get(kind, 0) + 1

    def osc(self, i):
        o = self.doc.get(f"Oscillator{i}") or {}
        p = {**OSC_DEFAULT, **pp(o)}
        on = i == 0 if "kParamEnable" not in pp(o) else pp(o)["kParamEnable"] >= 0.5
        return o, p, on

    def make_room(self):
        """Oscillators wanting more than their LEVEL (a multisample: MS_GAIN_DB) get it by the rest of
        the voice coming down instead, sub and noise too, and OUTPUT making that up: their LEVEL
        and its routes may already be at full (routes driving it from 0, say)."""
        v = self.values
        if not self.boost:
            return
        k = max([1.0] + list(self.boost.values()))
        for w in OSCS:
            b = self.boost.get(w, 1.0)
            v[f"{w}_level"] = clamp(v.get(f"{w}_level", 0.0) * b / k, 0, 1)
            self.level_gain[f"{w.upper()} LEVEL"] = self.level_gain.get(f"{w.upper()} LEVEL", 1.0) * b / k
        for key, name in (("sub_level", "SUB LEVEL"), ("noise_level", "NOISE LEVEL")):
            if key in v:
                v[key] = clamp(v[key] / k, 0, 1)
            self.level_gain[name] = self.level_gain.get(name, 1.0) / k
        if k > 1:
            v["out_gain"] = round(clamp(v.get("out_gain", 0.0) + 20 * math.log10(k), 0, 24), 2)

    def source_on(self, i) -> bool:
        return self.osc(i)[2]

    def run(self):
        for i in range(3):
            self.set_osc(i)
        self.set_noise_sub()
        self.make_room()
        for k in (0, 1):
            self.set_filter(k)
        self.set_envs()
        for lfo in range(10):
            self.set_lfo(lfo)
        self.set_macros()
        self.set_voice()
        self.set_fx()
        self.set_routes()
        # routes that do nothing in Serum either, and ones kept without their aux, aren't losses
        idle = sum(self._dropped.pop(k, 0) for k in ("switched off", "to a filter that's off", "to an oscillator that's off"))
        unscaled = self._dropped.pop("unscaled", 0)
        for kind, n in self._dropped.items():
            self.note(f"{n} route{'s' if n > 1 else ''} {kind}")
        if unscaled:
            self.note(f"kept without the aux that scales them (a source Prism lacks): {unscaled} route{'s' if unscaled > 1 else ''}")
        if idle:
            self.note(f"skipped, as they do nothing in Serum either (off, or to a filter or oscillator that's off): {idle}")

    def preset(self, extras: dict) -> dict:
        doc = {"version": 1, "module": "prism", "name": self.name,
               "values": {k: float(x) for k, x in sorted(self.values.items())}}
        doc.update(extras)
        if any(self.macro_names):
            doc["macro_names"] = self.macro_names
        doc["converted_from"] = {"format": "Serum 2", "author": self.doc.get("presetAuthor", ""), "notes": self.notes}
        return doc
