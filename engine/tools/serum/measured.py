# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""Serum's levels, times and curves as they were measured, and Prism's settings for the same."""
from __future__ import annotations

import math

from .meaning import FLANGER_MIX, clamp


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
