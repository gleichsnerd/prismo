# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""A batch of presets converted, with the files they play beside them."""
from __future__ import annotations

import json
import math
import os
import shutil
import struct
from pathlib import Path

import sounds

from .files import safe, write_ir, write_pcm, write_table
from .library import Library
from .loudness import LOUDNESS, LOUDNESS_KEEP, LOUDNESS_REF, loudness, prism_defaults
from .meaning import RACK_DRIVE, clamp
from .preset import Convert
from .reading import NotSerum, read


def _root(path: Path) -> int:
    """The note a sample sounds at: what its name says, else what is heard in it, else middle C."""
    r = sounds.root_from_name(str(path))
    if r is None:
        r = sounds.root_by_ear(sounds.load(path, 4.0))
    return 60 if r is None else r


def convert_all(paths, out, serum_dirs=(), defaults=None, log=print, balance: bool = True) -> list:
    """Convert presets into `out`; returns [(name, json path, notes)]."""
    out = Path(out).expanduser()
    lib = Library(serum_dirs)
    docs = []
    for p in paths:
        try:
            docs.append((p, read(p)))
        except (NotSerum, OSError, ValueError, struct.error) as exc:
            log(f"skip {p}: {exc}")
    for _p, doc in docs:
        lib.harvest(doc)
    if defaults is None:
        defaults = prism_defaults()
    done = []
    copied = {}

    def copy(src: Path, folder: str) -> str:
        """A file of the user's, beside the presets (once): its path from there."""
        if src not in copied:
            dest = out / folder / safe(src.name)
            k = 1
            while dest.exists() and dest.stat().st_size != src.stat().st_size:
                dest = out / folder / safe(f"{src.stem} {k}{src.suffix}")
                k += 1
            if not dest.exists():
                dest.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(src, dest)
            copied[src] = f"{folder}/{dest.name}"
        return copied[src]

    def scaled(src: Path, h: float) -> str:
        """A sample of the user's made h times louder, beside the presets (once): its path."""
        key = (src, round(h, 4))
        if key not in copied:
            sm = sounds.load(src)
            x = sm.data * h
            dest = out / "samples" / safe(f"{src.stem} x{h:.3f}.wav")
            if not dest.exists():
                write_pcm(dest, sm.sample_rate, [x[:, j] for j in range(sm.channels)])
            copied[key] = f"samples/{dest.name}"
        return copied[key]

    for _p, doc in docs:
        c = Convert(doc, lib, defaults)
        extras = {}
        for w, (src, flen, how, rel) in c.tables.items():
            stem = safe(Path(Library.key(rel)).stem)
            if how == "embedded":
                stem = safe(f"{c.name} {w.upper()} {stem}")
            elif how == "stand-in":
                stem = safe(f"{stem} (stand-in)")
                c.note(f"table '{Path(rel).stem}' not found: a stand-in drawn from its name")
            dest = out / "tables" / f"{stem}.wav"
            if isinstance(src, Path):
                extras.setdefault("wavetables", {})[w] = copy(src, "tables")
                continue
            if not dest.exists() or how == "embedded":
                write_table(dest, src, flen)
            extras.setdefault("wavetables", {})[w] = f"tables/{dest.name}"
        for w, zones in c.samples.items():
            h = c.sample_scale.get(w, 1.0)
            extras.setdefault("samples", {})[w] = [
                {"path": copy(z["src"], "samples") if abs(h - 1) < 1e-3 else scaled(z["src"], h), "root": z["root"] if z["root"] >= 0 else _root(z["src"]),
                 "lo": z["lo"], "hi": z["hi"], "vlo": z["vlo"], "vhi": z["vhi"]} for z in zones]
        if isinstance(c.noise, Path):
            extras["noise"] = copy(c.noise, "samples")
        elif c.noise is not None:
            data, rate = c.noise
            dest = out / "samples" / safe(f"{c.name} noise.wav")
            write_table(dest, data, 0, rate)
            extras["noise"] = f"samples/{dest.name}"
        if c.lfo_shapes:
            extras["lfo_shapes"] = {str(k): pts for k, pts in sorted(c.lfo_shapes.items())}
        if c.irs:
            extras["irs"] = {}
            for k, p in sorted(c.irs.items()):
                if isinstance(p, tuple):   # an impulse SIZE has faded (shape_ir)
                    dest = out / "irs" / safe(p[0])
                    write_ir(dest, p[1], p[2])
                    extras["irs"][str(k)] = f"irs/{dest.name}"
                else:
                    extras["irs"][str(k)] = copy(p, "irs")
        if balance:
            got = loudness(c.values, extras, out, notes=(64,) if "Mono" in (doc.get("tags") or []) else (48, 55, 60, 64))
            if got > 1e-5:
                # evened out, mostly: a tenth of how far the preset sat from the rest is kept (Serum's
                # own presets spread 3 dB; the converted level tracks that loosely)
                lvl = c.values.get("level", 0.7) * LOUDNESS / got * (got / LOUDNESS_REF) ** LOUDNESS_KEEP
                if os.environ.get("PK_LOUDNESS_LOG"):
                    with open(os.environ["PK_LOUDNESS_LOG"], "a") as f:
                        f.write(f"{c.name}\t{got}\n")
                # past LEVEL at full, OUTPUT (after the rack) makes up the rest; OUTPUT the preset
                # already has (make_room's) stays in, as it was in what got heard
                lvl *= 10 ** (c.values.get("out_gain", 0.0) / 20)
                c.values["out_gain"] = round(clamp(20 * math.log10(max(lvl, 1e-9)), 0, 24), 2) if lvl > 1.0 else 0.0
                if lvl > 1.0 and 20 * math.log10(lvl) > 24:
                    c.note("quiet: LEVEL and OUTPUT at full and still under the others")
                c.values["level"] = clamp(lvl, 0.05, 1.0)
                # the rack meets the voices as loud as Serum's effects meet them, whatever LEVEL is
                c.values["rack_drive"] = clamp(RACK_DRIVE + 20 * math.log10(0.7 / c.values["level"]), 0, 36)
            else:
                c.note("silent when played: check it")
        jp = out / f"{safe(c.name)}.json"
        jp.parent.mkdir(parents=True, exist_ok=True)
        jp.write_text(json.dumps(c.preset(extras), indent=1))
        done.append((c.name, jp, c.notes))
    return done
