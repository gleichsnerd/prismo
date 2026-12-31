# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""The desk's sounds: what there is to choose from, what each track has, and what's frozen."""
from __future__ import annotations

import copy
import json
import logging
import math
import random
import shutil
import threading
import time
from pathlib import Path

import akai
import flags
import freeze
import kits
import models
import tables
import tapes
from band import CLOSE, LONGEST, MIX, Voice, letter
from dials import TAPE, TOUCH
from studio import BLEND, LIGHT, MOTION, PLAYER, SHAPE, SPACE, SURPRISE, WAVE, WAVES, shares

from pocketry.audio.sequencing.sequencer import Step
from pocketry.prismo import load_layers, load_zones

log = logging.getLogger("pocketry")
HERE = Path(__file__).resolve().parent
VIEWS = (WAVE, LIGHT, SHAPE, MOTION, SPACE, BLEND, PLAYER)
TAPE_VIEWS = (TAPE, TOUCH, PLAYER)         # what a recording has in their place
OLD = ("prismo-tracks", "prismo-pocket")     # the two apps this one was, whose things it takes in
GROUPS = ("Yours", "Real", "Akai", "Bass", "Keys", "Pad", "Lead", "Pluck", "Effect",
          "Strings", "Wind", "Organ", "Struck", "Animals", "Drone", "Synth")
LOW = ("Upright piano", "Grand piano", "Pipe organ", "Harp", "Saxophone", "Harmonica", "Marimba", "Vibraphone", "Strumstick")
OCTAVES = {"Bass": 2, "Pad": 3, "Keys": 3, "Lead": 4, "Pluck": 3, "Effect": 3, "Akai": 3,
           "Strings": 3, "Wind": 3, "Organ": 3, "Struck": 4, "Animals": 2, "Drone": 2, "Synth": 3}


