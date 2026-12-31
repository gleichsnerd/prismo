// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! What might be wrong with a mix, from what the ears heard. They're things to listen for: a number can say that
//! two tracks are in the same place, and not whether that's what was wanted.

use serde::Serialize;

use super::ear::{self, BANDS, Bands, Ear, TICK, band_of, db};
use super::{Bars, Listening, MASTER, runs, tenth};
use crate::edit::{Role, role};
use crate::model::Kind;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    /// It's louder than a file can hold. By how much, in dB.
    Clipping,
    /// A recording has its tops cut off. How many times a second.
    ClippedRecording,
    /// It jumps where no note begins. How many times.
    Clicks,
    /// Two tracks are strongest in the same place at once. How much of the time they both play, from 0 to 1.
    Overlap,
    /// It's mostly low. By how much more than the rest, in dB.
    TooLow,
    /// There's as much where the ear's quickest to tire as in the middle. By how much more, in dB.
    Harsh,
    /// It goes quiet when both sides are put together. By how much, in dB.
    LostInMono,
    /// Drums hardly stand out. How far the peaks are over the loudness, in dB.
    Flat,
}

/// Something to listen for.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Fault {
    pub what: What,
    pub bars: Vec<Bars>,
    pub tracks: Vec<String>,
    /// Where, if it's somewhere in particular.
    pub hz: Option<f32>,
    pub amount: f32,
}

/// The most overlaps that are told of: the longest.
const MOST: usize = 6;

pub(super) fn find(l: &Listening) -> Vec<Fault> {
    let mut all: Vec<Fault> = clipping(l).into_iter().collect();
    all.extend(clipped_recordings(l));
    all.extend(clicks(l));
    all.extend(overlaps(l));
    all.extend(tone(l));
    all.extend(mono(l));
    all.extend(flat(l));
    all
}

/// The bars for which something's so, with the most of it there is.
fn bars_where(l: &Listening, how: impl Fn(Bars) -> Option<f32>) -> Option<(Vec<Bars>, f32)> {
    let each: Vec<(u32, f32)> = l.bars.iter().filter_map(|b| Some((b.n, how(Bars { from: b.n, to: b.n })?))).collect();
    let most = each.iter().map(|b| b.1).reduce(f32::max)?;
    Some((runs(each.into_iter().map(|b| b.0), 1), tenth(most)))
}

/// Only those that go on for two bars at least, or all through what was listened to.
fn lasting(l: &Listening, found: Option<(Vec<Bars>, f32)>) -> Option<(Vec<Bars>, f32)> {
    let (mut bars, most) = found?;
    bars.retain(|b| b.to > b.from || l.bars.len() == 1);
    (!bars.is_empty()).then_some((bars, most))
}

fn clipping(l: &Listening) -> Option<Fault> {
    let how = |b: Bars| {
        let over: u32 = l.during(&l.whole.over, ear::STEP, b).iter().sum();
        (over > 2).then(|| l.peak(&l.whole, b)).flatten()
    };
    let (bars, amount) = bars_where(l, how)?;
    Some(Fault { what: What::Clipping, bars, tracks: vec![], hz: None, amount })
}

