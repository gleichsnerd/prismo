// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Edits on a set, as plain functions: what the arrangement and the piano roll do to clips and
//! notes, kept apart from the window so they can be tested on their own.

use std::sync::Arc;

use crate::instrument::Expression;
use crate::model::{
    AudioPart, Clip, Instrument, Kind, Looped, Moved, Note, Pin, Point, Set, Take, TempoChange, Touch, along,
};
use crate::time;
use crate::ui::roll::Under;

/// How far into a clip's sound a beat inside it is, in seconds of the sound.
fn sound_seconds(set: &Set, clip: &Clip, beat: f64) -> f64 {
    let Some(p) = &clip.audio else { return 0.0 };
    crate::stretch::sound_at(set, clip, p, beat - clip.start) - p.offset
}

/// Split a clip at a beat inside it: the clip keeps what's before, a new clip after. Returns the
/// new clip's id.
pub fn split(set: &mut Set, clip: u64, at: f64) -> Option<u64> {
    let (track, c) = set.clip(clip).map(|(t, c)| (t.id, c.clone()))?;
    if at <= c.start + 1e-6 || at >= c.start + c.length - 1e-6 {
        return None;
    }
    let cut = at - c.start;
    let id = set.new_id();
    let mut right = c.clone();
    right.id = id;
    right.start = at;
    right.length = c.length - cut;
    if let Some(l) = &mut right.looped {
        // both go round the same thing; the second sets off from where it was cut
        l.from = c.content_at(cut);
        if let Some(p) = &mut right.audio {
            p.fade_in = 0.0;
        }
        let t = set.track_mut(track)?;
        let left = t.clips.iter_mut().find(|x| x.id == clip)?;
        left.length = cut;
        if let Some(p) = &mut left.audio {
            p.fade_out = 0.0;
        }
        t.clips.push(right);
        return Some(id);
    }
    right.notes = c
        .notes
        .iter()
        .filter(|n| n.start >= cut && n.start < c.length)
        .map(|n| Note { start: n.start - cut, ..n.clone() })
        .collect();
    right.moved = c.moved.iter().map(|m| Moved { ctl: m.ctl, points: piece(&m.points, cut, c.length) }).collect();
    if let (Some(rp), Some(_)) = (right.audio.as_mut(), c.audio.as_ref()) {
        let offset = if rp.reverse { 0.0 } else { sound_seconds(set, &c, at) };
        rp.offset += offset;
        rp.fade_in = 0.0;
    }
    // its takes, cut the same way
    let shift = c.audio.as_ref().map(|a| if a.reverse { 0.0 } else { sound_seconds(set, &c, at) }).unwrap_or(0.0);
    for t in &mut right.takes {
        t.notes =
            t.notes.iter().filter(|n| n.start >= cut).map(|n| Note { start: n.start - cut, ..n.clone() }).collect();
        if let Some(a) = t.audio.as_mut() {
            a.offset += shift;
            a.fade_in = 0.0;
        }
    }
    let t = set.track_mut(track)?;
    let left = t.clips.iter_mut().find(|x| x.id == clip)?;
    left.length = cut;
    left.notes.retain(|n| n.start < cut);
    for m in &mut left.moved {
        m.points = piece(&m.points, 0.0, cut);
    }
    for n in &mut left.notes {
        n.length = n.length.min(cut - n.start);
    }
    if let Some(p) = left.audio.as_mut() {
        p.fade_out = 0.0;
    }
    for tk in &mut left.takes {
        tk.notes.retain(|n| n.start < cut);
        for n in &mut tk.notes {
            n.length = n.length.min(cut - n.start);
        }
        if let Some(a) = tk.audio.as_mut() {
            a.fade_out = 0.0;
        }
    }
    t.clips.push(right);
    Some(id)
}

/// Join clips on one track into the first of them: notes merged in place (MIDI clips only).
pub fn join(set: &mut Set, clips: &[u64]) -> Option<u64> {
    let first = *clips.first()?;
    let track = set.clip(first)?.0.id;
    let mut parts: Vec<Clip> = set
        .track(track)?
        .clips
        .iter()
        .filter(|c| clips.contains(&c.id) && c.audio.is_none())
        .map(|c| c.written_out())
        .collect();
    if parts.len() < 2 {
        return None;
    }
    parts.sort_by(|a, b| a.start.total_cmp(&b.start));
    let start = parts[0].start;
    let end = parts.iter().map(|c| c.start + c.length).fold(start, f64::max);
    let mut notes = Vec::new();
    for c in &parts {
        for n in &c.notes {
            if n.start < c.length {
                notes.push(Note {
                    start: n.start + c.start - start,
                    length: n.length.min(c.length - n.start),
                    ..n.clone()
                });
            }
        }
    }
    notes.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.key.cmp(&b.key)));
    let mut moved: Vec<Moved> = vec![];
    for ctl in parts.iter().flat_map(|c| c.moved.iter().map(|m| m.ctl)) {
        if moved.iter().any(|m| m.ctl == ctl) {
            continue;
        }
        let mut points = vec![];
        for c in &parts {
            let at = c.start - start;
            let mut p = c.moved.iter().find(|m| m.ctl == ctl).map(|m| piece(&m.points, 0.0, c.length));
            // (a clip without it has it at rest)
            let p = p.get_or_insert_with(|| vec![Point { beat: 0.0, value: ctl.rest() }]);
            let end = (c.length - 0.001).max(0.0);
            let last = along(p, end).unwrap_or(ctl.rest());
            p.retain(|x| x.beat < end);
            p.push(Point { beat: end, value: last });
            points.extend(p.iter().map(|x| Point { beat: x.beat + at, ..*x }));
        }
        points.sort_by(|a: &Point, b| a.beat.total_cmp(&b.beat));
        moved.push(Moved { ctl, points });
    }
    let keep = parts[0].id;
    let t = set.track_mut(track)?;
    t.clips.retain(|c| c.id == keep || !parts.iter().any(|p| p.id == c.id));
    let c = t.clips.iter_mut().find(|c| c.id == keep)?;
    c.start = start;
    c.length = end - start;
    c.looped = None;
    c.notes = notes;
    c.moved = moved;
    Some(keep)
}

