// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! An ear on one sound as it goes by: how loud it is, how much there is of it from low to high, how wide it is,
//! and where it jumps. What it keeps is small, so a long song with many tracks fits.

use std::sync::Arc;

use rustfft::Fft;
use rustfft::num_complex::Complex;

use crate::devices::Loudness;

/// Parts of hearing's range, about ten to an octave.
pub const BANDS: usize = 96;
const LOWEST: f64 = 25.0;
const HIGHEST: f64 = 18000.0;
/// Frames that are looked at together, and how often.
const LOOK: usize = 4096;
pub const HOP: usize = 2048;

/// So much of each band, as power: a sound as loud as can be is about a half in all.
pub type Bands = [f32; BANDS];

/// Where a band begins (one past the last: where that ends), in Hz.
pub fn edge(band: f64) -> f64 {
    LOWEST * (HIGHEST / LOWEST).powf(band / BANDS as f64)
}

/// The band that a pitch is in.
pub fn band_of(hz: f64) -> usize {
    let at = (hz / LOWEST).ln() / (HIGHEST / LOWEST).ln() * BANDS as f64;
    (at.max(0.0) as usize).min(BANDS - 1)
}

pub fn db(power: f32) -> f32 {
    10.0 * power.max(1e-12).log10()
}

/// What's worked out once for all of them.
pub struct Tools {
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    /// Which bins each band has, and how much of each.
    shares: Vec<Vec<(usize, f32)>>,
    rate: f64,
}

impl Tools {
    pub fn new(rate: f64) -> Tools {
        let turn = |i: usize| (2.0 * std::f64::consts::PI * i as f64 / LOOK as f64).cos();
        let window: Vec<f32> = (0..LOOK).map(|i| (0.5 - 0.5 * turn(i)) as f32).collect();
        let bin = rate / LOOK as f64;
        let shares = (0..BANDS)
            .map(|b| {
                // A bin is as wide as the space between two: low down, several bands share one.
                let (from, to) = (edge(b as f64) / bin + 0.5, edge(b as f64 + 1.0) / bin + 0.5);
                let share = |k: usize| ((to.min(k as f64 + 1.0) - from.max(k as f64)) as f32).max(0.0);
                (from as usize..=(to as usize).min(LOOK / 2)).map(|k| (k, share(k))).collect()
            })
            .collect();
        Tools { fft: rustfft::FftPlanner::new().plan_fft_forward(LOOK), window, shares, rate }
    }

    /// How much there is of each band in some stereo sound, both sides together.
    fn look(&self, x: &[f32]) -> Bands {
        // Left and right go through at once, as the two parts of a complex number.
        let mut z: Vec<Complex<f32>> =
            x.chunks_exact(2).zip(&self.window).map(|(f, w)| Complex::new(f[0] * w, f[1] * w)).collect();
        self.fft.process(&mut z);
        let all: f32 = self.window.iter().map(|w| w * w).sum();
        let power = |k: usize| (z[k].norm_sqr() + z[(LOOK - k) % LOOK].norm_sqr()) / (2.0 * LOOK as f32 * all);
        std::array::from_fn(|b| self.shares[b].iter().map(|(k, share)| power(*k) * share).sum())
    }
}

/// How often it's asked how high it got, and how often whether it jumped, in seconds.
pub const STEP: f64 = 0.01;
pub const TICK: f64 = 0.001;
/// And how loud it is.
pub const BEAT: f64 = 0.1;

/// Less power than this is as good as nothing.
const SILENT: f32 = 1e-6;

pub struct Ear {
    /// The first frame of the song it listens to, and those where it begins on each part.
    from: usize,
    parts: Vec<usize>,
    /// The frame it's got to.
    at: usize,
    whole: Loudness,
    each: Vec<Loudness>,
    /// Loudness as it goes, over the last three seconds.
    pub going: Vec<f32>,
    /// The highest it gets in each step, and how many frames of it are over what a file can hold.
    pub tops: Vec<f32>,
    pub over: Vec<u32>,
    /// In each step, the power of both sides, and of what's left if they're put together.
    pub sides: Vec<(f32, f32)>,
    /// How sharply it turns in each tick.
    pub jumps: Vec<f32>,
    last: [[f32; 3]; 2],
    /// How much of each band there is, every HOP frames.
    pub looks: Vec<Bands>,
    held: Vec<f32>,
    /// The least power that counts as playing: what's left of a note that ended in the bar before doesn't.
    pub least: f32,
}

