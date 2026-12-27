// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Effects to play with (a looper, beat repeat, auto pan, a tape echo) and ones for voices and
//! guitars (pitch correction, a vocoder, an amp and its speaker). Everything's allocated when
//! one's made; running it never does.

use std::collections::HashMap;
use std::f32::consts::{PI, TAU};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, Weak};

use crate::devices::{Biquad, DeviceSpec};
use crate::params::ParamSpec;

/// Where the song is as a block starts.
#[derive(Clone, Copy, Debug)]
pub struct At {
    pub bpm: f32,
    /// The beat it starts on (None: it's stopped).
    pub beat: Option<f64>,
    /// Beats a frame
    pub step: f64,
}

impl At {
    pub fn still(bpm: f32, rate: f32) -> At {
        At { bpm, beat: None, step: bpm as f64 / 60.0 / rate as f64 }
    }
    pub fn playing(bpm: f32, rate: f32, beat: f64) -> At {
        At { beat: Some(beat), ..At::still(bpm, rate) }
    }
}

const NOTES: &[(&str, f64)] = &[
    ("1/32", 0.125),
    ("1/16", 0.25),
    ("1/8T", 1.0 / 3.0),
    ("1/8", 0.5),
    ("1/4T", 2.0 / 3.0),
    ("1/8D", 0.75),
    ("1/4", 1.0),
    ("1/4D", 1.5),
    ("1/2", 2.0),
];
const TURNS: &[(&str, f64)] =
    &[("1/16", 0.25), ("1/8", 0.5), ("1/4", 1.0), ("1/2", 2.0), ("4 beats", 4.0), ("8 beats", 8.0), ("16 beats", 16.0)];
const SLICES: &[(&str, f64)] =
    &[("1/4", 1.0), ("1/8", 0.5), ("1/8T", 1.0 / 3.0), ("1/16", 0.25), ("1/16T", 1.0 / 6.0), ("1/32", 0.125)];
const EVERY: &[(&str, f64)] =
    &[("Beat", 1.0), ("2 beats", 2.0), ("4 beats", 4.0), ("8 beats", 8.0), ("16 beats", 16.0)];
const LASTS: &[(&str, f64)] = &[("1/4", 1.0), ("1/2", 2.0), ("3/4", 3.0), ("4 beats", 4.0)];
pub const LOOPS: &[(&str, f64)] = &[("4 beats", 4.0), ("8 beats", 8.0), ("16 beats", 16.0), ("32 beats", 32.0)];

const KEYS: &[&str] = &["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
/// The scales a voice can be put in, as the notes they have.
const SCALES: &[(&str, u16)] = &[
    ("All notes", 0b1111_1111_1111),
    ("Major", 0b1010_1011_0101),
    ("Minor", 0b0101_1010_1101),
    ("5 major", 0b0010_1001_0101),
    ("5 minor", 0b0100_1010_1001),
];
const CHORDS: &[(&str, &[f32])] = &[
    ("One note", &[0.0]),
    ("Octaves", &[-12.0, 0.0, 12.0]),
    ("Fifths", &[0.0, 7.0, 12.0]),
    ("Major", &[0.0, 4.0, 7.0, 12.0]),
    ("Minor", &[0.0, 3.0, 7.0, 12.0]),
];

/// What a split makes of a sound: a word for it, how many parts, and whether by pitch.
pub const SPLITS: &[(&str, usize, bool)] = &[
    ("2 copies", 2, false),
    ("3 copies", 3, false),
    ("4 copies", 4, false),
    ("Lows and highs", 2, true),
    ("Lows, middle, highs", 3, true),
];

/// What the parts of a split are called.
pub fn parts(params: &[f32]) -> &'static [&'static str] {
    let (_, n, by_pitch) = split_of(params);
    match (n, by_pitch) {
        (2, true) => &["Lows", "Highs"],
        (3, true) => &["Lows", "Middle", "Highs"],
        (n, _) => &["Copy 1", "Copy 2", "Copy 3", "Copy 4"][..n],
    }
}
fn split_of(p: &[f32]) -> (&'static str, usize, bool) {
    SPLITS[(p.first().map_or(0.0, |x| x.round().max(0.0)) as usize).min(SPLITS.len() - 1)]
}

/// The pairs of outputs and of inputs a box outside can be plugged into.
const OUTS: &[&str] = &["3 and 4", "5 and 6", "7 and 8"];
const INS: &[&str] = &["1 and 2", "3 and 4", "5 and 6", "7 and 8", "1", "2", "3", "4", "5", "6", "7", "8"];

