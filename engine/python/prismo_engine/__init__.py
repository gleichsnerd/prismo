# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""Python bindings for Prismo Engine, a deep polyphonic synthesizer.

    from prismo_engine import Synth

    synth = Synth(48000)
    synth.load_patch("Glass pad")          # a factory patch, by name
    synth["f1_cutoff"] = 1200              # any parameter, by id
    synth.choose("fx2_type", "DELAY")      # a choice, by name
    synth.note_on(60, 0.8)
    audio = synth.render(48000)            # one second: interleaved stereo floats
    synth.note_off(60)
    synth.save_wav("out.wav", audio)

The C library (libprismo_engine) is found through PRISMO_LIB, next to this package,
in the source tree's build/ folder, or on the system's library path.
"""
from __future__ import annotations

import base64
import ctypes as C
import ctypes.util
import json
import os
import sys
from array import array
from dataclasses import dataclass
from pathlib import Path

from . import wav

__all__ = ["Synth", "Param", "Zone", "factory_patches", "factory_wavetables", "library_path"]

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent   # the source tree (prismo-engine/), when run from it


# ---- finding the library and the factory content -------------------------------------------

def library_path() -> str:
    """Where libprismo_engine is: PRISMO_LIB, beside this package, build/, or the system's."""
    names = {"darwin": "libprismo_engine.dylib", "win32": "prismo_engine.dll"}
    name = names.get(sys.platform, "libprismo_engine.so")
    for p in (os.environ.get("PRISMO_LIB"), HERE / name, ROOT / "build" / name):
        if p and Path(p).is_file():
            return str(p)
    found = ctypes.util.find_library("prismo_engine")
    if found:
        return found
    raise OSError("libprismo_engine not found: build it with `make` in the prismo-engine folder, or set PRISMO_LIB")


def _data_dir(kind: str) -> Path:
    for d in (os.environ.get("PRISMO_DATA"), HERE / "factory", ROOT):
        if d and (Path(d) / kind).is_dir():
            return Path(d) / kind
    return ROOT / kind


def factory_patches() -> list[str]:
    """The names of the factory patches."""
    return sorted(p.stem for p in _data_dir("presets").glob("*.json"))


def factory_wavetables() -> list[str]:
    """The names of the factory wavetables."""
    return sorted(p.stem for p in _data_dir("wavetables").glob("*.wav"))


class _Carried(array):
    """Audio carried inside a patch: float32 samples with channels, rate and frames."""


def _carried(obj) -> "_Carried":
    """{"channels": 2, "rate": 48000, "frames": N, "f32": "<base64 float32 LE>"} as interleaved floats."""
    raw = base64.b64decode(obj["f32"])
    a = _Carried("f")
    a.frombytes(raw)
    if sys.byteorder != "little":
        a.byteswap()
    a.channels = int(obj.get("channels", 1))
    a.rate = float(obj.get("rate", 0))
    a.frames = len(a) // a.channels
    if a.channels < 1 or len(a) % a.channels or ("frames" in obj and int(obj["frames"]) != a.frames):
        raise ValueError("carried audio doesn't add up")
    return a


def _mono(a) -> list:
    c = a.channels
    return [sum(a[i * c:(i + 1) * c]) / c for i in range(a.frames)]


def _mid_side(a: "wav.Audio") -> tuple:
    """A recording's (left + right) / 2, and (left - right) / 2 if it has two channels."""
    if a.channels != 2:
        return a.mono(), None
    left, right = a.samples[0::2], a.samples[1::2]
    return array("f", ((x + y) / 2 for x, y in zip(left, right))), array("f", ((x - y) / 2 for x, y in zip(left, right)))


def _beside(base, path) -> Path:
    """A path in a patch: from the patch's own folder, unless it's absolute."""
    p = Path(path)
    return p if base is None or p.is_absolute() else Path(base) / p


# ---- the C API -------------------------------------------------------------------------------

