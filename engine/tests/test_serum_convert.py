# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""tools/serum_convert.py and tools/serum/: Serum 2 presets read and turned into Prism ones.

No real preset is shipped here: the tests write their own, with a small
CBOR writer below, so they show the format as much as test the reader."""
import json
import math
import numpy as np
import struct
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "tools"))
import serum as sc
import sounds

try:
    import zstandard
except ImportError:  # pragma: no cover
    zstandard = None


def cbor(x) -> bytes:
    def head(major, n):
        if n < 24:
            return bytes([major << 5 | n])
        for ai, size in ((24, 1), (25, 2), (26, 4), (27, 8)):
            if n < 1 << (8 * size):
                return bytes([major << 5 | ai]) + n.to_bytes(size, "big")
        raise ValueError(n)
    if x is True or x is False:
        return bytes([0xF5 if x else 0xF4])
    if x is None:
        return b"\xf6"
    if isinstance(x, int):
        return head(0, x) if x >= 0 else head(1, -1 - x)
    if isinstance(x, float):
        return b"\xfb" + struct.pack(">d", x)
    if isinstance(x, str):
        b = x.encode()
        return head(3, len(b)) + b
    if isinstance(x, bytes):
        return head(2, len(x)) + x
    if isinstance(x, list):
        return head(4, len(x)) + b"".join(cbor(v) for v in x)
    if isinstance(x, dict):
        return head(5, len(x)) + b"".join(cbor(k) + cbor(v) for k, v in x.items())
    raise TypeError(type(x))


def write_preset(path: Path, doc: dict) -> None:
    meta = json.dumps({"fileType": "SerumPreset", "presetName": doc["presetName"], "product": "Serum2"}).encode()
    body = cbor(doc)
    z = zstandard.ZstdCompressor().compress(body)
    path.write_bytes(b"XferJson\0" + struct.pack("<Q", len(meta)) + meta + struct.pack("<II", len(body), 2) + z)


def two_frames():
    n = 2048
    sine = [math.sin(2 * math.pi * i / n) for i in range(n)]
    saw = [2 * i / n - 1 for i in range(n)]
    return sine + saw


def preset_doc(**over):
    d = {
        "presetName": "pad_test_one", "presetAuthor": "Someone",
        "Oscillator0": {"plainParams": {"kParamUnison": 12.0, "kParamDetune": 0.2, "kParamVolume": 0.0},
                        "WTOsc0": {"plainParams": {"kParamTablePos": 128.0, "kParamWarp": 0.3, "kParamWarpMenu": "kFM_OSC"},
                                   "relativePathToWT": "User/Mine.wav", "embeddedWTData": two_frames()}},
        "Oscillator1": {"plainParams": {"kParamEnable": 1.0, "kParamVolume": 0.4, "kParamOctave": -1.0},
                        "WTOsc1": {"plainParams": "default", "relativePathToWT": "Analog/SawRounded.wav"}},
        "Oscillator2": {"plainParams": {"kParamEnable": 1.0, "kParamType": "kOsc_Sample", "kParamVolume": 0.5}},
        "Oscillator3": {"plainParams": "default"},
        "Oscillator4": {"plainParams": {"kParamEnable": 1.0, "kParamVolume": 0.3, "kParamOctave": -2.0}},
        "Env0": {"plainParams": {"kParamAttack": 0.5, "kParamDecay": 2.0, "kParamSustain": 0.8, "kParamRelease": 3.0}},
        "Env1": {"plainParams": {"kParamDecay": 0.2, "kParamSustain": 0.0}},
        "VoiceFilter0": {"plainParams": {"kParamEnable": 1.0, "kParamFreq": 0.5, "kParamKeyTrack": 1.0, "kParamType": "MgL24"}},
        "VoiceFilter1": {"plainParams": {"kParamEnable": 1.0, "kParamType": "Allpasses"}},
        "LFO0": {"plainParams": {"kParamRate": 0.5, "kParamBeatSync": 0.0, "kParamMode": "Free"}, "curveDisplayName": "Sine"},
        "Macro0": {"name": "OPEN UP", "plainParams": "default"},
        "ModSlot0": {"source": [16, 0], "destModuleTypeString": "Oscillator", "destModuleID": 0,
                     "destModuleParamName": "kParamVolume", "plainParams": {"kParamAmount": 70.0}},
        "ModSlot1": {"source": [17, 0], "destModuleTypeString": "VoiceFilter", "destModuleID": 0,
                     "destModuleParamName": "kParamFreq", "plainParams": {"kParamAmount": 20.0}},
        "ModSlot2": {"source": [6, 0], "destModuleTypeString": "WTOsc", "destModuleID": 0,
                     "destModuleParamName": "kParamTablePos", "plainParams": {"kParamAmount": -50.0}},
        "ModSlot3": {"source": [25, 0], "destModuleTypeString": "VoiceFilter", "destModuleID": 0,
                     "destModuleParamName": "kParamFreq", "plainParams": {"kParamAmount": 40.0}},
        "ModSlot4": {"source": [6, 25], "destModuleTypeString": "Oscillator", "destModuleID": 1,
                     "destModuleParamName": "kParamFine", "plainParams": {"kParamAmount": 100.0}},
        "ModSlot5": {"source": [2, 0], "destModuleTypeString": "FXReverb", "destModuleID": 1,
                     "destModuleParamName": "kParamWet", "plainParams": {"kParamAmount": 30.0}},
        "ModSlot6": {"plainParams": "default"},
        "Global0": {"plainParams": {"kParamMonoToggle": 1.0, "kParamPortamentoTime": 0.1}},
        "FXRack0": {"FX": [{"FXReverb": {"plainParams": {"kParamWet": 30.0}}, "type": 6},
                           {"FXDelay": {"plainParams": {"kParamWet": 20.0}}, "type": 4}]},
    }
    d.update(over)
    return d


class Cbor(unittest.TestCase):
    def test_what_serum_writes_reads_back(self):
        doc = {"a": [1, -5, 1.5, "x", True, None, {"n": 300}], "b": 70000, "c": b"\x01\x02"}
        self.assertEqual(sc.unpack_cbor(cbor(doc)), doc)

    def test_short_floats_and_indefinite_lengths(self):
        half = b"\xf9\x3c\x00"                      # 1.0 as a half float
        single = b"\xfa" + struct.pack(">f", 0.25)
        self.assertEqual(sc.unpack_cbor(b"\x83" + half + single + b"\x01"), [1.0, 0.25, 1])
        self.assertEqual(sc.unpack_cbor(b"\x9f\x01\x02\xff"), [1, 2])                         # [_ 1, 2]
        self.assertEqual(sc.unpack_cbor(b"\xbf\x61k\x01\xff"), {"k": 1})                       # {_ "k": 1}
        self.assertEqual(sc.unpack_cbor(b"\xc1\x1a\x00\x00\x00\x05"), 5)                        # a tag, read through


class Pieces(unittest.TestCase):
    def test_cutoff_runs_8_hz_to_22k_log(self):
        self.assertAlmostEqual(sc.cutoff_hz(0.5), math.sqrt(8 * 22000), delta=1)
        self.assertEqual(sc.cutoff_hz(1.0), 20000.0)
        self.assertEqual(sc.cutoff_hz(0.0), 20.0)

    def test_filter_families(self):
        T = sc.FILTER_TYPES.index
        self.assertEqual(sc.filter_type("L12"), (T("LOW 12"), True))
        self.assertEqual(sc.filter_type("MgL24")[0], T("LOW 24"))
        self.assertEqual(sc.filter_type("L6")[0], T("LOW 6"))
        self.assertEqual(sc.filter_type("H24")[0], T("HIGH 24"))
        self.assertEqual(sc.filter_type("B24")[0], T("BAND 24"))
        self.assertEqual(sc.filter_type("LadderAcid")[0], T("LADDER"))
        self.assertEqual(sc.filter_type("Allpasses")[0], T("ALLPASS"))
        self.assertEqual(sc.filter_type("Reverb1")[0], T("BAND 24"))          # fitted on warm heart
        self.assertEqual(sc.filter_type("LH12")[0], T("LOW 12"))             # measured: a low-pass
        self.assertEqual(sc.filter_type("Comb-")[0], T("COMB-"))
        self.assertEqual(sc.filter_type("Something new")[0], 0)

    def test_stand_ins_follow_the_name(self):
        saw = sc.stand_in("Analog/SawRounded.wav")
        self.assertEqual(len(saw), 2048)
        self.assertGreater(saw[10], saw[2000])
        self.assertGreater(len(sc.stand_in("Basic Shapes.wav")), 2048)

    def test_sfz_regions_take_their_groups(self):
        sfz = """// made by something
