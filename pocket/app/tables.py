# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""Wavetables in place of a synth sound's own: one for each of its three waves, A, B and C.

A table is kept as the DAW keeps it (daw/src/waveform.rs), so it's the same one in a song in both: text, "w1.",
its name, then up to 32 waves of 512 points, 16 bits each. A track has three of those, or None where it plays the
engine's own.

A sound made in the DAW can have more: tables its waves morph to, LFOs drawn by hand, and recordings its waves play or
are made from. That comes along as a fourth, JSON as text, so it goes wherever the tables go and is all there when the
DAW has the sound again.
"""
from __future__ import annotations

import array
import base64
import ctypes
import functools
import json
import logging
import math
import sys
import time
from pathlib import Path

from pocketry.audio.host import wavetables
from pocketry.audio.host.native import engine_lib
from pocketry.audio.host.samples import load_sample

log = logging.getLogger("pocketry")
OSCS = "abc"
NONE = (None, None, None)
REST = ("samples", "shapes", "morphs")       # what else there can be, by the names a song has for them
POINTS, MOST = 512, 32            # a wave's points, and a table's waves: the DAW's
EACH, FILE_MOST = 2048, 256       # and a file's, if it doesn't say
KINDS = (".wav",)
SECONDS = 12.0                    # more than a file of as many waves as there can be lasts
GIVE = (7178.0, 7179.0, 7190.0)   # what a table for A, B or C starts with, on its way to an engine (Pocketry's)
BUILTIN = 7202.0
MORPH = (7203.0, 7204.0, 7205.0)  # a table for each to morph to
LFO = 7193.0                      # and an LFO's drawing
UNDRAWN = (-1.0, 1.0, -1.0)       # which is this till it's drawn
RECORDING, SIDE = 7191.0, 7200.0  # a recording, in the middle, and what its left has that its right hasn't
LONGEST = 60.0                    # seconds of one that are kept in memory
COMMIT, PENDING = 7196.0, 25      # take in what's been made beside the sound; how many still are


def _pack(data: bytes) -> str:
    return base64.urlsafe_b64encode(data).decode().rstrip("=")


def _unpack(text: str) -> bytes:
    return base64.b64decode(text + "=" * (-len(text) % 4), altchars=b"-_", validate=True)


def _little(a: array.array) -> array.array:
    if sys.byteorder == "big":
        a.byteswap()
    return a


def to_text(name: str, waves: list) -> str:
    """Waves of POINTS from -1 to 1, as text."""
    def one(w):
        whole = (x * 32767 for x in w)
        return _pack(_little(array.array("h", [max(-32767, min(32767, math.floor(x + .5) if x > 0 else math.ceil(x - .5))) for x in whole])).tobytes())
    return ".".join(["w1", _pack(name.encode()), *map(one, waves[:MOST])])


def _waves(text: str) -> list:
    """The 16-bit waves in a table's text. ValueError if it isn't one."""
    head, _name, *rest = text.split(".")
    waves = [_unpack(w) for w in rest[:MOST]]
    if head != "w1" or not waves or any(len(w) != 2 * POINTS for w in waves):
        raise ValueError("not a wavetable")
    return waves


def name_of(text: str) -> str:
    return _unpack(text.split(".", 2)[1]).decode()


@functools.lru_cache(64)
def _checked(text: str) -> str | None:
    try:
        if text.startswith("w1."):
            name_of(text)
            _waves(text)
            return text
        if 0 < len(text) <= 1024 and not len(text) % 2:        # a drawing, as the DAW first kept them: two digits a point
            return _grown("Drawn", [x / 127.5 - 1 for x in bytes.fromhex(text)])
    except (ValueError, IndexError):
        pass
    return None


def read(x) -> str | None:
    """A table from a song, whichever way the DAW wrote it; None if it makes no sense."""
    if isinstance(x, str):
        return _checked(x)
    if isinstance(x, list) and x and all(isinstance(v, (int, float)) and math.isfinite(v) for v in x):
        return _grown("Drawn", x)
    return None


def clean(kept) -> tuple:
    """Three tables out of whatever was kept, and the rest of the sound if there's any."""
    kept = list(kept) if isinstance(kept, (list, tuple)) else []
    try:
        more = json.loads(kept[3]) if len(kept) > 3 else None
    except (TypeError, ValueError):
        more = None
    return with_rest(tuple(read(x) for x in (kept + [None] * 3)[:3]), more)


def _number(x, low: float, high: float) -> bool:
    return isinstance(x, (int, float)) and low <= x <= high


def _makes_sense(kind: str, x) -> bool:
    if not isinstance(x, dict):
        return False
    if kind == "samples":
        return x.get("n") in (1, 2, 3) and isinstance(x.get("path"), str) and _number(x.get("note"), 0, 127)
    if kind == "shapes":
        points = x.get("points")
        return x.get("lfo") in range(1, 11) and isinstance(points, list) and 2 <= len(points) <= 4096 and all(_number(p, -1, 1) for p in points)
    return x.get("n") in (1, 2, 3) and read(x.get("table")) is not None