class _Param(C.Structure):
    _fields_ = [("id", C.c_char_p), ("label", C.c_char_p), ("unit", C.c_char_p),
                ("min", C.c_float), ("max", C.c_float), ("default", C.c_float), ("flags", C.c_int)]


class _Zone(C.Structure):
    _fields_ = [("root", C.c_float), ("key_lo", C.c_float), ("key_hi", C.c_float),
                ("vel_lo", C.c_float), ("vel_hi", C.c_float), ("start", C.c_int), ("length", C.c_int),
                ("sample_rate", C.c_float)]


_lib = None


def _api():
    global _lib
    if _lib is not None:
        return _lib
    lib = C.CDLL(library_path())
    P, F, I, FP = C.c_void_p, C.c_float, C.c_int, C.POINTER(C.c_float)
    sig = {
        "prismo_new": (P, [F, I]), "prismo_free": (None, [P]), "prismo_reset": (None, [P]),
        "prismo_version": (C.c_char_p, []), "prismo_param_count": (I, []),
        "prismo_param_info": (C.POINTER(_Param), [I]), "prismo_param_find": (I, [C.c_char_p]),
        "prismo_param_choice": (I, [I, C.c_char_p]),
        "prismo_set": (None, [P, I, F]), "prismo_set_now": (None, [P, I, F]), "prismo_get": (F, [P, I]),
        "prismo_defaults": (None, [P]),
        "prismo_note_on": (None, [P, I, F]), "prismo_note_off": (None, [P, I]), "prismo_all_notes_off": (None, [P]),
        "prismo_pitch_bend": (None, [P, F]), "prismo_note_bend": (None, [P, I, F]),
        "prismo_pressure": (None, [P, I, F]), "prismo_slide": (None, [P, I, F]), "prismo_tune": (None, [P, I, F]),
        "prismo_set_polyphony": (None, [P, I]), "prismo_set_tempo": (None, [P, F]),
        "prismo_render": (None, [P, FP, I]), "prismo_render_add": (None, [P, FP, I]),
        "prismo_load_wavetable": (I, [P, I, FP, I, I]), "prismo_load_wavetable_later": (I, [P, I, FP, I, I]), "prismo_load_morph": (I, [P, I, FP, I, I]), "prismo_load_morph_later": (I, [P, I, FP, I, I]),
        "prismo_commit_wavetables": (I, [P]), "prismo_note_mod": (None, [P, I, I, F]), "prismo_note_sounding": (I, [P, I]), "prismo_builtin_wavetable": (I, [P, I]), "prismo_wavetables_pending": (I, [P]),
        "prismo_load_sample": (I, [P, I, C.POINTER(_Zone), I, FP, I]),
        "prismo_load_sample_side": (I, [P, I, FP, I]),
        "prismo_load_sample_simple": (I, [P, I, FP, I, I, F, F]),
        "prismo_load_noise": (I, [P, FP, I, F]), "prismo_load_noise_side": (I, [P, FP, I]),
        "prismo_draw_lfo": (I, [P, I, FP, I]), "prismo_load_impulse": (I, [P, I, FP, I, I, F]),
        "prismo_set_limits": (I, [P, I, F, I]), "prismo_readout": (F, [P, I]),
    }
    for name, (res, args) in sig.items():
        fn = getattr(lib, name)
        fn.restype, fn.argtypes = res, args
    _lib = lib
    return lib


def _floats(data) -> tuple:
    """(a ctypes float pointer, how many, the buffer keeping it alive) for any sequence of numbers."""
    buf = data if isinstance(data, array) and data.typecode == "f" else array("f", data)
    ptr = (C.c_float * len(buf)).from_buffer(buf) if len(buf) else (C.c_float * 1)()
    return C.cast(ptr, C.POINTER(C.c_float)), len(buf), buf


# ---- the public Python API -------------------------------------------------------------------

@dataclass(frozen=True)
class Param:
    index: int
    id: str
    label: str
    unit: str
    min: float
    max: float
    default: float
    flags: int

    @property
    def stepped(self) -> bool:
        return bool(self.flags & 2)

    @property
    def choices(self) -> list[str]:
        """A stepped parameter's choices, in order ([] if it has none)."""
        return self.unit.split("|") if self.stepped and "|" in self.unit else []


