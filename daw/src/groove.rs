// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Feel: how late or early each sixteenth of a bar is played, and how hard. A clip plays with
//! one, whatever its notes say; some come with Prismo, and more are taken from clips and
//! recordings.

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::model::{Note, Set};

/// One sixteenth: how much later than the grid (beats; before it, if it's less than none), and
/// how hard, as a share of what's written.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub late: f32,
    pub hard: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Groove {
    pub name: String,
    /// A bar of sixteenths, or a few bars.
    pub steps: Vec<Step>,
}

impl Groove {
    /// Where a note written at a beat is played, and how much harder.
    pub fn at(&self, beat: f64) -> (f64, f32) {
        if self.steps.is_empty() {
            return (beat, 1.0);
        }
        let i = (beat / 0.25).round().rem_euclid(self.steps.len() as f64) as usize;
        let s = self.steps[i.min(self.steps.len() - 1)];
        ((beat + s.late as f64).max(0.0), s.hard)
    }

    /// The feel of notes: where they fall round each sixteenth, and how hard they are beside the
    /// rest. None with too few to tell.
    pub fn of(name: &str, hits: &[(f64, f32)], length: f64) -> Option<Groove> {
        if hits.len() < 4 {
            return None;
        }
        // As many bars as there are, up to four.
        let bars = ((length / 4.0).round() as usize).clamp(1, 4);
        let mean = hits.iter().map(|h| h.1).sum::<f32>() / hits.len() as f32;
        let mut steps = vec![];
        for i in 0..bars * 16 {
            let here: Vec<(f32, f32)> = hits
                .iter()
                .filter_map(|(b, v)| {
                    let near = (b / 0.25).round();
                    let on = near.rem_euclid((bars * 16) as f64) as usize == i;
                    on.then_some(((b - near * 0.25) as f32, *v))
                })
                .collect();
            let n = here.len().max(1) as f32;
            steps.push(Step {
                late: here.iter().map(|h| h.0).sum::<f32>() / n,
                hard: if here.is_empty() { 1.0 } else { here.iter().map(|h| h.1).sum::<f32>() / n / mean.max(1e-3) },
            });
        }
        Some(Groove { name: name.into(), steps })
    }

    pub fn of_notes(name: &str, notes: &[Note], length: f64) -> Option<Groove> {
        let hits: Vec<(f64, f32)> = notes.iter().map(|n| (n.start, n.velocity)).collect();
        Groove::of(name, &hits, length)
    }
}

/// Those that come with Prismo.
pub fn built_in() -> &'static [Groove] {
    static ALL: OnceLock<Vec<Groove>> = OnceLock::new();
    ALL.get_or_init(|| {
        let make = |name: &str, f: &dyn Fn(usize) -> (f32, f32)| Groove {
            name: name.into(),
            steps: (0..16).map(|i| f(i)).map(|(late, hard)| Step { late, hard }).collect(),
        };
        // Every other sixteenth later, up to a triplet's worth (a twelfth of a beat).
        let swing = |by: f32| move |i: usize| if i % 2 == 1 { (by, 0.85) } else { (0.0, 1.0) };
        vec![
            make("A touch of swing", &swing(0.028)),
            make("Swing", &swing(0.05)),
            make("Shuffle", &swing(0.083)),
            // Jazz: the off-beat eighth where a triplet's last note would be.
            make("Swung eighths", &|i| match i % 4 {
                1 => (0.083, 0.8),
                2 => (0.167, 0.85),
                3 => (0.083, 0.7),
                _ => (0.0, 1.0),
            }),
            // The backbeat drags, and the rest a little.
            make("Laid back", &|i| match i {
                4 | 12 => (0.045, 1.05),
                0 | 8 => (0.0, 1.0),
                _ if i % 2 == 1 => (0.035, 0.75),
                _ => (0.02, 0.85),
            }),
            make("Pushing on", &|i| match i % 4 {
                0 => (0.0, 1.0),
                2 => (-0.02, 0.95),
                _ => (-0.012, 0.8),
            }),
            make("Funky", &|i| {
                const HARD: [f32; 16] =
                    [1.1, 0.55, 0.75, 0.9, 1.0, 0.5, 0.8, 0.95, 0.85, 0.6, 1.05, 0.55, 1.0, 0.5, 0.9, 0.7];
                (if i % 2 == 1 { 0.022 } else { 0.0 }, HARD[i])
            }),
        ]
    })
}

/// A feel by its name: the set's own, or one of those.
pub fn find<'a>(set: &'a Set, name: &str) -> Option<&'a Groove> {
    set.grooves.iter().chain(built_in()).find(|g| g.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_feel_is_taken_and_given() {
        let shuffle = built_in().iter().find(|g| g.name == "Shuffle").unwrap();
        assert_eq!(shuffle.at(0.5), (0.5, 1.0));
        let (at, hard) = shuffle.at(4.25);
        assert!((at - 4.333).abs() < 1e-3 && hard < 1.0);
        // Played with it, it can be heard in the notes again.
        let played: Vec<(f64, f32)> = (0..16)
            .map(|i| i as f64 * 0.25)
            .map(|b| {
                let (at, hard) = shuffle.at(b);
                (at, 0.8 * hard)
            })
            .collect();
        let got = Groove::of("Mine", &played, 4.0).unwrap();
        for (a, b) in got.steps.iter().zip(&shuffle.steps) {
            assert!((a.late - b.late).abs() < 1e-4, "{a:?} {b:?}");
        }
        assert!(got.steps[1].hard < got.steps[0].hard);
        assert_eq!(Groove::of("Too little", &played[..3], 4.0), None);
        // Nothing's played before its clip begins.
        let early = Groove { name: "Early".into(), steps: vec![Step { late: -0.1, hard: 1.0 }] };
        assert_eq!(early.at(0.0).0, 0.0);
    }
}
