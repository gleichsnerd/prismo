// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Heard together: tracks held back for slow effects, and ones that are early or late on purpose.

use super::*;

#[test]
fn latency_is_compensated() {
    // Two kicks on one beat, one through a limiter (it looks ahead): they still land together.
    let mut s = Set { looping: false, ..Set::default() };
    for name in ["A", "B"] {
        let t = s.add_track(name, Instrument::kit());
        let c = s.add_clip(t, 0.0, 4.0).unwrap();
        s.clip_mut(c).unwrap().notes.push(Note {
            key: 36,
            start: 1.0,
            length: 0.25,
            velocity: 1.0,
            ..Default::default()
        });
    }
    let b = s.tracks[1].id;
    s.add_device(b, "limiter");
    s.track_mut(b).unwrap().devices[0].params[1] = 0.0; // ceiling 0 dB: it only delays
    let onset = |s: &Set| {
        let out = bounce(s, &none(), 48000.0, 0.0);
        out.chunks(2).position(|f| f[0].abs() > 1e-5).unwrap()
    };
    let solo = |s: &Set, i: usize| {
        let mut x = s.clone();
        x.tracks[i].solo = true;
        x
    };
    let (a, bb) = (onset(&solo(&s, 0)), onset(&solo(&s, 1)));
    assert!(a.abs_diff(bb) <= 1, "{a} vs {bb}");
    assert!(a.abs_diff(24000) <= 2, "on the beat, the delay cut off the front: {a}");
}

/// A kick on the second beat of each of these tracks, and the frame each is first heard at.
fn kicks(names: &[&str]) -> Set {
    let mut s = Set { looping: false, ..Set::default() };
    for name in names {
        let t = s.add_track(name, Instrument::kit());
        let c = s.add_clip(t, 0.0, 4.0).unwrap();
        let kick = Note { key: 36, start: 1.0, length: 0.25, velocity: 1.0, ..Default::default() };
        s.clip_mut(c).unwrap().notes.push(kick);
    }
    s
}

fn heard_at(s: &Set, i: usize) -> usize {
    let mut x = s.clone();
    x.tracks[i].solo = true;
    let out = bounce(&x, &none(), 48000.0, 0.0);
    out.chunks(2).position(|f| f[0].abs() > 1e-3).unwrap()
}

#[test]
fn a_track_can_be_early_or_late() {
    let mut s = kicks(&["A", "B", "C"]);
    let on = heard_at(&s, 0);
    s.tracks[1].shift = 10.0;
    s.tracks[2].shift = -20.0;
    assert_eq!([0, 1, 2].map(|i| heard_at(&s, i)), [on, on + 480, on - 960]);
    // As far as they go, both at once, with an effect that takes time.
    s.tracks[1].shift = 100.0;
    s.tracks[2].shift = -100.0;
    let c = s.tracks[2].id;
    s.add_device(c, "limiter");
    s.track_mut(c).unwrap().devices[0].params[1] = 0.0;
    let [a, b, c] = [0, 1, 2].map(|i| heard_at(&s, i));
    assert_eq!((a, b), (on, on + 4800));
    assert!(c.abs_diff(on - 4800) <= 1, "{c}");
    // A group moves what's in it, and what's in it moves within that.
    let mut s = kicks(&["A", "B"]);
    let g = s.add_track_of("Drums", Kind::Group, Instrument::kit());
    s.track_mut(g).unwrap().shift = -10.0;
    s.tracks[0].output = Some(g);
    s.tracks[0].shift = 25.0;
    assert_eq!([0, 1].map(|i| heard_at(&s, i)), [on + 720, on]);
}

#[test]
fn what_moves_a_sound_moves_with_it() {
    // Two tracks that sound all the while, one of them early: the other's fader, and the master's, still go
    // down where that's drawn.
    let drawn = |target: Target| crate::model::Lane {
        target,
        on: true,
        points: vec![
            Point { beat: 0.0, value: 0.0, bend: 0.0 },
            Point { beat: 2.0, value: 0.0, bend: 0.0 },
            Point { beat: 2.0, value: -60.0, bend: 0.0 },
        ],
    };
    for master in [false, true] {
        for early in [0.0, -80.0] {
            let mut s = Set { looping: false, ..Set::default() };
            let a = s.add_track("A", Instrument::prism(None));
            let c = s.add_clip(a, 0.0, 8.0).unwrap();
            let note = Note { key: 60, start: 0.0, length: 8.0, velocity: 1.0, ..Default::default() };
            s.clip_mut(c).unwrap().notes.push(note);
            let b = s.add_track("B", Instrument::kit());
            s.track_mut(b).unwrap().shift = early;
            let t = if master { &mut s.master } else { s.track_mut(a).unwrap() };
            t.automation.push(drawn(Target::Volume));
            let out = bounce(&s, &none(), 48000.0, 0.0);
            let last = out.chunks(2).rposition(|f| f[0].abs() > 1e-4).unwrap();
            assert!(last.abs_diff(48000) <= 600, "master {master}, {early} ms: {last}");
        }
    }
}

