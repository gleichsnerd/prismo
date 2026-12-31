# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""The test song: one part for each of the synth's dearer tricks, then all of them at once, played with
everything measured. After it, a recording is played as each kind of wave there is, for what that costs.

What it finds is written to user/tests, a file each time, so one can be put beside another. The song itself
is never saved, and what was open before it comes back when it ends.
"""
from __future__ import annotations

import array
import logging
import math
import os
import time
import wave
from pathlib import Path

import pygame
import tables
from starter import hits, n

from pocketry.audio.sequencing.sequencer import SongEntry, Step

log = logging.getLogger("pocketry")
NAME = "Test song"
HOLD = 5.0                          # seconds each kind of wave made from a recording is held
SETTLE = 1.5                        # and what came before is left to die away
WAIT = 40.0                         # and what's loading is waited for
KINDS = ((1.0, "played as it is"), (2.0, "a cloud of grains"), (3.0, "its tone, held"))
PARTS = ("drums and a plain bass", "an LFO drawn by hand, on the filter", "a wavetable turning into another", "three wavetables at once",
         "one wave moved by another, as fast as sound", "two filters and six effects", "all of it", "all of it, busier")
RATE = 48000


def table(name: str, waves) -> str:
    """A table from how loud each harmonic is, a dict for each of its waves."""
    sine = [math.sin(math.tau * j / tables.POINTS) for j in range(tables.POINTS)]
    out = []
    for loud in waves:
        w = [sum(a * sine[h * j % tables.POINTS] for h, a in loud.items()) for j in range(tables.POINTS)]
        peak = max(map(abs, w))
        out.append([.95 * x / peak for x in w])
    return tables.to_text(name, out)


def sounds() -> list:
    """[(name, values, tables)] for the six tracks: what each part's about."""
    around = lambda at, wide: {h: math.exp(-((h - at) / wide) ** 2) + .25 / h for h in range(1, 25)}
    voice = table("Voice", [around(2 + 1.2 * k, 1.5 + .2 * k) for k in range(8)])
    bell = table("Bell", [{1: .5, 3 + k: .8, 7 + k: .6, 12 + k: .4} for k in range(8)])
    saw = table("Saw", [{h: 1 / h for h in range(1, 4 * k + 5)} for k in range(8)])
    steps = [x for level in (1, -.6, .4, -1, .8, -.2, .1, -1) for x in [level] * 16]
    env = {"env_attack": 8.0, "env_release": 250.0}
    return [
        ("Plain bass", {"a_position": .4, "a_octave": -1.0, "f1_cutoff": 500.0, "sub_level": .4, **env}, tables.NONE),
        ("Drawn LFO", {"a_position": .8, "f1_type": 2.0, "f1_cutoff": 500.0, "lfo2_shape": 7.0, "lfo2_rate": 1.0, "mod1_source": 5.0, "mod1_dest": 17.0,
                       "mod1_amount": .35, **env}, tables.with_rest((saw, None, None), {"shapes": [{"lfo": 2, "points": steps}]})),
        ("Morph", {"a_position": .3, "a_morph": .5, "lfo3_rate": .3, "mod1_source": 6.0, "mod1_dest": 267.0, "mod1_amount": .5, "mod2_source": 6.0, "mod2_dest": 4.0,
                   "mod2_amount": .3, "f1_cutoff": 6000.0, **env}, tables.with_rest((voice, None, None), {"morphs": [{"n": 1, "table": bell}]})),
        ("Three waves", {"b_level": .5, "c_level": .4, "b_octave": 1.0, "c_octave": -1.0, "a_unison": 3.0, "a_detune": .2, "a_position": .5, "b_position": .5,
                         "c_position": .5, "f1_cutoff": 4000.0, **env}, (saw, bell, voice)),
        ("Fast", {"a_position": .15, "b_level": .5, "b_position": 0.0, "b_octave": 1.0, "b_semi": 6.0, "b_route": 4.0, "mod1_source": 36.0, "mod1_dest": 1.0,
                  "mod1_amount": .8, "f1_cutoff": 7000.0, **env}, (saw, None, None)),
        ("Filters, effects", {"a_position": .7, "f1_cutoff": 3000.0, "f2_type": 4.0, "f2_cutoff": 200.0,
                              **{f"fx{k + 1}_type": x for k, x in enumerate((9.0, 3.0, 5.0, 2.0, 8.0, 1.0))}, **{f"fx{k}_mix": .3 for k in range(1, 7)}, **env},
         (saw, None, None))]


