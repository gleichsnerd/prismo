# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""A Prismo set opened here: its notes on the nearest steps, its time cut into parts, its sounds,
its faders. What was made here comes back as it was.
"""
from __future__ import annotations

import json
import math
import re
from pathlib import Path

import effects
import kits
import models
import past
import tables
import tapes
from band import PATTERNS, SYNTHS
from dials import PUMP
from player import SCALES
from prismo_set import DUCK_BY, DUCK_FROM, RECORDINGS, SHELF, SILENT, VERSION
from studio import WAVE, library

from pocketry.audio.sequencing.sequencer import SongEntry, Step
from pocketry.prismo.instruments import GM_PADS

STEP, LONG = .25, 64                 # a step's beats, and the most a pattern has
# Which pad plays a key of General MIDI's drums that none has: the nearest thing to it
NEAR = {41: 45, 43: 45, 48: 47, 52: 49, 53: 51, 54: 70, 55: 49, 57: 49, 59: 51, 69: 70, 82: 70}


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
    for at in [folder / said, *(folder / d / said.name for d in (SHELF, RECORDINGS, "")),
               *(folder.joinpath(*parts[-n:]) for n in range(2, min(5, len(parts)) + 1))]:
        if at.is_file():
            return at
    return None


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


def _within(x, lo: float, hi: float) -> float:
    return max(lo, min(hi, float(x)))


def _clips(t: dict) -> list:
    return t.get("clips") or []


def _devices(t: dict) -> list:
    return t.get("devices") or []


def _has_notes(t: dict) -> bool:
    return any(c.get("notes") for c in _clips(t))


def _duck(t: dict) -> float:
    """How many dB a set's track makes room for the kick by."""
    for d in _devices(t):
        if d["kind"] == "compressor" and d.get("sidechain") and d.get("on", True) and d.get("params"):
            return min(PUMP, max(0.0, (DUCK_FROM - d["params"][0]) / DUCK_BY))
    return 0.0


def _key_of(keys: list) -> tuple | None:
    """(key, scale) most of the notes are in, minor or major."""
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


