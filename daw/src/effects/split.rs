// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Side by side: copies of a sound, or its lows and highs, each through effects of their own.

use super::db;
use crate::devices::Biquad;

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
    pub(super) fn new(rate: f32) -> Split {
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
