# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""Serum's racks of effects as Prism's one."""
from __future__ import annotations

import math
from pathlib import Path

from .effects import FX_MIX_DEFAULT, fx_knobs
from .files import shape_ir
from .meaning import (
    BUS_SEND_POWER, DELAY_BW, FX_SLOTS, FX_TYPES, PLACES, SRC_MACRO, clamp, comb_gain_db, fx_address, pp,
)
from .measured import (
    CONV_FULL_DB, HALL_MIXED, chorus_mix, delay_mix, flanger_mix, fx_level_db, hall_mix, hall_out, reverb_rt,
    reverb_wet_db, space_mix,
)


class Rack:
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
