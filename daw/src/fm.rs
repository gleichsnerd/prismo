// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Four pure tones that bend each other: any of them can bend any, itself too, by as much as
//! you like, and any can be heard.

use std::f32::consts::{PI, TAU};
use std::sync::OnceLock;

use crate::params::{MAIN, ParamSpec};

/// The sounds: a group, a name, and what each changes. "a>b" is how much tone a bends tone b.
pub const SOUNDS: &[(&str, &str, &str)] = &[
    (
        "Keys",
        "Crystal keys",
        "t2_ratio=14 t2_decay=.35 t2_sustain=0 2>1=.22 t3_ratio=1 t3_heard=.7 t3_fine=4 t4_ratio=1 t4_decay=1.6 t4_sustain=.2 4>3=.28 env_decay=2400 env_sustain=.15 env_release=350",
    ),
    (
        "Keys",
        "Metal organ",
        "t2_ratio=2 t2_heard=.5 t3_ratio=3 t3_heard=.3 t4_ratio=1 4>4=.35 4>1=.2 env_attack=8 env_release=80 volume=-3",
    ),
    (
        "Keys",
        "Bright clav",
        "t2_ratio=3 t2_decay=.5 t2_sustain=.1 2>1=.5 2>2=.3 t3_ratio=5 t3_decay=.08 t3_sustain=0 3>1=.35 env_decay=900 env_sustain=0 env_release=60",
    ),
    (
        "Bass",
        "Solid bass",
        "tune=-12 t2_ratio=1 t2_decay=.3 t2_sustain=.25 2>1=.45 2>2=.2 t3_ratio=2 t3_decay=.12 t3_sustain=0 3>1=.3 env_decay=900 env_sustain=.5 env_release=70 width=0",
    ),
    (
        "Bass",
        "Growl machine",
        "tune=-12 t2_ratio=1 2>1=.6 t3_ratio=1.5 3>2=.45 t4_ratio=.5 4>2=.35 4>4=.3 t2_attack=.12 env_release=90 width=.2 volume=-1",
    ),
    (
        "Pad",
        "Frozen lake",
        "t2_ratio=2 t2_attack=2.5 2>1=.16 t2_fine=5 t3_ratio=1 t3_heard=.8 t3_fine=-7 t4_ratio=3 t4_attack=4 4>3=.12 env_attack=900 env_release=2200 width=.9 volume=-2",
    ),
    (
        "Pad",
        "Glass choir",
        "t2_ratio=1 2>1=.2 2>2=.25 t3_ratio=2 t3_heard=.45 t3_fine=6 t4_ratio=4 t4_heard=.2 t4_fine=-8 env_attack=450 env_release=1500 width=.9",
    ),
    (
        "Lead",
        "Wire lead",
        "t2_ratio=1 2>1=.35 2>2=.4 t3_ratio=2 3>1=.15 t3_fine=6 env_attack=6 env_release=160 width=.3 volume=-2.5",
    ),
    (
        "Pluck",
        "Tin drops",
        "t2_ratio=3.5 t2_decay=.18 t2_sustain=0 2>1=.45 t3_ratio=7 t3_heard=.25 t3_decay=.09 t3_sustain=0 env_decay=500 env_sustain=0 env_release=400 width=.7",
    ),
    (
        "Pluck",
        "Log hits",
        "t2_ratio=1.41 t2_decay=.05 t2_sustain=0 2>1=.7 env_decay=170 env_sustain=0 env_release=120 volume=3",
    ),
    (
        "Effect",
        "Angry machine",
        "t2_ratio=.27 2>1=.9 t3_ratio=1.73 3>2=.7 1>3=.5 t4_ratio=.1 4>3=.8 4>4=.5 env_release=300 width=.6 volume=-3",
    ),
];

const N: usize = 4;
// Each tone's own controls, then who bends whom, then the whole's.
const EACH: usize = 7;
const RATIO: usize = 0;
const FINE: usize = 1;
const HEARD: usize = 2;
const ATTACK: usize = 3;
const DECAY: usize = 4;
const SUSTAIN: usize = 5;
const BY_TOUCH: usize = 6;
const BENDS: usize = N * EACH;
const WHOLE: usize = BENDS + N * N;
const BRIGHT: usize = WHOLE;
const ENV: usize = WHOLE + 1;
const TOUCH: usize = WHOLE + 5;
const WIDTH: usize = WHOLE + 6;
const TUNE: usize = WHOLE + 7;
const VOLUME: usize = WHOLE + 8;