impl Ear {
    /// To listen from one frame on, with parts that begin at these.
    pub fn new(rate: f64, from: usize, parts: &[usize]) -> Ear {
        Ear {
            from,
            parts: parts.to_vec(),
            at: 0,
            whole: Loudness::new(rate as f32),
            each: parts.iter().map(|_| Loudness::new(rate as f32)).collect(),
            going: vec![],
            tops: vec![],
            over: vec![],
            sides: vec![],
            jumps: vec![],
            last: [[0.0; 3]; 2],
            looks: vec![],
            // The first look's middle is where it begins.
            held: vec![0.0; (LOOK / 2).saturating_sub(from) * 2],
            least: SILENT,
        }
    }

    pub fn loudness(&self) -> Option<f32> {
        heard(&self.whole)
    }

    pub fn loudness_in(&self, part: usize) -> Option<f32> {
        self.each.get(part).and_then(heard)
    }

    /// The next of the sound.
    pub fn hear(&mut self, x: &[f32], tools: &Tools) {
        let skip = |to: usize| (to.saturating_sub(self.at) * 2).min(x.len());
        self.held.extend_from_slice(&x[skip(self.from.saturating_sub(LOOK / 2))..]);
        let mut gone = 0;
        while self.held.len() - gone >= LOOK * 2 {
            self.looks.push(tools.look(&self.held[gone..gone + LOOK * 2]));
            gone += HOP * 2;
        }
        self.held.drain(..gone);
        let mine = &x[skip(self.from)..];
        let begun = self.at.max(self.from) - self.from;
        self.measure(mine, begun, tools.rate);
        self.at += x.len() / 2;
    }

    /// The end of it.
    pub fn end(&mut self, tools: &Tools) {
        let more = vec![0.0; LOOK];
        self.held.extend_from_slice(&more);
        if self.held.len() >= LOOK * 2 {
            self.looks.push(tools.look(&self.held[..LOOK * 2]));
        }
        self.held = vec![];
        // 30 dB under how loud it is on the whole, while there's anything of it.
        let (sum, n) =
            self.sides.iter().filter(|s| s.0 > SILENT).fold((0.0f64, 0usize), |(sum, n), s| (sum + s.0 as f64, n + 1));
        self.least = SILENT.max((sum / n.max(1) as f64 / 1000.0) as f32);
    }

    fn measure(&mut self, x: &[f32], begun: usize, rate: f64) {
        let (step, tick, beat) = ((rate * STEP) as usize, (rate * TICK) as usize, (rate * BEAT) as usize);
        let mut i = 0;
        while i < x.len() / 2 {
            let at = begun + i;
            // As far as the next beat, or the next part.
            let part = self.parts.iter().rposition(|p| *p <= self.from + at);
            let next = self.parts.iter().map(|p| p.saturating_sub(self.from)).find(|p| *p > at);
            let to = ((at / beat + 1) * beat).min(next.unwrap_or(usize::MAX));
            let n = (to - at).min(x.len() / 2 - i);
            let some = &x[i * 2..(i + n) * 2];
            self.whole.feed(some);
            if let Some(l) = part.and_then(|p| self.each.get_mut(p)) {
                l.feed(some);
            }
            if (at + n).is_multiple_of(beat) {
                self.going.push(self.whole.short);
            }
            i += n;
        }
        for (i, f) in x.chunks_exact(2).enumerate() {
            let at = begun + i;
            if at / step >= self.tops.len() {
                self.tops.push(0.0);
                self.over.push(0);
                self.sides.push((0.0, 0.0));
            }
            if at / tick >= self.jumps.len() {
                self.jumps.push(0.0);
            }
            let top = f[0].abs().max(f[1].abs());
            let (tops, over) = (self.tops.last_mut().unwrap(), self.over.last_mut().unwrap());
            *tops = tops.max(top);
            *over += (top > 1.001) as u32;
            let sides = self.sides.last_mut().unwrap();
            let one = 0.5 * (f[0] + f[1]);
            sides.0 += 0.5 * (f[0] * f[0] + f[1] * f[1]);
            sides.1 += one * one;
            let jump = self.jumps.last_mut().unwrap();
            for (l, x) in self.last.iter_mut().zip(f) {
                // The third difference: nothing for what's smooth, and a great deal for a step.
                let d = x - 3.0 * l[0] + 3.0 * l[1] - l[2];
                *l = [*x, l[0], l[1]];
                *jump = jump.max(d.abs());
            }
        }
    }
}

