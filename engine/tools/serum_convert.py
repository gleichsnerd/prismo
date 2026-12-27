#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""Turn Serum 2 presets (.SerumPreset) into Prism presets.

On your own computer, from your own presets: what this writes stays
yours, and nothing here ships a preset, a table or a sample. Each preset
becomes "<name>.json" in --out (a Prism patch, see docs/patch-format.md), with
what it plays beside it: wavetables in "tables/", samples and noises in
"samples/", impulse responses in "irs/"; and a line in the report for
what didn't come across.

    python3 tools/serum_convert.py ~/presets/*.SerumPreset --out ~/prism \\
        --serum "~/Documents/Xfer/Serum 2 Presets"

Run `make` in engine/ first: the presets are played to even out their levels.
For a Pocketry app, copy --out into its user folder's presets/prism/.

Prism has what Serum's voice has: three oscillators (wavetable, sample or
multisample) with unison, two warps and their routing; sub and noise
(sampled too); two filters; four envelopes; ten LFOs (drawn shapes kept);
eight macros; an effects rack of twelve with two send buses; and 64
routes. The converter maps all of it, and says what it couldn't: effects
past twelve or of kinds Prism lacks; granular and spectral oscillators
come over as Prism's own, their finer controls approximate. FX buses become Prism's two send buses (each
fed by the most any playing source sends it); the band splitter's bands
become slots placed LOW, MID and HIGH.

What a preset plays comes from, in order: the preset itself (tables and
noises it embeds), --serum (your Serum 2 folder: its Tables, Noises,
samples and impulse responses, matched by path, then by name), another
preset of the batch that embeds the same table, or for a table a stand-in
drawn from its name, which the report flags.

Reading a preset needs a zstd decoder: `pip install zstandard` (Python
3.14 has one built in). Samples and impulse
responses need numpy, and soundfile where they aren't WAVs.
"""
from __future__ import annotations

import argparse
import json
import math
import os
import re
import shutil
import struct
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE), str(HERE.parent / "python")]
import sounds  # noqa: E402
from prismo_engine import Synth  # noqa: E402


# -- reading ---------------------------------------------------------------------------
class NotSerum(ValueError):
    pass


def _unzstd(data: bytes, size: int) -> bytes:
    try:
        import zstandard
        return zstandard.ZstdDecompressor().decompress(data, max_output_size=max(size, 1) * 2)
    except ImportError:
        pass
    try:
        from compression import zstd  # Python 3.14+
        return zstd.decompress(data)
    except ImportError:
        raise SystemExit("reading Serum presets needs zstd: pip install zstandard") from None


def _cbor(data: bytes):
    """A CBOR document (RFC 8949), as Serum 2 writes them: maps, arrays,
    text, numbers, floats, booleans; tags are read through."""
    mv, pos = memoryview(data), 0
    unpack_from = struct.unpack_from

    def arg(ai):
        nonlocal pos
        if ai < 24:
            return ai
        n = {24: 1, 25: 2, 26: 4, 27: 8}.get(ai)
        if n is None:
            return None  # indefinite
        v = int.from_bytes(mv[pos:pos + n], "big")
        pos += n
        return v

    def item():
        nonlocal pos
        b = mv[pos]
        pos += 1
        major, ai = b >> 5, b & 31
        if major == 7:
            if ai == 25:
                v = unpack_from(">e", mv, pos)[0]; pos += 2; return v  # noqa: E702
            if ai == 26:
                v = unpack_from(">f", mv, pos)[0]; pos += 4; return v  # noqa: E702
            if ai == 27:
                v = unpack_from(">d", mv, pos)[0]; pos += 8; return v  # noqa: E702
            return {20: False, 21: True, 22: None, 23: None}.get(ai)
        n = arg(ai)
        if major == 0:
            return n
        if major == 1:
            return -1 - n
        if major == 6:
            return item()
        if major in (2, 3):
            if n is None:
                parts = []
                while mv[pos] != 0xFF:
                    parts.append(item())
                pos += 1
                return (b"" if major == 2 else "").join(parts)
            raw = bytes(mv[pos:pos + n])
            pos += n
            return raw if major == 2 else raw.decode("utf-8", "replace")
        if major == 4:
            out = []
            if n is None:
                while mv[pos] != 0xFF:
                    out.append(item())
                pos += 1
            else:
                for _ in range(n):
                    out.append(item())
            return out
        if major == 5:
            out = {}
            if n is None:
                while mv[pos] != 0xFF:
                    k = item()
                    out[k] = item()
                pos += 1
            else:
                for _ in range(n):
                    k = item()
                    out[k] = item()
            return out
        raise NotSerum(f"bad CBOR at {pos}")

    return item()


def read(path) -> dict:
    """A .SerumPreset as a dict: "XferJson\\0", a u64 length, that much JSON
    (name, author, tags), then a u32 size, a u32 version and a zstd frame
    holding the whole state as CBOR."""
    b = Path(path).read_bytes()
    if not b.startswith(b"XferJson\0"):
        raise NotSerum(f"{path}: not a Serum 2 preset")
    n = struct.unpack_from("<Q", b, 9)[0]
    meta = json.loads(b[17:17 + n])
    rest = b[17 + n:]
    size, _version = struct.unpack_from("<II", rest, 0)
    doc = _cbor(_unzstd(rest[8:], size))
    if not isinstance(doc, dict):
        raise NotSerum(f"{path}: no state in it")
    for k, v in meta.items():
        doc.setdefault(k, v)
    return doc



# -- what Serum's controls mean ----------------------------------------------------------
# Where a preset leaves a control at its default Serum 2 doesn't write it;
# these are those defaults, as far as the presets themselves show them.
# Serum's voices reach its effects about 17 dB hotter than Prism's at LEVEL 0.7 (measured on a
# saw); the factory presets match best with Prism's rack driven 8 dB of that. MASTER VOLUME comes
# after Serum's effects (t412: an overdrive's output moves by it exactly, its shape not at all), so
# it plays no part here; left alone it is 0.25
RACK_DRIVE = 8.0
# Serum's sub sine sits 3.2 dB under a wavetable sine at the same VOLUME (measured)
SUB_GAIN = 0.69
OSC_DEFAULT = {"kParamVolume": 0.75, "kParamOctave": 0.0, "kParamSemi": 0.0, "kParamFine": 0.0,
               "kParamUnison": 1.0, "kParamDetune": 0.25, "kParamPan": 0.0}
ENV_DEFAULT = {"kParamAttack": 0.0005, "kParamHold": 0.0, "kParamDecay": 1.0, "kParamSustain": 1.0,
               "kParamRelease": 0.015, "kParamCurve1": 66.6, "kParamCurve2": 66.6, "kParamCurve3": 66.6}
FILTER_DEFAULT = {"kParamType": "L12", "kParamFreq": 0.5, "kParamReso": 10.0, "kParamDrive": 0.0,
                  "kParamWet": 100.0, "kParamVar": 50.0}
# the routing slots: A and the sub go through the filter unless told otherwise, B and C and the noise straight out
ROUTE_DEFAULT = {0: "kRoutingDestFilter", 1: "kRoutingDestDirect", 2: "kRoutingDestDirect", 3: "kRoutingDestDirect",
                 4: "kRoutingDestDirect"}

# mod sources: Serum's numbers
SRC_MODWHEEL = 1                  # measured: the mod wheel, held where Global's ModWheel (0-100) parks it
SRC_ENV = range(2, 6)             # the amp envelope (Env0), then Env1-3
SRC_LFO = range(6, 16)            # LFO 1-10
SRC_VEL, SRC_NOTE = 16, 17
# 39 and 40 read 0 on a single voice (t262, t263, t385: no pitch moved at all) yet 40 to osc A's
# DETUNE spreads spiralling's six unison voices from +-13.5 cents to +-71, evenly and steadily (t385,
# with the route and without; Prism's DETUNE is the outermost voice's). By the knob's own law that is
# half the route added: to a DETUNE they stand at 0.5
SRC_UNISON = (39, 40)
UNISON_SRC_MEAN = 0.5
UNISON_BLEND = 0.37
# a multisample plays this much louder against a wavetable than Prism's samples at the same LEVEL
# (t408: the baby grand 8.7 dB, the pianet 7.2, frosted piano's Wurli 10.2; shape and VOLUME alike)
MS_GAIN_DB = 8.7
BODE_RANGE_REST = 22.0
# DETUNE WID, measured on seven voices at 25 (t406): the detuned copies against the middle one,
# dB, at 0, 33, 66 and 100 (66 is about what it is left alone: BLEND 0.37); past 66 the middle
# one gives way instead (at 100 it sits 3.6 dB down and the copies 0.4 up)
DETUNE_WID = ((0, 33, 66, 100), (-25.0, -13.0, -2.0, 4.0))


def detune_wid(x: float, n: int):
    """Serum's DETUNE WID (0-100) on n unison copies: Prism's BLEND and the level change, dB, against
    it left alone (Serum doesn't keep the sum level; Prism's BLEND does)."""
    xs, ys = DETUNE_WID
    x = clamp(x, 0, 100)
    i = min(max(j for j in range(3) if xs[j] <= x), 2)
    rel = ys[i] + (ys[i + 1] - ys[i]) * (x - xs[i]) / (xs[i + 1] - xs[i])
    c = 1.0 if x <= 66 else 10 ** (-3.6 * (x - 66) / 34 / 20)   # the middle copy
    g = c * 10 ** (rel / 20)                                          # each detuned one
    ref = 1 + (n - 1) * 10 ** (-2.0 / 10)
    return clamp(0.5 * g / c, 0, 1), 10 * math.log10((c * c + (n - 1) * g * g) / ref)
FLANGER_MIX = 2.2   # its wet against the dry: the tangent of an eighth of a turn x WET ^ this (t389)
PHASER_REST, PHASER_CENTRE = (37.0, 590.0, 4.0, 100.0), (3.75, 2.2)   # DEPTH, FREQ, POLES, WIDTH left alone; centre over FREQ at 2 poles, at more
BUS_SEND_POWER = 3.0
DELAY_BW = 1.6     # the delay's band in octaves over its BW setting (t390)
CHORUS_FILT = 0.9   # Prism's chorus TONE over Serum's Filt for the same fall above it (t57, harmonic by harmonic)
FLANGER_MS, FLANGER_REST, FLANGER_HZ = (0.1, 3.6), 1.5, 0.08
CHAOS_HZ, CHAOS_SWING = 6.3, 0.088
# Serum sources that sit still while notes are just played: MIDI controllers. Routes from them
# are left out: the factory references read that way (home's bipolar fine route from 20, clear
# sky's pans from 21 and 22), though a lone test render held 20 at its bottom (-100 cents)
SRC_CONTROLLER = set()            # all measured now
SRC_RANDOM = {21: "NOTE RANDOM", 22: "NOTE RANDOM 2", 59: "NOTE RANDOM"}   # measured (t133, t134, t181):
                                  # a fresh 0..1 each note (59 a third; Prism has two, so it shares the first)
SRC_ALT = {23: 1.0, 24: -1.0}     # measured (t135, t136): 1, 0, 1, ... with each note (24: 0, 1, 0, ...)
SRC_REST = {18: 0.0, 19: 0.0, 38: 1.0,   # measured (t130-t140): still, resting there in a render (38 is
             41: 0.0, 42: 0.0, 43: 0.0, 44: 0.0, 50: 0.0, 58: 0.0, 49: 0.375}
                                  # always full; t264-t272: 41-44, 50 and 58 sit at 0, 49 at 0.375 on E4;
                                  # 47 wanders). 39, 40 and 52 also read 0 alone, but presets' own renders
                                  # disagree (pluck liminal aesthetic): left out. As an aux, a source at
                                  # rest scales its route by where it rests (t258-t261: 18 and 19 silence it)
SRC_BEND = 20                     # the pitch bend: 0 in a bare render (t132, t157), centred under a player
                                  # and in key home's reference (its bend goes to Fine, bipolar, at full)
SRC_MACRO = range(25, 33)         # macros 1-8

# Prism's (prismo-engine/src/params.h)
P_SOURCES = ("OFF|ENV 1|ENV 2|ENV 3|LFO 1|LFO 2|LFO 3|LFO 4|VELOCITY|KEY|MACRO 1|MACRO 2|MACRO 3|MACRO 4|"
             "NOTE RANDOM|ENV 4|LFO 5|LFO 6|LFO 7|LFO 8|LFO 9|LFO 10|MACRO 5|MACRO 6|MACRO 7|MACRO 8|PRESSURE|"
             "PITCH BEND|NOTE RANDOM 2|SLIDE|RISE|FALL|MOD WHEEL|ALTERNATE|ONE").split("|")
P_DESTS = ("OFF|A LEVEL|A PITCH|A FINE|A POSITION|A WARP|A DETUNE|A PAN|B LEVEL|B PITCH|B FINE|B POSITION|B WARP|"
           "B DETUNE|B PAN|SUB LEVEL|NOISE LEVEL|F1 CUTOFF|F1 RESO|F1 DRIVE|F1 MIX|F2 CUTOFF|F2 RESO|F2 DRIVE|F2 MIX|"
           "LFO 1 RATE|LFO 2 RATE|LFO 3 RATE|LFO 4 RATE|AMP|PAN|PITCH|C LEVEL|C PITCH|C FINE|C POSITION|C WARP|"
           "C DETUNE|C PAN|A WARP 2|B WARP 2|C WARP 2|F1 VAR|F2 VAR|LFO 5 RATE|LFO 6 RATE|LFO 7 RATE|LFO 8 RATE|"
           "LFO 9 RATE|LFO 10 RATE|ENV 2 ATTACK|ENV 2 DECAY|ENV 2 SUSTAIN|ENV 2 RELEASE|ENV 3 ATTACK|ENV 3 DECAY|"
           "ENV 3 SUSTAIN|ENV 3 RELEASE|ENV 4 ATTACK|ENV 4 DECAY|ENV 4 SUSTAIN|ENV 4 RELEASE|A START|B START|C START|"
           "FX 1 MIX|FX 2 MIX|FX 3 MIX|FX 4 MIX|FX 5 MIX|FX 6 MIX|FX 7 MIX|FX 8 MIX|FX 1 A|FX 2 A|FX 3 A|FX 4 A|"
           "FX 5 A|FX 6 A|FX 7 A|FX 8 A|FX 1 B|FX 2 B|FX 3 B|FX 4 B|FX 5 B|FX 6 B|FX 7 B|FX 8 B|"
           "FX 9 MIX|FX 10 MIX|FX 11 MIX|FX 12 MIX|FX 9 A|FX 10 A|FX 11 A|FX 12 A|FX 9 B|FX 10 B|FX 11 B|FX 12 B|"
           "BUS 1 SEND|BUS 2 SEND|AMP ATTACK|AMP DECAY|AMP SUSTAIN|AMP RELEASE"
         "|FX 1 C|FX 2 C|FX 3 C|FX 4 C|FX 5 C|FX 6 C|FX 7 C|FX 8 C|FX 9 C|FX 10 C|FX 11 C|FX 12 C|FX 1 D|FX 2 D|FX 3 D|FX 4 D|FX 5 D|FX 6 D|FX 7 D|FX 8 D|FX 9 D|FX 10 D|FX 11 D|FX 12 D|FX 1 E|FX 2 E|FX 3 E|FX 4 E|FX 5 E|FX 6 E|FX 7 E|FX 8 E|FX 9 E|FX 10 E|FX 11 E|FX 12 E|FX 1 F|FX 2 F|FX 3 F|FX 4 F|FX 5 F|FX 6 F|FX 7 F|FX 8 F|FX 9 F|FX 10 F|FX 11 F|FX 12 F|F1 LEVEL|F2 LEVEL|NOISE COLOR|NOISE PAN|SUB PAN|SUB PITCH|A WIDTH|B WIDTH|C WIDTH|A SCAN|B SCAN|C SCAN"
         "|LFO 1 SMOOTH|LFO 2 SMOOTH|LFO 3 SMOOTH|LFO 4 SMOOTH|LFO 5 SMOOTH|LFO 6 SMOOTH|LFO 7 SMOOTH|LFO 8 SMOOTH|LFO 9 SMOOTH|LFO 10 SMOOTH|LFO 1 PHASE|LFO 2 PHASE|LFO 3 PHASE|LFO 4 PHASE|LFO 5 PHASE|LFO 6 PHASE|LFO 7 PHASE|LFO 8 PHASE|LFO 9 PHASE|LFO 10 PHASE"
         "|FX 1 LEVEL|FX 2 LEVEL|FX 3 LEVEL|FX 4 LEVEL|FX 5 LEVEL|FX 6 LEVEL|FX 7 LEVEL|FX 8 LEVEL|FX 9 LEVEL|FX 10 LEVEL|FX 11 LEVEL|FX 12 LEVEL|FX 1 LO CUT|FX 2 LO CUT|FX 3 LO CUT|FX 4 LO CUT|FX 5 LO CUT|FX 6 LO CUT|FX 7 LO CUT|FX 8 LO CUT|FX 9 LO CUT|FX 10 LO CUT|FX 11 LO CUT|FX 12 LO CUT|FX 1 HI CUT|FX 2 HI CUT|FX 3 HI CUT|FX 4 HI CUT|FX 5 HI CUT|FX 6 HI CUT|FX 7 HI CUT|FX 8 HI CUT|FX 9 HI CUT|FX 10 HI CUT|FX 11 HI CUT|FX 12 HI CUT"
         "|AMP CURVE A|AMP CURVE D|AMP CURVE R|ENV 2 CURVE A|ENV 2 CURVE D|ENV 2 CURVE R|ENV 3 CURVE A|ENV 3 CURVE D|ENV 3 CURVE R|ENV 4 CURVE A|ENV 4 CURVE D|ENV 4 CURVE R|A PHASE|B PHASE|C PHASE"
         "|A BALANCE|B BALANCE|C BALANCE|SUB BALANCE|NOISE BALANCE"
         + "".join(f"|FX {i} WET LO" for i in range(1, 13)) + "".join(f"|FX {i} WET HI" for i in range(1, 13))).split("|")
FILTER_TYPES = ("OFF|LOW 12|LOW 24|HIGH 12|HIGH 24|BAND|NOTCH|COMB|LOW 6|LOW 18|BAND 24|PEAK|ALLPASS|FORMANT|"
                "LADDER|COMB-|DIFFUSE|RING").split("|")
WARPS = ("OFF|BEND|SYNC|PWM|ASYM|MIRROR|FLIP|QUANTIZE|PHASE DIST|SELF FM|FM|AM|RING|FOLD|DRIVE|LOW-PASS|"
         "HIGH-PASS|EVEN/ODD|DEEP FM").split("|")
FX_TYPES = ("OFF|REVERB|DELAY|CHORUS|FLANGER|PHASER|COMP|MULTIBAND|EQ|DISTORTION|FILTER|DIMENSION|FREQ SHIFT|"
            "UTILITY|CONVOLVE|HALL").split("|")
DIVISION_BEATS = [0, 0.125, 1 / 6, 0.25, 1 / 3, 0.375, 0.5, 2 / 3, 0.75, 1, 4 / 3, 1.5, 2, 4, 8, 16]
ROUTES, FX_SLOTS = 64, 12


def fx_address(route: dict) -> tuple:
    """(rack, index in it) of the effect a route moves: Serum numbers them rack * 100 + index
    (a destModuleRack, where a preset has one, wins)."""
    i = route.get("destModuleID") or 0
    if isinstance(route.get("destModuleRack"), int):
        return route["destModuleRack"], i
    return divmod(int(i), 100)
SELF_PD = 0.25     # a route to Serum's self PD, its share on Prism's self FM (fitted: daydream, dreamtone,
                   # 3am thoughts; the knob itself carries over 1:1, as clear wind and snowlight show)
NOISE_ROUTE = 0.01 # a route to a noise-driven warp: measured (t96) to do next to nothing, as its knob
NOISE_WARP = 0.01  # Serum noise warp -> Prism FM-from-noise depth (measured: its hiss sits ~60 dB down)
PLACES = ("MAIN", "BUS 1", "BUS 2", "LOW", "MID", "HIGH", "M", "S")
CUT_LO, CUT_HI = 8.0, 22000.0      # Serum's cutoff knob, 0..1, log between these
CUT_MOD = math.log(CUT_HI / CUT_LO) / math.log(20000.0 / 20.0)   # its range in Prism's
OSCS = "abc"


def cutoff_hz(x: float) -> float:
    return min(20000.0, max(20.0, CUT_LO * (CUT_HI / CUT_LO) ** max(0.0, min(1.0, x))))


# a comb FX filter (Prism's nearest: a gentle low-pass) gets louder with VAR, its shape the same
# (t406, Comb+ at Freq 0.5, Reso 50: VAR 0, 50 and 100 5.6, 11.6 and 15.1 dB over Prism's)
COMB_VAR_DB = ((0, 50, 100), (5.6, 11.6, 15.1))


def comb_gain_db(kind: str, q: dict) -> float:
    if kind != "FXFilter" or not str(q.get("kParamType", "")).startswith("Comb"):
        return 0.0
    xs, ys = COMB_VAR_DB
    x = clamp(q.get("kParamVar", 0.0), 0, 100)
    i = 0 if x <= 50 else 1
    return ys[i] + (ys[i + 1] - ys[i]) * (x - xs[i]) / (xs[i + 1] - xs[i])


def filter_type(name: str) -> tuple[int, bool]:
    """Prism's FILTER TYPE for a Serum filter, and whether that's a close match (0: an effect, left out)."""
    n = str(name)
    exact = {"L6": 8, "L12": 1, "L18": 9, "L24": 2, "MgL12": 1, "MgL18": 9, "MgL24": 2, "H6": 3, "H12": 3, "H18": 4,
             "H24": 4, "MgH12": 3, "MgH24": 4, "B12": 5, "B24": 10, "N12": 6, "N24": 6, "Allpasses": 12,
             "LadderAcid": 14, "Comb+": 7, "Comb-": 15, "DirtyMg": 14, "Phase24P": 6}
    if n in exact:
        return exact[n], True
    if "Ladder" in n or "Acid" in n:
        return 14, True
    if n.startswith("Comb"):
        return (15 if "-" in n else 7), True
    if n.startswith("Formant") or "Vowel" in n:
        return 13, True
    if n == "LH12":
        return 1, True    # low 12, its resonance stronger (set_filter, t309)
    if n == "PP12":
        return 11, True   # a bell at the cutoff, RESO its gain (set_filter, t303-t305)
    if n.startswith("Peak") or "Bell" in n:
        return 11, True
    if n.startswith(("Allpass", "Phaser", "Flange")):
        return 12, False
    if n.startswith("Reverb"):
        # Serum's reverb filter tilts hard toward its cutoff, cutting what's below and above
        # (fitted on warm heart, the only factory preset with one: a 24 dB band beats diffusion)
        return 10, False
    if n == "RM":
        # measured (t141, t142): the sound times a sine at the cutoff, none of it left (87.5 Hz at 0.3,
        # 424.5 at 0.5: within 1.5% of the cutoff law). RMT is something else (37 dB down at VAR 0,
        # pushed past 20 kHz at full): left out
        return 17, True
    if n == "BandReject":
        return 6, True
    if re.match(r"(H|L)EQ\d", n):
        # a shelving EQ (its VAR the gain, 50 flat): not a high- or low-pass, left out
        return 0, False
    if n in ("PZ_SVF", "Exp"):
        return 1, False
    if "Diffus" in n:
        return 16, False
    if re.match(r"LH\d", n):
        return 1, False    # measured: a 12 dB low-pass whatever VAR says (VAR only turns it down)
    if n.startswith(("H", "MgH")):
        return (4 if "24" in n or "18" in n else 3), False
    if n.startswith(("B", "MgB")):
        return (10 if "24" in n else 5), False
    if n.startswith(("N", "MgN")):
        return 6, False
    if re.match(r"(L|MgL)", n) or "Low" in n:
        return (2 if "24" in n else 9 if "18" in n else 8 if "6" in n else 1), False
    return 0, False


def cutoff_scale(name: str) -> float:
    """Where a Serum filter type's knob lands against Prism's cutoff (measured on a saw at E4, the
    knob at half, reso 30): its high-passes cut about two thirds as high, DirtyMg an octave below
    its knob, Phase24P's notch half an octave above."""
    n = str(name)
    if n == "DirtyMg":
        return 0.5
    if n.startswith("Phase"):
        return 1.5
    if n.startswith(("H", "MgH")):
        return 0.65
    return 1.0


def pp(block) -> dict:
    """A module's own controls: "default" (none changed) is {}."""
    p = (block or {}).get("plainParams") if isinstance(block, dict) else None
    return p if isinstance(p, dict) else {}


def clamp(v, lo, hi):
    return lo if v < lo else hi if v > hi else v


def norm_log(v: float, lo: float, hi: float) -> float:
    """Where v sits on a log knob from lo to hi, 0..1."""
    return clamp(math.log(max(v, lo) / lo) / math.log(hi / lo), 0.0, 1.0)


# -- finding what a preset plays -----------------------------------------------------------
class Library:
    """Finds each file the batch uses: embedded, in --serum folders (by path, then
    by name), embedded by another preset of the batch, or (tables) a stand-in."""

    def __init__(self, dirs=()):
        self.dirs = [Path(d).expanduser() for d in dirs]
        self.embedded = {}  # table path -> (frames, frame length)
        self._index = None

    def harvest(self, doc):
        for i in range(3):
            wt = (doc.get(f"Oscillator{i}") or {}).get(f"WTOsc{i}") or {}
            data, rel = wt.get("embeddedWTData"), wt.get("relativePathToWT")
            if isinstance(data, list) and data and rel:
                self.embedded.setdefault(self.key(rel), (data, 2048))

    @staticmethod
    def key(rel: str) -> str:
        r = str(rel).replace("\\", "/").lstrip("/")
        return r[len("S2 Tables/"):] if r.startswith("S2 Tables/") else r

    def find(self, rel):
        """A file of the user's Serum folders for a path a preset names, or None."""
        if not rel:
            return None
        k = self.key(rel)
        for d in self.dirs:
            for cand in (d / k, d / "S2 Tables" / k, d / "Tables" / k, d / str(rel).lstrip("/")):
                if cand.is_file():
                    return cand
        if self._index is None:
            self._index = {}
            for d in self.dirs:
                if d.is_dir():
                    for p in d.rglob("*"):
                        if p.suffix.lower() in (".wav", ".flac", ".aif", ".aiff", ".mp3"):
                            self._index.setdefault(p.name.lower(), p)
        return self._index.get(Path(k).name.lower())

    def table(self, wt: dict):
        """(samples or a Path, frame length, where it came from, its path in the preset)"""
        rel = wt.get("relativePathToWT") or wt.get("tableDisplayName") or "table"
        data = wt.get("embeddedWTData")
        if isinstance(data, list) and data:
            return data, 2048, "embedded", rel
        if not wt.get("relativePathToWT"):
            # no table named: Serum's built-in "Default", one saw frame at every position (t300/t301)
            return default_saw(), 2048, "default", "Default"
        found = self.find(rel)
        if found:
            return found, 2048, "tables", rel
        if self.key(rel) in self.embedded:
            data, flen = self.embedded[self.key(rel)]
            return data, flen, "batch", rel
        return stand_in(rel), 2048, "stand-in", rel


Tables = Library  # the old name


LFO_DEFAULT_RATE = 8.0   # a synced LFO left alone: a quarter note (t337b)
GR_BASE_DB, GR_RANDOM_DB = 4.3, 11.3   # granular level against Prism's (t405)
GR_RANDOM_W = {"kParamRandomGrainLength": 0.063, "kParamRandomOffset": 0.088, "kParamRandomDir": 0.117,
               "kParamRandomPan": 0.023}   # dB a step of each random (11.3 at sitar in the mist's)
SPECTRAL_GAIN = 2.24   # Prism's grains' LEVEL over Serum's spectral volume (held to full)
FLEVEL_ROUTE, FLEVEL_VEL = 0.72, 0.8   # a filter LEVEL route's share at 0.5 (the dB slope there: 35 of 48); a render's velocity
MB_UD_REST, MB_UD_DB = 100.0, 0.21   # a band's own threshold left alone, and dB a step
MB_OFFSET, MB_UP, MB_TOP = -3.0, 0.8, 0.0   # Serum's threshold against Prism's (dB), and how its BELOW lifts (fitted)

LEVEL_KNOBS = {"A LEVEL": "a_level", "B LEVEL": "b_level", "C LEVEL": "c_level", "SUB LEVEL": "sub_level",
               "NOISE LEVEL": "noise_level"}


def delay_ms(t: float) -> float:
    """Serum's delay time knob, synced: an octave about every 0.05 from a quarter note at 0.083,
    landing on the nearest whole division (milliseconds at 120 BPM)."""
    beats = 2 ** ((t - 0.090) / 0.05)   # (0.06 is still an eighth and 0.07 a quarter: t391, t393)
    return 500.0 * 2 ** round(math.log2(max(beats, 1e-3)))


# Serum's reverb decay, RT60 in seconds (measured on a 0.6 s note left to ring, t210-t228). Hall's and
# Space's Delay is their decay (log-spaced points between; Hall at 240 barely falls: Prism's 20 s);
# Vintage, Plate and Abyss ring the same whatever Delay says. Left out, Delay sits at Hall 2.8, Space 1.1
REVERB_RT = {"kVintage": 2.5, "kPlate": 7.0, "kAbyss": 14.0}
# every type but Hall rings longer the bigger its Size (t369, t379: RT60 at each Size, log between),
# and left out Size sits near 35 (the bare reverbs ring as these do there)
REVERB_SIZE_DEFAULT = 35.0
REVERB_SIZE_RT = {"kPlate": ([0, 25, 35, 50, 75, 100], [0.7, 1.45, 2.7, 7.0, 10.2, 14.0]),
                  "kVintage": ([0, 25, 35, 50, 75, 100], [0.6, 1.1, 1.6, 2.5, 5.6, 12.0]),
                  }
REVERB_DELAY_RT = {"kHall": ([0, 10, 50, 100, 240], [1.2, 1.84, 4.77, 14.6, 82.0], 2.8),
                   "kSpace": ([0, 0.5, 25, 90, 250], [0.6, 0.69, 1.07, 2.52, 8.0], 1.14),
                   # Abyss at Size 35 (t399: Delay 0 dies in 0.27 s, left alone 3.8, 90 5.6)
                   "kAbyss": ([0, 30, 90, 250], [0.27, 3.77, 5.6, 12.0], 3.77)}
# FreqB darkens the tail the higher it is (t400: 1.6-6.4 kHz 9, 13 and 22 dB under 100-400 Hz at
# 0, 35 and 80), as the plate's does; Prism's DAMP that much of it; left alone it sits near 35
# Space and Vintage mix their wet as Hall does (held chords at 25, 50 and 100%: t406)
HALL_MIXED = ("kSpace", "kVintage")
REVERB_FREQB_REST = {"kSpace": 90.0, "kVintage": 80.0}
REVERB_DAMP_REST = 20.0   # Hall's FreqB left alone
HL_WIDTH, HL_LC = 0.35, (15.8, 316.0)   # HALL's width; LO-DAMP's corner (Hz) at Freq 0, times this at 100
HL_SMALL_DAMP = 0.3
NOISE_ROUTED = False   # a routed noise's sample: right for atmospheric boom, worse for rainy mood and dark room (unsure)
HL_WET_SHORT, HL_WET_LONG = 10.0, 3.0   # dB per decade of decay, under and over 2.8 s
HL_LC_SIZE = 4.0      # LO-DAMP's corner at Size 0, against its own at 50 (t399, t404)
HALL_SIZE_RT = 0.85   # Hall's decay at Size 0 against its own at 50 (t399)
ABYSS_SIZE_RT = ([0, 20, 35, 80, 100], [0.25, 0.43, 1.0, 3.42, 4.5])   # Abyss's decay against Size 35's (t399)


# how much louder Serum's reverb is than Prism's at the same decay, all wet, against the dry sound,
# dB (held level of a 0.6 s note, t210-t228, t369, t379). Hall's rises 4.6 dB a decade of decay;
# Prism's plate swells with its decay where Serum's doesn't, so the plate's falls; Vintage and Space
# sit level; Abyss, whose tail in Serum drops 10 dB before it rings on, is set between its two parts
REVERB_WET_PLATE = ([1.45, 2.7, 7.0, 10.2], [5.2, 7.9, 2.5, -3.9])
REVERB_WET_FLAT = {"kVintage": -1.0, "kSpace": 5.0}
REVERB_WET_ON = True


def reverb_wet_db(rtype: str, rt: float) -> float:
    if not REVERB_WET_ON:
        return 0.0
    if rtype == "kPlate":
        xs, ys = REVERB_WET_PLATE
        r = clamp(rt, xs[0], xs[-1])
        i = max(j for j in range(len(xs) - 1) if xs[j] <= r)
        return ys[i] + (ys[i + 1] - ys[i]) * math.log(r / xs[i]) / math.log(xs[i + 1] / xs[i])
    if rtype in REVERB_WET_FLAT:
        return REVERB_WET_FLAT[rtype]
    if rtype == "kHall":   # Prism's HALL is louder the longer it rings; Serum's barely (t399 Delay 0, 100)
        return -(HL_WET_SHORT if rt < 2.8 else HL_WET_LONG) * math.log10(max(rt, 0.1) / 2.8)
    return (-12.7 if rtype == "kAbyss" else 0.0) + 4.6 * math.log10(max(rt, 0.1) / 2.8)


def reverb_rt(rtype: str, q: dict) -> float:
    size = clamp(q.get("kParamSize", REVERB_SIZE_DEFAULT), 0, 100)
    if rtype in REVERB_SIZE_RT:
        xs, ys = REVERB_SIZE_RT[rtype]
        i = max(j for j in range(len(xs) - 1) if xs[j] <= size)
        u = (size - xs[i]) / (xs[i + 1] - xs[i])
        return math.exp(math.log(ys[i]) + u * (math.log(ys[i + 1]) - math.log(ys[i])))
    if rtype == "kSpace":   # Delay's decay, at Size 50: bare it rings 0.85 s, not 1.14
        return _delay_rt(rtype, q) * (max(size, 5.0) / 50) ** 0.8
    if rtype == "kHall":   # Delay's decay, Size shortening it below its own 50 (t399; Freq's share is HALL's LO-DAMP)
        rt = _delay_rt(rtype, q)
        if rt > 2.8:   # Delay 100 rings 11.6 s, not 15 (t399)
            rt = 2.8 * (rt / 2.8) ** 0.85
        rt *= 1.08     # and left alone 3.0 s, not 2.8
        return rt * HALL_SIZE_RT ** (1 - min(q.get("kParamSize", 50.0), 50.0) / 50)
    if rtype == "kAbyss":   # Delay's decay at Size 35, and Size's own share on top (t399)
        xs, ys = ABYSS_SIZE_RT
        sz = clamp(q.get("kParamSize", REVERB_SIZE_DEFAULT), xs[0], xs[-1])
        i = max(j for j in range(len(xs) - 1) if xs[j] <= sz)
        u = (sz - xs[i]) / (xs[i + 1] - xs[i])
        return _delay_rt(rtype, q) * math.exp(math.log(ys[i]) + u * (math.log(ys[i + 1]) - math.log(ys[i])))
    return _delay_rt(rtype, q)


def _delay_rt(rtype: str, q: dict) -> float:
    if rtype in REVERB_DELAY_RT:
        xs, ys, left = REVERB_DELAY_RT[rtype]
        if "kParamDelay" not in q:
            return left
        d = clamp(q["kParamDelay"], xs[0], xs[-1])
        i = max(j for j in range(len(xs) - 1) if xs[j] <= d)
        u = (d - xs[i]) / (xs[i + 1] - xs[i])
        return math.exp(math.log(ys[i]) + u * (math.log(ys[i + 1]) - math.log(ys[i])))
    return REVERB_RT.get(rtype, 2.8)


# RATIO at its top is a limiter, and Serum's clamps at once whatever ATTACK says (dream keys sets 343
# and its first 200 ms sit 10 dB under what a 100 ms attack lets by): the attack it gets, ms
LIMIT_ATTACK = 0.05
ENV_LEVEL_CURVE = -0.74


def route_bend(t: float, c: float) -> float:
    """A drawn curve's segment bend (0.5 straight) on t in 0-1. Measured (t240-t243, a route's own
    curve on an envelope into Fine): (e^kt - 1) / (e^k - 1) with k = 5 ln(c / (1 - c)), slow first
    above 0.5 (0.604: k 2.2, 0.85: 8.6, 0.2: -6.9)."""
    if not 0 < t < 1:
        return t
    c = clamp(c, 0.01, 0.99)
    k = 5.0 * math.log(c / (1 - c))
    if abs(k) < 1e-4:
        return t
    return (math.exp(k * t) - 1) / (math.exp(k) - 1)


def curve_power(ys: list) -> float | None:
    """The power p in y = u^p closest to a curve sampled at u = 0..1 (rising from 0 to 1), or None
    when it doesn't rise from nothing to full."""
    n = len(ys) - 1
    if n < 2 or abs(ys[0]) > 0.02 or abs(ys[-1] - 1) > 0.02 or any(b < a - 1e-3 for a, b in zip(ys, ys[1:])):
        return None
    pairs = [(math.log(j / n), math.log(max(ys[j], 1e-4))) for j in range(1, n) if 0.35 <= j / n <= 0.65]
    num = sum(a * b for a, b in pairs)
    den = sum(a * a for a, _b in pairs)
    return clamp(num / den, 1 / 16, 16) if den else None


def fx_level_db(level: float) -> float:
    """An effect's output LEVEL (0-1) in dB. Measured (t161-t164): gain = (2 x level) squared, so
    0.25 is -12 dB, 0.375 -5, 0.5 as is, 0.75 +7; 0 is silence (Prism's -24 dB, the bottom)."""
    return round(clamp(40 * math.log10(max(2 * level, 1e-6)), -24, 24), 2)


def space_mix(w: float, wet_db: float = 0.0) -> float:
    """Serum's wet (0-1) as Prism's MIX for a time effect: Serum crossfades at equal power
    (measured on its delay); Prism keeps the dry whole to half way and the wet full past it,
    so the same wet-to-dry balance (the wet wet_db louder than Prism's own)."""
    r = math.tan(clamp(w, 0, 1) * math.pi / 2) * 10 ** (wet_db / 20) if w < 1 else 1e9
    return r / 2 if r <= 1 else 1 - 1 / (2 * r)


def hall_mix(w: float, wet_db: float = 0.0) -> float:
    """Serum's Hall WET (0-1) as Prism's MIX: as its delay, the dry falls as the cosine and the
    tail rises as the sine squared (held chords at 10, 25, 50 and 100%: the tail 31, 16, 6 and 0
    dB under its full, t404), the tail wet_db louder than Prism's own."""
    th = clamp(w, 0, 1) * math.pi / 2
    if w >= 1:
        return 1.0
    r = math.tan(th) * math.sin(th) * 10 ** (wet_db / 20)
    return r / 2 if r <= 1 else 1 - 1 / (2 * r)


def hall_out(w: float, wet_db: float = 0.0) -> float:
    """What hall_mix leaves out, as the slot's LEVEL (dB): Prism keeps the dry whole up to the
    middle of its MIX (and the wet whole past it), where Serum's dry falls as the cosine (held
    chords at 25 and 50% wet: 1 and 4 dB too loud without it, t404)."""
    th = clamp(w, 0, 1) * math.pi / 2
    if w >= 1:
        return wet_db
    r = math.tan(th) * math.sin(th) * 10 ** (wet_db / 20)
    return 20 * math.log10(max(math.cos(th), 1e-6)) if r <= 1 else 20 * math.log10(max(math.sin(th) ** 2, 1e-6)) + wet_db


def delay_mix(w: float) -> float:
    """Serum's delay WET (0-1) as Prism's MIX: its dry falls as the cosine and its echoes rise as
    the sine squared (blips at 32, 50, 53 and 100%: the first echo 12.1, 3.0, 2.0 and 0 dB under
    the dry), so the echo against the dry is tan x sin."""
    th = clamp(w, 0, 1) * math.pi / 2
    if w >= 1:
        return 1.0
    r = math.tan(th) * math.sin(th)
    return r / 2 if r <= 1 else 1 - 1 / (2 * r)


def chorus_mix(w: float) -> tuple:
    """Serum's chorus WET (0-1) as Prism's MIX and the dB the slot comes down: an equal-power
    crossfade whose angle eases in and out (the dry 2.5 dB down at 50%, t59; 26 dB at 90%, t396:
    a quarter turn x sin^2 of the wet's own quarter turn)."""
    w = clamp(w, 0, 1)
    th = math.pi / 2 * math.sin(math.pi / 2 * w) ** 2
    if w >= 1 or math.cos(th) < 1e-4:
        return 1.0, 0.0
    r = math.tan(th)
    return (r / 2, 20 * math.log10(math.cos(th))) if r <= 1 else (1 - 1 / (2 * r), 20 * math.log10(math.sin(th)))


def flanger_mix(w: float) -> tuple:
    """Serum's flanger WET (0-1) as Prism's MIX and the dB the slot comes down: all wet it is the
    dry and the swept copy alike, each 3 dB down; at half the copy is a sixth of the dry (t389:
    the comb's crests and troughs +0.5 and -1.8 dB there against +3 and under -7 all wet)."""
    th = math.pi / 4 * clamp(w, 0, 1) ** FLANGER_MIX
    return math.tan(th) / 2, 20 * math.log10(math.cos(th))


PD_DEPTH = 1.25
CONV_SIZE_POWER = 0.7
CONV_TONE, CONV_DAMP_DB = (2200.0, 270.0), 5.0   # TONE's corners at -50 and +50; DAMPING 100's fall above 3 kHz, dB a second
CONV_SIZE_OVER = 0.32   # past SIZE 100 it slows less (t395, t396: ring-down 4.6, 4.4, 4.0, 3.7, 4.0 dB a second at 100, 125, 150, 175, 199)
CONV_DECAY_DB = 5.1 / 40   # dB a second, for each point DECAY sits under 50
CONV_FULL_DB = 18.0
CONV_LEVEL_DB = -12.0   # Serum 18 dB under the impulse as recorded; Prism 6 dB under its evened-out one


def shape_ir(path: Path, size: float, keep: float = 12.0, sr: float = 48000.0, decay=None, predelay: float = 0.0,
             tone: float = 0.0, damping: float = 50.0):
    """Serum's convolve, measured clean (t384, against a plain convolution of its own dry sound):
    SIZE is how fast the impulse plays, its length x (SIZE / 100) ^ 0.7 and pitched up to match
    (Cold Abyss at 18 is 0.3 of its 12 s, 1.7 octaves up: the air over spiralling); and the result
    is the impulse as recorded, 18 dB down, where Prism evens every impulse out to the same energy.
    (rate, [left, right] or [mono], dB Serum's comes out over Prism's for the `keep` seconds Prism
    holds, at Prism's rate `sr`), or None where the file can't be read here."""
    try:
        import numpy as np
        st = sounds.load(path, 60.0)
        ch = st.channels
        x = st.data.astype(np.float64)
    except Exception:  # noqa: BLE001 -- no decoder or no numpy: the impulse as it is
        return None
    peak = float(np.abs(x).max())
    if peak > 0:
        x = x / peak   # (Serum seems to: Cold Abyss, peaking at 0.78, came out 1.3 dB over Digital Hall's law)
    r = clamp(size / 100, 0.01, 2) ** (CONV_SIZE_POWER if size <= 100 else CONV_SIZE_OVER)
    if abs(r - 1) > 0.005:   # played 1 / r times as fast: the spectrum cut (or padded) to the new rate, then resampled
        n = max(16, int(len(x) * r))
        spec = np.fft.rfft(x, axis=0)
        if n // 2 + 1 <= len(spec):
            spec = spec[: n // 2 + 1]
        else:
            spec = np.concatenate([spec, np.zeros((n // 2 + 1 - len(spec), ch), spec.dtype)])
        x = np.fft.irfft(spec, n, axis=0) * (n / st.frames)
    if decay is not None and decay < 50:
        # DECAY under half fades the impulse as it goes (t387: at 10 the tail falls 5.1 dB a second
        # faster, at 50 not at all; taken as straight between)
        x = x * (10 ** (-CONV_DECAY_DB * (50 - max(decay, 0.0)) * np.arange(len(x)) / st.sample_rate / 20))[:, None]
    if abs(tone) > 0.5 or damping > 50.5:
        # TONE tilts the whole impulse, alike from its first tenth of a second to its fourth
        # (t384, noise bursts): at -50 the top falls 6 dB an octave from about 2.2 kHz, at +50 the
        # bottom from about 270 Hz; taken as moving evenly in octaves from open at 0. DAMPING over
        # half makes the top die sooner (t387: at 100, 17 dB down above 4 kHz after three seconds,
        # nothing at 50; taken as 5 dB a second above 3 kHz, straight between)
        spec = np.fft.rfft(x, axis=0)
        f = np.fft.rfftfreq(len(x), 1 / st.sample_rate)
        if tone < -0.5:
            spec = spec * (1 / np.sqrt(1 + (f / (20000 * (CONV_TONE[0] / 20000) ** (min(-tone, 100) / 50))) ** 2))[:, None]
        elif tone > 0.5:
            fc = 20 * (CONV_TONE[1] / 20) ** (min(tone, 100) / 50)
            spec = spec * (f / np.sqrt(f * f + fc * fc))[:, None]
        if damping > 50.5:
            low = (1 / (1 + (f / 3000.0) ** 4))[:, None]
            fall = 10 ** (-CONV_DAMP_DB * (min(damping, 100) - 50) / 50 * np.arange(len(x)) / st.sample_rate / 20)
            x = np.fft.irfft(spec * low, len(x), axis=0) + np.fft.irfft(spec * (1 - low), len(x), axis=0) * fall[:, None]
        else:
            x = np.fft.irfft(spec, len(x), axis=0)
    if predelay > 0:   # PREDELAY, seconds (t387: 0.1 starts 100 ms late): silence ahead of it
        x = np.concatenate([np.zeros((int(min(predelay, 1.0) * st.sample_rate), ch)), x])
    held = x[: int(keep * st.sample_rate)]
    energy = float((held ** 2).sum()) / ch * sr / st.sample_rate   # a channel's, counted at Prism's rate
    db = 10 * math.log10(energy) + CONV_LEVEL_DB if energy > 0 else 0.0
    return st.sample_rate, [x[:, c] for c in range(ch)], db


def write_pcm(path: Path, rate: int, chans: list) -> None:
    """24-bit WAV, as given (clipped at full scale, not normalised)."""
    import wave
    import numpy as np
    x = np.stack(chans, axis=1)
    pcm = np.clip(np.round(x * 8388607), -8388608, 8388607).astype("<i4")
    raw = pcm.reshape(-1, 1).view(np.uint8).reshape(-1, 4)[:, :3].tobytes()
    path.parent.mkdir(parents=True, exist_ok=True)
    with wave.open(str(path), "wb") as w:
        w.setnchannels(x.shape[1])
        w.setsampwidth(3)
        w.setframerate(int(rate))
        w.writeframes(raw)


def write_ir(path: Path, rate: int, chans: list) -> None:
    import wave
    import numpy as np
    x = np.stack(chans, axis=1)
    x = x / max(1e-9, float(np.abs(x).max()))
    pcm = np.clip(np.round(x * 8388607), -8388608, 8388607).astype("<i4")
    raw = pcm.reshape(-1, 1).view(np.uint8).reshape(-1, 4)[:, :3].tobytes()
    path.parent.mkdir(parents=True, exist_ok=True)
    with wave.open(str(path), "wb") as w:
        w.setnchannels(x.shape[1]), w.setsampwidth(3), w.setframerate(rate), w.writeframes(raw)


def table_frames(data, flen: int) -> int:
    """How many frames a table has: samples, or a WAV file, cut into frames flen long."""
    if isinstance(data, (list, tuple)):
        return len(data) // flen
    try:
        b = Path(data).read_bytes()
        i, ch, bits = 12, 1, 16
        while i + 8 <= len(b):
            cid, size = b[i:i + 4], struct.unpack("<I", b[i + 4:i + 8])[0]
            if cid == b"fmt ":
                ch, bits = struct.unpack("<H", b[i + 10:i + 12])[0], struct.unpack("<H", b[i + 22:i + 24])[0]
            elif cid == b"data":
                return size // (bits // 8) // max(ch, 1) // flen
            i += 8 + size + (size & 1)
    except (OSError, struct.error):
        pass
    return 0


def default_saw(n: int = 2048) -> list:
    """Serum's built-in "Default" table: a single plain saw, rising then falling at the middle."""
    return [((i / n + 0.5) % 1.0) * 2.0 - 1.0 for i in range(n)]


def stand_in(rel: str, n: int = 2048) -> list:
    """A table drawn from a factory table's name: its shapes, not its sound."""
    name = Path(str(rel)).stem.lower()

    def saw(t):
        return sum(math.sin(2 * math.pi * k * t) / k for k in range(1, 40)) * 0.55

    def square(t):
        return sum(math.sin(2 * math.pi * k * t) / k for k in range(1, 40, 2)) * 0.8

    def tri(t):
        return sum((-1) ** (k // 2) * math.sin(2 * math.pi * k * t) / (k * k) for k in range(1, 40, 2)) * 0.8

    def sine(t):
        return math.sin(2 * math.pi * t)

    if "saw" in name and "square" in name:
        shapes = [saw, square]
    elif "saw" in name:
        shapes = [saw]
    elif "square" in name or "pwm" in name:
        shapes = [square]
    elif "shape" in name or "basic" in name:
        shapes = [sine, tri, saw, square]
    elif "sin" in name or "flute" in name:
        shapes = [sine]
    else:
        shapes = [sine, saw]
    frames = []
    steps = 4 if len(shapes) > 1 else 1
    for s in range(len(shapes) - 1 if len(shapes) > 1 else 1):
        a, b = shapes[s], shapes[min(s + 1, len(shapes) - 1)]
        for j in range(steps):
            x = j / steps
            frames.append([(1 - x) * a(i / n) + x * b(i / n) for i in range(n)])
    if len(shapes) > 1:
        frames.append([shapes[-1](i / n) for i in range(n)])
    return [v for f in frames for v in f]


def write_table(path: Path, samples: list, flen: int, rate: int = 44100) -> None:
    """A mono 32-bit float WAV, with a "clm " chunk saying its cycle length when it's a table."""
    data = struct.pack(f"<{len(samples)}f", *samples)
    fmt = struct.pack("<HHIIHH", 3, 1, rate, rate * 4, 4, 32)
    body = b"WAVE" + b"fmt " + struct.pack("<I", len(fmt)) + fmt
    if flen:
        clm = f"<!>{flen} 00000000 wavetable (Pocketry)".encode()
        body += b"clm " + struct.pack("<I", len(clm)) + clm + (b"\0" if len(clm) % 2 else b"")
    body += b"data" + struct.pack("<I", len(data)) + data
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(b"RIFF" + struct.pack("<I", len(body)) + body)


def safe(name: str) -> str:
    return re.sub(r"[^\w\- .()]+", "_", name).strip() or "preset"


def sfz_regions(text: str) -> list:
    """The <region>s of an SFZ, each with its <group>'s opcodes under its own."""
    out, group, cur, where = [], {}, None, None
    for tok in re.findall(r"<\w+>|[\w]+=(?:[^=<]+?)(?=\s+\w+=|\s*<|\s*$)", re.sub(r"(?:^|(?<=\s))//[^\n]*", "", text)):
        if tok.startswith("<"):
            if cur is not None:
                out.append(cur)
            where = tok
            cur = dict(group) if tok == "<region>" else None
            if tok == "<group>":
                group = {}
            continue
        k, _eq, v = tok.partition("=")
        v = v.strip()
        if where == "<group>":
            group[k] = v
        elif cur is not None:
            cur[k] = v
    if cur is not None:
        out.append(cur)
    return out


NOTE_NAMES = {"c": 0, "d": 2, "e": 4, "f": 5, "g": 7, "a": 9, "b": 11}


def sfz_note(v: str) -> int:
    v = v.strip().lower()
    if v.lstrip("-").isdigit():
        return int(v)
    m = re.fullmatch(r"([a-g])(#|b)?(-?\d)", v)
    if not m:
        return 60
    return 12 * (int(m.group(3)) + 1) + NOTE_NAMES[m.group(1)] + (1 if m.group(2) == "#" else -1 if m.group(2) == "b" else 0)


# -- effects: Serum's racks into Prism's ---------------------------------------------------------
SPACE_FX = {"REVERB", "HALL", "DELAY", "CHORUS", "FLANGER", "PHASER", "DIMENSION", "FREQ SHIFT", "CONVOLVE"}
FX_MIX_DEFAULT = {"REVERB": 0.25, "HALL": 0.25, "DELAY": 0.25, "CHORUS": 0.5, "FLANGER": 0.5, "PHASER": 0.5, "DIMENSION": 0.5,
                  "FREQ SHIFT": 0.5, "CONVOLVE": 0.25}
# Serum's distortion modes as Prism's shapers (t409, t410): shape (0 tube, 1 soft, 2 hard, 3 diode,
# 4 fold, 5 sine fold, 6 asym), then {DRIVE: (dB into it, dB out)}; 0 is (0, 0), joined straight
DIST_FIT = {"kTube": (6, {50: (0, -0.9), 75: (18, -3.2), 100: (30, 8.8)}),
            "kTapeSat": (0, {50: (0, 1.9), 100: (14, -0.7)}),
            "kOverdrive": (3, {50: (0, 13.2), 75: (28, 11.3), 100: (36, 14.6)}),
            "kStompBox": (6, {50: (10, 2.3), 100: (20, 3.3)}),
            "kSineShaper": (5, {25: (14, -1.1), 50: (24, 4.4), 75: (24, 3.9), 100: (36, 8.0)}),
            "kSoftClip": (0, {50: (0, -3.2), 100: (10, 0.9)}),
            "kAsym": (3, {50: (20, 4.9), 100: (32, 10.0)})}
DIST_MODES = {"kTube": 0, "kSoftClip": 1, "kHardClip": 2, "kDiode1": 3, "kDiode2": 3, "kDiode": 3, "kLinFold": 4,
              "kSinFold": 5, "kZeroSquare": 6, "kAsym": 6, "kDownsample": 7, "kQuant": 8, "kRectify": 6}


def fx_knobs(kind: str, q: dict, notes: list) -> tuple[str, list, dict]:
    """(Prism's effect, its six knobs 0..1, which knob each Serum control became) for a Serum effect."""
    k = [0.5] * 6
    where = {}
    if kind == "FXReverb":
        # measured (t190-t228): Size and Feedback hardly move the decay; the type and, for Hall and
        # Space, Delay do (reverb_rt). Space is mono
        rtype = q.get("kParamType", "kPlate")
        size = q.get("kParamSize", 50.0 if rtype == "kHall" else REVERB_SIZE_DEFAULT) / 100   # (Hall's: its decay here)
        # Hall's decay also hangs on its damping and low cut (frosted piano at Delay 22 rings 1.9 s,
        # melancholy at 31 4.0, worlds apart at 61 only 2.3: t232-t234), unmapped, so Hall keeps Size
        # as its decay, which matches the factory presets best; the others take their measured decay
        if rtype == "kHall":
            # Prism's own HALL (prismo-engine/src/fx/fx.h), fitted to Serum's: decay from Delay (reverb_rt), DAMP
            # from FreqB, LO-DAMP from Freq and Size, no BLOOM (t399, t400, t404)
            sz = q.get("kParamSize", 50.0)
            # Freq sets where the room's lows start dying sooner (LO-DAMP), and a small room thins
            # out higher up (t399 Size 0, t404 Size 26.5: the chord's root gone from the tail)
            hz = HL_LC[0] * HL_LC[1] ** (clamp(q.get("kParamFreq", 20.0), 0, 100) / 100) * HL_LC_SIZE ** max(0.0, 1 - sz / 50)
            k = [clamp(sz / 100, 0, 1), norm_log(clamp(reverb_rt(rtype, q), 0.3, 20), 0.3, 20),
                 clamp(q.get("kParamFreqB", REVERB_DAMP_REST) / 100 + HL_SMALL_DAMP * max(0.0, 1 - sz / 50), 0, 1),
                 clamp(q.get("kParamPreDelay", 0.0) / 0.25, 0, 1), HL_WIDTH, norm_log(clamp(hz, 10, 20000), 10, 20000),
                 0.0]
            where = {"kParamSize": 0, "kParamDelay": 1, "kParamFreqB": 2, "kParamPreDelay": 3, "kParamWidth": 4, "kParamFreq": 5}
            return "HALL", k, where
        rt = reverb_rt(rtype, q) if rtype in ("kSpace", "kVintage", "kAbyss") else None
        k = [size, size if rt is None else norm_log(clamp(rt, 0.3, 20), 0.3, 20), 1 - q.get("kParamFreqB", REVERB_FREQB_REST.get(rtype, 50.0)) / 100,
             clamp(q.get("kParamPreDelay", 0.0) / 0.25, 0, 1),
             0.0 if rtype == "kSpace" else q.get("kParamWidth", 100.0) / 200, q.get("kParamFreq", 0.0) / 100]
        k.append(0.0)
        where = {"kParamSize": 0, "kParamFeedback": 1, "kParamFreqB": 2, "kParamPreDelay": 3, "kParamDelay": 3,
                 "kParamWidth": 4, "kParamFreq": 5, "kParamVintageScale": 0}   # (Vintage's scale is its size)
        if rtype == "kPlate":
            # measured (t194, t252-t257): Serum's plate rings about 12 s, builds over its first 50 ms,
            # sits narrow (the side 15 dB under at Width 0, its default; 39 makes it 10 under), and
            # FreqB 20 or below is open
            k[1] = norm_log(clamp(reverb_rt(rtype, q), 0.3, 20), 0.3, 20)
            k[2] = clamp((q.get("kParamFreqB", 20.0) - 20) / 80, 0, 1)
            k[3] = max(k[3], 0.12)
            k[4] = clamp(0.12 + 0.004 * q.get("kParamWidth", 0.0), 0, 1)
        return "REVERB", k, where
    if kind == "FXDelay":
        # measured on blips: the time knob runs to the beat, 0.04 -> 1/8, 0.083 -> 1/4, 0.141 -> 1/2
        # and 0.3 past a bar (at 120 BPM: an octave about every 0.05, landing on whole divisions).
        # Plain mode loses exactly the feedback an echo (40% -> 8 dB); ping-pong the same a round trip, its
        # left and right echoes in equal pairs (t391; read before as ~3 dB an echo at
        # 40%. The echoes sit in a band (Freq, BW octaves wide: the slot's WET LO and HI CUT)
        # the right time is its own unless LINK is on (left alone off: a preset that sets only the
        # left keeps the right at its quarter note)
        tl, tr = q.get("kParamTimeL", 0.083), q.get("kParamTimeR", 0.083)
        tr = tl if q.get("kParamLink") else tr
        # OFFSET L and R stretch each side's time (1.5: half as long again; t397)
        ol, orr = q.get("kParamOffsetL", 1.0), q.get("kParamOffsetR", 1.0)
        mode = int(q.get("kParamMode", 0))
        # (ping-pong too: the left echo at its stretched time, the right that much later again, t398)
        f = q.get("kParamFeedback", 40.0) / 100
        fb = f   # (ping-pong too: Prism's takes it once a round trip, as Serum's does, t391)
        k = [norm_log(clamp(delay_ms(tl) * ol, 1, 2000), 1, 2000), norm_log(clamp(delay_ms(tr) * orr, 1, 2000), 1, 2000),
             clamp(fb / 1.1, 0, 1), 1.0, [0.1, 0.5, 0.9][min(mode, 2)], 0.0]
        return "DELAY", k, {"kParamTimeL": 0, "kParamTimeR": 1, "kParamFeedback": 2, "kParamOffsetL": 0, "kParamOffsetR": 1}
    if kind == "FXChorus":
        # measured: its wet is steeply low-passed at Filt (left alone about 1 kHz; the slot's WET
        # HI CUT), so the tone stays open
        k = [norm_log(q.get("kParamRate", 0.5), 0.05, 5), clamp(q.get("kParamDepth", 5.0) / 8, 0, 1),
             clamp((q.get("kParamDelay", 5.0) - 1) / 29, 0, 1), clamp(q.get("kParamFeedback", 0.0) / 90, 0, 1),
             norm_log(clamp(q.get("kParamFilt", 1000.0) * CHORUS_FILT, 500, 20000), 500, 20000), 0.5]
        return "CHORUS", k, {"kParamRate": 0, "kParamDepth": 1, "kParamDelay": 2, "kParamFeedback": 3, "kParamFilt": 4}
    if kind == "FXFlanger":
        # measured on noise (t389): one copy swept in a triangle at RATE (Hz; 0.08 left alone) between
        # 0.1 and 3.6 ms at full DEPTH (as it is left; at none it sits at 1.5 ms), the two sides WIDTH
        # degrees apart (180 left alone), fed back by FEEDBACK as a plain share (90 rings 4 dB up;
        # about 20 left alone). Its wet is the slot's MIX (flanger_mix)
        d = clamp(q.get("kParamDepth", 100.0) / 100, 0, 1)
        lo, span = FLANGER_REST - (FLANGER_REST - FLANGER_MS[0]) * d, (FLANGER_MS[1] - FLANGER_MS[0]) * d
        width = q.get("kParamWidth", 180.0) % 360
        rate = FLANGER_HZ if q.get("kParamBeatSync", 0.0) >= 0.5 else q.get("kParamRate", FLANGER_HZ)
        k = [norm_log(max(rate, 0.02), 0.02, 5), clamp(span / 5, 0, 1), clamp(0.5 + q.get("kParamFeedback", 20.0) / 190, 0, 1),
             clamp((lo - 0.1) / 9.9, 0, 1), min(width, 360 - width) / 180, 0.5]
        return "FLANGER", k, {"kParamRate": 0, "kParamDepth": 1, "kParamFeedback": 2, "kParamWidth": 4}
    if kind == "FXPhaser":
        # measured on a low saw against itself dry, DEPTH none (t396): a chain of twice POLES equal
        # first-order allpasses beside the dry, which is what Prism's phaser is: with no feedback
        # its notches sit at the centre x tan of the odd sixteenths of a quarter turn (2 poles: 906
        # and 5350 Hz; 4, as left alone: 247, 824, 2060, 7000; 12: twelve from 82 Hz to 14 kHz).
        # The centre is FREQ x 2.2 (3.75 with 2 poles; 590 Hz left alone, as fitted). FEEDBACK is
        # the share fed back (80 left alone), DEPTH the sweep's reach (about a third left alone,
        # t389), WIDTH the sides apart in degrees, RATE in Hz
        width = q.get("kParamWidth", PHASER_REST[3]) % 360
        rate = q.get("kParamRate") if q.get("kParamBeatSync", 0.0) < 0.5 else None
        poles = clamp(round(q.get("kParamNumPoles", PHASER_REST[2])), 1, 16)
        centre = q.get("kParamFreq", PHASER_REST[1]) * (PHASER_CENTRE[0] if poles <= 2 else PHASER_CENTRE[1])
        k = [0.3 if rate is None else norm_log(clamp(rate, 0.02, 10), 0.02, 10),
             clamp(q.get("kParamDepth", PHASER_REST[0]) / 100 * 0.8, 0, 1), clamp(q.get("kParamFeedback", 80.0) / 100, 0, 1),
             norm_log(clamp(centre, 100, 8000), 100, 8000), clamp((2 * poles - 2) / 30, 0, 1), min(width, 360 - width) / 180]
        return "PHASER", k, {"kParamRate": 0, "kParamDepth": 1, "kParamFeedback": 2, "kParamFreq": 3}
    if kind == "FXComp":
        if q.get("kParamMultiband", 0) >= 0.5:
            # measured (t317-t332): each band squeezed above THRESH (40 log10 of the setting, dB;
            # -18.1 left alone) at RATIO (4:1 left alone; 10^6 a limiter), lifted from below by BELOW
            # (0 left alone), then MAKEUP (shown as GAIN: 20 log10 of the setting, at most 18 dB)
            # and each band's own GAIN (0 low, 1 mid, 2 high) after
            th = q.get("kParamThresh")
            t_db = 40 * math.log10(max(th, 1e-4)) if th is not None else -18.1
            ratio = q.get("kParamRatio", 4.0)
            depth = 1.0 if ratio > 100 else clamp(1 - 1 / max(ratio, 1.0), 0, 1)
            mk = min(20 * math.log10(max(q.get("kParamMakeup", 1.0), 1e-3)), 18.0)
            g = [q.get(f"kParamGain{i}", 0.0) + mk for i in range(3)]
            # each band's own threshold (THRESH UD 0-2; 100 as left alone) moves where it is held
            # by 0.21 dB a step (t398 on the middle band: 30, 80 and 127 gave -11, -3 and +4 dB):
            # a band held above it comes out that much times the depth louder, as a gain here
            for i in range(3):
                if f"kParamThreshUD{i}" in q:
                    g[i] += clamp((q[f"kParamThreshUD{i}"] - MB_UD_REST) * MB_UD_DB, -24, 24) * depth
            # BELOW: RatioBelow lifts every band, RatioBelow0-2 set a band its own, and only while
            # RatioBelow is up (t412: it alone lifts all three, a band's 0 holds that band, a band's
            # own without it lifts nothing; astral projection's low 0.86 under 0.07 reads as its own)
            # F the middle's, G and H the low's and high's (past 1/256: 0 there takes F's)
            every = q.get("kParamRatioBelow", 0.0)
            below = [q.get(f"kParamRatioBelow{i}", every) if every > 0 else 0.0 for i in ("0", "1", "2")]
            g[2] += MB_TOP   # Serum's lets the top through more than Prism's (fitted)
            up = [clamp(b * MB_UP, 0, 1) for b in below]
            k = [depth, clamp(-(t_db + MB_OFFSET) / 48, 0, 1)] + [clamp(0.5 + x / 48, 0, 1) for x in g] + \
                [up[1], clamp(up[0] + 1 / 256, 0, 1), clamp(up[2] + 1 / 256, 0, 1)]
            return "MULTIBAND", k, {"kParamGain0": 2, "kParamGain1": 3, "kParamGain2": 4, "kParamRatioBelow": 5,
                                    "kParamRatioBelow1": 5}
        th = q.get("kParamThresh", 0.5)
        # measured (ratio 4 on a falling note): 0.1 does nothing, 0.5 about -10 dB, 0.8 about -33
        db = 48 * th * th if th <= 1.0 else th
        ratio = q.get("kParamRatio", 4.0)
        k = [clamp(db / 60, 0, 1), 1.0 if ratio > 100 else clamp((ratio - 1) / 19, 0, 1),
             norm_log(LIMIT_ATTACK if ratio > 100 else clamp(q.get("kParamAttack", 10.0), 0.05, 100), 0.05, 100),
             norm_log(q.get("kParamRelease", 100.0), 5, 2000),
             clamp(q.get("kParamMakeup", 0.0) / 30, 0, 1), 0.3]
        return "COMP", k, {"kParamThresh": 0, "kParamRatio": 1, "kParamAttack": 2, "kParamRelease": 3, "kParamMakeup": 4}
    if kind == "FXEQ":
        # a band's type: 0 a shelf (low for the first, high for the second), 1 a bell, 2 a cut
        # (factory presets put 2s at 21 Hz and 20 kHz with no gain): a shelf all the way down
        def band(b):
            t, g = int(q.get(f"kParamType{b}", 0)), q.get(f"kParamGain{b}", 0.0)
            qq = norm_log(0.2 * 50 ** (q.get(f"kParamReso{b}", 50.0) / 100), 0.1, 10) if t == 1 else 0.0
            return clamp(0.5 + (-24.0 if t == 2 else g) / 48, 0, 1), qq
        g1, q1 = band(1)
        g2, q2 = band(2)
        # measured: the bands sit at about 280 Hz and 2 kHz left alone; a cut is -3 dB at its
        # frequency, where a shelf all the way down is half way, so the shelf goes an octave out
        f1 = q.get("kParamFreq1", 280.0) / (2.0 if int(q.get("kParamType1", 0)) == 2 else 1.0)
        f2 = q.get("kParamFreq2", 2000.0) * (2.0 if int(q.get("kParamType2", 0)) == 2 else 1.0)
        k = [norm_log(f1, 20, 20000), g1, q1, norm_log(f2, 20, 20000), g2, q2]
        return "EQ", k, {"kParamFreq1": 0, "kParamGain1": 1, "kParamReso1": 2, "kParamFreq2": 3, "kParamGain2": 4,
                         "kParamReso2": 5}
    if kind == "FXDistortion":
        mname = str(q.get("kParamMode", "kTube"))
        x = clamp(q.get("kParamDrive", 25.0), 0, 100)
        if mname in DIST_FIT:
            # t409: a saw dying away through each mode at DRIVE 50 and 100, Prism's nearest shaper
            # with its drive and output fitted to the gain at every level and the brightness (t410 the
            # in-between points); between them, joined straight
            shape, knots = DIST_FIT[mname]
            xs = [0] + sorted(knots)
            pts = [(0, 0)] + [knots[d] for d in xs[1:]]
            j = max(i for i in range(len(xs) - 1) if xs[i] <= x) if x < 100 else len(xs) - 2
            t = (x - xs[j]) / (xs[j + 1] - xs[j])
            dd, out = (pts[j][0] + (pts[j + 1][0] - pts[j][0]) * t, pts[j][1] + (pts[j + 1][1] - pts[j][1]) * t)
            k = [dd / 36, shape / 8, 0.0, 1.0, 0.5, clamp(0.667 + out / 36, 0, 1)]
        else:
            mode = DIST_MODES.get(mname, 0)
            # measured (tube, with the rack driven as Serum's insides): 50% drive is about 5 dB into the
            # shaper, 100% about 13, and the output isn't evened out for it
            dd = 13.0 * (x / 100) ** 1.5
            k = [dd / 36, mode / 8, 0.0, 1.0, 0.5, clamp(0.667 + (1.07 * dd - 6.3) / 36, 0, 1)]
        pre_post = int(q.get("kParamPrePost", 0))
        if pre_post in (1, 2):
            # its filter (PrePost 1 before the shaper, 2 after): a 12 dB low-pass at 400 x 5600^(Freq - 0.5)
            # Hz (50 at 0.25, 4.1 k at 0.77) with a little lift at the corner (t405, a saw through it)
            hz = 400 * 5600 ** (clamp(q.get("kParamFreq", 0.5), 0, 1) - 0.5)
            k += [max(norm_log(clamp(hz, 20, 20000), 20, 20000), 1e-3), 0.25 if pre_post == 1 else 0.75]
            return "DISTORTION", k, {"kParamDrive": 0, "kParamFreq": 6}
        return "DISTORTION", k, {"kParamDrive": 0}
    if kind == "FXFilter":
        t, _ = filter_type(q.get("kParamType", "L12"))
        if q.get("kParamType") == "Allpasses":
            # Serum's allpasses barely colour (t311, RESO 100 still flat); Prism's FX filter has no
            # allpass and its nearest rings at the cutoff: left out
            notes.append(f"FX filter {q.get('kParamType')} left out (an allpass: about flat in Serum)")
            return "", [0.5] * 6, {}
        if q.get("kParamType") == "DJMixer":
            # a DJ mixer's one knob: a low-pass closing below the middle, a high-pass opening above it
            # (both open at 0.5); where it sits, Prism's low- or high-pass
            f = clamp(q.get("kParamFreq", 0.5), 0, 1)
            hp = f > 0.5
            hz = 20 * 1000 ** (2 * (f - 0.5) if hp else 2 * f)
            k = [(2 if hp else 0) / 3, norm_log(clamp(hz, 20, 20000), 20, 20000), clamp(q.get("kParamReso", 10.0) / 100, 0, 1),
                 clamp(q.get("kParamDrive", 0.0) / 100, 0, 1), 0.5, 0.5]
            return "FILTER", k, {"kParamReso": 2, "kParamDrive": 3}
        if t == 0:
            notes.append(f"FX filter {q.get('kParamType')} left out (Prism's FX filter has no such type)")
            return "", [], {}
        kind_ = 2 if t in (3, 4) else 1 if t in (5, 10) else 3 if t == 6 else 0
        # measured: left at its default type, Serum's FX filter falls a gentle 6 dB an octave from
        # its cutoff (Prism's SLOPE low); a type named keeps 12 dB
        k = [kind_ / 3, norm_log(cutoff_hz(q.get("kParamFreq", 0.5)), 20, 20000), clamp(q.get("kParamReso", 10.0) / 100, 0, 1),
             clamp(q.get("kParamDrive", 0.0) / 100, 0, 1), 0.0 if "kParamType" not in q or t in (7, 15) else 0.5, 0.5]
        return "FILTER", k, {"kParamFreq": 1, "kParamReso": 2, "kParamDrive": 3}
    if kind == "FXHyperD":
        k = [clamp(q.get("kParamDimESize", 50.0) / 100, 0, 1), norm_log(q.get("kParamRate", 0.5), 0.05, 2),
             clamp(0.8 * q.get("kParamDetune", 25.0) / 25, 0, 1), 0.5,
             # measured (t247-t250, all wet on a saw): the side 4.1 dB under the middle at size 0,
             # 2.7 at 100, the whole 1.5 dB up
             clamp(0.45 + 0.0007 * q.get("kParamDimESize", 50.0), 0, 1), 0.5]
        return "DIMENSION", k, {"kParamDimESize": 0, "kParamRate": 1, "kParamDetune": 2}
    if kind == "FXBode":
        # measured: Shift 30 moves the left side 6.6 Hz down and the right 6.6 Hz up, nothing dry;
        # RANGE scales it (t406: at 50 15 Hz, at 100 30, at 0 none: Shift in Hz times RANGE, which
        # left alone sits at 22); Prism's knob is square-law to 2 kHz
        hz = q.get("kParamShift", 0.0) * clamp(q.get("kParamRange", BODE_RANGE_REST), 0, 100) / 100
        k = [clamp(0.5 + math.copysign(math.sqrt(abs(hz) / 2000) / 2, hz), 0, 1),
             clamp(q.get("kParamFeedback", 0.0) / 100, 0, 1), 1.0, 0.5, 0.5, 0.5]
        return "FREQ SHIFT", k, {"kParamShift": 0, "kParamFeedback": 1}
    if kind == "FXUtils":
        mono = q.get("kParamLFMono", 0) >= 0.5
        k = [0.5, clamp(q.get("kParamWidth", 100.0) / 200, 0, 1), 0.5,
             norm_log(q.get("kParamLFXover", 120.0), 20, 500) if mono else 0.0, 0.0, 0.5]
        return "UTILITY", k, {"kParamWidth": 1, "kParamBalance": 2, **({"kParamLFXover": 3} if mono else {})}
    if kind == "FXConv":
        k = [clamp(q.get("kParamSize", 100.0) / 100, 0.05, 1), 0.5, 0.0, 1.0, 0.5, 0.5]
        return "CONVOLVE", k, {"kParamSize": 0, "kParamLowCut": 2, "kParamHighCut": 3}
    notes.append(f"effect {kind[2:].lower()} left out (Prism has no such effect)")
    return "", k, {}


# -- converting --------------------------------------------------------------------------------
class Convert:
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

    # -- oscillators ----------------------------------------------------------------------
    def route_of(self, i: int) -> float:
        q = pp(self.doc.get(f"RoutingSlot{i}"))
        dest = q.get("kParamRoutingDest", ROUTE_DEFAULT.get(i, "kRoutingDestFilter"))
        for b in (1, 2):
            lvl = q.get(f"kParamFXBus{b}Level", 0.0) / 100
            if lvl > 0 and self.source_on(i):
                self.bus_send[b - 1] = max(self.bus_send[b - 1], clamp(lvl, 0, 1))
                self.src_send[({0: "a", 1: "b", 2: "c", 3: "noise", 4: "sub"}[i], b)] = clamp(lvl, 0, 1)
        if dest == "kRoutingDestDirect":
            return 3.0
        if dest == "kRoutingDestNone":
            return 4.0   # heard only through its sends
        bal = q.get("kParamFilterBalance", 0.0)   # left alone it all goes through filter 1 (measured)
        # where between filter 1 and 2 (0-100): Prism's BALANCE, its filters PARALLEL as Serum's
        self.values[{0: "a", 1: "b", 2: "c", 3: "noise", 4: "sub"}[i] + "_balance"] = clamp(bal / 100, 0, 1)
        return 0.0 if bal <= 10 else 1.0 if bal >= 90 else 2.0

    def set_osc(self, i):
        o, p, on = self.osc(i)
        v, w = self.values, OSCS[i]
        if not on:
            v[f"{w}_level"] = 0.0
            return
        kind = p.get("kParamType", "kOsc_WT")
        v[f"{w}_level"] = clamp(p["kParamVolume"], 0, 1)
        # Serum 2 keeps semitones as PITCH (whole) and COARSE PITCH (free); 1's SEMI as well:
        # all of it in octaves, semitones and the cents left over
        total = 12 * p["kParamOctave"] + p["kParamSemi"] + p.get("kParamPitch", 0.0) + p.get("kParamCoarsePit", 0.0)
        if p.get("kParamPitchMode") == "Ratio":   # RATIO: the note's frequency times this
            r = p.get("kParamPitchRatio", 1.0)
            if r > 0:
                total += 12 * math.log2(r)
            elif r != 1.0:
                self.note(f"osc {'ABC'[i]}: pitch ratio {r:g} taken as 1")
        elif p.get("kParamPitchMode") not in (None, "Semitones", "Semi"):
            self.note(f"osc {'ABC'[i]}: pitch mode {p['kParamPitchMode']} taken as semitones")
        octave = clamp(round(total / 12), -4, 4)
        semi = clamp(round(total - 12 * octave), -12, 12)
        past = total - 12 * octave - semi - clamp(total - 12 * octave - semi, -1, 1)
        if abs(past) > 0.01:
            # past Prism's knobs (+-61 semitones): a steady push on its PITCH (wavetables of whole
            # recordings, played far down, want every semitone: warped legato chord's at -84)
            self.pitch_push[w] = past
        v[f"{w}_octave"] = octave
        v[f"{w}_semi"] = semi
        v[f"{w}_fine"] = clamp(p["kParamFine"] + 100 * (total - 12 * octave - semi), -100, 100)
        v[f"{w}_unison"] = clamp(int(round(p["kParamUnison"])), 1, 16)
        if v[f"{w}_unison"] >= 3:
            # measured (t385, six voices resolved line by line): Serum's unison left alone has the
            # outer voices 3 to 5 dB under the middle pair, the next 1 to 2 under; Prism's BLEND at
            # half holds them all level, which sounds further out of tune at a wide detune
            v[f"{w}_blend"] = UNISON_BLEND
            if "kParamDetuneWid" in p:   # DETUNE WID is how loud the detuned copies sit (t406)
                v[f"{w}_blend"], dw_db = detune_wid(p["kParamDetuneWid"], v[f"{w}_unison"])
                v[f"{w}_level"] = clamp(v.get(f"{w}_level", 0.0) * 10 ** (dw_db / 20), 0, 1)
        stack = str(p.get("kParamUnisonStack", ""))   # Serum's unison stacked on octaves (and fifths)
        if stack:
            v[f"{w}_stack"] = 2.0 if "Fifth" in stack else 1.0 if stack.startswith(("kOctave", "kCenter")) else 0.0
        # measured (t273-t290): the outer copies sit 200 x Detune^1.25 cents out (0.25: 35 cents, 0.5:
        # 84), whatever the count, the rest evenly between, or crowding the middle for the exponential
        # (about the square) and super (about 1.4) modes
        v[f"{w}_detune"] = clamp(200 * max(p["kParamDetune"], 0.0) ** 1.25, 0, 200)
        v[f"{w}_spread"] = {"kDetuneExp": 2.0, "kDetuneSuper": 1.4}.get(str(p.get("kParamDetuneMode", "")), 1.0)
        v[f"{w}_pan"] = clamp(p["kParamPan"] / 100 if abs(p["kParamPan"]) > 1 else p["kParamPan"], -1, 1)
        # Serum spreads unison wide by default: every other copy hard left and right (measured),
        # Prism's WIDTH 2
        v[f"{w}_width"] = clamp(abs(p.get("kParamUnisonStereo", 100.0)) / 50, 0, 2)   # (t277: -100 as wide as 100)
        # measured (t273-t283, against one saw): Serum's unison gets louder with its count (2 copies
        # -1.9 dB, 4 -0.6, 8 +0.8, 16 +1.6) and 5 dB quieter folded to mono; Prism's stays put
        n_uni = int(v[f"{w}_unison"])
        if n_uni > 1 and v.get(f"{w}_type", 0.0) == 0.0:
            xs, ys = (1, 2, 3, 4), (-1.9, -0.6, 0.8, 1.6)
            x = min(math.log2(n_uni), 4)
            k = min(range(3), key=lambda j: 0 if xs[j] <= x <= xs[j + 1] else 9)
            db = ys[k] + (ys[k + 1] - ys[k]) * (x - xs[k]) / (xs[k + 1] - xs[k])
            db -= 5.0 * (1 - v[f"{w}_width"] / 2)
            v[f"{w}_level"] = clamp(v.get(f"{w}_level", 0.0) * 10 ** (db / 20), 0, 1)
        v[f"{w}_key_lo"] = float(clamp(int(p.get("kParamKeyZoneMin", 0)), 0, 127))
        v[f"{w}_key_hi"] = float(clamp(int(p.get("kParamKeyZoneMax", 127)), 0, 127))
        v[f"{w}_route"] = self.route_of(i)
        if kind == "kOsc_MultiSample":
            self.set_multisample(i, o, p)
            return
        if kind == "kOsc_Sample":
            self.set_sample(i, o, p)
            return
        if kind in ("kOsc_Granular", "kOsc_Spectral"):
            self.set_sample(i, o, p, "Granular" if kind == "kOsc_Granular" else "Spectral")
            return
        if kind not in ("kOsc_WT", "kOsc_Wavetable"):
            self.note(f"osc {'ABC'[i]} is a {kind.replace('kOsc_', '').lower()} oscillator: played as its table")
        v[f"{w}_type"] = 0.0
        wt = o.get(f"WTOsc{i}") or {}
        q = pp(wt)
        v[f"{w}_position"] = clamp(q.get("kParamTablePos", 0.0) / 256.0, 0, 1)
        if "kParamInitialPhase" in q:
            v[f"{w}_phase"] = clamp(q["kParamInitialPhase"] / 100, 0, 1)
        if "kParamRandomPhase" in q:
            v[f"{w}_random"] = clamp(q["kParamRandomPhase"] / 100, 0, 1)
        self.set_warps(i, q)
        self.tables[w] = self.L.table(wt)
        n = table_frames(*self.tables[w][:2])
        if n > 1:  # Serum plays the frame the knob is in, not a blend: 0-256 cut into n equal steps
            f = min(int(q.get("kParamTablePos", 0.0) / 256.0 * n), n - 1)
            v[f"{w}_position"] = f / (n - 1)

    # Serum warp menu -> Prism warp, and where a source-driven warp takes its source from.
    # Names are as Serum 2's factory presets store them. "OSC" is the next oscillator round
    # (A->B, B->A, C->A, Prism's own default), "OSC2" the other one. Serum's PD from another
    # source moves this one's phase by it, which is Prism's FM (a phase modulation).
    WARP_MENUS = {"kBendPos": "BEND", "kBend": "BEND", "kBendPlus": "BEND", "kBendNeg": "BEND-",
                  "kBendPlusMinus": "BEND", "kBendPosNeg": "BEND", "kSync": "SYNC", "kSyncWin": "SYNC",
                  "kPWM": "PWM", "kAsymPos": "ASYM", "kASYMPos": "ASYM", "kAsymNeg": "ASYM-", "kASYMNeg": "ASYM-",
                  "kAsym": "ASYM", "kFlip": "FLIP", "kMirror": "MIRROR", "kQuantize": "QUANTIZE",
                  "kSelfPD": "SELF FM",
                  "kPD_OSC": "DEEP FM:OSC", "kFM_OSC": "FM:OSC", "kFMX_OSC": "FM:OSC", "kFMP_OSC": "FM:OSC",
                  "kPD_OSC2": "DEEP FM:OSC2", "kFM_OSC2": "FM:OSC2", "kFMX_OSC2": "FM:OSC2", "kFMP_OSC2": "FM:OSC2",
                  "kPD_SUB": "DEEP FM:SUB", "kFM_SUB": "FM:SUB", "kFMX_SUB": "FM:SUB", "kFMP_SUB": "FM:SUB",
                  "kPD_NOISE": "FM:NOISE", "kFM_NOISE": "FM:NOISE", "kFMX_NOISE": "FM:NOISE", "kFMP_NOISE": "FM:NOISE",
                  "kAM_OSC": "AM:OSC", "kAM_OSC2": "AM:OSC2", "kAM_SUB": "AM:SUB", "kAM_NOISE": "AM:NOISE",
                  "kRM_OSC": "RING:OSC", "kRM_OSC2": "RING:OSC2", "kRM_SUB": "RING:SUB", "kRM_NOISE": "RING:NOISE",
                  "kDistLinFold": "FOLD", "kDistSinFold": "FOLD", "kDistSineShaper": "FOLD",
                  "kDistSoft": "DRIVE", "kDistSoftClip": "DRIVE", "kDistSoftSat": "DRIVE", "kDistTube": "DRIVE",
                  "kDistTapeSat": "DRIVE", "kDistDiode1": "DRIVE", "kDistDiode2": "DRIVE", "kDistHardClip": "DRIVE",
                  "kDistStompBox": "DRIVE", "kDistZeroSquare": "DRIVE", "kDistAsym": "ASYM", "kDistRectify": "MIRROR",
                  "kFilterLPF": "LOW-PASS", "kFilterHPF": "HIGH-PASS", "kEvenOdd": "EVEN/ODD",
                  # from a filter's output (Prism's runs a block behind: the oscillators come first)
                  "kFM_FILT1": "FM:F1", "kFM_FILT2": "FM:F2", "kFMX_FILT1": "FM:F1", "kFMX_FILT2": "FM:F2", "kFMP_FILT1": "FM:F1", "kFMP_FILT2": "FM:F2", "kPD_FILT1": "FM:F1", "kPD_FILT2": "FM:F2", "kAM_FILT1": "AM:F1", "kAM_FILT2": "AM:F2", "kRM_FILT1": "RING:F1", "kRM_FILT2": "RING:F2"}
    WARP_SOURCES = {"OSC": ((1, 0, 0)), "OSC2": ((2, 2, 1)), "SUB": 3, "NOISE": 4, "F1": 5, "F2": 6}

    def warp(self, i, menu, amt, slot):
        """Prism's WARP MODE and amount for a Serum warp."""
        amt = amt or 0.0   # a warp left at nothing still sets what routes to it move
        if menu is None:   # Serum 2's warp menus start at OFF (its init patch shows it): an amount alone does nothing
            return (1 if slot == 0 else 0), 0.0
        name = self.WARP_MENUS.get(menu)
        if name is None:  # one Prism hasn't (from a filter, even/odd, ...): leave it out, not bend
            self.note(f"osc {'ABC'[i]}: warp {str(menu).replace('k', '', 1)} left out")
            return (1 if slot == 0 else 0), 0.0
        sign = -1.0 if name.endswith("-") else 1.0
        name = name.rstrip("-")
        if ":" in name:
            name, src = name.split(":")
            s = self.WARP_SOURCES[src]
            # one WARP SOURCE serves both warps: the one doing more gets it (a second left at nothing
            # used to take it: dx bright keys' B, bent by the sub, was left listening to A)
            held = getattr(self, "_warp_src_amt", {})
            if abs(amt) >= held.get(i, 0.0):
                self.values[f"{OSCS[i]}_warp_src"] = float(s[i] if isinstance(s, tuple) else s)
                held[i] = abs(amt)
                self._warp_src_amt = held
            if name == "DEEP FM":
                # Serum's phase distortion from another source deepens as the cube of its knob: about
                # 2.5 cycles of swing at 0.81 (t377, from the sub) and a quarter cycle at 0.36 (dual)
                amt = PD_DEPTH * amt ** 3
            if src == "NOISE":
                # Serum's noise warps nudge the phase gently (its factory plucks use 30-70% on
                # clean tones) with hiss ~60 dB under the tone; Prism's FM from white noise gets
                # there at a hundredth of the amount
                amt *= NOISE_WARP
        return WARPS.index(name), clamp(sign * amt, -1, 1)

    def warp_scale(self, i, second: bool) -> float:
        """How much of a route a warp takes, for the kind it is: Serum's self phase distortion
        and its phase distortion from noise move far less than Prism's self FM and FM from noise
        (fitted on the factory plucks and pads that sweep them with an envelope)."""
        w = OSCS[i]
        mode = int(self.values.get(f"{w}_warp2_mode" if second else f"{w}_warp_mode", 0))
        if WARPS[mode] == "SELF FM":
            return SELF_PD
        if WARPS[mode] == "FM" and self.values.get(f"{w}_warp_src") == 4.0:
            return NOISE_ROUTE
        return 1.0

    def zone(self, src, root, lo=0, hi=127, vlo=0.0, vhi=1.0, rel=""):
        # velocity layers meet halfway between their MIDI steps: a velocity of 0.8 (101.6) is
        # layer 102's, as Serum plays it, not a gap between 101 and 102
        return {"src": src, "root": int(root), "lo": int(lo), "hi": int(hi), "vlo": float(vlo), "vhi": float(vhi), "rel": rel}

    def set_sample(self, i, o, p, mode: str = "Sample"):
        """SAMPLE, or Prism's GRANULAR or SPECTRAL for Serum's: the same sample, with its controls
        read by the names Serum 2's factory presets store them under."""
        v, w = self.values, OSCS[i]
        s = o.get(f"{mode}Osc{i}") or o.get(f"SampleOsc{i}") or {}
        rel = s.get("samplePathRelative") or s.get("relativePathToSample")
        found = self.L.find(rel)
        if not found:
            v[f"{w}_level"] = 0.0
            self.note(f"osc {'ABC'[i]}'s sample '{Path(str(rel or '?')).name}' not found: give --serum your Serum folder")
            return
        # Serum's spectral oscillator keeps the sample's sound (a chord stays a chord, t312) and plays
        # it at any pitch and speed: Prism's grains do that (its SPECTRAL, the sample's spectrum at
        # the harmonics of one note, doesn't), long and dense, about 7 dB up (t312-t314)
        v[f"{w}_type"] = {"Sample": 1.0, "Granular": 2.0, "Spectral": 2.0}[mode]
        # measured (t128, t129): without a baseNote Serum takes a sample's root as middle C (60),
        # whatever pitch it sounds at; with one, that note
        self.samples[w] = [self.zone(found, int(s.get("baseNote", 60)), rel=str(rel))]
        self.set_loop(w, p, pp(s))
        q = pp(s)
        if mode == "Sample":
            self.set_warps(i, q)   # FM, AM, ring, the distortions and filters work on a sample too
            return
        # where in the sample: Serum's manual POSITION, else where its playhead starts (it then
        # scans on at SCAN RATE, which Prism's grains and frames don't: they hold their place)
        pos = p.get("kParamPosition", p.get("kParamStart"))
        if pos is not None:
            v[f"{w}_position"] = clamp(pos / 100, 0, 1)
        # SCAN RATE in percent of real time (Serum keeps 0 when it's stopped, so it starts at 100);
        # MANUAL POSITION holds the place instead
        manual = p.get("kParamManualPositionMode", 0.0) >= 0.5
        v[f"{w}_scan"] = 0.0 if manual else clamp(p.get("kParamScanRate", 100.0) / 100, -2, 2)
        if mode == "Granular":
            # GRAIN LENGTH in seconds (beats when LENGTH MODE is BPM: at 120, half a second each);
            # DENSITY in grains a second; RANDOM OFFSET the spray, in percent
            ln = q.get("kParamGrainLength")
            if ln is not None:
                ln *= 0.5 if q.get("kParamLengthMode") == "kLengthBPM" else 1.0
                v[f"{w}_warp"] = clamp(2 * norm_log(max(ln * 1000, 10), 10, 500) - 1, -1, 1)
            dens = q.get("kParamDensity")
            if dens is not None:
                v[f"{w}_warp2"] = clamp(2 * norm_log(max(dens, 2), 2, 200) - 1, -1, 1)
            if "kParamRandomOffset" in q:
                v[f"{w}_blend"] = clamp(q["kParamRandomOffset"] / 100, 0, 1)
            if "kParamRandomPan" in q:
                v[f"{w}_width"] = clamp(q["kParamRandomPan"] / 100, 0, 1)
            v[f"{w}_warp_mode"] = v[f"{w}_warp2_mode"] = 0.0
            # Serum's grains come out louder the longer they are (up to tens of seconds, where
            # Prism's stop at half of one) and no louder the denser (Prism's are), and its random
            # length, offset, direction and pan cost 11 dB at sitar in the mist's settings
            # (t405: Shankar at length 2.36 / 25 / 100 s, density 13.6 / 50, randoms on and off)
            if ln is not None:
                # (t406, one at a time: direction costs most, pan least)
                rnd = sum(GR_RANDOM_W[k] * clamp(q.get(k, 0.0), 0, 100) for k in GR_RANDOM_W)
                db = (GR_BASE_DB + 8.5 * math.log10(clamp(ln, 0.5, 40) / 2.36)
                      - 10 * math.log10(clamp(dens or 13.6, 1, 800) / 13.6) - min(rnd, 2 * GR_RANDOM_DB))
                g = 10 ** (db / 20)
                v[f"{w}_level"] = clamp(v.get(f"{w}_level", 0.0) * g, 0, 1)
                self.level_gain[f"{w.upper()} LEVEL"] = self.level_gain.get(f"{w.upper()} LEVEL", 1.0) * g
        else:
            v[f"{w}_warp"], v[f"{w}_warp2"] = 0.4, 0.8     # grains about 150 ms, 125 a second
            v[f"{w}_blend"] = v[f"{w}_width"] = 0.0
            v[f"{w}_warp_mode"] = v[f"{w}_warp2_mode"] = 0.0
            # its volume barely matters past a quarter: the flute at 0.75 and a pluck at 0.25 both
            # came out 5 dB over the sample played plainly at full (t313, t314, t398), so Prism's
            # grains at four times it (held to full, 5 dB short), and routes to it likewise
            v[f"{w}_level"] = clamp(v.get(f"{w}_level", 0.0) * SPECTRAL_GAIN, 0, 1)
            self.level_gain[f"{w.upper()} LEVEL"] = SPECTRAL_GAIN
            v[f"{w}_phase"] = 1.0   # whole from the first sample, as Serum's is (t396: no fade-in on a pluck)
            if q.get("kParamWarpMenu") or q.get("kParamWarpMenu2"):
                self.note(f"osc {'ABC'[i]}: the spectral warps left out")

    def set_loop(self, w, p, q):
        v = self.values
        ls, le = p.get("kParamLoopStart"), p.get("kParamLoopEnd")
        if ls is not None or le is not None:
            # a plain sample with loop points but no loop mode plays once (Droplet Vibes' drip ran
            # 8 dB over Serum's at 0.7 s, looped: t399); grains keep them as where they range
            if v.get(f"{w}_type") != 1.0 or p.get("kParamLoopMode") is not None:
                v[f"{w}_loop"] = 1.0
            v[f"{w}_loop_start"] = clamp((ls or 0.0) / 100, 0, 1)
            v[f"{w}_loop_end"] = clamp((le if le is not None else 100.0) / 100, 0, 1)
        # the loop's direction: left alone it is ONE-SHOT (the loop points then as above); FWD/REV
        # LOOP is Prism's BOUNCE, FORWARD (and TAILED, its tail aside) a plain loop
        mode = p.get("kParamLoopMode")
        if mode in ("kForward", "kTailed", "kPingPong"):
            v[f"{w}_loop"] = 2.0 if mode == "kPingPong" else 1.0
            v.setdefault(f"{w}_loop_start", 0.0)
            v.setdefault(f"{w}_loop_end", 1.0)
        elif mode == "kReverse":
            self.note(f"osc {w.upper()}: its sample plays backwards in Serum; forwards here")
        if "kParamRandomStart" in p:
            v[f"{w}_smp_random"] = clamp(p["kParamRandomStart"] / 100, 0, 1)
        if "kParamStart" in q or "kParamStart" in p:
            v[f"{w}_start"] = clamp(q.get("kParamStart", p.get("kParamStart", 0.0)) / 100, 0, 1)

    def set_warps(self, i, q):
        """An oscillator's two warps (WARP and WARP 2, with what drives them) from its Serum controls."""
        v, w = self.values, OSCS[i]
        for slot, (amt_k, menu_k) in enumerate((("kParamWarp", "kParamWarpMenu"), ("kParamWarp2", "kParamWarpMenu2"))):
            mode, amt = self.warp(i, q.get(menu_k), q.get(amt_k, 0.0), slot)
            v[f"{w}_warp" if slot == 0 else f"{w}_warp2"] = amt
            v[f"{w}_warp_mode" if slot == 0 else f"{w}_warp2_mode"] = float(mode)

    def set_multisample(self, i, o, p):
        v, w = self.values, OSCS[i]
        ms = o.get(f"MultiSampleOsc{i}") or {}
        self.set_warps(i, pp(ms))
        regions = sfz_regions(str(ms.get("embedded_sfz") or ""))
        zones, missing = [], set()
        for r in regions:
            rel = r.get("sample", "")
            found = self.L.find(rel)
            if not found:
                missing.add(Path(rel).parent.name or rel)
                continue
            key = r.get("key")
            lo = sfz_note(r.get("lokey", key or "0"))
            hi = sfz_note(r.get("hikey", key or "127"))
            root = sfz_note(r.get("pitch_keycenter", key or "60"))  # SFZ default keycenter is 60
            zones.append(self.zone(found, root, lo, hi, (int(r.get("lovel", 1)) - 0.5) / 127, (int(r.get("hivel", 127)) + 0.5) / 127, rel))
        if not zones:
            v[f"{w}_level"] = 0.0
            self.note(f"osc {'ABC'[i]}'s multisample ({', '.join(sorted(missing)) or 'no regions'}) not found: "
                      "give --serum your Serum folder")
            return
        if len(zones) > 128:
            self.note(f"osc {'ABC'[i]}: {len(zones)} zones, the first 128 kept")
            zones = zones[:128]
        if missing:
            self.note(f"osc {'ABC'[i]}: some of its multisample not found ({', '.join(sorted(missing))})")
        v[f"{w}_type"] = 1.0
        v[f"{w}_loop"] = 0.0
        self.samples[w] = zones
        # the SFZ's own volume (dB, its group's or a region's), taken as the oscillator's: the
        # loudness of its regions together, as the level and every route to it
        vols = []
        for r in regions:
            try:
                vols.append(float(r.get("volume", 0.0)))
            except ValueError:
                pass
        g = 10 ** ((sum(vols) / len(vols)) / 20) if vols else 1.0
        # Serum plays a multisample as if its loudest region peaked at full (t400: the baby grand,
        # recorded 12-22 dB down, comes out that much up); its SFZ volume rides on LEVEL
        pk = 0.0
        for z in zones:
            try:
                pk = max(pk, sounds.load(z["src"]).peak)
            except ValueError:
                pass
        if pk > 1e-6:
            self.sample_scale[w] = 1.0 / pk
        self.boost[w] = 10 ** (MS_GAIN_DB / 20)
        v[f"{w}_level"] = clamp(v.get(f"{w}_level", 0.0) * g, 0, 1)
        self.level_gain[f"{w.upper()} LEVEL"] = self.level_gain.get(f"{w.upper()} LEVEL", 1.0) * g
        # the multisample's own amp envelope: its release (the SFZ's ampeg_release, or the panel's
        # when it overrides) cuts the sample off however long the amp envelope's release is
        mq = pp(ms)
        rel = mq.get("kParamEnvRelease") if (mq.get("kParamEnvOverride", 0.0) >= 0.5 or "kParamEnvRelease" in mq) else None
        if rel is None and regions and "ampeg_release" in regions[0]:
            try:
                rel = float(regions[0]["ampeg_release"])
            except ValueError:
                rel = None
        if rel is not None:
            self.sample_release[w] = max(0.0, float(rel))
        self.set_loop(w, p, pp(ms))

    def set_noise_sub(self):
        v = self.values
        o, p, on = self.osc(3)
        n = o.get("NoiseOsc3") or {}
        q = pp(n)
        # its colour, kept even when it's silent (a warp may still read it): Serum's PINK and BROWN
        # noises as white darkened, and its COLOR knob (half way: as is) on top
        base = {"pink": -0.6, "brown": -0.85}.get(str(q.get("kParamNoiseType", "")).lower(), 0.0)
        v["noise_color"] = clamp(base + 2 * (q.get("kParamColor", 0.5) - 0.5), -1, 1)
        routed = any(m.get("destModuleTypeString") == "Oscillator" and m.get("destModuleID") == 3 and
                     m.get("destModuleParamName") == "kParamVolume" and pp(m) for k, m in self.doc.items()
                     if k.startswith("ModSlot") and isinstance(m, dict))
        if on and (p["kParamVolume"] > 0 or (routed and NOISE_ROUTED)):   # even at no level: a route may bring it up (atmospheric boom's, with its tom sample)
            v["noise_level"] = clamp(p["kParamVolume"], 0, 1)
            v["noise_route"] = self.route_of(3)
            if "kParamInitialPhase" in q:
                v["noise_phase"] = clamp(q["kParamInitialPhase"] / 100, 0, 1)
            if "kParamRandomPhase" in q:
                v["noise_random"] = clamp(q["kParamRandomPhase"] / 100, 0, 1)
            data, rel = n.get("embeddedNoiseData"), n.get("relativePathToNoiseSample")
            if isinstance(data, list) and data:   # one list per channel: the first is kept
                first = data[0] if isinstance(data[0], list) else data
                self.noise = ([float(x) for x in first], int(n.get("sampleRate", 44100)))
            elif rel:
                self.noise = self.L.find(rel)
                if self.noise is None:
                    self.note(f"noise '{Path(rel).stem}' not found: plain noise instead")
            if self.noise is not None:
                v["noise_type"] = 1.0
                v["noise_pitch"] = 1.0 if q.get("kParamPitchTrack", q.get("kParamKeytrack", 0)) >= 0.5 else 0.0
            else:
                v["noise_type"] = 0.0
                v["noise_level"] *= 0.5
        else:
            v["noise_level"] = 0.0
        o, p, on = self.osc(4)
        if on:   # even at no level: a route may bring it up
            v["sub_level"] = clamp(p["kParamVolume"], 0, 1) * SUB_GAIN
            # Serum's sub counts from the note alone (renders bear it out: osc A's octave and, t316,
            # its semitone leave it be): Prism's FOLLOW at KEY
            v["sub_follow"] = 1.0
            v["sub_octave"] = clamp(round(p["kParamOctave"]) + 2, 0, 4)
            past = round(p["kParamOctave"]) + 2 - v["sub_octave"]
            if past:   # Serum's runs -4 to +4, Prism's -2 to +2: a steady push on SUB PITCH the rest
                self.pitch_push["sub"] = 12.0 * past   # (atmospheric boom's at -3: an octave high)
            v["sub_route"] = self.route_of(4)
        else:
            v["sub_level"] = 0.0

    # -- filters, envelopes, LFOs, macros, voice -------------------------------------------------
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
        here, slope = lo, 0.0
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

    # -- effects ------------------------------------------------------------------------------
    def set_fx(self):
        v, d = self.values, self.doc
        found = []   # (rack, index, kind, controls)
        for r in range(3):
            for idx, f in enumerate((d.get(f"FXRack{r}") or {}).get("FX", [])):
                kind = next((x for x in f if x.startswith("FX")), "?")
                found.append((r, idx, kind, f.get(kind) or {}))
        # effects a route moves: kept even when dry now, as a route may open them up
        # an effect left dry still sounds when a route moves its wet; not when that route's source is
        # a macro sitting at nothing (and nothing moves the macro) or its amount is nothing
        slots = [m for k, m in d.items() if k.startswith("ModSlot") and isinstance(m, dict)]
        fed = {int(m.get("destModuleID", -1)) for m in slots if m.get("destModuleTypeString") == "Macro"}

        def live(m):
            src = (m.get("source") or [0])[0]
            if not pp(m).get("kParamAmount"):
                return False
            if src in SRC_MACRO and (src - SRC_MACRO.start) not in fed:
                return pp(d.get(f"Macro{src - SRC_MACRO.start}")).get("kParamValue", 0.0) > 0.0
            return True
        moved = {fx_address(m) for m in slots if str(m.get("destModuleTypeString", "")).startswith("FX")
                 and m.get("destModuleParamName") in ("kParamWet", "kParamDimEWet") and live(m)}
        # and one a macro at nothing would open: silent as it stands, but the macro is the preset's own
        # control, so it stays (dry, its route intact) while there are slots to spare
        waiting = {fx_address(m) for m in slots if str(m.get("destModuleTypeString", "")).startswith("FX")
                   and m.get("destModuleParamName") in ("kParamWet", "kParamDimEWet") and pp(m).get("kParamAmount")} - moved
        spare = set()
        kept = []
        band_left = []   # after a band splitter: how many modules each band (low, mid, high) still takes
        for r, idx, kind, body in found:
            q = pp(body)
            place = PLACES.index("BUS 1") + r - 1 if r > 0 else 0
            if r == 0 and band_left:
                while band_left and band_left[0][1] == 0:
                    band_left.pop(0)
                if band_left:
                    place = PLACES.index(band_left[0][0])
                    band_left[0][1] -= 1
            if kind in ("FXSplit", "FXSplitMS") and r == 0:
                # measured (t144-t149): the next ModuleCount1 effects take band 1 (below Freq, ~24 dB
                # an octave; or the mid), the ModuleCount2 after them band 2 (above; or the side), then
                # the bands sum again; both counts 0 left alone. Prism's band split is three-way: the
                # top crossover goes out of the way and its MID band is Serum's upper one
                if kind == "FXSplit":
                    v["split_low"] = clamp(q.get("kParamFreq", 200.0), 40, 2000)
                    v["split_high"] = 16000.0
                    v["split_slope"] = 1.0   # measured: ~24 dB an octave
                bands = ("LOW", "MID") if kind == "FXSplit" else ("M", "S")
                band_left = [[b, int(q.get(f"kParamModuleCount{k}", 0))] for k, b in ((1, bands[0]), (2, bands[1]))]
                continue
            if kind == "FXSplit3":
                if r == 0:
                    v["split_low"] = clamp(q.get("kParamFreq", 200.0), 40, 2000)
                    v["split_high"] = clamp(q.get("kParamFreq2", 3000.0), 500, 16000)
                    v["split_slope"] = 1.0   # taken as the 2-band splitter's
                    band_left = [[b, int(q.get(f"kParamModuleCount{k}", 0))] for k, b in ((1, "LOW"), (2, "MID"), (3, "HIGH"))]
                else:
                    self.note(f"FX bus {r}'s band splitter left out")
                continue
            if kind == "FXHyperD" and "kParamDimEWet" in q:   # hyper and dimension: either one wet sounds
                q = {**q, "kParamWet": max(q.get("kParamWet", 0.0), q["kParamDimEWet"])}
            if q.get("kParamWet", 1.0) == 0.0 and kind not in ("FXEQ", "FXUtils") and (r, idx) not in moved:
                if (r, idx) not in waiting:
                    continue   # dry: as good as off
                spare.add((r, idx))
            if q.get("kParamEnable", 1.0) < 0.5:
                continue   # switched off: Serum passes the sound by (t411, any kind)
            if kind == "FXConv" and not body.get("relativePathToIR"):
                continue   # no impulse loaded: Serum passes the sound through untouched (t302)
            notes = []
            name, knobs, where = fx_knobs(kind, q, notes)
            for n_ in notes:
                self.note(n_)
            if not name:
                continue
            kept.append((r, idx, name, knobs, where, q, body, place))
        for i in range(5, 8):   # the routing slots past the sources (the filters'): their sends count too
            q = pp(d.get(f"RoutingSlot{i}"))
            for b in (1, 2):
                lvl = clamp(q.get(f"kParamFXBus{b}Level", 0.0) / 100, 0, 1)
                self.bus_send[b - 1] = max(self.bus_send[b - 1], lvl)
                if lvl > 0 and i < 7:
                    self.src_send[(f"f{i - 4}", b)] = lvl
            if i < 7 and q.get("kParamRoutingDest") == "kRoutingDestNone":
                v[f"f{i - 4}_out"] = 0.0   # a filter routed to NONE is heard only through its sends
        # Serum's buses come back into the main rack, ahead of its effects (fitted: daydream's bus
        # delay reads closer through its main reverb than beside it); Prism's default is beside
        v["bus_return"] = 1.0
        # each source and filter sends the buses itself (Prism's A > BUS 1 and the rest): a send is
        # the cube of its level (t394, t395: 32% sends 30 dB under, 60% 13.3, 100% all of it), by
        # the root of the bus's volume against where that is left (0.7; half of it is 3.1 dB down).
        # A source's send is taken before the filters, a filter's is what comes out of it (t395: a
        # low-passed saw's echo comes back bright). A source or filter routed to NONE goes nowhere else
        v["main_send"] = 1.0
        for b in (1, 2):
            vol = clamp(pp(d.get("Global0")).get(f"kParamFXBus{b}Vol", 0.7), 0, 1)
            v[f"bus{b}_send"] = 0.0
            for (name, bb), lvl in self.src_send.items():
                if bb == b:
                    v[f"{name}_bus{b}"] = round(clamp(lvl ** BUS_SEND_POWER * math.sqrt(vol / 0.7), 0, 1), 4)
            if any(r == b for r, *_ in kept) and self.bus_send[b - 1] == 0:
                self.note(f"FX bus {b}: nothing sends to it, so its effects stay quiet (as in Serum)")
        for k in [k for k in reversed(kept) if (k[0], k[1]) in spare]:   # those only a macro would open go first
            if len(kept) <= FX_SLOTS:
                break
            kept.remove(k)
        if len(kept) > FX_SLOTS:   # too many: a bus nothing sends to is silent in Serum too, so its effects go first
            silent = [k for k in kept if k[0] in (1, 2) and self.bus_send[k[0] - 1] == 0]
            for k in silent[:len(kept) - FX_SLOTS]:
                kept.remove(k)
        if len(kept) > FX_SLOTS:
            self.note(f"{len(kept) - FX_SLOTS} effects past Prism's {FX_SLOTS} left out: "
                      + ", ".join(k[2].lower() for k in kept[FX_SLOTS:]))
            kept = kept[:FX_SLOTS]
        for s in range(FX_SLOTS):
            v[f"fx{s + 1}_type"] = 0.0
            v[f"fx{s + 1}_place"] = 0.0
        for s, (r, idx, name, knobs, where, q, body, place) in enumerate(kept):
            n = f"fx{s + 1}"
            v[f"{n}_type"] = float(FX_TYPES.index(name))
            v[f"{n}_place"] = float(place)
            wet = q.get("kParamWet")
            if name == "UTILITY" and wet is not None and set(q) <= {"kParamWet", "kParamWidth"}:
                # width alone is linear in the side: a part-wet utility is a whole-wet one at the
                # width in between, which keeps more of a wide one (Serum's runs past Prism's 200%)
                w = clamp(wet / 100, 0, 1)
                knobs = list(knobs)
                knobs[1] = clamp(((1 - w) + w * q.get("kParamWidth", 100.0) / 100) / 2, 0, 1)
                wet = 100.0
            if name in ("COMP", "MULTIBAND", "EQ", "DISTORTION", "FILTER", "UTILITY"):
                v[f"{n}_mix"] = clamp((wet if wet is not None else 100.0) / 100, 0, 1)
            else:
                w = clamp(wet / 100, 0, 1) if wet is not None else FX_MIX_DEFAULT.get(name, 0.3)
                wdb = reverb_wet_db(q.get("kParamType", "kPlate"), reverb_rt(q.get("kParamType", "kPlate"), q)) \
                    if name in ("REVERB", "HALL") else 0.0
                # part wet Serum's reverb gains less on Prism's (t369 at 30%: about 0.4 of the dB)
                hall = name == "HALL" or (name == "REVERB" and q.get("kParamType") in HALL_MIXED)
                v[f"{n}_mix"] = delay_mix(w) if name == "DELAY" else hall_mix(w, wdb) if hall else space_mix(w, wdb * w ** 0.75)
                # where its wet rests with the macros as they are set (a route from a macro nothing
                # moves): these three's MIX bends against WET, so a route to it takes the chord
                # from the wet as written to there (or over the route's whole swing, from another)
                w_rest, w_far = w, w
                for m in slots:
                    if fx_address(m) == (r, idx) and m.get("destModuleParamName") == "kParamWet" and live(m):
                        src, amt = (m.get("source") or [0])[0], pp(m).get("kParamAmount", 0.0) / 100
                        w_far += amt
                        if src in SRC_MACRO and (src - SRC_MACRO.start) not in fed:
                            w_rest += amt * pp(d.get(f"Macro{src - SRC_MACRO.start}")).get("kParamValue", 0.0) / 100
                w_rest, w_far = clamp(w_rest, 0, 1), clamp(w_far, 0, 1)
                bend = delay_mix if name == "DELAY" else (lambda x: flanger_mix(x)[0]) if name in ("FLANGER", "PHASER") else \
                    (lambda x: chorus_mix(x)[0]) if name == "CHORUS" else (lambda x: hall_mix(x, wdb)) if hall else None
                if bend:
                    to = w_rest if abs(w_rest - w) > 1e-3 else w_far
                    if abs(to - w) > 1e-3:
                        self.wet_chord[(r, idx)] = (bend(to) - bend(w)) / (to - w)
                flange = flanger_mix(w) if name in ("FLANGER", "PHASER") else chorus_mix(w) if name == "CHORUS" else None   # the phaser taken as alike (its levels all wet agree)
                if flange:
                    v[f"{n}_mix"] = flange[0]
                wet_out = flange[1] if flange else hall_out(w_rest, wdb) if hall else wdb if w >= 1 else 0.0   # the slot's LEVEL carries it
            for j, x in enumerate(knobs):
                v[f"{n}_{'abcdefgh'[j]}"] = round(clamp(float(x), 0, 1), 4)
            # every Serum effect's output LEVEL (0-1, half way as is: taken as +-24 dB) is the slot's
            # LEVEL; the utility's high- and low-pass are the slot's LO and HI CUT
            v[f"{n}_out"] = round(clamp(fx_level_db(q.get("kParamLevelOut", 0.5)) + (0.0 if name in (
                "COMP", "MULTIBAND", "EQ", "DISTORTION", "FILTER", "UTILITY") else wet_out) + comb_gain_db(kind, q), -24, 24), 2)
            v[f"{n}_lo"] = clamp(q.get("kParamHPF", 20.0), 20, 20000) if name == "UTILITY" else 20.0
            v[f"{n}_hi"] = clamp(q.get("kParamLPF", 20000.0), 20, 20000) if name == "UTILITY" else 20000.0
            v[f"{n}_wlo"], v[f"{n}_whi"] = 20.0, 20000.0
            if name == "MULTIBAND":
                # where its bands join: Prism's multiband takes the slot's WET LO and HI CUT as its
                # joins (Serum's top one left alone is Prism's 2.5 kHz: t321, the top band up 18 dB)
                if "kParamXoverLow" in q:
                    v[f"{n}_wlo"] = clamp(q["kParamXoverLow"], 21, 8000)
                if "kParamXoverHi" in q:
                    v[f"{n}_whi"] = clamp(q["kParamXoverHi"], 40, 19800)
            if name == "REVERB" and q.get("kParamType", "kPlate") == "kPlate":
                # the plate's low cut is steep (t252: Freq 56.6 takes 25 dB off below 250 Hz): the
                # slot's wet low cut (24 dB an octave), not the reverb's own gentle one
                v[f"{n}_wlo"] = clamp(20.0 * 2700 ** (clamp(q.get("kParamFreq", 10.0), 0, 100) / 100), 20, 20000)
                v[f"{n}_f"] = 0.0
            if name == "DELAY":
                # the echoes go round through one band-pass about Freq (t390, harmonic by harmonic):
                # 6 dB an octave either side, every repeat again, and 1.6 x BW octaves wide between
                # its half-power points. Prism's delay takes the slot's wet cuts as that band: its
                # low and high corners are Freq x Q and Freq / Q. Left alone it is open
                if "kParamFreq" in q or "kParamBW" in q:
                    f0 = q.get("kParamFreq", 1000.0)
                    qq = 1 / (2 * math.sinh(math.log(2) / 2 * DELAY_BW * max(q.get("kParamBW", 2.0), 0.05)))
                    v[f"{n}_wlo"], v[f"{n}_whi"] = clamp(f0 * qq, 20, 20000), clamp(f0 / qq, 20, 20000)
                if 0 < w_rest < 1:
                    # Serum turns the dry down as the wet comes up (equal power; t390: 3.4 dB at
                    # 53%), where Prism holds it whole to half way: the slot comes down by that
                    # (as the wet rests, with its macros where they are set)
                    m = delay_mix(w_rest)
                    held = 1.0 if m <= 0.5 else max(2 * (1 - m), 1e-3)
                    v[f"{n}_out"] = round(clamp(v[f"{n}_out"] + 20 * math.log10(max(math.cos(w_rest * math.pi / 2), 1e-3) / held), -24, 24), 2)
                if q.get("kParamMode", 0.0) >= 2:
                    self.wet_chord[(r, idx)] = 0.0   # (and no route opens what gives no echo)
                    # tap -> delay gives no echo at all, only the dry turned down as the wet comes
                    # up (t390, t391: silent all wet, and with its times set or left alone)
                    if 0 < w < 1 and v[f"{n}_mix"] > 0.5:
                        v[f"{n}_out"] = round(clamp(v[f"{n}_out"] + 20 * math.log10(2 * (1 - v[f"{n}_mix"])), -24, 24), 2)
                    elif w >= 1:
                        v[f"{n}_out"] = -24.0
                    v[f"{n}_mix"] = 0.0
            if name == "CONVOLVE":
                ir = self.L.find(body.get("relativePathToIR"))
                if ir:
                    self.irs[s + 1] = ir
                    size = q.get("kParamSize", 100.0)
                    decay, pre = q.get("kParamDecay"), q.get("kParamPredelay", 0.0)
                    tone, damp = q.get("kParamTone", 0.0), q.get("kParamDamping", 50.0)
                    shaped = shape_ir(ir, size, decay=decay, predelay=pre, tone=tone, damping=damp)
                    if shaped:
                        rate, chans, db = shaped
                        if abs(size - 100) > 0.5 or (decay is not None and decay < 50) or pre > 0 or abs(tone) > 0.5 or damp > 50.5:
                            # SIZE, DECAY, PREDELAY, TONE and DAMPING are written into the impulse; LENGTH left whole
                            self.irs[s + 1] = (f"{ir.stem} size {round(size)}" + (f" decay {round(decay)}" if decay is not None and decay < 50 else "")
                                               + (f" pre {round(pre * 1000)}" if pre > 0 else "") + (f" tone {round(tone)}" if abs(tone) > 0.5 else "")
                                               + (f" damp {round(damp)}" if damp > 50.5 else "") + ".wav", rate, chans)
                            v[f"{n}_a"] = 1.0
                        # as loud as Serum's, which evens nothing out, with its input trim (dB)
                        db += q.get("kParamIpTrim", 0.0)
                        if decay is not None:
                            # (with a DECAY set the level law overshoots badly: sublime spark's impulse
                            # comes out 20 dB hot. Unmeasured: these keep Prism's evened level)
                            db = q.get("kParamIpTrim", 0.0) if wet is None or wet >= 100 else 0.0
                        w = clamp(wet / 100, 0, 1) if wet is not None else FX_MIX_DEFAULT.get(name, 0.3)
                        if w >= 1:   # all wet and stretched past SIZE 100 it comes out louder (t406, cathedral at 199: 18 dB; maze at 100 not)
                            v[f"{n}_out"] = round(clamp(fx_level_db(q.get("kParamLevelOut", 0.5)) + db + (CONV_FULL_DB * clamp((size - 100) / 99, 0, 1) if decay is None else 0.0), -24, 24), 2)
                        else:
                            # MIX sets wet against dry but never lifts the wet over what went in, and
                            # Serum's often is, far over (spiralling's 13 dB): LEVEL brings the pair up
                            # to where Serum has them, so what follows (a compressor) is driven as hard
                            m = space_mix(w, db)
                            v[f"{n}_mix"] = m
                            dry = math.cos(w * math.pi / 2)
                            held = 1.0 if m <= 0.5 else max(2 * (1 - m), 1e-4)
                            v[f"{n}_out"] = round(clamp(fx_level_db(q.get("kParamLevelOut", 0.5)) +
                                                        20 * math.log10(max(dry, 1e-4) / held), -24, 24), 2)
                else:
                    self.note(f"impulse '{Path(str(body.get('relativePathToIR') or '?')).stem}' not found: a reverb instead")
            self.fx_at[(r, idx)] = (s, where)

    # -- modulation ------------------------------------------------------------------------------
    def src_name(self, src: int, which: int) -> str | None:
        if src in SRC_ENV:  # measured: 2 follows the amp envelope (Env0), 3 Env1 and so on
            return f"ENV {src - 1}"
        if src in SRC_LFO:
            return f"LFO {src - 5}"
        if src in SRC_MACRO:
            return f"MACRO {src - 24}"
        if src == SRC_VEL:
            return "VELOCITY"
        if src == SRC_NOTE:
            return "KEY"
        if src == SRC_MODWHEEL:
            return "MOD WHEEL"   # measured: source 1 is the wheel; Prism's MOD WHEEL sits where Serum's does
        if src in SRC_RANDOM:
            return SRC_RANDOM[src]
        if src == SRC_BEND:
            return "PITCH BEND"
        if src in SRC_ALT:
            return "ALTERNATE"
        return None

    BASE = {"CUTOFF": ("cutoff", "log"), "RESO": ("reso", 1.0), "DRIVE": ("drive", 1.0), "MIX": ("mix", 1.0),
            "LEVEL": ("level", 1.0), "POSITION": ("position", 1.0), "WARP": ("warp", 2.0), "VAR": ("var", 1.0),
            "PAN": ("pan", 2.0), "FINE": ("fine", 200.0), "DETUNE": ("detune", 100.0)}

    def recentre(self, dname, amt):
        """A Serum NOTE route adds amt*note/127 to its control; Prism's KEY is 0 at
        note 60, so the control takes the part it gets at note 60 into itself."""
        part = amt * 60 / 127
        head, _sp, what = dname.partition(" ")
        if dname in ("SUB LEVEL", "NOISE LEVEL"):
            k, scale = ("sub_level", SUB_GAIN) if dname[0] == "S" else ("noise_level", 1.0)
        elif what in self.BASE and head in ("A", "B", "C", "F1", "F2"):
            k = f"{head.lower()}_" + self.BASE[what][0]
            scale = self.BASE[what][1]
        else:
            return
        if k not in self.values:
            return
        if scale == "log":
            self.values[k] = clamp(self.values[k] * 1000.0 ** part, 20, 20000)
        else:
            lo, hi = {"pan": (-1, 1), "warp": (-1, 1), "fine": (-100, 100), "detune": (0, 100)}.get(k.split("_")[-1], (0, 1))
            self.values[k] = clamp(self.values[k] + part * scale, lo, hi)

    def dest(self, s):
        """Prism's destination for a route and how to scale its amount, or None."""
        kind, i, name = s.get("destModuleTypeString"), s.get("destModuleID"), s.get("destModuleParamName")
        if kind == "Global":
            # VOICE AMP is the voice's level; MASTER TUNING a share of +-100 cents (its routes are
            # LFO wobbles of a few percent to two thirds), as Prism's PITCH spans 48 semitones
            table = {"kParamVoiceAmp": ("AMP", 1.0), "kParamMasterTuning": ("PITCH", 2 / 48)}
            return table.get(name) or self._no(f"to global {str(name)[6:].lower()}")
        if kind == "NoiseOsc":
            return ("NOISE COLOR", 1.0) if name == "kParamColor" else self._no("to the noise's " + str(name)[6:].lower())
        if kind in ("Oscillator", "SubOsc") and i in (0, 1, 2, 3, 4) and not self.source_on(i):
            return self._no("to an oscillator that's off")
        if kind in ("Oscillator", "SubOsc") and i in (3, 4):
            noise = i == 3
            table = {"kParamVolume": ("NOISE LEVEL" if noise else "SUB LEVEL", 1.0),
                     "kParamPan": ("NOISE PAN" if noise else "SUB PAN", 1.0)}
            if not noise:
                table.update({"kParamCoarsePit": ("SUB PITCH", 2.0), "kParamPitch": ("SUB PITCH", 0.5),
                              "kParamOctave": ("SUB PITCH", 2.0)})
            return table.get(name) or self._no(f"to the {'noise' if noise else 'sub'}'s " + str(name)[6:].lower())
        if kind == "Oscillator":
            if i not in (0, 1, 2):
                return self._no("to an oscillator Prism lacks")
            W = "ABC"[i]
            table = {"kParamVolume": (f"{W} LEVEL", 1.0), "kParamPan": (f"{W} PAN", 1.0),
                     "kParamFine": (f"{W} PITCH", 200 / 4800), "kParamDetune": (f"{W} DETUNE", 1.0),
                     "kParamOctave": (f"{W} PITCH", 2.0), "kParamSemi": (f"{W} PITCH", 0.5),
                     "kParamPitch": (f"{W} PITCH", 0.5), "kParamCoarsePit": (f"{W} PITCH", 2.0),
                     "kParamPosition": (f"{W} POSITION", 1.0), "kParamStart": (f"{W} START", 1.0),
                     "kParamUnisonStereo": (f"{W} WIDTH", 1.0), "kParamScanRate": (f"{W} SCAN", 1.0)}
            return table.get(name) or self._no(f"to oscillator {str(name)[6:].lower()}")
        if kind == "WTOsc" and i in (0, 1, 2):
            W = "ABC"[i]
            # Serum's warps run 0..1 and a route moves them by its share of that (measured);
            # Prism's run -1..1, so a route's share of that is half as much
            table = {"kParamTablePos": (f"{W} POSITION", 1.0), "kParamWarp": (f"{W} WARP", 0.5),
                     "kParamWarp2": (f"{W} WARP 2", 0.5), "kParamInitialPhase": (f"{W} PHASE", 1.0)}
            if name in ("kParamWarp", "kParamWarp2"):
                return (table[name][0], 0.5 * self.warp_scale(i, name == "kParamWarp2"))
            return table.get(name) or self._no(f"to {str(name)[6:].lower()}")
        if kind in ("SampleOsc", "MultiSampleOsc") and i in (0, 1, 2) and name in ("kParamStart", "kParamSampleStart"):
            return (f"{'ABC'[i]} START", 1.0)
        if kind in ("SampleOsc", "MultiSampleOsc") and i in (0, 1, 2) and name in ("kParamWarp", "kParamWarp2"):
            return (f"{'ABC'[i]} WARP{' 2' if name.endswith('2') else ''}", 0.5)
        if kind in ("GranularOsc", "SpectralOsc") and i in (0, 1, 2):
            # grain length and density are Prism's granular WARP and WARP 2; spectral warps are warps
            W = "ABC"[i]
            table = {"kParamGrainLength": f"{W} WARP", "kParamDensity": f"{W} WARP 2"} if kind == "GranularOsc" else \
                {"kParamWarp": f"{W} WARP", "kParamWarp2": f"{W} WARP 2"}
            return (table[name], 1.0) if name in table else self._no(f"to {kind[:-3].lower()} {str(name)[6:].lower()}")
        if kind == "RoutingSlot" and name == "kParamFilterBalance" and i in (0, 1, 2, 3, 4):
            return (f"{['A', 'B', 'C', 'NOISE', 'SUB'][i]} BALANCE", 1.0)
        if kind == "RoutingSlot" and name in ("kParamFXBus1Level", "kParamFXBus2Level"):
            # a source's send: Prism has one send to each bus, for everything, so a route moving one
            # source's send moves the whole sound's by that source's share of it (fitted: sublime
            # spark sends only its quiet top bell to a long convolution)
            return (f"BUS {name[11]} SEND", self.src_share(i))
        if kind == "VoiceFilter" and i in (0, 1):
            if self.values.get(f"f{i + 1}_type", 0) == 0:
                return self._no("to a filter that's off")
            if name == "kParamReso" and pp(self.doc.get(f"VoiceFilter{i}")).get("kParamType") == "PP12":
                return (f"F{i + 1} VAR", 0.5)   # the bell's RESO is its gain: Prism's VAR (set_filter)
            table = {"kParamFreq": ("CUTOFF", CUT_MOD), "kParamReso": ("RESO", 1.0), "kParamDrive": ("DRIVE", 1.0),
                     "kParamWet": ("MIX", 1.0), "kParamVar": ("VAR", 1.0), "kParamLevelOut": ("LEVEL", self.flevel_scale[i])}
            if name in table:
                return (f"F{i + 1} {table[name][0]}", table[name][1])
            return self._no(f"to filter {str(name)[6:].lower()}")
        if kind == "Env" and i in (0, 1, 2, 3) and name in ("kParamCurve1", "kParamCurve2", "kParamCurve3"):
            return (f"{'AMP' if i == 0 else f'ENV {i + 1}'} CURVE {'ADR'[int(name[-1]) - 1]}", 1.0)
        if kind == "Env" and i in (1, 2, 3):
            table = {"kParamAttack": "ATTACK", "kParamDecay": "DECAY", "kParamSustain": "SUSTAIN", "kParamRelease": "RELEASE"}
            if name in table:
                return (f"ENV {i + 1} {table[name]}", 1.0)
            return self._no("to an envelope's " + str(name)[6:].lower())
        if kind == "Env" and i == 0:
            table = {"kParamAttack": "ATTACK", "kParamDecay": "DECAY", "kParamSustain": "SUSTAIN", "kParamRelease": "RELEASE"}
            if name in table:
                return (f"AMP {table[name]}", 1.0)
            return self._no("to the amp envelope's " + str(name)[6:].lower())
        if kind == "LFO" and i is not None and 0 <= i < 10 and name in ("kParamRate", "kParamSmooth", "kParamPhase"):
            return (f"LFO {i + 1} {name[6:].upper()}", 1.0)
        if kind and kind.startswith("FX"):
            at = self.fx_at.get(fx_address(s))
            if at is None:
                return self._no("to effects left out")
            slot, where = at
            if name == "kParamWet" or name == "kParamDimEWet":   # the dimension's own wet is its mix
                # a flanger or phaser all wet is the dry and the copy alike: half Prism's MIX
                chord = self.wet_chord.get(fx_address(s))
                if chord is not None:
                    return (f"FX {slot + 1} MIX", chord) if chord else self._no("to a tap delay's wet, which gives no echo")
                return (f"FX {slot + 1} MIX", 0.5 if kind in ("FXFlanger", "FXPhaser") else 1.0)
            slot_own = {"kParamLevelOut": "LEVEL"}
            if kind == "FXUtils":
                slot_own.update({"kParamHPF": "LO CUT", "kParamLPF": "HI CUT"})
            if kind == "FXChorus":
                slot_own["kParamFilt"] = "WET HI"   # the chorus's own low-pass is the slot's wet band
            if kind == "FXDelay" and name == "kParamFreq":
                # the echoes' band moves whole: its low and high edges together (Serum's Freq spans
                # about 9 of the 10 octaves Prism's wet cuts do)
                return (f"FX {slot + 1} WET BAND", 0.88)
            if name in slot_own:
                return (f"FX {slot + 1} {slot_own[name]}", 1.0)
            knob = where.get(name)
            if knob is not None and 0 <= knob < 6:
                # the distortion's drive is 13 dB of Prism's 36 at full; the shift swings both ways
                # a delay's OFFSET stretches its time (x0.5-x2: two octaves of Prism's 11 on the knob)
                scale = {("FXDistortion", "kParamDrive"): 13 / 36, ("FXBode", "kParamShift"): 0.5,
                         ("FXDelay", "kParamOffsetL"): 2 / math.log2(2000), ("FXDelay", "kParamOffsetR"): 2 / math.log2(2000),
                         ("FXChorus", "kParamFilt"): 1.87}.get((kind, name), 1.0)
                return (f"FX {slot + 1} {'ABCDEF'[knob]}", scale)
            return self._no("to effect controls Prism can't move")
        return self._no(f"to {(kind or '?').lower()} {str(name)[6:].lower()}")

    def _no(self, why):
        self.drop(why)
        return None

    def stepped(self, s, sname, aname, dname, a, bip) -> bool:
        """A macro moving an oscillator's OCTAVE or SEMI moves it in whole steps (Serum's are
        switches): at the macro's setting that is a fixed shift, so the oscillator takes it and the
        route goes. True if the route was taken up so."""
        name = s.get("destModuleParamName")
        if s.get("destModuleTypeString") != "Oscillator" or name not in ("kParamOctave", "kParamSemi", "kParamCoarsePit"):
            return False
        if not sname.startswith("MACRO") or aname or not dname.endswith(" PITCH") or dname[0] not in "ABC":
            return False
        m = float(sname.split("@")[1]) if "@" in sname else self.values.get(f"macro{sname.split()[1]}", 0.0)
        semis = a * ((2 * m - 1) if bip else m) * 48            # a PITCH route spans 48 semitones
        step = 12 if name == "kParamOctave" else 1
        semis = round(semis / step) * step
        w = dname[0].lower()
        total = 12 * self.values.get(f"{w}_octave", 0.0) + self.values.get(f"{w}_semi", 0.0) + semis
        octave = clamp(round(total / 12), -4, 4)
        self.values[f"{w}_octave"], self.values[f"{w}_semi"] = float(octave), float(clamp(total - 12 * octave, -12, 12))
        self.drop("from a macro to an oscillator's octave or semitone switch: set at the macro's step")
        return True

    def main_share(self) -> float:
        """How much of the voices goes straight on to the main rack: a source or a filter routed to
        NONE reaches it only through the FX buses (electric piano sends everything that way)."""
        def dest(i):
            return pp(self.doc.get(f"RoutingSlot{i}")).get("kParamRoutingDest", ROUTE_DEFAULT.get(i, "kRoutingDestFilter"))
        fmain = [0.0 if dest(5 + k) == "kRoutingDestNone" else 1.0 for k in (0, 1)]
        num = den = 0.0
        for i in range(5):
            if not self.source_on(i):
                continue
            sh = self.src_share(i)
            d = dest(i)
            if d == "kRoutingDestNone":
                m = 0.0
            elif d == "kRoutingDestDirect":
                m = 1.0
            else:
                b = clamp(pp(self.doc.get(f"RoutingSlot{i}")).get("kParamFilterBalance", 0.0) / 100, 0, 1)
                m = (1 - b) * fmain[0] + b * fmain[1]
            num += sh * m
            den += sh
        return clamp(num / den, 0, 1) if den > 0 else 1.0

    def src_share(self, i) -> float:
        """Roughly how much of the sound source i (A, B, C, noise, sub) makes: its volume (with
        half of what routes add to it) against the loudest source's."""
        if not isinstance(i, int) or not 0 <= i <= 4:
            return 1.0
        keys = ["a_level", "b_level", "c_level", "noise_level", "sub_level"]
        lv = [self.values.get(k, 0.0) for k in keys]
        for k, m in self.doc.items():
            if k.startswith("ModSlot") and isinstance(m, dict) and pp(m) and m.get("destModuleParamName") == "kParamVolume":
                j = int(m.get("destModuleID") or 0)
                if 0 <= j <= 4 and m.get("destModuleTypeString") == "Oscillator":
                    lv[j] += 0.5 * max(pp(m).get("kParamAmount", 0.0), 0.0) / 100
        top = max(lv)
        return clamp(lv[i] / top, 0, 1) if top > 0 else 1.0

    def held_macro(self, value: float) -> str | None:
        """A macro no route uses and Serum left alone, parked at `value`: where a controller rests."""
        held = getattr(self, "_held", None)
        if held is None:
            held = self._held = {}
        if value in held:
            return held[value]
        used = set()
        for k in self.doc:
            if k.startswith("ModSlot") and pp(self.doc[k]):
                for x in (self.doc[k].get("source") or [])[:2]:
                    if x in SRC_MACRO:
                        used.add(x - SRC_MACRO.start)
                if self.doc[k].get("destModuleTypeString") == "Macro":
                    used.add(int(self.doc[k].get("destModuleID") or 0))
        for k in range(8):
            if k in used or self.values.get(f"macro{k + 1}") or self.macro_names[k] or f"MACRO {k + 1}" in held.values():
                continue
            self.values[f"macro{k + 1}"] = value
            self.macro_names[k] = "HELD"
            held[value] = f"MACRO {k + 1}"
            return held[value]
        # every macro taken: ONE (always 1) carries it, the value worked into the amount at the end
        return f"ONE@{value}"

    def set_routes(self):
        v, d = self.values, self.doc
        out, feeds = [], {}   # feeds: macro (0-7) -> the routes into it
        curved = {}           # id(route) -> the power its own drawn curve raises the source to
        for k in sorted((k for k in d if k.startswith("ModSlot") and pp(d[k])), key=lambda k: int(k[7:])):
            s = d[k]
            q = pp(s)
            amt = q.get("kParamAmount", 0.0) / 100.0
            if "kParamOut" in q:   # the slot's OUTPUT scales what it sends (t333, t334)
                amt *= clamp(q["kParamOut"] / 100.0, 0, 1)
            if q.get("kParamBypass", 0) >= 0.5 or abs(amt) < 1e-3:
                self.drop("switched off")
                continue
            src = (s.get("source") or [0, 0])
            sname = self.src_name(src[0], 0)
            if src[0] in SRC_CONTROLLER:
                self.drop("from MIDI controllers (still unless played)")
                continue
            bip = 1.0 if q.get("kParamBipolar", 0) >= 0.5 else 0.0
            if src[0] in SRC_UNISON and s.get("destModuleTypeString") == "Oscillator" and \
                    s.get("destModuleParamName") == "kParamDetune" and int(s.get("destModuleID") or 0) < 3:
                i_ = int(s.get("destModuleID") or 0)
                knob = pp(d.get(f"Oscillator{i_}")).get("kParamDetune", OSC_DEFAULT["kParamDetune"])
                v[f"{OSCS[i_]}_detune"] = clamp(200 * clamp(knob + UNISON_SRC_MEAN * amt, 0, 1) ** 1.25, 0, 200)
                # and it trembles there: each of Serum's lines carries sidebands 6.3 Hz either side, 8 to
                # 18 dB down (t385): the detune swung a twelfth of the route at 6.3 Hz, near enough a sine
                # (a sine LFO there reproduces the lines one for one; Prism's own Rossler runs otherwise).
                # They are the chaos pair after all, sitting at half: Serum's LFO 9 and 10
                n_ = 9 if src[0] == 39 else 10
                if not pp(d.get(f"LFO{n_ - 1}")):
                    v[f"lfo{n_}_shape"], v[f"lfo{n_}_sync"], v[f"lfo{n_}_rate"], v[f"lfo{n_}_mode"] = 0.0, 0.0, CHAOS_HZ, 0.0
                    out.append((f"LFO {n_}", f"{'ABC'[i_]} DETUNE", clamp(amt * CHAOS_SWING, -1, 1), "OFF", 0.0))
                self.drop("from a chaos source to detune: held at its middle, trembling")
                continue
            if sname is None and src[0] in SRC_REST:
                # a source that sits still in a render: a plain route from 0 does nothing, a bipolar
                # one sits a whole swing down (a macro parked where the source rests)
                rest = SRC_REST[src[0]]
                if rest == 0.0 and not bip:
                    self.drop("from controllers at rest")
                    continue
                sname = self.held_macro(rest)
                if sname is None:
                    self.drop("from a still source, with no macro free to hold it")
                    continue
            if sname is None:
                self.drop("from sources Prism lacks")
                continue
            if src[0] == 24:
                if not bip:
                    self.drop("from the alternator's other phase, unipolar")
                    continue
                amt = -amt   # 0, 1, 0, ...: the same swing turned over
            flex = (s.get("flex") or [{}])[0] or {}
            if flex.get("xVals") and (sname == "MOD WHEEL" or sname.startswith("MACRO")):
                # a still source through the route's own curve (drawn as an LFO's, top down): it
                # holds where the curve puts it, on a macro parked there
                u = v.get("mod_wheel", 0.0) if sname == "MOD WHEEL" else v.get(f"macro{sname.split()[1]}", 0.0)
                out_u = (self.drawn(flex, 101)[int(round(clamp(u, 0, 1) * 100))] + 1) / 2
                if abs(out_u - u) > 1e-3:
                    held = self.held_macro(round(out_u, 4))
                    if held is None or held.startswith("ONE@"):   # (ONE here broke rainy mood: unsure)
                        if s.get("destModuleTypeString") == "Oscillator" and s.get("destModuleParamName") in (
                                "kParamOctave", "kParamSemi", "kParamCoarsePit"):
                            held = f"MACRO@{out_u}"   # a switch: a fixed step, no macro needed (stepped)
                        else:
                            self.drop("through a curve, with no macro free to hold where it puts it")
                            continue
                    sname = held
            aux = src[1] if len(src) > 1 else 0
            if aux in SRC_REST:
                # scaled by a source that sits still: at nothing the route does nothing, at full
                # it's as if unscaled
                if SRC_REST[aux] == 0.0:
                    self.drop("scaled by a controller at rest (nothing)")
                    continue
                amt *= SRC_REST[aux]
                aux = 0
            aname = self.src_name(aux, 1) if aux else None
            if aux and aname is None:
                self.drop("unscaled")
            if s.get("destModuleTypeString") == "Macro" and s.get("destModuleParamName") == "kParamValue":
                feeds.setdefault(int(s.get("destModuleID") or 0), []).append((sname, amt, aname or "OFF", bip))
                continue
            dest = self.dest(s)
            if dest is None:
                continue
            dname, scale = dest
            # measured (t116-t124, on Fine): a Serum route spans its destination's whole range from
            # a unipolar source, and a bipolar one spans the same range centred (half each way).
            # Prism's bipolar stretches a unipolar source to -1..1 at the same amount, so those
            # take half; Fine's routes go to PITCH (200 cents of its 48 semitones), which a full route can reach
            # Serum's LFOs run 0..1 as sources: a plain route moves its destination up from the
            # knob only (Prism's swing -1..1, so they take BIPOLAR UNI), and a bipolar one swings
            # half the span each way (Prism's native swing, at half the amount)
            if bip and sname.startswith(("ENV", "MACRO", "ONE@", "VELOCITY", "LFO", "MOD WHEEL", "NOTE RANDOM", "ALTERNATE",
                                         "PITCH BEND")):
                amt *= 0.5
            if sname.startswith(("LFO", "NOTE RANDOM", "PITCH BEND")):
                bip = 0.0 if bip else 2.0   # Prism's swing -1..1; Serum's 0..1
            a = clamp(amt * scale, -1, 1)
            if self.stepped(s, sname, aname, dname, a, bip):
                continue
            if (s.get("destModuleTypeString") == "Oscillator" and dname.endswith(" PITCH")
                    and s.get("destModuleParamName") in ("kParamOctave", "kParamSemi")):
                # Serum's octave and semitone are switches: whatever moves them moves them in whole
                # steps, so its widest swing lands on one (warped legato chord's B: 2.2 octaves by
                # an LFO is 2 in Serum, 2.6 semitones sharp in Prism)
                st = 12 if s.get("destModuleParamName") == "kParamOctave" else 1
                span = a * 48   # semitones at the swing's far end
                a = clamp(round(span / st) * st / 48, -1, 1)
            if sname.startswith("MACRO@"):
                self.drop("through a curve, with no macro free to hold where it puts it")
                continue
            if sname == "KEY":
                self.recentre(dname, a)
                a = clamp(a * 60 / 127, -1, 1)
            r_ = (sname, dname, a, aname or "OFF", bip)
            if flex.get("xVals") and q.get("kParamMainCurveData", 0) >= 0.5 and not (
                    sname in ("MOD WHEEL", "KEY") or sname.startswith(("MACRO", "LFO", "NOTE RANDOM", "PITCH BEND"))):
                # a moving source through the route's own curve: Prism bends a route by a power
                ys = [(x + 1) / 2 for x in self.drawn(flex, 41)]
                pw = curve_power(ys)
                top = ys[-1]
                if pw is None and abs(ys[0]) <= 0.02 and 0.02 < top < 0.98 and all(
                        y1 >= y0 - 1e-3 for y0, y1 in zip(ys, ys[1:])):
                    # a curve that stops short of full: the route only reaches that far
                    pw = curve_power([y / top for y in ys])
                    r_ = (sname, dname, a * top, aname or "OFF", bip)
                if pw is None:
                    self.drop("through a curve Prism can't bend that way")
                elif abs(pw - 1) > 0.05:
                    curved[id(r_)] = pw
            if dname.endswith(" WET BAND"):
                lo = (sname, dname.replace("WET BAND", "WET LO"), a, aname or "OFF", bip)
                out.append(lo)
                r_ = (sname, dname.replace("WET BAND", "WET HI"), a, aname or "OFF", bip)
            out.append(r_)
        # a route into a macro moves whatever that macro moves: Prism has no route into a macro,
        # so each one becomes routes straight to the macro's own destinations (amounts multiplied)
        for _ in range(2):   # a macro feeding a macro feeding a third
            more = []
            for sname, dname, a, aux, bip in out:
                k = int(sname.split()[1]) - 1 if sname.startswith("MACRO") else None
                for fs, fa, faux, fbip in feeds.get(k, []) if k is not None else []:
                    if fs.startswith("MACRO") and int(fs.split()[1]) - 1 == k:
                        continue
                    more.append((fs, dname, clamp(fa * a, -1, 1), faux if faux != "OFF" else aux, fbip))
            new = [r for r in more if r not in out]
            out += new
            if not new:
                break
        # a sample's own release shorter than the amp envelope's: FALL (0-1 over FALL TIME once let
        # go) takes its LEVEL down to nothing over that release
        amp_rel = v.get("env_release", 15.0) / 1000
        cut = {w: r for w, r in self.sample_release.items() if r < 0.8 * amp_rel and (v.get(f"{w}_level", 0) > 0 or any(
            d == f"{w.upper()} LEVEL" for _s, d, *_ in out))}
        if cut:
            v["fall_time"] = clamp(min(cut.values()) * 1000, 10, 30000)
            out = [("FALL", f"{w.upper()} LEVEL", -1.0, "OFF", 0.0) for w in sorted(cut)] + out
        for w, st in sorted(self.pitch_push.items()):
            out.append(("ONE@1.0", f"{w.upper()} PITCH", clamp(st / 48, -1, 1), "OFF", 0.0))
        if len(out) > ROUTES:
            self.note(f"{len(out) - ROUTES} routes past Prism's {ROUTES} left out")
        # Serum adds every route to a volume under the knob's square root, so routes from macros (which
        # stand still while it plays) add up before squaring: each gets its share of the gain they make
        # together, straight, and the routes that do move swing from the knob and macros together
        base_of, macro_amt, deficit = {}, {}, {}
        for k in range(min(len(out), ROUTES)):
            s, dname, amt, aux, bip = out[k]
            lvl = LEVEL_KNOBS.get(dname)
            if lvl and not bip and s.startswith("MACRO") and aux == "OFF":
                mv = v.get(f"macro{int(s.split()[1])}", 0.0)
                macro_amt.setdefault(dname, []).append((k, mv, amt))
        for dname, rs in macro_amt.items():
            lvl = LEVEL_KNOBS[dname]
            root = math.sqrt(max(v.get(lvl, 0.0), 0.0) / self.level_gain.get(dname, 1.0))
            pushes = [mv * a for _k, mv, a in rs]
            total = clamp(root + sum(pushes), -1, 1)
            # pushed below nothing, the deficit stays (squared, as a negative): the routes that move
            # have to climb out of it before they're heard, as under Serum's square
            gain = math.copysign(total * total, total) - root * root
            base_of[dname] = max(total, 0.0)
            if total < 0:
                deficit[dname] = -total
            for (k, mv, a), push in zip(rs, pushes):
                s, dn, _amt, aux, bip = out[k]
                share = gain * push / sum(pushes) if sum(pushes) else 0.0
                out[k] = (s, dn, clamp(share / mv, -1, 1) if mv > 1e-6 else clamp(a * abs(a), -1, 1), aux, bip)
        for k in range(ROUTES):
            s, dname, amt, aux, bip = out[k] if k < len(out) else ("OFF", "OFF", 0.0, "OFF", 0.0)
            curve = 0.0
            lvl = LEVEL_KNOBS.get(dname)
            if lvl and dname in base_of and s.startswith("MACRO") and not bip and aux == "OFF":
                pass   # worked out above
            elif lvl and not bip and not s.startswith("LFO") and s != "OFF":
                # measured (t11, t20, t125): a volume knob is linear, but routes add under its square
                # root: gain = (sqrt(knob) + route)^2. From a knob at nothing that is the route
                # squared (Prism's route CURVE at -0.5); from a knob set, the change at full swing
                base = base_of.get(dname, math.sqrt(max(v.get(lvl, 0.0), 0.0) / self.level_gain.get(dname, 1.0)))
                if base == 0.0:
                    d_, a_ = deficit.get(dname, 0.0), amt
                    amt, curve = math.copysign(amt * amt, amt), -0.5
                    if s.startswith("ENV"):
                        # measured (t229, t230): an envelope's swing comes out as it to the power 2.8,
                        # not 2 (Prism's CURVE -0.74), on Serum's own envelope shape
                        curve = ENV_LEVEL_CURVE
                    if d_ > 0 and a_ > 0 and aux == "OFF":
                        # the macros hold the volume under nothing by d: Serum's is (a x - d)^2 once
                        # the route climbs past d / a, where Prism's macro routes leave -d^2 standing.
                        # So the route reaches (a - d)^2 + d^2 at full, bent to cross nothing where
                        # Serum's does (plucked bottle's C, silent in Serum, came out 15 dB up: t396)
                        if a_ <= d_:
                            amt, curve = 0.0, 0.0
                        else:
                            top = (a_ - d_) ** 2 + d_ * d_
                            pw = (4 ** -curve) / 2 * math.log(d_ * d_ / top) / math.log(d_ / a_)
                            amt, curve = top, clamp(-math.log(max(pw, 1e-3), 4), -2, 2)
                else:
                    # scaled by a macro that stands still (its AUX), the route only pushes that far
                    # under the root (t371: rainy mood's sub came out 8 dB hot without this)
                    m = v.get(f"macro{int(aux.split()[1])}", 0.0) if aux.startswith("MACRO") else 1.0
                    if 1e-3 < m < 1.0:
                        amt = clamp((clamp(base + amt * m, 0, 1) ** 2 - base * base) / m, -1, 1)
                    else:
                        amt = clamp(clamp(base + amt, 0, 1) ** 2 - base * base, -1, 1)
            if lvl and dname in self.level_gain and not s.startswith("LFO"):
                amt = clamp(amt * self.level_gain[dname], -1, 1)
            if k < len(out) and id(out[k]) in curved:
                # the curve's power on top of whatever bend the route already takes (Prism's CURVE
                # c raises the source to 4^-c)
                curve = clamp(-math.log(curved[id(out[k])] * 4 ** -curve, 4), -2, 2)
            if s.startswith("ONE@"):
                # a parked value through the route as Prism would bend it, then a steady push from ONE
                u = float(s[4:])
                x = 2 * u - 1 if bip == 1.0 else u
                if curve:
                    x = math.copysign(abs(x) ** (4 ** -curve), x)
                s, amt, bip, curve = "ONE", clamp(x * amt, -1, 1), 0.0, 0.0
            v[f"mod{k + 1}_source"] = float(P_SOURCES.index(s))
            v[f"mod{k + 1}_dest"] = float(P_DESTS.index(dname))
            v[f"mod{k + 1}_amount"] = round(amt, 4)
            v[f"mod{k + 1}_aux"] = float(P_SOURCES.index(aux))
            v[f"mod{k + 1}_bipolar"] = bip
            v[f"mod{k + 1}_curve"] = curve

    def preset(self, extras: dict) -> dict:
        doc = {"version": 1, "module": "prism", "name": self.name,
               "values": {k: float(x) for k, x in sorted(self.values.items())}}
        doc.update(extras)
        if any(self.macro_names):
            doc["macro_names"] = self.macro_names
        doc["converted_from"] = {"format": "Serum 2", "author": self.doc.get("presetAuthor", ""), "notes": self.notes}
        return doc


# -- an engine to measure in ----------------------------------------------------------------------
def prism_defaults() -> dict:
    """Every Prism control at its default, so a converted preset sets them all."""
    with Synth(48000) as synth:
        return {p.id: float(p.default) for p in synth.params}


def loudness(values: dict, doc: dict | None = None, base: Path | None = None, seconds: float = 1.5,
             notes=(48, 55, 60, 64)) -> float:
    """How loud Prism plays this: the loudest 0.1 s of a held C major chord (one note, for a preset
    Serum tags Mono), so a pluck counts by its strike, not its tail. (A loudness meter's reading,
    K-weighted and gated, matched Serum's renders worse: 3.3 dB spread against 2.9.)"""
    with Synth(48000) as synth:
        synth.load_patch({**(doc or {}), "values": values}, base or Path("."))
        for note in notes:
            synth.note_on(note, 0.8)
        win, best = 5120, 0.0
        for _ in range(int(seconds * 48000 / win)):
            xs = synth.render(win)
            best = max(best, math.sqrt(sum(x * x for x in xs) / len(xs)))
        return best


LOUDNESS = 0.170  # the loudest 0.1 s of a converted preset's chord, set by its LEVEL (and OUTPUT past it)
LOUDNESS_KEEP, LOUDNESS_REF = 0.1, 0.077  # how much of the preset's own level (as converted) is kept around REF
# (against 58 Serum renders: 2.9 dB spread, the median within 0.3 dB)


def _root(path: Path) -> int:
    """The note a sample sounds at: what its name says, else what is heard in it, else middle C."""
    r = sounds.root_from_name(str(path))
    if r is None:
        r = sounds.root_by_ear(sounds.load(path, 4.0))
    return 60 if r is None else r


def convert_all(paths, out, serum_dirs=(), defaults=None, log=print, balance: bool = True) -> list:
    """Convert presets into `out`; returns [(name, json path, notes)]."""
    out = Path(out).expanduser()
    lib = Library(serum_dirs)
    docs = []
    for p in paths:
        try:
            docs.append((p, read(p)))
        except (NotSerum, OSError, ValueError, struct.error) as exc:
            log(f"skip {p}: {exc}")
    for _p, doc in docs:
        lib.harvest(doc)
    if defaults is None:
        defaults = prism_defaults()
    done = []
    copied = {}

    def copy(src: Path, folder: str) -> str:
        """A file of the user's, beside the presets (once): its path from there."""
        if src not in copied:
            dest = out / folder / safe(src.name)
            k = 1
            while dest.exists() and dest.stat().st_size != src.stat().st_size:
                dest = out / folder / safe(f"{src.stem} {k}{src.suffix}")
                k += 1
            if not dest.exists():
                dest.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(src, dest)
            copied[src] = f"{folder}/{dest.name}"
        return copied[src]

    def scaled(src: Path, h: float) -> str:
        """A sample of the user's made h times louder, beside the presets (once): its path."""
        key = (src, round(h, 4))
        if key not in copied:
            sm = sounds.load(src)
            x = sm.data * h
            dest = out / "samples" / safe(f"{src.stem} x{h:.3f}.wav")
            if not dest.exists():
                write_pcm(dest, sm.sample_rate, [x[:, j] for j in range(sm.channels)])
            copied[key] = f"samples/{dest.name}"
        return copied[key]

    for _p, doc in docs:
        c = Convert(doc, lib, defaults)
        extras = {}
        for w, (src, flen, how, rel) in c.tables.items():
            stem = safe(Path(Library.key(rel)).stem)
            if how == "embedded":
                stem = safe(f"{c.name} {w.upper()} {stem}")
            elif how == "stand-in":
                stem = safe(f"{stem} (stand-in)")
                c.note(f"table '{Path(rel).stem}' not found: a stand-in drawn from its name")
            dest = out / "tables" / f"{stem}.wav"
            if isinstance(src, Path):
                extras.setdefault("wavetables", {})[w] = copy(src, "tables")
                continue
            if not dest.exists() or how == "embedded":
                write_table(dest, src, flen)
            extras.setdefault("wavetables", {})[w] = f"tables/{dest.name}"
        for w, zones in c.samples.items():
            h = c.sample_scale.get(w, 1.0)
            extras.setdefault("samples", {})[w] = [
                {"path": copy(z["src"], "samples") if abs(h - 1) < 1e-3 else scaled(z["src"], h), "root": z["root"] if z["root"] >= 0 else _root(z["src"]),
                 "lo": z["lo"], "hi": z["hi"], "vlo": z["vlo"], "vhi": z["vhi"]} for z in zones]
        if isinstance(c.noise, Path):
            extras["noise"] = copy(c.noise, "samples")
        elif c.noise is not None:
            data, rate = c.noise
            dest = out / "samples" / safe(f"{c.name} noise.wav")
            write_table(dest, data, 0, rate)
            extras["noise"] = f"samples/{dest.name}"
        if c.lfo_shapes:
            extras["lfo_shapes"] = {str(k): pts for k, pts in sorted(c.lfo_shapes.items())}
        if c.irs:
            extras["irs"] = {}
            for k, p in sorted(c.irs.items()):
                if isinstance(p, tuple):   # an impulse SIZE has faded (shape_ir)
                    dest = out / "irs" / safe(p[0])
                    write_ir(dest, p[1], p[2])
                    extras["irs"][str(k)] = f"irs/{dest.name}"
                else:
                    extras["irs"][str(k)] = copy(p, "irs")
        if balance:
            got = loudness(c.values, extras, out, notes=(64,) if "Mono" in (doc.get("tags") or []) else (48, 55, 60, 64))
            if got > 1e-5:
                # evened out, mostly: a tenth of how far the preset sat from the rest is kept (Serum's
                # own presets spread 3 dB; the converted level tracks that loosely)
                lvl = c.values.get("level", 0.7) * LOUDNESS / got * (got / LOUDNESS_REF) ** LOUDNESS_KEEP
                if os.environ.get("PK_LOUDNESS_LOG"):
                    with open(os.environ["PK_LOUDNESS_LOG"], "a") as f:
                        f.write(f"{c.name}\t{got}\n")
                # past LEVEL at full, OUTPUT (after the rack) makes up the rest; OUTPUT the preset
                # already has (make_room's) stays in, as it was in what got heard
                lvl *= 10 ** (c.values.get("out_gain", 0.0) / 20)
                c.values["out_gain"] = round(clamp(20 * math.log10(max(lvl, 1e-9)), 0, 24), 2) if lvl > 1.0 else 0.0
                if lvl > 1.0 and 20 * math.log10(lvl) > 24:
                    c.note("quiet: LEVEL and OUTPUT at full and still under the others")
                c.values["level"] = clamp(lvl, 0.05, 1.0)
                # the rack meets the voices as loud as Serum's effects meet them, whatever LEVEL is
                c.values["rack_drive"] = clamp(RACK_DRIVE + 20 * math.log10(0.7 / c.values["level"]), 0, 36)
            else:
                c.note("silent when played: check it")
        jp = out / f"{safe(c.name)}.json"
        jp.parent.mkdir(parents=True, exist_ok=True)
        jp.write_text(json.dumps(c.preset(extras), indent=1))
        done.append((c.name, jp, c.notes))
    return done


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("presets", nargs="+", help=".SerumPreset files (or folders of them)")
    ap.add_argument("--out", required=True, help="where the Prism presets go")
    ap.add_argument("--serum", "--tables", action="append", default=[], dest="serum",
                    help="your Serum 2 folder, or its Tables, Noises or samples (repeatable)")
    ap.add_argument("--no-balance", action="store_true", help="don't even out how loud the presets are")
    a = ap.parse_args(argv)
    paths = []
    for p in a.presets:
        p = Path(p).expanduser()
        paths += sorted(p.rglob("*.SerumPreset")) if p.is_dir() else [p]
    done = convert_all(paths, a.out, a.serum, balance=not a.no_balance)
    for name, jp, notes in done:
        print(f"{name}  ->  {jp}")
        for n in notes:
            print(f"    - {n}")
    print(f"{len(done)} converted")
    return 0 if done else 1


if __name__ == "__main__":
    sys.exit(main())
