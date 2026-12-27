# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""tools/riser_convert.py: theRiser presets as Prism."""
import json
import math
import struct
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
import riser_convert as rc  # noqa: E402
import serum_convert as sc  # noqa: E402


def tfx(vals):
    """A .tfx as theRiser writes one: a header, then each control as "d_" and a big-endian double."""
    return b"\0\0\x06T\0\0\0\x01WzootRsrtRsr" + b"".join(b"d_\0\0" + struct.pack(">d", v) + b"\0" * 4 for v in vals)


def preset(**controls):
    vals = [0.5] * len(rc.NAMES)
    for k in ("filter_noise_active", "filter_sweep_active", "filter_chord_active", "master_low_cut",
              "pumper_depth", "distortion_start_value", "distortion_end_value", "reverb_mix", "delay_mix"):
        vals[rc.NAMES.index(k)] = 0.0
    for name, x in controls.items():
        vals[rc.NAMES.index(name)] = x
    return vals


class RiserConvert(unittest.TestCase):
    def setUp(self):
        self.dir = Path(tempfile.mkdtemp())

    def convert(self, vals, **kw):
        p = self.dir / "01_Test_Sweep.tfx"
        p.write_bytes(tfx(vals))
        name, jp, notes = rc.convert(p, self.dir / "out", **kw)
        return name, json.loads(jp.read_text()), notes

    def routes(self, v):
        return [(sc.P_SOURCES[int(v[f"mod{k}_source"])], sc.P_DESTS[int(v[f"mod{k}_dest"])], v[f"mod{k}_amount"],
                 v[f"mod{k}_curve"]) for k in range(1, 65) if v[f"mod{k}_source"]]

    def test_reads_the_controls_in_order(self):
        p = self.dir / "x.tfx"
        p.write_bytes(tfx([i / 130 for i in range(130)]))
        self.assertEqual(rc.read_tfx(p)[17], 17 / 130)
        self.assertEqual(len(rc.NAMES), 130)
        self.assertEqual(rc.NAMES[15], "noise_gain_start_value_db")

    def test_units_read_as_the_plugin_shows_them(self):
        self.assertAlmostEqual(20 * math.log10(rc.gain(0.5)), 0.0, delta=0.05)   # 0 dB half way
        self.assertAlmostEqual(20 * math.log10(rc.gain(1.0)), 12.0, delta=0.05)
        self.assertAlmostEqual(rc.filter_hz(0.5), 548, delta=1)
        self.assertAlmostEqual(rc.sweep_hz(0.9), 5490, delta=10)
        self.assertEqual(rc.pick(rc.FILTER_MODES, 0.0), "LOW 24")
        self.assertEqual(rc.pick(rc.MODES, 0.34), "SawMulti")
        # a level knob straight from 0 rises as its square: the fitted curve bends the route
        self.assertLess(rc.fit_curve(rc.gain, 0.0, 1.0, 0.5), -0.3)

    def test_begin_close_and_curve_become_rise_routes(self):
        name, doc, notes = self.convert(preset(
            noise_gain_start_value_db=0.25, noise_gain_end_value_db=1.0, noise_volume_offset_db=0.5,
            sweep_gain_start_value_db=0.0, sweep_gain_end_value_db=0.0, chord_gain_start_value_db=0.0,
            chord_gain_end_value_db=0.0, sweep_freq_start_value_hz=0.0, sweep_freq_end_value_hz=0.9,
            filter_noise_active=1.0), bars=4)
        v = doc["values"]
        self.assertEqual(name, "Test Sweep")
        self.assertEqual(v["rise_sync"], 5.0)                           # 4 bars
        self.assertAlmostEqual(v["noise_level"], 0.0625, places=3)     # (0.25 / 1) squared, evened to the loudest
        self.assertEqual(v["noise_route"], 0.0)                         # through F1: its switch is on
        self.assertEqual(v["a_route"], 3.0)                             # the sweep's isn't: direct
        r = self.routes(v)
        noise = [x for x in r if x[:2] == ("RISE", "NOISE LEVEL")]
        self.assertAlmostEqual(noise[0][2], 0.9375, places=3)
        self.assertLess(noise[0][3], 0.0)
        # the sweep: 25 Hz up 0.9 of 400x, past one route's four octaves: routes adding up
        glide = [a for s, d, a, _ in r if (s, d) == ("RISE", "A PITCH")]
        self.assertAlmostEqual(sum(glide) * 48, 12 * 0.9 * math.log2(400), delta=0.01)   # semitones
        self.assertGreater(len(glide), 1)
        self.assertEqual(v["a_keytrack"], 0.0)
        self.assertEqual(doc["wavetables"]["a"], "tables/riser shapes.wav")
        self.assertTrue((self.dir / "out" / "tables" / "riser shapes.wav").is_file())

    def test_chord_type_and_copy_sweep(self):
        _, doc, _ = self.convert(preset(chord_type=0.2, chord_freq_follow_sweep=0.0, sweep_freq_end_value_hz=0.9))
        v = doc["values"]
        self.assertEqual(v["b_stack"], float(rc.STACK_NAMES.index("MINOR")))
        self.assertEqual(v["b_keytrack"], 0.0)                          # COPY SWEEP: it glides with A
        self.assertIn("B PITCH", [d for _, d, _, _ in self.routes(v)])

    def test_effects_and_low_cut(self):
        _, doc, _ = self.convert(preset(reverb_mix=0.6, delay_mix=0.3, master_low_cut=1.0, low_cut_frequency_hz=0.1139,
                                        distortion_start_value=0.2, distortion_end_value=0.8))
        v = doc["values"]
        kinds = [sc.FX_TYPES[int(v[f"fx{k}_type"])] for k in range(1, 5)]
        self.assertEqual(kinds, ["DISTORTION", "REVERB", "DELAY", "UTILITY"])
        self.assertAlmostEqual(v["fx4_lo"], 100.0, delta=1)

    def test_it_plays(self):
        name, doc, _ = self.convert(preset(noise_gain_start_value_db=0.5, noise_gain_end_value_db=1.0,
                                           sweep_gain_start_value_db=0.5, sweep_gain_end_value_db=1.0))
        loud = sc.loudness(doc["values"], doc, self.dir / "out")
        self.assertGreater(loud, 0.001)


if __name__ == "__main__":
    unittest.main()