def write(d) -> None:
    """Put the song here, in place of what's open."""
    d.stop()
    d.fresh()
    seq = d.seq
    with d.app.history.paused(), seq._lock:
        d.music.set_bpm(120)
        d.use(d.voices[0], "Deep")
        for v, (name, values, own) in zip(d.voices[1:], sounds()):
            d.put_state(v, (d.studio.clean(values), name, "Test", False, None, own))

        def put(t, p, steps, length=32):
            t._patterns[p] = [steps.get(i, Step()) for i in range(64)]
            t._lengths[p] = length

        def notes(text, every, long):
            return {i * every: Step(True, [n(x) for x in chord.split("+")], .8, long) for i, chord in enumerate(text.split())}
        for lane, (some, more) in {0: ("X.......X.......", "X..x..X...X...x."), 2: ("....X.......X...", "....X.......X..o")}.items():
            for p, text in ((1, some), (2, more)):
                got = hits(text * 2)
                for st in got.values():
                    st.notes = [36 + lane]
                put(d.voices[0].lanes[lane], p, got)
        for t in d.voices[0].lanes:
            t._lengths[1] = t._lengths[2] = 32
        chords = "A3+C4+E4+A4 F3+A3+C4+F4"
        lines = [(notes("A2 A2 C3 A2 F2 F2 A2 G2", 4, 3.0), notes("A2 A3 A2 C3 A2 A3 G2 E2 F2 F3 F2 A2 F2 F3 G2 E3", 2, 1.6))]
        lines += [(notes(chords, 16, 15.0), notes(chords.replace(" ", " " + chords.split()[0] + " "), 8, 7.5))] * 5
        for v, both in zip(d.voices[1:], lines):
            for p, steps in enumerate(both, 1):
                put(v.lanes[0], p, steps)

        def part(on, busy=False):
            playing = {t.name: (2 if busy else 1) if v.i in on or v.drums else 0 for v in d.voices for t in v.lanes}
            return SongEntry(playing, 2)
        seq.song = [part({1}), *(part({1, k}) for k in range(2, 7)), part(set(range(1, 7))), part(set(range(1, 7)), True)]
        for v in d.voices[1:]:
            d._set_ch(v, "level", -12.0)
        d.part, d.row, d.col = 0, 0, 1
    d.sync()
    d.settle()
    d.touch()


def _said(path: str, key: str) -> float:
    """A number of the system's, in MB."""
    try:
        return next(float(x.split()[1]) / 1024 for x in Path(path).read_text().splitlines() if x.startswith(key + ":"))
    except (OSError, StopIteration, ValueError, IndexError):
        return 0.0


def memory() -> tuple:
    """(what this app has, what's still free), in MB."""
    return _said("/proc/self/status", "VmRSS"), _said("/proc/meminfo", "MemAvailable")


class Measure:
    """What one stretch of sound costs, looked at each frame."""

    def __init__(self, d, name: str):
        self.d, self.name, self.loads, self.dear, self.peak, self.frames, self.hitch = d, name, [], {}, 0.0, 0, 0.0
        self.began = self.last = time.monotonic()
        self.was, self.spent = self._trouble(), list(d.app.spent)
        self.pages = {}

    def _trouble(self) -> tuple:
        audio = self.d.audio
        return (*getattr(audio.backend, "trouble", lambda: (0, 0))(), audio.engine.dropped)

    def frame(self) -> None:
        e, now = self.d.audio.engine, time.monotonic()
        self.hitch, self.last = max(self.hitch, now - self.last), now
        if now - self.began > SETTLE:
            self.loads.append(e.load())
        self.frames += 1
        page = self.d.view if self.d.page == "Sound" and not self.d.voice.drums else self.d.page
        self.pages[page] = self.pages.get(page, 0) + 1
        if self.frames % 15 == 0 and now - self.began > SETTLE:
            for s in e.slots:
                self.dear[s.key] = max(self.dear.get(s.key, 0.0), e.load(s.index))
            self.peak = max(self.peak, e.load_peak())

    def line(self) -> str:
        loads = self.loads or [0.0]
        late, gaps, dropped = (b - a for a, b in zip(self.was, self._trouble()))
        mine, free = memory()
        think, draw, show = (1000 * (b - a) / max(1, self.frames) for a, b in zip(self.spent, self.d.app.spent))
        page = max(self.pages, key=self.pages.get, default="")
        dear = "  ".join(f"{k} {100 * x:.0f}%" for k, x in sorted(self.dear.items(), key=lambda x: -x[1])[:4] if x >= .005)
        return (f"{self.name:46} {100 * sum(loads) / len(loads):4.0f}% {100 * max(loads):4.0f}% {100 * self.peak:5.0f}% {late:5} {gaps:4} {dropped:7} "
                f"{self.frames / max(.001, self.last - self.began):4.0f} {1000 * self.hitch:5.0f} {think:6.1f} {draw:5.1f} {show:5.1f}  {page:7} {mine:6.0f} {free:6.0f}  {dear}")


