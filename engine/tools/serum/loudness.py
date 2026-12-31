# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""How loud a converted preset plays, by playing it."""
from __future__ import annotations

import math
from pathlib import Path

from prismo_engine import Synth


def prism_defaults() -> dict:
    """Every Prism control at its default, so a converted preset sets them all."""
    with Synth(48000) as synth:
        return {p.id: float(p.default) for p in synth.params}


def loudness(values: dict, doc: dict | None = None, base: Path | None = None, seconds: float = 1.5,
             notes=(48, 55, 60, 64)) -> float:
    """How loud Prism plays this: the loudest 0.1 s of a held C major chord (one note, for a preset
    Serum tags Mono), so a pluck counts by its strike, not its tail. (A loudness meter's reading,
    K-weighted and gated, matched Serum's renders worse: 3.3 dB spread against 2.9.)"""
    with Synth(48000) as synth:
        synth.load_patch({**(doc or {}), "values": values}, base or Path("."))
        for note in notes:
            synth.note_on(note, 0.8)
        win, best = 5120, 0.0
        for _ in range(int(seconds * 48000 / win)):
            xs = synth.render(win)
            best = max(best, math.sqrt(sum(x * x for x in xs) / len(xs)))
        return best


LOUDNESS = 0.170  # the loudest 0.1 s of a converted preset's chord, set by its LEVEL (and OUTPUT past it)
LOUDNESS_KEEP, LOUDNESS_REF = 0.1, 0.077  # how much of the preset's own level (as converted) is kept around REF
# (against 58 Serum renders: 2.9 dB spread, the median within 0.3 dB)
