# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""The song as it's played: parts and tracks that wait for the bar, fills, stutters, and frozen tracks.
make test        (in pocket/)
"""
import json
import time
import unittest
from pathlib import Path
from unittest import mock

from playing import BUF, Playing, render   # it says where the app is, so it comes first


import band


class Live(Playing):
    def test_the_song_plays_from_where_it_is_told(self):
        d = self.d
        d.page, d.part = band.SONG, 5
        self.press("START")
        self.assertTrue(d.whole)
        for _ in range(60):
            d.seq.advance()
            render(self.engine, 1)
        self.assertEqual(d.seq.playing_entry, 5)
        self.frames(1)
        self.assertIsNotNone(d.playhead(d.voices[1]))
        self.press("START")
        self.assertFalse(d.music.playing)
        d.page = band.GRID
        self.press("START")
        self.assertFalse(d.whole)
        d.stop()

    # -- frozen ---------------------------------------------------------------------------------------
    def listen(self, slots, beats=16.0):
        """What the song sounds like from the top, and how hard some slots worked."""
        d = self.d
        self.engine.reset()
        d.play(False)
        start, got = self.engine.frames, []
        while d.music.transport.position() < beats:
            d.seq.advance()
            self.engine.render_f32(BUF, 512)
            got += BUF[0:1024:16]
        d.stop()
        self.assertGreater(start, -1)
        return got

    def test_a_frozen_track_sounds_the_same_and_the_synth_rests(self):
        d = self.d
        self.blank(2)
        d.use(d.voice, "Soft organ", "Keys")
        t = d.voice.lanes[0]
        for i, notes in ((0, [57, 60, 64]), (4, [60]), (8, [57, 64]), (12, [62])):
            t.edit(i, on=True, notes=notes, velocity=.8, gate=3.0)
        t.edit(12, comps={"bend": -5.0})
        t.edit(8, locks={"t2.f1_cutoff": 900.0, "t2_ch.send_a": .7})
        level = lambda x: [sum(v * v for v in x[k:k + 1500]) ** .5 for k in range(0, len(x) - 1500, 1500)]
        live = level(self.listen(("t2",), 4.0))
        d.freeze(d.voice)
        self.assertEqual(len(d.voice.ready), 4)
        sent, real = [], self.engine.note_on
        with mock.patch.object(self.engine, "note_on", lambda *a, **k: (sent.append(k["slot"]), real(*a, **k))[1]):
            ready = level(self.listen(("f2",), 4.0))
        self.assertEqual(set(sent), {self.engine.slot("f2").index})
        for a, b in zip(live, ready):
            self.assertAlmostEqual(a, b, delta=.25 * max(live))
        t.edit(4, notes=[69])                                # a changed step plays live, the rest as they were
        self.assertTrue(d.warmed(d.voice))
        self.assertIsNone(t.stand_in(t.steps[4]))
        self.assertIsNotNone(t.stand_in(t.steps[0]))
        d.music.set_bpm(90)
        self.assertIsNone(t.stand_in(t.steps[0]))
        d.music.set_bpm(104)
        song = json.loads(json.dumps(self.app._doc()))
        d.turn(0, .3) if d.page == band.SOUND else d.use(d.voice, "Harp", "Real")
        self.assertFalse(d.voice.frozen)                     # another sound isn't what's frozen
        for key, (_dump, load) in self.app._project_parts.items():
            if key in song:
                load(song[key])
        self.assertTrue(d.voices[2].frozen and d.voices[2].ready)
        d.thaw(d.voices[2])
        self.assertIsNone(t.stand_in)

    def test_freezing_from_the_mixer(self):
        d = self.d
        d.page, d.col = band.MIX, 6
        self.holding("SELECT", "X")
        self.assertTrue(d.voice.ready)
        self.frames(1)
        self.app._draw(time.monotonic())
        self.holding("SELECT", "X")
        self.assertFalse(d.voice.frozen)

    # -- live ------------------------------------------------------------------------------------------------
    def roll(self, beats):
        while self.d.music.transport.position() < beats:
            self.d.seq.advance()
            self.engine.render_f32(BUF, 512)
            self.d._look()

    def test_parts_wait_for_the_bar_and_go_round(self):
        d = self.d
        d.page, d.part = band.SONG, 2
        self.press("Y")
        self.assertTrue(d.live.on)
        self.press("A")
        self.roll(5)
        self.assertEqual(d.now_part, 2)
        self.press("DOWN", "DOWN", "A")
        self.assertEqual(d.live.coming, 4)
        self.roll(7.5)
        self.assertEqual(d.now_part, 2)
        self.roll(8.5)
        self.assertEqual(d.now_part, 4)
        self.roll(8 + 16 * 2 + 2)                             # and round again
        self.assertEqual(d.now_part, 4)
        self.press("X")
        self.roll(8 + 16 * 4 + 2)
        self.assertNotEqual(d.now_part, 4)
        self.assertEqual((d.seq.late, d.seq.dropped), (0, 0))
        self.press("MENU")
        self.assertFalse(d.live.on)

    def test_tracks_drop_out_on_the_bar(self):
        d = self.d
        d.page, d.part, d.col = band.SONG, 5, 1
        was = [e.to_dict() for e in d.seq.song]
        self.press("Y", "A")
        self.roll(1)
        sent, real, slot = [], self.engine.note_on, self.engine.slot("t1").index
        with mock.patch.object(self.engine, "note_on", lambda k, v=.8, **o: (o["slot"] == slot and sent.append(o["when"]), real(k, v, **o))[1]):
            self.press("Y")
            self.assertTrue(d.live.waiting(d.voice))
            self.roll(9)
            self.press("Y")
            self.roll(14)
        at = [d.music.transport.beat_at(w) for w in sent]
        self.assertTrue(at)
        self.assertFalse([b for b in at if 4 <= b < 12])
        self.assertTrue([b for b in at if b >= 12])
        self.assertEqual([e.to_dict() for e in d.seq.song], was)
        d.stop()

    def test_fills_and_stutters_are_held(self):
        d = self.d
        d.page, d.part = band.SONG, 4
        self.press("Y", "A")
        self.roll(1)
        kit = {self.engine.slot("kit").index, self.engine.slot("kick").index}
        sent, real = [], self.engine.note_on
        with mock.patch.object(self.engine, "note_on", lambda k, v=.8, **o: (o["slot"] in kit and sent.append((k - 36, o["when"])), real(k, v, **o))[1]):
            self.down("L2")
            self.roll(3)
            self.up("L2")
            self.roll(5)
        pads = [p for p, _w in sent]
        self.assertGreater(pads.count(2) + pads.count(14), 4)
        self.assertIn(9, pads)                                 # it lands on a crash
        self.assertEqual(len(sent), len(set(sent)))
        self.down("R2")
        self.assertGreater(d.params["punch.effect"].value, 0)
        self.press("START")
        self.up("R2")
        self.assertEqual(d.params["punch.effect"].value, 0)

    def test_a_frozen_recording_changed_for_another_is_the_other(self):
        self.blank()
        d, v, here = self.d, self.d.voices[1], Path(self.tmp.name)
        for name, hz in (("one C4.wav", 262), ("two C4.wav", 330)):
            self.recorded(here / name, hz)
        d.bring(here / "one C4.wav")
        self.press("A")
        d.freeze(v)
        self.assertTrue(v.ready)
        d.bring(here / "two C4.wav")
        self.assertFalse(v.ready or v.frozen or v.lanes[0].stand_in)

    def test_a_stutter_ends_when_the_menu_opens_or_the_page_turns(self):
        d = self.d
        effect = lambda: d.params["punch.effect"].value
        d.page = band.SONG
        self.press("Y", "START")
        self.down("L2")
        self.down("R2")
        self.assertTrue(effect() and d.live.filling)
        self.press("R1")
        self.up("L2")
        self.up("R2")
        self.assertFalse(effect() or d.live.filling)
        self.press("L1", "Y")
        self.down("R2")
        d.live.on = False                                    # MENU leaves live play first, then opens
        self.press("MENU")
        self.assertFalse(effect())
        self.assertEqual(len(self.app.screens), 2)
        d.stop()


if __name__ == "__main__":
    unittest.main()