pub fn specs() -> &'static [ParamSpec] {
    static P: OnceLock<Vec<ParamSpec>> = OnceLock::new();
    P.get_or_init(|| {
        let mut v = vec![];
        let p = |id: &str, label: &str, unit: &str, lo, hi, def, group: &str| {
            ParamSpec::new(id, label, unit, lo, hi, def).group(group)
        };
        for t in 1..=N {
            let g = format!("Tone {t}");
            let id = |s: &str| format!("t{t}_{s}");
            v.push(p(&id("ratio"), "How high", "x", 0.1, 16.0, 1.0, &g).log());
            v.push(p(&id("fine"), "Detune", "ct", -50.0, 50.0, 0.0, &g));
            v.push(p(&id("heard"), "Heard", "%", 0.0, 1.0, if t == 1 { 1.0 } else { 0.0 }, &g));
            v.push(p(&id("attack"), "Fade in", "s", 0.001, 10.0, 0.001, &g).log());
            v.push(p(&id("decay"), "Settle", "s", 0.01, 10.0, 1.0, &g).log());
            v.push(p(&id("sustain"), "Hold", "%", 0.0, 1.0, 1.0, &g));
            v.push(p(&id("touch"), "Touch", "%", 0.0, 1.0, 0.4, &g));
        }
        for a in 1..=N {
            for b in 1..=N {
                let name = if a == b { format!("{a} itself") } else { format!("{a} bends {b}") };
                v.push(p(&format!("{a}>{b}"), &name, "%", 0.0, 1.0, 0.0, "Who bends whom"));
            }
        }
        let g = "The whole sound";
        v.push(p("bright", "Brightness", "%", 0.0, 2.0, 1.0, g));
        v.push(p("env_attack", "Fade in", "ms", 0.5, 10000.0, 2.0, g).log());
        v.push(p("env_decay", "Settle", "ms", 5.0, 20000.0, 1000.0, g).log());
        v.push(p("env_sustain", "Hold", "%", 0.0, 1.0, 1.0, g));
        v.push(p("env_release", "Fade out", "ms", 5.0, 20000.0, 120.0, g).log());
        v.push(p("touch", "Touch", "%", 0.0, 1.0, 0.7, g));
        v.push(p("width", "Width", "%", 0.0, 1.0, 0.4, g));
        v.push(p("tune", "Tune", "st", -24.0, 24.0, 0.0, g));
        v.push(p("volume", "Loudness", "dB", -24.0, 12.0, 0.0, g));
        v
    })
}

pub fn main() -> &'static [ParamSpec] {
    static P: OnceLock<Vec<ParamSpec>> = OnceLock::new();
    P.get_or_init(|| {
        let mut v: Vec<ParamSpec> = specs()[WHOLE..].to_vec();
        // The second tone's what there is to bend the first with, to begin with.
        let one = |id: &str, name: &str| {
            let mut p = specs().iter().find(|p| p.id == id).unwrap().clone();
            p.label = name.into();
            p
        };
        v.insert(1, one("2>1", "Metal"));
        v.insert(2, one("t2_ratio", "Colour"));
        v.into_iter().map(|p| p.group(MAIN)).collect()
    })
}

/// How far a tone's bent at the most, in turns.
const FAR: f32 = 2.0;
/// The knob's finer near nothing, where it's heard most.
fn far(x: f32) -> f32 {
    x * x * FAR
}

/// One turn of the sound as it is once it's settled (or as it starts), for the Studio to draw.
pub fn turn(p: &[f32], points: usize, start: bool) -> Vec<f32> {
    let level = |t: usize| if start { 1.0 } else { p[t * EACH + SUSTAIN] };
    let (mut last, mut before) = ([0f32; N], [0f32; N]);
    let mut out = vec![0f32; points];
    // Once round first, for what bends itself to find its way.
    let n = points * 8;
    for i in 0..n * 2 {
        let x = (i % n) as f32 / n as f32;
        let mut now = [0f32; N];
        for t in 0..N {
            let by: f32 = (0..N).map(|a| far(p[BENDS + a * N + t]) * p[BRIGHT] * (last[a] + before[a]) * 0.5).sum();
            // A tone that isn't a whole number of turns is drawn as the nearest that is.
            now[t] = (TAU * (x * p[t * EACH + RATIO].round().max(1.0) + by)).sin() * level(t);
        }
        (before, last) = (last, now);
        if i >= n && i % 8 == 0 {
            out[(i - n) / 8] = (0..N).map(|t| now[t] * p[t * EACH + HEARD]).sum();
        }
    }
    let peak = out.iter().fold(1e-4f32, |m, x| m.max(x.abs()));
    out.iter_mut().for_each(|x| *x /= peak);
    out
}

