# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""Brings the DAW's sounds across: reads daw/src/sounds.rs and writes app/library.txt, a synth
sound a line; and reads daw/src/models.rs and instruments/presets and writes app/models.json, what
Prismo Instruments are called here, what their controls are, and their sounds.

    make sounds        (in pocket/)
"""
import json
import re
import sys
from pathlib import Path

POCKET = Path(__file__).resolve().parent.parent
LIBRARY = POCKET / "app" / "library.txt"
MODELS = POCKET / "app" / "models.json"
HEAD = "# Prismo's synth sounds, from daw/src/sounds.rs. GPL-3.0-or-later. Made by tools/make_library.py (make sounds)."


def library() -> str:
    """What library.txt should say."""
    src = (POCKET.parent / "daw" / "src" / "sounds.rs").read_text()
    a = src.index("pub const SYNTH")
    rows = re.findall(r'\(\s*"([^"]+)",\s*"([^"]+)",\s*"([^"]*)",?\s*\)', src[a:src.index("\n];", a)])
    if not rows:
        sys.exit("no sounds found: has sounds.rs changed shape?")
    return "\n".join([HEAD] + ["|".join(r) for r in rows]) + "\n"


def table(src: str, name: str) -> list:
    """The rows of one of models.rs's or sounds.rs's tables, as lists of what's quoted in them."""
    a = src.index(f"const {name}: ")
    a = src.index("= &[", a)
    return [re.findall(r'"([^"]*)"', row) for row in re.findall(r"\((.*?)\)", src[a:src.index("\n];", a)], re.S)]


def models() -> str:
    """What models.json should say: {"levels": {a sound of the DAW's: dB}, "models": {id: {"group", "level",
    "controls": [[id, name]], "sounds": {name: values}}}}. The controls are the DAW's first page of them."""
    src = (POCKET.parent / "daw" / "src" / "models.rs").read_text()
    layer = {r[0]: r[1] for r in table(src, "LAYER")}
    drone = {r[0]: r[1] for r in table(src, "DRONE")}
    motion = {r[0]: r[1] for r in table(src, "MOTION")}
    a = src.index("const DRONE_MAIN")
    main = re.findall(r'"([^"]+)"', src[a:src.index("];", a)])
    a = src.index("const ALL: ")
    out = {}
    for about in src[a:src.index("\n];", a)].split("About {")[1:]:
        mid, group = re.search(r'id: "(\w+)"', about)[1], re.search(r'group: "(\w+)"', about)[1]
        if mid == "vocoder":                  # it speaks with another track, which a track here can't
            continue
        words = [[i, n] for i, n in re.findall(r'\(\s*"(\w+)",\s*"([^"]*)",\s*"[^"]*",?\s*\)', about)]
        if mid == "drone":
            words = [[i, drone_word(i, drone, layer, motion)] for i in main]
        sounds = {}
        for f in sorted((POCKET.parent / "instruments" / "presets" / mid).glob("*.json")):
            sounds[f.stem] = {k: round(x, 5) for k, x in json.loads(f.read_text())["values"].items()}
        # (The drums have no fades. A sound sets everything there is.)
        real = next(iter(sounds.values()), None)
        words = [w for w in words + [["env_attack", "Fade in"], ["env_release", "Fade out"], ["level", "Loudness"]] if real is None or w[0] in real]
        out[mid] = {"group": group, "level": float(re.search(r"level: ([\d.]+)", about)[1]),
                    "controls": words, "sounds": sounds}
    if not out:
        sys.exit("no instruments found: has models.rs changed shape?")
    src = (POCKET.parent / "daw" / "src" / "sounds.rs").read_text()
    a = src.index("const LEVEL: ")
    levels = {n: float(x) for n, x in re.findall(r'\("([^"]+)", (-?[\d.]+)\)', src[a:src.index("\n];", a)])}
    lines = [f' {json.dumps(k)}: {json.dumps(v)}' for k, v in out.items()]
    return '{"levels": ' + json.dumps(levels) + ',\n"models": {\n' + ",\n".join(lines) + "\n}}\n"


def drone_word(pid: str, drone: dict, layer: dict, motion: dict) -> str:
    head, _, tail = pid.partition("_")
    kind, number = head.rstrip("0123456789"), head.lstrip("abcdefghijklmnopqrstuvwxyz")
    if pid in drone:
        return drone[pid]
    if kind == "s":
        return f"Layer {number} {layer[tail]}".strip()
    if kind == "lfo":
        return f"Motion {number} {motion[tail]}".strip()
    return ""                                   # its own name will do


if __name__ == "__main__":
    LIBRARY.write_text(library())
    MODELS.write_text(models())
    got = json.loads(models())["models"]
    print(f"{len(library().splitlines()) - 1} synth sounds, and {sum(len(m['sounds']) for m in got.values())} of {len(got)} instruments")
