// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Songs made to sound a certain way, and whether that's what's said of them. They're at 120 BPM in 4/4, so a
//! bar's two seconds.

use std::f64::consts::TAU;
use std::path::Path;
use std::sync::Arc;

use super::against::Changes;
use super::*;
use crate::model::{AudioPart, Marker, Note};
use crate::pool::{Audio, Pool};

const RATE: f64 = 48000.0;
const BAR: usize = 96000;

fn sound(bars: usize, f: impl Fn(f64) -> [f64; 2]) -> Vec<f32> {
    (0..bars * BAR).flat_map(|i| f(i as f64 / RATE).map(|x| x as f32)).collect()
}

fn tone(hz: f64, db: f64) -> impl Fn(f64) -> [f64; 2] {
    let amp = 10f64.powf(db / 20.0);
    move |t| [amp * (TAU * hz * t).sin(); 2]
}

/// Something struck, twice a second.
fn hits(amp: f64) -> impl Fn(f64) -> [f64; 2] {
    move |t| [amp * (TAU * 180.0 * t).sin() * (-(t % 0.5) * 30.0).exp(); 2]
}

fn empty() -> Song {
    let set = Set { tempo: 120.0, looping: false, ..Set::default() };
    Song { set, pool: Pool { rate: RATE, ..Default::default() }, lost: vec![] }
}

/// A track with a recording on it, from a bar (counted from 1).
fn add(song: &mut Song, name: &str, from: usize, x: Vec<f32>) -> u64 {
    let id = song.set.add_track_of(name, Kind::Audio, Instrument::kit());
    let beats = x.len() as f64 / 2.0 / BAR as f64 * 4.0;
    let clip = song.set.add_clip(id, (from - 1) as f64 * 4.0, beats).unwrap();
    song.pool.sounds.insert(id, Arc::new(Audio::new(x)));
    song.set.clip_mut(clip).unwrap().audio = Some(AudioPart { sound: id, ..Default::default() });
    id
}

fn copy(s: &Song) -> Song {
    let pool = Pool { rate: RATE, sounds: s.pool.sounds.clone(), ..Default::default() };
    Song { set: s.set.clone(), pool, lost: s.lost.clone() }
}

fn report(s: &Song) -> Report {
    Listening::to(copy(s), None).unwrap().report()
}

fn alone(name: &str, x: Vec<f32>) -> Report {
    let mut s = empty();
    add(&mut s, name, 1, x);
    report(&s)
}

fn found(r: &Report, what: What) -> Vec<&Fault> {
    r.check.iter().filter(|f| f.what == what).collect()
}

fn bars(from: u32, to: u32) -> Bars {
    Bars { from, to }
}

fn example(name: &str) -> Song {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples").join(name);
    crate::load::song(&path, RATE).unwrap()
}

fn names(r: &Report) -> Vec<&str> {
    r.tracks.iter().map(|t| t.name.as_str()).collect()
}

#[test]
fn bars_are_read_as_theyre_said() {
    assert_eq!(Bars::read("9-16"), Some(bars(9, 16)));
    assert_eq!(Bars::read("9"), Some(bars(9, 9)));
    for wrong in ["", "0-4", "5-4", "a", "-3", "1-2-3"] {
        assert_eq!(Bars::read(wrong), None, "{wrong}");
    }
}

#[test]
fn a_song_is_as_its_written() {
    let r = report(&example("first-light.prismo"));
    assert_eq!((r.tempo, r.bars, r.key.as_deref()), ([112.0; 2], bars(1, 4), Some("A minor")));
    assert_eq!(names(&r), ["Pad", "Bass", "Drums", "Keys"]);
    // (It begins right on bar 3, and the bar before isn't said to have it.)
    assert_eq!(r.tracks[3].plays, [bars(3, 4)]);
    assert_eq!(r.parts[0].chords, ["A minor", "F major", "G major", "E minor"].map(|c| Some(c.to_string())));
    assert!(r.check.is_empty() && r.missing.is_empty(), "{:?}", r.check);
    // The same again, to the letter, in words and as data.
    let again = report(&example("first-light.prismo"));
    assert_eq!(serde_json::to_string(&r).unwrap(), serde_json::to_string(&again).unwrap());
    assert_eq!(r.to_string(), again.to_string());
}