/// Recordings that were too loud as they were made: several samples in a row at the very top.
fn clipped_recordings(l: &Listening) -> Vec<Fault> {
    const ROW: usize = 4;
    let mut all = vec![];
    for t in l.set.tracks.iter().filter(|t| t.kind == Kind::Audio && !l.set.muted(t.id)) {
        let mut most = 0.0f32;
        let mut in_bars = vec![];
        for c in t.clips.iter().filter(|c| !c.mute) {
            let Some(sound) = c.audio.as_ref().and_then(|a| l.pool.sounds.get(&a.sound)) else { continue };
            let top = sound.data.iter().fold(0f32, |m, x| m.max(x.abs()));
            let mut cut = 0;
            for side in 0..2 {
                let mut row = 0;
                for f in sound.data.chunks_exact(2) {
                    row = if f[side].abs() >= top * 0.9999 { row + 1 } else { 0 };
                    cut += (row == ROW) as usize;
                }
            }
            let often = cut as f32 / 2.0 / (sound.frames as f64 / l.pool.rate) as f32;
            if top > 0.5 && cut > 4 && often > 1.0 {
                most = most.max(often);
                let plays = |b: &&super::Bar| {
                    b.beat + 1e-6 < c.start + c.length && {
                        let next = crate::time::bar_start(&l.set, b.n);
                        next > c.start + 1e-6
                    }
                };
                in_bars.extend(l.bars.iter().filter(plays).map(|b| b.n));
            }
        }
        in_bars.sort();
        in_bars.dedup();
        if !in_bars.is_empty() {
            all.push(Fault {
                what: What::ClippedRecording,
                bars: runs(in_bars.into_iter(), 0),
                tracks: vec![t.name.clone()],
                hz: None,
                amount: tenth(most),
            });
        }
    }
    all
}

/// Where a track jumps all at once, with nothing like it just before or after, and no note beginning.
fn clicks(l: &Listening) -> Vec<Fault> {
    let start = l.bars[0].from;
    let tick = l.rate * TICK;
    let mut all = vec![];
    for (id, ear) in &l.tracks {
        let t = l.track(*id);
        if role(t) == Role::Drums {
            continue;
        }
        let late = l.set.shift_of(*id) as f64 / 1000.0 * l.rate;
        let mut notes: Vec<i64> =
            l.notes.get(id).into_iter().flatten().map(|n| ((*n as f64 + late - start as f64) / tick) as i64).collect();
        notes.sort();
        let struck = |at: i64| {
            let i = notes.partition_point(|n| *n < at - 12);
            notes.get(i).is_some_and(|n| *n <= at + 2)
        };
        let j = &ear.jumps;
        let most = |from: usize, to: usize| j[from.min(j.len())..to.min(j.len())].iter().fold(0f32, |m, x| m.max(*x));
        let mut at: Vec<usize> = vec![];
        for (i, jump) in j.iter().enumerate().take(j.len().saturating_sub(25)).skip(25) {
            // As a step of a hundredth of all there is, and ten times what's about it. (Not right beside it: a gap
            // in the sound jumps as it begins and as it ends.)
            if *jump > 0.02 && *jump > 10.0 * most(i - 25, i - 8).max(most(i + 9, i + 25)) && !struck(i as i64) {
                match at.last() {
                    Some(last) if i - last < 10 => {}
                    _ => at.push(i),
                }
            }
        }
        if at.is_empty() {
            continue;
        }
        let bar = |i: &usize| {
            let f = (*i as f64 * tick) as usize + start;
            l.bars.iter().rev().find(|b| b.from <= f).map_or(l.bars[0].n, |b| b.n)
        };
        let mut bars: Vec<u32> = at.iter().map(bar).collect();
        bars.dedup();
        let bars = runs(bars.into_iter(), 0);
        let tracks = vec![t.name.clone()];
        all.push(Fault { what: What::Clicks, bars, tracks, hz: None, amount: at.len() as f32 });
    }
    all
}

/// Bands three at a time: about a third of an octave.
const WIDE: usize = 3;
const PLACES: usize = BANDS / WIDE;
type Places = [f32; PLACES];

fn places(b: &Bands) -> Places {
    std::array::from_fn(|i| db(b[i * WIDE..(i + 1) * WIDE].iter().sum()))
}

