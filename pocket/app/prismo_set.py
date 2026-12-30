# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""A song as a Prismo set (a .prismo file, see docs/set-format.md there): the
same engines play it in the DAW, so it opens sounding as it did, laid out on
the Timeline to carry on with. Tracks become tracks, parts clips and markers,
a step's own controls automation; the echo and the room are returns, and
what makes room for the kick is a compressor listening to it.
"""
from __future__ import annotations

import json
import math
import re
from pathlib import Path

import effects
import kits
import models
import tables
import tapes
from desk import PUMP
from studio import WAVE, library

from pocketry.audio.sequencing.sequencer import PATTERN_NAMES, SongEntry, Step
from pocketry.prismo.instruments import GM_PADS


ECHO, ROOM = 90, 91              # the returns' ids
SILENT = -60.0
DUCK_FROM, DUCK_BY = -18.0, .6    # a compressor's threshold, for a track that makes room for the kick by so many dB
VERSION = 3                      # of the format: the newest it reads, and what it writes
SHELF = "Samples"                # where instruments go beside a set, as the DAW has them
# Which pad plays a key of General MIDI's drums that none has: the nearest thing to it
NEAR = {41: 45, 43: 45, 48: 47, 52: 49, 53: 51, 54: 70, 55: 49, 57: 49, 59: 51, 69: 70, 82: 70}


def _db(gain: float) -> float:
    return max(SILENT, 20 * math.log10(max(1e-4, gain)))


def _plays_fonts(source: dict | None) -> bool:
    """Whether a source is one the DAW plays too. (It has no MPC programs.)"""
    return bool(source) and source["kind"] == "font" and Path(source["path"]).suffix.lower() != ".xpm"


def _is_drums(i: dict) -> bool:
    """Whether a file's sound is a drum kit, as the DAW tells."""
    if i.get("kind") != "font":
        return False
    words = re.split(r"[^a-z]+", str(i.get("name", "")).lower())
    return str(i.get("preset", "")).startswith("128:") or \
        Path(i.get("path", "")).suffix.lower() == ".sfz" and bool({"drum", "drums", "drumkit", "kit", "percussion", "perc"} & set(words))


def _find(path: str, folder: Path) -> Path | None:
    """A set's instrument: where it's said to be, or beside the set."""
    said = Path(path)
    parts = [p for p in said.parts if p != said.anchor]
    for at in [folder / said, *(folder / d / said.name for d in (SHELF, "Recordings", "")),
               *(folder.joinpath(*parts[-n:]) for n in range(2, min(5, len(parts)) + 1))]:
        if at.is_file():
            return at
    return None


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


