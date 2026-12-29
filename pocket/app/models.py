# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""Prismo Instruments in a song: the harps, horns, organs, drones and animals of instruments/.

A track's source is then {"kind": "model", "model": "harp", "sound": "Elven court" or None}, and its
sound that instrument's own controls. What they're called and what sounds they have is models.json,
which tools/make_library.py brings from the DAW, so a song has the same ones in both.

A drone can be given recordings, for any of its layers to play: its source then has
"samples": [{"n": 1 to 4, "path": FILE, "note": 60.0}].
"""
from __future__ import annotations

import ctypes
import json
import random
from pathlib import Path

from studio import Dial, norm, percent

GOT = json.loads((Path(__file__).resolve().parent / "models.json").read_text())
MODELS = GOT["models"]
LEVELS = GOT["levels"]                       # how much the DAW turns each of its own sounds up or down, in dB
GIVE = 7300.0                                # what a drone's recording starts with, on its way in (Pocketry's)
PAGE = "Controls"
PLAIN = "Plain"                              # what one with no sounds of its own is listed as
KITS = ("field", "forge")                    # these have a drum or a tool on each of the low keys
RINGS = ("harp", "string", "struck")         # and these ring on under what's played next: they're light, so they may
TAKES = {"drone": 4}                         # how many recordings of yours one can be given
LAYERS = 4                                   # a drone's
RECORDING = 7                                # what a layer's set to for its first recording; the next is one more
OPENS = ("tone", "brightness", "chanter", "filter_cutoff", "hardness", "tension", "blat", "blare", "bite")


def slot(model: str, i: int) -> str:
    return f"n{model}{i}"


def sounds() -> list:
    """[(group, name, {"source": ...})], as Desk.all_sounds has them."""
    return [(m["group"], name or f"{PLAIN} {mid}", {"source": {"kind": "model", "model": mid, "sound": name}})
            for mid, m in MODELS.items() for name in (m["sounds"] or [None])]


def base(source: dict) -> dict:
    """A sound's settings. With none chosen it's as loud as the DAW has it."""
    m = MODELS[source["model"]]
    return dict(m["sounds"].get(source.get("sound")) or {"level": m["level"]})


def known(source) -> bool:
    return isinstance(source, dict) and source.get("kind") == "model" and source.get("model") in MODELS


def given(source) -> list:
    """The recordings it's been given that make sense, in order."""
    if not known(source):
        return []
    out = {}
    for g in source.get("samples") or []:
        try:
            n, note = int(g["n"]), float(g.get("note", 60))
            if 1 <= n <= TAKES.get(source["model"], 0) and 0 <= note <= 127:
                out[n] = {"n": n, "path": str(g["path"]), "note": note}
        except (AttributeError, KeyError, TypeError, ValueError):
            continue
    return [out[n] for n in sorted(out)]


def with_given(source: dict, samples: list) -> dict:
    out = {k: x for k, x in source.items() if k != "samples"}
    return {**out, "samples": sorted(samples, key=lambda g: g["n"])} if samples else out


def plays(values: dict, specs: dict, layer: int) -> int:
    """The recording one of a drone's layers (from 1) plays, from 1; 0 if it's something else."""
    pid = f"s{layer}_type"
    return max(0, round(values.get(pid, specs[pid].default)) - RECORDING + 1)


def layer_for(values: dict, specs: dict, n: int) -> int | None:
    """The layer to play a new recording: one that's waiting for it, or the first that's silent."""
    at = lambda pid: values.get(pid, specs[pid].default)                 # noqa: E731
    waiting = next((k for k in range(1, LAYERS + 1) if plays(values, specs, k) == n), None)
    return waiting or next((k for k in range(1, LAYERS + 1) if round(at(f"s{k}_type")) == 0 or at(f"s{k}_level") < .001), None)