class DeskSounds:
    """What the desk does with sounds."""

    def take_in(self) -> int:
        """The first time: copies of the sounds and songs kept in Prismo Tracks and Prismo
        Pocket, if they're installed beside this. Those can go then."""
        app, came = self.app, 0
        done = list(app.settings.get("took_in") or [])
        for name in OLD:
            home = HERE.parent / name / "user"
            if name in done or not home.is_dir():
                continue
            for kind, to in (("presets/prism", app.user_dir / "presets" / "prism"), ("projects", app.projects_dir)):
                if kind == "projects" and name != "prismo-tracks":
                    continue                       # Pocket's hold a sound and no song
                for f in sorted((home / kind).glob("*.json")):
                    if f.name.startswith(".") or "autosave" in f.name or (to / f.name).exists():
                        continue
                    to.mkdir(parents=True, exist_ok=True)
                    shutil.copy2(f, to / f.name)
                    came += 1
            done.append(name)
            app.settings["took_in"] = done
        if came:
            app.toast(f"Brought {came} of your sounds and songs across", 5)
        return came

    def all_sounds(self) -> list:
        """[(group, name, values, or a preset)], yours first."""
        yours = [("Yours", p.name, p) for p in self.audio.presets.list("prism") if not p.factory]
        yours += [("Yours", f.stem, f) for f in sorted(self.tape_dir.glob("*.json"))]
        real = [("Real", n, {"source": {"kind": "real", "name": n}}) for n in self.tapes.real]
        real += [("Akai", p.name, {"source": {"kind": "akai", "uid": p.uid, "name": p.name, "program": 0}}) for p in self.rack.all(False) if flags.on(self.app, flags.AKAI)]
        real += [e for f, got in self.tapes.shelf for e in self.from_file(f, got, False)]
        return yours + real + sorted(self.sounds, key=lambda s: GROUPS.index(s[0]))

    def levelled(self, name: str, values: dict) -> dict:
        """One of the DAW's sounds, as loud beside the others as the DAW has it."""
        by = models.LEVELS.get(name)
        return {**values, "out_gain": self.studio.at(values, "out_gain") + by} if by else values

    def from_file(self, path: Path, choices: list, drums: bool) -> list:
        """What a file has for a track, as all_sounds has them. (An .sfz doesn't say if it's drums, so it's for both.)"""
        return [(path.stem, c.name, {"source": {"kind": "font", "path": self.app.relative(path), "preset": c.id, "name": c.name}})
                for c in choices if c.drums == drums or path.suffix.lower() == ".sfz"]

    def all_kits(self) -> list:
        return [("Drums", k[0], None) for k in kits.KITS] + [e for f, got in self.tapes.shelf for e in self.from_file(f, got, True)]

    def look(self) -> None:
        """See what instruments and plugins there are, beside whatever's going on. A new plugin's tried first."""
        def go():
            self.tapes.look(self.shelf_dir, [self.app.resolve(p) for p in self.app.settings.get("instruments") or []])
            bad = self.rack.look()
            for p in bad[:2] if flags.on(self.app, flags.AKAI) else ():
                self.app.toast(f"{p.name} can't be used: {p.wrong}", 6)
            self.version += 1
        self._beside(go)

    def plugin(self, voice: Voice | None = None):
        v = voice or self.voice
        return self.rack.get(v.source["uid"]) if v.akai else None

    @property
    def shelf_dir(self) -> Path:
        return self.app.user_dir / "instruments"

    @property
    def tape_dir(self) -> Path:
        return self.app.user_dir / "presets" / "recorded"

    def specs_of(self, voice: Voice) -> dict:
        return self._specs(voice, voice.source)

    def _specs(self, voice: Voice, source) -> dict:
        if voice.drums:
            return self.kit_specs
        if source is None:
            return self.studio.specs
        return self.model_specs[source["model"]] if source["kind"] == "model" else self.akai_specs if source["kind"] == "akai" else self.tape_specs

    def base(self, source: dict) -> dict:
        """A source's own settings."""
        if source["kind"] == "akai":
            p = self.rack.get(source["uid"])
            return p.values(source.get("program", 0)) if p else {}
        if source["kind"] == "model":
            return models.base(source)
        try:
            return self.tapes.base(source, self.app.resolve)
        except (OSError, ValueError):
            return dict(tapes.BASE)                # (it'll be said when its sound's wanted)

    def tables_of(self, entry) -> tuple:
        """The wavetables one of all_sounds comes with: only yours have any."""
        if isinstance(entry[2], (dict, Path, type(None))):
            return tables.NONE
        try:
            return tables.from_patch(entry[2].read(), entry[2].path.parent, self.app.resolve)
        except (OSError, ValueError):
            return tables.NONE

    def set_tables(self, voice: Voice, three: tuple) -> None:
        """Give a track's synth these wavetables. They're made ready beside the music, and the old ones play till then."""
        if voice.drums or three == voice.tables:
            return
        self.thaw(voice)
        voice.tables, slot = three, f"t{voice.i}"
        if voice.source is None:
            self.audio.loading.add(slot)

        def go():
            engine = self.audio.engine
            with self._handing:                     # what's wanted now, whatever it was when this was asked
                want, at = voice.tables, engine.slot(slot)
                have, prism, rate = dict(self._tabled.get(slot, {})), self.audio.bindings["prism"], float(engine.sample_rate)
                for kind, n, what in tables.changes(have, tables.parts(tables.placed(want, self.app.resolve))):
                    try:
                        if kind == "recording":
                            have.pop((kind, n), None)
                            tables.give_recording(engine, at.index, n, what)
                            have[(kind, n)] = what
                            continue
                        buf, size = tables.packed(kind, n, what)
                        if what and kind != "lfo":
                            (prism.send_wavetable if kind == "wave" else prism.send_morph)(at, tables.OSCS[n], buf, size, rate)
                        else:                       # (cheap: nothing's to be made)
                            engine.load_sample(at.index, buf, size, rate)
                        have[(kind, n)] = what
                    except (OSError, RuntimeError, ValueError, EOFError) as exc:
                        log.warning("%s %d: %s", kind, n, exc)
                        self.app.toast(f"{Path(what[0]).name} can't be read, so it's silent" if kind == "recording" else f"Some of {voice.name} couldn't be loaded", 5)
                self._tabled[slot] = {k: x for k, x in have.items() if x}
            if voice.tables == want:
                self.audio.loading.discard(slot)
                if voice.source is None:
                    if self.when_in:
                        self.when_in()
                    self.when_in = None
            self.version += 1
        self._beside(go)

    def give_table(self, path: Path, o: int) -> None:
        """A wavetable file for one of the track's three waves, which is turned up if it was silent."""
        v = self.voice
        try:
            text = tables.from_file(path)
        except (OSError, ValueError, EOFError) as exc:
            log.warning("wavetable: %s", exc)
            self.app.toast("That isn't a wavetable: its waves are 2048 samples long, end to end" if "wavetable" in str(exc) else "That can't be read", 5)
            return
        sound = v.sound if self.studio.there(v.sound, o) else {**v.sound, f"{tables.OSCS[o]}_level": .5}
        sound = {k: x for k, x in sound.items() if k != f"{tables.OSCS[o]}_type"}      # it may have been playing a recording's grains
        self.become(v, sound, f"to {path.stem}", own=self._with_table(v, o, text))

    def take_table(self, o: int) -> None:
        """The engine's own waves back."""
        self.become(self.voice, self.voice.sound, "a wavetable out", own=self._with_table(self.voice, o, None))

    @staticmethod
    def _with_table(voice: Voice, o: int, text: str | None) -> tuple:
        return (*voice.tables[:o], text, *voice.tables[o + 1:])

    def sound_of(self, entry) -> tuple:
        """(values, a recording or None) of one of all_sounds or all_kits."""
        v = entry[2]
        if v is None:
            return kits.kit(entry[1]), None
        if isinstance(v, dict) and "source" in v and entry in self.all_kits():
            return kits.kit(kits.KITS[0][0]), v["source"]      # recordings, at the levels the real drums have
        if isinstance(v, Path):
            try:
                doc = json.loads(v.read_text())
                specs = self._specs(self.voices[1], doc["source"])
                return {k: float(x) for k, x in doc["values"].items() if k in specs}, doc["source"]
            except (OSError, ValueError, KeyError, TypeError):
                self.app.toast("That sound can't be read")
                return {}, None
        if isinstance(v, dict) and "source" in v:
            return self.base(v["source"]), v["source"]
        return self.values_of(entry), None

    def set_source(self, voice: Voice, source: dict | None) -> None:
        """Point a track at a recording, or back at its synth. The recording's read beside the music."""
        if source == voice.source:
            return
        self.thaw(voice)                            # what's frozen is what it played before
        was, voice.source = voice.source, copy.deepcopy(source)
        voice.asked += 1
        if voice.drums:
            return                                  # (put_sound has the kit read)
        old, new = voice.slot_of(was), voice.slot_of(source)
        with self.app.history.paused():             # the slot it leaves goes back to plain, so nothing of it lingers
            if old != new:
                specs = self._specs(voice, was)
                for pid in voice.sound:
                    self.params.set(f"{voice.slot}.{pid}", specs[pid].default)
                voice.sound = {}
        voice.slots = (new,)
        with self.seq._lock:
            voice.lanes[0].slot = voice.slot
        self.audio.engine.all_notes_off(slot=self.audio.engine.slot(old).index)
        if old != new and old != f"t{voice.i}":
            self._empty(old, lambda: voice.slot_of(voice.source) != old)
        if source is None:
            return
        asked, slot = voice.asked, voice.slot
        if source["kind"] == "model":               # there's nothing to read
            if old != new:
                self.audio.engine.reset_slot(self.audio.engine.slot(slot).index)
            self._wake(slot)
            if models.given(source) or self._given.get(slot):
                self.audio.loading.add(slot)
                self._beside(lambda: self._give(voice, slot, source, asked))
            return
        akais = source["kind"] == "akai"
        self._wake(slot)
        self.audio.loading.add(slot)

        def get():
            try:
                if not self.patient:
                    time.sleep(.12)                  # someone going down the list hasn't chosen this one
                if voice.asked != asked:
                    return
                self.tapes.short = 0
                zones = None if akais else self.tapes.zones(source, self.app.resolve)
                with self._handing:                  # one at a time, and only what's still wanted
                    if voice.asked == asked:
                        if akais:
                            self.rack.put(self.audio.engine, slot, source)
                        else:
                            load_zones(self.audio.engine, slot, zones)
                            if self.tapes.short:
                                self.app.toast(f"{source['name']}: {self.tapes.short} of its recordings are missing or didn't fit", 5)
            except (OSError, ValueError, KeyError, EOFError) as exc:
                log.warning("recording: %s", exc)
                self.app.toast(str(exc) if akais else f"{source.get('name') or Path(source['path']).name} can't be read: {exc}", 5)
            finally:
                if voice.asked == asked:
                    self.audio.loading.discard(slot)
                    if self.when_in:
                        self.when_in()
                    self.when_in = None
                self.version += 1
        self._beside(get)

    def _give(self, voice: Voice, slot: str, source: dict, asked: int) -> None:
        """See that a drone has the recordings its source says, and no others."""
        want = {g["n"]: (g["path"], g["note"]) for g in models.given(source)}
        engine = self.audio.engine
        try:
            if not self.patient:
                time.sleep(.12)                      # (as set_source does)
            with self._handing:
                if voice.asked != asked:
                    return
                have = self._given.setdefault(slot, {})
                for n in [n for n in have if n not in want]:
                    models.give(engine, slot, n, None, 60)
                    del have[n]
                for g in models.given(source):
                    n = g["n"]
                    if have.get(n) == want[n]:
                        continue
                    try:
                        for _n, sound, note in self.tapes.given({**source, "samples": [g]}, self.app.resolve):
                            models.give(engine, slot, n, sound, note)
                        have[n] = want[n]
                    except (OSError, ValueError, EOFError) as exc:
                        log.warning("recording: %s", exc)
                        self.app.toast(f"{Path(g['path']).name} can't be read, so it's silent", 5)
                        if have.pop(n, None):
                            models.give(engine, slot, n, None, 60)
        finally:
            if voice.asked == asked:
                self.audio.loading.discard(slot)
                if self.when_in:
                    self.when_in()
                self.when_in = None
            self.version += 1

    def _wake(self, slot: str, on: bool = True) -> None:
        self.audio.engine.set_bypass(self.audio.engine.slot(slot).index, not on)

    def _empty(self, slot: str, still) -> None:
        """Give back the memory a slot's recordings had, if nothing's come to want it since."""
        def go():
            with self._handing:
                if still():
                    if slot[0] in "mx":
                        self.rack.put(self.audio.engine, slot, None)
                    elif slot[0] == "n":
                        for n in self._given.pop(slot, {}):
                            models.give(self.audio.engine, slot, n, None, 60)
                    else:
                        load_zones(self.audio.engine, slot, [])
                    self._wake(slot, False)
        self._beside(go)

    def _beside(self, fn) -> None:
        """Off to the side, so the picture and the music go on. (In tests, there and then.)"""
        if self.patient:
            fn()
        else:
            threading.Thread(target=fn, name="prismo-beside", daemon=True).start()

    def set_way(self, way: int) -> None:
        """Another way to play a recording of yours: across the notes, going round, or cut in pieces."""
        v = self.voice
        source = self.tapes.way(v.source, way, self.app.resolve(v.source["path"]))
        self.become(v, {**v.sound, "amp_release": self.tapes.base(source)["amp_release"]}, tapes.WAYS[way].lower(), source=source)
        self.settle()

    def set_program(self, voice: Voice, n: int) -> None:
        """Another of a plugin's own settings."""
        source = {**voice.source, "program": n}
        self.become(voice, self.base(source), "program", source=source, edited=False)

    def bring_instrument(self, path: Path) -> list:
        """A SoundFont, SFZ or MPC program, wherever it is: from now on it's among the sounds. It stays
        where it is, being big. Returns what it has for this track."""
        try:
            got = self.from_file(path, self.tapes.inside(path), self.voice.drums)
        except (OSError, ValueError) as exc:
            self.app.toast(f"{path.name} can't be read: {exc}", 5)
            return []
        if not got:
            self.app.toast("It has no drums" if self.voice.drums else "It's drums: it goes on the drum track", 4)
            return []
        self.shelve(path)
        return got

    def shelve(self, path: Path) -> None:
        """Have an instrument that's elsewhere among the sounds."""
        others = list(self.app.settings.get("instruments") or [])
        if self.shelf_dir not in path.parents and self.app.relative(path) not in others:
            self.app.settings["instruments"] = [*others, self.app.relative(path)][-20:]
        if path not in [f for f, _c in self.tapes.shelf]:
            self.tapes.shelf.append((path, self.tapes.inside(path)))

    # -- an Akai effect after a track -------------------------------------------------------------------------
    def set_fx(self, voice: Voice, fx: dict | None) -> None:
        was, voice.fx = voice.fx, copy.deepcopy(fx)
        slot, new = f"x{voice.i}", (fx or {}).get("values", {})
        with self.app.history.paused():
            for pid in {*new, *(was or {}).get("values", {})}:
                self.params.set(f"{slot}.{pid}", new.get(pid, -1))
        of = lambda f: f and (f["uid"], f["program"])
        self.dialset[MIX] = min(self.dialset[MIX], 1 + (akai.pages(self.rack.get(fx["uid"])) if fx else 0))
        self.touch()
        if of(was) == of(fx):
            return
        voice.fx_asked += 1
        asked = voice.fx_asked

        def go():
            with self._handing:
                if voice.fx_asked != asked:
                    return
                try:
                    self.rack.put(self.audio.engine, slot, fx)
                    self._wake(slot, fx is not None)
                except (OSError, ValueError) as exc:
                    self.rack.put(self.audio.engine, slot, None)
                    self._wake(slot, False)
                    self.app.toast(str(exc), 5)
        self._beside(go)

    def use_fx(self, voice: Voice, uid: str | None, program: int = 0) -> None:
        p = self.rack.get(uid) if uid else None
        fx = {"uid": uid, "name": p.name, "program": program, "values": p.values(program)} if p else None
        self.change("effect", lambda: copy.deepcopy(voice.fx), lambda x: self.set_fx(voice, x), fx)

    def bring(self, path: Path) -> None:
        """A recording of yours onto the track: kept with the app, so a song never loses it."""
        v = self.voice
        try:
            home = self.app.user_dir / "recordings"
            to = path if home in path.parents else tapes.bring(path, home)
            source = self.tapes.source_for(to, self.app.relative(to))
        except (OSError, ValueError, EOFError) as exc:
            log.warning("recording: %s", exc)
            self.app.toast("That can't be read")
            return
        v.octave = min(5, max(1, int(source["note"]) // 12 - 1))
        self.become(v, self.tapes.base(source), f"to {path.stem}", name=path.stem, group="Recording", source=source, edited=False)
        self.settle()

    # -- a drone's recordings ------------------------------------------------------------------------------
    def give(self, path: Path, n: int) -> None:
        """A recording of yours into the track's drone, as its nth, and a layer to play it."""
        v = self.voice
        try:
            to = self.tapes.for_drone(path, self.app.user_dir / "recordings")
            new = {"n": n, "path": self.app.relative(to), "note": self.tapes.note_of(to)}
        except (OSError, ValueError, EOFError) as exc:
            log.warning("recording: %s", exc)
            self.app.toast("There's nothing to hear in it" if "hear" in str(exc) else "That can't be read")
            return
        specs, sound = self.specs_of(v), dict(v.sound)
        layer = models.layer_for(sound, specs, n)
        if layer:
            sound[f"s{layer}_type"] = float(models.RECORDING + n - 1)
            if sound.get(f"s{layer}_level", 1) < .001:
                sound[f"s{layer}_level"] = .5
        have = [g for g in models.given(v.source) if g["n"] != n]
        self.become(v, sound, f"to {path.stem}", source=models.with_given(v.source, [*have, new]))
        self.settle()
        self.app.toast(f"Layer {layer} plays {path.stem} now" if layer else f"Every layer's in use: set one to Recording {n}", 4)

    def take_given(self, n: int) -> None:
        """Take one out. The layers that played it are off."""
        v, specs = self.voice, self.specs_of(self.voice)
        off = {f"s{k}_type": 0.0 for k in range(1, models.LAYERS + 1) if models.plays(v.sound, specs, k) == n}
        self.become(v, {**v.sound, **off}, "a recording out",
                    source=models.with_given(v.source, [g for g in models.given(v.source) if g["n"] != n]))

    def tune_given(self, n: int, by: int) -> None:
        """The note one sounds, a key higher or lower."""
        v = self.voice
        new = [{**g, "note": min(127.0, max(0.0, g["note"] + by))} if g["n"] == n else g for g in models.given(v.source)]
        self.become(v, v.sound, "its note", source=models.with_given(v.source, new), merge=("given", v.i, n))

    # -- frozen tracks -----------------------------------------------------------------------------------------
    def freeze(self, voice: Voice) -> None:
        """Make a track's sounds beforehand, beside the music; it changes over when they're all there."""
        bpm, t = self.music.transport.bpm, voice.lanes[0]
        steps = freeze.wanted(voice, bpm)
        if voice.drums or not steps:
            self.app.toast("Nothing here to freeze")
            return
        if len(steps) > freeze.MOST:
            self.app.toast(f"Too many different notes to freeze ({len(steps)})")
            return
        voice.frozen, voice.freezing = True, "0"
        values, asked, slot, source, own = dict(voice.sound), voice.asked, f"f{voice.i}", copy.deepcopy(voice.source), voice.tables
        name = freeze.name_of(voice, steps, values)
        alone = values.get("play_mode", 0) > .5 if voice.model else not voice.source and self.studio.at(values, "play_mode") > .5
        folder = self.app.user_dir / "cache"

        def stale():
            return not voice.frozen or voice.asked != asked or voice.sound != values or voice.tables != own or self.closed

        def make():
            try:
                clips = freeze.read(folder, name)
                if clips is None:
                    zones = self.tapes.zones(voice.source, self.app.resolve) if voice.source and not voice.akai and not voice.model else None
                    plug = (lambda e, s: self.rack.put(e, s, source)) if voice.akai else None

                    def said(n, of):
                        voice.freezing = f"{n} of {of}"
                        self.version += 1
                    given = list(self.tapes.given(source, self.app.resolve)) if voice.model else ()
                    clips = freeze.play(voice, values, zones, steps, bpm, t.rate, said, stale, plug, given, tables.placed(own, self.app.resolve))
                    if clips and not stale():
                        freeze.save(folder, name, clips)
                if clips and not stale():
                    with self._handing:
                        ready = freeze.give(self.audio.engine, slot, clips, alone)
                        self._wake(slot)
                    voice.ready = ready
                    t.stand_in = lambda step: ((slot, ready[k]) if (k := freeze.ask(step, voice.slot, self.music.transport.bpm, t.rate)) in ready
                                               else None)
                    self.app.toast(f"{voice.name} is frozen")
            except Exception:  # whatever went wrong, it plays live
                log.exception("freeze")
                voice.frozen = False
                self.app.toast("It couldn't be frozen")
            finally:
                voice.freezing = None
                self.version += 1
        self.touch()
        self._beside(make)

    def thaw(self, voice: Voice, say: bool = True) -> None:
        if not voice.frozen:
            return
        voice.frozen, voice.ready, voice.lanes[0].stand_in = False, {}, None
        self._empty(f"f{voice.i}", lambda: not voice.ready)
        if say:
            self.app.toast(f"{voice.name} plays live again")
        self.touch()

    def warmed(self, voice: Voice) -> bool:
        """Frozen, but some of this pattern isn't as it was: those steps are played live."""
        if not voice.ready:
            return False
        t, bpm = voice.lanes[0], self.music.transport.bpm
        return any(st.on and freeze.ask(st, voice.slot, bpm, t.rate) not in voice.ready for st in t.steps[:t.length])

    def values_of(self, entry) -> dict:
        v = entry[2]
        if isinstance(v, dict):
            return v
        try:
            return self.studio.clean(v.read().get("values", {}))
        except (OSError, ValueError, AttributeError):
            self.app.toast("That sound can't be read")
            return {}

    def put_sound(self, voice: Voice, sound: dict) -> None:
        """Make this the track's sound: only what's different is sent."""
        specs = self.specs_of(voice)
        with self.app.history.paused():
            for pid in set(sound) | set(voice.sound):
                x = sound.get(pid, specs[pid].default)
                for slot in voice.slots:
                    if self.params[f"{slot}.{pid}"].value != x:
                        self.params.set(f"{slot}.{pid}", x)
        if voice.frozen and sound != voice.sound:
            self.thaw(voice)                  # what's frozen is another sound
        voice.sound = dict(sound)
        if voice.drums:
            self.real_kit(voice)
        self.touch()

    def real_kit(self, voice: Voice) -> None:
        """Give the drums a kit's recordings, or take them away."""
        source = copy.deepcopy(voice.source)
        name = json.dumps(source) if source else voice.name if voice.name in self.tapes.kits else ""
        if name == self._kit:
            return
        self._kit = name

        def get():
            try:
                layers = self.tapes.pads(source, self.app.resolve) if source else self.tapes.layers(name) if name else []
            except (OSError, ValueError, EOFError) as exc:
                self.app.toast(f"{source['name'] if source else name} can't be read: {exc}", 5)
                layers = []
            with self._handing:
                if self._kit == name:
                    load_layers(self.audio.engine, "kit", layers)
                    load_layers(self.audio.engine, "kick", [x for x in layers if x[0] == 0])
            self.audio.loading.discard("kit")
            if self.when_in:
                self.when_in()
            self.when_in = None
        if name:
            self.audio.loading.add("kit")
        self._beside(get)

    def state_of(self, voice: Voice) -> tuple:
        return dict(voice.sound), voice.name, voice.group, voice.edited, copy.deepcopy(voice.source), voice.tables

    def put_state(self, voice: Voice, state: tuple) -> None:
        if self._bending is voice:              # by the sticks: let go before it's another sound
            self._unbend()
        self.set_source(voice, state[4])
        _s, voice.name, voice.group, voice.edited, _source, own = state
        self.set_tables(voice, own)
        self.put_sound(voice, dict(state[0]))
        self._turning.clear()
        self.see()

    def become(self, voice: Voice, sound: dict, label: str, merge=None, name=None, group=None, edited=True, source=..., own=...) -> None:
        source = voice.source if source is ... else source
        own = tables.NONE if source else voice.tables if own is ... else own
        if voice.drums:
            sound = {k: v for k, v in sound.items() if v != self.kit_specs[k].default}
        elif source:
            specs = self._specs(voice, source)
            sound = {k: min(specs[k].max, max(specs[k].min, v)) for k, v in sound.items() if k in specs}
        else:
            sound = self.studio.clean(sound)

        def go(state):
            self.put_state(voice, state)
        was = self.state_of(voice)
        to = (dict(sound), name or voice.name, group or voice.group, edited, copy.deepcopy(source), own)
        turning = dict(self._turning)
        self.put_state(voice, to)
        self._turning = turning
        self.app.history.record(label, lambda: go(was), lambda: go(to), merge=merge)

    def use(self, voice: Voice, name: str, group: str | None = None) -> None:
        self._turning.clear()
        if voice.drums:
            e = next(k for k in self.all_kits() if k[1] == name and group in (None, k[0]))
            values, source = self.sound_of(e)
            self.become(voice, values, f"to {name}", name=name, group=e[0], edited=False, source=source)
            return
        e = next(s for s in self.all_sounds() if s[1] == name and group in (None, s[0]))
        values, source = self.sound_of(e)
        voice.octave = self.octave_for(e[0], name, voice, source)
        self.become(voice, values, f"to {name}", name=name, group=e[0], edited=False, source=source, own=self.tables_of(e))
        self.view = self.view if self.view in self.views(voice) else self.views(voice)[0]

    def octave_for(self, group: str, name: str, voice: Voice, source: dict | None = None) -> int:
        if source and source["kind"] == "model" and source["model"] in models.KITS:
            return 1                       # where its drums are
        if group == "Real":
            return 3 if name in LOW else 4
        return OCTAVES.get(group, voice.octave)

    def views(self, voice: Voice | None = None) -> tuple:
        v = voice or self.voice
        if v.akai:
            return (*(f"{akai.PAGE} {i + 1}" for i in range(akai.pages(self.plugin(v)))), PLAYER)
        if v.model:
            return (*(f"{models.PAGE} {i + 1}" for i in range(len(models.pages(v.model)))), PLAYER)
        if v.source:
            return TAPE_VIEWS
        return (WAVE, *(page for o, page in enumerate(WAVES) if o and self.studio.there(v.sound, o)), *VIEWS[1:])

    def knobs(self) -> int:
        """Which four of a plugin's or an instrument's controls the dials are."""
        views = self.views()
        return views.index(self.view) if self.view in views[:-1] else 0

    def step_sound(self, by: int) -> None:
        v = self.voice
        if v.drums:
            names = [(k[0], k[1]) for k in self.all_kits()]
            here = names.index((v.group, v.name)) if (v.group, v.name) in names else -by
            g, n = names[(here + by) % len(names)]
            self.use(v, n, g)
        else:
            names = [(s[0], s[1]) for s in self.all_sounds()]
            here = names.index((v.group, v.name)) if (v.group, v.name) in names else 0
            g, n = names[(here + by) % len(names)]
            self.use(v, n, g)
        self.hear(v, self.hand_keys()[:1], .6)
        self.app.toast(v.name)

    def move_light(self, dx: float, dy: float) -> None:
        """Blend: the (synth) track's sound becomes what's between the four, where the light is."""
        self.light = (min(1.0, max(0.0, self.light[0] + dx)), min(1.0, max(0.0, self.light[1] + dy)))
        v, w = self.voice, shares(self.light)
        self.become(v, self.studio.blend([c[1] for c in self.corners], self.light), "blend", merge=("blend", v.i), name="Blend",
                    group="Blend", own=self.corners[max(range(4), key=lambda i: w[i])][2])       # the nearest's wavetables

    def step_corner(self, by: int) -> None:
        synths = [s for s in self.all_sounds() if not isinstance(s[2], Path) and not (isinstance(s[2], dict) and "source" in s[2])]
        name = self.corners[self.corner][0]
        here = [i for i, s in enumerate(synths) if s[1] == name]        # one of yours may be called what another is
        here = next((i for i in here if synths[i][0] == self._corner_group.get(self.corner)), here[0] if here else 0)
        to = synths[(here + by) % len(synths)]           # (a recording or an instrument can't be blended)
        self.corners[self.corner], self._corner_group[self.corner] = (to[1], self.values_of(to), self.tables_of(to)), to[0]
        self.move_light(0, 0)

    def write_toy(self) -> None:
        """What the toy plays, put into the pattern: from then on it's notes like any others."""
        v = self.voice
        t = v.lanes[0]
        steps: dict = {}
        for key, at, length, vel in v.toy.each(0.0, v.length * t.rate):
            st = steps.setdefault(int(at / t.rate + .5) % v.length, Step(True, [], 0.0, .1))
            st.notes = sorted({*st.notes, key})
            st.velocity = max(st.velocity, min(1.0, vel))
            st.gate = max(st.gate, min(LONGEST, length / t.rate))
        if not steps:
            self.app.toast("It has nothing to say yet")
            return
        t.paste(0, [steps.get(i, Step()) for i in range(v.length)])
        self.page, self.row = CLOSE, 0
        self.settle()
        self.touch()
        self.app.toast(f"In pattern {letter(self.pattern_of(v))} now")

    def surprise(self, seed: int | None = None) -> None:
        """A cousin of the track's sound, as loud as it was."""
        v, dice, at = self.voice, random.Random(seed), self.studio.at
        if v.akai:
            self.become(v, akai.cousin(self.plugin(v), v.sound, dice), "surprise")
            return
        if v.model:
            self.become(v, models.cousin(self.model_specs[v.model], v.model, v.sound, dice), "surprise")
            return
        if v.source and not v.drums:
            new = {**v.sound, "tune": float(dice.choice((-12, -5, 0, 0, 7, 12))) if not v.chopped else float(dice.randint(-7, 7)),
                   "cutoff": 20000 * 2 ** -dice.uniform(0, 5), "resonance": dice.uniform(0, .4), "amp_attack": dice.choice((.001, .001, .08, .4))}
            self.become(v, new, "surprise")
            return
        if v.drums:
            new = dict(v.sound)
            for p in range(16):
                for what, by in (("tune", 5), ("tone", .3), ("snap", .3)):
                    s = self.kit_specs[f"p{p + 1}_{what}"]
                    new[s.id] = min(s.max, max(s.min, new.get(s.id, s.default) + dice.uniform(-by, by)))
            self.become(v, new, "surprise")
            return
        own = tables.unrecorded(v.tables)            # (they'd take too long to read in)
        was = self.waves.loudness(v.sound, own)
        for _ in range(4):
            new = dict(v.sound)
            for pid, octaves, part in SURPRISE:
                s = self.studio.specs[pid]
                x = at(v.sound, pid) * 2 ** (dice.uniform(-1, 1) * octaves) + dice.uniform(-1, 1) * part * (s.max - s.min)
                new[pid] = min(s.max, max(s.min, x))
            loud = self.waves.loudness(new, own)
            if was < 1e-5 or loud > was * .05:
                if was > 1e-5:
                    new["out_gain"] = at(v.sound, "out_gain") + 20 * math.log10(was / loud)
                self.become(v, new, "surprise")
                return

    def keep(self, name: str) -> None:
        v = self.voice
        if v.source:
            from pocketry.core.files import write_json_atomic
            self.tape_dir.mkdir(parents=True, exist_ok=True)
            clean = "".join(c for c in name if c not in '/\\:*?"<>|').strip() or "Mine"
            write_json_atomic(self.tape_dir / f"{clean}.json", {"values": v.sound, "source": v.source})
            v.name, v.group, v.edited = clean, "Yours", False
            self.touch()
            self.app.toast(f"Kept {clean}")
            return
        p = self.audio.presets.save(v.slot, name)
        if v.tables != tables.NONE:
            tables.to_patch(p.path, v.tables)
        v.name, v.group, v.edited = p.name, "Yours", False
        self.touch()
        self.app.toast(f"Kept {p.name}")