def build(desk, folder: str = "Recordings", place=lambda f: f.name, shelve=str) -> tuple:
    """(the set as a dict, [what it couldn't carry], [the recordings it plays, to go in `folder` beside it]).
    `place` says what each is called there. `shelve` says where a SoundFont or an .sfz is, for the set."""
    seq, prm = desk.seq, desk.params
    ids = iter(range(100, 10 ** 6))
    starts, beat = [], 0.0
    for e in seq.song:
        starts.append(beat)
        beat += seq.entry_beats(e)
    lost, tracks, files = set(), [], []

    def font(v, values):
        s = v.source
        return {"kind": "font", "path": shelve(desk.app.resolve(s["path"])), "preset": s["preset"], "name": s["name"], "values": values}

    def track(tid, name, color, kind, instrument, strip, clips, automation=(), devices=()):
        val = lambda what: prm[f"{strip}.{what}"].value              # noqa: E731
        eq = [val(w) for w in ("eq_low", "eq_mid", "eq_high")]
        chain = []
        if any(abs(x) > .05 for x in eq):       # the strip's bells and shelves aren't quite Prismo's
            lost.add("the exact tone controls")
            chain.append({"id": next(ids), "kind": "eq", "on": True,
                          "params": [1.0, .26, .5 + eq[0] / 48, .3, .87, .5 + eq[2] / 48, .3]})
        return {"id": tid, "name": name, "color": color, "kind": kind, "instrument": instrument, "devices": chain + list(devices),
                "volume": round(max(SILENT, val("level")), 2), "pan": round(val("pan"), 3), "mute": val("mute") > .5,
                "solo": kind == "instrument" and val("solo") > .5, "arm": False,
                "sends": [] if kind != "instrument" else
                [{"to": to, "level": round(_db(val(w)), 2), "pre": False} for to, w in ((ECHO, "send_a"), (ROOM, "send_b"))],
                "clips": clips, "automation": list(automation), "folded": False}

    def ducked(strip):
        amount = prm[f"{strip}.duck"].value if prm[f"{strip}.duck_from"].value > .5 else 0
        if amount < .3:
            return []
        return [{"id": next(ids), "kind": "compressor", "on": True, "sidechain": 1,
                 "params": [DUCK_FROM - amount * DUCK_BY, 3.0, .5, prm[f"{strip}.duck_release"].value, 6.0, 0.0, 1.0]}]

    for v in desk.voices:
        for part_of in (("Kick", v.lanes[:1], "kick_ch"), (f"{v.name} drums", v.lanes[1:], "kit_ch")) if v.drums else \
                ((v.name, v.lanes, v.strips[0]),):
            name, lanes, strip = part_of
            tid = 1 if name == "Kick" and v.drums else v.i + 2
            clips, moves = [], {}
            for k, e in enumerate(seq.song):
                notes = []
                for lane in lanes:
                    got, locks = notes_of(desk, v, lane, k, starts[k])
                    notes += got
                    for pid, a, b, x in locks:
                        moves.setdefault(pid, []).append((starts[k] + a, starts[k] + b, x))
                    if lane.humanize:
                        lost.add("looseness")
                if v.drums and _plays_fonts(v.source):       # its own keys, not the pads'
                    notes = [{**n, "key": GM_PADS[n["key"] - kits.FIRST]} for n in notes]
                if notes:
                    clips.append({"id": next(ids), "name": f"{k + 1} {'ABCDEFGHIJKLMNOP'[desk.pattern_of(v, k)]}", "start": starts[k],
                                  "length": seq.entry_beats(e), "notes": sorted(notes, key=lambda n: (n["start"], n["key"])), "mute": False})
            auto = []
            for pid, m in moves.items():
                slot, _, what = pid.partition(".")
                if v.akai and slot == v.slot:
                    continue
                if v.drums and _plays_fonts(v.source) and what not in ("send_a", "send_b"):
                    lost.add("some of what's automated")
                    continue
                if what in ("send_a", "send_b"):
                    auto.append(_lane({"of": "send", "to": ECHO if what == "send_a" else ROOM}, _db(prm[pid].value), [(a, b, _db(x)) for a, b, x in m]))
                else:
                    target = f"pad{what[1:].replace('_', '.', 1)}" if v.drums else what
                    auto.append(_lane({"of": "instrument", "id": target}, prm[pid].value, m))
            if v.fx:
                lost.add(v.fx["name"])
            if v.drums and _plays_fonts(v.source):
                instrument = font(v, [])
                was = {k: x for k, x in kits.kit(kits.KITS[0][0]).items() if x != desk.kit_specs[k].default}
                if {k: x for k, x in v.sound.items() if x != desk.kit_specs[k].default} != was:
                    lost.add(f"what's been turned on {v.name}")
            elif v.drums:
                if v.source:
                    lost.add(f"{v.name}'s recordings")
                values = [[k if k == "volume" else f"pad{k[1:].replace('_', '.', 1)}", x] for k, x in sorted(v.sound.items())]
                instrument = {"kind": "kit", "values": values, **({"name": v.name} if v.name in desk.tapes.kits else {})}
            elif v.model:
                base = desk.base(v.source)
                instrument = {"kind": "model", "model": v.model, "values": [[k, x] for k, x in sorted(v.sound.items()) if x != base.get(k)]}
                if v.source.get("sound"):
                    instrument["sound"] = v.source["sound"]
                else:                                 # it says how loud it is, as the DAW's own do
                    instrument["values"] = [[k, x] for k, x in sorted({**base, **v.sound}.items())]
                for g in models.given(v.source):
                    path = desk.app.resolve(g["path"])
                    files.append(path)
                    instrument.setdefault("samples", []).append({**g, "path": f"{folder}/{place(path)}"})
            elif _plays_fonts(v.source):
                instrument = font(v, [[k, x] for k, x in sorted({**desk.base(v.source), **v.sound}.items())])
            elif v.source:
                values = [] if v.akai else [[k, x] for k, x in sorted(v.sound.items())]
                if v.source["kind"] in ("font", "akai"):          # not something Prismo has: its notes go, to a piano of its own
                    lost.add(f"{v.name}'s sound")
                instrument = {"kind": "sampler", "instrument": "Keys" if v.source["kind"] in ("font", "akai") else v.source.get("name") or v.name, "values": values}
                if v.source["kind"] == "mine":
                    path = desk.app.resolve(v.source["path"])
                    files.append(path)
                    instrument["sample"] = {"path": f"{folder}/{place(path)}", "note": v.source.get("note", 60), "hold": bool(v.source.get("hold")),
                                            "chops": list(v.source.get("chops") or [])}
            else:
                instrument = {"kind": "prism", "patch": None, "values": [[k, x] for k, x in sorted(v.sound.items())]}
                if v.tables[0]:
                    instrument["drawn"] = v.tables[0]
                if any(v.tables[1:3]):
                    instrument["others"] = list(v.tables[1:3])
                instrument.update(tables.rest(v.tables))
                for g in instrument.get("samples", []):
                    path = desk.app.resolve(g["path"])
                    if path.is_file():                # (one that isn't is still where the set said)
                        files.append(path)
                        g["path"] = f"{folder}/{place(path)}"
            tracks.append(track(tid, name, v.i, "instrument", instrument, strip, clips, auto, [] if v.drums else ducked(strip)))
    ours = lambda kind: {"id": next(ids), "kind": kind, "on": True, "params": effects.device(desk, kind)}      # noqa: E731
    none = {"kind": "kit", "values": []}
    tracks.append(track(ECHO, "Echo", 5, "return", none, "echo_bus", [], devices=[ours(effects.DELAY)]))
    tracks.append(track(ROOM, "Room", 6, "return", none, "room_bus", [], devices=[ours(effects.HALL), *ducked("room_bus")]))
    glue = [ours(effects.GLUE), ours(effects.LIMITER)]
    master = {"id": 0, "name": "Master", "color": 0, "kind": "master", "instrument": none, "devices": glue, "volume": 0.0, "pan": 0.0,
              "mute": False, "solo": False, "arm": False, "sends": [], "clips": [], "automation": [], "folded": False}
    return {"version": VERSION, "name": desk.app.project_name, "tempo": desk.music.transport.bpm, "beats_per_bar": 4, "tempo_changes": [],
            "meters": [], "markers": [{"beat": s, "name": f"Part {k + 1}"} for k, s in enumerate(starts)], "swing": 0.0,
            "loop_start": 0.0, "loop_end": beat, "looping": False, "metronome": False, "count_in": 0, "punch": False,
            "tracks": tracks, "master": master, "sounds": [], "next_id": next(ids), "snap": 1.0}, sorted(lost), files


