// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! A finished recording taken apart: drums, bass, voice, and the rest. No model that's been
//! taught on others' music: only what sets them apart to look at. In a picture of a sound,
//! time across and pitch up, what's held is a line across and what's struck a line up. Looked
//! at closely in pitch, held notes stay lines, but a voice, which is never quite still, doesn't;
//! looked at closely in time, a voice is a line again, and drums aren't. And a voice is nearly
//! always in the middle.
//!
//! It isn't perfect: some of each is left in the others. But nothing's lost: the four together
//! are the recording again.

use rustfft::num_complex::Complex;

pub const NAMES: [&str; 4] = ["Drums", "Bass", "Voice", "Rest"];

/// Smoothly from 0 to 1 between two values.
fn ramp(x: f32, from: f32, to: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn middle(v: &mut [f32]) -> f32 {
    let k = v.len() / 2;
    *v.select_nth_unstable_by(k, f32::total_cmp).1
}

/// Two channels shared out by what's in them: each bit of the picture is given a share for each
/// of K outputs by its pitch (Hz), how held it is and how much in the middle, both 0 to 1.
fn share<const K: usize>(
    x: &[f32],
    rate: f32,
    n: usize,
    (across, up): (usize, usize),
    of: impl Fn(f32, f32, f32) -> [f32; K],
) -> [Vec<f32>; K] {
    let hop = n / 4;
    let len = x.len() / 2;
    let count = (len + n) / hop + 1;
    let half = n / 2 + 1;
    let mut plan = rustfft::FftPlanner::<f32>::new();
    let (fwd, back) = (plan.plan_fft_forward(n), plan.plan_fft_inverse(n));
    let shape: Vec<f32> = (0..n).map(|i| (std::f32::consts::PI * i as f32 / n as f32).sin()).collect();
    // Both channels at once: one as the real part and one as the imaginary.
    let picture: Vec<Vec<Complex<f32>>> = (0..count)
        .map(|h| {
            let from = (h * hop) as i64 - n as i64;
            let mut b: Vec<Complex<f32>> = (0..n)
                .map(|k| match from + k as i64 {
                    i if i >= 0 && (i as usize) < len => {
                        Complex::new(x[2 * i as usize], x[2 * i as usize + 1]) * shape[k]
                    }
                    _ => Complex::default(),
                })
                .collect();
            fwd.process(&mut b);
            b
        })
        .collect();
    let mirror = |k: usize| (n - k) % n;
    let loud: Vec<Vec<f32>> = picture
        .iter()
        .map(|b| (0..half).map(|k| (b[k].norm_sqr() + b[mirror(k)].norm_sqr()).sqrt()).collect())
        .collect();
    // How much the channels have in common, and how much there is of them.
    let alike: Vec<Vec<(f32, f32)>> = picture
        .iter()
        .map(|b| {
            (0..half)
                .map(|k| {
                    let (p, q) = (b[k], b[mirror(k)].conj());
                    let (l, r) = ((p + q) * 0.5, (p - q) * Complex::new(0.0, -0.5));
                    (2.0 * (l * r.conj()).re, l.norm_sqr() + r.norm_sqr())
                })
                .collect()
        })
        .collect();
    let mut out: [Vec<f32>; K] = std::array::from_fn(|_| vec![0.0; 2 * len]);
    let (mut line, mut buf) = (vec![], vec![Complex::default(); n]);
    let mut shares = vec![[0f32; K]; half];
    for h in 0..count {
        let near = h.saturating_sub(across)..(h + across + 1).min(count);
        for k in 0..half {
            line.clear();
            line.extend(near.clone().map(|i| loud[i][k]));
            let held = middle(&mut line);
            line.clear();
            line.extend_from_slice(&loud[h][k.saturating_sub(up)..(k + up + 1).min(half)]);
            let struck = middle(&mut line);
            let (a, b) = (held * held, struck * struck);
            let held = if a + b > 1e-20 { a / (a + b) } else { 0.5 };
            let (mut same, mut all) = (0.0, 0.0);
            for row in &alike[h.saturating_sub(1)..(h + 2).min(count)] {
                for v in &row[k.saturating_sub(1)..(k + 2).min(half)] {
                    same += v.0;
                    all += v.1;
                }
            }
            let mid = if all > 1e-20 { (same / all).max(0.0) } else { 0.0 };
            shares[k] = of(k as f32 * rate / n as f32, held, mid);
        }
        for (o, out) in out.iter_mut().enumerate() {
            for (k, b) in buf.iter_mut().enumerate() {
                *b = picture[h][k] * shares[k.min(mirror(k))][o];
            }
            back.process(&mut buf);
            let from = (h * hop) as i64 - n as i64;
            for (k, b) in buf.iter().enumerate() {
                let i = from + k as i64;
                if i >= 0 && (i as usize) < len {
                    // The shape, squared, four times over, comes to 2.
                    let g = shape[k] * 0.5 / n as f32;
                    out[2 * i as usize] += b.re * g;
                    out[2 * i as usize + 1] += b.im * g;
                }
            }
        }
    }
    out
}

/// A stretch short enough to look at whole.
fn stretch(x: &[f32], rate: f32) -> [Vec<f32>; 4] {
    let size = |secs: f32| ((secs * rate) as usize).next_power_of_two();
    // Notes that are held.
    let [bass, rest, moving] = share(x, rate, size(0.4), (8, 12), |hz, held, _| {
        // Whatever isn't plainly held is looked at again.
        let held = held.powi(3);
        let low = 1.0 - ramp(hz, 140.0, 210.0);
        [held * low, held * (1.0 - low), 1.0 - held]
    });
    // And of what isn't, what sings and what's struck.
    let [drums, low, voice, side] = share(&moving, rate, size(0.07), (10, 10), |hz, held, mid| {
        let held = held * held;
        let (up, mid) = (ramp(hz, 110.0, 180.0), ramp(mid, 0.55, 0.9));
        [1.0 - held, held * (1.0 - up), held * up * mid, held * up * (1.0 - mid)]
    });
    let both = |a: Vec<f32>, b: Vec<f32>| a.iter().zip(&b).map(|(a, b)| a + b).collect();
    [drums, both(bass, low), voice, both(rest, side)]
}

/// Take a recording (two channels) apart, on some of the computer's cores. `on` hears how far
/// it's got, and says whether to go on.
pub fn split(x: &[f32], rate: f64, on: impl Fn(f32) -> bool + Sync) -> Option<[Vec<f32>; 4]> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let frames = x.len() / 2;
    let (long, over) = ((rate * 16.0) as usize, (rate * 1.0) as usize);
    // Each stretch comes in over the end of the last.
    let starts: Vec<usize> = (0..frames.max(1)).step_by(long).collect();
    let (next, done) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let hands = std::thread::available_parallelism().map_or(1, |n| n.get().saturating_sub(1)).clamp(1, 6);
    let made = std::sync::Mutex::new(vec![None; starts.len()]);
    std::thread::scope(|s| {
        for _ in 0..hands {
            s.spawn(|| {
                while on(done.load(Ordering::Relaxed) as f32 / starts.len() as f32) {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&at) = starts.get(i) else { break };
                    let to = (at + long + over).min(frames);
                    let part = stretch(&x[2 * at..2 * to], rate as f32);
                    made.lock().unwrap_or_else(|e| e.into_inner())[i] = Some(part);
                    done.fetch_add(1, Ordering::Relaxed);
                }
            });
        }
    });
    let made = made.into_inner().unwrap_or_else(|e| e.into_inner());
    let mut out: [Vec<f32>; 4] = std::array::from_fn(|_| vec![0.0; 2 * frames]);
    for (i, m) in made.into_iter().enumerate() {
        let m = m?;
        let at = starts[i];
        for (out, m) in out.iter_mut().zip(&m) {
            for (k, f) in m.chunks_exact(2).enumerate() {
                let come = if i > 0 { (k as f32 / over as f32).min(1.0) } else { 1.0 };
                let go = if k >= long { 1.0 - (k - long) as f32 / over as f32 } else { 1.0 };
                out[2 * (at + k)] += f[0] * come * go;
                out[2 * (at + k) + 1] += f[1] * come * go;
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Instrument, Note, Set};

    /// How much more of a thing there is than of what isn't it, in dB.
    fn clean(of: &[f32], it: &[f32]) -> f32 {
        let good: f32 = it.iter().map(|x| x * x).sum();
        let bad: f32 = of.iter().zip(it).map(|(a, b)| (a - b) * (a - b)).sum();
        10.0 * (good / bad.max(1e-12)).log10()
    }

    #[test]
    fn a_song_comes_apart_and_goes_together() {
        // A beat, a bass, a voice of a kind (it bends all the time) and chords to the sides.
        let rate = 48000.0;
        let play = |inst: Instrument, pan: f32, notes: Vec<(u8, f64, f64)>| {
            let mut s = Set { tempo: 120.0, ..Set::default() };
            let t = s.add_track("It", inst);
            s.track_mut(t).unwrap().pan = pan;
            let c = s.add_clip(t, 0.0, 40.0).unwrap();
            s.clip_mut(c).unwrap().notes = notes
                .into_iter()
                .map(|(key, start, length)| Note { key, start, length, velocity: 0.8, ..Default::default() })
                .collect();
            let mut x = crate::audio::bounce(&s, &Default::default(), rate, 0.0);
            let level = 0.1 / (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt();
            x.iter_mut().for_each(|v| *v *= level);
            x
        };
        let beat = (0..80).map(|i| {
            (
                if i % 4 == 0 {
                    36
                } else if i % 4 == 2 {
                    38
                } else {
                    40
                },
                i as f64 * 0.5,
                0.2,
            )
        });
        let drums = play(Instrument::kit(), 0.0, beat.collect());
        let line = (0..20).map(|i| ([33, 29, 36, 31][i % 4], i as f64 * 2.0, 1.9));
        let bass = play(Instrument::prism(Some("Round bass")), 0.0, line.collect());
        let left = play(
            Instrument::prism(Some("Warm pad")),
            -1.0,
            (0..5).flat_map(|i| [57, 64].map(|k| (k, i as f64 * 8.0, 7.9))).collect(),
        );
        let right = play(
            Instrument::prism(Some("Warm pad")),
            1.0,
            (0..5).flat_map(|i| [60, 67].map(|k| (k, i as f64 * 8.0, 7.9))).collect(),
        );
        // Sung: a rich tone, that slides and shakes.
        let mut turn = 0f32;
        let voice: Vec<f32> = (0..drums.len() / 2)
            .flat_map(|i| {
                let t = i as f32 / rate as f32;
                let note = [220.0, 262.0, 330.0, 294.0][(t * 1.3) as usize % 4];
                turn += note * (1.0 + 0.025 * (t * 36.0).sin()) / rate as f32;
                let v = (1..12).map(|h| (turn * h as f32 * std::f32::consts::TAU).sin() / h as f32).sum::<f32>();
                [v * 0.09 * (0.6 + 0.4 * (t * 8.0).sin()); 2]
            })
            .collect();
        let rest: Vec<f32> = left.iter().zip(&right).map(|(a, b)| (a + b) * 0.7).collect();
        let all: Vec<f32> = (0..drums.len()).map(|i| drums[i] + bass[i] + voice[i] + rest[i]).collect();
        let got = split(&all, rate, |_| true).unwrap();
        // Together again, they're what they were.
        let most = (0..all.len()).map(|i| (got.iter().map(|g| g[i]).sum::<f32>() - all[i]).abs()).fold(0.0, f32::max);
        assert!(most < 1e-3, "{most}");
        // And each is much more itself than it was.
        for (i, it) in [&drums, &bass, &voice, &rest].into_iter().enumerate() {
            let (was, is) = (clean(&all, it), clean(&got[i], it));
            println!("{}: {was:.1} dB was, {is:.1} dB is", NAMES[i]);
            assert!(is > was + 7.0, "{}: {was} to {is}", NAMES[i]);
        }
        // It can be stopped, and what's hardly there does no harm.
        assert!(split(&all, rate, |_| false).is_none());
        assert!(split(&[], rate, |_| true).is_some_and(|p| p[0].is_empty()));
        assert!(split(&[0.0; 64], rate, |_| true).is_some());
    }
}
