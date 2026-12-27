// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Recordings that keep time with the song. Where a moment in a sound falls in its beats (from
//! its tempo, or from the moments pinned to beats), and the copies of it made to play there:
//! drums cut at their hits, one voice laid end to end, and anything else by its spectrum.

use rustfft::num_complex::Complex;

use crate::model::{AudioPart, Clip, Pin, Set, Stretch};
use crate::pool::{Audio, resample};
use crate::time;

/// A straight piece of the way from seconds to beats: through a point, at so many beats a second.
fn piece(part: &AudioPart, at: impl Fn(&Pin) -> bool) -> (f64, f64, f64) {
    let own = part.warp.unwrap_or(120.0).clamp(10.0, 999.0) / 60.0;
    let p = &part.pins;
    match p.len() {
        0 => (0.0, 0.0, own),
        1 => (p[0].at, p[0].beat, own),
        n => {
            // The two pins either side; before the first and after the last, the nearest two.
            let i = p.iter().position(|x| !at(x)).unwrap_or(n).clamp(1, n - 1);
            let (a, b) = (p[i - 1], p[i]);
            let slope = (b.beat - a.beat) / (b.at - a.at).max(1e-6);
            (a.at, a.beat, if slope.is_finite() && slope > 1e-3 { slope } else { own })
        }
    }
}

/// The beat of the sound's own that a moment in it (in seconds) falls on.
pub fn beat_of(part: &AudioPart, secs: f64) -> f64 {
    let (at, beat, slope) = piece(part, |p| p.at <= secs);
    beat + (secs - at) * slope
}

/// The moment in the sound a beat of its own falls on.
pub fn secs_of(part: &AudioPart, beat: f64) -> f64 {
    let (at, b, slope) = piece(part, |p| p.beat <= beat);
    at + (beat - b) / slope
}

/// Where in its sound a clip is, so many beats of its content in, in seconds.
pub fn sound_at(set: &Set, clip: &Clip, part: &AudioPart, content: f64) -> f64 {
    let way = if part.reverse { -1.0 } else { 1.0 };
    if part.warp.is_some() {
        return secs_of(part, beat_of(part, part.offset) + content * way);
    }
    let secs = time::seconds(set, clip.start + content) - time::seconds(set, clip.start);
    part.offset + way * secs * 2f64.powf(part.transpose as f64 / 12.0)
}

/// How many beats into a clip's content a moment of its sound comes.
pub fn content_of(set: &Set, clip: &Clip, part: &AudioPart, secs: f64) -> f64 {
    let way = if part.reverse { -1.0 } else { 1.0 };
    if part.warp.is_some() {
        return way * (beat_of(part, secs) - beat_of(part, part.offset));
    }
    let on = way * (secs - part.offset) / 2f64.powf(part.transpose as f64 / 12.0);
    time::beat_at(set, time::seconds(set, clip.start) + on) - clip.start
}

/// A stretched copy's key: the sound, and everything about how it was made, boiled down.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Variant {
    pub sound: u64,
    pub how: u64,
}

/// A copy to make: `curve` goes from when it's heard to where that is in the sound, in seconds.
#[derive(Clone, Debug)]
pub struct Job {
    pub key: Variant,
    pub curve: Vec<(f64, f64)>,
    pub stretch: Stretch,
    pub cents: i32,
}

/// Where a clip lies for a stretched copy: at one tempo, or along tempos that change under it.
#[derive(Clone, Copy)]
pub enum Lie<'a> {
    At(f64),
    Along(&'a Set, f64),
}

/// How a clip that starts at `start` lies. Only one played once and forwards bends with the
/// tempo; others are made at one tempo and played a little fast or slow where it's another.
pub fn lie<'a>(set: &'a Set, start: f64, length: f64, clip: &Clip, part: &AudioPart) -> Lie<'a> {
    let start = start.max(0.0);
    let changes = !time::steady(set, start, start + length);
    if changes && clip.looped.is_none() && !part.reverse {
        Lie::Along(set, start)
    } else {
        Lie::At(time::tempo_at(set, start))
    }
}

