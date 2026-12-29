# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""What's done to the sound on its way out of this machine, and to nothing else: a WAV, a saved song and
a set for the DAW are as they were mixed.

A mix leaves room above itself, which a handheld hasn't the power to waste, so it's turned up into a
limiter. And a speaker as small as a handheld's can't play the bottom two octaves at all. There, low
notes are given overtones it can play, which the ear hears as the note itself, and what it can't play is
taken out, since that would only use up the room.
"""
BASS, LOWS, LOUD = SLOTS = ("heard_bass", "heard_lows", "heard_loud")
SPEAKER, HEADPHONES, PLAIN = WAYS = ("Speaker", "Headphones", "As it's mixed")
SETTING = "listening"

START = {f"{BASS}.shape": 0, f"{BASS}.drive": 30, f"{BASS}.filter": 110, f"{BASS}.filter_at": 0, f"{BASS}.output": 9,
         f"{BASS}.mix": .5, f"{BASS}.lo_cut": 200, f"{BASS}.hi_cut": 2500,
         f"{LOWS}.type": 2, f"{LOWS}.cutoff": 90, f"{LOWS}.resonance": .1, f"{LOWS}.slope": 1,
         f"{LOUD}.ceiling": -.3, f"{LOUD}.release": 120}
# The limiter's gain, and how much louder that leaves the mix: at MIX .5 the overtones halve what's beside them.
GAIN = {SPEAKER: (16.0, 10.0), HEADPHONES: (8.0, 8.0), PLAIN: (0.0, 0.0)}


class Heard:
    """The last things on the master chain. Make it after everything else that's there."""

    def __init__(self, audio):
        self.audio, self.aside = audio, False
        audio.app.settings.define(SETTING, SPEAKER)
        for module, slot in zip(("prismo_distortion", "prismo_filter", "prismo_limiter"), SLOTS):
            audio.add(module, slot, "master")
        audio.params.unsaved |= set(SLOTS)
        for pid, x in START.items():
            audio.params.set(pid, x)
        self.apply()

    @property
    def way(self) -> str:
        got = self.audio.app.settings[SETTING]
        return got if got in WAYS else SPEAKER

    def choose(self, way: str) -> None:
        self.audio.app.settings[SETTING] = way
        with self.audio.app.history.paused():
            self.apply()

    def step(self, by: int) -> None:
        self.choose(WAYS[(WAYS.index(self.way) + by) % len(WAYS)])

    def stand_aside(self, on: bool) -> None:
        """While a WAV's being made."""
        self.aside = on
        self.apply()

    def apply(self) -> None:
        e, way = self.audio.engine, PLAIN if self.aside else self.way
        self.audio.params.set(f"{LOUD}.gain", GAIN[self.way][0])
        for slot, on in ((BASS, way == SPEAKER), (LOWS, way == SPEAKER), (LOUD, way != PLAIN)):
            e.set_bypass(e.slot(slot).index, not on)

    def peaks(self) -> list:
        """About how loud the mix is before all this, for the meters."""
        return [x * 10 ** (-GAIN[self.way][1] / 20) for x in self.audio.engine.peaks()]
