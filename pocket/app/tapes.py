# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""Recorded sounds: real instruments (Prismo's own, recordings.zip: from the
Versilian Community Sample Library, given to everybody, CC0), and yours.

A track's `source` is None for a synth sound, or a dict:
    {"kind": "real", "name": "Grand piano"}
    {"kind": "mine", "path": FILE, "note": 60.0, "hold": bool, "chops": [seconds]}
    {"kind": "font", "path": FILE, "preset": "0:4", "name": ...}     a SoundFont's, an .sfz or an MPC program
A chopped one plays a piece a key from C4 up, as it does in Prismo.
"""
from __future__ import annotations

import filecmp
import json
import logging
import math
import os
import shutil
import threading
import zipfile
from pathlib import Path

import models

from pocketry.audio.host import edit
from pocketry.audio.host import kit as slicing
from pocketry.audio.host.multisample import root_from_name
from pocketry.audio.host.pitch import detect
from pocketry.audio.host.samples import load_sample
from pocketry.prismo import instruments
from pocketry.prismo.recorded import FORWARD, Zone

log = logging.getLogger("pocketry")
HERE = Path(__file__).resolve().parent
PACK = HERE / "recordings.zip"     # beside us in a package; in the repo, the DAW's own
if not PACK.is_file():
    PACK = HERE.parent.parent / "daw" / "recordings" / "recordings.zip"
FIRST, PIECES = 60, 16             # a chopped recording's keys
LONGEST = 30.0                     # seconds of one of yours that are kept in memory
LONGEST_DRONE = 60.0               # and of one a drone's given; the DAW keeps to it too
KINDS = (".wav", ".flac", ".mp3", ".ogg")
WAYS = ("Across the notes", "Goes round while held", "Cut at its hits", "Cut in 16")
BASE = {"filter": 1.0}             # a filter that's all the way open, so a step can close it


def bring(path: Path, home: Path) -> Path:
    """A copy of a file in a folder, and where it is. One that's there already is used; another by the same name is left alone."""
    home.mkdir(parents=True, exist_ok=True)
    to, n = home / path.name, 2
    while to.exists():
        if to.samefile(path) or filecmp.cmp(path, to, shallow=False):
            return to
        to, n = home / f"{path.stem} {n}{path.suffix}", n + 1
    shutil.copy2(path, to)
    return to


class _Told(instruments._Beside):
    """Finds an .sfz's files, and remembers which."""

    def __init__(self, home: Path):
        super().__init__(home)
        self.all: list = []

    def find(self, name: str, endings=("",)) -> Path | None:
        at = super().find(name, endings)
        if at is not None and at not in self.all:
            self.all.append(at)
        return at


def bring_instrument(path: Path, home: Path) -> Path:
    """A copy of a SoundFont in a folder, or of an .sfz and all it plays in a folder of its own there, as the DAW
    has them; and where it is. They're big: one that's there, as long and as old, is taken for the same."""
    files = _Told(path.parent)
    if path.suffix.lower() == ".sfz":
        folder = ""
        for tag, key, value in instruments._TAG.findall(instruments._sfz_text(path, files, {})):
            if not tag and key.lower() == "default_path":
                folder = value.strip()
            elif not tag and key.lower() == "sample" and value.strip() and not value.startswith("*"):
                files.find(folder + value.strip())
    all_ = [path, *files.all]
    over = Path(os.path.commonpath([f.parent for f in all_]))
    n = 1
    while True:
        stem = path.stem if n == 1 else f"{path.stem} {n}"
        to = [home / stem / f.relative_to(over) for f in all_] if files.all else [home / f"{stem}{path.suffix}"]
        if all(not t.exists() or t.samefile(f) or filecmp.cmp(f, t) for f, t in zip(all_, to)):
            break
        n += 1
    for f, t in zip(all_, to):
        if not t.exists():
            t.parent.mkdir(parents=True, exist_ok=True)
            part = t.with_name(t.name + ".part")          # whole, or not there
            try:
                shutil.copy2(f, part)
                part.replace(t)
            finally:
                part.unlink(missing_ok=True)
    return to[0]


