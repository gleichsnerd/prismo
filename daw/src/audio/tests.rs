// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The player, checked to the frame.

use super::card::{Catch, push_frame};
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
use crate::model::{AudioPart, Instrument, Note, Point, Send, Target, TempoChange};

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

/// The frame the first sound starts at (left channel above `floor`).
fn onset(x: &[f32], floor: f32) -> Option<usize> {
    x.chunks(2).position(|f| f[0].abs() > floor)
}

fn one_note_set(inst: Instrument, at: f64) -> Set {
    let mut s = Set { tempo: 120.0, ..Set::default() };
    let t = s.add_track("T", inst);
    let c = s.add_clip(t, 0.0, 4.0).unwrap();
    s.clip_mut(c).unwrap().notes.push(Note { key: 60, start: at, length: 0.5, velocity: 1.0, ..Default::default() });
    s
}

fn kick_at(at: f64) -> Set {
    let mut s = one_note_set(Instrument::kit(), at);
    s.tracks[0].clips[0].notes[0].key = 36;
    s
}

fn none() -> Pool {
    Pool { rate: 48000.0, ..Pool::default() }
}

fn start(s: &Set) -> (Player, Handle) {
    let (p, mut h) = player(48000.0);
    let (instruments, devices) = engines(s, 48000.0);
    let plan = Arc::new(crate::plan::plan(s));
    h.send(Command::Song { set: Arc::new(s.clone()), plan, instruments, devices, values: vec![] });
    (p, h)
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
fn a_clip_moves_the_tracks_controls_while_it_plays() {
    use crate::model::Carried;
    let mut s = Set { looping: false, ..Set::default() };
    let t = s.add_track("Synth", Instrument::prism(None));
    let c = s.add_clip(t, 0.0, 4.0).unwrap();
    s.clip_mut(c).unwrap().notes = vec![Note { key: 60, length: 4.0, ..Default::default() }];
    let twice = crate::edit::move_clips(&mut s, &[c], 4.0, 0, &[t], true)[0];
    // The second is silenced half way through, and only it.
    let p = |beat, value| Point { beat, value, bend: 0.0 };
    s.clip_mut(twice).unwrap().carries =
        vec![Carried { target: Target::Volume, rest: 1.0, points: vec![p(0.0, 0.9), p(1.99, 0.9), p(2.0, 0.0)] }];
    let out = bounce(&s, &none(), 48000.0, 0.0);
    let loud = |a: f64, b: f64| rms(&out[2 * (a * 24000.0) as usize..2 * (b * 24000.0) as usize]);
    assert!(loud(2.5, 3.5) > 0.01 && loud(4.5, 5.5) > 0.01, "{} {}", loud(2.5, 3.5), loud(4.5, 5.5));
    assert!(loud(6.2, 7.8) < 1e-3, "{}", loud(6.2, 7.8));
    // An instrument's control goes back when the clip's done.
    let brightness = Target::Instrument { id: "f1_cutoff".into() };
    s.clip_mut(twice).unwrap().carries.clear();
    s.clip_mut(c).unwrap().carries = vec![Carried { target: brightness, rest: 1.0, points: vec![p(0.0, 0.0)] }];
    let (mut pl, mut h) = start(&s);
    h.send(Command::Play);
    let run = |pl: &mut Player, beats: f64| {
        let mut out = vec![0f32; (beats * 24000.0) as usize * 2];
        out.chunks_mut(1024).for_each(|b| pl.process(b));
    };
    run(&mut pl, 1.0);
    let low = pl.strips[0].auto[0].1;
    run(&mut pl, 4.0);
    assert!(pl.strips[0].auto[0].1 > low, "{low} and then {}", pl.strips[0].auto[0].1);
}

#[test]
fn keys_are_heard_where_theyre_tuned() {
    use crate::tuning::Tuning;
    for inst in [Instrument::prism(Some("Glass keys")), Instrument::sampler("Keys")] {
        let mut s = one_note_set(inst, 0.0);
        s.looping = false;
        let n = &mut s.tracks[0].clips[0].notes[0];
        (n.key, n.length) = (69, 2.0);
        let hz = |s: &Set| {
            let out = bounce(s, &none(), 48000.0, 0.0);
            let mono: Vec<f32> = out[2 * 12000..2 * 18000].chunks(2).map(|f| 0.5 * (f[0] + f[1])).collect();
            crate::ui::yin(&mono, 48000.0).unwrap()
        };
        let usual = hz(&s);
        // A, nine keys up from C, is four and a half semitones up in quarter tones.
        s.tuning = Tuning::built_in("Quarter tones: 24 steps");
        let by = 12.0 * (hz(&s) / usual).log2();
        assert!((by + 4.5).abs() < 0.05, "{by}");
        s.tuning = None;
        assert!((hz(&s) / usual - 1.0).abs() < 1e-3);
    }
}

#[test]
fn a_keyboard_can_be_given_to_a_track() {
    use crate::bluetooth::number;
    let mut s = Set::default();
    let a = s.add_track("A", Instrument::prism(None));
    let b = s.add_track("B", Instrument::prism(None));
    s.track_mut(b).unwrap().keyboard = Some("Pads".into());
    let (mut tx, rx) = rtrb::RingBuffer::<[u8; 4]>::new(64);
    let (mut p, mut h) = start(&s);
    h.send(Command::Midi(Some(rx)));
    h.send(Command::Focus(a));
    let mut out = vec![0f32; 512];
    let mut held = |p: &mut Player, who: u8, key: u8| {
        tx.push([0x90, key, 100, who]).unwrap();
        p.process(&mut out);
        let on: Vec<u64> = p.strips.iter().filter(|s| s.live & (1 << key) != 0).map(|s| s.id).collect();
        tx.push([0x80, key, 0, who]).unwrap();
        p.process(&mut out);
        assert!(p.strips.iter().all(|s| s.live == 0));
        on
    };
    // Its own keyboard plays it though another's chosen; any other plays the chosen one.
    assert_eq!(held(&mut p, number("Pads"), 60), [b]);
    assert_eq!(held(&mut p, number("Big keys"), 61), [a]);
    h.send(Command::Focus(b));
    assert_eq!(held(&mut p, number("Big keys"), 62), [] as [u64; 0]);
    // The computer's own keys go wherever's chosen.
    assert_eq!(held(&mut p, 0, 63), [b]);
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
fn every_instrument_sounds() {
    for inst in [
        Instrument::prism(Some("Pluck")),
        Instrument::prism(None),
        Instrument::kit(),
        Instrument::sampler("Keys"),
        Instrument::sampler("Choir"),
    ] {
        let label = inst.label();
        let mut s = one_note_set(inst, 0.0);
        if matches!(s.tracks[0].instrument, Instrument::Kit { .. }) {
            s.tracks[0].clips[0].notes[0].key = 38;
        }
        let out = bounce(&s, &none(), 48000.0, 0.5);
        let r = rms(&out);
        assert!(r > 1e-3 && r < 1.0, "{label}: rms {r}");
        assert!(out.iter().all(|x| x.is_finite()), "{label}: finite");
    }
}

#[test]
fn mute_solo_and_volume() {
    let mut s = Set::demo();
    let all = rms(&bounce(&s, &none(), 48000.0, 0.0));
    for t in &mut s.tracks {
        t.mute = true;
    }
    assert_eq!(rms(&bounce(&s, &none(), 48000.0, 0.0)), 0.0);
    for t in &mut s.tracks {
        t.mute = false;
    }
    s.tracks[2].solo = true;
    let drums = rms(&bounce(&s, &none(), 48000.0, 0.0));
    assert!(drums > 0.0 && drums < all * 1.5);
    s.tracks[2].volume -= 6.0;
    let quieter = rms(&bounce(&s, &none(), 48000.0, 0.0));
    assert!((quieter / drums - 0.501).abs() < 0.01, "-6 dB halves it: {}", quieter / drums);
}

#[test]
fn pan_moves_it() {
    let mut s = kick_at(0.0);
    s.tracks[0].clips[0].notes[0].key = 38;
    s.tracks[0].pan = 1.0;
    let out = bounce(&s, &none(), 48000.0, 0.2);
    let l: Vec<f32> = out.chunks(2).map(|f| f[0]).collect();
    let r: Vec<f32> = out.chunks(2).map(|f| f[1]).collect();
    assert!(rms(&l) < rms(&r) * 0.01, "hard right");
}

#[test]
fn groups_returns_and_sends() {
    let mut s = kick_at(0.0);
    let kick = s.tracks[0].id;
    let bus = s.add_track_of("Bus", Kind::Group, Instrument::kit());
    let ret = s.add_track_of("Verb", Kind::Return, Instrument::kit());
    s.add_device(ret, "reverb");
    let dry = rms(&bounce(&s, &none(), 48000.0, 1.0));
    // Through the bus: the bus's fader moves it.
    s.track_mut(kick).unwrap().output = Some(bus);
    s.track_mut(bus).unwrap().volume = -6.0;
    let bussed = rms(&bounce(&s, &none(), 48000.0, 1.0));
    assert!((bussed / dry - 0.501).abs() < 0.01, "{}", bussed / dry);
    // A send into the reverb return adds a tail after the kick has gone.
    s.track_mut(bus).unwrap().volume = 0.0;
    let out = bounce(&s, &none(), 48000.0, 2.0);
    let tail = rms(&out[2 * 48000 * 2..]);
    s.track_mut(kick).unwrap().sends.push(Send { to: ret, level: 0.0, pre: false });
    let wet = bounce(&s, &none(), 48000.0, 2.0);
    assert!(rms(&wet[2 * 48000 * 2..]) > tail * 3.0 + 1e-4, "the return rings on");
}

#[test]
fn devices_and_automation() {
    let mut s = kick_at(0.0);
    let t = s.tracks[0].id;
    let base = rms(&bounce(&s, &none(), 48000.0, 0.5));
    let u = s.add_device(t, "utility").unwrap();
    // Utility's gain knob at 0: -24 dB.
    s.track_mut(t).unwrap().devices[0].params[1] = 0.0;
    let quiet = rms(&bounce(&s, &none(), 48000.0, 0.5));
    assert!(quiet < base * 0.1, "{quiet} vs {base}");
    // Automation turns it back up.
    let lane = s.track_mut(t).unwrap().lane_mut(&Target::Device { device: u, param: 1 });
    lane.points = vec![Point { beat: 0.0, value: 0.5, bend: 0.0 }];
    let back = rms(&bounce(&s, &none(), 48000.0, 0.5));
    assert!((back / base - 1.0).abs() < 0.05, "{back} vs {base}");
    // Volume automation to silence.
    let lane = s.track_mut(t).unwrap().lane_mut(&Target::Volume);
    lane.points = vec![Point { beat: 0.0, value: -70.0, bend: 0.0 }];
    assert!(rms(&bounce(&s, &none(), 48000.0, 0.5)) < 1e-6);
    // A lane switched off leaves it alone.
    s.track_mut(t).unwrap().lane_mut(&Target::Volume).on = false;
    assert!(rms(&bounce(&s, &none(), 48000.0, 0.5)) > 0.0);
}

#[test]
fn modulators_move_controls() {
    use crate::model::{Modulator, Route, Source, Wave};
    let mut s = Set { looping: false, ..Set::default() };
    let pad = s.add_track("Pad", Instrument::prism(Some("Glass pad")));
    let c = s.add_clip(pad, 0.0, 8.0).unwrap();
    s.clip_mut(c).unwrap().notes.push(Note { key: 57, start: 0.0, length: 8.0, velocity: 1.0, ..Default::default() });
    // A square LFO a beat long on the volume: loud the first half of each beat, silent the second.
    let mut m = Modulator::lfo(900);
    m.source = Source::Lfo { wave: Wave::Square, beats: 1.0, phase: 0.0 };
    m.routes.push(Route { target: Target::Volume, depth: 1.0 });
    s.track_mut(pad).unwrap().mods.push(m);
    let out = bounce(&s, &none(), 48000.0, 0.0);
    // 120 bpm: a beat is 24000 frames; look at beat 2.
    let half = |from: usize| rms(&out[(48000 + from) * 2..(48000 + from + 9000) * 2]);
    let (up, down) = (half(1500), half(13500));
    assert!(down < up * 0.05, "{up} then {down}");

    // An envelope on a utility's gain opens it only while notes sound.
    let mut s = kick_at(0.0);
    let t = s.tracks[0].id;
    let u = s.add_device(t, "utility").unwrap();
    s.track_mut(t).unwrap().devices[0].params[1] = 0.0;
    let quiet = rms(&bounce(&s, &none(), 48000.0, 0.5));
    let mut e = Modulator::envelope(901);
    e.source = Source::Envelope { attack: 0.001, decay: 1.0, sustain: 1.0, release: 0.1 };
    e.routes.push(Route { target: Target::Device { device: u, param: 1 }, depth: 0.5 });
    s.track_mut(t).unwrap().mods.push(e);
    let open = rms(&bounce(&s, &none(), 48000.0, 0.5));
    assert!(open > quiet * 4.0, "{open} vs {quiet}");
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
fn one_records_the_other_over_the_network() {
    let _turn = crate::together::ALONE.lock().unwrap_or_else(|e| e.into_inner());
    use crate::together::{Follow, Lead, Link};
    use std::time::{Duration, Instant};
    let (Some(a), Some(b)) = (Link::join(120.0), Link::join(120.0)) else { return };
    let (a, b) = (Arc::new(a), Arc::new(b));
    crate::network::on(&a, true);
    crate::network::on(&b, true);
    // One plays a hit on each beat, and shares it.
    let mut s = Set { looping: true, loop_start: 0.0, loop_end: 4.0, tempo: 120.0, ..Set::default() };
    let t = s.add_track("Kick", Instrument::kit());
    let c = s.add_clip(t, 0.0, 4.0).unwrap();
    let hit = |b: i32| Note { key: 37, start: b as f64, length: 0.25, velocity: 1.0, ..Default::default() };
    s.clip_mut(c).unwrap().notes = (0..4).map(hit).collect();
    let (mut p, mut h) = start(&s);
    h.send(Command::Follow(Some(Box::new(Follow::new(Lead::Link(a.clone()), Default::default())))));
    h.send(Command::Share(t, Some(Box::new(Sink::new(&a, "Kick").unwrap()))));
    h.send(Command::Play);
    // The other has an empty track that records it.
    let mut s = Set { looping: false, tempo: 120.0, ..Set::default() };
    let t = s.add_track_of("Theirs", Kind::Audio, Instrument::kit());
    (s.track_mut(t).unwrap().arm, s.track_mut(t).unwrap().from) = (true, From::Net(0));
    let (mut q, mut g) = start(&s);
    g.send(Command::Follow(Some(Box::new(Follow::new(Lead::Link(b.clone()), Default::default())))));
    let (began, mut frames) = (Instant::now(), 0u64);
    let mut state = 0;
    let mut got: Vec<f32> = vec![];
    while began.elapsed() < Duration::from_millis(9500) {
        if Instant::now() < began + Duration::from_secs_f64(frames as f64 / 48000.0) {
            std::thread::sleep(Duration::from_micros(300));
            continue;
        }
        p.process(&mut [0f32; 512]);
        q.process(&mut [0f32; 512]);
        frames += 256;
        if state == 0
            && frames.is_multiple_of(4800 * 4)
            && let Some(c) = crate::network::channels(&b).first()
        {
            g.send(Command::Hear(0, Some(Box::new(Sound::new(&b, c, 48000.0).unwrap()))));
            state = 1;
        }
        if state == 1 && began.elapsed() > Duration::from_millis(3270) {
            g.send(Command::Record { from: 0.0, count_in: 0.0, clicks: true, tracks: Recorded::of(&s) });
            state = 2;
        }
        got.extend(std::iter::from_fn(|| g.audio.pop().ok()));
    }
    if state == 0 {
        return; // no network here
    }
    // Put back by as much as it says it's late, the hits are on the beats.
    let (from, late) = (g.shared.rec_from(), g.shared.late(From::Net(0)));
    let loud: Vec<f32> = got.chunks(2).map(|f| f[0].abs()).collect();
    let top = loud.iter().cloned().fold(0.0, f32::max);
    assert!(top > 0.05, "{top}: it was heard");
    let hits: Vec<f64> = (2000..loud.len())
        .filter(|i| loud[*i] > top * 0.3 && loud[i - 2000..*i].iter().all(|x| *x < top * 0.3))
        .map(|i| from + (i as f64 / 48000.0 - late) * 2.0)
        .collect();
    assert!(hits.len() >= 5, "{hits:?}");
    for b in &hits[1..] {
        assert!((b - b.round()).abs() < 0.01, "{hits:?}, {late} late");
    }
}

#[test]
fn gear_plays_and_comes_back() {
    let rx = crate::gear::pretend("player test");
    let mut s = Set { looping: false, ..Set::default() };
    let inst = Instrument::Gear {
        port: "player test".into(),
        channel: 3,
        program: None,
        hear: Some(From::Main),
        ms: 10.0,
        values: vec![("cc74".into(), 90.0)],
    };
    let t = s.add_track("Synth", inst.clone());
    let c = s.add_clip(t, 0.0, 4.0).unwrap();
    s.clip_mut(c).unwrap().notes.push(Note { key: 64, length: 0.25, velocity: 0.5, ..Default::default() });
    // A click beside it, to be held back to match.
    let k = s.add_track("Kick", Instrument::kit());
    let c = s.add_clip(k, 0.0, 4.0).unwrap();
    s.clip_mut(c).unwrap().notes.push(Note { key: 36, length: 0.25, velocity: 1.0, ..Default::default() });
    let alone = onset(&bounce(&s, &none(), 48000.0, 0.0), 0.01).unwrap();
    // A loud input all the time stands for its sound.
    let (mut tx, inp) = RingBuffer::new(96000);
    while tx.push(0.25).is_ok() {}
    let (mut p, mut h) = player_with_input(48000.0, Some((inp, 2)));
    let (mut instruments, devices) = engines(&s, 48000.0);
    assert_eq!(instruments.len(), 1, "gear isn't written out");
    instruments.push((t, Running::new(&inst, 48000.0).unwrap()));
    let plan = Arc::new(crate::plan::plan(&s));
    h.send(Command::Song { set: Arc::new(s.clone()), plan, instruments, devices, values: vec![] });
    h.send(Command::Beats(vec![crate::gear::Beat::new("player test", 48000.0)]));
    h.send(Command::Play);
    let mut out = vec![0f32; 2 * 24000];
    p.process(&mut out);
    assert_eq!(p.latency(), 480);
    // Its sound's there from the start, and the kick comes ten milliseconds late to meet it.
    // By then its fader has come up.
    let level = out[700];
    assert!(level > 0.1, "{level}");
    let kick = 350 + out[700..].chunks(2).position(|f| (f[0] - level).abs() > 0.02).unwrap();
    assert!(kick.abs_diff(alone + 480) < 60, "{kick} {alone}");
    std::thread::sleep(std::time::Duration::from_millis(700));
    let got: Vec<Vec<u8>> = rx.try_iter().map(|m| m.1).collect();
    for m in [vec![0xb3, 74, 90], vec![0x93, 64, 64], vec![0x83, 64, 0], vec![0xfa]] {
        assert!(got.contains(&m), "{m:x?} in {got:x?}");
    }
    assert!(got.iter().filter(|m| m[0] == 0xf8).count() >= 23);
}

#[test]
fn a_modular_is_played() {
    let _turn = crate::effects::LISTENING.lock().unwrap_or_else(|e| e.into_inner());
    let mut s = Set { looping: false, ..Set::default() };
    let inst = Instrument::gear(crate::volts::PORTS[1]);
    let t = s.add_track("Modular", inst.clone());
    let c = s.add_clip(t, 0.0, 4.0).unwrap();
    for (key, start) in [(72, 0.0), (48, 0.5)] {
        let n = Note { key, start, length: 0.25, velocity: 1.0, ..Default::default() };
        s.clip_mut(c).unwrap().notes.push(n);
    }
    let k = s.add_track("Kick", Instrument::kit());
    let c = s.add_clip(k, 0.0, 4.0).unwrap();
    s.clip_mut(c).unwrap().notes.push(Note { key: 36, start: 0.5, length: 0.25, velocity: 1.0, ..Default::default() });
    assert_eq!(engines(&s, 48000.0).0.len(), 1, "it isn't written out");
    // As the sound card asks for it, eight outputs at a time.
    let play = |s: &Set| {
        let (mut p, mut h) = player(48000.0);
        let (mut instruments, devices) = engines(s, 48000.0);
        instruments.push((t, Running::new(&inst, 48000.0).unwrap()));
        let plan = Arc::new(crate::plan::plan(s));
        h.send(Command::Song { set: Arc::new(s.clone()), plan, instruments, devices, values: vec![] });
        h.send(Command::Play);
        let mut card = Vec::new();
        for _ in 0..100 {
            let mut two = [0f32; 512];
            p.process(&mut two);
            let mut all = [0f32; 256 * 8];
            for (a, b) in all.chunks_mut(8).zip(two.chunks(2)) {
                a[..2].copy_from_slice(b);
            }
            crate::effects::go_out(&mut all, 8);
            card.extend(all.chunks(8).map(|f| <[f32; 8]>::try_from(f).unwrap()));
        }
        card
    };
    let beat = (48000.0 * 60.0 / s.tempo) as usize;
    let card = play(&s);
    let near = |a: f32, b: f32| assert!((a - b).abs() < 1e-3, "{a} {b}");
    // An octave up is a volt, and it's held: then let go of: then an octave down.
    let volts = |at: usize| (card[at][4] * 10.0, card[at][5] * 10.0);
    near(volts(beat / 8).0, 1.0);
    near(volts(beat / 8).1, 5.0);
    near(volts(beat * 3 / 8).1, 0.0);
    near(volts(beat * 5 / 8).0, -1.0);
    near(volts(beat * 5 / 8).1, 5.0);
    // With the kick that's beside it, and nowhere it shouldn't be.
    let kick = (beat / 4..).find(|i| card[*i][0].abs() > 0.001).unwrap();
    let gate = (beat * 3 / 8..).find(|i| card[*i][5] > 0.1).unwrap();
    assert!(kick.abs_diff(gate) < 100, "{kick} {gate}");
    assert!(card.iter().all(|f| [2, 3, 6, 7].iter().all(|i| f[*i] == 0.0)));
    assert!(card[..beat / 4].iter().all(|f| f[0].abs() < 1e-4), "a voltage isn't a sound: it's not in the mix");
}

/// A track with the tests' plugin of many parts, playing these keys through.
fn parts_set(keys: &[u8]) -> Option<(Set, u64)> {
    let path = crate::test_plugins::parts()?.to_string_lossy().into_owned();
    let inst = Instrument::Plugin { path, id: "test.parts".into(), name: "Parts".into(), state: None, values: vec![] };
    let mut s = one_note_set(inst, 0.0);
    let id = s.tracks[0].id;
    let c = &mut s.tracks[0].clips[0];
    c.notes = keys.iter().map(|k| Note { key: *k, length: 4.0, velocity: 1.0, ..Default::default() }).collect();
    Some((s, id))
}

#[test]
fn a_plugins_other_outputs() {
    let Some((mut s, id)) = parts_set(&[61, 62, 63]) else { return };
    let level = |s: &Set| {
        let (mut p, mut h) = start(s);
        h.send(Command::Play);
        let mut out = vec![0f32; 2 * 4800];
        p.process(&mut out);
        out[2 * 4000]
    };
    assert!(level(&s).abs() < 1e-6, "none of those keys is on the main output");
    // Its own track, above it even, and with the player on every core.
    let snare = s.add_out(id, 0, "Snare").unwrap();
    assert!(s.add_out(id, 0, "Snare").is_none(), "one's enough");
    assert_eq!(s.tracks[1].id, snare);
    let one = level(&s);
    assert!(one > 0.1, "{one}");
    s.tracks.swap(0, 1);
    assert!((level(&s) - one).abs() < 1e-6);
    s.track_mut(id).unwrap().mute = true;
    assert!((level(&s) - one).abs() < 1e-6, "the plugin's own track muted");
    let room = s.add_out(id, 2, "Room").unwrap();
    s.add_out(id, 1, "Mono");
    assert!((level(&s) - 3.0 * one).abs() < 1e-5, "{} {one}", level(&s));
    s.track_mut(room).unwrap().solo = true;
    assert!((level(&s) - one).abs() < 1e-6);
    // On many cores
    s.track_mut(room).unwrap().solo = false;
    let pool = none();
    assert_eq!(bounce_on(3, &s, &pool, 48000.0, 0.0), bounce_on(1, &s, &pool, 48000.0, 0.0));
}

#[test]
fn a_plugins_own_notes() {
    let Some((mut s, id)) = parts_set(&[60]) else { return };
    s.track_mut(id).unwrap().mute = true;
    let heard = |s: &Set| rms(&bounce(s, &none(), 48000.0, 0.0)[..48000]);
    assert!(heard(&s) < 1e-6);
    let hears = Hears { made: true, low: 72, high: 72, ..Hears::all_of(id) };
    let l = s.add_layer(id, "Made", Instrument::prism(None), hears).unwrap();
    let there = heard(&s);
    assert!(there > 1e-3, "the note an octave up is played: {there}");
    // Not the one that's played there; and through note effects of its own.
    s.track_mut(l).unwrap().hears = Some(Hears { low: 60, high: 60, ..hears });
    assert!(heard(&s) < 1e-6);
    s.track_mut(l).unwrap().hears = Some(hears);
    s.track_mut(l).unwrap().note_fx =
        vec![crate::notefx::NoteFx { id: 99, on: true, does: crate::notefx::Does::Chord { notes: vec![0, 7] } }];
    assert!(heard(&s) > 1e-3);
}

#[test]
fn plugins_know_the_time() {
    let Some((mut s, _)) = parts_set(&[127]) else { return };
    s.tempo = 90.0;
    let out = bounce(&s, &none(), 48000.0, 0.0);
    // A second in is a beat and a half.
    let (tempo, beat) = (out[96000], out[96001]);
    assert!((beat / tempo - 1.5 / 90.0).abs() < 2e-4, "{tempo} {beat}");
}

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

#[test]
fn crossfading() {
    let mut s = one_note_set(Instrument::prism(None), 0.0);
    let level = |s: &Set| rms(&bounce(s, &none(), 48000.0, 0.0)[..48000]);
    let whole = level(&s);
    for (side, at, want) in [(-1, 0.0, 1.0), (-1, 1.0, 0.0), (1, 1.0, 1.0), (1, -0.5, 0.5), (0, 1.0, 1.0)] {
        (s.tracks[0].side, s.crossfade) = (side, at);
        assert!((level(&s) / whole - want).abs() < 0.01, "{side} {at}: {} of {whole}", level(&s));
    }
}

#[test]
fn effects_side_by_side() {
    let mut s = Set { looping: false, ..Set::default() };
    let t = s.add_track("Pad", Instrument::prism(Some("Glass pad")));
    let c = s.add_clip(t, 0.0, 8.0).unwrap();
    for key in [45, 57, 64, 81] {
        s.clip_mut(c).unwrap().notes.push(Note { key, length: 7.0, velocity: 0.5, ..Default::default() });
    }
    let plain = bounce(&s, &none(), 48000.0, 0.5);
    let off = |a: &[f32], b: &[f32]| rms(&a.iter().zip(b).map(|(x, y)| x - y).collect::<Vec<_>>()) / rms(b);
    let split = s.add_device(t, "split").unwrap();
    fn dev(s: &mut Set, id: u64) -> &mut crate::model::Device {
        s.device_mut(id).unwrap()
    }
    // Copies of it add up to it.
    for into in 0..3 {
        dev(&mut s, split).params[0] = into as f32;
        let out = bounce(&s, &none(), 48000.0, 0.5);
        assert!(off(&out, &plain) < 1e-4, "{into}: {}", off(&out, &plain));
    }
    // By pitch it's as loud, all the way up.
    for into in 3..5 {
        dev(&mut s, split).params[0] = into as f32;
        let out = bounce(&s, &none(), 48000.0, 0.5);
        let (a, b) = (rms(&out[48000..]), rms(&plain[48000..]));
        assert!((a / b - 1.0).abs() < 0.03, "{into}: {a} {b}");
    }
    // An effect that makes one part late holds the other back to match.
    dev(&mut s, split).params[0] = 0.0;
    let lim = s.add_device_to(split, 1, "limiter").unwrap();
    dev(&mut s, lim).params[1] = 0.0;
    let after = s.add_device(t, "utility").unwrap();
    dev(&mut s, after).on = false;
    let out = bounce(&s, &none(), 48000.0, 0.5);
    assert!(off(&out, &plain) < 2e-3, "{}", off(&out, &plain));
    // What's in one part is that part's alone.
    let g = s.add_device_to(split, 1, "utility").unwrap();
    dev(&mut s, g).params[1] = 1.0; // 24 dB up
    assert_eq!(s.track(t).unwrap().devices.iter().map(|d| d.id).collect::<Vec<_>>(), [split, lim, g, after]);
    dev(&mut s, split).params[2] = -60.0;
    let out = bounce(&s, &none(), 48000.0, 0.5);
    assert!((rms(&out) / rms(&plain) - 0.5).abs() < 0.01, "only the first copy's heard");
    dev(&mut s, split).params[2] = 0.0;
    dev(&mut s, split).params[1] = -60.0;
    let out = bounce(&s, &none(), 48000.0, 0.5);
    assert!(rms(&out) > rms(&plain) * 3.0);
    // Off, it's passed by with all that's in it.
    dev(&mut s, split).on = false;
    let out = bounce(&s, &none(), 48000.0, 0.5);
    assert!(off(&out, &plain) < 1e-4, "{}", off(&out, &plain));
}

#[test]
fn one_knob_turns_several() {
    use crate::model::{Modulator, Route, Source};
    let mut s = Set { looping: false, ..Set::default() };
    let pad = s.add_track("Pad", Instrument::prism(Some("Glass pad")));
    let c = s.add_clip(pad, 0.0, 8.0).unwrap();
    s.clip_mut(c).unwrap().notes.push(Note { key: 57, length: 8.0, velocity: 1.0, ..Default::default() });
    // It turns the volume down and the pan to the left.
    let mut k = Modulator::knob(900);
    k.routes.push(Route { target: Target::Volume, depth: -0.3 });
    k.routes.push(Route { target: Target::Pan, depth: -0.5 });
    s.track_mut(pad).unwrap().mods.push(k);
    let sides = |s: &Set, from: usize| {
        let out = bounce(s, &none(), 48000.0, 0.0);
        let part = &out[from * 2..(from + 24000) * 2];
        let side = |c: usize| rms(&part.chunks(2).map(|f| f[c]).collect::<Vec<_>>());
        (side(0), side(1))
    };
    let (l, r) = sides(&s, 96000);
    s.track_mut(pad).unwrap().mods[0].source = Source::Knob { value: 1.0 };
    let (l1, r1) = sides(&s, 96000);
    assert!(l1 < l * 0.6 && r1 < r * 0.01, "{l} {r} then {l1} {r1}");
    // And changes can be drawn for it, over where it's turned to.
    s.track_mut(pad).unwrap().automation.push(crate::model::Lane {
        target: Target::Knob { knob: 900 },
        points: vec![Point { beat: 0.0, value: 0.0, bend: 0.0 }],
        on: true,
    });
    let (l2, r2) = sides(&s, 96000);
    assert!((l2 / l - 1.0).abs() < 0.02 && (r2 / r - 1.0).abs() < 0.02, "{l2} {r2}");
}

#[test]
fn sidechain_ducks() {
    let mut s = Set::default();
    let pad = s.add_track("Pad", Instrument::prism(Some("Glass pad")));
    let c = s.add_clip(pad, 0.0, 8.0).unwrap();
    s.clip_mut(c).unwrap().notes.push(Note { key: 57, start: 0.0, length: 8.0, velocity: 1.0, ..Default::default() });
    let kick = s.add_track("Kick", Instrument::kit());
    let c = s.add_clip(kick, 0.0, 8.0).unwrap();
    for b in 0..8 {
        s.clip_mut(c).unwrap().notes.push(Note {
            key: 36,
            start: b as f64,
            length: 0.25,
            velocity: 1.0,
            ..Default::default()
        });
    }
    s.track_mut(kick).unwrap().mute = true;
    let plain = rms(&bounce(&s, &none(), 48000.0, 0.0));
    s.add_device(pad, "compressor").unwrap();
    s.track_mut(pad).unwrap().devices[0].sidechain = Some(kick);
    let ducked = rms(&bounce(&s, &none(), 48000.0, 0.0));
    assert!(ducked < plain * 0.8, "{ducked} vs {plain}");
}

#[test]
fn a_cut_recording_sounds_the_same() {
    let v: Vec<f32> = (0..48000 * 8)
        .flat_map(|i| {
            let t = i as f32 / 48000.0;
            let x = 0.3 * ((200.0 + 20.0 * t) * t * std::f32::consts::TAU).sin();
            [x, x]
        })
        .collect();
    for (name, reverse, warp, transpose, looped) in [
        ("plain", false, None, 0.0, false),
        ("up 3", false, None, 3.0, false),
        ("back", true, None, 0.0, false),
        ("back up 3", true, None, 3.0, false),
        ("warp", false, Some(100.0), 0.0, false),
        ("warp back", true, Some(100.0), 0.0, false),
        ("loop", false, None, 0.0, true),
        ("loop back", true, None, 0.0, true),
        ("loop warp", false, Some(100.0), 0.0, true),
    ] {
        let mut pool = none();
        pool.rate = 48000.0;
        pool.sounds.insert(1, Arc::new(crate::pool::Audio::new(v.clone())));
        let mut s = Set { tempo: 120.0, looping: false, ..Set::default() };
        let t = s.add_track_of("Audio", Kind::Audio, Instrument::kit());
        let a = s.add_clip(t, 0.0, 8.0).unwrap();
        let c = s.clip_mut(a).unwrap();
        c.audio = Some(AudioPart { sound: 1, offset: 0.5, reverse, warp, transpose, ..Default::default() });
        if looped {
            c.looped = Some(crate::model::Looped { start: 0.0, end: 3.0, from: 0.0 });
        }
        fill_variants(&s, &mut pool);
        let whole = bounce(&s, &pool, 48000.0, 0.0);
        crate::edit::split(&mut s, a, 3.37);
        fill_variants(&s, &mut pool);
        let cut = bounce(&s, &pool, 48000.0, 0.0);
        let worst = whole.iter().zip(&cut).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(worst < 1e-5, "{name}: {worst}");
    }
}

/// What's sung to a song stays with it when the song's made faster or slower, and till then it's
/// the very sound that was recorded.
#[test]
fn whats_sung_keeps_up_with_the_song() {
    // A hit on every beat at 120, as it was heard.
    let mut v = vec![0f32; 48000 * 2 * 8];
    for beat in 0..16 {
        for i in 0..2400 {
            let x = (i as f32 * 0.09).sin() * (1.0 - i as f32 / 2400.0);
            let at = (beat * 24000 + i) * 2;
            (v[at], v[at + 1]) = (x, x);
        }
    }
    let mut pool = none();
    pool.rate = 48000.0;
    pool.sounds.insert(1, Arc::new(crate::pool::Audio::new(v.clone())));
    let mut s = Set { tempo: 120.0, looping: false, ..Set::default() };
    let t = s.add_track_of("Voice", Kind::Audio, Instrument::kit());
    crate::edit::lay_recording(&mut s, t, 1, 0.0, 8.0, 0.0).unwrap();
    let out = bounce(&s, &pool, 48000.0, 0.0);
    let top = v.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    let gain = out.iter().fold(0.0f32, |m, x| m.max(x.abs())) / top;
    let off = out.iter().zip(&v).map(|(a, b)| (a - b * gain).abs()).fold(0.0, f32::max);
    assert!(off < 1e-4, "{off}");
    for bpm in [100.0, 132.0] {
        s.tempo = bpm;
        fill_variants(&s, &mut pool);
        let out = bounce(&s, &pool, 48000.0, 0.0);
        let loud = |beat: f64| {
            let i = (beat * 60.0 / bpm * 48000.0) as usize * 2;
            out[i..i + 4000].iter().fold(0.0f32, |m, x| m.max(x.abs()))
        };
        for beat in 1..15 {
            let (on, between) = (loud(beat as f64), loud(beat as f64 + 0.5));
            assert!(on > 0.2 && between < on * 0.25, "{bpm}, beat {beat}: {on} {between}");
        }
    }
}

/// The biggest step from one frame to the next, over what a low, steady note has.
fn clicks(out: &[f32]) -> f32 {
    out.chunks_exact(2)
        .map(|f| f[0])
        .collect::<Vec<_>>()
        .windows(3)
        .map(|w| (w[2] - 2.0 * w[1] + w[0]).abs())
        .fold(0.0, f32::max)
}

/// A word taken out of a recording leaves no click, whether or not the gap's closed.
#[test]
fn whats_cut_out_leaves_no_click() {
    let v: Vec<f32> = (0..48000 * 8)
        .flat_map(|i| {
            let x = 0.5 * (i as f32 * 110.0 * std::f32::consts::TAU / 48000.0).cos();
            [x, x]
        })
        .collect();
    let mut pool = none();
    pool.rate = 48000.0;
    pool.sounds.insert(1, Arc::new(crate::pool::Audio::new(v)));
    let mut s = Set { tempo: 120.0, looping: false, ..Set::default() };
    let t = s.add_track_of("Voice", Kind::Audio, Instrument::kit());
    let c = crate::edit::lay_recording(&mut s, t, 1, 0.0, 8.0, 0.0).unwrap();
    // Its own beginning and end are as they were recorded.
    let inside = |out: &[f32], to: f64| clicks(&out[48000..(to * 96000.0) as usize]);
    let was = inside(&bounce(&s, &pool, 48000.0, 0.0), 7.5);
    for close in [false, true] {
        // At moments that are nowhere near each other in the wave.
        let mut s = s.clone();
        crate::edit::cut_out(&mut s, c, 5.0071, 6.3137, close).unwrap();
        let now = inside(&bounce(&s, &pool, 48000.0, 0.0), 6.5);
        assert!(now < was * 3.0 + 2e-3, "closed: {close}, {now} when it was {was}");
    }
}

#[test]
fn cut_edges_and_joined_takes_dont_click() {
    let tone = |hz: f32| -> Vec<f32> {
        (0..48000 * 8)
            .flat_map(|i| {
                let x = 0.5 * (i as f32 * hz * std::f32::consts::TAU / 48000.0).cos();
                [x, x]
            })
            .collect()
    };
    let mut pool = none();
    pool.sounds.insert(1, Arc::new(crate::pool::Audio::new(tone(110.0))));
    let mut s = Set { tempo: 120.0, looping: false, ..Set::default() };
    let t = s.add_track_of("Audio", Kind::Audio, Instrument::kit());
    let take = |offset| AudioPart { sound: 1, offset, ..Default::default() };
    let a = s.add_clip(t, 1.0, 4.0).unwrap();
    s.clip_mut(a).unwrap().audio = Some(take(1.0));
    // On its own, cut out of the middle of a note.
    let alone = clicks(&bounce(&s, &pool, 48000.0, 0.5));
    assert!(alone < 0.02, "{alone}");
    // From one take to another and back.
    let c = s.clip_mut(a).unwrap();
    c.takes = [1.0, 3.0021]
        .iter()
        .map(|o| crate::model::Take { name: "Take".into(), notes: vec![], audio: Some(take(*o)) })
        .collect();
    crate::edit::comp(&mut s, a, 1, 2.0, 3.0).unwrap();
    let out = bounce(&s, &pool, 48000.0, 0.5);
    let joined = clicks(&out);
    assert!(joined < 0.02, "{joined}");
    // And it never drops away in between.
    for beat in [2.0, 3.0] {
        let at = (beat * 24000.0) as usize;
        let loud = |k: usize| out[2 * k..2 * (k + 440)].iter().fold(0f32, |m, x| m.max(x.abs()));
        assert!(loud(at - 200) > 0.3, "{}", loud(at - 200));
    }
}

/// Adding an effect, or trying its ready-made settings or a whole set, doesn't make a track
/// jump out: on a voice and on a chord, it's not much louder than it was. (The ones that are
/// for making things louder do.)
#[test]
fn effects_dont_jump_out() {
    // Something like a voice: a buzz at a singing pitch through three formants, in words.
    let sr = 48000.0f32;
    let (mut turn, mut at) = (0.0f32, [[0f32; 2]; 3]);
    let voice: Vec<f32> = (0..48000 * 4)
        .flat_map(|i| {
            let s = i as f32 / sr;
            turn = (turn + 180.0 * 2f32.powf((s * 0.7).sin() / 3.0) / sr).fract();
            let x = (1.0 - 2.0 * turn) * 0.2;
            let mut y = 0.0;
            for (a, (hz, q, g)) in at.iter_mut().zip([(600.0, 8.0, 1.0), (1200.0, 10.0, 0.5), (2700.0, 12.0, 0.3)]) {
                let w = 2.0 * (std::f32::consts::PI * hz / sr).sin();
                a[1] += w * (x - a[0] - a[1] / q);
                a[0] += w * a[1];
                y += a[1] * g / q * 2.0;
            }
            let y = y * ((s * 2.2 * std::f32::consts::TAU).sin() * 0.5 + 0.5);
            [y, y]
        })
        .collect();
    let mut pool = none();
    pool.rate = 48000.0;
    pool.sounds.insert(1, Arc::new(crate::pool::Audio::new(voice)));
    let mut sung = Set { tempo: 120.0, looping: false, ..Set::default() };
    let t = sung.add_track_of("Voice", Kind::Audio, Instrument::kit());
    let c = sung.add_clip(t, 0.0, 8.0).unwrap();
    sung.clip_mut(c).unwrap().audio = Some(AudioPart { sound: 1, ..Default::default() });
    let mut pad = Set::demo();
    pad.looping = false;
    pad.tracks.truncate(1);
    pad.tracks[0].devices.clear();
    pad.tracks[0].sends.clear();
    let loud = |s: &Set, ds: &[crate::model::Device]| {
        let mut s = s.clone();
        s.tracks[0].devices = ds.iter().map(|d| crate::model::Device { id: s.new_id(), ..d.clone() }).collect();
        crate::export::loudness(&bounce(&s, &pool, 48000.0, 0.0), 48000)
    };
    let mut all: Vec<(String, Vec<crate::model::Device>)> = vec![];
    for (n, ..) in crate::presets::CHAINS.iter().filter(|c| c.0 != "Finished song") {
        all.push((n.to_string(), crate::presets::get(None, n).unwrap()));
    }
    for d in crate::devices::all().iter().filter(|d| !["split", "outside", "looper", "limiter"].contains(&d.kind)) {
        let mut s = Set::default();
        let id = s.add_track_of("x", Kind::Audio, Instrument::kit());
        s.add_device(id, d.kind);
        all.push((d.name.to_string(), s.track(id).unwrap().devices.clone()));
        for n in crate::presets::ready(d.kind) {
            all.push((format!("{} / {n}", d.name), crate::presets::get(Some(d.kind), n).unwrap()));
        }
    }
    // And Convolution in a stairwell, a closet and a cathedral.
    let mut seed = 1u32;
    let mut files = vec![];
    for ring in [1.5f32, 0.2, 8.0] {
        let file = std::env::temp_dir().join(format!("prismo-jump-{ring}-{}.wav", std::process::id()));
        let clap = (0..(ring * sr) as usize * 2).map(|i| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            ((seed >> 16) as f32 / 32768.0 - 1.0) * 10f32.powf(-3.0 * (i / 2) as f32 / sr / ring)
        });
        crate::pool::write_wav(&file, &clap.collect::<Vec<_>>(), 48000).unwrap();
        let mut s = Set::default();
        let id = s.add_track_of("x", Kind::Audio, Instrument::kit());
        let d = s.add_device(id, "convolve").unwrap();
        let path = file.to_string_lossy().into_owned();
        crate::rooms::read(&path, 48000.0).unwrap();
        s.device_mut(d).unwrap().set_room(Some(path));
        files.push(file);
        all.push((format!("Convolution, {ring} s"), s.track(id).unwrap().devices.clone()));
    }
    let dry = [loud(&sung, &[]), loud(&pad, &[])];
    let mut bad = vec![];
    for (name, ds) in all {
        let more = [loud(&sung, &ds) - dry[0], loud(&pad, &ds) - dry[1]];
        if more[0] + more[1] > 8.0 || more[0].max(more[1]) > 6.0 {
            bad.push(format!("{name}: {more:+.1?} dB"));
        }
    }
    files.iter().for_each(|f| drop(std::fs::remove_file(f)));
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// A track that plays one sound: a chord, or a line if it's a bass.
fn plays(inst: Instrument) -> Set {
    let bass = inst.label().starts_with("Bass");
    let mut s = Set { tempo: 120.0, looping: false, ..Set::default() };
    let t = s.add_track("x", inst);
    s.track_mut(t).unwrap().volume = 0.0;
    let c = s.add_clip(t, 0.0, 8.0).unwrap();
    let note = |start: f64, length: f64, key: u8| Note { key, start, length, velocity: 0.8, ..Default::default() };
    let bar = |b: f64| match bass {
        true => [36, 36, 43, 34].iter().enumerate().map(|(k, n)| note(b + k as f64 * 0.5, 0.45, *n)).collect(),
        false => [60, 64, 67].iter().map(|n| note(b, 1.8, *n)).collect::<Vec<_>>(),
    };
    s.clip_mut(c).unwrap().notes = (0..4).flat_map(|b| bar(b as f64 * 2.0)).collect();
    s
}

fn how_loud(s: &Set) -> f32 {
    crate::export::loudness(&bounce(s, &none(), 48000.0, 0.0), 48000)
}

/// Trying one sound after another isn't a shock. (Effects are as quiet as they like, and what's
/// struck is short: those only mustn't be too loud.)
#[test]
fn sounds_are_as_loud_as_each_other() {
    let synth = crate::sounds::SYNTH.iter().map(|s| Instrument::prism(Some(s.1)));
    let more = crate::instrument::PRISM_PATCHES.iter().map(|p| Instrument::prism(Some(p.0)));
    let own = crate::model::Synth::ALL.into_iter().flat_map(|y| y.sounds());
    let own = own.filter_map(|s| Instrument::own(s.1));
    let mut bad = vec![];
    for i in synth.chain(more).chain(own) {
        let (label, loud) = (i.label(), how_loud(&plays(i)));
        let (least, most) = match label.split(" · ").next().unwrap() {
            // Their outputs are about as low as they go.
            _ if label.ends_with("Glacier") || label.ends_with("Starlight") => (-21.5, -12.5),
            "Effect" => (-40.0, -13.5),
            "Pluck" => (-22.5, -14.0),
            "Bass" => (-22.5, -16.0),
            _ => (-21.5, -14.0),
        };
        if !(least..=most).contains(&loud) {
            bad.push(format!("{label}: {loud:.1}"));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// A song from before the sounds were levelled is as loud as it was.
#[test]
fn older_songs_keep_their_loudness() {
    for (name, moved) in [("Glass choir", -7.5), ("Reese", 6.0), ("Wobble", 6.0)] {
        let s = plays(Instrument::prism(Some(name)));
        let now = how_loud(&s);
        let old = s.to_json().replacen("\"version\": 3", "\"version\": 2", 1);
        let old = Set::from_json(&old).unwrap();
        assert!((now - how_loud(&old) - moved).abs() < 0.2, "{name}");
        assert_eq!(Set::from_json(&old.to_json()).unwrap(), old, "only once");
    }
}

#[test]
fn overlapping_clips_crossfade() {
    let mut pool = none();
    pool.sounds.insert(1, Arc::new(crate::pool::Audio::new(vec![0.0; 2 * 96000])));
    pool.sounds.insert(2, Arc::new(crate::pool::Audio::new(vec![0.5; 2 * 96000])));
    let mut s = Set { tempo: 120.0, looping: false, ..Set::default() };
    let t = s.add_track_of("Audio", Kind::Audio, Instrument::kit());
    let part = |sound| AudioPart {
        sound,
        offset: 0.0,
        gain: 0.0,
        fade_in: 0.0,
        fade_out: 0.0,
        reverse: false,
        warp: None,
        transpose: 0.0,
        ..Default::default()
    };
    let a = s.add_clip(t, 0.0, 4.0).unwrap();
    s.clip_mut(a).unwrap().audio = Some(part(1));
    let b = s.add_clip(t, 2.0, 4.0).unwrap();
    s.clip_mut(b).unwrap().audio = Some(part(2));
    let out = bounce(&s, &pool, 48000.0, 0.0);
    // B comes in from nothing at beat 2 and is all there by beat 4, where A ends.
    let at = |beat: f64| out[2 * (beat * 24000.0) as usize];
    assert!(at(2.0) < 0.01, "{}", at(2.0));
    assert!(at(3.0) > 0.3 && at(3.0) < 0.4, "{}", at(3.0));
    assert!((at(4.5) - 0.5).abs() < 0.01, "{}", at(4.5));
}

#[test]
fn audio_clips_play() {
    let mut pool = none();
    // A second of a 440 Hz tone.
    let tone: Vec<f32> = (0..48000)
        .flat_map(|i| {
            let v = 0.5 * (i as f32 * 440.0 * std::f32::consts::TAU / 48000.0).sin();
            [v, v]
        })
        .collect();
    pool.sounds.insert(7, Arc::new(crate::pool::Audio::new(tone)));
    let mut s = Set { tempo: 120.0, ..Set::default() };
    let t = s.add_track_of("Audio", Kind::Audio, Instrument::kit());
    let c = s.add_clip(t, 1.0, 2.0).unwrap();
    s.clip_mut(c).unwrap().audio = Some(AudioPart {
        sound: 7,
        offset: 0.0,
        gain: 0.0,
        fade_in: 0.0,
        fade_out: 0.0,
        reverse: false,
        warp: None,
        transpose: 0.0,
        ..Default::default()
    });
    let out = bounce(&s, &pool, 48000.0, 0.0);
    let at = onset(&out, 1e-3).unwrap();
    assert!((24000..24030).contains(&at), "starts at its beat: {at}");
    assert!((rms(&out[2 * 24000..2 * 72000]) - 0.3535).abs() < 0.01);
    // Warped from 60 BPM at 120: half as long, same pitch.
    s.clip_mut(c).unwrap().audio.as_mut().unwrap().warp = Some(60.0);
    s.clip_mut(c).unwrap().length = 4.0;
    let out = bounce(&s, &pool, 48000.0, 0.0);
    let sounding = out.chunks(2).filter(|f| f[0].abs() > 1e-3).count();
    assert!((sounding as i64 - 24000).abs() < 2000, "half a second: {sounding}");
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
fn records_midi_after_a_count_in() {
    let mut s = Set { tempo: 120.0, looping: false, ..Set::default() };
    let t = s.add_track("Keys", Instrument::sampler("Keys"));
    s.track_mut(t).unwrap().arm = true;
    let (mut p, mut h) = start(&s);
    h.send(Command::Record { from: 4.0, count_in: 4.0, clicks: true, tracks: Recorded::of(&s) });
    let mut out = vec![0f32; 2 * 512];
    p.process(&mut out);
    assert!(h.shared.beat() < 4.0 && h.shared.playing() && !h.shared.recording());
    h.send(Command::Live { key: 60, velocity: 0.9, on: true });
    p.process(&mut out);
    assert!(h.notes.pop().is_err(), "nothing recorded in the count-in");
    let mut big = vec![0f32; 2 * 48000 * 2];
    p.process(&mut big);
    assert!(h.shared.recording());
    h.send(Command::Live { key: 62, velocity: 0.9, on: true });
    p.process(&mut out);
    let n = h.notes.pop().unwrap();
    assert_eq!(n.key, 62);
    assert!(n.beat >= 4.0);
    assert!(rms(&big) > 0.0, "the click counts in and the note plays");
}

/// The first note's often played a hair before the count's done. It's kept, on the beat.
#[test]
fn an_early_first_note_is_kept() {
    let mut s = Set { tempo: 120.0, looping: false, ..Set::default() };
    let t = s.add_track("Keys", Instrument::sampler("Keys"));
    s.track_mut(t).unwrap().arm = true;
    let (mut p, mut h) = start(&s);
    h.send(Command::Record { from: 4.0, count_in: 4.0, clicks: true, tracks: Recorded::of(&s) });
    // To a tenth of a beat before it.
    let mut out = vec![0f32; 2 * (24000.0 * 3.9) as usize];
    p.process(&mut out);
    h.send(Command::Live { key: 60, velocity: 0.9, on: true });
    p.process(&mut out[..2 * 9600]);
    h.send(Command::Live { key: 60, velocity: 0.0, on: false });
    p.process(&mut out[..2 * 512]);
    let (on, off) = (h.notes.pop().unwrap(), h.notes.pop().unwrap());
    assert!(on.on && on.beat == 4.0 && !off.on && off.beat > 4.2, "{on:?} {off:?}");
}

/// With nothing to play along to there's a click, for that take only.
#[test]
fn a_take_can_have_a_click() {
    let mut s = Set { tempo: 120.0, looping: false, ..Set::default() };
    s.add_track("Keys", Instrument::sampler("Keys"));
    let (mut p, mut h) = start(&s);
    let mut beat = vec![0f32; 2 * 24000];
    let mut hear = |p: &mut Player| {
        p.process(&mut beat);
        rms(&beat)
    };
    h.send(Command::Record { from: 0.0, count_in: 0.0, clicks: true, tracks: Recorded::of(&s) });
    assert_eq!(hear(&mut p), 0.0);
    h.send(Command::Click(true));
    assert!(hear(&mut p) > 0.001);
    h.send(Command::Stop);
    h.send(Command::Play);
    hear(&mut p);
    assert_eq!(hear(&mut p), 0.0, "not after it");
}

#[test]
fn steps_and_followers() {
    use crate::model::{Modulator, Route, Source};
    // A pad held 8 beats; steps on its volume: up, down.
    let pad_set = |m: Modulator| {
        let mut s = Set { looping: false, ..Set::default() };
        let pad = s.add_track("Pad", Instrument::prism(Some("Glass pad")));
        let c = s.add_clip(pad, 0.0, 8.0).unwrap();
        s.clip_mut(c).unwrap().notes.push(Note {
            key: 57,
            start: 0.0,
            length: 8.0,
            velocity: 1.0,
            ..Default::default()
        });
        s.track_mut(pad).unwrap().mods.push(m);
        s
    };
    let mut m = Modulator::steps(900);
    m.source = Source::Steps { beats: 1.0, values: vec![1.0, -1.0] };
    m.routes.push(Route { target: Target::Volume, depth: 1.0 });
    let out = bounce(&pad_set(m), &none(), 48000.0, 0.0);
    let win = |b: f64| rms(&out[((b * 24000.0) as usize + 2000) * 2..((b * 24000.0) as usize + 20000) * 2]);
    assert!(win(3.0) < win(2.0) * 0.05, "{} then {}", win(2.0), win(3.0));

    // A follower on a muted kick turns the pad's utility up only when the kick hits.
    let mut s = pad_set(Modulator::lfo(901));
    s.tracks[0].mods.clear();
    let pad = s.tracks[0].id;
    let kick = s.add_track("Kick", Instrument::kit());
    let c = s.add_clip(kick, 0.0, 8.0).unwrap();
    s.clip_mut(c).unwrap().notes.push(Note { key: 36, start: 4.0, length: 0.25, velocity: 1.0, ..Default::default() });
    s.track_mut(kick).unwrap().mute = true;
    let u = s.add_device(pad, "utility").unwrap();
    s.track_mut(pad).unwrap().devices[0].params[1] = 0.0;
    let mut f = Modulator::follower(902);
    f.source = Source::Follower { track: Some(kick), attack: 0.001, release: 0.05, gain: 12.0 };
    f.routes.push(Route { target: Target::Device { device: u, param: 1 }, depth: 0.5 });
    s.track_mut(pad).unwrap().mods.push(f);
    let out = bounce(&s, &none(), 48000.0, 0.0);
    let at = |b: f64| rms(&out[((b * 24000.0) as usize + 200) * 2..((b * 24000.0) as usize + 3000) * 2]);
    assert!(at(4.0) > at(2.0) * 4.0, "{} when it hits, {} before", at(4.0), at(2.0));
}

#[test]
fn chance_and_flams() {
    let mut s = kick_at(1.0);
    s.looping = false;
    let onset = |s: &Set| bounce(s, &none(), 48000.0, 0.0).chunks(2).position(|f| f[0].abs() > 1e-3);
    let plain = onset(&s).unwrap();
    s.tracks[0].clips[0].notes[0].flam = true;
    let flam = onset(&s).unwrap();
    assert!(plain - flam > 600 && plain - flam < 1200, "a grace hit first: {plain} {flam}");
    s.tracks[0].clips[0].notes[0].flam = false;
    s.tracks[0].clips[0].notes[0].chance = 0.0;
    assert_eq!(onset(&s), None, "never");
}

/// A set with every way one track can depend on another.
fn tangled(tracks: usize) -> Set {
    use crate::model::{Modulator, Route};
    let mut s = Set { tempo: 128.0, looping: false, ..Set::default() };
    let outer = s.add_track_of("Outer", Kind::Group, Instrument::kit());
    let inner = s.add_track_of("Inner", Kind::Group, Instrument::kit());
    let verb = s.add_track_of("Verb", Kind::Return, Instrument::kit());
    let echo = s.add_track_of("Echo", Kind::Return, Instrument::kit());
    s.track_mut(inner).unwrap().output = Some(outer);
    s.add_device(verb, "reverb");
    s.add_device(echo, "delay");
    s.add_device(outer, "compressor");
    let mut ids = vec![];
    for i in 0..tracks {
        let inst = match i % 3 {
            0 => Instrument::prism(Some(["Wide saws", "Reese", "Glass pad"][i / 3 % 3])),
            1 => Instrument::kit(),
            _ => Instrument::sampler("Keys"),
        };
        let t = s.add_track(&format!("T{i}"), inst);
        ids.push(t);
        let c = s.add_clip(t, 0.0, 8.0).unwrap();
        for k in 0..16 {
            s.clip_mut(c).unwrap().notes.push(Note {
                key: if i % 3 == 1 { 36 + (k % 8) as u8 } else { 40 + ((i * 5 + k * 3) % 36) as u8 },
                start: k as f64 * 0.5 + (i % 4) as f64 * 0.07,
                length: 0.7,
                velocity: 0.8,
                ..Default::default()
            });
        }
        let t = s.track_mut(t).unwrap();
        t.volume = -12.0;
        t.output = [None, Some(inner), Some(outer)][i % 3];
        t.sends.push(Send { to: verb, level: -9.0, pre: i % 2 == 0 });
        t.sends.push(Send { to: echo, level: -12.0, pre: i % 2 == 1 });
    }
    for i in 0..tracks {
        // Ducked by the next track, and moved by the one before: listening both ways.
        let (next, before) = (ids[(i + 1) % tracks], ids[(i + tracks - 1) % tracks]);
        s.add_device(ids[i], "compressor");
        let t = s.track_mut(ids[i]).unwrap();
        if i % 2 == 0 {
            t.devices[0].sidechain = Some(next);
        }
        if i % 4 == 1 {
            t.mods.push(Modulator {
                source: Source::Follower { track: Some(before), attack: 0.01, release: 0.1, gain: 0.0 },
                routes: vec![Route { target: Target::Pan, depth: 0.5 }],
                ..Modulator::follower(900 + i as u64)
            });
        }
    }
    s
}

/// A full ring drops whole frames, so left stays left and a take can be finished.
#[test]
fn frames_are_never_split() {
    let (mut to, mut from) = rtrb::RingBuffer::<f32>::new(2 * INPUTS + 1);
    for i in 0..4 {
        push_frame(&mut to, &[i as f32; INPUTS]);
    }
    let got: Vec<f32> = std::iter::from_fn(|| from.pop().ok()).collect();
    assert_eq!(got, [[0.0; INPUTS], [1.0; INPUTS]].concat());
}

#[test]
fn many_cores_sound_the_same() {
    let s = tangled(12);
    let one = bounce_on(1, &s, &none(), 48000.0, 1.0);
    assert!(rms(&one) > 0.01);
    for cores in [2, 4, 7] {
        let many = bounce_on(cores, &s, &none(), 48000.0, 1.0);
        let same = one.len() == many.len() && one.iter().zip(&many).all(|(a, b)| a.to_bits() == b.to_bits());
        assert!(same, "{cores} cores");
    }
}

#[test]
fn cores_and_changes_while_playing() {
    // Tracks come and go, and the playhead jumps, with helpers at work.
    let s = tangled(6);
    let run = |cores: usize| {
        let (mut p, mut h) = start(&s);
        p.use_cores(cores, false);
        h.send(Command::Watch(s.tracks[5].id));
        h.send(Command::Play);
        let mut all = vec![];
        let mut heard = 0;
        for i in 0..300 {
            if i % 50 == 25 {
                let mut x = s.clone();
                x.tracks.remove(5 + i / 50 % 3);
                let plan = Arc::new(crate::plan::plan(&x));
                h.send(Command::Song { set: Arc::new(x), plan, instruments: vec![], devices: vec![], values: vec![] });
                h.send(Command::Seek(i as f64 / 100.0));
            }
            let mut out = vec![0f32; [128, 512, 77][i % 3] * 2];
            p.process(&mut out);
            all.extend(out);
            while h.tap.pop().is_ok() {
                heard += 1;
            }
            h.collect();
        }
        (all, heard)
    };
    let (a, b) = (run(1), run(4));
    assert!(rms(&a.0) > 0.005 && a.1 > 0);
    assert!(a == b);
}

/// How much faster more cores are: `cargo test --release cores_bench -- --ignored --nocapture`
#[test]
#[ignore]
fn cores_bench() {
    for (name, s) in [
        ("tangled", tangled(24)),
        ("side by side", {
            let mut s = tangled(24);
            for t in &mut s.tracks {
                t.mods.clear();
                t.devices.iter_mut().for_each(|d| d.sidechain = None);
            }
            s
        }),
    ] {
        let mut first = 0.0;
        for cores in (0..).map(|k| 1 << k).take_while(|c| *c <= crate::cores::available()) {
            // Only the playing: making the instruments is another matter.
            let (mut p, mut h) = start(&s);
            p.use_cores(cores, true);
            p.take_commands();
            h.send(Command::Play);
            let mut out = vec![0f32; 512];
            let blocks = 48000 * 4 / 256;
            let from = std::time::Instant::now();
            for _ in 0..blocks {
                p.process(&mut out);
            }
            let took = from.elapsed().as_secs_f64();
            if cores == 1 {
                first = took;
            }
            let long = blocks as f64 * 256.0 / 48000.0;
            println!("{name}: {cores} cores: {:.0}% of real time, {:.2}x", took / long * 100.0, first / took);
        }
    }
}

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
        out.chunks(2).position(|f| f[0].abs() > 1e-3).unwrap()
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

#[test]
fn the_chosen_track_plays_and_the_pedal_holds() {
    let mut s = Set { looping: false, ..Set::default() };
    let a = s.add_track("A", Instrument::prism(None));
    let b = s.add_track("B", Instrument::prism(None));
    for t in &mut s.tracks {
        t.arm = false;
    }
    let (mut p, mut h) = start(&s);
    let (mut tx, rx) = rtrb::RingBuffer::<[u8; 4]>::new(64);
    h.send(Command::Midi(Some(rx)));
    let mut out = vec![0f32; 2 * 512];
    let mut step = |p: &mut Player| {
        p.process(&mut out);
        [a, b].map(|id| p.strips.iter().find(|s| s.id == id).unwrap().live)
    };
    let c = 1u128 << 60;
    tx.push([0x90, 60, 100, 0]).unwrap();
    assert_eq!(step(&mut p), [0, 0], "nothing is armed or chosen");
    h.send(Command::Focus(b));
    tx.push([0x90, 60, 100, 0]).unwrap();
    assert_eq!(step(&mut p), [0, c]);
    // Another is chosen with the key down: it still ends where it began.
    h.send(Command::Focus(a));
    step(&mut p);
    tx.push([0x80, 60, 0, 0]).unwrap();
    assert_eq!(step(&mut p), [0, 0]);
    // The pedal holds what's let go of, until it's up.
    for m in [[0xb0, 64, 127], [0x90, 60, 100], [0x80, 60, 0]] {
        let [a, b, c] = m;
        tx.push([a, b, c, 0]).unwrap();
    }
    assert_eq!(step(&mut p), [c, 0]);
    tx.push([0xb0, 64, 0, 0]).unwrap();
    assert_eq!(step(&mut p), [0, 0]);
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
fn note_effects_play_clips_and_keys() {
    use crate::notefx::{Does, NoteFx, Order};
    use Note;
    let mut s = Set { looping: true, loop_start: 0.0, loop_end: 4.0, tempo: 120.0, ..Set::default() };
    let t = s.add_track("Lead", Instrument::prism(None));
    let c = s.add_clip(t, 0.0, 4.0).unwrap();
    s.clip_mut(c).unwrap().notes = vec![Note { key: 60, length: 1.0, ..Default::default() }];
    let does = Does::Arp { order: Order::Up, rate: 0.5, gate: 0.5, octaves: 2 };
    s.track_mut(t).unwrap().note_fx = vec![NoteFx { id: 99, on: true, does }];
    let (mut p, mut h) = start(&s);
    h.send(Command::Play);
    let mut seen = vec![];
    let mut out = [0f32; 128];
    let mut upto = |p: &mut Player, run: f64| {
        while p.run() < run {
            let b = p.run();
            p.process(&mut out);
            seen.extend(p.strips[0].events.iter().filter(|e| e.on).map(|e| ((b * 100.0).round() / 100.0, e.key)));
        }
        std::mem::take(&mut seen)
    };
    assert_eq!(upto(&mut p, 3.9), [(0.0, 60), (0.5, 72)]);
    // Held by hand through the end of the loop, it goes on past it.
    h.send(Command::Focus(t));
    h.send(Command::Live { key: 48, velocity: 0.8, on: true });
    let keys: Vec<u8> = upto(&mut p, 6.4).iter().map(|k| k.1).collect();
    assert_eq!(keys, [48, 60, 48, 60, 48], "up its two octaves, over and over");
    h.send(Command::Live { key: 48, velocity: 0.0, on: false });
    assert!(upto(&mut p, 7.9).is_empty() && !p.strips[0].chain.busy());
}

#[test]
fn layers_play_along() {
    use crate::model::{Hears, Note};
    let mut s = Set { looping: false, ..Set::default() };
    let t = s.add_track("Drums", Instrument::kit());
    let c = s.add_clip(t, 0.0, 4.0).unwrap();
    s.clip_mut(c).unwrap().notes = vec![
        Note { key: 36, length: 0.5, ..Default::default() },
        Note { key: 38, length: 0.5, velocity: 0.3, ..Default::default() },
    ];
    // One plays the kick's key instead of it, an octave up; one, whatever's hit softly.
    let low = Hears { low: 36, high: 36, transpose: 12, instead: true, ..Hears::all_of(t) };
    let a = s.add_layer(t, "A", Instrument::prism(None), low).unwrap();
    let soft = Hears { hard: 0.5, ..Hears::all_of(t) };
    let b = s.add_layer(t, "B", Instrument::prism(None), soft).unwrap();
    assert_eq!(s.tracks.iter().map(|t| t.id).collect::<Vec<_>>(), [t, a, b], "under what they're layers of");
    let (mut p, mut h) = start(&s);
    h.send(Command::Play);
    let mut out = [0f32; 128];
    p.process(&mut out);
    let ons = |p: &Player, i: usize| p.strips[i].events.iter().filter(|e| e.on).map(|e| e.key).collect::<Vec<_>>();
    assert_eq!((ons(&p, 1), ons(&p, 2)), (vec![48], vec![38]));
    assert_eq!(p.strips[0].leaves, 1 << 36);
    for _ in 0..1000 {
        p.process(&mut out);
    }
    // By hand on the drums, they hear it too.
    h.send(Command::Focus(t));
    h.send(Command::Live { key: 36, velocity: 0.9, on: true });
    p.process(&mut out);
    assert_eq!((ons(&p, 1), ons(&p, 2)), (vec![48], vec![]));
    // Heard with it when it's soloed, and it with them.
    s.track_mut(t).unwrap().solo = true;
    s.add_track("Other", Instrument::prism(None));
    let plan = crate::plan::plan(&s);
    assert_eq!(plan.slots.iter().take(4).map(|x| x.audible).collect::<Vec<_>>(), [true, true, true, false]);
}

#[test]
fn repeating_clips() {
    use crate::model::{Looped, Moved, Note, Point};
    let mut s = Set { looping: false, tempo: 120.0, ..Set::default() };
    let t = s.add_track("Lead", Instrument::sampler("Keys"));
    let id = s.add_clip(t, 1.0, 8.0).unwrap();
    let c = s.clip_mut(id).unwrap();
    c.notes = [(0.0, 60), (1.0, 64), (1.9, 67), (2.5, 72)]
        .map(|(start, key)| Note { key, start, length: 0.5, ..Default::default() })
        .to_vec();
    c.moved = vec![Moved {
        ctl: Ctl::Bend,
        points: vec![Point { beat: 0.0, value: 0.0, bend: 0.0 }, Point { beat: 2.0, value: 1.0, bend: 0.0 }],
    }];
    // Sets off at 0.5, then round 0 .. 2: the last note is outside it.
    c.looped = Some(Looped { start: 0.0, end: 2.0, from: 0.5 });
    let p: Vec<_> = c.passes(0.0, 8.0).map(|p| (p.at, p.from, p.to)).collect();
    assert_eq!(p, [(0.0, 0.5, 2.0), (1.5, 0.0, 2.0), (3.5, 0.0, 2.0), (5.5, 0.0, 2.0), (7.5, 0.0, 0.5)]);
    assert_eq!((c.content_at(0.0), c.content_at(1.5), c.content_at(4.0)), (0.5, 0.0, 0.5));
    assert_eq!(c.passes(3.6, 3.7).count(), 1);
    let whole = bounce(&s, &none(), 48000.0, 0.0);
    assert!(whole.iter().any(|x| x.abs() > 0.01));
    // Written out as notes it's the same, and so it is cut in two, and with its start pulled in.
    let same = |s: &Set, from: usize| {
        let o = bounce(s, &none(), 48000.0, 0.0);
        let d = whole.iter().zip(&o).skip(from).map(|(a, b)| (a - b).abs()).fold(0f32, f32::max);
        assert!(d < 0.02, "{d}");
    };
    let mut w = s.clone();
    crate::edit::set_looping(&mut w, id, false);
    assert_eq!(w.clip(id).unwrap().1.notes.len(), 2 + 3 + 3 + 3 + 1);
    same(&w, 0);
    let mut w = s.clone();
    crate::edit::split(&mut w, id, 5.0).unwrap();
    assert_eq!(w.tracks[0].clips.len(), 2);
    same(&w, 0);
    let mut w = s.clone();
    crate::edit::trim(&mut w, id, 4.0, 5.0);
    assert_eq!(w.clip(id).unwrap().1.looped.unwrap().from, 1.5);
    crate::edit::trim(&mut w, id, 1.0, 8.0);
    assert_eq!(w.clip(id).unwrap().1.looped.unwrap().from, 0.5);
    same(&w, 0);
}

#[test]
fn headphones_hear_what_the_room_doesnt() {
    let mut s = Set { looping: false, metronome: true, ..Set::default() };
    let t = s.add_track("Synth", Instrument::prism(None));
    let c = s.add_clip(t, 0.0, 4.0).unwrap();
    s.clip_mut(c).unwrap().notes = vec![Note { key: 60, length: 4.0, ..Default::default() }];
    // Its fader's down, and it's picked to be listened to.
    (s.track_mut(t).unwrap().volume, s.track_mut(t).unwrap().cue) = (-60.0, true);
    let play = |s: &Set| {
        let (mut p, mut h) = player(48000.0);
        let (to, mut from) = RingBuffer::new(96000 * 2);
        p.listen_apart(to);
        let (instruments, devices) = engines(s, 48000.0);
        let plan = Arc::new(crate::plan::plan(s));
        h.send(Command::Song { set: Arc::new(s.clone()), plan, instruments, devices, values: vec![] });
        h.send(Command::Play);
        let mut out = vec![0f32; 96000];
        out.chunks_mut(1024).for_each(|b| p.process(b));
        (rms(&out), rms(&std::iter::from_fn(|| from.pop().ok()).collect::<Vec<_>>()))
    };
    let (room, own) = play(&s);
    assert!(room < 1e-3 && own > 0.01, "{room} {own}");
    // The click alone is still only for whoever's playing.
    s.track_mut(t).unwrap().cue = false;
    let (room, own) = play(&s);
    assert!(room < 1e-3 && own > 0.003, "{room} {own}");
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

#[test]
fn tracks_record_inputs_of_their_own() {
    let mut s = Set { looping: false, ..Set::default() };
    let synth = s.add_track("Synth", Instrument::prism(None));
    let c = s.add_clip(synth, 0.0, 4.0).unwrap();
    s.clip_mut(c).unwrap().notes = vec![Note { key: 60, length: 4.0, ..Default::default() }];
    for from in [From::Main, From::One(2), From::Pair(2), From::Track(synth)] {
        let t = s.add_track_of("In", Kind::Audio, Instrument::kit());
        let t = s.track_mut(t).unwrap();
        (t.arm, t.from) = (true, from);
    }
    let (mut to, rx) = RingBuffer::new(4 * 8192);
    let (mut p, mut h) = player_with_input(48000.0, Some((rx, 4)));
    let (instruments, devices) = engines(&s, 48000.0);
    let plan = Arc::new(crate::plan::plan(&s));
    h.send(Command::Song { set: Arc::new(s.clone()), plan, instruments, devices, values: vec![] });
    for _ in 0..4096 {
        for x in [0.1, 0.2, 0.3, 0.4] {
            to.push(x).unwrap();
        }
    }
    h.send(Command::Record { from: 0.0, count_in: 0.0, clicks: true, tracks: Recorded::of(&s) });
    let mut out = vec![0f32; 2 * 4096];
    p.process(&mut out);
    let got: Vec<f32> = std::iter::from_fn(|| h.audio.pop().ok()).collect();
    assert_eq!(got.len(), 4096 * 8, "four stereo tracks");
    for f in got.chunks_exact(8) {
        assert_eq!(f[..6], [0.1, 0.2, 0.3, 0.3, 0.3, 0.4]);
    }
    let synth: Vec<f32> = got.chunks_exact(8).flat_map(|f| [f[6], f[7]]).collect();
    assert!(rms(&synth) > 0.005, "and what a track played");
    // It isn't heard twice for being recorded: what comes out has it once.
    let own = &p.bufs[0];
    assert!(own.iter().any(|x| *x != 0.0));
}

#[test]
fn rates_that_differ_are_brought_together() {
    for (from, to) in [(44100.0, 48000.0), (48000.0, 44100.0), (16000.0, 48000.0), (96000.0, 48000.0)] {
        let mut r = Resampler::new(from, to);
        let mut out = vec![];
        for i in 0..from as usize {
            let mut f = [0f32; INPUTS];
            f[0] = (i as f64 / from * 1000.0 * std::f64::consts::TAU).sin() as f32;
            r.push(&f, 2, |o| out.push(o[0]));
        }
        assert!((out.len() as f64 - to).abs() < 3.0, "a second in is a second out: {}", out.len());
        // The same tone, at the same level, and nothing else.
        let x = &out[2000..out.len() - 2000];
        let (mut a, mut b) = (0f64, 0f64);
        for (i, v) in x.iter().enumerate() {
            let t = i as f64 / to * 1000.0 * std::f64::consts::TAU;
            a += *v as f64 * t.sin();
            b += *v as f64 * t.cos();
        }
        let (a, b) = (2.0 * a / x.len() as f64, 2.0 * b / x.len() as f64);
        assert!(((a * a + b * b).sqrt() - 1.0).abs() < 0.01, "{from} to {to}");
        let left = x.iter().enumerate().map(|(i, v)| {
            let t = i as f64 / to * 1000.0 * std::f64::consts::TAU;
            (*v as f64 - a * t.sin() - b * t.cos()).powi(2)
        });
        let left = (left.sum::<f64>() / x.len() as f64).sqrt();
        assert!(left < 0.01, "{from} to {to}: {left}");
    }
}

#[test]
fn a_recording_repeats() {
    use crate::model::{AudioPart, Looped, Sound};
    let mut s = Set { looping: false, tempo: 120.0, ..Set::default() };
    let t = s.add_track("Tape", Instrument::kit());
    s.track_mut(t).unwrap().kind = Kind::Audio;
    s.sounds.push(Sound { id: 1, name: "Click".into(), path: String::new() });
    let id = s.add_clip(t, 0.0, 4.0).unwrap();
    let c = s.clip_mut(id).unwrap();
    c.audio = Some(AudioPart {
        sound: 1,
        offset: 0.0,
        gain: 0.0,
        fade_in: 0.0,
        fade_out: 0.0,
        reverse: false,
        warp: None,
        transpose: 0.0,
        ..Default::default()
    });
    c.looped = Some(Looped { start: 0.0, end: 1.0, from: 0.0 });
    // A second of silence with a click a quarter of a second in (half a beat).
    let mut x = vec![0f32; 2 * 48000];
    for f in &mut x[2 * 12000..2 * 12100] {
        *f = 0.5;
    }
    let mut pool = Pool { rate: 48000.0, ..Default::default() };
    pool.sounds.insert(1, Arc::new(crate::pool::Audio::new(x)));
    let out = bounce(&s, &pool, 48000.0, 0.0);
    for beat in 0..4 {
        let at = beat * 24000 + 12050;
        assert!(out[2 * at].abs() > 0.1, "a click in beat {beat}");
        assert!(out[2 * (at - 6000)].abs() < 1e-3);
    }
}

#[test]
fn clips_move_the_wheel_and_notes_bend() {
    use crate::model::{Moved, Note, Point, Touch};
    let crossings = |f: &dyn Fn(&mut Clip)| {
        let mut s = Set { looping: false, tempo: 120.0, ..Set::default() };
        let t = s.add_track("Lead", Instrument::sampler("Keys"));
        let c = s.add_clip(t, 0.0, 4.0).unwrap();
        let c = s.clip_mut(c).unwrap();
        c.notes = vec![Note { key: 57, length: 4.0, ..Default::default() }];
        f(c);
        let out = bounce(&s, &none(), 48000.0, 0.0);
        out.chunks(2)
            .skip(9600)
            .take(24000)
            .collect::<Vec<_>>()
            .windows(2)
            .filter(|w| w[0][0] < 0.0 && w[1][0] >= 0.0)
            .count()
    };
    let plain = crossings(&|_| {});
    let up = crossings(&|c| {
        c.moved = vec![Moved { ctl: Ctl::Bend, points: vec![Point { beat: 0.0, value: 1.0, bend: 0.0 }] }]
    });
    let r = up as f32 / plain as f32;
    assert!((r - 1.122).abs() < 0.03, "two semitones up: {r}");
    // It's let go of after the clip.
    let mut s = Set { looping: false, ..Set::default() };
    let t = s.add_track("Lead", Instrument::prism(None));
    let id = s.add_clip(t, 0.0, 1.0).unwrap();
    let c = s.clip_mut(id).unwrap();
    c.moved = vec![Moved { ctl: Ctl::WHEEL, points: vec![Point { beat: 0.0, value: 0.6, bend: 0.0 }] }];
    let touch = Touch { bend: vec![Point { beat: 0.0, value: 3.0, bend: 0.0 }], ..Default::default() };
    c.notes = vec![Note { touch: Some(Arc::new(touch)), length: 1.0, ..Default::default() }];
    let (mut p, mut h) = start(&s);
    h.send(Command::Play);
    let mut out = vec![0f32; 2 * 512];
    p.process(&mut out);
    assert_eq!(p.strips[0].moved, [(Ctl::WHEEL, 0.6)]);
    assert_eq!(p.strips[0].touches, [(60, Expression::Bend, 3.0)]);
    for _ in 0..60 {
        p.process(&mut out);
    }
    assert!(p.strips[0].moved.is_empty() && p.strips[0].touches.is_empty());
}

#[test]
fn wired_and_bluetooth_play_together() {
    let mut s = Set { looping: false, ..Set::default() };
    let t = s.add_track("Lead", Instrument::prism(None));
    s.track_mut(t).unwrap().arm = true;
    let (mut p, mut h) = start(&s);
    let (mut wired, a) = rtrb::RingBuffer::<[u8; 4]>::new(64);
    let (mut air, b) = rtrb::RingBuffer::<[u8; 4]>::new(64);
    h.send(Command::Midi(Some(a)));
    h.send(Command::Bluetooth(Some(b)));
    let loud = |p: &mut Player| {
        let mut out = vec![0f32; 2 * 9600];
        p.process(&mut out);
        out.iter().fold(0f32, |m, x| m.max(x.abs()))
    };
    assert!(loud(&mut p) < 1e-6);
    air.push([0x90, 60, 100, 0]).unwrap();
    assert!(loud(&mut p) > 1e-3, "heard over Bluetooth, with a wired one there too");
    wired.push([0x90, 64, 100, 0]).unwrap();
    // The wired one going away leaves the other be.
    h.send(Command::Midi(None));
    assert!(loud(&mut p) > 1e-3);
}

#[test]
fn mpe_bends_one_note() {
    let crossings = |bend: bool| {
        let mut s = Set { looping: false, ..Set::default() };
        let t = s.add_track("Lead", Instrument::prism(None));
        s.track_mut(t).unwrap().arm = true;
        let (mut p, mut h) = start(&s);
        let (mut tx, rx) = rtrb::RingBuffer::<[u8; 4]>::new(64);
        h.send(Command::Mpe(true));
        h.send(Command::Midi(Some(rx)));
        // Channel 2: a note, and (maybe) bent up an octave (48 semitones is the full range).
        tx.push([0x91, 57, 100, 0]).unwrap();
        if bend {
            let v = 8192 + 8192 / 4; // +12 semitones
            tx.push([0xe1, (v & 0x7f) as u8, (v >> 7) as u8, 0]).unwrap();
        }
        let mut out = vec![0f32; 2 * 24000];
        p.process(&mut out);
        out.chunks(2).skip(4800).collect::<Vec<_>>().windows(2).filter(|w| w[0][0] < 0.0 && w[1][0] >= 0.0).count()
    };
    let (plain, bent) = (crossings(false), crossings(true));
    assert!(plain > 10 && (bent as f32 / plain as f32) > 1.7, "{plain} then {bent}");
}

#[test]
fn loop_recording_counts_the_times_round() {
    let mut s = Set { tempo: 120.0, looping: true, loop_start: 0.0, loop_end: 4.0, ..Set::default() };
    let t = s.add_track("Keys", Instrument::sampler("Keys"));
    s.track_mut(t).unwrap().arm = true;
    let (mut p, mut h) = start(&s);
    h.send(Command::Record { from: 0.0, count_in: 0.0, clicks: true, tracks: Recorded::of(&s) });
    let mut out = vec![0f32; 2 * 512];
    p.process(&mut out);
    h.send(Command::Live { key: 60, velocity: 0.9, on: true });
    p.process(&mut out);
    // Round the loop (4 beats at 120 is 2 s).
    let mut big = vec![0f32; 2 * 48000 * 2];
    p.process(&mut big);
    h.send(Command::Live { key: 62, velocity: 0.9, on: true });
    p.process(&mut out);
    let a = h.notes.pop().unwrap();
    let b = h.notes.pop().unwrap();
    assert_eq!((a.key, a.pass, b.key, b.pass), (60, 0, 62, 1));
}

/// Begun in the middle of a loop, the next time round is recorded from the loop's start: what's
/// played there, and what's sung, with nothing missing in between.
#[test]
fn begun_part_way_round_the_rest_is_recorded_too() {
    let mut s = Set { tempo: 120.0, looping: true, loop_start: 0.0, loop_end: 4.0, ..Set::default() };
    let t = s.add_track("Keys", Instrument::sampler("Keys"));
    s.track_mut(t).unwrap().arm = true;
    let v = s.add_track_of("Voice", Kind::Audio, Instrument::kit());
    s.track_mut(v).unwrap().arm = true;
    let (mut p, mut h) = start(&s);
    h.send(Command::Record { from: 3.0, count_in: 0.0, clicks: true, tracks: Recorded::of(&s) });
    // A beat, to the end of the loop, and one more.
    let mut frames = 0;
    let mut out = vec![0f32; 2 * 480];
    for _ in 0..100 {
        p.process(&mut out);
        while h.audio.pop().is_ok() {
            frames += 1;
        }
    }
    h.send(Command::Live { key: 62, velocity: 0.9, on: true });
    p.process(&mut out);
    let n = h.notes.pop().expect("played before where it began, the second time round");
    assert_eq!((n.key, n.pass), (62, 1));
    assert!((n.beat - 1.0).abs() < 0.05, "{}", n.beat);
    assert_eq!(frames / 2, 48000, "all of it, one after another");
}

/// A note put in a clip while it's being recorded over is heard the next time round, on its
/// beat, and not again in the round it was played in.
#[test]
fn a_layer_is_heard_the_next_time_round() {
    let mut s = Set { tempo: 120.0, looping: true, loop_start: 0.0, loop_end: 4.0, ..Set::default() };
    let t = s.add_track("Drums", Instrument::kit());
    s.track_mut(t).unwrap().arm = true;
    let c = s.add_clip(t, 0.0, 4.0).unwrap();
    let (mut p, mut h) = start(&s);
    h.send(Command::Record { from: 0.0, count_in: 0.0, clicks: true, tracks: Recorded::of(&s) });
    // To beat 2 (a second), and then there's a note on beat 1.
    let mut out = vec![0f32; 2 * 480];
    for _ in 0..100 {
        p.process(&mut out);
    }
    crate::edit::overdub(&mut s, t, &[(1.0, Note { key: 36, length: 0.25, ..Default::default() })]);
    assert_eq!(s.clip(c).unwrap().1.notes.len(), 1);
    let plan = Arc::new(crate::plan::plan(&s));
    h.send(Command::Song { set: Arc::new(s.clone()), plan, instruments: vec![], devices: vec![], values: vec![] });
    let mut heard = None;
    for i in 0..200 {
        p.process(&mut out);
        if heard.is_none() && out.iter().any(|x| x.abs() > 1e-3) {
            heard = Some(2.0 + i as f64 * 0.02);
        }
    }
    let at = heard.expect("heard");
    assert!((at - 5.0).abs() < 0.05, "{at}: a beat into the next time round");
}

/// Sung again, the last try isn't heard under it, and is after; but what was brought in to sing
/// to is.
#[test]
fn the_last_try_is_quiet_while_its_sung_again() {
    for (name, path, quiet) in [("Voice take", "x/Song-Voice-1766700001.wav", true), ("band", "x/band.wav", false)] {
        let mut pool = none();
        let tone: Vec<f32> = (0..48000 * 8).map(|i| 0.5 * (i as f32 * 0.03).sin()).collect();
        pool.sounds.insert(7, Arc::new(crate::pool::Audio::new(tone)));
        let mut s = Set { tempo: 120.0, looping: false, ..Set::default() };
        let t = s.add_track_of("Voice", Kind::Audio, Instrument::kit());
        s.sounds.push(crate::model::Sound { id: 7, name: name.into(), path: path.into() });
        crate::edit::lay_recording(&mut s, t, 7, 0.0, 4.0, 0.0);
        let (mut p, mut h) = start(&s);
        h.send(Command::Pool(Arc::new(pool)));
        let loud = |p: &mut Player| {
            let mut out = vec![0f32; 2 * 480];
            (0..20).fold(0f32, |m, _| {
                p.process(&mut out);
                out.iter().fold(m, |m, x| m.max(x.abs()))
            })
        };
        h.send(Command::Play);
        assert!(loud(&mut p) > 0.1, "{name}: heard as it is");
        // It's only what's being recorded that's quiet.
        s.track_mut(t).unwrap().arm = true;
        let plan = Arc::new(crate::plan::plan(&s));
        h.send(Command::Song { set: Arc::new(s.clone()), plan, instruments: vec![], devices: vec![], values: vec![] });
        assert!(loud(&mut p) > 0.1, "{name}: its light on is only that");
        h.send(Command::Record { from: 0.0, count_in: 0.0, clicks: true, tracks: Recorded::of(&s) });
        loud(&mut p);
        assert_eq!(loud(&mut p) < 1e-3, quiet, "{name}");
        h.send(Command::Stop);
        h.send(Command::Seek(0.0));
        h.send(Command::Play);
        assert!(loud(&mut p) > 0.1, "{name}: and again after");
    }
}

/// A bar of the song to come in on, before it records: with no click, if it's not to have one.
#[test]
fn a_run_up_can_be_without_a_click() {
    for clicks in [true, false] {
        let mut s = Set { tempo: 120.0, looping: false, ..Set::default() };
        let t = s.add_track_of("Voice", Kind::Audio, Instrument::kit());
        s.track_mut(t).unwrap().arm = true;
        let (mut p, mut h) = start(&s);
        h.send(Command::Record { from: 8.0, count_in: 4.0, clicks, tracks: Recorded::of(&s) });
        let mut out = vec![0f32; 2 * 480];
        let mut loudest = 0f32;
        // Two seconds of it, and then another.
        for _ in 0..200 {
            p.process(&mut out);
            loudest = out.iter().fold(loudest, |m, x| m.max(x.abs()));
        }
        assert_eq!(loudest > 0.05, clicks);
        for _ in 0..100 {
            p.process(&mut out);
        }
        let frames = std::iter::from_fn(|| h.audio.pop().ok()).count() / 2;
        assert!((frames as i64 - 48000).abs() < 600, "from where it's to be, and no sooner: {frames}");
    }
}

#[test]
fn loudness_reads_the_master() {
    let (mut p, mut h) = start(&Set::demo());
    h.send(Command::Play);
    let mut out = vec![0f32; 2 * 48000 * 4];
    p.process(&mut out);
    let (m, st, i) = h.shared.lufs();
    assert!(m > -40.0 && m < 0.0 && st > -40.0 && i > -40.0, "{m} {st} {i}");
    let (l, r) = h.shared.take_meter(0);
    assert!(l > 0.0 && r > 0.0);
    assert_eq!(h.shared.take_meter(0), (0.0, 0.0), "taken");
}

#[test]
fn stems_add_up() {
    let s = Set::demo();
    let mix = bounce(&s, &none(), 48000.0, 0.5);
    let stems = stems(&s, &none(), 48000.0, 0.5);
    assert_eq!(stems.len(), 4);
    let mut sum = vec![0f32; mix.len()];
    for (_, a) in &stems {
        for (x, y) in sum.iter_mut().zip(a) {
            *x += y;
        }
    }
    let diff: Vec<f32> = sum.iter().zip(&mix).map(|(a, b)| a - b).collect();
    assert!(rms(&diff) < rms(&mix) * 0.01, "stems sum to the mix");
}

#[test]
fn the_studios_tune_plays_till_the_song_does() {
    use crate::studio::{Looped, Tune};
    let mut s = Set::default();
    let t = s.add_track("Bass", Instrument::prism(Some("Reese")));
    let (mut p, mut h) = start(&s);
    let heard = |p: &mut Player, beats: f64| {
        let mut out = vec![0f32; (beats * 24000.0) as usize * 2];
        out.chunks_mut(1024).for_each(|b| p.process(b));
        rms(&out)
    };
    assert!(heard(&mut p, 1.0) < 1e-5);
    for tune in [Tune::Notes, Tune::Chords, Tune::Long] {
        h.send(Command::Tune(Some(Looped { track: t, tune, low: true, player: Default::default() })));
        // Several times round, never piling notes up.
        for _ in 0..3 {
            let x = heard(&mut p, 4.0);
            assert!(x > 0.005, "{tune:?}: {x}");
            assert!(p.tune_held.len() <= 4);
        }
    }
    h.send(Command::Tune(None));
    heard(&mut p, 2.0);
    assert!(heard(&mut p, 1.0) < 1e-4, "it ends");
    // The song playing is instead of it.
    h.send(Command::Tune(Some(Looped { track: t, tune: Tune::Long, low: true, player: Default::default() })));
    heard(&mut p, 1.0);
    h.send(Command::Play);
    heard(&mut p, 2.0);
    assert!(heard(&mut p, 1.0) < 1e-4);
}

#[test]
fn the_tape_records_a_track_and_a_take_the_microphone() {
    use crate::studio::{Looped, Tune};
    use crate::tape::{Layer, Tape};
    let mut s = Set::default();
    let t = s.add_track("Bass", Instrument::prism(Some("Reese")));
    let (mut tx, rx) = RingBuffer::new(48000 * 4);
    let (mut p, mut h) = player_with_input(48000.0, Some((rx, 2)));
    let (instruments, devices) = engines(&s, 48000.0);
    let plan = Arc::new(crate::plan::plan(&s));
    h.send(Command::Song { set: Arc::new(s.clone()), plan, instruments, devices, values: vec![] });
    let run = |p: &mut Player, frames: usize| {
        let mut out = vec![0f32; frames * 2];
        out.chunks_mut(1024).for_each(|b| p.process(b));
        rms(&out)
    };
    // The tune onto the tape, a bar of it.
    let mut tape = Tape::new(48000 * 2);
    tape.track = t;
    tape.layers[0] = Some(Layer::new(tape.frames));
    tape.onto = Some(0);
    h.send(Command::Tape(Some(Box::new(tape.clone()))));
    run(&mut p, 4800);
    assert_eq!(tape.layers[0].as_ref().unwrap().filled(), 0, "it waits");
    h.send(Command::Tune(Some(Looped { track: t, tune: Tune::Notes, low: true, player: Default::default() })));
    run(&mut p, 48000 * 2 + 1024);
    assert_eq!(tape.layers[0].as_ref().unwrap().filled(), tape.frames);
    // And it plays on without the tune.
    h.send(Command::Tune(None));
    tape.onto = None;
    h.send(Command::Tape(Some(Box::new(tape.clone()))));
    run(&mut p, 48000 * 3);
    assert!(run(&mut p, 48000 * 2) > 0.005);
    h.send(Command::Tape(None));
    run(&mut p, 4800);
    assert!(run(&mut p, 48000) < 1e-4, "put away");
    // The microphone
    let l = Layer::new(48000);
    h.send(Command::Take(Some(l.clone())));
    for i in 0..24000 {
        let x = (i as f32 * 0.03).sin() * 0.3;
        let _ = (tx.push(x), tx.push(x));
    }
    run(&mut p, 24000);
    h.send(Command::Take(None));
    run(&mut p, 24000);
    assert!((20000..=24576).contains(&l.filled()), "{}", l.filled());
    assert!(rms(&l.sound()) > 0.1);
}

#[cfg(not(target_os = "macos"))]
#[test]
fn audio_units_play_in_a_set() {
    // The stand-in AudioToolbox's units, as an instrument and as a device.
    crate::au_host::sys::install();
    let inst = Instrument::Plugin {
        path: crate::au_host::PATH.into(),
        id: "aumu:Psin:Prsm".into(),
        name: "Test sine".into(),
        state: None,
        values: vec![],
    };
    let mut s = one_note_set(inst, 0.0);
    let loud = rms(&bounce(&s, &none(), 48000.0, 0.2));
    assert!(loud > 0.01, "the unit plays: {loud}");
    let t = s.tracks[0].id;
    let kind = crate::devices::plugin_kind_of(crate::au_host::PATH, "aufx:Gain:Prsm");
    let d = s.add_device(t, &kind).unwrap();
    s.track_mut(t).unwrap().devices[0].params[0] = 0.25;
    let quiet = rms(&bounce(&s, &none(), 48000.0, 0.2));
    assert!((quiet / loud - 0.25).abs() < 0.02, "{quiet} vs {loud}");
    let _ = d;
}

#[test]
fn plugin_instruments_play() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../plugin/build/prismo.clap");
    if !path.exists() {
        eprintln!("skipped: build plugin/ first");
        return;
    }
    let list = crate::clap_host::list(&path).unwrap();
    let synth = list.iter().find(|i| i.id.ends_with("prism") || i.name == "Prismo").unwrap_or(&list[0]);
    let inst = Instrument::Plugin {
        path: path.to_string_lossy().into_owned(),
        id: synth.id.clone(),
        name: synth.name.clone(),
        state: None,
        values: vec![],
    };
    let mut s = one_note_set(inst, 0.0);
    s.tracks[0].clips[0].notes[0].key = 38;
    let out = bounce(&s, &none(), 48000.0, 0.5);
    let r = rms(&out);
    assert!(r > 1e-3 && r < 1.0, "the plugin plays: {r}");
    assert!(!crate::params::instrument(&s.tracks[0].instrument).is_empty());
    // As a device in a chain (an instrument plugin ignores its input but runs).
    let t = s.tracks[0].id;
    s.tracks[0].instrument = Instrument::kit();
    let kind = crate::devices::plugin_kind_of(&path.to_string_lossy(), &synth.id);
    assert!(s.add_device(t, &kind).is_some());
    let out = bounce(&s, &none(), 48000.0, 0.2);
    assert!(out.iter().all(|x| x.is_finite()));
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

#[test]
fn writes_a_wav() {
    let w = wav(&[0.0, 0.5, -0.5, 1.0], 48000);
    assert_eq!(&w[..4], b"RIFF");
    assert_eq!(w.len(), 44 + 16);
    assert_eq!(f32::from_le_bytes(w[48..52].try_into().unwrap()), 0.5);
}

/// Prismo Instruments beside the DAW's own sounds. What's struck is short, so it's its peak that
/// says when it's too loud; and a tracker's drums and a pond at night are as quiet as they like.
#[test]
fn the_instruments_are_as_loud_as_the_rest() {
    let mut bad = vec![];
    for m in crate::models::all().iter().filter(|m| m.id != "vocoder") {
        for sound in std::iter::once(None).chain(crate::models::sounds_of(m.id).map(Some)) {
            let i = Instrument::model(m.id, sound);
            let label = i.label();
            let mut s = plays(i);
            if s.tracks[0].instrument.is_drums() {
                let notes = s.tracks[0].clips[0].notes.iter_mut();
                notes.enumerate().for_each(|(k, n)| n.key = 36 + (k % 8) as u8);
            }
            let out = bounce(&s, &none(), 48000.0, 0.0);
            let loud = crate::export::loudness(&out, 48000);
            let peak = out.iter().fold(0f32, |p, x| p.max(x.abs()));
            let least = match m.group {
                "Struck" | "Animals" => -36.0,
                _ if ["snare", "hat", "kick"].iter().any(|d| label.ends_with(d)) => -36.0,
                _ => -23.0,
            };
            // (A storm's weather is louder than anything, and doesn't mind the level.)
            let most = if label.ends_with("Night storm") { -13.0 } else { -14.0 };
            if !(least..=most).contains(&loud) || peak > 1.25 {
                bad.push(format!("{label}: {loud:.1}, peaks at {peak:.2}"));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// A vocoder makes what it's given into its notes, heard or not, and is silent with nothing to say.
#[test]
fn a_vocoder_speaks_with_another_track() {
    let mut s = plays(Instrument::model("vocoder", None));
    let alone = bounce(&s, &none(), 48000.0, 0.0);
    assert!(alone.iter().all(|x| x.abs() < 1e-6));
    // Its voice comes after it in the song: it's still this moment's it hears, not the last one's.
    let voice = s.add_track("Voice", Instrument::prism(Some("Wide saws")));
    let c = s.add_clip(voice, 1.0, 1.0).unwrap();
    s.clip_mut(c).unwrap().notes.push(Note { key: 48, start: 0.0, length: 1.0, velocity: 0.8, ..Default::default() });
    s.track_mut(voice).unwrap().mute = true;
    *s.tracks[0].instrument.voice_mut().unwrap() = Some(voice);
    let out = bounce(&s, &none(), 48000.0, 0.0);
    let level = |beat: f64| {
        let i = (beat * 24000.0) as usize * 2;
        (out[i..i + 9600].iter().map(|x| x * x).sum::<f32>() / 9600.0).sqrt()
    };
    assert!(level(0.5) < 1e-5, "before it speaks: {}", level(0.5));
    assert!((0.01..0.5).contains(&level(1.4)), "as it speaks: {}", level(1.4));
    // Opened again, it still knows whose voice it is; and it forgets a track that's gone.
    let again = Set::from_json(&s.to_json()).unwrap();
    assert_eq!(again.tracks[0].instrument, s.tracks[0].instrument);
}

/// A key that's turned by a drawn line, bent and pressed doesn't upset any of them.
#[test]
fn the_instruments_take_what_a_player_does() {
    for m in crate::models::all() {
        let mut r = crate::instrument::Running::new(&Instrument::model(m.id, None), 48000.0).unwrap();
        let mut out = vec![0f32; 512];
        r.set_tempo(93.0);
        for round in 0..40 {
            if round % 8 == 0 {
                r.note_on(48 + round, 0.8);
            }
            r.pitch_bend(round as f32 * 0.1);
            r.control(Ctl::Pressure, 0.5);
            r.control(Ctl::WHEEL, 0.5);
            for what in Expression::ALL {
                r.expression(48, what, 0.5);
            }
            for (i, p) in m.specs.iter().enumerate().skip(round as usize % 5).step_by(5) {
                if p.id != "level" {
                    r.set_param(i, if round % 2 == 0 { p.min } else { p.max }, false);
                }
            }
            r.render_add(&mut out, 256);
        }
        assert!(out.iter().all(|x| x.is_finite()), "{}", m.id);
        r.all_notes_off();
    }
}

/// Convolution with a room rings as it does: a click comes back as the room's own recording, for as long,
/// and about as loud as the plain reverb it is without one.
#[test]
fn convolution_rings_like_its_room() {
    let file = std::env::temp_dir().join(format!("prismo-convolve-{}.wav", std::process::id()));
    // Two echoes, a third of a second and one and a quarter after the clap, each on its own side.
    let mut x = vec![0f32; 48000 * 2 * 2];
    x[4800 * 2] = 0.9;
    x[4800 * 2 + 1] = 0.9;
    x[(4800 + 16000) * 2] = 0.6;
    x[(4800 + 60000) * 2 + 1] = 0.6;
    crate::pool::write_wav(&file, &x, 48000).unwrap();
    let at = crate::effects::At::still(120.0, 48000.0);
    let ring = |room: Option<String>| {
        let mut s = Set::default();
        let t = s.add_track_of("x", Kind::Audio, Instrument::kit());
        let id = s.add_device(t, "convolve").unwrap();
        let mut d = s.device(id).unwrap().1.clone();
        d.room = room;
        d.params[0] = 1.0;
        d.params[1] = 1.0;
        (d.params[3], d.params[4]) = (0.0, 1.0);
        let (mut r, _) = crate::devices::Running::for_device(&d, 48000.0).unwrap();
        let mut io = vec![0f32; 48000 * 2 * 2];
        (io[0], io[1]) = (1.0, 1.0);
        io.chunks_mut(1024).for_each(|b| r.process(b, &d.params, None, at));
        io
    };
    let io = ring(Some(file.to_string_lossy().into_owned()));
    let loudest = |from: usize, side: usize| {
        let far = |i: &usize| io[i * 2 + side].abs();
        (from..from + 8000).max_by(|a, b| far(a).total_cmp(&far(b))).unwrap()
    };
    // The clap's a thousandth of a second in, and the effect takes 256 frames.
    let first = loudest(0, 0);
    assert!((256..=320).contains(&first), "{first}");
    assert_eq!((loudest(12000, 0), loudest(56000, 1)), (first + 16000, first + 60000));
    assert!(io[(first + 16000) * 2 + 1].abs() < 0.01 * io[(first + 16000) * 2].abs(), "it's on one side");
    // Without one, or with one that's gone, it's what it always was.
    let _ = std::fs::remove_file(&file);
    assert_eq!(ring(None), ring(Some(file.to_string_lossy().into_owned())));
}
