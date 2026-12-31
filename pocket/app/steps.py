# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""The desk's notes: putting, moving and copying them, and playing them by hand."""
from __future__ import annotations

import copy

import kits
import tapes
from band import CLOSE, GRID, LONGEST, Voice
from player import DOTS, SCALES

from pocketry.audio.sequencing.sequencer import Step


class DeskSteps:
    """What the desk does with steps."""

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
