"""Prismo in your hands: the kit, putting and moving notes,
drums a lane a pad, the four dials on every page, parts and the song, writing
by hand, copying, undo all the way back, songs that come back as they were,
the mix, a set for Prismo, and a lot of buttons pressed at random.
make test        (in pocket/)
"""
import ast
import ctypes
import json
import math
import os
import random
import struct
import sys
import tempfile
import threading
import time
import unittest
import wave
from pathlib import Path
from unittest import mock

os.environ.setdefault("SDL_VIDEODRIVER", "dummy")
os.environ.setdefault("PK_AUDIO", "null")
ROOT = Path(__file__).resolve().parent.parent
APP = ROOT / "app"
POCKETRY = ROOT / "build" / "pocketry"
sys.path[:0] = [str(APP), str(POCKETRY)]
sys.path.append(str(POCKETRY / "tests"))       # it makes small SoundFonts and plugins to try

import numpy as np
import pygame

import band
import buttons
import caps
import check
import desk
import flags
import heard
import kits
import main
import menu
import models
import pages
import pictures
import player
import set_reader
import set_writer
import splash
import tables
import tapes

from pocketry.core.input import InputEvent
from pocketry.core.settings import Settings

BUF = (ctypes.c_float * 1024)()


def render(engine, blocks):
    top = 0.0
    for _ in range(blocks):
        engine.render_f32(BUF, 512)
        top = max(top, max(map(abs, BUF)))
    return top


