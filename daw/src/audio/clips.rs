// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! What a track plays from, in the song and in the grid; and recordings, stretched to the song's speed.

use super::*;

/// The clip after this one in the grid, as `go` says: the scenes' order, on the same track.
pub(super) fn follow(set: &Set, t: &Track, now: &crate::model::Slot, go: Go, run: f64, roll: u64) -> On {
    // By where their scenes are: a handful, so counting is quick enough.
    let at = |scene| set.scene_at(scene).unwrap_or(usize::MAX);
    let here = at(now.scene);
    let others = t.slots.iter().map(|s| (at(s.scene), s.clip.id));
    let first = || others.clone().min();
    let last = || others.clone().max();
    let to = match go {
        Go::Again => Some((here, now.clip.id)),
        Go::Stop => None,
        Go::First => first(),
        Go::Next => others.clone().filter(|o| o.0 > here).min().or_else(first),
        Go::Previous => others.clone().filter(|o| o.0 < here).max().or_else(last),
        Go::Random => {
            let n = t.slots.len().saturating_sub(1).max(1);
            others.clone().filter(|o| o.1 != now.clip.id).nth((roll >> 8) as usize % n).or(Some((here, now.clip.id)))
        }
    };
    to.map_or(On::Nothing, |(_, clip)| On::Clip { clip, since: run })
}