/// Whether a clip's sound needs no copy: it isn't stretched, or it changes pitch as a tape does.
pub fn plain(part: &AudioPart, lie: Lie) -> bool {
    let Some(own) = part.warp else { return true };
    part.stretch == Stretch::Tape
        || matches!(lie, Lie::At(bpm) if part.pins.len() < 2 && (own - bpm).abs() < 1e-6 && part.transpose == 0.0)
}

/// The key of the copy a clip plays. (Nothing's allocated: the player asks for it as it plays.).
pub fn key(part: &AudioPart, lie: Lie) -> Variant {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut add = |x: i64| {
        for b in x.to_le_bytes() {
            h = (h ^ b as u64).wrapping_mul(0x100_0000_01b3);
        }
    };
    let fine = |x: f64| (x * 1e5).round() as i64;
    add(part.stretch as i64);
    add((part.transpose * 100.0).round() as i64);
    add(fine(part.warp.unwrap_or(0.0)));
    for p in &part.pins {
        add(fine(p.at));
        add(fine(p.beat));
    }
    match lie {
        Lie::At(bpm) => add(fine(bpm)),
        Lie::Along(set, start) => {
            add(fine(start));
            add(fine(part.offset));
            add(fine(set.tempo));
            for c in &set.tempo_changes {
                add(fine(c.beat));
                add(fine(c.bpm));
                add(c.smooth as i64);
            }
        }
    }
    Variant { sound: part.sound, how: h }
}

/// When in its copy a clip begins, in seconds.
pub fn lead(part: &AudioPart, bpm: f64) -> f64 {
    (beat_of(part, part.offset) - beat_of(part, 0.0)) * 60.0 / bpm
}

/// The copy a clip needs of a sound `secs` long.
pub fn job(part: &AudioPart, lie: Lie, secs: f64) -> Job {
    let first = beat_of(part, 0.0);
    let last = beat_of(part, secs);
    let mut beats: Vec<f64> = part.pins.iter().map(|p| p.beat).filter(|b| *b > first && *b < last).collect();
    beats.extend([first, last]);
    let own = beat_of(part, part.offset);
    if let Lie::Along(set, start) = lie {
        beats.extend(set.tempo_changes.iter().map(|c| c.beat - start + own).filter(|b| *b > first && *b < last));
    }
    if let Lie::Along(set, start) = lie {
        // Where it slides, a point every quarter of a beat is near enough.
        let mut b = first;
        while b < last {
            if time::sliding(set, (start + b - own).max(0.0)) {
                beats.push(b);
            }
            b += 0.25;
        }
    }
    beats.sort_by(f64::total_cmp);
    beats.dedup_by(|a, b| (*a - *b).abs() < 1e-7);
    let heard = |b: f64| match lie {
        Lie::At(bpm) => (b - first) * 60.0 / bpm,
        Lie::Along(set, start) => {
            lead(part, time::tempo_at(set, start)) + time::seconds(set, start + b - own) - time::seconds(set, start)
        }
    };
    Job {
        key: key(part, lie),
        curve: beats.iter().map(|b| (heard(*b), secs_of(part, *b))).collect(),
        stretch: part.stretch,
        cents: (part.transpose * 100.0).round() as i32,
    }
}

/// Along a curve of points, by the first of each: straight between them, and on past the ends.
fn along(curve: &[(f64, f64)], x: f64) -> f64 {
    if curve.len() < 2 {
        return x;
    }
    let i = curve.partition_point(|p| p.0 <= x).clamp(1, curve.len() - 1);
    let (a, b) = (curve[i - 1], curve[i]);
    a.1 + (x - a.0) * (b.1 - a.1) / (b.0 - a.0).max(1e-9)
}

/// Make a stretched copy.
pub fn render(src: &Audio, job: &Job, rate: f64) -> Vec<f32> {
    let speed = 2f64.powf(job.cents as f64 / 1200.0);
    // Higher: made longer first, then played faster.
    let curve: Vec<(f64, f64)> = job.curve.iter().map(|p| (p.0 * speed, p.1)).collect();
    let made = stretch(&src.data, &curve, job.stretch, rate);
    if job.cents != 0 { resample(&made, rate * speed, rate) } else { made }
}

