#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""Turn Serum 2 presets (.SerumPreset) into Prism presets.

On your own computer, from your own presets: what this writes stays
yours, and nothing here ships a preset, a table or a sample. Each preset
becomes "<name>.json" in --out (a Prism patch, see docs/patch-format.md), with
what it plays beside it: wavetables in "tables/", samples and noises in
"samples/", impulse responses in "irs/"; and a line in the report for
what didn't come across.

    python3 tools/serum_convert.py ~/presets/*.SerumPreset --out ~/prism \
        --serum "~/Documents/Xfer/Serum 2 Presets"

Run `make` in engine/ first: the presets are played to even out their levels.
For a Pocketry app, copy --out into its user folder's presets/prism/.

Prism has what Serum's voice has: three oscillators (wavetable, sample or
multisample) with unison, two warps and their routing; sub and noise
(sampled too); two filters; four envelopes; ten LFOs (drawn shapes kept);
eight macros; an effects rack of twelve with two send buses; and 64
routes. The converter maps all of it, and says what it couldn't: effects
past twelve or of kinds Prism lacks; granular and spectral oscillators
come over as Prism's own, their finer controls approximate. FX buses become Prism's two send buses (each
fed by the most any playing source sends it); the band splitter's bands
become slots placed LOW, MID and HIGH.

What a preset plays comes from, in order: the preset itself (tables and
noises it embeds), --serum (your Serum 2 folder: its Tables, Noises,
samples and impulse responses, matched by path, then by name), another
preset of the batch that embeds the same table, or for a table a stand-in
drawn from its name, which the report flags.

Reading a preset needs a zstd decoder: `pip install zstandard` (Python
3.14 has one built in). Samples and impulse
responses need numpy, and soundfile where they aren't WAVs.
"""
from __future__ import annotations

import argparse
import sys
from pathlib import Path

from serum import convert_all


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("presets", nargs="+", help=".SerumPreset files (or folders of them)")
    ap.add_argument("--out", required=True, help="where the Prism presets go")
    ap.add_argument("--serum", "--tables", action="append", default=[], dest="serum",
                    help="your Serum 2 folder, or its Tables, Noises or samples (repeatable)")
    ap.add_argument("--no-balance", action="store_true", help="don't even out how loud the presets are")
    a = ap.parse_args(argv)
    paths = []
    for p in a.presets:
        p = Path(p).expanduser()
        paths += sorted(p.rglob("*.SerumPreset")) if p.is_dir() else [p]
    done = convert_all(paths, a.out, a.serum, balance=not a.no_balance)
    for name, jp, notes in done:
        print(f"{name}  ->  {jp}")
        for n in notes:
            print(f"    - {n}")
    print(f"{len(done)} converted")
    return 0 if done else 1


if __name__ == "__main__":
    sys.exit(main())
