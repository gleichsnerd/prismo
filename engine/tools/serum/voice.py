# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""Filters, envelopes, LFOs, macros, and how the voice plays."""
from __future__ import annotations

import math

from .meaning import (
    DIVISION_BEATS, ENV_DEFAULT, FILTER_DEFAULT, FILTER_TYPES, RACK_DRIVE, SRC_MACRO, SRC_VEL, clamp, cutoff_hz,
    cutoff_scale, filter_type, pp,
)
from .measured import FLEVEL_ROUTE, FLEVEL_VEL, LFO_DEFAULT_RATE, route_bend


class Voice:
    def set_filter(self, k):
        v, n = self.values, f"f{k + 1}"
        q = pp(self.doc.get(f"VoiceFilter{k}"))
        if q.get("kParamEnable", 0) < 0.5:
            v[f"{n}_type"] = 0.0
            return
        q = {**FILTER_DEFAULT, **q}
        t, exact = filter_type(q["kParamType"])
        if t == 0:
            self.note(f"filter {k + 1} ({q['kParamType']}) left out")
            v[f"{n}_type"] = 0.0
            return
        if not exact:
            self.note(f"filter {k + 1} {q['kParamType']} made {FILTER_TYPES[t].lower()}")
        v[f"{n}_type"] = float(t)
        v[f"{n}_cutoff"] = clamp(cutoff_hz(q["kParamFreq"]) * cutoff_scale(q["kParamType"]), 20, 20000)
        v[f"{n}_reso"] = clamp(q["kParamReso"] / 100, 0, 1)
        v[f"{n}_drive"] = clamp(q["kParamDrive"] / 100, 0, 1)
        v[f"{n}_mix"] = clamp(q["kParamWet"] / 100, 0, 1)
        v[f"{n}_var"] = clamp(q["kParamVar"] / 100, 0, 1)
        if q["kParamType"] == "PP12":
            # measured (t303-t305): a bell at the cutoff whose RESO is its gain, about -6 dB at 0,
            # flat at 50 and +7 dB, narrower, at 100: Prism's PEAK with VAR the gain, RESO the width
            r = clamp(q["kParamReso"] / 100, 0, 1)
            v[f"{n}_var"] = 0.25 + 0.5 * r if r <= 0.5 else 0.5 + 0.3 * (r - 0.5)
            v[f"{n}_reso"] = 0.9 * r
        if q["kParamType"] == "Allpasses":
            # measured (t310, t311): RESO doesn't ring it (100 is still flat), VAR is its damping
            # (90 a darkening, combed, from a few hundred Hz): no feedback here, the damping left out
            v[f"{n}_reso"], v[f"{n}_var"] = 0.0, 0.5
            if q.get("kParamVar", 0.0) > 30:
                self.note(f"filter {k + 1} Allpasses: its damping left out")
        if q["kParamType"] == "LH12":
            # measured (t309): a 12 dB low-pass at the cutoff, resonating harder than Prism's (its 50
            # is Prism's 0.7-0.75; its FREQ knob a high-pass left low)
            v[f"{n}_reso"] = clamp(q["kParamReso"] / 100 * 1.5, 0, 0.95)
        if q["kParamType"] == "RM":
            v[f"{n}_var"] = 0.0   # measured (t141, t158, t160): VAR and RESO do nothing to Serum's ring mod
        v[f"{n}_spread"] = clamp(q.get("kParamStereo", 0.0) / 100, 0, 1)
        self.set_filter_level(k, q.get("kParamLevelOut"))
        # Serum's key tracking turns about a lower note than Prism's middle C: at 100% its
        # cutoff sits 5 times the knob's around middle C (measured on chords from G3 to G4)
        kt = q.get("kParamKeyTrack", 0.0)
        kt = clamp(kt / 100 if kt > 1 else kt, 0, 1)
        v[f"{n}_key"] = kt
        v[f"{n}_cutoff"] = clamp(v[f"{n}_cutoff"] * 5.0 ** kt, 20, 20000)

    def set_filter_level(self, k, lo):
        """Serum's filter LEVEL (0-1, 0.5 left alone) is a square law: twice the setting, squared
        (t410/t411: 0 silent, 0.5 as it was, 1 +12 dB). Prism's F > MAIN carries it, as it stands
        with the macros where they sit and velocity at a render's 0.8; a route keeps its slope there
        (Prism's F LEVEL route moves the level by a share of it)."""
        n = f"f{k + 1}"
        self.flevel_scale[k] = FLEVEL_ROUTE
        if lo is None:
            return
        here = lo
        for m in self.doc.values():
            if not (isinstance(m, dict) and m.get("destModuleTypeString") == "VoiceFilter" and
                    int(m.get("destModuleID", -1)) == k and m.get("destModuleParamName") == "kParamLevelOut"):
                continue
            amt = pp(m).get("kParamAmount", 0.0) / 100
            src = (m.get("source") or [0])[0]
            if src in SRC_MACRO:
                here += amt * pp(self.doc.get(f"Macro{src - SRC_MACRO.start}")).get("kParamValue", 0.0) / 100
            elif src == SRC_VEL:
                here += amt * FLEVEL_VEL
        here = clamp(here, 0, 1)
        g = (here / 0.5) ** 2
        self.values[f"{n}_out"] = round(clamp(g, 0, 4), 4) if g < 1 - 1e-3 or g > 1 + 1e-3 else 1.0
        # a route's share of the level, a whole knob's worth, as the square law moves it from here
        self.flevel_scale[k] = clamp(FLEVEL_ROUTE * 0.5 / max(here, 0.05), 0, 8)
        if g < 1e-3:
            self.note(f"filter {k + 1} LEVEL at nothing: heard only through its sends")

    @staticmethod
    def bend(v: float) -> float:
        """How hard a Serum envelope curve (0-100) bends a stage, as k in (1 - e^-kx) / (1 - e^-k).
        Measured from Serum: straight at 50, k 2.1 at its default 66.6, 5.4 at 75 and -5.4 at 25
        (slow first) the same for attacks, decays and releases."""
        d = v - 50.0
        return math.copysign(0.548 * (math.exp(abs(d) / 10.48) - 1.0), d)

    def rise_curve(self, v: float) -> float:
        """A Serum attack curve as Prism's, fitted on 1 s attacks at curves 25-85 (t405: within
        about 1 dB over the whole rise): 0.65 tanh((v - 50) / 28); at 0 Serum stays silent until the end, at 100 it's there at once."""
        if v <= 0.5 or v >= 99.5:   # (100: there at once)
            return -1.0 if v <= 0.5 else 1.0
        return clamp(0.65 * math.tanh((v - 50.0) / 28.0), -1, 1)

    @classmethod
    def fall_curve(cls, v: float) -> float:
        """A Serum decay or release curve as Prism's: Prism's fall is k = 6.9 * 4^c from c = 0 up,
        and below 0 runs log(1 + k) straight down to k = -66 at -1."""
        k = cls.bend(v)
        if k >= 6.9078:
            return clamp(math.log(k / 6.9078) / math.log(4.0), -1, 1)
        g = math.copysign(math.log1p(abs(k)), k)
        return clamp((g - 2.0677) / 6.2724, -1, 1)

    def set_envs(self):
        v = self.values
        e = {**ENV_DEFAULT, **pp(self.doc.get("Env0"))}
        v["env_attack"] = clamp(e["kParamAttack"] * 1000, 0.5, 5000)
        v["env_decay"] = clamp(e["kParamDecay"] * 1000, 5, 10000)
        v["env_sustain"] = clamp(e["kParamSustain"], 0, 1) ** 2  # Serum's amp sustain is a level in dB: 0.5 is -12
        v["env_release"] = clamp(e["kParamRelease"] * 1000, 5, 10000)
        v["amp_hold"] = clamp(e["kParamHold"] * 1000, 0, 5000)
        v["amp_curve_a"] = self.rise_curve(e["kParamCurve1"])
        v["amp_curve_d"] = self.fall_curve(e["kParamCurve2"])
        v["amp_curve_r"] = self.fall_curve(e["kParamCurve3"])
        for k in (1, 2, 3):
            e = {**ENV_DEFAULT, **pp(self.doc.get(f"Env{k}"))}
            n = f"env{k + 1}"
            v[f"{n}_attack"] = clamp(e["kParamAttack"] * 1000, 0.5, 10000)
            v[f"{n}_hold"] = clamp(e["kParamHold"] * 1000, 0, 5000)
            v[f"{n}_decay"] = clamp(e["kParamDecay"] * 1000, 5, 20000)
            v[f"{n}_sustain"] = clamp(e["kParamSustain"], 0, 1) ** 2   # in dB as the amp's (measured)
            v[f"{n}_release"] = clamp(e["kParamRelease"] * 1000, 5, 20000)
            v[f"{n}_curve_a"] = self.rise_curve(e["kParamCurve1"])
            v[f"{n}_curve_d"] = self.fall_curve(e["kParamCurve2"])
            v[f"{n}_curve_r"] = self.fall_curve(e["kParamCurve3"])

    def set_lfo(self, i):
        l, v = self.doc.get(f"LFO{i}") or {}, self.values
        q = pp(l)
        n = f"lfo{i + 1}"
        sync = q.get("kParamBeatSync", 1.0) >= 0.5
        # left alone a synced LFO runs a quarter note (t337b: shown as 1/4, half a second at 120)
        rate = q.get("kParamRate", LFO_DEFAULT_RATE if sync else 2.0) * (10.0 if q.get("kParamRate10x", 0) >= 0.5 else 1.0)   # free: Hz (measured)
        if sync:
            beats = 8.0 / max(rate, 1e-3)   # measured: 2 a bar, 4 two beats (a rate as at 30 BPM)
            if q.get("kParamDotted", 0) >= 0.5:
                beats *= 0.75   # measured: dotted runs it a quarter faster; triplets changed nothing
            v[f"{n}_sync"] = float(min(range(1, 16), key=lambda d: abs(math.log(DIVISION_BEATS[d] / beats))))
        else:
            v[f"{n}_sync"] = 0.0
            v[f"{n}_rate"] = clamp(rate, 0.02, 40)
        v[f"{n}_mode"] = 0.0 if q.get("kParamMode") == "Free" else 2.0 if q.get("kParamMode") == "Envelope" else 1.0
        kind, name = str(q.get("kParamType", "")), (l.get("curveDisplayName") or "").lower()
        curve = l.get("curveData") or {}
        if kind == "RandomSH":
            s = 5
        elif kind == "Lorenz":
            s = 8
        elif kind == "Rossler":
            s = 9
        elif name in ("sine", "sin"):
            s = 0
        elif "saw" in name or "ramp" in name:
            s = 2
        elif "square" in name or "pulse" in name:
            s = 4
        elif curve.get("xVals") and curve.get("yVals"):
            s = 7
            self.lfo_shapes[i + 1] = self.drawn(curve)
        else:
            s = 1
        v[f"{n}_shape"] = float(s)

    @staticmethod
    def drawn(curve: dict, n: int = 64) -> list:
        """A drawn LFO (points from 0 to 1, y down from the top, each segment's bend) as n values -1..1."""
        xs, ys = list(curve["xVals"]), list(curve["yVals"])
        cs = list(curve.get("curveVals") or [])
        out = []
        for j in range(n):
            x = j / (n - 1)
            k = max(0, min(len(xs) - 2, next((i for i in range(len(xs) - 1) if xs[i + 1] >= x), len(xs) - 2)))
            span = xs[k + 1] - xs[k]
            t = 0.0 if span <= 0 else (x - xs[k]) / span
            c = cs[k] if k < len(cs) else 0.5
            t = route_bend(t, c)
            y = ys[k] + (ys[k + 1] - ys[k]) * t
            out.append(round(clamp(1 - 2 * y, -1, 1), 4))
        return out

    def set_macros(self):
        for k in range(8):
            m = self.doc.get(f"Macro{k}") or {}
            val = pp(m).get("kParamValue", 0.0)
            # (a test render moved a Fine route by twice the macro's setting, but doubling broke the
            # factory presets that lean on macros: kept as set, an open question)
            self.values[f"macro{k + 1}"] = clamp(val / 100, 0, 1)   # 0-100 always (t116-t122)
            self.macro_names[k] = str(m.get("name") or "").strip()

    def set_voice(self):
        v, g = self.values, pp(self.doc.get("Global0"))
        v["mod_wheel"] = clamp(g.get("kParamModWheel", 0.0) / 100, 0, 1)   # where the preset leaves it
        if g.get("kParamMonoToggle", 0) >= 0.5:
            v["play_mode"] = 2.0 if g.get("kParamLegato", 0) >= 0.5 else 1.0
        if g.get("kParamPortamentoTime"):
            v["glide"] = clamp(g["kParamPortamentoTime"] * 1000, 0, 2000)
        v["route"] = 1.0  # Serum's filters run side by side, each source shared out by its BALANCE
        v["rack_drive"] = RACK_DRIVE   # set again after LEVEL is evened out