/// Stereo sound put along a curve, from when it's heard to where that is in it (seconds).
pub fn stretch(x: &[f32], curve: &[(f64, f64)], how: Stretch, rate: f64) -> Vec<f32> {
    let frames = x.len() / 2;
    let out = (curve.last().map_or(0.0, |p| p.0).max(0.0) * rate).round() as usize;
    if frames < 64 || out == 0 || curve.iter().all(|p| (p.0 - p.1).abs() < 1e-6) {
        return x.to_vec();
    }
    match how {
        Stretch::Voice | Stretch::Tape => laid(x, curve, rate, 0..out, 0..frames, 0.04),
        Stretch::Beats => cut(x, curve, rate, out),
        Stretch::Any => spectral(x, curve, rate, out),
    }
}

/// Drums: each hit is laid where it belongs just as it is, and only what rings after it is
/// drawn out or cut short. Nothing of the next hit is heard before it.
fn cut(x: &[f32], curve: &[(f64, f64)], rate: f64, out: usize) -> Vec<f32> {
    let frames = x.len() / 2;
    let back: Vec<(f64, f64)> = curve.iter().map(|p| (p.1, p.0)).collect();
    // Hits are found to about a hundredth of a second: a little before each, to be sure of it.
    let mut hits: Vec<f64> = vec![0.0];
    hits.extend(starts(x, rate).into_iter().filter(|h| *h > 0.02));
    let edge = (0.002 * rate) as usize;
    let mut y = vec![0f32; out * 2];
    for (i, h) in hits.iter().enumerate() {
        let next = hits.get(i + 1);
        let from = (along(&back, *h).max(0.0) * rate).round() as usize;
        let to = next.map_or(out, |n| (along(&back, *n).max(0.0) * rate).round() as usize).min(out);
        if to <= from {
            continue;
        }
        let room = next.map_or(f64::MAX, |n| n - h);
        let there = (to - from) as f64 / rate;
        // The hit itself, untouched, then the rest along the curve.
        let whole = 0.05f64.min(room * 0.6).min(there * 0.6);
        let end = next.copied().unwrap_or(frames as f64 / rate);
        let o0 = from as f64 / rate;
        let line = [(o0, *h), (o0 + whole, h + whole), (to as f64 / rate, end.max(h + whole + 1e-4))];
        let limits = (h * rate) as usize..((end * rate) as usize).min(frames);
        let long = (to + edge).min(out);
        let bit = laid(x, &line, rate, from..long, limits, 0.024);
        for (k, f) in bit.chunks_exact(2).enumerate() {
            let at = from + k;
            let mut g = 1.0f32;
            if i > 0 && k < edge {
                g *= k as f32 / edge as f32;
            }
            if at >= to {
                g *= 1.0 - (at - to) as f32 / edge as f32;
            }
            y[2 * at] += f[0] * g;
            y[2 * at + 1] += f[1] * g;
        }
    }
    y
}

/// Where hits begin, in seconds, to a millisecond.
pub fn starts(x: &[f32], rate: f64) -> Vec<f64> {
    crate::edit::onsets(x, rate).into_iter().map(|t| sharpest(x, t, rate)).collect()
}

/// The sharpest rise within about a hundredth of a second of a moment.
pub fn sharpest(x: &[f32], t: f64, rate: f64) -> f64 {
    let step = (0.001 * rate) as usize;
    let loud = |i: usize| x[2 * i..(2 * (i + step)).min(x.len())].iter().map(|v| v * v).sum::<f32>();
    let at = (t * rate) as usize;
    let (lo, hi) = (at.saturating_sub(12 * step), (at + 12 * step).min((x.len() / 2).saturating_sub(2 * step)));
    let rise = (lo..hi).step_by(step).map(|i| (loud(i + step) - loud(i), i));
    let best = rise.fold((0.0, at), |a, b| if b.0 > a.0 { b } else { a });
    best.1 as f64 / rate
}

