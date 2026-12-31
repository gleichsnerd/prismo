// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Faders, groups, sends, effects and what moves them, down to the file that's written.

use super::*;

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
fn writes_a_wav() {
    let w = wav(&[0.0, 0.5, -0.5, 1.0], 48000);
    assert_eq!(&w[..4], b"RIFF");
    assert_eq!(w.len(), 44 + 16);
    assert_eq!(f32::from_le_bytes(w[48..52].try_into().unwrap()), 0.5);
}
