// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Recordings: laid on the timeline, pinned to beats, their takes, and what's been played.

use std::sync::Arc;

use super::{split, thin};
use crate::instrument::Expression;
use crate::model::{AudioPart, Clip, Note, Pin, Point, Set, Take, TempoChange, Touch};
use crate::time;

/// Pin a moment of a sound to the beat it falls on now, so nothing moves till it's dragged. The
/// clip's beginning is pinned with the first one: it stays where it is.
pub fn pin(part: &mut AudioPart, secs: f64, tempo: f64) {
    if part.warp.is_none() {
        part.warp = Some(tempo);
    }
    let (first, here) = (part.offset, crate::stretch::beat_of(part, secs));
    if part.pins.is_empty() && (secs - first).abs() > 0.01 {
        part.pins.push(Pin { at: first, beat: crate::stretch::beat_of(part, first) });
    }
    if part.pins.iter().any(|p| (p.at - secs).abs() < 0.01) {
        return;
    }
    part.pins.push(Pin { at: secs, beat: here });
    part.pins.sort_by(|a, b| a.at.total_cmp(&b.at));
}

/// Move a pin to another beat, never past the ones beside it.
pub fn move_pin(part: &mut AudioPart, i: usize, beat: f64) {
    if i >= part.pins.len() {
        return;
    }
    let lo = if i > 0 { part.pins[i - 1].beat + 0.05 } else { f64::MIN };
    let hi = part.pins.get(i + 1).map_or(f64::MAX, |p| p.beat - 0.05);
    part.pins[i].beat = beat.min(hi).max(lo);
}

/// The beats found in a clip's sound, pinned: one a bar, from the first that begins a bar. The
/// clip moves on just enough for its bars to be the song's.
pub fn pin_beats(set: &mut Set, clip: u64, found: &crate::tempo::Beats) -> bool {
    let Some((track, c)) = set.clip(clip) else { return false };
    let (track, start) = (track.id, c.start);
    let Some(part) = &c.audio else { return false };
    let bar = time::bar_of(set, start).2;
    let every = (bar.round() as usize).max(1);
    let mut pins: Vec<Pin> = found
        .at
        .iter()
        .enumerate()
        .skip(found.first)
        .step_by(every)
        .map(|(i, t)| Pin { at: *t, beat: i as f64 - found.first as f64 })
        .collect();
    // And the last there is, so the end's in time as well.
    if let Some(t) = found.at.last().filter(|t| pins.last().is_some_and(|p| **t > p.at + 0.01)) {
        pins.push(Pin { at: *t, beat: (found.at.len() - 1) as f64 - found.first as f64 });
    }
    if pins.len() < 2 {
        return false;
    }
    let ends = crate::stretch::sound_at(set, c, part, c.extent());
    let (a, b) = (pins[0], pins[pins.len() - 1]);
    let mut part = part.clone();
    part.warp = Some((b.beat - a.beat) * 60.0 / (b.at - a.at));
    part.pins = pins;
    // The beats before its first bar go before one of the song's.
    let own = crate::stretch::beat_of(&part, part.offset);
    let (_, bar_start, len) = time::bar_of(set, start);
    let bars = ((start - own - bar_start) / len - 1e-6).ceil();
    let to = bar_start + bars * len + own;
    let long = (crate::stretch::beat_of(&part, ends) - own).abs().max(0.25);
    let Some(c) = set.track_mut(track).and_then(|t| t.clips.iter_mut().find(|c| c.id == clip)) else {
        return false;
    };
    c.start = to.max(0.0);
    c.length = long;
    c.looped = None;
    c.audio = Some(part);
    true
}

/// The song's tempo, made to follow a clip's own: a step at each pin it plays, and as it was
/// after. The clip then plays just as it was recorded.
pub fn follow_clip(set: &mut Set, clip: u64) -> bool {
    let Some((_, c)) = set.clip(clip) else { return false };
    let Some(part) = c.audio.as_ref().filter(|p| p.pins.len() > 1 && !p.reverse) else { return false };
    let own = crate::stretch::beat_of(part, part.offset);
    let (from, to) = (c.start, c.start + c.length);
    let mut steps: Vec<TempoChange> = vec![];
    for (i, p) in part.pins.windows(2).enumerate() {
        let (a, b) = (from + p[0].beat - own, from + p[1].beat - own);
        if b <= from || a >= to {
            continue;
        }
        let bpm = (p[1].beat - p[0].beat) * 60.0 / (p[1].at - p[0].at);
        steps.push(TempoChange {
            beat: if i == 0 { from } else { a.max(from) },
            bpm: bpm.clamp(10.0, 999.0),
            smooth: false,
        });
    }
    if steps.is_empty() {
        return false;
    }
    if steps[0].beat < 1e-6 {
        set.tempo = steps.remove(0).bpm;
    }
    set.tempo_changes.retain(|t| t.beat < from - 1e-6 || t.beat > to + 1e-6);
    set.tempo_changes.extend(steps);
    set.tempo_changes.sort_by(|a, b| a.beat.total_cmp(&b.beat));
    true
}

