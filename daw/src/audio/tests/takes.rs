// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Recording: the count-in, the loop, layers, and which input goes where.

use super::*;

#[test]
fn records_midi_after_a_count_in() {
    let mut s = Set { tempo: 120.0, looping: false, ..Set::default() };
    let t = s.add_track("Keys", Instrument::sampler("Keys"));
    s.track_mut(t).unwrap().arm = true;
    let (mut p, mut h) = start(&s);
    h.send(Command::Record { from: 4.0, count_in: 4.0, tracks: Recorded::of(&s) });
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
    h.send(Command::Record { from: 4.0, count_in: 4.0, tracks: Recorded::of(&s) });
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
    h.send(Command::Record { from: 0.0, count_in: 0.0, tracks: Recorded::of(&s) });
    assert_eq!(hear(&mut p), 0.0);
    h.send(Command::Click(true));
    assert!(hear(&mut p) > 0.001);
    h.send(Command::Stop);
    h.send(Command::Play);
    hear(&mut p);
    assert_eq!(hear(&mut p), 0.0, "not after it");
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
    h.send(Command::Record { from: 0.0, count_in: 0.0, tracks: Recorded::of(&s) });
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
fn loop_recording_counts_the_times_round() {
    let mut s = Set { tempo: 120.0, looping: true, loop_start: 0.0, loop_end: 4.0, ..Set::default() };
    let t = s.add_track("Keys", Instrument::sampler("Keys"));
    s.track_mut(t).unwrap().arm = true;
    let (mut p, mut h) = start(&s);
    h.send(Command::Record { from: 0.0, count_in: 0.0, tracks: Recorded::of(&s) });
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
    h.send(Command::Record { from: 3.0, count_in: 0.0, tracks: Recorded::of(&s) });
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
    h.send(Command::Record { from: 0.0, count_in: 0.0, tracks: Recorded::of(&s) });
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
        h.send(Command::Record { from: 0.0, count_in: 0.0, tracks: Recorded::of(&s) });
        loud(&mut p);
        assert_eq!(loud(&mut p) < 1e-3, quiet, "{name}");
        h.send(Command::Stop);
        h.send(Command::Seek(0.0));
        h.send(Command::Play);
        assert!(loud(&mut p) > 0.1, "{name}: and again after");
    }
}

/// Before it records there are four clicks and nothing of the song; then the song's there with the take,
/// from the very start of the song too.
#[test]
fn four_clicks_and_then_the_song() {
    use crate::model::Sound;
    for (from, recorded) in [(0.0, false), (8.0, false), (0.0, true), (8.0, true)] {
        let mut s = Set { tempo: 120.0, looping: false, ..Set::default() };
        let mut pool = Pool::default();
        if recorded {
            let back = s.add_track_of("Backing", Kind::Audio, Instrument::kit());
            let id = s.new_id();
            s.sounds.push(Sound { id, name: "backing".into(), path: "backing.wav".into() });
            let c = s.add_clip(back, 0.0, 16.0).unwrap();
            s.clip_mut(c).unwrap().audio = Some(AudioPart { sound: id, ..Default::default() });
            let tone = (0..96000 * 8).map(|i| ((i / 2) as f32 * 0.03).sin() * 0.3).collect();
            pool.sounds.insert(id, Arc::new(crate::pool::Audio::new(tone)));
        } else {
            let keys = s.add_track("Keys", Instrument::sampler("Keys"));
            let c = s.add_clip(keys, 0.0, 16.0).unwrap();
            s.clip_mut(c).unwrap().notes = (0..16)
                .map(|b| Note { key: 60, start: b as f64, length: 0.9, velocity: 1.0, ..Default::default() })
                .collect();
        }
        let t = s.add_track_of("Voice", Kind::Audio, Instrument::kit());
        s.track_mut(t).unwrap().arm = true;
        let (mut p, mut h) = start(&s);
        h.send(Command::Pool(Arc::new(pool)));
        h.send(Command::Record { from, count_in: 4.0, tracks: Recorded::of(&s) });
        // Two seconds of it, by the twentieth of a second.
        let mut out = vec![0f32; 2 * 96000];
        out.chunks_mut(960).for_each(|b| p.process(b));
        let heard: Vec<usize> = out.chunks(4800).enumerate().filter(|(_, x)| rms(x) > 1e-4).map(|x| x.0).collect();
        assert_eq!(heard, [0, 10, 20, 30], "from {from}: a click a beat, and silence between");
        assert!(h.audio.pop().is_err());
        out.chunks_mut(960).take(100).for_each(|b| p.process(b));
        assert!(rms(&out[..96000]) > 0.02, "from {from}: the song's there");
        let frames = std::iter::from_fn(|| h.audio.pop().ok()).count() / 2;
        assert!((frames as i64 - 48000).abs() < 600, "from where it's to be, and no sooner: {frames}");
    }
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
