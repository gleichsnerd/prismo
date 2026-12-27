#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""Measure how close converted Prism presets come to the Serum 2 presets they came from.

    python tools/serum_compare.py --serum ~/code/serum-ref/out --prism /tmp/serum_v7 [--report out.md]

`--serum` holds reference renders (`<name>.wav`, from tools/reaper/serum_reference.lua: the notes `notes_for`
plays, at 48 kHz). `--prism` holds the converted presets (`<name>.json` with their tables,
samples and impulses beside them); each is played through Prism with the same notes. Every pair
is measured the same way and the presets are listed worst first, each with what's off:

  level     overall loudness (dB, Prism minus Serum; the converter evens levels out, so it's a
            note, not counted in the score)
  bright    spectral centroid, in octaves (+: Prism brighter)
  bands     third-octave spectrum, levels evened, mean difference in dB
  envelope  loudness over time, levels evened, mean difference in dB
  attack    rise time, averaged over the levels 0.25-12 dB under the first half second's top, ms (+: Prism slower)
  decay     time for the tail to fall 20 dB after the notes end, ms (+: Prism longer)
  noise     spectral flatness 200 Hz-8 kHz, floored 60 dB under the loudest bin, as a ratio in
            dB (+: Prism noisier)
  notes     how alike the twelve pitch classes are (1: the same notes)
  width     side against mid, dB (+: Prism wider)