def give(engine, slot: str, n: int, sample, note: float) -> None:
    """Put a recording in an instrument, or (None) take it out and give back its memory."""
    head = (ctypes.c_float * 4)(GIVE, n - 1, round(note), 0)
    frames = sample.frames if sample else 64
    buf = (ctypes.c_float * (4 + frames))()
    # It wants a whole note: what's left over is made up in how fast it's read.
    head[3] = (sample.sample_rate if sample else 48000) * 2 ** ((round(note) - note) / 12)
    ctypes.memmove(buf, head, 16)
    if sample:
        ctypes.memmove(ctypes.addressof(buf) + 16, sample.data, 4 * frames)
    engine.load_sample(engine.slot(slot).index, buf, 4 + frames, head[3])


def pages(model: str) -> list:
    """Its controls in fours, the ones that are its own first."""
    ids = [pid for pid, _name in MODELS[model]["controls"]]
    return [ids[i:i + 4] for i in range(0, len(ids), 4)]


def name_of(model: str, spec) -> str:
    return dict(MODELS[model]["controls"]).get(spec.id) or spec.label.replace(" LEVEL", "").capitalize()


def most(spec) -> float:
    """As far as it goes."""
    return spec.min + len(spec.choices) - 1 if spec.choices else spec.max


def said(spec, x: float) -> str:
    if spec.choices:
        return spec.choices[min(len(spec.choices) - 1, max(0, round(x - spec.min)))].replace("SAMPLE", "RECORDING").capitalize()
    if spec.unit == "note":
        return f"{('C', 'C#', 'D', 'D#', 'E', 'F', 'F#', 'G', 'G#', 'A', 'A#', 'B')[round(x) % 12]}{round(x) // 12 - 1}"
    if spec.stepped:
        return ("Off" if x < .5 else "On") if (spec.min, spec.max) == (0, 1) else f"{x:+.0f}" if spec.min < 0 else f"{x:.0f}"
    if spec.unit == "ms":
        return f"{x:.0f} ms" if x < 1000 else f"{x / 1000:.1f} s"
    if spec.unit == "Hz":
        return f"{x / 1000:.1f} kHz" if x > 999 else f"{x:.0f} Hz"
    if not spec.unit and (spec.min, spec.max) == (0, 1):
        return percent(x)
    return f"{x:.3g} {spec.unit}".strip()


def dials(specs: dict, model: str, values: dict, page: int) -> list:
    out = []
    for pid in pages(model)[page]:
        s = specs[pid]
        x = values.get(pid, s.default)
        at = (x - s.min) / max(1e-9, most(s) - s.min) if s.choices else norm(s, x)
        out.append(Dial(name_of(model, s), min(1.0, max(0.0, at)), said(s, x), s.min < 0))
    return out + [Dial("", 0.0, "")] * (4 - len(out))


def value_at(spec, at: float) -> float:
    """A dial's place as the control's own number."""
    top = most(spec)
    x = spec.min * (top / spec.min) ** at if spec.log and spec.min > 0 else spec.min + at * (top - spec.min)
    return float(round(x)) if spec.stepped or spec.choices or spec.unit == "note" else x


def turn(specs: dict, model: str, values: dict, page: int, i: int, at: float) -> dict:
    four = pages(model)[page]
    return {**values, four[i]: value_at(specs[four[i]], at)} if i < len(four) else values


def opener(specs: dict, model: str) -> str:
    """The control that makes it brighter, or else the first that slides."""
    own = [pid for pid, _name in MODELS[model]["controls"]]
    slides = [pid for pid in own if not specs[pid].stepped and not specs[pid].choices]
    return next((pid for pid in OPENS if pid in slides), slides[0])


def first_two(specs: dict, model: str) -> list:
    """The two controls a step can most use its own of."""
    lead = opener(specs, model)
    own = [pid for pid, _name in MODELS[model]["controls"] if pid != lead and pid not in ("env_attack", "env_release", "level") and specs[pid].unit != "note"]
    return [lead, *own[:1]]


def cousin(specs: dict, model: str, values: dict, dice: random.Random) -> dict:
    """What's its own moved a little; what it's made of, and how loud it is, left alone."""
    out = dict(values)
    for pid, _name in MODELS[model]["controls"][:-1]:
        s = specs[pid]
        if s.stepped or s.choices or s.unit == "note" or pid.endswith("_level"):
            continue
        x = values.get(pid, s.default)
        out[pid] = value_at(s, min(1.0, max(0.0, norm(s, x) + dice.gauss(0, .12))))
    return out