class Tapes:
    """Reads them, keeping the last few used in memory."""

    def __init__(self, cache: Path):
        self.cache, self.lock = cache, threading.Lock()
        self.kept: dict = {}
        self.shelf: list = []              # [(file, what's in it)]: the instruments there are
        self._read: dict = {}              # {file: (when it was changed, what's in it)}
        try:
            with zipfile.ZipFile(PACK) as z:
                self.index = json.loads(z.read("index.json"))
        except (OSError, KeyError, ValueError):
            self.index = {"instruments": [], "kits": []}
        self.real = {i["name"]: i for i in self.index["instruments"]}
        self.kits = {k["name"]: k for k in self.index["kits"]}

    def _files(self, names: list) -> list:
        """Some of the pack's recordings, read. (The decoder wants files, so each is out of the pack for a moment.)"""
        self.cache.mkdir(parents=True, exist_ok=True)
        out = []
        with zipfile.ZipFile(PACK) as z:
            for n in names:
                f = self.cache / f"{threading.get_ident()}-{Path(n).name}"
                f.write_bytes(z.read(n))
                try:
                    out.append(load_sample(f, stereo=True))
                finally:
                    f.unlink()
        return out

    def _keep(self, key, make):
        with self.lock:
            if key in self.kept:
                self.kept[key] = got = self.kept.pop(key)
                return got
            got = self.kept[key] = make()
            while len(self.kept) > 2:
                self.kept.pop(next(iter(self.kept)))
            return got

    def look(self, home: Path, others=()) -> None:
        """What instruments there are: in a folder and those in it, and others from elsewhere."""
        found = []
        for at, _dirs, names in os.walk(home):
            found += [Path(at) / n for n in names if n.lower().endswith(instruments.KINDS) and not n.startswith(".")]
        shelf = []
        for f in dict.fromkeys(sorted(found, key=lambda f: f.name.lower()) + [Path(o) for o in others]):
            try:
                shelf.append((f, self.inside(f)))
            except (OSError, ValueError) as exc:
                log.info("instrument: %s: %s", f.name, exc)
        self.shelf = shelf

    def inside(self, path: Path) -> list:
        when = path.stat().st_mtime
        got = self._read.get(path)
        if got is None or got[0] != when:
            got = self._read[path] = (when, instruments.contents(path))
        return got[1]

    @staticmethod
    def key(source: dict, resolve=Path) -> tuple:
        """What a source's recordings are kept under."""
        if source["kind"] == "real":
            return "real", source["name"]
        return ("font", str(resolve(source["path"])), source["preset"]) if source["kind"] == "font" else ("file", str(resolve(source["path"])))

    def base(self, source: dict, resolve=Path) -> dict:
        """The sampler's controls as this recording has them before anyone's touched them."""
        if source["kind"] == "font":
            return {**BASE, **instruments.settings(resolve(source["path"]), source["preset"])}
        if source["kind"] == "real":
            return {**BASE, **{k: float(v) for k, v in self.real.get(source["name"], {}).get("values", {}).items()}}
        return {**BASE, "amp_release": .12 if source.get("chops") else .3}

    def zones(self, source: dict, resolve=Path) -> list:
        if source["kind"] == "real":
            r = self.real[source["name"]]

            def make():
                out = []
                for z, s in zip(r["zones"], self._files([z["file"] for z in r["zones"]])):
                    zone = Zone(s, z["note"], z["lo"], z["hi"], 0.0 if z["soft"] == 0 else (z["soft"] - .5) / 127,
                                1.0 if z["hard"] >= 127 else (z["hard"] + .4999) / 127)
                    if z.get("loop"):
                        zone.loop, (zone.loop_start, zone.loop_end, zone.loop_fade) = FORWARD, z["loop"]
                    out.append(zone)
                return out
            return self._keep(self.key(source), make)
        if source["kind"] == "font":
            def read():
                got = instruments.read(resolve(source["path"]), source["preset"])
                if got.left_out:
                    log.warning("%s: %d of its recordings left out", source["name"], got.left_out)
                self.short = got.left_out
                return got.zones
            return self._keep(self.key(source, resolve), read)
        s = self.recording(resolve(source["path"]))
        if source.get("chops"):
            at = [min(s.frames - 2, int(t * s.sample_rate)) for t in source["chops"]][:PIECES]
            return [Zone(s, 60, FIRST + i, FIRST + i, start=a, end=b, follow=0.0, one_shot=True)
                    for i, (a, b) in enumerate(zip(at, at[1:] + [s.frames])) if b > a]
        z = Zone(s, float(source.get("note", 60)))
        if source.get("hold"):
            z.loop, z.loop_start, z.loop_end, z.loop_fade = FORWARD, int(s.frames * .35), int(s.frames * .85), int(s.frames * .3)
        return [z]

    def recording(self, path):
        return self._keep(("file", str(path)), lambda: load_sample(path, LONGEST, stereo=True))

    def pads(self, source: dict, resolve=Path) -> list:
        """An instrument's drums, for Prismo Kit's pads."""
        return self._keep(("pads", *self.key(source, resolve)), lambda: instruments.read_pads(resolve(source["path"]), source["preset"]))

    def layers(self, name: str) -> list:
        """A recorded kit's, for Prismo Kit's pads."""
        def make():
            all_ = [(i, x) for i, p in enumerate(self.kits[name]["pads"]) for x in p["layers"]]
            return [(i, s, x["soft"], x["hard"], x["take"]) for (i, x), s in zip(all_, self._files([x["file"] for _i, x in all_]))]
        return self._keep(("kit", name), make)

    def note_of(self, path: Path) -> float:
        """The note a recording sounds: in its name, else by ear."""
        note = root_from_name(str(path))
        if note is None:
            found = detect(load_sample(path, LONGEST))
            note = round(found.note, 2) if found is not None else 60
        return float(note)

    def source_for(self, path: Path, stored: str) -> dict:
        """One of yours."""
        return {"kind": "mine", "path": stored, "note": self.note_of(path), "hold": False, "chops": []}

    def for_drone(self, path: Path, home: Path) -> Path:
        """A copy of a recording ready for a drone, as the DAW makes one: the quiet at both ends cut, a good level.
        One that's ready and at home already is used as it is."""
        s = load_sample(path, LONGEST_DRONE + 30)
        top = edit.peak(s)
        if top < 1e-4:
            raise ValueError("there's nothing to hear in it")
        many = max(1, s.frames // 256)
        loud = [i for i, (lo, hi) in enumerate(s.peaks(many)) if max(-lo, hi) > top * .02]
        rate, size = s.sample_rate, s.frames / many
        a = max(0, int(loud[0] * size - .003 * rate))
        b = min(s.frames, int((loud[-1] + 1) * size + .05 * rate), a + int(LONGEST_DRONE * rate))
        if home in path.parents and abs(top - .7) < .01 and b - a > s.frames - .1 * rate:
            return path
        cut = edit.fade(edit.normalize(edit.trim(s, a / s.frames, b / s.frames), 20 * math.log10(.7)), .002, .01)
        made = slicing.write_wav(self.cache / f"{path.stem}.wav", cut.data, cut.frames, cut.sample_rate)
        try:
            return bring(made, home)
        finally:
            made.unlink()

    def given(self, source: dict, resolve=Path):
        """The recordings one of Prismo Instruments has been given, one by one: (n, the sound, its note)."""
        for g in models.given(source):
            yield g["n"], load_sample(resolve(g["path"]), LONGEST_DRONE), g["note"]

    def way(self, source: dict, way: int, path: Path) -> dict:
        """The same recording played another of the WAYS."""
        out = {**source, "hold": way == 1, "chops": []}
        if way >= 2:
            s = load_sample(path, LONGEST)
            regions = slicing.chop(s, PIECES, "transients" if way == 2 else "even")
            out["chops"] = [round(a * s.frames / s.sample_rate, 4) for a, _b in regions]
            out["even"] = way == 3
        else:
            out.pop("even", None)
        return out


def way_of(source: dict) -> int:
    return (3 if source.get("even") else 2) if source.get("chops") else 1 if source.get("hold") else 0
