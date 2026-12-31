# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""The test song: what it measures, how the pages go along with it, and that it leaves your own song alone.
make test        (in pocket/)
"""
import time
import unittest
from unittest import mock

from playing import BUF, Playing, render   # it says where the app is, so it comes first


import band
import check
import menu


class Checking(Playing):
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