/// Windows of the sound laid half over each other, each from where it best carries on the last
/// (WSOLA). `want`: the frames wanted; `limits`: the frames of the sound that may be used.
fn laid(
    x: &[f32],
    curve: &[(f64, f64)],
    rate: f64,
    want: std::ops::Range<usize>,
    limits: std::ops::Range<usize>,
    window: f64,
) -> Vec<f32> {
    let n = want.len();
    let mut out = vec![0f32; n * 2];
    let win = (((window * rate) as usize).max(64) & !1).min(limits.len().max(2) & !1);
    let hop = win / 2;
    if hop < 16 {
        // Too little to lay: it's played as it is.
        for (k, f) in out.chunks_exact_mut(2).enumerate().take(limits.len()) {
            f.copy_from_slice(&x[2 * (limits.start + k)..2 * (limits.start + k) + 2]);
        }
        return out;
    }
    let seek = (window * 0.3 * rate) as usize;
    let shape: Vec<f32> =
        (0..win).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * (i as f32 + 0.5) / win as f32).cos()).collect();
    let mut norm = vec![0f32; n];
    let last = limits.end - win;
    let mut carries: Option<usize> = None;
    let mut o = 0;
    while o < n {
        let ideal = (along(curve, (want.start + o) as f64 / rate) * rate).max(0.0) as usize;
        let ideal = ideal.clamp(limits.start, last);
        let start = match carries {
            None => ideal,
            Some(p) if p.abs_diff(ideal) <= 2 => p.min(last),
            Some(p) => {
                let (lo, hi) = (ideal.saturating_sub(seek).max(limits.start), (ideal + seek).min(last));
                let cmp = hop.min(limits.end.saturating_sub(p));
                let score = |s: usize, by: usize| {
                    let (mut c, mut e) = (0f32, 1e-9f32);
                    for k in (0..cmp).step_by(by) {
                        let (a, b) = (&x[2 * (p + k)..2 * (p + k) + 2], &x[2 * (s + k)..2 * (s + k) + 2]);
                        c += a[0] * b[0] + a[1] * b[1];
                        e += b[0] * b[0] + b[1] * b[1];
                    }
                    c / e.sqrt()
                };
                // Roughly, then to the frame.
                let best = |it: &mut dyn Iterator<Item = usize>, by| {
                    it.map(|s| (score(s, by), s)).fold((f32::MIN, ideal), |a, b| if b.0 > a.0 { b } else { a }).1
                };
                let near = best(&mut (lo..=hi).step_by(4), 4);
                best(&mut (near.saturating_sub(4).max(lo)..=(near + 4).min(hi)), 2)
            }
        };
        for (k, w) in shape.iter().enumerate().take(win.min(n - o)) {
            // The first has nothing to fade in over.
            let w = if o == 0 && k < hop { 1.0 } else { *w };
            out[2 * (o + k)] += x[2 * (start + k)] * w;
            out[2 * (o + k) + 1] += x[2 * (start + k) + 1] * w;
            norm[o + k] += w;
        }
        carries = Some(start + hop);
        o += hop;
    }
    for (f, w) in out.chunks_exact_mut(2).zip(&norm) {
        if *w > 1e-3 {
            f[0] /= w;
            f[1] /= w;
        }
    }
    out
}

type C = Complex<f32>;

