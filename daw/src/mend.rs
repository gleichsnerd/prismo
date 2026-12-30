// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! A song as it's opened, made sure of: a file can be damaged, or written by something else, and one number
//! that can't be would have the song never end, or be deafening. What makes sense is left as it was.

use crate::model::{AudioPart, Clip, Device, Instrument, Lane, Note, Point, Set, Source, Target, Track, Wait};
use crate::notefx::Does;
use crate::params::ParamSpec;

/// As far as a song can go, in beats: most of a day.
const LONGEST: f64 = 100_000.0;
/// As short as anything can be, in beats.
const SHORTEST: f64 = 1.0 / 1024.0;
/// The shortest part of a clip that can go round, which it may do for hours.
const ROUND: f64 = 1.0 / 64.0;
/// As many of anything that's counted by a number, as steps are.
const MANY: u32 = 1024;

/// Within these, or `usual` if it isn't a number at all.
trait Within: Copy {
    fn within(&mut self, low: Self, high: Self, usual: Self);
}

impl Within for f64 {
    fn within(&mut self, low: f64, high: f64, usual: f64) {
        *self = if self.is_finite() { self.clamp(low, high) } else { usual };
    }
}

impl Within for f32 {
    fn within(&mut self, low: f32, high: f32, usual: f32) {
        *self = if self.is_finite() { self.clamp(low, high) } else { usual };
    }
}

pub fn mend(set: &mut Set) {
    set.tempo.within(5.0, 1000.0, 120.0);
    set.beats_per_bar = set.beats_per_bar.clamp(1, 64);
    set.swing.within(0.0, 1.0, 0.0);
    set.crossfade.within(-1.0, 1.0, 0.0);
    set.snap.within(0.0, 64.0, 1.0);
    set.count_in = set.count_in.min(16);
    set.loop_start.within(0.0, LONGEST, 0.0);
    set.loop_end.within(0.0, LONGEST, 16.0);
    wait(&mut set.wait);
    for c in &mut set.tempo_changes {
        c.beat.within(0.0, LONGEST, 0.0);
        c.bpm.within(5.0, 1000.0, 120.0);
    }
    set.tempo_changes.sort_by(|a, b| a.beat.total_cmp(&b.beat));
    for m in &mut set.meters {
        m.bar = m.bar.min(LONGEST as u32);
        m.num = m.num.clamp(1, 64);
        m.den = m.den.clamp(1, 64);
    }
    set.meters.sort_by_key(|m| m.bar);
    set.markers.iter_mut().for_each(|m| m.beat.within(0.0, LONGEST, 0.0));
    for step in set.grooves.iter_mut().flat_map(|g| &mut g.steps) {
        step.late.within(-1.0, 1.0, 0.0);
        step.hard.within(0.0, 4.0, 1.0);
    }
    if let Some(t) = &mut set.tuning {
        t.root %= 12;
        t.cents.iter_mut().for_each(|c| c.within(-12_000.0, 12_000.0, 0.0));
    }
    if let Some(film) = &mut set.film {
        film.start.within(-LONGEST, LONGEST, 0.0);
    }
    set.tracks.iter_mut().chain([&mut set.master]).for_each(track);
    for t in set.snapshots.iter_mut().flat_map(|s| &mut s.tracks) {
        loudness(&mut t.volume);
        t.pan.within(-1.0, 1.0, 0.0);
        t.sends.iter_mut().for_each(|s| loudness(&mut s.1));
        t.devices.iter_mut().flat_map(|d| &mut d.2).for_each(|v| v.within(f32::MIN, f32::MAX, 0.0));
    }
    // What's made next mustn't have the number of something there already.
    set.next_id = set.next_id.max(ids(set).max().unwrap_or(0).saturating_add(1));
}

/// Every number something in the song goes by.
fn ids(set: &Set) -> impl Iterator<Item = u64> {
    let in_track = |t: &Track| {
        let clips = t.clips.iter().chain(t.slots.iter().map(|s| &s.clip)).map(|c| c.id);
        let rest =
            t.devices.iter().map(|d| d.id).chain(t.mods.iter().map(|m| m.id)).chain(t.note_fx.iter().map(|f| f.id));
        // The master's own number is as high as they go, and nobody else's.
        clips.chain(rest).chain([t.id]).filter(|id| *id < u64::MAX / 2).collect::<Vec<_>>()
    };
    let tracks = set.tracks.iter().chain([&set.master]).flat_map(in_track).collect::<Vec<_>>();
    tracks.into_iter().chain(set.sounds.iter().map(|s| s.id)).chain(set.scenes.iter().map(|s| s.id))
}

