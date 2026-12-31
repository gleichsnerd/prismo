# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""Reading a .SerumPreset: a short header, then CBOR packed with zstd."""
from __future__ import annotations

import json
import struct
from pathlib import Path


class NotSerum(ValueError):
    pass


def _unzstd(data: bytes, size: int) -> bytes:
    try:
        import zstandard
        return zstandard.ZstdDecompressor().decompress(data, max_output_size=max(size, 1) * 2)
    except ImportError:
        pass
    try:
        from compression import zstd  # Python 3.14+
        return zstd.decompress(data)
    except ImportError:
        raise SystemExit("reading Serum presets needs zstd: pip install zstandard") from None


def unpack_cbor(data: bytes):
    """A CBOR document (RFC 8949), as Serum 2 writes them: maps, arrays,
    text, numbers, floats, booleans; tags are read through."""
    mv, pos = memoryview(data), 0
    unpack_from = struct.unpack_from

    def arg(ai):
        nonlocal pos
        if ai < 24:
            return ai
        n = {24: 1, 25: 2, 26: 4, 27: 8}.get(ai)
        if n is None:
            return None  # indefinite
        v = int.from_bytes(mv[pos:pos + n], "big")
        pos += n
        return v

    def item():
        nonlocal pos
        b = mv[pos]
        pos += 1
        major, ai = b >> 5, b & 31
        if major == 7:
            if ai == 25:
                v = unpack_from(">e", mv, pos)[0]; pos += 2; return v
            if ai == 26:
                v = unpack_from(">f", mv, pos)[0]; pos += 4; return v
            if ai == 27:
                v = unpack_from(">d", mv, pos)[0]; pos += 8; return v
            return {20: False, 21: True, 22: None, 23: None}.get(ai)
        n = arg(ai)
        if major == 0:
            return n
        if major == 1:
            return -1 - n
        if major == 6:
            return item()
        if major in (2, 3):
            if n is None:
                parts = []
                while mv[pos] != 0xFF:
                    parts.append(item())
                pos += 1
                return (b"" if major == 2 else "").join(parts)
            raw = bytes(mv[pos:pos + n])
            pos += n
            return raw if major == 2 else raw.decode("utf-8", "replace")
        if major == 4:
            out = []
            if n is None:
                while mv[pos] != 0xFF:
                    out.append(item())
                pos += 1
            else:
                for _ in range(n):
                    out.append(item())
            return out
        if major == 5:
            out = {}
            if n is None:
                while mv[pos] != 0xFF:
                    k = item()
                    out[k] = item()
                pos += 1
            else:
                for _ in range(n):
                    k = item()
                    out[k] = item()
            return out
        raise NotSerum(f"bad CBOR at {pos}")

    return item()


def read(path) -> dict:
    """A .SerumPreset as a dict: "XferJson\\0", a u64 length, that much JSON
    (name, author, tags), then a u32 size, a u32 version and a zstd frame
    holding the whole state as CBOR."""
    b = Path(path).read_bytes()
    if not b.startswith(b"XferJson\0"):
        raise NotSerum(f"{path}: not a Serum 2 preset")
    n = struct.unpack_from("<Q", b, 9)[0]
    meta = json.loads(b[17:17 + n])
    rest = b[17 + n:]
    size, _version = struct.unpack_from("<II", rest, 0)
    doc = unpack_cbor(_unzstd(rest[8:], size))
    if not isinstance(doc, dict):
        raise NotSerum(f"{path}: no state in it")
    for k, v in meta.items():
        doc.setdefault(k, v)
    return doc