fn names(v: &[(&'static str, f64)]) -> Vec<&'static str> {
    v.iter().map(|x| x.0).collect()
}
fn pick(v: &[(&str, f64)], p: f32) -> f64 {
    v[(p.round().max(0.0) as usize).min(v.len() - 1)].1
}

pub fn specs() -> Vec<DeviceSpec> {
    let p = ParamSpec::new;
    let choice = |id: &str, label: &str, of: &[&str], def: f32| p(id, label, "", 0.0, 1.0, def).choices(of);
    let mix = |v| p("mix", "Mix", "%", 0.0, 1.0, v);
    let spec = |kind, name, params, sidechain| DeviceSpec {
        kind,
        name,
        family: match kind {
            "tape" => "Space",
            "autopan" => "Modulation",
            "repeat" | "looper" | "split" | "outside" => "Playing",
            _ => "Voice and guitar",
        },
        params,
        engine: None,
        analyzer: false,
        sidechain,
    };
    vec![
        spec(
            "autopan",
            "Auto pan",
            vec![
                choice("turn", "Every", &names(TURNS), 4.0),
                p("amount", "Amount", "%", 0.0, 1.0, 0.7),
                choice("wave", "Shape", &["Smooth", "Straight", "Jump", "Fall", "Rise"], 0.0),
                choice("does", "Moves", &["Sides", "Loudness"], 0.0),
            ],
            false,
        ),
        spec(
            "repeat",
            "Beat repeat",
            vec![
                choice("size", "Piece", &names(SLICES), 3.0),
                choice("every", "Every", &names(EVERY), 2.0),
                choice("lasts", "Lasts", &names(LASTS), 0.0),
                p("chance", "Chance", "%", 0.0, 1.0, 1.0),
                p("fade", "Dies away", "%", 0.0, 1.0, 0.0),
                choice("now", "Now", &["Off", "On"], 0.0),
                mix(1.0),
            ],
            false,
        ),
        spec(
            "tape",
            "Tape echo",
            vec![
                choice("time", "Echo every", &names(NOTES), 5.0),
                p("repeats", "Feedback", "%", 0.0, 1.1, 0.45),
                p("wobble", "Wobble", "%", 0.0, 1.0, 0.3),
                p("age", "Age", "%", 0.0, 1.0, 0.4),
                mix(0.3),
            ],
            false,
        ),
        spec(
            "looper",
            "Looper",
            vec![choice("beats", "Loop is", &names(LOOPS), 1.0), p("level", "Loop level", "dB", -60.0, 6.0, 0.0)],
            false,
        ),
        spec(
            "outside",
            "Outside box",
            vec![
                choice("out", "Out by", OUTS, 0.0),
                choice("in", "Back in by", INS, 0.0),
                p("send", "Send", "dB", -24.0, 12.0, 0.0),
                p("back", "Return", "dB", -24.0, 24.0, 0.0),
                p("ms", "Delay", "ms", 0.0, 200.0, 0.0),
                mix(1.0),
            ],
            false,
        ),
        spec(
            "split",
            "Side by side",
            vec![
                choice("into", "Split into", &SPLITS.iter().map(|s| s.0).collect::<Vec<_>>(), 0.0),
                p("part1", "Part 1", "dB", -60.0, 12.0, 0.0),
                p("part2", "Part 2", "dB", -60.0, 12.0, 0.0),
                p("part3", "Part 3", "dB", -60.0, 12.0, 0.0),
                p("part4", "Part 4", "dB", -60.0, 12.0, 0.0),
                p("low", "Low split", "Hz", 40.0, 1000.0, 200.0).log(),
                p("high", "High split", "Hz", 1000.0, 12000.0, 2500.0).log(),
            ],
            false,
        ),
        spec(
            "intune",
            "In tune",
            vec![
                choice("key", "Key", KEYS, 0.0),
                choice("scale", "Scale", &SCALES.iter().map(|s| s.0).collect::<Vec<_>>(), 0.0),
                p("amount", "Amount", "%", 0.0, 1.0, 1.0),
                p("speed", "Slide", "ms", 0.0, 400.0, 60.0),
                p("shift", "Up or down", "st", -12.0, 12.0, 0.0),
                mix(1.0),
            ],
            false,
        ),
        spec(
            "vocoder",
            "Vocoder",
            vec![
                p("note", "Robot note", "", 24.0, 72.0, 45.0).choices(
                    &(24..=72)
                        .map(|k| format!("{}{}", KEYS[k % 12], k as i32 / 12 - 1))
                        .collect::<Vec<_>>()
                        .iter()
                        .map(|s| s.as_str())
                        .collect::<Vec<_>>(),
                ),
                choice("chord", "Robot chord", &CHORDS.iter().map(|s| s.0).collect::<Vec<_>>(), 2.0),
                p("clear", "Clearness", "%", 0.0, 1.0, 0.6),
                p("breath", "Breath", "%", 0.0, 1.0, 0.3),
                p("smear", "Smear", "ms", 5.0, 400.0, 25.0).log(),
                mix(1.0),
            ],
            true,
        ),
        spec(
            "amp",
            "Amp",
            vec![
                choice("amp", "Amp", &["Clean", "Crunch", "Lead"], 1.0),
                p("drive", "Drive", "%", 0.0, 1.0, 0.5),
                p("bass", "Bass", "dB", -12.0, 12.0, 0.0),
                p("middle", "Middle", "dB", -12.0, 12.0, 0.0),
                p("treble", "Treble", "dB", -12.0, 12.0, 0.0),
                choice("speaker", "Speaker", &["None", "Small", "Big", "Bass"], 2.0),
                p("output", "Output", "dB", -24.0, 12.0, -9.0),
            ],
            false,
        ),
    ]
    .into_iter()
    .map(|mut d| {
        // The robot's note is a choice of 49, starting on A2.
        if let Some(n) = d.params.iter_mut().find(|p| p.id == "note") {
            n.def = 21.0;
        }
        d
    })
    .collect()
}

/// One of them, running.
pub enum Effect {
    Pan(Pan),
    Repeat(Repeat),
    Tape(Tape),
    Looper(Looper),
    InTune(InTune),
    Vocoder(Vocoder),
    Amp(Amp),
    /// The chain runs what's in its parts: see audio/track.rs.
    Split(Split),
    /// Its input comes from the sound card: see audio/track.rs.
    Outside(Outside),
}

impl Effect {
    pub fn new(kind: &str, rate: f32) -> Option<Effect> {
        Some(match kind {
            "autopan" => Effect::Pan(Pan { turn: 0.0, l: 1.0, r: 1.0, rate }),
            "repeat" => Effect::Repeat(Repeat::new(rate)),
            "tape" => Effect::Tape(Tape::new(rate)),
            "looper" => Effect::Looper(Looper::new(rate)),
            "intune" => Effect::InTune(InTune::new(rate)),
            "vocoder" => Effect::Vocoder(Vocoder::new(rate)),
            "amp" => Effect::Amp(Amp::new(rate)),
            "split" => Effect::Split(Split::new(rate)),
            "outside" => Effect::Outside(Outside::new(rate)),
            _ => return None,
        })
    }
    pub fn latency(&self) -> usize {
        match self {
            Effect::InTune(t) => t.behind,
            Effect::Outside(o) => o.late,
            _ => 0,
        }
    }
    pub fn process(&mut self, io: &mut [f32], p: &[f32], key: Option<&[f32]>, at: At) {
        match self {
            Effect::Pan(x) if p.len() >= 4 => x.process(io, p, at),
            Effect::Repeat(x) if p.len() >= 7 => x.process(io, p, at),
            Effect::Tape(x) if p.len() >= 5 => x.process(io, p, at),
            Effect::Looper(x) if p.len() >= 2 => x.process(io, p, at),
            Effect::InTune(x) if p.len() >= 6 => x.process(io, p),
            Effect::Vocoder(x) if p.len() >= 6 => x.process(io, p, key),
            Effect::Amp(x) if p.len() >= 7 => x.process(io, p),
            _ => {}
        }
    }
}

fn db(x: f32) -> f32 {
    10f32.powf(x / 20.0)
}
/// How much of the way there to go each frame, to be most of it in this long.
fn slew(ms: f32, rate: f32) -> f32 {
    1.0 - (-1.0 / (ms.max(0.01) * 0.001 * rate)).exp()
}

/// What a cubic through four samples is, between the middle two.
fn between(a: f32, b: f32, c: f32, d: f32, t: f32) -> f32 {
    b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)))
}

/// The last while of a stereo sound.
struct Ring {
    data: Vec<f32>,
    len: usize,
    w: usize,
}

impl Ring {
    fn new(len: usize) -> Ring {
        Ring { data: vec![0.0; len * 2], len, w: 0 }
    }
    fn push(&mut self, l: f32, r: f32) {
        self.data[self.w * 2] = l;
        self.data[self.w * 2 + 1] = r;
        self.w = (self.w + 1) % self.len;
    }
    /// The sound `lag` frames before the newest (at least 1).
    fn back(&self, lag: f32) -> [f32; 2] {
        let lag = lag.clamp(1.0, self.len as f32 - 4.0);
        let whole = lag.floor();
        let t = 1.0 - (lag - whole);
        let i = self.w + 2 * self.len - 1 - whole as usize;
        // Between the one a frame older and this.
        let at = |k: usize, c: usize| self.data[((i + k + self.len - 2) % self.len) * 2 + c];
        std::array::from_fn(|c| between(at(0, c), at(1, c), at(2, c), at(3, c), t))
    }
}

// ---- auto pan

pub struct Pan {
    /// How far through its turn, when the song's stopped.
    turn: f64,
    l: f32,
    r: f32,
    rate: f32,
}

impl Pan {
    fn process(&mut self, io: &mut [f32], p: &[f32], at: At) {
        let every = pick(TURNS, p[0]);
        let k = slew(1.5, self.rate);
        for (i, f) in io.chunks_exact_mut(2).enumerate() {
            let x = match at.beat {
                Some(b) => {
                    self.turn = ((b + i as f64 * at.step) / every).rem_euclid(1.0);
                    self.turn
                }
                None => {
                    self.turn = (self.turn + at.step / every).fract();
                    self.turn
                }
            } as f32;
            let s = match p[2].round() as u8 {
                0 => (x * TAU).sin(),
                1 => 1.0 - 4.0 * ((x + 0.25).fract() - 0.5).abs(),
                2 => {
                    if x < 0.5 {
                        1.0
                    } else {
                        -1.0
                    }
                }
                3 => 1.0 - 2.0 * x,
                _ => 2.0 * x - 1.0,
            } * p[1];
            let (l, r) = if p[3] < 0.5 {
                ((1.0 - s).min(1.0), (1.0 + s).min(1.0))
            } else {
                let g = 1.0 - 0.5 * (p[1] - s);
                (g, g)
            };
            self.l += (l - self.l) * k;
            self.r += (r - self.r) * k;
            f[0] *= self.l;
            f[1] *= self.r;
        }
    }
}

// ---- beat repeat

pub struct Repeat {
    rate: f32,
    buf: Vec<f32>,
    /// Repeating now: frames since it began, and its piece's length.
    on: Option<(usize, usize)>,
    /// How much of the repeats is heard, so it comes and goes without a click.
    heard: f32,
}

/// Something between 0 and 1 that's the same each time for the same number.
fn chance(n: i64) -> f32 {
    let mut x = (n as u64).wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((x ^ (x >> 31)) >> 40) as f32 / (1u64 << 24) as f32
}

