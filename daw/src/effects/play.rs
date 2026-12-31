// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Effects to play with: auto pan, beat repeat and a tape echo.

use std::f32::consts::TAU;

use super::{At, EVERY, LASTS, NOTES, Ring, SLICES, TURNS, pick, slew};

pub struct Pan {
    /// How far through its turn, when the song's stopped.
    turn: f64,
    l: f32,
    r: f32,
    rate: f32,
}

impl Pan {
    pub(super) fn new(rate: f32) -> Self {
        Self { turn: 0.0, l: 1.0, r: 1.0, rate }
    }

    pub(super) fn process(&mut self, io: &mut [f32], p: &[f32], at: At) {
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

pub struct Repeat {
    rate: f32,
    buf: Vec<f32>,
    /// Repeating now: frames since it began, and its piece's length.
    on: Option<(usize, usize)>,
    /// How much of the repeats is heard, so it comes and goes without a click.
    heard: f32,
}

/// Something between 0 and 1 that's the same each time for the same number.
pub(super) fn chance(n: i64) -> f32 {
    let mut x = (n as u64).wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((x ^ (x >> 31)) >> 40) as f32 / (1u64 << 24) as f32
}

impl Repeat {
    pub(super) fn new(rate: f32) -> Repeat {
        Repeat { rate, buf: vec![0.0; (rate * 4.0) as usize * 2], on: None, heard: 0.0 }
    }
    pub(super) fn process(&mut self, io: &mut [f32], p: &[f32], at: At) {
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
    pub(super) fn new(rate: f32) -> Tape {
        Tape { rate, ring: Ring::new((rate * 5.0) as usize), lag: 0.0, turn: [0.0; 2], dark: [0.0; 2], thin: [0.0; 2] }
    }
    pub(super) fn process(&mut self, io: &mut [f32], p: &[f32], at: At) {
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
