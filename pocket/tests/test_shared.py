# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""What the app shares with the rest of Prismo stays the same as it is there:
the DAW's synth sounds and recordings, and the engines beside this folder.
make test        (in pocket/)
"""
import sys
import unittest
from pathlib import Path

POCKET = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(POCKET / "tools"))
sys.path.insert(1, str(POCKET / "build" / "pocketry"))
import make_library  # noqa: E402
import make_splash  # noqa: E402
import pygame  # noqa: E402


class Shared(unittest.TestCase):
    def test_the_synth_sounds_are_the_daws(self):
        self.assertEqual(make_library.LIBRARY.read_text(), make_library.library(), "the DAW's sounds have changed: make sounds")
        self.assertEqual(make_library.MODELS.read_text(), make_library.models(), "the instruments' sounds have changed: make sounds")

    def test_the_openings_logo_is_the_brands(self):
        had, now = pygame.image.load(str(make_splash.PICTURE)), make_splash.picture()
        self.assertEqual(had.get_size(), now.get_size())
        a, b = (pygame.image.tobytes(s, "RGB") for s in (had, now))
        self.assertLess(max(abs(x - y) for x, y in zip(a, b)), 24, "the logo has changed: make splash")

    def test_the_engines_are_the_ones_beside_us(self):
        for part in ("engine", "kit", "sampler", "instruments"):
            self.assertEqual((POCKET / "build" / "pocketry" / f"prismo-{part}").resolve(), (POCKET.parent / part).resolve())

    def test_the_package_takes_the_daws_recordings(self):
        named = [ln for ln in (POCKET / "app" / "uses.txt").read_text().splitlines() if ln and not ln.startswith("#")]
        self.assertIn((POCKET.parent / "daw" / "recordings" / "recordings.zip").resolve(), [(POCKET / "app" / n).resolve() for n in named])


if __name__ == "__main__":
    unittest.main()
