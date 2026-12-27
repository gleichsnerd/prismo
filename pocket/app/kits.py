# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""Prismo Kit's pads and its kits (from Prismo's daw/src/sounds.rs), and the
dials a pad is shaped with. A kit is a dict of the controls that differ from
the plain one, by the ids Pocketry's module gives them (p1_tune ...)."""
from __future__ import annotations

from studio import Dial, from_norm, norm

PADS = ("Kick", "Rim", "Snare", "Clap", "Closed hat", "Open hat", "Low tom", "Mid tom", "High tom", "Crash", "Ride",
        "Cowbell", "Shaker", "Boom", "Snare 2", "Pedal hat")
SHORT = ("Kk", "Rm", "Sn", "Cp", "Ch", "Oh", "Lt", "Mt", "Ht", "Cr", "Rd", "Cb", "Sh", "Bm", "S2", "Ph")
FIRST = 36                                   # the kick's note
PLAY = (0, 2, 3, 13, 4, 5, 12, 9)            # what the eight buttons play
KITS = (
    ("Real drums", "all.decay=10 all.tune=0 all.vel_amp=.6 volume=6.5"),
    ("Real hand drums", "all.decay=10 all.tune=0 all.vel_amp=.6 volume=6.5"),      # recordings (tapes.py)
    ("Plain", ""),
    ("Deep", "all.tune=-3 kick.tune=-5 kick.level=2 kick.tone=.35 snare.tune=-4 snare.decay=.5 all.cutoff=9000 all.filter=1 "
             "closedhat.level=-3 openhat.level=-3 kick.filter=0 volume=-0.8"),
    ("Tight", "all.decay=.16 kick.decay=.2 kick.snap=.75 snare.tune=2 snare.snap=.8 closedhat.decay=.05 openhat.decay=.14 "
              "all.tone=.6 crash.decay=.7 ride.decay=.4 volume=0.5"),
    ("Crunchy", "all.drive=11 kick.drive=15 snare.drive=16 all.level=-4 all.tone=.65 closedhat.drive=6 openhat.drive=6 "
                "kick.snap=.7 volume=-3.3"),
    ("Dusty", "all.filter=1 all.cutoff=3800 all.tune=-2 all.drive=6 all.decay=.35 all.level=-1 kick.cutoff=2200 "
              "closedhat.cutoff=5200 openhat.cutoff=5200 snare.cutoff=4200 volume=-0.3"),
    ("Bright", "all.tune=3 all.tone=.75 all.snap=.7 kick.tune=1 snare.tune=4 all.filter=2 all.cutoff=120 kick.filter=0 "
               "lowtom.filter=0 closedhat.level=-2 openhat.level=-2 volume=-0.3"),
    ("Boomy", "kick.tune=-4 kick.decay=1.6 kick.level=3 boom.level=2 boom.tune=-2 snare.tune=-2 snare.snap=.35 snare.tone=.4 "
              "closedhat.decay=.06 closedhat.tone=.4 openhat.tone=.4 volume=-2.4"),
    ("Robot", "all.filter=3 all.cutoff=1400 all.resonance=.45 all.drive=9 all.tune=5 kick.filter=1 kick.cutoff=1200 "
              "kick.tune=0 kick.drive=6 closedhat.cutoff=6500 openhat.cutoff=5200 snare.cutoff=1900 all.decay=.25 volume=-1.1"),
    ("Quiet room", "all.filter=1 all.cutoff=2400 all.decay=.2 all.tune=1 all.snap=.15 all.tone=.2 all.vel_amp=1 "
                   "kick.cutoff=900 kick.decay=.3 kick.tune=-1 closedhat.cutoff=5000 openhat.cutoff=5000 closedhat.level=-4 "
                   "openhat.level=-5 crash.decay=.8 volume=3"),
    ("Tiny", "all.tune=9 all.decay=.09 kick.tune=6 kick.decay=.12 all.filter=2 all.cutoff=300 kick.cutoff=70 all.snap=.8 "
             "snare.tune=8 volume=2.6"),
    ("Heavy", "kick.drive=12 kick.tune=-2 kick.snap=.85 kick.tone=.7 snare.drive=12 snare.tune=-3 snare.tone=.7 "
              "snare.decay=.6 lowtom.drive=8 lowtom.tune=-4 midtom.drive=8 midtom.tune=-4 hightom.drive=8 hightom.tune=-4 "
              "closedhat.level=-2 crash.level=1 volume=-6.6"),
)
DIALS = ((("Tune", "tune", True), ("Length", "decay", False), ("Tone", "tone", False), ("Snap", "snap", False)),
         (("Loud", "level", False), ("Side", "pan", True), ("Grit", "drive", False), ("Brightness", "cutoff", False)))


def kit(name: str) -> dict:
    """A kit's values. (It's read in order, so a pad's own come after all's.)"""
    out, pads = {}, [p.lower().replace(" ", "") for p in PADS]
    for word in dict(KITS)[name].split():
        k, v = word.split("=")
        who, _, what = k.partition(".")
        if not what:
            out[who] = float(v)
        for i, p in enumerate(pads):
            if what and who in ("all", p):
                out[f"p{i + 1}_{what}"] = float(v)
    return out


def dials(specs: dict, sound: dict, pad: int, which: int) -> list:
    out = []
    for name, what, middle in DIALS[which]:
        s = specs[f"p{pad + 1}_{what}"]
        v = sound.get(s.id, s.default)
        x = norm(s, v)
        if what == "tune":
            says = f"{v:+.0f}" if round(v) else "As it is"
        elif what == "decay":
            says = f"{v * 1000:.0f} ms" if v < 1 else f"{v:.1f} s"
        elif what == "level":
            says = f"{v:+.0f} dB"
        elif what == "pan":
            says = "Middle" if abs(v) < .02 else f"{'left' if v < 0 else 'right'} {abs(v) * 100:.0f}"
        elif what == "cutoff":
            if not sound.get(f"p{pad + 1}_filter", 0):
                x, says = 1.0, "All of it"
            else:
                says = f"{v / 1000:.1f} kHz" if v >= 1000 else f"{v:.0f} Hz"
        else:
            says = "Off" if x < .005 else f"{x * 100:.0f}%"
        out.append(Dial(name, x, says, middle))
    return out


def turn(specs: dict, sound: dict, pad: int, which: int, i: int, x: float) -> dict:
    what = DIALS[which][i][1]
    pid = f"p{pad + 1}_{what}"
    v = from_norm(specs[pid], min(1.0, max(0.0, x)))
    if what == "cutoff":      # all the way up lets it all through; from there, down closes a low pass
        if x > .985:
            return {f"p{pad + 1}_filter": 0.0}
        return {pid: v, **({} if sound.get(f"p{pad + 1}_filter", 0) else {f"p{pad + 1}_filter": 1.0})}
    return {pid: v}
