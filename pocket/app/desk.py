# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""Prismo's song and the band that plays it: a song is parts that each say which
pattern every track plays. There is always at least one part, and what's on
screen is always a part's, so there is one answer to "what am I editing?".

What it does with notes, sounds and dials is in steps.py, sounds.py and dials.py.
"""
from __future__ import annotations

import copy
import os
import threading
import time
from pathlib import Path

import akai
import check
import effects
import flags
import kits
import models
import past
import tables
import tapes
from band import CLOSE, GRID, MIX, NOTES, PATTERNS, SONG, SOUND, SYNTHS, WINDOW, ToyPlayer, Voice
from dials import DeskDials
from heard import Heard
from live import Live
from player import SCALES, TOYS, Player
from sounds import DeskSounds
from steps import DeskSteps
from studio import BLEND, HUES, PLAYER, WAVE, Dial, Studio, library, norm
from waves import Waves

from pocketry.audio import Audio, Music
from pocketry.audio.host import profile
from pocketry.audio.sequencing.sequencer import SongEntry, Step
from pocketry.prismo import Prismo

CORNERS = ("Dark drone", "Glass keys", "Growling bass", "Voices")
BUSY = 4.0                                  # seconds after a button that the pages stay put
FACTORY = {"Reese": ("Bass", "Growling bass"), "Wobble": ("Bass", "Wobble"), "Glass pad": ("Pad", "Glass pad"),
           "Wide saws": ("Lead", "Wide saws"), "Pluck": ("Pluck", "Pluck"), "Comb bell": ("Keys", "Bell")}
START = (("Bass", "Round bass"), ("Pad", "Film strings"), ("Keys", "Glass keys"), ("Lead", "Soft flute"),
         ("Pluck", "Echo pluck"), ("Pad", "Voices"))
BLOCK = 512                                 # frames of sound made at a time
VOICES = 6                                  # notes at once a track may have, so one can't take the whole Brick


class Desk(DeskSteps, DeskSounds, DeskDials):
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
        check.never_kept(self)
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
        self.past_dir = app.user_dir / "history"
        self.writing = None                       # the thread that's making a set, if it's long about it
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
    def tidy(self) -> None:
        """Delete what's kept of sets' histories that no song needs, once it's quiet after the opening."""
        t = threading.Timer(30, past.tidy, (self.past_dir, self.app.user_dir, self.app.projects_dir))
        t.daemon = True
        t.start()

    def fresh(self) -> None:
        """An empty song, with a band ready."""
        self.past: str | None = None        # what came before, if it's from a set that had some: see past.py
        self.past_from: str | None = None   # and the set's file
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
                "song": [e.to_dict() for e in self.seq.song], **({"past": self.past, "past_from": self.past_from} if self.past else {}), "light": list(self.light), "corners": [[n, x, *([list(own)] if own != tables.NONE else [])] for n, x, own in self.corners],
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
        self.past, self.past_from = past.clean(d.get("past")), d.get("past_from")
        past.resume(self.past_dir, self.past, self.past_from)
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
