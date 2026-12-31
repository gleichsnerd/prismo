// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! An amp, and the speaker it goes through.

use std::f32::consts::{PI, TAU};

use super::db;
use crate::devices::Biquad;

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
    pub(super) fn new(rate: f32) -> Amp {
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
    pub(super) fn process(&mut self, io: &mut [f32], p: &[f32]) {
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