fn track(t: &mut Track) {
    loudness(&mut t.volume);
    t.pan.within(-1.0, 1.0, 0.0);
    t.side = t.side.clamp(-1, 1);
    t.shift.within(-crate::model::MOST_SHIFT, crate::model::MOST_SHIFT, 0.0);
    t.sends.iter_mut().for_each(|s| loudness(&mut s.level));
    instrument(&mut t.instrument);
    t.note_fx.iter_mut().for_each(|f| note_effect(&mut f.does));
    t.devices.iter_mut().for_each(device);
    t.clips.iter_mut().for_each(clip);
    for s in &mut t.slots {
        clip(&mut s.clip);
        if let Some(w) = &mut s.launch.wait {
            wait(w);
        }
        if let Some(then) = &mut s.launch.then {
            then.after.within(0.25, LONGEST, 4.0);
            then.chance.within(0.0, 1.0, 1.0);
        }
    }
    if let Some(h) = &mut t.hears {
        h.soft.within(0.0, 1.0, 0.0);
        h.hard.within(0.0, 1.0, 1.0);
        (h.low, h.high) = (h.low.min(127), h.high.min(127));
    }
    t.automation.iter_mut().for_each(lane);
    for m in &mut t.mods {
        match &mut m.source {
            Source::Lfo { beats, phase, .. } => {
                beats.within(1.0 / 64.0, LONGEST as f32, 4.0);
                phase.within(0.0, 1.0, 0.0);
            }
            Source::Envelope { attack, decay, sustain, release } => {
                [attack, decay, release].into_iter().for_each(|x| x.within(0.0, 600.0, 0.1));
                sustain.within(0.0, 1.0, 1.0);
            }
            Source::Follower { attack, release, gain, .. } => {
                [attack, release].into_iter().for_each(|x| x.within(0.0, 600.0, 0.1));
                gain.within(-60.0, 60.0, 0.0);
            }
            Source::Steps { beats, values } => {
                beats.within(1.0 / 64.0, LONGEST as f32, 0.25);
                values.iter_mut().for_each(|v| v.within(-1.0, 1.0, 0.0));
            }
            Source::Wish { beats, .. } => beats.within(1.0 / 64.0, LONGEST as f32, 4.0),
            Source::Knob { value } => value.within(0.0, 1.0, 0.0),
        }
        m.routes.iter_mut().for_each(|r| r.depth.within(-1.0, 1.0, 0.0));
    }
}

fn loudness(db: &mut f32) {
    db.within(-120.0, 24.0, 0.0);
}

fn wait(w: &mut Wait) {
    match w {
        Wait::Beats(b) => b.within(ROUND, 1024.0, 1.0),
        Wait::Bars(n) => *n = (*n).clamp(1, MANY),
        _ => {}
    }
}

/// Settings by name, each within what its control goes to.
fn values(all: &mut [(String, f32)], specs: &[ParamSpec]) {
    for (id, v) in all {
        match specs.iter().find(|s| s.id == *id) {
            Some(s) => v.within(s.min, s.max, s.def),
            None => v.within(f32::MIN, f32::MAX, 0.0),
        }
    }
}

fn instrument(inst: &mut Instrument) {
    if let Instrument::Gear { channel, ms, .. } = inst {
        *channel = (*channel).min(15);
        ms.within(-2000.0, 2000.0, 0.0);
    }
    if let Instrument::Sampler { sample: Some(r), .. } = inst {
        r.note.within(0.0, 127.0, 60.0);
        r.chops.iter_mut().for_each(|c| c.within(0.0, f32::MAX, 0.0));
        for z in &mut r.zones {
            z.note.within(0.0, 127.0, 60.0);
            loudness(&mut z.loud);
            (z.lo, z.hi) = (z.lo.min(127), z.hi.min(127));
            (z.soft, z.hard) = (z.soft.min(127), z.hard.min(127));
        }
    }
    let takes = inst.given().1;
    if let Some(given) = inst.given_mut() {
        given.retain(|g| (1..=takes).contains(&(g.n as usize)));
        given.iter_mut().for_each(|g| g.note.within(0.0, 127.0, 60.0));
    }
    if let Instrument::Prism { samples, shapes, morphs, .. } = inst {
        samples.retain(|g| (1..=3).contains(&g.n));
        samples.iter_mut().for_each(|g| g.note.within(0.0, 127.0, 60.0));
        morphs.retain(|m| (1..=3).contains(&m.n));
        shapes.retain(|s| (1..=10).contains(&s.lfo) && (2..=4096).contains(&s.points.len()));
        shapes.iter_mut().flat_map(|s| &mut s.points).for_each(|v| v.within(-1.0, 1.0, 0.0));
    }
    let specs = crate::params::instrument(inst);
    values(inst.values_mut(), specs);
}

