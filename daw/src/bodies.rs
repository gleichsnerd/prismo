// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Things that ring: strings plucked and hammered, bars, bells, bowls, and the tines of an
//! electric piano. A string is a wave going up and down a line; the rest are a handful of pure
//! tones, each dying away in its own time, as the thing itself would ring.

use std::f32::consts::{PI, TAU};
use std::sync::OnceLock;

use crate::devices::Biquad;
use crate::params::{MAIN, ParamSpec};

/// What rings.
pub const THINGS: &[&str] =
    &["Plucked string", "Hammered string", "Wooden bar", "Metal bar", "Bell", "Bowl", "Electric piano"];

/// The sounds: a group, a name, and what each changes.
pub const SOUNDS: &[(&str, &str, &str)] = &[
    ("Keys", "Suitcase piano", "thing=6 ring=5 where=.3 hard=.35 bright=.45 growl=.35 width=.5"),
    ("Keys", "Barking piano", "thing=6 ring=4 where=.2 hard=.7 bright=.7 growl=.85 width=.4"),
    ("Keys", "Upright strings", "thing=1 ring=9 where=.12 hard=.4 bright=.55 stiff=.35 box=.45 width=.5"),
    ("Keys", "Hammered dulcimer", "thing=1 ring=5 where=.18 hard=.9 bright=.85 stiff=.2 box=.6 width=.8"),
    ("Keys", "Glockenspiel", "thing=3 ring=3.5 where=.3 hard=.9 bright=.9 tune=12 width=.6 volume=-4"),
    ("Keys", "Church bell", "thing=4 ring=12 where=.25 hard=.6 bright=.6 tune=-12 off=8 width=.7 volume=-2"),
    (
        "Bass",
        "Double bass",
        "thing=0 ring=2.2 where=.3 hard=.12 bright=.25 box=.85 tune=-12 off=.12 width=.15 volume=3",
    ),
    ("Bass", "Electric bass", "thing=0 ring=6 where=.2 hard=.45 bright=.5 box=.05 tune=-12 off=.08 width=0 volume=2"),
    ("Pluck", "Steel guitar", "thing=0 ring=7 where=.16 hard=.7 bright=.75 stiff=.08 box=.55 off=.3 width=.45"),
    ("Pluck", "Soft guitar", "thing=0 ring=4 where=.28 hard=.25 bright=.45 box=.75 off=.2 width=.4 volume=2"),
    ("Pluck", "Banjo", "thing=0 ring=.9 where=.08 hard=.95 bright=.85 box=.9 off=.15 width=.3"),
    ("Pluck", "Rosewood bars", "thing=2 ring=1.1 where=.5 hard=.35 bright=.4 box=.4 off=1 width=.6 volume=2"),
    ("Pluck", "Clay pots", "thing=2 ring=.4 where=.23 hard=.6 bright=.5 stiff=.7 box=.8 off=1 width=.5 volume=2"),
    ("Pad", "Singing bowls", "thing=5 ring=18 where=.3 hard=.15 bright=.35 keep=.6 off=5 width=.9 volume=-2"),
    ("Pad", "Bowed strings", "thing=0 ring=9 where=.12 hard=.1 bright=.5 keep=.7 box=.7 off=.5 width=.7 volume=-2"),
    ("Pad", "Bowed metal", "thing=3 ring=14 where=.3 hard=.05 bright=.5 keep=.8 off=4 width=.9"),
    ("Effect", "Giant gong", "thing=4 ring=20 where=.1 hard=.8 bright=.9 stiff=1 tune=-24 off=15 width=1 volume=-2"),
];

