# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""Render every factory patch to a WAV, playing a short phrase.

    make && PYTHONPATH=python python3 examples/render_patches.py out/
"""
import sys
from pathlib import Path

from prismo_engine import Synth, factory_patches

PHRASE = [(57, 0.0, 0.9), (60, 0.0, 0.9), (64, 0.0, 0.9), (69, 1.0, 0.6), (67, 1.5, 0.6)]  # note, start, length (s)


def render(name: str, rate: int = 48000):
    s = Synth(rate)
    s.load_patch(name)
    events = sorted([(t, 1, n) for n, t, _ in PHRASE] + [(t + d, 0, n) for n, t, d in PHRASE])
    out, now = [], 0.0
    for at, on, note in events:
        out.append(s.render(int((at - now) * rate)))
        now = at
        s.note_on(note, 0.8) if on else s.note_off(note)
    out.append(s.render(int(2.0 * rate)))   # let it ring
    audio = out[0]
    for part in out[1:]:
        audio += part
    return s, audio


def main():
    dest = Path(sys.argv[1] if len(sys.argv) > 1 else "out")
    dest.mkdir(parents=True, exist_ok=True)
    for name in factory_patches():
        s, audio = render(name)
        path = dest / f"{name}.wav"
        s.save_wav(path, audio)
        print(f"{path}  ({len(audio) // 2 / s.sample_rate:.1f} s)")


if __name__ == "__main__":
    main()