def save(desk, path) -> tuple:
    path = Path(path)
    folder = "Recordings"                # where Prismo looks, beside a set

    def shelve(f):
        try:
            return tapes.bring_instrument(f, path.parent / SHELF).relative_to(path.parent).as_posix()
        except (FileNotFoundError, ValueError):  # it's gone, or damaged: the set says where it was
            return str(f)
    doc, lost, _files = build(desk, folder, lambda f: tapes.bring(f, path.parent / folder).name, shelve)
    path.write_text(json.dumps(doc))
    return path, lost


# ---- and back -----------------------------------------------------------------------------------------
STEP, LONG = .25, 64                 # a step's beats, and the most a pattern has


def _cuts(doc: dict, end: float) -> list:
    """Where the parts begin: at the set's named parts and wherever a clip starts or stops, on the
    bar, and never more than a pattern's four bars apart."""
    bar = 4.0
    at = {0.0, end}
    marks = [m["beat"] for m in doc.get("markers") or []]
    if marks:
        at |= set(marks)
    else:
        for t in doc["tracks"]:
            for c in t.get("clips") or []:
                if c.get("notes"):
                    at |= {c["start"], c["start"] + c["length"]}
    at = sorted({min(end, max(0.0, round(x / bar) * bar)) for x in at} | {0.0, end})
    out = []
    for a, b in zip(at, at[1:]):
        while b - a > LONG * STEP + 1e-6:
            out.append(a)
            a += LONG * STEP
        out.append(a)
    return out