def with_rest(three: tuple, more) -> tuple:
    """Tables, and what else a synth sound in a song of the DAW's has: as much of it as makes sense."""
    more = more if isinstance(more, dict) else {}
    kept = {}
    for kind in REST:
        got = more.get(kind)
        good = [x for x in got if _makes_sense(kind, x)] if isinstance(got, list) else []
        if good:
            kept[kind] = good
    return (*three[:3], json.dumps(kept, sort_keys=True)) if kept else tuple(three[:3])


def rest(own: tuple) -> dict:
    """What else a sound from the DAW has: {"samples", "shapes", "morphs"}, those there are, as a song has them."""
    return json.loads(own[3]) if len(own) > 3 else {}


def recorded(own: tuple, o: int) -> bool:
    """Whether a wave's been given a recording."""
    return any(g["n"] == o + 1 for g in rest(own).get("samples", []))


def fitted(w) -> list:
    """A wave as POINTS of them: the mean of those there are too many of, or steps between too few."""
    n = len(w)
    if n >= POINTS and n % POINTS == 0:
        k = n // POINTS
        out = [sum(w[i:i + k]) / k for i in range(0, n, k)] if k > 1 else w
    else:
        out = []
        for j in range(POINTS):
            i, t = divmod(j * n / POINTS, 1)
            a = w[int(i)]
            out.append(a + (w[(int(i) + 1) % n] - a) * t)
    return [max(-1.0, min(1.0, x)) for x in out]