/// Pairs of tracks that are both at their strongest in the same place at the same time.
fn overlaps(l: &Listening) -> Vec<Fault> {
    /// How near its strongest (dB) a track has to be somewhere, and two tracks to each other.
    const NEAR: f32 = 6.0;
    /// Quieter than this doesn't matter.
    const QUIET: f32 = -50.0;
    let looks: Vec<Vec<Places>> = l.tracks.iter().map(|t| t.1.looks.iter().map(places).collect()).collect();
    let strong = |p: &Places| -> Option<[bool; PLACES]> {
        let top = p.iter().copied().fold(f32::MIN, f32::max);
        (top > QUIET).then(|| std::array::from_fn(|i| p[i] > top - NEAR))
    };
    let strong: Vec<Vec<Option<[bool; PLACES]>>> = looks.iter().map(|t| t.iter().map(strong).collect()).collect();
    let mut all: Vec<(usize, Fault)> = vec![];
    for a in 0..l.tracks.len() {
        for b in a + 1..l.tracks.len() {
            let (x, y) = (l.tracks[a].0, l.tracks[b].0);
            // A layer's meant to be where what it plays along with is.
            let of = |t: u64| l.set.source(t).map_or(t, |s| s.id);
            if of(x) == of(y) {
                continue;
            }
            let mut found: Vec<(u32, usize, f32)> = vec![];
            for bar in &l.bars {
                let one = Bars { from: bar.n, to: bar.n };
                let every = ear::HOP as f64 / l.rate;
                let (la, lb) = (l.during(&looks[a], every, one), l.during(&looks[b], every, one));
                let (sa, sb) = (l.during(&strong[a], every, one), l.during(&strong[b], every, one));
                let (mut both, mut mine, mut theirs) = ([0; PLACES], [0; PLACES], [0; PLACES]);
                for i in 0..sa.len().min(sb.len()) {
                    for p in 0..PLACES {
                        let (m, t) = (sa[i].is_some_and(|s| s[p]), sb[i].is_some_and(|s| s[p]));
                        mine[p] += m as usize;
                        theirs[p] += t as usize;
                        both[p] += (m && t && (la[i][p] - lb[i][p]).abs() < NEAR) as usize;
                    }
                }
                let share = |p: usize| both[p] as f32 / mine[p].min(theirs[p]).max(1) as f32;
                let enough = |p: &usize| both[*p] * 8 >= sa.len() && share(*p) >= 0.5;
                if let Some(p) = (0..PLACES).filter(enough).max_by_key(|p| both[*p]) {
                    found.push((bar.n, p, share(p)));
                }
            }
            let bars = lasting(l, Some((runs(found.iter().map(|f| f.0), 1), 0.0)));
            let Some((bars, _)) = bars else { continue };
            found.retain(|f| bars.iter().any(|b| b.has(f.0)));
            let mut at: Vec<usize> = found.iter().map(|f| f.1).collect();
            at.sort();
            let place = at[at.len() / 2];
            // Just where, by what the quieter of them has there.
            let mut there = [0f32; WIDE];
            for (_, ear) in [&l.tracks[a], &l.tracks[b]] {
                for some in &bars {
                    let m = l.bands(ear, *some);
                    (0..WIDE).for_each(|i| there[i] += m[place * WIDE + i]);
                }
            }
            let sum: f32 = there.iter().sum();
            let mid = there.iter().enumerate().map(|(i, p)| (i as f32 + 0.5) * p).sum::<f32>() / sum.max(1e-12);
            let hz = ear::edge((place * WIDE) as f64 + mid as f64) as f32;
            let amount = found.iter().map(|f| f.2).sum::<f32>() / found.len() as f32;
            all.push((
                found.len(),
                Fault {
                    what: What::Overlap,
                    bars,
                    tracks: vec![l.track(x).name.clone(), l.track(y).name.clone()],
                    hz: Some(hz.round()),
                    amount: (amount * 100.0).round() / 100.0,
                },
            ));
        }
    }
    all.sort_by_key(|x| std::cmp::Reverse(x.0));
    all.truncate(MOST);
    all.into_iter().map(|x| x.1).collect()
}

fn between(b: &Bands, from: f64, to: f64) -> f32 {
    b[band_of(from)..band_of(to)].iter().sum()
}