Needs numpy (`pip install numpy`). Renders and reports stay on your devices.
"""
from __future__ import annotations

import argparse
import json
import re
import struct
import sys
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "python"))
from prismo_engine import Synth  # noqa: E402

SR = 48000
FRAME = 960   # 20 ms


def notes_for(name: str):
    """The notes every render plays: a chord at velocity 0.8 (two chords for keys and plucks;
    one note for leads), as (seconds, note, on) and the length. serum-ref/render.py plays these too."""
    if "tail" in name:   # a short note left 5 s to ring out (effect tails)
        return [(0.0, 64, True), (0.6, 64, False)], 6.0, 0.6
    pluck = "pluck" in name or "key" in name
    chord = [64] if "lead" in name else [57, 60, 64, 67]
    plan = [(0.0, chord), (1.5, [55, 59, 62, 65])] if pluck else [(0.0, chord)]
    held = 1.2 if pluck else 2.6
    ev = []
    for at, ns in plan:
        for n in ns:
            ev += [(at, n, True), (at + held, n, False)]
    return sorted(ev, key=lambda e: (e[0], not e[2])), 3.6, max(at for at, _ in plan) + held


# -- audio in -------------------------------------------------------------------------------
def read_wav(path: Path) -> np.ndarray:
    """A WAV (16/24/32-bit PCM or 32/64-bit float) as (channels, frames) float, at its own rate (checked)."""
    b = Path(path).read_bytes()
    if b[:4] != b"RIFF" or b[8:12] != b"WAVE":
        raise ValueError(f"{path}: not a WAV")
    i, fmt, data = 12, None, None
    while i + 8 <= len(b):
        cid, size = b[i:i + 4], struct.unpack("<I", b[i + 4:i + 8])[0]
        body = b[i + 8:i + 8 + size]
        if cid == b"fmt ":
            fmt = struct.unpack("<HHIIHH", body[:16])
            if fmt[0] == 0xFFFE and len(body) >= 26:   # extensible: the real format in its GUID
                fmt = (struct.unpack("<H", body[24:26])[0],) + fmt[1:]
        elif cid == b"data":
            data = body
        i += 8 + size + (size & 1)
    if fmt is None or data is None:
        raise ValueError(f"{path}: no fmt or data")
    tag, ch, rate, _br, _al, bits = fmt
    if rate != SR:
        raise ValueError(f"{path}: {rate} Hz, expected {SR}")
    if tag == 3:
        x = np.frombuffer(data, "<f4" if bits == 32 else "<f8").astype(np.float64)
    elif bits == 16:
        x = np.frombuffer(data, "<i2") / 32768.0
    elif bits == 24:
        a = np.frombuffer(data, np.uint8).reshape(-1, 3).astype(np.int32)
        x = ((a[:, 0] | a[:, 1] << 8 | a[:, 2] << 16) << 8 >> 8) / 8388608.0
    elif bits == 32:
        x = np.frombuffer(data, "<i4") / 2147483648.0
    else:
        raise ValueError(f"{path}: {bits}-bit")
    return x[: len(x) // ch * ch].reshape(-1, ch).T


def render_prism(json_path: Path, dry: bool = False, core: bool = False) -> np.ndarray:
    """A converted preset played through Prism with `notes_for` its name: (2, frames).
    `dry`: with every effect off, for references rendered without their effects; `core`: only the
    oscillators and the amp envelope, as a headless Serum demo plays (no filters, routes or effects)."""
    doc = json.loads(Path(json_path).read_text())
    ev, total, _ = notes_for(Path(json_path).stem)
    for k in doc["values"]:
        if (dry or core) and (re.fullmatch(r"fx\d+_type", k) or re.fullmatch(r"bus\d_send", k)):
            doc["values"][k] = 0.0
        if core and re.fullmatch(r"mod\d+_amount", k):
            doc["values"][k] = 0.0
        if core and re.fullmatch(r"(a|b|c|sub|noise)_route", k):
            doc["values"][k] = 3.0                              # DIRECT: past the filters
    block, out, i = 256, [], 0
    with Synth(SR) as synth:
        synth.load_patch(doc, Path(json_path).parent)
        for t in range(0, int(total * SR), block):
            while i < len(ev) and ev[i][0] * SR <= t:
                _, n, on = ev[i]
                synth.note_on(n, 0.8) if on else synth.note_off(n)
                i += 1
            out.append(synth.render_numpy(block))
    return np.concatenate(out).astype(np.float64).T[:, : int(total * SR)]


# -- measuring ------------------------------------------------------------------------------
def _db(x, floor=1e-9):
    return 10 * np.log10(np.maximum(x, floor))


def features(x: np.ndarray, name: str = "") -> dict:
    """What `compare` compares, from one (channels, frames) render."""
    if x.ndim == 1:
        x = x[None, :]
    # heard as two ears, not summed to mono: copies of a voice panned apart don't cancel
    mono = x.mean(axis=0)
    _, total, notes_end = notes_for(name)
    n = len(mono) // FRAME
    env = _db((x[:, : n * FRAME].reshape(x.shape[0], n, FRAME) ** 2).mean(axis=(0, 2)))   # dB per 20 ms
    top = env.max() if n else -90.0
    first = env[: min(n, 25)]                                                     # the first half second
    # the rise, averaged over every level from 12 dB under the top to just under it, so a
    # transient within a hair of a later swell doesn't flip the answer between the two
    if len(first):
        mx = first.max()
        attack = float(np.mean([np.argmax(first >= mx - d) for d in np.linspace(0.25, 12, 24)])) * FRAME / SR * 1000
    else:
        attack = 0.0
    off = int(notes_end * SR / FRAME)
    tail = env[off:] if off < n else env[-1:]
    ref = env[max(0, off - 3):off].mean() if off > 0 else top
    below = np.nonzero(tail <= ref - 20)[0]
    decay = float(below[0] if len(below) else len(tail)) * FRAME / SR * 1000
    # the spectrum, from where the notes sound
    seg = x[:, : int(min(notes_end, total) * SR)]
    w = np.hanning(seg.shape[1])
    spec = (np.abs(np.fft.rfft(seg * w, axis=1)) ** 2).mean(axis=0) + 1e-20
    f = np.fft.rfftfreq(seg.shape[1], 1 / SR)
    band = (f > 40) & (f < 18000)
    centroid = float((f[band] * spec[band]).sum() / spec[band].sum())
    edges = 20 * 2 ** (np.arange(0, 30) / 3)                                      # third octaves from 20 Hz
    bands = np.array([spec[(f >= a) & (f < b)].sum() for a, b in zip(edges[:-1], edges[1:])])
    bands_db = _db(bands / bands.sum())
    mid = (f > 200) & (f < 8000)
    # flatness heard, not measured to the last bit: bins more than 60 dB under the loudest count
    # as 60 dB under it, so two clean tones whose floors differ at -100 dB read as alike
    heard = np.maximum(spec[mid], spec[mid].max() * 1e-6)
    flat = float(np.exp(np.log(heard).mean()) / heard.mean())
    pc = np.zeros(12)
    sel = (f > 60) & (f < 5000)
    midi = np.round(69 + 12 * np.log2(f[sel] / 440.0)).astype(int) % 12
    np.add.at(pc, midi, spec[sel])
    pc = pc / (np.linalg.norm(pc) or 1.0)
    if x.shape[0] > 1:
        m, s = (x[0] + x[1]) / 2, (x[0] - x[1]) / 2
        width = float(max(_db((s ** 2).mean(), 1e-20) - _db((m ** 2).mean(), 1e-20), -40.0))   # mono: -40
    else:
        width = -40.0
    return {"level": float(_db((x ** 2).mean())), "env": env, "attack": attack, "decay": decay,
            "centroid": centroid, "bands": bands_db, "flat": flat, "pc": pc, "width": width}


def punch(x: np.ndarray) -> float:
    """How far a render's first 120 ms stand over the body after them (300-900 ms), dB: the bang a
    note starts with, which the envelope's mean over the whole note hardly shows."""
    x = x[None, :] if x.ndim == 1 else x
    top = np.abs(x).max(axis=0)
    if not len(top) or top.max() <= 0:
        return 0.0
    on = int(np.argmax(top > 0.02 * top.max()))
    body = x[:, on + int(0.3 * SR):on + int(0.9 * SR)]
    if body.shape[1] < FRAME:
        return 0.0
    return float(_db(top[on:on + int(0.12 * SR)].max() ** 2) - _db((body ** 2).mean()))


