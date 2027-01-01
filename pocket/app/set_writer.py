# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""A song as a Prismo set: the same engines play it in the DAW, so it opens sounding as it did,
laid out on the Timeline to carry on with. Tracks become tracks, parts clips and markers,
a step's own controls automation; the echo and the room are returns, and
what makes room for the kick is a compressor listening to it.
"""
from __future__ import annotations

import json
import math
from itertools import count
from pathlib import Path

import effects
import kits
import models
import past
import tables
import tapes
from prismo_set import DUCK_BY, DUCK_FROM, ECHO, RECORDINGS, ROOM, SHELF, SILENT, VERSION

from pocketry.audio.sequencing.sequencer import PATTERN_NAMES
from pocketry.prismo.instruments import GM_PADS

SENDS = {"send_a": ECHO, "send_b": ROOM}
NO_SOUND = {"kind": "kit", "values": []}      # what a return and the master have in a sound's place


def _db(gain: float) -> float:
    return max(SILENT, 20 * math.log10(max(1e-4, gain)))


def _plays_fonts(source: dict | None) -> bool:
    """Whether a source is one the DAW plays too. (It has no MPC programs.)"""
    return bool(source) and source["kind"] == "font" and Path(source["path"]).suffix.lower() != ".xpm"


def _pairs(values: dict) -> list:
    return [[k, x] for k, x in sorted(values.items())]


def _pad(what: str) -> str:
    """One of a pad's controls as the DAW calls it: p3_tune is pad3.tune."""
    return f"pad{what[1:].replace('_', '.', 1)}"


def notes_of(desk, voice, lane, part: int, start: float) -> tuple:
    """([note], [(control, beat, until, value)]) one lane plays in a part, in beats from its start."""
    seq, t, e = desk.seq, lane, desk.seq.song[part]
    if e.mutes.get(t.name):
        return [], []
    p, beats = e.patterns.get(t.name, 0), seq.entry_beats(e)
    length, notes, locks = t.pattern_length(p), [], []
    first = int(round(start / t.rate))
    for k in range(int(round(beats / t.rate))):
        n = first + k
        i = seq._walk(t, k, length, n)
        st = t.pattern_steps(p)[i]
        at, end = seq.step_beat(t, n) - start, seq.step_beat(t, n + 1) - start
        for pid, value in st.locks.items():
            if pid.partition(".")[0] not in (*voice.slots, *voice.strips):
                continue                             # left from another sound the track had
            if pid not in desk.params:
                continue
            locks.append((pid, at, end, value))
        if not st.on:
            continue
        c, times = st.comps, k // length
        if "every" in c and times % int(c["every"]):
            continue
        long = (end - at) * st.gate
        repeats = int(c.get("repeat", 1))
        each = (end - at) / repeats
        order = sorted(st.notes, reverse=c.get("strum", 0) < 0)
        spread = abs(c.get("strum", 0)) * (each if repeats > 1 else end - at)
        for r in range(repeats):
            for j, key in enumerate(order):
                late = spread * j / (len(order) - 1) if len(order) > 1 else 0.0
                note = {"key": key, "start": round(max(0.0, at + r * each + late), 5),
                        "length": round(max(.02, min(each * min(st.gate, .95), long) if repeats > 1 else long), 5),
                        "velocity": round(st.velocity, 3)}
                bend = _bends(c, each if repeats > 1 else end - at, note["length"], 60 / desk.music.transport.bpm)
                if bend:
                    note["touch"] = {"bend": bend}
                if st.chance < 1:
                    note["chance"] = round(st.chance, 3)
                if note["start"] < beats - 1e-6:
                    notes.append(note)
    return notes, locks


def _bends(c: dict, step: float, length: float, spb: float) -> list:
    """A slide in and a shake, as the note's own bend over its beats."""
    slide, shake = c.get("bend", 0.0), c.get("vibrato", 0.0)
    if not slide and not shake:
        return []
    points, span = [], min(step, length)
    count = max(9, min(64, int(length * spb * 50))) if shake else 9
    for k in range(count + 1):
        beat = (length if shake else span) * k / count
        value = slide * max(0.0, 1 - beat / span) + shake * math.sin(2 * math.pi * 6 * beat * spb)
        points.append({"beat": round(beat, 5), "value": round(value, 4)})
    if shake:
        points[-1]["value"] = 0.0
    return points