fn device(d: &mut Device) {
    let specs = crate::devices::spec(&d.kind).map_or(&[][..], |s| &s.params);
    let other = d.other.iter_mut().flat_map(|o| o.params.iter_mut().enumerate());
    for (i, v) in d.params.iter_mut().enumerate().chain(other) {
        match specs.get(i) {
            Some(s) => v.within(s.min, s.max, s.def),
            None => v.within(f32::MIN, f32::MAX, 0.0),
        }
    }
}

fn note_effect(does: &mut Does) {
    match does {
        Does::Arp { rate, gate, octaves, .. } => {
            rate.within(ROUND, 64.0, 0.25);
            gate.within(0.01, 4.0, 0.5);
            *octaves = (*octaves).clamp(1, 8);
        }
        Does::Chord { notes } => notes.truncate(16),
        Does::Scale { root, scale } => {
            *root %= 12;
            *scale = (*scale).min(crate::ui::roll::SCALES.len() - 1);
        }
        Does::Length { beats } => beats.within(SHORTEST, LONGEST, 0.25),
        Does::Velocity { add, random } => {
            add.within(-1.0, 1.0, 0.0);
            random.within(0.0, 1.0, 0.0);
        }
        Does::Random { chance, range } => {
            chance.within(0.0, 1.0, 0.0);
            *range = (*range).min(127);
        }
        Does::Pitch { .. } => {}
    }
}

fn clip(c: &mut Clip) {
    c.start.within(-LONGEST, LONGEST, 0.0);
    if !c.length.is_finite() || c.length <= 0.0 {
        // As long as what's in it.
        c.length = c.notes.iter().map(|n| n.start + n.length).filter(|e| e.is_finite()).fold(4.0, f64::max);
    }
    c.length.within(SHORTEST, LONGEST, 4.0);
    notes(&mut c.notes);
    let makes_sense = |l: &crate::model::Looped| {
        let all = [l.start, l.end, l.from];
        all.iter().all(|b| b.is_finite() && (0.0..=LONGEST).contains(b)) && l.end - l.start >= ROUND
    };
    c.looped = c.looped.take().filter(makes_sense);
    c.moved.iter_mut().for_each(|m| points(&mut m.points, -1.0, 1.0));
    for x in &mut c.carries {
        x.rest.within(0.0, 1.0, 0.0);
        points(&mut x.points, 0.0, 1.0);
    }
    if let Some(a) = &mut c.audio {
        audio(a);
    }
    for t in &mut c.takes {
        notes(&mut t.notes);
        if let Some(a) = &mut t.audio {
            audio(a);
        }
    }
}

fn notes(all: &mut [Note]) {
    for n in all {
        n.key = n.key.min(127);
        n.start.within(-LONGEST, LONGEST, 0.0);
        n.length.within(SHORTEST, LONGEST, 0.25);
        n.velocity.within(0.0, 1.0, 0.8);
        n.chance.within(0.0, 1.0, 1.0);
    }
}

fn audio(a: &mut AudioPart) {
    a.offset.within(-LONGEST, LONGEST, 0.0);
    a.gain.within(-120.0, 48.0, 0.0);
    a.fade_in.within(0.0, LONGEST, 0.0);
    a.fade_out.within(0.0, LONGEST, 0.0);
    a.transpose.within(-48.0, 48.0, 0.0);
    a.behind = a.behind.clamp(-127, 127);
    a.warp = a.warp.filter(|bpm| bpm.is_finite() && (5.0..=1000.0).contains(bpm));
    a.pins.retain(|p| p.at.is_finite() && p.beat.is_finite() && p.at.abs() < LONGEST && p.beat.abs() < LONGEST);
}

fn lane(l: &mut Lane) {
    let (low, high) = match l.target {
        Target::Volume | Target::Send { .. } => (-120.0, 24.0),
        Target::Pan => (-1.0, 1.0),
        // What these go to depends on what they turn, which looks after itself.
        _ => (f32::MIN, f32::MAX),
    };
    points(&mut l.points, low, high);
}

fn points(all: &mut [Point], low: f32, high: f32) {
    for p in all.iter_mut() {
        p.beat.within(-LONGEST, LONGEST, 0.0);
        p.value.within(low, high, 0.0f32.clamp(low, high));
        p.bend.within(-1.0, 1.0, 0.0);
    }
    all.sort_by(|a, b| a.beat.total_cmp(&b.beat));
}
