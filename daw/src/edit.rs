// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Edits on a set, as plain functions: what the arrangement and the piano roll do to clips and
//! notes, kept apart from the window so they can be tested on their own.

use std::sync::Arc;

use crate::instrument::Expression;
use crate::model::{
    AudioPart, Carried, Clip, Device, Instrument, Kind, Looped, MeterChange, Moved, Note, Pin, Point, Set, Take,
    TempoChange, Touch, Track, along,
};
use crate::time;
use crate::ui::roll::Under;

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

/// The parts of a song, by its markers: where each begins and ends, and what it's called.
pub fn parts(set: &Set) -> Vec<(f64, f64, String)> {
    let mut m: Vec<_> = set.markers.iter().map(|m| (m.beat, m.name.clone())).collect();
    m.sort_by(|a, b| a.0.total_cmp(&b.0));
    let ends: Vec<f64> = m.iter().skip(1).map(|m| m.0).chain([set.length()]).collect();
    m.into_iter().zip(ends).filter(|(m, end)| *end > m.0 + 1e-6).map(|(m, end)| (m.0, end, m.1)).collect()
}

/// Whether a track's notes are a tune, to go up or down with the song, and not drums or the pieces of
/// a recording, where each key's a sound of its own.
fn has_tune(t: &crate::model::Track) -> bool {
    use crate::model::Instrument;
    t.kind == crate::model::Kind::Instrument
        && !t.name.to_lowercase().contains("drum")
        && match &t.instrument {
            i if i.is_drums() => false,
            Instrument::Sampler { sample: Some(r), .. } => r.chops.is_empty(),
            _ => true,
        }
}

/// Move the whole song up or down by semitones: every tune, wherever it's kept. False, and nothing
/// moved, if some note would go off the end of the keys.
pub fn shift_song(set: &mut Set, by: i32) -> bool {
    let mut s = set.clone();
    let mut fits = true;
    for t in s.tracks.iter_mut().filter(|t| has_tune(t)) {
        for f in &mut t.note_fx {
            // Or it'd be put back into the scale it was in.
            if let crate::notefx::Does::Scale { root, .. } = &mut f.does {
                *root = (*root as i32 + by).rem_euclid(12) as u8;
            }
        }
        let clips = t.clips.iter_mut().chain(t.slots.iter_mut().map(|s| &mut s.clip));
        for c in clips {
            for n in c.notes.iter_mut().chain(c.takes.iter_mut().flat_map(|t| &mut t.notes)) {
                let key = n.key as i32 + by;
                fits &= (0..=127).contains(&key);
                n.key = key.clamp(0, 127) as u8;
            }
        }
    }
    if fits {
        sung(&mut s).for_each(|(_, a)| a.behind += by);
        *set = s;
    }
    fits
}

/// Turn a song in a major key minor, or the other way, from the same first note: the three notes that differ
/// between them go down or up a semitone, wherever they are.
pub fn turn_song(set: &mut Set, root: u8, to_minor: bool) {
    // Steps above the first note, in major and in minor.
    const DIFFER: [(u8, u8); 3] = [(4, 3), (9, 8), (11, 10)];
    let turned = |key: u8| {
        let step = (key + 12 - root % 12) % 12;
        let differs = DIFFER.iter().find(|d| step == if to_minor { d.0 } else { d.1 });
        match differs {
            Some(_) if to_minor => key.saturating_sub(1),
            Some(_) => (key + 1).min(127),
            None => key,
        }
    };
    let (was, now) = if to_minor { (0, 1) } else { (1, 0) };
    for t in set.tracks.iter_mut().filter(|t| has_tune(t)) {
        for f in &mut t.note_fx {
            // Or it'd be put back into the scale it was in.
            if let crate::notefx::Does::Scale { root: r, scale } = &mut f.does
                && (*r, *scale) == (root % 12, was)
            {
                *scale = now;
            }
        }
        for c in t.clips.iter_mut().chain(t.slots.iter_mut().map(|s| &mut s.clip)) {
            for n in c.notes.iter_mut().chain(c.takes.iter_mut().flat_map(|t| &mut t.notes)) {
                n.key = turned(n.key);
            }
        }
    }
}

/// Whether there's singing or playing recorded, which can't be turned with the notes.
pub fn has_sung(set: &Set) -> bool {
    sung(&mut set.clone()).next().is_some()
}

/// The recordings there are to go up or down with the song: singing and playing, not drums.
fn sung(set: &mut Set) -> impl Iterator<Item = (f64, &mut AudioPart)> {
    let drums = |n: &str| ["drum", "beat", "perc", "kick", "snare", "clap", "hat"].iter().any(|d| n.contains(d));
    let tracks = set.tracks.iter_mut().filter(move |t| !drums(&t.name.to_lowercase()));
    let clips = tracks.flat_map(|t| t.clips.iter_mut().chain(t.slots.iter_mut().map(|s| &mut s.clip)));
    clips.filter(move |c| !drums(&c.name.to_lowercase())).flat_map(|c| {
        let at = c.start;
        c.audio.iter_mut().chain(c.takes.iter_mut().filter_map(|t| t.audio.as_mut())).map(move |a| (at, a))
    })
}

/// Whether any of it's in another key than the song, which has been moved without it.
pub fn left_behind_key(set: &Set) -> bool {
    sung(&mut set.clone()).any(|(_, a)| a.behind != 0)
}

/// Move what's been sung and played to the song to the key the song's in now, each by as much as it's
/// out, and no faster or slower.
pub fn shift_sung(set: &mut Set) {
    let was = Set { tempo_changes: set.tempo_changes.clone(), tempo: set.tempo, ..Set::default() };
    for (at, a) in sung(set).filter(|(_, a)| a.behind != 0) {
        a.transpose = (a.transpose + std::mem::take(&mut a.behind) as f32).clamp(-24.0, 24.0);
        // At its own speed, it'd go faster or slower with its pitch, as a tape does.
        a.warp = a.warp.or(Some(time::tempo_at(&was, at)));
    }
}

