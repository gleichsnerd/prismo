// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Time in a set: beats (quarter notes) are where things are; the tempo map turns them into
//! seconds, and the meter map into bars. Tempo changes are steps at a beat; meter changes
//! start at a bar.

use crate::model::{MeterChange, Set};

/// A stretch of the tempo map: from a beat, so many beats, from one tempo to another.
#[derive(Clone, Copy)]
struct Piece {
    at: f64,
    long: f64,
    from: f64,
    to: f64,
}

impl Piece {
    fn tempo(&self, beat: f64) -> f64 {
        if self.from == self.to { self.from } else { self.from + (self.to - self.from) * (beat - self.at) / self.long }
    }
    /// How long its first `x` beats last.
    fn seconds(&self, x: f64) -> f64 {
        let k = (self.to - self.from) / self.long;
        if k.abs() < 1e-9 || !k.is_finite() {
            return x * 60.0 / self.from;
        }
        60.0 / k * (1.0 + k * x / self.from).max(1e-9).ln()
    }
    /// How many beats `secs` of it is.
    fn beats(&self, secs: f64) -> f64 {
        let k = (self.to - self.from) / self.long;
        if k.abs() < 1e-9 || !k.is_finite() {
            return secs * self.from / 60.0;
        }
        self.from / k * ((secs * k / 60.0).exp() - 1.0)
    }
}

/// The tempo map, piece by piece, the last without end.
fn pieces(set: &Set) -> impl Iterator<Item = Piece> + '_ {
    let ok = |bpm: f64| bpm.clamp(10.0, 999.0);
    (0..=set.tempo_changes.len()).map(move |i| {
        let (at, from) = match i.checked_sub(1).and_then(|k| set.tempo_changes.get(k)) {
            Some(c) => (c.beat.max(0.0), ok(c.bpm)),
            None => (0.0, ok(set.tempo)),
        };
        match set.tempo_changes.get(i) {
            Some(n) => Piece { at, long: (n.beat - at).max(0.0), from, to: if n.smooth { ok(n.bpm) } else { from } },
            None => Piece { at, long: f64::INFINITY, from, to: from },
        }
    })
}

fn piece_at(set: &Set, beat: f64) -> Piece {
    let mut found = None;
    for p in pieces(set) {
        if found.is_some() && p.at > beat {
            break;
        }
        found = Some(p);
    }
    found.unwrap_or(Piece { at: 0.0, long: f64::INFINITY, from: 120.0, to: 120.0 })
}

/// The tempo at `beat`.
pub fn tempo_at(set: &Set, beat: f64) -> f64 {
    let p = piece_at(set, beat);
    p.tempo(beat.max(p.at))
}

/// Whether the tempo's on its way somewhere at `beat`.
pub fn sliding(set: &Set, beat: f64) -> bool {
    let p = piece_at(set, beat);
    p.from != p.to && beat >= p.at
}

/// Whether the tempo's the same all the way from one beat to another.
pub fn steady(set: &Set, from: f64, to: f64) -> bool {
    !sliding(set, from) && next_change(set, from).is_none_or(|b| b >= to - 1e-9)
}

/// The first tempo change after `beat`, if any.
pub fn next_change(set: &Set, beat: f64) -> Option<f64> {
    set.tempo_changes.iter().map(|c| c.beat).find(|b| *b > beat + 1e-9)
}

/// Seconds from the start to `beat`.
pub fn seconds(set: &Set, beat: f64) -> f64 {
    let mut t = 0.0;
    for p in pieces(set) {
        if beat < p.at + p.long || p.long.is_infinite() {
            return t + if beat < p.at { (beat - p.at) * 60.0 / p.from } else { p.seconds(beat - p.at) };
        }
        t += p.seconds(p.long);
    }
    t
}

