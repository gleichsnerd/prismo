// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The song as a whole: its bars, its named parts, and one laid out from a loop.

use super::{cut_line, split};
use crate::model::{Clip, Kind, MeterChange, Note, Point, Set, TempoChange, along};
use crate::time;

/// Empty a song, to start again in it. Its name and its script stay, and how it's worked on (the grid, the click).
pub fn clean_slate(set: &mut Set) {
    *set = Set {
        name: std::mem::take(&mut set.name),
        script: std::mem::take(&mut set.script),
        snap: set.snap,
        metronome: set.metronome,
        count_in: set.count_in,
        wait: set.wait,
        // Nothing new is to be taken for something that was there.
        next_id: set.next_id,
        ..Set::default()
    };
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
pub(super) fn has_tune(t: &crate::model::Track) -> bool {
    use crate::model::Instrument;
    t.kind == crate::model::Kind::Instrument
        && !t.name.to_lowercase().contains("drum")
        && match &t.instrument {
            i if i.is_drums() => false,
            Instrument::Sampler { sample: Some(r), .. } => r.chops.is_empty(),
            _ => true,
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