pub fn specs() -> &'static [ParamSpec] {
    static P: OnceLock<Vec<ParamSpec>> = OnceLock::new();
    P.get_or_init(|| {
        let p = |id, label, unit, lo, hi, def, group| ParamSpec::new(id, label, unit, lo, hi, def).group(group);
        vec![
            p("thing", "What it is", "", 0.0, 1.0, 0.0, "What rings").choices(THINGS),
            p("ring", "Ring", "s", 0.05, 20.0, 4.0, "What rings").log(),
            p("bright", "Brightness", "%", 0.0, 1.0, 0.6, "What rings"),
            p("stiff", "Stiffness", "%", 0.0, 1.0, 0.0, "What rings"),
            p("box", "Hollow", "%", 0.0, 1.0, 0.3, "What rings"),
            p("where", "Where", "%", 0.02, 0.5, 0.2, "How it's played"),
            p("hard", "Hardness", "%", 0.0, 1.0, 0.5, "How it's played"),
            p("keep", "Bow", "%", 0.0, 1.0, 0.0, "How it's played"),
            p("touch", "Touch", "%", 0.0, 1.0, 0.7, "How it's played"),
            p("off", "Fade out", "s", 0.01, 20.0, 0.25, "How it's played").log(),
            p("growl", "Growl", "%", 0.0, 1.0, 0.0, "How it's heard"),
            p("width", "Width", "%", 0.0, 1.0, 0.4, "How it's heard"),
            p("tune", "Tune", "st", -24.0, 24.0, 0.0, "How it's heard"),
            p("volume", "Loudness", "dB", -24.0, 12.0, 0.0, "How it's heard"),
        ]
    })
}

pub fn main() -> &'static [ParamSpec] {
    static P: OnceLock<Vec<ParamSpec>> = OnceLock::new();
    P.get_or_init(|| specs().iter().cloned().map(|p| p.group(MAIN)).collect())
}

const THING: usize = 0;
const RING: usize = 1;
const BRIGHT: usize = 2;
const STIFF: usize = 3;
const BOX: usize = 4;
const WHERE: usize = 5;
const HARD: usize = 6;
const KEEP: usize = 7;
const TOUCH: usize = 8;
const OFF: usize = 9;
const GROWL: usize = 10;
const WIDTH: usize = 11;
const TUNE: usize = 12;
const VOLUME: usize = 13;

/// The most tones one is made of.
pub const TONES: usize = 12;
const VOICES: usize = 24;

/// How high each of a thing's tones is against its note, and how loud.
fn tones(thing: usize) -> &'static [(f32, f32)] {
    match thing {
        // A marimba's bar: cut so its second tone is two octaves up.
        2 => &[(1.0, 1.0), (3.93, 0.5), (9.24, 0.3), (16.3, 0.18), (24.2, 0.1)],
        // A plain bar's
        3 => &[(1.0, 1.0), (2.756, 0.7), (5.404, 0.55), (8.933, 0.4), (13.34, 0.28), (18.64, 0.18)],
        // A church bell's: the hum, the prime, a minor third ...
        4 => &[
            (0.5, 0.6),
            (1.0, 1.0),
            (1.183, 0.75),
            (1.506, 0.5),
            (2.0, 0.9),
            (2.514, 0.45),
            (2.662, 0.4),
            (3.011, 0.45),
            (4.166, 0.35),
            (5.433, 0.28),
            (6.796, 0.2),
            (8.215, 0.15),
        ],
        // A bowl's come in pairs, a hair apart: they beat.
        5 => &[
            (1.0, 1.0),
            (1.0035, 0.8),
            (2.71, 0.7),
            (2.717, 0.6),
            (5.06, 0.45),
            (5.07, 0.4),
            (7.99, 0.25),
            (8.01, 0.22),
            (11.4, 0.14),
        ],
        // A tine: nearly pure, with a ting well over it.
        _ => &[(1.0, 1.0), (6.27, 0.32), (17.55, 0.12), (34.4, 0.05)],
    }
}

