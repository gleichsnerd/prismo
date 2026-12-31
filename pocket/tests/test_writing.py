# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""Writing music by hand: notes and chords, drums a lane a pad, steps with controls of their own, parts,
copying, undo all the way back, and a lot of buttons pressed at random.
make test        (in pocket/)
"""
import random
import time
import unittest
from unittest import mock

from playing import BUF, Playing, render   # it says where the app is, so it comes first

import pygame

import band
import check
import desk
import menu
import pages
import player
import set_writer


class Writing(Playing):
    # -- notes ---------------------------------------------------------------------
    def test_putting_moving_and_clearing(self):
        self.blank()
        t = self.d.voices[1].lanes[0]
        self.press("A")
        first = list(t.steps[0].notes)
        self.assertTrue(t.steps[0].on)
        self.holding("A", "UP", "UP")
        moved = t.steps[0].notes[0]
        self.assertGreater(moved, first[0])
        self.assertIn((moved - self.d.key) % 12, player.SCALES[self.d.scale][1])
        self.holding("A", "RIGHT")
        self.assertEqual(t.steps[0].notes, [moved + 12])
        self.press("DOWN", "DOWN", "A")                      # the next is the last one again
        self.assertEqual(t.steps[2].notes, [moved + 12])
        self.press("B")
        self.assertTrue(t.steps[2].empty)
        for _ in range(12):
            self.app.undo()
        self.assertTrue(all(s.empty for s in t.steps))

    def test_the_roll_makes_chords_and_lengths(self):
        self.blank(2, band.CLOSE)
        t = self.d.voices[2].lanes[0]
        self.press("A", "UP", "UP", "A", "UP", "UP", "A")
        self.assertEqual(len(t.steps[0].notes), 3)
        self.press("A")                                      # on one that's there: it goes
        self.assertEqual(len(t.steps[0].notes), 2)
        self.press("DOWN", "DOWN")
        self.holding("A", "RIGHT", "RIGHT", "RIGHT")         # held and pushed: longer, and still there
        self.assertEqual((len(t.steps[0].notes), t.steps[0].gate), (2, 4.0))

    def test_a_long_note_goes_on_showing_on_the_next_steps(self):
        self.blank(1)
        d, v = self.d, self.d.voices[1]
        lane, r = v.lanes[0], pygame.Rect(0, 0, 640, 360)
        lane.length = 48

        def drawn(draw, row):
            d.row = row
            d.version += 1
            surf = pygame.Surface(r.size)
            draw(d, surf, r, self.app.theme)
            return pygame.image.tobytes(surf, "RGB")

        def with_gate(gate, **comps):
            lane.edit(14, merge=False, on=True, notes=[d.pitch], velocity=.8, gate=gate, comps=comps)
            return [[drawn(draw, row) for row in (16, 32)] for draw in (pages.draw_grid, pages.draw_close)]

        short, over, far = with_gate(2.0), with_gate(6.0), with_gate(30.0)
        for a, b, c in zip(short, over, far):
            self.assertNotEqual(a[0], b[0])                  # four steps of it are on the second sixteen
            self.assertEqual(a[1], b[1])                     # and none on the third
            self.assertNotEqual(b[0], c[0])
            self.assertNotEqual(a[1], c[1])                  # a longer one goes right across to it
        self.assertEqual([s for s, _st in v.held_into(d.pattern_of(v), 16)], [14])
        self.assertEqual(with_gate(6.0, repeat=2), short)    # repeats stay in their own step

    def test_drums_are_a_lane_a_pad(self):
        self.blank(0, band.CLOSE)
        d, v = self.d, self.d.voices[0]
        v.lane = 0
        self.press("A", "UP", "UP", "A")                     # a kick and a snare on the same step
        self.assertEqual([n for n, _s in v.hits(0, 0)], [0, 2])
        d.turn(0, .3)
        self.assertAlmostEqual(v.lanes[2].steps[0].velocity, .3)
        self.assertAlmostEqual(v.lanes[0].steps[0].velocity, .8)
        d.page = band.GRID
        self.press("B")                                      # from the grid, the whole step
        self.assertEqual(v.hits(0, 0), [])

    def test_a_steps_own_controls_are_heard_and_put_back(self):
        self.blank(0, band.CLOSE)
        d = self.d
        d.voices[0].lane = 6
        self.press("A")
        d.row = 8
        self.press("A")
        d.dialset[band.CLOSE] = 2
        d.turn(0, 1.0)                                       # the second tom, an octave up
        self.assertIn("kit.p7_tune", d.step().locks)

        def turns(block):
            left = [block[i] for i in range(0, len(block), 2)]
            return sum(a < 0 <= b for a, b in zip(left, left[1:]))
        d.play(False)
        at = [d.music.transport.frame_at(b) for b in (0, 2)]
        got = []
        while self.engine.frames < at[1] + 6000:
            d.seq.advance()
            self.engine.render_f32(BUF, 512)
            got.extend(BUF)
        a, b = (turns(got[2 * (f + 1500):2 * (f + 5500)]) for f in at)
        self.assertGreater(b, a * 1.6)
        d.stop()
        self.assertEqual(d.dials()[0].at, 1.0)

    # -- the dials ---------------------------------------------------------------------
    def test_every_dial_on_every_page(self):
        d = self.d
        for col in (0, 3):
            for page in band.PAGES:
                d.page, d.col = page, col
                d.row = 0
                d.settle()
                if col == 0:
                    d.voice.lane = d.voice.pad = 13
                for which in range({band.GRID: 4, band.CLOSE: 4, band.MIX: 2, band.SOUND: 2 if col == 0 else 5}.get(page, 1)):
                    if page in d.dialset:
                        d.dialset[page] = which
                    d.kitview, d.view = which % 2, ("Wave", "Light", "Shape", "Motion", "Space")[which % 5]
                    for side, axis in (("left", 0), ("left", 1), ("right", 0), ("right", 1)):
                        i = (0 if side == "left" else 2) + axis
                        if page == band.MIX and which == 1 and i == 3 and col == 0:
                            continue                          # the drums don't make room for themselves
                        for push in (1.0, -1.0):
                            self.stick[side] = (push, 0.0) if axis == 0 else (0.0, push)
                            self.frames(70)
                            at = d.dials()[i].at
                            if which == 2 and page in d.dialset and col == 3 and i == 1 and push < 0:
                                continue                      # its wave's as low as it goes
                            far = (.6, .4) if which == 2 and page in d.dialset else (.93, .07)   # a control's own end can come first
                            self.assertTrue(at > far[0] if push > 0 else at < far[1], (page, col, which, i, push, at))
                        self.stick[side] = (0.0, 0.0)
                    self.app._draw(time.monotonic())

    # -- the song ------------------------------------------------------------------------
    def test_parts(self):
        d = self.d
        n = len(d.seq.song)
        d.page, d.col, d.part = band.SONG, 4, 2
        self.press("X")
        self.assertEqual((len(d.seq.song), d.part), (n + 1, 3))
        self.holding("A", "UP")
        self.assertEqual((d.pattern_of(d.voice), d.pattern_of(d.voice, 2)), (1, 0))
        self.assertEqual(d.voice.lanes[0].pattern, 1)
        self.press("SELECT")
        self.assertTrue(d.muted(d.voice))
        self.holding("SELECT", "UP")
        self.assertEqual((d.part, d.pattern_of(d.voice, 2)), (2, 1))
        self.press("B")
        self.assertEqual(len(d.seq.song), n)
        for _ in range(5):
            self.app.undo()
        self.assertEqual(len(d.seq.song), n)
        self.assertFalse(d.muted(d.voice))

    # -- by hand ------------------------------------------------------------------------------
    def test_writing_step_by_step(self):
        self.blank()
        t = self.d.voices[1].lanes[0]
        self.press("Y")
        self.assertTrue(self.d.hands)
        self.press("LEFT")
        self.assertTrue(t.steps[0].empty)                    # only playing, so far
        self.press("SELECT", "LEFT")
        self.down("LEFT"), self.down("UP"), self.up("LEFT"), self.up("UP")
        self.holding("SELECT", "RIGHT")
        self.press("A")
        keys = self.d.hand_keys()
        self.assertEqual([t.steps[i].notes for i in range(4)], [[keys[0]], [keys[0], keys[2]], [], [keys[7]]])
        self.press("MENU")
        self.assertFalse(self.d.hands)
        self.assertEqual(self.d.held, {})

    def test_copying(self):
        d = self.d
        d.col, d.part, d.row = 5, 1, 0
        d.settle()
        self.holding("SELECT", "A")
        self.press("R2")
        t = d.voice.lanes[0]
        before = [s.to_dict() for s in t.pattern_steps(1)[:32]]
        self.assertFalse(d.voice.used(2))
        self.holding("SELECT", "X")
        self.assertEqual([s.to_dict() for s in t.steps[:32]], before)
        self.assertEqual(d.voice.length, 32)
        self.app.undo()
        self.assertFalse(d.voice.used(2))
        d.col, d.part = 3, 0
        d.settle()
        self.holding("SELECT", "DOWN", "DOWN", "DOWN", "A")
        self.assertEqual(d.clip[1], 4)
        d.col = 4
        d.settle()
        self.holding("SELECT", "X")                          # a step's own controls come along, for the new track
        self.assertIn("t4.f1_cutoff", d.voice.lanes[0].steps[d.row].locks)

    def test_playing_into_the_dots(self):
        d = self.d
        d.page, d.view, d.col = band.SOUND, "Player", 3
        d.settle()
        d.play(False)
        d.seq.advance()
        render(self.engine, 4)
        self.frames(1)
        before = list(d.voice.toy.dots)
        self.press("A")
        self.assertEqual(sum(a != b for a, b in zip(before, d.voice.toy.dots)), 1)
        d.stop()

    # -- anything at all -----------------------------------------------------------------------------
    # -- what went wrong once ------------------------------------------------------------
    def notes_sent(self, slot, beats):
        """How many notes the song gives a slot in its first beats, from the top."""
        d, got = self.d, []
        d.seq.jump_to_part(0)
        d.music.play(count_in=0)
        real, index = self.engine.note_on, self.engine.slot(slot).index
        try:
            self.engine.note_on = lambda n, v, slot=0, when=None, **k: got.append(slot) or True
            d.seq.advance(d.music.transport.frame_at(beats - .1))
        finally:
            self.engine.note_on = real
            d.stop()
        return got.count(index)

    def test_silent_in_one_part_is_heard_in_the_others(self):
        self.blank()
        d = self.d
        self.press("A")
        d.page = band.SONG
        self.press("X")                                      # the same again
        d.part = 0
        d.set_mute(d.voices[1], True)
        d.seq.song_mode = True
        for part in (0, 1):                                  # whichever's on screen
            d.part = part
            d.sync()
            self.assertEqual(self.notes_sent("t1", 8), 1, part)
        d.part, d.seq.song_mode = 0, False
        d.sync()
        self.assertTrue(d.voices[1].lanes[0].mute)           # round and round, the part's own
        taken = []
        with mock.patch.object(d.music, "bounce", lambda **k: taken.append((d.seq.song_mode, [t.mute for t in d.seq.tracks]))):
            menu.render(d)                                     # and the WAV's as the song is
            d.part, d.page, d.view = 1, band.SOUND, "Player"
            d.sync()
            self.assertIs(d.toying, d.voices[1])
            menu.render(d)
        for whole, mutes in taken:
            self.assertTrue(whole)
            self.assertFalse(any(mutes))
        self.assertFalse(d.seq.song_mode)

    def test_the_roll_opens_where_the_notes_are(self):
        d, r = self.d, pygame.Rect(0, 0, 492, 250)
        d.page, d.part, d.col = band.CLOSE, 0, 3
        d.settle()
        surf = pygame.Surface(r.size)
        pages.draw_close(d, surf, r, self.app.theme)
        rows = pages.note_rows(d)
        used = {rows.index(n) for st in d.voice.lanes[0].steps[:d.voice.length] if st.on for n in st.notes}
        self.assertTrue(all(d.bottom <= i < d.bottom + 15 for i in used))
        at = d.bottom
        d.pitch = rows[at + 15]                              # from there it goes with the cursor
        pages.draw_close(d, surf, r, self.app.theme)
        self.assertEqual(d.bottom, at + 1)

    def test_an_edit_to_many_steps_is_undone_at_once(self):
        self.blank()
        t = self.d.voices[1].lanes[0]
        self.press(*"A DOWN A DOWN A DOWN A".split())
        self.d.mark = 0
        for which, at in ((0, (0, 1, 2, 3)), (1, (0, 1, 2, 3)), (2, (0, 1))):
            self.d.dialset[band.GRID] = which
            for i in at:
                self.app.history.seal()
                was = [s.to_dict() for s in t.steps]
                for x in (.9, .8, .7):
                    self.d.turn(i, x)
                self.assertTrue(all(t.steps[r].to_dict() != was[r] for r in range(4)), (which, i))
                self.app.undo()
                self.assertEqual([s.to_dict() for s in t.steps], was, (which, i))
        self.d.page = band.CLOSE
        self.holding("A", "RIGHT")
        self.assertEqual([s.gate for s in t.steps[:4]], [2.0] * 4)
        self.app.undo()
        self.assertEqual([s.gate for s in t.steps[:4]], [1.0] * 4)

    def test_lengths_go_up_and_down_a_step_at_a_time(self):
        self.blank(2, band.CLOSE)
        self.press("A")
        got = []
        for b in ("RIGHT", "LEFT", "LEFT", "LEFT", "RIGHT", "RIGHT"):
            self.holding("A", b)
            got.append(self.d.step().gate)
        self.assertEqual(got, [2.0, 1.0, .5, .5, 1.0, 2.0])
        self.d.lane().edit(0, gate=.2)
        self.holding("A", "LEFT")
        self.assertEqual(self.d.step().gate, .2)             # shorter never makes it longer

    def test_a_hit_takes_its_own_controls_to_another_pad(self):
        self.blank(0)
        d = self.d
        self.press("A")
        d.lane().edit(0, locks={"kick.p1_tune": 5.0}, offset=.2)
        self.holding("A", "UP")
        st = d.voices[0].lanes[1].steps[0]
        self.assertEqual((st.locks, st.offset), ({"kit.p2_tune": 5.0}, .2))
        self.holding("A", "DOWN")
        self.assertEqual(d.voices[0].lanes[0].steps[0].locks, {"kick.p1_tune": 5.0})

    def test_steps_pasted_onto_another_kind_of_track(self):
        self.blank()
        d = self.d
        self.press("A")
        d.lane().edit(0, locks={"t1_ch.send_a": .9, "t1.f1_cutoff": 500.0})
        d.copy()
        for col, group in ((2, "Real"), (3, "Wind")):
            v = d.voices[col]
            e = next(s for s in d.all_sounds() if s[0] == group and isinstance(s[2], dict) and "source" in s[2])
            d.use(v, e[1], group)
            d.col = col
            d.settle()
            d.paste()
            self.assertEqual(d.step().locks, {f"{v.strips[0]}.send_a": .9})
        d.step().locks[f"{v.slot}.f1_cutoff"] = 500.0        # as songs from before this have
        set_writer.build(d)

    def test_a_dial_for_all_of_it_is_one_undo(self):
        d = self.d
        d.page, d.col = band.MIX, 7
        for i in range(4):
            self.app.history.clear()
            was = {k: v for k, v in d.params.to_dict().items() if k.partition(".")[0] in ("echo", "room", "glue")}
            for x in (.1, .15, .2):
                d.turn(i, x)
            self.app.undo()
            self.assertEqual({k: d.params[k].value for k in was}, was, i)
            self.assertFalse(self.app.history.can_undo)

    def test_buttons_at_random(self):
        dice, d = random.Random(7), self.d
        every = ("UP", "DOWN", "LEFT", "RIGHT", "A", "B", "X", "Y", "L1", "R1", "L2", "R2", "START", "SELECT")
        down = set()
        for k in range(2500):
            b = dice.choice(every)
            if b in down:
                down.discard(b)
                self.up(b)
            else:
                down.add(b)
                self.down(b)
            if dice.random() < .3:
                self.stick["left"] = (dice.choice((0, 1, -1)), dice.choice((0, 0, 1, -1)))
                self.stick["right"] = (dice.choice((0, 0, 1, -1)), dice.choice((0, 1, -1)))
            self.frames(1)
            if k % 5 == 0:
                d.seq.advance()
                self.assertLessEqual(render(self.engine, 1), 1.0)
                self.app._draw(time.monotonic())
            self.assertTrue(d.seq.song)
        for b in down:
            self.up(b)
        d.stop()
        d.let_go()
        while self.app.history.can_undo:                     # and all of it can be taken back
            self.app.history.undo()
        self.app._draw(time.monotonic())

    def test_the_grid_follows_the_music_if_its_asked_to(self):
        d = self.d
        check.write(d)
        for e in d.seq.song:
            e.repeats = 1
        d.page, d.row = band.GRID, 3
        d.audio.backend.resume()

        def on(seconds):
            for _ in range(int(seconds * 48000 / 512)):
                d.seq.advance()
                self.engine.render_f32(BUF, 512)
                self.frames(1)
        d.play(True)
        on(6)                                       # two seconds of each half of every part
        self.assertEqual((d.part, d.row), (0, 3))       # it's as it was unless it's asked for
        d.follows = True
        self.assertTrue(self.app.settings["follow"])
        on(.2)
        self.assertEqual((d.part, d.row), (1, 19))      # the cursor's where it was among the steps shown
        for what in ({"mark": 19}, {"hands": True}, {"busy_at": 1e12}, {"select": False}):
            for k, x in what.items():
                was = getattr(d, k)
                setattr(d, k, x)
                at = d.part, d.row
                on(2.2)
                self.assertEqual((d.part, d.row), at, k)
                setattr(d, k, was)
                on(.2)
                self.assertNotEqual((d.part, d.row), at, k)
        at = d.part, d.row
        self.press("DOWN")                          # someone's working here
        self.assertEqual((d.part, d.row), (at[0], at[1] + 1))
        on(2.2)
        self.assertEqual((d.part, d.row), (at[0], at[1] + 1))
        with mock.patch.object(desk, "BUSY", 0.0):
            on(.2)
        self.assertNotEqual((d.part, d.row), (at[0], at[1] + 1))
        d.stop()
        at = d.part, d.row
        self.frames(3)
        self.assertEqual((d.part, d.row), at)


if __name__ == "__main__":
    unittest.main()
