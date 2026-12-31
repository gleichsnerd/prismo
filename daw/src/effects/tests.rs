// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors

use super::*;
use std::f32::consts::TAU;
const RATE: f32 = 48000.0;

fn sine(hz: f32, amp: f32, secs: f32) -> Vec<f32> {
    (0..(secs * RATE) as usize)
        .flat_map(|i| {
            let v = amp * (TAU * hz * i as f32 / RATE).sin();
            [v, v]
        })
        .collect()
}
fn saw(hz: f32, amp: f32, secs: f32) -> Vec<f32> {
    (0..(secs * RATE) as usize)
        .flat_map(|i| {
            let v = (1..(6000.0 / hz) as usize)
                .map(|k| (TAU * hz * k as f32 * i as f32 / RATE).sin() / k as f32)
                .sum::<f32>()
                * amp
                * 0.5;
            [v, v]
        })
        .collect()
}
fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}
fn run(kind: &str, set: &[(&str, f32)], io: &mut [f32], from: Option<f64>) {
    let d = specs().into_iter().find(|d| d.kind == kind).unwrap();
    let mut p = d.defaults();
    for (id, v) in set {
        p[d.params.iter().position(|p| p.id == *id).unwrap()] = *v;
    }
    let mut e = Effect::new(kind, RATE).unwrap();
    run_on(&mut e, &p, io, from);
}
fn run_on(e: &mut Effect, p: &[f32], io: &mut [f32], from: Option<f64>) {
    let mut done = 0;
    for b in io.chunks_mut(512) {
        let mut at = At::still(120.0, RATE);
        at.beat = from.map(|f| f + done as f64 * at.step);
        done += b.len() / 2;
        e.process(b, p, None, at);
    }
}
fn pitch(x: &[f32]) -> f32 {
    let mono: Vec<f32> = x.chunks_exact(2).map(|f| f[0]).collect();
    crate::ui::yin(&mono[..4096.min(mono.len())], RATE).unwrap_or(0.0)
}

#[test]
fn pans_with_the_song() {
    // A turn every 4 beats: left goes first quiet a beat in, then right.
    let mut io = sine(440.0, 0.5, 2.0);
    run("autopan", &[("amount", 1.0)], &mut io, Some(0.0));
    let side = |beat: f32, c: usize| {
        let i = (beat * RATE / 2.0) as usize;
        rms(&io[i * 2..(i + 2000) * 2].chunks(2).map(|f| f[c]).collect::<Vec<_>>())
    };
    assert!(side(0.95, 0) < 0.02 && side(0.95, 1) > 0.3, "{} {}", side(0.95, 0), side(0.95, 1));
    assert!(side(2.95, 1) < 0.02 && side(2.95, 0) > 0.3);
    let mut io = sine(440.0, 0.5, 2.0);
    run("autopan", &[("amount", 1.0), ("does", 1.0)], &mut io, Some(0.0));
    let i = (2.95 * RATE / 2.0) as usize;
    assert!(rms(&io[i * 2..(i + 2000) * 2]) < 0.02, "both sides go quiet together");
}

#[test]
fn repeats_a_piece_of_the_beat() {
    // Different sound all the time: the last beat of four is its first sixteenth over again.
    let mut io: Vec<f32> = (0..RATE as usize * 2).flat_map(|i| [i as f32 * 1e-6; 2]).collect();
    let was = io.clone();
    run("repeat", &[], &mut io, Some(0.0));
    let beat = RATE as usize / 2;
    assert_eq!(io[..beat * 3 * 2 - 200], was[..beat * 3 * 2 - 200]);
    let piece = beat / 4;
    for k in 1..4 {
        let at = beat * 3 + piece * k + piece / 2;
        let first = was[(beat * 3 + piece / 2) * 2];
        assert!((io[at * 2] - first).abs() < 3e-5, "{k}: {} {}", io[at * 2], first);
    }
    // By chance some don't, and the same ones each time.
    let some: Vec<bool> = (0..64).map(|n| chance(n) < 0.5).collect();
    assert!((20..44).contains(&some.iter().filter(|x| **x).count()));
}

#[test]
fn tape_echoes_in_time_and_dies_away() {
    let mut io = vec![0.0; RATE as usize * 4 * 2];
    for (i, x) in sine(500.0, 0.5, 0.05).iter().enumerate() {
        io[i] = *x;
    }
    run("tape", &[("time", 6.0), ("wobble", 0.0)], &mut io, None);
    let at = |beat: f32| {
        let i = (beat * RATE / 2.0) as usize;
        rms(&io[i * 2..(i + 2400) * 2])
    };
    let (one, two, three) = (at(1.0), at(2.0), at(3.0));
    assert!(one > 0.05 && two < one * 0.7 && three < two && three > 1e-4, "{one} {two} {three}");
    assert!(at(1.5) < one * 0.05, "nothing between them: {}", at(1.5));
    // As much as it'll go never runs away.
    let mut io = sine(200.0, 0.9, 8.0);
    run("tape", &[("repeats", 1.1), ("time", 0.0), ("mix", 1.0)], &mut io, None);
    assert!(io.iter().all(|x| x.abs() < 3.0));
}