impl Repeat {
    fn new(rate: f32) -> Repeat {
        Repeat { rate, buf: vec![0.0; (rate * 4.0) as usize * 2], on: None, heard: 0.0 }
    }
    fn process(&mut self, io: &mut [f32], p: &[f32], at: At) {
        let (size, every) = (pick(SLICES, p[0]), pick(EVERY, p[1]));
        // Never longer than it's every.
        let lasts = pick(LASTS, p[2]).min(every);
        let k = slew(1.0, self.rate);
        let edge = (self.rate * 0.002) as usize;
        for (i, f) in io.chunks_exact_mut(2).enumerate() {
            let its_turn = at.beat.is_some_and(|b| {
                let b = b + i as f64 * at.step + 1e-7;
                b >= 0.0
                    && b.rem_euclid(every) >= every - lasts
                    && chance((b / every).floor() as i64) < p[3].max(1e-6) + if p[3] >= 1.0 { 1.0 } else { 0.0 }
            });
            if !(its_turn || p[5] > 0.5) {
                self.on = None;
            } else if self.on.is_none() {
                let len = ((size / at.step) as usize).clamp(edge * 4, self.buf.len() / 2);
                self.on = Some((0, len));
            }
            let mut wet = None;
            if let Some((n, len)) = &mut self.on {
                let here = *n % *len;
                if *n < *len {
                    // The first time it's the sound itself.
                    self.buf[here * 2] = f[0];
                    self.buf[here * 2 + 1] = f[1];
                } else {
                    let g = (1.0 - p[4]).powi((*n / *len) as i32)
                        * ((here + 1) as f32 / edge as f32).min((*len - here) as f32 / edge as f32).min(1.0);
                    wet = Some([self.buf[here * 2] * g, self.buf[here * 2 + 1] * g]);
                }
                *n += 1;
            }
            self.heard += (if wet.is_some() { p[6] } else { 0.0 } - self.heard) * k;
            let w = wet.unwrap_or([f[0], f[1]]);
            for c in 0..2 {
                f[c] += (w[c] - f[c]) * self.heard;
            }
        }
    }
}

// ---- tape echo

pub struct Tape {
    rate: f32,
    ring: Ring,
    /// How far behind it's reading; it slides to a new time as a tape would.
    lag: f32,
    turn: [f32; 2],
    dark: [f32; 2],
    thin: [f32; 2],
}

impl Tape {
    fn new(rate: f32) -> Tape {
        Tape { rate, ring: Ring::new((rate * 5.0) as usize), lag: 0.0, turn: [0.0; 2], dark: [0.0; 2], thin: [0.0; 2] }
    }
    fn process(&mut self, io: &mut [f32], p: &[f32], at: At) {
        let want = ((pick(NOTES, p[0]) / at.step) as f32).clamp(64.0, self.rate * 4.8);
        if self.lag == 0.0 {
            self.lag = want;
        }
        let glide = slew(120.0, self.rate);
        let dark = slew(1000.0 / (TAU * 14000.0 * (0.11f32).powf(p[3])), self.rate);
        let thin = slew(1000.0 / (TAU * (40.0 + 160.0 * p[3])), self.rate);
        let push = 1.0 + 2.5 * p[3];
        for f in io.chunks_exact_mut(2) {
            self.lag += (want - self.lag) * glide;
            for (t, hz) in self.turn.iter_mut().zip([0.63, 5.1]) {
                *t = (*t + hz / self.rate).fract();
            }
            let sway = p[2] * self.rate * (0.0022 * (self.turn[0] * TAU).sin() + 0.00018 * (self.turn[1] * TAU).sin());
            let wet = self.ring.back(self.lag + sway);
            let mut back = [0.0; 2];
            for c in 0..2 {
                self.dark[c] += (wet[c] - self.dark[c]) * dark;
                self.thin[c] += (self.dark[c] - self.thin[c]) * thin;
                // What it's pushed by it's turned down by, till it's loud.
                back[c] = ((self.dark[c] - self.thin[c]) * push * p[1]).tanh() / push;
            }
            self.ring.push(f[0] + back[0], f[1] + back[1]);
            for (x, dark) in f.iter_mut().zip(self.dark) {
                *x += (dark - *x) * p[4];
            }
        }
    }
}

// ---- side by side

pub const PARTS: usize = 4;

/// A sound made into parts, for each to be treated its own way, and put back together.
pub struct Split {
    rate: f32,
    /// Each part's sound, while the chain works on it.
    pub sides: [Vec<f32>; PARTS],
    lines: [Vec<f32>; PARTS],
    line_at: usize,
    /// How late each part's effects make it, and how long it's held to be as late as the latest.
    held: [usize; PARTS],
    low: [Biquad; 4],
    high: [Biquad; 4],
    /// So the lows come through the second split as the others do.
    even: [Biquad; 4],
    last: [f32; 2],
    levels: [f32; PARTS],
}

/// The most it'll hold a part back, in frames.
const HOLD: usize = 8192;

impl Split {
    fn new(rate: f32) -> Split {
        Split {
            rate,
            sides: std::array::from_fn(|_| vec![0.0; crate::instrument::MAX_BLOCK * 2]),
            lines: std::array::from_fn(|_| vec![0.0; HOLD * 2]),
            line_at: 0,
            held: [0; PARTS],
            low: [Biquad::default(); 4],
            high: [Biquad::default(); 4],
            even: [Biquad::default(); 4],
            last: [0.0; 2],
            levels: [f32::NAN; PARTS],
        }
    }
    /// Told how late each part's effects make it; returns how late the whole is.
    pub fn late(&mut self, by: [usize; PARTS]) -> usize {
        let most = by.into_iter().max().unwrap_or(0);
        let held = by.map(|b| (most - b).min(HOLD - 1));
        if held != self.held {
            self.held = held;
            self.lines.iter_mut().for_each(|l| l.fill(0.0));
        }
        most
    }
    pub fn part(&mut self, io: &[f32], p: &[f32]) {
        let (_, n, by_pitch) = split_of(p);
        if !by_pitch {
            for s in &mut self.sides[..n] {
                s[..io.len()].copy_from_slice(io);
            }
            return;
        }
        if self.last != [p[5], p[6]] {
            self.last = [p[5], p[6]];
            for (i, hz) in [(0, p[5]), (1, p[6])] {
                let (a, b) = if i == 0 { (&mut self.low, None) } else { (&mut self.high, Some(&mut self.even)) };
                for f in a.iter_mut().take(2).chain(b.into_iter().flat_map(|e| e.iter_mut())) {
                    f.set(4, hz, std::f32::consts::FRAC_1_SQRT_2, 0.0, self.rate);
                }
                for f in &mut a[2..] {
                    f.set(3, hz, std::f32::consts::FRAC_1_SQRT_2, 0.0, self.rate);
                }
            }
            for f in &mut self.even[2..] {
                f.set(3, p[6], std::f32::consts::FRAC_1_SQRT_2, 0.0, self.rate);
            }
        }
        let twice = |f: &mut [Biquad], c: usize, x: f32| {
            let y = f[0].run(c, x);
            f[1].run(c, y)
        };
        for (i, x) in io.iter().enumerate() {
            let c = i & 1;
            let mut lows = twice(&mut self.low[..2], c, *x);
            let rest = twice(&mut self.low[2..], c, *x);
            if n == 3 {
                lows = twice(&mut self.even[..2], c, lows) + twice(&mut self.even[2..], c, lows);
                self.sides[1][i] = twice(&mut self.high[..2], c, rest);
                self.sides[2][i] = twice(&mut self.high[2..], c, rest);
            } else {
                self.sides[1][i] = rest;
            }
            self.sides[0][i] = lows;
        }
    }
    /// The parts put back together.
    pub fn join(&mut self, io: &mut [f32], p: &[f32]) {
        let (_, n, by_pitch) = split_of(p);
        io.fill(0.0);
        let frames = io.len() / 2;
        // Untouched, the copies add up to what came in.
        let share = if by_pitch { 1.0 } else { 1.0 / n as f32 };
        for k in 0..PARTS {
            let to = if k < n && p[k + 1] > -59.9 { db(p[k + 1]) * share } else { 0.0 };
            let from = if self.levels[k].is_nan() { to } else { self.levels[k] };
            self.levels[k] = to;
            if k >= n {
                continue;
            }
            let line = &mut self.lines[k];
            let held = self.held[k];
            for (i, f) in io.chunks_exact_mut(2).enumerate() {
                let g = from + (to - from) * (i + 1) as f32 / frames as f32;
                let w = (self.line_at + i) % HOLD;
                let r = (w + HOLD - held) % HOLD;
                for c in 0..2 {
                    line[w * 2 + c] = self.sides[k][i * 2 + c];
                    f[c] += line[r * 2 + c] * g;
                }
            }
        }
        self.line_at = (self.line_at + frames) % HOLD;
    }
}

