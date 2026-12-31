# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""The files a preset needs: tables, samples and impulse responses, shaped and written; and the .sfz of a multisample."""
from __future__ import annotations

import math
import re
import struct
from pathlib import Path

import sounds

from .meaning import clamp
from .measured import CONV_DAMP_DB, CONV_DECAY_DB, CONV_LEVEL_DB, CONV_SIZE_OVER, CONV_SIZE_POWER, CONV_TONE


def shape_ir(path: Path, size: float, keep: float = 12.0, sr: float = 48000.0, decay=None, predelay: float = 0.0,
             tone: float = 0.0, damping: float = 50.0):
    """Serum's convolve, measured clean (t384, against a plain convolution of its own dry sound):
    SIZE is how fast the impulse plays, its length x (SIZE / 100) ^ 0.7 and pitched up to match
    (Cold Abyss at 18 is 0.3 of its 12 s, 1.7 octaves up: the air over spiralling); and the result
    is the impulse as recorded, 18 dB down, where Prism evens every impulse out to the same energy.
    (rate, [left, right] or [mono], dB Serum's comes out over Prism's for the `keep` seconds Prism
    holds, at Prism's rate `sr`), or None where the file can't be read here."""
    try:
        import numpy as np
        st = sounds.load(path, 60.0)
        ch = st.channels
        x = st.data.astype(np.float64)
    except Exception:  # no decoder or no numpy: the impulse as it is
        return None
    peak = float(np.abs(x).max())
    if peak > 0:
        x = x / peak   # (Serum seems to: Cold Abyss, peaking at 0.78, came out 1.3 dB over Digital Hall's law)
    r = clamp(size / 100, 0.01, 2) ** (CONV_SIZE_POWER if size <= 100 else CONV_SIZE_OVER)
    if abs(r - 1) > 0.005:   # played 1 / r times as fast: the spectrum cut (or padded) to the new rate, then resampled
        n = max(16, int(len(x) * r))
        spec = np.fft.rfft(x, axis=0)
        if n // 2 + 1 <= len(spec):
            spec = spec[: n // 2 + 1]
        else:
            spec = np.concatenate([spec, np.zeros((n // 2 + 1 - len(spec), ch), spec.dtype)])
        x = np.fft.irfft(spec, n, axis=0) * (n / st.frames)
    if decay is not None and decay < 50:
        # DECAY under half fades the impulse as it goes (t387: at 10 the tail falls 5.1 dB a second
        # faster, at 50 not at all; taken as straight between)
        x = x * (10 ** (-CONV_DECAY_DB * (50 - max(decay, 0.0)) * np.arange(len(x)) / st.sample_rate / 20))[:, None]
    if abs(tone) > 0.5 or damping > 50.5:
        # TONE tilts the whole impulse, alike from its first tenth of a second to its fourth
        # (t384, noise bursts): at -50 the top falls 6 dB an octave from about 2.2 kHz, at +50 the
        # bottom from about 270 Hz; taken as moving evenly in octaves from open at 0. DAMPING over
        # half makes the top die sooner (t387: at 100, 17 dB down above 4 kHz after three seconds,
        # nothing at 50; taken as 5 dB a second above 3 kHz, straight between)
        spec = np.fft.rfft(x, axis=0)
        f = np.fft.rfftfreq(len(x), 1 / st.sample_rate)
        if tone < -0.5:
            spec = spec * (1 / np.sqrt(1 + (f / (20000 * (CONV_TONE[0] / 20000) ** (min(-tone, 100) / 50))) ** 2))[:, None]
        elif tone > 0.5:
            fc = 20 * (CONV_TONE[1] / 20) ** (min(tone, 100) / 50)
            spec = spec * (f / np.sqrt(f * f + fc * fc))[:, None]
        if damping > 50.5:
            low = (1 / (1 + (f / 3000.0) ** 4))[:, None]
            fall = 10 ** (-CONV_DAMP_DB * (min(damping, 100) - 50) / 50 * np.arange(len(x)) / st.sample_rate / 20)
            x = np.fft.irfft(spec * low, len(x), axis=0) + np.fft.irfft(spec * (1 - low), len(x), axis=0) * fall[:, None]
        else:
            x = np.fft.irfft(spec, len(x), axis=0)
    if predelay > 0:   # PREDELAY, seconds (t387: 0.1 starts 100 ms late): silence ahead of it
        x = np.concatenate([np.zeros((int(min(predelay, 1.0) * st.sample_rate), ch)), x])
    held = x[: int(keep * st.sample_rate)]
    energy = float((held ** 2).sum()) / ch * sr / st.sample_rate   # a channel's, counted at Prism's rate
    db = 10 * math.log10(energy) + CONV_LEVEL_DB if energy > 0 else 0.0
    return st.sample_rate, [x[:, c] for c in range(ch)], db


def write_pcm(path: Path, rate: int, chans: list) -> None:
    """24-bit WAV, as given (clipped at full scale, not normalised)."""
    import wave
    import numpy as np
    x = np.stack(chans, axis=1)
    pcm = np.clip(np.round(x * 8388607), -8388608, 8388607).astype("<i4")
    raw = pcm.reshape(-1, 1).view(np.uint8).reshape(-1, 4)[:, :3].tobytes()
    path.parent.mkdir(parents=True, exist_ok=True)
    with wave.open(str(path), "wb") as w:
        w.setnchannels(x.shape[1])
        w.setsampwidth(3)
        w.setframerate(int(rate))
        w.writeframes(raw)


def write_ir(path: Path, rate: int, chans: list) -> None:
    import wave
    import numpy as np
    x = np.stack(chans, axis=1)
    x = x / max(1e-9, float(np.abs(x).max()))
    pcm = np.clip(np.round(x * 8388607), -8388608, 8388607).astype("<i4")
    raw = pcm.reshape(-1, 1).view(np.uint8).reshape(-1, 4)[:, :3].tobytes()
    path.parent.mkdir(parents=True, exist_ok=True)
    with wave.open(str(path), "wb") as w:
        w.setnchannels(x.shape[1]), w.setsampwidth(3), w.setframerate(rate), w.writeframes(raw)


def table_frames(data, flen: int) -> int:
    """How many frames a table has: samples, or a WAV file, cut into frames flen long."""
    if isinstance(data, (list, tuple)):
        return len(data) // flen
    try:
        b = Path(data).read_bytes()
        i, ch, bits = 12, 1, 16
        while i + 8 <= len(b):
            cid, size = b[i:i + 4], struct.unpack("<I", b[i + 4:i + 8])[0]
            if cid == b"fmt ":
                ch, bits = struct.unpack("<H", b[i + 10:i + 12])[0], struct.unpack("<H", b[i + 22:i + 24])[0]
            elif cid == b"data":
                return size // (bits // 8) // max(ch, 1) // flen
            i += 8 + size + (size & 1)
    except (OSError, struct.error):
        pass
    return 0


def default_saw(n: int = 2048) -> list:
    """Serum's built-in "Default" table: a single plain saw, rising then falling at the middle."""
    return [((i / n + 0.5) % 1.0) * 2.0 - 1.0 for i in range(n)]


def stand_in(rel: str, n: int = 2048) -> list:
    """A table drawn from a factory table's name: its shapes, not its sound."""
    name = Path(str(rel)).stem.lower()

    def saw(t):
        return sum(math.sin(2 * math.pi * k * t) / k for k in range(1, 40)) * 0.55

    def square(t):
        return sum(math.sin(2 * math.pi * k * t) / k for k in range(1, 40, 2)) * 0.8

    def tri(t):
        return sum((-1) ** (k // 2) * math.sin(2 * math.pi * k * t) / (k * k) for k in range(1, 40, 2)) * 0.8

    def sine(t):
        return math.sin(2 * math.pi * t)

    if "saw" in name and "square" in name:
        shapes = [saw, square]
    elif "saw" in name:
        shapes = [saw]
    elif "square" in name or "pwm" in name:
        shapes = [square]
    elif "shape" in name or "basic" in name:
        shapes = [sine, tri, saw, square]
    elif "sin" in name or "flute" in name:
        shapes = [sine]
    else:
        shapes = [sine, saw]
    frames = []
    steps = 4 if len(shapes) > 1 else 1
    for s in range(len(shapes) - 1 if len(shapes) > 1 else 1):
        a, b = shapes[s], shapes[min(s + 1, len(shapes) - 1)]
        for j in range(steps):
            x = j / steps
            frames.append([(1 - x) * a(i / n) + x * b(i / n) for i in range(n)])
    if len(shapes) > 1:
        frames.append([shapes[-1](i / n) for i in range(n)])
    return [v for f in frames for v in f]


def write_table(path: Path, samples: list, flen: int, rate: int = 44100) -> None:
    """A mono 32-bit float WAV, with a "clm " chunk saying its cycle length when it's a table."""
    data = struct.pack(f"<{len(samples)}f", *samples)
    fmt = struct.pack("<HHIIHH", 3, 1, rate, rate * 4, 4, 32)
    body = b"WAVE" + b"fmt " + struct.pack("<I", len(fmt)) + fmt
    if flen:
        clm = f"<!>{flen} 00000000 wavetable (Pocketry)".encode()
        body += b"clm " + struct.pack("<I", len(clm)) + clm + (b"\0" if len(clm) % 2 else b"")
    body += b"data" + struct.pack("<I", len(data)) + data
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(b"RIFF" + struct.pack("<I", len(body)) + body)


def safe(name: str) -> str:
    return re.sub(r"[^\w\- .()]+", "_", name).strip() or "preset"


def sfz_regions(text: str) -> list:
    """The <region>s of an SFZ, each with its <group>'s opcodes under its own."""
    out, group, cur, where = [], {}, None, None
    for tok in re.findall(r"<\w+>|[\w]+=(?:[^=<]+?)(?=\s+\w+=|\s*<|\s*$)", re.sub(r"(?:^|(?<=\s))//[^\n]*", "", text)):
        if tok.startswith("<"):
            if cur is not None:
                out.append(cur)
            where = tok
            cur = dict(group) if tok == "<region>" else None
            if tok == "<group>":
                group = {}
            continue
        k, _eq, v = tok.partition("=")
        v = v.strip()
        if where == "<group>":
            group[k] = v
        elif cur is not None:
            cur[k] = v
    if cur is not None:
        out.append(cur)
    return out


NOTE_NAMES = {"c": 0, "d": 2, "e": 4, "f": 5, "g": 7, "a": 9, "b": 11}


def sfz_note(v: str) -> int:
    v = v.strip().lower()
    if v.lstrip("-").isdigit():
        return int(v)
    m = re.fullmatch(r"([a-g])(#|b)?(-?\d)", v)
    if not m:
        return 60
    return 12 * (int(m.group(3)) + 1) + NOTE_NAMES[m.group(1)] + (1 if m.group(2) == "#" else -1 if m.group(2) == "b" else 0)
