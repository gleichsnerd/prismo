# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""Akai MPC plugins in a song: an instrument in place of a track's synth, an effect after it.

A track's source is then {"kind": "akai", "uid": ..., "name": ..., "program": n} and its
sound the plugin's controls, c0 up (pocketry.audio.host.mpc). An effect is a Voice's `fx`:
{"uid", "name", "program", "values"}. Plugins go in a folder called "VST2 Plugins", as on
an MPC: this app's own, or the card's.
"""
from __future__ import annotations

import logging
import random
import threading
from pathlib import Path

from studio import Dial

from pocketry.audio.host import mpc

log = logging.getLogger("pocketry")
FULL = mpc.FULL
FOLDER = "VST2 Plugins"
PAGE = "Knobs"
OPENS = ("cutoff", "brightness", "tone", "filter")     # what the stick opens, by its maker's name for it


class Rack:
    """The plugins there are."""

    def __init__(self, user: Path):
        self.places = [user / FOLDER, Path("/userdata") / FOLDER]
        self.cache = user / "cache" / "akai.json"
        self.found: dict = {}
        self.known = threading.Event()          # they've been looked at

    def look(self) -> list:
        """Look again. Returns those that can't be used, for saying so."""
        was = self.found
        try:
            self.found = mpc.scan(self.places, self.cache)
        except Exception:  # noqa: BLE001 -- whatever's in those folders, the app goes on
            log.exception("akai")
        self.known.set()
        return [p for u, p in self.found.items() if p.wrong and (u not in was or was[u].wrong != p.wrong)]

    def get(self, uid: str):
        p = self.found.get(uid)
        return p if p is not None and not p.wrong else None

    def all(self, effects: bool) -> list:
        return sorted((p for p in self.found.values() if p.effect == effects and not p.wrong), key=lambda p: p.name.lower())

    def put(self, engine, slot: str, what: dict | None) -> None:
        """A plugin onto a slot, by a source or an fx. ValueError if it can't be."""
        if what is None:
            mpc.give(engine, slot, None)
            return
        self.known.wait(180)
        p = self.get(what["uid"])
        if p is None:
            bad = self.found.get(what["uid"])
            raise ValueError(f"{what['name']}: {bad.wrong}" if bad else f"{what['name']} isn't on this machine")
        mpc.give(engine, slot, p, int(what.get("program", 0)))


def pages(plugin) -> int:
    return max(1, len(plugin.pages)) if plugin else 1


def dials(plugin, values: dict, page: int) -> list:
    out = []
    for i in (plugin.pages[page] if plugin and page < len(plugin.pages) else ()):
        x = min(1.0, max(0.0, values.get(f"c{i}", 0) / FULL))
        out.append(Dial(plugin.controls[i]["name"], x, plugin.says(i, x) or f"{x * 100:.0f}%"))
    return out + [Dial("", 0.0, "")] * (4 - len(out))


def turn(plugin, values: dict, page: int, i: int, x: float) -> dict:
    four = plugin.pages[page] if plugin and page < len(plugin.pages) else ()
    return {**values, f"c{four[i]}": float(round(x * FULL))} if i < len(four) else values


def opener(plugin) -> int | None:
    """The control that makes it brighter, if one's called that."""
    if plugin:
        names = [c["name"].lower() for c in plugin.controls]
        for word in OPENS[:3]:
            for i, n in enumerate(names):
                if word in n:
                    return i
    return None


def first_two(plugin) -> list:
    """The two controls a step can most use its own of."""
    if not plugin:
        return []
    order = [i for four in plugin.pages for i in four]
    lead = opener(plugin)
    return ([lead] if lead is not None else []) + [i for i in order if i != lead][:2 - (lead is not None)]


def cousin(plugin, values: dict, dice: random.Random) -> dict:
    """Its sliding controls moved a little; its switches, and how loud it is, left alone."""
    out = dict(values)
    for i, c in enumerate(plugin.controls if plugin else ()):
        if len(set(c["says"])) > 16 and not any(w in c["name"].lower() for w in ("volume", "level", "gain", "output", "master", "mpe")):
            out[f"c{i}"] = float(round(min(1.0, max(0.0, values.get(f"c{i}", 0) / FULL + dice.gauss(0, .12))) * FULL))
    return out
