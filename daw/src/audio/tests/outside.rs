// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! What's outside of Prismo: keyboards, gear, other computers and plugins.

use super::*;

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
