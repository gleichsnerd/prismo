# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""Prismo's song and the band that plays it: seven tracks (Prismo Kit and six
that play a Prism sound or a recording), sixteen patterns each, and a song of parts that each say which
pattern every track plays. There is always at least one part, and what's on
screen is always a part's, so there is one answer to "what am I editing?".

Drums are sixteen lanes, a pad each, so every hit has its own loudness,
chance and repeats; a lane is one of Pocketry's sequencer tracks, and a
Voice is a track of the song: one lane, or the drums' sixteen together.
"""
from __future__ import annotations

import copy
import json
import logging
import math
import os
import random
import shutil
import threading
import time
from pathlib import Path

import akai
import effects
import flags
import freeze
import kits
import models
import tables
import tapes
from heard import Heard
from live import Live
from player import DOTS, SCALES, TOYS, Player
from studio import BLEND, Dial, HUES, LIGHT, MOTION, PLAYER, SHAPE, SPACE, SURPRISE, WAVE, WAVES, Studio, library, norm, percent, shares
from waves import Waves

from pocketry.audio import Audio, Music
from pocketry.audio.host import profile
from pocketry.audio.host.mixer import fader_db, fader_position
from pocketry.audio.sequencing.sequencer import PATTERN_NAMES, SongEntry, Step
from pocketry.prismo import Prismo, load_layers, load_zones

log = logging.getLogger("pocketry")
HERE = Path(__file__).resolve().parent
NOTES = ("C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B")
SONG, GRID, CLOSE, SOUND, MIX = PAGES = ("Song", "Grid", "Notes", "Sound", "Mix")
VIEWS = (WAVE, LIGHT, SHAPE, MOTION, SPACE, BLEND, PLAYER)
TAPE, TOUCH = "Tape", "Touch"
TAPE_VIEWS = (TAPE, TOUCH, PLAYER)         # what a recording has in their place
CORNERS = ("Dark drone", "Glass keys", "Growling bass", "Voices")
OLD = ("prismo-tracks", "prismo-pocket")     # the two apps this one was, whose things it takes in
SYNTHS, PATTERNS, WINDOW = 6, 16, 16
BUSY = 4.0                                  # seconds after a button that the pages stay put
TINTS = ((0xff, 0xe6, 0x00), HUES[WAVE], HUES[SHAPE], HUES[MOTION], HUES[LIGHT], HUES[SPACE], (0xff, 0x4b, 0xe1))
GROUPS = ("Yours", "Real", "Akai", "Bass", "Keys", "Pad", "Lead", "Pluck", "Effect",
          "Strings", "Wind", "Organ", "Struck", "Animals", "Drone", "Synth")
FACTORY = {"Reese": ("Bass", "Growling bass"), "Wobble": ("Bass", "Wobble"), "Glass pad": ("Pad", "Glass pad"),
           "Wide saws": ("Lead", "Wide saws"), "Pluck": ("Pluck", "Pluck"), "Comb bell": ("Keys", "Bell")}
LOW = ("Upright piano", "Grand piano", "Pipe organ", "Harp", "Saxophone", "Harmonica", "Marimba", "Vibraphone", "Strumstick")
OCTAVES = {"Bass": 2, "Pad": 3, "Keys": 3, "Lead": 4, "Pluck": 3, "Effect": 3, "Akai": 3,
           "Strings": 3, "Wind": 3, "Organ": 3, "Struck": 4, "Animals": 2, "Drone": 2, "Synth": 3}
START = (("Bass", "Round bass"), ("Pad", "Film strings"), ("Keys", "Glass keys"), ("Lead", "Soft flute"),
         ("Pluck", "Echo pluck"), ("Pad", "Voices"))
BLOCK = 512                                 # frames of sound made at a time
VOICES = 6                                  # notes at once a track may have, so one can't take the whole Brick
LONGEST = 64.0                              # steps a note can last
SPEEDS = ((.125, "Double"), (.25, "Sixteenths"), (.5, "Eighths"), (1.0, "Beats"))
WAYS = (("FORWARD", "Forward"), ("REVERSE", "Backward"), ("PINGPONG", "There and back"), ("RANDOM", "Anyhow"))
ECHO = ((3, "1/4 beat"), (6, "1/2 beat"), (8, "3/4 beat"), (9, "1 beat"), (11, "1.5 beats"), (12, "2 beats"))
PUMP = 12.0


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


class Desk:
    def __init__(self, app):
        self.app = app
        # Blocks of 512 at least, whatever this machine can do with less: a whole band's work comes in
        # lumps, and sharing it over the cores only pays with time to get going. (A key's heard within 1/30 s.)
        block = max(BLOCK, int(profile.load().get("audio", {}).get("block", 0)))
        self.audio = audio = Audio(app, status=None, block=block)
        Prismo(audio)
        audio.load_plugin("pk_prism")
        audio.load_plugin("pk_prismo_fx")
        audio.load_plugin("pk_kit")
        audio.load_plugin("pk_sampled")
        audio.load_plugin("pk_mpc")
        audio.load_plugin("pk_fxtime")
        audio.load_plugin("pk_prismo_instruments")
        # seven channels on three cores, the fourth left for the screen; so each Prism keeps to one
        if audio.engine.set_threads(min(2, (os.cpu_count() or 1) - 1)):
            audio.profile = {**(audio.profile or {}), "prism": {**(audio.profile or {}).get("prism", {}), "threads": 0}}
        with app.history.paused():
            # the kick has a channel of its own, so the rest can make room for it
            audio.add("kit", "kit", 0)
            audio.add("kit", "kick", 7)
            for n in range(SYNTHS):
                audio.add("prism", f"t{n + 1}", n + 1)
                audio.add("sampled", f"r{n + 1}", n + 1)      # a recording, when it has one
                audio.add("sampled", f"f{n + 1}", n + 1)      # what's frozen
                audio.add("mpc", f"m{n + 1}", n + 1)          # an Akai plugin, when it has one
                for mid in models.MODELS:                     # and each of the instruments
                    audio.add(mid, models.slot(mid, n + 1), n + 1)
                audio.add("mpcfx", f"x{n + 1}", n + 1)        # and an effect, after whichever's playing
                for pid, x in {"vel_amp": 0, "amp_attack": 0, "amp_release": .02, "polyphony": 24, "quality": 0}.items():
                    audio.params.set(f"f{n + 1}.{pid}", x)
            for n in range(SYNTHS):                            # these are out of the way until they've something to play
                for k in "rfmx":
                    audio.engine.set_bypass(audio.engine.slot(f"{k}{n + 1}").index, True)
                for mid in models.MODELS:
                    audio.engine.set_bypass(audio.engine.slot(models.slot(mid, n + 1)).index, True)
                    audio.engine.set_polyphony(audio.engine.slot(models.slot(mid, n + 1)).index, 0 if mid in models.RINGS else VOICES)
            audio.mixer.channel(0, "kit_ch")
            audio.mixer.channel(7, "kick_ch")
            for n in range(SYNTHS):
                audio.mixer.channel(n + 1, f"t{n + 1}_ch")
            audio.add("prismo_delay", "echo", "a")
            audio.add("prismo_hall", "room", "b")
            audio.mixer.bus("a", "echo_bus")
            audio.mixer.bus("b", "room_bus")
            audio.add("prismo_comp", "glue", "master")
            audio.add("prismo_limiter", "ceiling", "master")
            audio.add_punch_in("punch")
            self.outlet = Heard(audio)
            for n in range(SYNTHS):
                audio.set_polyphony(f"t{n + 1}", VOICES)
        self.params = audio.params
        self.params.unsaved |= {f"{k}{n + 1}" for k in "mxf" for n in range(SYNTHS)}      # (to_dict has what's in them)
        self.params.unsaved |= {models.slot(mid, n + 1) for mid in models.MODELS for n in range(SYNTHS)}
        self.music = music = Music(app, bpm=104, status=None)
        self.seq = seq = music.sequencer
        self.voices = [Voice(0, [music.add_track(f"d{n}", "kick" if n == 0 else "kit", note=kits.FIRST + n, patterns=PATTERNS)
                                 for n in range(16)], ("kit", "kick"), ("kit_ch", "kick_ch"))]
        for t in seq.tracks:
            t.follow = False
        self.voices += [Voice(n + 1, [music.add_track(f"t{n + 1}", f"t{n + 1}", patterns=PATTERNS)], (f"t{n + 1}",),
                              (f"t{n + 1}_ch",)) for n in range(SYNTHS)]
        specs = {p.id: p for p in audio.engine.slot("t1").module.params}
        self.tape_specs = {p.id: p for p in audio.engine.slot("r1").module.params}
        self.akai_specs = {p.id: p for p in audio.engine.slot("m1").module.params}
        self.model_specs = {mid: {p.id: p for p in audio.engine.slot(models.slot(mid, 1)).module.params} for mid in models.MODELS}
        self.tapes = tapes.Tapes(app.user_dir / "cache")
        self.rack = akai.Rack(app.user_dir)
        for home in (self.shelf_dir, self.rack.places[0]):
            home.mkdir(parents=True, exist_ok=True)
        self.kit_specs = {p.id: p for p in audio.engine.slot("kit").module.params}
        self.studio = Studio(specs)
        self.sounds = [(g, n, self.levelled(n, self.studio.clean(v))) for g, n, v in library()]
        for p in audio.presets.list("prism"):
            if p.factory and p.name in FACTORY:
                self.sounds.append((*FACTORY[p.name], self.levelled(p.name, self.studio.clean(p.read()["values"]))))
        self.sounds += models.sounds()
        self.waves = Waves(self.studio)
        self.corners = [(n, next(x for g, m, x in self.sounds if m == n), tables.NONE) for n in CORNERS]
        self.light, self.corner = (.5, .5), 0
        self._corner_group: dict = {}     # {corner: the group its sound was chosen from}
        self.live = Live(self)
        self.toying = None            # the track its toy is playing
        # where we are
        self.page, self.view, self.kitview = GRID, WAVE, 0
        self.part, self.col, self.row = 0, 1, 0
        self.pitch = 57
        self.dialset = {GRID: 0, CLOSE: 0, MIX: 0}
        self.mark = None              # where a selection began: a step
        self.busy_at = -9.0           # when a button last did something to what's on screen
        self.clip = None              # what was copied: ("drums" or "notes", rows, [lane steps])
        self.hands = False            # the buttons play notes
        self.writing = False          # and what they play is written
        self.version = 0
        self.patient = False          # wait for what's done beside (tests)
        self.closed = False
        self.check = None             # the test song, while it's measured (check.py)
        self._handing = threading.Lock()
        self._tabled: dict = {}       # {slot: the wavetables and drawn LFOs its synth has now (tables.parts)}
        self._given: dict = {}        # {slot: {n: (file, note)}}: the recordings its drones have now
        self.when_in = None           # what to do when a recording's been read
        self._kit = ""                # the recorded kit the drums have
        self.scale, self.key, self.pump = 5, 9, .55
        self.held: dict = {}
        self.played: list = []        # [voice, key, when, until or None], for the pictures
        self.level, self.swing, self.now = 0.0, 0.0, time.monotonic()
        self.heads, self._now_part, self._sounding = [None] * len(self.voices), None, []
        self.bottom = 0               # the roll's lowest row on screen
        self._looked = None           # and what it was last put there for
        self._shapes: dict = {}
        self.chord_at = None          # the step a chord is being put into, while its keys are down
        self._turning: dict = {}
        self._idle = 0.0
        self.select = None            # SELECT is down: whether anything's been done with it
        self._bent = (0.0, 0.0)      # what the sticks do to a sound while SELECT's held: semitones, and how far it's opened
        self._bending = None         # whose sound that is
        self._load_said, self._load_at = 0.0, 0.0
        self._lock = threading.RLock()
        seq.player = ToyPlayer(self)
        self.fresh()
        app.history.clear()
        self.take_in()
        self.look()
        self.watch = flags.Log(app, audio, lambda: (f"{'song' if self.seq.song_mode else 'part'} {(self._now_part or 0) + 1}" if self.music.playing else "")
                           + f" {self.page} frozen {sum(bool(v.ready) for v in self.voices)}")
        app.project_part("desk", self.to_dict, self.load)
        app.on_frame(self.frame)
        app.on_frame(lambda: self.check and self.check.frame())
        app.on_shutdown(self.waves.engine.close)
        app.on_shutdown(lambda: setattr(self, "closed", True))

    # -- where we are ------------------------------------------------------------------------
    @property
    def voice(self) -> Voice:
        return self.voices[min(self.col, 6)]     # (the mixer has an eighth place: all of it)

    @property
    def entry(self) -> SongEntry:
        self.part = min(self.part, len(self.seq.song) - 1)
        return self.seq.song[self.part]

    def pattern_of(self, voice: Voice, part: int | None = None) -> int:
        e = self.entry if part is None else self.seq.song[part]
        return min(PATTERNS - 1, e.patterns.get(voice.lanes[0].name, 0))

    def muted(self, voice: Voice, part: int | None = None) -> bool:
        e = self.entry if part is None else self.seq.song[part]
        return bool(e.mutes.get(voice.lanes[0].name))

    def sync(self) -> None:
        """The part on screen is what the tracks show and, outside the song, play. (In the song, each
        part says for itself who's silent.)"""
        with self.seq._lock:
            if not self.seq.song:
                self.seq.song = [SongEntry({}, 1)]
            v = self.voices[min(self.col, 6)]
            self.toying = v if self.page == SOUND and self.view == PLAYER and not v.drums else None
            if self.toying:
                v.toy.scale, v.toy.keys = self.scale, self.hand_keys(v)
            for v in self.voices:
                p, m = self.pattern_of(v), v is self.toying or self.muted(v) and not self.seq.song_mode
                for t in v.lanes:
                    if t.pattern != p:
                        t.pattern = p
                    t.mute = m
        self.row = min(self.row, self.voice.length - 1)
        self.see()

    def see(self) -> None:
        """A picture that this track's sound has: a synth, a recording and an instrument each have their own."""
        if self.view not in self.views():
            self.view = self.views()[0]

    def touch(self) -> None:
        self.version += 1
        self.app.autosave.dirty = True

    def change(self, label: str, get, put, value, merge=None) -> None:
        """A setting that can be undone."""
        was = get()
        if was == value:
            return

        def go(v):
            put(v)
            self.touch()
        go(value)
        self.app.history.record(label, lambda: go(was), lambda: go(value), merge=merge)

    def tint(self) -> tuple:
        return self.voices[min(self.col, 6)].tint

    def hue(self, view: str) -> tuple:
        """A picture's own colour on Sound, or the track's if it hasn't one."""
        return HUES.get(view, self.tint())

    def settle(self) -> None:
        """After moving to another page or track: a pitch and a pad that make sense there."""
        self.sync()
        v = self.voices[min(self.col, 6)]
        self._turning.clear()
        self.row = min(self.row, v.length - 1)
        if not v.drums:
            st = v.lanes[0].steps[self.row]
            used = [n for s in v.lanes[0].steps[:v.length] if s.on for n in s.notes]
            self.pitch = st.notes[0] if st.on else self.near(min(used)) if used else self.near(v.last[0])
            if used and not st.on:
                v.last = list(next(s.notes for s in v.lanes[0].steps[:v.length] if s.on))
        self.version += 1

    def look_at_notes(self, rows: list, many: int) -> None:
        """On coming to a pattern, the roll opens where its notes are, not where the last one's were."""
        v = self.voice
        at = (v.i, self.pattern_of(v))
        if at == self._looked:
            return
        self._looked = at
        used = [rows.index(n) for st in v.lanes[0].steps[:v.length] if st.on for n in st.notes if n in rows]
        if used and not v.drums:
            self.bottom = (min(used) + max(used) + 1 - many) // 2

    def shape(self, v: Voice, p: int) -> list:
        """A pattern as sixteen heights (0: nothing there), for the song page."""
        got = self._shapes.get((v.i, p))
        if got and got[0] == self.version:
            return got[1]
        n, out = v.lanes[0].pattern_length(p), [0.0] * 16
        found = [(s * 16 // n, key) for s in range(n) for _l, st in v.hits(p, s) for key in st.notes]
        if found:
            lo, hi = min(k for _s, k in found), max(k for _s, k in found)
            for s, key in found:
                out[s] = max(out[s], .15 + .85 * (key - lo) / max(1, hi - lo)) if hi > lo else .5
        self._shapes[(v.i, p)] = (self.version, out)
        return out

    def next_kind(self) -> None:
        """SELECT on Sound: the next kit, or the picture's other kinds."""
        v = self.voice
        if v.drums:
            self.step_sound(1)
            return
        self._turning.clear()
        if self.view == BLEND:
            self.corner = (self.corner + 1) % 4
            self.version += 1
            return
        if self.view == PLAYER:
            v.toy.toy = TOYS[(TOYS.index(v.toy.toy) + 1) % len(TOYS)]
            self.touch()
            return
        if v.source:
            plugin = self.plugin()
            if plugin:
                self.set_program(v, (v.source["program"] + 1) % len(plugin.programs))
            elif v.source["kind"] == "mine":
                self.set_way((tapes.way_of(v.source) + 1) % len(tapes.WAYS))
            else:
                self.step_sound(1)
            return
        names, now = self.studio.kinds(v.sound, self.view)
        if names:
            k = (now + 1) % len(names) if now is not None else 0
            self.become(v, {**v.sound, **self.studio.choose(v.sound, self.view, k)}, names[k].lower())
        self._turning.clear()

    def kind(self) -> str:
        if self.voice.drums:
            return kits.PADS[self.voice.pad]
        if self.view == BLEND:
            return f"corner {self.corner + 1}"
        if self.view == PLAYER:
            return self.voice.toy.toy
        if self.voice.akai:
            p, n = self.plugin(), self.voice.source["program"]
            return p.programs[n]["name"] if p and n < len(p.programs) else "" if self.rack.known.is_set() else "looking for it"
        if self.voice.model:
            return self.audio.engine.modules[self.voice.model].name
        if self.voice.source and self.voice.source["kind"] == "font":
            return Path(self.voice.source["path"]).suffix[1:].upper()
        if self.voice.source:
            return tapes.WAYS[tapes.way_of(self.voice.source)].lower() if self.voice.source["kind"] == "mine" else "a real one"
        names, now = self.studio.kinds(self.voice.sound, self.view)
        return names[now] if names and now is not None else ""

    # -- the song's parts ------------------------------------------------------------------------
    def song_edit(self, label: str, do, merge=None) -> None:
        seq = self.seq

        def state():
            return copy.deepcopy(seq.song), self.part

        def put(s):
            with seq._lock:
                seq.song = copy.deepcopy(s[0])
                self.part = min(s[1], len(seq.song) - 1)
                self.sync()
            self.touch()
        was = state()
        with seq._lock:
            do(seq.song)
            self.part = max(0, min(self.part, len(seq.song) - 1))
            self.sync()
        to = state()
        self.touch()
        self.app.history.record(label, lambda: put(was), lambda: put(to), merge=merge)

    def set_pattern(self, voice: Voice, p: int) -> None:
        p = max(0, min(PATTERNS - 1, p))
        if p == self.pattern_of(voice):
            return
        length = voice.length
        for t in voice.lanes:            # a new pattern is as long as the one it's come from
            if not voice.used(p):
                t._lengths[p] = length
        self.song_edit("pattern", lambda song: self.entry.patterns.update({t.name: p for t in voice.lanes}),
                       merge=("pattern", self.part, voice.i))

    def new_pattern(self, voice: Voice) -> int | None:
        """The first pattern nothing uses."""
        busy = {self.pattern_of(voice, i) for i in range(len(self.seq.song))}
        return next((p for p in range(PATTERNS) if p not in busy and not voice.used(p)), None)

    def set_mute(self, voice: Voice, on: bool) -> None:
        def do(song):
            for t in voice.lanes:
                self.entry.mutes.pop(t.name, None)
                if on:
                    self.entry.mutes[t.name] = True
        self.song_edit("silence" if on else "sound", do)

    def add_part(self) -> None:
        def do(song):
            song.insert(self.part + 1, copy.deepcopy(song[self.part]))
            self.part += 1
        self.song_edit("add a part", do)

    def drop_part(self) -> None:
        if len(self.seq.song) == 1:
            self.app.toast("A song needs one part")
            return
        self.song_edit("take a part out", lambda song: song.pop(self.part))

    def move_part(self, by: int) -> None:
        to = self.part + by
        if 0 <= to < len(self.seq.song):
            def do(song):
                song.insert(to, song.pop(self.part))
                self.part = to
            self.song_edit("move a part", do)

    # -- steps ----------------------------------------------------------------------------------------
    def keys(self, voice: Voice, lo: int = 12, hi: int = 120) -> list:
        """The notes of the key in a range."""
        if voice.chopped:
            return list(range(tapes.FIRST, tapes.FIRST + len(voice.source["chops"])))
        s = SCALES[self.scale][1]
        return [n for n in range(lo, hi) if (n - self.key) % 12 in s]

    def near(self, note: int, by: int = 0) -> int:
        """A note of the key `by` places from this one."""
        ks = self.keys(self.voice)
        i = min(range(len(ks)), key=lambda k: (abs(ks[k] - note), ks[k]))
        if by and ks[i] != note:                 # an odd one out goes to its neighbour first
            i += (0 if (ks[i] > note) == (by > 0) else 1 if by > 0 else -1) - (1 if by > 0 else -1)
        return ks[max(0, min(len(ks) - 1, i + by))]

    def hand_keys(self, voice: Voice | None = None) -> list:
        """What the eight buttons play."""
        v = voice or self.voice
        if v.drums:
            return [kits.FIRST + n for n in kits.PLAY]
        if v.chopped:
            n = len(v.source["chops"])
            first = tapes.FIRST + (8 if v.octave > 3 and n > 8 else 0)
            return [min(tapes.FIRST + n - 1, first + i) for i in range(8)]
        s, low = SCALES[self.scale][1], 12 * (v.octave + 1) + self.key
        return [min(127, low + i // len(s) * 12 + s[i % len(s)]) for i in range(8)]

    def lane(self, voice: Voice | None = None):
        v = voice or self.voice
        return v.lanes[v.lane if v.drums else 0]

    def step(self) -> Step:
        return self.lane().steps[self.row]

    def rows(self) -> list:
        """The steps an edit is for: the selection's, or the cursor's."""
        if self.mark is None:
            return [self.row]
        a, b = sorted((self.mark, self.row))
        return list(range(a, min(b, self.voice.length - 1) + 1))

    def put(self, notes: list | None = None, row: int | None = None) -> None:
        v, row = self.voice, self.row if row is None else row
        t = self.lane()
        notes = notes or ([kits.FIRST + v.lane] if v.drums else list(v.last))
        old = t.steps[row]
        t.edit(row, merge=False, on=True, notes=notes, velocity=old.velocity if old.on else .8,
               gate=old.gate if old.on else 1.0)
        if not v.drums:
            v.last = list(notes)
        self.hear(v, notes)
        self.touch()

    def take(self) -> None:
        """Clear the steps under the cursor (every pad's, for drums seen from the grid)."""
        v = self.voice
        lanes = v.lanes if v.drums and self.page == GRID else [self.lane()]
        with self.app.history.group("take away"):
            for t in lanes:
                for r in self.rows():
                    if not t.steps[r].empty:
                        t.clear(r)
        self.mark = None
        self.touch()

    def toggle_note(self, key: int) -> None:
        """The roll: a note on or off, others at the same step left alone."""
        v = self.voice
        if v.drums:
            v.lane = key - kits.FIRST
            t = self.lane()
            if t.steps[self.row].on:
                t.clear(self.row)
                self.touch()
            else:
                self.put()
            return
        t = v.lanes[0]
        st = t.steps[self.row]
        if st.on and key in st.notes:
            left = [n for n in st.notes if n != key]
            if left:
                t.edit(self.row, merge=False, notes=left)
            else:
                t.clear(self.row)
            self.touch()
        elif st.on:
            t.edit(self.row, merge=False, notes=sorted(st.notes + [key]))
            v.last = list(t.steps[self.row].notes)
            self.hear(v, v.last)
            self.touch()
        else:
            self.put([key])

    def nudge(self, by: int, octave: bool = False) -> None:
        """The notes under the cursor up or down the key."""
        v = self.voice
        if v.drums:                              # the hit goes to the pad above or below
            was, to = v.lane, max(0, min(15, v.lane + by))
            if was != to:
                with self.app.history.group("move a hit"):
                    for r in self.rows():
                        st = v.lanes[was].steps[r]
                        if st.on:
                            v.lanes[to].edit(r, merge=False, on=True, notes=[kits.FIRST + to], velocity=st.velocity,
                                             gate=st.gate, chance=st.chance, comps=st.comps, offset=st.offset,
                                             locks={self._pads_own(pid, to): x for pid, x in st.locks.items()})
                            v.lanes[was].clear(r)
                v.lane = to
                self.hear(v, [kits.FIRST + to])
                self.touch()
            return
        t = v.lanes[0]
        with self.app.history.group("move notes"):
            for r in self.rows():
                st = t.steps[r]
                if st.on:
                    if v.chopped:
                        octave = False
                    to = [max(12, min(119, n + 12 * by)) if octave else self.near(n, by) for n in st.notes]
                    t.edit(r, merge=False, notes=sorted(set(to)))
        st = t.steps[self.row]
        if st.on:
            v.last = list(st.notes)
            if self.page == CLOSE:
                self.pitch = st.notes[0] if len(st.notes) == 1 else self.near(self.pitch, by)
            self.hear(v, v.last)
        self.touch()

    @staticmethod
    def _pads_own(pid: str, pad: int) -> str:
        """The same control of another pad."""
        return f"{'kick' if pad == 0 else 'kit'}.p{pad + 1}_{pid.partition('_')[2]}"

    def edit_steps(self, label: str, change, merge=None) -> None:
        """Change every note an edit is for, as one thing to undo. A run of them with the same `merge` is one too."""
        t = self.lane()
        rows = [r for r in self.rows() if t.steps[r].on]

        def go():
            for r in rows:
                change(t.steps[r])
        t._edit(label, rows, go, merge=merge and ("steps", t.name, t.pattern, tuple(rows), *merge))

    def stretch(self, by: int) -> None:
        """Longer or shorter by a step; the shortest is half of one."""
        def change(st):
            if by > 0:
                st.gate = min(LONGEST, st.gate + by) if st.gate >= 1 else 1.0
            elif st.gate > .5:
                st.gate = st.gate + by if st.gate + by >= 1 else .5
        self.edit_steps("length", change)
        self.touch()

    def copy(self) -> None:
        v, rows = self.voice, self.rows() if self.mark is not None else list(range(self.voice.length))
        self.clip = ("drums" if v.drums else "notes", len(rows),
                     [[copy.deepcopy(t.steps[r]) for r in rows] for t in v.lanes], self.mark is None)
        self.mark = None
        self.version += 1
        self.app.toast(f"Copied {len(rows)} step{'s' * (len(rows) > 1)}")

    def copy_quiet(self) -> None:
        mark, toast = self.mark, self.app.toast
        self.app.toast = lambda *a, **k: None
        try:
            self.copy()
        finally:
            self.app.toast = toast
            self.mark = mark

    def paste(self) -> None:
        v = self.voice
        if self.clip is None or (self.clip[0] == "drums") != v.drums:
            self.app.toast("Nothing copied" if self.clip is None else "Drums and notes don't swap")
            return
        _kind, n, lanes, whole = self.clip
        at = 0 if whole else self.row
        with self.app.history.group("paste"):
            if whole:
                self.set_length(v, n)
            for t, steps in zip(v.lanes, lanes):
                t.paste(at, [self._rehomed(s, v) for s in steps[:v.length - at]])
        self.touch()

    def _rehomed(self, step: Step, v: Voice) -> Step:
        """A step carried to another track: its own controls are that track's now, those it has."""
        s = copy.deepcopy(step)
        if not v.drums:
            locks = {f"{v.strips[0] if k.partition('.')[0].endswith('_ch') else v.slot}.{k.partition('.')[2]}": x
                     for k, x in s.locks.items()}
            s.locks = {k: x for k, x in locks.items() if k in self.params}
        return s

    def set_length(self, voice: Voice, n: int) -> None:
        p = self.pattern_of(voice)

        def put(x):
            for t in voice.lanes:
                t._lengths[p] = x
        self.change("length", lambda: voice.lanes[0].pattern_length(p), put, max(1, min(64, n)), merge=("length", voice.i, p))
        self.row = min(self.row, voice.length - 1)

    # -- hearing and playing by hand -----------------------------------------------------------------------
    def slot_for(self, voice: Voice, key: int) -> str:
        return "kick" if voice.drums and key == kits.FIRST else voice.slot

    def hear(self, voice: Voice, notes: list, seconds: float = .28) -> None:
        """What was just put, while nothing plays."""
        if self.music.playing:
            return
        e = self.audio.engine
        for n in notes:
            slot = e.slot(self.slot_for(voice, n)).index
            e.note_on(n, .8, slot=slot)
            e.note_off(n, slot=slot, when=e.frames + int(seconds * e.sample_rate))
            self.played.append([voice.i, n, self.now, self.now + seconds])

    def note(self, button: str, row: int, down: bool) -> None:
        """One of the eight buttons, played."""
        old = self.held.pop(button, None)
        if old is not None:
            v, key = old
            if old not in self.held.values():
                self.audio.note_off(key, slot=self.slot_for(v, key))
            for n in self.played:
                if n[0] == v.i and n[1] == key and n[3] is None:
                    n[3] = self.now
            if self.chord_at is not None and not self.held:      # the chord's whole: on to the next step
                self.chord_at = None
                self.row = (self.row + 1) % self.voice.length
                self.version += 1
        if not down:
            return
        v = self.voice
        key = self.hand_keys()[row]
        self.held[button] = (v, key)
        self.audio.note_on(key, .85, slot=self.slot_for(v, key))
        self.played.append([v.i, key, self.now, None])
        if v.drums:
            v.pad = v.lane = key - kits.FIRST
            self.version += 1
        if v is self.toying and v.toy.toy == DOTS and self.music.playing:       # played into the dots
            pace = (1, 2, 3, 4, 6, 8)[round(v.toy.at[1] * 5) % 6]
            v.toy.dots[round(self.beat() * pace) % v.toy.steps()] ^= 1 << row
            self.touch()
        if not (self.hands and self.writing and self.page in (GRID, CLOSE)):
            return
        t = self.lane()
        if self.music.playing:
            if self.seq.playing_entry is None or self.pattern_of(v, self.seq.playing_entry) == t.pattern:
                self.seq.record_note(t, key, .85)
        else:
            joined = self.chord_at == self.row and t.steps[self.row].on and not v.drums
            old = t.steps[self.row]
            t.edit(self.row, merge=False, on=True, notes=sorted({*old.notes, key}) if joined else [key], velocity=.8,
                   gate=old.gate if old.on else 1.0)
            v.last = list(t.steps[self.row].notes)
            self.chord_at = self.row
        self.touch()

    def let_go(self) -> None:
        for b in list(self.held):
            self.note(b, 0, False)

    # -- play ----------------------------------------------------------------------------------------------------
    @property
    def whole(self) -> bool:
        return self.music.playing and self.seq.song_mode

    def play(self, song: bool) -> None:
        self.stop()
        self.live.clear()
        self.seq.song_mode = song
        self.sync()
        if song:
            self.seq.jump_to_part(self.part)
        self.music.play(count_in=0)
        self.version += 1

    def stop(self) -> None:
        self.live.hush()
        if self.music.playing:
            self.music.stop()
        self.played = [n for n in self.played if n[3] is None]
        self.version += 1

    def toggle(self, song: bool | None = None) -> None:
        self.stop() if self.music.playing else self.play(self.page == SONG if song is None else song)

    def playhead(self, voice: Voice) -> int | None:
        """The step a track is playing, when it's the pattern on screen's. (As of this frame.)"""
        return self.heads[voice.i] if self.music.playing else None

    @property
    def now_part(self) -> int | None:
        """The part of the song being heard, as of this frame."""
        return self._now_part if self.whole else None

    @property
    def follows(self) -> bool:
        """Whether the Grid and Notes go along with the music, rather than staying where the cursor is. (Kept for all songs.)"""
        return bool(self.app.settings.get("follow"))

    @follows.setter
    def follows(self, on: bool) -> None:
        self.app.settings["follow"] = bool(on)
        self.version += 1

    def _busy(self) -> bool:
        """Something's being done here, that mustn't be moved from under the hands that do it."""
        return bool(self.now - self.busy_at < BUSY or self.mark is not None or self.hands or self._turning or self.select is not None
                    or self.app.input.held("A"))

    def go_along(self) -> None:
        """Show the part and the steps that are being heard. The cursor keeps its place among the steps it sees."""
        if self.now_part is not None and self.part != self.now_part:
            self.part = self.now_part
            self.sync()
            self._look()
            self.version += 1
        v = self.voices[min(self.col, 6)]
        head = self.playhead(v)
        if head is not None and self.row // WINDOW != head // WINDOW:
            self.row = min(v.length - 1, head // WINDOW * WINDOW + self.row % WINDOW)
            self.version += 1

    def _look(self) -> None:
        """Where everything is, asked once a frame for every picture to share."""
        self.heads, self._now_part, self._sounding = [None] * len(self.voices), None, []
        if not self.music.playing:
            return
        with self.seq.steady() as seq:
            pos = self.music.transport.position()
            self._now_part = seq.playing_entry
            if pos < 0:
                return
            if not seq.song_mode or self._now_part == self.part:
                for v in self.voices:
                    t = v.lanes[0]
                    p, i = seq.locate(t, int(pos // t.rate))
                    self.heads[v.i] = i if p == t.pattern else None
            if (self.page == SOUND and not self.voice.drums) or self.hands:
                self._sounding = self._playing(pos)

    def _playing(self, pos: float) -> list:
        v, spb, out = self.voice, 60 / self.music.transport.bpm, []
        if v is self.toying:
            return [(key, (pos - at) * spb, min(pos - at, length) * spb) for key, at, length, _v in v.toy.each(max(0.0, pos - 6), pos)]
        if self.muted(v, self._now_part):
            return out
        for t in v.lanes:
            n = int(pos // t.rate)
            for k in range(max(0, n - (1 if v.drums else 7)), n + 1):        # the last few steps, from the song itself
                p, i = self.seq.locate(t, k)
                st, age = t.pattern_steps(p)[i], (pos - self.seq.step_beat(t, k)) * spb
                if st.on and age >= 0:
                    out += [(key, age, min(age, st.gate * t.rate * spb)) for key in st.notes]
        return out

    # -- sounds ------------------------------------------------------------------------------------------------------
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
        of = lambda f: f and (f["uid"], f["program"])                     # noqa: E731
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
            except Exception:  # noqa: BLE001 -- whatever went wrong, it plays live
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

    # -- the dials -----------------------------------------------------------------------------------------------------------
    def _ch(self, voice: Voice, what: str) -> float:
        return self.params[f"{voice.strips[0]}.{what}"].value

    def _set_ch(self, voice: Voice, what: str, x: float) -> None:
        with self.app.history.group(what):
            for s in voice.strips:
                if voice.drums and s == "kick_ch" and what in ("pan", "send_a"):
                    continue             # the kick stays in the middle, and dry
                self.params.set(f"{s}.{what}", x * .35 if s == "kick_ch" and what == "send_b" else x)

    def set_names(self) -> list:
        if self.page == MIX:
            fx = self.voice.fx
            return ["All of it"] if self.col == 7 else ["Level", "Tone", *([fx["name"]] * akai.pages(self.rack.get(fx["uid"])) if fx and self.col else [])]
        return ["Step", "Moves", "Colour", "Pattern"]

    def dials(self) -> list:
        page, which = self.page, self.dialset.get(self.page, 0)
        if page == SONG:
            e = self.entry
            return [Dial("Tempo", (self.music.transport.bpm - 60) / 120, f"{self.music.transport.bpm:.0f}"),
                    Dial("Swing", (self.seq.swing - 50) / 25, "Straight" if self.seq.swing < 50.5 else f"{self.seq.swing:.0f}%"),
                    Dial("This part", (e.repeats - 1) / 15, "Once" if e.repeats == 1 else f"{e.repeats} times"),
                    Dial("Pump", self.pump, percent(self.pump))]
        if page == SOUND:
            v = self.voice
            if not v.drums and self.view == BLEND:
                return [Dial(c[0], w, percent(w)) for c, w in zip(self.corners, shares(self.light))]
            if not v.drums and self.view == PLAYER:
                return [Dial(n, x, says) for (n, says), x in zip(v.toy.words(), v.toy.at)]
            if v.akai:
                return akai.dials(self.plugin(v), v.sound, self.knobs())
            if v.model:
                return models.dials(self.model_specs[v.model], v.model, v.sound, self.knobs())
            if v.source and not v.drums:
                return self._tape_dials(v)
            return kits.dials(self.kit_specs, v.sound, v.pad, self.kitview) if v.drums else self.studio.dials(v.sound, self.view)
        if page == MIX:
            return self._mix_dials(which)
        return self._step_dials(which)

    TAPE_DIALS = {TAPE: (("Pitch", "tune"), ("Brightness", "cutoff"), ("Start", "start"), ("Loud", "volume")),
                  TOUCH: (("Attack", "amp_attack"), ("Ring", "amp_release"), ("Edge", "resonance"), ("By touch", "vel_amp"))}

    def _tape_dials(self, v: Voice) -> list:
        out = []
        for name, pid in self.TAPE_DIALS[self.view if self.view in self.TAPE_DIALS else TAPE]:
            x = v.sound.get(pid, self.tape_specs[pid].default)
            if pid == "tune":
                out.append(Dial(name, (x + 24) / 48, "As it is" if not round(x) else f"{x:+.0f}", True))
            elif pid == "cutoff":
                out.append(Dial(name, math.log(max(100, x) / 100) / math.log(200), "All of it" if x > 19000 else f"{x / 1000:.1f} kHz" if x > 999 else f"{x:.0f} Hz"))
            elif pid == "volume":
                out.append(Dial(name, (x + 24) / 36, f"{x:+.0f} dB"))
            elif pid in ("start", "amp_attack", "amp_release"):
                far = self._reach(pid)
                out.append(Dial(name, min(1.0, (x / far) ** (1 / 3)), "At once" if x < .003 else f"{x * 1000:.0f} ms" if x < 1 else f"{x:.1f} s"))
            else:
                out.append(Dial(name, x, percent(x)))
        return out

    @staticmethod
    def _reach(pid: str) -> float:
        return {"start": 8.0, "amp_attack": 4.0, "amp_release": 8.0}[pid]

    def _turn_tape(self, v: Voice, i: int, x: float) -> None:
        pid = self.TAPE_DIALS[self.view][i][1]
        value = {"tune": lambda: float(round(x * 48 - 24)), "cutoff": lambda: 100 * 200 ** x, "volume": lambda: x * 36 - 24}.get(
            pid, lambda: max(.001 if pid != "start" else 0.0, self._reach(pid) * x ** 3) if pid in ("start", "amp_attack", "amp_release") else x)()
        self.become(v, {**v.sound, pid: value}, "recording", merge=("tape", v.i, pid))

    def _mix_dials(self, which: int) -> list:
        val = lambda pid: self.params[pid].value                       # noqa: E731
        if self.col == 7:
            echo = min(range(len(ECHO)), key=lambda i: abs(ECHO[i][0] - val("echo.sync")))
            return [Dial("Echo time", echo / 5, ECHO[echo][1]), Dial("Echo tail", effects.tail_of(self.params), percent(effects.tail_of(self.params))),
                    Dial("Room size", val("room.size"), percent(val("room.size"))),
                    Dial("Glue", min(1.0, val("glue.makeup") / effects.LOUDEST), percent(min(1.0, val("glue.makeup") / effects.LOUDEST)))]
        v = self.voices[self.col]
        if which > 1 and v.fx:
            return akai.dials(self.rack.get(v.fx["uid"]), v.fx["values"], which - 2)
        if which == 0:
            db, pan = self._ch(v, "level"), self._ch(v, "pan")
            return [Dial("Level", fader_position(db), "Silent" if db < -60 else f"{db:+.1f} dB"),
                    Dial("Side", (pan + 1) / 2, "Middle" if abs(pan) < .02 else f"{'left' if pan < 0 else 'right'} {abs(pan) * 100:.0f}", True),
                    Dial("Echo", self._ch(v, "send_a"), percent(self._ch(v, "send_a"))),
                    Dial("Room", self._ch(v, "send_b"), percent(self._ch(v, "send_b")))]
        eq = [(n, self._ch(v, k)) for n, k in (("Low", "eq_low"), ("Middle", "eq_mid"), ("High", "eq_high"))]
        duck = self._ch(v, "duck") / PUMP if not v.drums else 0.0
        return [Dial(n, (x + 15) / 30, "As it is" if abs(x) < .3 else f"{x:+.1f} dB", True) for n, x in eq] + [
            Dial("Pumps", duck, "It's the kick" if v.drums else percent(duck))]

    def _colours(self) -> list:
        """[(name, control, whether it's added to, from, to)] a step can have its own of."""
        v = self.voice
        if v.drums:
            s, n = ("kick" if v.lane == 0 else "kit"), v.lane + 1
            return [("Tune", f"{s}.p{n}_tune", "add", 12), ("Length", f"{s}.p{n}_decay", "times", 3),
                    ("Tone", f"{s}.p{n}_tone", "add", .5), ("Snap", f"{s}.p{n}_snap", "add", .5)]
        if v.akai:
            p = self.plugin(v)
            own = [(p.controls[i]["name"], f"{v.slot}.c{i}", "part", .5) for i in akai.first_two(p)] if p else []
            return own + [("Echo", f"{v.strips[0]}.send_a", "add", 1), ("Room", f"{v.strips[0]}.send_b", "add", 1)]
        if v.model:
            specs = self.model_specs[v.model]
            own = [(models.name_of(v.model, s), f"{v.slot}.{s.id}", *(("times", 3) if s.log else ("range", .5)))
                   for s in (specs[pid] for pid in models.first_two(specs, v.model))]
            return own + [("Echo", f"{v.strips[0]}.send_a", "add", 1), ("Room", f"{v.strips[0]}.send_b", "add", 1)]
        if v.source:
            return [("Brightness", f"{v.slot}.cutoff", "times", 3), ("Start", f"{v.slot}.start", "add", 1),
                    ("Echo", f"{v.strips[0]}.send_a", "add", 1), ("Room", f"{v.strips[0]}.send_b", "add", 1)]
        return [("Brightness", f"{v.slot}.f1_cutoff", "times", 3), ("Wave", f"{v.slot}.a_position", "add", 1),
                ("Echo", f"{v.strips[0]}.send_a", "add", 1), ("Room", f"{v.strips[0]}.send_b", "add", 1)]

    @staticmethod
    def _whole(p, how: str) -> float:
        """What a step's own colour is a share of."""
        return akai.FULL if how == "part" else p.spec.max - p.spec.min if how == "range" else 1

    def _step_dials(self, which: int) -> list:
        v, st = self.voice, self.step()
        c = st.comps
        if which == 3:
            t = v.lanes[0]
            speed = min(range(4), key=lambda i: abs(SPEEDS[i][0] - t.rate))
            way = next(i for i, w in enumerate(WAYS) if w[0] == t.direction)
            return [Dial("Steps", (v.length - 1) / 63, str(v.length)), Dial("Speed", speed / 3, SPEEDS[speed][1]),
                    Dial("Loose", t.humanize, percent(t.humanize)), Dial("Goes", way / 3, WAYS[way][1])]
        if not st.on:
            names = (("Loud", "Length", "Chance", "Repeat"), ("Slide", "Shake", "Strum", "Every"),
                     tuple(x[0] for x in self._colours()))[which]
            return [Dial(n, 0.0, "") for n in (*names, *[""] * 4)[:4]]
        if which == 0:
            return [Dial("Loud", st.velocity, percent(st.velocity)), Dial("Length", place_of(st.gate), steps_said(st.gate)),
                    Dial("Chance", st.chance, "Always" if st.chance > .995 else percent(st.chance)),
                    Dial("Repeat", (c.get("repeat", 1) - 1) / 7, "Once" if c.get("repeat", 1) < 2 else f"{c['repeat']:.0f} times")]
        if which == 1:
            slide, every = c.get("bend", 0), c.get("every", 1)
            return [Dial("Slide", (slide + 12) / 24, "None" if not slide else f"from {abs(slide):.0f} {'under' if slide < 0 else 'over'}", True),
                    Dial("Shake", c.get("vibrato", 0) / 2, percent(c.get("vibrato", 0) / 2)),
                    Dial("Strum", (c.get("strum", 0) + 1) / 2, "Together" if not c.get("strum") else "up" if c["strum"] > 0 else "down", True),
                    Dial("Every", (every - 1) / 7, "Time" if every < 2 else f"{every:.0f} times")]
        out = []
        for name, pid, how, far in self._colours():
            p = self.params[pid]
            if pid not in st.locks:
                out.append(Dial(name, .5, "The track's", True))
                continue
            d = math.log2(max(1e-6, st.locks[pid]) / max(1e-6, p.value)) if how == "times" else (st.locks[pid] - p.value) / self._whole(p, how)
            says = f"{d * 12:+.0f} st" if pid.endswith("cutoff") else f"{d:+.0f} st" if pid.endswith("tune") else \
                f"x{2 ** d:.1f}" if how == "times" else f"{d * 100:+.0f}%"
            out.append(Dial(name, min(1.0, max(0.0, .5 + d / far / 2)), says, True))
        return out + [Dial("", 0.0, "")] * (4 - len(out))

    def turn(self, i: int, x: float) -> None:
        page, which = self.page, self.dialset.get(self.page, 0)
        x = min(1.0, max(0.0, x))
        if page == SONG:
            self._turn_song(i, x)
        elif page == SOUND:
            v = self.voice
            if v.drums:
                self.become(v, {**v.sound, **kits.turn(self.kit_specs, v.sound, v.pad, self.kitview, i, x)}, "drum",
                            merge=("kit", v.pad, self.kitview, i))
            elif self.view == PLAYER:
                v.toy.turn(i, x)
            elif v.akai:
                self.become(v, akai.turn(self.plugin(v), v.sound, self.knobs(), i, x), "knob", merge=("akai", v.i, self.view, i))
            elif v.model:
                self.become(v, models.turn(self.model_specs[v.model], v.model, v.sound, self.knobs(), i, x), "control", merge=("model", v.i, self.view, i))
            elif v.source:
                self._turn_tape(v, i, x)
            else:
                self.become(v, {**v.sound, **self.studio.turn(v.sound, self.view, i, x)}, "sound",
                            merge=("sound", v.i, self.view, i))
        elif page == MIX:
            self._turn_mix(which, i, x)
        else:
            self._turn_step(which, i, x)
        self.touch()

    def _turn_song(self, i: int, x: float) -> None:
        if i == 0:
            self.change("tempo", lambda: self.music.transport.bpm, self.music.set_bpm, float(round(60 + x * 120)), ("tempo",))
        elif i == 1:
            self.change("swing", lambda: self.seq.swing, lambda s: setattr(self.seq, "swing", s), float(round(50 + x * 25)), ("swing",))
        elif i == 2:
            n = 1 + round(x * 15)
            if n != self.entry.repeats:
                self.song_edit("times", lambda song: setattr(self.entry, "repeats", n), merge=("times", self.part))
        else:
            to = round(x, 3)
            if to != self.pump:
                self.change("pump", self._pumping, lambda s: self.set_pump(s) if s == to else self._put_pumping(s), to, ("pump",))

    def _pumping(self) -> tuple:
        """How far each makes room for the kick, however it came to: a track's own may have been turned since."""
        ducks = [f"{s}.{what}" for s in (*(v.strips[0] for v in self.voices[1:]), "room_bus") for what in ("duck", "duck_from", "duck_release")]
        return self.pump, {pid: self.params[pid].value for pid in ducks}

    def _put_pumping(self, was: tuple) -> None:
        self.pump = was[0]
        with self.app.history.paused():
            for pid, x in was[1].items():
                self.params.set(pid, x)

    def set_pump(self, x: float) -> None:
        """How far everything makes room for the kick: each by as much as it does."""
        self.pump = x
        with self.app.history.paused():
            for v in self.voices[1:]:
                self.params.set(f"{v.strips[0]}.duck", x * PUMP * (1.0 if v.group in ("Pad", "Bass") else .6))
                self.params.set(f"{v.strips[0]}.duck_from", 8 if x > .01 else 0)
                self.params.set(f"{v.strips[0]}.duck_release", 190)
            self.params.set("room_bus.duck", x * PUMP * .7)
            self.params.set("room_bus.duck_from", 8 if x > .01 else 0)

    def _turn_mix(self, which: int, i: int, x: float) -> None:
        if self.col == 7:
            turned = {"echo.sync": ECHO[round(x * 5)][0]} if i == 0 else (effects.tail, effects.room, effects.glue)[i - 1](x)
            def put(values):
                with self.app.history.paused():
                    for pid, value in values.items():
                        self.params.set(pid, value)
            self.change(("echo time", "echo tail", "room", "glue")[i], lambda: {pid: self.params[pid].value for pid in turned}, put, turned,
                        ("all of it", i))
            return
        v = self.voices[self.col]
        if which > 1:
            p = self.rack.get(v.fx["uid"]) if v.fx else None
            if p:
                self.change("effect", lambda: copy.deepcopy(v.fx), lambda x: self.set_fx(v, x),
                            {**v.fx, "values": akai.turn(p, v.fx["values"], which - 2, i, x)}, ("fx", v.i, which, i))
            return
        if which == 0:
            what, value = (("level", fader_db(x)), ("pan", 0.0 if abs(x - .5) < .02 else x * 2 - 1), ("send_a", x), ("send_b", x))[i]
        elif i < 3:
            what, value = ("eq_low", "eq_mid", "eq_high")[i], 0.0 if abs(x - .5) < .015 else x * 30 - 15
        elif v.drums:
            return
        else:
            if self._ch(v, "duck_from") != 8:
                with self.app.history.paused():      # with no more to it than the dial
                    self._set_ch(v, "duck_from", 8)
            what, value = "duck", x * PUMP
        self._set_ch(v, what, value)

    def _turn_step(self, which: int, i: int, x: float) -> None:
        v = self.voice
        if which == 3:
            if i == 0:
                self.set_length(v, 1 + round(x * 63))
            else:
                what, value = (("rate", SPEEDS[round(x * 3)][0]), ("humanize", round(x, 3)), ("direction", WAYS[round(x * 3)][0]))[i - 1]

                def put(value):
                    with self.seq._lock:
                        for t in v.lanes:
                            if what == "rate" and t.rate != value and self.music.playing:   # keep its place in time
                                t._next = math.ceil(t._next * t.rate / value - 1e-9)
                                t._origin = 0
                            setattr(t, what, value)
                self.change(what, lambda: getattr(v.lanes[0], what), put, value, (what, v.i))
            return
        name = self._step_dials(which)[i].name
        if not name:
            return                               # it has nothing on this dial
        if which == 0 and i < 3:
            what, value = (("velocity", max(.05, x)), ("gate", gate_of(x)), ("chance", max(.05, x)))[i]

            def change(st):
                setattr(st, what, value)
        elif which < 2:
            what, value = (("repeat", 1 + round(x * 7)) if which == 0 else
                           (("bend", round(x * 24 - 12)), ("vibrato", x * 2 if x >= .025 else 0), ("strum", 0 if abs(x - .5) < .04 else x * 2 - 1),
                            ("every", 1 + round(x * 7)))[i])
            plain = value == (1 if what in ("repeat", "every") else 0)

            def change(st):
                st.comps = {**{k: c for k, c in st.comps.items() if k != what}, **({} if plain else {what: float(value)})}
        else:
            _n, pid, how, far = self._colours()[i]
            p, d = self.params[pid], (x - .5) * 2 * far
            y = p.value * 2 ** d if how == "times" else p.value + d * self._whole(p, how)
            own = {pid: min(p.spec.max, max(p.spec.min, y))} if abs(x - .5) > .02 else {}

            def change(st):
                st.locks = {**{k: x for k, x in st.locks.items() if k != pid}, **own}
        self.edit_steps(name.lower(), change, merge=(which, i))

    # -- every frame ------------------------------------------------------------------------------------------------------------
    def heard(self) -> list:
        """[(key, seconds since it started, seconds it was held)] on the track shown, for the pictures."""
        out = [(n[1], self.now - n[2], (self.now if n[3] is None else min(self.now, n[3])) - n[2])
               for n in self.played if n[0] == self.col and n[2] <= self.now]
        out += self._sounding
        return out[-24:]

    def frame(self) -> None:
        now = time.monotonic()
        dt, self.now = min(.1, now - self.now), now
        if self.now - self._load_at > .5:
            self._load_at, self._load_said = self.now, self.audio.engine.load()
        self.sync()
        self._look()
        if self.follows and self.page in (GRID, CLOSE) and self.music.playing and not self._busy():
            self.go_along()
        self.level = max(min(1.0, max(self.outlet.peaks()) * 1.6), self.level * .88)
        v = self.voices[min(self.col, 6)]
        if not v.drums and not v.source:
            self.swing = (self.swing + dt * self.studio.speed(v.sound, self.music.transport.bpm)) % 1000
        self.played = [n for n in self.played if n[3] is None or now - n[3] < 6][-40:]
        inp = self.app.input
        sticks = (*inp.stick("left"), *inp.stick("right"))
        if self.select is not None:
            self._perform(sticks)
            return
        if self._bent != (0.0, 0.0):
            self._perform((0, 0, 0, 0))
        for a in (0, 2):                          # a push that's nearly straight turns only the dial it's along
            x, y = sticks[a], sticks[a + 1]
            if abs(x) < abs(y) * .45:
                sticks = sticks[:a] + (0.0, y) + sticks[a + 2:]
            elif abs(y) < abs(x) * .45:
                sticks = sticks[:a] + (x, 0.0) + sticks[a + 2:]
        if not any(sticks):
            self._idle += dt
            if self._idle > .25:
                self._turning.clear()
            return
        self._idle = 0.0
        if self.page == SOUND and self.view == BLEND and not self.voice.drums and not self.voice.source:
            by = [s * abs(s) * .85 * dt for s in sticks]
            self.move_light(by[0] + by[2], -(by[1] + by[3]))
            return
        for i, s in enumerate(sticks):
            if s:
                x = self._turning.get(i)
                x = min(1.0, max(0.0, (self.dials()[i].at if x is None else x) + s * abs(s) * .85 * dt))
                self._turning[i] = x
                self.turn(i, x)

    def _perform(self, sticks) -> None:
        """SELECT held on a synth's Sound page: the sticks play it. Either one bends it sideways and opens it upwards."""
        v = self.voices[min(self.col, 6)]
        lx, ly, rx, ry = sticks if self.page == SOUND and not v.drums else (0, 0, 0, 0)
        if lx or ly or rx or ry:
            self.select = True
        x, y = (min(1.0, max(-1.0, a + b)) for a, b in ((lx, rx), (ly, ry)))
        bent = (round(x * 2, 2), round(y, 2))
        if self._bending not in (None, v):        # another track's shown now: the last one's let go
            self._unbend()
        if bent != self._bent:
            self._bend(v, bent)
            self._bending, self._bent = v if any(bent) else None, bent

    def _unbend(self) -> None:
        self._bend(self._bending, (0.0, 0.0))
        self._bending, self._bent = None, (0.0, 0.0)

    def _opens(self, v: Voice) -> tuple:
        """(the control that opens a sound, what it's called), or (None, "")."""
        if v.akai:
            plugin = self.plugin(v)
            k = akai.opener(plugin)
            return (None, "") if k is None else (k, plugin.controls[k]["name"])
        if v.model:
            specs = self.model_specs[v.model]
            s = specs[models.opener(specs, v.model)]
            return s, models.name_of(v.model, s)
        if v.source:
            return self.tape_specs["cutoff"], "Brightness"
        if self.studio.at(v.sound, "f1_type") == 0:      # no filter to open: it goes through its wave
            return self.studio.specs["a_position"], "Wave"
        return self.studio.specs["f1_cutoff"], "Brightness"

    def _bend(self, v: Voice, bent: tuple) -> None:
        e = self.audio.engine
        slot = e.slot(v.slot).index
        e.bend(bent[0], slot=slot)
        s, _name = self._opens(v)
        if s is None:
            return
        if v.akai:
            e.set_param(slot, s, min(akai.FULL, max(0, v.sound.get(f"c{s}", 0) + bent[1] * akai.FULL * .4)))
        elif v.model or s.id == "a_position":
            at = min(1.0, max(0.0, norm(s, v.sound.get(s.id, s.default)) + bent[1] * .5))
            e.set_param(slot, s.index, models.value_at(s, at))
        else:
            e.set_param(slot, s.index, min(s.max, max(s.min, v.sound.get(s.id, s.default) * 2 ** (3 * bent[1]))))

    def bending(self) -> list:
        """The four dials while the sticks play the sound, or [] when they don't."""
        if self.select is None or self.page != SOUND or self.voice.drums:
            return []
        (by, far), (s, name) = self._bent, self._opens(self.voice)
        bend = Dial("Bend", (by / 2 + 1) / 2, f"{by:+.1f} st" if by else "As it is", True)
        opens = Dial(name, (far + 1) / 2, f"{far * 100:+.0f}%" if far else "As it is", True) if s is not None else Dial("", 0.0, "")
        return [bend, opens] * 2

    @property
    def player(self) -> Player:
        return self.voice.toy

    # -- what the Studio's pictures ask for -----------------------------------------------------------------------------------------
    @property
    def sound(self) -> dict:
        return self.voice.sound

    @property
    def transport(self):
        return self.music.transport

    @property
    def playing(self) -> bool:
        return self.music.playing

    def beat(self) -> float:
        return self.music.transport.position()

    def key_name(self, key: int, voice: Voice | None = None) -> str:
        if (voice or self.voices[min(self.col, 6)]).chopped and 0 <= key - tapes.FIRST < tapes.PIECES:
            return f"Cut {key - tapes.FIRST + 1}"
        return f"{NOTES[key % 12]}{key // 12 - 1}"

    # -- songs ------------------------------------------------------------------------------------------------------------------------
    def fresh(self) -> None:
        """An empty song, with a band ready."""
        self.stop()
        with self.app.history.paused(), self.seq._lock:
            for t in self.seq.tracks:
                for p in range(PATTERNS):
                    t._patterns[p] = [Step() for _ in range(64)]
                t._lengths = [16] * PATTERNS
                t.rate, t.humanize, t.direction, t.pattern, t.mute = .25, 0.0, "FORWARD", 0, False
            self.seq.song = [SongEntry({t.name: 0 for t in self.seq.tracks}, 1)]
            self.seq.swing = 50.0
            self.part = self.row = 0
            self.mark = None
            self.live.clear()
            for v in self.voices:
                v.toy = Player()
                self.thaw(v, say=False)
                self.set_fx(v, None)
                for s in v.strips:
                    for what in ("level", "pan", "send_a", "send_b", "eq_low", "eq_mid", "eq_high", "mute", "solo"):
                        self.params.set(f"{s}.{what}", 0.0)
            effects.fresh(self.params)
            self.use(self.voices[0], "Deep")
            for v, (g, n) in zip(self.voices[1:], START):
                self.use(v, n, g)
            self._set_ch(self.voices[0], "level", -4.0)
            self._set_ch(self.voices[0], "send_b", .1)
            for v, room, echo in zip(self.voices[1:], (0, .35, .25, .3, .2, .4), (0, 0, .2, .3, .3, 0)):
                self.params.set(f"{v.strips[0]}.level", -6.0)
                self.params.set(f"{v.strips[0]}.send_b", room)
                self.params.set(f"{v.strips[0]}.send_a", echo)
            self.set_pump(self.pump)
        self.sync()
        self.touch()

    def to_dict(self) -> dict:
        return {"voices": [{"sound": dict(v.sound), "name": v.name, "group": v.group, "edited": v.edited, "octave": v.octave, "source": v.source, "frozen": v.frozen, "fx": v.fx,
                            "toy": v.toy.to_dict(), **({"tables": list(v.tables)} if v.tables != tables.NONE else {})}
                           for v in self.voices], "key": self.key, "scale": self.scale, "pump": self.pump, "part": self.part,
                "song": [e.to_dict() for e in self.seq.song], "light": list(self.light), "corners": [[n, x, *([list(own)] if own != tables.NONE else [])] for n, x, own in self.corners],
                "effects": "prismo"}

    def load(self, d: dict) -> None:
        if d.get("effects") != "prismo":            # its echo, room and glue are Pocketry's
            with self.app.history.paused():
                effects.from_before(self.params)
        for v, s in zip(self.voices, d.get("voices", ())):
            v.name, v.group, v.edited = str(s.get("name", "")), str(s.get("group", "")), bool(s.get("edited"))
            v.octave = min(6, max(0, int(s.get("octave", 3))))
            v.toy = Player()
            v.toy.load(s.get("toy") or {})
            self.thaw(v, say=False)
            got, source, fx = s.get("sound") or {}, s.get("source"), s.get("fx")
            self.set_source(v, source if not v.drums and models.known(source) or isinstance(source, dict) and source.get("kind") in
                            (("font",) if v.drums else ("real", "mine", "font", "akai")) else None)
            self.set_fx(v, {"uid": str(fx["uid"]), "name": str(fx["name"]), "program": int(fx.get("program", 0)),
                            "values": {k: float(x) for k, x in fx["values"].items() if k in self.akai_specs}} if isinstance(fx, dict) and not v.drums else None)
            self.set_tables(v, tables.NONE if v.source else tables.clean(s.get("tables")))
            v.sound = {}
            specs = self.specs_of(v)
            self.put_sound(v, self.studio.clean(got) if not v.drums and not v.source else
                           {k: float(x) for k, x in got.items() if k in specs})
        if len(d.get("corners") or ()) == 4:
            self.corners = [(str(n), self.studio.clean(x), tables.clean(own[0] if own else None)) for n, x, *own in d["corners"]]
        light = d.get("light") or (.5, .5)
        self.light = (min(1.0, max(0.0, float(light[0]))), min(1.0, max(0.0, float(light[1]))))
        self.key, self.scale = int(d.get("key", 9)) % 12, min(len(SCALES) - 1, max(0, int(d.get("scale", 5))))
        self.pump = min(1.0, max(0.0, float(d.get("pump", .55))))
        if d.get("song"):
            self.seq.song = [SongEntry.from_dict(e) for e in d["song"]]
        self.part, self.row, self.mark = max(0, int(d.get("part", 0))), 0, None
        self.seq.song_mode = False
        self.view = self.view if self.view in self.views() else self.views()[0]
        self.sync()
        self.touch()
        for v, s in zip(self.voices[1:], (d.get("voices") or ())[1:]):
            if s.get("frozen"):
                self.freeze(v)


def letter(p: int) -> str:
    return PATTERN_NAMES[p]
