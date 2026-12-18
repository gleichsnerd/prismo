# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""Golden renders: hash the engine's output over a wide set of scenarios, to prove a refactor
changed nothing audible (bit for bit).

    PYTHONPATH=python python3 tools/golden.py save  golden.txt [more patch .json files...]
    PYTHONPATH=python python3 tools/golden.py check golden.txt [the same files...]

Scenarios: the factory patches; every filter type, warp mode, oscillator type, noise type,
effect (in every placement), LFO shape and play mode; MPE and tuning events; loaded wavetables,
samples (mono and stereo), noise samples, drawn LFOs and impulse responses; worker threads; and
seeded random patches over every parameter. `check` prints the scenarios that differ.
"""
import hashlib
import math
import random
import sys
from array import array
from pathlib import Path

from prismo_engine import Synth, Zone, factory_patches

RATE = 48000


def sample_audio(n=48000, stereo=False, seed=1):
    r = random.Random(seed)
    out = []
    for i in range(n):
        t = i / RATE
        v = 0.4 * math.sin(2 * math.pi * 220 * t) * math.exp(-t * 2) + 0.2 * math.sin(2 * math.pi * 661 * t) + 0.05 * (r.random() * 2 - 1)
        out += [v, 0.6 * v + 0.1 * math.sin(2 * math.pi * 330 * t)] if stereo else [v]
    return out


SAMPLE_M = sample_audio()
SAMPLE_S = sample_audio(stereo=True)
TABLE = [math.sin(2 * math.pi * (i % 2048) / 2048 * (1 + i // 2048)) * (1 - (i // 2048) / 8) for i in range(2048 * 8)]
IR = [math.exp(-i / 3000) * ((i * 7919) % 101 / 50 - 1) for i in range(12000)]


def phrase(s, notes=(48, 55, 60, 64), held=0.6, tail=0.4, vel=0.8, events=None):
    for n in notes:
        s.note_on(n, vel)
    out = s.render(int(held * RATE * 0.5))
    if events:
        events(s)
    out += s.render(int(held * RATE * 0.5))
    for n in notes:
        s.note_off(n)
    out += s.render(int(tail * RATE))
    return out


def with_data(s):
    s.load_wavetable("a", TABLE, 2048)
    s.load_sample("b", [Zone(root=57, start=0, length=24000, key_hi=59, sample_rate=RATE),
                        Zone(root=64, start=24000, length=24000, key_lo=60, vel_lo=0.0, sample_rate=RATE)], SAMPLE_M)


def scenarios(extra_patches):
    yield "default", lambda s: None, {}
    for name in factory_patches():
        yield f"factory/{name}", (lambda n: lambda s: s.load_patch(n))(name), {}
    for p in extra_patches:
        yield f"patch/{Path(p).stem}", (lambda q: lambda s: s.load_patch(q))(p), {}
    s0 = Synth(RATE)
    P = {p.id: p for p in s0.params}

    def choices(pid):
        return P[pid].choices

    for i, c in enumerate(choices("f1_type")):
        yield f"filter/{c}", (lambda v: lambda s: [s.set("f1_type", v, False), s.set("f1_reso", 0.6, False),
                                                   s.set("f1_drive", 0.5, False), s.set("f1_cutoff", 900, False),
                                                   s.set("f1_var", 0.4, False), s.set("f1_spread", 0.3, False)])(i), {}
    for i, c in enumerate(choices("a_warp_mode")):
        yield f"warp/{c}", (lambda v: lambda s: [s.set("a_warp_mode", v, False), s.set("a_warp", 0.6, False),
                                                 s.set("a_warp2_mode", (v * 7) % 19, False), s.set("a_warp2", 0.3, False),
                                                 s.set("a_unison", 3, False)])(i), {}
    for i, c in enumerate(choices("a_stack")):
        yield f"stack/{c}", (lambda v: lambda s: [s.set("a_stack", v, False), s.set("a_unison", 7, False),
                                                  s.set("a_detune", 20, False), s.set("a_spread", 0.5, False)])(i), {}
    for i, c in enumerate(choices("b_type")):
        def setup(s, v=i):
            with_data(s)
            s.load_sample("b", [Zone(root=60, start=0, length=48000, sample_rate=RATE)], SAMPLE_S[0::2], side=SAMPLE_S[1::2])
            s.set("b_type", v, False), s.set("b_level", 0.8, False), s.set("a_level", 0.2, False)
            s.set("b_position", 0.3, False), s.set("b_warp", 0.4, False), s.set("b_unison", 4, False)
            s.set("b_loop", 1, False)
        yield f"osc_b/{c}", setup, {}
    for i, c in enumerate(choices("noise_type")):
        def setup(s, v=i):
            from prismo_engine import _floats
            ptr, n, _k = _floats(SAMPLE_M)
            s._lib.prismo_load_noise(s._p, ptr, n, float(RATE))
            s.set("noise_type", v, False), s.set("noise_level", 0.5, False), s.set("noise_color", 0.3, False)
        yield f"noise/{c}", setup, {}
    for i, c in enumerate(choices("fx1_type")[1:], 1):
        for pl in ("MAIN", "BUS 1", "LOW", "HIGH", "S") if i in (1, 4, 10, 11, 13) else ("MAIN",):
            def setup(s, v=i, pl=pl):
                from prismo_engine import _floats
                ptr, n, _k = _floats(IR)
                s._lib.prismo_load_impulse(s._p, 0, ptr, n, 1, float(RATE))
                s.set("fx1_type", v, False), s.set("fx1_mix", 0.6, False), s.choose("fx1_place", pl)
                for j, k in enumerate("abcdefgh"):
                    s.set(f"fx1_{k}", ((j * 37 + v * 11) % 100) / 100, False)
                s.set("bus1_send", 0.5, False)
            yield f"fx/{c}/{pl}", setup, {}
    for i, c in enumerate(choices("lfo1_shape")):
        def setup(s, v=i):
            s.draw_lfo(1, [0, 1, 0.3, -0.5, -1, 0.2])
            s.set("lfo1_shape", v, False), s.set("lfo1_rate", 3, False)
            s.choose("mod1_source", "LFO 1"), s.choose("mod1_dest", "F1 CUTOFF"), s.set("mod1_amount", 0.4, False)
            s.choose("f1_type", "LOW 24")
            s.set("lfo1_mode", v % len(choices("lfo1_mode")), False)
        yield f"lfo/{c}", setup, {}
    for i, c in enumerate(choices("play_mode")):
        def setup(s, v=i):
            s.set("play_mode", v, False), s.set("glide", 120, False)
        yield f"play/{c}", setup, {"notes": (60, 64, 67)}

    def expr(s):
        s.pitch_bend(1.5), s.note_bend(55, -0.7), s.pressure(48, 0.8), s.slide(-1, 0.6), s.tune(64, 0.25)
        s.set_polyphony(3)
    yield "events/mpe", lambda s: [s.choose("mod1_source", "PRESSURE"), s.choose("mod1_dest", "F1 CUTOFF"),
                                   s.set("mod1_amount", 0.5, False), s.choose("f1_type", "LOW 12")], {"events": expr}
    yield "threads/2", lambda s: [s.set_limits(16, 12.0, 2), s.set("a_unison", 16, False), s.set("b_unison", 8, False),
                                  s.set("b_level", 0.5, False)], {"notes": (36, 48, 55, 60, 64, 67, 72, 76)}
    yield "limits/uni4", lambda s: [s.set_limits(4, 2.0, 0), s.set("a_unison", 16, False)], {}
    for seed in range(40):
        def setup(s, seed=seed):
            r = random.Random(seed)
            with_data(s)
            for p in s.params:
                if p.id in ("level",) or p.id.startswith(("fx", "mod")) and r.random() < 0.7:
                    continue
                v = r.uniform(p.min, p.max)
                if p.flags & 1 and p.min > 0:
                    v = math.exp(r.uniform(math.log(p.min), math.log(p.max)))
                s.set(p.id, v, False)
            s.set("level", 0.7, False)
        yield f"random/{seed}", setup, {}


def run(extra):
    out = {}
    for name, setup, kw in scenarios(extra):
        s = Synth(RATE, 512)
        setup(s)
        a = phrase(s, **kw)
        s.close()
        if name.startswith("threads/"):
            # voices are summed in whatever order the workers finish, so the last bit wanders: the same
            # scenario without threads is what's hashed, and the threaded one must stay within 1e-5 of it
            s = Synth(RATE, 512)
            setup(s)
            s.set_limits(16, 12.0, 0)
            b = phrase(s, **kw)
            s.close()
            if max(abs(x - y) for x, y in zip(a, b)) > 1e-5:
                b = array("f", [math.nan])
            a = b
        out[name] = hashlib.sha1(a.tobytes()).hexdigest()[:16]
    return out


def main():
    mode, path, extra = sys.argv[1], Path(sys.argv[2]), sys.argv[3:]
    got = run(extra)
    if mode == "save":
        path.write_text("".join(f"{k}\t{v}\n" for k, v in got.items()))
        print(f"saved {len(got)} scenarios to {path}")
        return
    want = dict(line.split("\t", 1) for line in path.read_text().splitlines())
    bad = [k for k in want if got.get(k) != want[k].strip()]
    for k in bad:
        print("DIFFERS", k)
    missing = set(want) ^ set(got)
    print(f"{len(want) - len(bad)}/{len(want)} identical" + (f", {len(missing)} scenarios added/removed" if missing else ""))
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
