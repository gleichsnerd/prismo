# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""What a track can play besides the synth: recordings, Prismo Instruments, a drone's recordings, and Akai's plugins.
make test        (in pocket/)
"""
import json
import time
import unittest
import wave
from pathlib import Path

from playing import BUF, Playing, render   # it says where the app is, so it comes first

import numpy as np

import band
import flags
import menu
import models
import pages
import set_writer
import tapes


class Instruments(Playing):
    def pitch(self, seconds=.4):
        got = []
        while len(got) < seconds * 48000:
            self.engine.render_f32(BUF, 512)
            got += BUF[0:1024:2]
        got = got[4800:]
        ups = [i for i, (a, b) in enumerate(zip(got, got[1:])) if a < 0 <= b]
        return (len(ups) - 1) * 48000 / (ups[-1] - ups[0])

    def test_real_instruments(self):
        d = self.d
        d.stop()
        for name in ("Grand piano", "Harp", "Saxophone", "Balafon"):
            d.use(d.voices[2], name, "Real")
            self.assertEqual((d.voices[2].slot, d.voices[2].lanes[0].slot), ("r2", "r2"))
            self.engine.reset()
            self.engine.note_on(60, .8, slot=self.engine.slot("r2").index)
            self.assertGreater(render(self.engine, 20), .03, name)
        self.app.undo()
        self.assertEqual(d.voices[2].source["name"], "Saxophone")
        d.use(d.voices[2], "Glass pad", "Pad")
        self.assertEqual((d.voices[2].slot, d.voices[2].source), ("t2", None))
        self.assertEqual(len(d.tapes.real), 17)

    def test_prismo_instruments(self):
        d, v = self.d, self.d.voices[2]
        d.stop()
        self.blank(2, band.SOUND)
        for group, name, what in models.sounds():
            d.use(v, name, group)
            mid = what["source"]["model"]
            self.assertEqual((v.slot, v.lanes[0].slot, v.model), (f"n{mid}2", f"n{mid}2", mid))
            self.assertEqual(self.d.params[f"{v.slot}.level"].value, v.sound["level"])
            self.engine.note_on(d.hand_keys(v)[0], .8, slot=self.engine.slot(v.slot).index)
            self.assertGreater(render(self.engine, 40), .02, name)
            self.engine.all_notes_off(slot=self.engine.slot(v.slot).index)
        # one that's gone back to is silent till it's played, and as it was made
        d.use(v, "Elven court", "Strings")
        self.engine.note_on(60, 1, slot=self.engine.slot(v.slot).index)
        render(self.engine, 10)
        d.use(v, "Glass pad", "Pad")
        self.assertEqual((v.slot, v.source), ("t2", None))
        render(self.engine, 200)
        d.use(v, "Elven court", "Strings")
        self.assertLess(render(self.engine, 20), .001)
        self.app.undo()
        self.app.undo()
        self.assertEqual((v.slot, v.name), ("nharp2", "Elven court"))
        # undone from one of its own pages, a synth has one of a synth's
        d.use(v, "Glass pad", "Pad")
        d.use(v, "Elven court", "Strings")
        d.view = d.views()[1]
        self.app.undo()
        self.app._draw(time.monotonic())
        self.assertIn(d.view, d.views())

    def test_every_control_of_an_instrument(self):
        d, v = self.d, self.d.voices[1]
        self.blank(1, band.SOUND)
        for mid, m in models.MODELS.items():
            name = next(iter(m["sounds"]), f"{models.PLAIN} {mid}")
            d.use(v, name, m["group"])
            specs = d.model_specs[mid]
            self.assertLessEqual({pid for pid, _n in m["controls"]}, set(specs), mid)
            for values in m["sounds"].values():
                self.assertLessEqual(set(values), set(specs), mid)
            for view in d.views()[:-1]:
                d.view = view
                self.app._draw(time.monotonic())
                for i, dial in enumerate(d.dials()):
                    if dial.says:
                        for at in (0.0, 1.0):
                            d.turn(i, at)
                            self.assertAlmostEqual(d.dials()[i].at, at, places=3, msg=(mid, dial.name))
            d.use(v, name, m["group"])
            d.surprise(3)
            self.assertNotEqual(v.sound, models.base(v.source), mid)
            self.assertEqual(v.sound["level"], models.base(v.source)["level"])
        d.keep("Mine")
        kept = dict(v.sound), dict(v.source)
        d.use(v, "Mine", "Yours")
        self.assertEqual((v.sound, v.source), kept)

    def test_an_instrument_in_a_song_frozen_and_with_a_step_of_its_own(self):
        d, v = self.d, self.d.voices[1]
        self.blank(1, band.CLOSE)
        d.use(v, "Elven court", "Strings")
        d.dialset[band.CLOSE] = 2
        self.press("A")
        self.assertEqual([x.name for x in d.dials()], ["Fingers", "Ring", "Echo", "Room"])
        d.turn(0, 1.0)
        self.assertGreater(v.lanes[0].steps[0].locks["nharp1.tone"], v.sound["tone"])
        d.freeze(v)
        self.assertTrue(v.ready)
        was = self.d.to_dict()
        d.use(v, "Glass pad", "Pad")
        d.load(was)
        self.assertEqual((v.slot, v.source["sound"], v.sound), ("nharp1", "Elven court", was["voices"][1]["sound"]))

    def test_recordings_in_a_drone(self):
        d, v = self.drone()
        d.give(self.wav("Bell C4", 261.63), 1)
        g = v.source["samples"][0]
        self.assertEqual((g["n"], g["note"], v.sound["s1_type"], v.name), (1, 60.0, 7.0, "Monastery"))
        self.assertTrue((Path(self.tmp.name) / "recordings" / "Bell C4.wav").is_file())
        slot = self.engine.slot(v.slot).index

        def heard(key):
            self.engine.reset()
            self.engine.note_on(key, .9, slot=slot)
            got = self.pitch(.4)
            self.engine.note_off(key, slot=slot)
            return got
        self.assertAlmostEqual(heard(72) / 523.25, 1, delta=.01)
        d.tune_given(1, 12)                                     # it's an octave higher than was thought
        self.assertAlmostEqual(heard(72) / 261.63, 1, delta=.01)
        self.app.undo()
        self.assertAlmostEqual(heard(72) / 523.25, 1, delta=.01)
        for n in (2, 3, 4):
            d.give(self.wav(f"No{n} C4", 200 + n), n)
        self.assertEqual([v.sound[f"s{k}_type"] for k in (1, 2, 3, 4)], [7.0, 8.0, 9.0, 10.0])
        d.take_given(3)
        self.assertEqual(([g["n"] for g in v.source["samples"]], v.sound["s3_type"]), ([1, 2, 4], 0.0))
        self.assertEqual([self.engine.readout(slot, 10 + k) > .01 for k in range(4)], [True, True, False, True])
        d.keep("My drone")
        d.use(d.voices[2], "My drone", "Yours")
        self.assertEqual(d.voices[2].source, v.source)
        d.use(v, "Glass pad", "Pad")                            # and the memory's given back
        self.assertLess(self.engine.readout(slot, 10), .01)
        self.app.undo()
        self.assertGreater(self.engine.readout(slot, 10), .5)

    def test_a_drones_recording_by_ear_and_made_ready(self):
        d, v = self.drone()
        path = Path(self.tmp.name) / "hum.wav"                  # quiet, between two notes, with silence round it
        x = np.zeros(48000 * 4)
        x[24000:144000] = 600 * np.sin(np.arange(120000) * 440 * 2 ** ((57.3 - 69) / 12) / 48000 * 2 * np.pi)

        def write(data):
            with wave.open(str(path), "wb") as w:
                w.setparams((1, 2, 48000, 0, "NONE", ""))
                w.writeframes(data)
        write(x.astype("<i2").tobytes())
        d.give(path, 1)
        g = v.source["samples"][0]
        self.assertAlmostEqual(g["note"], 57.3, delta=.05)
        ready = tapes.load_sample(self.app.resolve(g["path"]))
        self.assertAlmostEqual(ready.seconds, 2.55, delta=.06)
        self.assertAlmostEqual(max(ready.data), .7, delta=.01)
        self.engine.reset()
        self.engine.note_on(57, .9, slot=self.engine.slot(v.slot).index)
        self.assertAlmostEqual(self.pitch(.8) / 220, 1, delta=.004)      # in tune, for all it's sharp
        d.give(self.app.resolve(g["path"]), 2)                  # it's ready: no second copy
        self.assertEqual(v.source["samples"][1]["path"], g["path"])
        before = d.state_of(v)
        write(bytes(96000))
        d.give(path, 3)
        self.assertEqual(d.state_of(v), before)

    def test_a_drones_recordings_frozen_and_loaded(self):
        d, v = self.drone()
        d.give(self.wav("Bell C4", 261.63), 1)
        d.page = band.CLOSE
        self.press("A")
        d.freeze(v)
        self.assertTrue(v.ready)
        self.engine.reset()
        self.engine.note_on(next(iter(v.ready.values())), .9, slot=self.engine.slot("f1").index)
        self.assertGreater(render(self.engine, 40), .02)
        was = json.loads(json.dumps(d.to_dict()))
        was["voices"][1]["source"]["samples"] += [{"n": 9, "path": "x"}, {"n": "a"}, None, 4]      # what makes no sense is let be
        d.use(v, "Glass pad", "Pad")
        d.load(was)
        self.assertEqual([g["n"] for g in models.given(v.source)], [1])
        self.assertGreater(self.engine.readout(self.engine.slot(v.slot).index, 10), .5)

    def test_the_page_of_a_drones_recordings(self):
        d, v = self.drone()
        d.give(self.wav("Bell C4", 261.63), 1)
        self.app.push(menu.Given(d))
        self.frames(1)
        self.app._draw(time.monotonic())
        self.press("RIGHT")
        self.assertEqual(v.source["samples"][0]["note"], 61.0)
        self.press("X")
        self.assertNotIn("samples", v.source)
        self.press("A")                                         # opens the files
        self.app._draw(time.monotonic())

    def test_a_recording_of_yours(self):
        d, path = self.d, self.wav()
        self.blank(1, band.SOUND)
        d.bring(path)
        v = d.voice
        self.assertEqual((v.source["note"], v.name), (60.0, "Bell C4"))
        self.assertTrue((Path(self.tmp.name) / "recordings" / "Bell C4.wav").is_file())
        self.engine.reset()
        self.engine.note_on(72, .9, slot=self.engine.slot(v.slot).index)
        self.assertAlmostEqual(self.pitch() / 523.25, 1, delta=.01)
        self.frames(1)
        self.app._draw(time.monotonic())
        for side, axis, i in (("left", 0, 0), ("left", 1, 1), ("right", 0, 2), ("right", 1, 3)):
            for view in ("Tape", "Touch"):
                d.view = view
                for push in (1.0, -1.0):
                    self.stick[side] = (push, 0.0) if axis == 0 else (0.0, push)
                    self.frames(80)
                    at = d.dials()[i].at
                    self.assertTrue(at > .97 if push > 0 else at < .12, (view, i, at))
                self.stick[side] = (0.0, 0.0)
                self.frames(1)
        d.keep("My bell")
        d.use(d.voices[2], "My bell", "Yours")
        self.assertEqual(d.voices[2].source, v.source)

    def test_cut_in_pieces(self):
        d = self.d
        self.blank(1, band.CLOSE)
        d.bring(self.wav("Beat", 180, 1.6, hits=4))
        d.set_way(2)
        v = d.voice
        self.assertEqual(len(v.source["chops"]), 4)
        self.assertEqual(pages.note_rows(d), [60, 61, 62, 63])
        self.press("A", "UP", "A")
        self.assertEqual(v.lanes[0].steps[0].notes, [60, 61])
        self.assertEqual(d.hand_keys()[:4], [60, 61, 62, 63])
        for page in (band.GRID, band.CLOSE, band.SOUND):
            d.page = page
            d.touch()
            self.app._draw(time.monotonic())
        d.set_way(3)
        self.assertEqual(len(v.source["chops"]), 16)
        self.app.undo()
        self.assertEqual(len(v.source["chops"]), 4)

    # -- other programs' instruments, and Akai's plugins --------------------------------------------------
    def test_instruments_on_a_track_and_on_the_drums(self):
        import test_instruments as ti
        d = self.d
        f = d.shelf_dir / "Box.sf2"
        ti.font(f)
        d.look()
        self.assertIn(("Box", "Two halves"), [(s[0], s[1]) for s in d.all_sounds()])
        self.assertIn(("Box", "Kit"), [(s[0], s[1]) for s in d.all_kits()])
        v = d.voices[2]
        d.col, d.page = 2, band.SOUND
        d.use(v, "Two halves", "Box")
        self.assertEqual((v.slot, v.group, d.views(v)[0]), ("r2", "Box", "Tape"))
        self.engine.note_on(60, .9, slot=self.engine.slot("r2").index)
        self.assertGreater(render(self.engine, 20), .02)
        self.app.render() if hasattr(self.app, "render") else None
        d.use(d.voices[0], "Kit", "Box")
        self.engine.note_on(36, .9, slot=self.engine.slot("kick").index)
        self.assertGreater(render(self.engine, 10), .02)
        doc = json.loads(json.dumps(d.to_dict()))
        d.fresh()
        self.assertIsNone(d.voices[0].source)
        d.load(doc)
        self.assertEqual((d.voices[2].source["name"], d.voices[0].source["name"], d.voices[0].name), ("Two halves", "Kit", "Kit"))
        self.app.undo()
        doc_, lost, _files = set_writer.build(d)
        self.assertNotIn("Two halves's sound", lost)
        self.assertIn("Two halves", [t["instrument"].get("name") for t in doc_["tracks"] if t["instrument"]["kind"] == "font"])
        f.unlink()                                          # gone: it says so, and the song's still there
        d.tapes.kept.clear()
        d.fresh()
        d.load(doc)
        self.assertEqual(d.voices[2].source["name"], "Two halves")

    def test_an_akai_plugin_and_an_effect(self):
        import test_instruments as ti
        if not hasattr(ti.Plugins, "setUpClass") or getattr(ti.Plugins, "__unittest_skip__", False):
            self.skipTest("MPC plugins are ARM64 Linux's")
        d = self.d
        ti.Plugins.setUpClass()
        self.addCleanup(ti.Plugins.tearDownClass)
        d.rack.places = [ti.Plugins.dir / "VST2 Plugins"]
        flags.switch(self.app, flags.AKAI)
        d.look()
        v = d.voices[2]
        d.col, d.page = 2, band.SOUND
        d.use(v, "Tone", "Akai")
        self.assertEqual((v.slot, d.views(v), d.kind()), ("m2", ("Knobs 1", "Player"), "Loud"))
        self.assertEqual([(x.name, x.says) for x in d.dials()[:2]], [("Volume", "50 %"), ("Tone", "0 %")])
        e = self.engine
        d.play(False)
        d.stop()
        render(e, 400)
        e.note_on(69, .9, slot=e.slot("m2").index)
        loud = render(e, 40)
        self.assertGreater(loud, .02)
        d.turn(0, .1)
        render(e, 40)
        self.assertLess(render(e, 10), loud * .5)
        self.app.undo()
        self.assertAlmostEqual(v.sound["c0"], .5 * 8192, delta=1)
        d.next_kind()
        self.assertEqual((d.kind(), v.sound["c0"]), ("Quiet", float(round(.1 * 8192))))
        d.use_fx(v, "TsHf", 0)
        d.page, d.dialset[band.MIX] = band.MIX, 2
        self.assertEqual(d.set_names(), ["Level", "Tone", "Half"])
        d.turn(0, .8)
        self.assertEqual(v.fx["values"]["c0"], round(.8 * 8192))
        d.page, d.col = band.CLOSE, 2
        t = v.lanes[0]
        t.edit(0, merge=False, on=True, notes=[60], velocity=.8, gate=1.0)
        d.row, d.dialset[band.CLOSE] = 0, 2
        d.turn(0, 1.0)
        self.assertIn("m2.c1", t.steps[0].locks)            # what a step has its own of: the brightest first
        doc = json.loads(json.dumps(d.to_dict()))
        d.freeze(v)
        self.assertTrue(v.ready)
        d.fresh()
        self.assertIsNone(v.fx)
        d.load(doc)
        self.assertEqual((v.source["uid"], v.source["program"], v.fx["name"]), ("TsTn", 1, "Half"))
        self.assertTrue(e.readout(e.slot("m2").index, 0) and e.readout(e.slot("x2").index, 0))
        self.assertTrue({"Tone's sound", "Half"} <= set(set_writer.build(d)[1]))
        d.surprise(3)
        d.use(v, "Glass keys")
        self.assertFalse(e.readout(e.slot("m2").index, 0))  # and it's gone when the track moves on


if __name__ == "__main__":
    unittest.main()
