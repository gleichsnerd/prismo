# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""Songs kept, opened and deleted: they come back as they were, saved or not, and one that's damaged leaves
what's open alone.
make test        (in pocket/)
"""
import json
import time
import unittest
from pathlib import Path
from unittest import mock

from playing import Playing   # it says where the app is, so it comes first


import main
import menu
import set_reader
import set_writer

from pocketry.core.settings import Settings


class Songs(Playing):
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

    def test_the_wav_is_the_whole_song(self):
        d = self.d
        d.seq.song = d.seq.song[:1]
        d.sync()
        got = []
        with mock.patch.object(d.music, "bounce", lambda **k: got.append((d.seq.song_mode, k["tail"]))):
            menu.render(d)
        self.assertEqual(got, [(True, 4.0)])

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

    def test_a_new_song_has_new_toys(self):
        self.d.voices[1].toy.toy = "Rain"
        self.d.fresh()
        self.assertEqual(self.d.voices[1].toy.toy, "Dots")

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


if __name__ == "__main__":
    unittest.main()
