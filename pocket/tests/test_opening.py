# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""The opening, which is up before the rest of the app has loaded.
make test        (in pocket/)
"""
import threading
import time
import unittest
from unittest import mock

from playing import Playing   # it says where the app is, so it comes first


import splash

from pocketry.core.input import InputEvent


class Opening(Playing):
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


if __name__ == "__main__":
    unittest.main()
