# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""Prismo Instruments in a song: the harps, horns, organs, drones and animals of instruments/.

A track's source is then {"kind": "model", "model": "harp", "sound": "Elven court" or None}, and its
sound that instrument's own controls. What they're called and what sounds they have is models.json,
which tools/make_library.py brings from the DAW, so a song has the same ones in both.
"""
from __future__ import annotations

import json
import random
from pathlib import Path

from studio import Dial, norm, percent

GOT = json.loads((Path(__file__).resolve().parent / "models.json").read_text())
MODELS = GOT["models"]
LEVELS = GOT["levels"]                       # how much the DAW turns each of its own sounds up or down, in dB
PAGE = "Controls"
PLAIN = "Plain"                              # what one with no sounds of its own is listed as
KITS = ("field", "forge")                    # these have a drum or a tool on each of the low keys
RINGS = ("harp", "string", "struck")         # and these ring on under what's played next: they're light, so they may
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


def pages(model: str) -> list:
    """Its controls in fours, the ones that are its own first."""
    ids = [pid for pid, _name in MODELS[model]["controls"]]
    return [ids[i:i + 4] for i in range(0, len(ids), 4)]


def name_of(model: str, spec) -> str:
    return dict(MODELS[model]["controls"]).get(spec.id) or spec.label.replace(" LEVEL", "").capitalize()


def most(spec) -> float:
    """As far as it goes. (The drone can play recordings, which there's no way to give it here.)"""
    named = [c for c in spec.choices if not c.startswith("SAMPLE ")]
    return spec.min + len(named) - 1 if named else spec.max


def said(spec, x: float) -> str:
    if spec.choices:
        return spec.choices[min(len(spec.choices) - 1, max(0, round(x - spec.min)))].capitalize()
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