/// Put a recording on an audio track where it was made (`from`, for `secs`). One longer than
/// once round the loop is a clip over the loop, with a take for each time round. `late`: how
/// many seconds after it was meant it was heard, so how far into it `from` is.
pub fn lay_recording(set: &mut Set, track: u64, sound: u64, from: f64, secs: f64, late: f64) -> Option<u64> {
    // It was played to the song, so it stays with the song if that's made faster or slower. (At this
    // speed, it's played just as it is.)
    let done = time::beat_at(set, time::seconds(set, from) + secs);
    let warp = time::steady(set, from, done).then(|| time::tempo_at(set, from));
    let part = |offset: f64| AudioPart {
        sound,
        offset: offset + late,
        gain: 0.0,
        fade_in: 0.0,
        fade_out: 0.0,
        reverse: false,
        warp,
        transpose: 0.0,
        ..Default::default()
    };
    let late = late.clamp(0.0, secs * 0.5);
    let secs = secs - late;
    let (ls, le) = (set.loop_start, set.loop_end);
    let end = time::beat_at(set, time::seconds(set, from) + secs);
    let first = time::seconds(set, le) - time::seconds(set, from);
    let round = time::seconds(set, le) - time::seconds(set, ls);
    if !(set.looping && from < le && round > 0.0 && secs > first + 0.01) {
        let c = set.add_clip(track, from, (end - from).max(0.25))?;
        let clip = set.clip_mut(c)?;
        clip.name = "Recording".into();
        clip.audio = Some(part(0.0));
        return Some(c);
    }
    let mut takes = Vec::new();
    if from <= ls + 1e-6 {
        takes.push(part(0.0));
    }
    // Stopped part-way round, the last isn't whole: the one before it is what's heard.
    let mut whole = takes.len().checked_sub(1);
    let mut at = first;
    while secs - at > round * 0.25 {
        if secs - at > round * 0.97 {
            whole = Some(takes.len());
        }
        takes.push(part(at));
        at += round;
    }
    let cut = whole.is_none_or(|w| w + 1 < takes.len());
    let c = set.add_clip(track, ls, le - ls)?;
    let clip = set.clip_mut(c)?;
    clip.name = "Recording".into();
    clip.audio = whole.and_then(|w| takes.get(w)).or(takes.last()).cloned();
    let last = takes.len();
    clip.takes = takes
        .into_iter()
        .enumerate()
        .map(|(k, a)| Take { name: take_name(k, cut && k + 1 == last), notes: vec![], audio: Some(a) })
        .collect();
    Some(c)
}

/// Something's been recorded again: this clip takes the place of the recordings it's over, and they're
/// takes of it, to go back to. (One that began later than it can't be, and goes.) `ours` says which
/// sounds are recordings: what else is there was put there to be played with. How many went, and how
/// many of those can be gone back to.
pub fn record_over(set: &mut Set, clip: u64, ours: impl Fn(u64) -> bool) -> (usize, usize) {
    let Some((track, new)) = set.clip(clip).map(|(t, c)| (t.id, c.clone())) else { return (0, 0) };
    let (from, to) = (new.start, new.start + new.length);
    let over = |c: &&Clip| {
        // A hair's overlap is only where one ends and the next begins; and what's silenced is let be.
        let shared = to.min(c.start + c.length) - from.max(c.start);
        c.id != clip && !c.mute && shared > 0.25 && c.audio.as_ref().is_some_and(|a| ours(a.sound))
    };
    let old: Vec<u64> = set.track(track).map_or(vec![], |t| t.clips.iter().filter(over).map(|c| c.id).collect());
    let mut takes: Vec<Take> = vec![];
    let (mut gone, mut kept) = (0, 0);
    for c in old {
        split(set, c, to);
        let mid = split(set, c, from).unwrap_or(c);
        let Some((_, m)) = set.clip(mid) else { continue };
        gone += 1;
        if m.start <= from + 1e-6 {
            kept += 1;
            match m.takes.is_empty() {
                true => takes.push(Take { name: String::new(), notes: vec![], audio: m.audio.clone() }),
                false => takes.extend(m.takes.iter().cloned()),
            }
        }
        if let Some(t) = set.track_mut(track) {
            t.clips.retain(|x| x.id != mid);
        }
    }
    if let Some(c) = set.clip_mut(clip).filter(|_| !takes.is_empty()) {
        match c.takes.is_empty() {
            true => takes.push(Take { name: String::new(), notes: vec![], audio: c.audio.clone() }),
            false => takes.append(&mut c.takes),
        }
        for (k, t) in takes.iter_mut().enumerate() {
            t.name = take_name(k, t.name.ends_with("(part)"));
        }
        c.takes = takes;
    }
    (gone, kept)
}

