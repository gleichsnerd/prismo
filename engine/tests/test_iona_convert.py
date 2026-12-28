# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""tools/iona_convert.py: AIR Iona presets read and turned into Prism ones.

No real preset is shipped here: the tests write their own .xpl, with the
encoder below, so they show the format as much as test the reader."""
import json
import struct
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "tools"))
import iona_convert as ic  # noqa: E402


def encode_block(data: bytes) -> str:
    """JUCE MemoryBlock::toBase64Encoding, the other way from ic.memory_block."""
    bits = len(data) * 8
    out = []
    for at in range(0, bits, 6):
        v = 0
        for i in range(6):
            b = at + i
            if b < bits and data[b >> 3] >> (b & 7) & 1:
                v |= 1 << i
        out.append(ic._B64[v])
    return f"{len(data)}." + "".join(out)


def iona(name="Test", **controls) -> str:
    """An .xpl as Iona writes one, with these controls (by the converter's names) set."""
    f = [0.0] * ic.COUNT
    defaults = {"volume": 1.0, "transpose": 0.5, "glide_mode": 1.0, "range": 1 / 3, "pw_source": 0.5, "saw": 1.0,
                "sub_type": 1.0, "cutoff": 0.6, "vca_mode": 1.0, "env_trig": 1.0, "attack": 0.1, "decay": 0.5,
                "sustain": 1.0, "release": 0.25, "arp_gate": 0.5, "clock": 1.0, "speed": 16 / 17}
    defaults.update(controls)
    for k, v in defaults.items():
        if k in ic.NAMES:
            f[ic.NAMES.index(k)] = v
        else:
            f[ic.SEQ[0] + ic.SEQ[1] + ic.TAIL.index(k)] = v
    head = b"ACVS\x01\x00\x00\x00" + b"Iona".ljust(64, b"\0") + struct.pack("<II", 1, ic.COUNT)
    tail = name.encode() + b"\0PRESETNAME" + struct.pack("<I", len(name) + 1)
    state = encode_block(head + struct.pack(f"<{ic.COUNT}f", *f) + tail)
    return ('<?xml version="1.0" encoding="UTF-8"?>\n<pluginstate>\n  <PLUGIN name="Iona" format="MPC"/>\n'
            f"  <preset>{name}</preset>\n  <state>{state}</state>\n</pluginstate>\n")


class Reading(unittest.TestCase):
    def test_the_memory_block_round_trips(self):
        for data in (b"", b"A", b"ACVS\x00\xff\x10", bytes(range(256))):
            self.assertEqual(ic.memory_block(encode_block(data)), data)

    def test_a_preset_reads_by_name(self):
        with tempfile.TemporaryDirectory() as d:
            p = Path(d) / "x.xpl"
            p.write_text(iona("Wobble", cutoff=0.25, delay_mix=0.3, eq_out=0.7))
            doc = ic.read(p)
        self.assertEqual(doc["name"], "Wobble")
        self.assertAlmostEqual(doc["values"]["cutoff"], 0.25, places=6)
        self.assertAlmostEqual(doc["values"]["delay_mix"], 0.3, places=6)
        self.assertAlmostEqual(doc["values"]["eq_out"], 0.7, places=6)
        self.assertEqual(len(doc["sequence"]), 384)

    def test_other_files_are_turned_away(self):
        with tempfile.TemporaryDirectory() as d:
            p = Path(d) / "x.xpl"
            p.write_text("<pluginstate><PLUGIN name='Other'/><state>4.AAAA</state></pluginstate>")
            with self.assertRaises(ic.NotIona):
                ic.read(p)

    def test_the_tables_add_up(self):
        self.assertEqual(len(ic.NAMES), 51)
        self.assertFalse(set(ic.NAMES) & set(ic.TAIL))
        self.assertEqual(51 + 384 + len(ic.TAIL), ic.COUNT)


class Converting(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.defaults = ic.prism_defaults()

    def convert(self, **controls):
        with tempfile.TemporaryDirectory() as d:
            p = Path(d) / "x.xpl"
            p.write_text(iona(**controls))
            return ic.Convert(ic.read(p), self.defaults)

    def routes(self, c):
        return {(ic.P_SOURCES[int(c.v[f"mod{i}_source"])], ic.P_DESTS[int(c.v[f"mod{i}_dest"])]): c.v[f"mod{i}_amount"]
                for i in range(1, c.routes + 1)}

    def test_the_oscillators(self):
        c = self.convert(saw=0.8, pulse=0.5, range=1.0, pw=1.0, pw_source=0.5, sub=0.4, sub_type=1.0, noise=0.2,
                         glide_mode=0.5)
        v = c.v
        self.assertEqual((v["a_level"], v["a_position"], v["a_octave"]), (0.8, 0.5, 2.0))   # 2': two up
        self.assertEqual((v["b_level"], v["b_position"], v["b_octave"]), (0.5, 1.0, 2.0))  # narrowest pulse
        self.assertEqual(v["c_level"], 0.0)
        self.assertEqual((v["sub_level"], v["sub_octave"], v["sub_shape"]), (0.4, 1.0, 3.0))
        self.assertAlmostEqual(v["noise_level"], 0.2, places=6)
        self.assertEqual(v["play_mode"], 2.0)                                               # legato glide

    def test_pulse_width_by_lfo_and_envelope(self):
        self.assertIn(("LFO 1", "B POSITION"), self.routes(self.convert(pulse=1, pw=0.8, pw_source=1.0)))
        self.assertIn(("ENV 2", "B POSITION"), self.routes(self.convert(pulse=1, pw=0.8, pw_source=0.0)))

    def test_the_filter_and_its_envelope(self):
        c = self.convert(cutoff=0.5, reso=1.0, env_amount=0.6, lfo_cutoff=0.5, key=1.0, attack=0.0, decay=1.0)
        v = c.v
        self.assertEqual(ic.FILTER_TYPES[int(v["f1_type"])], "LADDER")
        self.assertAlmostEqual(v["f1_cutoff"], 30 * (20000 / 30) ** 0.5 * 4, places=2)   # key 1: two octaves up
        self.assertEqual((v["f1_reso"], v["f1_key"]), (0.98, 1.0))
        r = self.routes(c)
        self.assertAlmostEqual(r[("ENV 2", "F1 CUTOFF")], 0.54)
        self.assertAlmostEqual(r[("LFO 1", "F1 CUTOFF")], 0.125)
        self.assertEqual((v["env2_attack"], v["env2_decay"]), (v["env_attack"], v["env_decay"]))
        self.assertAlmostEqual(v["env_decay"], 10000.0, places=2)

    def test_gate_mode_holds_full(self):
        v = self.convert(vca_mode=0.0, attack=0.8).v
        self.assertEqual((v["env_attack"], v["env_sustain"]), (0.5, 1.0))
        self.assertGreater(v["env2_attack"], 100)          # the filter still sweeps

    def test_lfo_in_time_and_free(self):
        v = self.convert(lfo_sync=1.0, lfo_speed=13 / 17, lfo_shape=0.25).v   # "8": an eighth
        self.assertEqual(ic.DIVISIONS[int(v["lfo1_sync"])], "1/8")
        self.assertEqual(v["lfo1_shape"], 1.0)                                # TRIANGLE
        v = self.convert(lfo_sync=0.0, lfo_speed=1.0).v
        self.assertEqual(v["lfo1_sync"], 0.0)
        self.assertAlmostEqual(v["lfo1_rate"], 30.0, places=3)

    def test_the_effects_in_iona_order(self):
        c = self.convert(lofi=1, decimator=0.5, bitcrush=0.3, lofi_mix=1, delay=1, delay_sync=1, delay_time=9 / 19,
                         delay_feedback=0.5, delay_mix=0.4, delay_ratio=0.5, delay_width=1, reverb=1, rev_decay=0.5,
                         reverb_mix=0.2, eq=1, low_gain=0.6, mid_gain=0.5, eq_out=0.5)
        kinds = [ic.FX_TYPES[int(c.v[f"fx{i}_type"])] for i in range(1, 9)]
        self.assertEqual(kinds, ["DISTORTION", "DISTORTION", "DELAY", "REVERB", "EQ", "OFF", "OFF", "OFF"])
        self.assertAlmostEqual(c.v["fx3_mix"], 0.2)
        self.assertEqual(ic.DIVISIONS[round(c.v["fx3_f"] * 15)], "1/4")         # 9 of Iona's 20: a quarter

    def test_effects_left_off_stay_off(self):
        c = self.convert(delay=0, reverb=0, eq=0, lofi=0)
        self.assertEqual(c.fx, 0)

    def test_the_arpeggio_becomes_a_player(self):
        c = self.convert(arp_updown=1, arp_octaves=0.5, arp_gate=0.3, speed=16 / 17, swing=0.0)
        self.assertEqual(c.player, {"kind": "ARPEGGIO", "type": "UPDOWN", "rate": "1/16", "gate": 0.3,
                                    "octaves": 2, "hold": False, "swing": 50.0})
        self.assertIsNone(self.convert().player)                           # no arp on: none
        self.assertEqual(self.convert(arp_down=1, speed=13 / 17).player["rate"], "1/8")

    def test_a_whole_batch_writes_presets_with_players(self):
        with tempfile.TemporaryDirectory() as d:
            src = Path(d) / "in"
            src.mkdir()
            (src / "a.xpl").write_text(iona("Arp One", arp_up=1))
            (src / "b.xpl").write_text("not a preset")
            done = ic.convert_all(sorted(src.glob("*.xpl")), Path(d) / "out", self.defaults, log=lambda *_: None)
            self.assertEqual([n for n, _p, _notes in done], ["Arp One"])
            doc = json.loads((Path(d) / "out" / "Arp One.json").read_text())
        self.assertEqual(doc["module"], "prism")
        self.assertEqual(doc["player"]["type"], "UP")
        self.assertGreater(doc["values"]["level"], 0.05)


if __name__ == "__main__":
    unittest.main()
