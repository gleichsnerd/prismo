// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! For voices: pitch correction and a vocoder.

use std::f32::consts::PI;

use super::{CHORDS, Ring, SCALES, slew};

/// How many frames there are to one it listens for the pitch in.
const FEWER: usize = 4;

const HEARD: usize = 512;

pub struct InTune {
    rate: f32,
    pub(super) behind: usize,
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
    pub(super) fn new(rate: f32) -> InTune {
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
    pub(super) fn process(&mut self, io: &mut [f32], p: &[f32]) {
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
    pub(super) fn new(rate: f32) -> Vocoder {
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
    pub(super) fn process(&mut self, io: &mut [f32], p: &[f32], key: Option<&[f32]>) {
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
