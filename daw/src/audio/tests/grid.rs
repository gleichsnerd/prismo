// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Clips started from the grid, and the song's parts.

use super::*;

#[test]
fn a_square_catches_its_bars() {
    let mut s = one_note_set(Instrument::prism(None), 0.0);
    s.tracks[0].clips[0].notes[0].length = 4.0;
    let synth = s.tracks[0].id;
    let t = s.add_track_of("Voice", Kind::Audio, Instrument::kit());
    s.track_mut(t).unwrap().from = From::Track(synth);
    let (mut p, mut h) = start(&s);
    let (out, mut rx) = rtrb::RingBuffer::new(1 << 17);
    let to = Arc::new(AtomicU64::new(f64::INFINITY.to_bits()));
    h.send(Command::Catch(Some(Box::new(Catching { track: t, from: 1.0, to: to.clone(), out }))));
    h.send(Command::Play);
    let mut all = vec![0f32; 2 * 30000];
    p.process(&mut all);
    to.store(2.0f64.to_bits(), Ordering::Relaxed);
    let mut rest = vec![0f32; 2 * 48000];
    p.process(&mut rest);
    all.extend(rest);
    let mut got = vec![];
    while let Ok(x) = rx.pop() {
        got.push(x);
    }
    // From the second beat to the third, to the frame (what's heard is only that track).
    assert_eq!(got.len(), 2 * 24000);
    let heard = &all[2 * 24000..2 * 48000];
    let by = rms(heard) / rms(&got);
    assert!(got.iter().zip(heard).all(|(a, b)| (a * by - b).abs() < 1e-4), "{by}");
}

/// A set with two scenes of one-bar clips on one track, and a lower note on its timeline.
fn grid_set() -> (Set, u64, [u64; 2]) {
    use crate::model::{Looped, Note};
    let mut s = Set { looping: true, loop_start: 0.0, loop_end: 16.0, tempo: 120.0, ..Set::default() };
    let t = s.add_track("Lead", Instrument::prism(None));
    let c = s.add_clip(t, 0.0, 16.0).unwrap();
    s.clip_mut(c).unwrap().notes = vec![Note { key: 40, length: 16.0, ..Default::default() }];
    let ids = [60u8, 72].map(|key| {
        let scene = s.add_scene();
        let id = s.add_clip(t, 0.0, 4.0).unwrap();
        let mut clip = s.track_mut(t).unwrap().clips.pop().unwrap();
        clip.looped = Some(Looped { start: 0.0, end: 4.0, from: 0.0 });
        clip.notes = vec![Note { key, length: 1.0, ..Default::default() }];
        s.put_in_slot(t, scene, clip);
        id
    });
    (s, t, ids)
}

/// Play until this beat of the time played, and say what's held.
fn play_to(p: &mut Player, run: f64) -> Vec<u8> {
    let mut out = [0f32; 128];
    while p.run() < run {
        p.process(&mut out);
    }
    p.strips[0].held.iter().map(|h| h.key).collect()
}

#[test]
fn the_grid_starts_on_the_bar_and_plays_through_the_loop() {
    let (s, track, [a, b]) = grid_set();
    let (mut p, mut h) = start(&s);
    h.send(Command::Play);
    assert_eq!(play_to(&mut p, 1.0), [40]);
    h.send(Command::Grid(Grid::Start { track, clip: a, now: false, stutter: false }));
    assert_eq!(play_to(&mut p, 3.9), [40], "not till the bar");
    assert_eq!(play_to(&mut p, 4.1), [60]);
    assert_eq!(play_to(&mut p, 5.5), [0u8; 0]);
    assert_eq!(play_to(&mut p, 8.1), [60], "round again");
    assert_eq!(h.shared.grid(0).0, a);
    // The song goes round at 16; the clip doesn't notice.
    for bar in 3..7 {
        assert_eq!(play_to(&mut p, bar as f64 * 4.0 + 0.1), [60]);
        assert_eq!(play_to(&mut p, bar as f64 * 4.0 + 1.5), [0u8; 0]);
    }
    assert!(p.beat() < 16.0);
    // The other one, carrying on or not, then nothing, then the song.
    h.send(Command::Grid(Grid::Start { track, clip: b, now: false, stutter: false }));
    assert_eq!(play_to(&mut p, 28.1), [72]);
    h.send(Command::Grid(Grid::Stop { track, now: false }));
    assert_eq!(play_to(&mut p, 32.1), [0u8; 0]);
    assert_eq!(h.shared.grid(0).0, NOTHING);
    h.send(Command::Grid(Grid::Song));
    assert_eq!(play_to(&mut p, 33.0), [0u8; 0], "the song's note began long ago");
    h.send(Command::Stop);
    p.process(&mut [0f32; 128]);
    assert_eq!(h.shared.grid(0).0, 0);
}

#[test]
fn grid_clips_follow_on() {
    use crate::model::Then;
    let (mut s, track, [a, b]) = grid_set();
    s.slot_mut(a).unwrap().launch.then = Some(Then { after: 4.0, go: Go::Next, chance: 1.0 });
    let last = s.slot_mut(b).unwrap();
    last.clip.looped = None;
    let (mut p, mut h) = start(&s);
    h.send(Command::Grid(Grid::Quiet));
    h.send(Command::Grid(Grid::Start { track, clip: a, now: true, stutter: false }));
    h.send(Command::Play);
    assert_eq!(play_to(&mut p, 0.1), [60], "at once, from stopped");
    assert_eq!(play_to(&mut p, 4.1), [72]);
    assert_eq!(play_to(&mut p, 8.1), [0u8; 0], "one that doesn't repeat ends");
    assert_eq!(h.shared.grid(0).0, NOTHING);
    // What was played is said, for the timeline.
    h.send(Command::Record { from: 0.0, count_in: 0.0, clicks: true, tracks: Recorded::of(&s) });
    p.process(&mut [0f32; 128]);
    h.send(Command::Grid(Grid::Start { track, clip: b, now: false, stutter: false }));
    let run = p.run();
    play_to(&mut p, run + 10.0);
    let t: Vec<_> = std::iter::from_fn(|| h.turned.pop().ok())
        .filter(|t| t.track == track)
        .map(|t| (t.beat, t.on == On::Nothing))
        .collect();
    assert_eq!(t, [(0.0, true), (4.0, false), (8.0, true)]);
}

#[test]
fn sections_launch_on_the_bar() {
    let s = Set { looping: false, ..kick_at(0.0) };
    let (mut p, mut h) = start(&s);
    h.send(Command::Play);
    let mut out = vec![0f32; 2 * 12000]; // a quarter second: half a beat
    p.process(&mut out);
    h.send(Command::Launch(16.0));
    p.process(&mut out);
    assert!(h.shared.beat() < 4.0, "not yet: {}", h.shared.beat());
    let mut more = vec![0f32; 2 * 96000]; // two seconds: past the bar line at beat 4
    p.process(&mut more);
    let b = h.shared.beat();
    assert!((16.0..20.0).contains(&b), "jumped on the bar: {b}");
}
