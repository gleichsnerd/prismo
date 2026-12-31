// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Notes: put in time, in key, in chords, and ideas to start from.

use crate::model::{Clip, Note};

/// Snap note starts to a grid by a strength (1: all the way), and their ends too if asked.
pub fn quantize(notes: &mut [Note], grid: f64, strength: f64, ends: bool) {
    if grid <= 0.0 {
        return;
    }
    for n in notes {
        let end = n.start + n.length;
        let s = (n.start / grid).round() * grid;
        n.start += (s - n.start) * strength;
        if ends {
            let e = ((end / grid).round() * grid).max(n.start + grid * 0.5);
            n.length = (end + (e - end) * strength) - n.start;
        } else {
            n.length = end - n.start;
        }
        n.length = n.length.max(1.0 / 128.0);
    }
}

/// The grid notes were most likely meant to be on. Eighths, if every one of them's near one (a
/// quicker one among them, or a triplet, isn't); or sixteenths or triplets, whichever they're nearer;
/// or finer, if on those some that came apart would land together.
pub(super) fn meant(notes: &[Note]) -> f64 {
    let slot = |n: &Note, g: f64| (n.start / g).round();
    let off = |g: f64| notes.iter().map(move |n| (n.start - slot(n, g) * g).abs());
    let together = |a: &Note, b: &Note, g: f64| (a.start - b.start).abs() > 0.09 && slot(a, g) == slot(b, g);
    let apart = |g: f64| !notes.iter().enumerate().any(|(i, a)| notes[..i].iter().any(|b| together(a, b, g)));
    if off(0.5).all(|x| x < 0.12) && apart(0.5) {
        return 0.5;
    }
    // Loose playing can look like either: triplets are rarer, so they've to be clearly nearer.
    let nearer = |a: f64, b: f64| if off(b).sum::<f64>() < off(a).sum::<f64>() * 0.85 { b } else { a };
    let g = nearer(0.25, 1.0 / 3.0);
    if apart(g) { g } else { nearer(0.125, 1.0 / 6.0) }
}

/// What was played, in time, if it's far enough out for that to be worth offering.
pub fn in_time(c: &Clip) -> Option<Vec<Note>> {
    if c.notes.len() < 3 {
        return None;
    }
    let grid = meant(&c.notes);
    let mut new = c.notes.clone();
    quantize(&mut new, grid, 1.0, false);
    for (n, was) in new.iter_mut().zip(&c.notes) {
        // One that was early for what comes after the clip would be lost there.
        if n.start >= c.length - 1e-6 {
            *n = was.clone();
        }
    }
    let off = new.iter().zip(&c.notes).map(|(a, b)| (a.start - b.start).abs()).sum::<f64>() / new.len() as f64;
    (off > 0.025).then_some(new)
}

/// The same for notes played over a clip that has others: they stay where they are. What was early
/// for the clip's end was meant for its start, as it goes round; or for the start of the `part` of it
/// that did.
pub fn in_time_over(c: &Clip, played: &[Note], part: Option<(f64, f64)>) -> Option<Vec<Note>> {
    let mut left = played.to_vec();
    let mut which = vec![];
    for (i, n) in c.notes.iter().enumerate() {
        if let Some(k) = left.iter().position(|p| p == n) {
            left.swap_remove(k);
            which.push(i);
        }
    }
    let (from, end) = c.looped.map_or((0.0, c.length), |l| (l.from, l.end));
    let its: Vec<Note> = which.iter().map(|i| c.notes[*i].clone()).collect();
    if its.len() < 3 {
        return None;
    }
    let mut new = its.clone();
    quantize(&mut new, meant(&its), 1.0, false);
    let off = new.iter().zip(&its).map(|(a, b)| (a.start - b.start).abs()).sum::<f64>() / its.len() as f64;
    let mut all = c.notes.clone();
    for (i, mut n) in which.into_iter().zip(new) {
        // It's what crosses over that end that does: anything after it was never in there.
        let round = part.filter(|p| c.notes[i].start < p.1).unwrap_or((from, end));
        if n.start >= round.1 - 1e-6 {
            n.start = round.0;
        }
        all[i] = n;
    }
    (off > 0.025).then_some(all)
}