<group> volume=-9 ampeg_release=0.7
<region> hikey=38 pitch_keycenter=36 hivel=26 sample=Wurli Samples/XF 01 C1.flac
<region> lokey=39 hikey=42 pitch_keycenter=c2 lovel=27 sample=Wurli Samples/XF 02 C2.flac
"""
        r = sc.sfz_regions(sfz)
        self.assertEqual(len(r), 2)
        self.assertEqual(r[0]["sample"], "Wurli Samples/XF 01 C1.flac")
        self.assertEqual(r[1]["volume"], "-9")
        self.assertEqual(sc.sfz_note(r[1]["pitch_keycenter"]), 36)   # c4 is 60
        self.assertEqual(sc.sfz_note("c#4"), 61)

    def test_drawn_lfos(self):
        pts = sc.Convert.drawn({"xVals": [0.0, 0.5, 1.0], "yVals": [1.0, 0.0, 1.0], "curveVals": [0.5, 0.5]}, 5)
        self.assertEqual(pts, [-1.0, 0.0, 1.0, 0.0, -1.0])            # y measured down from the top

    def test_effects(self):
        name, k, where = sc.fx_knobs("FXDelay", {"kParamTimeL": 0.3, "kParamFeedback": 55.0}, [])
        self.assertEqual(name, "DELAY")
        self.assertAlmostEqual(2000 ** k[0], 2000, delta=1)     # synced: past a bar, held at Prism's longest
        self.assertEqual(where["kParamFeedback"], 2)
        # left alone (t317): -18.1 dB at 4:1, nothing lifted; MAKEUP 20 log10 on every band (t331)
        name, k, _ = sc.fx_knobs("FXComp", {"kParamMultiband": 1.0, "kParamGain0": 12.0}, [])
        self.assertEqual(name, "MULTIBAND")
        self.assertEqual((k[0], k[5]), (0.75, 0.0))
        self.assertAlmostEqual(k[1], (18.1 - sc.MB_OFFSET) / 48)
        self.assertEqual(k[2:4], [0.75, 0.5])
        k = sc.fx_knobs("FXComp", {"kParamMultiband": 1.0, "kParamMakeup": 2.0, "kParamRatio": 1e6,
                                   "kParamThresh": 0.5}, [])[1]
        self.assertEqual(k[0], 1.0)                                                  # a limiter
        self.assertAlmostEqual(k[1], -(40 * math.log10(0.5) + sc.MB_OFFSET) / 48)    # -12 dB
        self.assertAlmostEqual(k[3], 0.5 + 20 * math.log10(2) / 48)                  # +6 dB
        notes = []
        self.assertEqual(sc.fx_knobs("FXSomethingElse", {}, notes)[0], "")
        self.assertTrue(notes)


@unittest.skipIf(zstandard is None, "needs zstandard")
class Converting(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.defaults = sc.prism_defaults()

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = Path(self.tmp.name)
        self.src = self.dir / "pad_test_one.SerumPreset"
        write_preset(self.src, preset_doc())

    def tearDown(self):
        self.tmp.cleanup()

    def convert(self, doc=None, dirs=()):
        return sc.Convert(doc or sc.read(self.src), sc.Library(dirs), self.defaults)

    def routes(self, v):
        return [(sc.P_SOURCES[int(v[f"mod{k}_source"])], sc.P_DESTS[int(v[f"mod{k}_dest"])], v[f"mod{k}_amount"],
                 sc.P_SOURCES[int(v[f"mod{k}_aux"])]) for k in range(1, 33) if v[f"mod{k}_source"]]

    def test_reads_the_header_and_the_state(self):
        doc = sc.read(self.src)
        self.assertEqual(doc["presetName"], "pad_test_one")
        self.assertEqual(len(doc["Oscillator0"]["WTOsc0"]["embeddedWTData"]), 4096)
        bad = self.dir / "x.SerumPreset"
        bad.write_bytes(b"nope")
        with self.assertRaises(sc.NotSerum):
            sc.read(bad)

    def test_three_oscillators_sub_and_what_is_missing(self):
        c = self.convert()
        v = c.values
        self.assertEqual(c.name, "pad test one")
        self.assertEqual(v["a_unison"], 12)
        self.assertAlmostEqual(v["a_detune"], 200 * 0.2 ** 1.25)              # measured: 200 x Detune^1.25 cents out
        self.assertIn(v["a_position"], (0.0, 1.0))       # half way: a whole frame, not a blend
        self.assertEqual(v["a_warp_mode"], sc.WARPS.index("FM"))
        self.assertAlmostEqual(v["a_warp"], 0.3)
        self.assertEqual((v["b_level"], v["b_octave"]), (0.4, -1))
        self.assertEqual(v["c_level"], 0.0)                          # its sample isn't here
        self.assertIn("osc C's sample", " | ".join(c.notes))
        self.assertEqual((round(v["sub_level"], 4), v["sub_octave"]), (round(0.3 * sc.SUB_GAIN, 4), 0))   # 3.2 dB under, as Serum
        self.assertEqual(v["f2_type"], sc.FILTER_TYPES.index("ALLPASS"))
        self.assertEqual(v["a_route"], 0.0)                          # A: through filter 1, its balance left at 0 (measured)
        self.assertEqual(v["b_route"], 3.0)                          # B: straight out, as Serum has it

    def test_envelopes_voice_and_filter(self):
        v = self.convert().values
        self.assertEqual((v["env_attack"], v["env_decay"], round(v["env_sustain"], 4), v["env_release"]), (500.0, 2000.0, 0.64, 3000.0))
        self.assertEqual((v["env2_decay"], v["env2_sustain"]), (200.0, 0.0))
        self.assertEqual(v["play_mode"], 1.0)
        self.assertAlmostEqual(v["glide"], 100.0)
        self.assertEqual(v["f1_type"], sc.FILTER_TYPES.index("LOW 24"))
        base = sc.cutoff_hz(0.5) * 5   # key tracking at 100%: 5 times, measured
        part = 0.2 * sc.CUT_MOD * 60 / 127
        self.assertAlmostEqual(v["f1_cutoff"], min(20000, base * 1000 ** part), delta=1)

    def test_routes_with_aux_and_to_the_rack(self):
        c = self.convert()
        r = self.routes(c.values)
        self.assertIn(("VELOCITY", "A LEVEL", 0.49, "OFF"), r)           # from a knob at nothing: squared
        self.assertIn(("KEY", "F1 CUTOFF", round(0.2 * sc.CUT_MOD * 60 / 127, 4), "OFF"), r)
        self.assertIn(("LFO 1", "A POSITION", -0.5, "OFF"), r)
        self.assertIn(("MACRO 1", "F1 CUTOFF", round(0.4 * sc.CUT_MOD, 4), "OFF"), r)
        self.assertIn(("LFO 1", "B PITCH", round(200 / 4800, 4), "MACRO 1"), r)   # up to 200 cents, one way (UNI), by the macro
        # Serum's effect 1 of its rack is our FX 2; a delay's MIX bends against its wet, so the route
        # takes the chord over its swing
        self.assertTrue(any(x[:2] == ("ENV 1", "FX 2 MIX") and abs(x[2] - 0.3) < 0.01 for x in r))
        self.assertEqual(c.macro_names[0], "OPEN UP")

    def test_the_rack(self):
        v = self.convert().values
        self.assertEqual([sc.FX_TYPES[int(v[f"fx{n}_type"])] for n in range(1, 4)], ["REVERB", "DELAY", "OFF"])
        # Serum's 30% wet, at equal power, a bare plate's tail as much louder as Serum's is
        self.assertAlmostEqual(v["fx1_mix"], sc.space_mix(0.3, 0.3 ** 0.75 * sc.reverb_wet_db("kPlate", sc.reverb_rt("kPlate", {}))))
        doc = preset_doc()
        doc["FXRack1"] = {"FX": [{"FXReverb": {"plainParams": {"kParamWet": 100.0}}, "type": 6},
                                 {"FXEQ": {"plainParams": {"kParamGain1": 3.0}}, "type": 7}]}
        doc["Global0"]["plainParams"]["kParamFXBus1Vol"] = 0.5
        c = self.convert(doc)
        self.assertEqual(sc.FX_TYPES[int(c.values["fx3_type"])], "REVERB")
        self.assertEqual(sc.PLACES[int(c.values["fx3_place"])], "BUS 1")   # on bus 1, and the EQ after it
        self.assertEqual(sc.FX_TYPES[int(c.values["fx4_type"])], "EQ")
        self.assertEqual(sc.PLACES[int(c.values["fx4_place"])], "BUS 1")
        self.assertAlmostEqual(c.values["fx3_mix"], 1.0)                # all wet: it's a return
        self.assertEqual(c.values["bus1_send"], 0.0)                    # but nothing sends to it
        self.assertIn("nothing sends to it", " | ".join(c.notes))
        doc["RoutingSlot0"] = {"plainParams": {"kParamFXBus1Level": 80.0}}
        c = self.convert(doc)
        self.assertAlmostEqual(c.values["a_bus1"], 0.8 ** 3 * math.sqrt(0.5 / 0.7), places=3)   # A sends 80% (its cube), by the root of the bus at half against 0.7
        self.assertEqual(c.values["bus1_send"], 0.0)                    # (its own send: not everything's)

    def test_pp12_is_a_bell_and_lh12_a_harder_low_pass(self):
        doc = preset_doc()   # measured (t303-t305, t309)
        doc["VoiceFilter0"] = {"plainParams": {"kParamEnable": 1.0, "kParamType": "PP12", "kParamReso": 0.0}}
        doc["VoiceFilter1"] = {"plainParams": {"kParamEnable": 1.0, "kParamType": "LH12", "kParamReso": 50.0}}
        doc["ModSlot9"] = {"source": [3, 0], "destModuleTypeString": "VoiceFilter", "destModuleID": 0,
                           "destModuleParamName": "kParamReso", "plainParams": {"kParamAmount": 100.0}}
        c = self.convert(doc)
        v = c.values
        self.assertEqual(sc.FILTER_TYPES[int(v["f1_type"])], "PEAK")
        self.assertAlmostEqual(v["f1_var"], 0.25)          # about 6 dB down at RESO 0
        self.assertEqual(sc.FILTER_TYPES[int(v["f2_type"])], "LOW 12")
        self.assertAlmostEqual(v["f2_reso"], 0.75)
        self.assertIn("F1 VAR", [x[1] for x in self.routes(v)])   # the bell's RESO is its gain

    def test_filter_level_is_a_square_law_and_its_routes_follow_it(self):
        doc = preset_doc()   # measured (t410, t411): 0 silent, 0.5 as it was, 1 +12 dB
        doc["VoiceFilter0"] = {"plainParams": {"kParamEnable": 1.0, "kParamType": "MgL24", "kParamLevelOut": 0.25}}
        doc["VoiceFilter1"] = {"plainParams": {"kParamEnable": 1.0, "kParamType": "MgL24", "kParamLevelOut": 1.0}}
        v = self.convert(doc).values
        self.assertAlmostEqual(v["f1_out"], 0.25)
        self.assertAlmostEqual(v["f2_out"], 4.0)
        # a macro moving it counts where the macro sits
        doc["VoiceFilter1"] = {"plainParams": {"kParamEnable": 1.0, "kParamType": "MgL24", "kParamLevelOut": 0.0}}
        doc["Macro3"] = {"plainParams": {"kParamValue": 50.0}}
        doc["ModSlot9"] = {"source": [sc.SRC_MACRO.start + 3, 0], "destModuleTypeString": "VoiceFilter", "destModuleID": 1,
                           "destModuleParamName": "kParamLevelOut", "plainParams": {"kParamAmount": 100.0}}
        v = self.convert(doc).values
        self.assertAlmostEqual(v["f2_out"], 1.0)
        self.assertIn("F2 LEVEL", [x[1] for x in self.routes(v)])

    def test_effects_switched_off_are_left_out(self):
        doc = preset_doc()   # t411: an effect with ENABLE off passes the sound by, whatever kind
        doc["FXRack0"] = {"FX": [{"FXDistortion": {"plainParams": {"kParamEnable": 0.0, "kParamDrive": 80.0}}, "type": 0},
                                 {"FXReverb": {"plainParams": {"kParamWet": 30.0}}, "type": 6}]}
        v = self.convert(doc).values
        self.assertEqual(sc.FX_TYPES[int(v["fx1_type"])], "REVERB")

    def test_a_multibands_below_lifts_every_band_each_scaled_by_its_own(self):
        k = sc.fx_knobs("FXComp", {"kParamMultiband": 1.0, "kParamRatioBelow": 0.75}, [])[1]
        self.assertAlmostEqual(k[6], k[5] + 1 / 256)
        self.assertAlmostEqual(k[7], k[5] + 1 / 256)
        k = sc.fx_knobs("FXComp", {"kParamMultiband": 1.0, "kParamRatioBelow": 0.75, "kParamRatioBelow0": 0.0}, [])[1]
        self.assertAlmostEqual(k[6], 1 / 256)       # t412: a band's 0 holds that band
        k = sc.fx_knobs("FXComp", {"kParamMultiband": 1.0, "kParamRatioBelow1": 0.75}, [])[1]
        self.assertAlmostEqual(k[5], 0.0)           # and a band's own without BELOW lifts nothing

    def test_allpasses_dont_ring_and_a_slots_output_scales_it(self):
        doc = preset_doc()   # measured (t310, t311): RESO 100 is still flat
        doc["VoiceFilter0"] = {"plainParams": {"kParamEnable": 1.0, "kParamType": "Allpasses", "kParamReso": 72.0}}
        doc["FXRack0"] = {"FX": [{"FXFilter": {"plainParams": {"kParamType": "Allpasses", "kParamReso": 72.0}}, "type": 8}]}
        doc["ModSlot9"] = {"source": [3, 0], "destModuleTypeString": "VoiceFilter", "destModuleID": 0,
                           "destModuleParamName": "kParamFreq", "plainParams": {"kParamAmount": 80.0, "kParamOut": 50.0}}
        c = self.convert(doc)
        v = c.values
        self.assertEqual((sc.FILTER_TYPES[int(v["f1_type"])], v["f1_reso"]), ("ALLPASS", 0.0))
        self.assertEqual(sc.FX_TYPES[int(v["fx1_type"])], "OFF")
        before = {x[:2]: x[2] for x in self.routes(v)}
        amt = [before[("ENV 2", "F1 CUTOFF")]]
        plain = dict(doc["ModSlot9"]); plain["plainParams"] = {"kParamAmount": 80.0}
        doc["ModSlot9"] = plain
        after = {x[:2]: x[2] for x in self.routes(self.convert(doc).values)}
        self.assertAlmostEqual(amt[0] * 2, after[("ENV 2", "F1 CUTOFF")], places=3)

    def test_pitch_past_the_knobs_is_pushed_through_pitch(self):
        doc = preset_doc()   # warped legato chord's osc A: -84 semitones, Prism's knobs reach -61
        doc["Oscillator0"]["plainParams"].update({"kParamOctave": -4.0, "kParamPitch": -12.0, "kParamCoarsePit": -24.0})
        v = self.convert(doc).values
        self.assertEqual((v["a_octave"], v["a_semi"], v["a_fine"]), (-4.0, -12.0, -100.0))
        self.assertIn(("ONE", "A PITCH", round(-23 / 48, 4)), [x[:3] for x in self.routes(v)])

    def test_a_source_routed_to_none_reaches_main_only_through_the_buses(self):
        doc = preset_doc()   # measured (t335): osc A to NONE, no sends: silence
        for i in range(5):
            doc.pop(f"RoutingSlot{i}", None)
        doc["Oscillator1"] = {"plainParams": {"kParamEnable": 0.0}}
        doc["Oscillator2"] = {"plainParams": {"kParamEnable": 0.0}}
        doc["Oscillator4"] = {"plainParams": {"kParamEnable": 0.0}}
        self.assertEqual(self.convert(doc).values["main_send"], 1.0)
        doc["RoutingSlot0"] = {"plainParams": {"kParamRoutingDest": "kRoutingDestNone", "kParamFXBus1Level": 100.0}}
        v = self.convert(doc).values   # the source itself goes nowhere but the bus it sends
        self.assertEqual((v["a_route"], v["a_bus1"], v["main_send"], v["bus1_send"]), (4.0, 1.0, 1.0, 0.0))   # ROUTE NONE
        doc["RoutingSlot5"] = {"plainParams": {"kParamRoutingDest": "kRoutingDestNone", "kParamFXBus2Level": 50.0}}
        v = self.convert(doc).values   # and a filter likewise: nothing on to the main, an eighth to bus 2
        self.assertEqual((v["f1_out"], v["f1_bus2"]), (0.0, 0.125))

    def test_a_synced_lfo_left_alone_runs_a_quarter(self):
        doc = preset_doc()   # measured (t337b): shown as 1/4, half a second at 120
        doc["LFO0"] = {"plainParams": {"kParamMode": "Envelope"}}
        v = self.convert(doc).values
        self.assertEqual(sc.DIVISION_BEATS[int(v["lfo1_sync"])], 1)

    def test_the_sub_counts_from_the_note(self):
        doc = preset_doc()   # measured (t316): osc A's semitones leave Serum's sub be
        doc["Oscillator0"]["plainParams"].update({"kParamOctave": 1.0, "kParamPitch": 5.0})
        doc["Oscillator4"] = {"plainParams": {"kParamEnable": 1.0, "kParamOctave": -1.0, "kParamVolume": 0.5}}
        v = self.convert(doc).values
        self.assertEqual((v["sub_follow"], v["sub_octave"]), (1.0, 1.0))

    def test_a_convolve_with_no_impulse_passes_through(self):
        doc = preset_doc()   # measured (t302): no IR loaded, Serum's convolve leaves the sound alone
        doc["FXRack0"] = {"FX": [{"FXConv": {"plainParams": {"kParamWet": 100.0}}, "type": 11}]}
        v = self.convert(doc).values
        self.assertEqual(sc.FX_TYPES[int(v["fx1_type"])], "OFF")

    def test_the_band_splitter(self):
        doc = preset_doc()
        doc["FXRack0"] = {"FX": [
            {"FXSplit3": {"plainParams": {"kParamFreq": 180.0, "kParamFreq2": 1200.0, "kParamModuleCount1": 1.0,
                                          "kParamModuleCount2": 0.0, "kParamModuleCount3": 1.0}}, "type": 14},
            {"FXComp": {"plainParams": {"kParamWet": 50.0}}, "type": 5},
            {"FXDistortion": {"plainParams": {"kParamWet": 30.0}}, "type": 0},
            {"FXReverb": {"plainParams": {"kParamWet": 20.0}}, "type": 6}]}
        v = self.convert(doc).values
        self.assertEqual((v["split_low"], v["split_high"]), (180.0, 1200.0))
        self.assertEqual([sc.PLACES[int(v[f"fx{n}_place"])] for n in (1, 2, 3)], ["LOW", "HIGH", "MAIN"])

    def test_pink_noise_stays_pink(self):
        doc = preset_doc()
        doc["Oscillator3"] = {"plainParams": {"kParamEnable": 1.0, "kParamVolume": 0.0},
                              "NoiseOsc3": {"plainParams": {"kParamNoiseType": "Pink", "kParamColor": 0.6}}}
        v = self.convert(doc).values
        self.assertAlmostEqual(v["noise_color"], -0.4)        # darkened even though silent: a warp may read it

    def test_the_amp_envelope_keeps_its_curves(self):
        doc = preset_doc()
        doc["Env0"] = {"plainParams": {"kParamHold": 0.25, "kParamCurve1": 80.0}}
        v = self.convert(doc).values
        self.assertEqual(v["amp_hold"], 250.0)
        self.assertGreater(v["amp_curve_a"], 0.5)
        self.assertAlmostEqual(v["amp_curve_d"], sc.Convert.fall_curve(66.6))

    def test_what_serum_renders_showed(self):
        """Rules read off presets rendered in Serum itself."""
        doc = preset_doc()
        doc["Macro2"] = {"plainParams": {"kParamValue": 52.4}}
        doc["Oscillator4"] = {"plainParams": {"kParamEnable": 1.0, "kParamVolume": 0.0, "kParamOctave": 1.0}}
        doc["Oscillator2"] = {"plainParams": {"kParamVolume": 0.5}}                 # C: off
        doc["Oscillator1"]["WTOsc1"]["plainParams"] = {"kParamWarp": 0.4}          # an amount, no menu
        slots = {
            # a macro on osc A's octave switch, bipolar, just past half way: no whole step, no shift
            "ModSlot10": {"source": [27, 0], "destModuleTypeString": "Oscillator", "destModuleID": 0,
                          "destModuleParamName": "kParamOctave", "plainParams": {"kParamAmount": 100.0, "kParamBipolar": 1.0}},
            # a random each note (measured): Prism's NOTE RANDOM, swinging half each way
            "ModSlot11": {"source": [21, 0], "destModuleTypeString": "Oscillator", "destModuleID": 0,
                          "destModuleParamName": "kParamPan", "plainParams": {"kParamAmount": 100.0, "kParamBipolar": 1.0}},
            # into the sub at no level: kept, it brings the sub up
            "ModSlot12": {"source": [16, 0], "destModuleTypeString": "Oscillator", "destModuleID": 4,
                          "destModuleParamName": "kParamVolume", "plainParams": {"kParamAmount": 50.0}},
            # into an oscillator that's off: nothing, as in Serum
            "ModSlot13": {"source": [16, 0], "destModuleTypeString": "Oscillator", "destModuleID": 2,
                          "destModuleParamName": "kParamVolume", "plainParams": {"kParamAmount": 50.0}},
        }
        doc.update(slots)
        c = self.convert(doc)
        v = c.values
        r = self.routes(v)
        self.assertEqual(v["a_octave"], 0.0)
        self.assertFalse([x for x in r if x[1] == "A PITCH" and x[0] == "MACRO 3"])
        self.assertEqual([x[:3] for x in r if x[1] == "A PAN"], [("NOTE RANDOM", "A PAN", 0.5)])
        self.assertIn(("VELOCITY", "SUB LEVEL"), [(x[0], x[1]) for x in r])
        self.assertFalse([x for x in r if x[1] == "C LEVEL"])
        self.assertEqual(v["sub_octave"], 3.0)                                      # +1, from the note
        self.assertEqual(v["b_warp"], 0.0)                                          # warp menu at OFF
        # a macro far enough over moves it a whole octave, into the oscillator itself
        doc["Macro2"] = {"plainParams": {"kParamValue": 90.0}}
        v = self.convert(doc).values
        self.assertEqual(v["a_octave"], 3.0)                                        # 0.8 of +-4 octaves

    def test_envelopes_bend_as_serum_does(self):
        """Measured in Serum: every stage bends as (1 - e^-kx) / (1 - e^-k), straight at curve 50,
        k 2.1 at the default 66.6, +-5.4 at 75 and 25; Prism's converted curves give the same k."""
        bend = lambda x, k: x if abs(k) < 1e-6 else (1 - math.exp(-k * x)) / (1 - math.exp(-k))
        for v, k in ((50.0, 0.0), (66.6, 2.12), (75.0, 5.4), (25.0, -5.4)):
            self.assertAlmostEqual(sc.Convert.bend(v), k, delta=0.15)
            c = sc.Convert.fall_curve(v)
            g = 2.0677 + c * 6.2724
            kd = 6.9078 * 4 ** c if c >= 0 else math.copysign(math.exp(abs(g)) - 1, g)
            for x in (0.1, 0.3, 0.6):
                self.assertAlmostEqual(bend(x, kd), bend(x, k), delta=0.02)
        # an attack as Prism's rise fitted on 1 s attacks (t405): the best of a sweep at each curve
        for v, best in ((25.0, -0.45), (40.7, -0.25), (50.0, -0.05), (66.6, 0.35), (85.0, 0.5)):
            self.assertAlmostEqual(sc.Convert.rise_curve(sc.Convert, v), best, delta=0.07)
        self.assertEqual((sc.Convert.rise_curve(sc.Convert, 0.0), sc.Convert.rise_curve(sc.Convert, 100.0)), (-1.0, 1.0))

    def test_delay_as_serum_has_it(self):
        """Measured in Serum: 0.083 echoes after 500 ms, 40% feedback loses ~3 dB an echo, the
        echoes sit in a band BW octaves wide about Freq, and wet crossfades at equal power."""
        name, k, _ = sc.fx_knobs("FXDelay", {"kParamTimeL": 0.083, "kParamFeedback": 40.0, "kParamMode": 1.0}, [])
        self.assertEqual(name, "DELAY")
        self.assertAlmostEqual(k[0], sc.norm_log(500.0, 1, 2000), places=3)
        self.assertAlmostEqual(k[2] * 1.1, 0.4, places=3)            # ping-pong: once a round trip, in Prism as in Serum
        # measured on blips: the time knob lands on whole divisions; plain mode loses the feedback
        self.assertEqual([sc.delay_ms(t) for t in (0.04, 0.083, 0.141)], [250.0, 500.0, 1000.0])
        k0 = sc.fx_knobs("FXDelay", {"kParamFeedback": 40.0}, [])[1]
        self.assertAlmostEqual(k0[2] * 1.1, 0.4, places=3)
        self.assertEqual(k[4], 0.5)                                      # mode 1 bounces between the sides
        self.assertAlmostEqual(sc.space_mix(0.5), 0.5)
        self.assertLess(sc.space_mix(0.37), 0.37)

    def test_hall_wet_crossfades_as_the_delay(self):
        # t404: held chords through Hall at 10, 25, 50 and 100% wet: the tail 31, 16, 6 and 0 dB
        # under its full, the dry falling as the cosine (tail against dry: tan x sin)
        for w, db in ((0.1, -31.0), (0.25, -16.0), (0.5, -6.0)):
            th = w * math.pi / 2
            self.assertAlmostEqual(20 * math.log10(math.sin(th) ** 2), db, delta=1.5)
            m = sc.hall_mix(w)
            r = 2 * m if m <= 0.5 else 1 / (2 * (1 - m))
            self.assertAlmostEqual(r, math.tan(th) * math.sin(th), places=6)
        self.assertEqual(sc.hall_mix(1.0), 1.0)

    def test_hall_damping_darkens_as_it_rises(self):
        # t400: Serum's Hall is darker the higher its FreqB (as its plate is); Prism's DAMP follows
        k = lambda fb: sc.fx_knobs("FXReverb", {"kParamType": "kHall", "kParamFreqB": fb}, [])[1][2]
        self.assertLess(k(0.0), k(35.0))
        self.assertLess(k(35.0), k(80.0))
        self.assertAlmostEqual(k(0.0), 0.0)

    def test_each_distortion_mode_has_its_own_shaper_and_drive(self):
        # t409/t410: Serum's modes fitted to Prism's shapers at fitted DRIVEs, straight between
        def k(mode, drive):
            return sc.fx_knobs("FXDistortion", {"kParamMode": mode, "kParamDrive": drive}, [])[1]
        for mode, (shape, knots) in sc.DIST_FIT.items():
            self.assertAlmostEqual(k(mode, 50.0)[1], shape / 8)
            for x, (dd, out) in knots.items():
                self.assertAlmostEqual(k(mode, float(x))[0], dd / 36)
                self.assertAlmostEqual(k(mode, float(x))[5], sc.clamp(0.667 + out / 36, 0, 1))
            (a, (da, _)), (b, (db, _)) = sorted(knots.items())[:2]
            self.assertAlmostEqual(k(mode, (a + b) / 2)[0], (da + db) / 72)
            self.assertAlmostEqual(k(mode, 0.0)[0], 0.0)
        # Overdrive at 50 is mostly a lift (13 dB), at 100 a hard squeeze; StompBox drives before both
        self.assertGreater(k("kOverdrive", 50.0)[5], k("kTube", 50.0)[5])
        self.assertGreater(k("kStompBox", 50.0)[0], k("kOverdrive", 50.0)[0])

    def test_a_multisample_is_lifted_by_the_rest_coming_down(self):
        # t408: Serum plays a multisample 8.7 dB louder against a wavetable than Prism's samples at
        # the same LEVEL; LEVEL can't go past full, so the other sources come down and OUTPUT rises
        class C(sc.Convert):
            def __init__(self):
                self.values = {"a_level": 0.5, "b_level": 0.6, "c_level": 0.0, "sub_level": 0.4, "noise_level": 0.2}
                self.boost, self.level_gain = {"a": 10 ** (sc.MS_GAIN_DB / 20)}, {}
        c = C()
        c.make_room()
        v = c.values
        self.assertAlmostEqual(v["a_level"], 0.5)
        self.assertAlmostEqual(20 * math.log10(0.6 / v["b_level"]), sc.MS_GAIN_DB, places=3)
        self.assertAlmostEqual(20 * math.log10(0.4 / v["sub_level"]), sc.MS_GAIN_DB, places=3)
        self.assertAlmostEqual(v["out_gain"], sc.MS_GAIN_DB, places=1)
        self.assertAlmostEqual(c.level_gain["A LEVEL"], 1.0)

    def test_detune_wid_is_the_detuned_copies_level(self):
        # t406, seven copies at DETUNE 25: the copies 25, 13 and 2 dB under the middle one at 0,
        # 33 and 66, and 4 over at 100; the whole 6.5 dB quieter at 0 than at 66
        for x, db in ((0, -25.0), (33, -13.0), (66, -2.0)):
            blend, _ = sc.detune_wid(x, 7)
            self.assertAlmostEqual(20 * math.log10(2 * blend), db, delta=0.1)
        self.assertAlmostEqual(20 * math.log10(2 * sc.detune_wid(100, 7)[0]), 4.0, delta=0.1)
        self.assertAlmostEqual(sc.detune_wid(0, 7)[1], -6.5, delta=0.5)
        self.assertAlmostEqual(sc.detune_wid(66, 7)[1], 0.0, delta=0.1)

    def test_bode_range_scales_its_shift(self):
        # t406: Shift 30 moves 30 Hz at RANGE 100, 15 at 50, none at 0, 6.6 left alone
        hz = lambda q: 2000 * (2 * (sc.fx_knobs("FXBode", q, [])[1][0] - 0.5)) ** 2
        self.assertAlmostEqual(hz({"kParamShift": 30.0, "kParamRange": 100.0}), 30.0, delta=0.1)
        self.assertAlmostEqual(hz({"kParamShift": 30.0, "kParamRange": 50.0}), 15.0, delta=0.1)
        self.assertAlmostEqual(hz({"kParamShift": 30.0, "kParamRange": 0.0}), 0.0, delta=0.1)
        self.assertAlmostEqual(hz({"kParamShift": 30.0}), 6.6, delta=0.1)

    def test_a_comb_filter_gets_louder_with_var(self):
        # t406: Comb+ keeps its shape and gains 6 dB from VAR 0 to 50, 3.5 more to 100
        g = lambda v: sc.comb_gain_db("FXFilter", {"kParamType": "Comb+", "kParamVar": v})
        self.assertAlmostEqual(g(50.0) - g(0.0), 6.0, delta=0.1)
        self.assertAlmostEqual(g(100.0) - g(50.0), 3.5, delta=0.1)
        self.assertEqual(sc.comb_gain_db("FXFilter", {"kParamType": "L12", "kParamVar": 50.0}), 0.0)

    def test_space_and_vintage_open_up_and_mix_as_hall(self):
        # t406, held chords: Space and Vintage left alone ring brighter than FreqB 50 would have them
        k = lambda t: sc.fx_knobs("FXReverb", {"kParamType": t}, [])[1][2]
        self.assertAlmostEqual(k("kSpace"), 0.1)
        self.assertAlmostEqual(k("kVintage"), 0.2)
        self.assertIn("kSpace", sc.HALL_MIXED)
        self.assertIn("kVintage", sc.HALL_MIXED)

    def test_granular_randoms_cost_level_each_its_own(self):
        # t406, one at a time on sitar in the mist's osc C: direction costs most, pan least
        w = sc.GR_RANDOM_W
        self.assertGreater(w["kParamRandomDir"], w["kParamRandomOffset"])
        self.assertGreater(w["kParamRandomOffset"], w["kParamRandomPan"])
        sitar = 20.9375 * w["kParamRandomGrainLength"] + 29.6656 * w["kParamRandomOffset"] + \
            49.4408 * w["kParamRandomDir"] + 69.0789 * w["kParamRandomPan"]
        self.assertAlmostEqual(sitar, sc.GR_RANDOM_DB, delta=0.2)

    def test_delay_offsets_stretch_each_side(self):
        # t397: OFFSET L 1.5 on a quarter note puts the left at 750 ms and leaves the right at 500
        k = sc.fx_knobs("FXDelay", {"kParamTimeL": 0.083, "kParamOffsetL": 1.5}, [])[1]
        self.assertAlmostEqual(2000 ** k[0], 750, delta=2)
        self.assertAlmostEqual(2000 ** k[1], 500, delta=2)

    def test_delay_right_time_is_its_own_and_ping_pong_offsets(self):
        # LINK left off: a preset that sets only the left keeps the right at a quarter note; in
        # ping-pong OFFSET L 0.5 brings the left echo to 250 ms (t398)
        k = sc.fx_knobs("FXDelay", {"kParamTimeL": 0.141, "kParamMode": 1.0, "kParamOffsetL": 0.5}, [])[1]
        self.assertAlmostEqual(2000 ** k[0], 500, delta=2)
        self.assertAlmostEqual(2000 ** k[1], 500, delta=2)
        k = sc.fx_knobs("FXDelay", {"kParamTimeL": 0.141, "kParamLink": 1.0}, [])[1]
        self.assertAlmostEqual(2000 ** k[1], 1000, delta=2)

    def test_multiband_band_thresholds(self):
        # THRESH UD on the middle band, 100 as left alone: 30 holds it about 11 dB down (t398)
        k0 = sc.fx_knobs("FXComp", {"kParamMultiband": 1.0}, [])[1]
        k = sc.fx_knobs("FXComp", {"kParamMultiband": 1.0, "kParamThreshUD1": 30.0}, [])[1]
        self.assertAlmostEqual((k[3] - k0[3]) * 48, -11.0, delta=0.5)

    def test_a_dj_mixer_filter_is_a_low_or_high_pass_by_its_knob(self):
        name, k, _ = sc.fx_knobs("FXFilter", {"kParamType": "DJMixer", "kParamFreq": 0.25}, [])
        self.assertEqual((name, k[0]), ("FILTER", 0.0))                       # under the middle: low-pass
        self.assertAlmostEqual(k[1], sc.norm_log(20 * 1000 ** 0.5, 20, 20000))
        name, k, _ = sc.fx_knobs("FXFilter", {"kParamType": "DJMixer", "kParamFreq": 0.75}, [])
        self.assertAlmostEqual(k[0], 2 / 3)                                   # over it: high-pass
        self.assertAlmostEqual(k[1], sc.norm_log(20 * 1000 ** 0.5, 20, 20000))

    def test_a_distortions_filter_is_a_low_pass_before_or_after(self):
        # t405: PrePost 2 at Freq 0.5 cuts from about 400 Hz, 12 dB an octave, after the shaper
        _, k, where = sc.fx_knobs("FXDistortion", {"kParamDrive": 50.0, "kParamPrePost": 2.0, "kParamFreq": 0.5}, [])
        self.assertAlmostEqual(k[6], sc.norm_log(400.0, 20, 20000), places=4)
        self.assertEqual(k[7], 0.75)
        self.assertEqual(len(sc.fx_knobs("FXDistortion", {"kParamDrive": 50.0}, [])[1]), 6)   # off: no filter

    def test_routes_to_a_delays_offsets_move_its_times(self):
        _, _, where = sc.fx_knobs("FXDelay", {}, [])
        self.assertEqual((where["kParamOffsetL"], where["kParamOffsetR"]), (0, 1))

    def test_multiband_lifts_each_band_by_its_own(self):
        # BELOW band by band (astral projection: the low 0.86, the middle 0.07, the high none)
        k = sc.fx_knobs("FXComp", {"kParamMultiband": 1.0, "kParamRatioBelow0": 0.86, "kParamRatioBelow": 0.07,
                                   "kParamRatioBelow2": 0.0}, [])[1]
        self.assertEqual(len(k), 8)
        self.assertAlmostEqual(k[5], min(0.07 * sc.MB_UP, 1), places=4)
        self.assertAlmostEqual(k[6], min(0.86 * sc.MB_UP, 1) + 1 / 256, places=4)
        self.assertAlmostEqual(k[7], 1 / 256, places=4)   # past 0: the high band held to none, not F's

    def test_delay_band_and_levels_as_serum_has_them(self):
        """Measured on blips (t390): the echoes go round through a band-pass 1.6 x BW octaves wide,
        the first echo sits 2.7 dB under the crossfade's wet share and the dry comes down as the
        wet goes up; tap -> delay with its times left alone gives no echo at all."""
        def delay(**pp):
            doc = preset_doc()
            doc["FXRack0"] = {"FX": [{"FXDelay": {"plainParams": pp}, "type": 4}]}
            v = self.convert(doc).values
            n = next(i for i in range(1, 13) if sc.FX_TYPES[int(v[f"fx{i}_type"])] == "DELAY")
            return {k[len(f"fx{n}_"):]: x for k, x in v.items() if k.startswith(f"fx{n}_")}
        band = delay(kParamWet=52.63, kParamFreq=6056.46, kParamBW=3.218)
        self.assertAlmostEqual(band["wlo"], 1035, delta=15)            # Freq x Q: what a 330 Hz echo lost said
        self.assertEqual(band["whi"], 20000.0)
        narrow = delay(kParamWet=50.0, kParamFreq=2000.0, kParamBW=1.0)
        self.assertAlmostEqual(narrow["wlo"] * narrow["whi"], 2000.0 ** 2, delta=2000)
        self.assertAlmostEqual(math.log2(narrow["whi"] / narrow["wlo"]), 2 * math.log2(1 / 0.86), delta=0.05)
        open_ = delay(kParamWet=52.63)
        self.assertEqual((open_["wlo"], open_["whi"]), (20.0, 20000.0))
        w = 0.5263 * math.pi / 2
        self.assertAlmostEqual(2 * open_["mix"], math.tan(w) * math.sin(w), places=2)        # the echo against the dry
        self.assertAlmostEqual(open_["out"], 20 * math.log10(math.cos(w)), places=1)        # and the dry turned down
        tap = delay(kParamWet=52.63, kParamMode=2.0, kParamFreq=6056.46, kParamBW=3.218)
        self.assertEqual(tap["mix"], 0.0)
        self.assertAlmostEqual(tap["out"], 20 * math.log10(math.cos(w)), places=1)
        self.assertEqual(delay(kParamWet=52.63, kParamMode=2.0, kParamTimeL=0.05, kParamTimeR=0.05)["mix"], 0.0)
        self.assertAlmostEqual(20 * math.log10(2 * sc.delay_mix(0.316)), -12.1, delta=0.5)   # 32% wet: the first echo that far under the dry
        self.assertEqual([sc.delay_ms(t) for t in (0.04, 0.06, 0.07, 0.083, 0.141)], [250.0, 250.0, 500.0, 500.0, 1000.0])

    def test_chorus_as_serum_has_it(self):
        """Measured in Serum: its chorus's wet falls 12 dB an octave above Filt (about 1 kHz left
        alone): Prism's chorus TONE; and WET eases in and out of an equal-power crossfade."""
        doc = preset_doc()
        doc["FXRack0"] = {"FX": [{"FXChorus": {"plainParams": {"kParamWet": 50.0}}, "type": 3}]}
        v = self.convert(doc).values
        n = next(i for i in range(1, 13) if sc.FX_TYPES[int(v[f"fx{i}_type"])] == "CHORUS")
        self.assertEqual(v[f"fx{n}_whi"], 20000.0)                       # the slot's cut left open
        self.assertAlmostEqual(500 * 40 ** v[f"fx{n}_e"], 1000.0 * sc.CHORUS_FILT, delta=2)
        self.assertAlmostEqual(v[f"fx{n}_mix"], 0.5, places=3)           # half way: dry and wet alike,
        self.assertAlmostEqual(v[f"fx{n}_out"], -3.01, places=1)         # each 3 dB down
        mix, db = sc.chorus_mix(0.9035)                                  # t396: the dry 26 dB down
        self.assertAlmostEqual(20 * math.log10(2 * (1 - mix)) + db, -26.0, delta=3.5)

    def test_sfz_paths_with_double_slashes_and_route_spans(self):
        r = sc.sfz_regions("// a comment\n<region> sample=RDE88_V Samples//XFRde88 V1 A-1.flac lokey=1")
        self.assertEqual(r[0]["sample"], "RDE88_V Samples//XFRde88 V1 A-1.flac")
        # measured: a route spans its destination's range; bipolar spans it centred (half a way)
        doc = preset_doc()
        doc["Macro0"] = {"plainParams": {"kParamValue": 50.0}}
        doc["ModSlot20"] = {"source": [25, 0], "destModuleTypeString": "Oscillator", "destModuleID": 0,
                            "destModuleParamID": 5, "destModuleParamName": "kParamFine",
                            "plainParams": {"kParamAmount": 100.0}}
        doc["ModSlot21"] = {"source": [2, 0], "destModuleTypeString": "VoiceFilter", "destModuleID": 0,
                            "destModuleParamID": 3, "destModuleParamName": "kParamFreq",
                            "plainParams": {"kParamAmount": 40.0, "kParamBipolar": 1.0}}
        doc["VoiceFilter0"] = {"plainParams": {"kParamEnable": 1.0}}
        r = {(x[0], x[1]): x[2] for x in self.routes(self.convert(doc).values)}
        self.assertAlmostEqual(r[("MACRO 1", "A PITCH")], round(200 / 4800, 4), places=4)   # 200 cents a full route
        # a volume route adds under the knob's square root: from nothing, the route squared
        doc2 = preset_doc()
        doc2["Oscillator0"]["plainParams"] = {"kParamVolume": 0.0}
        doc2["ModSlot22"] = {"source": [2, 0], "destModuleTypeString": "Oscillator", "destModuleID": 0,
                             "destModuleParamID": 1, "destModuleParamName": "kParamVolume",
                             "plainParams": {"kParamAmount": 60.0}}
        v2 = self.convert(doc2).values
        k = next(i for i in range(1, 33) if sc.P_DESTS[int(v2[f"mod{i}_dest"])] == "A LEVEL" and sc.P_SOURCES[int(v2[f"mod{i}_source"])] == "ENV 1")
        self.assertAlmostEqual(v2[f"mod{k}_amount"], 0.36, places=3)
        self.assertEqual(v2[f"mod{k}_curve"], sc.ENV_LEVEL_CURVE)   # an envelope: power 2.8 (t229, t230)
        doc["Macro1"] = {"plainParams": {"kParamValue": 0.78125}}       # under 1%: not 78%
        self.assertAlmostEqual(self.convert(doc).values["macro2"], 0.0078125)
        self.assertTrue(any(k[0] == "ENV 1" for k in r))

    def test_round_four_filters_and_effects(self):
        """Measured in Serum (t99-t115): where filter types land, the FX filter's default slope, the
        frequency shifter's split, the phaser's width and a dotted LFO."""
        self.assertEqual(sc.filter_type("DirtyMg")[0], sc.FILTER_TYPES.index("LADDER"))
        self.assertEqual(sc.filter_type("Phase24P")[0], sc.FILTER_TYPES.index("NOTCH"))
        self.assertEqual([sc.cutoff_scale(t) for t in ("H18", "HP12", "DirtyMg", "Phase24P", "MgL6")],
                         [0.65, 0.65, 0.5, 1.5, 1.0])
        self.assertEqual(sc.fx_knobs("FXFilter", {}, [])[1][4], 0.0)                     # 6 dB an octave
        self.assertEqual(sc.fx_knobs("FXFilter", {"kParamType": "MgL12"}, [])[1][4], 0.5)
        name, k, _ = sc.fx_knobs("FXBode", {"kParamShift": 30.0}, [])
        hz = 2000 * ((k[0] - 0.5) * 2) ** 2
        self.assertEqual(name, "FREQ SHIFT")
        self.assertAlmostEqual(hz, 6.57, places=1)
        self.assertEqual(k[2], 1.0)                                                       # the sides mirrored
        self.assertAlmostEqual(sc.fx_knobs("FXPhaser", {}, [])[1][5], 100 / 180)       # the sides 100 degrees apart

    def test_flanger_and_phaser_follow_their_settings(self):
        name, k, where = sc.fx_knobs("FXFlanger", {}, [])
        self.assertEqual(name, "FLANGER")
        # left alone: 0.08 Hz, between 0.1 and 3.6 ms, a fifth fed back, the sides half a cycle apart
        self.assertAlmostEqual(k[0], sc.norm_log(0.08, 0.02, 5), places=3)
        self.assertAlmostEqual(0.1 + 9.9 * k[3], 0.1, places=2)
        self.assertAlmostEqual(5 * k[1], 3.5, places=2)
        self.assertAlmostEqual((k[2] - 0.5) * 1.9, 0.2, places=2)
        self.assertEqual(k[4], 1.0)
        still = sc.fx_knobs("FXFlanger", {"kParamDepth": 0.0, "kParamRate": 2.0, "kParamWidth": 270.0, "kParamFeedback": 90.0}, [])[1]
        self.assertAlmostEqual(0.1 + 9.9 * still[3], 1.5, places=2)                       # no DEPTH: held at 1.5 ms
        self.assertEqual((still[1], still[4]), (0.0, 0.5))                                # 270 degrees is 90 the other way
        self.assertAlmostEqual(still[0], sc.norm_log(2.0, 0.02, 5), places=3)
        self.assertAlmostEqual((still[2] - 0.5) * 1.9, 0.9, places=2)
        # all wet is the dry and the copy alike, 3 dB down; at half the copy is a sixth of the dry
        mix, db = sc.flanger_mix(1.0)
        self.assertAlmostEqual(mix, 0.5), self.assertAlmostEqual(db, -3.01, places=2)
        self.assertAlmostEqual(2 * sc.flanger_mix(0.5)[0], 0.17, delta=0.01)
        self.assertEqual(sc.flanger_mix(0.0), (0.0, 0.0))
        name, k, _ = sc.fx_knobs("FXPhaser", {"kParamFeedback": 90.0, "kParamNumPoles": 12.0, "kParamFreq": 200.0,
                                              "kParamDepth": 0.0, "kParamRate": 2.0, "kParamWidth": 180.0}, [])
        self.assertEqual((name, k[1], k[2], k[5]), ("PHASER", 0.0, 0.9, 1.0))
        self.assertEqual(2 + 2 * round(k[4] * 15), 24)                                    # twice POLES first-order stages
        self.assertAlmostEqual(100 * 80 ** k[3], 200 * 2.2, delta=1)                      # the centre over FREQ
        two = sc.fx_knobs("FXPhaser", {"kParamNumPoles": 2.0, "kParamFreq": 400.0}, [])[1]
        self.assertEqual(2 + 2 * round(two[4] * 15), 4)
        self.assertAlmostEqual(100 * 80 ** two[3], 400 * 3.75, delta=2)
        rest = sc.fx_knobs("FXPhaser", {}, [])[1]                                         # left alone: 4 poles about 1.3 kHz
        self.assertEqual(2 + 2 * round(rest[4] * 15), 8)
        self.assertAlmostEqual(100 * 80 ** rest[3], 1298, delta=3)
        self.assertAlmostEqual(k[0], sc.norm_log(2.0, 0.02, 10), places=3)
        self.assertEqual(sc.fx_knobs("FXPhaser", {}, [])[1][2], 0.8)                      # 80 fed back, left alone

    def test_the_mod_wheel_where_serum_parks_it(self):
        doc = preset_doc()
        doc["Global0"] = {"plainParams": {"kParamModWheel": 50.0}}
        doc["ModSlot20"] = {"source": [1, 0], "destModuleTypeString": "Oscillator", "destModuleID": 0,
                            "destModuleParamID": 5, "destModuleParamName": "kParamFine",
                            "plainParams": {"kParamAmount": 100.0}}
        v = self.convert(doc).values
        self.assertEqual(v["mod_wheel"], 0.5)                             # the wheel where Serum parks it
        self.assertIn("MOD WHEEL", [r[0] for r in self.routes(v)])        # and its own source

    def test_sources_measured_in_round_eight(self):
        doc = preset_doc()
        fine = {"destModuleTypeString": "Oscillator", "destModuleID": 0, "destModuleParamID": 5,
                "destModuleParamName": "kParamFine"}
        doc["ModSlot20"] = {"source": [23, 0], **fine, "plainParams": {"kParamAmount": 30.0, "kParamBipolar": 1.0}}
        doc["ModSlot21"] = {"source": [24, 0], **fine, "plainParams": {"kParamAmount": 30.0, "kParamBipolar": 1.0}}
        doc["ModSlot22"] = {"source": [18, 0], **fine, "plainParams": {"kParamAmount": 30.0, "kParamBipolar": 1.0}}
        doc["ModSlot23"] = {"source": [19, 0], **fine, "plainParams": {"kParamAmount": 30.0}}
        c = self.convert(doc)
        r = [x for x in self.routes(c.values) if x[1] == "A PITCH"]
        alt = sorted(x[2] for x in r if x[0] == "ALTERNATE")
        self.assertEqual(len(alt), 2)
        self.assertAlmostEqual(alt[0], -alt[1])                           # 24 is 23 turned over
        held = [x for x in r if x[0].startswith("MACRO")]                 # 18 bipolar sits a swing down
        self.assertEqual(len(held), 1)
        self.assertEqual(c.values[f"macro{held[0][0].split()[1]}"], 0.0)
        self.assertEqual(len(r), 3)                                       # 19, plain from rest: nothing

    def test_band_and_mid_side_splitters(self):
        util = {"FXUtils": {"plainParams": {"kParamLevelOut": 0.0}}, "type": 12}
        doc = preset_doc()
        doc["FXRack0"] = {"FX": [{"FXSplit": {"plainParams": {"kParamFreq": 500.0, "kParamModuleCount2": 1.0}}, "type": 13},
                                 util, {"FXChorus": {"plainParams": {}}, "type": 3}]}
        v = self.convert(doc).values
        places = [sc.PLACES[int(v[f"fx{i}_place"])] for i in range(1, 13) if v[f"fx{i}_type"]]
        self.assertEqual(places, ["MID", "MAIN"])               # band 2 is Prism's MID; then the whole again
        self.assertEqual((v["split_low"], v["split_high"]), (500.0, 16000.0))
        doc["FXRack0"]["FX"][0] = {"FXSplitMS": {"plainParams": {"kParamModuleCount1": 1.0}}, "type": 15}
        v = self.convert(doc).values
        self.assertEqual([sc.PLACES[int(v[f"fx{i}_place"])] for i in range(1, 13) if v[f"fx{i}_type"]], ["M", "MAIN"])

    def test_ring_mod_filter(self):
        doc = preset_doc()
        doc["VoiceFilter0"] = {"plainParams": {"kParamEnable": 1.0, "kParamType": "RM", "kParamFreq": 0.3, "kParamVar": 67.0}}
        v = self.convert(doc).values
        self.assertEqual(sc.FILTER_TYPES[int(v["f1_type"])], "RING")
        self.assertEqual(v["f1_var"], 0.0)                      # VAR does nothing to Serum's
        self.assertEqual(sc.filter_type("RMT"), (0, False))

    def test_round_eleven_effect_level_and_reverb_types(self):
        # an effect's LEVEL is (2 x level) squared (t161-t164)
        self.assertAlmostEqual(sc.fx_level_db(0.375), -5.0, delta=0.01)
        self.assertAlmostEqual(sc.fx_level_db(0.75), 7.04, delta=0.01)
        self.assertEqual(sc.fx_level_db(0.0), -24.0)            # silent: Prism's bottom
        # reverb types: Space is short and mono, Vintage 2.3 s; a set Delay keeps the old mapping
        space = sc.fx_knobs("FXReverb", {"kParamType": "kSpace", "kParamSize": 50.0}, [])[1]
        self.assertAlmostEqual(space[1], sc.norm_log(1.14, 0.3, 20), places=4)   # Delay left alone: 1.1 s
        self.assertAlmostEqual(sc.reverb_rt("kSpace", {"kParamDelay": 90.0, "kParamSize": 50.0}), 2.52, places=2)
        self.assertAlmostEqual(sc.reverb_rt("kHall", {"kParamDelay": 100.0}), 12.3, places=1)   # t399: 11.6 s heard
        self.assertAlmostEqual(sc.reverb_rt("kVintage", {"kParamDelay": 250.0, "kParamSize": 50.0}), 2.5)   # Delay does nothing
        self.assertEqual(space[4], 0.0)
        hall = sc.fx_knobs("FXReverb", {"kParamType": "kHall", "kParamSize": 40.0}, [])[1]
        # Hall's decay is Delay's (left alone 3.0 s), Size 40 shortening it a little (t399, t404)
        self.assertAlmostEqual(hall[1], sc.norm_log(2.8 * 1.08 * sc.HALL_SIZE_RT ** 0.2, 0.3, 20), places=3)
        vint = sc.fx_knobs("FXReverb", {"kParamType": "kVintage", "kParamSize": 50.0, "kParamDelay": 30.0}, [])[1]
        self.assertAlmostEqual(vint[1], sc.norm_log(2.5, 0.3, 20), places=4)   # 2.5 s whatever Delay says
        # source 59 is a third note random
        self.assertEqual(sc.SRC_RANDOM[59], "NOTE RANDOM")

    def test_effect_controls_that_now_route(self):
        doc = preset_doc()
        doc["FXRack0"] = {"FX": [{"FXChorus": {"plainParams": {"kParamWet": 50.0}}, "type": 3},
                                 {"FXDistortion": {"plainParams": {"kParamDrive": 30.0}}, "type": 9}]}
        for i, (param, kind, idx) in enumerate((("kParamFilt", "FXChorus", 0), ("kParamDrive", "FXDistortion", 1))):
            doc[f"ModSlot{i}"] = {"source": [2, 0], "destModuleTypeString": kind, "destModuleID": idx,
                                  "destModuleParamID": 0, "destModuleParamName": param,
                                  "destModuleIndex": idx, "plainParams": {"kParamAmount": 50.0}}
        dests = [r[1] for r in self.routes(self.convert(doc).values)]
        self.assertTrue(any(d.endswith("WET HI") for d in dests), dests)
        self.assertTrue(any(d.endswith(" A") and d.startswith("FX") for d in dests), dests)

    def test_a_part_wet_widener_and_the_bus_return(self):
        doc = preset_doc()
        doc["FXRack0"] = {"FX": [{"FXUtils": {"plainParams": {"kParamWet": 32.0, "kParamWidth": 300.0}}, "type": 12}]}
        v = self.convert(doc).values
        n = next(i for i in range(1, 13) if sc.FX_TYPES[int(v[f"fx{i}_type"])] == "UTILITY")
        self.assertEqual(v[f"fx{n}_mix"], 1.0)                           # folded into one whole-wet width
        self.assertAlmostEqual(v[f"fx{n}_b"], round((0.68 + 0.32 * 3.0) / 2, 4))
        self.assertEqual(v["bus_return"], 1.0)                           # Serum's buses feed its main rack

    def test_eq_bands_as_serum_has_them(self):
        """Measured in Serum: type 0 is a shelf, 1 a bell, 2 a cut (12 dB an octave, -3 dB at its
        frequency); left alone the bands sit near 280 Hz and 2 kHz."""
        name, k, _ = sc.fx_knobs("FXEQ", {"kParamType1": 2.0, "kParamFreq1": 400.0, "kParamGain2": -24.0}, [])
        self.assertEqual(name, "EQ")
        self.assertAlmostEqual(k[0], sc.norm_log(200.0, 20, 20000))      # the cut as a shelf an octave lower
        self.assertEqual((k[1], k[2]), (0.0, 0.0))                       # all the way down, a shelf
        self.assertAlmostEqual(k[3], sc.norm_log(2000.0, 20, 20000))
        self.assertAlmostEqual(k[4], 0.0)
        _, k, _ = sc.fx_knobs("FXEQ", {"kParamType2": 1.0, "kParamGain2": 6.0, "kParamReso2": 50.0}, [])
        self.assertGreater(k[5], 0.0)                                    # a bell has a Q

    def test_envelope_sources_count_from_the_amp_envelope(self):
        """Measured in Serum: a route from source 2 follows the amp envelope (Env0), 3 Env1;
        1 moves nothing. Every envelope's sustain is a level in dB, as the amp's."""
        c = sc.Convert.__new__(sc.Convert)
        self.assertEqual([c.src_name(s, 0) for s in (1, 2, 3, 5)], ["MOD WHEEL", "ENV 1", "ENV 2", "ENV 4"])
        doc = preset_doc()
        doc["Env1"] = {"plainParams": {"kParamSustain": 0.5}}
        self.assertAlmostEqual(self.convert(doc).values["env2_sustain"], 0.25)

    def test_sustain_width_and_table_frames_as_serum_has_them(self):
        """Measured in Serum: the amp sustain is a level in dB (0.5 is -12 dB); unison spreads every
        other copy hard left and right by default; a table plays the frame POSITION is in, unblended."""
        doc = preset_doc()
        doc["Env0"] = {"plainParams": {"kParamSustain": 0.5}}
        doc["Oscillator0"]["plainParams"]["kParamUnison"] = 4.0
        doc["Oscillator0"]["WTOsc0"] = {"plainParams": {"kParamTablePos": 256 * 0.75 / 7 * 6 / 6},
                                        "embeddedWTData": [0.0] * (2048 * 7)}
        v = self.convert(doc).values
        self.assertAlmostEqual(v["env_sustain"], 0.25)
        self.assertEqual(v["a_width"], 2.0)
        self.assertEqual(v["a_position"], 0.0)          # frame 0.75 of 7 by 0-256 cut in 7: frame 0
        doc["Oscillator0"]["WTOsc0"]["plainParams"]["kParamTablePos"] = 256 * 5.5 / 6
        self.assertEqual(self.convert(doc).values["a_position"], 1.0)   # frame 6.4: the last

    def test_lfos_and_noise(self):
        doc = preset_doc()
        doc["LFO2"] = {"plainParams": {"kParamType": "Lorenz"}}       # Serum counts from 0
        doc["LFO3"] = {"plainParams": {"kParamRate": 1.0}, "curveData": {"xVals": [0.0, 1.0], "yVals": [0.0, 1.0]}}
        doc["Oscillator3"] = {"plainParams": {"kParamEnable": 1.0, "kParamVolume": 0.5},
                              "NoiseOsc3": {"embeddedNoiseData": [[0.1, -0.1] * 50], "sampleRate": 44100}}
        c = self.convert(doc)
        v = c.values
        self.assertEqual(v["lfo3_shape"], 8)
        self.assertEqual(v["lfo4_shape"], 7)
        self.assertEqual(c.lfo_shapes[4][0], 1.0)
        self.assertEqual(v["lfo4_sync"], sc.DIVISION_BEATS.index(8))     # synced 1: two bars (8 beats, measured)
        self.assertEqual((v["noise_type"], v["noise_level"]), (1.0, 0.5))
        self.assertEqual(len(c.noise[0]), 100)

    def test_noise_warps_are_gentle_fm_from_the_noise(self):
        doc = preset_doc()
        doc["Oscillator0"]["WTOsc0"]["plainParams"] = {"kParamTablePos": 128.0, "kParamWarp2": 0.4,
                                                       "kParamWarpMenu2": "kPD_NOISE"}
        v = self.convert(doc).values
        self.assertEqual((v["a_warp2_mode"], v["a_warp_src"]), (float(sc.WARPS.index("FM")), 4.0))
        self.assertAlmostEqual(v["a_warp2"], 0.4 * sc.NOISE_WARP)

    def test_envelope_swept_self_pd_and_noise_warps_move_gently(self):
        doc = preset_doc()
        # warp menus set with the knobs at nothing: the envelope routes to them do the sweeping
        doc["Oscillator0"]["WTOsc0"]["plainParams"] = {"kParamTablePos": 128.0, "kParamWarpMenu": "kSelfPD",
                                                       "kParamWarpMenu2": "kPD_NOISE"}
        doc["ModSlot20"] = {"source": [2, 0], "destModuleTypeString": "WTOsc", "destModuleID": 0,
                            "destModuleParamName": "kParamWarp", "plainParams": {"kParamAmount": 40.0}}
        doc["ModSlot21"] = {"source": [2, 0], "destModuleTypeString": "WTOsc", "destModuleID": 0,
                            "destModuleParamName": "kParamWarp2", "plainParams": {"kParamAmount": 40.0}}
        v = self.convert(doc).values
        self.assertEqual(v["a_warp_mode"], float(sc.WARPS.index("SELF FM")))   # not bend: the menu stands
        r = self.routes(v)
        self.assertIn(("ENV 1", "A WARP", round(0.4 * 0.5 * sc.SELF_PD, 4), "OFF"), r)
        self.assertIn(("ENV 1", "A WARP 2", round(0.4 * 0.5 * sc.NOISE_ROUTE, 4), "OFF"), r)

    def test_samples_and_multisamples_from_your_serum_folder(self):
        lib = self.dir / "Serum 2"
        for rel in ("Samples/Strings.wav", "Wurli Samples/W C2.wav", "Wurli Samples/W C4.wav"):
            sc.write_table(lib / rel, [math.sin(2 * math.pi * 261.6 * i / 44100) * 0.5 for i in range(4410)], 0)
        doc = preset_doc()
        doc["Oscillator2"] = {"plainParams": {"kParamEnable": 1.0, "kParamType": "kOsc_Sample", "kParamVolume": 0.5,
                                              "kParamLoopStart": 20.0, "kParamLoopEnd": 80.0, "kParamRandomStart": 10.0},
                              "SampleOsc2": {"samplePathRelative": "Samples/Strings.wav"}}
        doc["Oscillator1"] = {"plainParams": {"kParamEnable": 1.0, "kParamType": "kOsc_MultiSample", "kParamVolume": 0.5},
                              "MultiSampleOsc1": {"embedded_sfz": "<region> hikey=50 pitch_keycenter=36 sample=Wurli Samples/W C2.wav\n"
                                                                  "<region> lokey=51 hikey=62 sample=Wurli Samples/W C4.wav\n"   # no keycenter: SFZ says 60
                                                                  "<region> lokey=63 pitch_keycenter=65 sample=Wurli Samples/W C4.wav\n"}}
        c = self.convert(doc, [lib])
        v = c.values
        # loop points but no loop mode: it plays once, as Serum's does (t399), the points kept
        self.assertEqual((v["c_type"], v["c_loop"], v["c_loop_start"], v["c_loop_end"], v["c_smp_random"]),
                         (1.0, 0.0, 0.2, 0.8, 0.1))
        self.assertEqual([(z["root"], z["lo"], z["hi"]) for z in c.samples["b"]], [(36, 0, 50), (60, 51, 62), (65, 63, 127)])
        out = self.dir / "out"
        write_preset(self.dir / "s.SerumPreset", doc)
        (name, jp, notes), = sc.convert_all([self.dir / "s.SerumPreset"], out, [lib], defaults=self.defaults,
                                           log=lambda *_: None, balance=False)
        d = json.loads(jp.read_text())
        self.assertEqual(d["samples"]["c"][0]["path"], "samples/Strings.wav")
        self.assertEqual(d["samples"]["c"][0]["root"], 60)              # Serum: middle C without a baseNote (t128)
        self.assertTrue((out / d["samples"]["b"][1]["path"]).is_file())
        # a multisample plays as if its loudest region peaked at full (t400): these peak at half
        self.assertAlmostEqual(sounds.load(out / d["samples"]["b"][0]["path"]).peak, 1.0, places=2)
        self.assertEqual(d["samples"]["c"][0]["path"], "samples/Strings.wav")   # a plain sample as it is

    def test_the_halls_dry_falls_as_serums(self):
        # t404: Prism keeps the dry whole to the middle of its MIX; Serum's falls as the cosine
        for w in (0.1, 0.25, 0.5):
            self.assertAlmostEqual(sc.hall_out(w), 20 * math.log10(math.cos(w * math.pi / 2)), places=6)
        self.assertEqual(sc.hall_out(1.0, -2.0), -2.0)
        self.assertAlmostEqual(sc.hall_out(0.8), 20 * math.log10(math.sin(0.4 * math.pi) ** 2), places=6)

    def test_a_multisamples_own_release_cuts_it_off_through_fall(self):
        lib = self.dir / "Serum 2"
        sc.write_table(lib / "Keys/K C3.wav", [math.sin(2 * math.pi * 261.6 * i / 44100) * 0.5 for i in range(4410)], 0)
        doc = preset_doc()
        doc["Env0"] = {"plainParams": {"kParamRelease": 1.0}}
        doc["Oscillator1"] = {"plainParams": {"kParamEnable": 1.0, "kParamType": "kOsc_MultiSample", "kParamVolume": 0.5},
                              "MultiSampleOsc1": {"embedded_sfz": "<group> ampeg_release=0.7\n<region> sample=Keys/K C3.wav\n",
                                                  "plainParams": {"kParamEnvOverride": 1.0, "kParamEnvRelease": 0.2}}}
        v = self.convert(doc, [lib]).values
        r = self.routes(v)
        self.assertIn(("FALL", "B LEVEL"), [x[:2] for x in r])         # the panel's 0.2 s, over the amp's 1 s
        self.assertAlmostEqual(v["fall_time"], 200.0)
        doc["Oscillator1"]["MultiSampleOsc1"].pop("plainParams")     # no override: the SFZ's 0.7 s
        v = self.convert(doc, [lib]).values
        self.assertAlmostEqual(v["fall_time"], 700.0)
        doc["Env0"] = {"plainParams": {"kParamRelease": 0.5}}        # the amp lets go first: nothing to cut
        v = self.convert(doc, [lib]).values
        self.assertNotIn("FALL", [x[0] for x in self.routes(v)])

    def test_a_route_scaled_by_a_resting_source(self):
        doc = preset_doc()
        for k_ in range(7):
            doc.pop(f"ModSlot{k_}", None)
        base = {"destModuleTypeString": "Oscillator", "destModuleID": 0, "destModuleParamName": "kParamFine",
                "destModuleParamID": 5, "plainParams": {"kParamAmount": 100.0, "kParamBipolar": 1.0}}
        doc["ModSlot0"] = {**base, "source": [6, 18]}      # measured (t259): an aux at rest silences it
        self.assertEqual(self.routes(self.convert(doc).values), [])
        doc["ModSlot0"] = {**base, "source": [6, 38]}      # (t261) one at full leaves it whole
        self.assertEqual([(r[0], r[3]) for r in self.routes(self.convert(doc).values)], [("LFO 1", "OFF")])

    def test_a_route_to_an_octave_switch_lands_on_whole_octaves(self):
        # warped legato chord: an LFO 55% on B's octave is 2 octaves in Serum (a switch), not 2.2
        doc = preset_doc()
        for k_ in range(7):
            doc.pop(f"ModSlot{k_}", None)
        doc["ModSlot0"] = {"destModuleTypeString": "Oscillator", "destModuleID": 1, "destModuleParamName": "kParamOctave",
                           "destModuleParamID": 3, "source": [6, 0],
                           "plainParams": {"kParamAmount": 55.47, "kParamBipolar": 1.0}}
        r = [x for x in self.routes(self.convert(doc).values) if x[1] == "B PITCH"]
        self.assertEqual(len(r), 1)
        self.assertAlmostEqual((r[0][2] * 48) % 12, 0.0, places=3)

    def test_a_routes_drawn_curve_bends_it_as_serum_does(self):
        self.assertAlmostEqual(sc.route_bend(0.5, 0.5), 0.5)
        k = 5 * math.log(0.604 / 0.396)                     # measured: k 2.2 at 0.604, slow first
        self.assertAlmostEqual(sc.route_bend(0.5, 0.604), (math.exp(k / 2) - 1) / (math.exp(k) - 1))
        self.assertLess(sc.route_bend(0.5, 0.85), 0.05)
        self.assertGreater(sc.route_bend(0.5, 0.2), 0.9)
        doc = preset_doc()
        for k_ in range(7):
            doc.pop(f"ModSlot{k_}", None)
        doc["ModSlot0"] = {"source": [3, 0], "destModuleTypeString": "Oscillator", "destModuleID": 0,
                           "destModuleParamName": "kParamFine", "destModuleParamID": 5,
                           "flex": [{"curveVals": [0.604, 0.5], "numPoints": 1, "xVals": [0.0, 1.0], "yVals": [1.0, 0.0]}, {}],
                           "plainParams": {"kParamAmount": 50.0, "kParamMainCurveData": 1.0}}
        v = self.convert(doc).values
        self.assertLess(v["mod1_curve"], -0.3)            # a power near 2 (Prism's CURVE -0.5 is 2)

    def test_a_plates_low_cut_damping_and_width(self):
        k = sc.fx_knobs("FXReverb", {"kParamSize": 50.0}, [])[1]
        self.assertAlmostEqual(k[1], sc.norm_log(7.0, 0.3, 20), places=4)   # rings 7 s at Size 50
        small = sc.fx_knobs("FXReverb", {"kParamSize": 25.0}, [])[1]
        self.assertAlmostEqual(small[1], sc.norm_log(1.45, 0.3, 20), places=4)   # and 1.45 s at 25
        self.assertAlmostEqual(k[2], 0.0)                 # FreqB unset: open
        self.assertAlmostEqual(k[4], 0.12)                # Width unset: narrow
        k = sc.fx_knobs("FXReverb", {"kParamSize": 50.0, "kParamFreqB": 66.0, "kParamWidth": 39.0}, [])[1]
        self.assertGreater(k[2], 0.5)
        self.assertGreater(k[4], 0.2)
        doc = preset_doc()
        doc["FXRack0"] = {"FX": [{"FXReverb": {"plainParams": {"kParamWet": 100.0, "kParamFreq": 56.6}}, "type": 6}]}
        v = self.convert(doc).values
        self.assertAlmostEqual(v["fx1_wlo"], 20 * 2700 ** 0.566, delta=5)   # the wet's steep low cut, near 1.7 kHz

    def test_routes_from_macros_add_up_under_a_volumes_square_root(self):
        doc = preset_doc()
        doc["Oscillator1"] = {"plainParams": {"kParamEnable": 1.0, "kParamVolume": 0.0}}
        doc["Macro0"] = {"plainParams": {"kParamValue": 40.0}}
        doc["Macro1"] = {"plainParams": {"kParamValue": 20.0}}
        for k in range(7):
            doc.pop(f"ModSlot{k}", None)
        for k, src in enumerate((25, 26)):
            doc[f"ModSlot{k}"] = {"source": [src, 0], "destModuleTypeString": "Oscillator", "destModuleID": 1,
                                  "destModuleParamName": "kParamVolume", "plainParams": {"kParamAmount": 100.0}}
        v = self.convert(doc).values
        got = sum(a * v[f"macro{int(s.split()[1])}"] for s, d, a, *_ in self.routes(v) if d == "B LEVEL")
        self.assertAlmostEqual(got, (0.4 + 0.2) ** 2, places=3)    # (0.4 + 0.2) squared, not 0.4^2 + 0.2^2

    def test_granular_and_spectral_oscillators_come_over_as_prisms(self):
        lib = self.dir / "Serum 2"
        sc.write_table(lib / "Samples/Choir.wav", [math.sin(2 * math.pi * 261.6 * i / 44100) * 0.5 for i in range(44100)], 0)
        doc = preset_doc()
        doc["Oscillator2"] = {"plainParams": {"kParamEnable": 1.0, "kParamType": "kOsc_Granular", "kParamVolume": 0.5,
                                              "kParamPosition": 40.0, "kParamManualPositionMode": 1.0},
                              "GranularOsc2": {"samplePathRelative": "Samples/Choir.wav",   # as Serum 2 stores them
                                               "plainParams": {"kParamGrainLength": 0.1, "kParamDensity": 20.0,
                                                               "kParamRandomOffset": 30.0, "kParamRandomPan": 70.0}}}
        doc["Oscillator1"] = {"plainParams": {"kParamEnable": 1.0, "kParamType": "kOsc_Spectral", "kParamVolume": 0.5,
                                              "kParamStart": 25.0, "kParamScanRate": 50.0},
                              "SpectralOsc1": {"samplePathRelative": "Samples/Choir.wav",
                                               "plainParams": {"kParamWarp": 0.5, "kParamWarpMenu": "kDistTube",
                                                               "kParamWarp2": 0.5, "kParamWarpMenu2": "kShepardFilt"}}}
        c = self.convert(doc, [lib])
        v = c.values
        self.assertEqual((v["c_type"], v["b_type"]), (2.0, 2.0))   # Serum's spectral: long dense grains (t312-t314)
        self.assertAlmostEqual(v["c_position"], 0.4)
        self.assertAlmostEqual(v["c_blend"], 0.3)
        self.assertAlmostEqual(v["c_width"], 0.7)
        self.assertAlmostEqual(v["c_warp"], 2 * sc.norm_log(100, 10, 500) - 1, places=4)   # 0.1 s
        self.assertAlmostEqual(v["c_warp2"], 2 * sc.norm_log(20, 2, 200) - 1, places=4)    # 20 a second
        self.assertEqual([len(c.samples[w]) for w in "bc"], [1, 1])
        self.assertAlmostEqual(v["b_position"], 0.25)                                       # where its scan starts
        self.assertEqual((v["b_warp"], v["b_warp2"], v["b_level"]), (0.4, 0.8, 1))   # 7 dB up, to the top
        self.assertEqual((v["b_scan"], v["c_scan"]), (0.5, 0.0))   # B scans at half speed; C's position is manual
        self.assertIn("osc B: the spectral warps left out", c.notes)
        doc["Oscillator1"]["plainParams"]["kParamLoopMode"] = "kPingPong"   # Serum's FWD/REV LOOP
        doc["Oscillator2"]["plainParams"]["kParamLoopMode"] = "kForward"
        v = self.convert(doc, [lib]).values
        self.assertEqual((v["b_loop"], v["c_loop"]), (2.0, 1.0))

    def test_serum_2_pitch_and_coarse_pitch(self):
        doc = preset_doc()
        doc["Oscillator1"]["plainParams"].update({"kParamOctave": 0.0, "kParamPitch": 7.0})
        doc["Oscillator2"] = {"plainParams": {"kParamEnable": 1.0, "kParamVolume": 0.5, "kParamCoarsePit": -15.25},
                              "WTOsc2": {"plainParams": "default", "relativePathToWT": "Analog/SawRounded.wav"}}
        v = self.convert(doc).values
        self.assertEqual((v["b_octave"], v["b_semi"], v["b_fine"]), (1.0, -5.0, 0.0))   # a fifth up
        self.assertEqual((v["c_octave"], v["c_semi"]), (-1.0, -3.0))                       # -15.25: an octave and 3
        self.assertAlmostEqual(v["c_fine"], -25.0)

    def test_routes_to_grains_spectra_and_bus_sends(self):
        doc = preset_doc()
        for k in range(7):
            doc.pop(f"ModSlot{k}", None)
        for k, (kind, i, name) in enumerate((("GranularOsc", 2, "kParamDensity"), ("SpectralOsc", 1, "kParamWarp2"),
                                             ("RoutingSlot", 0, "kParamFXBus2Level"), ("Oscillator", 0, "kParamCoarsePit"))):
            doc[f"ModSlot{k}"] = {"source": [6, 0], "destModuleTypeString": kind, "destModuleID": i,
                                  "destModuleParamName": name, "plainParams": {"kParamAmount": 25.0}}
        v = self.convert(doc).values
        self.assertEqual([sc.P_DESTS[int(v[f"mod{k}_dest"])] for k in (1, 2, 3, 4)],
                         ["C WARP 2", "B WARP 2", "BUS 2 SEND", "A PITCH"])
        self.assertAlmostEqual(v["mod4_amount"], 0.5)   # coarse pitch spans 96 semitones, Prism's PITCH 48

    def test_routes_to_any_effect_knob(self):
        doc = preset_doc()
        doc["FXRack0"] = {"FX": [{"FXEQ": {"plainParams": {"kParamGain2": 3.0}}, "type": 9}]}
        for k in range(7):
            doc.pop(f"ModSlot{k}", None)
        doc["ModSlot0"] = {"source": [6, 0], "destModuleTypeString": "FXEQ", "destModuleID": 0,
                           "destModuleParamName": "kParamReso2", "plainParams": {"kParamAmount": 50.0}}
        v = self.convert(doc).values
        self.assertEqual(sc.P_DESTS[int(v["mod1_dest"])], "FX 1 F")   # the EQ's second Q

    def test_a_route_into_a_macro_moves_what_the_macro_moves(self):
        doc = preset_doc()
        for k in range(7):
            doc.pop(f"ModSlot{k}", None)
        doc["ModSlot0"] = {"source": [6, 0], "destModuleTypeString": "Macro", "destModuleID": 1,     # LFO 1 -> macro 2
                           "destModuleParamName": "kParamValue", "plainParams": {"kParamAmount": 50.0}}
        doc["ModSlot1"] = {"source": [26, 0], "destModuleTypeString": "VoiceFilter", "destModuleID": 0,  # macro 2 -> F1 res
                           "destModuleParamName": "kParamReso", "plainParams": {"kParamAmount": 80.0}}
        v = self.convert(doc).values
        routes = [(sc.P_SOURCES[int(v[f"mod{k}_source"])], sc.P_DESTS[int(v[f"mod{k}_dest"])], v[f"mod{k}_amount"])
                  for k in (1, 2)]
        self.assertEqual(routes, [("MACRO 2", "F1 RESO", 0.8), ("LFO 1", "F1 RESO", 0.4)])

    def test_effect_levels_utility_cuts_curves_and_phase(self):
        doc = preset_doc()
        doc["FXRack0"] = {"FX": [{"FXUtils": {"plainParams": {"kParamLevelOut": 0.25, "kParamHPF": 150.0,
                                                               "kParamLPF": 7845.0}}, "type": 13}]}
        for k in range(7):
            doc.pop(f"ModSlot{k}", None)
        for k, (kind, i, name) in enumerate((("FXUtils", 0, "kParamLPF"), ("Env", 2, "kParamCurve3"),
                                             ("WTOsc", 0, "kParamInitialPhase"), ("FXUtils", 0, "kParamLevelOut"))):
            doc[f"ModSlot{k}"] = {"source": [6, 0], "destModuleTypeString": kind, "destModuleID": i,
                                  "destModuleParamName": name, "plainParams": {"kParamAmount": 25.0}}
        v = self.convert(doc).values
        self.assertEqual((v["fx1_out"], v["fx1_lo"], v["fx1_hi"]), (-12.04, 150.0, 7845.0))
        self.assertEqual([sc.P_DESTS[int(v[f"mod{k}_dest"])] for k in (1, 2, 3, 4)],
                         ["FX 1 HI CUT", "ENV 3 CURVE R", "A PHASE", "FX 1 LEVEL"])

    def test_pitch_ratio_balance_and_even_odd(self):
        doc = preset_doc()
        doc["Oscillator1"]["plainParams"].update({"kParamOctave": 0.0, "kParamPitchMode": "Ratio", "kParamPitchRatio": 4.0})
        doc["Oscillator0"]["WTOsc0"]["plainParams"] = {"kParamWarp": 0.5, "kParamWarpMenu": "kEvenOdd"}
        doc["RoutingSlot2"] = {"plainParams": {"kParamRoutingDest": "kRoutingDestFilter", "kParamFilterBalance": 30.0}}
        for k in range(7):
            doc.pop(f"ModSlot{k}", None)
        doc["ModSlot0"] = {"source": [6, 0], "destModuleTypeString": "RoutingSlot", "destModuleID": 2,
                           "destModuleParamName": "kParamFilterBalance", "plainParams": {"kParamAmount": 40.0}}
        v = self.convert(doc).values
        self.assertEqual((v["b_octave"], v["b_semi"]), (2.0, 0.0))                  # times 4: two octaves
        self.assertEqual(v["a_warp_mode"], float(sc.WARPS.index("EVEN/ODD")))
        self.assertAlmostEqual(v["c_balance"], 0.3)
        self.assertEqual(sc.P_DESTS[int(v["mod1_dest"])], "C BALANCE")

    def test_routes_to_the_amp_envelope(self):
        doc = preset_doc()
        for k in range(7):
            doc.pop(f"ModSlot{k}", None)
        doc["ModSlot0"] = {"source": [16, 0], "destModuleTypeString": "Env", "destModuleID": 0,
                           "destModuleParamName": "kParamAttack", "plainParams": {"kParamAmount": 40.0}}
        doc["ModSlot1"] = {"source": [25, 0], "destModuleTypeString": "Env", "destModuleID": 0,
                           "destModuleParamName": "kParamCurve2", "plainParams": {"kParamAmount": 40.0}}
        c = self.convert(doc)
        self.assertEqual(sc.P_DESTS[int(c.values["mod1_dest"])], "AMP ATTACK")
        self.assertAlmostEqual(c.values["mod1_amount"], 0.4)
        self.assertEqual(sc.P_DESTS[int(c.values["mod2_dest"])], "AMP CURVE D")

    def test_routes_find_dry_effects_and_ones_on_the_buses(self):
        doc = preset_doc()
        doc["FXRack0"] = {"FX": [{"FXReverb": {"plainParams": {"kParamWet": 0.0}}, "type": 6}]}   # dry, opened by a route
        doc["FXRack2"] = {"FX": [{"FXDelay": {"plainParams": {"kParamWet": 40.0}}, "type": 4},
                                 {"FXChorus": {"plainParams": {"kParamWet": 50.0}}, "type": 2}]}
        doc["RoutingSlot0"] = {"plainParams": {"kParamFXBus2Level": 50.0}}
        for k in range(7):
            doc.pop(f"ModSlot{k}", None)
        doc["ModSlot0"] = {"source": [25, 0], "destModuleTypeString": "FXReverb", "destModuleID": 0,
                           "destModuleParamName": "kParamWet", "plainParams": {"kParamAmount": 60.0}}
        doc["ModSlot1"] = {"source": [26, 0], "destModuleTypeString": "FXChorus", "destModuleID": 201,  # bus 2's second
                           "destModuleParamName": "kParamWet", "plainParams": {"kParamAmount": 30.0}}
        doc["Macro0"] = {"plainParams": {"kParamValue": 50.0}}
        v = self.convert(doc).values
        kinds = [sc.FX_TYPES[int(v[f"fx{k}_type"])] for k in (1, 2, 3)]
        self.assertEqual(kinds, ["REVERB", "DELAY", "CHORUS"])
        self.assertEqual(v["fx1_mix"], 0.0)
        dests = [sc.P_DESTS[int(v[f"mod{k}_dest"])] for k in (1, 2)]
        self.assertEqual(dests, ["FX 1 MIX", "FX 3 MIX"])
        doc["Macro0"] = {"plainParams": {"kParamValue": 0.0}}   # the macro down: silent now, kept for the macro to open
        v = self.convert(doc).values
        self.assertEqual([sc.FX_TYPES[int(v[f"fx{k}_type"])] for k in (1, 2, 3)], ["REVERB", "DELAY", "CHORUS"])
        self.assertEqual(v["fx1_mix"], 0.0)
        doc["FXRack0"]["FX"] += [{"FXDelay": {"plainParams": {"kParamWet": 30.0}}, "type": 1}] * 11   # no slots to spare: it goes first
        v = self.convert(doc).values
        self.assertNotIn("REVERB", [sc.FX_TYPES[int(v[f"fx{k}_type"])] for k in range(1, 13)])

    def test_warps_from_the_sub_the_other_oscillator_and_distortions(self):
        doc = preset_doc()
        doc["Oscillator0"]["WTOsc0"]["plainParams"] = {"kParamTablePos": 128.0, "kParamWarp": 0.5,
                                                       "kParamWarpMenu": "kFM_SUB", "kParamWarp2": 0.4,
                                                       "kParamWarpMenu2": "kDistDiode1"}
        v = self.convert(doc).values
        self.assertEqual((v["a_warp_mode"], v["a_warp_src"], v["a_warp"]), (float(sc.WARPS.index("FM")), 3.0, 0.5))
        self.assertEqual(v["a_warp2_mode"], float(sc.WARPS.index("DRIVE")))
        doc["Oscillator0"]["WTOsc0"]["plainParams"] = {"kParamWarp": 0.5, "kParamWarpMenu": "kRM_OSC2"}
        v = self.convert(doc).values
        self.assertEqual((v["a_warp_mode"], v["a_warp_src"]), (float(sc.WARPS.index("RING")), 2.0))   # A's other: C
        doc["Oscillator0"]["WTOsc0"]["plainParams"] = {"kParamWarp": 0.5, "kParamWarpMenu": "kPD_OSC"}
        v = self.convert(doc).values
        self.assertEqual((v["a_warp_mode"], v["a_warp_src"]), (float(sc.WARPS.index("DEEP FM")), 1.0))   # PD by B
        self.assertAlmostEqual(v["a_warp"], 1.25 * 0.5 ** 3)                    # deepening as the knob's cube
        doc["Oscillator0"]["WTOsc0"]["plainParams"] = {"kParamWarp": 0.8, "kParamWarpMenu": "kPD_SUB",
                                                       "kParamWarpMenu2": "kPD_OSC"}
        v = self.convert(doc).values
        self.assertEqual(v["a_warp_src"], 3.0)                                  # the warp at work keeps the source
        doc = preset_doc()
        doc["Oscillator4"] = {"plainParams": {"kParamEnable": 1.0, "kParamVolume": 0.5}}
        self.assertEqual(self.convert(doc).values["sub_route"], self.convert(doc).route_of(4))
        self.assertEqual(sc.ROUTE_DEFAULT[4], "kRoutingDestDirect")             # the sub goes straight out (t381)
        doc["Oscillator0"]["WTOsc0"]["plainParams"] = {"kParamWarp": 0.5, "kParamWarpMenu": "kRM_FILT2"}
        v = self.convert(doc).values
        self.assertEqual((v["a_warp_mode"], v["a_warp_src"]), (float(sc.WARPS.index("RING")), 6.0))   # by filter 2

    def test_all_the_way_to_files_and_back_into_prism(self):
        out = self.dir / "out"
        (name, jp, notes), = sc.convert_all([self.src], out, defaults=self.defaults, log=lambda *_: None)
        doc = json.loads(jp.read_text())
        self.assertEqual(doc["module"], "prism")
        self.assertEqual(set(doc["values"]), set(self.defaults))   # every control, so it loads clean
        self.assertEqual(doc["wavetables"], {"a": "tables/pad test one A Mine.wav", "b": "tables/SawRounded (stand-in).wav"})
        self.assertIn("table 'SawRounded' not found: a stand-in drawn from its name", notes)
        self.assertEqual(sounds.wav.read(out / doc["wavetables"]["a"]).cycle, 2048)
        loud = sc.loudness(doc["values"], doc, out)
        # evened out by LEVEL, and past LEVEL at full by OUTPUT (a velocity route squared, as Serum's)
        self.assertAlmostEqual(loud, sc.LOUDNESS, delta=sc.LOUDNESS * 0.15)
        if doc["values"]["level"] < 1.0:
            self.assertEqual(doc["values"]["out_gain"], 0.0)

    def test_a_table_another_preset_embeds_is_used(self):
        other = preset_doc(presetName="key_two")
        other["Oscillator0"]["WTOsc0"]["relativePathToWT"] = "Analog/SawRounded.wav"
        write_preset(self.dir / "key_two.SerumPreset", other)
        out = self.dir / "out"
        sc.convert_all([self.src, self.dir / "key_two.SerumPreset"], out, defaults=self.defaults,
                       log=lambda *_: None, balance=False)
        doc = json.loads((out / "pad test one.json").read_text())
        self.assertEqual(doc["wavetables"]["b"], "tables/SawRounded.wav")

    def test_a_table_with_no_path_is_serums_default_saw(self):
        lib = sc.Library([])   # measured (t300, t301): a plain saw at every position
        data, flen, how, rel = lib.table({})
        self.assertEqual((how, rel, flen, len(data)), ("default", "Default", 2048, 2048))
        self.assertGreater(data[1023], 0.99)              # rises to the middle, then falls
        self.assertEqual(data[1024], -1.0)

    def test_your_serum_folder_is_searched(self):
        tables = self.dir / "Tables" / "Analog"
        tables.mkdir(parents=True)
        sc.write_table(tables / "SawRounded.wav", sc.stand_in("saw"), 2048)
        self.assertEqual(sc.Library([self.dir / "Tables"]).table({"relativePathToWT": "/Analog/SawRounded.wav"})[2], "tables")
        self.assertEqual(sc.Library([self.dir / "Tables"]).table({"relativePathToWT": "Elsewhere/SawRounded.wav"})[2], "tables")

    def test_a_limiter_clamps_at_once(self):
        slow = sc.fx_knobs("FXComp", {"kParamRatio": 1e6, "kParamAttack": 343.0}, [])[1]
        self.assertAlmostEqual(slow[2], 0.0)                         # ATTACK goes for nothing at the top of RATIO
        self.assertGreater(sc.fx_knobs("FXComp", {"kParamRatio": 4.0, "kParamAttack": 343.0}, [])[1][2], 0.9)

    def test_convolve_size_plays_the_impulse_faster(self):
        import wave
        path = self.dir / "ir.wav"
        tone = [int(8000 * math.sin(2 * math.pi * 1000 * i / 48000)) for i in range(96000)]   # two seconds at 1 kHz
        with wave.open(str(path), "wb") as w:
            w.setnchannels(1), w.setsampwidth(2), w.setframerate(48000)
            w.writeframes(struct.pack("<96000h", *tone))
        rate, chans, db = sc.shape_ir(path, 25.0)
        n = len(chans[0])
        self.assertAlmostEqual(n / 96000, 0.25 ** 0.7, delta=0.01)        # length x (SIZE / 100) ^ 0.7
        ups = sum(1 for a, b in zip(chans[0][100:-100], chans[0][101:-99]) if a < 0 <= b)
        self.assertAlmostEqual(ups / (n / 48000), 1000 / 0.25 ** 0.7, delta=40)   # and pitched up to match
        whole = sc.shape_ir(path, 100.0)
        self.assertEqual(len(whole[1][0]), 96000)
        # as loud as Serum's: the impulse at full scale, 18 dB down, against Prism's evened out (6 dB down)
        self.assertAlmostEqual(whole[2], 10 * math.log10(96000 / 2) - 12, delta=0.1)
        self.assertAlmostEqual(db, whole[2] + 10 * math.log10(0.25 ** 0.7), delta=0.2)   # shorter: that much less
        sc.write_ir(self.dir / "out.wav", rate, chans)
        with wave.open(str(self.dir / "out.wav")) as w:
            self.assertEqual((w.getnframes(), w.getsampwidth()), (n, 3))
        # DECAY under half fades it (5.1 dB a second at 10), and PREDELAY puts silence ahead
        faded = sc.shape_ir(path, 100.0, decay=10.0)[1][0]
        peak = lambda v, a: max(abs(x) for x in v[a:a + 480])
        self.assertAlmostEqual(20 * math.log10(peak(faded, 48000) / peak(faded, 0)), -5.1, delta=0.3)
        self.assertEqual(list(sc.shape_ir(path, 100.0, decay=50.0)[1][0][:2000]), list(whole[1][0][:2000]))
        # TONE tilts it (a 5 kHz impulse train's level against 200 Hz's), DAMPING takes the top sooner
        def tilt(**k):
            sp = np.abs(np.fft.rfft(sc.shape_ir(path, 100.0, **k)[1][0][:48000]))
            return 20 * math.log10(sp[4000:6000].mean() / sp[150:250].mean())
        self.assertAlmostEqual(tilt(tone=-50.0) - tilt(), -7.5, delta=1.5)
        self.assertAlmostEqual(tilt(tone=50.0) - tilt(), 10 * math.log10(1 + (270 / 200) ** 2), delta=1.0)
        self.assertAlmostEqual(tilt(damping=50.0), tilt(), delta=0.01)
        slow = sc.shape_ir(path, 100.0, damping=100.0)[1][0]
        top = lambda v, a: np.abs(np.fft.rfft(v[a:a + 4800]))[600:2000].mean()   # 6 to 20 kHz
        self.assertAlmostEqual(20 * math.log10(top(slow, 43200) / top(slow, 0)) - 20 * math.log10(top(whole[1][0], 43200) / top(whole[1][0], 0)), -4.5, delta=1.0)
        late = sc.shape_ir(path, 100.0, predelay=0.1)[1][0]
        self.assertEqual((len(late), max(abs(x) for x in late[:4800])), (96000 + 4800, 0.0))

    def test_a_unison_voice_source_holds_detune_wider(self):
        doc = preset_doc()
        doc["Oscillator0"]["plainParams"].update({"kParamDetune": 0.117, "kParamUnison": 6.0})
        plain = self.convert(doc).values["a_detune"]
        doc["ModSlot9"] = {"source": [40, 0], "destModuleTypeString": "Oscillator", "destModuleID": 0,
                           "destModuleParamName": "kParamDetune", "plainParams": {"kParamAmount": 65.8}}
        self.assertAlmostEqual(self.convert(doc).values["a_detune"], 200 * (0.117 + 0.5 * 0.658) ** 1.25, delta=0.01)
        v = self.convert(doc).values                                          # and trembling there: LFO 10, 6.3 Hz
        self.assertEqual((v["lfo10_rate"], v["lfo10_sync"]), (6.3, 0.0))
        self.assertGreater(self.convert(doc).values["a_detune"], 4 * plain)   # spiralling's: +-71 cents for +-13.5 (t385)

    def test_a_bare_reverb_rings_shorter(self):
        self.assertLess(sc.reverb_rt("kPlate", {}), sc.reverb_rt("kPlate", {"kParamSize": 50.0}))
        self.assertEqual(sc.reverb_rt("kHall", {}), sc.reverb_rt("kHall", {"kParamSize": 50.0}))


if __name__ == "__main__":
    unittest.main()
