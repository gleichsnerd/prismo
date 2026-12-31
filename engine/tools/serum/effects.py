# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""One of Serum's effects as one of Prism's."""
from __future__ import annotations

import math

from .meaning import (
    BODE_RANGE_REST, CHORUS_FILT, FLANGER_HZ, FLANGER_MS, FLANGER_REST, PHASER_CENTRE, PHASER_REST, clamp,
    cutoff_hz, filter_type, norm_log,
)
from .measured import (
    HL_LC, HL_LC_SIZE, HL_SMALL_DAMP, HL_WIDTH, LIMIT_ATTACK, MB_OFFSET, MB_TOP, MB_UD_DB, MB_UD_REST, MB_UP,
    REVERB_DAMP_REST, REVERB_FREQB_REST, REVERB_SIZE_DEFAULT, delay_ms, reverb_rt,
)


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