class Check:
    """Plays the test song through once and writes down what it took. START stops it, and what there is by then is kept."""

    def __init__(self, d, name: str = NAME):
        app = d.app
        self.name, self.before_it = name, (app._doc(), app.project_name, app.autosave.dirty)
        self.d, self.stage, self.since, self.now, self.lines, self.said = d, "loading", time.monotonic(), None, [], None
        self.made, self.kind, self.problem, self.since_loading = None, 0, "", None
        write(d)
        app.history.clear()
        app.project_name = name

    @property
    def open(self) -> bool:
        """Whether the test song is what's open. (Whatever else is opened has a name of its own.)"""
        return self.before_it is not None and self.d.app.project_name == self.name

    @property
    def running(self) -> bool:
        return self.stage != "done"

    def frame(self) -> None:
        if self.running:
            try:
                getattr(self, "_" + self.stage)()
            except Exception as exc:  # what's been found so far is worth having whatever happens
                log.warning("test song: %r", exc)
                self._finish(f"It stopped: {exc!r}")

    def _go(self, stage: str) -> None:
        self.stage, self.since = stage, time.monotonic()

    def _measure(self, name: str) -> None:
        self._close()
        self.now = Measure(self.d, name)
        self.d.app.toast(f"Test: {name}", 4)

    def _close(self) -> None:
        if self.now:
            self.lines.append(self.now.line())
        self.now = None

    def _loading(self) -> None:
        if not self.d.audio.loading or time.monotonic() - self.since > WAIT:
            self.d.part = 0
            self.d.play(True)
            self.said = None
            self._go("song")

    def _song(self) -> None:
        d = self.d
        if not d.music.playing:
            self._finish("Stopped before the end." if time.monotonic() - self.since > .5 or self.said is not None else "It wouldn't play.")
            return
        at = d._now_part
        if at is None:
            return
        if self.said is not None and at < self.said:         # round again
            self._close()
            d.stop()
            self.lines.append("")
            self._go("record")
            self._record_one()
            return
        if at != self.said:
            self.said = at
            self._measure(f"{at + 1}  {PARTS[at]}")
        d.go_along()              # (a page that hardly moves says little about what it takes to draw)
        self.now.frame()

    # -- a recording as a wave -----------------------------------------------------------------------------
    def _record_one(self) -> None:
        """Make a recording and give it to a synth, beside everything else."""
        d = self.d
        d_path = d.app.user_dir / "tests" / "tone.wav"
        d.app.toast("Test: a recording as a wave", 4)

        def go():
            try:
                d_path.parent.mkdir(parents=True, exist_ok=True)
                one = array.array("h", (int(9000 * (math.sin(t := math.tau * 220 * i / RATE) + .5 * math.sin(2 * t) + .3 * math.sin(3 * t))) for i in range(RATE)
                                        for _side in (0, 1)))
                with wave.open(str(d_path), "wb") as f:
                    f.setparams((2, 2, RATE, 0, "NONE", ""))
                    for _ in range(20):
                        f.writeframes(one.tobytes())
                self.made = True
            except Exception as exc:  # said in what's written
                self.problem, self.made = repr(exc), False
        d._beside(go)

    def _ours(self) -> bool:
        """Whether the test song is still what's open, and left alone."""
        if self.open and self.d.voices[1].name == "Plain bass" and not self.d.music.playing:
            return True
        self._finish("Something else was played or opened before the end.")
        return False

    def _record(self) -> None:
        if self.made is None:
            if time.monotonic() - self.since > WAIT:
                self._finish("The recording took too long to load.")
            return
        if not self.made:
            self._finish(f"The recording couldn't be loaded: {self.problem}")
            return
        if not self._ours():
            return
        d = self.d
        if self.since_loading is None:
            self.since_loading, self.before = time.monotonic(), memory()
            d.set_tables(d.voices[1], tables.with_rest(tables.NONE, {"samples": [{"n": 1, "path": str(d.app.user_dir / "tests" / "tone.wav"), "note": 57.0}]}))
        if "t1" in d.audio.loading:
            if time.monotonic() - self.since_loading > WAIT:
                self._finish("The recording took too long to load.")
            return
        if ("recording", 0) not in d._tabled.get("t1", {}):
            self._finish("The recording couldn't be loaded.")
            return
        after = memory()
        self.lines.append(f"A recording of 20 seconds took {after[0] - self.before[0]:.0f} MB and {time.monotonic() - self.since_loading:.1f} s to load")
        self._hold(0)
        self._go("held")

    def _hold(self, k: int) -> None:
        d, self.kind = self.d, k
        e, slot = d.audio.engine, d.audio.engine.slot("t1").index
        e.all_notes_off(slot=slot)
        d.put_sound(d.voices[1], d.studio.clean({"a_type": KINDS[k][0], "a_position": .3, "f1_type": 0.0}))
        for key in (57, 60, 64, 69):
            e.note_on(key, .7, slot=slot)
        self._measure(f"a recording, {KINDS[k][1]}, four notes")

    def _held(self) -> None:
        if not self._ours():
            return
        self.now.frame()
        if time.monotonic() - self.since > HOLD:
            if self.kind + 1 < len(KINDS):
                self._hold(self.kind + 1)
                self._go("held")
            else:
                self._finish("")

    # -- the end -------------------------------------------------------------------------------------------
    def _finish(self, how: str) -> None:
        d = self.d
        self.stage = "done"
        if self.open:
            d.stop()
        if self.now and self.now.frames:
            self._close()
        self.now = None
        try:
            d.audio.engine.all_notes_off(slot=d.audio.engine.slot("t1").index)
            (d.app.user_dir / "tests" / "tone.wav").unlink(missing_ok=True)
        except (OSError, RuntimeError, KeyError) as exc:
            log.warning("test song: %r", exc)
        try:
            self._write(how)
            d.app.toast(f"The test's done{'' if not how else ' early'}. It's in user/tests", 12)
        except OSError as exc:
            d.app.toast(f"The test's done, but it couldn't be written: {exc}", 8)
        self._put_back()

    def _put_back(self) -> None:
        """What was open before the test, unless something else has been opened since."""
        app, ours = self.d.app, self.open
        (doc, name, dirty), self.before_it = self.before_it, None
        if ours:
            app._load_parts(doc)
            app.history.clear()
            app.project_name = name
            app.autosave.dirty = dirty

    def _write(self, how: str) -> None:
        d, audio = self.d, self.d.audio
        folder = d.app.user_dir / "tests"
        folder.mkdir(parents=True, exist_ok=True)
        path = folder / f"test {time.strftime('%Y-%m-%d %H.%M.%S')}.txt"
        clocks = sorted(Path("/sys/devices/system/cpu/cpufreq").glob("policy*/scaling_cur_freq"))
        text = [f"Prismo's test song, {time.strftime('%Y-%m-%d %H:%M:%S')}",
                f"{os.uname().machine}, {os.cpu_count()} cores at {'/'.join(f'{float(c.read_text()) / 1000:.0f}' for c in clocks) or '?'} MHz, "
                f"{_said('/proc/meminfo', 'MemTotal'):.0f} MB of memory; {audio.backend.name}, blocks of {getattr(audio.backend, 'period', audio.backend.block)} "
                f"at {audio.sample_rate} Hz; {pygame.display.get_driver()} at {'x'.join(map(str, d.app.display.get_size()))}", "",
                f"{'':46}  cpu  most block  late gaps dropped  fps  wait  think  draw  show  page        MB   free  dearest", *self.lines, "", how or "It played to the end.",
                "cpu: the share of real time it takes to make the sound, on average and at most; block: the worst block of it. late, gaps, dropped: "
                "blocks that were, each heard as a crackle. fps, wait: the picture's frames a second, and the longest between two (ms). "
                "think, draw, show: what a frame takes to work out, to draw and to put on the display (ms); page: what was on it. "
                "MB, free: the memory it has, and what's left.", ""]
        path.write_text("\n".join(text))


def start(d, name: str = NAME) -> None:
    d.app.autosave.save()                     # what's open now can be come back to, even if this is never finished
    d.check = Check(d, name)


def never_kept(d) -> None:
    """Sees to it that no save, asked for or by itself, keeps the test song."""
    app = d.app
    save, by_itself = app.save, app.autosave.save

    def asked(name=None):
        if d.check and d.check.open:
            app.toast("The test song isn't kept. Yours is back when it ends", 4)
            return None
        return save(name)
    app.save = asked
    app.autosave.save = lambda *a, **kw: False if d.check and d.check.open else by_itself(*a, **kw)