def spectrogram(x: np.ndarray, step: float = 0.1) -> np.ndarray:
    """Octave bands (31 Hz up, nine of them) every `step` seconds, dB, as (slices, bands)."""
    x = x[None, :] if x.ndim == 1 else x
    n = int(step * SR)
    edges = [31.25 * 2 ** k for k in range(10)]
    f = np.fft.rfftfreq(n, 1 / SR)
    rows = []
    for i in range(0, x.shape[1] - n + 1, n):
        p = (np.abs(np.fft.rfft(x[:, i:i + n] * np.hanning(n), axis=1)) ** 2).mean(axis=0)
        rows.append([_db(p[(f >= lo) & (f < hi)].sum() / n, 1e-20) for lo, hi in zip(edges, edges[1:])])
    return np.array(rows) if rows else np.zeros((0, 9))


def compare(serum: np.ndarray, prism: np.ndarray, name: str = "") -> dict:
    """How Prism's render differs from Serum's (Prism minus Serum), and one score (0: alike)."""
    a, b = features(serum, name), features(prism, name)
    n = min(len(a["env"]), len(b["env"]))
    ea, eb = a["env"][:n] - a["env"].max(), b["env"][:n] - b["env"].max()     # levels evened
    heard = (ea > -50) | (eb > -50)
    envelope = float(np.abs(np.maximum(ea, -60) - np.maximum(eb, -60))[heard].mean()) if heard.any() else 0.0
    live = (a["bands"] > -50) | (b["bands"] > -50)
    bands = float(np.abs(np.maximum(a["bands"], -60) - np.maximum(b["bands"], -60))[live].mean())
    d = {"level": b["level"] - a["level"],
         "bright": float(np.log2(b["centroid"] / a["centroid"])) if a["centroid"] > 0 else 0.0,
         "bands": bands, "envelope": envelope,
         "attack": b["attack"] - a["attack"], "decay": b["decay"] - a["decay"],
         "noise": float(10 * np.log10(b["flat"] / a["flat"])), "notes": float(a["pc"] @ b["pc"]),
         "width": b["width"] - a["width"]}
    # two the score doesn't weigh (kept as it was, so rounds compare): the bang at the start, and the
    # spectrum slice by slice (levels evened), which shows what a whole-note mean hides (a part an
    # octave out, a sweep going the other way)
    d["onset"] = punch(prism) - punch(serum)
    sa, sb = spectrogram(serum), spectrogram(prism)
    k = min(len(sa), len(sb))
    if k:
        sa, sb = sa[:k] - sa[:k].max(), sb[:k] - sb[:k].max()
        on = (sa > -50) | (sb > -50)
        d["motion"] = float(np.abs(np.maximum(sa, -60) - np.maximum(sb, -60))[on].mean()) if on.any() else 0.0
    else:
        d["motion"] = 0.0
    d["score"] = float(2 * abs(d["bright"]) + bands / 3 + envelope / 3 + abs(d["attack"]) / 100 +
                  abs(d["decay"]) / 500 + abs(d["noise"]) / 6 + 5 * (1 - d["notes"]) + abs(d["width"]) / 6)
    return d