def _value_at(points: list, beat: float) -> float:
    if beat <= points[0]["beat"]:
        return points[0]["value"]
    for p, q in zip(points, points[1:]):
        if beat < q["beat"]:
            wide = q["beat"] - p["beat"]
            return p["value"] + (q["value"] - p["value"]) * (0 if wide <= 0 else (beat - p["beat"]) / wide)
    return points[-1]["value"]


def _steps(notes: list, start: float, count: int, drums: bool) -> dict:
    """{(lane, step): Step} of the notes in a part, each on the nearest step."""
    out: dict = {}
    for n in sorted(notes, key=lambda n: (n["start"], n["key"])):
        i = int((n["start"] - start) / STEP + .5)
        lane = 0
        if drums:
            lane = n["key"] - kits.FIRST
            if not 0 <= lane < 16:
                continue
        if not 0 <= i < count:
            continue
        gate = max(.1, n["length"] / STEP)
        st = out.get((lane, i))
        if st is None:
            st = out[(lane, i)] = Step(True, [], n.get("velocity", .8), round(gate, 2) if gate < .95 else float(min(LONG, round(gate))),
                                       n.get("chance", 1.0))
            off = (n["start"] - start) / STEP - i
            if abs(off) > .04:
                st.offset = round(max(-.45, min(.45, off)), 3)
            bend = ((n.get("touch") or {}).get("bend")) or []
            if bend and abs(bend[0]["value"]) >= .5:
                st.comps["bend"] = float(max(-12, min(12, round(bend[0]["value"]))))
            late = [p["value"] for p in bend if p["beat"] > min(STEP, n["length"] / 2)]
            if late and max(late) > .04 and min(late) < -.04:
                st.comps["vibrato"] = round(min(2.0, max(map(abs, late))), 2)
        elif n["start"] - start > (i + .3) * STEP and n["key"] in st.notes:      # the same again within the step
            st.comps["repeat"] = float(min(8, st.comps.get("repeat", 1) + 1))
            continue
        if n["key"] not in st.notes:
            st.notes = sorted(st.notes + [n["key"]])
        st.velocity = max(st.velocity, n.get("velocity", .8))
    return out


def _font(desk, i: dict, folder: Path, lost: set) -> dict | None:
    """The source of one of the set's sounds from a file, if it's to be had. From now on it's among the sounds here."""
    path = _find(i.get("path", ""), folder)
    if path is None:
        return None
    preset = str(i.get("preset", ""))
    try:
        if preset not in [c.id for c in desk.tapes.inside(path)]:
            if path.suffix.lower() != ".sfz":
                return None
            if preset:                                   # the file's changed since: it's played as it begins
                lost.add(f"{i.get('name') or path.stem}'s way of playing")
                preset = ""
        desk.shelve(path)
    except (OSError, ValueError):
        return None
    return {"kind": "font", "path": desk.app.relative(path), "preset": preset, "name": i.get("name") or path.stem}