class Reader:
    """Puts a set's document in the desk's hands. What can't come is in `lost`."""

    def __init__(self, desk, doc: dict, folder: Path):
        self.desk, self.doc, self.folder = desk, doc, folder
        self.lost: set = set()
        self.kit_from = None             # the file the drums play from, if they do
        play = [t for t in doc["tracks"] if t.get("kind", "instrument") == "instrument" and t.get("instrument")]
        self.drums, self.synths = self._choose(play)
        self.returns = {t["id"]: ("send_a" if any(d["kind"] == effects.DELAY for d in _devices(t)) else "send_b")
                        for t in doc["tracks"] if t.get("kind") == "return"}

    def _choose(self, play: list) -> tuple:
        """(the tracks that are the drums here, the ones that play the synths' tracks)."""
        if any(t.get("kind") == "audio" and t.get("clips") for t in self.doc["tracks"]):
            self.lost.add("audio tracks")
        if any(t.get("shift") for t in self.doc["tracks"]):
            self.lost.add("tracks played early or late")
        drums = [t for t in play if t["instrument"]["kind"] == "kit"]
        if not any(map(_has_notes, drums)):
            # Then the first of those from a file are the drums here, on the pads; any others are on tracks of their own.
            def file_of(t):
                return t["instrument"].get("path"), t["instrument"].get("preset")

            filed = [t for t in play if _is_drums(t["instrument"]) and _has_notes(t)]
            self.kit_from = self._font(filed[0]["instrument"]) if filed else None
            if self.kit_from:
                drums = [t for t in filed if file_of(t) == file_of(filed[0])]
        ours = {id(t) for t in drums}
        synths = [t for t in play if t["instrument"]["kind"] != "kit" and id(t) not in ours and _has_notes(t)]
        if len(synths) > SYNTHS:
            self.lost.add(f"{len(synths) - SYNTHS} of its tracks")
        ends = [c["start"] + c["length"] for t in play for c in _clips(t) if c.get("notes")]
        if not ends:
            raise ValueError("there are no notes in it")
        self.end = math.ceil(max(ends) / 4 - 1e-6) * 4.0
        self.cuts = _cuts(self.doc, self.end)
        return drums, synths[:SYNTHS]

    def open(self) -> None:
        desk, seq = self.desk, self.desk.seq
        desk.fresh()
        with desk.app.history.paused(), seq._lock:
            desk.music.set_bpm(float(self.doc.get("tempo", 120)))
            seq.swing = 50 + 25 * _within(self.doc.get("swing", 0), 0.0, 1.0)
            if self.doc.get("tempo_changes"):
                self.lost.add("its changes of tempo")
            self._effects()
            self._pumps()
            song = [SongEntry({t.name: 0 for t in seq.tracks}, 1) for _ in self.cuts]
            for voice, tracks in [(desk.voices[0], self.drums), *((desk.voices[k + 1], [t]) for k, t in enumerate(self.synths))]:
                if tracks:
                    self._faders(voice, tracks)
                    self._sound(voice, tracks)
                    self._patterns(voice, self._notes(voice, tracks), self._automation(voice, tracks), song)
            seq.song = self._repeated(song)
            desk.part, desk.row, desk.col = 0, 0, 1
            desk.view = WAVE
            key = _key_of([n["key"] for t in self.synths for c in _clips(t) for n in c.get("notes") or []])
            if key:
                desk.key, desk.scale = key
        desk.view = desk.views()[0]
        desk.sync()
        desk.settle()

    # -- the mixer ---------------------------------------------------------------------------
    def _effects(self) -> None:
        desk, master = self.desk, self.doc.get("master") or {}
        for t in self.doc["tracks"]:
            if t.get("kind") == "return":
                for kind in self._take(t, (effects.DELAY, effects.HALL)):
                    desk.params.set(f"{effects.SLOTS[kind]}_bus.level", _within(t.get("volume", 0), -70.0, 6.0))
        if effects.GLUE not in self._take(master, (effects.GLUE, effects.LIMITER)):
            effects.unglued(desk.params)

    def _take(self, t: dict, kinds: tuple) -> list:
        """Has the effects here set as a track's are. Returns which."""
        on = [d for d in _devices(t) if d["kind"] in kinds and d.get("on", True)]
        for d in on:
            effects.take(self.desk, d["kind"], d.get("params") or [])
        return [d["kind"] for d in on]

    def _pumps(self) -> None:
        """How far the tracks and the room make room for the kick."""
        desk, prm = self.desk, self.desk.params
        room = max([_duck(t) for t in self.doc["tracks"] if self.returns.get(t.get("id")) == "send_b"], default=0.0)
        pumps = {"room_bus": room, **{desk.voices[k + 1].strips[0]: _duck(t) for k, t in enumerate(self.synths)}}
        desk.set_pump(min(1.0, max(room / .7, *pumps.values()) / PUMP))
        for strip, amount in pumps.items():          # each by its own compressor
            prm.set(f"{strip}.duck", amount)
            prm.set(f"{strip}.duck_from", 8 if amount else 0)

    def _faders(self, voice, tracks: list) -> None:
        prm = self.desk.params
        for t in tracks:
            strips = voice.strips
            if voice.drums and len(tracks) > 1:           # the kick has a track and a strip of its own
                strips = [voice.strips[1] if t["name"] == "Kick" else voice.strips[0]]
            for s in strips:
                prm.set(f"{s}.level", _within(t.get("volume", 0), -70.0, 6.0))
                prm.set(f"{s}.pan", _within(t.get("pan", 0), -1.0, 1.0))
                prm.set(f"{s}.mute", float(bool(t.get("mute"))))
                prm.set(f"{s}.solo", float(bool(t.get("solo"))))
                for send in ("send_a", "send_b"):
                    db = max([x["level"] for x in t.get("sends") or [] if self.returns.get(x["to"]) == send], default=SILENT)
                    prm.set(f"{s}.{send}", 0.0 if db <= SILENT + .5 else min(1.0, 10 ** (db / 20)))

    # -- sounds ------------------------------------------------------------------------------
    def _sound(self, voice, tracks: list) -> None:
        desk = self.desk
        if not voice.drums:
            values, source, name, group = self._instrument(voice, tracks[0])
            own = self._tables(tracks[0]) if tracks[0]["instrument"]["kind"] == "prism" else tables.NONE
            desk.put_state(voice, (values, name, group, False, source, own))
            voice.octave = desk.octave_for(group, name, voice, source)
        elif self.kit_from:
            f = self.kit_from
            desk.put_state(voice, (kits.kit(kits.KITS[0][0]), f["name"], Path(f["path"]).stem, False, f, tables.NONE))
        else:
            i = max(tracks, key=lambda t: len(t["instrument"].get("values") or []))["instrument"]
            values = {("p" + k[3:].replace(".", "_", 1)) if k.startswith("pad") else k: float(x) for k, x in i.get("values") or []}
            known = i.get("name") in dict(kits.KITS)
            voice.name, voice.group, voice.edited = i["name"] if known else "Its own", "Drums", False
            values = {**(kits.kit(i["name"]) if known else {}), **values}
            desk.put_sound(voice, {k: x for k, x in values.items() if k in desk.kit_specs and x != desk.kit_specs[k].default})

    def _instrument(self, voice, t: dict) -> tuple:
        """(values, source, name, group) for one of the set's tracks."""
        i = t["instrument"]
        values = {k: float(x) for k, x in i.get("values") or []}
        got = None
        if i["kind"] == "prism":
            got = self._synth(t, values)
        elif i["kind"] == "model" and models.known(i):
            got = self._model(t, values)
        elif i["kind"] == "font":
            got = self._font_sound(voice, i, values)
        elif i["kind"] == "sampler":
            got = self._recording(i, values)
        if got:
            return got
        self.lost.add(f"{t['name']}'s sound")
        group, name = "Keys", "Glass keys"
        return self.desk.sound_of(next(s for s in self.desk.all_sounds() if s[1] == name))[0], None, name, group

    def _synth(self, t: dict, values: dict) -> tuple:
        desk, patch, base = self.desk, t["instrument"].get("patch"), {}
        if patch:
            factory = next((p for p in desk.audio.presets.list("prism") if p.factory and p.name == patch), None)
            found = ("", "", factory) if factory else next((s for s in library() if s[1] == patch), None)
            if found is None:
                self.lost.add(f"{patch}'s sound")
            else:
                base = dict(desk.values_of(found))
                if self.doc.get("version", 0) > 2 and patch in models.LEVELS:      # since then the DAW has them all as loud as each other
                    base["out_gain"] = desk.studio.at(base, "out_gain") + models.LEVELS[patch]
        return desk.studio.clean({**base, **values}), None, t["name"], "Prismo"

    def _model(self, t: dict, values: dict) -> tuple:
        i = t["instrument"]
        ours = models.MODELS[i["model"]]
        source = {"kind": "model", "model": i["model"], "sound": i.get("sound")}
        if source["sound"] and source["sound"] not in ours["sounds"]:
            self.lost.add(f"{source['sound']}'s sound")
            source["sound"] = None
        have = [{**g, "path": path} for g in models.given(i) if (path := self._bring(g["path"]))]
        source = models.with_given(source, have)
        values = _held({**models.base(source), **values}, self.desk.model_specs[i["model"]])
        return values, source, source["sound"] or t["name"], ours["group"]

    def _font_sound(self, voice, i: dict, values: dict) -> tuple | None:
        source = self._font(i)
        if source is None:
            return None
        values = {k: x for k, x in values.items() if k != "polyphony"}      # (its own: it has less to give)
        values = _held({**self.desk.base(source), **values}, self.desk._specs(voice, source))
        return values, source, source["name"], Path(source["path"]).stem

    def _recording(self, i: dict, values: dict) -> tuple | None:
        base, sample = self.desk.tapes.base, i.get("sample")
        if sample and sample.get("path") and not sample.get("zones"):
            path = self._bring(sample["path"])
            if path is None:
                return None
            source = {"kind": "mine", "path": path, "note": float(sample.get("note", 60)), "hold": bool(sample.get("hold")),
                      "chops": [float(x) for x in sample.get("chops") or []]}
            return {**base(source), **values}, source, Path(sample["path"]).stem, "Recording"
        if i.get("instrument") in self.desk.tapes.real:
            source = {"kind": "real", "name": i["instrument"]}
            return {**base(source), **values}, source, i["instrument"], "Real"
        return None

    def _bring(self, said: str) -> str | None:
        """Has one of the set's recordings among the ones here, and says where it is."""
        path = self.folder / said                    # (or where it says, when that's all the way from the top)
        if not path.is_file():
            self.lost.add(path.name)
            return None
        app = self.desk.app
        return app.relative(tapes.bring(path, app.user_dir / "recordings"))

    def _font(self, i: dict) -> dict | None:
        """The source of one of the set's sounds from a file, if it's to be had. From now on it's among the sounds here."""
        desk, path = self.desk, _find(i.get("path", ""), self.folder)
        if path is None:
            return None
        preset, name = str(i.get("preset", "")), i.get("name") or path.stem
        try:
            if preset not in [c.id for c in desk.tapes.inside(path)]:
                if path.suffix.lower() != ".sfz":
                    return None
                if preset:                                   # the file's changed since: it's played as it begins
                    self.lost.add(f"{name}'s way of playing")
                    preset = ""
            desk.shelve(path)
        except (OSError, ValueError):
            return None
        return {"kind": "font", "path": desk.app.relative(path), "preset": preset, "name": name}

    def _tables(self, t: dict) -> tuple:
        """The wavetables of one of the set's synth tracks, and what else its sound has that's only kept here."""
        i = t["instrument"]
        others = i.get("others")
        said = [i.get("drawn"), *(others if isinstance(others, list) else [])][:3]
        got = tables.clean(said)
        if any(a and not b for a, b in zip(said, got)):
            self.lost.add(f"one of {t['name']}'s wavetables")
        more = tables.rest(tables.with_rest(got, i))
        for g in more.get("samples", []):
            g["path"] = self._bring(g["path"]) or g["path"]
        return tables.with_rest(got, more)

    # -- what's played -----------------------------------------------------------------------
    def _automation(self, voice, tracks: list) -> dict:
        """{control: (points, whether they're decibels)}."""
        out = {}
        for a in (a for t in tracks for a in t.get("automation") or [] if a.get("on", True) and a.get("points")):
            g = a["target"]
            pid = self._control(voice, g)
            if pid in self.desk.params:
                out[pid] = (a["points"], g["of"] == "send")
            else:
                self.lost.add("some of what's automated")
        return out

    def _control(self, voice, target: dict) -> str | None:
        """What's called here what a lane of the set's moves."""
        if target["of"] == "send" and target["to"] in self.returns:
            return f"{voice.strips[0]}.{self.returns[target['to']]}"
        if target["of"] != "instrument":
            return None
        if not voice.drums:
            return f"{voice.slot}.{target['id']}"
        if not target["id"].startswith("pad"):
            return None
        pad, _, what = target["id"][3:].partition(".")
        return f"{'kick' if int(pad) == 1 else 'kit'}.p{int(pad)}_{what}"

    def _notes(self, voice, tracks: list) -> list:
        """What the tracks play, each note at its beat of the song, and on the pads if they're the drums."""
        notes = [{**n, "start": n["start"] + c["start"]} for t in tracks for c in _clips(t) if not c.get("mute")
                 for n in c.get("notes") or [] if n["start"] < c["length"]]
        if not (voice.drums and self.kit_from):
            return notes
        pads = {key: kits.FIRST + n for n, key in enumerate(GM_PADS)}
        there = [{**n, "key": pads[NEAR.get(n["key"], n["key"])]} for n in notes if NEAR.get(n["key"], n["key"]) in pads]
        if len(there) < len(notes):
            self.lost.add(f"some of {voice.name}'s drums")
        return there

    def _patterns(self, voice, notes: list, lanes: dict, song: list) -> None:
        """Puts the notes of each part in a pattern, or has it play one that's the same already."""
        seen: dict = {}
        for entry, start, end in zip(song, self.cuts, [*self.cuts[1:], self.end]):
            count = max(1, round((end - start) / STEP))
            steps = _steps([n for n in notes if start - STEP / 2 <= n["start"] < end - STEP / 2], start, count, voice.drums)
            self._lock(voice, steps, lanes, start)
            like = json.dumps([count, sorted((k, st.to_dict()) for k, st in steps.items())], sort_keys=True)
            p = seen.get(like)
            if p is None:
                p = len(seen) + (1 if steps and not voice.drums else 0) if steps or voice.drums else 0
                if p < PATTERNS:
                    seen[like] = p
                    for n, t in enumerate(voice.lanes):
                        t._patterns[p] = [steps.get((n, i), Step()) for i in range(LONG)]
                        t._lengths[p] = count
                else:
                    self.lost.add(f"some of {voice.name}'s parts")
                    p = PATTERNS - 1
            for t in voice.lanes:
                entry.patterns[t.name] = p

    def _lock(self, voice, steps: dict, lanes: dict, start: float) -> None:
        """Gives each step what the automation has its controls at in its middle, where that's another place."""
        for (lane, i), st in steps.items():
            for pid, (points, decibels) in lanes.items():
                if voice.drums and f"p{lane + 1}_" not in pid:
                    continue
                x = _value_at(points, start + (i + .5) * STEP)
                if decibels:
                    x = 10 ** (x / 20) if x > SILENT + .5 else 0.0
                param = self.desk.params[pid]
                if abs(x - param.value) > .01 * (param.spec.max - param.spec.min) ** .5:
                    st.locks[pid] = _within(x, param.spec.min, param.spec.max)

    def _repeated(self, song: list) -> list:
        """The same part again and again is one part, some times."""
        out: list = []
        for entry, start, end in zip(song, self.cuts, [*self.cuts[1:], self.end]):
            last, long = out[-1] if out else (None, 0)
            if last and last.patterns == entry.patterns and long == end - start and last.repeats < 16:
                last.repeats += 1
            else:
                out.append((entry, end - start))
        return [entry for entry, _long in out]


