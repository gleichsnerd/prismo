// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! What a track plays: every instrument, how loud it is, and what's done to its notes.

use super::*;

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