// ---- a box outside the computer

use rtrb::{Consumer, Producer, RingBuffer};

/// What's on its way out by other outputs than the song's: which pair, and the sound.
static GOING: Mutex<Vec<(usize, Consumer<f32>)>> = Mutex::new(Vec::new());

/// Tests that listen to the other outputs take turns: there's one of each.
#[cfg(test)]
pub static LISTENING: Mutex<()> = Mutex::new(());

/// A way out by a pair of other outputs. (On the window's thread.)
pub fn way_out(pair: usize) -> Producer<f32> {
    let (tx, rx) = RingBuffer::new(16384 * 2);
    let mut going = GOING.lock().unwrap_or_else(|e| e.into_inner());
    // Those nobody sends by any more.
    going.retain(|g| !g.1.is_abandoned());
    going.push((pair, rx));
    tx
}

/// Put what's going out by other outputs into a sound card's frames. (If the list's being
/// changed just now it waits for the next lump: this mustn't.)
pub fn go_out(data: &mut [f32], channels: usize) {
    let Ok(mut all) = GOING.try_lock() else { return };
    for (pair, from) in all.iter_mut() {
        let at = 2 + *pair * 2;
        if at + 1 >= channels {
            while from.pop().is_ok() {}
            continue;
        }
        for f in data.chunks_exact_mut(channels) {
            if from.slots() < 2 {
                break;
            }
            f[at] += from.pop().unwrap_or(0.0);
            f[at + 1] += from.pop().unwrap_or(0.0);
        }
    }
}

type Trips = HashMap<u64, Weak<crate::gear::Trip>>;
static TRIPS: Mutex<Option<Trips>> = Mutex::new(None);

/// The timing of a box's trip, by its device.
pub fn trip(device: u64) -> Option<Arc<crate::gear::Trip>> {
    TRIPS.lock().unwrap().as_ref()?.get(&device)?.upgrade()
}

pub struct Outside {
    rate: f32,
    to: Option<(usize, Producer<f32>)>,
    /// How late what comes back is, in frames: as it was told when it was made ready.
    pub late: usize,
    trip: Arc<crate::gear::Trip>,
    /// A trip being timed: frames since its click went.
    timing: Option<usize>,
    dry: Ring,
}

impl Outside {
    fn new(rate: f32) -> Outside {
        Outside { rate, to: None, late: 0, trip: Arc::default(), timing: None, dry: Ring::new((rate * 0.25) as usize) }
    }
    /// Ready to go out by a pair (on the window's thread).
    pub fn is(&mut self, device: u64, p: &[f32]) {
        let mut all = TRIPS.lock().unwrap();
        let all = all.get_or_insert_with(HashMap::new);
        all.retain(|_, t| t.strong_count() > 0);
        all.insert(device, Arc::downgrade(&self.trip));
        let pair = p.first().map_or(0, |x| x.round() as usize).min(OUTS.len() - 1);
        self.late = (p.get(4).copied().unwrap_or(0.0) / 1000.0 * self.rate) as usize;
        self.to = Some((pair, way_out(pair)));
    }
    /// The pair of inputs, or the one, it comes back by.
    pub fn from(p: &[f32]) -> crate::model::From {
        use crate::model::From;
        match p[1].round().max(0.0) as u16 {
            n @ 0..=3 => From::Pair(n * 2),
            n => From::One(n - 4),
        }
    }
    pub fn process(&mut self, io: &mut [f32], p: &[f32], back: impl Iterator<Item = (f32, f32)>) {
        if self.trip.wanted() {
            self.timing = Some(0);
        }
        let (send, ret) = (db(p[2]), db(p[3]));
        let mut back = back;
        for f in io.chunks_exact_mut(2) {
            let (mut l, mut r) = (f[0] * send, f[1] * send);
            // While it's timed nothing goes but the click.
            if let Some(n) = self.timing {
                let click = if n < 48 { 0.7 } else { 0.0 };
                (l, r) = (click, click);
            }
            if let Some((_, to)) = &mut self.to
                && to.slots() >= 2
            {
                let _ = to.push(l);
                let _ = to.push(r);
            }
            let (l, r) = back.next().unwrap_or((0.0, 0.0));
            if let Some(n) = &mut self.timing {
                if l.abs().max(r.abs()) > 0.05 {
                    self.trip.tell(Some(*n as u32));
                    self.timing = None;
                } else if *n as f32 > self.rate {
                    self.trip.tell(None);
                    self.timing = None;
                } else {
                    *n += 1;
                }
                f.fill(0.0);
                continue;
            }
            // The sound itself waits, to be beside what's come back.
            self.dry.push(f[0], f[1]);
            let dry = if self.late == 0 { [f[0], f[1]] } else { self.dry.back(self.late as f32) };
            for (c, w) in [l * ret, r * ret].into_iter().enumerate() {
                f[c] = dry[c] + (w - dry[c]) * p[5];
            }
        }
    }
}

// ---- the looper

/// What a looper's asked to do.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(u32)]
pub enum Ask {
    Nothing,
    Record,
    Play,
    Stop,
    Clear,
}

/// What it's doing.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
#[repr(u32)]
pub enum Doing {
    #[default]
    Empty,
    /// For the next beat to start on.
    Waiting,
    Recording,
    Playing,
    /// Recording over what's there.
    Adding,
    Stopped,
}

/// The looper's buttons and what it shows: shared by the window and the player.
pub struct Face {
    ask: AtomicU32,
    doing: AtomicU32,
    /// How far through its loop (0..1, f32 bits).
    way: AtomicU32,
    /// Frames in the loop, and beats (f32 bits).
    len: AtomicU32,
    beats: AtomicU32,
    /// The song's beat its start falls on (f64 bits).
    from: AtomicU64,
    /// The loop itself (f32 bits, so the window can read it while it plays).
    sound: Vec<AtomicU32>,
}

/// The longest loop there's room for, in seconds.
pub const LONGEST: f32 = 40.0;

static FACES: Mutex<Option<HashMap<u64, Vec<Weak<Face>>>>> = Mutex::new(None);

/// The looper running for a device, if one is.
pub fn looper(device: u64) -> Option<Arc<Face>> {
    FACES.lock().unwrap().as_ref()?.get(&device)?.iter().rev().find_map(|f| f.upgrade())
}

impl Face {
    fn new(rate: f32) -> Face {
        Face {
            ask: AtomicU32::new(0),
            doing: AtomicU32::new(0),
            way: AtomicU32::new(0),
            len: AtomicU32::new(0),
            beats: AtomicU32::new(0),
            from: AtomicU64::new(0),
            sound: (0..(rate * LONGEST) as usize * 2).map(|_| AtomicU32::new(0)).collect(),
        }
    }
    pub fn ask(&self, a: Ask) {
        self.ask.store(a as u32, Relaxed);
    }
    pub fn doing(&self) -> Doing {
        use Doing::*;
        [Empty, Waiting, Recording, Playing, Adding, Stopped][self.doing.load(Relaxed).min(5) as usize]
    }
    pub fn way(&self) -> f32 {
        f32::from_bits(self.way.load(Relaxed))
    }
    /// The loop as it is now, how many beats it is, and the song's beat it starts on.
    pub fn take(&self) -> Option<(Vec<f32>, f32, f64)> {
        let n = self.len.load(Relaxed) as usize * 2;
        (n > 0).then(|| {
            let sound = self.sound[..n].iter().map(|x| f32::from_bits(x.load(Relaxed))).collect();
            (sound, f32::from_bits(self.beats.load(Relaxed)), f64::from_bits(self.from.load(Relaxed)))
        })
    }
}

pub struct Looper {
    pub face: Arc<Face>,
    rate: f32,
    doing: Doing,
    /// Where in the loop it is, and the loop's length in frames.
    here: usize,
    len: usize,
    beats: f64,
    from: f64,
    bpm: f32,
    heard: f32,
    adding: f32,
}

