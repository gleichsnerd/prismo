// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Clips: split, joined, trimmed, moved, copied, filled and kept alike.

use super::{parts, piece, take_name};
use crate::model::{Carried, Clip, Kind, Looped, Moved, Note, Point, Set, Take, along};

/// How far into a clip's sound a beat inside it is, in seconds of the sound.
fn sound_seconds(set: &Set, clip: &Clip, beat: f64) -> f64 {
    let Some(p) = &clip.audio else { return 0.0 };
    crate::stretch::sound_at(set, clip, p, beat - clip.start) - p.offset
}

/// The lines in a clip: its controllers', and the track's controls it moves.
fn lines_in(c: &mut Clip) -> impl Iterator<Item = &mut Vec<Point>> {
    c.moved.iter_mut().map(|m| &mut m.points).chain(c.carries.iter_mut().map(|m| &mut m.points))
}

/// The clips edited along with one: those that start and end with it on the other tracks of a
/// group whose tracks are edited as one. Itself first.
pub fn alongside(set: &Set, clip: u64) -> Vec<u64> {
    let mut v = vec![clip];
    let Some((t, c)) = set.clip(clip) else { return v };
    let one = |mut at: Option<u64>| {
        for _ in 0..64 {
            let g = set.track(at?)?;
            if g.together {
                return Some(g.id);
            }
            at = g.output;
        }
        None
    };
    let Some(group) = one(t.output) else { return v };
    let same = |x: &&Clip| (x.start - c.start).abs() < 1e-3 && (x.length - c.length).abs() < 1e-3;
    let others = set.tracks.iter().filter(|x| x.id != t.id && one(x.output) == Some(group));
    v.extend(others.flat_map(|x| x.clips.iter().filter(same).take(1)).map(|x| x.id));
    v
}

/// What a track plays in a stretch of the song, as clips that go round: one, if it's notes
/// (what comes in late still does, and what repeats is there once). Recordings can't be made into
/// one, so there's one for each different one.
pub fn as_loops(set: &Set, track: u64, from: f64, to: f64) -> Vec<Clip> {
    let mut s = set.clone();
    for at in [from, to] {
        let over = |c: &&Clip| c.start < at - 1e-6 && c.start + c.length > at + 1e-6;
        let over: Vec<u64> = s.track(track).iter().flat_map(|t| t.clips.iter().filter(over)).map(|c| c.id).collect();
        for c in over {
            split(&mut s, c, at);
        }
    }
    let Some(t) = s.track(track) else { return vec![] };
    let inside = |c: &&Clip| !c.mute && c.start > from - 1e-6 && c.start < to - 1e-6;
    let mut found: Vec<Clip> = t.clips.iter().filter(inside).cloned().collect();
    found.sort_by(|a, b| a.start.total_cmp(&b.start));
    if found.iter().any(|c| c.audio.is_some()) {
        let mut each: Vec<Clip> = vec![];
        for c in found {
            if !each.iter().any(|x| same_inside(x, &c)) {
                each.push(c);
            }
        }
        return each;
    }
    let Some(first) = found.first().cloned() else { return vec![] };
    let last = found.iter().map(|c| c.start + c.length).fold(from, f64::max);
    if found.len() == 1 && first.looped.is_some() && first.start < from + 1e-6 && last > to - 1e-6 {
        return found;
    }
    // Quiet before the first and after the last, so that it's as long as the part is.
    let alone = found.len() == 1;
    let mut quiet = |start: f64, end: f64| {
        if end > start + 1e-6 {
            let id = s.new_id();
            found.push(Clip {
                id,
                start,
                length: end - start,
                looped: None,
                notes: vec![],
                moved: vec![],
                carries: vec![],
                ..first.clone()
            });
        }
    };
    quiet(from, first.start);
    quiet(last, to);
    let ids: Vec<u64> = found.iter().map(|c| c.id).collect();
    if let Some(t) = s.track_mut(track) {
        t.clips = found;
    }
    let made = if ids.len() > 1 { join(&mut s, &ids) } else { ids.first().copied() };
    let Some(mut c) = made.and_then(|id| s.clip(id)).map(|(_, c)| c.clone()) else { return vec![] };
    if !alone {
        // What was chosen from, or written by, belongs to one of them.
        (c.takes, c.script) = (vec![], None);
    }
    if let Some(short) = goes_round_in(&c, crate::time::bar_of(set, from).2) {
        c.notes.retain(|n| n.start < short - 1e-6);
        c.length = short;
    }
    vec![c]
}