#[derive(Clone, Copy, Default)]
struct Slope {
    v: f32,
    rising: bool,
}

impl Slope {
    fn step(&mut self, up: f32, down: f32, hold: f32) -> f32 {
        if self.rising {
            self.v += up;
            if self.v >= 1.0 {
                (self.v, self.rising) = (1.0, false);
            }
        } else {
            self.v += (hold - self.v) * down;
        }
        self.v
    }
}

#[derive(Clone, Copy)]
struct Voice {
    key: u8,
    down: bool,
    on: bool,
    age: u64,
    bend: f32,
    velocity: f32,
    phase: [f32; N],
    last: [f32; N],
    before: [f32; N],
    slope: [Slope; N],
    whole: Slope,
    left: f32,
}

const VOICES: usize = 24;

pub struct Fm {
    rate: f32,
    p: Vec<f32>,
    voices: [Voice; VOICES],
    age: u64,
    tuning: [f32; 128],
    bend: f32,
    volume: f32,
    /// How far each bends each now: following the knobs, not jumping.
    bends: [f32; N * N],
    heard: [f32; N],
    fresh: bool,
    /// For the way down from twice the rate.
    half: [[f32; 2]; TAPS],
    half_at: usize,
    /// A half-band filter's taps, every other one: the ones between are nothing.
    taps: [f32; 6],
}

const TAPS: usize = 23;

impl Fm {
    pub fn new(rate: f32) -> Fm {
        let v = Voice {
            key: 0,
            down: false,
            on: false,
            age: 0,
            bend: 0.0,
            velocity: 0.0,
            phase: [0.0; N],
            last: [0.0; N],
            before: [0.0; N],
            slope: [Slope::default(); N],
            whole: Slope::default(),
            left: 1.0,
        };
        Fm {
            rate,
            p: specs().iter().map(|p| p.def).collect(),
            voices: [v; VOICES],
            age: 0,
            tuning: [0.0; 128],
            bend: 0.0,
            volume: 1.0,
            bends: [0.0; N * N],
            heard: [0.0; N],
            fresh: true,
            half: [[0.0; 2]; TAPS],
            half_at: 0,
            taps: {
                let mut h: [f32; 6] = std::array::from_fn(|k| {
                    let x = (2 * k + 1) as f32;
                    let w = 0.42 + 0.5 * (PI * x / 12.0).cos() + 0.08 * (TAU * x / 12.0).cos();
                    (PI * x / 2.0).sin() / (PI * x) * w
                });
                let all: f32 = h.iter().sum();
                h.iter_mut().for_each(|x| *x *= 0.25 / all);
                h
            },
        }
    }
    pub fn set(&mut self, i: usize, v: f32) {
        if let Some(x) = self.p.get_mut(i) {
            *x = v;
        }
    }
    pub fn tune(&mut self, key: usize, by: f32) {
        self.tuning[key & 127] = by;
    }
    pub fn pitch_bend(&mut self, semitones: f32) {
        self.bend = semitones;
    }
    pub fn note_bend(&mut self, key: u8, semitones: f32) {
        self.voices.iter_mut().filter(|v| v.on && v.key == key).for_each(|v| v.bend = semitones);
    }
    pub fn note_on(&mut self, key: u8, velocity: f32) {
        self.age += 1;
        let i = (0..VOICES)
            .find(|&i| !self.voices[i].on)
            .or_else(|| (0..VOICES).min_by_key(|&i| (self.voices[i].down, self.voices[i].age)))
            .unwrap_or(0);
        self.voices.iter_mut().filter(|v| v.key == key).for_each(|v| v.down = false);
        let rise = Slope { v: 0.0, rising: true };
        self.voices[i] = Voice {
            key,
            down: true,
            on: true,
            age: self.age,
            bend: 0.0,
            velocity: velocity.clamp(0.0, 1.0),
            phase: [0.0; N],
            last: [0.0; N],
            before: [0.0; N],
            slope: [rise; N],
            whole: rise,
            left: 1.0,
        };
    }
    pub fn note_off(&mut self, key: u8) {
        self.voices.iter_mut().filter(|v| v.key == key).for_each(|v| v.down = false);
    }
    pub fn all_notes_off(&mut self) {
        self.voices.iter_mut().for_each(|v| v.down = false);
    }

