# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""Freezing: a track's sound made beforehand, so playing it costs next to nothing.

Every different thing its steps ask for (these notes, this loud, this long,
with these slides and controls of its own) is played once on an engine off to
the side and kept as audio. The sequencer then plays that in the step's
place. The patterns stay as they are: a step that's changed, or a tempo it
wasn't made at, is simply played live again until it's frozen anew. What
the mixer does (level, echo, room, making way for the kick) stays live too.
"""
from __future__ import annotations

import array
import ctypes
import hashlib
import json

import models
import tables

from pocketry.audio.host.native import Engine
from pocketry.audio.host.params import ParamStore
from pocketry.audio.host.samples import Sample
from pocketry.audio.sequencing.clock import Transport
from pocketry.audio.sequencing.sequencer import Sequencer, Step
from pocketry.prismo import Zone, load_zones

RATE, MOST, TAIL = 48000, 128, 6.0
ROOM = 80.0                        # seconds of stereo a track may keep: about 30 MB
QUIET = 2e-4
LATER = ("every", "fill", "nofill")     # whether a step plays, not how it sounds


def ask(step: Step, slot: str, bpm: float, rate: float) -> str:
    """What a step asks of a track's sound, as a key: the same for steps that sound the same."""
    comps = sorted((k, round(v, 3)) for k, v in step.comps.items() if k not in LATER)
    locks = sorted((k, round(v, 5)) for k, v in step.locks.items() if k.partition(".")[0] == slot)
    return json.dumps([sorted(step.notes), round(step.velocity, 3), round(step.gate, 3), comps, locks, round(bpm, 2), rate])


def wanted(voice, bpm: float) -> dict:
    """{key: step} for every pattern a track has something in."""
    t, out = voice.lanes[0], {}
    for p in range(t.patterns):
        for st in t.pattern_steps(p)[:t.pattern_length(p)]:
            if st.on and st.notes:
                out.setdefault(ask(st, voice.slot, bpm, t.rate), st)
    return out


def name_of(voice, keys, values: dict) -> str:
    said = [sorted(keys), sorted(values.items()), voice.source]
    if voice.tables != tables.NONE:
        said.append(voice.tables)
    return hashlib.sha1(json.dumps(said, default=str).encode()).hexdigest()[:20]


def play(voice, values: dict, zones, steps: dict, bpm: float, rate: float, said=None, stop=None, plug=None, given=(), own=tables.NONE) -> list:
    """[(key, stereo floats)]: each step, played alone from silence to silence.
    `plug(engine, slot)` puts an Akai plugin there, for a track that has one. `given`: a drone's recordings.
    `own`: a synth sound's wavetables."""
    e = Engine(RATE, 512)
    out = []
    try:
        module = voice.model or ("sampled" if voice.source else "prism")
        if plug:
            module = "mpc"
            e.load_plugin("pk_mpc")
        elif voice.model:
            e.load_plugin("pk_prismo_instruments")
        elif voice.source:
            e.load_plugin("pk_sampled")
        else:
            e.load_plugin("pk_prism")
        slot = e.add(module, voice.slot)
        if zones is not None:
            load_zones(e, voice.slot, zones)
        for n, sound, note in given:
            models.give(e, voice.slot, n, sound, note)
        tables.give(e, slot.index, tables.NONE, own)
        params = ParamStore(e)
        params.register_slot(slot)
        for pid, v in values.items():
            params.set(f"{voice.slot}.{pid}", v)
        if plug:
            plug(e, voice.slot)
        e.set_polyphony(slot.index, 0 if voice.model in models.RINGS else 6)
        buf = (ctypes.c_float * 1024)()
        budget = ROOM * RATE
        for n, (key, st) in enumerate(steps.items()):
            if stop and stop():
                return []
            e.reset()
            for _ in range(4):
                e.render_f32(buf, 512)
            seq = Sequencer(e, params, Transport(e, bpm))
            t = seq.add_track("x", voice.slot)
            alone = Step.from_dict(st.to_dict())
            alone.chance, alone.offset = 1.0, 0.0
            for k in LATER:
                alone.comps.pop(k, None)
            t._patterns[0][0], t.rate = alone, rate
            seq.play()
            first = seq.transport.frame_at(0.0)
            seq.advance(first + 1)
            seq.end_notes()
            held = int(rate * 60 / bpm * max(1.0, st.gate) * RATE)
            most = min(held + TAIL * RATE, budget / (len(steps) - n))
            got, quiet = array.array("f"), 0
            skip = first - e.frames
            while len(got) / 2 < most + skip:
                e.render_f32(buf, 512)
                got.extend(buf)
                loud = max(max(buf), -min(buf))
                quiet = 0 if loud > QUIET else quiet + 512
                if len(got) / 2 > held + skip and quiet > 9600:
                    break
            seq.stop()
            got = got[2 * max(0, skip):]
            fade = min(2400, len(got) // 2)
            for i in range(fade):                  # cut short or not, it ends in silence
                k = i / fade
                got[-2 * i - 1] *= k
                got[-2 * i - 2] *= k
            budget -= len(got) / 2
            out.append((key, got))
            if said:
                said(n + 1, len(steps))
    finally:
        e.close()
    return out


def save(folder, name: str, clips: list) -> None:
    folder.mkdir(parents=True, exist_ok=True)
    tmp = folder / f"{name}.tmp"
    with open(tmp, "wb") as f:
        head = json.dumps([[k, len(a)] for k, a in clips]).encode()
        f.write(len(head).to_bytes(4, "little") + head)
        for _k, a in clips:
            a.tofile(f)
    tmp.replace(folder / f"{name}.frozen")
    for old in sorted(folder.glob("*.frozen"), key=lambda p: -p.stat().st_mtime)[24:]:
        old.unlink()


def read(folder, name: str) -> list | None:
    try:
        with open(folder / f"{name}.frozen", "rb") as f:
            head = json.loads(f.read(int.from_bytes(f.read(4), "little")))
            out = []
            for k, n in head:
                a = array.array("f")
                a.fromfile(f, n)
                out.append((k, a))
            return out
    except (OSError, ValueError, EOFError):
        return None


def give(engine, slot: str, clips: list, alone: bool) -> dict:
    """Put clips on a "sampled" slot, a key each. {key: its note}. `alone`: each cuts the last, as one voice does."""
    zones, notes = [], {}
    for i, (key, a) in enumerate(clips):
        s = Sample((ctypes.c_float * len(a)).from_buffer(a), len(a) // 2, RATE, "", 2)
        zones.append(Zone(s, 60, i, i, follow=0.0, one_shot=True, choke=1 if alone else 0))
        notes[key] = i
    load_zones(engine, slot, zones)
    return notes