/// Anything at all, by its spectrum (a phase vocoder): each peak carries on turning at its own
/// pace and takes what's round it along, left and right together. Hits are let through whole.
fn spectral(x: &[f32], curve: &[(f64, f64)], rate: f64, out: usize) -> Vec<f32> {
    let n = if rate > 60000.0 { 8192 } else { 4096 };
    let hop = n / 4;
    let (half, frames) = (n / 2, x.len() / 2);
    let mut plan = rustfft::FftPlanner::<f32>::new();
    let (there, back) = (plan.plan_fft_forward(n), plan.plan_fft_inverse(n));
    let shape: Vec<f32> = (0..n).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n as f32).cos()).collect();
    let (curve, hits) = easy(curve, &starts(x, rate));
    // Left and right in one go, as the two halves of a complex signal.
    let mut buf = vec![C::default(); n];
    // `within`: the frames it may hear.
    let look = |at: i64, within: &std::ops::Range<i64>, buf: &mut [C], to: &mut [[C; 2]]| {
        for (k, (b, w)) in buf.iter_mut().zip(&shape).enumerate() {
            let i = at + k as i64;
            *b = if within.contains(&i) {
                C::new(x[2 * i as usize] * w, x[2 * i as usize + 1] * w)
            } else {
                C::default()
            };
        }
        there.process(buf);
        for (k, t) in to.iter_mut().enumerate() {
            let (a, b) = (buf[k], buf[(n - k) % n].conj());
            let d = a - b;
            *t = [(a + b) * 0.5, C::new(d.im, -d.re) * 0.5];
        }
    };
    let mut now = vec![[C::default(); 2]; half + 1];
    let mut was = now.clone();
    let mut last = now.clone();
    let mut loud = vec![0f32; half + 1];
    let mut peaks: Vec<usize> = Vec::new();
    let mut y = vec![0f32; out * 2];
    let mut deep = vec![0f32; out];
    let level = 1.0 / n as f32;
    let mut first = true;
    let mut o = -(half as i64);
    while o < out as i64 {
        let mid = (o + half as i64) as f64 / rate;
        let s = along(&curve, mid);
        let at = (s * rate).round() as i64 - half as i64;
        let whole = first || letting(&curve, mid);
        // Where it doesn't, a hit is out of place: only the frames that let it through hear it.
        let mut within = 0..frames as i64;
        if !whole {
            let i = hits.partition_point(|h| h.0 <= mid);
            let edge = |h: &(f64, f64)| ((h.1 - 0.001) * rate) as i64;
            within.start = i.checked_sub(1).map_or(0, |i| edge(&hits[i]));
            within.end = hits.get(i).map_or(within.end, edge);
        }
        // As it is, where it goes at its own pace.
        look(at, &within, &mut buf, &mut now);
        if !whole {
            look(at - hop as i64, &within, &mut buf, &mut was);
            for (l, c) in loud.iter_mut().zip(&now) {
                *l = c[0].norm_sqr() + c[1].norm_sqr();
            }
            peaks.clear();
            peaks.extend((0..=half).filter(|k| {
                let l = loud[*k];
                l > 0.0
                    && (k.saturating_sub(2)..=(k + 2).min(half))
                        .all(|j| j == *k || loud[j] < l || (loud[j] == l && j > *k))
            }));
            let mut from = 0;
            for (i, p) in peaks.iter().enumerate() {
                // As far as the quietest bin before the next.
                let to = match peaks.get(i + 1) {
                    Some(q) => (*p..*q).min_by(|a, b| loud[*a].total_cmp(&loud[*b])).unwrap_or(*p).max(*p) + 1,
                    None => half + 1,
                };
                let turned = now[*p][0] * was[*p][0].conj() + now[*p][1] * was[*p][1].conj();
                let on = last[*p][0] * now[*p][0].conj() + last[*p][1] * now[*p][1].conj();
                let t = turned * on;
                let size = t.norm();
                let turn = if size > 1e-30 { t / size } else { C::new(1.0, 0.0) };
                for c in &mut now[from..to] {
                    c[0] *= turn;
                    c[1] *= turn;
                }
                from = to;
            }
        }
        first = false;
        last.copy_from_slice(&now);
        for k in 0..=half {
            let i = C::new(0.0, 1.0);
            buf[k] = now[k][0] + now[k][1] * i;
            if k > 0 && k < half {
                buf[n - k] = now[k][0].conj() + now[k][1].conj() * i;
            }
        }
        back.process(&mut buf);
        for (k, (b, w)) in buf.iter().zip(&shape).enumerate() {
            let i = o + k as i64;
            if i >= 0 && (i as usize) < out {
                y[2 * i as usize] += b.re * w * level;
                y[2 * i as usize + 1] += b.im * w * level;
                if within.contains(&(at + k as i64)) || at + k as i64 >= frames as i64 {
                    deep[i as usize] += w * w;
                }
            }
        }
        o += hop as i64;
    }
    // Windows on the way in and out, four deep but where a frame was kept from hearing a hit.
    for (f, d) in y.chunks_exact_mut(2).zip(&deep) {
        let g = 1.0 / d.max(0.2);
        f[0] *= g;
        f[1] *= g;
    }
    y
}

/// Whether a moment is in a stretch let through at its own pace.
fn letting(curve: &[(f64, f64)], x: f64) -> bool {
    let i = curve.partition_point(|p| p.0 <= x).clamp(1, curve.len() - 1);
    let (a, b) = (curve[i - 1], curve[i]);
    ((b.1 - a.1) - (b.0 - a.0)).abs() < 1e-6
}

type Curve = Vec<(f64, f64)>;