/// One tone of one note: how high (in Hz), how loud, and how many seconds till it's a
/// thousandth of that. What the engine plays and the Studio draws.
pub fn tone(p: &[f32], hz: f32, k: usize) -> Option<(f32, f32, f32)> {
    let thing = p[THING].round() as usize;
    let string = thing < 2;
    let (ratio, loud) = if string {
        let n = (k + 1) as f32;
        (n * (1.0 + 0.0012 * p[STIFF] * p[STIFF] * n * n).sqrt(), 1.0 / n)
    } else {
        let (r, l) = *tones(thing).get(k)?;
        // Stiffer, what's over the note is further over it.
        (if r > 1.0 { r.powf(1.0 + 0.25 * p[STIFF]) } else { r }, l)
    };
    // Struck where a tone doesn't move, it isn't heard.
    let n = if string { ratio } else { 1.0 + k as f32 };
    let at = (PI * n * p[WHERE]).sin().abs().max(0.02);
    // Something soft can't start what's fast.
    let soft = 350.0 * (60f32).powf(p[HARD]);
    let f = hz * ratio;
    let loud = loud * at / (1.0 + (f / soft).powi(2)).sqrt();
    // The high ones go first, and high notes sooner than low.
    let fall = 1.7 - 1.45 * p[BRIGHT];
    let secs = p[RING] * (220.0 / hz.max(20.0)).powf(0.35) * ratio.max(1.0).powf(-fall);
    Some((f, loud, secs.max(0.02)))
}

/// A wave that goes round a string.
struct Line {
    buf: Vec<f32>,
    w: usize,
    low: f32,
    stiff: [f32; 2],
}

struct Voice {
    key: u8,
    down: bool,
    on: bool,
    /// Notes started since: the oldest goes when there isn't room.
    age: u64,
    hz: f32,
    bend: f32,
    /// How loud it is as played, and how much of it's left as it's let go of.
    level: f32,
    left: f32,
    /// The pluck or the knock: a bit of noise, and frames of it still to come.
    strike: usize,
    struck: usize,
    knock: f32,
    line: Line,
    // Each tone goes round a circle: where it is, how it turns, how it's heard to each side.
    re: [f32; TONES],
    im: [f32; TONES],
    turn: [(f32, f32); TONES],
    /// How much a bow gives each: more to one that dies sooner, so they're as loud as when struck.
    fed: [f32; TONES],
    given: [f32; TONES],
    side: [(f32, f32); TONES],
    count: usize,
    quiet: usize,
    bow: f32,
}

pub struct Bodies {
    rate: f32,
    p: Vec<f32>,
    voices: Vec<Voice>,
    age: u64,
    seed: u32,
    tuning: [f32; 128],
    bend: f32,
    /// What it's in: a hollow box, to each side.
    hollow: [[Biquad; 3]; 2],
    volume: f32,
    changed: bool,
}

/// Lowest a string goes, in Hz.
const LOWEST: f32 = 16.0;

impl Bodies {
    pub fn new(rate: f32) -> Bodies {
        let len = (rate / LOWEST) as usize + 8;
        let voice = || Voice {
            key: 0,
            down: false,
            on: false,
            age: 0,
            hz: 220.0,
            bend: 0.0,
            level: 0.0,
            left: 1.0,
            strike: 0,
            struck: 0,
            knock: 0.0,
            line: Line { buf: vec![0.0; len], w: 0, low: 0.0, stiff: [0.0; 2] },
            re: [0.0; TONES],
            im: [0.0; TONES],
            turn: [(0.0, 0.0); TONES],
            fed: [0.0; TONES],
            given: [0.0; TONES],
            side: [(0.0, 0.0); TONES],
            count: 0,
            quiet: 0,
            bow: 0.0,
        };
        let mut hollow = [[Biquad::default(); 3]; 2];
        for (c, side) in hollow.iter_mut().enumerate() {
            for (b, (hz, g)) in side.iter_mut().zip([(105.0, 9.0), (215.0, 6.0), (430.0, 4.0)]) {
                // Each side's a little its own.
                b.set(0, hz * (1.0 + 0.04 * c as f32), 2.2, g, rate);
            }
        }
        Bodies {
            rate,
            p: specs().iter().map(|p| p.def).collect(),
            voices: (0..VOICES).map(|_| voice()).collect(),
            age: 0,
            seed: 7,
            tuning: [0.0; 128],
            bend: 0.0,
            hollow,
            volume: 1.0,
            changed: false,
        }
    }