/// Nothing, if it's as good as silent.
fn heard(l: &Loudness) -> Option<f32> {
    Some(l.integrated()).filter(|l| *l > -60.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f64 = 48000.0;

    fn tone(hz: f64, amp: f64, frames: usize) -> Vec<f32> {
        (0..frames)
            .flat_map(|i| {
                let v = (amp * (2.0 * std::f64::consts::PI * hz * i as f64 / RATE).sin()) as f32;
                [v, v]
            })
            .collect()
    }

    fn listened(x: &[f32], from: usize, parts: &[usize]) -> Ear {
        let tools = Tools::new(RATE);
        let mut e = Ear::new(RATE, from, parts);
        x.chunks(2 * 777).for_each(|x| e.hear(x, &tools));
        e.end(&tools);
        e
    }

    /// 0 dB at 997 Hz on both sides is 0 LUFS, by the standard's own example (-3.01 on one).
    #[test]
    fn a_tone_is_as_loud_as_it_is() {
        for level in [-10.0, -23.0, -40.0] {
            let e = listened(&tone(997.0, 10f64.powf(level / 20.0), 48000 * 4), 0, &[0]);
            let l = e.loudness().unwrap();
            assert!((l as f64 - level).abs() < 0.4, "{level}: {l}");
            assert!((20.0 * e.tops[100].log10() as f64 - level).abs() < 0.1);
        }
        assert_eq!(listened(&[0.0; 96000], 0, &[0]).loudness(), None);
    }

    #[test]
    fn a_tone_is_where_it_is() {
        for hz in [50.0, 110.0, 440.0, 5000.0] {
            let e = listened(&tone(hz, 0.5, 48000), 0, &[0]);
            let b = e.looks[10];
            let top = (0..BANDS).max_by(|x, y| b[*x].total_cmp(&b[*y])).unwrap();
            // (A bin's 12 Hz, so a low one's only known to within that.)
            assert!((edge(top as f64 + 0.5) - hz).abs() < 9.0f64.max(hz * 0.05), "{hz}: {}", edge(top as f64));
            assert!((db(b.iter().sum()) - -9.03).abs() < 0.3, "{hz}: {}", db(b.iter().sum()));
        }
    }

    #[test]
    fn each_part_is_heard_apart() {
        let mut x = tone(997.0, 0.5, 48000 * 2);
        x.extend(tone(997.0, 0.05, 48000 * 2));
        let e = listened(&x, 0, &[0, 96000]);
        let (a, b) = (e.loudness_in(0).unwrap(), e.loudness_in(1).unwrap());
        assert!((a - b - 20.0).abs() < 0.3, "{a} {b}");
        assert_eq!(e.tops.len(), 400);
        // And from half way, only what's there.
        let e = listened(&x, 96000, &[96000]);
        assert!((e.loudness().unwrap() - b).abs() < 0.2);
        assert_eq!((e.tops.len(), e.going.len()), (200, 20));
        assert!((e.looks.len() as i64 - 96000 / HOP as i64).abs() <= 1);
    }

    #[test]
    fn what_mono_loses() {
        let wrong: Vec<f32> = tone(440.0, 0.5, 48000).chunks(2).flat_map(|f| [f[0], -f[1]]).collect();
        let e = listened(&wrong, 0, &[0]);
        assert!(e.sides[50].0 > 1.0 && e.sides[50].1 < 1e-6);
    }
}