impl Looper {
    fn new(rate: f32) -> Looper {
        Looper {
            face: Arc::new(Face::new(rate)),
            rate,
            doing: Doing::Empty,
            here: 0,
            len: 0,
            beats: 4.0,
            from: 0.0,
            bpm: 120.0,
            heard: 0.0,
            adding: 0.0,
        }
    }
    /// Its buttons are this device's.
    pub fn is(&self, device: u64) {
        let mut all = FACES.lock().unwrap();
        let v = all.get_or_insert_with(HashMap::new).entry(device).or_default();
        v.retain(|f| f.strong_count() > 0);
        v.push(Arc::downgrade(&self.face));
    }
    fn process(&mut self, io: &mut [f32], p: &[f32], at: At) {
        use Doing::*;
        let ask = self.face.ask.swap(0, Relaxed);
        self.doing = match (ask, self.doing) {
            (1, Empty) => Waiting,
            (1, Playing | Stopped) => Adding,
            (1, Adding) => Playing,
            (2, Playing | Adding | Stopped) => Playing,
            (3, Playing | Adding) => Stopped,
            // One it's still making is given up.
            (3 | 4, Waiting | Recording) | (4, _) => Empty,
            (_, d) => d,
        };
        // It keeps its place in the song, wherever the song's started from.
        if let (Some(b), Playing | Adding | Stopped) = (at.beat, self.doing)
            && (at.bpm - self.bpm).abs() < 0.01
        {
            let due = ((b - self.from).rem_euclid(self.beats) / self.beats * self.len as f64) as usize % self.len;
            let off = due.abs_diff(self.here);
            if off.min(self.len - off) > (self.rate * 0.01) as usize {
                self.here = due;
                self.heard = 0.0;
            }
        }
        let k = slew(4.0, self.rate);
        let level = db(p[1]);
        for (i, f) in io.chunks_exact_mut(2).enumerate() {
            if self.doing == Waiting {
                // On the beat if the song's playing, or as soon as there's something to hear.
                let b = at.beat.map(|b| b + i as f64 * at.step);
                let go = match b {
                    Some(b) => b >= 0.0 && (b + at.step).floor() > b.floor() || b.fract() < at.step,
                    None => f[0].abs().max(f[1].abs()) > 0.003,
                };
                if go {
                    self.beats = pick(LOOPS, p[0]);
                    self.len = ((self.beats / at.step).round() as usize).min(self.face.sound.len() / 2);
                    self.beats = self.len as f64 * at.step;
                    self.from = b.unwrap_or(0.0).round();
                    self.bpm = at.bpm;
                    self.here = 0;
                    self.doing = Recording;
                }
            }
            if matches!(self.doing, Empty | Waiting) {
                self.heard = 0.0;
                self.adding = 0.0;
                continue;
            }
            let at = self.here * 2;
            let s = &self.face.sound[at..at + 2];
            if self.doing == Recording {
                s[0].store(f[0].to_bits(), Relaxed);
                s[1].store(f[1].to_bits(), Relaxed);
            } else {
                self.heard += (if self.doing == Stopped { 0.0 } else { 1.0 } - self.heard) * k;
                self.adding += (if self.doing == Adding { 1.0 } else { 0.0 } - self.adding) * k;
                for c in 0..2 {
                    let was = f32::from_bits(s[c].load(Relaxed));
                    if self.adding > 1e-4 {
                        s[c].store((was + f[c] * self.adding).to_bits(), Relaxed);
                    }
                    f[c] += was * self.heard * level;
                }
            }
            self.here += 1;
            if self.here >= self.len {
                self.here = 0;
                if self.doing == Recording {
                    self.doing = Playing;
                    self.heard = 1.0;
                }
            }
        }
        let f = &self.face;
        f.doing.store(self.doing as u32, Relaxed);
        let whole = !matches!(self.doing, Empty | Waiting | Recording);
        f.len.store(if whole { self.len as u32 } else { 0 }, Relaxed);
        f.beats.store((self.beats as f32).to_bits(), Relaxed);
        f.from.store(self.from.to_bits(), Relaxed);
        let way = if self.len > 0 && self.doing != Empty { self.here as f32 / self.len as f32 } else { 0.0 };
        f.way.store(way.to_bits(), Relaxed);
    }
}

// ---- pitch correction

/// How many frames there are to one it listens for the pitch in.
const FEWER: usize = 4;
const HEARD: usize = 512;

pub struct InTune {
    rate: f32,
    behind: usize,
    ring: Ring,
    /// How far behind it's reading, and what it's fading out of (how far behind, frames left).
    lag: f32,
    old: Option<(f32, usize, usize)>,
    period: f32,
    /// A rougher copy to hear the pitch in.
    low: Vec<f32>,
    low_at: usize,
    sum: f32,
    n: usize,
    diff: Vec<f32>,
    line: Vec<f32>,
    /// The note it's holding to, and semitones it's moved now.
    held: Option<f32>,
    moved: f32,
    ratio: f32,
}

impl InTune {
    fn new(rate: f32) -> InTune {
        let behind = (rate * 0.022) as usize;
        InTune {
            rate,
            behind,
            ring: Ring::new(behind * 4),
            lag: behind as f32,
            old: None,
            period: rate / 200.0,
            low: vec![0.0; HEARD],
            low_at: 0,
            sum: 0.0,
            n: 0,
            diff: vec![0.0; HEARD],
            line: vec![0.0; HEARD],
            held: None,
            moved: 0.0,
            ratio: 1.0,
        }
    }
    /// The pitch it hears now, in Hz.
    fn hear(&mut self) -> Option<f32> {
        let rate = self.rate / FEWER as f32;
        for (i, x) in self.line.iter_mut().enumerate() {
            *x = self.low[(self.low_at + i) % HEARD];
        }
        let x = &self.line;
        let (least, most) = ((rate / 1000.0) as usize, ((rate / 72.0) as usize).min(HEARD / 2 - 2));
        let win = HEARD - most - 2;
        if x.iter().map(|v| v * v).sum::<f32>() < 1e-5 * HEARD as f32 {
            return None;
        }
        let mut sum = 0.0;
        self.diff[0] = 1.0;
        for lag in 1..=most + 1 {
            // Over the newest of it, and what's before that.
            let end = HEARD - win;
            let d: f32 = x[end..].iter().zip(&x[end - lag..]).map(|(a, b)| (a - b) * (a - b)).sum();
            sum += d;
            self.diff[lag] = d * lag as f32 / sum.max(1e-12);
        }
        let d = &self.diff;
        let mut at = (least..=most).find(|&l| d[l] < 0.15)?;
        while at < most && d[at + 1] < d[at] {
            at += 1;
        }
        let (a, b, c) = (d[at - 1], d[at], d[at + 1]);
        let bend = a - 2.0 * b + c;
        let t = if bend.abs() > 1e-9 { (0.5 * (a - c) / bend).clamp(-0.5, 0.5) } else { 0.0 };
        Some(rate / (at as f32 + t))
    }
    fn follow(&mut self, p: &[f32]) {
        let hop = 256.0 / self.rate * 1000.0;
        let goal = match self.hear() {
            Some(hz) => {
                self.period = self.rate / hz;
                let note = 69.0 + 12.0 * (hz / 440.0).log2();
                let scale = SCALES[(p[1].round() as usize).min(SCALES.len() - 1)].1;
                let key = p[0].round() as i32;
                let allowed = |n: f32| scale >> (n as i32 - key).rem_euclid(12) & 1 == 1;
                let near = (-6..=6)
                    .map(|k| note.round() + k as f32)
                    .filter(|n| allowed(*n))
                    .min_by(|a, b| (a - note).abs().total_cmp(&(b - note).abs()))
                    .unwrap_or(note);
                // It lets go of a note only once it's clearly on another.
                let to = match self.held {
                    Some(h) if allowed(h) && (h - note).abs() < (near - note).abs() + 0.25 => h,
                    _ => near,
                };
                self.held = Some(to);
                (to - note) * p[2]
            }
            None => {
                self.held = None;
                0.0
            }
        };
        let k = if p[3] < 1.0 { 1.0 } else { 1.0 - (-hop / p[3]).exp() };
        self.moved += (goal - self.moved) * k;
        self.ratio = 2f32.powf((self.moved + p[4]) / 12.0);
    }
    fn process(&mut self, io: &mut [f32], p: &[f32]) {
        let middle = self.behind as f32;
        for f in io.chunks_exact_mut(2) {
            self.ring.push(f[0], f[1]);
            self.sum += 0.5 * (f[0] + f[1]);
            self.n += 1;
            if self.n.is_multiple_of(FEWER) {
                self.low[self.low_at] = self.sum / FEWER as f32;
                self.low_at = (self.low_at + 1) % HEARD;
                self.sum = 0.0;
            }
            if self.n >= 256 {
                self.n = 0;
                self.follow(p);
            }
            self.lag += 1.0 - self.ratio;
            if let Some((l, left, _)) = &mut self.old {
                *l += 1.0 - self.ratio;
                *left -= 1;
                if *left == 0 {
                    self.old = None;
                }
            } else if (self.lag - middle).abs() > self.period * 0.5 + 1.0 {
                // A whole wave back (or on), where it's the same again.
                let fade = (self.period as usize).clamp(16, (self.rate * 0.005) as usize);
                self.old = Some((self.lag, fade, fade));
                self.lag += if self.lag < middle { self.period } else { -self.period };
            }
            let mut wet = self.ring.back(self.lag);
            if let Some((l, left, of)) = self.old {
                let was = self.ring.back(l);
                let g = left as f32 / of as f32;
                for c in 0..2 {
                    wet[c] += (was[c] - wet[c]) * g;
                }
            }
            let dry = self.ring.back(middle);
            for c in 0..2 {
                f[c] = dry[c] + (wet[c] - dry[c]) * p[5];
            }
        }
    }
}