    pub fn set(&mut self, i: usize, v: f32) {
        if let Some(x) = self.p.get_mut(i)
            && *x != v
        {
            *x = v;
            self.changed = true;
        }
    }
    pub fn tune(&mut self, key: usize, by: f32) {
        self.tuning[key & 127] = by;
    }
    pub fn pitch_bend(&mut self, semitones: f32) {
        self.bend = semitones;
        self.changed = true;
    }
    pub fn note_bend(&mut self, key: u8, semitones: f32) {
        for v in self.voices.iter_mut().filter(|v| v.on && v.key == key) {
            v.bend = semitones;
        }
        self.changed = true;
    }

    fn hz(&self, key: u8, bend: f32) -> f32 {
        let n = key as f32 + self.tuning[key as usize & 127] + self.p[TUNE] + self.bend + bend;
        (440.0 * 2f32.powf((n - 69.0) / 12.0)).clamp(LOWEST * 1.05, self.rate * 0.4)
    }

    pub fn note_on(&mut self, key: u8, velocity: f32) {
        self.age += 1;
        // The same key again: it's the same string, and what it was doing is stopped short.
        let i = (0..self.voices.len())
            .find(|&i| !self.voices[i].on)
            .or_else(|| (0..self.voices.len()).min_by_key(|&i| (self.voices[i].down, self.voices[i].age)))
            .unwrap_or(0);
        for v in self.voices.iter_mut().filter(|v| v.on && v.key == key) {
            v.down = false;
            v.quiet = v.quiet.max(1);
        }
        let hz = self.hz(key, 0.0);
        let touch = self.p[TOUCH];
        let loud = (1.0 - touch) * 0.8 + touch * velocity.clamp(0.0, 1.0).powf(1.4);
        let mut p = [0f32; 14];
        p.copy_from_slice(&self.p);
        // Played harder it's struck harder, too.
        p[HARD] = (p[HARD] + (velocity - 0.75) * 0.5 * touch).clamp(0.0, 1.0);
        let string = p[THING].round() < 2.0;
        let v = &mut self.voices[i];
        (v.key, v.on, v.down, v.age, v.hz, v.bend) = (key, true, true, self.age, hz, 0.0);
        (v.level, v.left, v.quiet, v.bow, v.knock) = (loud, 1.0, 0, 0.0, 0.0);
        v.count = if string { 0 } else { TONES };
        v.line.buf.fill(0.0);
        (v.line.low, v.line.stiff) = (0.0, [0.0; 2]);
        if string {
            // A pick lets go all at once; a hammer stays a moment.
            v.strike = (self.rate / hz) as usize;
            if p[THING].round() == 1.0 {
                v.strike = v.strike.max((self.rate * 0.0015) as usize);
            }
        } else {
            v.strike = (self.rate * (0.0004 + 0.003 * (1.0 - p[HARD]))) as usize;
        }
        v.struck = 0;
        // As loud whichever it is and wherever it's struck, near enough.
        let all: f32 = (0..TONES).filter_map(|k| tone(&p, hz, k)).map(|t| t.1 * t.1).sum::<f32>().sqrt().max(0.02);
        for k in 0..TONES {
            (v.re[k], v.im[k], v.side[k], v.given[k]) = (0.0, 0.0, (0.0, 0.0), 0.0);
            if string {
                continue;
            }
            if let Some((f, l, _)) = tone(&p, hz, k)
                && f < self.rate * 0.45
            {
                v.re[k] = l / all * 0.34;
                v.given[k] = v.re[k];
                let pan = self.p[WIDTH] * if k % 2 == 0 { -0.35 } else { 0.5 } * if k == 0 { 0.3 } else { 1.0 };
                v.side[k] = (((1.0 - pan) * PI / 4.0).sin() * 1.2, ((1.0 + pan) * PI / 4.0).sin() * 1.2);
            }
        }
        Self::shape(v, &self.p, self.rate);
        // What's struck is remembered as it was struck.
        v.line.stiff = [0.0; 2];
    }

