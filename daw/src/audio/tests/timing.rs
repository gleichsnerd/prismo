// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Notes on their frame: tempo, swing, feel, the loop, and a beat from elsewhere.

use super::*;

/// A sound on the first beat is as loud as the same sound later on, through a group and all.
#[test]
fn the_first_hit_is_whole() {
    let mut s = Set::default();
    let group = s.add_track_of("Group", crate::model::Kind::Group, crate::model::Instrument::kit());
    let t = s.add_track("Drums", crate::model::Instrument::kit());
    s.track_mut(t).unwrap().output = Some(group);
    let c = s.add_clip(t, 0.0, 8.0).unwrap();
    let kick = |start: f64| Note { key: 36, start, length: 0.25, velocity: 1.0, ..Default::default() };
    s.clip_mut(c).unwrap().notes = vec![kick(0.0), kick(4.0)];
    let x = bounce(&s, &Default::default(), 48000.0, 0.0);
    let at = (s.seconds(4.0) * 48000.0).round() as usize * 2;
    let peak = |from: usize| x[from..from + 480].iter().fold(0f32, |m, v| m.max(v.abs()));
    assert!((peak(0) / peak(at) - 1.0).abs() < 0.05, "{} {}", peak(0), peak(at));
}

#[test]
fn notes_land_on_their_frame() {
    // A kit hit (instant attack) at beat 1.0 at 120 BPM, 48 kHz: frame 24000 exactly.
    let out = bounce(&kick_at(1.0), &none(), 48000.0, 0.5);
    let at = onset(&out, 1e-4).expect("the kick sounds");
    assert!((24000..24000 + 4).contains(&at), "kick at frame {at}");
    assert!(rms(&out[..24000 * 2]) == 0.0, "silence before it");
}

#[test]
fn a_clip_plays_with_its_feel() {
    let mut s = kick_at(0.25);
    s.looping = false;
    let at = |s: &Set| onset(&bounce(s, &none(), 48000.0, 0.0), 1e-3).unwrap() as f64 / 24000.0;
    assert!((at(&s) - 0.25).abs() < 0.01);
    s.tracks[0].clips[0].groove = Some("Shuffle".into());
    assert!((at(&s) - 0.333).abs() < 0.01, "{}", at(&s));
    // It's instead of the song's swing, not as well.
    s.swing = 1.0;
    assert!((at(&s) - 0.333).abs() < 0.01, "{}", at(&s));
    // One that isn't there any more is no feel at all.
    (s.swing, s.tracks[0].clips[0].groove) = (0.0, Some("Lost".into()));
    assert!((at(&s) - 0.25).abs() < 0.01);
}

#[test]
fn a_sliding_tempo_carries_notes_with_it() {
    let mut s = kick_at(8.0);
    (s.tempo, s.looping) = (60.0, false);
    s.tracks[0].clips[0].length = 16.0;
    s.tempo_changes = vec![TempoChange { beat: 12.0, bpm: 180.0, smooth: true }];
    let out = bounce(&s, &none(), 48000.0, 0.5);
    let want = time::seconds(&s, 8.0) * 48000.0;
    let at = onset(&out, 1e-3).unwrap() as f64;
    assert!((at - want).abs() < 40.0, "{at}, not {want}");
}

#[test]
fn tempo_changes_move_notes() {
    // 120 BPM for two beats (1 s), then 60: beat 3 is at 2 s.
    let mut s = kick_at(3.0);
    s.tempo_changes = vec![TempoChange { beat: 2.0, bpm: 60.0, smooth: false }];
    let out = bounce(&s, &none(), 48000.0, 0.5);
    let at = onset(&out, 1e-4).unwrap();
    assert!((96000..96000 + 4).contains(&at), "kick at frame {at}");
}

#[test]
fn swing_pushes_off_beats() {
    let mut s = kick_at(0.25);
    s.swing = 1.0;
    let out = bounce(&s, &none(), 48000.0, 0.5);
    let at = onset(&out, 1e-4).unwrap();
    let want = ((0.25 + 0.25 / 3.0) * 24000.0) as usize;
    assert!((want..want + 4).contains(&at), "kick at frame {at}, wanted {want}");
}

