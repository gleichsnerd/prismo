#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""Turn AIR Iona presets (.xpl) into Prism presets, with their arpeggio.

On your own computer, from your own presets: what this writes stays
yours, and nothing here ships a preset. Each preset becomes "<name>.json"
in --out (a Prism patch, see docs/patch-format.md), and a line in the report
for what didn't come across.

    python3 tools/iona_convert.py ~/iona/*.xpl --out ~/prism-iona

Run `make` in engine/ first: the presets are played to even out their levels.
For a Pocketry app, copy --out into its user folder's presets/prism/.

Iona is a one-oscillator monosynth: saw, pulse (its width set by hand,
the LFO or the envelope), sub and noise into a 24 dB low-pass, one
envelope for filter and amp, one LFO, glide, an arpeggiator and a
128-step sequencer, then lo-fi, delay, reverb and EQ. In Prism that is:
A the saw and B the pulse (both on the built-in table, the pulse width as
B's position past the square), the sub and noise, filter 1 a ladder,
envelope 2 copying the amp envelope for the filter, LFO 1, MONO or
LEGATO play with glide, and the effects in the rack in Iona's order.
The arpeggiator goes into the preset as a player ("player": an
ARPEGGIO's settings), which Pocketry starts when the preset loads.

Not carried: the step sequencer's notes, the envelope triggered by the
LFO (played as a fresh attack per note), the mod wheel's vibrato, the
filter's resonance on the delay's feedback, and pitch bend ranges.
The glide mode LEGATO plays as Prism's LEGATO, which also keeps the
envelope going.

The file: XML around a JUCE MemoryBlock (base64 of its own), holding
"ACVS", a header naming the plugin, then Iona's 484 controls as 0..1
floats in the plugin's own order, then the preset's name. Only the
standard library is needed.
"""
from __future__ import annotations

import argparse
import json
import math
import re
import struct
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from serum_convert import (FILTER_TYPES, FX_TYPES, LOUDNESS, P_DESTS, P_SOURCES,  # noqa: E402
                           clamp, loudness, norm_log, prism_defaults, safe)


# -- reading ---------------------------------------------------------------------------
class NotIona(ValueError):
    pass


_B64 = ".ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+"


def memory_block(text: str) -> bytes:
    """JUCE's MemoryBlock::toBase64Encoding: "<size>.<chars>", six bits a
    character, least significant first."""
    size, dot, chars = text.strip().partition(".")
    if not dot or not size.isdigit():
        raise NotIona("no plugin state")
    n = int(size)
    out, bit = bytearray(n), 0
    for ch in chars:
        v = _B64.find(ch)
        if v < 0:
            continue
        for i in range(6):
            if v >> i & 1 and bit >> 3 < n:
                out[bit >> 3] |= 1 << (bit & 7)
            bit += 1
    return bytes(out)


# Iona's controls, in its order (the first 51; the step sequencer's 384 follow, then the rest)
NAMES = ("volume transpose wheel_lfo glide_mode glide_time lfo_shape lfo_sync lfo_speed lfo_pitch range pw "
         "pw_source saw pulse sub_type sub noise cutoff reso env_amount lfo_cutoff key vca_mode env_trig attack "
         "decay sustain release reserved1 reserved2 reserved3 arp_up arp_down arp_updown arp_gate arp_hold "
         "arp_octaves seq_record seq_play seq_clear seq_left seq_right seq_step seq_steps seq_tie seq_legato "
         "seq_rest seq_transpose clock speed swing").split()
SEQ = 51, 384
TAIL = ("seq_locked color lofi decimator bitcrush lofi_mix bend_up bend_down bend_cutoff "
        "r0 r1 r2 r3 r4 r5 r6 r7 "
        "delay delay_time delay_sync delay_ratio delay_feedback delay_damp delay_reso delay_reso_freq delay_hpf "
        "delay_width delay_mix "
        "reverb predelay pre_low pre_high diffusion rev_decay damp_low damp_high rev_mod_speed rev_mod_amount "
        "rev_width reverb_mix "
        "eq low_gain low_freq mid_gain mid_freq mid_q high_gain high_freq eq_out").split()
COUNT = 484


def read(path) -> dict:
    """{"name", "values": {control: 0..1}, "sequence": [384 floats]} of an Iona preset."""
    text = Path(path).read_text(errors="replace")
    if "Iona" not in text[:2000]:
        raise NotIona("not an Iona preset")
    m = re.search(r"<state>(.*?)</state>", text, re.S)
    if not m:
        raise NotIona("no <state>")
    data = memory_block(m.group(1))
    if data[:4] != b"ACVS" or b"Iona" not in data[4:72]:
        raise NotIona("not Iona's state")
    n = struct.unpack_from("<I", data, 76)[0]
    if n != COUNT:
        raise NotIona(f"{n} controls (this reads Iona's {COUNT})")
    f = [round(x, 6) for x in struct.unpack_from(f"<{n}f", data, 80)]
    rest = data[80 + 4 * n:]
    name = rest.split(b"\0", 1)[0].decode("utf-8", "replace").strip()
    if not name:
        pm = re.search(r"<preset>(.*?)</preset>", text)
        name = pm.group(1).strip() if pm else Path(path).stem
    values = dict(zip(NAMES, f[:SEQ[0]]))
    values.update(zip(TAIL, f[SEQ[0] + SEQ[1]:]))
    return {"name": name, "values": values, "sequence": list(f[SEQ[0]:SEQ[0] + SEQ[1]])}


# -- what Iona's choices are -------------------------------------------------------------
def pick(v: float, n: int) -> int:
    """A stepped control's choice of n, from its 0..1."""
    return int(clamp(round(v * (n - 1)), 0, n - 1))


# Iona's note values (LFO sync, arp speed), in beats
IONA_DIVS = (8, 7, 6, 5, 4, 3, 8 / 3, 2, 1.5, 4 / 3, 1, 0.75, 2 / 3, 0.5, 0.375, 1 / 3, 0.25, 0.125)
# the delay's, in beats
DELAY_DIVS = (0.125, 1 / 6, 0.1875, 0.25, 1 / 3, 0.375, 0.5, 2 / 3, 0.75, 1, 4 / 3, 1.5, 2, 2.5, 3, 3.5, 4, 5, 6, 8)
# Prism's (its SYNC choices)
DIVISIONS = ("OFF", "1/32", "1/16T", "1/16", "1/8T", "1/16D", "1/8", "1/4T", "1/8D", "1/4", "1/2T", "1/4D",
             "1/2", "1 BAR", "2 BAR", "4 BAR")
DIVISION_BEATS = (0.0, 0.125, 1 / 6, 0.25, 1 / 3, 0.375, 0.5, 2 / 3, 0.75, 1.0, 4 / 3, 1.5, 2.0, 4.0, 8.0, 16.0)
LFO_SHAPES = {0: 2, 1: 3, 2: 1, 3: 0, 4: 4, 5: 4, 6: 5, 7: 6, 8: 5}   # Iona's nine -> Prism's


def division(beats: float) -> tuple[int, bool]:
    """The nearest of Prism's note values (index), and whether it's exact."""
    best = min(range(1, len(DIVISION_BEATS)), key=lambda i: abs(math.log(DIVISION_BEATS[i] / beats)))
    return best, abs(DIVISION_BEATS[best] / beats - 1) < 0.01


def exp_range(v: float, lo: float, hi: float) -> float:
    return lo * (hi / lo) ** clamp(v, 0.0, 1.0)


def taper(v: float, lo: float, hi: float, power: float = 3.0) -> float:
    """A time knob's 0..1 to its value: most of the travel on the short end."""
    return lo + (hi - lo) * clamp(v, 0.0, 1.0) ** power


# -- converting ----------------------------------------------------------------------------
class Convert:
    def __init__(self, doc: dict, defaults: dict):
        self.name = doc["name"]
        self.q = doc["values"]
        self.v = dict(defaults)
        self.notes: list[str] = []
        self.routes = 0
        self.fx = 0
        self.player = None
        self.voice()
        self.filter_env()
        self.lfo()
        self.effects()
        self.arp(doc["sequence"])

    def note(self, s: str) -> None:
        if s not in self.notes:
            self.notes.append(s)

    def route(self, source: str, dest: str, amount: float, bipolar: bool = False) -> None:
        if abs(amount) < 1e-4:
            return
        self.routes += 1
        r = f"mod{self.routes}_"
        self.v[r + "source"] = float(P_SOURCES.index(source))
        self.v[r + "dest"] = float(P_DESTS.index(dest))
        self.v[r + "amount"] = clamp(amount, -1.0, 1.0)
        self.v[r + "bipolar"] = 1.0 if bipolar else 0.0

    def voice(self) -> None:
        q, v = self.q, self.v
        octave = pick(q["range"], 4) - 1                   # 16' 8' 4' 2'
        semi = round((q["transpose"] - 0.5) * 24)
        for w in "abc":
            v[f"{w}_level"] = 0.0
        for w, level in (("a", q["saw"]), ("b", q["pulse"])):
            v.update({f"{w}_level": clamp(level, 0, 1), f"{w}_octave": float(octave), f"{w}_semi": float(semi),
                      f"{w}_unison": 1.0, f"{w}_warp": 0.0, f"{w}_warp_mode": 0.0, f"{w}_warp2": 0.0,
                      f"{w}_phase": 0.0, f"{w}_random": 0.0, f"{w}_pan": 0.0, f"{w}_type": 0.0, f"{w}_route": 0.0})
        v["a_position"] = 0.5                              # the built-in table: saw half way, square at 3/4
        src = pick(q["pw_source"], 3)                      # ENV, MANUAL, LFO
        pw = clamp(q["pw"], 0, 1)
        if src == 1:
            v["b_position"] = 0.75 + 0.25 * pw            # past the square, narrower
        elif src == 2:
            v["b_position"] = 0.75 + 0.125 * pw
            self.route("LFO 1", "B POSITION", 0.125 * pw, bipolar=True)
        else:
            v["b_position"] = 0.75
            self.route("ENV 2", "B POSITION", 0.25 * pw)
        sub = pick(q["sub_type"], 3)                       # 2 OCT NARROW, 2 OCT, 1 OCT
        v.update({"sub_level": clamp(q["sub"], 0, 1), "sub_octave": 1.0 if sub == 2 else 0.0,
                  "sub_shape": 3.0, "sub_route": 0.0})
        if sub == 0 and q["sub"] > 0.01:
            self.note("narrow sub pulse played as a square")
        v.update({"noise_level": clamp(q["noise"], 0, 1), "noise_type": 0.0, "noise_route": 0.0, "noise_color": 0.0})
        # the filter: a ladder, its cutoff 30 Hz..20 kHz at the keyboard's low C (36); Prism
        # tracks the keys from middle C, two octaves up
        cut = exp_range(q["cutoff"], 30, 20000) * 2 ** (2 * clamp(q["key"], 0, 1))
        v.update({"f1_type": float(FILTER_TYPES.index("LADDER")), "f1_cutoff": clamp(cut, 20, 20000),
                  "f1_reso": clamp(q["reso"] * 0.98, 0, 1), "f1_key": clamp(q["key"], 0, 1), "f1_mix": 1.0,
                  "f1_drive": 0.1, "f2_type": 0.0, "route": 0.0})
        # the envelope (ms): SH-style ranges, tapered
        a, d = taper(q["attack"], 1.5, 4000, 2), taper(q["decay"], 2, 10000, 2)
        s, r = clamp(q["sustain"], 0, 1), taper(q["release"], 2, 10000, 2)
        self.env = (a, d, s, r)
        if pick(q["vca_mode"], 2) == 1:                    # ENV
            v.update({"env_attack": clamp(a, 0.5, 5000), "env_decay": clamp(d, 5, 10000), "env_sustain": s,
                      "env_release": clamp(r, 5, 10000)})
        else:                                              # GATE: on while held
            v.update({"env_attack": 0.5, "env_decay": 5.0, "env_sustain": 1.0, "env_release": 5.0})
        trig = pick(q["env_trig"], 3)                      # LFO, GATE, GATE+TRIG
        if trig == 0:
            self.note("envelope triggered by the LFO: played as a fresh attack per note")
        glide_mode = pick(q["glide_mode"], 3)              # ALL, LEGATO, OFF
        legato = trig == 1 or glide_mode == 1
        v["play_mode"] = 2.0 if legato else 1.0
        v["glide"] = 0.0 if glide_mode == 2 else clamp(taper(q["glide_time"], 10, 5000, 2), 0, 2000)
        if q["bend_cutoff"] > 0.01:
            self.route("PITCH BEND", "F1 CUTOFF", 0.3 * q["bend_cutoff"], bipolar=True)
        v["level"] = 0.7 * clamp(q["volume"], 0.05, 1)

    def filter_env(self) -> None:
        a, d, s, r = self.env
        self.v.update({"env2_attack": clamp(a, 0.5, 10000), "env2_decay": clamp(d, 5, 20000), "env2_sustain": s,
                       "env2_release": clamp(r, 5, 20000), "env2_hold": 0.0})
        self.route("ENV 2", "F1 CUTOFF", 0.9 * self.q["env_amount"])

    def lfo(self) -> None:
        q, v = self.q, self.v
        v["lfo1_shape"] = float(LFO_SHAPES[pick(q["lfo_shape"], 9)])
        v["lfo1_mode"] = 0.0
        if pick(q["lfo_sync"], 2):
            i, exact = division(IONA_DIVS[pick(q["lfo_speed"], len(IONA_DIVS))])
            v["lfo1_sync"] = float(i)
            if not exact:
                self.note("LFO note value rounded to the nearest")
        else:
            v["lfo1_sync"] = 0.0
            v["lfo1_rate"] = clamp(exp_range(q["lfo_speed"], 0.1, 30), 0.02, 40)
        self.route("LFO 1", "PITCH", 0.25 * q["lfo_pitch"], bipolar=True)
        self.route("LFO 1", "F1 CUTOFF", 0.25 * q["lfo_cutoff"], bipolar=True)

    def slot(self, kind: str, mix: float, knobs) -> None:
        self.fx += 1
        f = f"fx{self.fx}_"
        self.v[f + "type"] = float(FX_TYPES.index(kind))
        self.v[f + "mix"] = clamp(mix, 0, 1)
        for k, x in zip("abcdef", knobs):
            self.v[f + k] = clamp(x, 0, 1)

    def effects(self) -> None:
        q = self.q
        for i in range(1, 9):
            self.v[f"fx{i}_type"] = 0.0
        if q["lofi"] >= 0.5:
            mix = clamp(q["lofi_mix"], 0, 1)
            if q["decimator"] > 0.01:
                self.slot("DISTORTION", mix, [0.6 * q["decimator"], 7 / 8, 0, 1, 0.5, 0.667])
            if q["bitcrush"] > 0.01:
                self.slot("DISTORTION", mix, [q["bitcrush"], 1.0, 0, 1, 0.5, 0.667])
        if q["delay"] >= 0.5 and q["delay_mix"] > 0.005:
            if pick(q["delay_sync"], 2):
                i, exact = division(DELAY_DIVS[pick(q["delay_time"], len(DELAY_DIVS))])
                if not exact:
                    self.note("delay note value rounded to the nearest")
                sync = i / (len(DIVISIONS) - 1)
                tl = 0.5
            else:
                sync, tl = 0.0, q["delay_time"]
            mode = 0.0 if q["delay_width"] > 0.25 else 1.0     # stereo, or mono when narrow
            self.slot("DELAY", q["delay_mix"] / 2,
                      [tl, q["delay_ratio"], q["delay_feedback"] / 1.1, q["delay_damp"], mode, sync])
            if q["delay_reso"] > 0.01:
                self.note("delay feedback resonance not carried")
        if q["reverb"] >= 0.5 and q["reverb_mix"] > 0.005:
            dec = clamp(q["rev_decay"], 0, 1)
            self.slot("REVERB", q["reverb_mix"] / 2,
                      [0.3 + 0.6 * dec, dec, 1 - q["damp_high"], q["predelay"], q["rev_width"], q["pre_low"] * 0.5])
        if q["eq"] >= 0.5:
            def gain(x):
                return 0.5 + (x - 0.5) * 0.625                 # +-15 dB of Prism's +-24
            self.slot("EQ", 1.0, [norm_log(exp_range(q["low_freq"], 30, 600), 20, 20000), gain(q["low_gain"]), 0.0,
                                  norm_log(exp_range(q["high_freq"], 1500, 16000), 20, 20000), gain(q["high_gain"]), 0.0])
            if abs(q["mid_gain"] - 0.5) > 0.01:
                self.slot("EQ", 1.0, [norm_log(exp_range(q["mid_freq"], 150, 8000), 20, 20000), gain(q["mid_gain"]),
                                      clamp(0.2 + 0.6 * q["mid_q"], 0, 1), 0.5, 0.5, 0.5])
            if abs(q["eq_out"] - 0.5) > 0.02:
                self.v["level"] = clamp(self.v["level"] * 10 ** ((q["eq_out"] - 0.5) * 24 / 20), 0.05, 1)

    def arp(self, sequence) -> None:
        q = self.q
        kinds = [k for k, key in (("UP", "arp_up"), ("DOWN", "arp_down"), ("UPDOWN", "arp_updown")) if q[key] >= 0.5]
        if q["seq_play"] >= 0.5:
            self.note("step sequence not carried")
        if not kinds:
            return
        if pick(q["clock"], 2) == 0:                       # the LFO clocks it
            hz = self.v.get("lfo1_rate", 2.0) if not self.v.get("lfo1_sync") else None
            beats = 2.0 / hz if hz else DIVISION_BEATS[int(self.v["lfo1_sync"])]
            self.note("arp clocked by the LFO: set to the nearest note value at 120 BPM")
        else:
            beats = IONA_DIVS[pick(q["speed"], len(IONA_DIVS))]
        i, exact = division(beats)
        if not exact:
            self.note("arp note value rounded to the nearest")
        self.player = {"kind": "ARPEGGIO", "type": kinds[0], "rate": DIVISIONS[i],
                       "gate": round(clamp(q["arp_gate"], 0.05, 1.0), 3), "octaves": pick(q["arp_octaves"], 3) + 1,
                       "hold": q["arp_hold"] >= 0.5, "swing": round(50 + 25 * clamp(q["swing"], 0, 1), 1)}

    def preset(self) -> dict:
        doc = {"version": 1, "module": "prism", "name": safe(self.name), "values": self.v,
               "converted_from": "Iona"}
        if self.player:
            doc["player"] = self.player
        return doc


def convert_all(paths, out, defaults=None, log=print, balance: bool = True) -> list:
    """Convert presets into `out`; returns [(name, json path, notes)]."""
    out = Path(out).expanduser()
    if defaults is None:
        defaults = prism_defaults()
    done = []
    for p in paths:
        try:
            doc = read(p)
        except (NotIona, OSError, ValueError, struct.error) as exc:
            log(f"skip {p}: {exc}")
            continue
        c = Convert(doc, defaults)
        if balance:
            got = loudness(c.v, None, out)
            if got > 1e-5:
                c.v["level"] = clamp(c.v["level"] * LOUDNESS / got, 0.05, 1.0)
            else:
                c.note("silent when played: check it")
        jp = out / f"{safe(c.name)}.json"
        jp.parent.mkdir(parents=True, exist_ok=True)
        jp.write_text(json.dumps(c.preset(), indent=1))
        done.append((c.name, jp, c.notes))
    return done


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("presets", nargs="+", help=".xpl files (or folders of them)")
    ap.add_argument("--out", required=True, help="where the Prism presets go")
    ap.add_argument("--no-balance", action="store_true", help="don't even out how loud the presets are")
    a = ap.parse_args(argv)
    paths = []
    for p in map(Path, a.presets):
        p = p.expanduser()
        paths += sorted(p.rglob("*.xpl")) if p.is_dir() else [p]
    done = convert_all(paths, a.out, balance=not a.no_balance)
    for name, jp, notes in done:
        print(f"{name}: {jp.name}" + ("".join(f"\n    {n}" for n in notes)))
    print(f"{len(done)} of {len(paths)} converted")
    return 0 if done else 1


if __name__ == "__main__":
    sys.exit(main())
