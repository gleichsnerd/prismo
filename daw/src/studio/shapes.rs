// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! A way of moving that's drawn by hand: one time round, -1 .. 1, for any of the synth's ten LFOs
//! whose shape is DRAWN.

use super::{Values, at, one};
use crate::model::{Instrument, Shape};

/// The engine's number for a shape that's drawn.
pub const DRAWN: f32 = 7.0;
/// Points in one. The last is where it's got to as it goes round again.
pub const POINTS: usize = 129;
/// How many steps there can be to draw in. (0: as smooth as it's drawn.)
pub const STEPS: [usize; 4] = [0, 4, 8, 16];

/// Shapes to begin from.
pub const SHAPES: [&str; 8] =
    ["Hill", "Bounce", "Gallop", "Stairs", "Pulses", "Pluck, twice", "Slow then sudden", "Upside down"];

/// One made ready, or the one there is changed.
pub fn made(name: &str, now: &[f32]) -> Vec<f32> {
    let of = |f: &dyn Fn(f32) -> f32| (0..POINTS).map(|i| f(i as f32 / (POINTS - 1) as f32)).collect();
    let hits = |t: f32, at: &[f32], fall: f32| {
        let since = at.iter().filter(|a| **a <= t).fold(9.0f32, |m, a| m.min(t - a));
        2.0 * (-since * fall).exp() - 1.0
    };
    match name {
        "Hill" => of(&|t| 1.0 - 2.0 * (std::f32::consts::PI * (t - 0.5)).sin().powi(2)),
        "Bounce" => of(&|t| {
            // Four, each half as long as the one before.
            let (mut from, mut long) = (0.0f32, 8.0 / 15.0f32);
            while t >= from + long && long > 1.0 / 15.0 {
                (from, long) = (from + long, long / 2.0);
            }
            let x = ((t - from) / long).min(1.0);
            4.0 * x * (1.0 - x) * (long * 15.0 / 8.0).sqrt() * 2.0 - 1.0
        }),
        "Gallop" => of(&|t| hits(t, &[0.0, 0.375, 0.5, 0.875], 14.0)),
        "Stairs" => of(&|t| ((t * 8.0).floor().min(7.0) / 7.0) * 2.0 - 1.0),
        "Pulses" => of(&|t| if (t * 8.0).fract() < 0.5 && t < 1.0 { 1.0 } else { -1.0 }),
        "Pluck, twice" => of(&|t| hits(t, &[0.0, 0.5], 9.0)),
        "Slow then sudden" => of(&|t| 2.0 * t.powi(4) - 1.0),
        "Upside down" => now.iter().map(|v| -v).collect(),
        _ => now.to_vec(),
    }
}

/// An LFO's shape as it's drawn: a triangle till something is.
pub fn points(inst: &Instrument, lfo: usize) -> Vec<f32> {
    inst.shape(lfo).map_or_else(
        || (0..POINTS).map(|i| 1.0 - (4.0 * (i as f32 / (POINTS - 1) as f32) - 2.0).abs()).collect(),
        |s| s.points.clone(),
    )
}

/// Where it is this far round (0 .. 1).
pub fn value(inst: &Instrument, lfo: usize, t: f32) -> f32 {
    let Some(p) = inst.shape(lfo).map(|s| &s.points).filter(|p| p.len() > 1) else {
        return if t < 0.5 { 4.0 * t - 1.0 } else { 3.0 - 4.0 * t };
    };
    let x = t.clamp(0.0, 1.0) * (p.len() - 1) as f32;
    let i = (x as usize).min(p.len() - 2);
    p[i] + (p[i + 1] - p[i]) * (x - i as f32)
}

/// Have an LFO go the way that's drawn for it.
pub fn drawn(inst: &Instrument, lfo: usize) -> Values {
    let is = at(inst, &format!("lfo{lfo}_shape")) == DRAWN;
    if is { vec![] } else { vec![(format!("lfo{lfo}_shape"), DRAWN), (format!("lfo{lfo}_phase"), 0.0)] }
}

/// Whether each note goes through it once, and stays at its end.
pub fn once(inst: &Instrument, lfo: usize) -> bool {
    at(inst, &format!("lfo{lfo}_mode")) == 2.0
}

pub fn set_once(lfo: usize, on: bool) -> Values {
    one(format!("lfo{lfo}_mode"), if on { 2.0 } else { 1.0 })
}

/// A shape as it's kept: near enough to hear no difference, and short to write.
pub fn kept(lfo: usize, points: &[f32]) -> Shape {
    let near = |v: &f32| (v.clamp(-1.0, 1.0) * 1000.0).round() / 1000.0;
    Shape { lfo: lfo as u8, points: points.iter().map(near).collect() }
}

