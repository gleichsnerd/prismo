# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""Recordings for the preset converters: read into numpy, and the note each one sounds at."""
from __future__ import annotations

import math
import re
from dataclasses import dataclass
from pathlib import Path

from prismo_engine import wav

LOWEST, HIGHEST = 40.0, 2000.0   # Hz listened for
LISTENS = 7                      # places in the sound the pitch is read at
CLEAR = 0.25                     # how far from repeating itself a stretch may be and still count as a note


@dataclass
class Sound:
    data: object          # numpy float32, (frames, channels)
    sample_rate: int

    @property
    def frames(self) -> int:
        return self.data.shape[0]

    @property
    def channels(self) -> int:
        return self.data.shape[1]

    @property
    def peak(self) -> float:
        return float(abs(self.data).max()) if self.frames else 0.0


def load(path, seconds: float = 600.0) -> Sound:
    """The first `seconds` of a recording. ValueError if it can't be read."""
    import numpy as np
    a = wav.read(path)
    x = np.frombuffer(a.samples, np.float32).reshape(-1, a.channels)
    if a.channels > 2:
        x = x.mean(axis=1, keepdims=True)
    return Sound(x[: int(seconds * a.sample_rate)], a.sample_rate)


NOTES = {"C": 0, "D": 2, "E": 4, "F": 5, "G": 7, "A": 9, "B": 11}


def root_from_name(name: str) -> int | None:
    """The note a file name says it is, or None ("Piano C#3" 49, "pad_60" 60)."""
    stem = Path(name).stem
    named = re.findall(r"(?<![A-Za-z])([A-Ga-g])([#b]?)(-?\d)(?!\d)", stem)
    if named:
        letter, accidental, octave = named[-1]
        note = NOTES[letter.upper()] + {"#": 1, "b": -1, "": 0}[accidental] + 12 * (int(octave) + 1)
        if 0 <= note <= 127:
            return note
    for number in reversed(re.findall(r"(?<!\d)(\d{2,3})(?!\d)", stem)):
        if 12 <= int(number) <= 120:
            return int(number)
    return None


def root_by_ear(sound: Sound) -> int | None:
    """The nearest note to the pitch heard in a recording, or None where there's no one clear pitch."""
    import numpy as np
    x = sound.data.mean(axis=1).astype(np.float64)
    rate, hop = sound.sample_rate, max(1, sound.sample_rate // 100)
    span = int(2 * rate / LOWEST) + 2          # two periods of the lowest note
    steps = (len(x) - span) // hop
    if steps < 2:
        return None
    level = np.abs(x[: steps * hop]).reshape(steps, hop).max(axis=1)
    if level.max() <= 1e-4:
        return None
    first = min(steps - 1, int(level.argmax()) + 3)          # past the attack
    loud = [i for i in range(first, steps) if level[i] >= 0.2 * level.max()]
    if not loud:
        return None
    heard = []
    picks = sorted({loud[round(k * (len(loud) - 1) / (LISTENS - 1))] for k in range(LISTENS)})
    for i in picks:
        hz = _pitch(x[i * hop:i * hop + span], rate)
        if hz:
            heard.append(69 + 12 * math.log2(hz / 440))
    if len(heard) <= len(picks) // 2:
        return None
    middle = sorted(heard)[len(heard) // 2]
    agree = [n for n in heard if abs(n - middle) < 0.4]
    return round(sum(agree) / len(agree)) if 3 * len(agree) >= 2 * len(heard) else None


def _pitch(x, rate: float) -> float | None:
    """How often a stretch of sound repeats itself, in Hz: the first shift it closely matches itself
    at (the YIN method, its differences weighed against the average of those before)."""
    import numpy as np
    half = len(x) // 2
    top = min(half - 1, int(rate / LOWEST))
    size = 1 << (len(x) + half).bit_length()
    match = np.fft.irfft(np.fft.rfft(x, size) * np.conj(np.fft.rfft(x[:half], size)), size)[: top + 1]
    power = np.concatenate([[0.0], np.cumsum(x * x)])
    apart = power[half] + power[half:half + top + 1] - power[: top + 1] - 2 * match
    lags = np.arange(1, top + 1)
    apart = np.concatenate([[1.0], apart[1:] * lags / np.maximum(np.cumsum(apart[1:]), 1e-12)])
    at = max(2, int(rate / HIGHEST))
    while at < top and apart[at] >= 0.1:
        at += 1
    if at >= top:                                            # never that close: the closest there is
        at = max(2, int(rate / HIGHEST)) + int(apart[max(2, int(rate / HIGHEST)):top].argmin())
    while at + 1 < top and apart[at + 1] < apart[at]:
        at += 1
    if apart[at] >= CLEAR or at + 1 > top:
        return None
    a, b, c = apart[at - 1], apart[at], apart[at + 1]
    bend = a - 2 * b + c
    return rate / (at + (0.5 * (a - c) / bend if bend > 0 else 0.0))
