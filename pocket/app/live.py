# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""Playing a song live: the part that's cued comes in on the next bar and goes
round until another is; tracks drop out and come back on the bar; a button
held is a drum fill, another a stutter. None of it changes the song.
"""
from __future__ import annotations

import math

import kits

SN, S2, LT, MT, HT, CR, KK = (kits.PADS.index(n) for n in ("Snare", "Snare 2", "Low tom", "Mid tom", "High tom", "Crash", "Kick"))
ROLL = ((SN, .45), (SN, .5), (S2, .55), (SN, .6), (SN, .65), (S2, .7), (HT, .75), (HT, .8), (SN, .75), (MT, .8), (MT, .85), (SN, .8),
        (LT, .85), (LT, .9), (SN, .9), (S2, .95))


class Live:
    def __init__(self, desk):
        self.desk = desk
        self.on = False              # the song page is for playing live
        self.hold = None             # the part going round, or None to let the song run on
        self.filling = False
        self._from = None            # the beat a fill began on
        self._upto = 0.0
        self._ends = False           # a fill was let go: it lands on the next beat

    def clear(self) -> None:
        """Nothing cued, nobody dropped out."""
        self.hush()
        self.hold = None
        for v in self.desk.voices if hasattr(self.desk, "voices") else ():
            for t in v.lanes:
                t.live_mute = t.live_cue = None

    def hush(self) -> None:
        self.filling, self._from, self._ends = False, None, False
        if "punch.effect" in self.desk.audio.params and self.desk.audio.params["punch.effect"].value:
            self.desk.audio.punch(0, "punch")

    # -- parts
    def cue(self, part: int) -> None:
        """This part next, on the bar, and round it goes. Stopped, it starts."""
        d = self.desk
        if not d.whole:
            d.part = part
            d.play(True)
        else:
            d.seq.jump_to_part(part)
        self.hold = part
        d.version += 1

    def carry_on(self) -> None:
        """Let the song run on from here, or keep this part going round."""
        self.hold = (self.desk.seq.playing_entry if self.desk.whole else self.desk.part) if self.hold is None else None
        self.desk.version += 1

    @property
    def coming(self) -> int | None:
        """The part that's cued and not here yet."""
        if not self.desk.whole:
            return None
        p = self.desk.seq.pending_jump
        return None if p is None or p == self.desk._now_part else p

    # -- tracks
    def out(self, voice) -> bool | None:
        """Dropped out by hand (True), brought in (False), or as the song has it (None)."""
        return voice.lanes[0].live_mute

    def waiting(self, voice) -> bool:
        return voice.lanes[0].live_cue is not None

    def flip(self, voice) -> None:
        """Out on the next bar, or back in. Pressed again before then: never mind."""
        d = self.desk
        with d.seq._lock:
            if self.waiting(voice):
                for t in voice.lanes:
                    t.live_cue = None
                return
            now = voice.lanes[0].live_mute
            quiet = now if now is not None else d.muted(voice, d._now_part)
            if not d.music.playing:
                for t in voice.lanes:
                    t.live_mute = not quiet
                return
            ahead = max(max(d.seq.step_beat(t, t._next), t._next * t.rate) for t in voice.lanes)
            bar = math.ceil(max(ahead, d.beat()) / 4 - 1e-9) * 4.0
            for t in voice.lanes:
                t.live_cue = (bar, not quiet)
        d.version += 1

    # -- held
    def fill(self, down: bool) -> None:
        if down and self.desk.music.playing:
            self.filling, self._from = True, None
        elif self.filling:
            self.filling, self._ends = False, True
        self.desk.version += 1

    def stutter(self, down: bool) -> None:
        self.desk.audio.punch("ROLL" if down and self.desk.music.playing else 0, "punch")
        self.desk.version += 1

    # -- in time (the sequencer's thread, its lock held)
    def advance(self, seq, until: int) -> None:
        t = seq.transport
        if not t.playing:
            return
        to = t.beat_at(until)
        if self.hold is not None and seq.song_mode and seq.song and seq.pending_jump is None:
            found = seq.entry_at(max(0.0, to))
            if found and found[0] == min(self.hold, len(seq.song) - 1) and seq.entry_beats(found[1]) - found[2] < 1.6:
                seq.jump_to_part(found[0], at="part")
        if not (self.filling or self._ends):
            return
        hit = lambda pad, vel, beat: self._hit(seq, pad, vel, beat)            # noqa: E731
        if self._from is None:
            self._from = self._upto = math.ceil(max(to, t.position()) * 4 - 1e-9) / 4
        while self._upto < to:
            k = round((self._upto - self._from) * 4)
            if self._ends:
                if abs(self._upto - round(self._upto)) < 1e-6:                 # it lands on the beat
                    hit(CR, .9, self._upto)
                    hit(KK, .95, self._upto)
                    self._ends, self._from = False, None
                    return
            pad, vel = ROLL[k % 16]
            hit(pad, vel, self._upto)
            self._upto += .25

    @staticmethod
    def _hit(seq, pad: int, vel: float, beat: float) -> None:
        e, at = seq.engine, seq.transport.frame_at(beat)
        slot = e.slot("kick" if pad == 0 else "kit").index
        seq._send(e.note_on(kits.FIRST + pad, vel, slot=slot, when=at))
        seq._send(e.note_off(kits.FIRST + pad, slot=slot, when=at + 2400))