/// What a track plays from: its clips on the timeline or one from the grid, each with where it
/// starts (in the song's beats) and how long it lasts.
pub(super) fn playing<'a>(
    set: &'a Set,
    track: &'a Track,
    on: On,
    lead: f64,
) -> impl Iterator<Item = (&'a Clip, f64, f64)> + Clone + use<'a> {
    let song = if on == On::Song { &track.clips[..] } else { &[] };
    let one = match on {
        On::Clip { clip, since } => set.slot(clip).map(|(_, s)| {
            let c = &s.clip;
            (c, since - lead, if c.looped.is_some() { f64::INFINITY } else { c.length })
        }),
        _ => None,
    };
    song.iter().filter(|c| !c.mute).map(|c| (c, c.start, c.length)).chain(one)
}

/// Seconds from `a` (which may be before the song's start) to `b0`, at `secs0`.
pub(super) fn time_between(set: &Set, a: f64, b0: f64, secs0: f64) -> f64 {
    if a >= 0.0 { secs0 - time::seconds(set, a) } else { (b0 - a) * 60.0 / time::tempo_at(set, b0) }
}

/// A block's place in the song.
#[derive(Clone, Copy)]
pub(super) struct Span {
    pub(super) b0: f64,
    pub(super) per_frame: f64,
    pub(super) n: usize,
    pub(super) rate: f64,
}

/// Whether one clip carries straight on from another: a recording cut in two, and left so.
pub(super) fn carries_on(set: &Set, a: (&Clip, f64, f64), b: (&Clip, f64, f64)) -> bool {
    let (Some(p), Some(q)) = (&a.0.audio, &b.0.audio) else { return false };
    let alike = p.sound == q.sound
        && (p.gain, p.reverse, p.warp, p.transpose) == (q.gain, q.reverse, q.warp, q.transpose)
        && p.stretch == q.stretch
        && p.pins == q.pins;
    alike
        && match (&a.0.looped, &b.0.looped) {
            (None, None) => (stretch::sound_at(set, a.0, p, a.2) - q.offset).abs() < 1e-5,
            (Some(l), Some(m)) => {
                (l.start, l.end, p.offset) == (m.start, m.end, q.offset)
                    && ((a.0.content_at(a.2) - m.from).abs() < 1e-6 || (l.end - m.from).abs() < 1e-6)
            }
            _ => false,
        }
}

/// How long the ends of a cut recording are softened over, in frames; and how long one take gives
/// way to another.
pub(super) const SEAM: f64 = 96.0;

pub(super) const TAKE_SEAM: f64 = 480.0;

/// Mix a track's audio clips for one block into `buf`.
#[allow(clippy::too_many_arguments)]
pub(super) fn play_audio<'a>(
    set: &Set,
    clips: impl Iterator<Item = (&'a Clip, f64, f64)> + Clone,
    pool: &Pool,
    at: Span,
    buf: &mut [f32],
) {
    let Span { b0, per_frame, n, rate } = at;
    let b1 = b0 + n as f64 * per_frame;
    let secs0 = time::seconds(set, b0);
    for (clip, start, length) in clips.clone() {
        let Some(part) = &clip.audio else { continue };
        if start >= b1 || start + length + TAKE_SEAM * per_frame <= b0 {
            continue;
        }
        let Some(sound) = pool.sounds.get(&part.sound) else { continue };
        // Its edges. Where it's been cut it begins and ends without a click, unless the clip beside
        // it carries straight on. From one take to another, the first sounds on for a moment under
        // the second.
        let end = start + length;
        let takes = |c: &Clip| c.takes.len() > 1 && c.looped.is_none();
        let seam = per_frame * SEAM;
        let (mut soft_in, mut soft_out, mut tail) = (seam, seam, 0.0);
        if (start - b0).abs() < (n as f64 + TAKE_SEAM) * per_frame {
            let from = if part.reverse { sound.frames as f64 / rate - part.offset } else { part.offset };
            let before = clips.clone().find(|o| o.0.audio.is_some() && (o.1 + o.2 - start).abs() < 1e-6);
            match before {
                Some(o) if carries_on(set, o, (clip, start, length)) => soft_in = 0.0,
                Some(o) if takes(o.0) && takes(clip) => soft_in = per_frame * TAKE_SEAM,
                // A sound from its very beginning starts as it was made to.
                _ if from < 1e-4 => soft_in = 0.0,
                _ => {}
            }
        }
        if (end - b0).abs() < (n as f64 + TAKE_SEAM) * per_frame {
            let after = clips.clone().find(|o| o.0.audio.is_some() && (o.1 - end).abs() < 1e-6);
            match after {
                Some(o) if carries_on(set, (clip, start, length), o) => soft_out = 0.0,
                Some(o) if takes(o.0) && takes(clip) => tail = per_frame * TAKE_SEAM,
                _ => {}
            }
        }
        if end + tail <= b0 {
            continue;
        }
        let quarter = |x: f64| (x.clamp(0.0, 1.0) as f32 * std::f32::consts::FRAC_PI_2).sin();
        let of = |bpm: f64, beats: f64| beats * 60.0 / bpm;
        for pass in clip.passes_for(length + tail, (b0 - start).max(0.0), b1 - start) {
            // Where in which audio, and how fast through it.
            let into = pass.from + b0 - (start + pass.at);
            let (audio, pos0, step): (&crate::pool::Audio, f64, f64) = if part.warp.is_some() {
                // Counted in the sound's own beats, so it's in time whatever the tempo does.
                let own = |b: f64| {
                    let first = stretch::beat_of(part, part.offset);
                    if part.reverse { first - b } else { first + b }
                };
                let way = |f: &dyn Fn(f64) -> f64| {
                    let (a, b) = (f(into) * rate, f(into + n as f64 * per_frame) * rate);
                    (if part.reverse { a - 1.0 } else { a }, (b - a) / n as f64)
                };
                let lie = stretch::lie(set, start, length, clip, part);
                let made = |lie| pool.variants.get(&stretch::key(part, lie));
                let copy = if stretch::plain(part, lie) {
                    None
                } else {
                    match (made(lie), lie) {
                        (Some(a), _) => Some((a, lie)),
                        // A square is made at the song's first tempo.
                        (None, Lie::At(_)) => made(Lie::At(set.tempo)).map(|a| (a, Lie::At(set.tempo))),
                        _ => None,
                    }
                };
                match copy {
                    Some((a, Lie::At(bpm))) => {
                        let first = stretch::beat_of(part, 0.0);
                        let (p, s) = way(&|b| (own(b) - first) * 60.0 / bpm);
                        (a.as_ref(), p, s)
                    }
                    Some((a, Lie::Along(_, from))) => {
                        let lead = stretch::lead(part, time::tempo_at(set, from));
                        (a.as_ref(), (lead + time_between(set, from, b0, secs0)) * rate, 1.0)
                    }
                    // As a tape would, till it's made: in time, but the pitch moves.
                    None => {
                        let (p, s) = way(&|b| stretch::secs_of(part, own(b)));
                        (sound.as_ref(), p, s)
                    }
                }
            } else {
                let speed = 2f64.powf(part.transpose as f64 / 12.0);
                let elapsed =
                    time_between(set, start + pass.at, b0, secs0) + of(time::tempo_at(set, start + pass.at), pass.from);
                if part.reverse {
                    (sound.as_ref(), (part.offset - elapsed * speed) * rate - 1.0, -speed)
                } else {
                    (sound.as_ref(), (part.offset + elapsed * speed) * rate, speed)
                }
            };
            let g = db(part.gain);
            // Where clips on the track overlap, they crossfade (equal power) over the overlap.
            let (mut xin, mut xout) = (0.0f64, 0.0f64);
            for (o, o_start, o_length) in clips.clone() {
                if o.id == clip.id || o.audio.is_none() {
                    continue;
                }
                let o_end = o_start + o_length;
                if o_start < start && o_end > start {
                    xin = xin.max(o_end.min(end) - start);
                }
                if o_start > start && o_start < end {
                    xout = xout.max(end - o_start);
                }
            }
            // Each time round begins and ends without a click.
            let (p0, p1) = (start + pass.at, start + pass.at + pass.to - pass.from);
            for i in 0..n {
                let b = b0 + i as f64 * per_frame;
                if b < p0 || b >= p1.min(end + tail) {
                    continue;
                }
                let mut fade = 1.0f32;
                if pass.at > 0.0 {
                    fade *= ((b - p0) / seam).min(1.0) as f32;
                }
                if p1 < end - 1e-6 {
                    fade *= ((p1 - b) / seam).min(1.0) as f32;
                }
                if part.fade_in > 0.0 && b - start < part.fade_in {
                    fade *= ((b - start) / part.fade_in) as f32;
                }
                if part.fade_out > 0.0 && end - b < part.fade_out {
                    fade *= ((end - b) / part.fade_out) as f32;
                }
                if xin > 0.0 && b - start < xin {
                    fade *= (((b - start) / xin) as f32 * std::f32::consts::FRAC_PI_2).sin();
                }
                if xout > 0.0 && end - b < xout {
                    fade *= (((end - b) / xout) as f32 * std::f32::consts::FRAC_PI_2).sin();
                }
                if soft_in > 0.0 && part.fade_in <= 0.0 && xin <= 0.0 && b - start < soft_in {
                    fade *= quarter((b - start) / soft_in);
                }
                if tail > 0.0 {
                    if b >= end {
                        fade *= quarter(1.0 - (b - end) / tail);
                    }
                } else if soft_out > 0.0 && part.fade_out <= 0.0 && xout <= 0.0 && end - b < soft_out {
                    fade *= quarter((end - b) / soft_out);
                }
                let (l, r) = audio.at(pos0 + i as f64 * step);
                buf[2 * i] += l * g * fade;
                buf[2 * i + 1] += r * g * fade;
            }
        }
    }
}

/// The stretched copies a set's warped clips want that the pool hasn't got.
pub fn wanted_variants(set: &Set, pool: &Pool) -> Vec<stretch::Job> {
    let mut v: Vec<stretch::Job> = Vec::new();
    for t in &set.tracks {
        let placed = t.clips.iter().map(|c| (c, stretch::lie as fn(_, _, _, _, _) -> _));
        let squares = t.slots.iter().map(|s| (&s.clip, at_first as fn(_, _, _, _, _) -> _));
        for (c, lie) in placed.chain(squares) {
            let Some(p) = &c.audio else { continue };
            let Some(sound) = pool.sounds.get(&p.sound) else { continue };
            let lie: Lie = lie(set, c.start, c.length, c, p);
            if stretch::plain(p, lie) {
                continue;
            }
            let key = stretch::key(p, lie);
            if !pool.variants.contains_key(&key) && !v.iter().any(|j| j.key == key) {
                v.push(stretch::job(p, lie, sound.frames as f64 / pool.rate.max(1.0)));
            }
        }
    }
    v
}

/// How a square lies: at the song's first tempo, wherever it's started.
pub(super) fn at_first<'a>(set: &'a Set, _: f64, _: f64, _: &Clip, _: &crate::model::AudioPart) -> Lie<'a> {
    Lie::At(set.tempo)
}

/// Make the variants a set wants, now.
pub fn fill_variants(set: &Set, pool: &mut Pool) {
    for j in wanted_variants(set, pool) {
        if let Some(src) = pool.sounds.get(&j.key.sound).cloned() {
            pool.variants.insert(j.key, Arc::new(crate::pool::make_variant(&src, &j, pool.rate)));
        }
    }
}