/// Fade the end of the song to nothing, on Master (in place of the last such fade, if it's been
/// done before). How many bars that takes.
pub fn fade_out(set: &mut Set) -> u32 {
    let end = set.length();
    let bars = |n: u32| (0..n).fold(end, |at, _| crate::time::bar_of(set, (at - 1e-3).max(0.0)).1);
    let total = crate::time::bar_of(set, end - 1e-3).0 + 1;
    let n = if total >= 32 { 8 } else { 4.min(total) };
    let from = bars(n);
    let volume = set.master.volume;
    let l = set.master.lane_mut(&crate::model::Target::Volume);
    let was = l.points.len();
    if was >= 3 && l.points[was - 1].value <= -59.9 {
        l.points.truncate(was - 3);
    }
    let start = along(&l.points, from).unwrap_or(volume);
    l.points.retain(|p| p.beat < from - 1e-6);
    // Slowly at first, as a hand on a fader would.
    for (at, down) in [(0.0, 0.0), (0.6, 12.0)] {
        l.points.push(Point { beat: from + (end - from) * at, value: (start - down).max(-59.0), bend: 0.0 });
    }
    l.points.push(Point { beat: end, value: -60.0, bend: 0.0 });
    l.on = true;
    n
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

/// What a copy's called: the next number after its name that no track has. A copy of "Pad 2" is "Pad 3".
pub(crate) fn next_name(set: &Set, name: &str) -> String {
    let stem = match name.rsplit_once(' ') {
        Some((stem, n)) if n.parse::<u32>().is_ok() && !stem.is_empty() => stem,
        _ => name,
    };
    let mut n = 2;
    loop {
        let next = format!("{stem} {n}");
        if set.tracks.iter().all(|t| t.name != next) {
            return next;
        }
        n += 1;
    }
}

/// A copy of a track beside it, with everything on it (the copy's id). What points inside the
/// track (its automation, its modulators) points inside the copy.
pub fn duplicate_track(set: &mut Set, id: u64) -> Option<u64> {
    let all = family(set, id);
    let at = past(set, id);
    let mut made = std::collections::HashMap::new();
    let mut copies = vec![];
    for of in &all {
        let t = copy_of(set, *of)?;
        made.insert(*of, t.id);
        copies.push(t);
        // In place already, for the next one's name to be another.
        set.tracks.push(copies.last()?.clone());
    }
    set.tracks.truncate(set.tracks.len() - copies.len());
    // What's between them is between the copies.
    let to = |x: &mut u64| *x = made.get(x).copied().unwrap_or(*x);
    for t in &mut copies {
        t.output.iter_mut().for_each(to);
        t.devices.iter_mut().filter_map(|d| d.sidechain.as_mut()).for_each(to);
        t.sends.iter_mut().for_each(|s| to(&mut s.to));
        t.hears.iter_mut().for_each(|h| to(&mut h.track));
        t.instrument.voice_mut().and_then(|v| v.as_mut()).into_iter().for_each(to);
    }
    set.tracks.splice(at..at, copies);
    made.get(&id).copied()
}

/// One track, as another with ids of its own.
fn copy_of(set: &mut Set, id: u64) -> Option<Track> {
    let t = set.track(id)?.clone();
    let name = next_name(set, &t.name);
    Some(Track { name, ..renew(set, t) })
}

/// A track with ids of its own, and all that's on it, whichever song it's from. What points inside it
/// (its automation, its modulators) still does.
pub(crate) fn renew(set: &mut Set, mut t: Track) -> Track {
    t.id = set.new_id();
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
    let mut knobs = std::collections::HashMap::new();
    for m in &mut t.mods {
        let new = set.new_id();
        knobs.insert(m.id, new);
        m.id = new;
    }
    let targets = t.automation.iter_mut().map(|l| &mut l.target);
    let clips = t.clips.iter_mut().chain(t.slots.iter_mut().map(|s| &mut s.clip));
    let targets = targets.chain(clips.flat_map(|c| c.carries.iter_mut().map(|x| &mut x.target)));
    for g in targets.chain(t.mods.iter_mut().flat_map(|m| m.routes.iter_mut().map(|r| &mut r.target))) {
        if let crate::model::Target::Device { device, .. } = g
            && let Some(new) = devices.get(device)
        {
            *device = *new;
        }
        if let crate::model::Target::Knob { knob } = g
            && let Some(new) = knobs.get(knob)
        {
            *knob = *new;
        }
    }
    t
}

/// How many effects from `i` go together: a split and all in it, or one.
fn unit(devs: &[Device], i: usize) -> usize {
    if devs[i].kind == "split" { 1 + devs[i + 1..].iter().take_while(|d| d.part.is_some()).count() } else { 1 }
}

/// Where an effect would go, moved earlier (-1) or later (1): within its part if it's in one, and
/// otherwise past the next whole split or effect. What's taken out, and where it's put back.
fn effect_move(devs: &[Device], id: u64, by: i32) -> Option<(std::ops::Range<usize>, usize)> {
    let i = devs.iter().position(|d| d.id == id)?;
    let part = devs[i].part;
    if part.is_some() {
        let from = devs[..i].iter().rposition(|d| d.part.is_none())? + 1;
        let same = |d: &Device| d.part == part;
        let to = if by < 0 {
            from + devs[from..i].iter().rposition(same)?
        } else {
            i + 1 + devs[i + 1..].iter().take_while(|d| d.part.is_some()).position(same)?
        };
        return Some((i..i + 1, to));
    }
    let n = unit(devs, i);
    if by < 0 {
        Some((i..i + n, devs[..i].iter().rposition(|d| d.part.is_none())?))
    } else {
        let next = i + n;
        (next < devs.len()).then(|| (i..i + n, i + unit(devs, next)))
    }
}

pub fn can_move_effect(devs: &[Device], id: u64, by: i32) -> bool {
    effect_move(devs, id, by).is_some()
}

pub fn move_effect(devs: &mut Vec<Device>, id: u64, by: i32) {
    if let Some((what, to)) = effect_move(devs, id, by) {
        let moved: Vec<Device> = devs.drain(what).collect();
        devs.splice(to..to, moved);
    }
}

/// Take out an effect (and a split's with it, all that's in it). The ids that went.
pub fn remove_effect(devs: &mut Vec<Device>, id: u64) -> Vec<u64> {
    let Some(i) = devs.iter().position(|d| d.id == id) else { return vec![] };
    let n = unit(devs, i);
    devs.drain(i..i + n).map(|d| d.id).collect()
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
            // Backwards, a note begins where it ended.
            let (a, b) = (at(h.at), at(h.at + h.length));
            let (a, b) = (a.min(b).max(0.0), a.max(b).min(long));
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
    // Next to the recording it came from.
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
fn meant(notes: &[Note]) -> f64 {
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

/// The controllers that were moved while recording, each with its points over the song's beats.
pub fn recorded_moves(events: &[crate::audio::RecNote]) -> Vec<Moved> {
    let mut out: Vec<Moved> = vec![];
    for e in events {
        let crate::audio::Played::Moved(ctl) = e.what else { continue };
        let p = Point { beat: e.beat, value: e.velocity, bend: 0.0 };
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
        // As far as one line from the last point kept does for everything between.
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

/// Put a point on a line where it's going by, so that it goes just as it did.
pub fn cut_line(p: &mut Vec<Point>, at: f64) {
    let i = p.partition_point(|x| x.beat < at - 1e-9);
    if i == 0 || i >= p.len() || (p[i].beat - at).abs() < 1e-9 {
        return;
    }
    let Some(value) = along(p, at) else { return };
    let (a, b) = (p[i - 1], p[i]);
    // A part of a bend is as much of one.
    let part = ((at - a.beat) / (b.beat - a.beat)) as f32;
    p[i - 1].bend = a.bend * part;
    p.insert(i, Point { beat: at, value, bend: a.bend * (1.0 - part) });
}

/// Every line of automation there is.
fn lines(set: &mut Set) -> impl Iterator<Item = &mut Vec<Point>> {
    set.tracks.iter_mut().chain(std::iter::once(&mut set.master)).flat_map(|t| &mut t.automation).map(|l| &mut l.points)
}

/// Cut the clips that a beat falls inside, so what's after it can go its own way.
fn cut_clips(set: &mut Set, at: f64) {
    let across: Vec<u64> = set
        .tracks
        .iter()
        .flat_map(|t| &t.clips)
        .filter(|c| c.start < at - 1e-6 && c.start + c.length > at + 1e-6)
        .map(|c| c.id)
        .collect();
    for c in across {
        split(set, c, at);
    }
}

/// Make room: so many empty bars before the one that starts at (or holds) a beat, on every
/// track. Everything after moves along: clips, automation, tempo, time signatures and markers.
pub fn insert_bars(set: &mut Set, beat: f64, bars: u32) {
    let (bar, at, _) = time::bar_of(set, beat.max(0.0));
    set.meters.iter_mut().filter(|m| m.bar >= bar && m.bar > 0).for_each(|m| m.bar += bars);
    let len = time::bar_start(set, bar + bars) - at;
    cut_clips(set, at);
    for t in &mut set.tracks {
        t.clips.iter_mut().filter(|c| c.start >= at - 1e-6).for_each(|c| c.start += len);
    }
    for p in lines(set) {
        cut_line(p, at);
        // A line on its way somewhere waits where it is.
        let held = along(p, at).filter(|_| p.first().is_some_and(|f| f.beat < at - 1e-9));
        let i = p.partition_point(|x| x.beat < at - 1e-9);
        let moving = i < p.len();
        p[i..].iter_mut().for_each(|x| x.beat += len);
        if let Some(value) = held.filter(|_| moving) {
            p.insert(i, Point { beat: at, value, bend: 0.0 });
        }
    }
    set.tempo_changes.iter_mut().filter(|c| c.beat >= at - 1e-6 && c.beat > 0.0).for_each(|c| c.beat += len);
    set.markers.iter_mut().filter(|m| m.beat >= at - 1e-6 && m.beat > 0.0).for_each(|m| m.beat += len);
    for b in [&mut set.loop_start, &mut set.loop_end] {
        if *b > at + 1e-6 {
            *b += len;
        }
    }
}

/// Take bars out, on every track: from the one a beat falls in, so many of them. What's after
/// closes up.
pub fn remove_bars(set: &mut Set, beat: f64, bars: u32) {
    let was_long = set.length();
    let (bar, from, _) = time::bar_of(set, beat.max(0.0));
    let to = time::bar_start(set, bar + bars);
    let len = to - from;
    cut_clips(set, from);
    cut_clips(set, to);
    for t in &mut set.tracks {
        t.clips.retain(|c| c.start < from - 1e-6 || c.start >= to - 1e-6);
        t.clips.iter_mut().filter(|c| c.start >= to - 1e-6).for_each(|c| c.start -= len);
    }
    for p in lines(set) {
        if p.is_empty() {
            continue;
        }
        cut_line(p, from);
        cut_line(p, to);
        // What it had got to on either side stays, a step where they meet.
        p.retain(|x| x.beat <= from + 1e-9 || x.beat >= to - 1e-9);
        p.iter_mut().filter(|x| x.beat >= to - 1e-9).for_each(|x| x.beat -= len);
    }
    // The tempo after is what it was.
    let bpm = time::tempo_at(set, to);
    set.tempo_changes.retain(|c| c.beat < from - 1e-6 || c.beat >= to - 1e-6);
    set.tempo_changes.iter_mut().filter(|c| c.beat >= to - 1e-6).for_each(|c| c.beat -= len);
    if (time::tempo_at(set, from) - bpm).abs() > 1e-6 {
        if from < 1e-6 {
            set.tempo = bpm;
        } else {
            set.tempo_changes.push(TempoChange { beat: from, bpm, smooth: false });
            set.tempo_changes.sort_by(|a, b| a.beat.total_cmp(&b.beat));
        }
    }
    let after = time::meter_at_bar(set, bar + bars);
    set.meters.retain(|m| m.bar < bar || m.bar >= bar + bars);
    set.meters.iter_mut().filter(|m| m.bar >= bar + bars).for_each(|m| m.bar -= bars);
    if time::meter_at_bar(set, bar) != after {
        set.meters.push(MeterChange { bar, num: after.0, den: after.1 });
        set.meters.sort_by_key(|m| m.bar);
    }
    // A part that only lost its beginning still has its name.
    let left = set.markers.iter().filter(|m| m.beat >= from - 1e-6 && m.beat < to - 1e-6);
    let left = left.max_by(|a, b| a.beat.total_cmp(&b.beat)).cloned();
    let goes_on = to < was_long - 1e-6 && !set.markers.iter().any(|m| (m.beat - to).abs() < 1e-6);
    set.markers.retain(|m| m.beat < from - 1e-6 || m.beat >= to - 1e-6);
    if let Some(m) = left.filter(|_| goes_on) {
        set.markers.push(crate::model::Marker { beat: from, ..m });
        set.markers.sort_by(|a, b| a.beat.total_cmp(&b.beat));
    }
    set.markers.iter_mut().filter(|m| m.beat >= to - 1e-6).for_each(|m| m.beat -= len);
    let back = |b: f64| if b >= to { b - len } else { b.min(from) };
    let (a, b) = (back(set.loop_start), back(set.loop_end));
    (set.loop_start, set.loop_end) = if b > a + 1e-6 { (a, b) } else { (from, from + time::bar_of(set, from).2) };
}

/// Play bars again: a copy of them straight after, on every track, and what followed after that.
pub fn repeat_bars(set: &mut Set, beat: f64, bars: u32) {
    let bar = time::bar_of(set, beat.max(0.0)).0;
    let to = time::bar_start(set, bar + bars);
    copy_bars(set, beat, bars, to);
}

/// Put what's in some bars in again further on: right after them, or at a later bar.
fn copy_bars(set: &mut Set, beat: f64, bars: u32, dest: f64) {
    let (bar, from, _) = time::bar_of(set, beat.max(0.0));
    let to = time::bar_start(set, bar + bars);
    let by = dest - from;
    cut_clips(set, from);
    cut_clips(set, to);
    cut_clips(set, dest);
    let was = set.clone();
    insert_bars(set, dest, bars);
    let ids: Vec<u64> = set.tracks.iter().map(|t| t.id).collect();
    for (id, old) in ids.into_iter().zip(&was.tracks) {
        for c in old.clips.iter().filter(|c| c.start >= from - 1e-6 && c.start < to - 1e-6) {
            let copy = Clip { id: set.new_id(), start: c.start + by, ..c.clone() };
            if let Some(t) = set.track_mut(id) {
                t.clips.push(copy);
            }
        }
    }
    let mut old = was;
    let before: Vec<Vec<Point>> = lines(&mut old).map(|p| p.clone()).collect();
    for (p, mut b) in lines(set).zip(before) {
        // One that stays where it is does so already.
        if !b.iter().any(|x| x.beat > from && x.beat < to)
            && along(&b, from) == along(&b, to)
            && along(&b, from) == along(&b, dest)
        {
            continue;
        }
        cut_line(&mut b, from);
        cut_line(&mut b, to);
        let again = b.iter().filter(|x| x.beat >= from - 1e-9 && x.beat <= to + 1e-9);
        // After the ones already at its ends.
        p.extend(again.map(|x| Point { beat: x.beat + by, ..*x }));
        p.sort_by(|a, b| a.beat.total_cmp(&b.beat));
        p.dedup_by(|a, b| (a.beat - b.beat).abs() < 1e-9 && a.value == b.value);
    }
}

/// The bars a part of the song lasts for: where it starts, and how many. (None, if it doesn't begin and
/// end with a bar.)
pub fn part_bars(set: &Set, marker: usize) -> Option<(f64, u32)> {
    let m = set.markers.get(marker)?;
    let (from, to, _) = parts(set).into_iter().find(|p| (p.0 - m.beat).abs() < 1e-6)?;
    let (a, start, _) = time::bar_of(set, from + 1e-6);
    // The last goes on to the end of the bar the music ends in.
    let (b, end, _) = time::bar_of(set, to - 1e-6);
    let whole = end < to && (start - from).abs() < 1e-3;
    let next = time::bar_start(set, b + 1);
    let last = !set.markers.iter().any(|x| x.beat > from + 1e-6);
    (whole && (last || (next - to).abs() < 1e-3)).then_some((start, b + 1 - a))
}

/// Whether a part can change places with the one after it.
pub fn can_go_later(set: &Set, marker: usize) -> bool {
    // Where the speed or the beat changes, they'd be other bars there.
    set.tempo_changes.is_empty()
        && set.meters.is_empty()
        && part_bars(set, marker).is_some()
        && part_bars(set, marker + 1).is_some()
}

/// Play a part of the song twice, the second time by the same name.
pub fn part_twice(set: &mut Set, marker: usize) {
    let Some((from, n)) = part_bars(set, marker) else { return };
    let to = time::bar_start(set, time::bar_of(set, from + 1e-6).0 + n);
    let name = set.markers[marker].name.clone();
    repeat_bars(set, from, n);
    set.markers.push(crate::model::Marker { beat: to, name });
    set.markers.sort_by(|a, b| a.beat.total_cmp(&b.beat));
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

/// Have a part of the song change places with the one after it, music and all.
pub fn part_later(set: &mut Set, marker: usize) {
    if !can_go_later(set, marker) {
        return;
    }
    let (Some((from, n)), Some((next, m))) = (part_bars(set, marker), part_bars(set, marker + 1)) else { return };
    let dest = time::bar_start(set, time::bar_of(set, next + 1e-6).0 + m);
    let name = set.markers[marker].name.clone();
    copy_bars(set, from, n, dest);
    set.markers.push(crate::model::Marker { beat: dest, name });
    set.markers.sort_by(|a, b| a.beat.total_cmp(&b.beat));
    remove_bars(set, from, n);
}

/// The longest thing that's still a loop to make a song of, in bars.
pub const LOOP_BARS: usize = 16;

/// What a track's for in a song, as near as can be told.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    Drums,
    Bass,
    /// What the rest stands on: chords, mostly.
    Bed,
    /// What's listened to: a tune, or a voice.
    Tune,
}

pub fn role(t: &crate::model::Track) -> Role {
    let name = format!("{} {}", t.name, t.instrument.label()).to_lowercase();
    let is = |words: &[&str]| words.iter().any(|w| name.contains(w));
    if t.kind == Kind::Audio {
        // Its instrument's of no account.
        let name = t.name.to_lowercase();
        return match () {
            _ if ["drum", "beat", "perc"].iter().any(|w| name.contains(w)) => Role::Drums,
            _ if name.contains("bass") => Role::Bass,
            _ => Role::Tune,
        };
    }
    if t.instrument.is_drums() || is(&["drum", "perc"]) {
        return Role::Drums;
    }
    let notes: Vec<&Note> = t.clips.iter().flat_map(|c| &c.notes).collect();
    let many = notes.len().max(1) as f64;
    if is(&["bass"]) || !notes.is_empty() && notes.iter().map(|n| n.key as f64).sum::<f64>() / many < 47.0 {
        return Role::Bass;
    }
    // Several at a time are chords.
    let at_once = |c: &Clip, n: &Note| c.notes.iter().filter(|o| (o.start - n.start).abs() < 0.05).count();
    let thick: usize = t.clips.iter().flat_map(|c| c.notes.iter().map(|n| at_once(c, n))).sum();
    if thick as f64 / many > 1.8 || is(&["pad", "chord"]) { Role::Bed } else { Role::Tune }
}

/// What's in the grid, if there's nothing on the timeline: whether there's a song to be made of that.
pub fn only_in_grid(set: &Set) -> bool {
    let full = |c: &Clip| !c.notes.is_empty() || c.audio.is_some();
    set.tracks.iter().all(|t| t.clips.is_empty()) && set.tracks.iter().flat_map(|t| &t.slots).any(|s| full(&s.clip))
}

/// The grid laid out along the timeline, a row after another: each for about eight bars and marked with its
/// name, or if there's only one, once round, as a loop. How many rows.
pub fn lay_out(set: &mut Set) -> usize {
    let full = |c: &Clip| !c.notes.is_empty() || c.audio.is_some();
    let once = |c: &Clip| c.looped.map_or(c.length, |l| l.end - l.start).max(0.25);
    let mut rows: Vec<(String, Vec<(u64, Clip)>)> = vec![];
    for scene in &set.scenes {
        let of = |t: &crate::model::Track| {
            t.slots.iter().find(|s| s.scene == scene.id && full(&s.clip)).map(|s| (t.id, s.clip.clone()))
        };
        let clips: Vec<_> = set.tracks.iter().filter_map(of).collect();
        if !clips.is_empty() {
            rows.push((scene.name.clone(), clips));
        }
    }
    let many = rows.len() > 1;
    let mut at = 0.0;
    for (name, clips) in &rows {
        let bar = time::bar_of(set, at).2;
        let round = clips.iter().map(|(_, c)| once(c)).fold(0.0, f64::max);
        let round = (round / bar - 1e-6).ceil().max(1.0) * bar;
        let long = if many { round * (8.0 * bar / round).round().max(1.0) } else { round };
        for (track, c) in clips {
            let id = set.new_id();
            let mut c = Clip { id, start: at, ..c.clone() };
            // One that's as long as it's to be needn't go round.
            if c.looped.is_some_and(|l| l.start == 0.0 && l.from == 0.0 && l.end >= long - 1e-6) {
                c.looped = None;
            }
            c.length = long;
            if let Some(t) = set.tracks.iter_mut().find(|t| t.id == *track) {
                t.clips.push(c);
            }
        }
        if many {
            set.markers.push(crate::model::Marker { beat: at, name: name.clone() });
        }
        at += long;
    }
    (set.loop_start, set.loop_end) = (0.0, at.max(1.0));
    set.looping = !many;
    rows.len()
}

/// A loop made into a song: laid out with a start, a build, the whole of it, a break and an end,
/// each marked, by bringing its tracks in and out. What the parts were called, or why not.
pub fn make_song(set: &mut Set) -> Result<Vec<String>, &'static str> {
    let plays = |t: &&crate::model::Track| !t.clips.is_empty();
    let first = set.tracks.iter().flat_map(|t| &t.clips).map(|c| c.start).reduce(f64::min);
    let Some(first) = first else { return Err("There's nothing on the timeline to make a song of yet") };
    let from = time::bar_of(set, first.max(0.0)).0;
    let end = set.tracks.iter().flat_map(|t| &t.clips).map(|c| c.start + c.length).fold(0.0, f64::max);
    let bars = time::bar_of(set, (end - 1e-6).max(0.0)).0 + 1 - from;
    if bars as usize > LOOP_BARS {
        return Err("It's long enough to be a song already. Right-click the numbers along the top to repeat bars");
    }
    let mut roles: Vec<(u64, Role)> = set.tracks.iter().filter(plays).map(|t| (t.id, role(t))).collect();
    if roles.len() < 2 {
        return Err("Add another track first. A song's made by bringing them in and out, and there's only one");
    }
    // Something has to be there from the start.
    for spare in [Role::Tune, Role::Bass, Role::Drums] {
        if !roles.iter().any(|r| r.1 == Role::Bed)
            && let Some(r) = roles.iter_mut().find(|r| r.1 == spare)
        {
            r.1 = Role::Bed;
        }
    }
    let has = |r: Role| roles.iter().any(|x| x.1 == r);
    use Role::*;
    // With no tune to hold back, the bass is.
    let build: &[Role] = if has(Tune) { &[Bed, Drums, Bass] } else { &[Bed, Drums] };
    let pause: &[Role] = if has(Tune) { &[Bed, Tune] } else { &[Bed, Bass] };
    let all: &[Role] = &[Bed, Drums, Bass, Tune];
    let who = |of: &[Role]| roles.iter().filter(|r| of.contains(&r.1)).map(|r| r.0).collect::<Vec<u64>>();
    // About eight bars each, and the main part twice that.
    let some = ((8.0 / bars as f64).round() as usize).max(1);
    let most = if bars > 8 { some } else { some * 2 };
    let mut parts = vec![("Start", some, who(&[Bed]))];
    if who(build).len() < roles.len() && who(build).len() > who(&[Bed]).len() {
        parts.push(("Build", some, who(build)));
    }
    parts.push(("Main", most, who(all)));
    parts.push(("Break", some, who(pause)));
    parts.push(("Main again", most, who(all)));
    parts.push(("End", some, who(&[Bed])));

    if from > 0 {
        remove_bars(set, 0.0, from);
    }
    let long = time::bar_start(set, bars);
    let once: Vec<(u64, Vec<Clip>)> = set.tracks.iter().map(|t| (t.id, t.clips.clone())).collect();
    // This has the knobs' moves, the tempo and the rest go round with it.
    let times: usize = parts.iter().map(|p| p.1).sum();
    for _ in 1..times {
        repeat_bars(set, 0.0, bars);
    }
    set.markers.clear();
    set.tracks.iter_mut().for_each(|t| t.clips.clear());
    let mut at = 0.0;
    for (name, times, who) in &parts {
        set.markers.push(crate::model::Marker { beat: at, name: name.to_string() });
        for (id, clips) in once.iter().filter(|o| who.contains(&o.0)) {
            // One that's all of the loop goes round and round, as one; several are laid out again.
            let whole = matches!(&clips[..], [c] if c.start < 1e-6 && (c.length - long).abs() < 1e-6);
            for k in 0..if whole { 1 } else { *times } {
                for c in clips {
                    let mut new = Clip { id: set.new_id(), start: at + k as f64 * long + c.start, ..c.clone() };
                    if whole {
                        new.length = long * *times as f64;
                        if *times > 1 && new.looped.is_none() {
                            new.looped = Some(crate::model::Looped { start: 0.0, end: long, from: 0.0 });
                        }
                    }
                    if let Some(t) = set.track_mut(*id) {
                        t.clips.push(new);
                    }
                }
            }
        }
        at += long * *times as f64;
    }
    (set.looping, set.loop_start, set.loop_end) = (false, 0.0, at);
    Ok(parts.iter().map(|p| p.0.to_string()).collect())
}

/// The part of a line from `from` to `to`, its beats counted from `from`.
pub fn piece(p: &[Point], from: f64, to: f64) -> Vec<Point> {
    let mut all = p.to_vec();
    cut_line(&mut all, from);
    cut_line(&mut all, to);
    let p = &all;
    let mut out: Vec<Point> =
        p.iter().filter(|x| x.beat >= from && x.beat < to).map(|x| Point { beat: x.beat - from, ..*x }).collect();
    if out.first().is_none_or(|x| x.beat > 1e-9)
        && let Some(value) = along(p, from)
    {
        out.insert(0, Point { beat: 0.0, value, bend: 0.0 });
    }
    // On its way somewhere: it gets as far as it had.
    if p.last().is_some_and(|x| x.beat >= to)
        && let Some(value) = along(p, to)
    {
        out.push(Point { beat: to - from, value, bend: 0.0 });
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

/// Draw into a line: what's before and after stays as it was, right up to the new part's ends.
fn draw_into(l: &mut Vec<Point>, line: &[Point], rest: f32, extent: f64) {
    let (Some(a), Some(b)) = (line.first(), line.last()) else { return };
    let (v0, v1) = (along(l, a.beat).unwrap_or(rest), along(l, b.beat).unwrap_or(rest));
    let mut new = line.to_vec();
    if a.beat > 0.02 {
        new.insert(0, Point { beat: a.beat - 0.01, value: v0, bend: 0.0 });
    }
    if b.beat + 0.02 < extent {
        new.push(Point { beat: b.beat + 0.01, value: v1, bend: 0.0 });
    } else {
        l.retain(|x| x.beat < b.beat);
    }
    redraw(l, &new);
    thin(l, 0.004);
}

/// A line drawn under a clip's notes: into the clip's controller, or the notes it goes across
/// (the chosen ones only, if it crosses any of those).
pub fn draw_under(c: &mut Clip, under: Under, line: &[Point], chosen: &[usize]) {
    let (Some(a), Some(b)) = (line.first(), line.last()) else { return };
    match under {
        Under::Velocity => {}
        Under::Moved(ctl) => {
            let i = c.moved.iter().position(|x| x.ctl == ctl).unwrap_or_else(|| {
                c.moved.push(Moved { ctl, points: vec![Point { beat: 0.0, value: ctl.rest(), bend: 0.0 }] });
                c.moved.len() - 1
            });
            let extent = c.extent();
            draw_into(&mut c.moved[i].points, line, ctl.rest(), extent);
        }
        Under::Carried(i) => {
            let extent = c.extent();
            if let Some(x) = c.carries.get_mut(i) {
                if x.points.is_empty() {
                    x.points.push(Point { beat: 0.0, value: x.rest, bend: 0.0 });
                }
                draw_into(&mut x.points, line, x.rest, extent);
            }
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
            let rest = |beat| Point { beat, value: ctl.rest(), bend: 0.0 };
            let to = to.min(c.extent());
            if !c.moved.iter().any(|m| m.ctl == ctl) || to <= from {
                return;
            }
            draw_under(c, under, &[rest(from), rest(to)], &[]);
            c.moved.retain(|m| m.points.iter().any(|p| (p.value - m.ctl.rest()).abs() > 1e-3));
        }
        Under::Carried(i) => {
            let to = to.min(c.extent());
            let Some(rest) = c.carries.get(i).map(|x| x.rest).filter(|_| to > from) else { return };
            let p = |beat| Point { beat, value: rest, bend: 0.0 };
            draw_under(c, under, &[p(from), p(to)], &[]);
            // All of it at rest is nothing: the control's free again.
            let x = &mut c.carries[i];
            if x.points.iter().all(|p| (p.value - rest).abs() < 1e-3) {
                x.points.clear();
            }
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
                // Going round again: what was done last is what stays.
                new.retain(|x| x.beat < p.beat);
                new.push(p);
            }
            if new.is_empty() {
                continue;
            }
            let i = c.moved.iter().position(|x| x.ctl == m.ctl).unwrap_or_else(|| {
                // It rests until it's first moved.
                let rest = Point { beat: 0.0, value: m.ctl.rest(), bend: 0.0 };
                let before = Point { beat: (new[0].beat - 0.01).max(0.0), value: m.ctl.rest(), bend: 0.0 };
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
fn take_name(k: usize, part: bool) -> String {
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

/// A track, its layers, and if it's a group all that's in it, in the order they're listed.
pub fn family(set: &Set, id: u64) -> Vec<u64> {
    let within = |t: &Track| {
        // The shared effects have a place of their own, whatever they go to.
        if t.kind == Kind::Return {
            return false;
        }
        let (mut at, mut n) = (t.output, 0);
        while let Some(g) = at {
            if g == id {
                return true;
            }
            (at, n) = (set.track(g).and_then(|t| t.output), n + 1);
            if n > 64 {
                break;
            }
        }
        false
    };
    let own = |t: &Track| t.id == id || within(t);
    set.tracks.iter().filter(|t| own(t) || set.source(t.id).is_some_and(own)).map(|t| t.id).collect()
}

/// Put right what earlier versions could leave amiss, as a song's opened: what's in a group is under
/// it, a track's layers are under that, and the shared effects are under them all, and are only that.
/// A song that's in order is left as it is.
pub fn tidy(set: &mut Set) {
    // A shared effect that was made into a layer by mistake, in place of the track that was to be one.
    let taken: Vec<_> = set.tracks.iter().filter(|t| t.kind == Kind::Return).filter_map(|t| t.hears).collect();
    for h in taken {
        let Some(of) = set.track(h.track).map(|t| format!("{} layer ", t.name)) else { continue };
        let empty = |t: &Track| t.hears.is_none() && t.clips.is_empty() && t.slots.is_empty();
        let meant = |t: &&mut Track| t.kind == Kind::Instrument && t.name.starts_with(&of) && empty(t);
        if let Some(t) = set.tracks.iter_mut().find(meant) {
            t.hears = Some(h);
        }
    }
    for i in 0..set.tracks.len() {
        let t = &set.tracks[i];
        let (id, group) = (t.id, t.output);
        if t.kind == Kind::Return || t.hears.is_some() && set.source(id).is_none() {
            set.tracks[i].hears = None;
        }
        // In a group that isn't one, or in itself.
        if group.is_some_and(|g| set.track(g).is_none_or(|g| g.kind != Kind::Group)) || set.up_from(id).count() > 60 {
            set.tracks[i].output = None;
        }
    }
    for i in 0..set.tracks.len() {
        if let Some(of) = set.source(set.tracks[i].id) {
            set.tracks[i].output = of.output;
        }
    }
    let mut order: Vec<u64> = vec![];
    let own = |t: &&Track| t.kind != Kind::Return && t.output.is_none() && set.source(t.id).is_none();
    // The last to be looked at next is on the end.
    let mut left: Vec<u64> = set.tracks.iter().filter(own).map(|t| t.id).rev().collect();
    while let Some(id) = left.pop() {
        order.push(id);
        order.extend(set.layers(id).map(|t| t.id));
        let inside = set.children(id).filter(|t| t.kind != Kind::Return && set.source(t.id).is_none());
        left.extend(inside.map(|t| t.id).collect::<Vec<_>>().into_iter().rev());
    }
    order.extend(set.tracks.iter().filter(|t| t.kind == Kind::Return).map(|t| t.id));
    set.tracks.sort_by_key(|t| order.iter().position(|x| *x == t.id));
}

/// Take a track out of the list, with all that's in it, and put them back at a place found once
/// they're gone, in this group or none.
fn replant(set: &mut Set, id: u64, group: Option<u64>, at: impl FnOnce(&Set) -> usize) {
    let all = family(set, id);
    let layers: Vec<u64> = set.layers(id).map(|t| t.id).collect();
    let (mut moved, rest): (Vec<Track>, Vec<Track>) = set.tracks.drain(..).partition(|t| all.contains(&t.id));
    // A group comes before what's in it, however they were.
    moved.sort_by_key(|t| t.id != id);
    // And layers go where what they play along with goes.
    moved.iter_mut().filter(|t| t.id == id || layers.contains(&t.id)).for_each(|t| t.output = group);
    set.tracks = rest;
    let at = at(set).min(set.tracks.len());
    set.tracks.splice(at..at, moved);
}

/// Just past a track and all that's in it.
fn past(set: &Set, id: u64) -> usize {
    let all = family(set, id);
    set.tracks.iter().rposition(|t| all.contains(&t.id)).map_or(set.tracks.len(), |i| i + 1)
}

/// Move a track to where another is, as it's dragged over it: up to before it, down to after it.
/// Groups are like folders: what's put among a group's tracks is in it, what's put past them isn't,
/// and a group brings its own along. Over the master, it's last. A track and its layers are never
/// parted. Whether anything changed.
pub fn move_track(set: &mut Set, id: u64, over: u64) -> bool {
    let of = |s: &Set, id: u64| s.source(id).map(|t| t.id);
    let over = match (of(set, id), of(set, over)) {
        // A layer changes places only with the others.
        (Some(a), b) if b != Some(a) => return false,
        (Some(_), _) => over,
        (None, b) => b.unwrap_or(over),
    };
    let place = |s: &Set, id: u64| s.tracks.iter().position(|t| t.id == id);
    let Some(from) = place(set, id).filter(|_| !family(set, id).contains(&over)) else { return false };
    let shared = |t: &Track| t.kind == Kind::Return;
    let was: Vec<(u64, Option<u64>)> = set.tracks.iter().map(|t| (t.id, t.output)).collect();
    if over == set.master.id {
        if shared(&set.tracks[from]) {
            return false;
        }
        replant(set, id, None, |s| s.tracks.iter().position(shared).unwrap_or(s.tracks.len()));
    } else {
        let Some(to) = place(set, over) else { return false };
        // The shared effects have a place of their own, under the rest.
        if shared(&set.tracks[from]) != shared(&set.tracks[to]) {
            return false;
        }
        let o = &set.tracks[to];
        let into = o.kind == Kind::Group && !o.folded;
        // A shared effect goes on going where it goes.
        let beside = if shared(o) { set.tracks[from].output } else { o.output };
        match (from < to, into) {
            (true, true) => replant(set, id, Some(over), |s| place(s, over).map_or(0, |i| i + 1)),
            (true, false) => replant(set, id, beside, |s| past(s, over)),
            _ => replant(set, id, beside, |s| place(s, over).unwrap_or(0)),
        }
    }
    was != set.tracks.iter().map(|t| (t.id, t.output)).collect::<Vec<_>>()
}

/// Have a layer stop playing along: it's a track of its own, after the one it was a layer of.
pub fn free_layer(set: &mut Set, id: u64) {
    let of = set.source(id).map(|t| (t.id, t.output));
    set.track_mut(id).into_iter().for_each(|t| t.hears = None);
    if let Some((of, group)) = of {
        replant(set, id, group, |s| past(s, of));
    }
}

/// Put a track after another and all that's in it, in no group.
pub fn move_past(set: &mut Set, id: u64, by: u64) {
    if set.track(id).is_some() && !family(set, id).contains(&by) {
        replant(set, id, None, |s| past(s, by));
    }
}

/// Put a track in a group, after what's in it already; or in none, after the one it was in.
pub fn put_in_group(set: &mut Set, id: u64, group: Option<u64>) -> bool {
    let now = set.track(id).and_then(|t| t.output);
    if now == group || set.source(id).is_some() || group.is_some_and(|g| family(set, id).contains(&g)) {
        return false;
    }
    if set.track(id).is_some_and(|t| t.kind == Kind::Return) {
        set.track_mut(id).into_iter().for_each(|t| t.output = group);
        return true;
    }
    // Out of all of them, if it's in one in another.
    let (mut out, mut n) = (now, 0);
    while let Some(g) = out.and_then(|g| set.track(g)).and_then(|t| t.output) {
        (out, n) = (Some(g), n + 1);
        if n > 64 {
            break;
        }
    }
    let Some(by) = group.or(out) else { return false };
    replant(set, id, group, |s| past(s, by));
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::{Played, RecNote};
    use crate::model::{Ctl, Instrument};

    fn rec(beat: f64, key: u8, velocity: f32, on: bool, what: Played) -> RecNote {
        RecNote { beat, pass: 0, key, velocity, on, what, who: 0 }
    }

    #[test]
    fn effects_move_past_whole_splits() {
        let mut s = Set::default();
        let t = s.add_track("T", Instrument::kit());
        let a = s.add_device(t, "reverb").unwrap();
        let sp = s.add_device(t, "split").unwrap();
        let z = s.add_device(t, "delay").unwrap();
        let l1 = s.add_device_to(sp, 0, "chorus").unwrap();
        let h1 = s.add_device_to(sp, 1, "phaser").unwrap();
        let l2 = s.add_device_to(sp, 0, "filter").unwrap();
        let mut d = s.track(t).unwrap().devices.clone();
        let ids = |d: &[Device]| d.iter().map(|d| d.id).collect::<Vec<_>>();
        assert_eq!(ids(&d), [a, sp, l1, l2, h1, z]);
        // In a part, among its own.
        assert!(!can_move_effect(&d, h1, -1) && !can_move_effect(&d, h1, 1) && !can_move_effect(&d, l1, -1));
        move_effect(&mut d, l1, 1);
        assert_eq!(ids(&d), [a, sp, l2, l1, h1, z]);
        move_effect(&mut d, l1, -1);
        // Outside, past all of it; and all of it past them.
        move_effect(&mut d, a, 1);
        assert_eq!(ids(&d), [sp, l1, l2, h1, a, z]);
        move_effect(&mut d, sp, 1);
        assert_eq!(ids(&d), [a, sp, l1, l2, h1, z]);
        move_effect(&mut d, z, -1);
        assert_eq!(ids(&d), [a, z, sp, l1, l2, h1]);
        move_effect(&mut d, sp, -1);
        assert_eq!(ids(&d), [a, sp, l1, l2, h1, z]);
        assert_eq!(remove_effect(&mut d, l2), [l2]);
        assert_eq!(remove_effect(&mut d, sp), [sp, l1, h1]);
        assert_eq!(ids(&d), [a, z]);
    }

    #[test]
    fn chords_are_strummed_rolled_and_chopped() {
        let n = |key, start, length| Note { key, start, length, ..Default::default() };
        let chord = [n(67, 0.0, 2.0), n(60, 0.0, 2.0), n(64, 0.0, 2.0), n(50, 2.0, 1.0)];
        let s = strum(&chord, 0.05);
        assert_eq!(s.iter().map(|n| n.key).collect::<Vec<_>>(), [60, 64, 67, 50]);
        assert!(s[2].start == 0.1 && s.iter().take(3).all(|n| (n.start + n.length - 2.0).abs() < 1e-9));
        let a = arpeggio(&chord, 0.25);
        assert_eq!(a.iter().take(6).map(|n| n.key).collect::<Vec<_>>(), [60, 64, 67, 64, 60, 64]);
        assert_eq!((a.len(), a[8].key, a[8].length), (9, 50, 1.0), "one note alone is left as it is");
        let c = chop(&chord[3..], 0.25);
        assert_eq!(c.iter().map(|n| n.start).collect::<Vec<_>>(), [2.0, 2.25, 2.5, 2.75]);
        let major = [true, false, true, false, true, true, false, true, false, true, false, true];
        let o = ornament(&[n(60, 1.0, 1.0)], Some((0, &major)));
        assert_eq!((o[0].key, o[1].key, o[1].start), (59, 60, 1.0));
    }

    #[test]
    fn ideas_are_in_key_and_in_their_clip() {
        let minor = [true, false, true, true, false, true, false, true, true, false, true, false];
        for what in [Idea::Tune, Idea::Bass, Idea::Chords, Idea::Beat] {
            let mut seen = std::collections::HashSet::new();
            for seed in 1..30 {
                for (root, length) in [(9, 8.0), (4, 16.0), (0, 3.0)] {
                    let v = idea(what, length, root, &minor, seed);
                    assert!(v.len() >= 3, "{what:?}");
                    for n in &v {
                        assert!(n.start >= 0.0 && n.start + n.length <= length + 1e-9, "{what:?} {n:?}");
                        assert!(what == Idea::Beat || minor[((n.key + 12 - root) % 12) as usize], "{what:?} {n:?}");
                    }
                }
                seen.insert(format!("{:?}", idea(what, 8.0, 9, &minor, seed)));
            }
            assert!(seen.len() > 4, "{what:?} is always the same");
        }
    }

    /// A song with a bit of everything: 8 bars, a waltz from bar 5, automation, a slide.
    fn song() -> Set {
        let mut s = Set { tempo: 100.0, loop_start: 0.0, loop_end: 16.0, ..Set::default() };
        let t = s.add_track("T", Instrument::prism(None));
        let c = s.add_clip(t, 0.0, 28.0).unwrap();
        s.clip_mut(c).unwrap().notes =
            (0..28).map(|i| Note { key: 40 + i, start: i as f64, length: 0.5, ..Default::default() }).collect();
        s.meters = vec![MeterChange { bar: 4, num: 3, den: 4 }];
        s.tempo_changes = vec![TempoChange { beat: 20.0, bpm: 140.0, smooth: false }];
        s.markers = vec![crate::model::Marker { beat: 16.0, name: "Waltz".into() }];
        let l = s.track_mut(t).unwrap().lane_mut(&crate::model::Target::Volume);
        l.points = vec![Point { beat: 0.0, value: -40.0, bend: 0.5 }, Point { beat: 16.0, value: 0.0, bend: 0.0 }];
        s
    }
    /// When each key is heard, in beats.
    fn heard(s: &Set) -> Vec<(u8, f64)> {
        let mut v: Vec<(u8, f64)> = s.tracks[0]
            .clips
            .iter()
            .flat_map(|c| c.notes.iter().filter(|n| n.start < c.length).map(|n| (n.key, c.start + n.start)))
            .collect();
        v.sort_by(|a, b| a.1.total_cmp(&b.1));
        v
    }

    #[test]
    fn bars_go_in_and_come_out() {
        let was = song();
        let mut s = was.clone();
        insert_bars(&mut s, 9.0, 2);
        assert!(heard(&s).iter().all(|(k, b)| *b == (*k - 40) as f64 + if *k >= 48 { 8.0 } else { 0.0 }));
        assert_eq!((s.meters[0].bar, s.markers[0].beat, s.tempo_changes[0].beat), (6, 24.0, 28.0));
        let v = |s: &Set, b: f64| s.tracks[0].automation[0].at(b).unwrap();
        for b in [1.0, 5.0, 8.0] {
            assert!((v(&s, b) - v(&was, b)).abs() < 1e-3, "{b}");
        }
        assert!((v(&s, 12.0) - v(&was, 8.0)).abs() < 1e-3, "it waits");
        assert!((v(&s, 21.0) - v(&was, 13.0)).abs() < 1e-3);
        // And out again, it's the song it was.
        remove_bars(&mut s, 8.0, 2);
        assert_eq!(heard(&s), heard(&was));
        assert_eq!((&s.meters, &s.markers, &s.tempo_changes), (&was.meters, &was.markers, &was.tempo_changes));
        assert!((v(&s, 13.0) - v(&was, 13.0)).abs() < 1e-3);
        // Out from where the waltz and the new tempo begin: what's after keeps both, and its name.
        remove_bars(&mut s, 16.0, 2);
        assert_eq!((time::meter_at_bar(&s, 4), time::tempo_at(&s, 16.0)), ((3, 4), 140.0));
        assert_eq!(heard(&s).iter().find(|n| n.0 == 40 + 22), Some(&(62, 16.0)));
        assert_eq!((s.markers.len(), s.markers[0].beat), (1, 16.0));
    }

    #[test]
    fn bars_play_again() {
        let was = song();
        let mut s = was.clone();
        repeat_bars(&mut s, 4.0, 1);
        let h = heard(&s);
        assert_eq!(h.len(), 32);
        assert_eq!(h[4..12].iter().map(|n| n.0).collect::<Vec<_>>(), [44, 45, 46, 47, 44, 45, 46, 47]);
        let v = |s: &Set, b: f64| s.tracks[0].automation[0].at(b).unwrap();
        for b in [5.5, 7.9, 9.0, 14.0] {
            let from = if b >= 8.0 { b - 4.0 } else { b };
            assert!((v(&s, b) - v(&was, from)).abs() < 1e-3, "{b}");
        }
        assert_eq!(s.meters[0].bar, 5);
    }

    #[test]
    fn a_recording_is_laid_where_it_was_made() {
        let mut s = Set { looping: false, tempo: 120.0, ..Set::default() };
        let t = s.add_track_of("Voice", crate::model::Kind::Audio, crate::model::Instrument::kit());
        let c = lay_recording(&mut s, t, 1, 2.0, 3.0, 0.0).unwrap();
        let c = s.clip(c).unwrap().1;
        assert!((c.start, c.length, c.takes.len()) == (2.0, 6.0, 0));
        // Heard a tenth of a second late: that much further into it, and no longer than there is.
        let c = lay_recording(&mut s, t, 1, 10.0, 3.0, 0.1).unwrap();
        let c = s.clip(c).unwrap().1;
        assert!((c.length - 5.8).abs() < 1e-6 && (c.audio.as_ref().unwrap().offset - 0.1).abs() < 1e-9);
        // Three times round a loop of a bar: three takes, the last one heard.
        (s.looping, s.loop_start, s.loop_end) = (true, 8.0, 12.0);
        let c = lay_recording(&mut s, t, 2, 8.0, 6.0, 0.0).unwrap();
        let c = s.clip(c).unwrap().1;
        assert!((c.start, c.length, c.takes.len()) == (8.0, 4.0, 3));
        assert_eq!(c.audio.as_ref().unwrap().offset, 4.0);
        // Stopped half-way round the third: it's there, and the second is what's heard.
        let c = lay_recording(&mut s, t, 2, 8.0, 5.0, 0.0).unwrap();
        let c = s.clip(c).unwrap().1;
        assert_eq!((c.takes.len(), c.takes[2].name.as_str(), c.takes[1].name.as_str()), (3, "Take 3 (part)", "Take 2"));
        assert_eq!(c.audio.as_ref().unwrap().offset, 2.0);
    }

    #[test]
    fn moves_are_recorded_cut_and_joined() {
        let mut ev = vec![rec(4.0, 60, 0.8, true, Played::Note)];
        // The wheel up over a beat, and held; the note bent up two semitones.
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
        // Cut in the middle of the move, each half has its part; joined, it's as it was.
        let r = split(&mut s, c, 5.0).unwrap();
        assert!((at(&s, r, 0.0) - 0.5).abs() < 0.02 && at(&s, r, 1.0) > 0.99);
        join(&mut s, &[c, r]).unwrap();
        assert!((at(&s, c, 0.8) - 0.3).abs() < 0.03 && (at(&s, c, 1.2) - 0.7).abs() < 0.03);
        // Drawn over, and wiped.
        let cl = s.clip_mut(c).unwrap();
        let p = |beat, value| Point { beat, value, bend: 0.0 };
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
        // Before it, a hair early for it, in it and past its end, and after it.
        let into = overdub(&mut s, t, &[n(1.0, 0.5), n(3.97, 0.5), n(9.0, 3.0), n(10.5, 1.0)]);
        assert_eq!(into.len(), 3);
        let c = s.clip(clip).unwrap().1;
        let got: Vec<(u8, f64, f64)> = c.notes.iter().map(|n| (n.key, n.start, n.length)).collect();
        assert_eq!(got, [(36, 0.0, 0.25), (40, 0.0, 0.5), (40, 5.0, 1.0)]);
        // Clips side by side, none over another.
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

    /// A loop becomes a song: parts come in and go out, everything in it is from the loop, and it
    /// sounds in its main part as the loop did.
    #[test]
    fn a_loop_becomes_a_song() {
        let mut s = Set::demo();
        let was = s.clone();
        let parts = make_song(&mut s).unwrap();
        assert_eq!(parts, ["Start", "Build", "Main", "Break", "Main again", "End"]);
        assert_eq!(s.length(), 64.0 * 4.0);
        let playing = |s: &Set, beat: f64| -> Vec<String> {
            let on = |t: &&crate::model::Track| t.clips.iter().any(|c| c.start <= beat && beat < c.start + c.length);
            s.tracks.iter().filter(on).map(|t| t.name.clone()).collect()
        };
        // The tune comes in half-way round.
        let at = |n: &str| s.markers.iter().find(|m| m.name == n).unwrap().beat + 9.0;
        assert_eq!(playing(&s, at("Start")), ["Pad"]);
        assert_eq!(playing(&s, at("Build")), ["Pad", "Bass", "Drums"]);
        assert_eq!(playing(&s, at("Main")), ["Pad", "Bass", "Drums", "Keys"]);
        assert_eq!(playing(&s, at("Break")), ["Pad", "Keys"]);
        assert_eq!(playing(&s, at("End")), ["Pad"]);
        // One clip to a part, where the loop was one.
        assert_eq!(s.tracks[2].clips.len(), 3);
        let mut ids: Vec<u64> = s.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), s.tracks.iter().map(|t| t.clips.len()).sum::<usize>());
        // The same as it was, in the middle of it.
        let from = at("Main") - 9.0;
        for (a, b) in was.tracks.iter().zip(&s.tracks) {
            let heard = |t: &crate::model::Track, from: f64| {
                let mut v: Vec<(i64, u8)> = vec![];
                for c in &t.clips {
                    for p in c.passes(0.0, c.length) {
                        for n in c.notes.iter().filter(|n| n.start >= p.from && n.start < p.to) {
                            v.push((((c.start + p.at + n.start - p.from - from) * 1000.0).round() as i64, n.key));
                        }
                    }
                }
                v.retain(|n| (0..16000).contains(&n.0));
                v.sort();
                v
            };
            assert_eq!(heard(a, 0.0), heard(b, from), "{}", a.name);
        }
        assert!(make_song(&mut s).is_err(), "it's a song already");
        assert_eq!(Set::from_json(&s.to_json()).unwrap(), s);
    }

    /// Whatever's in it: only one part's not enough, and with no chords something else starts.
    #[test]
    fn songs_of_any_loop() {
        assert!(make_song(&mut Set::default()).is_err());
        let demo = Set::demo();
        for mask in 1u32..16 {
            for (bars, from) in [(1.0, 0.0), (2.0, 8.0), (3.0, 4.0), (4.0, 0.0), (8.0, 0.0), (16.0, 0.0)] {
                let mut s = demo.clone();
                for (i, t) in s.tracks.iter_mut().enumerate() {
                    t.clips.retain(|_| mask & (1 << i) != 0);
                    for c in &mut t.clips {
                        (c.start, c.length) = (from, bars * 4.0);
                    }
                }
                let made = make_song(&mut s);
                assert_eq!(made.is_ok(), mask.count_ones() > 1, "{mask:b} {bars}");
                if made.is_err() {
                    continue;
                }
                for (m, next) in s.markers.iter().zip(s.markers.iter().skip(1).map(|m| m.beat).chain([s.length()])) {
                    let here = s.tracks.iter().filter(|t| t.clips.iter().any(|c| c.start == m.beat)).count();
                    assert!(here > 0 && next > m.beat, "{mask:b} {bars} {}", m.name);
                }
                let mins = s.seconds(s.length()) / 60.0;
                assert!((1.0..4.5).contains(&mins), "{bars}: {mins}");
            }
        }
    }

    /// A clip's copies are found however long they go round, and changed to match.
    #[test]
    fn copies_are_changed_together() {
        let mut s = Set::demo();
        make_song(&mut s).unwrap();
        let beats: Vec<u64> = s.tracks[2].clips.iter().map(|c| c.id).collect();
        let (a, others) = (beats[1], [beats[0], beats[2]]);
        assert_eq!(twins(&s, a), others);
        let was = [s.clip(a).unwrap().1.clone()];
        assert!(left_behind(&s, a, &was, &others).is_empty());
        let places = |s: &Set| s.tracks[2].clips.iter().map(|c| (c.start, c.length)).collect::<Vec<_>>();
        let laid = places(&s);
        s.clip_mut(a).unwrap().notes.truncate(3);
        assert_eq!(left_behind(&s, a, &was, &others), others);
        match_to(&mut s, a, &others);
        assert!(left_behind(&s, a, &was, &others).is_empty() && places(&s) == laid);
        assert!(s.tracks[2].clips.iter().all(|c| c.notes.len() == 3));
    }

    #[test]
    fn a_clip_fills_its_part() {
        let mut s = Set::demo();
        make_song(&mut s).unwrap();
        let (from, to, _) = parts(&s)[2].clone();
        assert_eq!((from, to), (64.0, 128.0));
        let t = s.add_track("Tune", Instrument::kit());
        let a = s.add_clip(t, from + 16.0, 8.0).unwrap();
        assert_eq!(fill_part(&mut s, a).as_deref(), Some("Main"));
        let c = s.clip(a).unwrap().1;
        assert_eq!((c.start, c.length, c.looped.unwrap().end), (80.0, 48.0, 8.0));
        assert!(to_fill(&s, a).is_none(), "it's full");
        // Up to what's next, if that's sooner.
        let b = s.add_clip(t, 0.0, 4.0).unwrap();
        s.add_clip(t, 12.0, 4.0).unwrap();
        fill_part(&mut s, b);
        assert_eq!(s.clip(b).unwrap().1.length, 12.0);
        // A song with no parts has none to fill.
        s.markers.clear();
        assert!(parts(&s).is_empty() && to_fill(&s, b).is_none());
    }

    /// What's played by hand is put where it was meant to be, whatever its rhythm; what's in time
    /// already isn't touched.
    #[test]
    fn recorded_again_it_takes_the_others_place() {
        // At 120, two beats a second.
        let song = || {
            let mut s = Set { tempo: 120.0, looping: false, ..Set::default() };
            let t = s.add_track_of("Voice", crate::model::Kind::Audio, Instrument::kit());
            (s, t)
        };
        let clips = |s: &Set, t: u64| {
            let mut v: Vec<_> = s.track(t).unwrap().clips.iter().collect();
            v.sort_by(|a, b| a.start.total_cmp(&b.start));
            v.iter().map(|c| (c.start, c.length, c.audio.as_ref().unwrap().sound)).collect::<Vec<_>>()
        };
        // The same place again, and a third time.
        let (mut s, t) = song();
        lay_recording(&mut s, t, 1, 0.0, 8.0, 0.0);
        let b = lay_recording(&mut s, t, 2, 0.0, 8.0, 0.0).unwrap();
        assert_eq!(record_over(&mut s, b, |_| true), (1, 1));
        let c = lay_recording(&mut s, t, 3, 0.0, 8.0, 0.0).unwrap();
        assert_eq!(record_over(&mut s, c, |_| true), (1, 1));
        assert_eq!(clips(&s, t), [(0.0, 16.0, 3)]);
        let takes = s.clip(c).unwrap().1.takes.clone();
        let of: Vec<_> = takes.iter().map(|t| (t.name.as_str(), t.audio.as_ref().unwrap().sound)).collect();
        assert_eq!(of, [("Take 1", 1), ("Take 2", 2), ("Take 3", 3)]);
        use_take(&mut s, c, 0);
        assert_eq!(clips(&s, t), [(0.0, 16.0, 1)]);
        // A line in the middle: before and after are the first still, and its take's from that moment.
        let (mut s, t) = song();
        lay_recording(&mut s, t, 1, 0.0, 8.0, 0.0);
        let b = lay_recording(&mut s, t, 2, 4.0, 2.0, 0.0).unwrap();
        assert_eq!(record_over(&mut s, b, |_| true), (1, 1));
        assert_eq!(clips(&s, t), [(0.0, 4.0, 1), (4.0, 4.0, 2), (8.0, 8.0, 1)]);
        assert_eq!(s.clip(b).unwrap().1.takes[0].audio.as_ref().unwrap().offset, 2.0);
        // What was brought in to sing to stays, and so does what's silenced.
        for ours in [false, true] {
            let (mut s, t) = song();
            let a = lay_recording(&mut s, t, 1, 0.0, 8.0, 0.0).unwrap();
            s.clip_mut(a).unwrap().mute = ours;
            let b = lay_recording(&mut s, t, 2, 0.0, 8.0, 0.0).unwrap();
            assert_eq!(record_over(&mut s, b, |_| ours), (0, 0));
            assert_eq!(s.track(t).unwrap().clips.len(), 2);
        }
    }

    #[test]
    fn a_short_beat_fills_the_loop() {
        let song = |looping: bool| {
            let mut s = Set { looping, loop_start: 0.0, loop_end: 16.0, ..Set::default() };
            let t = s.add_track("Drums", Instrument::kit());
            (s, t)
        };
        let long = |s: &Set, c: u64| s.clip(c).map(|(_, c)| (c.length, c.looped.map(|l| l.end))).unwrap();
        let (mut s, t) = song(true);
        let c = s.add_clip(t, 0.0, 8.0).unwrap();
        fill_loop(&mut s, c);
        assert_eq!(long(&s, c), (16.0, Some(8.0)));
        // Not if it doesn't go into it evenly, starts elsewhere, there's no loop, or something's there.
        for (looping, at, len, other) in
            [(true, 0.0, 12.0, None), (true, 4.0, 4.0, None), (false, 0.0, 8.0, None), (true, 0.0, 8.0, Some(12.0))]
        {
            let (mut s, t) = song(looping);
            if let Some(o) = other {
                s.add_clip(t, o, 4.0);
            }
            let c = s.add_clip(t, at, len).unwrap();
            fill_loop(&mut s, c);
            assert_eq!(long(&s, c), (len, None));
        }
    }

    #[test]
    fn waiting_is_no_take() {
        let mut s = Set::default();
        let t = s.add_track("Keys", Instrument::prism(None));
        let played = |key: u8| vec![(1.0, Note { key, length: 0.5, ..Note::default() })];
        let mut takes = |passes: &[Vec<(f64, Note)>], cut: bool| {
            let c = add_takes(&mut s, t, passes, 0.0, 4.0, cut)?;
            let (_, c) = s.clip(c)?;
            Some((c.takes.iter().map(|t| t.name.clone()).collect::<Vec<_>>(), c.notes.first().map(|n| n.key)))
        };
        // A round to get ready, and then it's played, and stopped before the end of that.
        assert_eq!(takes(&[vec![], played(60)], true), Some((vec![], Some(60))));
        assert_eq!(takes(&[vec![], played(60)], false), Some((vec![], Some(60))));
        // A rest between two is no take either, and the whole one's what's heard.
        let names = |n: &[&str]| n.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        let three = [vec![], played(60), vec![], played(62)];
        assert_eq!(takes(&three, true), Some((names(&["Take 1", "Take 2 (part)"]), Some(60))));
        assert_eq!(takes(&three, false), Some((names(&["Take 1", "Take 2"]), Some(62))));
        assert_eq!(takes(&[vec![], vec![]], false), None);
    }

    #[test]
    fn early_for_the_end_is_the_start() {
        let at = |start: f64| Note { key: 60, start, length: 0.05, ..Note::default() };
        let mut s = Set::default();
        let t = s.add_track("Keys", Instrument::prism(None));
        let id = s.add_clip(t, 0.0, 4.0).unwrap();
        let c = s.clip_mut(id).unwrap();
        c.notes = [0.3, 1.05, 2.06, 3.94].map(at).to_vec();
        let new = in_time_over(c, &c.notes[1..], None).unwrap();
        assert_eq!(new.iter().map(|n| n.start).collect::<Vec<_>>(), [0.3, 1.0, 2.0, 0.0]);
        assert!(in_time_over(c, &c.notes[2..], None).is_none(), "two notes don't say");
        // Only a part going round, it's that part's.
        c.notes = [1.05, 2.06, 2.94].map(at).to_vec();
        let new = in_time_over(c, &c.notes, Some((1.0, 3.0))).unwrap();
        assert_eq!(new.iter().map(|n| n.start).collect::<Vec<_>>(), [1.0, 2.0, 1.0]);
    }

    #[test]
    fn played_notes_are_put_in_time() {
        let clip = |at: &[f64]| Clip {
            id: 1,
            name: "Recorded".into(),
            start: 0.0,
            length: 4.0,
            notes: at.iter().map(|s| Note { key: 60, start: *s, length: 0.2, ..Default::default() }).collect(),
            looped: None,
            moved: vec![],
            carries: vec![],
            groove: None,
            audio: None,
            color: None,
            mute: false,
            takes: vec![],
            script: None,
        };
        let sway = [0.06, -0.05, 0.04, 0.07, -0.04, -0.06, 0.05, 0.03, -0.07];
        let rhythms: [&[f64]; 6] = [
            &[0.0, 1.0, 2.0, 3.0],
            &[0.0, 0.5, 1.0, 1.5, 2.5, 3.0, 3.5],
            &[0.0, 0.75, 1.0, 1.25, 2.0, 2.75, 3.25],
            &[0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0, 4.0 / 3.0, 5.0 / 3.0, 2.0, 3.0],
            &[1.0, 1.0, 1.0, 2.5, 2.5, 2.5],
            // One quick note among slow ones.
            &[0.0, 0.5, 1.0, 1.5, 1.75, 2.0, 2.5, 3.0],
        ];
        for meant in rhythms {
            let played: Vec<f64> = meant.iter().zip(sway).map(|(m, s)| (m + s * 0.8f64).max(0.0)).collect();
            let new = in_time(&clip(&played)).unwrap_or_else(|| panic!("{meant:?}"));
            for (n, m) in new.iter().zip(meant) {
                assert!((n.start - m).abs() < 1e-6, "{meant:?}: {played:?} to {}", n.start);
            }
            assert!(in_time(&clip(meant)).is_none(), "{meant:?} is in time");
        }
        // Early for the bar after, it stays, or it'd not be heard.
        let new = in_time(&clip(&[0.1, 0.9, 2.1, 3.95])).unwrap();
        assert_eq!(new[3].start, 3.95);
        assert!(in_time(&clip(&[0.1, 1.1])).is_none(), "two notes don't say");
    }

    /// Bars taken out of the beginning of a part leave it its name; all of it, and that's gone too.
    #[test]
    fn a_part_keeps_its_name() {
        let mut s = Set::demo();
        make_song(&mut s).unwrap();
        let names = |s: &Set| s.markers.iter().map(|m| (m.name.clone(), m.beat / 4.0)).collect::<Vec<_>>();
        remove_bars(&mut s, 0.0, 4);
        assert_eq!(names(&s)[..2], [("Start".to_string(), 0.0), ("Build".to_string(), 4.0)]);
        // From the middle of one to the middle of the next: the second's begins where they meet.
        remove_bars(&mut s, 2.0 * 4.0, 4);
        assert_eq!(names(&s)[..3], [("Start".to_string(), 0.0), ("Build".into(), 2.0), ("Main".into(), 8.0)]);
        remove_bars(&mut s, 2.0 * 4.0, 6);
        assert_eq!(names(&s)[..2], [("Start".to_string(), 0.0), ("Main".to_string(), 2.0)]);
    }

    /// Backwards plays the piece that was there, not another part of the recording; twice is as it
    /// was; and an older song's backwards clips play as they did.
    #[test]
    fn turned_round() {
        let mut s = Set { tempo: 120.0, ..Set::default() };
        let t = s.add_track_of("Audio", Kind::Audio, Instrument::kit());
        let c = s.add_clip(t, 0.0, 4.0).unwrap();
        s.clip_mut(c).unwrap().audio = Some(AudioPart { sound: 1, offset: 3.0, ..Default::default() });
        let was = s.clone();
        turn(&mut s, c);
        let p = s.clip(c).unwrap().1.audio.clone().unwrap();
        assert!(p.reverse && (p.offset - 5.0).abs() < 1e-9, "from where it ended: {}", p.offset);
        assert_eq!(Set::from_json(&s.to_json()).unwrap(), s);
        turn(&mut s, c);
        assert_eq!(s, was);
        // As it was written before: from the end of the sound.
        let mut v: serde_json::Value = serde_json::from_str(&s.to_json()).unwrap();
        let part = v["tracks"][0]["clips"][0]["audio"].as_object_mut().unwrap();
        part.insert("reverse".into(), true.into());
        part.insert("offset".into(), 1.0.into());
        let mut old = Set::from_json(&v.to_string()).unwrap();
        old.settle(|_| Some(10.0));
        let p = old.clip(c).unwrap().1.audio.clone().unwrap();
        assert!(p.reverse && !p.from_end && p.offset == 9.0, "{p:?}");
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
    fn trimming_keeps_takes_in_place() {
        let (mut s, _, c) = set_with_clip();
        let x = s.clip_mut(c).unwrap();
        let other = x.notes.iter().map(|n| Note { key: n.key + 1, ..n.clone() }).collect();
        let take = |name: &str, notes| Take { name: name.into(), notes, audio: None };
        x.takes = vec![take("Take 1", other), take("Take 2", x.notes.clone())];
        trim(&mut s, c, 6.0, 6.0);
        assert_eq!(s.clip(c).unwrap().1.playing(), Some(1), "still the one playing");
        let at = |s: &Set| s.clip(c).unwrap().1.notes.iter().map(|n| n.start).collect::<Vec<_>>();
        let was = at(&s);
        use_take(&mut s, c, 0);
        assert_eq!(at(&s), was);
    }

    #[test]
    fn trimming_keeps_a_sound_in_place() {
        let mut s = Set::default();
        let t = s.add_track_of("V", Kind::Audio, Instrument::kit());
        let c = s.add_clip(t, 4.0, 4.0).unwrap();
        let part = |offset| AudioPart { sound: 1, offset, ..Default::default() };
        let take = |k, offset| Take { name: format!("Take {k}"), notes: vec![], audio: Some(part(offset)) };
        let x = s.clip_mut(c).unwrap();
        (x.audio, x.takes) = (Some(part(0.0)), vec![take(1, 0.0), take(2, 5.0)]);
        // 120 bpm: a beat is half a second. Later, then from before the sound begins, then back.
        for (start, want) in [(6.0, 1.0), (2.0, -1.0), (4.0, 0.0)] {
            trim(&mut s, c, start, 8.0 - start);
            let x = s.clip(c).unwrap().1;
            assert!((x.audio.as_ref().unwrap().offset - want).abs() < 1e-9, "from beat {start}");
            assert!((x.takes[1].audio.as_ref().unwrap().offset - 5.0 - want).abs() < 1e-9);
            assert_eq!(x.playing(), Some(0));
        }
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
    fn clips_moved_together_stay_as_they_were() {
        let (mut s, a, c) = set_with_clip();
        let b = s.add_track("B", Instrument::kit());
        let d = s.add_clip(b, 8.0, 4.0).unwrap();
        // As far as the first of them can go, and no closer together.
        move_clips(&mut s, &[c, d], -6.0, -1, &[a, b], false);
        assert_eq!((s.clip(c).unwrap().1.start, s.clip(d).unwrap().1.start), (0.0, 4.0));
        assert_eq!((s.clip(c).unwrap().0.id, s.clip(d).unwrap().0.id), (a, b));
    }

    #[test]
    fn a_cut_recording_stops_repeating_where_it_was() {
        let mut s = Set::default();
        let t = s.add_track_of("V", Kind::Audio, Instrument::kit());
        let c = s.add_clip(t, 0.0, 4.0).unwrap();
        s.clip_mut(c).unwrap().audio = Some(AudioPart { sound: 1, ..Default::default() });
        set_looping(&mut s, c, true);
        s.clip_mut(c).unwrap().length = 8.0;
        let r = split(&mut s, c, 6.0).unwrap();
        set_looping(&mut s, r, false);
        let x = s.clip(r).unwrap().1;
        // 120 bpm: beat 2 of it is a second in, and there are two beats left.
        assert_eq!((x.audio.as_ref().unwrap().offset, x.length), (1.0, 2.0));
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
            RecNote { pass: 0, beat: 4.5, key: 60, velocity: 0.7, on: true, what: Default::default(), who: 0 },
            RecNote { pass: 0, beat: 5.0, key: 60, velocity: 0.0, on: false, what: Default::default(), who: 0 },
            RecNote { pass: 0, beat: 6.0, key: 64, velocity: 0.9, on: true, what: Default::default(), who: 0 },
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
        // Three times round a loop over beats 4-8.
        let passes = vec![vec![n(60, 4.0), n(61, 6.0)], vec![n(62, 4.0), n(63, 6.0)], vec![n(64, 4.0), n(65, 6.0)]];
        let c = add_takes(&mut s, t, &passes, 4.0, 8.0, false).unwrap();
        let clip = s.clip(c).unwrap().1.clone();
        assert_eq!(clip.takes.len(), 3);
        assert_eq!(clip.notes.iter().map(|n| n.key).collect::<Vec<_>>(), vec![64, 65], "the last plays");
        use_take(&mut s, c, 0);
        assert_eq!(s.clip(c).unwrap().1.notes[0].key, 60);
        // The second half from take 2.
        let part = comp(&mut s, c, 1, 6.0, 8.0).unwrap();
        let (_, p) = s.clip(part).unwrap();
        assert_eq!((p.start, p.length), (6.0, 2.0));
        assert_eq!(p.notes.iter().map(|n| (n.key, n.start)).collect::<Vec<_>>(), vec![(63, 0.0)]);
        assert_eq!(p.takes[0].notes[0].key, 61, "takes cut with it");
        let (_, l) = s.clip(c).unwrap();
        assert_eq!(l.notes.iter().map(|n| n.key).collect::<Vec<_>>(), vec![60]);

        // Audio takes: a comp moves into the sound by as much as the part is into the clip.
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
        // 120 bpm: beat 2 is a second in.
        let a = s.clip(p).unwrap().1.audio.clone().unwrap();
        assert!((a.offset - 1.0).abs() < 1e-9, "{}", a.offset);
    }

    #[test]
    fn slicing() {
        // Hits at 0.5, 1.0 and 1.5 s, quiet between.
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

    /// Groups are folders: what's dragged among a group's tracks is in it, and a group takes its own along.
    #[test]
    fn groups_are_like_folders() {
        let mut s = Set::default();
        let mut add = |n: &str, k| s.add_track_of(n, k, Instrument::kit());
        let (a, g, b, c, d) = (
            add("a", Kind::Instrument),
            add("g", Kind::Group),
            add("b", Kind::Instrument),
            add("c", Kind::Instrument),
            add("d", Kind::Instrument),
        );
        let fx = add("fx", Kind::Return);
        assert!(put_in_group(&mut s, b, Some(g)) && put_in_group(&mut s, c, Some(g)));
        let master = s.master.id;
        // As it's listed: what's in the group in brackets.
        let list = |s: &Set| {
            let one = |t: &Track| if t.output.is_some() { format!("({})", t.name) } else { t.name.clone() };
            s.tracks.iter().map(one).collect::<Vec<_>>().join(" ")
        };
        assert_eq!(list(&s), "a g (b) (c) d fx");
        // Down over the group: into it, along it, and out again.
        for (over, then) in
            [(g, "g (a) (b) (c) d fx"), (b, "g (b) (a) (c) d fx"), (c, "g (b) (c) (a) d fx"), (d, "g (b) (c) d a fx")]
        {
            assert!(move_track(&mut s, a, over));
            assert_eq!(list(&s), then);
        }
        // And back up
        for (over, then) in
            [(d, "g (b) (c) a d fx"), (c, "g (b) (a) (c) d fx"), (b, "g (a) (b) (c) d fx"), (g, "a g (b) (c) d fx")]
        {
            assert!(move_track(&mut s, a, over));
            assert_eq!(list(&s), then);
        }
        // The group, with its own; not into itself; nor among the shared effects.
        assert!(move_track(&mut s, g, d));
        assert_eq!(list(&s), "a d g (b) (c) fx");
        assert!(!move_track(&mut s, g, b) && !move_track(&mut s, g, fx) && !put_in_group(&mut s, g, Some(g)));
        // The last thing there is, out by way of the master.
        assert!(move_track(&mut s, c, master));
        assert_eq!(list(&s), "a d g (b) c fx");
        assert!(!move_track(&mut s, c, master), "it's there already");
        // Folded, it's gone past.
        s.track_mut(g).unwrap().folded = true;
        assert!(move_track(&mut s, d, g));
        assert_eq!(list(&s), "a g (b) d c fx");
        // Out by the list, it's beside it.
        assert!(put_in_group(&mut s, b, None) && !put_in_group(&mut s, b, None));
        assert_eq!(list(&s), "a g b d c fx");
    }

    /// A group's copy has copies of all that's in it, by names of their own.
    #[test]
    fn a_group_is_copied_whole() {
        let mut s = Set::demo();
        let (pad, bass) = (s.tracks[0].id, s.tracks[1].id);
        let g = s.add_track_of("Band", Kind::Group, Instrument::kit());
        assert!(put_in_group(&mut s, pad, Some(g)) && put_in_group(&mut s, bass, Some(g)));
        let n = duplicate_track(&mut s, g).unwrap();
        let names: Vec<_> = s.tracks.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["Drums", "Keys", "Band", "Pad", "Bass", "Band 2", "Pad 2", "Bass 2"]);
        assert_eq!(s.children(n).map(|t| t.name.as_str()).collect::<Vec<_>>(), ["Pad 2", "Bass 2"]);
        assert_eq!(s.children(g).count(), 2);
        assert_eq!(s.tracks[6].clips.len(), s.tracks[3].clips.len());
        let mut ids: Vec<u64> = s.tracks.iter().flat_map(|t| t.clips.iter().map(|c| c.id).chain([t.id])).collect();
        let all = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), all);
    }

    /// A track's layers go where it goes, and nothing comes between them.
    #[test]
    fn layers_stay_with_their_track() {
        let mut s = Set::demo();
        let (pad, bass, drums, keys) = (s.tracks[0].id, s.tracks[1].id, s.tracks[2].id, s.tracks[3].id);
        let hears = crate::model::Hears::all_of(bass);
        let a = s.add_layer(bass, "a", Instrument::kit(), hears).unwrap();
        let b = s.add_layer(bass, "b", Instrument::kit(), hears).unwrap();
        let list = |s: &Set| s.tracks.iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join(" ");
        assert_eq!(list(&s), "Pad Bass a b Drums Keys");
        assert!(move_track(&mut s, bass, drums));
        assert_eq!(list(&s), "Pad Drums Bass a b Keys");
        // Past all of them, down and up.
        assert!(move_track(&mut s, drums, bass));
        assert_eq!(list(&s), "Pad Bass a b Drums Keys");
        assert!(move_track(&mut s, drums, b));
        assert_eq!(list(&s), "Pad Drums Bass a b Keys");
        // A layer, among the layers only.
        assert!(move_track(&mut s, b, a) && !move_track(&mut s, b, bass) && !move_track(&mut s, a, keys));
        assert_eq!(list(&s), "Pad Drums Bass b a Keys");
        // Into a group together, and copied together.
        let g = s.add_track_of("G", Kind::Group, Instrument::kit());
        assert!(put_in_group(&mut s, bass, Some(g)) && !put_in_group(&mut s, a, None));
        assert_eq!(list(&s), "Pad Drums Keys G Bass b a");
        assert!(s.tracks[4..].iter().all(|t| t.output == Some(g)));
        let n = duplicate_track(&mut s, bass).unwrap();
        assert_eq!(list(&s), "Pad Drums Keys G Bass b a Bass 2 b 2 a 2");
        assert_eq!((s.layers(n).count(), s.layers(bass).count()), (2, 2));
        let _ = pad;
    }

    /// A song from before is put in order as it's opened, and one that is isn't touched.
    #[test]
    fn older_songs_are_put_in_order() {
        let list = |s: &Set| s.tracks.iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join(" / ");
        let mut s = Set::demo();
        let ids: Vec<u64> = s.tracks.iter().map(|t| t.id).collect();
        let g = s.add_track_of("G", Kind::Group, Instrument::kit());
        let fx = s.add_track_of("Reverb", Kind::Return, Instrument::kit());
        // A group under what's in it, and a layer made of the reverb.
        s.track_mut(ids[0]).unwrap().output = Some(g);
        s.track_mut(ids[2]).unwrap().output = Some(g);
        let l = s.add_track("Bass layer 1", Instrument::kit());
        let hears = crate::model::Hears::all_of(ids[1]);
        s.track_mut(fx).unwrap().hears = Some(hears);
        let t = s.tracks.iter().position(|t| t.id == fx).unwrap();
        let t = s.tracks.remove(t);
        s.tracks.insert(2, t);
        assert_eq!(list(&s), "Pad / Bass / Reverb / Drums / Keys / G / Bass layer 1");
        let s = Set::from_json(&s.to_json()).unwrap();
        assert_eq!(list(&s), "Bass / Bass layer 1 / Keys / G / Pad / Drums / Reverb");
        assert!(s.track(fx).unwrap().hears.is_none() && s.track(l).unwrap().hears == Some(hears));
        assert_eq!(Set::from_json(&s.to_json()).unwrap(), s, "in order already");
        // In itself, in two that are in each other, and in what isn't there.
        let mut s = Set::default();
        let (a, b) =
            (s.add_track_of("a", Kind::Group, Instrument::kit()), s.add_track_of("b", Kind::Group, Instrument::kit()));
        let c = s.add_track("c", Instrument::kit());
        s.tracks[0].output = Some(b);
        s.tracks[1].output = Some(a);
        s.tracks[2].output = Some(999);
        tidy(&mut s);
        assert!(s.tracks.len() == 3 && s.track(c).unwrap().output.is_none());
        assert!(s.tracks.iter().all(|t| s.up_from(t.id).count() < 60));
    }
}