def _lane(target: dict, base: float, moves: list) -> dict:
    """Automation that jumps to each step's own value and back."""
    points, moves = [(0.0, base)], sorted(moves)
    for k, (at, end, value) in enumerate(moves):
        if points[-1][0] < at - .002:
            points.append((at - .001, points[-1][1]))
        points.append((max(at, points[-1][0]), value))
        points.append((end - .002, value))
        if k + 1 == len(moves) or moves[k + 1][0] > end + .001:
            points.append((end, base))
    return {"target": target, "points": [{"beat": round(b, 5), "value": round(v, 5)} for b, v in points], "on": True}


class Writer:
    """Makes a set of the song that's open. `place` says what each recording is called in `folder`,
    beside the set, and `shelve` where a SoundFont or an .sfz is."""

    def __init__(self, desk, folder: str, place, shelve):
        self.desk, self.folder, self.place, self.shelve = desk, folder, place, shelve
        self.ids = count(100)
        self.lost: set = set()           # what it couldn't carry
        self.files: list = []            # the recordings it plays
        self.starts, self.end = [], 0.0  # each part's beat, and the song's last
        for e in desk.seq.song:
            self.starts.append(self.end)
            self.end += desk.seq.entry_beats(e)

    def document(self) -> dict:
        desk = self.desk
        tracks = []
        for v in desk.voices:
            if v.drums:
                tracks.append(self.song_track(v, 1, "Kick", v.lanes[:1], "kick_ch"))
                tracks.append(self.song_track(v, v.i + 2, f"{v.name} drums", v.lanes[1:], "kit_ch"))
            else:
                tracks.append(self.song_track(v, v.i + 2, v.name, v.lanes, v.strips[0]))
        tracks.append(self.track(ECHO, "Echo", 5, "return", NO_SOUND, "echo_bus", devices=[self.effect(effects.DELAY)]))
        tracks.append(self.track(ROOM, "Room", 6, "return", NO_SOUND, "room_bus",
                                 devices=[self.effect(effects.HALL), *self.ducked("room_bus")]))
        master = {"id": 0, "name": "Master", "color": 0, "kind": "master", "instrument": NO_SOUND,
                  "devices": [self.effect(effects.GLUE), self.effect(effects.LIMITER)], "volume": 0.0, "pan": 0.0,
                  "mute": False, "solo": False, "arm": False, "sends": [], "clips": [], "automation": [], "folded": False}
        return {"version": VERSION, "name": desk.app.project_name, "tempo": desk.music.transport.bpm, "beats_per_bar": 4,
                "tempo_changes": [], "meters": [], "markers": [{"beat": s, "name": f"Part {k + 1}"} for k, s in enumerate(self.starts)],
                "swing": 0.0, "loop_start": 0.0, "loop_end": self.end, "looping": False, "metronome": False, "count_in": 0, "punch": False,
                "tracks": tracks, "master": master, "sounds": [], "next_id": next(self.ids), "snap": 1.0}

    # -- tracks ------------------------------------------------------------------------------
    def song_track(self, v, tid: int, name: str, lanes: list, strip: str) -> dict:
        clips, moves = self.clips(v, lanes)
        automation = self.automation(v, moves)
        if v.fx:
            self.lost.add(v.fx["name"])
        return self.track(tid, name, v.i, "instrument", self.instrument(v), strip, clips, automation,
                          [] if v.drums else self.ducked(strip))

    def track(self, tid, name, color, kind, instrument, strip, clips=(), automation=(), devices=()) -> dict:
        def at(what):
            return self.desk.params[f"{strip}.{what}"].value

        low, mid, high = at("eq_low"), at("eq_mid"), at("eq_high")
        chain = []
        if any(abs(x) > .05 for x in (low, mid, high)):       # the strip's bells and shelves aren't quite Prismo's
            self.lost.add("the exact tone controls")
            chain.append({"id": next(self.ids), "kind": "eq", "on": True,
                          "params": [1.0, .26, .5 + low / 48, .3, .87, .5 + high / 48, .3]})
        plays = kind == "instrument"
        return {"id": tid, "name": name, "color": color, "kind": kind, "instrument": instrument, "devices": chain + list(devices),
                "volume": round(max(SILENT, at("level")), 2), "pan": round(at("pan"), 3), "mute": at("mute") > .5,
                "solo": plays and at("solo") > .5, "arm": False,
                "sends": [{"to": to, "level": round(_db(at(send)), 2), "pre": False} for send, to in SENDS.items()] if plays else [],
                "clips": list(clips), "automation": list(automation), "folded": False}

    def effect(self, kind: str) -> dict:
        return {"id": next(self.ids), "kind": kind, "on": True, "params": effects.device(self.desk, kind)}

    def ducked(self, strip: str) -> list:
        """The compressor that has a strip make room for the kick, if it does."""
        prm = self.desk.params
        amount = prm[f"{strip}.duck"].value if prm[f"{strip}.duck_from"].value > .5 else 0
        if amount < .3:
            return []
        return [{"id": next(self.ids), "kind": "compressor", "on": True, "sidechain": 1,
                 "params": [DUCK_FROM - amount * DUCK_BY, 3.0, .5, prm[f"{strip}.duck_release"].value, 6.0, 0.0, 1.0]}]

    # -- what's played -----------------------------------------------------------------------
    def clips(self, v, lanes: list) -> tuple:
        """([a clip for each part with notes in it], {control: [(beat, until, value)]})."""
        clips, moves = [], {}
        if any(lane.humanize for lane in lanes):
            self.lost.add("looseness")
        for k, (e, start) in enumerate(zip(self.desk.seq.song, self.starts)):
            notes = []
            for lane in lanes:
                got, locks = notes_of(self.desk, v, lane, k, start)
                notes += got
                for pid, at, until, x in locks:
                    moves.setdefault(pid, []).append((start + at, start + until, x))
            if v.drums and _plays_fonts(v.source):       # its own keys, not the pads'
                notes = [{**n, "key": GM_PADS[n["key"] - kits.FIRST]} for n in notes]
            if notes:
                clips.append({"id": next(self.ids), "name": f"{k + 1} {PATTERN_NAMES[self.desk.pattern_of(v, k)]}", "start": start,
                              "length": self.desk.seq.entry_beats(e), "notes": sorted(notes, key=lambda n: (n["start"], n["key"])),
                              "mute": False})
        return clips, moves

    def automation(self, v, moves: dict) -> list:
        out = []
        for pid, m in moves.items():
            slot, _, what = pid.partition(".")
            here = self.desk.params[pid].value
            if v.akai and slot == v.slot:
                continue
            if what in SENDS:
                out.append(_lane({"of": "send", "to": SENDS[what]}, _db(here), [(a, b, _db(x)) for a, b, x in m]))
            elif v.drums and _plays_fonts(v.source):
                self.lost.add("some of what's automated")
            else:
                out.append(_lane({"of": "instrument", "id": _pad(what) if v.drums else what}, here, m))
        return out

    # -- sounds ------------------------------------------------------------------------------
    def instrument(self, v) -> dict:
        if v.drums:
            return self.font_drums(v) if _plays_fonts(v.source) else self.kit(v)
        if v.model:
            return self.model(v)
        if _plays_fonts(v.source):
            return self.font(v, _pairs({**self.desk.base(v.source), **v.sound}))
        return self.recording(v) if v.source else self.synth(v)

    def bring(self, path: str) -> str:
        """Has a recording go along with the set, and says where it'll be."""
        path = self.desk.app.resolve(path)
        self.files.append(path)
        return f"{self.folder}/{self.place(path)}"

    def font(self, v, values: list) -> dict:
        s = v.source
        return {"kind": "font", "path": self.shelve(self.desk.app.resolve(s["path"])), "preset": s["preset"], "name": s["name"],
                "values": values}

    def font_drums(self, v) -> dict:
        def turned(sound):
            return {k: x for k, x in sound.items() if x != self.desk.kit_specs[k].default}

        if turned(v.sound) != turned(kits.kit(kits.KITS[0][0])):
            self.lost.add(f"what's been turned on {v.name}")
        return self.font(v, [])

    def kit(self, v) -> dict:
        if v.source:
            self.lost.add(f"{v.name}'s recordings")
        out = {"kind": "kit", "values": [[k if k == "volume" else _pad(k), x] for k, x in sorted(v.sound.items())]}
        if v.name in self.desk.tapes.kits:
            out["name"] = v.name
        return out

    def model(self, v) -> dict:
        base = self.desk.base(v.source)
        out = {"kind": "model", "model": v.model}
        if v.source.get("sound"):
            out["values"] = _pairs({k: x for k, x in v.sound.items() if x != base.get(k)})
            out["sound"] = v.source["sound"]
        else:                                 # it says how loud it is, as the DAW's own do
            out["values"] = _pairs({**base, **v.sound})
        given = [{**g, "path": self.bring(g["path"])} for g in models.given(v.source)]
        if given:
            out["samples"] = given
        return out

    def recording(self, v) -> dict:
        source = v.source
        theirs = source["kind"] in ("font", "akai")          # not something Prismo has: its notes go, to a piano of its own
        if theirs:
            self.lost.add(f"{v.name}'s sound")
        out = {"kind": "sampler", "instrument": "Keys" if theirs else source.get("name") or v.name,
               "values": [] if v.akai else _pairs(v.sound)}
        if source["kind"] == "mine":
            out["sample"] = {"path": self.bring(source["path"]), "note": source.get("note", 60), "hold": bool(source.get("hold")),
                             "chops": list(source.get("chops") or [])}
        return out

    def synth(self, v) -> dict:
        out = {"kind": "prism", "patch": None, "values": _pairs(v.sound)}
        if v.tables[0]:
            out["drawn"] = v.tables[0]
        if any(v.tables[1:3]):
            out["others"] = list(v.tables[1:3])
        out.update(tables.rest(v.tables))
        for g in out.get("samples", []):
            if self.desk.app.resolve(g["path"]).is_file():                # (one that isn't is still where the set said)
                g["path"] = self.bring(g["path"])
        return out


