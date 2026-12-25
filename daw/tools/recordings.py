#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""Makes recordings/recordings.zip: the real instruments and drums Prismo carries.

They're chosen from the Versilian Community Sample Library (https://github.com/sgossner/VCSL),
which is CC0. Each is trimmed, tuned (measured against the note it's named after), brought to one
loudness, given a stretch to go round if it's held, and packed as Ogg Vorbis.

    git clone --filter=blob:none --no-checkout --depth 1 https://github.com/sgossner/VCSL.git /tmp/vcsl
    python3 tools/recordings.py need /tmp/vcsl | xargs -d '\\n' git -C /tmp/vcsl checkout HEAD --
    python3 tools/recordings.py make /tmp/vcsl

`look` in place of `make` says how each one's pitch compares with its name. Needs numpy, scipy, and
ffmpeg with libvorbis.
"""

import io, json, os, re, shutil, subprocess, sys, tempfile, zipfile
from concurrent.futures import ThreadPoolExecutor
import numpy as np
from scipy.signal import butter, sosfilt, fftconvolve

if len(sys.argv) != 3 or sys.argv[1] not in ("need", "look", "make"):
    sys.exit(__doc__)
SRC = os.path.join(os.path.abspath(sys.argv[2]), "")
OUT = os.path.join(tempfile.mkdtemp(), "")
PACK = os.path.join(os.path.dirname(os.path.abspath(__file__)), "../recordings/recordings.zip")

C = "Chordophones/"
I = "Idiophones/Struck Idiophones/"
A = "Aerophones/"
M = "Membranophones/Struck Membranophones/"
N = r"([A-G]#?-?\d)"
# name: folder, soft layer regex, hard layer regex, seconds kept, held?, stereo?, most notes
INST = {
    "Grand piano": (
        C + "Zithers/Grand Piano, Kawai/",
        rf"GPiano_sus_{N}_v2_rr1",
        rf"GPiano_sus_{N}_v4_rr1",
        6,
        0,
        1,
        11,
    ),
    "Upright piano": (
        C + "Zithers/Upright Piano, Yamaha/",
        rf"Upright1_Sus_{N}_vl1_rr1",
        rf"Upright1_Sus_{N}_vl3_rr1",
        6,
        0,
        1,
        13,
    ),
    "Harpsichord": (C + "Zithers/Harpsichord, French/", None, rf"Harpsi2_Normal_{N}_rr1", 4, 0, 1, 11),
    "Harp": (
        C + "Composite Chordophones/Concert Harp/",
        rf"KSHarp_{N}_mf1",
        rf"KSHarp_{N}_f1",
        4.5,
        0,
        1,
        14,
    ),
    "Strumstick": (
        C + "Composite Chordophones/Strumstick/",
        None,
        rf"Strumstick_Finger_Str\d_Main_{N}_vl2_rr1",
        4,
        0,
        0,
        12,
    ),
    "Pipe organ": (A + "Edge-blown Aerophones/Pipe Organ/Loud/", None, rf"Rode_Man3Open_{N}\.", 5, 1, 1, 12),
    "Recorder": (
        A + "Edge-blown Aerophones/Baroque Tenor Recorder/",
        None,
        rf"TenRecorder_SusVib_{N}_rr1",
        5,
        1,
        0,
        10,
    ),
    "Ocarina": (A + "Edge-blown Aerophones/Ocarina, Typical/", None, rf"StdOcarina_Sus_{N}\.", 4, 1, 0, 8),
    "Harmonica": (
        A + "Free Aerophones/Harmonica-Hohner-Super64/",
        None,
        rf"Sustains/.*Hohner-Super64_Normal _{N}\.",
        5,
        1,
        0,
        13,
    ),
    "Saxophone": (
        A + "Reed Aerophones/Tenor Saxophone/",
        rf"BrettTenor_NV_Main_{N}_vl2_rr1",
        rf"BrettTenor_NV_Main_{N}_vl3_rr1",
        5,
        1,
        0,
        11,
    ),
    "Vibraphone": (I + "Vibraphone/", rf"Vibes_soft_{N}_v2_rr1", rf"Vibes_hard_{N}_v2_rr1", 5, 0, 0, 11),
    "Marimba": (I + "Marimba/", rf"Outrigger_{N}_soft_01", rf"Outrigger_{N}_loud_01", 2.2, 0, 0, 11),
    "Xylophone": (I + "Xylophone/", rf"Xylo_Hard_{N}_pp_01", rf"Xylo_Hard_{N}_ff_01", 1.5, 0, 0, 9),
    "Glockenspiel": (I + "Glockenspiel/", rf"glock_soft_{N}_0\d", rf"glock_loud_{N}_0\d", 4, 0, 0, 6),
    "Tubular bells": (I + "Tubular Bells 1/", None, rf"chimes_{N}_f+_rr\d", 6, 0, 0, 9),
    "Thumb piano": (
        "Idiophones/Plucked Idiophones/Mbira dzaVadzimu Nyamaropa, Zimbabwe, Low B/",
        None,
        rf"MBira4_pluck_Main_{N}_\d+_50_100",
        2.5,
        0,
        0,
        12,
    ),
    "Balafon": (
        I + "Balafon/",
        rf"EthnicXylo_hardM_{N}_vl1_rr1",
        rf"EthnicXylo_hardM_{N}_vl3_rr1",
        1.8,
        0,
        0,
        9,
    ),
}
S = M
H = I + "Hi-Hat Cymbal/"
CY = I + "Suspended Cymbal 1/"
T1 = M + "Tom 1/Stick/TomH_HitS_v%d_rr%d_Mid.wav"
T2 = M + "Tom 2/Stick/TomL_HitS_v%d_rr%d_Mid.wav"


def rr(p, vs):
    return [[p % (v, r) for r in (1, 2)] for v in vs]


# each pad: layers from soft to hard, takes in each; and semitones, seconds
KITS = {
    "Real drums": [
        ("Kick", rr(M + "Bass Drum 1/BDrumNew_hit_v%d_rr%d_Sum.wav", (3, 5, 7)), 1.2),
        ("Rim", [[M + "Snare Drum, Modern 2/Snare3M_Xstick_v2_rr%d_Mid.wav" % r for r in (1, 2)]], 0.5),
        ("Snare", rr(M + "Snare Drum, Modern 1/Snare2_HitSN_v%d_rr%d_Mid.wav", (5, 7, 9)), 1.0),
        ("Clap", [[I + "Claps/Clap_rr%d.wav" % r for r in (1, 2, 3)]], 0.8),
        ("Closed hat", rr(H + "HiHat_HitC_v%d_rr%d_Mid.wav", (2, 4)), 0.5),
        ("Open hat", [[H + "HiHat_HitO_rr%d_Mid.wav" % r for r in (1, 2)]], 2.0),
        ("Low tom", rr(T2, (2, 4)), 1.5),
        ("Mid tom", rr(T1, (2, 4)), 1.5),
        ("High tom", rr(M + "Snare Drum, Modern 1/Snare2_HitNS_v%d_rr%d_Mid.wav", (4, 6)), 1.0),
        ("Crash", [[I + "Suspended Cymbal 1/susCymb1_hit_stick_f1.wav"]], 4.0),
        ("Ride", [[I + "Suspended Cymbal 1/susCymb1_hit_bell_mf1.wav"]], 2.5),
        (
            "Cowbell",
            [
                [I + "Cowbells/Cowbell1_Normal_v2_rr1_Mid.wav"],
                [I + "Cowbells/Cowbell1_Normal_v3_rr1_Mid.wav"],
            ],
            0.8,
        ),
        ("Shaker", [[I + "Shaker, Small/Mid_ShakerLowFaster_Down_rr%d.wav" % r for r in (1, 2)]], 0.4),
        (
            "Boom",
            [
                [M + "Bass Drum 2/bassdrum_hit_mf%d.wav" % r for r in (1, 2)],
                [M + "Bass Drum 2/bassdrum_hit_ff.wav"],
            ],
            2.5,
        ),
        ("Snare 2", rr(M + "Snare Drum, Modern 3/Snare4_rimshot_v%d_rr%d_Mid.wav", (2, 4)), 0.8),
        ("Pedal hat", [[H + "HiHat_Close_rr%d_Mid.wav" % r for r in (1, 2)]], 0.4),
    ],
    "Real hand drums": [
        ("Kick", [[I + "Cajon/Cajon_hit1_%s_rr%d.wav" % (v, r) for r in (1, 2)] for v in ("mp", "fff")], 0.8),
        ("Rim", [[I + "Claves/Claves1_Hit_v1_rr1_Mid.wav"], [I + "Claves/Claves1_Hit_v3_rr1_Mid.wav"]], 0.5),
        (
            "Snare",
            [[M + "Darbuka/Darbuka_1_hit_vl%d_rr%d.wav" % (v, r) for r in (1, 2)] for v in (1, 2)],
            0.9,
        ),
        ("Clap", [[I + "Claps/SoloClap_vl%d.wav" % v] for v in (2, 4)], 0.5),
        ("Closed hat", [[I + "Shaker, Small/Mid_ShakerHighFaster_Up_rr%d.wav" % r for r in (1, 2)]], 0.4),
        ("Open hat", [[I + "Tambourine 1/Tamb1_Shake_rr%d_Mid.wav" % r for r in (1, 2)]], 0.6),
        ("Low tom", rr(M + "Conga/Tumba_HitN_v%d_rr%d_Sum.wav", (1, 3)), 1.0),
        ("Mid tom", rr(M + "Conga/Conga_HitN_v%d_rr%d_Sum.wav", (1, 3)), 1.0),
        ("High tom", rr(M + "Conga/Quinto_HitN_v%d_rr%d_Sum.wav", (1, 3)), 0.8),
        ("Crash", [[I + "Finger Cymbals/Fing_Cymb.wav"]], 2.5),
        ("Ride", [[I + "Triangles/Triangle1_HitFM_v1_rr1_Mid.wav"]], 2.0),
        (
            "Cowbell",
            [[I + "Agogo Bells/Agogo_High_v1_rr1_Mid.wav"], [I + "Agogo Bells/Agogo_High_v3_rr1_Mid.wav"]],
            1.0,
        ),
        ("Shaker", [[I + "Shaker, Small/Mid_ShakerHighFaster_Down_rr%d.wav" % r for r in (1, 2)]], 0.4),
        ("Boom", rr(M + "Frame Drum/HDrumL_Hit_v%d_rr%d_Sum.wav", (2, 3)), 1.5),
        ("Snare 2", rr(M + "Bongos/BongoH_Hit1_v%d_rr%d_Mid.wav", (1, 3)), 0.7),
        ("Pedal hat", [[I + "Cabasa/Cabasa1_Hit_rr%d_Mid.wav" % r for r in (1, 2)]], 0.5),
    ],
}
# more, one at a time, for the library
HITS = {
    "Kicks/Orchestral drum soft": M + "Bass Drum 2/bassdrum_hit_pp1.wav",
    "Kicks/Orchestral drum hard": M + "Bass Drum 2/bassdrum_hit_ff.wav",
    "Percussion/Triangle": I + "Triangles/Triangle1_HitFM_v1_rr1_Mid.wav",
    "Drums/Hats/Finger cymbals": I + "Finger Cymbals/Fing_Cymb.wav",
    "Percussion/Vibraslap": I + "Vibraslap/Legacy/vibraslap_rr1.wav",
    "Percussion/Guiro slow": I + "Guiro/Guiro_Slow_rr2_Mid.wav",
    "Percussion/Guiro short": I + "Guiro/Guiro_Hit_rr1_Mid.wav",
    "Percussion/Sleigh bells": I + "Sleigh Bells/Sleighbells_Hit_rr1_Mid.wav",
    "Percussion/Whip": I + "Slapstick/slapstick_rr1.wav",
    "Percussion/Anvil": I + "Anvil/Anvil_Hit1_v3_rr1_Mid.wav",
    "Percussion/Brake drum": I + "Brake Drum/BrakeDrum1_Hammer_v3_rr1_Mid.wav",
    "Percussion/Agogo low": I + "Agogo Bells/Agogo_Low_v2_rr1_Mid.wav",
    "Drums/Percussion/Gong": I + "Gong 1/gong_f.wav",
    "Drums/Percussion/Gong huge": I + "Gong 1/gong_fff.wav",
    "Cymbals/Clash cymbals": I + "Clash Cymbals 1/cymbal_crash1_ff2.wav",
    "Cymbals/Clash cymbals short": I + "Clash Cymbals 1/cymbal_crash1_short1.wav",
    "Effects/Rising swell 2s": I + "Suspended Cymbal 1/susCymb1_cresc_2s.wav",
    "Effects/Rising swell 4s": I + "Suspended Cymbal 1/susCymb1_cresc_4s.wav",
    "Effects/Metal scrape": I + "Suspended Cymbal 1/susCymb1_scrape_1.wav",
    "Snares/Snare roll": M + "Snare Drum, Modern 2/Snare3M_rollSN_v4_rr1_Mid.wav",
    "Effects/Low roll": M + "Bass Drum 2/bassdrum_cresc_med.wav",
    "Effects/Ball whistle": None,
    "Effects/Slide of a bell tree": None,
}
all_ = (
    subprocess.run(["git", "ls-tree", "-r", "HEAD", "--name-only"], capture_output=True, text=True, cwd=SRC)
    .stdout.replace('"', "")
    .splitlines()
)
wav = [p for p in all_ if p.lower().endswith(".wav")]
PC = {"C": 0, "D": 2, "E": 4, "F": 5, "G": 7, "A": 9, "B": 11}


def midi(n):
    m = re.match(r"([A-G])(#?)(-?\d)", n)
    return PC[m[1]] + (m[2] == "#") + 12 * (int(m[3]) + 1)


def chosen():
    out = {}
    for name, (d, soft, hard, secs, held, stereo, most) in INST.items():
        ls = []
        for rx in (soft, hard):
            if not rx:
                continue
            f = {}
            for p in wav:
                if p.startswith(d) and "/Releases/" not in p and (m := re.search(rx, p)):
                    f.setdefault(midi(m[1]), p)
            ls.append(f)
        ks = sorted(set.intersection(*[set(f) for f in ls]))
        while len(ks) > most:
            # drop the one whose neighbours are closest together
            i = min(range(1, len(ks) - 1), key=lambda i: (ks[i + 1] - ks[i - 1], abs(i - len(ks) / 2)))
            ks.pop(i)
        out[name] = [{k: f[k] for k in ks} for f in ls]
    return out


R = 48000


def load(p, stereo):
    raw = subprocess.run(
        [
            "ffmpeg",
            "-v",
            "error",
            "-i",
            SRC + p,
            "-af",
            "aresample=48000:resampler=soxr",
            "-f",
            "f32le",
            "-ac",
            "2",
            "-",
        ],
        capture_output=True,
    )
    if not raw.stdout:
        raw = subprocess.run(
            ["ffmpeg", "-v", "error", "-i", SRC + p, "-ar", "48000", "-f", "f32le", "-ac", "2", "-"],
            capture_output=True,
        )
    x = np.frombuffer(raw.stdout, np.float32).reshape(-1, 2).astype(np.float64)
    return x if stereo else x.mean(1, keepdims=True)


def hp(x, f):
    return sosfilt(butter(2, f, "high", fs=R, output="sos"), x, axis=0)


def kw(x):
    a = hp(x, 80)
    s = butter(1, 1700, "high", fs=R, output="sos")
    return a + 0.58 * sosfilt(s, a, axis=0)


def loud(x, win=0.05):
    y = (kw(x) ** 2).mean(1)
    w = int(win * R)
    if len(y) <= w:
        return 10 * np.log10(y.mean() + 1e-12)
    c = np.cumsum(np.r_[0, y])
    return 10 * np.log10((c[w:] - c[:-w]).max() / w + 1e-12)


def trim(x, db, back):
    e = np.abs(x).max(1)
    i = int(np.argmax(e > e.max() * 10 ** (db / 20)))
    i = max(0, i - int(back * R))
    x = x[i:].copy()
    n = min(int(0.001 * R), len(x))
    x[:n] *= np.linspace(0, 1, n)[:, None]
    return x


def fade(x, secs):
    n = min(int(secs * R), len(x))
    x[-n:] *= (0.5 + 0.5 * np.cos(np.linspace(0, np.pi, n)))[:, None]
    return x


def f0(x, note):
    """cents from the nearest octave of `note`, and which octave: the one whose first partials hold most"""
    y = x.mean(1)
    a = int(0.12 * R)
    seg = y[a : a + int(1.2 * R)]
    if len(seg) < R // 4:
        seg = y[int(0.02 * R) :]
    n = 1 << 19
    S = np.abs(np.fft.rfft(seg * np.hanning(len(seg)), n))
    f = R / n
    best = None
    for o in (-24, -12, 0, 12, 24):
        h = 440 * 2 ** ((note + o - 69) / 12)
        if h < 20 or h > 9000:
            continue
        lo, hi = int(h * 2 ** (-0.7 / 12) / f), int(h * 2 ** (0.7 / 12) / f) + 2
        k = lo + int(np.argmax(S[lo:hi]))
        y0, y1, y2 = np.log(S[k - 1 : k + 2] + 1e-12)
        d = 0.5 * (y0 - y2) / (y0 - 2 * y1 + y2) if y0 - 2 * y1 + y2 else 0
        c = 1200 * np.log2((k + d) * f / h)
        best = (best or []) + [(o, S[k], c)]
    return best


def loop(x):
    m = x.mean(1)
    n = len(m)
    w = int(0.05 * R)
    best = (-9,)
    lv = lambda i: np.sqrt((m[i : i + w * 4] ** 2).mean()) + 1e-9
    end = min(n - int(0.25 * R), int(5.2 * R))
    for s in range(int(0.7 * R), max(int(0.7 * R) + 1, end - int(1.0 * R) - w), int(0.09 * R)):
        a = m[s : s + w]
        lo = s + int(1.0 * R)
        if lo + w >= end:
            break
        b = m[lo : end + w]
        c = np.correlate(b, a, "valid") if len(b) < 0 else fftconvolve(b, a[::-1], "valid")
        e = np.sqrt(
            np.convolve(b * b, np.ones(w), "valid")
            if False
            else np.maximum(np.cumsum(np.r_[0, b * b])[w:] - np.cumsum(np.r_[0, b * b])[:-w], 1e-12)
        )
        r = c / (e * np.sqrt((a * a).sum()) + 1e-12)
        L = np.arange(len(r)) / R
        r = r + 0.02 * np.minimum(L, 1.5)
        for i in np.argsort(-r[::1])[:40]:
            i = int(i)
            d = abs(20 * np.log10(lv(lo + i) / lv(s)))
            q = r[i] - 0.03 * d
            if q > best[0]:
                best = (q, s, lo + i, float(r[i]), float(d))
    return best


def enc(x, name, q):
    p = OUT + name
    subprocess.run(
        [
            "ffmpeg",
            "-v",
            "error",
            "-y",
            "-f",
            "f32le",
            "-ar",
            "48000",
            "-ac",
            str(x.shape[1]),
            "-i",
            "-",
            "-c:a",
            "libvorbis",
            "-q:a",
            str(q),
            "-map_metadata",
            "-1",
            "-fflags",
            "+bitexact",
            "-flags:a",
            "+bitexact",
            p,
        ],
        input=x.astype("<f4").tobytes(),
        check=True,
    )


slug = lambda s: re.sub(r"[^a-z0-9]+", "-", s.lower())


def inst(name, ls):
    d, soft, hard, secs, held, stereo, _ = INST[name]
    zones = []
    two = len(ls) == 2
    keys = list(ls[0])
    rows = {}
    for li, l in enumerate(ls):
        for k, p in l.items():
            x = hp(load(p, stereo), min(max(25, 440 * 2 ** ((k - 69) / 12) * 0.45), 120))
            rows[li, k] = trim(x, -42, 0.006 if held else 0.002)
    # the octave they agree on
    votes = {}
    det = {}
    for (li, k), x in rows.items():
        b = f0(x, k)
        det[li, k] = b
        o = max(b, key=lambda t: t[1] / (1 + 0 * abs(t[0])))[0]
        votes[o] = votes.get(o, 0) + 1
    return rows, det, votes


if __name__ == "__main__" and sys.argv[1] == "look":
    c = chosen()
    with ThreadPoolExecutor(2) as ex:
        for name, (rows, det, votes) in zip(c, ex.map(lambda n: inst(n, c[n]), c)):
            print("==", name, votes)
            print(
                "  ",
                " ".join(
                    f"{li}/{k}:"
                    + ",".join(
                        f"{o:+d}:{20*np.log10(s/max(q[1] for q in b)):.0f}dB{ce:+.0f}"
                        for o, s, ce in b
                        if s > max(q[1] for q in b) * 0.05
                    )
                    for (li, k), b in det.items()
                    if li == len(c[name]) - 1
                ),
            )
            print(
                "   secs",
                " ".join(f"{len(x)/R:.1f}" for (li, k), x in rows.items() if li == len(c[name]) - 1),
            )
VALS = {
    "Grand piano": dict(amp_release=0.35, vel_amp=0.6),
    "Upright piano": dict(amp_release=0.3, vel_amp=0.6),
    "Harpsichord": dict(amp_release=0.15, vel_amp=0.15),
    "Harp": dict(amp_release=1.2, vel_amp=0.5),
    "Strumstick": dict(amp_release=0.3, vel_amp=0.5),
    "Pipe organ": dict(amp_release=0.35, vel_amp=0, amp_attack=0.01),
    "Recorder": dict(amp_release=0.12, vel_amp=0.35),
    "Ocarina": dict(amp_release=0.12, vel_amp=0.35),
    "Harmonica": dict(amp_release=0.12, vel_amp=0.45),
    "Saxophone": dict(amp_release=0.12, vel_amp=0.5),
    "Vibraphone": dict(amp_release=1.0, vel_amp=0.5),
    "Marimba": dict(amp_release=0.5, vel_amp=0.55),
    "Xylophone": dict(amp_release=0.3, vel_amp=0.55),
    "Glockenspiel": dict(amp_release=1.0, vel_amp=0.5),
    "Tubular bells": dict(amp_release=2.0, vel_amp=0.5),
    "Thumb piano": dict(amp_release=0.4, vel_amp=0.5),
    "Balafon": dict(amp_release=0.4, vel_amp=0.55),
}
for n, l in {
    "Grand piano": -23.8,
    "Upright piano": -23.6,
    "Harpsichord": -21.6,
    "Pipe organ": -22.3,
    "Harp": -23.4,
    "Strumstick": -23.3,
    "Saxophone": -21.8,
    "Recorder": -25.1,
    "Ocarina": -21.8,
    "Harmonica": -25.2,
    "Vibraphone": -22.7,
    "Marimba": -23.5,
    "Xylophone": -22.3,
    "Glockenspiel": -20.6,
    "Tubular bells": -22.7,
    "Thumb piano": -23.3,
    "Balafon": -22.9,
}.items():
    VALS[n]["volume"] = round(-19.5 - l, 1)
MIX = dict(
    zip(
        "Kick,Rim,Snare,Clap,Closed hat,Open hat,Low tom,Mid tom,High tom,Crash,Ride,Cowbell,Shaker,Boom,Snare 2,Pedal hat".split(
            ","
        ),
        (0, -7, -1, -5, -11, -9, -2, -2, -3, -7, -8, -8, -13, -1, -3, -14),
    )
)


def build(name, ls):
    rows, det, _ = inst(name, ls)
    secs, held = INST[name][3], INST[name][4]
    zones = []
    keys = list(ls[0])
    two = len(ls) == 2
    off = 0 if name == "Harp" else 12
    note = []
    for (li, k), x in rows.items():
        cents = next(
            (c for o, s, c in det[li, k] if o == off and s > max(q[1] for q in det[li, k]) * 0.05), None
        )
        if cents is None or abs(cents) > 60:
            cents = next((c for o, s, c in det[li, k] if o == off + 12), 0)
        if abs(cents) > 60 or name == "Tubular bells":
            cents = 5 if name == "Tubular bells" else 0
        if "piano" in name and name != "Thumb piano":
            cents = max(-15, min(10, cents))
        z = dict(note=round(k + off + cents / 100, 3))
        i = keys.index(k)
        z["lo"] = 0 if i == 0 else (keys[i - 1] + k) // 2 + 1 + off
        z["hi"] = 127 if i == len(keys) - 1 else (k + keys[i + 1]) // 2 + off
        z["soft"], z["hard"] = ((0, 72) if li == 0 else (73, 127)) if two else (0, 127)
        if held:
            q, s, e, r, d = loop(x)
            f = int(min(0.08 * R, s * 0.5))
            z["loop"] = [s, e, f]
            x = x[: e + int(0.03 * R)]
            note.append(f"{r:.2f}/{d:.1f}/{(e-s)/R:.1f}s")
        else:
            x = x[: int(secs * R)]
            x = fade(x, min(len(x) / R * 0.45, 2.0))
        body = x[int(0.3 * R) :] if held else x
        g = -22 - loud(body if len(body) > R // 4 else x, 0.3)
        x = x * 10 ** (g / 20)
        pk = np.abs(x).max()
        if pk > 0.98:
            x *= 0.98 / pk
            note.append(f"{k}!{20*np.log10(pk/0.98):.1f}")
        z["file"] = f"{slug(name)}-{k+off}{'ab'[li] if two else ''}.ogg"
        enc(x, z["file"], 3.5 if x.shape[1] == 2 else 4)
        zones.append(z)
    return dict(name=name, values=VALS[name], zones=sorted(zones, key=lambda z: (z["lo"], z["soft"]))), note


def drum(p, secs):
    x = trim(hp(load(p, 1), 25), -36, 0.0015)[: int(secs * R)]
    return fade(x, min(len(x) / R * 0.4, 1.0))


def kit(name):
    pads = []
    for n, layers, secs in KITS[name]:
        out = []
        edges = [0] + {1: [], 2: [0.6], 3: [0.45, 0.78]}[len(layers)] + [1]
        for li, takes in enumerate(layers):
            for t, p in enumerate(takes):
                x = drum(p, secs)
                g = -14 + MIX[n] - loud(x, 0.05) - (len(layers) - 1 - li) * 1.5
                x *= 10 ** (g / 20)
                pk = np.abs(x).max()
                if pk > 0.98:
                    x *= 0.98 / pk
                    print("  ", name, n, p.split("/")[-1], f"-{20*np.log10(pk/.98):.1f} dB")
                f = f"{slug(name)}-{slug(n)}-{li+1}{t+1}.ogg"
                enc(x, f, 4.5)
                out.append(
                    dict(
                        file=f,
                        soft=edges[li],
                        hard=edges[li + 1],
                        take=t + 1 if len(takes) > 1 else 0,
                        name=p.split("/")[-1],
                    )
                )
        pads.append(dict(name=n, layers=out))
    return dict(name=name, pads=pads)


if __name__ == "__main__" and sys.argv[1] == "make":
    c = chosen()
    idx = dict(instruments=[], kits=[], hits=[])
    with ThreadPoolExecutor(2) as ex:
        for i, note in ex.map(lambda n: build(n, c[n]), c):
            idx["instruments"].append(i)
            print(i["name"], len(i["zones"]), *note)
        idx["kits"] = list(ex.map(kit, KITS))
    for n, p in HITS.items():
        if not p:
            continue
        x = trim(hp(load(p, 1), 25), -45, 0.003)[: 6 * R]
        x = fade(x, min(len(x) / R * 0.3, 1.5))
        x *= 0.89 / np.abs(x).max()
        f = "hit-" + slug(n) + ".ogg"
        enc(x, f, 3)
        idx["hits"].append(
            dict(
                name=n.replace("Cymbals/", "Drums/Hats/")
                .replace("Kicks/", "Drums/Kicks/")
                .replace("Percussion/", "Drums/Percussion/")
                .replace("Snares/", "Drums/Snares/"),
                file=f,
            )
        )
    json.dump(idx, open(OUT + "index.json", "w"), indent=0)
    files = sorted(os.listdir(OUT))
    with zipfile.ZipFile(PACK, "w", zipfile.ZIP_STORED) as z:
        for f in files:
            if f.endswith(".zip"):
                continue
            zi = zipfile.ZipInfo(f, (2026, 1, 1, 0, 0, 0))
            zi.compress_type = zipfile.ZIP_DEFLATED if f.endswith("json") else zipfile.ZIP_STORED
            z.writestr(zi, open(OUT + f, "rb").read())
    print(len(files), os.path.getsize(PACK) / 1e6, "MB")

if __name__ == "__main__" and sys.argv[1] == "need":
    c = chosen()
    need = [p for ls in c.values() for l in ls for p in l.values()]
    need += [p for ps in KITS.values() for _, ly, _ in ps for l in ly for p in l] + [
        p for p in HITS.values() if p
    ]
    print("\n".join(dict.fromkeys(need)))
shutil.rmtree(OUT)