/// Move notes into a scale (each up to the nearest key in it, ties downward).
pub fn fit_scale(notes: &mut [Note], root: u8, mask: &[bool; 12]) {
    for n in notes {
        for d in 0..12i32 {
            for k in [n.key as i32 - d, n.key as i32 + d] {
                if (0..=127).contains(&k) && mask[((k - root as i32).rem_euclid(12)) as usize] {
                    n.key = k as u8;
                    break;
                }
            }
            if mask[((n.key as i32 - root as i32).rem_euclid(12)) as usize] {
                break;
            }
        }
    }
}

/// Each note made into a chord (the original is the root).
pub fn chordify(notes: &[Note], intervals: &[u8]) -> Vec<Note> {
    let mut out = Vec::new();
    for n in notes {
        for i in intervals {
            let k = n.key as i32 + *i as i32;
            if k <= 127 {
                out.push(Note { key: k as u8, ..n.clone() });
            }
        }
    }
    out
}

/// Notes that start together, lowest first, in the order they come.
fn chords_in(notes: &[Note]) -> Vec<Vec<Note>> {
    let mut all = notes.to_vec();
    all.sort_by(|a, b| a.start.total_cmp(&b.start));
    let mut out: Vec<Vec<Note>> = vec![];
    for n in all {
        match out.last_mut() {
            Some(c) if n.start - c[0].start < 0.03 => c.push(n),
            _ => out.push(vec![n]),
        }
    }
    out.iter_mut().for_each(|c| c.sort_by_key(|n| n.key));
    out
}

/// Chords strummed, as on a guitar: each note a little after the one below, all ending together.
pub fn strum(notes: &[Note], apart: f64) -> Vec<Note> {
    let one = |c: Vec<Note>| {
        c.into_iter().enumerate().map(move |(i, n)| {
            let by = (i as f64 * apart).min(n.length * 0.5);
            Note { start: n.start + by, length: n.length - by, ..n }
        })
    };
    chords_in(notes).into_iter().flat_map(one).collect()
}

/// Chords played a note at a time, up and down, a note each `step`, for as long as they lasted.
pub fn arpeggio(notes: &[Note], step: f64) -> Vec<Note> {
    let step = step.max(1.0 / 16.0);
    let mut out = vec![];
    for c in chords_in(notes) {
        if c.len() < 2 {
            out.extend(c);
            continue;
        }
        let long = c.iter().map(|n| n.length).fold(0.0, f64::max);
        let round = 2 * c.len() - 2;
        for k in 0..((long / step).round() as usize).max(1) {
            let i = k % round;
            let n = &c[if i < c.len() { i } else { round - i }];
            out.push(Note { start: n.start + k as f64 * step, length: step * 0.9, touch: None, ..n.clone() });
        }
    }
    out
}

/// Long notes as repeated short ones, the first of each beat a little harder.
pub fn chop(notes: &[Note], step: f64) -> Vec<Note> {
    let step = step.max(1.0 / 16.0);
    let one = |n: &Note| -> Vec<Note> {
        let times = ((n.length / step).round() as usize).max(1);
        if times == 1 {
            return vec![n.clone()];
        }
        (0..times)
            .map(|k| {
                let start = n.start + k as f64 * step;
                let on = (start - start.round()).abs() < 1e-6;
                let velocity = if on { n.velocity } else { n.velocity * 0.8 };
                Note { start, length: step * 0.8, velocity, touch: None, ..n.clone() }
            })
            .collect()
    };
    notes.iter().flat_map(one).collect()
}