def _held(values: dict, specs: dict) -> dict:
    """The values that are among these controls, inside what they go to."""
    return {k: min(specs[k].max, max(specs[k].min, x)) for k, x in values.items() if k in specs}


def read(desk, path) -> list:
    """Open a set here. Returns what couldn't come."""
    path = Path(path)
    text, at = past.split(path)
    doc = json.loads(text)
    if at is not None and isinstance(doc, dict) and "tracks" not in doc:       # somebody's put it in another order
        if path.stat().st_size > past.BIG:
            raise ValueError("it's too big for here")
        at, doc = None, json.loads(path.read_text())
    if isinstance(doc, dict) and doc.get("version", 0) > VERSION:
        raise ValueError("it's from a newer Prismo")
    if not isinstance(doc, dict) or not isinstance(doc.get("tracks"), list):
        raise ValueError("it isn't a set")
    r = Reader(desk, doc, path.parent)
    r.open()
    history, desk.past, desk.past_from = doc.get("history"), None, None
    try:
        if at is not None:
            desk.past, desk.past_from = past.put_by(desk.past_dir, path, at), str(path.resolve())
        elif isinstance(history, dict) and history:
            desk.past = past.put_by_read(desk.past_dir, history)
    except OSError:                       # no room for it: the song's here all the same
        r.lost.add("its history")
    return sorted(r.lost)
