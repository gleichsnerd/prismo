# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""Small WAV reading and writing, with no dependencies (FLAC, AIFF, OGG and MP3 are read too, where the
soundfile package is installed).

Reads PCM (8, 16, 24, 32-bit) and IEEE float (32, 64-bit) files, mono or
multichannel, into interleaved floats; writes 32-bit float WAVs. Also finds
the cycle length a wavetable WAV declares in its "clm " chunk, the way most
wavetable synths write it.
"""
from __future__ import annotations

import re
import struct
from array import array
from dataclasses import dataclass
from pathlib import Path


@dataclass
class Audio:
    samples: array      # interleaved float32
    channels: int
    sample_rate: int
    cycle: int | None   # a wavetable's declared cycle length, if any

    @property
    def frames(self) -> int:
        return len(self.samples) // self.channels

    def mono(self) -> array:
        if self.channels == 1:
            return self.samples
        c, s = self.channels, self.samples
        return array("f", (sum(s[i:i + c]) / c for i in range(0, len(s), c)))


def read(path) -> Audio:
    data = Path(path).read_bytes()
    if data[:4] != b"RIFF" or data[8:12] != b"WAVE":
        return _other(path)
    fmt = None
    body = None
    cycle = None
    at = 12
    while at + 8 <= len(data):
        cid, size = data[at:at + 4], struct.unpack_from("<I", data, at + 4)[0]
        chunk = data[at + 8:at + 8 + size]
        if cid == b"fmt ":
            fmt = struct.unpack_from("<HHIIHH", chunk)
            if fmt[0] == 0xFFFE and len(chunk) >= 26:   # WAVE_FORMAT_EXTENSIBLE: the real tag
                fmt = (struct.unpack_from("<H", chunk, 24)[0],) + fmt[1:]
        elif cid == b"data":
            body = chunk
        elif cid == b"clm ":
            m = re.search(rb"<!>(\d+)", chunk)
            cycle = int(m.group(1)) if m else None
        at += 8 + size + (size & 1)
    if fmt is None or body is None:
        raise ValueError(f"{path}: no fmt or data chunk")
    tag, channels, rate, _, _, bits = fmt
    if tag == 3 and bits == 32:
        out = array("f", body[: len(body) // 4 * 4])
    elif tag == 3 and bits == 64:
        out = array("f", array("d", body[: len(body) // 8 * 8]))
    elif tag == 1 and bits == 16:
        out = array("f", (v / 32768.0 for v in array("h", body[: len(body) // 2 * 2])))
    elif tag == 1 and bits == 32:
        out = array("f", (v / 2147483648.0 for v in array("i", body[: len(body) // 4 * 4])))
    elif tag == 1 and bits == 24:
        n = len(body) // 3
        wide = bytearray(4 * n)     # each 24-bit value as the top of a 32-bit one
        for k in range(3):
            wide[k + 1::4] = body[k:3 * n:3]
        out = array("f", (v / 2147483648.0 for v in array("i", bytes(wide))))
    elif tag == 1 and bits == 8:
        out = array("f", ((b - 128) / 128.0 for b in body))
    else:
        raise ValueError(f"{path}: unsupported WAV format (tag {tag}, {bits} bits)")
    return Audio(out, channels, rate, cycle)


def _other(path) -> Audio:
    """A file that isn't a WAV, by way of soundfile."""
    try:
        import soundfile
    except ImportError:
        raise ValueError(f"{path}: not a WAV file (pip install soundfile reads FLAC, AIFF, OGG and MP3)") from None
    try:
        data, rate = soundfile.read(str(path), dtype="float32", always_2d=True)
    except (RuntimeError, OSError) as exc:
        raise ValueError(f"{path}: {exc}") from None
    return Audio(array("f", data.tobytes()), data.shape[1], int(rate), None)


def write(path, samples, sample_rate: int, channels: int = 2) -> None:
    """Write interleaved float samples as a 32-bit float WAV."""
    body = array("f", samples).tobytes()
    head = b"RIFF" + struct.pack("<I", 36 + len(body)) + b"WAVEfmt " + struct.pack(
        "<IHHIIHH", 16, 3, channels, sample_rate, sample_rate * channels * 4, channels * 4, 32) + b"data" + struct.pack("<I", len(body))
    Path(path).write_bytes(head + body)
