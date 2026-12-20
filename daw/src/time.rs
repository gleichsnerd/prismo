// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Time in a set: beats (quarter notes) are where things are; the tempo map turns them into
//! seconds, and the meter map into bars. Tempo changes are steps at a beat; meter changes
//! start at a bar.

use crate::model::{MeterChange, Set};

/// The tempo at `beat`.
pub fn tempo_at(set: &Set, beat: f64) -> f64 {
    let mut bpm = set.tempo;
    for c in &set.tempo_changes {
        if c.beat <= beat {
            bpm = c.bpm;
        } else {
            break;
        }
    }
    bpm.clamp(10.0, 999.0)
}

/// The first tempo change after `beat`, if any.
pub fn next_change(set: &Set, beat: f64) -> Option<f64> {
    set.tempo_changes.iter().map(|c| c.beat).find(|b| *b > beat + 1e-9)
}

/// Seconds from the start to `beat`.
pub fn seconds(set: &Set, beat: f64) -> f64 {
    let mut t = 0.0;
    let mut at = 0.0;
    let mut bpm = set.tempo.clamp(10.0, 999.0);
    for c in &set.tempo_changes {
        if c.beat >= beat {
            break;
        }
        if c.beat > at {
            t += (c.beat - at) * 60.0 / bpm;
            at = c.beat;
        }
        bpm = c.bpm.clamp(10.0, 999.0);
    }
    t + (beat - at) * 60.0 / bpm
}

/// The beat `secs` seconds in.
pub fn beat_at(set: &Set, secs: f64) -> f64 {
    let mut t = 0.0;
    let mut at = 0.0;
    let mut bpm = set.tempo.clamp(10.0, 999.0);
    for c in &set.tempo_changes {
        let dt = (c.beat - at).max(0.0) * 60.0 / bpm;
        if t + dt > secs {
            break;
        }
        t += dt;
        at = c.beat.max(at);
        bpm = c.bpm.clamp(10.0, 999.0);
    }
    at + (secs - t) * bpm / 60.0
}

/// The meter in force at `bar`: beats per bar in quarter notes, and num/den.
pub fn meter_at_bar(set: &Set, bar: u32) -> (u32, u32) {
    let mut m = (set.beats_per_bar.max(1), 4);
    for c in sorted(set) {
        if c.bar <= bar {
            m = (c.num.max(1), c.den.max(1));
        }
    }
    m
}

fn sorted(set: &Set) -> Vec<MeterChange> {
    let mut v = set.meters.clone();
    v.sort_by_key(|m| m.bar);
    v
}

fn bar_beats(num: u32, den: u32) -> f64 {
    num as f64 * 4.0 / den as f64
}

/// Where bar `bar` (counted from 0) starts, in beats.
pub fn bar_start(set: &Set, bar: u32) -> f64 {
    let changes = sorted(set);
    let (mut beat, mut at, mut len) = (0.0, 0u32, bar_beats(set.beats_per_bar.max(1), 4));
    for c in &changes {
        if c.bar >= bar {
            break;
        }
        if c.bar > at {
            beat += (c.bar - at) as f64 * len;
            at = c.bar;
        }
        len = bar_beats(c.num.max(1), c.den.max(1));
    }
    beat + (bar - at) as f64 * len
}

/// The bar `beat` falls in (from 0), where that bar starts, and its length in beats.
pub fn bar_of(set: &Set, beat: f64) -> (u32, f64, f64) {
    let changes = sorted(set);
    let (mut start, mut at, mut len) = (0.0, 0u32, bar_beats(set.beats_per_bar.max(1), 4));
    for c in &changes {
        let next = start + (c.bar.saturating_sub(at)) as f64 * len;
        if next > beat + 1e-9 {
            break;
        }
        start = next;
        at = c.bar;
        len = bar_beats(c.num.max(1), c.den.max(1));
    }
    let bars = ((beat - start) / len + 1e-9).floor().max(0.0);
    (at + bars as u32, start + bars * len, len)
}

/// The click's step at `beat`: one beat of the meter's denominator.
pub fn click_step(set: &Set, beat: f64) -> f64 {
    let (bar, _, _) = bar_of(set, beat);
    4.0 / meter_at_bar(set, bar).1 as f64
}

/// Bar, beat and sixteenth for a display, all from 1.
pub fn position(set: &Set, beat: f64) -> (u32, u32, u32) {
    let (bar, start, _) = bar_of(set, beat.max(0.0));
    let step = click_step(set, beat);
    let into = beat.max(0.0) - start;
    let b = (into / step + 1e-9).floor();
    let six = ((into - b * step) / 0.25 + 1e-9).floor();
    (bar + 1, b as u32 + 1, six as u32 + 1)
}

/// Swing: where a note that starts at `beat` (inside its clip) is heard. Off-beat sixteenths
/// move late by up to a triplet's worth.
pub fn swung(swing: f32, beat: f64) -> f64 {
    if swing <= 0.0 {
        return beat;
    }
    let six = beat / 0.25;
    let near = six.round();
    if (six - near).abs() < 1e-6 && (near as i64).rem_euclid(2) == 1 {
        beat + swing as f64 * (0.25 / 3.0)
    } else {
        beat
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{MeterChange, TempoChange};

    #[test]
    fn tempo_map() {
        let mut s = Set { tempo: 120.0, ..Set::default() };
        assert_eq!(seconds(&s, 4.0), 2.0);
        s.tempo_changes = vec![TempoChange { beat: 4.0, bpm: 60.0 }];
        assert_eq!(seconds(&s, 8.0), 2.0 + 4.0);
        assert_eq!(tempo_at(&s, 3.9), 120.0);
        assert_eq!(tempo_at(&s, 4.0), 60.0);
        assert!((beat_at(&s, 6.0) - 8.0).abs() < 1e-9);
        assert!((beat_at(&s, 1.0) - 2.0).abs() < 1e-9);
        assert_eq!(next_change(&s, 0.0), Some(4.0));
        assert_eq!(next_change(&s, 4.0), None);
    }

    #[test]
    fn meter_map() {
        let mut s = Set::default();
        assert_eq!(bar_start(&s, 2), 8.0);
        s.meters = vec![MeterChange { bar: 2, num: 3, den: 4 }, MeterChange { bar: 4, num: 6, den: 8 }];
        assert_eq!(bar_start(&s, 3), 11.0);
        assert_eq!(bar_start(&s, 4), 14.0);
        assert_eq!(bar_start(&s, 5), 17.0);
        assert_eq!(bar_of(&s, 12.0), (3, 11.0, 3.0));
        assert_eq!(bar_of(&s, 15.0), (4, 14.0, 3.0));
        assert_eq!(click_step(&s, 15.0), 0.5);
        assert_eq!(position(&s, 15.5), (5, 4, 1));
        assert_eq!(position(&s, 0.0), (1, 1, 1));
        assert_eq!(position(&s, 1.25), (1, 2, 2));
    }

    #[test]
    fn swing() {
        assert_eq!(swung(0.0, 0.25), 0.25);
        assert_eq!(swung(1.0, 0.5), 0.5);
        assert!((swung(1.0, 0.75) - (0.75 + 0.25 / 3.0)).abs() < 1e-12);
    }
}