#[cfg(test)]
mod tests {
    use super::super::{instrument_with, mover, set_route};
    use super::*;

    /// How loud each eighth of two seconds is.
    fn eighths(i: &Instrument) -> Vec<f32> {
        let Some(mut r) = crate::instrument::Running::new(i, 48000.0) else { panic!() };
        r.note_on(57, 1.0);
        let mut out = vec![0f32; 48000 * 2 * 2];
        out.chunks_mut(512).for_each(|b| {
            let n = b.len() / 2;
            r.render_add(b, n)
        });
        let loud = |c: &[f32]| (c.iter().map(|x| x * x).sum::<f32>() / c.len() as f32).sqrt();
        out.chunks(out.len() / 8).map(loud).collect()
    }

    /// Loudness going once round in two seconds, as it's drawn.
    fn moving() -> Instrument {
        let i = Instrument::prism(None);
        let mut i = instrument_with(&i, set_route(&i, 4.0, 29.0, 1.0));
        for (id, v) in [("lfo1_rate", 0.5), ("lfo1_mode", 1.0), ("env_sustain", 1.0), ("f1_type", 0.0)] {
            i.set_value(id, v);
        }
        instrument_with(&i, drawn(&i, 1))
    }

    #[test]
    fn what_is_drawn_is_heard() {
        let mut i = moving();
        i.set_shape(kept(1, &made("Stairs", &[])));
        let up = eighths(&i);
        assert!(up.windows(2).all(|w| w[1] > w[0] * 1.02), "{up:?}");
        i.set_shape(kept(1, &made("Upside down", &points(&i, 1))));
        let down = eighths(&i);
        assert!(down.windows(2).all(|w| w[1] < w[0]), "{down:?}");
        // Twice as fast it's gone round twice, and once a note, it stays at its end.
        i.set_value("lfo1_rate", 1.0);
        assert!(eighths(&i)[4] > 0.5 * down[0]);
        let once = eighths(&instrument_with(&i, set_once(1, true)));
        assert!(once[5..].iter().all(|v| *v < 0.05 * down[0]), "{once:?}");
    }

    #[test]
    fn the_picture_is_where_it_is() {
        let mut i = moving();
        // (Till it's drawn, it's the engine's triangle.)
        assert!((value(&i, 1, 0.5) - points(&i, 1)[POINTS / 2]).abs() < 1e-5 && value(&i, 1, 0.0) == -1.0);
        for name in SHAPES {
            let p = made(name, &points(&i, 1));
            assert!(p.len() == POINTS && p.iter().all(|v| (-1.001..=1.001).contains(v)), "{name}");
            i.set_shape(kept(1, &p));
            assert!((value(&i, 1, 0.25) - p[(POINTS - 1) / 4]).abs() < 0.001, "{name}");
        }
    }

    #[test]
    fn its_kept_with_the_sound() {
        let mut i = moving();
        i.set_shape(kept(1, &made("Gallop", &[])));
        i.set_shape(kept(3, &made("Bounce", &[])));
        let kept: Instrument = serde_json::from_str(&serde_json::to_string(&i).unwrap()).unwrap();
        let mut written = crate::ui::instrument_from(&crate::ui::written(&i)).unwrap();
        *written.values_mut() = i.values().to_vec();
        assert!(kept == i && written == i);
        assert!(!serde_json::to_string(&Instrument::prism(None)).unwrap().contains("shapes"));
        let other = Instrument::prism(None);
        let near = super::super::blend(&[i.clone(), other.clone(), other.clone(), other], (0.0, 0.0));
        assert!(near.shape(1) == i.shape(1));
    }

    /// The wave has a shape of its own, whatever Motion's is.
    #[test]
    fn each_mover_is_drawn_by_itself() {
        let mut i = moving();
        let v = mover::movers(&i, mover::wave(&i, 0)).into_iter().find(|w| w.0 == "Back and forth").unwrap().3;
        i = instrument_with(&i, v);
        let l = mover::lfo(&i, mover::wave(&i, 0)).unwrap();
        assert_ne!(l, 1);
        i = instrument_with(&i, drawn(&i, l));
        i.set_shape(kept(l, &made("Stairs", &[])));
        let along = [0.1, 1.9].map(|age| mover::heard(&i, mover::wave(&i, 0), 120.0, &[(57, age, 9.0)], 0.0).unwrap());
        assert!(along[0] < 0.1 && along[1] > 0.4, "{along:?}");
        assert!(i.shape(1).is_none());
    }
}