// ---- vocoder

const BANDS: usize = 22;

/// A band of a sound: a filter that lets through what's round one pitch, twice over.
#[derive(Clone, Copy, Default)]
struct Band {
    g: f32,
    k: f32,
    s: [f32; 4],
}

impl Band {
    fn set(&mut self, hz: f32, q: f32, rate: f32) {
        self.g = (PI * (hz / rate).min(0.45)).tan();
        self.k = 1.0 / q;
    }
    fn run(&mut self, x: f32) -> f32 {
        let mut x = x;
        for s in self.s.chunks_exact_mut(2) {
            let v = (x - s[0] * (self.k + self.g) - s[1]) / (1.0 + self.g * (self.k + self.g));
            let b = self.g * v + s[0];
            s[0] = self.g * v + b;
            let l = self.g * b + s[1];
            s[1] = self.g * b + l;
            x = b * self.k;
        }
        x
    }
}

pub struct Vocoder {
    rate: f32,
    voice: [Band; BANDS],
    synth: [Band; BANDS],
    /// How loud each band is: the voice's, and the other's.
    loud: [[f32; 2]; BANDS],
    turns: [f32; 4],
    seed: u32,
    q: f32,
}

impl Vocoder {
    fn new(rate: f32) -> Vocoder {
        Vocoder {
            rate,
            voice: [Band::default(); BANDS],
            synth: [Band::default(); BANDS],
            loud: [[0.0; 2]; BANDS],
            turns: [0.0, 0.31, 0.57, 0.83],
            seed: 1,
            q: 0.0,
        }
    }
    fn process(&mut self, io: &mut [f32], p: &[f32], key: Option<&[f32]>) {
        let q = 3.0 + 7.0 * p[2];
        if q != self.q {
            self.q = q;
            for b in 0..BANDS {
                let hz = 90.0 * (100f32).powf(b as f32 / (BANDS - 1) as f32);
                self.voice[b].set(hz, q, self.rate);
                self.synth[b].set(hz, q, self.rate);
            }
        }
        let chord = CHORDS[(p[1].round() as usize).min(CHORDS.len() - 1)].1;
        let mut by = [0.0; 4];
        for (b, n) in by.iter_mut().zip(chord) {
            *b = 440.0 * 2f32.powf((p[0].round() + 24.0 + n - 69.0) / 12.0) / self.rate;
        }
        let (up, down, even) = (slew(2.0, self.rate), slew(p[4], self.rate), slew(20.0, self.rate));
        for (i, f) in io.chunks_exact_mut(2).enumerate() {
            let voice = 0.5 * (f[0] + f[1]);
            self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let hiss = self.seed as i32 as f32 / i32::MAX as f32;
            let mut synth = match key {
                Some(k) => 0.5 * (k.get(i * 2).unwrap_or(&0.0) + k.get(i * 2 + 1).unwrap_or(&0.0)),
                None => {
                    let mut s = 0.0;
                    for (t, by) in self.turns.iter_mut().zip(by).take(chord.len()) {
                        *t += by;
                        if *t >= 1.0 {
                            *t -= 1.0;
                        }
                        // A saw, with its corner rounded.
                        let mut v = 2.0 * *t - 1.0;
                        if *t < by {
                            let x = *t / by;
                            v -= x + x - x * x - 1.0;
                        } else if *t > 1.0 - by {
                            let x = (*t - 1.0) / by;
                            v -= x * x + x + x + 1.0;
                        }
                        s += v;
                    }
                    0.2 * s
                }
            };
            // Breath for the s and t of it, but only with something to sing (or it hisses alone).
            synth += hiss * p[3] * if key.is_some() { 0.02 } else { 0.05 };
            let mut out = 0.0;
            for b in 0..BANDS {
                let (v, s) = (self.voice[b].run(voice), self.synth[b].run(synth));
                let [lv, ls] = &mut self.loud[b];
                let a = v.abs();
                *lv += (a - *lv) * if a > *lv { up } else { down };
                *ls += (s.abs() - *ls) * even;
                // The synth's evened out, so every part of a word has something to be said with.
                out += s * *lv / ls.max(0.0015);
            }
            for x in f.iter_mut() {
                *x += (out * 0.8 - *x) * p[5];
            }
        }
    }
}

// ---- amp and speaker

const TAPS: usize = 48;

pub struct Amp {
    rate: f32,
    /// A low-pass for going up to four times the rate and back.
    fir: [f32; TAPS],
    up: [f32; TAPS / 4],
    down: [f32; TAPS],
    down_at: usize,
    tight: Biquad,
    tone: [Biquad; 3],
    speaker: [Biquad; 6],
    kept: [f32; 2],
    even: f32,
    last: [f32; 7],
}

