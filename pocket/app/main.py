# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""Prismo -- sounds and whole songs in your hands, on Prismo's engines: a tracker's
grid under your thumbs, four dials under the sticks, and a mixer, Prismo's
Studio and Prismo's drums behind them.

    L1 R1    the pages: Song, Grid, Notes, Sound, Mix
    sticks   the four dials along the bottom, whatever page it is
    START    play the part you're in, round and round; on Song, the song from here
    SELECT   held, the other half of the buttons (MENU, "What the buttons do")
    MENU     this track, the song, files and the rest, a tab each

    make run        (in pocket/)
"""
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
if not (HERE / "pocketry").is_dir():  # running from the repo, not a packaged port
    sys.path.insert(0, str(HERE.parent / "build" / "pocketry"))
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import splash
import starter
from buttons import Pad
from desk import Desk
from pages import Body, Dials, Foot, Top

from pocketry.core import App
from pocketry.core.ui import Column, component, use_watch


@component
def Main(d, pad):
    use_watch(lambda: (d.page, d.hands, d.col == 0))
    return Column(Column(Top(d), Body(d), Dials(d), Foot(d), padding=[8, 10], gap="sm", flex=1), style="screen",
                  width=512, height=384, on_button=pad)


FULL_SPEED = True          # (tools/package_port.py: the processor's clocks are held up while this runs)


def make_app():
    app = App("Prismo", HERE)
    app.undo_buttons = {}      # undo is SELECT+Y here, and in the menu
    desk = Desk(app)
    starter.write(desk)
    app.history.clear()
    app.project_name = "Night bus"
    app.autosave.dirty = False      # nobody's changed it yet
    return app, desk


def main() -> None:
    app, desk = make_app()
    if not app.headless:
        app.on_start(lambda: splash.show(app))
    app.run(Main(desk, Pad(desk)))


if __name__ == "__main__":
    main()
