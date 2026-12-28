#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""Make the factory wavetables that are worked out rather than recorded.

    python3 tools/make_tables.py            # writes wavetables/Squeeze.wav and Strands.wav

  Squeeze   a saw, then a sine, pressed into less and less of its cycle and silent for the rest.
            The first half of POSITION is the saw, the second the sine.
  Strands   a hundred unrelated tones of sixteen harmonics, each grown from its own number.
            POSITION n / 99 is tone n, and between two numbers one turns into the other.

Both began as Pocketry instruments. Needs numpy.
"""
from __future__ import annotations

import struct
from pathlib import Path

import numpy as np

OUT = Path(__file__).resolve().parent.parent / "wavetables"
MASK = 0xFFFFFFFF


def noise(state: int) -> tuple[int, float]:
    """The next xorshift number, and it as -1..1."""
    state ^= (state << 13) & MASK
    state ^= state >> 17
    state ^= (state << 5) & MASK
    return state, (state - (1 << 32) if state >> 31 else state) / 2147483648.0


def strands(count: int = 100, length: int = 256, harmonics: int = 16) -> np.ndarray:
    cycle = np.arange(length) / length
    frames = []
    for n in range(count):
        state = 0x9E3779B9 ^ ((n + 1) * 2654435761 & MASK)
        wave = np.zeros(length)
        for h in range(harmonics):
            state, a = noise(state)
            state, b = noise(state)
            level = 1.0 if h == 0 else (0.5 + 0.5 * a) ** 2 / (1.0 + 0.35 * h)
            wave += level * np.sin(2 * np.pi * ((h + 1) * cycle + 0.5 + 0.5 * b))
        frames.append(wave / np.abs(wave).max())
    return np.array(frames)


def squeeze(each: int = 16, length: int = 1024, over: int = 32) -> np.ndarray:
    fine = np.arange(length * over) / (length * over)
    frames = []
    for shape in (lambda q: 1.0 - 2.0 * q, lambda q: np.sin(2 * np.pi * q)):
        for k in range(each):
            share = 1.0 - 0.85 * k / (each - 1)
            wave = np.where(fine < share, shape(fine / share), 0.0)
            spectrum = np.fft.rfft(wave)[: length // 2 + 1] / over
            spectrum[-1] = 0.0
            frames.append(np.fft.irfft(spectrum, length))
    return np.array(frames)


def write(path: Path, frames: np.ndarray, rate: int = 44100) -> None:
    """16-bit mono, with the cycle's length in a "clm " chunk."""
    peak = max(1.0, float(np.abs(frames).max()))
    audio = np.round(frames.ravel() / peak * 32767).astype("<i2").tobytes()
    note = f"<!>{frames.shape[1]} 00000000 wavetable (prismo)".encode()
    note += b"\0" * (len(note) & 1)
    chunks = b"WAVEfmt " + struct.pack("<IHHIIHH", 16, 1, 1, rate, rate * 2, 2, 16)
    chunks += b"clm " + struct.pack("<I", len(note)) + note + b"data" + struct.pack("<I", len(audio)) + audio
    path.write_bytes(b"RIFF" + struct.pack("<I", len(chunks)) + chunks)


if __name__ == "__main__":
    write(OUT / "Squeeze.wav", squeeze())
    write(OUT / "Strands.wav", strands())