impl Amp {
    fn new(rate: f32) -> Amp {
        let mut fir: [f32; TAPS] = std::array::from_fn(|i| {
            let x = i as f32 - (TAPS - 1) as f32 / 2.0;
            let sinc = (PI * x * 0.22).sin() / (PI * x);
            let w = 0.42 - 0.5 * (TAU * i as f32 / (TAPS - 1) as f32).cos()
                + 0.08 * (2.0 * TAU * i as f32 / (TAPS - 1) as f32).cos();
            sinc * w
        });
        let sum: f32 = fir.iter().sum();
        fir.iter_mut().for_each(|x| *x /= sum);
        Amp {
            rate,
            fir,
            up: [0.0; TAPS / 4],
            down: [0.0; TAPS],
            down_at: 0,
            tight: Biquad::default(),
            tone: [Biquad::default(); 3],
            speaker: [Biquad::default(); 6],
            kept: [0.0; 2],
            even: 0.0,
            last: [f32::NAN; 7],
        }
    }
    fn set(&mut self, p: &[f32]) {
        if self.last[..] == p[..7] {
            return;
        }
        self.last.copy_from_slice(&p[..7]);
        let r = self.rate;
        // The harder it's pushed the less bass goes in, or it's mud.
        self.tight.set(3, [40.0, 90.0, 140.0][p[0].round().clamp(0.0, 2.0) as usize], 0.7, 0.0, r);
        self.tone[0].set(1, 130.0, 0.7, p[2], r);
        self.tone[1].set(0, 650.0, 0.7, p[3], r);
        self.tone[2].set(2, 2600.0, 0.7, p[4], r);
        // Kind, pitch, how narrow, how much: what a speaker in a box does to a sound.
        let of: [(u8, f32, f32, f32); 6] = match p[5].round() as u8 {
            1 => [
                (3, 130.0, 0.9, 0.0),
                (0, 420.0, 1.0, 3.0),
                (0, 1900.0, 1.2, 4.0),
                (0, 900.0, 1.5, -2.0),
                (4, 4300.0, 0.9, 0.0),
                (4, 5200.0, 0.7, 0.0),
            ],
            3 => [
                (3, 38.0, 0.8, 0.0),
                (0, 85.0, 1.0, 4.0),
                (0, 500.0, 0.8, -4.0),
                (0, 1600.0, 1.0, 2.0),
                (4, 3400.0, 0.8, 0.0),
                (4, 4500.0, 0.7, 0.0),
            ],
            _ => [
                (3, 75.0, 0.9, 0.0),
                (0, 120.0, 1.2, 4.0),
                (0, 420.0, 0.9, -4.0),
                (0, 2700.0, 1.1, 5.0),
                (4, 4900.0, 1.0, 0.0),
                (4, 6200.0, 0.7, 0.0),
            ],
        };
        for (b, (k, hz, q, g)) in self.speaker.iter_mut().zip(of) {
            b.set(k, hz, q, g, r);
        }
    }
    fn process(&mut self, io: &mut [f32], p: &[f32]) {
        self.set(p);
        let kind = p[0].round().clamp(0.0, 2.0) as usize;
        let push = db([-6.0, 6.0, 18.0][kind] + p[1] * [24.0, 30.0, 34.0][kind]);
        // About as loud however hard it's pushed.
        let after = [0.9, 0.55, 0.42][kind] / push.clamp(0.6, 1.0) * db(p[6]);
        let lean = [0.05, 0.18, 0.28][kind];
        for f in io.chunks_exact_mut(2) {
            let x = self.tight.run(0, 0.5 * (f[0] + f[1])) * push;
            self.up.rotate_right(1);
            self.up[0] = x;
            let mut y = 0.0;
            for phase in 0..4 {
                let v: f32 = (0..TAPS / 4).map(|k| self.up[k] * self.fir[k * 4 + phase]).sum::<f32>() * 4.0;
                // Two valves: the first leans to one side, and the second squares it off.
                let a = (v + lean).tanh() - lean.tanh();
                self.kept[0] += (a - self.kept[0]) * 0.0006;
                let b = (a - self.kept[0]) * [1.0, 1.8, 3.0][kind];
                let c = b / (1.0 + b * b).sqrt();
                self.down_at = (self.down_at + 1) % TAPS;
                self.down[self.down_at] = c;
                if phase == 3 {
                    y = (0..TAPS).map(|k| self.down[(self.down_at + TAPS - k) % TAPS] * self.fir[k]).sum();
                }
            }
            for t in &mut self.tone {
                y = t.run(0, y);
            }
            // The last valves give a little when it's loud.
            self.even += (y.abs() - self.even) * 0.002;
            y /= 1.0 + 0.35 * self.even;
            if p[5] > 0.5 {
                for s in &mut self.speaker {
                    y = s.run(0, y);
                }
            }
            f[0] = y * after;
            f[1] = f[0];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const RATE: f32 = 48000.0;

    fn sine(hz: f32, amp: f32, secs: f32) -> Vec<f32> {
        (0..(secs * RATE) as usize)
            .flat_map(|i| {
                let v = amp * (TAU * hz * i as f32 / RATE).sin();
                [v, v]
            })
            .collect()
    }
    fn saw(hz: f32, amp: f32, secs: f32) -> Vec<f32> {
        (0..(secs * RATE) as usize)
            .flat_map(|i| {
                let v = (1..(6000.0 / hz) as usize)
                    .map(|k| (TAU * hz * k as f32 * i as f32 / RATE).sin() / k as f32)
                    .sum::<f32>()
                    * amp
                    * 0.5;
                [v, v]
            })
            .collect()
    }
    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
    }
    fn run(kind: &str, set: &[(&str, f32)], io: &mut [f32], from: Option<f64>) {
        let d = specs().into_iter().find(|d| d.kind == kind).unwrap();
        let mut p = d.defaults();
        for (id, v) in set {
            p[d.params.iter().position(|p| p.id == *id).unwrap()] = *v;
        }
        let mut e = Effect::new(kind, RATE).unwrap();
        run_on(&mut e, &p, io, from);
    }
    fn run_on(e: &mut Effect, p: &[f32], io: &mut [f32], from: Option<f64>) {
        let mut done = 0;
        for b in io.chunks_mut(512) {
            let mut at = At::still(120.0, RATE);
            at.beat = from.map(|f| f + done as f64 * at.step);
            done += b.len() / 2;
            e.process(b, p, None, at);
        }
    }
    fn pitch(x: &[f32]) -> f32 {
        let mono: Vec<f32> = x.chunks_exact(2).map(|f| f[0]).collect();
        crate::ui::yin(&mono[..4096.min(mono.len())], RATE).unwrap_or(0.0)
    }

    #[test]
    fn pans_with_the_song() {
        // A turn every 4 beats: left goes first quiet a beat in, then right.
        let mut io = sine(440.0, 0.5, 2.0);
        run("autopan", &[("amount", 1.0)], &mut io, Some(0.0));
        let side = |beat: f32, c: usize| {
            let i = (beat * RATE / 2.0) as usize;
            rms(&io[i * 2..(i + 2000) * 2].chunks(2).map(|f| f[c]).collect::<Vec<_>>())
        };
        assert!(side(0.95, 0) < 0.02 && side(0.95, 1) > 0.3, "{} {}", side(0.95, 0), side(0.95, 1));
        assert!(side(2.95, 1) < 0.02 && side(2.95, 0) > 0.3);
        let mut io = sine(440.0, 0.5, 2.0);
        run("autopan", &[("amount", 1.0), ("does", 1.0)], &mut io, Some(0.0));
        let i = (2.95 * RATE / 2.0) as usize;
        assert!(rms(&io[i * 2..(i + 2000) * 2]) < 0.02, "both sides go quiet together");
    }

    #[test]
    fn repeats_a_piece_of_the_beat() {
        // Different sound all the time: the last beat of four is its first sixteenth over again.
        let mut io: Vec<f32> = (0..RATE as usize * 2).flat_map(|i| [i as f32 * 1e-6; 2]).collect();
        let was = io.clone();
        run("repeat", &[], &mut io, Some(0.0));
        let beat = RATE as usize / 2;
        assert_eq!(io[..beat * 3 * 2 - 200], was[..beat * 3 * 2 - 200]);
        let piece = beat / 4;
        for k in 1..4 {
            let at = beat * 3 + piece * k + piece / 2;
            let first = was[(beat * 3 + piece / 2) * 2];
            assert!((io[at * 2] - first).abs() < 3e-5, "{k}: {} {}", io[at * 2], first);
        }
        // By chance some don't, and the same ones each time.
        let some: Vec<bool> = (0..64).map(|n| chance(n) < 0.5).collect();
        assert!((20..44).contains(&some.iter().filter(|x| **x).count()));
    }

    #[test]
    fn tape_echoes_in_time_and_dies_away() {
        let mut io = vec![0.0; RATE as usize * 4 * 2];
        for (i, x) in sine(500.0, 0.5, 0.05).iter().enumerate() {
            io[i] = *x;
        }
        run("tape", &[("time", 6.0), ("wobble", 0.0)], &mut io, None);
        let at = |beat: f32| {
            let i = (beat * RATE / 2.0) as usize;
            rms(&io[i * 2..(i + 2400) * 2])
        };
        let (one, two, three) = (at(1.0), at(2.0), at(3.0));
        assert!(one > 0.05 && two < one * 0.7 && three < two && three > 1e-4, "{one} {two} {three}");
        assert!(at(1.5) < one * 0.05, "nothing between them: {}", at(1.5));
        // As much as it'll go never runs away.
        let mut io = sine(200.0, 0.9, 8.0);
        run("tape", &[("repeats", 1.1), ("time", 0.0), ("mix", 1.0)], &mut io, None);
        assert!(io.iter().all(|x| x.abs() < 3.0));
    }

    #[test]
    fn loops_what_it_heard() {
        let d = specs().into_iter().find(|d| d.kind == "looper").unwrap();
        let mut p = d.defaults();
        p[0] = 0.0; // 4 beats
        let mut e = Effect::new("looper", RATE).unwrap();
        let Effect::Looper(l) = &e else { unreachable!() };
        l.is(77);
        let face = looper(77).unwrap();
        let two = RATE as usize * 2; // four beats
        face.ask(Ask::Record);
        // It waits for the beat.
        let mut io = sine(300.0, 0.5, 0.2);
        run_on(&mut e, &p, &mut io, Some(0.5 + 1e-3));
        assert_eq!(face.doing(), Doing::Waiting);
        let mut io = sine(300.0, 0.5, 2.1);
        run_on(&mut e, &p, &mut io, Some(1.0));
        assert_eq!(face.doing(), Doing::Playing);
        let mut io = vec![0.0; two * 2];
        run_on(&mut e, &p, &mut io, Some(5.2));
        assert!((rms(&io) - 0.3535).abs() < 0.01, "{}", rms(&io));
        let (sound, beats, from) = face.take().unwrap();
        assert_eq!((sound.len(), beats, from), (two * 2, 4.0, 1.0));
        // Another on top, then quiet, then none.
        face.ask(Ask::Record);
        let mut io = sine(450.0, 0.5, 2.0);
        run_on(&mut e, &p, &mut io, Some(9.2));
        assert_eq!(face.doing(), Doing::Adding);
        face.ask(Ask::Play);
        let mut io = vec![0.0; two * 2];
        run_on(&mut e, &p, &mut io, Some(13.2));
        assert!((rms(&io) - 0.5).abs() < 0.02, "{}", rms(&io));
        face.ask(Ask::Stop);
        let mut io = vec![0.0; 9600];
        run_on(&mut e, &p, &mut io, Some(17.2));
        assert!(rms(&io[8000..]) < 1e-3);
        face.ask(Ask::Clear);
        run_on(&mut e, &p, &mut io, None);
        assert_eq!((face.doing(), face.take().is_none()), (Doing::Empty, true));
        drop(e);
        drop(face);
        assert!(looper(77).is_none());
    }

    #[test]
    fn a_box_outside_is_lined_up() {
        let _turn = LISTENING.lock().unwrap_or_else(|e| e.into_inner());
        // A pedal that's half as loud, and three hundred frames away, on outputs 5 and 6.
        let mut p = specs().into_iter().find(|d| d.kind == "outside").unwrap().defaults();
        p[0] = 1.0;
        let mut card = vec![0f32; 300 * 8];
        let mut run = |o: &mut Outside, io: &mut [f32], p: &[f32]| {
            for b in io.chunks_mut(512) {
                let back: Vec<(f32, f32)> =
                    card[..b.len() / 2 * 8].chunks(8).map(|f| (f[4] * 0.5, f[5] * 0.5)).collect();
                card.drain(..b.len() / 2 * 8);
                o.process(b, p, back.into_iter());
                let mut out = vec![0f32; b.len() / 2 * 8];
                go_out(&mut out, 8);
                card.extend(out);
            }
        };
        let mut o = Outside::new(RATE);
        o.is(991, &p);
        let t = trip(991).unwrap();
        t.ask();
        run(&mut o, &mut vec![0.0; 9600], &p);
        assert_eq!(t.take(), Some(Some(300)));
        // Told so, what comes back is beside the sound itself.
        p[4] = 300.0 / 48.0;
        p[5] = 0.5;
        o.is(991, &p);
        assert_eq!(o.late, 300);
        let mut io = vec![0.0; 9600];
        run(&mut o, &mut vec![0.0; 4800], &p);
        io[2000] = 1.0;
        run(&mut o, &mut io, &p);
        let heard: Vec<(usize, f32)> =
            io.iter().step_by(2).enumerate().filter(|x| x.1.abs() > 0.01).map(|x| (x.0, *x.1)).collect();
        assert_eq!(heard.len(), 1, "{heard:?}");
        assert!(heard[0].0 == 1300 && (heard[0].1 - 0.75).abs() < 0.01, "{heard:?}");
        // A sound card with only two outputs: nothing goes anywhere, or is written where it isn't.
        let mut two = vec![0.0; 64];
        go_out(&mut two, 2);
        assert!(two.iter().all(|x| *x == 0.0));
        drop((o, t));
        assert!(trip(991).is_none());
    }

    #[test]
    fn puts_a_voice_in_tune() {
        // 40 cents flat of A.
        let hz = 220.0 * 2f32.powf(-0.4 / 12.0);
        let mut io = saw(hz, 0.4, 1.0);
        run("intune", &[("speed", 0.0)], &mut io, None);
        let cents = 1200.0 * (pitch(&io[48000..]) / 220.0).log2();
        assert!(cents.abs() < 8.0, "{cents}");
        assert!((rms(&io[48000..]) / rms(&saw(hz, 0.4, 1.0)) - 1.0).abs() < 0.1);
        // In C major a C# goes to C or D; and up a fifth.
        let mut io = saw(277.18 * 1.01, 0.4, 1.0);
        run("intune", &[("speed", 0.0), ("scale", 1.0)], &mut io, None);
        let cents = 1200.0 * (pitch(&io[48000..]) / 293.66).log2();
        assert!(cents.abs() < 10.0, "{cents}");
        let mut io = saw(220.0, 0.4, 1.0);
        run("intune", &[("shift", 7.0)], &mut io, None);
        let cents = 1200.0 * (pitch(&io[48000..]) / 329.63).log2();
        assert!(cents.abs() < 10.0, "{cents}");
        // Nothing to correct: the sound itself, a little later.
        let mut io = vec![0.0; 9600];
        io[0] = 1.0;
        run("intune", &[], &mut io, None);
        let at = io.chunks(2).position(|f| f[0] > 0.9).unwrap();
        assert!(at.abs_diff(Effect::new("intune", RATE).unwrap().latency()) <= 1, "{at}");
    }

    #[test]
    fn a_vocoder_says_it_with_another_sound() {
        // A voice's loudness and brightness come through; its pitch doesn't.
        let mut io = saw(150.0, 0.5, 1.0);
        let was = rms(&io[48000..]);
        run("vocoder", &[("chord", 0.0), ("breath", 0.0)], &mut io, None);
        let now = rms(&io[48000..]);
        assert!(now > was * 0.3 && now < was * 3.0, "{was} {now}");
        assert!((pitch(&io[48000..]) - 110.0).abs() < 2.0, "{}", pitch(&io[48000..]));
        let mut quiet = vec![0.0; 48000];
        run("vocoder", &[], &mut quiet, None);
        assert!(rms(&quiet) < 1e-6, "silent when nobody speaks");
    }

    #[test]
    fn an_amp_grows_and_its_speaker_is_dull() {
        let harmonics = |set: &[(&str, f32)]| {
            let mut io = sine(200.0, 0.2, 0.5);
            // At full output, whatever it starts at.
            let set: Vec<_> = set.iter().copied().chain([("output", 0.0)]).collect();
            run("amp", &set, &mut io, None);
            let y: Vec<f32> = io[24000..].chunks(2).map(|f| f[0]).collect();
            let of = |hz: f32| {
                let (mut a, mut b) = (0.0, 0.0);
                for (i, v) in y.iter().enumerate() {
                    let (s, c) = (TAU * hz * i as f32 / RATE).sin_cos();
                    a += v * s;
                    b += v * c;
                }
                (a * a + b * b).sqrt() * 2.0 / y.len() as f32
            };
            (of(200.0), of(600.0), of(200.0 * 45.0), rms(&y))
        };
        let clean = harmonics(&[("amp", 0.0), ("drive", 0.0), ("speaker", 0.0)]);
        let lead = harmonics(&[("amp", 2.0), ("drive", 1.0), ("speaker", 0.0)]);
        let box_ = harmonics(&[("amp", 2.0), ("drive", 1.0)]);
        assert!(clean.1 < clean.0 * 0.05 && lead.1 > lead.0 * 0.2, "{clean:?} {lead:?}");
        assert!(box_.2 < lead.2 * 0.2, "{box_:?} {lead:?}");
        for (what, x) in [("clean", clean.3), ("lead", lead.3), ("box", box_.3)] {
            assert!((0.05..0.6).contains(&x), "{what} {x}");
        }
    }

    #[test]
    #[ignore]
    fn how_long_they_take() {
        for d in specs() {
            let mut io = saw(200.0, 0.4, 4.0);
            let t = std::time::Instant::now();
            run(d.kind, &[], &mut io, Some(0.0));
            println!("{:<9} {:.2}% of the time", d.kind, t.elapsed().as_secs_f32() / 4.0 * 100.0);
        }
    }
}
