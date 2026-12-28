# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""Every preset in presets/ names an instrument there is and controls it has, in range (docs/parameters.md)."""
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
controls, module = {}, None
for line in (ROOT / "docs" / "parameters.md").read_text().splitlines():
    if m := re.fullmatch(r"`(\w+)`", line):
        module = controls.setdefault(m[1], {})
    elif m := re.match(r"\| `(\w+)` \| [^|]* \| (.*?) \|", line):
        ends = m[2].split(" to ") if " to " in m[2] else [m[2].split()[0], m[2].split(", ")[-1].split()[0]]
        module[m[1]] = tuple(map(float, ends))

problems, count = [], 0
for path in sorted((ROOT / "presets").glob("*/*.json")):
    doc = json.loads(path.read_text())
    count += 1
    if doc["module"] != path.parent.name or doc["module"] not in controls or doc["name"] != path.stem:
        problems.append(f"{path.name}: module or name doesn't match where it is")
        continue
    for key, value in doc["values"].items():
        lo, hi = controls[doc["module"]].get(key, (1, 0))
        if not lo - 1e-3 <= value <= hi + 1e-3:
            problems.append(f"{doc['module']}/{path.name}: {key} = {value}")
print(f"{count} presets, {len(problems)} problems", *problems, sep="\n")
sys.exit(bool(problems))
