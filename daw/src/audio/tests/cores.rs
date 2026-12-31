// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The same to the bit on one core or many.

use super::*;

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