#[test]
fn a_sidechain_is_in_time_with_an_early_track() {
    // A pad that ducks under a kick: just the same with something else early as without.
    let mut s = kicks(&["Kick"]);
    let kick = s.tracks[0].id;
    s.track_mut(kick).unwrap().volume = -60.0;
    let pad = s.add_track("Pad", Instrument::prism(None));
    let c = s.add_clip(pad, 0.0, 4.0).unwrap();
    let note = Note { key: 60, start: 0.0, length: 4.0, velocity: 1.0, ..Default::default() };
    s.clip_mut(c).unwrap().notes.push(note);
    s.add_device(pad, "compressor");
    s.track_mut(pad).unwrap().devices[0].sidechain = Some(kick);
    let other = s.add_track("Other", Instrument::kit());
    let plain = bounce(&s, &none(), 48000.0, 0.0);
    let apart = |a: &[f32], b: &[f32]| a.iter().zip(b).skip(4000).fold(0f32, |m, (a, b)| m.max((a - b).abs()));
    let mut free = s.clone();
    free.track_mut(pad).unwrap().devices[0].sidechain = None;
    assert!(apart(&plain, &bounce(&free, &none(), 48000.0, 0.0)) > 0.01, "it ducks");
    // By a whole number of blocks, for the kick to be in the same place in one.
    s.track_mut(other).unwrap().shift = -(256.0 * 12.0 / 48.0);
    let early = bounce(&s, &none(), 48000.0, 0.0);
    let far = apart(&plain, &early);
    assert!(far < 1e-3, "{far}");
}

#[test]
fn the_click_and_what_is_played_to_it_wait_for_an_early_track() {
    let mut s = kicks(&["A", "B"]);
    s.tracks[0].arm = true;
    s.tracks[1].shift = -50.0;
    s.metronome = true;
    for t in &mut s.tracks {
        t.clips.clear();
    }
    let (mut p, mut h) = start(&s);
    let (mut tx, rx) = rtrb::RingBuffer::<[u8; 4]>::new(64);
    h.send(Command::Midi(Some(rx)));
    h.send(Command::Record { from: 0.0, count_in: 0.0, clicks: false, tracks: Recorded::default() });
    let mut out = vec![0f32; 2 * 240];
    let mut first = None;
    // A key's pressed as the second click's heard.
    for i in 0..200 {
        if i == 110 {
            tx.push([0x90, 60, 100, 0]).unwrap();
        }
        p.process(&mut out);
        first = first.or(out.iter().position(|x| x.abs() > 1e-3).map(|at| i * 240 + at / 2));
    }
    assert!(first.unwrap().abs_diff(2400) < 10, "{first:?}");
    let note = std::iter::from_fn(|| h.notes.pop().ok()).find(|n| n.on).unwrap();
    assert!((note.beat - 1.0).abs() < 1e-6, "{}", note.beat);
}

#[test]
fn a_track_recorded_from_another_is_as_late_as_it_is_heard() {
    let mut s = kicks(&["A", "B", "C"]);
    s.tracks[1].shift = -30.0;
    s.tracks[2].shift = 10.0;
    let (mut p, _h) = start(&s);
    p.take_commands();
    for t in &s.tracks {
        assert!((p.shared.late(From::Track(t.id)) - 0.03).abs() < 1e-6);
    }
}

#[test]
fn moving_a_track_as_it_plays_does_not_click() {
    let mut s = Set { looping: false, ..Set::default() };
    let a = s.add_track("A", Instrument::prism(None));
    let c = s.add_clip(a, 0.0, 16.0).unwrap();
    let note = Note { key: 36, start: 0.0, length: 16.0, velocity: 1.0, ..Default::default() };
    s.clip_mut(c).unwrap().notes.push(note);
    let (mut p, mut h) = start(&s);
    h.send(Command::Play);
    let mut out = vec![0f32; 2 * 480];
    let mut last = 0f32;
    let mut jumps = [0f32; 2];
    let mut quiet = f32::MAX;
    for i in 0..120 {
        if i >= 60 {
            s.track_mut(a).unwrap().shift = (i - 60) as f32;
            let plan = Arc::new(crate::plan::plan(&s));
            h.send(Command::Song {
                set: Arc::new(s.clone()),
                plan,
                instruments: vec![],
                devices: vec![],
                values: vec![],
            });
        }
        p.process(&mut out);
        for f in out.chunks(2) {
            jumps[(i >= 60) as usize] = jumps[(i >= 60) as usize].max((f[0] - last).abs());
            last = f[0];
        }
        if i > 20 {
            quiet = quiet.min(out.iter().fold(0f32, |m, x| m.max(x.abs())));
        }
    }
    assert!(quiet > 1e-3, "it went silent");
    assert!(jumps[1] < jumps[0] * 1.5, "{jumps:?}");
}