def _tables(desk, t: dict, folder: Path, lost: set) -> tuple:
    """The wavetables of one of the set's synth tracks, and what else its sound has that's only kept here."""
    i = t["instrument"]
    others = i.get("others")
    said = [i.get("drawn"), *(others if isinstance(others, list) else [])][:3]
    got = tables.clean(said)
    if any(a and not b for a, b in zip(said, got)):
        lost.add(f"one of {t['name']}'s wavetables")
    own = tables.with_rest(got, i)
    more = tables.rest(own)
    for g in more.get("samples", []):
        path = Path(g["path"])
        path = path if path.is_absolute() else folder / path
        if path.is_file():
            g["path"] = desk.app.relative(tapes.bring(path, desk.app.user_dir / "recordings"))
        else:
            lost.add(path.name)
    return tables.with_rest(got, more)


def _instrument(desk, voice, t: dict, folder: Path, lost: set, version: int = VERSION) -> tuple:
    """(values, recording, name, group) for one of the set's tracks."""
    i = t["instrument"]
    values = {k: float(x) for k, x in i.get("values") or []}
    if i["kind"] == "prism":
        base, name = {}, t["name"]
        if i.get("patch"):
            found = next((p for p in desk.audio.presets.list("prism") if p.factory and p.name == i["patch"]), None)
            found = ("", "", found) if found else next((s for s in library() if s[1] == i["patch"]), None)
            if found is None:
                lost.add(f"{i['patch']}'s sound")
            else:
                base = dict(desk.values_of(found))
                if version > 2 and i["patch"] in models.LEVELS:      # since then the DAW has them all as loud as each other
                    base["out_gain"] = desk.studio.at(base, "out_gain") + models.LEVELS[i["patch"]]
        return desk.studio.clean({**base, **values}), None, name, "Prismo"
    if models.known({**i, "kind": "model"}) and i["kind"] == "model":
        source = {"kind": "model", "model": i["model"], "sound": i.get("sound")}
        if source["sound"] and source["sound"] not in models.MODELS[i["model"]]["sounds"]:
            lost.add(f"{source['sound']}'s sound")
            source["sound"] = None
        have = []
        for g in models.given(i):
            path = Path(g["path"])
            path = path if path.is_absolute() else folder / path
            if path.is_file():
                have.append({**g, "path": desk.app.relative(tapes.bring(path, desk.app.user_dir / "recordings"))})
            else:
                lost.add(path.name)
        source = models.with_given(source, have)
        specs = desk.model_specs[i["model"]]
        got = {k: min(specs[k].max, max(specs[k].min, x)) for k, x in {**models.base(source), **values}.items() if k in specs}
        return got, source, source["sound"] or t["name"], models.MODELS[i["model"]]["group"]
    if i["kind"] == "font":
        source = _font(desk, i, folder, lost)
        if source:
            specs = desk._specs(voice, source)
            got = {**desk.base(source), **{k: x for k, x in values.items() if k != "polyphony"}}      # (its own: it has less to give)
            return {k: min(specs[k].max, max(specs[k].min, x)) for k, x in got.items() if k in specs}, source, source["name"], \
                Path(source["path"]).stem
    if i["kind"] == "sampler":
        sample = i.get("sample")
        if sample and sample.get("path") and not sample.get("zones"):
            path = Path(sample["path"])
            path = path if path.is_absolute() else folder / path
            if path.is_file():
                source = {"kind": "mine", "path": desk.app.relative(tapes.bring(path, desk.app.user_dir / "recordings")), "note": float(sample.get("note", 60)),
                          "hold": bool(sample.get("hold")), "chops": [float(x) for x in sample.get("chops") or []]}
                return {**desk.tapes.base(source), **values}, source, path.stem, "Recording"
            lost.add(path.name)
        elif i.get("instrument") in desk.tapes.real:
            source = {"kind": "real", "name": i["instrument"]}
            return {**desk.tapes.base(source), **values}, source, i["instrument"], "Real"
    lost.add(f"{t['name']}'s sound")
    group, name = "Keys", "Glass keys"
    return desk.sound_of(next(s for s in desk.all_sounds() if s[1] == name))[0], None, name, group