/// The fewest whole bars that a clip is over and over, if it's fewer than it lasts.
fn goes_round_in(c: &Clip, bar: f64) -> Option<f64> {
    let bars = (c.length / bar).round();
    if (bars * bar - c.length).abs() > 1e-6 || c.looped.is_some() || !(c.moved.is_empty() && c.carries.is_empty()) {
        return None;
    }
    let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
    let same = |a: &Note, b: &Note, by: f64| {
        near(a.start + by, b.start)
            && near(a.length, b.length)
            && Note { start: b.start, length: b.length, ..a.clone() } == *b
    };
    (1..bars as u32).filter(|n| (bars as u32).is_multiple_of(*n)).map(|n| n as f64 * bar).find(|long| {
        let times = (c.length / long).round() as usize;
        let one: Vec<&Note> = c.notes.iter().filter(|n| n.start < long - 1e-6).collect();
        one.len() * times == c.notes.len()
            && one.iter().all(|n| n.start + n.length < long + 1e-6)
            && (1..times).all(|k| one.iter().all(|a| c.notes.iter().any(|b| same(a, b, k as f64 * long))))
    })
}

/// How far a clip could go on for: to the end of the part of the song it starts in, or to the next
/// clip on its track. With the part's name, if that's further than it goes now.
pub fn to_fill(set: &Set, clip: u64) -> Option<(f64, String)> {
    let (t, c) = set.clip(clip)?;
    let (_, end, name) = parts(set).into_iter().find(|p| p.0 <= c.start + 1e-6 && c.start < p.1 - 1e-6)?;
    let next = t.clips.iter().map(|x| x.start).filter(|x| *x > c.start + 1e-6).fold(end, f64::min);
    (next > c.start + c.length + 1e-6).then_some((next - c.start, name))
}

/// Something ready-made at the start of the loop goes on to the end of it, if it goes into it evenly and
/// there's room: or there'd be silence for the rest, every time round.
pub fn fill_loop(set: &mut Set, clip: u64) {
    let (from, to) = (set.loop_start, set.loop_end);
    let Some((t, c)) = set.clip(clip) else { return };
    let (long, times) = (to - from, (to - from) / c.length);
    let room = !t.clips.iter().any(|x| x.id != clip && x.start < to - 1e-6 && x.start + x.length > from + 1e-6);
    let even = times > 1.5 && (times - times.round()).abs() < 1e-6;
    if !set.looping || (c.start - from).abs() > 1e-6 || !even || !room || c.looped.is_some() {
        return;
    }
    set_looping(set, clip, true);
    if let Some(c) = set.clip_mut(clip) {
        c.length = long;
    }
}

/// Something longer than a loop has been put over it, from its start: the rest goes round again till it's as
/// long, or it'd stop part-way and leave that by itself. Whether it did.
pub fn keep_up(set: &mut Set, clip: u64) -> bool {
    let Some(end) = set.clip(clip).filter(|(_, c)| c.start.abs() < 1e-6).map(|(_, c)| c.length) else { return false };
    let others = set.tracks.iter().flat_map(|t| &t.clips).filter(|c| c.id != clip);
    let was = others.map(|c| c.start + c.length).fold(0.0, f64::max);
    // Only a loop round all there is.
    let round = set.looping && set.loop_start == 0.0 && (set.loop_end - was).abs() < 1e-6 && was > 0.0;
    let times = end / was.max(1e-6);
    if !round || times < 1.5 || (times - times.round()).abs() > 1e-6 {
        return false;
    }
    for t in 0..set.tracks.len() {
        let now: Vec<Clip> = set.tracks[t].clips.iter().filter(|c| c.id != clip).cloned().collect();
        for n in 1..times.round() as usize {
            for c in &now {
                let id = set.new_id();
                let mut c = c.clone();
                (c.id, c.start) = (id, c.start + was * n as f64);
                set.tracks[t].clips.push(c);
            }
        }
    }
    set.loop_end = end;
    true
}