/// Trim a clip to a new start and length (its contents stay where they are in time).
pub fn trim(set: &mut Set, clip: u64, start: f64, length: f64) {
    let Some((_, c)) = set.clip(clip) else { return };
    let c = c.clone();
    let delta = start - c.start;
    // moving the start left reveals earlier sound (offset back), right skips some
    let audio_shift = if delta >= 0.0 {
        sound_seconds(set, &c, start)
    } else {
        -sound_seconds(set, &Clip { start, ..c.clone() }, c.start)
    };
    let from = c.content_at(delta.max(0.0));
    let Some(x) = set.clip_mut(clip) else { return };
    x.start = start;
    x.length = length.max(1.0 / 64.0);
    if let Some(l) = &mut x.looped {
        l.from = if delta >= 0.0 {
            from
        } else {
            // earlier: what came before, round and round
            let back = l.from + delta;
            if back >= l.start || back >= 0.0 && l.from < l.start {
                back
            } else {
                l.start + (back - l.start).rem_euclid((l.end - l.start).max(1e-3))
            }
        };
        return;
    }
    if delta != 0.0 {
        for n in &mut x.notes {
            n.start -= delta;
        }
        x.notes.retain(|n| n.start >= -1e-9);
        for m in &mut x.moved {
            m.points = piece(&m.points, delta, f64::MAX);
        }
        if let Some(p) = &mut x.audio
            && !p.reverse
        {
            p.offset = (p.offset + audio_shift).max(0.0);
        }
    }
}

/// Move clips by a number of beats and track rows (among `order`, the tracks as shown). A clip
/// only lands on a track that plays its kind; others stay on their track. With `copy` the
/// originals stay and moved copies are made. Returns the moved (or new) clips' ids.
pub fn move_clips(set: &mut Set, clips: &[u64], by: f64, rows: i32, order: &[u64], copy: bool) -> Vec<u64> {
    let mut moved = Vec::new();
    let mut taken: Vec<(u64, Clip)> = Vec::new();
    for &id in clips {
        let Some((t, c)) = set.clip(id) else { continue };
        let (tid, mut c) = (t.id, c.clone());
        let from = order.iter().position(|x| *x == tid);
        let target = from
            .map(|i| (i as i32 + rows).clamp(0, order.len() as i32 - 1) as usize)
            .map(|i| order[i])
            .filter(|to| {
                set.track(*to).is_some_and(|tt| {
                    if c.audio.is_some() { tt.kind == Kind::Audio } else { tt.kind == Kind::Instrument }
                })
            })
            .unwrap_or(tid);
        c.start = (c.start + by).max(0.0);
        if copy {
            c.id = set.new_id();
        } else if let Some(t) = set.track_mut(tid) {
            t.clips.retain(|x| x.id != id);
        }
        taken.push((target, c));
    }
    for (to, c) in taken {
        moved.push(c.id);
        if let Some(t) = set.track_mut(to) {
            t.clips.push(c);
        }
    }
    moved
}

/// A copy of a track beside it, with everything on it (the copy's id). What points inside the
/// track (its automation, its modulators) points inside the copy.
pub fn duplicate_track(set: &mut Set, id: u64) -> Option<u64> {
    let at = set.tracks.iter().position(|t| t.id == id)?;
    let mut t = set.tracks[at].clone();
    t.id = set.new_id();
    t.name = format!("{} copy", t.name);
    t.arm = false;
    t.solo = false;
    for f in &mut t.note_fx {
        f.id = set.new_id();
    }
    let mut devices = std::collections::HashMap::new();
    for d in &mut t.devices {
        let new = set.new_id();
        devices.insert(d.id, new);
        d.id = new;
    }
    for c in t.clips.iter_mut().chain(t.slots.iter_mut().map(|s| &mut s.clip)) {
        c.id = set.new_id();
    }
    for m in &mut t.mods {
        m.id = set.new_id();
    }
    let targets = t.automation.iter_mut().map(|l| &mut l.target);
    for g in targets.chain(t.mods.iter_mut().flat_map(|m| m.routes.iter_mut().map(|r| &mut r.target))) {
        if let crate::model::Target::Device { device, .. } = g
            && let Some(new) = devices.get(device)
        {
            *device = *new;
        }
    }
    let new = t.id;
    set.tracks.insert(at + 1, t);
    Some(new)
}