/// Recorded note starts and ends as notes, each with where it starts, and with the bends and
/// presses that were its own.
pub fn pair_notes(events: &[crate::audio::RecNote], end: f64) -> Vec<(f64, Note)> {
    use crate::audio::Played;
    struct Open {
        at: f64,
        note: Note,
        touch: Touch,
    }
    let mut open: Vec<Open> = Vec::new();
    let mut out = Vec::new();
    let mut close = |o: Open, end: f64| {
        let mut note = Note { length: (end - o.at).max(1.0 / 64.0), ..o.note };
        let mut touch = o.touch;
        for what in Expression::ALL {
            let p = touch.of_mut(what);
            thin(p, 0.01);
            // A finger that never moved says nothing.
            if p.iter().all(|x| x.value.abs() < 1e-3) {
                p.clear();
            }
        }
        if touch != Touch::default() {
            note.touch = Some(Arc::new(touch));
        }
        out.push((o.at, note));
    };
    for e in events {
        match e.what {
            Played::Note if e.on && e.velocity > 0.0 => open.push(Open {
                at: e.beat,
                note: Note { key: e.key, velocity: e.velocity, start: 0.0, ..Default::default() },
                touch: Touch::default(),
            }),
            Played::Note => {
                if let Some(i) = open.iter().position(|o| o.note.key == e.key) {
                    close(open.remove(i), e.beat);
                }
            }
            Played::Touch(what) => {
                if let Some(o) = open.iter_mut().rev().find(|o| o.note.key == e.key) {
                    o.touch.of_mut(what).push(Point { beat: e.beat - o.at, value: e.velocity, bend: 0.0 });
                }
            }
            Played::Moved(_) => {}
        }
    }
    for o in open {
        close(o, end);
    }
    out
}

/// Where sounds start in stereo audio (seconds): a rise in loudness well above what came
/// just before.
pub fn onsets(audio: &[f32], rate: f64) -> Vec<f64> {
    let hop = 512;
    let frames = audio.len() / 2;
    let energy: Vec<f32> = (0..frames / hop)
        .map(|h| audio[h * hop * 2..(h + 1) * hop * 2].iter().map(|x| x * x).sum::<f32>() / hop as f32)
        .collect();
    let peak = energy.iter().copied().fold(0.0, f32::max);
    let mut out = vec![];
    let mut last = -1.0f64;
    for h in 1..energy.len() {
        let before = energy[h.saturating_sub(8)..h].iter().sum::<f32>() / (h - h.saturating_sub(8)) as f32;
        let t = (h * hop) as f64 / rate;
        if energy[h] > before * 3.0 + peak * 0.01 && t - last > 0.1 {
            out.push(t);
            last = t;
        }
    }
    out
}

/// Play a clip's take `i` (the whole clip).
pub fn use_take(set: &mut Set, clip: u64, i: usize) {
    if let Some(c) = set.clip_mut(clip)
        && let Some(t) = c.takes.get(i).cloned()
    {
        c.notes = t.notes;
        if let Some(new) = t.audio {
            // What's been done to the one before is meant for this one, too.
            let was = c.audio.take().unwrap_or_else(|| new.clone());
            c.audio = Some(AudioPart {
                gain: was.gain,
                fade_in: was.fade_in,
                fade_out: was.fade_out,
                transpose: was.transpose,
                ..new
            });
        }
    }
}

/// Comp: the part of a clip from `from` to `to` (beats in the song) played from take `i`. The
/// clip is cut there, so the part becomes a clip of its own. Returns the part's id.
pub fn comp(set: &mut Set, clip: u64, i: usize, from: f64, to: f64) -> Option<u64> {
    let c = set.clip(clip)?.1.clone();
    let (from, to) = (from.max(c.start), to.min(c.start + c.length));
    if to <= from + 1e-6 || i >= c.takes.len() {
        return None;
    }
    split(set, clip, to);
    let mid = split(set, clip, from).unwrap_or(clip);
    use_take(set, mid, i);
    Some(mid)
}

/// What a take's called, and whether there's only part of it.
pub(super) fn take_name(k: usize, part: bool) -> String {
    format!("Take {}{}", k + 1, if part { " (part)" } else { "" })
}

