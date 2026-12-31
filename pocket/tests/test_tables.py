# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""Wavetables, and a synth's other waves: tables from files and from the DAW, morphs, drawn LFOs, recordings.
make test        (in pocket/)
"""
import json
import time
import unittest
import wave
from pathlib import Path
from unittest import mock

from playing import BUF, Playing, render   # it says where the app is, so it comes first

import numpy as np

import band
import menu
import tables


class Tables(Playing):
    def plays(self, slot, key=57, frames=24000):
        """What a slot plays by itself, on the left."""
        e = self.engine
        e.reset()
        e.note_on(key, .9, slot=e.slot(slot).index)
        out = []
        for _ in range(frames // 512):
            e.render_f32(BUF, 512)
            out.append(np.array(BUF[0:1024:2]))
        e.all_notes_off(slot=e.slot(slot).index)
        return np.concatenate(out)

    def strongest(self, x):
        """The harmonic of a low A there's most of."""
        x = x[len(x) // 2:]
        spectrum = np.abs(np.fft.rfft(x * np.hanning(len(x))))
        return round(np.argmax(spectrum) * 48000 / len(x) / 220)

    def test_each_wave_plays_its_own_table(self):
        d, v = self.d, self.d.voices[1]
        d.use(v, "Glass keys", "Keys")
        three = [tables.to_text(f"T{h}", [list(.9 * np.sin(np.arange(512) / 512 * 2 * np.pi * h))]) for h in (2, 3, 5)]
        for o, h in enumerate((2, 3, 5)):
            alone = {**self.BARE, "a_level": 0.0, f"{'abc'[o]}_level": .8}
            d.become(v, alone, "bare", own=tuple(three))
            self.assertEqual(self.strongest(self.plays("t1")), h)
        d.become(v, self.BARE, "bare", own=tables.NONE)
        self.assertEqual(self.strongest(self.plays("t1")), 1)      # and the usual ones are back
        for _ in range(2):
            self.app.undo()
        self.assertEqual(v.tables, tuple(three))
        self.assertEqual(self.strongest(self.plays("t1")), 3)

    def test_a_table_moves_along_its_waves(self):
        d, v = self.d, self.d.voices[1]
        d.become(v, {**self.BARE, "a_position": 0.0}, "bare", own=(self.table(count=4), None, None))
        self.assertEqual(self.strongest(self.plays("t1")), 1)
        d.become(v, {**v.sound, "a_position": 1.0}, "along")
        self.assertEqual(self.strongest(self.plays("t1")), 4)
        self.assertIsNotNone(v.tables[0])                          # a dial leaves the table be

    def test_wavetable_files(self):
        d, v = self.d, self.d.voices[1]
        d.col = 1
        d.become(v, self.BARE, "bare")
        for name, how, waves in (("plain", {}, 4), ("said", {"each": 1024, "clm": 1024, "extra": 10}, 4), ("small", {"each": 256, "count": 1}, 1),
                                 ("long", {"count": 256}, 32)):
            text = tables.from_file(self.table_file(name, **how))
            self.assertEqual((tables.name_of(text), len(text.split(".")) - 2), (name, waves))
        d.give_table(self.table_file("Mine"), 0)
        self.assertEqual((tables.name_of(v.tables[0]), v.edited), ("Mine", True))
        d.become(v, {**v.sound, "a_position": 1.0}, "along")
        self.assertEqual(self.strongest(self.plays("t1")), 4)
        d.give_table(self.table_file("Other"), 1)
        self.assertEqual((v.sound["b_level"], d.views()[1]), (.5, "Wave B"))
        was = d.state_of(v)
        for bad in (self.wav("Bell", 440), self.table_file("much", count=257), self.table_file("cut", extra=7)):
            d.give_table(bad, 2)
        torn = Path(self.tmp.name) / "torn.wav"
        torn.write_bytes(b"RIFF")
        d.give_table(torn, 2)
        self.assertEqual(d.state_of(v), was)
        d.take_table(0)
        self.assertEqual((v.tables[0], tables.name_of(v.tables[1])), (None, "Other"))

    def test_the_second_and_third_waves_have_dials(self):
        d, v = self.d, self.d.voices[1]
        d.page, d.col = band.SOUND, 1
        d.become(v, {**self.BARE, "b_level": .5, "c_level": .5}, "three", own=(None, self.table(), self.table("Four", 4)))
        self.assertEqual(d.views()[:4], ("Wave", "Wave B", "Wave C", "Light"))
        for page, o in (("Wave B", "b"), ("Wave C", "c")):
            d.view = page
            for i in range(4):
                d.turn(i, .75)
                self.assertAlmostEqual(d.dials()[i].at, .75, 2)
            self.assertEqual((d.dials()[3].says, v.sound[f"{o}_octave"]), ("An octave up", 1.0))
            d.next_kind()
            self.assertNotIn(f"{o}_warp_mode", {k for k, x in v.sound.items() if x == 0})
            for _ in range(3):
                self.frames(1)
                self.app._draw(time.monotonic())
            d.turn(2, 0.0)                                         # as low as it goes, it's still there
            self.assertIn(page, d.views())
        self.assertNotIn("a_warp", v.sound)
        d.become(v, {**v.sound, "c_level": 0.0}, "gone")
        self.assertEqual(d.view, "Wave")

    def test_tables_are_kept(self):
        d, v = self.d, self.d.voices[1]
        three = (self.table("One"), None, self.table("Six", 6))
        d.become(v, {**self.BARE, "c_level": .4}, "own", own=three)
        d.corners[1] = ("Mine", dict(v.sound), three)
        sound = self.plays("t1")
        self.app.save("Kept")
        d.fresh()
        self.assertEqual([x.tables for x in d.voices], [tables.NONE] * 7)
        self.app.load(self.app.projects_dir / "Kept.json")
        self.assertEqual((v.tables, d.corners[1][2], d.corners[0][2]), (three, three, tables.NONE))
        self.assertLess(np.abs(self.plays("t1") - sound).max(), 1e-4)
        d.col = 1
        d.keep("Mine")
        d.use(d.voices[2], "Mine", "Yours")
        self.assertEqual(d.voices[2].tables, three)
        d.use(d.voices[2], "Elven court", "Strings")               # an instrument has none
        self.assertEqual(d.voices[2].tables, tables.NONE)
        self.app.undo()
        self.assertEqual(d.voices[2].tables, three)
        was = json.loads(json.dumps(d.to_dict()))
        was["voices"][1]["tables"] = ["w1.zz", 4, None, "x"]        # what makes no sense is let be
        d.load(was)
        self.assertEqual(v.tables, tables.NONE)

    def test_a_kept_sound_with_a_table_in_a_file(self):
        folder = Path(self.tmp.name) / "presets" / "prism"
        folder.mkdir(parents=True, exist_ok=True)
        self.table_file("beside").rename(folder / "beside.wav")
        folder.joinpath("Brought.json").write_text(json.dumps({"module": "prism", "values": {"c_level": .5},
                                                               "wavetables": {"a": "beside.wav", "b": "nowhere.wav", "c": "Formant"}}))
        v = self.d.voices[1]
        self.d.use(v, "Brought", "Yours")
        self.assertEqual([t and tables.name_of(t) for t in v.tables], ["beside", None, "Formant"])

    def test_a_wave_morphs_to_another_table(self):
        d, v = self.d, self.d.voices[1]
        sines = {h: tables.to_text(f"T{h}", [list(.9 * np.sin(np.arange(512) / 512 * 2 * np.pi * h))]) for h in (2, 3, 5)}
        own = lambda h, to: tables.with_rest((sines[h], None, None), {"morphs": [{"n": 1, "table": sines[to]}]})
        d.become(v, {**self.BARE, "a_morph": 1.0}, "own", own=own(2, 3))
        self.assertEqual(self.strongest(self.plays("t1")), 3)
        d.become(v, {**self.BARE, "a_morph": 0.0}, "none of it")
        self.assertEqual(self.strongest(self.plays("t1")), 2)
        d.become(v, {**self.BARE, "a_morph": 1.0}, "another", own=own(2, 5))
        self.assertEqual(self.strongest(self.plays("t1")), 5)
        d.waves.put(v.sound, v.tables)                             # the picture's of what's heard
        self.assertEqual(self.strongest(np.array(d.waves.play(57, 24000, 24000))), 5)
        d.become(v, {**self.BARE, "a_morph": 1.0}, "nowhere to go", own=(sines[2], None, None))
        self.assertEqual(self.strongest(self.plays("t1")), 2)
        self.app.undo()
        self.assertEqual(self.strongest(self.plays("t1")), 5)

    def test_an_lfo_goes_as_its_drawn(self):
        """Loud for the first quarter of each turn, and quiet for the rest; a triangle again when that's taken away."""
        d, v = self.d, self.d.voices[1]
        moved = {**self.BARE, "a_position": 0.0, "lfo2_shape": 7.0, "lfo2_rate": 2.0, "lfo2_mode": 1.0, "mod1_source": 5.0, "mod1_dest": 29.0, "mod1_amount": 1.0}
        d.become(v, moved, "undrawn")
        plain = self.plays("t1")
        points = [1.0] * 32 + [-1.0] * 96
        d.become(v, moved, "drawn", own=tables.with_rest(tables.NONE, {"shapes": [{"lfo": 2, "points": points}]}))
        loud = [np.abs(self.plays("t1")[i * 6000 + 1500:i * 6000 + 4500]).max() for i in range(4)]      # half a second: a quarter each
        self.assertGreater(loud[0], 10 * max(loud[1:]))
        d.become(v, moved, "undrawn", own=tables.NONE)
        self.assertLess(np.abs(self.plays("t1") - plain).max(), 1e-4)

    def test_a_recording_plays_as_a_wave(self):
        """As it is, at its own note; as grains; and as its tone. Its two sides stay apart, and it goes when it's taken out."""
        d, v = self.d, self.d.voices[1]
        path = self.app.user_dir / "Two sides.wav"
        t = np.arange(48000 * 10) / 48000                          # longer than what the synth would have streamed
        both = np.stack([np.sin(2 * np.pi * 220 * t), np.sin(2 * np.pi * 330 * t)], 1)
        with wave.open(str(path), "wb") as f:
            f.setparams((2, 2, 48000, 0, "NONE", ""))
            f.writeframes((both * 12000).astype("<i2").tobytes())
        own = tables.with_rest(tables.NONE, {"samples": [{"n": 1, "path": path.name, "note": 57.0}]})
        with mock.patch.object(self.app, "resolve", lambda p: self.app.user_dir / p):
            d.become(v, {**self.BARE, "a_type": 1.0}, "a recording", own=own)
        self.assertNotIn("t1", d.audio.loading)

        def pitch(x):
            return np.abs(np.fft.rfft(x[4096:20480] * np.hanning(16384))).argmax() * 48000 / 16384
        self.assertAlmostEqual(pitch(self.plays("t1")), 220, delta=5)
        heard = np.abs(np.fft.rfft(self.plays("t1")[4096:20480] * np.hanning(16384)))
        self.assertLess(heard[110:116].max(), heard[72:78].max() * .05)      # (the left, with none of the right in it)
        self.assertAlmostEqual(pitch(self.plays("t1", 69)), 440, delta=5)
        for kind in (2.0, 3.0):
            d.become(v, {**self.BARE, "a_type": kind}, "a recording", own=own)
            self.assertGreater(np.abs(self.plays("t1")).max(), .01, kind)
        d.become(v, {**self.BARE, "a_type": 1.0}, "none", own=tables.NONE)
        self.assertLess(np.abs(self.plays("t1")).max(), 1e-4)
        with mock.patch.object(self.app, "toast") as said:          # one that isn't there is silent, and says so
            d.become(v, {**self.BARE, "a_type": 1.0}, "gone", own=tables.with_rest(tables.NONE, {"samples": [{"n": 1, "path": "/no/Gone.wav", "note": 57.0}]}))
        self.assertTrue(any("Gone.wav" in str(c) for c in said.call_args_list))
        self.assertLess(np.abs(self.plays("t1")).max(), 1e-4)

    def test_a_frozen_track_has_its_tables(self):
        d, v = self.d, self.d.voices[1]
        d.col, d.page = 1, band.CLOSE
        d.become(v, self.BARE, "own", own=(tables.to_text("Five", [list(.9 * np.sin(np.arange(512) / 512 * 10 * np.pi))]), None, None))
        d.pitch = 57
        self.press("A")
        d.freeze(v)
        note = next(iter(v.ready.values()))
        self.assertEqual(self.strongest(self.plays("f1", note, 4096)), 5)
        was = v.tables
        d.take_table(0)
        self.assertFalse(v.ready)                                  # it's another sound now
        self.app.undo()
        self.assertEqual(v.tables, was)

    def test_blending_brings_the_nearests_tables(self):
        d, v = self.d, self.d.voices[1]
        d.col, d.page, d.view = 1, band.SOUND, "Blend"
        own = (self.table(), None, None)
        d.corners[3] = ("Mine", dict(self.BARE), own)
        d.light = (.5, .5)
        d.move_light(.4, .4)
        self.assertEqual(v.tables, own)
        d.move_light(-.8, 0)
        self.assertEqual(v.tables, tables.NONE)

    def test_the_page_of_wavetables(self):
        d, v = self.d, self.d.voices[1]
        d.col = 1
        d.become(v, self.BARE, "own", own=(self.table(), None, None))
        self.app.push(menu.Tables(d))
        self.frames(1)
        self.app._draw(time.monotonic())
        self.press("LEFT")
        self.assertAlmostEqual(v.sound["a_level"], .75)
        self.press("X")
        self.assertEqual(v.tables, tables.NONE)
        self.press("DOWN", "RIGHT")
        self.assertAlmostEqual(v.sound["b_level"], .05)
        self.press("A")                                            # opens the files
        self.app._draw(time.monotonic())

    def test_tables_change_while_the_music_plays(self):
        """Beside it, as it is on the Brick: the last one asked for is the one that's there."""
        d, v = self.d, self.d.voices[1]
        d.patient = False
        d.become(v, self.BARE, "own")
        waves = [tables.to_text(f"T{h}", [list(.9 * np.sin(np.arange(512) / 512 * 2 * np.pi * h))] * 32) for h in (2, 3, 4, 5)]
        self.engine.note_on(57, .9, slot=self.engine.slot("t1").index)
        for t in waves:
            d.become(v, self.BARE, "own", own=(t, None, None))
            self.assertLessEqual(render(self.engine, 2), 1.0)
        until = time.monotonic() + 10
        while "t1" in d.audio.loading and time.monotonic() < until:
            render(self.engine, 1)
        self.assertNotIn("t1", d.audio.loading)
        self.assertEqual(self.strongest(self.plays("t1")), 5)


if __name__ == "__main__":
    unittest.main()