    /// How each tone turns and dies, from how the controls are.
    fn shape(v: &mut Voice, p: &[f32], rate: f32) {
        for k in 0..v.count {
            v.turn[k] = match tone(p, v.hz, k) {
                Some((f, _, secs)) if f < rate * 0.45 => {
                    let keep = 0.001f32.powf(1.0 / (secs * rate));
                    v.fed[k] = v.given[k] * (2.0 * (1.0 - keep)).sqrt() * 1.6;
                    let (s, c) = (TAU * f / rate).sin_cos();
                    (c * keep, s * keep)
                }
                _ => (0.0, 0.0),
            };
        }
    }

    pub fn note_off(&mut self, key: u8) {
        for v in self.voices.iter_mut().filter(|v| v.on && v.key == key) {
            v.down = false;
        }
    }
    pub fn all_notes_off(&mut self) {
        self.voices.iter_mut().for_each(|v| v.down = false);
    }

    pub fn render_add(&mut self, out: &mut [f32], frames: usize) {
        if self.changed {
            self.changed = false;
            for i in 0..self.voices.len() {
                if self.voices[i].on {
                    let hz = self.hz(self.voices[i].key, self.voices[i].bend);
                    self.voices[i].hz = hz;
                    Self::shape(&mut self.voices[i], &self.p, self.rate);
                }
            }
        }
        let rate = self.rate;
        let p = &self.p;
        let string = p[THING].round() < 2.0;
        let hammer = p[THING].round() == 1.0;
        let let_go = 0.001f32.powf(1.0 / (p[OFF] * rate));
        let stop = 0.001f32.powf(1.0 / (0.03 * rate));
        let growl = p[GROWL];
        let to = 10f32.powf(p[VOLUME] / 20.0);
        let mut mix = [0f32; crate::instrument::MAX_BLOCK * 2];
        let frames = frames.min(crate::instrument::MAX_BLOCK);
        for v in self.voices.iter_mut().filter(|v| v.on) {
            // A string's losses each time round: all of it by the ring, the highs by the brightness.
            let round = 0.001f32.powf(1.0 / (p[RING] * (220.0 / v.hz).powf(0.35)).max(0.02) / v.hz);
            let dull = (0.62 - 0.6 * p[BRIGHT].powf(0.6)) * (1.0 - (v.hz / 6000.0).min(0.7));
            let w = TAU * v.hz / rate;
            // What the two filters hold it back by, so it's still in tune.
            let low_lag = (dull * w.sin()).atan2(1.0 - dull * w.cos()) / w;
            let a = -0.55 * p[STIFF];
            let pass_lag = |a: f32| {
                let (s, c) = w.sin_cos();
                // Phase of (a + z^-1) / (1 + a z^-1).
                let (nr, ni, dr, di) = (a + c, -s, 1.0 + a * c, -a * s);
                -(ni.atan2(nr) - di.atan2(dr)) / w
            };
            let lag = (rate / v.hz - low_lag - 2.0 * pass_lag(a)).clamp(2.0, v.line.buf.len() as f32 - 6.0);
            let (hard, n) = (p[HARD], v.line.buf.len());
            let soft = 1.0 - (-TAU * (300.0 * (60f32).powf(hard)) / rate).exp();
            let comb = ((lag * p[WHERE]) as usize).max(1);
            let far = ((lag * (0.13 + 0.2 * p[WIDTH])) as usize).max(1);
            let mut loudest = 0f32;
            for f in mix[..frames * 2].chunks_exact_mut(2) {
                self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let hiss = self.seed as i32 as f32 / i32::MAX as f32;
                if !v.down {
                    v.left *= if v.quiet > 0 { stop } else { let_go };
                }
                v.bow += ((if v.down { p[KEEP] } else { 0.0 }) - v.bow) * 0.0004;
                let (l, r);
                if string {
                    let back = |d: f32| {
                        let i = d as usize;
                        let t = d - i as f32;
                        let at = |k: usize| v.line.buf[(v.line.w + 2 * n - i - k + 1) % n];
                        // A cubic: straight lines would dull it.
                        let (a, b, c, d) = (at(0), at(1), at(2), at(3));
                        b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)))
                    };
                    let x = back(lag);
                    v.line.low = x + (v.line.low - x) * dull;
                    let mut y = v.line.low * round;
                    for s in &mut v.line.stiff {
                        let o = a * y + *s;
                        *s = y - a * o;
                        y = o;
                    }
                    let mut put = 0.0;
                    if v.struck < v.strike {
                        let t = v.struck as f32 / v.strike as f32;
                        let shape = if hammer { (PI * t).sin() * (0.6 + 0.4 * hiss) } else { hiss };
                        v.knock += (shape - v.knock) * soft;
                        put = v.knock * 0.55 / soft.sqrt();
                        v.struck += 1;
                    }
                    // The bow drags at it, and lets it slip when it's going fast enough.
                    let drag = v.bow * 0.05 * (hiss * 0.35 + 0.65 * (6.0 * (0.25 - x)).tanh() - 0.55 * x);
                    let w = v.line.w;
                    v.line.buf[w] = (y + (put + drag) * 0.6).clamp(-4.0, 4.0);
                    v.line.w = (w + 1) % n;
                    // Heard as it's plucked: less what comes back from the near end.
                    let now = v.line.buf[w];
                    let d = v.line.buf[(w + n - comb % n) % n];
                    let y = now - 0.8 * d;
                    let e = v.line.buf[(w + n - far % n) % n];
                    (l, r) = (y + 0.35 * p[WIDTH] * e, y - 0.35 * p[WIDTH] * e);
                } else {
                    // Let in over a moment, or a hard start would click.
                    let push = if v.struck < v.strike {
                        v.struck += 1;
                        0.5 - 0.5 * (PI * v.struck as f32 / v.strike as f32).cos()
                    } else {
                        1.0
                    };
                    let (mut a, mut b) = (0.0, 0.0);
                    let drag = v.bow * hiss;
                    for k in 0..v.count {
                        let (c, s) = v.turn[k];
                        let (re, im) = (v.re[k] + drag * v.fed[k], v.im[k]);
                        v.re[k] = re * c - im * s;
                        v.im[k] = re * s + im * c;
                        a += v.im[k] * v.side[k].0;
                        b += v.im[k] * v.side[k].1;
                    }
                    (l, r) = (a * push, b * push);
                }
                let g = v.level * v.left;
                for (o, x) in f.iter_mut().zip([l, r]) {
                    let mut x = x * g;
                    if growl > 0.0 {
                        // A pickup: louder the nearer the tine comes, which is one side only.
                        let d = 5.0 * growl;
                        let bent = (x + 0.35) * d;
                        let rest = 0.35 * d;
                        x += (bent / (1.0 + bent * bent).sqrt() - rest / (1.0 + rest * rest).sqrt() - x) * growl * 0.6;
                    }
                    loudest = loudest.max(x.abs());
                    *o += x;
                }
            }
            // Gone: too quiet to hear, once it's been struck.
            if loudest < 2e-5 && v.struck >= v.strike && (!v.down || v.bow < 1e-4) {
                v.on = false;
            }
        }
        let hollow = p[BOX];
        for (i, f) in mix[..frames * 2].chunks_exact(2).enumerate() {
            self.volume += (to - self.volume) * 0.003;
            for c in 0..2 {
                let mut y = f[c];
                for b in &mut self.hollow[c] {
                    y = b.run(0, y);
                }
                let x = f[c] + (y * 0.75 - f[c]) * hollow;
                out[i * 2 + c] += x * self.volume;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Instrument;
    const RATE: f32 = 48000.0;

    fn play(b: &mut Bodies, secs: f32) -> Vec<f32> {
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
    fn set(b: &mut Bodies, id: &str, v: f32) {
        b.set(specs().iter().position(|p| p.id == id).unwrap(), v);
    }
    /// How far from `hz` its tone nearest there is, in cents.
    fn cents(x: &[f32], hz: f32) -> f32 {
        let mono: Vec<f32> = x.chunks(2).map(|f| f[0] + f[1]).collect();
        let n = mono.len() as f32;
        let at = |f: f32| {
            let (mut a, mut b) = (0.0, 0.0);
            for (i, v) in mono.iter().enumerate() {
                let w = 0.5 - 0.5 * (TAU * i as f32 / n).cos();
                let (s, c) = (TAU * f * i as f32 / RATE).sin_cos();
                a += v * s * w;
                b += v * c * w;
            }
            a * a + b * b
        };
        (-40..=40)
            .map(|c| c as f32 * 1.0)
            .max_by(|a, b| at(hz * 2f32.powf(a / 1200.0)).total_cmp(&at(hz * 2f32.powf(b / 1200.0))))
            .unwrap()
    }

    #[test]
    fn all_are_in_tune_and_die_away() {
        for (thing, name) in THINGS.iter().enumerate() {
            for (key, hz) in [(40u8, 82.41f32), (57, 220.0), (76, 659.26)] {
                let mut b = Bodies::new(RATE);
                set(&mut b, "thing", thing as f32);
                set(&mut b, "stiff", 0.0);
                b.note_on(key, 0.8);
                let x = play(&mut b, 1.2);
                assert!(x.iter().all(|v| v.is_finite() && v.abs() < 1.5), "{name}");
                let c = cents(&x[9600..9600 + 48000], hz);
                assert!(c.abs() <= 5.0, "{name} {key}: {c} cents out");
                let early = rms(&x[2000..12000]);
                assert!((0.01..0.6).contains(&early), "{name} {key}: {early}");
                b.note_off(key);
                let after = play(&mut b, 1.5);
                assert!(rms(&after[96000..]) < early * 0.02, "{name} {key} rings on");
                play(&mut b, 1.0);
                assert!(b.voices.iter().all(|v| !v.on), "{name} is done with");
            }
        }
    }

    #[test]
    fn a_stiff_string_keeps_its_note() {
        let mut b = Bodies::new(RATE);
        set(&mut b, "thing", 1.0);
        set(&mut b, "stiff", 0.6);
        b.note_on(57, 0.8);
        let x = play(&mut b, 1.2);
        assert!(cents(&x[9600..57600], 220.0).abs() <= 8.0);
        // And goes where it's bent to.
        b.pitch_bend(2.0);
        play(&mut b, 0.1);
        let x = play(&mut b, 0.8);
        assert!(cents(&x, 246.94).abs() <= 10.0);
    }

    #[test]
    fn a_bow_keeps_it_going() {
        for thing in [0.0, 3.0, 5.0] {
            let mut b = Bodies::new(RATE);
            set(&mut b, "thing", thing);
            set(&mut b, "ring", 1.0);
            set(&mut b, "keep", 0.8);
            b.note_on(57, 0.8);
            play(&mut b, 3.0);
            let going = rms(&play(&mut b, 1.0));
            assert!((0.01..0.7).contains(&going), "{thing}: {going}");
            b.note_off(57);
            play(&mut b, 1.5);
            assert!(rms(&play(&mut b, 0.5)) < going * 0.05, "{thing} stops");
        }
    }

    #[test]
    fn every_sound_is_about_as_loud() {
        for (_, name, _) in SOUNDS {
            let i = Instrument::own(name).unwrap();
            let mut r = crate::instrument::Running::new(&i, RATE).unwrap();
            let low = crate::sounds::values(&i).iter().any(|v| v.0 == "tune" && v.1 > 0.0) as u8 * 12;
            let mut out = vec![0f32; 48000 * 2];
            for k in [57, 60, 64] {
                r.note_on(k - low, 0.8);
            }
            for x in out.chunks_mut(512) {
                let n = x.len() / 2;
                r.render_add(x, n);
            }
            let (loud, peak) = (rms(&out), out.iter().fold(0f32, |m, v| m.max(v.abs())));
            assert!((0.03..0.35).contains(&loud) && peak < 1.6, "{name}: {loud} {peak}");
        }
    }

    #[test]
    #[ignore]
    fn how_long_it_takes() {
        for (thing, name) in THINGS.iter().enumerate() {
            let mut b = Bodies::new(RATE);
            set(&mut b, "thing", thing as f32);
            (40..56).for_each(|k| b.note_on(k, 0.8));
            let t = std::time::Instant::now();
            play(&mut b, 2.0);
            println!("{name}: {:.1}% for 16 notes", t.elapsed().as_secs_f32() * 50.0);
        }
    }
}
