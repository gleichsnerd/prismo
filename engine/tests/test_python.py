# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""The Python bindings, end to end (needs libprismo_engine: `make` first, or PRISMO_LIB)."""
import math
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "python"))
from prismo_engine import Synth, Zone, factory_patches, factory_wavetables, library_path, wav  # noqa: E402

try:
    library_path()
    HAVE_LIB = True
except OSError:
    HAVE_LIB = False


def rms(a, start=0, end=None):
    s = a[start:end]
    return math.sqrt(sum(x * x for x in s) / max(1, len(s)))


@unittest.skipUnless(HAVE_LIB, "libprismo_engine isn't built (make)")
class SynthTest(unittest.TestCase):
    def setUp(self):
        self.s = Synth(48000)

    def tearDown(self):
        self.s.close()

    def test_params(self):
        s = self.s
        self.assertGreater(len(s.params), 800)
        self.assertEqual(s["f1_cutoff"], s.param("f1_cutoff").default)
        s["f1_cutoff"] = 1e9
        self.assertEqual(s["f1_cutoff"], s.param("f1_cutoff").max)
        s.choose("f1_type", "ladder")
        self.assertEqual(s.choice("f1_type"), "LADDER")
        with self.assertRaises(ValueError):
            s.choose("f1_type", "nope")
        with self.assertRaises(KeyError):
            s["nope"] = 1
        self.assertIn("HALL", s.param("fx1_type").choices)

    def test_play(self):
        s = self.s
        quiet = s.render(4800)
        self.assertEqual(len(quiet), 9600)
        self.assertEqual(rms(quiet), 0.0)
        out = s.play([60, 64, 67], seconds=0.5, release=2.0)
        self.assertEqual(len(out), 2 * 48000 * 5 // 2)
        self.assertGreater(rms(out, 24000, 48000), 0.01)
        self.assertLess(rms(out, -9600), 1e-3)

    def test_factory_patches_all_sound(self):
        names = factory_patches()
        self.assertTrue(names)
        for name in names:
            s = Synth(48000)
            s.load_patch(name)
            out = s.play(57, seconds=0.5, release=0.2)
            self.assertTrue(all(math.isfinite(x) for x in out), name)
            self.assertGreater(rms(out), 1e-3, name)
            s.close()

    def test_patch_round_trip(self):
        s = self.s
        s.choose("fx1_type", "DELAY")
        s.set("a_unison", 5, glide=False)
        with tempfile.TemporaryDirectory() as d:
            doc = s.save_patch(Path(d) / "mine.json")
            self.assertEqual(doc["values"]["a_unison"], 5)
            t = Synth(48000)
            t.load_patch(Path(d) / "mine.json")
            self.assertEqual(t.values(), s.values())
            t.close()

    def test_wavetables_and_samples(self):
        s = self.s
        for name in factory_wavetables():
            s.load_wavetable_file("a", name)
            self.assertGreater(s.readout(2), 1)
        saw = [(i % 1024) / 512 - 1 for i in range(4096)]
        s.load_wavetable_later("c", saw, 1024)
        for _ in range(2000):
            if not s.wavetables_pending:
                break
            s.render(64)
        s.commit_wavetables()
        self.assertEqual(s.readout(5), 4)
        sine = [math.sin(2 * math.pi * 220 * i / 48000) * 0.5 for i in range(48000)]
        s.load_sample("b", [Zone(root=57, start=0, length=48000, sample_rate=48000)], sine)
        with self.assertRaises(ValueError):
            s.load_sample("b", [Zone(root=57, start=0, length=48001)], sine)
        with tempfile.TemporaryDirectory() as d:
            p = Path(d) / "s.wav"
            wav.write(p, [x for v in sine for x in (v, -v)], 48000, 2)
            a = wav.read(p)
            self.assertEqual((a.channels, a.frames, a.sample_rate), (2, 48000, 48000))
            s.load_sample_file("b", p, root=57)
            s.load_noise_file(p)
            s.load_impulse_file(3, p)
        s.draw_lfo(4, [0, 1, 0.2, -1])
        s.choose("b_type", "SAMPLE")
        s["a_level"], s["b_level"] = 0, 0.8
        out = s.play(57, seconds=0.3, release=0.05)
        self.assertGreater(rms(out), 0.01)

    def test_patch_with_everything_beside_it(self):
        """A patch's multisample, noise, drawn LFO and impulse play as they do loaded by hand, and the next
        patch is rid of the impulse."""
        def tone(path, hz, right=1.0):
            x = [0.5 * math.sin(2 * math.pi * hz * i / 48000) for i in range(24000)]
            wav.write(path, [v for y in x for v in (y, right * y)], 48000, 2)

        with tempfile.TemporaryDirectory() as d:
            d = Path(d)
            (d / "samples").mkdir()
            tone(d / "samples/low.wav", 110, right=0.0)
            tone(d / "samples/high.wav", 880)
            wav.write(d / "click.wav", [0.0, 0.0] * 12000 + [1.0, 1.0], 48000, 2)
            zones = [{"path": "samples/low.wav", "root": 45, "lo": 0, "hi": 60, "vlo": 0, "vhi": 1},
                     {"path": "samples/high.wav", "root": 81, "lo": 61, "hi": 127, "vlo": 0, "vhi": 1}]
            patch = {"values": {"a_type": 1, "fx1_type": 0}, "samples": {"a": zones}, "noise": "samples/low.wav",
                     "lfo_shapes": {"3": [0, 1, -1]}, "irs": {"2": "click.wav"}}
            s = self.s
            s.load_patch(patch, base=d)
            out = s.play(45, seconds=0.2, release=0.05)
            left, right = out[0:19200:2], out[1:19200:2]
            self.assertGreater(rms(left), 0.01)
            self.assertLess(rms(right), 0.1 * rms(left))        # a recording on the left stays there
            crossings = sum(1 for a, b in zip(left, left[1:]) if a <= 0 < b)
            self.assertAlmostEqual(crossings / 0.2, 110, delta=10)
            s.reset()
            wet = {"values": {"fx2_type": 14, "fx2_mix": 1.0, "amp_release": 0.01}, "irs": {"2": "click.wav"}}
            s.load_patch(wet, base=d)
            out = s.play(60, seconds=0.1, release=0.4)
            self.assertLess(rms(out, 0, 9600), 0.1 * rms(out, 26000, 32000))   # heard a quarter second late
            with self.assertRaises((ValueError, OSError)):
                s.load_patch({"noise": "gone.wav"}, base=d)

    def test_note_mod(self):
        s = self.s
        s.choose("f1_type", "LOW 24")
        s.note_on(60, 1.0)
        s.note_mod(60, "f1_cutoff", -1500)
        out = s.render(4800)
        self.assertGreater(rms(out), 0)
        self.assertEqual(s.note_sounding(60), 1)
        self.assertEqual(s.note_sounding(61), 0)

    def test_patch_with_carried_sound(self):
        """A patch carrying its own table and sample (as the plugin saves them) plays like loading them by hand."""
        import base64
        from array import array
        table = array("f", [math.sin(2 * math.pi * i / 256) * (1 - f / 4) + (i / 128 - 1) * f / 4
                            for f in range(4) for i in range(256)])
        sine = array("f", [0.5 * math.sin(2 * math.pi * 220 * i / 48000) for i in range(24000)])
        b64 = lambda a: base64.b64encode(a.tobytes()).decode()  # noqa: E731 (little-endian hosts)
        patch = {"version": 1, "module": "prism", "values": {"b_type": 1, "b_level": 0.8},
                 "wavetables": {"a": {"frame_len": 256, "channels": 1, "rate": 44100, "frames": 1024,
                                      "f32": b64(table)}, "c": "Bell"},
                 "samples": {"b": {"root": 57, "channels": 1, "rate": 48000, "frames": 24000, "f32": b64(sine)}}}
        s = self.s
        s.load_patch(patch)
        self.assertEqual(s.readout(2), 4)                       # A's frames
        out = s.play(57, seconds=0.3, release=0.05)
        t = Synth(48000)
        t.choose("b_type", "SAMPLE")
        t["b_level"] = 0.8
        t.load_wavetable("a", table, 256)
        t.load_wavetable_file("c", "Bell")
        t.load_sample("b", [Zone(root=57, start=0, length=24000, sample_rate=48000)], sine)
        t.set("b_level", 0.8, glide=False)
        ref = t.play(57, seconds=0.3, release=0.05)
        t.close()
        self.assertGreater(rms(out), 0.01)
        self.assertLess(max(abs(x - y) for x, y in zip(out, ref)), 1e-6)
        with self.assertRaises(ValueError):
            s.load_patch({"module": "kit", "values": {}})
        s.load_patch({"values": {}})                           # no tables: the built-in ones again
        self.assertEqual(s.readout(2), Synth(48000).readout(2))


if __name__ == "__main__":
    unittest.main()