#[test]
fn a_songs_parts_are_its_markers() {
    let r = report(&example("village-fair.prismo"));
    assert_eq!((r.tempo, r.bars), ([104.0; 2], bars(1, 18)));
    let parts: Vec<_> = r.parts.iter().map(|p| (p.name.as_str(), p.bars.from, p.bars.to)).collect();
    let all = [("Morning", 1, 4), ("The band", 5, 8), ("Dancing", 9, 12), ("War horn", 13, 16), ("Home", 17, 18)];
    assert_eq!(parts, all);
    assert_eq!(r.parts[1].tracks, ["Harp", "Shawm", "Field drums"]);
    // Whatever's said to be worth a listen has two tracks that are there, in bars they both play in.
    for f in &r.check {
        assert_eq!(f.what, What::Overlap, "{f}");
        for t in &f.tracks {
            let t = r.tracks.iter().find(|x| x.name == *t).unwrap();
            let plays = |b: u32| t.plays.iter().any(|p| p.has(b));
            assert!(f.bars.iter().all(|b| plays(b.from) && plays(b.to)), "{f}");
        }
    }
    // Some bars of it are those, with their parts cut to fit.
    let some = Listening::to(example("village-fair.prismo"), Some(bars(7, 10))).unwrap().report();
    let parts: Vec<_> = some.parts.iter().map(|p| p.bars).collect();
    assert_eq!((some.bars, parts), (bars(7, 10), vec![bars(7, 8), bars(9, 10)]));
    assert!(Listening::to(example("village-fair.prismo"), Some(bars(40, 41))).is_err());
}

#[test]
fn a_tones_as_loud_as_it_was_made() {
    let r = alone("Tone", sound(4, tone(997.0, -20.0)));
    for l in [r.loudness, r.tracks[0].loudness, r.parts[0].loudness] {
        assert!((l.unwrap() + 20.0).abs() < 0.5, "{l:?}");
    }
    assert!((r.peak.unwrap() + 20.0).abs() < 0.2);
    assert_eq!(r.width, Some(0.0));
}

