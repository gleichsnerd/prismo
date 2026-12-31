# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""The three oscillators, the sub and the noise."""
from __future__ import annotations

import math
from pathlib import Path

import sounds

from .files import sfz_note, sfz_regions, table_frames
from .meaning import (
    MS_GAIN_DB, NOISE_ROUTE, NOISE_WARP, OSCS, ROUTE_DEFAULT, SELF_PD, SUB_GAIN, UNISON_BLEND, WARPS, clamp,
    detune_wid, norm_log, pp,
)
from .measured import GR_BASE_DB, GR_RANDOM_DB, GR_RANDOM_W, NOISE_ROUTED, PD_DEPTH, SPECTRAL_GAIN


class Oscillators:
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
