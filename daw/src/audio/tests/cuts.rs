// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Recordings on the timeline: cut, joined, stretched and repeated without a click.

use super::*;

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