/// The tracks that most of what's between two pitches comes from, the one with the most first.
fn from_whom(l: &Listening, bars: &[Bars], from: f64, to: f64) -> Vec<String> {
    let mut each: Vec<(f32, u64)> = l
        .tracks
        .iter()
        .map(|(id, ear)| (bars.iter().map(|b| between(&l.bands(ear, *b), from, to)).sum(), *id))
        .collect();
    each.sort_by(|a, b| b.0.total_cmp(&a.0));
    let sum: f32 = each.iter().map(|e| e.0).sum();
    let most = each.iter().filter(|e| e.0 > sum * 0.25).take(3);
    most.map(|e| l.track(e.1).name.clone()).collect()
}

/// Whether it's much too low, or too harsh, on the whole.
fn tone(l: &Listening) -> Vec<Fault> {
    let over = |b: Bars, of: (f64, f64), than: (f64, f64), by: f32| {
        let m = l.bands(&l.whole, b);
        let of = db(between(&m, of.0, of.1));
        let more = of - db(between(&m, than.0, than.1));
        (of > -40.0 && more > by).then_some(more)
    };
    let mut all = vec![];
    const LOW: (f64, f64) = (25.0, 120.0);
    const SHARP: (f64, f64) = (2500.0, 6500.0);
    for (what, of, than, by) in [(What::TooLow, LOW, (120.0, 5000.0), 9.0), (What::Harsh, SHARP, (200.0, 2000.0), 0.0)]
    {
        if let Some((bars, amount)) = lasting(l, bars_where(l, |b| over(b, of, than, by))) {
            let tracks = from_whom(l, &bars, of.0, of.1);
            all.push(Fault { what, bars, tracks, hz: None, amount });
        }
    }
    all
}

/// What's lost if both sides come out of one speaker. (Something only on one side loses 3 dB, and so does
/// what's as different as can be without being opposite.)
fn mono(l: &Listening) -> Vec<Fault> {
    let lost = |ear: &Ear, b: Bars| {
        let (all, one) = l.during(&ear.sides, ear::STEP, b).iter().fold((0.0, 0.0), |a, s| (a.0 + s.0, a.1 + s.1));
        let n = l.during(&ear.sides, ear::STEP, b).len().max(1) as f32;
        let gone = db(all / n) - db(one / n);
        (all / n > 1e-5 && gone > 6.0).then_some(gone.min(60.0))
    };
    let ears = std::iter::once((MASTER, &l.whole)).chain(l.tracks.iter().map(|t| (t.0, &t.1)));
    let found = ears.filter_map(|(id, ear)| {
        let (bars, amount) = lasting(l, bars_where(l, |b| lost(ear, b)))?;
        let tracks = if id == MASTER { vec![] } else { vec![l.track(id).name.clone()] };
        Some(Fault { what: What::LostInMono, bars, tracks, hz: None, amount })
    });
    found.collect()
}

/// Parts with drums whose peaks are hardly over how loud it is.
fn flat(l: &Listening) -> Option<Fault> {
    let mut least = f32::MAX;
    let mut bars = vec![];
    for (i, (_, part)) in l.parts.iter().enumerate() {
        let drums = l.tracks.iter().filter(|t| role(l.track(t.0)) == Role::Drums);
        let playing = drums.flat_map(|t| (part.from..=part.to).filter(|b| l.sounds(&t.1, *b))).count();
        let (Some(loud), Some(peak)) = (l.whole.loudness_in(i), l.peak(&l.whole, *part)) else { continue };
        if playing > 0 && peak - loud < 7.0 {
            least = least.min(peak - loud);
            bars.extend(part.from..=part.to);
        }
    }
    let bars = runs(bars.into_iter(), 0);
    (!bars.is_empty()).then(|| Fault { what: What::Flat, bars, tracks: vec![], hz: None, amount: tenth(least) })
}
