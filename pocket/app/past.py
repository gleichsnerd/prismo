# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""What a set's file has of what the song used to be (its versions, and what there is to undo in the DAW: see
docs/set-format.md). Nothing here reads it. It's put by, and goes back in the file when the song's made a set again,
so that a song that's been worked on here has all of it still on a computer.

It can be big, so the song itself only has the name of the file it's in.
"""
from __future__ import annotations

import hashlib
import json
import re
from pathlib import Path


def put_by(folder: Path, history) -> str | None:
    """Keep this, and say by what name. None: there's nothing to keep."""
    if not isinstance(history, dict) or not history:
        return None
    text = json.dumps(history)
    name = hashlib.sha256(text.encode()).hexdigest()[:24]
    path = folder / f"{name}.json"
    if not path.exists():
        folder.mkdir(parents=True, exist_ok=True)
        part = path.with_suffix(".part")          # whole, or not there
        part.write_text(text)
        part.replace(path)
    return name


def clean(name) -> str | None:
    return name if isinstance(name, str) and re.fullmatch("[0-9a-f]{24}", name) else None


def of(folder: Path, name: str | None) -> dict | None:
    """What was put by, if it's still there."""
    if name is None:
        return None
    try:
        return json.loads((folder / f"{name}.json").read_text())
    except (OSError, ValueError):
        return None