/// Recorded notes from several times round the loop: one clip over the loop, each time round a
/// take, the last one playing; or the one before, if there is one and that was cut short. Returns
/// the clip's id.
pub fn add_takes(
    set: &mut Set,
    track: u64,
    passes: &[Vec<(f64, Note)>],
    start: f64,
    end: f64,
    cut: bool,
) -> Option<u64> {
    // A time round with nothing played in it was only waiting: it's no take.
    let mut takes: Vec<Take> = vec![];
    for (k, p) in passes.iter().enumerate() {
        let notes: Vec<Note> = p
            .iter()
            .filter(|(s, _)| *s >= start - 1e-6 && *s < end)
            .map(|(s, n)| Note { start: s - start, length: n.length.min(end - s), ..n.clone() })
            .collect();
        if !notes.is_empty() {
            let name = take_name(takes.len(), cut && k + 1 == passes.len());
            takes.push(Take { name, notes, audio: None });
        }
    }
    let part = takes.last()?.name.ends_with("(part)");
    let id = set.add_clip(track, start, (end - start).max(0.25))?;
    let c = set.clip_mut(id)?;
    c.name = "Recording".into();
    if takes.len() == 1 {
        // There's nothing to choose between.
        c.notes = takes.remove(0).notes;
        return Some(id);
    }
    c.takes = takes;
    let last = c.takes.len() - 1;
    use_take(set, id, if part { last - 1 } else { last });
    Some(id)
}

/// Put recorded notes on a track as a clip spanning whole bars round them. Returns its id.
pub fn add_recorded(set: &mut Set, track: u64, notes: &[(f64, Note)]) -> Option<u64> {
    if notes.is_empty() {
        return None;
    }
    let lo = notes.iter().map(|(s, _)| *s).fold(f64::MAX, f64::min).max(0.0);
    let hi = notes.iter().map(|(s, n)| s + n.length).fold(f64::MIN, f64::max);
    let (_, start, _) = time::bar_of(set, lo);
    let (_, end_bar, len) = time::bar_of(set, hi);
    let end = if (hi - end_bar).abs() < 1e-9 { end_bar } else { end_bar + len };
    let id = set.add_clip(track, start, (end - start).max(len))?;
    let c = set.clip_mut(id)?;
    c.name = "Recorded".into();
    c.notes = notes.iter().map(|(s, n)| Note { start: (s - start).max(0.0), ..n.clone() }).collect();
    Some(id)
}

/// Put recorded notes on a track that may have clips there already: what was played over a clip
/// goes into it, beside its own notes, and the rest into clips of their own between. So nothing
/// ends up lying on top of anything. Returns the clips they went into.
pub fn overdub(set: &mut Set, track: u64, notes: &[(f64, Note)]) -> Vec<u64> {
    let Some(t) = set.track(track) else { return vec![] };
    let mut spans: Vec<(f64, f64, u64)> =
        t.clips.iter().filter(|c| c.audio.is_none()).map(|c| (c.start, c.start + c.length, c.id)).collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut into = vec![];
    // The rest, by which gap between clips each starts in.
    let mut gaps: std::collections::BTreeMap<usize, Vec<(f64, Note)>> = Default::default();
    for (at, n) in notes {
        // A note played a hair early for a clip's first beat is meant for it.
        let over = spans.iter().find(|(a, b, _)| *at >= a - 0.06 && *at < b - 1e-6);
        let Some((a, b, id)) = over else {
            gaps.entry(spans.iter().filter(|s| s.0 <= *at).count()).or_default().push((*at, n.clone()));
            continue;
        };
        if let Some(c) = set.clip_mut(*id) {
            let start = c.content_at((at - a).max(0.0));
            // Played round a loop, it's in the loop.
            let end = c.looped.map_or(b - a, |l| l.end);
            c.notes.push(Note { start, length: n.length.min(end - start), ..n.clone() });
            if !into.contains(id) {
                into.push(*id);
            }
        }
    }
    for (i, notes) in gaps {
        let Some(id) = add_recorded(set, track, &notes) else { continue };
        // Whole bars, but not over its neighbours.
        let from = i.checked_sub(1).map_or(0.0, |k| spans[k].1);
        let to = spans.get(i).map_or(f64::MAX, |s| s.0);
        if let Some(c) = set.clip_mut(id) {
            let by = (from - c.start).max(0.0);
            c.start += by;
            c.length = (c.length - by).min(to - c.start);
            for n in &mut c.notes {
                n.start = (n.start - by).max(0.0);
                n.length = n.length.min((c.length - n.start).max(1.0 / 64.0));
            }
        }
        into.push(id);
    }
    into
}
