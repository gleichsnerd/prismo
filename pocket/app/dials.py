# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""The desk's four dials: what each stands for on every page, and what turning it does."""
from __future__ import annotations

import copy
import math

import akai
import effects
import kits
import models
from band import MIX, SONG, SOUND, Voice, gate_of, place_of, steps_said
from studio import BLEND, PLAYER, Dial, percent, shares

from pocketry.audio.host.mixer import fader_db, fader_position

TAPE, TOUCH = "Tape", "Touch"
SPEEDS = ((.125, "Double"), (.25, "Sixteenths"), (.5, "Eighths"), (1.0, "Beats"))
WAYS = (("FORWARD", "Forward"), ("REVERSE", "Backward"), ("PINGPONG", "There and back"), ("RANDOM", "Anyhow"))
ECHO = ((3, "1/4 beat"), (6, "1/2 beat"), (8, "3/4 beat"), (9, "1 beat"), (11, "1.5 beats"), (12, "2 beats"))
PUMP = 12.0


class DeskDials:
    """What the desk does with dials."""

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
        val = lambda pid: self.params[pid].value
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
