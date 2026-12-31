# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""What each button does, on each of the pages."""
import time

import kits
from band import CLOSE, GRID, MIX, PAGES, SONG, SOUND
from menu import Settings
from pages import BENT, HAND, note_rows

MOVES = {"LEFT": (-1, 0), "RIGHT": (1, 0), "UP": (0, -1), "DOWN": (0, 1)}


class Pad:
    """What each button does, page by page."""

    def __init__(self, desk):
        self.d = desk
        self.a = None            # A is down: whether anything's been done with it
        self.pressing = set()    # L2 a fill, R2 a stutter: those held
        self.was_on = False      # and whether there was a note there already

    def __call__(self, ev) -> bool:
        d, b, press = self.d, ev.button, ev.kind == "press"
        if b not in ("START", "L1", "R1", "MENU"):        # (those don't change what's under the cursor)
            d.busy_at = time.monotonic()
        if b == "SELECT":
            return self.select(ev)
        hands = d.select is None and ((d.page == SOUND and not d.voice.drums) or (d.hands and d.page in (GRID, CLOSE)))
        if b in HAND and (hands or b in d.held):
            if ev.kind != "repeat":
                d.note(b, HAND.index(b), press)
            return True
        if b in ("L2", "R2") and (b in self.pressing or (ev.kind != "release" and d.page == SONG and d.live.on and d.select is None)):
            if ev.kind != "repeat":
                self.hold(b, press)
            return True
        if ev.kind == "release":
            if b == "A" and self.a is not None:
                used, self.a = self.a, None
                self.a_up(used)
            return b == "A"
        if b == "START" and press:
            if d.select is not None:
                d.select = True
                if d.page == SOUND and d.toying:
                    d.write_toy()
                else:
                    d.play(True)
            else:
                d.toggle()
            return True
        if b == "MENU" and press:
            if d.hands and d.page in (GRID, CLOSE):
                d.let_go()
                d.hands = d.writing = False
                d.version += 1
                return True
            if d.page == SONG and d.live.on:
                d.live.on = False
                d.live.clear()
                d.version += 1
                return True
            d.let_go()
            for held in list(self.pressing):    # it won't be here to be told when they're let go
                self.hold(held, False)
            d.select = self.a = None
            d.app.push(Settings(d))
            return True
        if d.select is not None:
            d.select = True
            if b in BENT and d.page == SOUND and not d.voice.drums:
                if press:
                    d.note(b, HAND.index(b), True)
                return True
            return self.with_select(b, press)
        if b in ("L1", "R1") and press:
            d.let_go()
            d.hands = d.writing = False
            self.a = None
            if d.live.on:
                d.live.on = False
            d.page = PAGES[(PAGES.index(d.page) + (1 if b == "R1" else -1)) % len(PAGES)]
            if d.page != MIX:
                d.col = min(d.col, 6)
            d.settle()
            return True
        if b in ("L2", "R2"):
            self.shoulder(1 if b == "R2" else -1)
            return True
        return getattr(self, {SONG: "song", GRID: "grid", CLOSE: "close", SOUND: "pads", MIX: "mix"}[d.page])(b, press)

    def hold(self, b, press) -> None:
        (self.pressing.add if press else self.pressing.discard)(b)
        (self.d.live.fill if b == "L2" else self.d.live.stutter)(press)

    def select(self, ev) -> bool:
        d = self.d
        if ev.kind == "press":
            d.select = False
        elif ev.kind == "release" and d.select is not None:
            used, d.select = d.select, None
            if not used:
                if d.page == SOUND:
                    d.next_kind()
                elif d.hands and d.page in (GRID, CLOSE):
                    d.writing = not d.writing
                elif d.page in (GRID, CLOSE, SONG):
                    d.mark = None
                    d.set_mute(d.voice, not d.muted(d.voice))
        d.version += 1
        return True

    def with_select(self, b, press) -> bool:
        d = self.d
        x, y = MOVES.get(b, (0, 0))
        if b in ("L1", "R1"):
            if d.page == SOUND and d.view == "Blend" and not d.voice.drums and not d.voice.source:
                d.step_corner(1 if b == "R1" else -1)
            elif d.col < 7:
                d.step_sound(1 if b == "R1" else -1)
        elif b in ("L2", "R2"):
            self.octave(1 if b == "R2" else -1)
        elif d.page == MIX and b == "X" and press:
            v = d.voice
            if d.col < 7:
                d.thaw(v) if v.frozen else d.freeze(v)
        elif d.page == SONG and y:
            d.move_part(y)
        elif d.page == SOUND and x:
            d.col = (d.col + x) % 7
            d.settle()
        elif d.hands and d.page in (GRID, CLOSE):
            if x or y:
                d.row = (d.row + (x or y)) % d.voice.length
            elif b == "B":
                d.take()
            d.version += 1
        elif d.page in (GRID, CLOSE):
            if x or y:
                if d.mark is None:
                    d.mark = d.row
                by = y if d.page == GRID else x
                d.row = max(0, min(d.voice.length - 1, d.row + by))
            elif press and b == "A":
                d.copy()
            elif press and b == "B":
                if d.mark is None:
                    d.mark, d.row = 0, d.voice.length - 1
                rows = d.mark
                d.copy_quiet()
                d.take()
                d.row = min(rows, d.row)
            elif press and b == "X":
                d.paste()
            elif press and b == "Y":
                d.app.undo()
            d.version += 1
        elif press and b == "Y":
            d.app.undo()
        return True

    def octave(self, by: int) -> None:
        v = self.d.voices[min(self.d.col, 6)]
        self.d.let_go()
        v.octave = min(6, max(0, v.octave + by))
        self.d.touch()

    def shoulder(self, by: int) -> None:
        d = self.d
        if d.page == SOUND:
            if d.voice.drums:
                d.kitview = (d.kitview + 1) % len(kits.DIALS)
            else:
                views = d.views()
                d.view = views[((views.index(d.view) if d.view in views else 0) + by) % len(views)]
            d._turning.clear()
        elif d.page == MIX:
            d.dialset[MIX] = (d.dialset[MIX] + 1) % len(d.set_names())
        elif d.hands and d.page in (GRID, CLOSE):
            self.octave(by)
        else:
            d.set_pattern(d.voice, d.pattern_of(d.voice) + by)
        d.version += 1

    # -- one page each
    def song(self, b, press) -> bool:
        d = self.d
        x, y = MOVES.get(b, (0, 0))
        if d.live.on:
            if x or y:
                d.col = (d.col + x) % 7
                d.part = max(0, min(len(d.seq.song) - 1, d.part + y))
                d.sync()
            elif press and b == "A":
                d.live.cue(d.part)
            elif press and b == "X":
                d.live.carry_on()
            elif press and b == "Y":
                d.live.flip(d.voice)
            d.version += 1
            return True
        if x or y:
            if self.a is not None:
                self.a = True
                d.set_pattern(d.voice, d.pattern_of(d.voice) - y if y else d.pattern_of(d.voice) + x)
            else:
                d.col = (d.col + x) % 7
                d.part = max(0, min(len(d.seq.song) - 1, d.part + y))
                d.sync()
        elif not press:
            return True
        elif b == "A":
            self.a = False
        elif b == "X":
            d.add_part()
        elif b == "B":
            d.drop_part()
        elif b == "Y":
            d.live.on = True
        d.version += 1
        return True

    def a_up(self, used: bool) -> None:
        d = self.d
        if d.page == SONG and not used:
            d.page = GRID
        elif d.page == CLOSE and not used and self.was_on:
            d.toggle_note(d.pitch if not d.voice.drums else kits.FIRST + d.voice.lane)
        d.version += 1

    def grid(self, b, press) -> bool:
        d, v = self.d, self.d.voice
        x, y = MOVES.get(b, (0, 0))
        if x or y:
            if self.a is not None:
                self.a = True
                d.nudge(-y or x, octave=bool(x))
            else:
                if x:
                    d.mark = None
                    d.col = (d.col + x) % 7
                    d.settle()
                else:
                    d.row = (d.row + y) % v.length
                if d.voice.drums:                 # the cursor's on whatever is hit there
                    hits = d.voice.hits(d.pattern_of(d.voice), min(d.row, d.voice.length - 1))
                    if hits and d.voice.lane not in [n for n, _s in hits]:
                        d.voice.lane = d.voice.pad = hits[0][0]
        elif not press:
            return True
        elif b == "A":
            self.a = False
            if v.drums or not d.step().on:
                if not d.step().on:
                    d.put()
                else:
                    d.hear(v, d.step().notes)
            else:
                v.last = list(d.step().notes)
                d.hear(v, v.last)
        elif b == "B":
            d.take()
        else:
            return self.both(b)
        d.version += 1
        return True

    def close(self, b, press) -> bool:
        d, v = self.d, self.d.voice
        x, y = MOVES.get(b, (0, 0))
        key = kits.FIRST + v.lane if v.drums else d.pitch
        if x or y:
            if self.a is not None:
                self.a = True
                d.nudge(-y) if y else d.stretch(x)
            else:
                d.row = (d.row + x) % v.length
                if y and v.drums:
                    v.lane = v.pad = (v.lane - y) % 16
                elif y:
                    rows = note_rows(d)
                    i = rows.index(d.pitch) if d.pitch in rows else 0
                    d.pitch = rows[max(0, min(len(rows) - 1, i - y))]
        elif not press:
            return True
        elif b == "A":
            self.a = False
            st = d.step()
            self.was_on = st.on and key in st.notes
            if self.was_on:
                d.hear(v, st.notes)
            else:
                d.toggle_note(key)
        elif b == "B":
            d.take()
        else:
            return self.both(b)
        d.version += 1
        return True

    def both(self, b) -> bool:
        d = self.d
        if b == "X":
            d.dialset[d.page] = (d.dialset[d.page] + 1) % 4
            d._turning.clear()
        elif b == "Y":
            d.hands, d.mark, self.a = True, None, None
        else:
            return False
        d.version += 1
        return True

    def pads(self, b, press) -> bool:
        d, v = self.d, self.d.voice
        x, y = MOVES.get(b, (0, 0))
        if x or y:
            v.pad = v.lane = (v.pad // 4 - y) % 4 * 4 + (v.pad % 4 + x) % 4
            d._turning.clear()
        elif press and b == "A":
            key = kits.FIRST + v.pad
            d.audio.note_on(key, .85, slot=d.slot_for(v, key))
        d.version += 1
        return True

    def mix(self, b, press) -> bool:
        d = self.d
        x, y = MOVES.get(b, (0, 0))
        if x:
            d.col = (d.col + x) % 8
            d.dialset[MIX] = min(d.dialset[MIX], len(d.set_names()) - 1)
            d._turning.clear()
        elif y and d.col < 7:
            db = d._ch(d.voice, "level")
            d._set_ch(d.voice, "level", max(-70.0, min(6.0, (db if db > -60 else -36) - y)))
        elif press and b in ("A", "B") and d.col < 7:
            what = "solo" if b == "A" else "mute"
            d._set_ch(d.voice, what, 0.0 if d._ch(d.voice, what) > .5 else 1.0)
        elif press and b == "X":
            d.dialset[MIX] = (d.dialset[MIX] + 1) % len(d.set_names())
            d._turning.clear()
        d.touch()
        return True