@dataclass
class Zone:
    """One zone of a sample map (see prismo_zone in prismo_engine.h)."""
    root: float
    start: int
    length: int
    key_lo: float = 0
    key_hi: float = 127
    vel_lo: float = 0.0
    vel_hi: float = 1.0
    sample_rate: float = 0.0


OSCS = {"a": 0, "b": 1, "c": 2}


def _osc(o) -> int:
    return OSCS[o.lower()] if isinstance(o, str) else int(o)


class Synth:
    """One Prismo Engine instance."""

    def __init__(self, sample_rate: int = 48000, max_block: int = 512):
        self._lib = _api()
        self.sample_rate = int(sample_rate)
        self._p = self._lib.prismo_new(float(sample_rate), int(max_block))
        if not self._p:
            raise MemoryError("prismo_new failed")
        self.params = [self._param(i) for i in range(self._lib.prismo_param_count())]
        self._by_id = {p.id: p for p in self.params}

    def _param(self, i: int) -> Param:
        q = self._lib.prismo_param_info(i).contents
        return Param(i, q.id.decode(), q.label.decode(), q.unit.decode(), q.min, q.max, q.default, q.flags)

    def close(self) -> None:
        if self._p:
            self._lib.prismo_free(self._p)
            self._p = None

    def __del__(self):
        try:
            self.close()
        except Exception:
            pass

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        self.close()

    @property
    def version(self) -> str:
        return self._lib.prismo_version().decode()

    # parameters
    def param(self, pid: str) -> Param:
        try:
            return self._by_id[pid]
        except KeyError:
            raise KeyError(f"Prismo Engine has no parameter called {pid!r}") from None

    def __getitem__(self, pid: str) -> float:
        return self._lib.prismo_get(self._p, self.param(pid).index)

    def __setitem__(self, pid: str, value: float) -> None:
        self._lib.prismo_set(self._p, self.param(pid).index, float(value))

    def set(self, pid: str, value: float, glide: bool = True) -> None:
        fn = self._lib.prismo_set if glide else self._lib.prismo_set_now
        fn(self._p, self.param(pid).index, float(value))

    def choose(self, pid: str, choice: str) -> None:
        """Set a stepped parameter by the name of its choice: choose("f1_type", "LADDER")."""
        p = self.param(pid)
        v = self._lib.prismo_param_choice(p.index, choice.encode())
        if v < 0:
            raise ValueError(f"{pid} has no choice {choice!r}; it has {p.choices}")
        self._lib.prismo_set(self._p, p.index, float(v))

    def choice(self, pid: str) -> str | None:
        """The name of a stepped parameter's current choice."""
        p = self.param(pid)
        c = p.choices
        return c[int(round(self[pid] - p.min))] if c else None

    def defaults(self) -> None:
        self._lib.prismo_defaults(self._p)

    def values(self) -> dict:
        """Every parameter's value, by id."""
        return {p.id: self._lib.prismo_get(self._p, p.index) for p in self.params}

    # playing
    def note_on(self, note: int, velocity: float = 0.8) -> None:
        self._lib.prismo_note_on(self._p, int(note), float(velocity))

    def note_off(self, note: int) -> None:
        self._lib.prismo_note_off(self._p, int(note))

    def all_notes_off(self) -> None:
        self._lib.prismo_all_notes_off(self._p)

    def pitch_bend(self, semitones: float) -> None:
        self._lib.prismo_pitch_bend(self._p, float(semitones))

    def note_bend(self, note: int, semitones: float) -> None:
        self._lib.prismo_note_bend(self._p, int(note), float(semitones))

    def pressure(self, note: int, amount: float) -> None:
        self._lib.prismo_pressure(self._p, int(note), float(amount))

    def slide(self, note: int, amount: float) -> None:
        self._lib.prismo_slide(self._p, int(note), float(amount))

    def note_mod(self, note: int, pid: str, amount: float) -> None:
        """A per-note offset to a parameter, in its own units, for the voice playing `note` (-1: every voice)."""
        self._lib.prismo_note_mod(self._p, int(note), self._by_id[pid].index, float(amount))

    def note_sounding(self, note: int = -1) -> int:
        """Voices sounding `note` (-1: any), as of the last render."""
        return self._lib.prismo_note_sounding(self._p, int(note))

    def tune(self, note: int, semitones: float) -> None:
        self._lib.prismo_tune(self._p, int(note), float(semitones))

    def set_polyphony(self, voices: int) -> None:
        self._lib.prismo_set_polyphony(self._p, int(voices))

    def set_tempo(self, bpm: float) -> None:
        self._lib.prismo_set_tempo(self._p, float(bpm))

    def reset(self) -> None:
        self._lib.prismo_reset(self._p)

    def render(self, frames: int) -> array:
        """The next `frames` frames: interleaved stereo float32 (an array('f') of 2 x frames)."""
        out = array("f", bytes(8 * int(frames)))
        if frames > 0:
            view = (C.c_float * len(out)).from_buffer(out)
            self._lib.prismo_render(self._p, view, int(frames))
            del view   # let go of the buffer, so the array can grow
        return out

    def render_numpy(self, frames: int):
        """The same as a (frames, 2) numpy array."""
        import numpy as np
        return np.frombuffer(self.render(frames), dtype=np.float32).reshape(-1, 2)

    def play(self, notes, seconds: float, release: float = 1.0, velocity: float = 0.8) -> array:
        """Hold `notes` for `seconds`, then let them ring for `release` seconds; the whole render."""
        notes = [notes] if isinstance(notes, int) else list(notes)
        for n in notes:
            self.note_on(n, velocity)
        held = self.render(int(seconds * self.sample_rate))
        for n in notes:
            self.note_off(n)
        return held + self.render(int(release * self.sample_rate))

    def save_wav(self, path, audio) -> None:
        wav.write(path, audio, self.sample_rate, 2)

    # sound data
    def load_wavetable(self, osc, frames, frame_len: int = 2048) -> None:
        """A wavetable for oscillator 'a', 'b' or 'c': single cycles of `frame_len` samples, back to back."""
        ptr, n, _keep = _floats(frames)
        if self._lib.prismo_load_wavetable(self._p, _osc(osc), ptr, int(frame_len), n // int(frame_len)) != 0:
            raise ValueError("wavetable refused: frame_len must be a power of two from 64 to 4096")

    def load_morph(self, osc, frames, frame_len: int = 2048) -> None:
        """A second wavetable for the oscillator's MORPH to go to; None takes it away."""
        ptr, n, _keep = (None, 0, None) if frames is None else _floats(frames)
        if self._lib.prismo_load_morph(self._p, _osc(osc), ptr, int(frame_len), n // int(frame_len)) != 0:
            raise ValueError("wavetable refused: frame_len must be a power of two from 64 to 4096")

    def builtin_wavetable(self, osc) -> None:
        """Put an oscillator's built-in table back."""
        if self._lib.prismo_builtin_wavetable(self._p, _osc(osc)) != 0:
            raise ValueError(f"no oscillator {osc!r}")

    def load_wavetable_later(self, osc, frames, frame_len: int = 2048) -> None:
        """The same, built on a thread of its own while the old table plays; swapped in by commit_wavetables()."""
        ptr, n, _keep = _floats(frames)
        if self._lib.prismo_load_wavetable_later(self._p, _osc(osc), ptr, int(frame_len), n // int(frame_len)) != 0:
            raise ValueError("wavetable refused: frame_len must be a power of two from 64 to 4096")

    def commit_wavetables(self) -> None:
        """Swap in every wavetable that has finished building."""
        if self._lib.prismo_commit_wavetables(self._p) != 0:
            raise RuntimeError("a wavetable failed to build")

    @property
    def wavetables_pending(self) -> int:
        """How many wavetables are still being built."""
        return self._lib.prismo_wavetables_pending(self._p)

    def load_wavetable_file(self, osc, path_or_name, frame_len: int | None = None, base=None) -> None:
        """A wavetable WAV (or a factory table, by name); the cycle comes from its clm chunk, else 2048.
        A relative path is looked for beside `base` (a patch's folder) first."""
        path = Path(path_or_name)
        if base is not None and not path.is_absolute() and (Path(base) / path).is_file():
            path = Path(base) / path
        if not path.is_file():
            path = _data_dir("wavetables") / (path.name if path.suffix.lower() == ".wav" else f"{path_or_name}.wav")
        if not path.is_file():
            raise FileNotFoundError(f"no wavetable {path_or_name!r}")
        a = wav.read(path)
        n = frame_len or a.cycle or 2048
        if a.frames < n and a.frames & (a.frames - 1) == 0:
            n = a.frames
        self.load_wavetable(osc, a.mono(), n)

    def load_sample(self, osc, zones, audio, side=None) -> None:
        """A sample map: a list of Zone over one mono buffer (and its stereo side, if any)."""
        zs = (_Zone * max(1, len(zones)))(*[_Zone(z.root, z.key_lo, z.key_hi, z.vel_lo, z.vel_hi, z.start, z.length,
                                                  z.sample_rate) for z in zones])
        ptr, n, _keep = _floats(audio)
        if self._lib.prismo_load_sample(self._p, _osc(osc), zs, len(zones), ptr, n) != 0:
            raise ValueError("sample refused: a zone runs past the audio, or too many zones")
        if side is not None:
            sp, sn, _keep2 = _floats(side)
            if self._lib.prismo_load_sample_side(self._p, _osc(osc), sp, sn) != 0:
                raise ValueError("side refused: it must be as long as the audio")

    def load_sample_file(self, osc, path, root: float = 60) -> None:
        """One WAV played across every key, sounding at its own pitch on `root`."""
        a = wav.read(path)
        if a.channels > 2:
            raise ValueError("a sample may be mono or stereo")
        ptr, _n, _keep = _floats(a.samples)
        if self._lib.prismo_load_sample_simple(self._p, _osc(osc), ptr, a.frames, a.channels,
                                              float(a.sample_rate), float(root)) != 0:
            raise ValueError(f"{path}: sample refused")

    def load_sample_files(self, osc, zones, base=None) -> None:
        """A multisample: a list of {"path", "root", "lo", "hi", "vlo", "vhi"} (keys, and velocities 0-1).
        If any of its files is stereo, it plays in stereo."""
        placed, audio, sides, wide = [], array("f"), array("f"), False
        for z in zones:
            a = wav.read(_beside(base, z["path"]))
            mid, side = _mid_side(a)
            placed.append(Zone(float(z.get("root", 60)), len(audio), a.frames, float(z.get("lo", 0)), float(z.get("hi", 127)),
                               float(z.get("vlo", 0.0)), float(z.get("vhi", 1.0)), float(a.sample_rate)))
            audio.extend(mid)
            sides.extend(side if side is not None else array("f", bytes(4 * a.frames)))
            wide = wide or side is not None
        self.load_sample(osc, placed, audio, sides if wide else None)

    def load_noise_file(self, path) -> None:
        """A recording for the noise source, stereo if it is."""
        a = wav.read(path)
        mid, side = _mid_side(a)
        ptr, n, _keep = _floats(mid)
        if self._lib.prismo_load_noise(self._p, ptr, n, float(a.sample_rate)) != 0:
            raise ValueError(f"{path}: noise sample refused")
        if side is not None:
            sp, sn, _keep2 = _floats(side)
            self._lib.prismo_load_noise_side(self._p, sp, sn)

    def draw_lfo(self, lfo: int, points) -> None:
        """LFO `lfo` (1-10)'s DRAWN shape: points from -1 to 1 across a cycle."""
        ptr, n, _keep = _floats(points)
        if self._lib.prismo_draw_lfo(self._p, int(lfo) - 1, ptr, n) != 0:
            raise ValueError("LFO shape refused")

    def load_impulse_file(self, slot: int, path) -> None:
        """An impulse response for the CONVOLVE effect in FX slot `slot` (1-12)."""
        a = wav.read(path)
        ptr, _n, _keep = _floats(a.samples)
        if self._lib.prismo_load_impulse(self._p, int(slot) - 1, ptr, a.frames, min(a.channels, 2), float(a.sample_rate)) != 0:
            raise ValueError(f"{path}: impulse response refused")

    def set_limits(self, max_unison: int = 16, max_impulse_seconds: float = 12.0, worker_threads: int = 0) -> None:
        self._lib.prismo_set_limits(self._p, int(max_unison), float(max_impulse_seconds), int(worker_threads))

    def readout(self, what: int) -> float:
        return self._lib.prismo_readout(self._p, int(what))

    # patches
    def load_patch(self, patch, base=None) -> dict:
        """A patch: a dict (`base`: the folder its files are in), a JSON file, or a factory patch by name. Parameters it leaves out go back to
        their defaults. Its wavetables (a factory table by name, a WAV beside the patch, or audio carried
        in the patch), samples (a WAV, carried audio, or a list of zones), noise recording, drawn LFO
        shapes and impulse responses are loaded; an oscillator it gives no table plays the built-in
        one. Returns the dict."""
        if isinstance(patch, dict):
            doc = patch
        else:
            path = Path(patch)
            if not path.is_file():
                path = _data_dir("presets") / f"{patch}.json"
            doc = json.loads(path.read_text())
            base = path.parent
        if doc.get("module", "prism") != "prism":
            raise ValueError(f"not a synth patch (module {doc.get('module')!r})")
        self.defaults()
        for pid, v in (doc.get("values") or {}).items():
            if pid in self._by_id and isinstance(v, (int, float)):
                self._lib.prismo_set_now(self._p, self._by_id[pid].index, float(v))
        tables = doc.get("wavetables") or {}
        for osc in OSCS:
            table = tables.get(osc)
            if table is None:
                self.builtin_wavetable(osc)
            elif isinstance(table, str):
                self.load_wavetable_file(osc, table, base=base)
            elif "file" in table:
                self.load_wavetable_file(osc, table["file"], table.get("frame_len"), base=base)
            else:
                a = _carried(table)
                self.load_wavetable(osc, a if a.channels == 1 else _mono(a), table.get("frame_len", 2048))
        for osc, sample in (doc.get("samples") or {}).items():
            if isinstance(sample, list):
                self.load_sample_files(osc, sample, base)
                continue
            if isinstance(sample, str):
                sample = {"file": sample}
            root = float(sample.get("root", 60))
            if "file" in sample:
                self.load_sample_file(osc, _beside(base, sample["file"]), root)
            else:
                a = _carried(sample)
                ptr, _n, _keep = _floats(a)
                if self._lib.prismo_load_sample_simple(self._p, _osc(osc), ptr, a.frames, a.channels,
                                                      float(a.rate), root) != 0:
                    raise ValueError(f"sample for {osc!r} refused")
        if doc.get("noise"):
            self.load_noise_file(_beside(base, doc["noise"]))
        for lfo, points in (doc.get("lfo_shapes") or {}).items():
            self.draw_lfo(int(lfo), points)
        irs = {int(slot): path for slot, path in (doc.get("irs") or {}).items()}
        for slot in range(1, 13):
            if slot in irs:
                self.load_impulse_file(slot, _beside(base, irs[slot]))
            else:
                self._lib.prismo_load_impulse(self._p, slot - 1, None, 0, 0, 0.0)
        return doc

    def save_patch(self, path, name: str | None = None, only_changed: bool = True) -> dict:
        """This synth's parameters as a patch file (wavetables and samples aren't kept)."""
        vals = {p.id: round(self[p.id], 6) for p in self.params if not only_changed or self[p.id] != p.default}
        doc = {"version": 1, "module": "prism", "name": name or Path(path).stem, "values": vals}
        Path(path).write_text(json.dumps(doc, indent=1) + "\n")
        return doc