/// Repeat a clip to the end of the part of the song it's in. The part's name, if it wasn't already.
pub fn fill_part(set: &mut Set, clip: u64) -> Option<String> {
    let (length, name) = to_fill(set, clip)?;
    set_looping(set, clip, true);
    set.clip_mut(clip)?.length = length;
    Some(name)
}

/// Whether two clips play the same thing, for however long.
pub fn same_inside(a: &Clip, b: &Clip) -> bool {
    (a.extent() - b.extent()).abs() < 1e-6
        && a.notes == b.notes
        && a.audio == b.audio
        && a.moved == b.moved
        && a.carries == b.carries
        && a.groove == b.groove
}

/// The clips on its track that play the same as one does: its copies.
pub fn twins(set: &Set, clip: u64) -> Vec<u64> {
    let Some((t, c)) = set.clip(clip) else { return vec![] };
    t.clips.iter().filter(|x| x.id != clip && same_inside(x, c)).map(|x| x.id).collect()
}

/// Which of these are as a clip used to be, and not as it is now.
pub fn left_behind(set: &Set, clip: u64, was: &[Clip], others: &[u64]) -> Vec<u64> {
    let Some((t, c)) = set.clip(clip) else { return vec![] };
    let old = |x: &Clip| !same_inside(x, c) && was.iter().any(|w| same_inside(x, w));
    let there = |id: &u64| t.clips.iter().any(|x| x.id == *id && old(x));
    others.iter().copied().filter(there).collect()
}

