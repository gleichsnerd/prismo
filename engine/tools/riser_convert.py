#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""Convert theRiser presets (.tfx) to Prism presets.

    python tools/riser_convert.py riser/*.tfx --out converted/ [--bars 2]

A .tfx holds the plugin's 130 controls as 0..1 values ("d_" entries, big-endian doubles), in the
order NAMES lists (the plugin's own names, read from it). theRiser builds a riser from a NOISE,
a SWEEP oscillator gliding in Hz and a CHORD, through a filter (on the sources whose switch is
on; the chord has its own BRIGHTNESS), with distortion, reverb and delay after. Nearly every
control runs from a BEGIN to a CLOSE value along a CURVE while the riser rises, and LFO A or B
can move it.

In Prism that is:
  * RISE, a source going 0 to 1 over RISE SYNC bars (`--bars`; theRiser rises over two at
    120 BPM), on routes whose CURVE is fitted to the control's own and to how its knob reads
    (levels are 12 + 40 log10(x) dB, frequencies even in octaves);
  * the sweep on oscillator A with KEYTRACK off, its mode (saw or square, with SYNC, XMOD,
    PWM or MULTI) a table position plus a warp or unison its SHAPE moves;
  * the chord on B, its UNISON STACKed into the chord type, gliding with the sweep when the
    chord COPIES SWEEP; noise and sweep through F1 when their filter switches are on;
  * MACRO 8 held at 1 as a constant, for controls whose BEGIN is an offset (pan, the levels);
  * ENV 2 holding for the rise and then dying away (VOLUME DECAY), and FALL, from the key's
    release, dropping the filter and pitch.

Converted presets are for your own use and stay on your devices.
"""
from __future__ import annotations

import argparse
import json
import math
import struct
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import serum_convert as sc  # noqa: E402  (Prism's sources, destinations, defaults and table writer)

# The controls in the order a .tfx (and the plugin's state) holds them, as the plugin names them.
# Every one is 0..1; what that reads as is in the unit helpers below (taken from the plugin).
NAMES = """
master_volume_db reverb_preset reverb_time_ms reverb_high_cut_khz reverb_mix delay_time
delay_feedback delay_high_cut_khz delay_mix volume_decay filter_decay pitch_decay
noise_volume_offset_db sweep_volume_offset_db chord_volume_offset_db noise_gain_start_value_db
noise_gain_end_value_db noise_gain_curve_shape noise_gain_lfo_depth_volume
noise_gain_lfo_select sweep_gain_start_value_db sweep_gain_end_value_db sweep_gain_curve_shape
sweep_gain_lfo_depth sweep_gain_lfo_select sweep_freq_start_value_hz sweep_freq_end_value_hz
sweep_freq_curve_shape sweep_freq_lfo_depth sweep_freq_lfo_select sweeposc_shape_start_value
sweeposc_shape_end_value sweeposc_shape_curve_shape sweeposc_shape_lfo_depth
sweeposc_shape_lfo_select chord_gain_start_value_db chord_gain_end_value_db
chord_gain_curve_shape chord_gain_lfo_depth chord_gain_lfo_select filter_freq_start_value_hz
filter_freq_end_value_hz filter_freq_curve_shape filter_freq_lfo_depth filter_freq_lfo_select
filter_reso_start_value filter_reso_end_value filter_reso_curve_shape filter_reso_lfo_depth
filter_reso_lfo_select pan_start_value pan_end_value pan_curve_shape pan_lfo_depth
pan_lfo_select chord_shape_start_value chord_shape_end_value chord_shape_curve_shape
chord_shape_lfo_depth chord_shape_lfo_select chord_brightness_start_value_hz
chord_brightness_end_value_hz chord_brightness_curve_shape chord_brightness_lfo_depth
chord_brightness_lfo_select master_gain_start_value_db master_gain_end_value_db
master_gain_curve_shape master_gain_lfo_depth master_gainlfo_select noise_shape_start_value
noise_shape_end_value noise_shape_curve_shape noise_shape_lfo_depth noise_shape_lfo_select
noise_tune_start_value noise_tune_end_value noise_tune_curve_shape noise_tune_lfo_depth
noise_tune_lfo_select lfo_a_rate_start_value_mhz lfo_a_rate_end_value_mhz
lfo_a_rate_curve_shape lfo_a_depth_start_value lfo_a_depth_end_value lfo_a_depth_curve_shape
lfo_b_depth_start_value lfo_b_depth_end_value lfo_b_depth_curve_shape effect_mix_start_value
effect_mix_end_value effect_mix_curve_shape sweeposc_mode chordosc_mode filter_mode
filter_noise_active filter_sweep_active filter_chord_active lfo_a_shape reserved lfo_b_shape
hidden_101 lfo_b_rate sync_mode sync_offset_bars sync_offset_fine chord_type chord_octave
pumper_rate pumper_depth filter_dist_mode stereo_width invert sweep_freqs_notes
distortion_start_value distortion_end_value distortion_curve_shape distortion_lfo_depth
distortion_lfo_select chord_freq_follow_sweep master_low_cut low_cut_frequency_hz lock_effects
lock_decay lock_pumper transpose_up_switch_note unused3 unused4 unused5 unused6
""".split()
BAR_STEPS = {1: 3, 2: 4, 4: 5, 8: 6, 16: 7, 32: 8}   # Prism's RISE SYNC: 1 BAR .. 32 BARS


def read_tfx(path: Path) -> list:
    """The preset's controls, 0..1, in the order theRiser stores them."""
    b = Path(path).read_bytes()
    out, i = [], 0
    while True:
        j = b.find(b"d_\0\0", i)
        if j < 0 or j + 12 > len(b):
            break
        out.append(struct.unpack(">d", b[j + 4:j + 12])[0])
        i = j + 4
    if len(out) < len(NAMES):
        raise ValueError(f"{path}: {len(out)} controls, expected 130")
    return out


def gain(x: float) -> float:
    """A level knob (BEGIN/CLOSE of a GAIN, the OFFSETs, MASTER) as amplitude: it reads
    12 + 40 log10(x) dB, so -inf at 0, 0 dB at 0.5, +12 dB at 1."""
    return 10 ** (0.6) * x * x


def filter_hz(x: float) -> float:
    """The filters and CHORD BRIGHTNESS: 15 Hz to 20 kHz, evenly in octaves."""
    return 15.0 * (20000.0 / 15.0) ** min(max(x, 0.0), 1.0)


def sweep_hz(x: float) -> float:
    """SWEEP FREQ: 25 Hz to 10 kHz, evenly in octaves."""
    return 25.0 * 400.0 ** min(max(x, 0.0), 1.0)


def lfo_hz(x: float) -> float:
    """LFO A RATE: 0.1 to 30 Hz, evenly in octaves."""
    return 0.1 * 300.0 ** min(max(x, 0.0), 1.0)


def curve(c: float) -> float:
    """theRiser's CURVE (0.5 a straight line) as a Prism route's CURVE (-1..1, 0 straight)."""
    return max(-1.0, min(1.0, (c - 0.5) * 2))


def fit_curve(f, b: float, c: float, cu: float) -> float:
    """The route CURVE that best bends a straight RISE from f(b) to f(c) when theRiser moves the
    knob from b to c along its own curve `cu` and the sound follows f of the knob."""
    if abs(f(c) - f(b)) < 1e-9:
        return 0.0
    k_r = 4.0 ** -curve(cu)
    ts = [(i + 0.5) / 32 for i in range(32)]
    want = [(f(b + (c - b) * t ** k_r) - f(b)) / (f(c) - f(b)) for t in ts]
    best, err = 0.0, 1e9
    for i in range(-40, 41):
        cv = i / 40
        k = 4.0 ** -cv
        e = sum((t ** k - w) ** 2 for t, w in zip(ts, want))
        if e < err:
            best, err = cv, e
    return best


def shape_table(n: int = 2048) -> list:
    """Four frames: sine, triangle, saw, square (the sweep's and chord's SHAPE runs through them)."""
    waves = (lambda p: math.sin(2 * math.pi * p), lambda p: 1 - 4 * abs(p - 0.5),
             lambda p: 2 * p - 1, lambda p: 1.0 if p < 0.5 else -1.0)
    return [w(i / n) for w in waves for i in range(n)]


MODES = ["SawSync", "SawXMod", "SawXMod", "SawMulti", "SawMulti", "SquareSync",
         "SquareXMod", "SquareXMod", "SquarePWM", "SquarePWM", "SquareMulti"]
FILTER_MODES = ["LOW 24", "LOW 12", "BAND", "BAND", "HIGH 24", "HIGH 12", "NOTCH", "NOTCH", "BAND", "ALLPASS", "ALLPASS"]
CHORDS = ["MAJOR", "MAJOR", "MINOR", "MINOR", "POWER", "POWER", "POWER", "OCTAVES", "OCTAVES", None, None]
OCTAVES = [-2, -2, -1, -1, 0, 0, 0, 1, 1, 2, 2]
LFO_A_SHAPES = ["SINE", "SINE", "TRIANGLE", "TRIANGLE", "TRIANGLE", "SAW UP", "SAW UP", "SAW UP", "SAW UP", "SQUARE", "SQUARE"]
LFO_B_SHAPES = ["SINE", "SINE", "TRIANGLE", "TRIANGLE", "SAW UP", "SAW UP", "SAW UP", "SQUARE", "SQUARE", "SAW DOWN", "SAW DOWN"]
# LFO B and the pumper's rates (2 bars .. 1/32) as Prism's divisions
RATES = [14, 13, 12, 12, 11, 8, 7, 6, 4, 2, 1]
# the delay's times (1/32 .. 8/4) as Prism's divisions
DELAY_TIMES = [1, 1, 4, 6, 8, 10, 11, 12, 12, 13, 14]
REVERB_SIZES = [0.6, 0.6, 0.9, 0.9, 0.9, 0.3, 0.3, 0.3, 0.3, 0.7, 0.7]   # hall, stadium, room, abstract
ROUTES = {"F1": 0.0, "F2": 1.0, "BOTH": 2.0, "DIRECT": 3.0}
STACK_NAMES = "DETUNE OCTAVES FIFTHS MAJOR MINOR SUS4 MAJ7 MIN7 POWER".split()
LFO_SHAPE_LIST = ["SINE", "TRIANGLE", "SAW UP", "SAW DOWN", "SQUARE", "RANDOM", "SMOOTH", "DRAWN", "LORENZ", "ROSSLER"]


def pick(table, x: float):
    """A theRiser menu: its 0..1 value read as the plugin does, one entry each tenth."""
    return table[min(len(table) - 1, max(0, int(x * 10 + 0.5)))]


class Riser:
    def __init__(self, vals: list, name: str):
        self.v, self.name, self.notes = vals, name, []
        self.values = sc.prism_defaults()
        self.routes = []

    # -- what the preset says ----------------------------------------------------------------
    def x(self, name: str) -> float:
        return self.v[NAMES.index(name)]

    def group(self, base: str) -> dict:
        """BEGIN, CLOSE, CURVE (raw, 0.5 straight), and for most an LFO DEPTH (-1..1) and which LFO."""
        k = next(i for i, n in enumerate(NAMES) if n.startswith(base + "_start"))
        g = {"begin": self.v[k], "close": self.v[k + 1], "cu": self.v[k + 2]}
        if NAMES[k + 3].endswith("lfo_depth") or "lfo_depth" in NAMES[k + 3]:
            g["depth"] = 2 * self.v[k + 3] - 1
            g["lfo"] = "LFO 2" if self.v[k + 4] >= 0.5 else "LFO 1"
        return g

    # -- building ------------------------------------------------------------------------------
    def route(self, src: str, dest: str, amount: float, curve_: float = 0.0, aux: str = "OFF"):
        if abs(amount) < 1e-4:
            return
        while abs(amount) > 1.0 + 1e-6:              # past one route's reach: more routes, added
            step = 1.0 if amount > 0 else -1.0
            self.routes.append((src, dest, step, aux, curve_))
            amount -= step
        self.routes.append((src, dest, max(-1.0, min(1.0, amount)), aux, curve_))

    def wobble(self, g: dict, dest: str, scale: float):
        if abs(g.get("depth", 0.0)) > 0.01:
            self.route(g["lfo"], dest, g["depth"] * scale)

    def osc(self, o: str, mode_x: float, shape: dict):
        """SAW/SQUARE and the mode's SHAPE knob: SYNC, XMOD (FM), MULTI (unison) or PWM."""
        v, O = self.values, o.upper()
        mode = pick(MODES, mode_x)
        v[f"{o}_position"] = 2 / 3 if mode.startswith("Saw") else 1.0
        kind = mode[3:] if mode.startswith("Saw") else mode[6:]
        b, c = shape["begin"], shape["close"]
        if kind == "Multi":
            if v.get(f"{o}_stack", 0.0) == 0.0:
                v[f"{o}_unison"] = 5.0
            v[f"{o}_detune"] = 5.0 + 45.0 * b
            self.route("RISE", f"{O} DETUNE", (c - b) * 0.45, curve(shape["cu"]))
        else:
            v[f"{o}_warp_mode"] = {"Sync": 2.0, "XMod": 10.0, "PWM": 3.0}[kind]
            v[f"{o}_warp"] = b
            self.route("RISE", f"{O} WARP", c - b, curve(shape["cu"]))
        self.wobble(shape, f"{O} WARP", 0.5)
        return mode

    def build(self, bars: int):
        v, R, x = self.values, self.route, self.x
        rise_s = 4 * bars * 60 / 120
        v.update({"rise_sync": float(BAR_STEPS.get(bars, 4)), "macro8": 1.0, "route": 1.0,   # filters side by side
                  "fall_time": 600.0, "env_attack": 250.0, "env_decay": 10.0, "env_sustain": 1.0, "env_release": 1000.0})

        # -- the three sources' levels: GAIN BEGIN..CLOSE, times their OFFSET, evened so the loudest is 1
        lv = {}
        for src, off in (("noise", "noise"), ("sweep", "sweep"), ("chord", "chord")):
            g = self.group(f"{src}_gain")
            o = gain(x(f"{off}_volume_offset_db"))
            lv[src] = (g, o * gain(g["begin"]), o * gain(g["close"]), o)
        top = max(max(b, c) for _, b, c, _ in lv.values()) or 1.0
        for src, key, dest in (("noise", "noise_level", "NOISE LEVEL"), ("sweep", "a_level", "A LEVEL"),
                               ("chord", "b_level", "B LEVEL")):
            g, b, c, o = lv[src]
            v[key] = b / top
            R("RISE", dest, (c - b) / top, fit_curve(lambda k, o=o: o * gain(k), g["begin"], g["close"], g["cu"]))
            self.wobble(g, dest, 0.5 * max(b, c) / top)

        # -- the sweep: oscillator A, gliding in Hz whatever key is held
        g = self.group("sweep_freq")
        b, c = (12 * math.log2(sweep_hz(k) / 261.63) for k in (g["begin"], g["close"]))
        octave = max(-4, min(4, round(b / 12)))
        semi = max(-12, min(12, round(b - 12 * octave)))
        v.update({"a_keytrack": 0.0, "a_octave": float(octave), "a_semi": float(semi),
                  "a_fine": max(-100.0, min(100.0, 100 * (b - 12 * octave - semi))), "a_random": 0.0, "a_unison": 1.0})
        glide = (c - b) / 48                              # a route moves PITCH four octaves at most
        R("RISE", "A PITCH", glide, curve(g["cu"]))
        self.wobble(g, "A PITCH", 0.25)
        self.osc("a", x("sweeposc_mode"), self.group("sweeposc_shape"))

        # -- the chord: oscillator B, stacked into the chord, through F2 (its BRIGHTNESS)
        chord = pick(CHORDS, x("chord_type"))
        v.update({"b_unison": 3.0 if chord else 1.0, "b_stack": float(STACK_NAMES.index(chord)) if chord else 0.0,
                  "b_detune": 0.0, "b_octave": float(pick(OCTAVES, x("chord_octave"))), "b_random": 0.0})
        if chord is None:
            self.notes.append("chord AS HELD: plays the keys held")
        if x("chord_freq_follow_sweep") < 0.5:            # COPY SWEEP: the chord glides with the sweep
            v.update({"b_keytrack": 0.0, "b_semi": v["a_semi"], "b_fine": v["a_fine"],
                      "b_octave": max(-4.0, min(4.0, v["a_octave"] + v["b_octave"]))})
            R("RISE", "B PITCH", glide, curve(g["cu"]))
        else:
            v["b_keytrack"] = 1.0
        self.osc("b", x("chordosc_mode"), self.group("chord_shape"))

        # -- noise: NOISE SHAPE its colour
        g = self.group("noise_shape")
        v["noise_color"] = 2 * g["begin"] - 1
        R("RISE", "NOISE COLOR", 2 * (g["close"] - g["begin"]), curve(g["cu"]))
        self.wobble(g, "NOISE COLOR", 0.5)
        if abs(x("noise_tune_start_value") - 0.667) > 0.02 or abs(x("noise_tune_end_value") - 0.667) > 0.02:
            self.notes.append("NOISE TUNE not carried over")

        # -- the filter (F1), on the sources whose switch is on; the chord's brightness (F2)
        on = {s: x(f"filter_{s}_active") >= 0.5 for s in ("noise", "sweep", "chord")}
        v["noise_route"] = ROUTES["F1" if on["noise"] else "DIRECT"]
        v["a_route"] = ROUTES["F1" if on["sweep"] else "DIRECT"]
        v["b_route"] = ROUTES["F2"]
        if on["chord"]:
            v["route"] = 0.0                                   # F1 then F2 for the chord: serial
            v["b_route"] = ROUTES["F1"]
            v["f1_type"] = 0.0
        v["sub_level"] = 0.0
        share = math.log(1000.0)                               # Prism's cutoff: 20 Hz-20 kHz, log
        for f, gname, ftype in (("f1", "filter_freq", pick(FILTER_MODES, x("filter_mode"))), ("f2", "chord_brightness", "LOW 12")):
            g = self.group(gname)
            fb, fc = filter_hz(g["begin"]), filter_hz(g["close"])
            v[f"{f}_type"] = float(sc.FILTER_TYPES.index(ftype))
            v[f"{f}_cutoff"] = max(20.0, min(20000.0, fb))
            R("RISE", f"{f.upper()} CUTOFF", math.log(max(20.0, min(20000.0, fc)) / v[f"{f}_cutoff"]) / share, curve(g["cu"]))
            self.wobble(g, f"{f.upper()} CUTOFF", 0.3)
        if on["chord"]:                                        # serial: the chord passes F1, then F2
            v["f1_type"] = float(sc.FILTER_TYPES.index(pick(FILTER_MODES, x("filter_mode"))))
            v["noise_route"] = ROUTES["F1"] if on["noise"] else ROUTES["DIRECT"]
        g = self.group("filter_reso")
        v["f1_reso"] = 0.9 * g["begin"]
        R("RISE", "F1 RESO", 0.9 * (g["close"] - g["begin"]), curve(g["cu"]))

        # -- where it sits, how wide, how loud: offsets from MACRO 8 (held at 1), RISE on to CLOSE
        g = self.group("pan")
        R("MACRO 8", "PAN", 2 * g["begin"] - 1)
        R("RISE", "PAN", 2 * (g["close"] - g["begin"]), curve(g["cu"]))
        self.wobble(g, "PAN", 1.0)
        width = x("stereo_width")
        v["a_width"] = v["b_width"] = width
        g = self.group("master_gain")
        mv = gain(x("master_volume_db"))
        mb, mc = mv * gain(g["begin"]), mv * gain(g["close"])
        mtop = max(mb, mc, 1e-4)
        v["level"] = 0.7
        decay_s = 1.5 * 15 ** x("volume_decay")                # after the rise the riser dies away
        v.update({"env2_attack": 0.0, "env2_hold": rise_s * 1000, "env2_decay": decay_s * 1000 / 3,
                  "env2_sustain": 0.0, "env2_release": 50.0})
        R("MACRO 8", "AMP", mb / mtop - 1 - 1)
        R("ENV 2", "AMP", 1.0)
        R("RISE", "AMP", (mc - mb) / mtop, fit_curve(lambda k: gain(k), g["begin"], g["close"], g["cu"]))
        self.wobble(g, "AMP", 0.5)

        # -- the LFOs: A's rate runs BEGIN..CLOSE; B and the pumper keep time
        g = self.group("lfo_a_rate")
        v["lfo1_rate"] = lfo_hz(g["begin"])
        v["lfo1_shape"] = float(LFO_SHAPE_LIST.index(pick(LFO_A_SHAPES, x("lfo_a_shape"))))
        R("RISE", "LFO 1 RATE", math.log(lfo_hz(g["close"]) / lfo_hz(g["begin"])) / math.log(300.0), curve(g["cu"]))
        v["lfo2_sync"] = float(pick(RATES, x("lfo_b_rate")))
        v["lfo2_shape"] = float(LFO_SHAPE_LIST.index(pick(LFO_B_SHAPES, x("lfo_b_shape"))))
        pump = x("pumper_depth")
        if pump > 0.01:
            v.update({"lfo3_sync": float(pick(RATES, x("pumper_rate"))), "lfo3_shape": float(LFO_SHAPE_LIST.index("SAW UP"))})
            R("LFO 3", "AMP", 0.5 * pump)
            R("MACRO 8", "AMP", -0.5 * pump)

        # -- effects: distortion, then reverb and delay, their wet riding EFFECT MIX
        e = self.group("effect_mix")
        slot = 0
        d = self.group("distortion")
        if max(d["begin"], d["close"]) > 0.02:
            slot += 1
            mode = pick([1, 1, 0, 0, 2, 2, 2, 6, 6, 7, 7], x("filter_dist_mode"))   # tube, soft, hard, asym, crush
            v.update({f"fx{slot}_type": float(sc.FX_TYPES.index("DISTORTION")), f"fx{slot}_mix": 1.0,
                      f"fx{slot}_a": d["begin"], f"fx{slot}_b": mode / 8, f"fx{slot}_c": 0.0, f"fx{slot}_d": 1.0,
                      f"fx{slot}_e": 0.5, f"fx{slot}_f": 0.667})
            R("RISE", f"FX {slot} A", d["close"] - d["begin"], curve(d["cu"]))
        for kind, mix in (("REVERB", x("reverb_mix")), ("DELAY", x("delay_mix"))):
            if mix < 0.01:
                continue
            slot += 1
            v[f"fx{slot}_type"] = float(sc.FX_TYPES.index(kind))
            if kind == "REVERB":
                t = 0.0175 * 2 ** (10 * x("reverb_time_ms"))
                hc = 1000.0 * 20 ** x("reverb_high_cut_khz")
                knobs = [pick(REVERB_SIZES, x("reverb_preset")), math.log(max(0.3, min(20.0, t)) / 0.3) / math.log(20 / 0.3),
                         max(0.0, min(1.0, 1 - math.log(hc / 800) / math.log(25))), 0.1, 0.8, 0.2]
            else:
                hc = 1000.0 * 20 ** x("delay_high_cut_khz")
                knobs = [0.5, 0.5, x("delay_feedback"), math.log(hc / 200) / math.log(100), 0.5,
                         pick(DELAY_TIMES, x("delay_time")) / 15]
            for j, k in enumerate(knobs):
                v[f"fx{slot}_{'abcdef'[j]}"] = k
            # the wet: up to half way the dry stays whole (Prism's time effects), so MIX = wet / 2
            v[f"fx{slot}_mix"] = 0.5 * mix * e["begin"]
            R("RISE", f"FX {slot} MIX", 0.5 * mix * (e["close"] - e["begin"]), curve(e["cu"]))
        if x("master_low_cut") >= 0.5:                        # MASTER LOW CUT: a UTILITY slot's low cut
            slot += 1
            v.update({f"fx{slot}_type": float(sc.FX_TYPES.index("UTILITY")), f"fx{slot}_mix": 1.0,
                      f"fx{slot}_a": 0.5, f"fx{slot}_b": 0.5, f"fx{slot}_c": 0.5, f"fx{slot}_d": 0.0,
                      f"fx{slot}_e": 0.0, f"fx{slot}_lo": 10.0 + 790.0 * x("low_cut_frequency_hz")})

        # -- the key let go: filter and pitch drop
        R("FALL", "F1 CUTOFF", -0.3 * (1 - x("filter_decay")))
        R("FALL", "PITCH", -0.25 * (1 - x("pitch_decay")))
        self.notes.append(f"the rise runs {bars} bars from the key; after it the riser dies away over ~{decay_s:.0f} s")

        # -- the routes into Prism's 64
        if len(self.routes) > sc.ROUTES:
            self.notes.append(f"{len(self.routes) - sc.ROUTES} routes past Prism's {sc.ROUTES} left out")
        for k in range(sc.ROUTES):
            s, d_, a, aux, cu = self.routes[k] if k < len(self.routes) else ("OFF", "OFF", 0.0, "OFF", 0.0)
            v[f"mod{k + 1}_source"] = float(sc.P_SOURCES.index(s))
            v[f"mod{k + 1}_dest"] = float(sc.P_DESTS.index(d_))
            v[f"mod{k + 1}_amount"] = round(a, 4)
            v[f"mod{k + 1}_aux"] = float(sc.P_SOURCES.index(aux))
            v[f"mod{k + 1}_bipolar"] = 0.0
            v[f"mod{k + 1}_curve"] = round(cu, 4)
        for k, val in list(v.items()):
            v[k] = float(val)
        return self


def convert(path: Path, out: Path, bars: int = 2) -> tuple:
    name = Path(path).stem.split("-", 1)[-1].lstrip("0123456789_").replace("_", " ").strip() or Path(path).stem
    r = Riser(read_tfx(path), name).build(bars)
    out.mkdir(parents=True, exist_ok=True)
    table = out / "tables" / "riser shapes.wav"
    if not table.is_file():
        sc.write_table(table, shape_table(), 2048)
    doc = {"version": 1, "module": "prism", "name": name, "values": r.values,
           "wavetables": {"a": "tables/riser shapes.wav", "b": "tables/riser shapes.wav"},
           "macro_names": [""] * 7 + ["(held at 1)"],
           "converted_from": {"from": "theRiser", "file": Path(path).name, "notes": r.notes}}
    jp = out / f"{name}.json"
    jp.write_text(json.dumps(doc, indent=1))
    return name, jp, r.notes


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("files", nargs="+", type=Path)
    ap.add_argument("--out", type=Path, required=True)
    ap.add_argument("--bars", type=int, default=2, choices=sorted(BAR_STEPS), help="how long the rise takes")
    a = ap.parse_args(argv)
    for f in a.files:
        name, jp, notes = convert(f, a.out, a.bars)
        print(f"{name}  ->  {jp}")
        for n in notes:
            print(f"    - {n}")


if __name__ == "__main__":
    main()