def hints(d: dict) -> list:
    """What to listen for, in words, from a `compare` result."""
    out = []
    if abs(d["bright"]) > 0.25:
        out.append(f"{'brighter' if d['bright'] > 0 else 'darker'} by {abs(d['bright']):.1f} oct")
    if abs(d["noise"]) > 6:
        out.append(f"{'noisier' if d['noise'] > 0 else 'cleaner'} by {abs(d['noise']):.0f} dB")
    if abs(d["attack"]) > 30:
        out.append(f"attack {'slower' if d['attack'] > 0 else 'faster'} by {abs(d['attack']):.0f} ms")
    if abs(d["decay"]) > 200:
        out.append(f"tail {'longer' if d['decay'] > 0 else 'shorter'} by {abs(d['decay']) / 1000:.1f} s")
    if abs(d.get("onset", 0.0)) > 4:
        out.append(f"starts {'harder' if d['onset'] > 0 else 'softer'} by {abs(d['onset']):.0f} dB")
    if d["notes"] < 0.85:
        out.append(f"different notes ({d['notes']:.2f})")
    if abs(d["width"]) > 4:
        out.append(f"{'wider' if d['width'] > 0 else 'narrower'} by {abs(d['width']):.0f} dB")
    if d["envelope"] > 6:
        out.append("loudness moves differently over time")
    return out


def report(rows: list) -> str:
    """rows: (name, compare result). Markdown, worst first."""
    lines = ["| preset | score | level dB | bright oct | bands dB | env dB | attack ms | decay ms | noise dB | notes | width dB | listen for |",
             "|---|---|---|---|---|---|---|---|---|---|---|---|"]
    for name, d in sorted(rows, key=lambda r: -r[1]["score"]):
        lines.append(f"| {name} | {d['score']:.1f} | {d['level']:+.1f} | {d['bright']:+.2f} | {d['bands']:.1f} | "
                     f"{d['envelope']:.1f} | {d['attack']:+.0f} | {d['decay']:+.0f} | {d['noise']:+.1f} | "
                     f"{d['notes']:.2f} | {d['width']:+.1f} | {', '.join(hints(d)) or '-'} |")
    return "\n".join(lines)


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--serum", type=Path, required=True, help="folder of Serum renders (<name>.wav)")
    ap.add_argument("--prism", type=Path, required=True, help="folder of converted presets (<name>.json)")
    ap.add_argument("--report", type=Path, help="write the table here as well")
    ap.add_argument("--dry", action="store_true",
                    help="play Prism with its effects off (for references rendered without theirs)")
    ap.add_argument("--core", action="store_true",
                    help="only oscillators and amp envelope: for references from a headless Serum demo, which skips filters, routes and effects")
    ap.add_argument("--save-prism", type=Path, help="keep Prism's renders here, as <name>.json data")
    a = ap.parse_args(argv)
    rows = []
    for jp in sorted(a.prism.glob("*.json")):
        ref = a.serum / f"{jp.stem}.wav"
        if not ref.is_file():
            print(f"{jp.stem}: no Serum render", file=sys.stderr)
            continue
        x = render_prism(jp, a.dry, a.core)
        rows.append((jp.stem, compare(read_wav(ref), x, jp.stem)))
    text = report(rows)
    print(text)
    if a.report:
        a.report.write_text(text + "\n")
    return rows


if __name__ == "__main__":
    main()