class Tracks(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        real, here = main.App.__init__, Path(self.tmp.name)

        def init(app, *a, **kw):
            real(app, *a, **kw)
            app.user_dir = app.projects_dir = here
            app.settings = Settings(here / "settings.json")
            app.autosave.dir = here / "autosave"     # nothing kept in the example's own folder
        with mock.patch.object(main.App, "__init__", init):
            self.app, self.d = main.make_app()
        self.d.audio.backend.pause()
        self.d.outlet.stand_aside(True)                    # these listen to the song as it's mixed
        self.d.patient = True                              # what's done beside is done when it's asked for
        self.engine = self.d.audio.engine
        self.app.push(pages.Main(self.d, buttons.Pad(self.d)))
        self.stick = {"left": (0.0, 0.0), "right": (0.0, 0.0)}
        self.app.input.stick = lambda side: self.stick[side]

    def tearDown(self):
        self.app.shutdown()
        pygame.init()
        pygame.font.init()
        self.tmp.cleanup()

    def down(self, b):
        self.app.handle(InputEvent(b, "press"))

    def up(self, b):
        self.app.handle(InputEvent(b, "release"))

    def press(self, *buttons):
        for b in buttons:
            self.down(b)
            self.up(b)

    def holding(self, button, *buttons):
        self.down(button)
        self.press(*buttons)
        self.up(button)

    def frames(self, n, dt=.02):
        for _ in range(n):
            self.d.now = time.monotonic() - dt
            self.d.frame()

    def blank(self, col=1, page=None):
        self.d.fresh()
        self.app.history.clear()
        self.d.col = col
        self.d.page = page or band.GRID
        self.d.settle()

    def song(self):
        d = self.d
        return json.loads(json.dumps([d.seq.to_dict()["tracks"], [e.to_dict() for e in d.seq.song], d.to_dict()["voices"],
                                      {k: v for k, v in d.params.to_dict().items() if "_ch." in k}]))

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

    # -- keeping it --------------------------------------------------------------------------------
    def test_a_song_comes_back(self):
        d = self.d
        d.col = 2
        d.step_sound(1)
        d.turn(0, .4)
        was = self.song()
        self.app.save("Kept")
        d.fresh()
        self.assertNotEqual(self.song(), was)
        self.app.load(self.app.projects_dir / "Kept.json")
        self.assertEqual(self.song(), was)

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

    def test_the_two_apps_it_was_are_taken_in_once(self):
        d, here = self.d, Path(self.tmp.name)
        self.app.save("From tracks")
        old = here / "ports"
        for app, kind, name in (("prismo-tracks", "projects", "From tracks"), ("prismo-tracks", "presets/prism", "Mine"),
                                ("prismo-pocket", "presets/prism", "Other"), ("prismo-pocket", "projects", "Not a song")):
            to = old / app / "user" / kind
            to.mkdir(parents=True, exist_ok=True)
            to.joinpath(f"{name}.json").write_text((here / "From tracks.json").read_text() if kind == "projects" else
                                                   json.dumps({"module": "prism", "name": name, "values": {"f1_cutoff": 700}}))
        (here / "From tracks.json").unlink()
        self.app.settings["took_in"] = []
        with mock.patch("sounds.HERE", old / "prismo"):
            self.assertEqual(d.take_in(), 3)
            self.assertEqual({s[1] for s in d.all_sounds() if s[0] == "Yours"}, {"Mine", "Other"})
            self.assertEqual([f.stem for f in here.glob("*.json") if f.stem == "From tracks"], ["From tracks"])
            (here / "presets" / "prism" / "Mine.json").unlink()
            self.assertEqual(d.take_in(), 0)                 # what's thrown away stays away
        d.use(d.voices[1], "Other", "Yours")
        self.assertAlmostEqual(d.voices[1].sound["f1_cutoff"], 700)
        self.app.load(here / "From tracks.json")
        self.assertGreater(len(d.seq.song), 1)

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

    def test_the_standard_menu_still_opens(self):
        self.d.view, self.d.page = "Player", band.SOUND
        self.frames(1)
        self.app.open_menu()
        self.app._draw(time.monotonic())

    def test_a_set_for_prismo(self):
        d = self.d
        path, lost = set_writer.save(d, Path(self.tmp.name) / "x.prismo")
        doc = json.loads(path.read_text())
        self.assertEqual(lost, [])
        bent = [n for t in doc["tracks"] for c in t["clips"] for n in c["notes"] if "touch" in n]
        self.assertTrue(any(n["touch"]["bend"][0]["value"] == -5 for n in bent))
        self.assertEqual([t["kind"] for t in doc["tracks"]], ["instrument"] * 8 + ["return"] * 2)
        ids = [t["id"] for t in doc["tracks"]] + [c["id"] for t in doc["tracks"] for c in t["clips"]]
        self.assertEqual(len(ids), len(set(ids)))
        self.assertGreater(doc["next_id"], max(ids))
        kick = doc["tracks"][0]["clips"]
        self.assertEqual(kick[0]["start"], 32.0)             # it comes in with the third part
        self.assertEqual([n["start"] for n in kick[0]["notes"]][:4], [0, 2, 4, 6])
        for t in doc["tracks"]:
            for a in t["automation"]:
                beats = [p["beat"] for p in a["points"]]
                self.assertEqual(beats, sorted(beats))
            for c in t["clips"]:
                self.assertTrue(all(0 <= n["start"] < c["length"] and n["length"] > 0 for n in c["notes"]))

    def test_the_effects_go_to_the_daw_and_back_as_they_are(self):
        d = self.d
        d.page, d.col = band.MIX, 7
        for i, x in enumerate((1.0, .8, .3, .6)):
            d._turn_mix(0, i, x)
        d.params.set("room_bus.level", -21)
        was = {k: x for k, x in d.params.to_dict().items() if k.partition(".")[0] in ("echo", "room", "glue", "ceiling")}
        path, _lost = set_writer.save(d, Path(self.tmp.name) / "x.prismo")
        doc = json.loads(path.read_text())
        chain = {x["kind"]: x["params"] for t in [*doc["tracks"], doc["master"]] for x in t["devices"]}
        self.assertTrue({"delay", "hall", "comp", "limiter"} <= set(chain))
        self.assertEqual([len(chain[k]) for k in ("delay", "hall", "comp", "limiter")], [11, 11, 11, 3])
        self.assertAlmostEqual(chain["delay"][6], 12 / 15, 5)                    # two beats, as the DAW counts them
        self.assertAlmostEqual(chain["comp"][1], (10 + .6 * 14) / 60, 5)         # its threshold goes down as it's turned up
        set_reader.read(d, path)
        for k, x in was.items():
            self.assertAlmostEqual(d.params[k].value, x, delta=max(.001, abs(x) * .001), msg=k)
        self.assertEqual(d.params["room_bus.level"].value, -21)

    def test_the_dials_say_what_was_turned(self):
        d = self.d
        d.page, d.col = band.MIX, 7
        for i, x in enumerate((.4, .7, .25, .5)):
            d._turn_mix(0, i, x)
        self.assertEqual([round(q.at, 3) for q in d._mix_dials(0)], [.4, .7, .25, .5])

    def test_a_song_from_before_keeps_its_echo_and_room(self):
        """Songs from when these were Pocketry's effects: the dials are where they were, and its levels are matched."""
        d = self.d
        self.app.save("Before")
        path = self.app.projects_dir / "Before.json"
        doc = json.loads(path.read_text())
        del doc["desk"]["effects"]
        old = doc["parameters"]
        for k in [k for k in old if k.partition(".")[0] in ("echo", "room", "glue", "ceiling")]:
            del old[k]
        old.update({"echo.mix": 1, "echo.sync": 6, "echo.feedback": .63, "echo.tone": 2600, "echo.pingpong": 1, "echo.time": 350,
                    "room.mix": 1, "room.size": .5, "room.damp": .5, "room.predelay": 24, "glue.threshold": -17, "glue.ratio": 2,
                    "glue.attack": 22, "glue.release": 160, "glue.makeup": 4.5, "ceiling.ceiling": -.8,
                    "echo_bus.level": -5, "room_bus.level": -4})
        path.write_text(json.dumps(doc))
        for _ in range(2):                                   # and once it's saved again it's left as it is
            self.app.load(path)
            d.page, d.col = band.MIX, 7
            self.assertEqual([round(q.at, 3) for q in d._mix_dials(0)], [.2, .7, .5, .5])
            self.assertEqual((d.params["echo_bus.level"].value, d.params["room_bus.level"].value), (-6.5, -18))
            self.app.save("Before")

    def test_the_wav_is_the_whole_song(self):
        d = self.d
        d.seq.song = d.seq.song[:1]
        d.sync()
        got = []
        with mock.patch.object(d.music, "bounce", lambda **k: got.append((d.seq.song_mode, k["tail"]))):
            menu.render(d)
        self.assertEqual(got, [(True, 4.0)])

    # -- recordings -----------------------------------------------------------------------------------
    def wav(self, name="Bell C4", freq=261.63, seconds=1.2, hits=1):
        import struct
        path = Path(self.tmp.name) / f"{name}.wav"
        n = int(seconds * 48000)
        each = n // hits
        with wave.open(str(path), "wb") as w:
            w.setnchannels(1), w.setsampwidth(2), w.setframerate(48000)
            w.writeframes(b"".join(struct.pack("<h", int(20000 * math.exp(-(i % each) / each * 5) * math.sin(2 * math.pi * freq * i / 48000)))
                                   for i in range(n)))
        return path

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

    def drone(self, **values):
        """A drone on track 1 with nothing in it but what's said, and dry."""
        d = self.d
        self.blank(1, band.SOUND)
        d.use(d.voices[1], "Monastery", "Drone")
        none = ("_type", "_beat", "_swell", "_pitch", "_mode")
        off = {k: 0.0 for k in d.model_specs["drone"] if k.endswith(none) or k.startswith("bed") or k in ("reverb_mix", "delay_mix", "comb_mix", "tape_wow", "tape_drive")}
        d.become(d.voices[1], {**d.voices[1].sound, **off, "s1_octave": 0.0, "s1_interval": 0.0, "env_attack": 1.0, **values}, "plain")
        return d, d.voices[1]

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

    def test_a_drones_recordings_go_to_the_daw_and_back(self):
        d, v = self.drone()
        d.give(self.wav("Bell C4", 261.63), 2)
        d.page = band.CLOSE
        self.press("A")
        was = json.loads(json.dumps(v.source)), dict(v.sound)
        folder = Path(self.tmp.name) / "there"
        folder.mkdir()
        path, lost = set_writer.save(d, folder / "Hum.prismo")
        self.assertFalse([x for x in lost if "sound" in x], lost)
        inst = next(t["instrument"] for t in json.loads(path.read_text())["tracks"] if t["instrument"].get("model") == "drone")
        self.assertEqual(inst["samples"], [{"n": 2, "path": "Recordings/Bell C4.wav", "note": 60.0}])
        self.assertTrue((folder / "Recordings" / "Bell C4.wav").is_file())
        self.assertEqual(set_reader.read(d, path), [])
        back = next(x for x in d.voices if x.model == "drone")
        self.assertEqual((back.source, back.sound), was)
        self.assertGreater(self.engine.readout(self.engine.slot(back.slot).index, 11), .5)
        (folder / "Recordings" / "Bell C4.wav").unlink()        # gone: it opens all the same, and says so
        self.assertEqual(set_reader.read(d, path), ["Bell C4.wav"])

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

    # -- wavetables of one's own ---------------------------------------------------------------------------
    @staticmethod
    def table(name="Two", count=2):
        """A table as text: a sine, then its harmonics one by one."""
        at = np.arange(tables.POINTS) / tables.POINTS * 2 * np.pi
        return tables.to_text(name, [list(.9 * np.sin(at * (k + 1))) for k in range(count)])

    def table_file(self, name, each=2048, count=4, clm=None, extra=0):
        """Waves end to end, each a sine of one more turn than the last."""
        at = np.arange(each) / each * 2 * np.pi
        x = np.concatenate([.8 * np.sin(at * (k + 1)) for k in range(count)] + [np.zeros(extra)])
        data = (x * 32767).astype("<i2").tobytes()
        said = b"clm " + struct.pack("<I", 48) + (b"<!>%d 10000000 wavetable" % clm).ljust(48) if clm else b""
        body = b"WAVEfmt " + struct.pack("<IHHIIHH", 16, 1, 1, 44100, 88200, 2, 16) + said + b"data" + struct.pack("<I", len(data)) + data
        path = Path(self.tmp.name) / f"{name}.wav"
        path.write_bytes(b"RIFF" + struct.pack("<I", len(body)) + body)
        return path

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

    BARE = {"a_level": .8, "b_level": 0.0, "c_level": 0.0, "a_random": 0.0, "b_random": 0.0, "c_random": 0.0, "f1_type": 0.0, "env_sustain": 1.0}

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

    def test_tables_go_to_the_daw_and_back(self):
        d, v = self.d, self.d.voices[1]
        d.become(v, {**self.BARE, "b_level": .5}, "own", own=(None, self.table("Bee"), None))
        d.become(d.voices[2], self.BARE, "own", own=(self.table("Ay"), None, None))
        for col in (1, 2):
            d.col, d.page = col, band.CLOSE
            self.press("A")
        path, _lost = set_writer.save(d, Path(self.tmp.name) / "Own.prismo")
        doc = json.loads(path.read_text())
        got = [t["instrument"] for t in doc["tracks"] if t["instrument"].get("drawn") or t["instrument"].get("others")]
        self.assertEqual([(i.get("drawn"), i.get("others")) for i in got], [(None, [self.table("Bee"), None]), (self.table("Ay"), None)])
        self.assertEqual(set_reader.read(d, path), [])
        self.assertEqual([x.tables for x in d.voices[1:3]], [(None, self.table("Bee"), None), (self.table("Ay"), None, None)])
        first = next(t for t in doc["tracks"] if t["instrument"].get("others"))
        first["instrument"].update(drawn=[.5] * 32 + [-.5] * 32, others=["w1.broken", None], samples=[{"n": 3, "path": "x.wav", "note": 60}])      # one drawing, as they first were
        path.write_text(json.dumps(doc))
        self.assertEqual(set_reader.read(d, path), [f"one of {first['name']}'s wavetables", "x.wav"])
        self.assertEqual((tables.name_of(v.tables[0]), v.tables[1:3]), ("Drawn", (None, None)))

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

    def daw_only(self, path="Recordings/Choir.wav"):
        """What a sound from the DAW can have besides its tables."""
        return {"samples": [{"n": 1, "path": path, "note": 57.0}], "shapes": [{"lfo": 2, "points": [0.0, 1.0, -0.25]}],
                "morphs": [{"n": 2, "table": self.table("Bells")}]}

    def test_all_of_a_daws_sound_goes_there_and_back(self):
        d, v = self.d, self.d.voices[1]
        d.become(v, {**self.BARE, "a_type": 2.0, "b_level": .5, "b_morph": .5, "lfo2_shape": 7.0, "lfo2_fast": 1.0}, "own", own=(None, self.table("Bee"), None))
        d.col, d.page = 1, band.CLOSE
        self.press("A")
        away = Path(self.tmp.name) / "away"
        (away / "Recordings").mkdir(parents=True)
        self.wav("Choir").rename(away / "Recordings" / "Choir.wav")
        path, _lost = set_writer.save(d, away / "Song.prismo")
        doc = json.loads(path.read_text())
        sound = lambda doc: next(t["instrument"] for t in doc["tracks"] if t["instrument"].get("others"))
        sound(doc).update(self.daw_only())
        path.write_text(json.dumps(doc))
        self.assertEqual(set_reader.read(d, path), [])
        self.assertEqual(tables.name_of(v.tables[1]), "Bee")
        self.assertTrue(tables.recorded(v.tables, 0) and not tables.recorded(v.tables, 1))
        self.assertLessEqual(render(self.engine, 4), 1.0)
        # Turned here, kept as a song of ours, and opened again: all of it's still there.
        d.become(v, {**v.sound, "f1_cutoff": 900.0}, "turned")
        self.app.save("Kept")
        d.fresh()
        self.app.load(self.app.projects_dir / "Kept.json")
        home = Path(self.tmp.name) / "home"
        home.mkdir()
        back, lost = set_writer.save(d, home / "Song.prismo")
        got = sound(json.loads(back.read_text()))
        self.assertEqual((lost, {k: got[k] for k in tables.REST}, got["others"]), ([], self.daw_only(), sound(doc)["others"]))
        self.assertTrue((home / "Recordings" / "Choir.wav").is_file())
        values = dict(got["values"])
        self.assertEqual([values[k] for k in ("a_type", "b_morph", "lfo2_shape", "lfo2_fast", "f1_cutoff")], [2.0, .5, 7.0, 1.0, 900.0])

    def test_all_of_a_daws_sound_stays_with_it(self):
        d, v = self.d, self.d.voices[1]
        d.col = 1
        own = tables.with_rest((self.table("Ay"), None, None), self.daw_only())
        d.become(v, {**self.BARE, "a_type": 1.0}, "own", own=own)
        d.keep("Mine")
        d.use(d.voices[2], "Mine", "Yours")
        self.assertEqual(d.voices[2].tables, own)
        d.corners[1] = ("Mine", dict(v.sound), own)
        d.load(json.loads(json.dumps(d.to_dict())))
        self.assertEqual((v.tables, d.corners[1][2]), (own, own))
        self.app.push(menu.Tables(d))
        self.frames(1)
        self.app._draw(time.monotonic())
        d.give_table(self.table_file("New"), 2)                    # another wave's table leaves it be
        self.assertEqual((tables.name_of(v.tables[2]), tables.rest(v.tables)), ("New", self.daw_only()))
        self.app.undo()
        self.assertEqual(v.tables, own)
        d.use(v, "Glass keys", "Keys")                             # and another sound hasn't got it
        self.assertEqual(v.tables, tables.NONE)

    def test_what_makes_no_sense_isnt_kept(self):
        bad = {"samples": [{"n": 4, "path": "x", "note": 60}, {"n": 1}, 3], "shapes": [{"lfo": 0, "points": [0, 1]}, {"lfo": 1, "points": [0, 9]}, {"lfo": 1, "points": "no"}],
               "morphs": [{"n": 1, "table": "w1.zz"}], "else": [1]}
        self.assertEqual(tables.with_rest(tables.NONE, bad), tables.NONE)
        for x in ("{", 4, "[1]", None):
            self.assertEqual(tables.clean([None, None, None, x]), tables.NONE)

    def test_a_recording_that_isnt_there_is_still_looked_for(self):
        d, v = self.d, self.d.voices[1]
        d.become(v, {**self.BARE, "a_type": 1.0}, "own", own=(self.table(), None, None))
        d.col, d.page = 1, band.CLOSE
        self.press("A")
        path, _lost = set_writer.save(d, Path(self.tmp.name) / "Song.prismo")
        doc = json.loads(path.read_text())
        next(t for t in doc["tracks"] if t["instrument"].get("drawn"))["instrument"].update(self.daw_only("Recordings/Gone.wav"))
        path.write_text(json.dumps(doc))
        self.assertEqual(set_reader.read(d, path), ["Gone.wav"])
        path, _lost = set_writer.save(d, path)
        got = next(t["instrument"] for t in json.loads(path.read_text())["tracks"] if t["instrument"].get("samples"))
        self.assertEqual(got["samples"], self.daw_only("Recordings/Gone.wav")["samples"])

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

    def daw_set(self, *tracks):
        """A set as the DAW writes one: (name, instrument, keys), a key a beat, over a bar."""
        out = Path(self.tmp.name) / "set" / "From there.prismo"
        out.parent.mkdir(exist_ok=True)
        note = lambda i, k: {"key": k, "start": float(i % 4), "length": .9, "velocity": .8}
        out.write_text(json.dumps({"version": 3, "tempo": 120, "tracks": [
            {"id": n + 1, "name": name, "kind": "instrument", "instrument": i, "volume": -6.0,
             "clips": [{"id": 50 + n, "start": 0.0, "length": 4.0, "notes": [note(k, x) for k, x in enumerate(keys)]}]}
            for n, (name, i, keys) in enumerate(tracks)]}))
        return out

    def test_the_daws_soundfonts_play_here_and_go_back(self):
        import test_instruments as ti
        d = self.d
        home = Path(self.tmp.name) / "set"
        (home / "Samples").mkdir(parents=True)
        ti.font(home / "Samples" / "Box.sf2")
        font = lambda preset, name, values=(): {"kind": "font", "path": "/Users/me/Box.sf2", "preset": preset, "name": name, "values": list(values)}
        path = self.daw_set(("Halves", font("0:0", "Two halves", [["amp_attack", .25], ["polyphony", 96.0]]), [60, 72]),
                            ("Beat", font("128:0", "Kit"), [36, 38, 57, 90]))
        self.assertEqual(set_reader.read(d, path), ["some of Kit's drums"])
        v = d.voices[1]
        self.assertEqual((v.name, v.source["preset"], v.sound["amp_attack"]), ("Two halves", "0:0", .25))
        self.assertNotEqual(v.sound.get("polyphony"), 96.0)
        self.assertEqual(d.voices[0].source["preset"], "128:0")
        on = [i for i, t in enumerate(d.voices[0].lanes) if any(st.on for st in t.steps)]
        self.assertEqual([kits.PADS[i] for i in on], ["Kick", "Snare", "Crash"])
        self.assertIn(("Box", "Two halves"), [(s[0], s[1]) for s in d.all_sounds()])
        self.engine.note_on(60, .9, slot=self.engine.slot(v.slot).index)
        self.assertGreater(render(self.engine, 60), .02)
        # And back: the file beside the set, each sound its own, the drums on the keys they had.
        there = Path(self.tmp.name) / "back" / "Again.prismo"
        there.parent.mkdir()
        _path, lost = set_writer.save(d, there)
        self.assertEqual(lost, [])
        doc = json.loads(there.read_text())
        fonts = {t["name"]: t for t in doc["tracks"] if t["instrument"]["kind"] == "font"}
        self.assertEqual({t["instrument"]["path"] for t in fonts.values()}, {"Samples/Box.sf2"})
        self.assertTrue((there.parent / "Samples" / "Box.sf2").is_file())
        self.assertEqual(dict(fonts["Two halves"]["instrument"]["values"])["amp_attack"], .25)
        keys = {n["key"] for name, t in fonts.items() if name != "Two halves" for c in t["clips"] for n in c["notes"]}
        self.assertEqual(keys, {36, 38, 49})
        self.assertEqual(set_reader.read(d, there), [])       # once more, both halves of the drums are one again
        self.assertEqual((d.voices[0].source["preset"], d.voices[1].name, d.voices[2].source), ("128:0", "Two halves", None))

    def test_an_sfz_goes_with_all_it_plays(self):
        import test_instruments as ti
        d, home = self.d, Path(self.tmp.name) / "lib"
        ti.wav(home / "Samples" / "a.wav", 200)
        (home / "programs").mkdir()
        (home / "programs" / "One.sfz").write_text('<control> default_path=../Samples/\n#include "more.txt"\n')
        (home / "programs" / "more.txt").write_text("<region> sample=a.wav pitch_keycenter=60\n")
        i = {"kind": "font", "path": str(home / "programs" / "One.sfz"), "preset": "", "name": "One", "values": []}
        path = self.daw_set(("One", i, [60, 64]))
        self.assertEqual(set_reader.read(d, path), [])
        for _ in range(2):                                    # again changes nothing
            set_writer.save(d, path)
            self.assertEqual(sorted(str(f.relative_to(path.parent)) for f in (path.parent / "Samples").rglob("*") if f.is_file()),
                             ["Samples/One/Samples/a.wav", "Samples/One/programs/One.sfz", "Samples/One/programs/more.txt"])
        # Gone from everywhere, it's said to be, and the notes are still here.
        gone = self.daw_set(("One", {**i, "path": "/nowhere/Two.sfz"}, [60, 64]))
        self.assertEqual(set_reader.read(d, gone), ["One's sound"])
        self.assertEqual(d.voices[1].name, "Glass keys")

    def test_a_fonts_own_vibrato_wheel_and_ways(self):
        import test_instruments as ti
        from pocketry.audio.host.midi import MidiMessage
        d, home = self.d, Path(self.tmp.name) / "lib"
        ti.wav(home / "a.wav", 400, seconds=2)
        ti.wav(home / "b.wav", 800, seconds=2)
        (home / "Reed.sfz").write_text("<global> sw_lokey=24 sw_hikey=25 sw_default=24\n"
                                       "<region> sample=a.wav sw_last=24 sw_label=Plain lfo01_freq=6 lfo01_pitch_oncc1=100\n"
                                       "<region> sample=b.wav sw_last=25 sw_label=Shaking lfo01_freq=6 lfo01_pitch=100\n")
        i = {"kind": "font", "path": str(home / "Reed.sfz"), "name": "Reed", "values": []}
        path = self.daw_set(("Reed", {**i, "preset": "24"}, [60]), ("Shaking", {**i, "preset": "25"}, [60]), ("Gone", {**i, "preset": "26"}, [60]))
        self.assertEqual(set_reader.read(d, path), ["Reed's way of playing"])
        self.assertEqual([v.source["preset"] for v in d.voices[1:4]], ["24", "25", ""])

        def spread(v):
            """How far its pitch goes, in cents, and about where it is."""
            slot = self.engine.slot(v.slot).index
            self.engine.reset()
            self.engine.note_on(60, .9, slot=slot)
            buf, left = (ctypes.c_float * 1024)(), []
            for _ in range(90):
                self.engine.render_f32(buf, 512)
                left += buf[0::2]
            left = left[4800:]
            ups = [i + a / (a - b) for i, (a, b) in enumerate(zip(left, left[1:])) if a < 0 <= b]
            hz = sorted(48000 * 8 / (b - a) for a, b in zip(ups, ups[8:]))
            return 1200 * math.log2(hz[-1] / hz[0]), hz[len(hz) // 2]
        self.assertLess(spread(d.voices[1])[0], 10)
        shaking, hz = spread(d.voices[2])
        self.assertGreater(shaking, 120)
        self.assertAlmostEqual(hz, 800, delta=60)
        d.audio.note_slot = d.voices[1].slot
        d.audio._midi_note(MidiMessage("cc", 0, 1, 127))
        self.assertGreater(spread(d.voices[1])[0], 120)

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

    # -- where you left off ------------------------------------------------------------------------------
    def test_unsaved_work_is_there_next_time(self):
        d = self.d
        self.app.project_name = "Never saved"
        d.use(d.voices[3], "Harp", "Real")
        d.voices[3].lanes[0].edit(5, on=True, notes=[70])
        was = self.song()
        self.app.close()
        here = Path(self.tmp.name)
        real = main.App.__init__

        def init(app, *a, **kw):
            real(app, *a, **kw)
            app.user_dir = app.projects_dir = here
            app.settings = Settings(here / "settings.json")
            app.autosave.dir = here / "autosave"
        self.assertEqual(self.app.settings.get("open_unsaved"), "Never saved")
        with mock.patch.object(main.App, "__init__", init):
            self.app, self.d = main.make_app()
        self.d.patient = True
        self.app.settings["open_unsaved"] = "Never saved"
        self.assertTrue(self.app.reopen_last_project())
        self.assertEqual(self.app.project_name, "Never saved")
        self.assertEqual(self.song(), was)

    # -- sets, there and back -----------------------------------------------------------------------------
    def notes(self):
        """Every note of the song as it plays: (track, key, step)."""
        d, out = self.d, set()
        at = 0.0
        for k, e in enumerate(d.seq.song):
            for v in d.voices:
                for lane in v.lanes:
                    got, _locks = set_writer.notes_of(d, v, lane, k, at)
                    out |= {(v.i, n["key"], round((at + n["start"]) * 8)) for n in got}
            at += d.seq.entry_beats(e)
        return out

    def test_a_set_comes_back(self):
        d = self.d
        d.use(d.voices[4], "Saxophone", "Real")
        d.col = 5
        d.bring(self.wav("Beat", 180, 1.6, hits=4))
        was, sounds = self.notes(), [(dict(v.sound), v.source) for v in d.voices]
        mix = {k: v for k, v in d.params.to_dict().items() if k.endswith(("_ch.level", "_ch.pan", "_ch.send_a"))}
        path, _lost = set_writer.save(d, Path(self.tmp.name) / "There.prismo")
        d.fresh()
        lost = set_reader.read(d, path)
        self.assertEqual(lost, [])
        self.assertEqual(self.notes(), was)
        self.assertEqual((d.key, player.SCALES[d.scale][0], d.music.transport.bpm), (9, "Minor", 104))
        for v, (sound, source) in zip(d.voices[1:], sounds[1:]):
            self.assertEqual(v.source and v.source.get("name", v.source.get("chops")), source and source.get("name", source.get("chops")), v.name)
            for k, x in sound.items():
                self.assertAlmostEqual(v.sound.get(k, x + 1), x, 3, (v.name, k))
        for k, x in mix.items():
            self.assertAlmostEqual(d.params[k].value, x, 1, k)
        locks = [st.locks for st in d.voices[3].lanes[0].pattern_steps(1) if st.locks]
        self.assertGreater(len(locks), 10)
        self.assertTrue(all("t3.f1_cutoff" in x for x in locks))

    def test_instruments_go_to_the_daw_and_back(self):
        d = self.d
        self.song()
        for v, (group, name) in zip(d.voices[1:], (("Strings", "Elven court"), ("Wind", "War horn"), ("Synth", "Plain digital"), ("Drone", "Monastery"))):
            d.use(v, name, group)
        d.become(d.voices[1], {**d.voices[1].sound, "shimmer": .9}, "shimmer")
        path = Path(self.tmp.name) / "Band.prismo"
        _path, lost = set_writer.save(d, path)
        self.assertFalse([x for x in lost if "sound" in x], lost)
        doc = json.loads(path.read_text())
        self.assertEqual(doc["version"], 3)
        got = [t["instrument"] for t in doc["tracks"] if t["instrument"]["kind"] == "model"]
        self.assertEqual(got[0], {"kind": "model", "model": "harp", "sound": "Elven court", "values": [["shimmer", .9]]})
        self.assertEqual(got[2], {"kind": "model", "model": "digital", "values": [["level", models.MODELS["digital"]["level"]]]})
        was = {v.model: dict(v.sound) for v in d.voices[1:5]}
        self.assertEqual(set_reader.read(d, path), [])
        self.assertEqual({v.model: v.sound for v in d.voices[1:] if v.model}, was)

    def test_a_song_of_the_daws(self):
        """What the DAW saves now: one of its own synth sounds by name, an instrument, and one that's no use here."""
        def track(i, name, instrument):
            return {"id": i, "name": name, "kind": "instrument", "instrument": instrument, "volume": -6.0, "pan": 0.0,
                    "clips": [{"id": 10 + i, "name": "", "start": 0.0, "length": 4.0, "notes": [{"key": 60, "start": 0.0, "length": 1.0, "velocity": .8}]}]}
        path = Path(self.tmp.name) / "Daw.prismo"
        path.write_text(json.dumps({"version": 3, "name": "Daw", "tempo": 100.0, "tracks": [
            track(1, "Low", {"kind": "prism", "patch": "Round bass", "values": []}),
            track(2, "Horn", {"kind": "model", "model": "carnyx", "sound": "War horn", "values": [["growl", 9.0], ["nothing", 1.0]]}),
            track(3, "Robot", {"kind": "model", "model": "vocoder", "values": []})]}))
        d = self.d
        self.assertEqual(set_reader.read(d, path), ["Robot's sound"])
        low, horn = d.voices[1:3]
        round_bass = next(x for _g, n, x in d.sounds if n == "Round bass")
        self.assertAlmostEqual(d.studio.at(low.sound, "out_gain"), d.studio.at(round_bass, "out_gain"), places=3)
        self.assertEqual((horn.model, horn.name, horn.sound["growl"]), ("carnyx", "War horn", 1.0))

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

    def test_a_wav_is_as_its_mixed(self):
        d, seen = self.d, []
        with mock.patch.object(d.outlet, "stand_aside", seen.append):
            with mock.patch.object(d.music, "bounce", lambda **k: (seen.append("made"), k["done"](None))):
                menu.render(d)
            self.assertEqual(seen, [True, "made", False])
            with mock.patch.object(d.music, "bounce", side_effect=RuntimeError):
                self.assertRaises(RuntimeError, menu.render, d)
            self.assertEqual(seen[3:], [True, False])

    def test_a_set_saved_where_its_recordings_already_are(self):
        d, here = self.d, Path(self.tmp.name)
        d.col = 5
        d.bring(self.wav("Beat", 180, 1.6, hits=4))
        kept = here / "recordings" / "Beat.wav"
        was = kept.read_bytes()
        if not (here / "Recordings").exists():               # on a Mac or Windows they're one folder anyway
            (here / "Recordings").symlink_to(here / "recordings", target_is_directory=True)
        set_writer.save(d, here / "There.prismo")
        self.assertEqual(kept.read_bytes(), was)

    def test_prismos_own_example_opens(self):
        for bad in ("[]", "{}", '{"version": 9, "tracks": []}', '{"version": 2, "tracks": []}'):
            f = Path(self.tmp.name) / "bad.prismo"
            f.write_text(bad)
            with self.assertRaises(ValueError):
                set_reader.read(self.d, f)

    def test_the_village_fair_is_all_here(self):
        self.assertEqual(set_reader.read(self.d, ROOT.parent / "daw" / "examples" / "village-fair.prismo"), [])
        self.assertEqual([v.model for v in self.d.voices[1:]], ["harp", "shawm", "gurdy", "field", "carnyx", "moo"])
        self.assertEqual(self.d.pump, 0)              # nothing in it makes room for the kick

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

    def test_a_damaged_set_leaves_the_song_alone(self):
        d, here = self.d, Path(self.tmp.name)
        good = json.loads(set_writer.save(d, here / "good.prismo")[0].read_text())
        d.voices[1].lanes[0].edit(0, on=True, notes=[41])
        was, name = self.song(), self.app.project_name

        def no_key(x):
            next(c for t in x["tracks"] for c in t["clips"] if c["notes"])["notes"][0].pop("key")
        for wrong in (lambda x: x["tracks"][2].update(automation=[{"target": {"of": "send"}, "points": [{"beat": 0, "value": 0}]}]),
                      lambda x: x["tracks"].append("a track"), no_key, lambda x: x.update(tempo="fast"),
                      lambda x: x["master"].update(devices=[7])):
            x = json.loads(json.dumps(good))
            wrong(x)
            (here / "bad.prismo").write_text(json.dumps(x))
            menu.open_set(d, here / "bad.prismo")
            self.assertIn("can't be opened", self.app._toast[0])
            self.assertEqual((self.song(), self.app.project_name), (was, name))

    def test_opening_the_song_thats_open_keeps_whats_not_saved(self):
        self.blank()
        self.press("A")
        self.app.save("Mine")
        time.sleep(.02)
        self.press("DOWN", "A")
        self.app.push(menu.Settings(self.d))
        self.app.push(menu.Songs(self.d))
        self.press("A")
        self.assertEqual(self.app.project_name, "Mine")
        self.assertTrue(self.d.voices[1].lanes[0].steps[1].on)

    def test_any_song_can_be_opened(self):
        for name in ("One", "Two", "Three"):
            self.app.save(name)
            time.sleep(.02)
        for pressed, name in (("DOWN DOWN A", "One"), ("UP UP A", "Two"), ("A", "Three")):
            self.app.push(menu.Settings(self.d))
            self.app.push(menu.Songs(self.d))
            self.app._draw(time.monotonic())
            self.press(*pressed.split())
            self.assertEqual(self.app.project_name, name)

    def test_every_list_goes_back(self):
        d = self.d
        d.use(d.voices[1], "Monastery", "Drone")
        self.app.save("One")
        lists = (menu.Given(d), menu.Songs(d), menu.Guide(), menu.Extras(), menu.Files(d, "A file", (".wav",), lambda p: None), menu.Tables(d), menu.Effects(d),
                 menu.Sounds(d), menu.Settings(d), menu.Sure("Sure?", "", "Yes", self.fail))
        for one in lists:
            d.col = 1 if one is lists[0] else 3
            for button in ("B", "MENU"):
                self.app.push(one)
                self.app._draw(time.monotonic())
                self.press(button)
                self.assertEqual(len(self.app.screens), 1, (one, button))

    def listed(self):
        return [name for name, _how in menu.songs(self.app) if name != "settings"]      # (they share a folder here)

    def test_a_song_is_deleted_once_its_been_asked(self):
        for name in ("One", "Two", "Three"):
            self.app.save(name)
            time.sleep(.02)
        self.d.touch()
        self.app.autosave.save()                             # Three has changes that aren't saved, too
        self.app.push(menu.Settings(self.d))
        self.app.push(menu.Songs(self.d))
        self.app._draw(time.monotonic())
        self.press("DOWN", "X", "A")                         # it starts on keeping it
        self.press("X", "DOWN", "B")
        self.assertEqual(self.listed(), ["Three", "Two", "One"])
        self.press("X", "DOWN", "A")
        self.assertEqual(self.listed(), ["Three", "One"])
        self.assertEqual(self.app.project_name, "Three")
        self.press("UP", "X", "DOWN", "A")                   # the one that's open
        self.assertEqual(self.listed(), ["One"])
        self.assertEqual(self.app.project_name, "New song")
        self.app.close()
        self.assertEqual(self.listed(), ["One"])             # and it doesn't come back
        self.assertIsNone(self.app.settings.get("open_unsaved"))

    def test_the_last_song_can_be_deleted(self):
        self.app.save("Only")
        self.app.push(menu.Settings(self.d))
        self.app.push(menu.Songs(self.d))
        self.press("X", "DOWN", "A")
        self.app._draw(time.monotonic())
        self.assertEqual(self.listed(), [])
        self.press("X", "B")
        self.assertEqual(len(self.app.screens), 2)

    def test_a_song_nobody_touched_isnt_kept(self):
        for downs in (2, 3):                                 # New song, and the one it came with
            self.app.push(menu.Settings(self.d))
            self.press("R1", "R1", *["DOWN"] * downs, "A")
            self.assertEqual(len(self.app.screens), 1)
            self.app.autosave.save()
            self.assertEqual(self.listed(), [])

    def test_every_hint_fits(self):
        """Pictures of buttons are wider than their names: none of the lines may run off the screen, or into the load."""
        font, room = self.app.theme.font("xs"), 492 - pages.HINT_AT
        dials = max(("step", "moves", "colour", "pattern", "level", "tone"), key=lambda n: font.size(n)[0])
        for line in pages.HINTS.values():
            self.assertLessEqual(caps.picture(font, line.format(dials), False).get_width(), room - 32, line)
        for line in pages.MORE.values():
            self.assertLessEqual(caps.picture(font, line, True).get_width(), room, line)
        self.assertEqual(caps.pieces("A put   hold A ^v move   SELECT+<> track"), (
            ("key", "A"), ("text", "put"), ("next", ""), ("text", "hold"), ("key", "A"), ("pad", "^v"), ("text", "move"),
            ("next", ""), ("key", "SELECT"), ("text", "+"), ("pad", "<>"), ("text", "track")))

    def test_names_are_cut_between_words(self):
        font = self.app.theme.font("xs")
        self.assertEqual(pages.fit(font, "Glass keys", 200), "Glass keys")
        self.assertEqual(pages.fit(font, "Glass keys", font.size("Glass k")[0]), "Glass")
        self.assertTrue(pages.fit(font, "Harpsichord", 30).endswith("."))
        self.assertLessEqual(font.size(pages.fit(font, "Harpsichord", 30))[0], 30)

    def test_the_menu_has_tabs(self):
        self.app.push(menu.Settings(self.d))
        self.app._draw(time.monotonic())
        key = self.d.key
        self.press("DOWN", "DOWN", "R1", "RIGHT")            # a new tab starts at its top: the song's key
        self.assertEqual(self.d.key, (key + 1) % 12)
        self.press("L1", "L1", "R1", "R1", "LEFT")           # and they go round
        self.assertEqual(self.d.key, key)
        self.press("B")
        self.assertEqual(len(self.app.screens), 1)

    def shown(self, *buttons):
        """The words on screen after these buttons, in the menu."""
        said, real = [], menu.List
        with mock.patch.object(menu, "List", lambda rows, **kw: (said.append(rows), real(rows, **kw))[1]):
            self.app.push(menu.Settings(self.d))
            self.app._draw(time.monotonic())
            self.press(*buttons)
            self.app._draw(time.monotonic())
        while len(self.app.screens) > 1:
            self.app.pop()
        return dict(said[-1])

    def test_whats_for_testing_is_off_until_its_switched_on(self):
        self.assertFalse(any(flags.on(self.app, f.key) for f in flags.FLAGS))
        self.assertNotIn("An Akai effect", self.shown())
        self.assertNotIn("The test song", self.shown("R1"))
        there = ("L1", "UP", "UP", "A")                      # Prismo, the last tab, and the row before Quit
        self.assertEqual(self.shown(*there), {f.name: "off" for f in flags.FLAGS})
        self.assertEqual(set(self.shown(*there, "A", "DOWN", "RIGHT", "DOWN", "A", "A").values()), {"on", "off"})
        self.assertEqual([flags.on(self.app, k) for k in (flags.AKAI, flags.TEST_SONG, flags.LOG)], [True, True, False])
        self.assertIn("An Akai effect", self.shown())
        self.assertIn("The test song", self.shown("R1"))
        self.assertEqual(self.app.settings["flags"], {flags.AKAI: True, flags.TEST_SONG: True})
        flags.switch(self.app, flags.AKAI)
        self.assertEqual(self.app.settings["flags"], {flags.TEST_SONG: True})
        self.assertNotIn("An Akai effect", self.shown())
        self.d.voice.fx = {"uid": "x", "name": "Gone", "program": 0, "values": {}}      # (one a song has can be taken off)
        self.assertEqual(self.shown()["An Akai effect"], "Gone")

    def test_the_log_is_kept_only_while_its_asked_for(self):
        log = self.d.watch
        def second():
            before = log.path.read_text() if log.path.exists() else ""
            log.at -= 2
            with mock.patch.object(self.engine, "load", return_value=.5):
                log.frame()
            return (log.path.read_text() if log.path.exists() else "")[len(before):]
        self.assertEqual(second(), "")
        flags.switch(self.app, flags.LOG)
        self.assertIn(",0.500,", second())
        flags.switch(self.app, flags.LOG)
        self.assertEqual(second(), "")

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

    def test_every_list_moves(self):
        """A list told where its cursor is has to be told where it goes, or up and down do nothing."""
        source = Path(menu.__file__).read_text()
        for call in (n for n in ast.walk(ast.parse(source)) if isinstance(n, ast.Call) and getattr(n.func, "id", "") == "List"):
            said = {k.arg for k in call.keywords}
            self.assertTrue("index" not in said or "on_change" in said, f"menu.py:{call.lineno}")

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

    def test_the_pump_goes_to_the_daw_and_back_and_is_undone(self):
        d = self.d
        d.set_pump(.3)
        d.params.set("t4_ch.duck", 9.0)
        ducks = {f"{s}.duck": d.params[f"{s}.duck"].value for s in ("t1_ch", "t2_ch", "t3_ch", "t4_ch", "room_bus")}
        path, _lost = set_writer.save(d, Path(self.tmp.name) / "p.prismo")
        self.app.history.clear()
        d.page = band.SONG
        for x in (.8, .85, .9):
            d.turn(3, x)
        self.assertNotAlmostEqual(d.params["t4_ch.duck"].value, 9.0)
        self.app.undo()
        self.assertAlmostEqual(d.pump, .3)
        for pid, x in ducks.items():
            self.assertAlmostEqual(d.params[pid].value, x, 3)
        self.app.redo()
        self.assertAlmostEqual(d.pump, .9)
        set_reader.read(d, path)
        for pid, x in ducks.items():
            self.assertAlmostEqual(d.params[pid].value, x, 3, pid)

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

    def test_a_new_song_has_new_toys(self):
        self.d.voices[1].toy.toy = "Rain"
        self.d.fresh()
        self.assertEqual(self.d.voices[1].toy.toy, "Dots")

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

    @staticmethod
    def recorded(path, hz):
        path.parent.mkdir(parents=True, exist_ok=True)
        with wave.open(str(path), "wb") as w:
            w.setparams((1, 2, 48000, 0, "NONE", ""))
            w.writeframes(b"".join(int(9000 * math.sin(i * hz / 48000 * 2 * math.pi)).to_bytes(2, "little", signed=True) for i in range(9600)))

    def test_two_recordings_by_one_name_are_both_kept(self):
        d, here = self.d, Path(self.tmp.name)
        home = here / "recordings"
        for folder, hz in (("a", 262), ("b", 330)):          # as long as each other, too
            self.recorded(here / folder / "take C4.wav", hz)
        paths = []
        for col, folder in ((1, "a"), (2, "b"), (3, "a")):
            d.col = col
            d.bring(here / folder / "take C4.wav")
            paths.append(self.app.resolve(d.voice.source["path"]))
        self.assertEqual([p.name for p in paths], ["take C4.wav", "take C4 2.wav", "take C4.wav"])
        self.assertEqual(paths[1].read_bytes(), (here / "b" / "take C4.wav").read_bytes())
        # a set that has another by that name, from a computer: ours stays as it was, and its own is played
        self.recorded(here / "set" / "Recordings" / "take C4.wav", 440)
        theirs, ours = (here / "set" / "Recordings" / "take C4.wav").read_bytes(), paths[0].read_bytes()
        d.voices[1].lanes[0].edit(0, on=True, notes=[60])
        path, _lost = set_writer.save(d, here / "set" / "x.prismo")
        self.assertEqual((here / "set" / "Recordings" / "take C4.wav").read_bytes(), theirs)
        doc = json.loads(path.read_text())
        sample = next(t["instrument"]["sample"] for t in doc["tracks"] if t["instrument"].get("sample"))
        self.assertEqual((path.parent / sample["path"]).read_bytes(), ours)
        sample["path"] = "Recordings/take C4.wav"
        path.write_text(json.dumps(doc))
        set_reader.read(d, path)
        self.assertEqual((home / "take C4.wav").read_bytes(), ours)
        self.assertEqual(self.app.resolve(d.voices[1].source["path"]).read_bytes(), theirs)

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

    # -- the test song ----------------------------------------------------------------
    def checked(self, until=lambda c: False):
        """The test song played through as fast as it can be mixed, by its own clock. What it wrote."""
        d, now = self.d, [100.0]
        d.audio.backend.resume()
        with mock.patch.object(check, "time", mock.Mock(monotonic=lambda: now[0], strftime=time.strftime)):
            check.start(d)
            for e in d.seq.song:
                e.repeats = 1
            for i in range(9000):
                if not d.check.running or until(d.check):
                    break
                d.seq.advance()
                self.engine.render_f32(BUF, 512)
                now[0] += 512 / 48000
                if i % 2 == 0:
                    self.frames(1)
                    d.check.frame()
            d.check.frame()
        files = sorted((self.app.user_dir / "tests").glob("*.txt"))
        self.assertFalse((self.app.user_dir / "tests" / "tone.wav").exists())
        return files[-1].read_text()

    def test_the_test_song_measures_every_part(self):
        said = self.checked()
        self.assertIn("It played to the end.", said)
        for name in check.PARTS:
            self.assertIn(name, said)
        for _type, name in check.KINDS:
            self.assertIn(f"a recording, {name}", said)
        self.assertEqual(self.d.check.stage, "done")
        self.assertNotIn("a_type", self.d.voices[1].sound)         # the bass is a bass again

    def test_the_test_song_is_never_saved(self):
        self.blank()
        self.press("A")
        self.app.save("Mine")
        self.press("DOWN", "A")                              # not saved yet
        was, kept = self.song(), (self.app.projects_dir / "Mine.json").read_bytes()

        def saves(c):
            self.assertEqual(self.app.project_name, check.NAME)
            self.app.save("Mine")
            self.app.save()
            self.d.touch()
            self.assertFalse(self.app.autosave.save())
            if c.said == 1:
                self.d.stop()
            return False
        self.checked(saves)
        self.assertEqual((self.app.project_name, self.song()), ("Mine", was))
        self.assertEqual(self.listed(), ["Mine"])
        self.assertEqual((self.app.projects_dir / "Mine.json").read_bytes(), kept)
        self.app.save()                                      # and it can be saved again
        self.assertNotEqual((self.app.projects_dir / "Mine.json").read_bytes(), kept)

    def test_closing_during_the_test_song_comes_back_to_yours(self):
        self.app.save("Saved")
        self.app.project_name = "Mine"
        self.d.touch()
        check.start(self.d)
        self.d.touch()
        self.app.close()
        self.assertEqual(self.listed(), ["Mine", "Saved"])
        self.assertEqual(self.app.settings["open_unsaved"], "Mine")

    def test_a_song_opened_during_the_test_song_stays_open(self):
        self.app.save("Other")
        self.app.save("Mine")
        check.start(self.d, menu.unused(self.app, check.NAME))
        self.d.check.frame()
        self.app.push(menu.Settings(self.d))
        self.app.push(menu.Songs(self.d))
        self.press(*["DOWN"] * self.listed().index("Other"), "A")
        for _ in range(3):
            self.d.check.frame()
        self.assertFalse(self.d.check.running)
        self.assertEqual(self.app.project_name, "Other")
        self.assertEqual(sorted(self.listed()), ["Mine", "Other"])

    def test_every_part_of_the_test_song_sounds(self):
        d = self.d
        check.write(d)
        d.audio.backend.resume()
        for k in range(1, 7):
            for v in d.voices:
                for s in v.strips:
                    d.params.set(f"{s}.mute", float(v.i != k))
            d.part = max(0, k - 1)
            d.play(True)
            top = 0.0
            for _ in range(100):
                d.seq.advance()
                top = max(top, render(self.engine, 1))
            d.stop()
            render(self.engine, 60)
            self.assertGreater(top, .02, d.voices[k].name)
            self.assertLess(top, 1.0)

    def test_the_pages_go_along_with_the_test_song(self):
        d, seen = self.d, set()
        d.page = band.GRID

        def look(c):
            if c.stage == "song" and c.said is not None:
                self.assertEqual(d.part, c.said)
                if (head := d.playhead(d.voices[d.col])) is not None:
                    seen.add((d.part, d.row // band.WINDOW, head // band.WINDOW))
        self.checked(look)
        self.assertLessEqual({(p, w, w) for p in range(8) for w in range(2)}, seen)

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

    def opening(self, load, *events):
        """Play the opening, with a frame a 20th of a second whatever the clock says: what it returned, and
        how far in each frame was. `events` are the buttons of a frame each."""
        seen, given = [], list(events)
        paint = splash.Splash.paint

        def painted(s, surf, t, waited=0.0):
            seen.append((t, waited))
            paint(s, surf, t, waited)
        with mock.patch.object(splash.Splash, "paint", painted), \
             mock.patch.object(splash.pygame.time, "Clock", lambda: mock.Mock(tick=lambda fps: time.sleep(.002) or 50)), \
             mock.patch.object(self.app.input, "poll", lambda ev, now: given.pop(0) if given else []):
            return splash.play(self.app, load), seen

    def test_the_opening_is_up_before_anything_loads_and_plays_to_its_end(self):
        shown = []

        def load():
            shown.append("load")
            self.app.toast("Loaded Night bus", 2)
            return "desk"
        with mock.patch.object(self.app, "_present", lambda rects: shown.append("frame")):
            made, seen = self.opening(load)
        self.assertEqual((made, shown[0]), ("desk", "frame"))
        self.assertGreaterEqual(seen[-1][0], splash.LENGTH - .051)
        self.assertEqual(seen[-1][1], 0)                       # it never had to wait
        self.assertEqual(self.app._toast[0], "Loaded Night bus")

    def test_the_opening_stays_until_its_loaded(self):
        hold = threading.Event()
        threading.Timer(1.0, hold.set).start()
        made, seen = self.opening(lambda: hold.wait(20) and "desk")
        self.assertEqual(made, "desk")
        self.assertIn(splash.STAY, [t for t, _w in seen])
        self.assertGreater(seen[-1][1], 0)
        self.assertGreaterEqual(seen[-1][0], splash.LENGTH - .051)

    def test_a_button_skips_the_opening_once_its_loaded(self):
        made, seen = self.opening(lambda: "desk", [], [InputEvent("A", "press")])
        self.assertEqual(made, "desk")
        self.assertLess(seen[-1][0], 1)
        was = self.d.page, self.d.col, self.d.row, self.d.part, self.d.playing, self.app.history.can_undo
        for b in ("A", "B", "X", "Y", "START", "SELECT", "MENU", "L1", "R1", "UP", "LEFT"):
            self.up(b)                                         # let go of in the app, but never pressed there
            self.assertEqual((self.d.page, self.d.col, self.d.row, self.d.part, self.d.playing, self.app.history.can_undo), was, b)
            self.assertEqual(len(self.app.screens), 1, b)

    def test_what_goes_wrong_while_loading_is_said(self):
        def load():
            raise RuntimeError("no engine")
        with mock.patch.object(self.app, "shutdown") as shut, self.assertRaisesRegex(RuntimeError, "no engine"):
            self.opening(load)
        shut.assert_called_once()

    def test_stopping_the_test_song_keeps_what_it_has(self):
        def stop(c):
            if c.said == 2 and len(c.now.loads) > 5:
                self.d.stop()
            return False
        said = self.checked(stop)
        self.assertIn("Stopped before the end.", said)
        self.assertIn(check.PARTS[2], said)
        self.assertNotIn(check.PARTS[3], said)

    def test_opening_something_else_ends_the_test(self):
        def other(c):
            if c.stage == "held" and self.d.voices[1].name == "Plain bass":
                self.d.fresh()
            return False
        said = self.checked(other)
        self.assertIn("Something else", said)
        self.assertNotIn("a_type", self.d.voices[1].sound)


if __name__ == "__main__":
    unittest.main()