#[test]
fn whats_missing_is_named() {
    let dir = std::env::temp_dir().join(format!("prismo-report-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = empty();
    let id = add(&mut s, "Voice", 1, vec![0.0; 2]);
    let path = "gone/voice-nobody-has.wav".to_string();
    s.set.sounds.push(crate::model::Sound { id, name: "Voice nobody has".into(), path });
    let file = dir.join("song.prismo");
    std::fs::write(&file, s.set.to_json()).unwrap();
    let r = report(&crate::load::song(&file, RATE).unwrap());
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(r.missing.iter().any(|m| m.contains("voice-nobody-has")), "{:?}", r.missing);
    assert!(r.to_string().contains("voice-nobody-has"), "{r}");
    assert_eq!(r.loudness, None);
}

#[test]
fn too_loud_is_found_where_it_is() {
    let song = |db: f64| {
        let mut s = empty();
        add(&mut s, "Quiet", 1, sound(6, tone(300.0, -30.0)));
        add(&mut s, "Loud", 3, sound(2, tone(997.0, db)));
        report(&s)
    };
    let r = song(4.0);
    let f = found(&r, What::Clipping);
    assert_eq!(f[0].bars, [bars(3, 4)]);
    assert!((f[0].amount - 4.0).abs() < 0.5, "{}", f[0]);
    assert!(found(&song(-3.0), What::Clipping).is_empty());
}

#[test]
fn a_recording_cut_off_is_found() {
    let cut = |by: f64| {
        let f = tone(220.0, by);
        sound(2, move |t| f(t).map(|x| x.clamp(-0.8, 0.8)))
    };
    let r = alone("Guitar", cut(6.0));
    let f = found(&r, What::ClippedRecording);
    assert_eq!(
        (f[0].tracks.as_slice(), f[0].bars.as_slice()),
        (["Guitar".to_string()].as_slice(), [bars(1, 2)].as_slice())
    );
    assert!(found(&alone("Guitar", cut(-3.0)), What::ClippedRecording).is_empty());
}

#[test]
fn a_click_is_found_and_a_note_isnt_one() {
    let smooth = sound(4, tone(220.0, -12.0));
    let mut broken = smooth.clone();
    // Half way through the third bar, a stretch goes missing.
    let at = (BAR * 5 / 2 + 60) * 2;
    broken[at..at + 400].fill(0.0);
    let r = alone("Voice", broken);
    let f = found(&r, What::Clicks);
    assert_eq!((f.len(), f[0].bars.as_slice()), (1, [bars(3, 3)].as_slice()));
    assert_eq!(f[0].tracks, ["Voice"]);
    assert!(found(&alone("Voice", smooth), What::Clicks).is_empty());
}

#[test]
fn two_tracks_in_one_place_are_found() {
    let song = |hz: f64| {
        let mut s = empty();
        add(&mut s, "Organ", 1, sound(8, tone(330.0, -18.0)));
        add(&mut s, "Guitar", 3, sound(4, tone(hz, -20.0)));
        add(&mut s, "Bass", 1, sound(8, tone(70.0, -18.0)));
        report(&s)
    };
    let r = song(335.0);
    let f = found(&r, What::Overlap);
    assert_eq!(f.len(), 1);
    assert_eq!((f[0].tracks.as_slice(), &f[0].bars), (["Organ".into(), "Guitar".into()].as_slice(), &vec![bars(3, 6)]));
    assert!((f[0].hz.unwrap() - 330.0).abs() < 25.0, "{}", f[0]);
    assert!(found(&song(1200.0), What::Overlap).is_empty());
}

#[test]
fn too_low_and_too_harsh_are_found() {
    let song = |low: f64, high: f64| {
        let mut s = empty();
        add(&mut s, "Bass", 1, sound(4, tone(60.0, low)));
        add(&mut s, "Keys", 1, sound(4, tone(600.0, -20.0)));
        add(&mut s, "Cymbal", 1, sound(4, tone(4000.0, high)));
        report(&s)
    };
    let r = song(-6.0, -40.0);
    let f = found(&r, What::TooLow);
    assert_eq!(
        (f[0].tracks.as_slice(), f[0].bars.as_slice()),
        (["Bass".to_string()].as_slice(), [bars(1, 4)].as_slice())
    );
    let r = song(-20.0, -14.0);
    let f = found(&r, What::Harsh);
    assert_eq!(
        (f[0].tracks.as_slice(), f[0].bars.as_slice()),
        (["Cymbal".to_string()].as_slice(), [bars(1, 4)].as_slice())
    );
    let fine = song(-18.0, -30.0);
    assert!(found(&fine, What::TooLow).is_empty() && found(&fine, What::Harsh).is_empty());
}

#[test]
fn whats_lost_in_mono_is_found() {
    let song = |other: f64| {
        let mut s = empty();
        add(&mut s, "Keys", 1, sound(4, tone(600.0, -14.0)));
        let f = tone(300.0, -20.0);
        add(&mut s, "Pad", 1, sound(4, move |t| [f(t)[0], f(t)[1] * other]));
        report(&s)
    };
    let r = song(-1.0);
    let f = found(&r, What::LostInMono);
    assert_eq!((f.len(), f[0].tracks.as_slice()), (1, ["Pad".to_string()].as_slice()));
    assert_eq!(f[0].bars, [bars(1, 4)]);
    assert!(found(&song(1.0), What::LostInMono).is_empty());
    // One side only is panned, not lost.
    assert!(found(&song(0.0), What::LostInMono).is_empty());
}

#[test]
fn drums_with_no_punch_are_found() {
    let struck = |t: f64| hits(0.8)(t);
    let squashed = |t: f64| hits(60.0)(t).map(|x| x.clamp(-0.3, 0.3));
    let r = alone("Drums", sound(4, squashed));
    assert_eq!(found(&r, What::Flat)[0].bars, [bars(1, 4)], "{r}");
    assert!(found(&alone("Drums", sound(4, struck)), What::Flat).is_empty());
}

fn pixels(l: &Listening, track: Option<&str>) -> (usize, Vec<u8>) {
    let png = l.picture(track).unwrap();
    let mut r = png::Decoder::new(std::io::Cursor::new(png)).read_info().unwrap();
    let mut out = vec![0; r.output_buffer_size().unwrap()];
    let info = r.next_frame(&mut out).unwrap();
    (info.width as usize, out)
}

#[test]
fn a_note_is_a_line_where_it_is_in_the_picture() {
    let mut s = empty();
    add(&mut s, "Tone", 5, sound(4, tone(1000.0, -12.0)));
    add(&mut s, "Silence", 1, vec![0.0; BAR * 2]);
    let l = Listening::to(s, None).unwrap();
    let (wide, px) = pixels(&l, None);
    let [left, top, right, bottom] = picture::INSIDE;
    let lit = |x: usize, y: usize| px[(y * wide + x) * 3..][..3].iter().map(|c| *c as u32).sum::<u32>() > 450;
    // In the middle of bar 7 (not on a line of the grid), it's one line, at 1 kHz.
    let long = (8 * BAR) as f64 + if l.frames(l.all()).1 > 8 * BAR { 2.0 * RATE } else { 0.0 };
    let at = |bar: f64| left + ((right - left) as f64 * (bar - 1.0) * BAR as f64 / long) as usize;
    let rows: Vec<usize> = (top..bottom).filter(|y| lit(at(7.4), *y)).collect();
    assert!(!rows.is_empty() && rows.len() < 24, "{rows:?}");
    let mid = rows[rows.len() / 2] as f32;
    assert!((mid - picture::height_of(1000.0)).abs() < 6.0, "{mid}");
    // And it starts with bar 5.
    let starts = (left..right).find(|x| lit(*x, mid as usize + 2) && lit(*x + 9, mid as usize + 2)).unwrap();
    assert!(starts.abs_diff(at(5.0)) <= 5, "{starts} {}", at(5.0));
    // By itself, a track that's silent is dark, and one that isn't there is told of.
    let (_, dark) = pixels(&l, Some("silence"));
    let bright =
        |y: usize| (left..right).any(|x| dark[(y * wide + x) * 3..][..3].iter().map(|c| *c as u32).sum::<u32>() > 450);
    assert!(!(top..bottom).any(bright));
    assert!(l.picture(Some("Flute")).unwrap_err().contains("Tone and Silence"));
}

/// A song with a few things in it, for changing.
fn band() -> Song {
    let mut s = empty();
    add(&mut s, "Drums", 1, sound(8, hits(0.5)));
    add(&mut s, "Bass", 1, sound(8, tone(80.0, -20.0)));
    add(&mut s, "Keys", 5, sound(4, tone(500.0, -22.0)));
    s.set.markers = vec![Marker { beat: 0.0, name: "Verse".into() }, Marker { beat: 16.0, name: "Chorus".into() }];
    s
}

#[test]
fn nothing_changed_is_nothing_said() {
    for s in [band(), example("first-light.prismo")] {
        let r = report(&s);
        let c = Changes::between(&r, &report(&s));
        assert!(c.none(), "{c}");
        assert!(c.to_string().contains("Nothing you'd hear has changed"));
    }
}

#[test]
fn one_track_turned_down_is_all_that_is_said_of_the_tracks() {
    let was = band();
    let mut now = copy(&was);
    now.set.tracks[1].volume -= 3.0;
    let c = Changes::between(&report(&now), &report(&was));
    assert_eq!(c.tracks, ["Bass: 3.0 dB quieter."], "{c}");
    // Too little to hear is left out.
    let mut now = copy(&was);
    now.set.tracks[1].volume -= 0.3;
    let c = Changes::between(&report(&now), &report(&was));
    assert!(c.none(), "{c}");
}

#[test]
fn tracks_that_come_go_or_change_their_names_are_told_of() {
    let was = band();
    let mut now = copy(&was);
    now.set.tracks[1].name = "Low end".into();
    now.set.tracks.remove(2);
    add(&mut now, "Flute", 1, sound(2, tone(900.0, -24.0)));
    let c = Changes::between(&report(&now), &report(&was));
    assert_eq!(c.tracks.len(), 3, "{c}");
    assert!(c.tracks.iter().any(|t| t.starts_with("Low end: was called Bass")), "{c}");
    assert!(c.tracks.iter().any(|t| t.starts_with("Flute is new")), "{c}");
    assert!(c.tracks.iter().any(|t| t == "Keys is gone."), "{c}");
}

#[test]
fn notes_written_are_counted_and_heard() {
    let mut was = empty();
    let id = was.set.add_track("Kit", Instrument::kit());
    let clip = was.set.add_clip(id, 0.0, 16.0).unwrap();
    let note = |start: f64| Note { key: 36, start, length: 0.5, velocity: 1.0, ..Default::default() };
    was.set.clip_mut(clip).unwrap().notes = (0..4).map(|i| note(i as f64)).collect();
    let mut now = copy(&was);
    now.set.clip_mut(clip).unwrap().notes.push(note(12.0));
    let c = Changes::between(&report(&now), &report(&was));
    assert!(c.tracks[0].starts_with("Kit: has 5 notes written, and had 4"), "{c}");
    assert!(c.tracks[0].contains("bars 1 and 4"), "{c}");
}
