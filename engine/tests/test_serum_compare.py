# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""tools/serum_compare.py: measuring a Prism render against a Serum one."""
import math
import struct
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))

try:
    import numpy as np
    import serum_compare as sc
except ImportError:   # numpy is optional
    np = None

SR = 48000


def chord(notes=(57, 60, 64, 67), seconds=3.6, attack=0.005, held=2.6, harmonics=4, noise=0.0, width=0.0, seed=1):
    t = np.arange(int(seconds * SR)) / SR
    x = np.zeros_like(t)
    for n in notes:
        f = 440 * 2 ** ((n - 69) / 12)
        for h in range(1, harmonics + 1):
            x += np.sin(2 * math.pi * f * h * t) / h
    env = np.clip(t / attack, 0, 1) * np.where(t < held, 1.0, np.exp(-(t - held) * 8))
    x = 0.1 * x * env
    rng = np.random.default_rng(seed)
    x = x + noise * rng.standard_normal(len(t)) * env
    side = width * 0.1 * rng.standard_normal(len(t)) * env
    return np.stack([x + side, x - side])


@unittest.skipIf(np is None, "numpy not installed")
class Compare(unittest.TestCase):
    def test_the_same_render_scores_nothing(self):
        x = chord()
        d = sc.compare(x, x, "pad test")
        self.assertAlmostEqual(d["score"], 0.0, 9)
        self.assertEqual(sc.hints(d), [])
        self.assertEqual((d["onset"], d["motion"]), (0.0, 0.0))

    def test_a_bang_at_the_start_and_a_part_an_octave_out_show(self):
        x = chord()
        y = x.copy()
        y[..., :2400] *= 4.0                              # the first 50 ms 12 dB up
        self.assertGreater(sc.compare(x, y, "pad test")["onset"], 8)
        self.assertGreater(sc.compare(x, chord(notes=(48, 51, 55, 58)), "pad test")["motion"], 3)

    def test_each_difference_shows_where_it_is(self):
        x = chord()
        cases = {
            "bright": (chord(harmonics=12), lambda d: d["bright"] > 0.25),
            "notes": (chord(notes=(62, 65, 69, 72)), lambda d: d["notes"] < 0.85),
            "noise": (chord(noise=0.05), lambda d: d["noise"] > 6),
            "attack": (chord(attack=0.3), lambda d: d["attack"] > 100),
            "width": (chord(width=1.0), lambda d: d["width"] > 4),
            "level": (2 * chord(), lambda d: abs(d["level"] - 6.02) < 0.1 and d["score"] < 0.01),
        }
        for what, (y, ok) in cases.items():
            d = sc.compare(x, y, "pad test")
            self.assertTrue(ok(d), (what, d))

    def test_a_longer_tail(self):
        x = chord()
        t = np.arange(x.shape[1]) / SR
        y = x * np.where(t < 2.6, 1.0, np.exp((t - 2.6) * 6))   # decays at 2 a second, not 8
        self.assertGreater(sc.compare(x, y, "pad test")["decay"], 300)

    def test_reads_float_and_pcm_wavs(self):
        x = chord(seconds=0.2) * 0.5
        with tempfile.TemporaryDirectory() as d:
            for tag, bits in ((3, 32), (1, 16)):
                p = Path(d) / f"{bits}.wav"
                data = (x.T.astype("<f4").tobytes() if tag == 3 else
                        np.round(x.T * 32767).astype("<i2").tobytes())
                fmt = struct.pack("<HHIIHH", tag, 2, SR, SR * 2 * bits // 8, 2 * bits // 8, bits)
                p.write_bytes(b"RIFF" + struct.pack("<I", 36 + len(data)) + b"WAVEfmt " + struct.pack("<I", 16) + fmt
                              + b"data" + struct.pack("<I", len(data)) + data)
                y = sc.read_wav(p)
                self.assertEqual(y.shape, x.shape)
                self.assertLess(np.abs(y - x).max(), 1e-4 if bits == 32 else 1e-4 * 2)

    def test_the_report_puts_the_worst_first(self):
        x = chord()
        rows = [("close", sc.compare(x, x * 1.1, "pad close")), ("far", sc.compare(x, chord(harmonics=12, noise=0.05), "pad far"))]
        table = sc.report(rows)
        self.assertLess(table.index("| far |"), table.index("| close |"))
        self.assertIn("brighter", table)


if __name__ == "__main__":
    unittest.main()