/// The beat `secs` seconds in.
pub fn beat_at(set: &Set, secs: f64) -> f64 {
    let mut t = 0.0;
    for p in pieces(set) {
        let long = if p.long.is_infinite() { f64::INFINITY } else { p.seconds(p.long) };
        if secs < t + long {
            let on = secs - t;
            return p.at + if on < 0.0 { on * p.from / 60.0 } else { p.beats(on) };
        }
        t += long;
    }
    0.0
}

/// The beat a bar, or a beat of one, is on, as people write it: "5", or "5.3".
pub fn beat_of(set: &Set, said: &str) -> Option<f64> {
    let (bar, beat) = said.trim().split_once('.').unwrap_or((said.trim(), "1"));
    let bar = bar.parse::<u32>().ok().filter(|b| *b >= 1)? - 1;
    let beat = if beat.is_empty() { 1 } else { beat.parse::<u32>().ok().filter(|b| *b >= 1)? };
    let start = bar_start(set, bar);
    let on = start + (beat - 1) as f64 * click_step(set, start);
    (on < bar_start(set, bar + 1)).then_some(on)
}

/// And how a beat is written.
pub fn said(set: &Set, beat: f64) -> String {
    let (bar, on, _) = position(set, beat + 1e-6);
    if on == 1 { bar.to_string() } else { format!("{bar}.{on}") }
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

/// Where the bar nearest to this moment begins.
pub fn nearest_bar(set: &Set, beat: f64) -> f64 {
    let (_, start, len) = bar_of(set, beat.max(0.0));
    if beat - start > len / 2.0 { start + len } else { start }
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
        s.tempo_changes = vec![TempoChange { beat: 4.0, bpm: 60.0, smooth: false }];
        assert_eq!(seconds(&s, 8.0), 2.0 + 4.0);
        assert_eq!(tempo_at(&s, 3.9), 120.0);
        assert_eq!(tempo_at(&s, 4.0), 60.0);
        assert!((beat_at(&s, 6.0) - 8.0).abs() < 1e-9);
        assert!((beat_at(&s, 1.0) - 2.0).abs() < 1e-9);
        assert_eq!(next_change(&s, 0.0), Some(4.0));
        assert_eq!(next_change(&s, 4.0), None);
    }

    #[test]
    fn the_tempo_slides() {
        let mut s = Set { tempo: 60.0, ..Set::default() };
        s.tempo_changes = vec![
            TempoChange { beat: 4.0, bpm: 60.0, smooth: false },
            TempoChange { beat: 12.0, bpm: 120.0, smooth: true },
            TempoChange { beat: 16.0, bpm: 90.0, smooth: false },
        ];
        assert_eq!((tempo_at(&s, 4.0), tempo_at(&s, 8.0), tempo_at(&s, 13.0)), (60.0, 90.0, 120.0));
        assert!(sliding(&s, 5.0) && !sliding(&s, 2.0) && !sliding(&s, 12.0));
        assert!(steady(&s, 12.0, 16.0) && !steady(&s, 6.0, 7.0) && !steady(&s, 2.0, 5.0));
        // As long as adding up tiny steps of it.
        let mut t = 4.0;
        for i in 0..80000 {
            t += 1e-4 * 60.0 / tempo_at(&s, 4.0 + (i as f64 + 0.5) * 1e-4);
        }
        assert!((seconds(&s, 12.0) - t).abs() < 1e-6);
        for b in [0.0, 1.0, 4.0, 5.5, 11.9, 12.0, 15.0, 20.0, -1.0] {
            assert!((beat_at(&s, seconds(&s, b)) - b).abs() < 1e-9, "{b}");
        }
        // From the very start, too.
        s.tempo_changes = vec![TempoChange { beat: 8.0, bpm: 120.0, smooth: true }];
        assert_eq!(tempo_at(&s, 4.0), 90.0);
        assert_eq!(
            (beat_of(&s, "3"), beat_of(&s, "2.3"), beat_of(&s, "2.9"), beat_of(&s, "x")),
            (Some(8.0), Some(6.0), None, None)
        );
        assert_eq!((said(&s, 8.0), said(&s, 6.0)), ("3".into(), "2.3".into()));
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
