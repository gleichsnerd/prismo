# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""The sounds and the pages that change them: dials, toys, Blend, Surprise, the sticks, and how loud it all is.
make test        (in pocket/)
"""
import time
import unittest
from unittest import mock

from playing import BUF, Playing, render   # it says where the app is, so it comes first

import numpy as np
import pygame

import band
import heard
import kits
import pages
import pictures
import player
import set_reader
import set_writer


class Sounds(Playing):
    # -- the kit -------------------------------------------------------------------
    def test_every_pad_of_every_kit_is_heard(self):
        for name, _spec in kits.KITS:
            self.d.use(self.d.voices[0], name)
            for n in range(16):
                slot = self.engine.slot("kick" if n == 0 else "kit").index
                self.engine.reset()
                self.engine.note_on(36 + n, .9, slot=slot)
                self.assertGreater(render(self.engine, 40), .004 if name.startswith("Real") else .01, (name, kits.PADS[n]))
        self.assertGreater(len(self.d.voices[0].sound), 10)

    def test_nothing_is_late_lost_or_too_loud(self):
        d = self.d
        d.part = 6
        d.play(True)
        top = 0.0
        while d.music.transport.position() < 18:
            d.seq.advance()
            top = max(top, render(self.engine, 1))
        self.assertEqual((d.seq.late, d.seq.dropped), (0, 0))
        self.assertTrue(.3 < top < 1.0, top)
        d.stop()

    def test_a_sound_of_ones_own(self):
        d = self.d
        d.col = 3
        d.page, d.view = band.SOUND, "Light"
        d.turn(1, .7)
        mine = dict(d.voice.sound)
        d.keep("Mine")
        self.assertEqual([s[1] for s in d.all_sounds()].count("Mine"), 1)
        d.col = 1
        d.use(d.voice, "Mine", "Yours")
        for k, v in mine.items():
            self.assertAlmostEqual(d.voice.sound.get(k, v + 1), v, 4, k)

    # -- Blend and the toys -----------------------------------------------------------------------
    def test_blend(self):
        d = self.d
        d.page, d.view, d.col = band.SOUND, "Blend", 3
        d.settle()
        was = dict(d.voice.sound)
        self.stick["left"] = (-1.0, 1.0)                     # to the first corner
        self.frames(120)
        self.stick["left"] = (0.0, 0.0)
        self.assertEqual(d.voice.sound, d.studio.clean(d.corners[0][1]))
        self.assertGreater(d.dials()[0].at, .99)
        self.press("SELECT")
        name = d.corners[1][0]
        self.holding("SELECT", "R1")
        self.assertEqual(d.corner, 1)
        self.assertNotEqual(d.corners[1][0], name)
        self.app._draw(time.monotonic())
        while self.app.history.can_undo:
            self.app.history.undo()
        self.assertEqual(d.voice.sound, was)

    def test_every_toy_plays_its_track_and_can_be_put_in_the_pattern(self):
        d = self.d
        d.page, d.view, d.col, d.part = band.SOUND, "Player", 5, 1
        d.settle()
        slot = self.engine.slot("t5").index
        for toy in player.TOYS:
            d.voice.toy.toy = toy
            sent, real = [], self.engine.note_on

            def on(k, v=.8, slot=None, when=0, **kw):
                sent.append((slot, k, when))
                return real(k, v, slot=slot, when=when, **kw)
            with mock.patch.object(self.engine, "note_on", on):
                d.play(False)
                for _ in range(260):
                    d.seq.advance()
                    render(self.engine, 1)
                    self.frames(1)
            mine = [x for x in sent if x[0] == slot]
            self.assertGreater(len(mine), 3, toy)
            self.assertEqual(len(mine), len(set(mine)), toy)
            self.assertTrue({k for _s, k, _w in mine} <= set(d.hand_keys()), toy)
            self.assertTrue(any(x[0] != slot for x in sent))    # the others play on
            self.assertTrue(d.heard())
            self.app._draw(time.monotonic())
            d.stop()
        self.assertTrue(d.voice.lanes[0].mute)
        d.voice.toy.toy = "Orbits"
        before = [s.to_dict() for s in d.voice.lanes[0].steps]
        self.holding("SELECT", "START")
        self.assertEqual(d.page, band.CLOSE)
        self.assertFalse(d.voice.lanes[0].mute)
        n = d.voice.length
        want = {(int(b / .25 + .5) % n, k) for k, b, _l, _v in d.voice.toy.each(0, n * .25)}
        self.assertEqual({(i, k) for i, s in enumerate(d.voice.lanes[0].steps) for k in s.notes}, want)
        self.app.undo()
        self.assertEqual([s.to_dict() for s in d.voice.lanes[0].steps], before)

    def test_surprise_is_as_loud_and_undone(self):
        d = self.d
        d.col = 3
        was = dict(d.voice.sound)
        loud = d.waves.loudness(was)
        for seed in range(4):
            d.surprise(seed)
            self.assertNotEqual(d.voice.sound, was)
            self.assertAlmostEqual(d.waves.loudness(d.voice.sound) / loud, 1, delta=.35)
            self.app.undo()
            self.assertEqual(d.voice.sound, was)

    def test_the_dials_say_what_was_turned(self):
        d = self.d
        d.page, d.col = band.MIX, 7
        for i, x in enumerate((.4, .7, .25, .5)):
            d._turn_mix(0, i, x)
        self.assertEqual([round(q.at, 3) for q in d._mix_dials(0)], [.4, .7, .25, .5])

    def test_sticks_play_the_sound_with_select(self):
        d = self.d
        d.page, d.view, d.col = band.SOUND, "Wave", 4
        d.settle()
        v, was, e = d.voice, dict(d.voice.sound), self.engine
        slot, bends, turned = e.slot(v.slot).index, [], {}
        bend, set_param = e.bend, e.set_param
        e.bend = lambda by, **where: (bends.append((where["slot"], by)), bend(by, **where))[1]
        e.set_param = lambda s, i, x, *a, **kw: (turned.__setitem__((s, i), x), set_param(s, i, x, *a, **kw))[1]
        cutoff, wave = (slot, d.studio.specs["f1_cutoff"].index), (slot, d.studio.specs["a_position"].index)
        self.down("SELECT")
        self.assertEqual([x.name for x in d.bending()], ["Bend", "Brightness"] * 2)
        self.down("A")                                       # a note to bend, with SELECT down already
        self.assertIn("A", d.held)
        for side in ("left", "right"):                       # either stick, either way
            for push in ((1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)):
                self.stick[side] = push
                self.frames(1)
                self.app._draw(time.monotonic())
                self.assertEqual(bends[-1], (slot, push[0] * 2))
                self.assertAlmostEqual(turned[cutoff], min(20000, was["f1_cutoff"] * 8 ** push[1]), delta=1)
                self.assertEqual([x.at for x in d.bending()], [(push[0] + 1) / 2, (push[1] + 1) / 2] * 2)
            self.stick[side] = (0.0, 0.0)
        self.up("A")
        self.assertFalse(d.held)
        self.stick["left"] = (1.0, 0.0)
        self.frames(1)
        self.press("RIGHT")                                  # to the next track: this one's let go, that one's bent
        self.frames(1)
        self.assertEqual(bends[-2:], [(slot, 0.0), (e.slot(d.voice.slot).index, 2.0)])
        self.press("LEFT")
        self.frames(1)
        d.use(v, "Grand piano", "Real")                      # another sound, somewhere else in the engine
        self.frames(1)
        self.assertEqual(bends[-2:], [(slot, 0.0), (e.slot(v.slot).index, 2.0)])
        self.app.undo()
        self.frames(1)
        self.assertEqual(bends[-1], (slot, 2.0))
        self.up("SELECT")
        self.stick["left"] = (0.0, 0.0)
        self.frames(1)
        self.assertEqual(bends[-1], (slot, 0.0))
        self.assertEqual((v.sound, d.view, d.bending()), (was, "Wave", []))    # none of it's kept
        d.become(v, {**v.sound, "f1_type": 0, "a_position": .5}, "sound")      # no filter: it goes through the wave
        self.down("SELECT")
        self.stick["right"] = (0.0, 1.0)
        self.frames(1)
        self.assertEqual((turned[wave], d.bending()[1].name), (1.0, "Wave"))
        self.stick["right"] = (0.0, 0.0)
        self.frames(1)
        self.assertEqual(turned[wave], .5)
        self.up("SELECT")

    def test_the_synths_sounds_are_as_loud_as_the_daws(self):
        raw = {s[1]: s[2] for s in set_reader.library()}
        d = self.d
        for name, by in (("Metal bass", 3.0), ("Vocal lead", -3.5)):
            here = next(x for _g, n, x in d.sounds if n == name)
            self.assertAlmostEqual(d.studio.at(here, "out_gain") - d.studio.at(d.studio.clean(raw[name]), "out_gain"), by, places=3)
        reese = next(x for _g, n, x in d.sounds if n == "Growling bass")       # it has another name here
        plain = next(p for p in d.audio.presets.list("prism") if p.factory and p.name == "Reese").read()["values"]
        self.assertAlmostEqual(d.studio.at(reese, "out_gain") - d.studio.at(d.studio.clean(plain), "out_gain"), 6.0, places=3)

    def test_its_louder_and_otherwise_the_same(self):
        d, e, got = self.d, self.engine, []
        d.fresh()
        d.use(d.voices[1], "Round bass", "Bass")
        d.col = 1
        key, slot = d.hand_keys()[0], e.slot(d.voices[1].slot).index
        self.assertEqual(key, 45)                               # it sounds an octave down, at 55 Hz
        for aside in (True, False):
            d.outlet.stand_aside(aside)
            e.reset()
            e.note_on(key, .8, slot=slot)
            out = []
            for _ in range(64):
                e.render_f32(BUF, 512)
                out += BUF[0:1024:2]
            e.note_off(key, slot=slot)
            render(e, 100)
            spectrum = np.abs(np.fft.rfft(np.array(out[-16384:]) * np.hanning(16384)))
            got.append(np.array([spectrum[int(k * 55 * 16384 / 48000) - 3:][:7].max() for k in (1, 2, 3)]))
            self.assertLess(max(map(abs, out)), .9)
        up = 20 * np.log10(got[1] / got[0])
        for x in up[:2]:
            self.assertAlmostEqual(x, heard.GAIN, delta=1)

    def test_how_its_heard_is_no_songs(self):
        self.assertFalse([k for k in self.d.params.to_dict() if k.startswith("heard")])
        self.assertEqual([x["kind"] for x in set_writer.build(self.d)[0]["master"]["devices"]], ["comp", "limiter"])

    def test_a_corner_of_blend_is_always_a_synth_sound(self):
        self.blank(page=band.SOUND)
        d = self.d
        d.view = "Blend"
        for b in ("L1", "R1"):
            seen = set()
            for _ in range(len(d.all_sounds())):
                self.holding("SELECT", b)
                seen.add(d.corners[d.corner][0])
            self.assertGreater(len(seen), 20)
            self.assertTrue(seen <= {s[1] for s in d.sounds if "source" not in s[2]})
        d.use(d.voice, "Glass keys")
        d.keep("Glass keys")                                 # one of yours, by the same name
        synths = {s[1] for s in d.sounds if "source" not in s[2]}
        seen = set()
        for _ in range(len(d.all_sounds())):
            self.holding("SELECT", "R1")
            seen.add(d.corners[d.corner][0])
        self.assertEqual(seen, synths)

    # -- the pictures ----------------------------------------------------------------
    def test_a_picture_thats_kept_is_drawn_again_when_its_sound_changes(self):
        """What's kept of each of the Studio's pictures is what would be drawn, and only that."""
        d = self.d
        d.col, d.page = 1, band.SOUND
        d.become(d.voices[1], {**self.BARE, "b_level": .5}, "two waves")
        font, r = self.app.theme.font("xs"), pygame.Rect(3, 5, 400, 160)

        def drawn():
            for _ in range(40):
                d.waves.step(d.sound, d.voice.tables, d.view if d.view in pictures.WAVES else pictures.WAVE)
            surf = pygame.Surface((420, 180)).convert()
            surf.fill(pictures.NIGHT)
            pictures.draw(pages.StudioView(d), surf, r, font)
            return pygame.surfarray.array3d(surf)
        for view in ("Wave", "Wave B", "Light", "Shape", "Space", "Blend"):
            self.assertIn(view, d.views())
            d.view, d.level = view, .5
            d.now, d.played = 100.0, []
            before = drawn()
            self.assertTrue((drawn() == before).all(), view)
            for i in range(2):
                d.turn(i, .15)
                d.turn(i, .9)
            if view == "Blend":
                d.move_light(.2, .1)
            after = drawn()
            self.assertFalse((after == before).all(), view)
            pictures._layers.clear()
            self.assertTrue((drawn() == after).all(), view)
        for k in range(100):
            d.level = k / 100
            drawn() if k % 9 == 0 else None
        self.assertLessEqual(len(pictures._layers), pictures.LAYERS)

    def test_a_wave_thats_only_moved_is_there(self):
        there = self.d.studio.there
        self.assertFalse(there({"b_level": 0.0, "mod3_dest": 8.0, "mod3_source": 5.0}, 1))
        self.assertTrue(there({"b_level": 0.0, "mod3_dest": 8.0, "mod3_source": 5.0, "mod3_amount": .5}, 1))
        self.assertFalse(there({"b_level": 0.0, "c_level": 0.0, "mod3_dest": 8.0, "mod3_source": 5.0, "mod3_amount": .5}, 2))
        self.assertFalse(there({"b_level": 0.0, "fx1_type": 8.0}, 1))


if __name__ == "__main__":
    unittest.main()
