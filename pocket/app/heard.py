# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""The mix turned up on its way out of this machine: a mix leaves room above itself, and a handheld
hasn't the power to waste it. Only its tallest peaks reach the limiter, so it's louder and otherwise the
same. A WAV, a saved song and a set for the DAW are as they were mixed.
"""
SLOT = "heard"
GAIN = 8.0           # dB. More than this and the limiter's working all the time, which can be heard
START = {"gain": GAIN, "ceiling": -1, "release": 300}


class Heard:
    """The last thing on the master chain. Make it after everything else that's there."""

    def __init__(self, audio):
        self.audio = audio
        audio.add("prismo_limiter", SLOT, "master")
        audio.params.unsaved.add(SLOT)
        for what, x in START.items():
            audio.params.set(f"{SLOT}.{what}", x)

    def stand_aside(self, on: bool) -> None:
        """While a WAV's being made."""
        e = self.audio.engine
        e.set_bypass(e.slot(SLOT).index, on)

    def peaks(self) -> list:
        """About how loud the mix is before this, for the meters."""
        return [x * 10 ** (-GAIN / 20) for x in self.audio.engine.peaks()]