def _duck(t: dict) -> float:
    """How many dB a set's track makes room for the kick by."""
    for d in t.get("devices") or []:
        if d["kind"] == "compressor" and d.get("sidechain") and d.get("on", True) and d.get("params"):
            return min(PUMP, max(0.0, (DUCK_FROM - d["params"][0]) / DUCK_BY))
    return 0.0


def read(desk, path) -> list:
    """Open a set here: its notes on the nearest steps, its time cut into parts, its sounds, its
    faders. What was made here comes back as it was. Returns what couldn't come."""
    path = Path(path)
    doc = json.loads(path.read_text())
    if not isinstance(doc, dict) or doc.get("version", 0) > VERSION or not isinstance(doc.get("tracks"), list):
        raise ValueError("it's from a newer Prismo" if isinstance(doc, dict) and doc.get("version", 0) > VERSION else "it isn't a set")
    lost: set = set()
    play = [t for t in doc["tracks"] if t.get("kind", "instrument") == "instrument" and t.get("instrument")]
    if any(t.get("kind") == "audio" and t.get("clips") for t in doc["tracks"]):
        lost.add("audio tracks")
    if any(t.get("shift") for t in doc["tracks"]):
        lost.add("tracks played early or late")
    drums = [t for t in play if t["instrument"]["kind"] == "kit"]
    kit_from = None
    if not any(c.get("notes") for t in drums for c in t.get("clips") or []):
        # Then the first of those from a file are the drums here, on the pads; any others are on tracks of their own.
        of = lambda t: (t["instrument"].get("path"), t["instrument"].get("preset"))      # noqa: E731
        kits_ = [t for t in play if _is_drums(t["instrument"]) and any(c.get("notes") for c in t.get("clips") or [])]
        kit_from = _font(desk, kits_[0]["instrument"], path.parent, lost) if kits_ else None
        if kit_from:
            drums = [t for t in kits_ if of(t) == of(kits_[0])]
    ours = {id(t) for t in drums}
    synths = [t for t in play if t["instrument"]["kind"] != "kit" and id(t) not in ours and any(c.get("notes") for c in t.get("clips") or [])]
    if len(synths) > 6:
        lost.add(f"{len(synths) - 6} of its tracks")
        synths = synths[:6]
    lengths = [c["start"] + c["length"] for t in play for c in t.get("clips") or [] if c.get("notes")]
    if not lengths:
        raise ValueError("there are no notes in it")
    end = math.ceil(max(lengths) / 4 - 1e-6) * 4.0
    cuts = _cuts(doc, end)
    returns = {t["id"]: ("send_a" if any(d["kind"] == "delay" for d in t.get("devices") or []) else "send_b")
               for t in doc["tracks"] if t.get("kind") == "return"}
    desk.fresh()
    seq, prm, app = desk.seq, desk.params, desk.app
    with app.history.paused(), seq._lock:
        desk.music.set_bpm(float(doc.get("tempo", 120)))
        seq.swing = 50 + 25 * min(1.0, max(0.0, float(doc.get("swing", 0))))
        if doc.get("tempo_changes"):
            lost.add("its changes of tempo")
        for t, kinds, strip in [(t, (effects.DELAY, effects.HALL), True) for t in doc["tracks"] if t.get("kind") == "return"] + \
                [(doc.get("master") or {}, (effects.GLUE, effects.LIMITER), False)]:
            for d in t.get("devices") or []:
                if d["kind"] in kinds and d.get("on", True):
                    effects.take(desk, d["kind"], d.get("params") or [])
                    if strip:
                        prm.set(f"{effects.SLOTS[d['kind']]}_bus.level", max(-70.0, min(6.0, float(t.get("volume", 0)))))
        if not any(d["kind"] == effects.GLUE and d.get("on", True) for d in (doc.get("master") or {}).get("devices") or []):
            effects.unglued(prm)
        pumps = {"room_bus": max([_duck(t) for t in doc["tracks"] if returns.get(t.get("id")) == "send_b"], default=0.0),
                 **{desk.voices[k + 1].strips[0]: _duck(t) for k, t in enumerate(synths)}}
        desk.set_pump(min(1.0, max(pumps["room_bus"] / .7, *pumps.values()) / PUMP))
        for strip, amount in pumps.items():          # each by its own compressor
            prm.set(f"{strip}.duck", amount)
            prm.set(f"{strip}.duck_from", 8 if amount else 0)
        song = [SongEntry({t.name: 0 for t in seq.tracks}, 1) for _ in cuts]
        for v, from_ in [(desk.voices[0], drums)] + [(desk.voices[k + 1], [t]) for k, t in enumerate(synths)]:
            if not from_:
                continue
            for n, t in enumerate(from_):
                strips = v.strips if len(from_) == 1 else [v.strips[1] if t["name"] == "Kick" else v.strips[0]] if v.drums else v.strips
                for s in strips:
                    prm.set(f"{s}.level", max(-70.0, min(6.0, float(t.get("volume", 0)))))
                    prm.set(f"{s}.pan", max(-1.0, min(1.0, float(t.get("pan", 0)))))
                    prm.set(f"{s}.mute", float(bool(t.get("mute"))))
                    prm.set(f"{s}.solo", float(bool(t.get("solo"))))
                    for what in ("send_a", "send_b"):
                        db = max([x["level"] for x in t.get("sends") or [] if returns.get(x["to"]) == what], default=SILENT)
                        prm.set(f"{s}.{what}", 0.0 if db <= SILENT + .5 else min(1.0, 10 ** (db / 20)))
            if v.drums and kit_from:
                desk.put_state(v, (kits.kit(kits.KITS[0][0]), kit_from["name"], Path(kit_from["path"]).stem, False, kit_from, tables.NONE))
            elif v.drums:
                i = max(from_, key=lambda t: len(t["instrument"].get("values") or []))["instrument"]
                values = {("p" + k[3:].replace(".", "_", 1)) if k.startswith("pad") else k: float(x) for k, x in i.get("values") or []}
                known = i.get("name")
                base = kits.kit(known) if known in dict(kits.KITS) else {}
                v.name, v.group, v.edited = known if known in dict(kits.KITS) else "Its own", "Drums", False
                desk.put_sound(v, {k: x for k, x in {**base, **values}.items() if k in desk.kit_specs and x != desk.kit_specs[k].default})
            else:
                values, source, name, group = _instrument(desk, v, from_[0], path.parent, lost, doc.get("version", 0))
                own = _tables(desk, from_[0], path.parent, lost) if from_[0]["instrument"]["kind"] == "prism" else tables.NONE
                desk.put_state(v, (values, name, group, False, source, own))
                v.octave = desk.octave_for(group, name, v, source)
            lanes = {}
            for a in (a for t in from_ for a in t.get("automation") or [] if a.get("on", True) and a.get("points")):
                g = a["target"]
                pid = None
                if g["of"] == "send" and g["to"] in returns:
                    pid = f"{v.strips[0]}.{returns[g['to']]}"
                elif g["of"] == "instrument" and not v.drums:
                    pid = f"{v.slot}.{g['id']}"
                elif g["of"] == "instrument" and g["id"].startswith("pad"):
                    k = int(g["id"][3:].partition(".")[0])
                    pid = f"{'kick' if k == 1 else 'kit'}.p{k}_{g['id'].partition('.')[2]}"
                if pid in prm:
                    lanes[pid] = (a["points"], g["of"] == "send")
                else:
                    lost.add("some of what's automated")
            notes = [{**n, "start": n["start"] + c["start"]} for t in from_ for c in t.get("clips") or [] if not c.get("mute")
                     for n in c.get("notes") or [] if n["start"] < c["length"]]
            if v.drums and kit_from:
                pads = {key: kits.FIRST + n for n, key in enumerate(GM_PADS)}
                there = [{**n, "key": pads[NEAR.get(n["key"], n["key"])]} for n in notes if NEAR.get(n["key"], n["key"]) in pads]
                if len(there) < len(notes):
                    lost.add(f"some of {v.name}'s drums")
                notes = there
            seen: dict = {}
            for part, (a, b) in enumerate(zip(cuts, cuts[1:] + [end])):
                count = max(1, round((b - a) / STEP))
                got = _steps([n for n in notes if a - STEP / 2 <= n["start"] < b - STEP / 2], a, count, v.drums)
                for (lane, i), st in got.items():
                    for pid, (points, decibels) in lanes.items():
                        if v.drums and f"p{lane + 1}_" not in pid:
                            continue
                        x = _value_at(points, a + (i + .5) * STEP)
                        x = 10 ** (x / 20) if decibels and x > SILENT + .5 else 0.0 if decibels else x
                        if abs(x - prm[pid].value) > .01 * (prm[pid].spec.max - prm[pid].spec.min) ** .5:
                            st.locks[pid] = min(prm[pid].spec.max, max(prm[pid].spec.min, x))
                like = json.dumps([count, sorted((k, st.to_dict()) for k, st in got.items())], sort_keys=True)
                p = seen.get(like)
                if p is None:
                    p = len(seen) + (1 if got else 0) if not v.drums else len(seen)
                    if not got:
                        p = 0 if not v.drums else p
                    if p >= len(PATTERN_NAMES[:16]):
                        lost.add(f"some of {v.name}'s parts")
                        p = 15
                    else:
                        seen[like] = p
                        for n, t in enumerate(v.lanes):
                            t._patterns[p] = [got.get((n, i), Step()) for i in range(64)]
                            t._lengths[p] = count
                for t in v.lanes:
                    song[part].patterns[t.name] = p
        once = []                                    # the same again and again is one part, some times
        for e, a, b in zip(song, cuts, cuts[1:] + [end]):
            if once and once[-1][0].patterns == e.patterns and once[-1][1] == b - a and once[-1][0].repeats < 16:
                once[-1][0].repeats += 1
            else:
                once.append((e, b - a))
        seq.song = [e for e, _l in once]
        desk.part, desk.row, desk.col = 0, 0, 1
        desk.view = WAVE
        key = _key_of([n["key"] for t in synths for c in t.get("clips") or [] for n in c.get("notes") or []])
        if key:
            desk.key, desk.scale = key
    desk.view = desk.views()[0]
    desk.sync()
    desk.settle()
    return sorted(lost)


def _key_of(keys: list) -> tuple | None:
    """(key, scale) most of the notes are in, minor or major."""
    from player import SCALES
    if not keys:
        return None
    names = [s[0] for s in SCALES]
    best = None
    for scale in ("Minor", "Major"):
        steps = SCALES[names.index(scale)][1]
        for root in range(12):
            inside = sum((k - root) % 12 in steps for k in keys) + .3 * sum((k - root) % 12 == 0 for k in keys)
            if best is None or inside > best[0]:
                best = (inside, root, names.index(scale))
    return best[1], best[2]


__all__ = ["build", "save", "read", "notes_of"]
