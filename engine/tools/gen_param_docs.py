# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""Write docs/parameters.md from the engine's own parameter table.

    make docs
"""
import re
from itertools import groupby

from prismo_engine import Synth

GROUPS = [
    (r"^a_", "Oscillator A"), (r"^b_", "Oscillator B"), (r"^c_", "Oscillator C"),
    (r"^sub_", "Sub"), (r"^noise_", "Noise"), (r"^f1_", "Filter 1"), (r"^f2_", "Filter 2"),
    (r"^filter_route", "Filter routing"), (r"^env[2-4]_", "Envelopes 2-4"),
    (r"^lfo\d+_", "LFOs"), (r"^macro\d", "Macros"), (r"^mod\d+_", "Modulation matrix"),
    (r"^fx\d+_", "Effects rack"), (r"^bus", "Effect buses"), (r"^(env_|amp_)", "Amp envelope"),
]


def group(pid):
    for pat, name in GROUPS:
        if re.match(pat, pid):
            return name
    return "Voice"


def strip_label(label):
    """A label without its family's name: "A WARP MODE" -> "WARP MODE", "LFO 1 SHAPE" -> "SHAPE"."""
    return re.sub(r"^(A|B|C|F1|F2|SUB|NOISE|ENV \d|LFO \d+|MOD \d+|FX \d+) ", "", label)


def fmt(x):
    return f"{x:g}"


def main():
    s = Synth(48000)
    print("# Prismo Engine parameters\n")
    print(f"Generated from the engine by `make docs` (Prismo Engine {s.version}, {len(s.params)} parameters).")
    print("Set them by id: `prismo_set_by_id(p, \"f1_cutoff\", 800)` in C, `synth[\"f1_cutoff\"] = 800` in Python.")
    print("Stepped parameters list their choices; set those by name with `prismo_set_choice` / `synth.choose`.\n")
    print("Numbered families (LFO 1-10, MOD 1-64, FX 1-12) are listed once, for their first member.\n")
    seen = set()
    rows = []
    for p in s.params:
        key = re.sub(r"(lfo|mod|fx|macro)\d+", r"\g<1>N", p.id)
        if key in seen:
            continue
        seen.add(key)
        rows.append((group(p.id), p))
    order = [g for _, g in GROUPS] + ["Voice"]
    rows.sort(key=lambda r: order.index(r[0]))
    choices = {}
    for g, items in groupby(rows, key=lambda r: r[0]):
        print(f"## {g}\n")
        print("| id | label | range | default | unit / choices |")
        print("|---|---|---|---|---|")
        for _, p in items:
            if p.choices:
                c = p.choices
                if len(c) > 12:
                    choices.setdefault(p.unit, f"{g}: {strip_label(p.label)}")
                    unit = f"{len(c)} choices: {', '.join(c[:6])} … (see below)"
                else:
                    unit = ", ".join(c)
                rng = f"{fmt(p.min)}-{fmt(p.max)}"
            else:
                unit = p.unit or ""
                rng = f"{fmt(p.min)} – {fmt(p.max)}" + (" (log)" if p.flags & 1 else "")
            print(f"| `{p.id}` | {p.label} | {rng} | {fmt(p.default)} | {unit} |")
        print()
    if choices:
        print("## Long choice lists\n")
        for unit, what in choices.items():
            c = unit.split("|")
            print(f"### {what}\n")
            print(", ".join(f"{i}: {n}" for i, n in enumerate(c)) + "\n")


if __name__ == "__main__":
    main()