/// Put what's in a clip into others, each where it is and for as long as it lasts.
pub fn match_to(set: &mut Set, clip: u64, others: &[u64]) {
    let Some(c) = set.clip(clip).map(|(_, c)| c.clone()) else { return };
    for id in others {
        let Some(x) = set.clip_mut(*id) else { continue };
        let of = c.clone();
        (x.notes, x.audio, x.takes, x.script) = (of.notes, of.audio, of.takes, of.script);
        (x.moved, x.carries, x.groove) = (of.moved, of.carries, of.groove);
        match (&mut x.looped, of.looped) {
            (Some(l), Some(new)) => (l.start, l.end) = (new.start, new.end),
            // One that goes round goes round all of it.
            (Some(l), None) => (l.start, l.end) = (0.0, of.length),
            // Once through: as long as that is now.
            (None, _) => x.length = x.length.min(c.extent()),
        }
    }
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
        // Both go round the same thing; the second sets off from where it was cut.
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
    lines_in(&mut right).for_each(|p| *p = piece(p, cut, c.length));
    if let (Some(rp), Some(_)) = (right.audio.as_mut(), c.audio.as_ref()) {
        rp.offset += sound_seconds(set, &c, at);
        rp.fade_in = 0.0;
    }
    // Its takes, cut the same way.
    let shift = sound_seconds(set, &c, at);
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
    lines_in(left).for_each(|p| *p = piece(p, 0.0, cut));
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
    // A line in any of them, all along (a clip without it has it at rest).
    let all = |rest: f32, of: &dyn Fn(&Clip) -> Option<Vec<Point>>| {
        let mut points = vec![];
        for c in &parts {
            let at = c.start - start;
            let mut p = of(c)
                .map(|p| piece(&p, 0.0, c.length))
                .filter(|p| !p.is_empty())
                .unwrap_or_else(|| vec![Point { beat: 0.0, value: rest, bend: 0.0 }]);
            let end = (c.length - 0.001).max(0.0);
            let last = along(&p, end).unwrap_or(rest);
            p.retain(|x| x.beat < end);
            p.push(Point { beat: end, value: last, bend: 0.0 });
            points.extend(p.iter().map(|x| Point { beat: x.beat + at, ..*x }));
        }
        points.sort_by(|a: &Point, b| a.beat.total_cmp(&b.beat));
        points
    };
    let mut moved: Vec<Moved> = vec![];
    let mut carries: Vec<Carried> = vec![];
    for c in &parts {
        for ctl in c.moved.iter().map(|m| m.ctl) {
            if !moved.iter().any(|m| m.ctl == ctl) {
                let of = |c: &Clip| c.moved.iter().find(|m| m.ctl == ctl).map(|m| m.points.clone());
                moved.push(Moved { ctl, points: all(ctl.rest(), &of) });
            }
        }
        for x in &c.carries {
            if !carries.iter().any(|m| m.target == x.target) {
                let of = |c: &Clip| c.carries.iter().find(|m| m.target == x.target).map(|m| m.points.clone());
                carries.push(Carried { target: x.target.clone(), rest: x.rest, points: all(x.rest, &of) });
            }
        }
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
    c.carries = carries;
    Some(keep)
}

/// Trim a clip to a new start and length (its contents stay where they are in time).
pub fn trim(set: &mut Set, clip: u64, start: f64, length: f64) {
    let Some((_, c)) = set.clip(clip) else { return };
    let c = c.clone();
    let delta = start - c.start;
    // Moving the start left reveals earlier sound (offset back), right skips some.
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
            // Earlier: what came before, round and round.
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
        lines_in(x).for_each(|p| *p = piece(p, delta, f64::MAX));
        // Its takes with it: another chosen later is in the same place. From before a sound begins
        // it's quiet till it does.
        let takes = x.takes.iter_mut().map(|t| (&mut t.notes, &mut t.audio));
        for (notes, audio) in takes.chain([(&mut x.notes, &mut x.audio)]) {
            notes.iter_mut().for_each(|n| n.start -= delta);
            notes.retain(|n| n.start >= -1e-9);
            if let Some(p) = audio {
                p.offset += audio_shift;
            }
        }
    }
}

/// How far clips can go together, of so many beats and rows: they stop where the first of them has to, and
/// so stay as they are to each other.
pub fn as_far(set: &Set, clips: &[u64], by: f64, rows: i32, order: &[u64]) -> (f64, i32) {
    let found = || clips.iter().filter_map(|c| set.clip(*c));
    let first = found().map(|(_, c)| c.start).reduce(f64::min).unwrap_or(0.0);
    let on = || found().filter_map(|(t, _)| order.iter().position(|x| *x == t.id)).map(|i| i as i32);
    let (top, bottom) = (on().min().unwrap_or(0), on().max().unwrap_or(0));
    (by.max(-first), rows.min(order.len() as i32 - 1 - bottom).max(-top))
}

