# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""Brings the DAW's synth sounds across: reads daw/src/sounds.rs and writes
app/library.txt, a sound a line.

    make sounds        (in pocket/)
"""
import re
import sys
from pathlib import Path

POCKET = Path(__file__).resolve().parent.parent
LIBRARY = POCKET / "app" / "library.txt"
HEAD = "# Prismo's synth sounds, from daw/src/sounds.rs. GPL-3.0-or-later. Made by tools/make_library.py (make sounds)."


def library() -> str:
    """What library.txt should say."""
    src = (POCKET.parent / "daw" / "src" / "sounds.rs").read_text()
    a = src.index("pub const SYNTH")
    rows = re.findall(r'\(\s*"([^"]+)",\s*"([^"]+)",\s*"([^"]*)",?\s*\)', src[a:src.index("\n];", a)])
    if not rows:
        sys.exit("no sounds found: has sounds.rs changed shape?")
    return "\n".join([HEAD] + ["|".join(r) for r in rows]) + "\n"


if __name__ == "__main__":
    LIBRARY.write_text(library())
    print(f"{len(library().splitlines()) - 1} sounds")