/// A curve that goes at the sound's own pace through each hit, and makes up for it after. With
/// it, when each hit let through is heard, and where it is.
fn easy(curve: &[(f64, f64)], hits: &[f64]) -> (Curve, Curve) {
    let back: Vec<(f64, f64)> = curve.iter().map(|p| (p.1, p.0)).collect();
    let mut zones: Vec<((f64, f64), (f64, f64))> = vec![];
    let mut through = vec![];
    for (i, h) in hits.iter().enumerate() {
        let o = along(&back, *h);
        let room = hits.get(i + 1).map_or(1.0, |n| (n - h).min(along(&back, *n) - o));
        let (before, after) = (0.02f64.min(room * 0.2), 0.06f64.min(room * 0.5));
        let zone = ((o - before, h - before), (o + after, h + after));
        if o > before && zones.last().is_none_or(|z| z.1.0 < zone.0.0 && z.1.1 < zone.0.1) {
            zones.push(zone);
            through.push((o, *h));
        }
    }
    let inside =
        |p: &(f64, f64)| zones.iter().any(|z| (p.0 >= z.0.0 && p.0 <= z.1.0) || (p.1 >= z.0.1 && p.1 <= z.1.1));
    let mut v: Vec<(f64, f64)> = curve.iter().copied().filter(|p| !inside(p)).collect();
    v.extend(zones.iter().flat_map(|z| [z.0, z.1]));
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    // Never backwards, should a pin and a hit disagree.
    let mut kept: Vec<(f64, f64)> = vec![];
    for p in v {
        if kept.last().is_none_or(|k| p.0 > k.0 + 1e-6 && p.1 > k.1) {
            kept.push(p);
        }
    }
    if kept.len() < 2 { (curve.to_vec(), vec![]) } else { (kept, through) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Kind;

    const R: f64 = 48000.0;

    fn part(warp: f64, pins: &[(f64, f64)]) -> AudioPart {
        AudioPart {
            warp: Some(warp),
            pins: pins.iter().map(|p| Pin { at: p.0, beat: p.1 }).collect(),
            ..Default::default()
        }
    }

    fn tones(hz: &[f64], secs: f64) -> Vec<f32> {
        (0..(secs * R) as usize)
            .flat_map(|i| {
                let v: f64 = hz.iter().map(|h| (i as f64 / R * h * std::f64::consts::TAU).sin()).sum();
                let v = (v * 0.4 / hz.len() as f64) as f32;
                [v, v * 0.5]
            })
            .collect()
    }

    /// How much of a tone there is.
    fn of(x: &[f32], hz: f64) -> f64 {
        let (mut a, mut b) = (0f64, 0f64);
        let n = x.len() / 2;
        for i in 0..n {
            let w = 0.5 - 0.5 * (i as f64 / n as f64 * std::f64::consts::TAU).cos();
            let t = i as f64 / R * hz * std::f64::consts::TAU;
            a += x[2 * i] as f64 * w * t.cos();
            b += x[2 * i] as f64 * w * t.sin();
        }
        (a * a + b * b).sqrt() * 4.0 / n as f64
    }

    #[test]
    fn pins_say_where_beats_are() {
        let p = part(120.0, &[]);
        assert!((beat_of(&p, 1.5) - 3.0).abs() < 1e-9 && (secs_of(&p, 3.0) - 1.5).abs() < 1e-9);
        let p = part(120.0, &[(0.5, 0.0), (1.5, 4.0), (3.5, 8.0)]);
        for (s, b) in [(0.5, 0.0), (1.0, 2.0), (1.5, 4.0), (2.5, 6.0), (3.5, 8.0), (4.5, 10.0), (0.0, -2.0)] {
            assert!((beat_of(&p, s) - b).abs() < 1e-9, "{s}: {}", beat_of(&p, s));
            assert!((secs_of(&p, b) - s).abs() < 1e-9);
        }
    }

    #[test]
    fn every_way_keeps_the_pitch() {
        let x = tones(&[220.0], 2.0);
        for how in [Stretch::Any, Stretch::Voice, Stretch::Beats] {
            for long in [0.6, 1.0 / 1.05, 1.3, 2.0] {
                let y = stretch(&x, &[(0.0, 0.0), (2.0 * long, 2.0)], how, R);
                assert_eq!(y.len() / 2, (2.0 * long * R).round() as usize);
                let mid = &y[9600..y.len() - 9600];
                let got = of(mid, 220.0);
                assert!((got - 0.4).abs() < 0.03, "{how:?} by {long}: {got}");
                let right: Vec<f32> = mid.chunks(2).flat_map(|f| [f[1], f[0]]).collect();
                assert!((of(&right, 220.0) - 0.2).abs() < 0.02, "left and right stay as they were");
            }
        }
    }

    #[test]
    fn a_chord_stays_a_chord() {
        let notes = [220.0, 277.18, 329.63, 440.0, 1174.0];
        let y = stretch(&tones(&notes, 3.0), &[(0.0, 0.0), (4.5, 3.0)], Stretch::Any, R);
        let mid = &y[48000..y.len() - 48000];
        for n in notes {
            let got = of(mid, n);
            assert!((got - 0.08).abs() < 0.012, "{n}: {got}");
        }
        // And it doesn't waver.
        let loud = |c: &[f32]| (c.iter().map(|v| v * v).sum::<f32>() / c.len() as f32).sqrt();
        let l: Vec<f32> = mid.chunks_exact(19200).map(loud).collect();
        let (lo, hi) = l.iter().fold((f32::MAX, 0f32), |a, b| (a.0.min(*b), a.1.max(*b)));
        assert!(hi / lo < 1.3, "{lo} to {hi}");
    }

    /// Hits every half second: a sharp crack with a ring after it.
    fn hits() -> Vec<f32> {
        let mut x = vec![0f32; 2 * (2.0 * R) as usize];
        for h in 0..4 {
            for i in 0..14400 {
                let v = 0.8 * (-(i as f32) / 2000.0).exp() * (i as f32 * 0.09 + 1.5).sin();
                let at = 2 * (2400 + h * 24000 + i);
                x[at] = v;
                x[at + 1] = v;
            }
        }
        x
    }

    #[test]
    fn hits_stay_sharp_and_land_on_time() {
        let x = hits();
        for (how, slack) in [(Stretch::Beats, 0.002), (Stretch::Any, 0.004)] {
            for long in [0.75, 1.4] {
                let y = stretch(&x, &[(0.0, 0.0), (2.0 * long, 2.0)], how, R);
                for h in 0..4 {
                    let at = ((0.05 + 0.5 * h as f64) * long * R) as usize;
                    let near = |a: f64, b: f64| {
                        let (a, b) = ((at as f64 + a * R) as usize, (at as f64 + b * R) as usize);
                        y[2 * a..2 * b].iter().fold(0f32, |m, v| m.max(v.abs()))
                    };
                    assert!(near(-slack, 0.006) > 0.65, "{how:?} by {long}, hit {h}: {}", near(-slack, 0.006));
                    let before = near(-0.02, -slack);
                    assert!(before < 0.12, "{how:?} by {long}, hit {h}: {before} heard before it");
                }
            }
        }
    }

    #[test]
    fn a_copy_bends_with_the_tempo() {
        let mut s = Set { tempo: 60.0, ..Set::default() };
        s.tempo_changes = vec![crate::model::TempoChange { beat: 4.0, bpm: 120.0, smooth: false }];
        let t = s.add_track_of("Audio", Kind::Audio, crate::model::Instrument::kit());
        let c = s.add_clip(t, 2.0, 8.0).unwrap();
        s.clip_mut(c).unwrap().audio = Some(AudioPart { offset: 1.0, ..part(60.0, &[]) });
        let clip = s.clip(c).unwrap().1;
        let p = clip.audio.as_ref().unwrap();
        let l = lie(&s, clip.start, clip.length, clip, p);
        assert!(matches!(l, Lie::Along(..)));
        let j = job(p, l, 20.0);
        // The clip begins a second in; two beats on, the tempo doubles.
        assert!((lead(p, 60.0) - 1.0).abs() < 1e-9);
        for (out, src) in [(1.0, 1.0), (3.0, 3.0), (4.0, 5.0)] {
            assert!((along(&j.curve, out) - src).abs() < 1e-6, "{out}: {}", along(&j.curve, out));
        }
    }
}
