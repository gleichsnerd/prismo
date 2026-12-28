# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""The mixer's effects: Prismo's own delay, hall, glue and limiter, as the DAW plays them.

What the dials stand for is here, and so is the way across to a set's devices and back: the same
effect with the same knobs, so a song sounds the same in both.
"""
import math

DELAY, HALL, GLUE, LIMITER = "delay", "hall", "comp", "limiter"      # a set's names for them
SLOTS = {DELAY: "echo", HALL: "room", GLUE: "glue", LIMITER: "ceiling"}
KNOBS = 8                                                            # an effect's, in a set, used or not
LONGEST, LOUDEST = .9, 9.0                                           # the echo's tail and the glue's makeup, at the top

START = {"echo.mix": 1, "echo.sync": 8, "echo.mode": 1, "echo.tone": 2600, "echo.lo_cut": 20, "echo.hi_cut": 20000,
         "room.mix": 1, "room.damp": .3, "room.predelay": 24, "room.width": 1, "room.low_damp": 60, "room.bloom": 0,
         "room.lo_cut": 20, "room.hi_cut": 4500,
         "glue.mix": 1, "glue.threshold": -12, "glue.ratio": 2, "glue.attack": 22, "glue.release": 160, "glue.makeup": 1.2,
         "glue.knee": 6, "glue.lo_cut": 20, "glue.hi_cut": 20000,
         "ceiling.gain": 0, "ceiling.ceiling": -.8, "ceiling.release": 100,
         "echo_bus.level": -6.5, "room_bus.level": -18}


def tail(x: float) -> dict:
    """The echo's tail, 0..1: how much each echo keeps of the last. (FEEDBACK is what's left after a
    whole trip, left and right.)"""
    return {"echo.feedback": (x * LONGEST) ** 2 / 1.1}


def tail_of(params) -> float:
    return min(1.0, math.sqrt(params["echo.feedback"].value * 1.1) / LONGEST)


def room(x: float) -> dict:
    """The room, 0..1: from a second of it to seven."""
    return {"room.size": x, "room.decay": 1 + 6.2 * x * x}


def glue(x: float) -> dict:
    """Louder is also squeezed harder."""
    return {"glue.makeup": x * LOUDEST, "glue.threshold": -10 - x * 14}


def unglued(params) -> None:
    """As if it weren't there, for a song that has none. Turning its dial up brings it back."""
    params.set("glue.makeup", 0)
    params.set("glue.threshold", 0)


def fresh(params) -> None:
    for pid, x in {**START, **tail(.5), **room(.72)}.items():
        params.set(pid, x)


def from_before(params) -> None:
    """A song from when these were Pocketry's effects: its echo, room and glue as it had them."""
    kept = {pid: params[pid].value for pid in ("echo.sync", "echo.tone", "glue.threshold", "glue.ratio", "glue.attack",
                                               "glue.release", "glue.makeup", "ceiling.ceiling")}
    was_tail, size = params["echo.feedback"].value, params["room.size"].value
    # Prismo's come back louder: these are as loud as they were, measured on the song it starts with
    levels = {"echo_bus.level": params["echo_bus.level"].value - 1.5, "room_bus.level": params["room_bus.level"].value - 14}
    for pid, x in {**START, **kept, **tail(min(1.0, was_tail / LONGEST)), **room(size), **levels}.items():
        params.set(pid, x)


# ---- a set's devices ------------------------------------------------------------------------------------
def _ends(spec) -> tuple:
    """What a knob of the engine's stands for at 0 and at 1. (A threshold goes down as it's turned up.)"""
    return (spec.max, spec.min) if spec.id == "threshold" else (spec.min, spec.max)


def _knob(spec, value: float) -> float:
    lo, hi = _ends(spec)
    return math.log(value / lo) / math.log(hi / lo) if spec.log else (value - lo) / (hi - lo)


def _value(spec, knob: float) -> float:
    lo, hi = _ends(spec)
    knob = min(1.0, max(0.0, knob))
    return lo * (hi / lo) ** knob if spec.log else lo + (hi - lo) * knob


def device(desk, kind: str) -> list:
    """One of them as a set's device has it: a limiter's own numbers, or MIX, the knobs and the cuts."""
    slot = SLOTS[kind]
    specs = desk.audio.engine.slot(slot).module.params
    value = lambda what: desk.params[f"{slot}.{what}"].value                          # noqa: E731
    if kind == LIMITER:
        return [value(p.id) for p in specs]
    knobs = [_knob(p, value(p.id)) for p in specs if p.id not in ("mix", "lo_cut", "hi_cut")]
    return [round(x, 6) for x in [value("mix"), *knobs, *[.5] * (KNOBS - len(knobs)), value("lo_cut"), value("hi_cut")]]


def take(desk, kind: str, params: list) -> None:
    """Set one of them from a set's device."""
    slot = SLOTS[kind]
    specs = desk.audio.engine.slot(slot).module.params
    if kind == LIMITER:
        got = {p.id: x for p, x in zip(specs, params)}
    else:
        knobs = [p for p in specs if p.id not in ("mix", "lo_cut", "hi_cut")]
        got = {"mix": params[0] if params else 1.0, **{p.id: _value(p, x) for p, x in zip(knobs, params[1:])},
               **dict(zip(("lo_cut", "hi_cut"), params[1 + KNOBS:]))}
    for what, x in got.items():
        desk.params.set(f"{slot}.{what}", float(x))
