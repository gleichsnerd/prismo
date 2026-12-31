# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""The band: seven tracks (Prismo Kit and six that play a Prism sound or a recording) with sixteen
patterns each, and the names and numbers the rest of the app knows them by.

Drums are sixteen lanes, a pad each, so every hit has its own loudness,
chance and repeats; a lane is one of Pocketry's sequencer tracks, and a
Voice is a track of the song: one lane, or the drums' sixteen together.
"""
from __future__ import annotations

import math

import models
import tables
from player import Player
from studio import HUES, LIGHT, MOTION, SHAPE, SPACE, WAVE

from pocketry.audio.sequencing.sequencer import PATTERN_NAMES

NOTES = ("C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B")
SONG, GRID, CLOSE, SOUND, MIX = PAGES = ("Song", "Grid", "Notes", "Sound", "Mix")
SYNTHS, PATTERNS, WINDOW = 6, 16, 16
TINTS = ((0xff, 0xe6, 0x00), HUES[WAVE], HUES[SHAPE], HUES[MOTION], HUES[LIGHT], HUES[SPACE], (0xff, 0x4b, 0xe1))
LONGEST = 64.0                              # steps a note can last


def gate_of(x: float) -> float:
    """A length dial's place as steps: finely under one, then whole ones."""
    g = .1 * (LONGEST / .1) ** min(1.0, max(0.0, x))
    return round(g, 2) if g < .95 else float(max(1, round(g)))


def place_of(gate: float) -> float:
    return min(1.0, max(0.0, math.log(max(.1, gate) / .1) / math.log(LONGEST / .1)))


def steps_said(g: float) -> str:
    return f"{g * 100:.0f}% of a step" if g < .95 else "1 step" if g < 1.5 else f"{g:.0f} steps"


class Voice:
    """One track of the song."""

    def __init__(self, i: int, lanes: list, slots: tuple, strips: tuple):
        self.i, self.lanes, self.slots, self.strips = i, lanes, slots, strips
        self.drums = i == 0
        self.tint = TINTS[i]
        self.sound: dict = {}
        self.name, self.group, self.edited = "", "", False
        self.octave = 3
        self.last = [57]         # the note or chord last put, for the next
        self.pad = 0
        self.toy = Player()      # what can play it by itself
        self.lane = 0            # the drum lane the cursor's on
        self.source = None       # what it plays in place of a synth sound: a recording (tapes.py), a plugin or an instrument
        self.tables = tables.NONE     # a synth sound's own wavetables, for A, B and C (tables.py)
        self.asked = 0           # counts changes of recording, so a slow one can't arrive late
        self.frozen = False      # it's meant to be playing ready-made sound
        self.ready: dict = {}    # what's ready-made: {what a step asks: its note}
        self.freezing = None     # how far along that is, "3 of 20"
        self.fx = None           # an Akai effect after it (akai.py)
        self.fx_asked = 0

    @property
    def slot(self) -> str:
        return self.slots[0]

    @property
    def akai(self) -> bool:
        return bool(self.source and self.source["kind"] == "akai")

    @property
    def model(self) -> str | None:
        """Which of Prismo Instruments it plays, if it's one of those (models.py)."""
        return self.source["model"] if self.source and self.source["kind"] == "model" else None

    def slot_of(self, source) -> str:
        """Which of its slots a source plays on."""
        if source and source["kind"] == "model":
            return models.slot(source["model"], self.i)
        return f"{'t' if source is None else 'm' if source['kind'] == 'akai' else 'r'}{self.i}"

    @property
    def chopped(self) -> bool:
        return bool(self.source and self.source.get("chops"))

    @property
    def length(self) -> int:
        return self.lanes[0].length

    def hits(self, p: int, step: int) -> list:
        """[(lane, Step)] sounding at a step of a pattern."""
        return [(n, t.pattern_steps(p)[step]) for n, t in enumerate(self.lanes) if t.pattern_steps(p)[step].on]

    def held_into(self, p: int, step: int) -> list:
        """[(where it began, Step)] of the notes begun before a step of a pattern and still held at it."""
        if self.drums or step >= self.lanes[0].pattern_length(p):
            return []
        steps = self.lanes[0].pattern_steps(p)
        return [(s, st) for s, st in enumerate(steps[:step])
                if st.on and s + st.gate > step and int(st.comps.get("repeat", 1)) == 1]     # repeats end with their step

    def used(self, p: int) -> bool:
        return any(t.pattern_used(p) for t in self.lanes)


class ToyPlayer:
    """Gives the engine what a track's toy plays, as Pocketry's sequencer asks for it:
    while the Player picture is open the toy has the track, in place of its pattern. It's
    also where playing live is kept in time (live.py)."""
    kind, slot = "TOY", None

    def __init__(self, desk):
        self.desk, self.upto = desk, None

    def start(self, seq, frame, beat=0.0) -> None:
        self.upto = beat

    def stop(self, seq) -> None:
        self.upto = None

    def advance(self, seq, until) -> None:
        v, t = self.desk.toying, seq.transport
        self.desk.live.advance(seq, until)
        if v is None or not t.playing:
            self.upto = None
            return
        to = t.beat_at(until)
        if self.upto is None:                  # it's just been let in: from where its pattern has got to
            self.upto = max(0.0, t.beat_at(max(seq._horizon, seq.engine.frames)))
        if to <= self.upto:
            return
        slot = seq.engine.slot(v.slot).index
        for key, at, length, vel in v.toy.each(self.upto, to):
            seq._send(seq.engine.note_on(key, vel, slot=slot, when=t.frame_at(at)))
            seq._send(seq.engine.note_off(key, slot=slot, when=t.frame_at(at + length)))
        self.upto = to

    def to_dict(self) -> dict:
        return {}


def letter(p: int) -> str:
    return PATTERN_NAMES[p]