#[test]
fn follows_a_beat_from_outside() {
    use crate::together::{Clock, Follow, Lead};
    use std::time::{Duration, Instant};
    let mut s = Set { looping: false, tempo: 120.0, ..Set::default() };
    let t = s.add_track("Kick", Instrument::kit());
    let c = s.add_clip(t, 0.0, 16.0).unwrap();
    for b in 0..16 {
        let note = Note { key: 36, start: b as f64, length: 0.25, velocity: 1.0, ..Default::default() };
        s.clip_mut(c).unwrap().notes.push(note);
    }
    let (mut p, mut h) = start(&s);
    let clock = Arc::new(std::sync::Mutex::new(Clock::default()));
    let told = Arc::new(crate::together::Told::default());
    h.send(Command::Follow(Some(Box::new(Follow::new(Lead::Clock(clock.clone()), told.clone())))));
    h.send(Command::Play);
    // A drum machine at 126, starting at beat 4; a sound card asking for sound as it's needed.
    let each = Duration::from_secs_f64(60.0 / 126.0 / 24.0);
    let began = Instant::now();
    clock.lock().unwrap().hear(&[0xf2, 16, 0], began);
    clock.lock().unwrap().hear(&[0xfb], began);
    let mut ticks = 0u32;
    let mut frames = 0u64;
    while began.elapsed() < Duration::from_millis(2500) {
        while began + each * ticks <= Instant::now() {
            clock.lock().unwrap().hear(&[0xf8], began + each * ticks);
            ticks += 1;
        }
        let due = began + Duration::from_secs_f64(frames as f64 / 48000.0);
        if Instant::now() >= due {
            p.process(&mut [0f32; 1024]);
            frames += 512;
        }
        std::thread::sleep(Duration::from_micros(500));
    }
    let late = crate::gear::SPEAKERS.load(Ordering::Relaxed) as f64 / 1e6;
    let theirs = 4.0 + (began.elapsed().as_secs_f64() + late) * 126.0 / 60.0;
    let ours = h.shared.beat();
    assert!((ours - theirs).abs() < 0.12, "{ours} when they're at {theirs}");
    let bpm = f64::from_bits(told.bpm.load(Ordering::Relaxed));
    assert!((bpm - 126.0).abs() < 1.5, "{bpm}");
}

#[test]
fn comes_in_on_the_others_bar() {
    let _turn = crate::together::ALONE.lock().unwrap_or_else(|e| e.into_inner());
    use crate::together::{Follow, Lead, Link};
    use std::time::{Duration, Instant};
    let (Some(ours), Some(theirs)) = (Link::join(100.0), Link::join(100.0)) else { return };
    let began = Instant::now();
    while ours.others() == 0 && began.elapsed() < Duration::from_secs(4) {
        std::thread::sleep(Duration::from_millis(50));
    }
    if ours.others() == 0 {
        return; // no network here
    }
    let s = Set { looping: false, tempo: 100.0, ..Set::default() };
    let (mut p, mut h) = start(&s);
    let f = Follow::new(Lead::Link(Arc::new(ours)), Default::default());
    h.send(Command::Follow(Some(Box::new(f))));
    h.send(Command::Play);
    let (began, mut frames) = (Instant::now(), 0u64);
    let mut last = 0.0;
    while began.elapsed() < Duration::from_millis(3800) {
        if Instant::now() >= began + Duration::from_secs_f64(frames as f64 / 48000.0) {
            p.process(&mut [0f32; 512]);
            frames += 256;
            last = h.shared.beat();
        }
        std::thread::sleep(Duration::from_micros(300));
    }
    assert!(last > 0.5, "it came in");
    let late = crate::gear::SPEAKERS.load(Ordering::Relaxed) as f64 / 1e6;
    let (_, phase) = theirs.at(Instant::now() + Duration::from_secs_f64(late), 4.0);
    let off = (last - phase + 2.0).rem_euclid(4.0) - 2.0;
    assert!(off.abs() < 0.06, "{last} when they're {phase} into the bar");
}

#[test]
fn loops_back() {
    let s = Set { looping: true, loop_start: 0.0, loop_end: 2.0, ..kick_at(0.0) };
    let (mut p, mut h) = start(&s);
    h.send(Command::Play);
    let mut out = vec![0f32; 48000 * 2 * 3 / 2]; // 1.5 s = 3 beats
    p.process(&mut out);
    let b = h.shared.beat();
    assert!((b - 1.0).abs() < 1e-6, "wrapped to beat {b}");
    assert!(h.shared.playing());
}

#[test]
fn two_clocks_are_kept_together() {
    // One card a little fast, the other at another rate: neither runs dry nor falls behind.
    let (mut to, from) = RingBuffer::<f32>::new(24000);
    let mut c = Catch::new(from, 48000.0, 44100.0);
    let (mut gaps, mut heard) = (0, 0);
    for k in 0..6000 {
        for i in 0..481 {
            let v = ((k * 481 + i) as f32 * 0.05).sin() * 0.5 + 0.6;
            if to.slots() >= 2 {
                to.push(v).unwrap();
                to.push(v).unwrap();
            }
        }
        for _ in 0..441 {
            let (l, _) = c.next();
            if k > 20 {
                heard += 1;
                gaps += (l < 0.05) as usize;
            }
        }
        assert!(c.from.slots() / 2 <= c.hold * 4 + 481);
    }
    assert!(gaps * 1000 < heard, "{gaps} of {heard}");
}
