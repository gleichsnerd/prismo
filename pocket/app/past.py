# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""What a set's file has of what the song used to be (its versions, and what there is to undo in the DAW: see
docs/set-format.md). It's no use here, and can be far bigger than there's memory for, so a set is only read as far as
where that begins. The rest is copied to a file of its own, and from there to the end of the song when it's made a set
again, so that a song that's been worked on here has all of it still on a computer.

The song itself only has the name of that file, and where it came from, in case the copy was never finished.
"""
from __future__ import annotations

import hashlib
import json
import logging
import os
import re
import shutil
import threading
import time
import zipfile
from pathlib import Path

log = logging.getLogger("prismo")

# Prismo writes it last, and a line in from the edge: text in JSON has no line ends of its own, so it's nothing else.
MARK, END = b',\n  "history": {', b"\n  }\n}"
LUMP = 1 << 20
BIG = 100_000_000                    # bytes of a song there's memory for here, without what came before it
SOON = 20 << 20                      # bytes that are copied before you'd notice. More is done beside the song
_copying: dict = {}                  # {name: the thread that's copying it}
_used: set = set()                   # names there's been a song open with since Prismo was. They're never tidied away
_lock = threading.Lock()             # held to say one's used, and to delete one that isn't


def split(path: Path) -> tuple:
    """(the song's own text, where what came before begins). None for that: there's none, or it's not as Prismo writes
    it, and the text's all there is in the file. A ValueError if that's more than there's memory for."""
    def rest(f, got) -> tuple:
        if path.stat().st_size > BIG:
            raise ValueError("it's too big for here")
        return bytes(got) + f.read(), None
    got = bytearray()
    with path.open("rb") as f:
        while lump := f.read(LUMP):
            seen = max(0, len(got) - len(MARK))
            got += lump
            at = got.find(MARK, seen)
            if at >= 0:
                f.seek(-min(len(got), 64), 2)
                if f.read().rstrip().endswith(END):
                    return bytes(got[:at]) + b"}", at + len(MARK) - 1
                f.seek(len(got))
                return rest(f, got)
            if len(got) > BIG:
                return rest(f, got)
    return bytes(got), None


def _name(path: Path, at: int) -> str:
    """What it's known by: how long it is, and its two ends. (The last save is at the start, whole.)"""
    size = path.stat().st_size - at
    h = hashlib.sha256(str(size).encode())
    with path.open("rb") as f:
        for where in (at, max(at, at + size - LUMP)):
            f.seek(where)
            h.update(f.read(LUMP))
    return h.hexdigest()[:24]


def _file(folder: Path, name: str) -> Path:
    return folder / f"{name}.past"


def _copy(folder: Path, name: str, path: Path, at: int) -> None:
    to = _file(folder, name)
    part = to.with_suffix(".part")           # whole, or not there
    try:
        folder.mkdir(parents=True, exist_ok=True)
        with part.open("wb") as out:
            add(out, path, at)
        part.replace(to)
    except OSError as exc:                   # no room, or the card's out: it's still where it came from
        log.warning("history: %s", exc)
        part.unlink(missing_ok=True)


def put_by(folder: Path, path: Path, at: int) -> str:
    """Keep what's in a file from there on, and say by what name."""
    name = _name(path, at)
    _use(name)
    if _file(folder, name).exists() or name in _copying and _copying[name].is_alive():
        return name
    if path.stat().st_size - at <= SOON:
        _copy(folder, name, path, at)
    else:
        _copying[name] = threading.Thread(target=_copy, args=(folder, name, path, at), name="prismo-past", daemon=True)
        _copying[name].start()
    return name


def put_by_read(folder: Path, history: dict) -> str:
    """The same, for what's been read already."""
    folder.mkdir(parents=True, exist_ok=True)
    here = folder / "read.part"
    here.write_text(json.dumps(history) + "\n}")
    name = _name(here, 0)
    _use(name)
    here.replace(_file(folder, name))
    return name


def _use(name: str) -> None:
    with _lock:
        _used.add(name)


def clean(name) -> str | None:
    return name if isinstance(name, str) and re.fullmatch("[0-9a-f]{24}", name) else None


def _still(name: str, source: str | None) -> int | None:
    """Where it begins in the file it came from, if that still has it."""
    try:
        at = split(Path(source))[1] if source else None
        return at if at is not None and _name(Path(source), at) == name else None
    except (OSError, ValueError):
        return None


def find(folder: Path, name: str | None, source: str | None) -> tuple | None:
    """(the file it's in, and from where), once it's been copied. None: it's nowhere."""
    if name is None:
        return None
    if name in _copying:
        _copying.pop(name).join()
    if _file(folder, name).is_file():
        return _file(folder, name), 0
    at = _still(name, source)
    return None if at is None else (Path(source), at)


def resume(folder: Path, name: str | None, source: str | None) -> None:
    """Copy it after all, if Prismo was closed before that was done."""
    def work() -> None:
        at = _still(name, source)
        if at is not None:
            _copy(folder, name, Path(source), at)
    if name:
        _use(name)
    if name and source and not _file(folder, name).exists() and name not in _copying:
        _copying[name] = threading.Thread(target=work, name="prismo-past", daemon=True)
        _copying[name].start()


def size(folder: Path, name: str | None, source: str | None) -> int:
    """About how many bytes there'll be to write."""
    for f in (_file(folder, name) if name else None, Path(source) if source else None):
        if f and f.is_file():
            return f.stat().st_size
    return 0


def add(out, path: Path, at: int) -> None:
    """Write what's in a file from there on at the end of another."""
    with path.open("rb") as f:
        f.seek(at)
        shutil.copyfileobj(f, out, LUMP)


def tidy(folder: Path, *homes: Path) -> list:
    """Delete the copies nobody needs, and say which. One goes only if no song kept in `homes` mentions it, nor one
    that's been open since Prismo was, and there's a set there that has all of it, byte for byte. If anything can't be
    read, or there's any doubt, they all stay."""
    gone = []
    try:
        kept = {f: f.stem for f in folder.iterdir() if f.suffix in (".past", ".part") and clean(f.stem)}
        if not kept:
            return gone
        files = {f for home in homes for f in _under(home) if folder not in f.parents}
        mentioned = set().union(*map(_mentions, files))
        kept = {f: name for f, name in kept.items() if name not in mentioned and name not in _used}
        for path in sorted(f for f in files if f.suffix.lower() == ".prismo") if kept else ():
            was = _stamp(path)
            try:
                at = split(path)[1]
            except ValueError:
                continue
            name = None if at is None else _name(path, at)
            for f in [f for f, n in kept.items() if n == name]:
                if not _has_all(path, at, f):
                    continue
                with _lock:
                    if name in _used or _stamp(path) != was:
                        continue
                    f.unlink()
                gone.append(f.name)
                del kept[f]
    except (OSError, ValueError, zipfile.BadZipFile, RuntimeError, NotImplementedError) as exc:
        log.warning("history: not tidied: %s", exc)
    return gone


def _under(home: Path) -> list:
    def stop(exc):
        raise exc
    return [Path(at) / name for at, _dirs, names in os.walk(home, onerror=stop) for name in names]


def _stamp(path: Path) -> tuple:
    s = path.stat()
    return s.st_size, s.st_mtime_ns


def _mentions(path: Path) -> set:
    """What could be names of copies in a song, or in a song with its files. (Deleted and half-written ones too.)"""
    texts = []
    if path.suffix.lower() == ".zip":
        with zipfile.ZipFile(path) as z:
            texts = [z.read(n) for n in z.namelist() if ".json" in n.lower()]
    elif ".json" in path.name.lower():
        texts = [path.read_bytes()]
    return {m.decode() for t in texts for m in re.findall(rb"(?<![0-9a-f])[0-9a-f]{24}(?![0-9a-f])", t)}


def _has_all(path: Path, at: int, copy: Path) -> bool:
    """Whether a file has, from there on, all that's in a copy. One that was never finished is only the start of it."""
    if copy.suffix == ".past" and copy.stat().st_size != path.stat().st_size - at:
        return False
    with path.open("rb") as a, copy.open("rb") as b:
        a.seek(at)
        while lump := b.read(LUMP):
            if a.read(len(lump)) != lump:
                return False
            time.sleep(.005)             # the card's for the song that's playing first
    return True
