# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""The modulation matrix: what moves what, how far and along which curve."""
from __future__ import annotations

import math

from .meaning import (
    CHAOS_HZ, CHAOS_SWING, CUT_MOD, OSCS, OSC_DEFAULT, P_DESTS, P_SOURCES, ROUTES, SRC_ALT, SRC_BEND,
    SRC_CONTROLLER, SRC_ENV, SRC_LFO, SRC_MACRO, SRC_MODWHEEL, SRC_NOTE, SRC_RANDOM, SRC_REST, SRC_UNISON,
    SRC_VEL, SUB_GAIN, UNISON_SRC_MEAN, clamp, fx_address, pp,
)
from .measured import ENV_LEVEL_CURVE, LEVEL_KNOBS, curve_power


class Routes:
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