/// Move clips by a number of beats and track rows (among `order`, the tracks as shown). A clip
/// only lands on a track that plays its kind; others stay on their track. With `copy` the
/// originals stay and moved copies are made. Returns the moved (or new) clips' ids.
pub fn move_clips(set: &mut Set, clips: &[u64], by: f64, rows: i32, order: &[u64], copy: bool) -> Vec<u64> {
    let (by, rows) = as_far(set, clips, by, rows, order);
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

/// What's just been played over a clip's notes is instead of them, and they're a take to go back to.
pub fn instead(set: &mut Set, clip: u64, new: &[Note]) {
    let Some(c) = set.clip_mut(clip) else { return };
    let mut old = c.notes.clone();
    for n in new {
        if let Some(i) = old.iter().rposition(|o| o == n) {
            old.remove(i);
        }
    }
    let take = |k: usize, notes: Vec<Note>| Take { name: take_name(k, false), notes, audio: None };
    if !c.takes.iter().any(|t| t.notes == old) {
        c.takes.push(take(c.takes.len(), old));
    }
    c.takes.push(take(c.takes.len(), new.to_vec()));
    c.notes = new.to_vec();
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
/// notes; a recording goes back to being played once, from where it set off.
pub fn set_looping(set: &mut Set, clip: u64, on: bool) {
    let Some((_, c)) = set.clip(clip) else { return };
    let from = c.looped.map_or(0.0, |l| if l.from < l.end { l.from } else { 0.0 });
    let into = sound_seconds(set, c, c.start + from);
    let Some(c) = set.clip_mut(clip) else { return };
    match (on, c.looped) {
        (true, None) => c.looped = Some(Looped { start: 0.0, end: c.length, from: 0.0 }),
        (false, Some(l)) if c.audio.is_some() => {
            c.looped = None;
            c.length = c.length.min(l.end - from);
            let takes = c.takes.iter_mut().filter_map(|t| t.audio.as_mut());
            takes.chain(c.audio.as_mut()).for_each(|p| p.offset += into);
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
    // Straight after, or after whatever's there already.
    let mut by = hi - lo;
    for _ in 0..10_000 {
        let there = clips.iter().filter_map(|id| set.clip(*id)).find_map(|(t, c)| {
            let (from, to) = (c.start + by, c.start + by + c.length);
            let over = t.clips.iter().find(|x| x.start < to - 1e-6 && from < x.start + x.length - 1e-6)?;
            Some(over.start + over.length - c.start)
        });
        match there {
            Some(further) => by = further.max(by + 1e-3),
            None => break,
        }
    }
    move_clips(set, clips, by, 0, &order, true)
}

/// Take a stretch out of a recording. What comes after stays where it is, in time with the song; or
/// it (and the rest of that recording, if it's been cut already) moves up to close the gap. The
/// piece after it, or before, to go on with.
pub fn cut_out(set: &mut Set, clip: u64, from: f64, to: f64, close: bool) -> Option<u64> {
    let (track, c) = set.clip(clip).map(|(t, c)| (t.id, c.clone()))?;
    let sound = c.audio.as_ref()?.sound;
    let (from, to) = (from.max(c.start), to.min(c.start + c.length));
    if to <= from + 1e-6 {
        return None;
    }
    let after = split(set, clip, to);
    let gone = split(set, clip, from).unwrap_or(clip);
    let t = set.track_mut(track)?;
    t.clips.retain(|x| x.id != gone);
    if close {
        let its = |x: &&mut Clip| x.start > to - 1e-6 && x.audio.as_ref().is_some_and(|a| a.sound == sound);
        t.clips.iter_mut().filter(its).for_each(|x| x.start -= to - from);
    }
    after.or((gone != clip).then_some(clip))
}

/// Take out what a clip has between two beats, leaving a gap. Gives what's left of it.
pub fn empty(set: &mut Set, clip: u64, from: f64, to: f64) -> Vec<u64> {
    let Some((track, start, end)) = set.clip(clip).map(|(t, c)| (t.id, c.start, c.start + c.length)) else {
        return vec![];
    };
    if to <= start + 1e-6 || from >= end - 1e-6 {
        return vec![clip];
    }
    let after = split(set, clip, to);
    let gone = split(set, clip, from).unwrap_or(clip);
    if let Some(t) = set.track_mut(track) {
        t.clips.retain(|x| x.id != gone);
    }
    (gone != clip).then_some(clip).into_iter().chain(after).collect()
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

/// Turn a recording round: what's in the clip plays from its end to its start. Twice is as it was.
pub fn turn(set: &mut Set, clip: u64) {
    let Some(c) = set.clip(clip).map(|c| c.1.clone()) else { return };
    let Some(p) = &c.audio else { return };
    let along = crate::stretch::sound_at(set, &c, p, c.extent()) - p.offset;
    let Some(c) = set.clip_mut(clip) else { return };
    // Its takes with it: another chosen later goes the same way.
    let takes = c.takes.iter_mut().filter_map(|t| t.audio.as_mut());
    for p in takes.chain(c.audio.as_mut()) {
        p.offset += along;
        p.reverse = !p.reverse;
    }
}
