# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""What Serum's controls mean, and Prism's numbers for the same: defaults, sources, filters, warps."""
from __future__ import annotations

import math
import re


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