#[test]
fn loops_what_it_heard() {
    let d = specs().into_iter().find(|d| d.kind == "looper").unwrap();
    let mut p = d.defaults();
    p[0] = 0.0; // 4 beats
    let mut e = Effect::new("looper", RATE).unwrap();
    let Effect::Looper(l) = &e else { unreachable!() };
    l.is(77);
    let face = looper(77).unwrap();
    let two = RATE as usize * 2; // four beats
    face.ask(Ask::Record);
    // It waits for the beat.
    let mut io = sine(300.0, 0.5, 0.2);
    run_on(&mut e, &p, &mut io, Some(0.5 + 1e-3));
    assert_eq!(face.doing(), Doing::Waiting);
    let mut io = sine(300.0, 0.5, 2.1);
    run_on(&mut e, &p, &mut io, Some(1.0));
    assert_eq!(face.doing(), Doing::Playing);
    let mut io = vec![0.0; two * 2];
    run_on(&mut e, &p, &mut io, Some(5.2));
    assert!((rms(&io) - 0.3535).abs() < 0.01, "{}", rms(&io));
    let (sound, beats, from) = face.take().unwrap();
    assert_eq!((sound.len(), beats, from), (two * 2, 4.0, 1.0));
    // Another on top, then quiet, then none.
    face.ask(Ask::Record);
    let mut io = sine(450.0, 0.5, 2.0);
    run_on(&mut e, &p, &mut io, Some(9.2));
    assert_eq!(face.doing(), Doing::Adding);
    face.ask(Ask::Play);
    let mut io = vec![0.0; two * 2];
    run_on(&mut e, &p, &mut io, Some(13.2));
    assert!((rms(&io) - 0.5).abs() < 0.02, "{}", rms(&io));
    face.ask(Ask::Stop);
    let mut io = vec![0.0; 9600];
    run_on(&mut e, &p, &mut io, Some(17.2));
    assert!(rms(&io[8000..]) < 1e-3);
    face.ask(Ask::Clear);
    run_on(&mut e, &p, &mut io, None);
    assert_eq!((face.doing(), face.take().is_none()), (Doing::Empty, true));
    drop(e);
    drop(face);
    assert!(looper(77).is_none());
}

#[test]
fn a_box_outside_is_lined_up() {
    let _turn = LISTENING.lock().unwrap_or_else(|e| e.into_inner());
    // A pedal that's half as loud, and three hundred frames away, on outputs 5 and 6.
    let mut p = specs().into_iter().find(|d| d.kind == "outside").unwrap().defaults();
    p[0] = 1.0;
    let mut card = vec![0f32; 300 * 8];
    let mut run = |o: &mut Outside, io: &mut [f32], p: &[f32]| {
        for b in io.chunks_mut(512) {
            let back: Vec<(f32, f32)> = card[..b.len() / 2 * 8].chunks(8).map(|f| (f[4] * 0.5, f[5] * 0.5)).collect();
            card.drain(..b.len() / 2 * 8);
            o.process(b, p, back.into_iter());
            let mut out = vec![0f32; b.len() / 2 * 8];
            go_out(&mut out, 8);
            card.extend(out);
        }
    };
    let mut o = Outside::new(RATE);
    o.is(991, &p);
    let t = trip(991).unwrap();
    t.ask();
    run(&mut o, &mut vec![0.0; 9600], &p);
    assert_eq!(t.take(), Some(Some(300)));
    // Told so, what comes back is beside the sound itself.
    p[4] = 300.0 / 48.0;
    p[5] = 0.5;
    o.is(991, &p);
    assert_eq!(o.late, 300);
    let mut io = vec![0.0; 9600];
    run(&mut o, &mut vec![0.0; 4800], &p);
    io[2000] = 1.0;
    run(&mut o, &mut io, &p);
    let heard: Vec<(usize, f32)> =
        io.iter().step_by(2).enumerate().filter(|x| x.1.abs() > 0.01).map(|x| (x.0, *x.1)).collect();
    assert_eq!(heard.len(), 1, "{heard:?}");
    assert!(heard[0].0 == 1300 && (heard[0].1 - 0.75).abs() < 0.01, "{heard:?}");
    // A sound card with only two outputs: nothing goes anywhere, or is written where it isn't.
    let mut two = vec![0.0; 64];
    go_out(&mut two, 2);
    assert!(two.iter().all(|x| *x == 0.0));
    drop((o, t));
    assert!(trip(991).is_none());
}

