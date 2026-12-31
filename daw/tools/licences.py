# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""Write what's in the DAW that others made, and its licences, to go with a download of it.

    python3 daw/tools/licences.py linux > THIRD-PARTY.txt      (or mac, or windows)
"""
import json
import subprocess
import sys
from pathlib import Path

DAW = Path(__file__).resolve().parent.parent
PLATFORMS = {
    "linux": ["x86_64-unknown-linux-gnu"],
    "mac": ["aarch64-apple-darwin", "x86_64-apple-darwin"],
    "windows": ["x86_64-pc-windows-gnu"],
}
NAMES = ("license", "licence", "copying", "notice", "copyright", "unlicense")


def crates(target):
    """Every crate that's built into the program, by its id. Those only for tests or for building stay out."""
    said = json.loads(subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", target],
        cwd=DAW, check=True, capture_output=True, text=True).stdout)
    needs = {n["id"]: [d["pkg"] for d in n["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
             for n in said["resolve"]["nodes"]}
    found, left = set(), [said["resolve"]["root"]]
    while left:
        one = left.pop()
        if one not in found:
            found.add(one)
            left += needs[one]
    return {p["id"]: p for p in said["packages"] if p["id"] in found and p["source"]}


def texts(folder):
    """The licence files of a crate, wherever in it they are."""
    return [p for p in sorted(folder.rglob("*"))
            if p.is_file() and p.name.lower().startswith(NAMES) and p.suffix.lower() in ("", ".txt", ".md")]


def main():
    all_of_them = {}
    for target in PLATFORMS[sys.argv[1]]:
        all_of_them.update(crates(target))
    print("Prismo is free software under the GNU General Public License, version 3 or later: see LICENSE.\n"
          "Its source is at https://github.com/gleichsnerd/prismo. It has these in it, by others, each under its own terms.\n")
    used = {}    # the words of a licence, and what comes under them
    for p in sorted(all_of_them.values(), key=lambda p: (p["name"], p["version"])):
        name = f"{p['name']} {p['version']}"
        found = texts(Path(p["manifest_path"]).parent)
        print(f"  {name}: {p['license'] or 'see below'}" + ("" if found else f"  ({p['repository'] or 'no address given'})"))
        for f in found:
            used.setdefault(f.read_text(errors="replace").strip(), []).append(name)
    root = DAW.parent
    for name, f in [("Ableton Link", DAW / "vendor/link/LICENSE.md"), ("Asio", DAW / "vendor/asio/LICENSE_1_0.txt"),
                    ("Space Grotesk", root / "plugin/third_party/fonts/SpaceGrotesk-OFL.txt"),
                    ("JetBrains Mono", root / "plugin/third_party/fonts/JetBrainsMono-OFL.txt"),
                    ("The reeds of the shawm and the pipes, after the Synthesis ToolKit (STK)",
                     root / "instruments/src/STK-LICENSE.txt")]:
        print(f"  {name}")
        used.setdefault(f.read_text(errors="replace").strip(), []).append(name)
    print("  The recordings of real instruments, from the Versilian Community Sample Library: CC0")
    for words, whose in used.items():
        print("\n" + "=" * 100 + "\n" + ", ".join(dict.fromkeys(whose)) + "\n" + "=" * 100 + "\n\n" + words)


main()