/// Notes heard in a recording, on a track of their own after its: where they are in it, in the
/// song's time. Returns the track and the clip.
pub fn heard_track(
    set: &mut Set,
    clip: u64,
    what: crate::hear::What,
    heard: &[crate::hear::Heard],
) -> Option<(u64, u64)> {
    use crate::hear::What;
    let (track, c) = set.clip(clip)?;
    let part = c.audio.as_ref()?;
    let at = |t: f64| crate::stretch::content_of(set, c, part, t);
    let long = c.extent();
    let notes: Vec<Note> = heard
        .iter()
        .filter_map(|h| {
            let (a, b) = (at(h.at).max(0.0), at(h.at + h.length).min(long));
            let fits = a < long - 1e-3 && b > a;
            fits.then(|| Note {
                key: h.key,
                start: a,
                length: (b - a).max(0.05),
                velocity: h.velocity,
                ..Default::default()
            })
        })
        .collect();
    if notes.is_empty() {
        return None;
    }
    let (after, start, length, looped) = (track.id, c.start, c.length, c.looped);
    let (word, inst) = match what {
        What::Beat => ("drums", Instrument::kit()),
        What::Tune => ("tune", Instrument::prism(Some("Electric keys"))),
        What::Chords => ("chords", Instrument::prism(Some("Electric keys"))),
    };
    let name = format!("{} {word}", track.name);
    let id = set.add_track(&name, inst);
    // next to the recording it came from
    let from = set.tracks.iter().position(|t| t.id == id)?;
    let made = set.tracks.remove(from);
    let to = set.tracks.iter().position(|t| t.id == after).map_or(from, |i| i + 1);
    set.tracks.insert(to, made);
    let new = set.add_clip(id, start, length)?;
    let c = set.clip_mut(new)?;
    c.name = name;
    c.notes = notes;
    c.looped = looped;
    Some((id, new))
}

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
    // and the last there is, so the end's in time as well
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
    // the beats before its first bar go before one of the song's
    let own = crate::stretch::beat_of(&part, part.offset);
    let (_, bar_start, len) = time::bar_of(set, start);
    let bars = ((start - own - bar_start) / len - 1e-6).ceil();
    let to = bar_start + bars * len + own;
    let long = (crate::stretch::beat_of(&part, ends) - own).max(0.25);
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
    let Some(part) = c.audio.as_ref().filter(|p| p.pins.len() > 1) else { return false };
    let own = crate::stretch::beat_of(part, part.offset);
    let (from, to) = (c.start, c.start + c.length);
    let mut steps: Vec<TempoChange> = vec![];
    for (i, p) in part.pins.windows(2).enumerate() {
        let (a, b) = (from + p[0].beat - own, from + p[1].beat - own);
        if b <= from || a >= to {
            continue;
        }
        let bpm = (p[1].beat - p[0].beat) * 60.0 / (p[1].at - p[0].at);
        steps.push(TempoChange { beat: if i == 0 { from } else { a.max(from) }, bpm: bpm.clamp(10.0, 999.0) });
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
/// once round the loop is a clip over the loop, with a take for each time round.
pub fn lay_recording(set: &mut Set, track: u64, sound: u64, from: f64, secs: f64) -> Option<u64> {
    let part = |offset: f64| AudioPart {
        sound,
        offset,
        gain: 0.0,
        fade_in: 0.0,
        fade_out: 0.0,
        reverse: false,
        warp: None,
        transpose: 0.0,
        ..Default::default()
    };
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
    let mut at = first;
    while secs - at > round * 0.25 {
        takes.push(part(at));
        at += round;
    }
    let c = set.add_clip(track, ls, le - ls)?;
    let clip = set.clip_mut(c)?;
    clip.name = "Takes".into();
    clip.audio = takes.last().cloned();
    clip.takes = takes
        .into_iter()
        .enumerate()
        .map(|(k, a)| Take { name: format!("Take {}", k + 1), notes: vec![], audio: Some(a) })
        .collect();
    Some(c)
}

/// Leave nothing on a track between two beats: clips there are cut, and what's inside goes.
pub fn clear(set: &mut Set, track: u64, from: f64, to: f64) {
    for at in [from, to] {
        let over: Vec<u64> = set.track(track).map_or(vec![], |t| {
            t.clips.iter().filter(|c| c.start < at - 1e-6 && c.start + c.length > at + 1e-6).map(|c| c.id).collect()
        });
        for c in over {
            split(set, c, at);
        }
    }
    if let Some(t) = set.track_mut(track) {
        t.clips.retain(|c| c.start + c.length <= from + 1e-6 || c.start >= to - 1e-6);
    }
}

/// Set a clip going round (all of it, to begin with), or stop it: then its repeats stay, as
/// notes; a recording goes back to being played once.
pub fn set_looping(set: &mut Set, clip: u64, on: bool) {
    let Some(c) = set.clip_mut(clip) else { return };
    match (on, c.looped) {
        (true, None) => c.looped = Some(Looped { start: 0.0, end: c.length, from: 0.0 }),
        (false, Some(l)) if c.audio.is_some() => {
            c.looped = None;
            c.length = c.length.min(l.end);
        }
        (false, Some(_)) => *c = c.written_out(),
        _ => {}
    }
}

/// Copies of clips, laid after the last of them (ids of the copies).
pub fn duplicate(set: &mut Set, clips: &[u64]) -> Vec<u64> {
    let (lo, hi) = clips
        .iter()
        .filter_map(|id| set.clip(*id).map(|(_, c)| (c.start, c.start + c.length)))
        .fold((f64::MAX, f64::MIN), |(a, b), (s, e)| (a.min(s), b.max(e)));
    if lo > hi {
        return vec![];
    }
    let order: Vec<u64> = set.tracks.iter().map(|t| t.id).collect();
    move_clips(set, clips, hi - lo, 0, &order, true)
}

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
            // (a finger that never moved says nothing)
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
                    o.touch.of_mut(what).push(Point { beat: e.beat - o.at, value: e.velocity });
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

/// The controllers that were moved while recording, each with its points over the song's beats.
pub fn recorded_moves(events: &[crate::audio::RecNote]) -> Vec<Moved> {
    let mut out: Vec<Moved> = vec![];
    for e in events {
        let crate::audio::Played::Moved(ctl) = e.what else { continue };
        let p = Point { beat: e.beat, value: e.velocity };
        match out.iter_mut().find(|m| m.ctl == ctl) {
            Some(m) => m.points.push(p),
            None => out.push(Moved { ctl, points: vec![p] }),
        }
    }
    for m in &mut out {
        thin(&mut m.points, 0.008);
    }
    out
}

/// Drop points a straight line through their neighbours says as well, to within `by`. Where
/// nothing moved for a while, both ends of the while are kept.
pub fn thin(p: &mut Vec<Point>, by: f32) {
    let mut out: Vec<Point> = Vec::with_capacity(p.len());
    let mut from = 0;
    let mut i = 0;
    while i < p.len() {
        if i == 0 {
            out.push(p[0]);
            i += 1;
            continue;
        }
        // as far as one line from the last point kept does for everything between
        let mut far = i;
        while far + 1 < p.len() && far + 1 - from < 256 {
            let (a, b) = (p[from], p[far + 1]);
            let on = |x: &Point| {
                let t = if b.beat > a.beat { ((x.beat - a.beat) / (b.beat - a.beat)) as f32 } else { 1.0 };
                (a.value + (b.value - a.value) * t - x.value).abs() <= by
            };
            if !p[from + 1..=far].iter().all(on) {
                break;
            }
            far += 1;
        }
        out.push(p[far]);
        from = far;
        i = far + 1;
    }
    *p = out;
}

/// The part of a line from `from` to `to`, its beats counted from `from`.
pub fn piece(p: &[Point], from: f64, to: f64) -> Vec<Point> {
    let mut out: Vec<Point> =
        p.iter().filter(|x| x.beat >= from && x.beat < to).map(|x| Point { beat: x.beat - from, ..*x }).collect();
    if out.first().is_none_or(|x| x.beat > 1e-9)
        && let Some(value) = along(p, from)
    {
        out.insert(0, Point { beat: 0.0, value });
    }
    // (on its way somewhere: it gets as far as it had)
    if p.last().is_some_and(|x| x.beat >= to)
        && let Some(value) = along(p, to)
    {
        out.push(Point { beat: to - from, value });
    }
    out
}

/// Put points into a line, in place of what it had over the stretch they cover.
pub fn redraw(line: &mut Vec<Point>, new: &[Point]) {
    let (Some(a), Some(b)) = (new.first(), new.last()) else { return };
    line.retain(|x| x.beat < a.beat || x.beat > b.beat);
    line.extend_from_slice(new);
    line.sort_by(|a, b| a.beat.total_cmp(&b.beat));
}

/// A line drawn under a clip's notes: into the clip's controller, or the notes it goes across
/// (the chosen ones only, if it crosses any of those).
pub fn draw_under(c: &mut Clip, under: Under, line: &[Point], chosen: &[usize]) {
    let (Some(a), Some(b)) = (line.first(), line.last()) else { return };
    match under {
        Under::Velocity => {}
        Under::Moved(ctl) => {
            let i = c.moved.iter().position(|x| x.ctl == ctl).unwrap_or_else(|| {
                c.moved.push(Moved { ctl, points: vec![Point { beat: 0.0, value: ctl.rest() }] });
                c.moved.len() - 1
            });
            let extent = c.extent();
            let l = &mut c.moved[i].points;
            // what's before and after it stays as it was, right up to its ends
            let (v0, v1) = (along(l, a.beat).unwrap_or(ctl.rest()), along(l, b.beat).unwrap_or(ctl.rest()));
            let mut new = line.to_vec();
            if a.beat > 0.02 {
                new.insert(0, Point { beat: a.beat - 0.01, value: v0 });
            }
            if b.beat + 0.02 < extent {
                new.push(Point { beat: b.beat + 0.01, value: v1 });
            } else {
                l.retain(|x| x.beat < b.beat);
            }
            redraw(l, &new);
            thin(l, 0.004);
        }
        Under::Touch(what) => {
            let across = |n: &Note| n.start < b.beat + 1e-6 && n.start + n.length > a.beat;
            let some = chosen.iter().any(|i| c.notes.get(*i).is_some_and(across));
            for (i, n) in c.notes.iter_mut().enumerate() {
                if !across(n) || (some && !chosen.contains(&i)) {
                    continue;
                }
                let new: Vec<Point> = line
                    .iter()
                    .filter(|p| p.beat >= n.start && p.beat <= n.start + n.length)
                    .map(|p| Point { beat: p.beat - n.start, ..*p })
                    .collect();
                let mut t = n.touch.as_deref().cloned().unwrap_or_default();
                redraw(t.of_mut(what), &new);
                thin(t.of_mut(what), 0.004);
                n.touch = Some(Arc::new(t));
            }
        }
    }
}

/// Put a stretch of that back to rest.
pub fn wipe_under(c: &mut Clip, under: Under, from: f64, to: f64) {
    match under {
        Under::Velocity => {}
        Under::Moved(ctl) => {
            let rest = |beat| Point { beat, value: ctl.rest() };
            let to = to.min(c.extent());
            if !c.moved.iter().any(|m| m.ctl == ctl) || to <= from {
                return;
            }
            draw_under(c, under, &[rest(from), rest(to)], &[]);
            c.moved.retain(|m| m.points.iter().any(|p| (p.value - m.ctl.rest()).abs() > 1e-3));
        }
        Under::Touch(what) => {
            for n in c.notes.iter_mut().filter(|n| n.start < to && n.start + n.length > from) {
                let Some(t) = &n.touch else { continue };
                let mut t = (**t).clone();
                t.of_mut(what).clear();
                n.touch = (t != Touch::default()).then(|| Arc::new(t));
            }
        }
    }
}

/// Lay recorded controllers into the clips they were moved over.
pub fn add_moves(set: &mut Set, track: u64, moves: &[Moved]) {
    let Some(t) = set.track_mut(track) else { return };
    for c in t.clips.iter_mut().filter(|c| c.audio.is_none()) {
        for m in moves {
            let mut new: Vec<Point> = vec![];
            for p in m.points.iter().filter(|p| p.beat >= c.start && p.beat < c.start + c.length) {
                let p = Point { beat: c.content_at(p.beat - c.start), ..*p };
                // going round again: what was done last is what stays
                new.retain(|x| x.beat < p.beat);
                new.push(p);
            }
            if new.is_empty() {
                continue;
            }
            let i = c.moved.iter().position(|x| x.ctl == m.ctl).unwrap_or_else(|| {
                // it rests until it's first moved
                let rest = Point { beat: 0.0, value: m.ctl.rest() };
                let before = Point { beat: (new[0].beat - 0.01).max(0.0), value: m.ctl.rest() };
                c.moved.push(Moved { ctl: m.ctl, points: vec![rest, before] });
                c.moved.len() - 1
            });
            redraw(&mut c.moved[i].points, &new);
        }
    }
}

/// Cut a clip at each of these beats (in the song). Returns the pieces' ids, in order.
pub fn slice(set: &mut Set, clip: u64, at: &[f64]) -> Vec<u64> {
    let mut cuts: Vec<f64> = at.to_vec();
    cuts.sort_by(|a, b| b.total_cmp(a));
    cuts.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    let mut ids = vec![];
    for b in cuts {
        if let Some(r) = split(set, clip, b) {
            ids.push(r);
        }
    }
    ids.push(clip);
    ids.reverse();
    ids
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
        if t.audio.is_some() {
            c.audio = t.audio;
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

/// Recorded notes from several times round the loop: one clip over the loop, each time round a
/// take, the last one playing. Returns the clip's id.
pub fn add_takes(set: &mut Set, track: u64, passes: &[Vec<(f64, Note)>], start: f64, end: f64) -> Option<u64> {
    let id = set.add_clip(track, start, (end - start).max(0.25))?;
    let c = set.clip_mut(id)?;
    c.name = "Takes".into();
    c.takes = passes
        .iter()
        .enumerate()
        .map(|(k, p)| Take {
            name: format!("Take {}", k + 1),
            notes: p
                .iter()
                .filter(|(s, _)| *s >= start - 1e-6 && *s < end)
                .map(|(s, n)| Note { start: s - start, length: n.length.min(end - s), ..n.clone() })
                .collect(),
            audio: None,
        })
        .collect();
    let last = c.takes.len().checked_sub(1)?;
    use_take(set, id, last);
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
    // the rest, by which gap between clips each starts in
    let mut gaps: std::collections::BTreeMap<usize, Vec<(f64, Note)>> = Default::default();
    for (at, n) in notes {
        // a note played a hair early for a clip's first beat is meant for it
        let over = spans.iter().find(|(a, b, _)| *at >= a - 0.06 && *at < b - 1e-6);
        let Some((a, b, id)) = over else {
            gaps.entry(spans.iter().filter(|s| s.0 <= *at).count()).or_default().push((*at, n.clone()));
            continue;
        };
        if let Some(c) = set.clip_mut(*id) {
            let start = c.content_at((at - a).max(0.0));
            // played round a loop, it's in the loop
            let end = c.looped.map_or(b - a, |l| l.end);
            c.notes.push(Note { start, length: n.length.min(end - start), ..n.clone() });
            if !into.contains(id) {
                into.push(*id);
            }
        }
    }
    for (i, notes) in gaps {
        let Some(id) = add_recorded(set, track, &notes) else { continue };
        // whole bars, but not over its neighbours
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::{Played, RecNote};
    use crate::model::{Ctl, Instrument};

    fn rec(beat: f64, key: u8, velocity: f32, on: bool, what: Played) -> RecNote {
        RecNote { beat, pass: 0, key, velocity, on, what }
    }

    #[test]
    fn a_recording_is_laid_where_it_was_made() {
        let mut s = Set { looping: false, tempo: 120.0, ..Set::default() };
        let t = s.add_track_of("Voice", crate::model::Kind::Audio, crate::model::Instrument::kit());
        let c = lay_recording(&mut s, t, 1, 2.0, 3.0).unwrap();
        let c = s.clip(c).unwrap().1;
        assert!((c.start, c.length, c.takes.len()) == (2.0, 6.0, 0));
        // three times round a loop of a bar: three takes, the last one heard
        (s.looping, s.loop_start, s.loop_end) = (true, 8.0, 12.0);
        let c = lay_recording(&mut s, t, 2, 8.0, 6.0).unwrap();
        let c = s.clip(c).unwrap().1;
        assert!((c.start, c.length, c.takes.len()) == (8.0, 4.0, 3));
        assert_eq!(c.audio.as_ref().unwrap().offset, 4.0);
    }

    #[test]
    fn moves_are_recorded_cut_and_joined() {
        let mut ev = vec![rec(4.0, 60, 0.8, true, Played::Note)];
        // the wheel up over a beat, and held; the note bent up two semitones
        for i in 0..=100 {
            let t = i as f32 / 100.0;
            ev.push(rec(4.5 + t as f64, 0, t, false, Played::Moved(Ctl::WHEEL)));
            ev.push(rec(4.5 + t as f64, 60, t * 2.0, false, Played::Touch(Expression::Bend)));
        }
        ev.push(rec(6.0, 60, 0.0, false, Played::Note));
        let notes = pair_notes(&ev, 8.0);
        let bend = &notes[0].1.touch.as_ref().unwrap().bend;
        assert!(bend.len() < 6, "a straight line is a few points: {}", bend.len());
        assert!((along(bend, 1.0).unwrap() - 1.0).abs() < 0.03);
        let moves = recorded_moves(&ev);
        assert_eq!(moves.len(), 1);

        let mut s = Set::default();
        let t = s.add_track("A", Instrument::prism(None));
        let c = add_recorded(&mut s, t, &notes).unwrap();
        add_moves(&mut s, t, &moves);
        let at = |s: &Set, c: u64, b: f64| along(&s.clip(c).unwrap().1.moved[0].points, b).unwrap();
        assert_eq!(s.clip(c).unwrap().1.start, 4.0);
        assert!(at(&s, c, 0.4) == 0.0 && (at(&s, c, 1.0) - 0.5).abs() < 0.02 && at(&s, c, 3.0) > 0.99);
        // cut in the middle of the move, each half has its part; joined, it's as it was
        let r = split(&mut s, c, 5.0).unwrap();
        assert!((at(&s, r, 0.0) - 0.5).abs() < 0.02 && at(&s, r, 1.0) > 0.99);
        join(&mut s, &[c, r]).unwrap();
        assert!((at(&s, c, 0.8) - 0.3).abs() < 0.03 && (at(&s, c, 1.2) - 0.7).abs() < 0.03);
        // drawn over, and wiped
        let cl = s.clip_mut(c).unwrap();
        let p = |beat, value| Point { beat, value };
        draw_under(cl, Under::Moved(Ctl::WHEEL), &[p(2.0, 0.2), p(3.0, 0.2)], &[]);
        let l = cl.moved[0].points.clone();
        assert!(along(&l, 1.9).unwrap() > 0.95 && (along(&l, 2.5).unwrap() - 0.2).abs() < 1e-3);
        assert!(along(&l, 3.2).unwrap() > 0.95);
        wipe_under(cl, Under::Moved(Ctl::WHEEL), 0.0, 4.0);
        assert!(cl.moved.is_empty());
    }

    #[test]
    fn recording_over_a_clip_adds_to_it() {
        let mut s = Set::default();
        let t = s.add_track("A", Instrument::kit());
        let clip = s.add_clip(t, 4.0, 6.0).unwrap();
        s.clip_mut(clip).unwrap().notes.push(Note { key: 36, length: 0.25, ..Default::default() });
        let n = |at: f64, length: f64| (at, Note { key: 40, length, velocity: 0.8, ..Default::default() });
        // before it, a hair early for it, in it and past its end, and after it
        let into = overdub(&mut s, t, &[n(1.0, 0.5), n(3.97, 0.5), n(9.0, 3.0), n(10.5, 1.0)]);
        assert_eq!(into.len(), 3);
        let c = s.clip(clip).unwrap().1;
        let got: Vec<(u8, f64, f64)> = c.notes.iter().map(|n| (n.key, n.start, n.length)).collect();
        assert_eq!(got, [(36, 0.0, 0.25), (40, 0.0, 0.5), (40, 5.0, 1.0)]);
        // clips side by side, none over another
        let mut spans: Vec<(f64, f64)> =
            s.track(t).unwrap().clips.iter().map(|c| (c.start, c.start + c.length)).collect();
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(spans, [(0.0, 4.0), (4.0, 10.0), (10.0, 12.0)]);
        let last = s.clip(into[2]).unwrap().1;
        assert_eq!((last.notes[0].start, last.notes[0].length), (0.5, 1.0));
    }

    fn set_with_clip() -> (Set, u64, u64) {
        let mut s = Set::default();
        let t = s.add_track("A", Instrument::kit());
        let c = s.add_clip(t, 4.0, 8.0).unwrap();
        s.clip_mut(c).unwrap().notes = vec![
            Note { key: 60, start: 0.0, length: 1.0, velocity: 0.8, ..Default::default() },
            Note { key: 62, start: 3.0, length: 2.0, velocity: 0.8, ..Default::default() },
            Note { key: 64, start: 6.0, length: 1.0, velocity: 0.8, ..Default::default() },
        ];
        (s, t, c)
    }

    #[test]
    fn split_and_join() {
        let (mut s, _, c) = set_with_clip();
        let right = split(&mut s, c, 8.0).unwrap();
        let (_, l) = s.clip(c).unwrap();
        assert_eq!((l.start, l.length, l.notes.len()), (4.0, 4.0, 2));
        assert_eq!(l.notes[1].length, 1.0, "cut at the split");
        let (_, r) = s.clip(right).unwrap();
        assert_eq!((r.start, r.length, r.notes.len(), r.notes[0].start), (8.0, 4.0, 1, 2.0));
        assert!(split(&mut s, c, 4.0).is_none(), "not at an edge");
        let j = join(&mut s, &[c, right]).unwrap();
        let (_, x) = s.clip(j).unwrap();
        assert_eq!((x.start, x.length, x.notes.len()), (4.0, 8.0, 3));
        assert_eq!(x.notes[2].start, 6.0);
    }

    #[test]
    fn split_audio_moves_the_offset() {
        let mut s = Set { tempo: 120.0, ..Set::default() };
        let t = s.add_track_of("Audio", Kind::Audio, Instrument::kit());
        let c = s.add_clip(t, 0.0, 8.0).unwrap();
        s.clip_mut(c).unwrap().audio = Some(AudioPart {
            sound: 1,
            offset: 0.5,
            gain: 0.0,
            fade_in: 1.0,
            fade_out: 1.0,
            reverse: false,
            warp: None,
            transpose: 0.0,
            ..Default::default()
        });
        let r = split(&mut s, c, 2.0).unwrap();
        let p = s.clip(r).unwrap().1.audio.clone().unwrap();
        assert!((p.offset - 1.5).abs() < 1e-9, "a second in: {}", p.offset);
        assert_eq!(p.fade_in, 0.0);
        assert_eq!(s.clip(c).unwrap().1.audio.as_ref().unwrap().fade_out, 0.0);
    }

    #[test]
    fn trimming_keeps_notes_in_place() {
        let (mut s, _, c) = set_with_clip();
        trim(&mut s, c, 6.0, 6.0);
        let (_, x) = s.clip(c).unwrap();
        assert_eq!(x.notes.len(), 2);
        assert_eq!(x.notes[0].start, 1.0, "62 still at beat 7");
    }

    #[test]
    fn moves_across_tracks_of_the_right_kind() {
        let (mut s, a, c) = set_with_clip();
        let au = s.add_track_of("Audio", Kind::Audio, Instrument::kit());
        let b = s.add_track("B", Instrument::kit());
        let order = vec![a, au, b];
        let ids = move_clips(&mut s, &[c], 2.0, 1, &order, false);
        assert_eq!(s.clip(ids[0]).unwrap().0.id, a, "an audio track doesn't take notes");
        let ids = move_clips(&mut s, &ids, 0.0, 2, &order, false);
        assert_eq!(s.clip(ids[0]).unwrap().0.id, b);
        assert_eq!(s.clip(ids[0]).unwrap().1.start, 6.0);
        let copies = duplicate(&mut s, &ids);
        assert_eq!(s.clip(copies[0]).unwrap().1.start, 14.0);
        assert_eq!(s.track(b).unwrap().clips.len(), 2);
    }

    #[test]
    fn note_tools() {
        let mut n = vec![
            Note { key: 61, start: 0.3, length: 0.4, velocity: 0.5, ..Default::default() },
            Note { key: 66, start: 1.1, length: 1.0, velocity: 0.5, ..Default::default() },
        ];
        quantize(&mut n, 0.5, 1.0, false);
        assert_eq!((n[0].start, n[1].start), (0.5, 1.0));
        assert!((n[0].length - 0.2).abs() < 1e-9, "the end stays");
        let major = crate::ui::roll::SCALES[0].1;
        fit_scale(&mut n, 0, &major);
        assert_eq!((n[0].key, n[1].key), (60, 65));
        let c = chordify(&n[..1], &[0, 4, 7]);
        assert_eq!(c.iter().map(|x| x.key).collect::<Vec<_>>(), [60, 64, 67]);
        legato(&mut n, 4.0);
        assert_eq!(n[0].length, 0.5);
        assert_eq!(n[1].length, 3.0);
    }

    #[test]
    fn recorded_notes_become_a_clip() {
        use crate::audio::RecNote;
        let ev = [
            RecNote { pass: 0, beat: 4.5, key: 60, velocity: 0.7, on: true, what: Default::default() },
            RecNote { pass: 0, beat: 5.0, key: 60, velocity: 0.0, on: false, what: Default::default() },
            RecNote { pass: 0, beat: 6.0, key: 64, velocity: 0.9, on: true, what: Default::default() },
        ];
        let notes = pair_notes(&ev, 7.0);
        assert_eq!(notes.len(), 2);
        let mut s = Set::default();
        let t = s.add_track("K", Instrument::kit());
        let c = add_recorded(&mut s, t, &notes).unwrap();
        let (_, x) = s.clip(c).unwrap();
        assert_eq!((x.start, x.length), (4.0, 4.0));
        assert_eq!(x.notes[0].start, 0.5);
        assert_eq!(x.notes[1].length, 1.0);
    }

    #[test]
    fn takes_and_comping() {
        let mut s = Set::default();
        let t = s.add_track("A", Instrument::kit());
        let n = |k: u8, at: f64| (at, Note { key: k, start: 0.0, length: 0.5, velocity: 0.8, ..Default::default() });
        // three times round a loop over beats 4-8
        let passes = vec![vec![n(60, 4.0), n(61, 6.0)], vec![n(62, 4.0), n(63, 6.0)], vec![n(64, 4.0), n(65, 6.0)]];
        let c = add_takes(&mut s, t, &passes, 4.0, 8.0).unwrap();
        let clip = s.clip(c).unwrap().1.clone();
        assert_eq!(clip.takes.len(), 3);
        assert_eq!(clip.notes.iter().map(|n| n.key).collect::<Vec<_>>(), vec![64, 65], "the last plays");
        use_take(&mut s, c, 0);
        assert_eq!(s.clip(c).unwrap().1.notes[0].key, 60);
        // the second half from take 2
        let part = comp(&mut s, c, 1, 6.0, 8.0).unwrap();
        let (_, p) = s.clip(part).unwrap();
        assert_eq!((p.start, p.length), (6.0, 2.0));
        assert_eq!(p.notes.iter().map(|n| (n.key, n.start)).collect::<Vec<_>>(), vec![(63, 0.0)]);
        assert_eq!(p.takes[0].notes[0].key, 61, "takes cut with it");
        let (_, l) = s.clip(c).unwrap();
        assert_eq!(l.notes.iter().map(|n| n.key).collect::<Vec<_>>(), vec![60]);

        // audio takes: a comp moves into the sound by as much as the part is into the clip
        let mut s = Set::default();
        let at = s.add_track_of("V", Kind::Audio, Instrument::kit());
        let c = s.add_clip(at, 0.0, 4.0).unwrap();
        let part = |o: f64| AudioPart {
            sound: 1,
            offset: o,
            gain: 0.0,
            fade_in: 0.0,
            fade_out: 0.0,
            reverse: false,
            warp: None,
            transpose: 0.0,
            ..Default::default()
        };
        let cl = s.clip_mut(c).unwrap();
        cl.takes = (0..2)
            .map(|k| Take { name: format!("Take {}", k + 1), notes: vec![], audio: Some(part(k as f64 * 2.0)) })
            .collect();
        cl.audio = Some(part(2.0));
        let p = comp(&mut s, c, 0, 2.0, 4.0).unwrap();
        // 120 bpm: beat 2 is a second in
        let a = s.clip(p).unwrap().1.audio.clone().unwrap();
        assert!((a.offset - 1.0).abs() < 1e-9, "{}", a.offset);
    }

    #[test]
    fn slicing() {
        // hits at 0.5, 1.0 and 1.5 s, quiet between
        let rate = 48000.0;
        let mut a = vec![0.0f32; 2 * 96000];
        for t in [0.5, 1.0, 1.5] {
            let at = (t * rate) as usize;
            for i in 0..4800 {
                let v = 0.8 * (-(i as f32) / 800.0).exp() * if i % 40 < 20 { 1.0 } else { -1.0 };
                a[2 * (at + i)] = v;
                a[2 * (at + i) + 1] = v;
            }
        }
        let on = onsets(&a, rate);
        assert_eq!(on.len(), 3, "{on:?}");
        for (x, want) in on.iter().zip([0.5, 1.0, 1.5]) {
            assert!((x - want).abs() < 0.015, "{x} vs {want}");
        }
        let (mut s, _, c) = set_with_clip();
        let pieces = slice(&mut s, c, &[6.0, 8.0, 10.0]);
        assert_eq!(pieces.len(), 4);
        assert_eq!(pieces[0], c);
        let starts: Vec<f64> = pieces.iter().map(|p| s.clip(*p).unwrap().1.start).collect();
        assert_eq!(starts, vec![4.0, 6.0, 8.0, 10.0]);
    }
}