def _grown(name: str, points: list) -> str:
    """One drawing as a table, from a pure tone to all there is of it, as the DAW has it."""
    w, n = fitted(points), POINTS
    sine = [math.sin(math.tau * j / n) for j in range(n)]
    parts = []
    for h in range(1, n // 2):
        s = sum(x * sine[j * h % n] for j, x in enumerate(w)) * 2 / n
        c = sum(x * sine[(j * h + n // 4) % n] for j, x in enumerate(w)) * 2 / n
        parts.append((s, c))
    first = next((i for i, (s, c) in enumerate(parts) if math.hypot(s, c) > .02), 0) + 1
    waves, whole, done = [], [0.0] * n, 0

    def with_(wave, h, much):
        s, c = (much * x for x in parts[h])
        return [x + s * sine[j * (h + 1) % n] + c * sine[(j * (h + 1) + n // 4) % n] for j, x in enumerate(wave)]
    for k in range(8):
        upto = first * (len(parts) / first) ** (k / 7)
        while done < min(len(parts), int(upto + 1e-6)):
            whole, done = with_(whole, done, 1.0), done + 1
        wave = with_(whole, done, upto - done) if done < len(parts) and upto > done else whole      # the last comes in gradually
        peak = max(map(abs, wave))
        waves.append([x / peak * .98 for x in wave] if peak > 1e-4 else wave)
    return to_text(name, waves)


def _spread(data, each: int, count: int) -> list:
    """The waves of a longer table that stand for it all."""
    keep = min(count, MOST)
    return [fitted(data[i * each:(i + 1) * each]) for i in (k * (count - 1) // max(1, keep - 1) for k in range(keep))]


def from_file(path: Path) -> str:
    """A wavetable file: waves end to end, of as many points as it says or else 2048, as other synths keep them.
    ValueError if it's something else."""
    sound = load_sample(path, SECONDS)
    said = wavetables.frame_length(path, 0)
    each, n = said or EACH, sound.frames
    if not said and 64 <= n < EACH and not n & (n - 1):          # a single wave
        each = n
    count = n // each if each >= 64 else 0
    if sound.truncated or not 1 <= count <= FILE_MOST or (n % each and not said):
        raise ValueError(f"{path.name} isn't a wavetable")
    return to_text(path.stem, _spread(sound.data, each, count))


def from_patch(doc: dict, folder: Path, resolve=Path) -> tuple:
    """The tables of a synth patch, any way it can have them (docs/patch-format.md). One that isn't there is left out."""
    out = []
    given = doc.get("wavetables")
    for o in OSCS:
        t, text = given.get(o) if isinstance(given, dict) else None, None
        try:
            if isinstance(t, dict) and "f32" in t:
                data, each = _little(array.array("f", base64.b64decode(t["f32"]))), int(t["frame_len"])
                if each >= 64 and len(data) >= each and all(map(math.isfinite, data)):
                    text = to_text(str(t.get("name") or "Yours"), _spread(data, each, min(FILE_MOST, len(data) // each)))
            elif t:
                file = str(t["file"] if isinstance(t, dict) else t)
                places = [folder / file, Path(resolve(file)), wavetables.resolve(file)]
                text = from_file(next(p for p in places if p.is_file()))
        except (OSError, ValueError, KeyError, TypeError, StopIteration):
            pass
        out.append(text)
    return with_rest(tuple(out), doc.get("daw"))


def to_patch(path: Path, three: tuple) -> None:
    """Put tables in a synth patch that's been kept, carried in it, and the rest beside them."""
    from pocketry.core.files import write_json_atomic
    doc = json.loads(path.read_text())
    doc["wavetables"] = {}
    for o, text in zip(OSCS, three):
        if text:
            data = _samples(text)
            doc["wavetables"][o] = {"name": name_of(text), "frame_len": POINTS, "channels": 1, "rate": 0, "frames": len(data),
                                    "f32": base64.b64encode(_little(data).tobytes()).decode()}
    if rest(three):
        doc["daw"] = rest(three)
    write_json_atomic(path, doc)


def _samples(text: str) -> array.array:
    whole = _little(array.array("h", b"".join(_waves(text))))
    return array.array("f", [x / 32767 for x in whole])


def placed(own: tuple, resolve) -> tuple:
    """The same with its recordings where they really are, for an engine."""
    more = rest(own)
    for g in more.get("samples", []):
        g["path"] = str(resolve(g["path"]))
    return with_rest(own, more)


def unrecorded(own: tuple) -> tuple:
    """The same without its recordings."""
    return with_rest(own, {k: x for k, x in rest(own).items() if k != "samples"})


def parts(own: tuple) -> dict:
    """All of it that an engine's given, each by itself: {("wave" | "morph", 0 to 2): a table, ("lfo", 1 to 10): points,
    ("recording", 0 to 2): (where it is, its note)}."""
    more = rest(own)
    out = {("wave", o): t for o, t in enumerate(own[:3]) if t}
    out.update({("morph", m["n"] - 1): read(m["table"]) for m in more.get("morphs", [])})
    out.update({("lfo", s["lfo"]): tuple(s["points"]) for s in more.get("shapes", [])})
    out.update({("recording", g["n"] - 1): (g["path"], g["note"]) for g in more.get("samples", [])})
    return out


def packed(kind: str, n: int, what):
    """One of those as an engine's load_sample takes it, and how long that is; or, for None, what takes it out again."""
    if kind == "lfo":
        data = [LFO, n - 1, *(what or UNDRAWN)]
    elif what:
        data = array.array("f", [(GIVE if kind == "wave" else MORPH)[n], POINTS]) + _samples(what)
        return (ctypes.c_float * len(data)).from_buffer(data), len(data)
    else:
        data = [BUILTIN, n] if kind == "wave" else [MORPH[n], 0]
    return (ctypes.c_float * len(data))(*data), len(data)


def give_recording(engine, slot: int, n: int, what) -> None:
    """One of the waves' recordings, held in memory, or None for none. OSError or ValueError if it can't be read, and
    then the wave has none."""
    rate, sound = float(engine.sample_rate), None
    try:
        if what:
            path, note = what
            sound = load_sample(path, LONGEST)
            if sound.frames < 2:
                raise ValueError(f"{Path(path).name} is empty")
    except (OSError, ValueError, EOFError):
        what = None
        raise
    finally:
        if not what:
            engine.load_sample(slot, (ctypes.c_float * 3)(RECORDING, n, 0), 3, rate)
    if not what:
        return
    size = 11 + sound.frames
    buf = (ctypes.c_float * size)(RECORDING, n, 1, note, 0, 127, 0, 1, 0, sound.frames, sound.sample_rate)
    ctypes.memmove(ctypes.byref(buf, 44), sound.data, 4 * sound.frames)
    engine.load_sample(slot, buf, size, rate)
    del buf
    both = load_sample(path, LONGEST, stereo=True)
    if both.channels == 2 and both.frames == sound.frames:
        side = (ctypes.c_float * (2 + sound.frames))(SIDE, n)
        engine_lib().pk_f32_to_side_f32(both.data, sound.frames, ctypes.cast(ctypes.byref(side, 8), ctypes.POINTER(ctypes.c_float)))
        engine.load_sample(slot, side, len(side), rate)


def changes(now: dict, want: dict) -> list:
    """[(kind, n, what it's to be, or None)]: what's to be given to an engine that has `now`."""
    return [(*k, want.get(k)) for k in {**now, **want} if now.get(k) != want.get(k)]


def give(engine, slot: int, now: tuple, want: tuple) -> None:
    """Change all an engine has of these there and then: for one that nothing's playing on. (A recording that can't be
    read is silent.)"""
    changed = changes(parts(now), parts(want))
    for kind, n, what in changed:
        if kind == "recording":
            try:
                give_recording(engine, slot, n, what)
            except (OSError, ValueError, EOFError) as exc:
                log.warning("recording: %s", exc)
        else:
            engine.load_sample(slot, *packed(kind, n, what), float(engine.sample_rate))
    if any(kind == "morph" and what for kind, _n, what in changed):          # these are made beside it whether that's wanted or not
        until = time.monotonic() + 30
        while engine.readout(slot, PENDING) > 0 and time.monotonic() < until:
            time.sleep(.002)
        engine.load_sample(slot, (ctypes.c_float * 2)(COMMIT, 0), 2, float(engine.sample_rate))