/// A quick note just before each, from the one below it in the scale.
pub fn ornament(notes: &[Note], scale: Option<(u8, &[bool; 12])>) -> Vec<Note> {
    let mut out = vec![];
    for n in notes {
        let in_scale = |k: u8| scale.is_none_or(|(root, m)| m[((k + 12 - root % 12) % 12) as usize]);
        let below = (1..=2).map(|d| n.key.saturating_sub(d)).find(|k| in_scale(*k)).unwrap_or(n.key.saturating_sub(1));
        let quick = 0.08f64.min(n.length * 0.4);
        // One at the very start has nowhere to come from: it leans on the note instead.
        let start = if n.start >= quick { n.start - quick } else { n.start };
        out.push(Note { key: below, start, length: quick, velocity: n.velocity * 0.7, touch: None, ..n.clone() });
        let by = start + quick - n.start;
        out.push(Note { start: n.start + by, length: n.length - by, ..n.clone() });
    }
    out
}

/// What to make up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Idea {
    Tune,
    Bass,
    Chords,
    Beat,
}

/// Something new to start from, `length` beats of it, in a scale. The same `seed` makes the same.
pub fn idea(what: Idea, length: f64, root: u8, scale: &[bool; 12], seed: u64) -> Vec<Note> {
    let mut s = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut dice = move |n: usize| {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        (s >> 33) as usize % n.max(1)
    };
    // The keys of the scale from a low one up.
    let ladder =
        |from: u8, to: u8| -> Vec<u8> { (from..=to).filter(|k| scale[((k + 12 - root % 12) % 12) as usize]).collect() };
    let bars = (length / 4.0).ceil().max(1.0) as usize;
    // Four chords that go round, by the step of the scale they're built on.
    const WAYS: [[usize; 4]; 6] = [[0, 5, 2, 6], [0, 3, 4, 0], [0, 5, 3, 4], [0, 4, 5, 3], [5, 3, 0, 4], [0, 2, 3, 4]];
    let way = WAYS[dice(WAYS.len())];
    let note =
        |key: u8, start: f64, length: f64, velocity: f32| Note { key, start, length, velocity, ..Default::default() };
    let mut out = vec![];
    match what {
        Idea::Chords => {
            let keys = ladder(48 + root % 12, 84);
            for b in 0..bars {
                let at = way[b % 4];
                for k in [0, 2, 4] {
                    if let Some(key) = keys.get(at + k) {
                        out.push(note(*key, b as f64 * 4.0, 3.9, 0.7));
                    }
                }
            }
        }
        Idea::Bass => {
            let keys = ladder(33 + (root + 3) % 12, 60);
            const HITS: [&[f64]; 4] =
                [&[0.0, 1.5, 2.0, 3.0], &[0.0, 0.75, 1.5, 2.5, 3.5], &[0.0, 1.0, 2.0, 3.0], &[0.0, 0.5, 2.0, 2.75]];
            let hits = HITS[dice(HITS.len())];
            for b in 0..bars {
                let at = way[b % 4];
                for (i, h) in hits.iter().enumerate() {
                    // Mostly the chord's own note, and now and then its fifth.
                    let up = if i > 0 && dice(4) == 0 { 4 } else { 0 };
                    if let Some(key) = keys.get(at + up).or(keys.get(at)) {
                        out.push(note(*key, b as f64 * 4.0 + h, 0.4, if i == 0 { 0.9 } else { 0.75 }));
                    }
                }
            }
        }
        Idea::Tune => {
            let keys = ladder(60 + root % 12, 88);
            // A bar's worth of rhythm, answered, so it holds together.
            const LINES: [&[(f64, f64)]; 4] = [
                &[(0.0, 1.0), (1.0, 0.5), (1.5, 0.5), (2.0, 1.5)],
                &[(0.0, 0.5), (0.5, 0.5), (1.0, 1.0), (2.5, 0.5), (3.0, 1.0)],
                &[(0.0, 1.5), (1.5, 0.5), (2.0, 0.5), (2.5, 0.5), (3.0, 0.5)],
                &[(0.5, 0.5), (1.0, 0.5), (1.5, 1.0), (3.0, 0.5), (3.5, 0.5)],
            ];
            let (ask, answer) = (LINES[dice(4)], LINES[dice(4)]);
            let mut at = [0usize, 2, 4][dice(3)] as i32;
            for b in 0..bars {
                let chord = way[b % 4] as i32;
                for (i, (h, l)) in if b % 2 == 0 { ask } else { answer }.iter().enumerate() {
                    // Steps mostly, a leap now and then; on the beat, a note of the chord.
                    at += [-1, 1, 1, -1, 2, -2][dice(6)];
                    if i == 0 {
                        let near = [chord, chord + 2, chord + 4, chord + 7];
                        at = near.into_iter().min_by_key(|x| (x - at).abs()).unwrap_or(at);
                    }
                    // The last note comes home.
                    if b + 1 == bars && i + 1 == (if b % 2 == 0 { ask } else { answer }).len() {
                        at = if at > 3 { 7 } else { 0 };
                    }
                    at = at.clamp(0, 11);
                    if let Some(key) = keys.get(at as usize) {
                        out.push(note(*key, b as f64 * 4.0 + h, l * 0.95, if h.fract() == 0.0 { 0.85 } else { 0.7 }));
                    }
                }
            }
        }
        Idea::Beat => {
            use crate::hear::{HAT, KICK, OPEN, SNARE};
            const KICKS: [&[f64]; 5] =
                [&[0.0, 2.0, 2.5], &[0.0, 1.5, 2.0], &[0.0, 1.0, 2.0, 3.0], &[0.0, 0.75, 2.5], &[0.0, 1.75, 2.25, 3.5]];
            let kicks = KICKS[dice(KICKS.len())];
            let fine = if dice(3) == 0 { 0.25 } else { 0.5 };
            for b in 0..bars {
                let from = b as f64 * 4.0;
                out.extend(kicks.iter().map(|k| note(KICK, from + k, 0.2, 0.9)));
                out.extend([1.0, 3.0].map(|k| note(SNARE, from + k, 0.2, 0.85)));
                for k in 0..(4.0 / fine) as usize {
                    let at = k as f64 * fine;
                    let last = b % 2 == 1 && at == 3.5;
                    let v = if at.fract() == 0.0 { 0.7 } else { 0.5 };
                    out.push(note(if last { OPEN } else { HAT }, from + at, 0.15, v));
                }
                // A fill to turn round on.
                if b + 1 == bars && bars > 1 && dice(2) == 0 {
                    out.extend([3.25, 3.75].map(|k| note(SNARE, from + k, 0.2, 0.6)));
                }
            }
        }
    }
    out.retain(|n| n.start < length - 1e-6);
    out.iter_mut().for_each(|n| n.length = n.length.min(length - n.start));
    out
}

/// Every note runs to the next one's start (chords count as one).
pub fn legato(notes: &mut [Note], clip_length: f64) {
    let mut starts: Vec<f64> = notes.iter().map(|n| n.start).collect();
    starts.sort_by(|a, b| a.total_cmp(b));
    starts.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    for n in notes {
        let next = starts.iter().find(|s| **s > n.start + 1e-6).copied().unwrap_or(clip_length);
        n.length = (next - n.start).max(1.0 / 128.0);
    }
}

/// Nudge timing and velocity a little, the same every time for the same notes.
pub fn humanize(notes: &mut [Note], time_amount: f64, vel_amount: f32) {
    let mut seed = 0x9e3779b9u32;
    let mut rnd = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        (seed as f64 / u32::MAX as f64) * 2.0 - 1.0
    };
    for n in notes {
        n.start = (n.start + rnd() * time_amount).max(0.0);
        n.velocity = (n.velocity + rnd() as f32 * vel_amount).clamp(0.05, 1.0);
    }
}
