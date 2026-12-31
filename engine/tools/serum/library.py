# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""Finding what a preset plays: its tables, samples, noises and impulse responses."""
from __future__ import annotations

from pathlib import Path

from .files import default_saw, stand_in


class Library:
    """Finds each file the batch uses: embedded, in --serum folders (by path, then
    by name), embedded by another preset of the batch, or (tables) a stand-in."""

    def __init__(self, dirs=()):
        self.dirs = [Path(d).expanduser() for d in dirs]
        self.embedded = {}  # table path -> (frames, frame length)
        self._index = None

    def harvest(self, doc):
        for i in range(3):
            wt = (doc.get(f"Oscillator{i}") or {}).get(f"WTOsc{i}") or {}
            data, rel = wt.get("embeddedWTData"), wt.get("relativePathToWT")
            if isinstance(data, list) and data and rel:
                self.embedded.setdefault(self.key(rel), (data, 2048))

    @staticmethod
    def key(rel: str) -> str:
        r = str(rel).replace("\\", "/").lstrip("/")
        return r[len("S2 Tables/"):] if r.startswith("S2 Tables/") else r

    def find(self, rel):
        """A file of the user's Serum folders for a path a preset names, or None."""
        if not rel:
            return None
        k = self.key(rel)
        for d in self.dirs:
            for cand in (d / k, d / "S2 Tables" / k, d / "Tables" / k, d / str(rel).lstrip("/")):
                if cand.is_file():
                    return cand
        if self._index is None:
            self._index = {}
            for d in self.dirs:
                if d.is_dir():
                    for p in d.rglob("*"):
                        if p.suffix.lower() in (".wav", ".flac", ".aif", ".aiff", ".mp3"):
                            self._index.setdefault(p.name.lower(), p)
        return self._index.get(Path(k).name.lower())

    def table(self, wt: dict):
        """(samples or a Path, frame length, where it came from, its path in the preset)"""
        rel = wt.get("relativePathToWT") or wt.get("tableDisplayName") or "table"
        data = wt.get("embeddedWTData")
        if isinstance(data, list) and data:
            return data, 2048, "embedded", rel
        if not wt.get("relativePathToWT"):
            # no table named: Serum's built-in "Default", one saw frame at every position (t300/t301)
            return default_saw(), 2048, "default", "Default"
        found = self.find(rel)
        if found:
            return found, 2048, "tables", rel
        if self.key(rel) in self.embedded:
            data, flen = self.embedded[self.key(rel)]
            return data, flen, "batch", rel
        return stand_in(rel), 2048, "stand-in", rel
