// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! A wave drawn by hand, for the synth to play. What's drawn is one turn of it; the engine
//! gets a table that goes from just its note (a pure tone) to everything in the drawing, so
//! the Wave dial says how much of the detail is heard.

use std::f32::consts::TAU;

/// Points in a drawing.
pub const POINTS: usize = 64;
/// The table: samples in each wave, and waves in it.
pub const LEN: usize = 256;
pub const FRAMES: usize = 16;

/// The table a drawing makes, one wave after another.
pub fn table(drawn: &[f32]) -> Vec<f32> {
    // round and round, a straight line from each point to the next
    let n = drawn.len().max(1);
    let at = |i: usize| drawn.get(i % n).copied().filter(|v| v.is_finite()).unwrap_or(0.0).clamp(-1.0, 1.0);
    let whole: Vec<f32> = (0..LEN)
        .map(|j| {
            let p = j as f32 * n as f32 / LEN as f32;
            let i = p as usize;
            at(i) + (at(i + 1) - at(i)) * (p - i as f32)
        })
        .collect();
    let mid = whole.iter().sum::<f32>() / LEN as f32;
    // what it's made of
    let most = LEN / 2;
    let turn: Vec<(f32, f32)> = (0..LEN).map(|j| (TAU * j as f32 / LEN as f32).sin_cos()).collect();
    let parts: Vec<(f32, f32)> = (1..most)
        .map(|h| {
            let (mut s, mut c) = (0.0, 0.0);
            for (j, v) in whole.iter().enumerate() {
                let (sin, cos) = turn[j * h % LEN];
                s += (v - mid) * sin;
                c += (v - mid) * cos;
            }
            (s * 2.0 / LEN as f32, c * 2.0 / LEN as f32)
        })
        .collect();
    // a drawing with nothing at its own note (two turns drawn, say) starts from the first it has
    let first = parts.iter().position(|(s, c)| s.hypot(*c) > 0.02).unwrap_or(0) + 1;
    let mut out = Vec::with_capacity(LEN * FRAMES);
    for k in 0..FRAMES {
        let x = k as f32 / (FRAMES - 1) as f32;
        let upto = first as f32 * (most as f32 / first as f32).powf(x);
        let mut w: Vec<f32> = (0..LEN)
            .map(|j| {
                parts
                    .iter()
                    .enumerate()
                    // the last of them comes in gradually
                    .map(|(i, p)| (i + 1, p, (upto - i as f32).clamp(0.0, 1.0)))
                    .take_while(|p| p.2 > 0.0)
                    .map(|(h, (s, c), g)| {
                        let (sin, cos) = turn[j * h % LEN];
                        (s * sin + c * cos) * g
                    })
                    .sum()
            })
            .collect();
        let peak = w.iter().fold(0f32, |m, v| m.max(v.abs()));
        if peak > 1e-4 {
            w.iter_mut().for_each(|v| *v /= peak);
        }
        out.extend(w);
    }
    out
}

/// A drawing with its corners taken off.
pub fn smoothed(drawn: &[f32]) -> Vec<f32> {
    let n = drawn.len();
    (0..n).map(|i| (drawn[(i + n - 1) % n] + 2.0 * drawn[i] + drawn[(i + 1) % n]) / 4.0).collect()
}

/// A drawing as text, for songs written as code, and back.
pub fn to_text(drawn: &[f32]) -> String {
    drawn.iter().map(|v| format!("{:02x}", ((v.clamp(-1.0, 1.0) + 1.0) * 127.5).round() as u8)).collect()
}

pub fn from_text(s: &str) -> Option<Vec<f32>> {
    let b = s.as_bytes();
    if b.is_empty() || b.len() % 2 != 0 || b.len() > 1024 {
        return None;
    }
    b.chunks(2).map(|c| Some(u8::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok()? as f32 / 127.5 - 1.0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Instrument;

    fn square() -> Vec<f32> {
        (0..POINTS).map(|i| if i < POINTS / 2 { 0.8 } else { -0.8 }).collect()
    }

    #[test]
    fn a_table_goes_from_a_tone_to_the_drawing() {
        let t = table(&square());
        assert_eq!(t.len(), LEN * FRAMES);
        let near = |w: &[f32], f: fn(f32) -> f32| {
            w.iter().enumerate().map(|(j, v)| (v.abs() - f(j as f32 / LEN as f32).abs()).abs()).sum::<f32>()
                / LEN as f32
        };
        assert!(near(&t[..LEN], |x| (TAU * x).sin()) < 0.05, "a sine to start with");
        assert!(near(&t[LEN * (FRAMES - 1)..], |_| 0.88) < 0.15, "and the square to end");
        assert!(table(&[0.0; POINTS]).iter().all(|v| *v == 0.0));
    }

    #[test]
    fn a_drawing_is_heard_in_tune() {
        let mut i = Instrument::prism(None);
        let before = crate::studio::waves(&i);
        if let Instrument::Prism { drawn, .. } = &mut i {
            *drawn = Some(square());
        }
        i.set_value("a_position", 1.0);
        i.set_value("f1_type", 0.0);
        let after = crate::studio::waves(&i);
        assert_ne!(before, after);
        let mut r = crate::instrument::Running::new(&i, 48000.0).unwrap();
        r.note_on(57, 0.8);
        let mut out = vec![0f32; 48000];
        for b in out.chunks_mut(512) {
            let n = b.len() / 2;
            r.render_add(b, n);
        }
        let mono: Vec<f32> = out[20000..28192].chunks_exact(2).map(|f| f[0]).collect();
        let hz = crate::ui::yin(&mono, 48000.0).unwrap();
        assert!((hz - 220.0).abs() < 2.0, "{hz}");
    }

    #[test]
    fn a_drawing_survives_being_text() {
        let back = from_text(&to_text(&square())).unwrap();
        assert!(back.iter().zip(square()).all(|(a, b)| (a - b).abs() < 0.01));
        assert!(from_text("zz").is_none() && from_text("").is_none());
    }
}
