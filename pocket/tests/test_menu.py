# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""MENU and every list: what's in them, that they fit, and what's switched off for a release.
make test        (in pocket/)
"""
import ast
import time
import unittest
from pathlib import Path
from unittest import mock

from playing import Playing   # it says where the app is, so it comes first


import band
import caps
import flags
import menu
import pages


class Menu(Playing):
    def test_the_standard_menu_still_opens(self):
        self.d.view, self.d.page = "Player", band.SOUND
        self.frames(1)
        self.app.open_menu()
        self.app._draw(time.monotonic())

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

    def test_every_list_moves(self):
        """A list told where its cursor is has to be told where it goes, or up and down do nothing."""
        source = Path(menu.__file__).read_text()
        for call in (n for n in ast.walk(ast.parse(source)) if isinstance(n, ast.Call) and getattr(n.func, "id", "") == "List"):
            said = {k.arg for k in call.keywords}
            self.assertTrue("index" not in said or "on_change" in said, f"menu.py:{call.lineno}")


if __name__ == "__main__":
    unittest.main()