def build(desk, folder: str = RECORDINGS, place=lambda f: f.name, shelve=str) -> tuple:
    """(the set as a dict, [what it couldn't carry], [the recordings it plays, to go in `folder` beside it])."""
    w = Writer(desk, folder, place, shelve)
    return w.document(), sorted(w.lost), w.files


def save(desk, path) -> tuple:
    """Put the song in a file, with its recordings beside it: (where, [what it couldn't carry])."""
    return ready(desk, path)()


def ready(desk, path):
    """The same in two halves, for when it's long: this takes the song as it is now, and what it gives back writes it,
    which can be on another thread."""
    path = Path(path)

    def shelve(f):
        try:
            return tapes.bring_instrument(f, path.parent / SHELF).relative_to(path.parent).as_posix()
        except (FileNotFoundError, ValueError):  # it's gone, or damaged: the set says where it was
            return str(f)
    doc, lost, _files = build(desk, RECORDINGS, lambda f: tapes.bring(f, path.parent / RECORDINGS).name, shelve)
    came = desk.past_dir, desk.past, desk.past_from

    def write() -> tuple:
        before = past.find(*came)
        part = path.with_name(f".{path.name}.part")      # what came before may be in the very file this goes over
        try:
            with part.open("wb") as out:
                text = json.dumps(doc).encode()
                if before:
                    out.write(text[:-1] + past.MARK[:-1])
                    past.add(out, *before)
                else:
                    out.write(text)
            part.replace(path)
        finally:
            part.unlink(missing_ok=True)
        return path, [*lost, "its history"] if came[1] and not before else lost
    return write
