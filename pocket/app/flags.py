# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""What's off until it's switched on: features still being tried, and what's for finding out what's wrong.

They're switched in MENU, on the Prismo tab, under "Early features and testing", and stay as they're left. Off, there's
no way in to a feature; a song that has it already goes on playing it. To release one, make its last value True.
"""
from __future__ import annotations

from typing import NamedTuple

from pocketry.audio.host.watch import Watch


class Flag(NamedTuple):
    key: str            # what it's kept under: it stays the same, whatever the menu calls it
    name: str
    does: str
    released: bool      # whether it's on for everyone who hasn't said otherwise


AKAI, TEST_SONG, LOG, LOAD = "akai", "test_song", "log", "load"
FLAGS = (
    Flag(AKAI, "Akai plugins", "instruments and effects made for an MPC", False),
    Flag(TEST_SONG, "The test song", "on the Song tab: plays, and notes what it costs", False),
    Flag(LOG, "Keep a log", "user/perf.csv: how hard it works, each second", False),
    Flag(LOAD, "Show the processor", "how hard it works, at the bottom right", False),
)
_RELEASED = {f.key: f.released for f in FLAGS}


def on(app, key: str) -> bool:
    return bool((app.settings.get("flags") or {}).get(key, _RELEASED[key]))


def switch(app, key: str) -> None:
    """On if it's off, and off if it's on. Only what isn't as it comes is kept."""
    changed = {k: x for k, x in (app.settings.get("flags") or {}).items() if k != key}
    if on(app, key) == _RELEASED[key]:
        changed[key] = not _RELEASED[key]
    app.settings["flags"] = changed


class Log(Watch):
    """Pocketry's record of how hard the machine's working, written only while it's asked for. What came late is
    counted either way, for the screen."""

    def _write(self, line: str) -> None:
        if on(self.app, LOG):
            super()._write(line)
