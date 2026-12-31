// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Tracks: their order, their groups and layers, and the order of their effects.

use crate::model::{Device, Instrument, Kind, Note, Set, Target, Track};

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

/// Take an effect off whatever track it's on, with what moved it. The ids that went.
pub fn remove_device(set: &mut Set, id: u64) -> Vec<u64> {
    let mut gone = vec![];
    for t in set.tracks.iter_mut().chain(std::iter::once(&mut set.master)) {
        gone.extend(remove_effect(&mut t.devices, id));
        t.automation.retain(|l| !matches!(l.target, Target::Device { device, .. } if gone.contains(&device)));
    }
    gone
}

/// Take a track out, and its layers with it: with nothing to play along with, they'd be silent. What's in it
/// stays, if it's a group, and nothing goes to it or listens to it any more.
pub fn remove_track(set: &mut Set, id: u64) {
    let of = set.track(id).and_then(|t| t.output);
    let layers: Vec<u64> = set.layers(id).map(|t| t.id).collect();
    set.tracks.retain(|t| t.id != id && !layers.contains(&t.id));
    for t in &mut set.tracks {
        if t.output == Some(id) {
            t.output = of;
        }
        t.sends.retain(|x| x.to != id);
        if let Some(v) = t.instrument.voice_mut().filter(|v| **v == Some(id)) {
            *v = None;
        }
        for d in &mut t.devices {
            if d.sidechain == Some(id) {
                d.sidechain = None;
            }
        }
    }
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
