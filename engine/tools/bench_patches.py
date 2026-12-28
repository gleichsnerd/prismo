#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""How much of the time patches take to play: eight notes held, as a share of one core.

    python3 tools/bench_patches.py                    # the built-in ones
    python3 tools/bench_patches.py ~/prism            # and every patch in a folder
    python3 tools/bench_patches.py --threads 3        # with voices spread over workers

`make bench` times one heavy patch to compare builds of the engine; this compares patches.
Needs `make` first.
"""
from __future__ import annotations

import argparse
import json
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "python"))
from prismo_engine import Synth  # noqa: E402

THREE = {"b_level": 0.5, "c_level": 0.5, "a_unison": 16, "b_unison": 16, "c_unison": 16}
PATCHES = {
    "default": {},
    "3 osc x16 unison": THREE,
    "heavy": {**THREE, "a_warp_mode": 10, "a_warp": 0.5, "b_warp2_mode": 13, "b_warp2": 0.5, "c_warp_mode": 1,
              "c_warp": 0.4, "fx1_type": 1, "fx2_type": 2, "fx3_type": 3, "fx4_type": 7, "f2_type": 14},
}
A53 = 4.5   # about how many times longer a Cortex-A53 core takes than a desktop one


def run(patch: dict, base: Path | None = None, seconds: float = 3.0, threads: int = 0) -> float:
    with Synth(48000, 256) as synth:
        synth.set_limits(16, 4.0, threads)
        synth.load_patch(patch, base)
        for note in (48, 52, 55, 60, 64, 67, 71, 72):
            synth.note_on(note, 0.8)
        synth.render(5120)
        start = time.perf_counter()
        for _ in range(int(48000 * seconds / 256)):
            synth.render(256)
        return (time.perf_counter() - start) / seconds


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("folders", nargs="*", help="folders of synth patches (converted ones, say)")
    ap.add_argument("--threads", type=int, default=0, help="worker threads for the voices")
    ap.add_argument("--a53", action="store_true", help="also print an estimate for a Cortex-A53 core")
    a = ap.parse_args(argv)
    rows = [(name, run({"values": v}, threads=a.threads)) for name, v in PATCHES.items()]
    given = []
    for folder in a.folders:
        for path in sorted(Path(folder).expanduser().glob("*.json")):
            doc = json.loads(path.read_text())
            if doc.get("module") == "prism":
                given.append((path.stem, run(doc, path.parent, threads=a.threads)))
    for name, share in rows + given:
        print(f"{name:28s} {share * 100:6.1f}%" + (f"   A53 ~{share * A53 * 100:5.0f}%" if a.a53 else ""))
    if given:
        shares = [s for _name, s in given]
        print(f"{'the folders: mean / worst':28s} {sum(shares) / len(shares) * 100:6.1f}% / {max(shares) * 100:.1f}%")
    return 0


if __name__ == "__main__":
    sys.exit(main())