    pub fn render_add(&mut self, out: &mut [f32], frames: usize) {
        let p = &self.p;
        // Twice as fast as it's heard: what's bent far goes very high, and would fold back down.
        let rate = self.rate * 2.0;
        let want: [f32; N * N] = std::array::from_fn(|i| far(p[BENDS + i]) * p[BRIGHT]);
        let hear: [f32; N] = std::array::from_fn(|t| p[t * EACH + HEARD]);
        let to = 10f32.powf(p[VOLUME] / 20.0) * 0.3;
        if self.fresh {
            (self.fresh, self.bends, self.heard, self.volume) = (false, want, hear, to);
        }
        let per = |s: f32| 1.0 / (s * rate).max(1.0);
        let near = |s: f32| 1.0 - (-3.0 / (s * rate).max(1.0)).exp();
        let slopes: [(f32, f32, f32); N] = std::array::from_fn(|t| {
            let e = &p[t * EACH..];
            (per(e[ATTACK]), near(e[DECAY]), e[SUSTAIN])
        });
        let whole = (per(p[ENV] / 1000.0), near(p[ENV + 1] / 1000.0), p[ENV + 2]);
        let off = 0.001f32.powf(1.0 / (p[ENV + 3] / 1000.0 * rate));
        let sides: [(f32, f32); N] = std::array::from_fn(|t| {
            let x = p[WIDTH] * [-0.25, 0.4, 0.9, -0.9][t];
            (((1.0 - x) * PI / 4.0).sin() * 1.414, ((1.0 + x) * PI / 4.0).sin() * 1.414)
        });
        // Each note's tones: how fast they turn, and how far they go.
        let mut by = [([0f32; N], [0f32; N], 0f32); VOICES];
        for (v, b) in self.voices.iter().zip(&mut by).filter(|x| x.0.on) {
            let n = v.key as f32 + self.tuning[v.key as usize & 127] + p[TUNE] + self.bend + v.bend;
            let hz = 440.0 * 2f32.powf((n - 69.0) / 12.0);
            for t in 0..N {
                let e = &p[t * EACH..];
                b.0[t] = (hz * e[RATIO] * 2f32.powf(e[FINE] / 1200.0) / rate).min(0.45);
                b.1[t] = 1.0 - e[BY_TOUCH] * (1.0 - v.velocity);
            }
            b.2 = 1.0 - p[TOUCH] * (1.0 - v.velocity.powf(1.3));
        }
        for f in out[..frames * 2].chunks_exact_mut(2) {
            for (a, b) in self.bends.iter_mut().zip(&want) {
                *a += (b - *a) * 0.004;
            }
            for (a, b) in self.heard.iter_mut().zip(&hear) {
                *a += (b - *a) * 0.004;
            }
            self.volume += (to - self.volume) * 0.004;
            for _ in 0..2 {
                let (mut l, mut r) = (0.0, 0.0);
                for (v, (speed, force, loud)) in self.voices.iter_mut().zip(&by).filter(|x| x.0.on) {
                    let mut now = [0f32; N];
                    // What bends itself goes by where it's been on average, or it screams.
                    let from: [f32; N] = std::array::from_fn(|a| (v.last[a] + v.before[a]) * 0.5);
                    for t in 0..N {
                        let e = v.slope[t].step(slopes[t].0, slopes[t].1, slopes[t].2);
                        let x: f32 = (0..N).map(|a| self.bends[a * N + t] * from[a]).sum();
                        now[t] = (TAU * (v.phase[t] + x)).sin() * e * force[t];
                        v.phase[t] += speed[t];
                        if v.phase[t] >= 1.0 {
                            v.phase[t] -= 1.0;
                        }
                    }
                    (v.before, v.last) = (v.last, now);
                    if !v.down {
                        v.left *= off;
                    }
                    let g = v.whole.step(whole.0, whole.1, whole.2) * v.left * loud;
                    for t in 0..N {
                        // As loud as it's set to be heard, whatever it does to the others.
                        let x = now[t] / force[t].max(0.05) * self.heard[t] * g;
                        l += x * sides[t].0;
                        r += x * sides[t].1;
                    }
                    if (v.left < 1e-4 || (whole.2 < 1e-4 && !v.whole.rising && v.whole.v < 1e-4)) && v.on {
                        v.on = false;
                    }
                }
                self.half_at = (self.half_at + 1) % TAPS;
                self.half[self.half_at] = [l, r];
            }
            for (c, o) in f.iter_mut().enumerate() {
                let at = |k: usize| self.half[(self.half_at + TAPS - k) % TAPS][c];
                let mut y = 0.5 * at(11);
                for (k, h) in self.taps.iter().enumerate() {
                    y += h * (at(11 - (2 * k + 1)) + at(11 + 2 * k + 1));
                }
                *o += y * self.volume;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Instrument;
    const RATE: f32 = 48000.0;

    fn play(b: &mut Fm, secs: f32) -> Vec<f32> {
        let mut out = vec![0f32; (secs * RATE) as usize * 2];
        for x in out.chunks_mut(512) {
            let n = x.len() / 2;
            b.render_add(x, n);
        }
        out
    }
    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
    }
    fn set(b: &mut Fm, id: &str, v: f32) {
        b.set(specs().iter().position(|p| p.id == id).unwrap(), v);
    }
    fn loud_at(x: &[f32], hz: f32) -> f32 {
        let (mut a, mut b) = (0.0, 0.0);
        for (i, f) in x.chunks(2).enumerate() {
            let (s, c) = (TAU * hz * i as f32 / RATE).sin_cos();
            a += f[0] * s;
            b += f[0] * c;
        }
        (a * a + b * b).sqrt() * 4.0 / x.len() as f32
    }

    #[test]
    fn a_tone_bends_another() {
        let mut f = Fm::new(RATE);
        set(&mut f, "width", 0.0);
        f.note_on(57, 1.0);
        play(&mut f, 0.1);
        let x = play(&mut f, 0.5);
        let one = loud_at(&x, 220.0);
        assert!(one > 0.2 && loud_at(&x, 660.0) < one * 0.001, "pure");
        // Bent by one three times as fast, there's 220 either side of every 660.
        let mut f = Fm::new(RATE);
        for (id, v) in [("width", 0.0), ("2>1", 0.4), ("t2_ratio", 3.0)] {
            set(&mut f, id, v);
        }
        f.note_on(57, 1.0);
        play(&mut f, 0.1);
        let x = play(&mut f, 0.5);
        assert!(loud_at(&x, 880.0) > 0.05 && loud_at(&x, 440.0) > 0.05 && loud_at(&x, 660.0) < 0.005);
        // By how much is what the sums say: the first of them is J1.
        let far = far(0.4) * TAU;
        let j1: f32 =
            (0..1000).map(|i| (PI * i as f32 / 1000.0, i)).map(|(t, _)| (t - far * t.sin()).cos()).sum::<f32>()
                / 1000.0;
        assert!((loud_at(&x, 880.0) / one - j1.abs()).abs() < 0.02, "{} {j1}", loud_at(&x, 880.0) / one);
        f.note_off(57);
        play(&mut f, 0.5);
        assert!(rms(&play(&mut f, 0.1)) < 1e-4 && f.voices.iter().all(|v| !v.on));
    }

    #[test]
    fn any_can_bend_any_and_it_stays_in_bounds() {
        let mut f = Fm::new(RATE);
        for i in 0..N * N {
            f.set(BENDS + i, 1.0);
        }
        for t in 0..N {
            f.set(t * EACH + HEARD, 1.0);
        }
        for k in [30, 60, 90, 120] {
            f.note_on(k, 1.0);
        }
        let x = play(&mut f, 1.0);
        assert!(x.iter().all(|v| v.is_finite() && v.abs() < 8.0));
    }

    #[test]
    fn little_folds_back() {
        // A high note, bent hard: next to nothing where nothing should be.
        let mut f = Fm::new(RATE);
        for (id, v) in [("width", 0.0), ("2>1", 0.45), ("t2_ratio", 1.0)] {
            set(&mut f, id, v);
        }
        f.note_on(93, 1.0); // 1760
        play(&mut f, 0.1);
        let x = play(&mut f, 0.5);
        let one = loud_at(&x, 1760.0);
        for k in 1..8 {
            let between = 1760.0 * (k as f32 + 0.5);
            assert!(loud_at(&x, between) < one * 0.01, "{between}");
        }
    }

    #[test]
    fn every_sound_is_about_as_loud() {
        for (_, name, _) in SOUNDS {
            let i = Instrument::own(name).unwrap();
            let mut r = crate::instrument::Running::new(&i, RATE).unwrap();
            for k in [57, 60, 64] {
                r.note_on(k, 0.8);
            }
            let mut out = vec![0f32; 48000 * 2];
            for x in out.chunks_mut(512) {
                let n = x.len() / 2;
                r.render_add(x, n);
            }
            let (loud, peak) = (rms(&out), out.iter().fold(0f32, |m, v| m.max(v.abs())));
            assert!((0.03..0.4).contains(&loud) && peak < 1.8, "{name}: {loud} {peak}");
        }
    }

    #[test]
    #[ignore]
    fn how_long_it_takes() {
        let mut f = Fm::new(RATE);
        (40..56).for_each(|k| f.note_on(k, 0.8));
        let t = std::time::Instant::now();
        play(&mut f, 2.0);
        println!("{:.1}% for 16 notes", t.elapsed().as_secs_f32() * 50.0);
    }
}
