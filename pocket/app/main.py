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

from pocketry.core import App

FULL_SPEED = True          # (tools/package_port.py: the processor's clocks are held up while this runs)


def load(app):
    """Everything behind the opening. It's imported here, not at the top, because on a handheld that takes seconds,
    most of all the first time after an update."""
    import starter
    from desk import Desk

    app.undo_buttons = {}      # undo is SELECT+Y here, and in the menu
    desk = Desk(app)
    starter.write(desk)
    app.history.clear()
    app.project_name = "Night bus"
    app.autosave.dirty = False      # nobody's changed it yet
    return desk


def make_app():
    app = App("Prismo", HERE)
    return app, load(app)


def main() -> None:
    app = App("Prismo", HERE)

    def ready():
        desk = load(app)
        app.reopen_last_project()
        desk.tidy()
        import buttons  # noqa: F401 - so there's nothing left to wait for
        import pages  # noqa: F401
        return desk

    desk = ready() if app.headless else splash.play(app, ready)
    if desk is None:           # closed before it was open
        return
    from buttons import Pad
    from pages import Main

    app.reopen_last = False    # it's been done; and what's unsaved is still kept on the way out
    app.on_start(lambda: setattr(app, "reopen_last", True))
    app.run(Main(desk, Pad(desk)))


if __name__ == "__main__":
    main()