#[test]
fn puts_a_voice_in_tune() {
    // 40 cents flat of A.
    let hz = 220.0 * 2f32.powf(-0.4 / 12.0);
    let mut io = saw(hz, 0.4, 1.0);
    run("intune", &[("speed", 0.0)], &mut io, None);
    let cents = 1200.0 * (pitch(&io[48000..]) / 220.0).log2();
    assert!(cents.abs() < 8.0, "{cents}");
    assert!((rms(&io[48000..]) / rms(&saw(hz, 0.4, 1.0)) - 1.0).abs() < 0.1);
    // In C major a C# goes to C or D; and up a fifth.
    let mut io = saw(277.18 * 1.01, 0.4, 1.0);
    run("intune", &[("speed", 0.0), ("scale", 1.0)], &mut io, None);
    let cents = 1200.0 * (pitch(&io[48000..]) / 293.66).log2();
    assert!(cents.abs() < 10.0, "{cents}");
    let mut io = saw(220.0, 0.4, 1.0);
    run("intune", &[("shift", 7.0)], &mut io, None);
    let cents = 1200.0 * (pitch(&io[48000..]) / 329.63).log2();
    assert!(cents.abs() < 10.0, "{cents}");
    // Nothing to correct: the sound itself, a little later.
    let mut io = vec![0.0; 9600];
    io[0] = 1.0;
    run("intune", &[], &mut io, None);
    let at = io.chunks(2).position(|f| f[0] > 0.9).unwrap();
    assert!(at.abs_diff(Effect::new("intune", RATE).unwrap().latency()) <= 1, "{at}");
}

#[test]
fn a_vocoder_says_it_with_another_sound() {
    // A voice's loudness and brightness come through; its pitch doesn't.
    let mut io = saw(150.0, 0.5, 1.0);
    let was = rms(&io[48000..]);
    run("vocoder", &[("chord", 0.0), ("breath", 0.0)], &mut io, None);
    let now = rms(&io[48000..]);
    assert!(now > was * 0.3 && now < was * 3.0, "{was} {now}");
    assert!((pitch(&io[48000..]) - 110.0).abs() < 2.0, "{}", pitch(&io[48000..]));
    let mut quiet = vec![0.0; 48000];
    run("vocoder", &[], &mut quiet, None);
    assert!(rms(&quiet) < 1e-6, "silent when nobody speaks");
}

#[test]
fn an_amp_grows_and_its_speaker_is_dull() {
    let harmonics = |set: &[(&str, f32)]| {
        let mut io = sine(200.0, 0.2, 0.5);
        // At full output, whatever it starts at.
        let set: Vec<_> = set.iter().copied().chain([("output", 0.0)]).collect();
        run("amp", &set, &mut io, None);
        let y: Vec<f32> = io[24000..].chunks(2).map(|f| f[0]).collect();
        let of = |hz: f32| {
            let (mut a, mut b) = (0.0, 0.0);
            for (i, v) in y.iter().enumerate() {
                let (s, c) = (TAU * hz * i as f32 / RATE).sin_cos();
                a += v * s;
                b += v * c;
            }
            (a * a + b * b).sqrt() * 2.0 / y.len() as f32
        };
        (of(200.0), of(600.0), of(200.0 * 45.0), rms(&y))
    };
    let clean = harmonics(&[("amp", 0.0), ("drive", 0.0), ("speaker", 0.0)]);
    let lead = harmonics(&[("amp", 2.0), ("drive", 1.0), ("speaker", 0.0)]);
    let box_ = harmonics(&[("amp", 2.0), ("drive", 1.0)]);
    assert!(clean.1 < clean.0 * 0.05 && lead.1 > lead.0 * 0.2, "{clean:?} {lead:?}");
    assert!(box_.2 < lead.2 * 0.2, "{box_:?} {lead:?}");
    for (what, x) in [("clean", clean.3), ("lead", lead.3), ("box", box_.3)] {
        assert!((0.05..0.6).contains(&x), "{what} {x}");
    }
}

#[test]
#[ignore]
fn how_long_they_take() {
    for d in specs() {
        let mut io = saw(200.0, 0.4, 4.0);
        let t = std::time::Instant::now();
        run(d.kind, &[], &mut io, Some(0.0));
        println!("{:<9} {:.2}% of the time", d.kind, t.elapsed().as_secs_f32() / 4.0 * 100.0);
    }
}
