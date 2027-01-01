// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors

use super::*;
use crate::audio::{Played, RecNote};
use crate::instrument::Expression;
use crate::model::{AudioPart, Clip, Device, Kind, MeterChange, Note, Point, Set, Take, TempoChange, Track, along};
use crate::model::{Ctl, Instrument};
use crate::time;
use crate::ui::roll::Under;

fn rec(beat: f64, key: u8, velocity: f32, on: bool, what: Played) -> RecNote {
    RecNote { beat, pass: 0, key, velocity, on, what, who: 0 }
}

#[test]
fn effects_move_past_whole_splits() {
    let mut s = Set::default();
    let t = s.add_track("T", Instrument::kit());
    let a = s.add_device(t, "reverb").unwrap();
    let sp = s.add_device(t, "split").unwrap();
    let z = s.add_device(t, "delay").unwrap();
    let l1 = s.add_device_to(sp, 0, "chorus").unwrap();
    let h1 = s.add_device_to(sp, 1, "phaser").unwrap();
    let l2 = s.add_device_to(sp, 0, "filter").unwrap();
    let mut d = s.track(t).unwrap().devices.clone();
    let ids = |d: &[Device]| d.iter().map(|d| d.id).collect::<Vec<_>>();
    assert_eq!(ids(&d), [a, sp, l1, l2, h1, z]);
    // In a part, among its own.
    assert!(!can_move_effect(&d, h1, -1) && !can_move_effect(&d, h1, 1) && !can_move_effect(&d, l1, -1));
    move_effect(&mut d, l1, 1);
    assert_eq!(ids(&d), [a, sp, l2, l1, h1, z]);
    move_effect(&mut d, l1, -1);
    // Outside, past all of it; and all of it past them.
    move_effect(&mut d, a, 1);
    assert_eq!(ids(&d), [sp, l1, l2, h1, a, z]);
    move_effect(&mut d, sp, 1);
    assert_eq!(ids(&d), [a, sp, l1, l2, h1, z]);
    move_effect(&mut d, z, -1);
    assert_eq!(ids(&d), [a, z, sp, l1, l2, h1]);
    move_effect(&mut d, sp, -1);
    assert_eq!(ids(&d), [a, sp, l1, l2, h1, z]);
    assert_eq!(remove_effect(&mut d, l2), [l2]);
    assert_eq!(remove_effect(&mut d, sp), [sp, l1, h1]);
    assert_eq!(ids(&d), [a, z]);
}

#[test]
fn chords_are_strummed_rolled_and_chopped() {
    let n = |key, start, length| Note { key, start, length, ..Default::default() };
    let chord = [n(67, 0.0, 2.0), n(60, 0.0, 2.0), n(64, 0.0, 2.0), n(50, 2.0, 1.0)];
    let s = strum(&chord, 0.05);
    assert_eq!(s.iter().map(|n| n.key).collect::<Vec<_>>(), [60, 64, 67, 50]);
    assert!(s[2].start == 0.1 && s.iter().take(3).all(|n| (n.start + n.length - 2.0).abs() < 1e-9));
    let a = arpeggio(&chord, 0.25);
    assert_eq!(a.iter().take(6).map(|n| n.key).collect::<Vec<_>>(), [60, 64, 67, 64, 60, 64]);
    assert_eq!((a.len(), a[8].key, a[8].length), (9, 50, 1.0), "one note alone is left as it is");
    let c = chop(&chord[3..], 0.25);
    assert_eq!(c.iter().map(|n| n.start).collect::<Vec<_>>(), [2.0, 2.25, 2.5, 2.75]);
    let major = [true, false, true, false, true, true, false, true, false, true, false, true];
    let o = ornament(&[n(60, 1.0, 1.0)], Some((0, &major)));
    assert_eq!((o[0].key, o[1].key, o[1].start), (59, 60, 1.0));
}

#[test]
fn ideas_are_in_key_and_in_their_clip() {
    let minor = [true, false, true, true, false, true, false, true, true, false, true, false];
    for what in [Idea::Tune, Idea::Bass, Idea::Chords, Idea::Beat] {
        let mut seen = std::collections::HashSet::new();
        for seed in 1..30 {
            for (root, length) in [(9, 8.0), (4, 16.0), (0, 3.0)] {
                let v = idea(what, length, root, &minor, seed);
                assert!(v.len() >= 3, "{what:?}");
                for n in &v {
                    assert!(n.start >= 0.0 && n.start + n.length <= length + 1e-9, "{what:?} {n:?}");
                    assert!(what == Idea::Beat || minor[((n.key + 12 - root) % 12) as usize], "{what:?} {n:?}");
                }
            }
            seen.insert(format!("{:?}", idea(what, 8.0, 9, &minor, seed)));
        }
        assert!(seen.len() > 4, "{what:?} is always the same");
    }
}

/// A song with a bit of everything: 8 bars, a waltz from bar 5, automation, a slide.
fn song() -> Set {
    let mut s = Set { tempo: 100.0, loop_start: 0.0, loop_end: 16.0, ..Set::default() };
    let t = s.add_track("T", Instrument::prism(None));
    let c = s.add_clip(t, 0.0, 28.0).unwrap();
    s.clip_mut(c).unwrap().notes =
        (0..28).map(|i| Note { key: 40 + i, start: i as f64, length: 0.5, ..Default::default() }).collect();
    s.meters = vec![MeterChange { bar: 4, num: 3, den: 4 }];
    s.tempo_changes = vec![TempoChange { beat: 20.0, bpm: 140.0, smooth: false }];
    s.markers = vec![crate::model::Marker { beat: 16.0, name: "Waltz".into() }];
    let l = s.track_mut(t).unwrap().lane_mut(&crate::model::Target::Volume);
    l.points = vec![Point { beat: 0.0, value: -40.0, bend: 0.5 }, Point { beat: 16.0, value: 0.0, bend: 0.0 }];
    s
}
/// When each key is heard, in beats.
fn heard(s: &Set) -> Vec<(u8, f64)> {
    let mut v: Vec<(u8, f64)> = s.tracks[0]
        .clips
        .iter()
        .flat_map(|c| c.notes.iter().filter(|n| n.start < c.length).map(|n| (n.key, c.start + n.start)))
        .collect();
    v.sort_by(|a, b| a.1.total_cmp(&b.1));
    v
}

#[test]
fn bars_go_in_and_come_out() {
    let was = song();
    let mut s = was.clone();
    insert_bars(&mut s, 9.0, 2);
    assert!(heard(&s).iter().all(|(k, b)| *b == (*k - 40) as f64 + if *k >= 48 { 8.0 } else { 0.0 }));
    assert_eq!((s.meters[0].bar, s.markers[0].beat, s.tempo_changes[0].beat), (6, 24.0, 28.0));
    let v = |s: &Set, b: f64| s.tracks[0].automation[0].at(b).unwrap();
    for b in [1.0, 5.0, 8.0] {
        assert!((v(&s, b) - v(&was, b)).abs() < 1e-3, "{b}");
    }
    assert!((v(&s, 12.0) - v(&was, 8.0)).abs() < 1e-3, "it waits");
    assert!((v(&s, 21.0) - v(&was, 13.0)).abs() < 1e-3);
    // And out again, it's the song it was.
    remove_bars(&mut s, 8.0, 2);
    assert_eq!(heard(&s), heard(&was));
    assert_eq!((&s.meters, &s.markers, &s.tempo_changes), (&was.meters, &was.markers, &was.tempo_changes));
    assert!((v(&s, 13.0) - v(&was, 13.0)).abs() < 1e-3);
    // Out from where the waltz and the new tempo begin: what's after keeps both, and its name.
    remove_bars(&mut s, 16.0, 2);
    assert_eq!((time::meter_at_bar(&s, 4), time::tempo_at(&s, 16.0)), ((3, 4), 140.0));
    assert_eq!(heard(&s).iter().find(|n| n.0 == 40 + 22), Some(&(62, 16.0)));
    assert_eq!((s.markers.len(), s.markers[0].beat), (1, 16.0));
}

#[test]
fn bars_play_again() {
    let was = song();
    let mut s = was.clone();
    repeat_bars(&mut s, 4.0, 1);
    let h = heard(&s);
    assert_eq!(h.len(), 32);
    assert_eq!(h[4..12].iter().map(|n| n.0).collect::<Vec<_>>(), [44, 45, 46, 47, 44, 45, 46, 47]);
    let v = |s: &Set, b: f64| s.tracks[0].automation[0].at(b).unwrap();
    for b in [5.5, 7.9, 9.0, 14.0] {
        let from = if b >= 8.0 { b - 4.0 } else { b };
        assert!((v(&s, b) - v(&was, from)).abs() < 1e-3, "{b}");
    }
    assert_eq!(s.meters[0].bar, 5);
}

#[test]
fn a_recording_is_laid_where_it_was_made() {
    let mut s = Set { looping: false, tempo: 120.0, ..Set::default() };
    let t = s.add_track_of("Voice", crate::model::Kind::Audio, crate::model::Instrument::kit());
    let c = lay_recording(&mut s, t, 1, 2.0, 3.0, 0.0).unwrap();
    let c = s.clip(c).unwrap().1;
    assert!((c.start, c.length, c.takes.len()) == (2.0, 6.0, 0));
    // Heard a tenth of a second late: that much further into it, and no longer than there is.
    let c = lay_recording(&mut s, t, 1, 10.0, 3.0, 0.1).unwrap();
    let c = s.clip(c).unwrap().1;
    assert!((c.length - 5.8).abs() < 1e-6 && (c.audio.as_ref().unwrap().offset - 0.1).abs() < 1e-9);
    // Three times round a loop of a bar: three takes, the last one heard.
    (s.looping, s.loop_start, s.loop_end) = (true, 8.0, 12.0);
    let c = lay_recording(&mut s, t, 2, 8.0, 6.0, 0.0).unwrap();
    let c = s.clip(c).unwrap().1;
    assert!((c.start, c.length, c.takes.len()) == (8.0, 4.0, 3));
    assert_eq!(c.audio.as_ref().unwrap().offset, 4.0);
    // Stopped half-way round the third: it's there, and the second is what's heard.
    let c = lay_recording(&mut s, t, 2, 8.0, 5.0, 0.0).unwrap();
    let c = s.clip(c).unwrap().1;
    assert_eq!((c.takes.len(), c.takes[2].name.as_str(), c.takes[1].name.as_str()), (3, "Take 3 (part)", "Take 2"));
    assert_eq!(c.audio.as_ref().unwrap().offset, 2.0);
}

#[test]
fn moves_are_recorded_cut_and_joined() {
    let mut ev = vec![rec(4.0, 60, 0.8, true, Played::Note)];
    // The wheel up over a beat, and held; the note bent up two semitones.
    for i in 0..=100 {
        let t = i as f32 / 100.0;
        ev.push(rec(4.5 + t as f64, 0, t, false, Played::Moved(Ctl::WHEEL)));
        ev.push(rec(4.5 + t as f64, 60, t * 2.0, false, Played::Touch(Expression::Bend)));
    }
    ev.push(rec(6.0, 60, 0.0, false, Played::Note));
    let notes = pair_notes(&ev, 8.0);
    let bend = &notes[0].1.touch.as_ref().unwrap().bend;
    assert!(bend.len() < 6, "a straight line is a few points: {}", bend.len());
    assert!((along(bend, 1.0).unwrap() - 1.0).abs() < 0.03);
    let moves = recorded_moves(&ev);
    assert_eq!(moves.len(), 1);

    let mut s = Set::default();
    let t = s.add_track("A", Instrument::prism(None));
    let c = add_recorded(&mut s, t, &notes).unwrap();
    add_moves(&mut s, t, &moves);
    let at = |s: &Set, c: u64, b: f64| along(&s.clip(c).unwrap().1.moved[0].points, b).unwrap();
    assert_eq!(s.clip(c).unwrap().1.start, 4.0);
    assert!(at(&s, c, 0.4) == 0.0 && (at(&s, c, 1.0) - 0.5).abs() < 0.02 && at(&s, c, 3.0) > 0.99);
    // Cut in the middle of the move, each half has its part; joined, it's as it was.
    let r = split(&mut s, c, 5.0).unwrap();
    assert!((at(&s, r, 0.0) - 0.5).abs() < 0.02 && at(&s, r, 1.0) > 0.99);
    join(&mut s, &[c, r]).unwrap();
    assert!((at(&s, c, 0.8) - 0.3).abs() < 0.03 && (at(&s, c, 1.2) - 0.7).abs() < 0.03);
    // Drawn over, and wiped.
    let cl = s.clip_mut(c).unwrap();
    let p = |beat, value| Point { beat, value, bend: 0.0 };
    draw_under(cl, Under::Moved(Ctl::WHEEL), &[p(2.0, 0.2), p(3.0, 0.2)], &[]);
    let l = cl.moved[0].points.clone();
    assert!(along(&l, 1.9).unwrap() > 0.95 && (along(&l, 2.5).unwrap() - 0.2).abs() < 1e-3);
    assert!(along(&l, 3.2).unwrap() > 0.95);
    wipe_under(cl, Under::Moved(Ctl::WHEEL), 0.0, 4.0);
    assert!(cl.moved.is_empty());
}

#[test]
fn recording_over_a_clip_adds_to_it() {
    let mut s = Set::default();
    let t = s.add_track("A", Instrument::kit());
    let clip = s.add_clip(t, 4.0, 6.0).unwrap();
    s.clip_mut(clip).unwrap().notes.push(Note { key: 36, length: 0.25, ..Default::default() });
    let n = |at: f64, length: f64| (at, Note { key: 40, length, velocity: 0.8, ..Default::default() });
    // Before it, a hair early for it, in it and past its end, and after it.
    let into = overdub(&mut s, t, &[n(1.0, 0.5), n(3.97, 0.5), n(9.0, 3.0), n(10.5, 1.0)]);
    assert_eq!(into.len(), 3);
    let c = s.clip(clip).unwrap().1;
    let got: Vec<(u8, f64, f64)> = c.notes.iter().map(|n| (n.key, n.start, n.length)).collect();
    assert_eq!(got, [(36, 0.0, 0.25), (40, 0.0, 0.5), (40, 5.0, 1.0)]);
    // Clips side by side, none over another.
    let mut spans: Vec<(f64, f64)> = s.track(t).unwrap().clips.iter().map(|c| (c.start, c.start + c.length)).collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert_eq!(spans, [(0.0, 4.0), (4.0, 10.0), (10.0, 12.0)]);
    let last = s.clip(into[2]).unwrap().1;
    assert_eq!((last.notes[0].start, last.notes[0].length), (0.5, 1.0));
}

fn set_with_clip() -> (Set, u64, u64) {
    let mut s = Set::default();
    let t = s.add_track("A", Instrument::kit());
    let c = s.add_clip(t, 4.0, 8.0).unwrap();
    s.clip_mut(c).unwrap().notes = vec![
        Note { key: 60, start: 0.0, length: 1.0, velocity: 0.8, ..Default::default() },
        Note { key: 62, start: 3.0, length: 2.0, velocity: 0.8, ..Default::default() },
        Note { key: 64, start: 6.0, length: 1.0, velocity: 0.8, ..Default::default() },
    ];
    (s, t, c)
}

#[test]
fn split_and_join() {
    let (mut s, _, c) = set_with_clip();
    let right = split(&mut s, c, 8.0).unwrap();
    let (_, l) = s.clip(c).unwrap();
    assert_eq!((l.start, l.length, l.notes.len()), (4.0, 4.0, 2));
    assert_eq!(l.notes[1].length, 1.0, "cut at the split");
    let (_, r) = s.clip(right).unwrap();
    assert_eq!((r.start, r.length, r.notes.len(), r.notes[0].start), (8.0, 4.0, 1, 2.0));
    assert!(split(&mut s, c, 4.0).is_none(), "not at an edge");
    let j = join(&mut s, &[c, right]).unwrap();
    let (_, x) = s.clip(j).unwrap();
    assert_eq!((x.start, x.length, x.notes.len()), (4.0, 8.0, 3));
    assert_eq!(x.notes[2].start, 6.0);
}

/// A loop becomes a song: parts come in and go out, everything in it is from the loop, and it
/// sounds in its main part as the loop did.
#[test]
fn a_loop_becomes_a_song() {
    let mut s = Set::demo();
    let was = s.clone();
    let parts = make_song(&mut s).unwrap();
    assert_eq!(parts, ["Start", "Build", "Main", "Break", "Main again", "End"]);
    assert_eq!(s.length(), 64.0 * 4.0);
    let playing = |s: &Set, beat: f64| -> Vec<String> {
        let on = |t: &&crate::model::Track| t.clips.iter().any(|c| c.start <= beat && beat < c.start + c.length);
        s.tracks.iter().filter(on).map(|t| t.name.clone()).collect()
    };
    // The tune comes in half-way round.
    let at = |n: &str| s.markers.iter().find(|m| m.name == n).unwrap().beat + 9.0;
    assert_eq!(playing(&s, at("Start")), ["Pad"]);
    assert_eq!(playing(&s, at("Build")), ["Pad", "Bass", "Drums"]);
    assert_eq!(playing(&s, at("Main")), ["Pad", "Bass", "Drums", "Keys"]);
    assert_eq!(playing(&s, at("Break")), ["Pad", "Keys"]);
    assert_eq!(playing(&s, at("End")), ["Pad"]);
    // One clip to a part, where the loop was one.
    assert_eq!(s.tracks[2].clips.len(), 3);
    let mut ids: Vec<u64> = s.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), s.tracks.iter().map(|t| t.clips.len()).sum::<usize>());
    // The same as it was, in the middle of it.
    let from = at("Main") - 9.0;
    for (a, b) in was.tracks.iter().zip(&s.tracks) {
        let heard = |t: &crate::model::Track, from: f64| {
            let mut v: Vec<(i64, u8)> = vec![];
            for c in &t.clips {
                for p in c.passes(0.0, c.length) {
                    for n in c.notes.iter().filter(|n| n.start >= p.from && n.start < p.to) {
                        v.push((((c.start + p.at + n.start - p.from - from) * 1000.0).round() as i64, n.key));
                    }
                }
            }
            v.retain(|n| (0..16000).contains(&n.0));
            v.sort();
            v
        };
        assert_eq!(heard(a, 0.0), heard(b, from), "{}", a.name);
    }
    assert!(make_song(&mut s).is_err(), "it's a song already");
    assert_eq!(Set::from_json(&s.to_json()).unwrap(), s);
}

/// Whatever's in it: only one part's not enough, and with no chords something else starts.
#[test]
fn songs_of_any_loop() {
    assert!(make_song(&mut Set::default()).is_err());
    let demo = Set::demo();
    for mask in 1u32..16 {
        for (bars, from) in [(1.0, 0.0), (2.0, 8.0), (3.0, 4.0), (4.0, 0.0), (8.0, 0.0), (16.0, 0.0)] {
            let mut s = demo.clone();
            for (i, t) in s.tracks.iter_mut().enumerate() {
                t.clips.retain(|_| mask & (1 << i) != 0);
                for c in &mut t.clips {
                    (c.start, c.length) = (from, bars * 4.0);
                }
            }
            let made = make_song(&mut s);
            assert_eq!(made.is_ok(), mask.count_ones() > 1, "{mask:b} {bars}");
            if made.is_err() {
                continue;
            }
            for (m, next) in s.markers.iter().zip(s.markers.iter().skip(1).map(|m| m.beat).chain([s.length()])) {
                let here = s.tracks.iter().filter(|t| t.clips.iter().any(|c| c.start == m.beat)).count();
                assert!(here > 0 && next > m.beat, "{mask:b} {bars} {}", m.name);
            }
            let mins = s.seconds(s.length()) / 60.0;
            assert!((1.0..4.5).contains(&mins), "{bars}: {mins}");
        }
    }
}

/// A clip's copies are found however long they go round, and changed to match.
#[test]
fn copies_are_changed_together() {
    let mut s = Set::demo();
    make_song(&mut s).unwrap();
    let beats: Vec<u64> = s.tracks[2].clips.iter().map(|c| c.id).collect();
    let (a, others) = (beats[1], [beats[0], beats[2]]);
    assert_eq!(twins(&s, a), others);
    let was = [s.clip(a).unwrap().1.clone()];
    assert!(left_behind(&s, a, &was, &others).is_empty());
    let places = |s: &Set| s.tracks[2].clips.iter().map(|c| (c.start, c.length)).collect::<Vec<_>>();
    let laid = places(&s);
    s.clip_mut(a).unwrap().notes.truncate(3);
    assert_eq!(left_behind(&s, a, &was, &others), others);
    match_to(&mut s, a, &others);
    assert!(left_behind(&s, a, &was, &others).is_empty() && places(&s) == laid);
    assert!(s.tracks[2].clips.iter().all(|c| c.notes.len() == 3));
}

#[test]
fn a_clip_fills_its_part() {
    let mut s = Set::demo();
    make_song(&mut s).unwrap();
    let (from, to, _) = parts(&s)[2].clone();
    assert_eq!((from, to), (64.0, 128.0));
    let t = s.add_track("Tune", Instrument::kit());
    let a = s.add_clip(t, from + 16.0, 8.0).unwrap();
    assert_eq!(fill_part(&mut s, a).as_deref(), Some("Main"));
    let c = s.clip(a).unwrap().1;
    assert_eq!((c.start, c.length, c.looped.unwrap().end), (80.0, 48.0, 8.0));
    assert!(to_fill(&s, a).is_none(), "it's full");
    // Up to what's next, if that's sooner.
    let b = s.add_clip(t, 0.0, 4.0).unwrap();
    s.add_clip(t, 12.0, 4.0).unwrap();
    fill_part(&mut s, b);
    assert_eq!(s.clip(b).unwrap().1.length, 12.0);
    // A song with no parts has none to fill.
    s.markers.clear();
    assert!(parts(&s).is_empty() && to_fill(&s, b).is_none());
}

/// What's played by hand is put where it was meant to be, whatever its rhythm; what's in time
/// already isn't touched.
#[test]
fn recorded_again_it_takes_the_others_place() {
    // At 120, two beats a second.
    let song = || {
        let mut s = Set { tempo: 120.0, looping: false, ..Set::default() };
        let t = s.add_track_of("Voice", crate::model::Kind::Audio, Instrument::kit());
        (s, t)
    };
    let clips = |s: &Set, t: u64| {
        let mut v: Vec<_> = s.track(t).unwrap().clips.iter().collect();
        v.sort_by(|a, b| a.start.total_cmp(&b.start));
        v.iter().map(|c| (c.start, c.length, c.audio.as_ref().unwrap().sound)).collect::<Vec<_>>()
    };
    // The same place again, and a third time.
    let (mut s, t) = song();
    lay_recording(&mut s, t, 1, 0.0, 8.0, 0.0);
    let b = lay_recording(&mut s, t, 2, 0.0, 8.0, 0.0).unwrap();
    assert_eq!(record_over(&mut s, b, |_| true), (1, 1));
    let c = lay_recording(&mut s, t, 3, 0.0, 8.0, 0.0).unwrap();
    assert_eq!(record_over(&mut s, c, |_| true), (1, 1));
    assert_eq!(clips(&s, t), [(0.0, 16.0, 3)]);
    let takes = s.clip(c).unwrap().1.takes.clone();
    let of: Vec<_> = takes.iter().map(|t| (t.name.as_str(), t.audio.as_ref().unwrap().sound)).collect();
    assert_eq!(of, [("Take 1", 1), ("Take 2", 2), ("Take 3", 3)]);
    use_take(&mut s, c, 0);
    assert_eq!(clips(&s, t), [(0.0, 16.0, 1)]);
    // A line in the middle: before and after are the first still, and its take's from that moment.
    let (mut s, t) = song();
    lay_recording(&mut s, t, 1, 0.0, 8.0, 0.0);
    let b = lay_recording(&mut s, t, 2, 4.0, 2.0, 0.0).unwrap();
    assert_eq!(record_over(&mut s, b, |_| true), (1, 1));
    assert_eq!(clips(&s, t), [(0.0, 4.0, 1), (4.0, 4.0, 2), (8.0, 8.0, 1)]);
    assert_eq!(s.clip(b).unwrap().1.takes[0].audio.as_ref().unwrap().offset, 2.0);
    // What was brought in to sing to stays, and so does what's silenced.
    for ours in [false, true] {
        let (mut s, t) = song();
        let a = lay_recording(&mut s, t, 1, 0.0, 8.0, 0.0).unwrap();
        s.clip_mut(a).unwrap().mute = ours;
        let b = lay_recording(&mut s, t, 2, 0.0, 8.0, 0.0).unwrap();
        assert_eq!(record_over(&mut s, b, |_| ours), (0, 0));
        assert_eq!(s.track(t).unwrap().clips.len(), 2);
    }
}

#[test]
fn a_short_beat_fills_the_loop() {
    let song = |looping: bool| {
        let mut s = Set { looping, loop_start: 0.0, loop_end: 16.0, ..Set::default() };
        let t = s.add_track("Drums", Instrument::kit());
        (s, t)
    };
    let long = |s: &Set, c: u64| s.clip(c).map(|(_, c)| (c.length, c.looped.map(|l| l.end))).unwrap();
    let (mut s, t) = song(true);
    let c = s.add_clip(t, 0.0, 8.0).unwrap();
    fill_loop(&mut s, c);
    assert_eq!(long(&s, c), (16.0, Some(8.0)));
    // Not if it doesn't go into it evenly, starts elsewhere, there's no loop, or something's there.
    for (looping, at, len, other) in
        [(true, 0.0, 12.0, None), (true, 4.0, 4.0, None), (false, 0.0, 8.0, None), (true, 0.0, 8.0, Some(12.0))]
    {
        let (mut s, t) = song(looping);
        if let Some(o) = other {
            s.add_clip(t, o, 4.0);
        }
        let c = s.add_clip(t, at, len).unwrap();
        fill_loop(&mut s, c);
        assert_eq!(long(&s, c), (len, None));
    }
}

#[test]
fn waiting_is_no_take() {
    let mut s = Set::default();
    let t = s.add_track("Keys", Instrument::prism(None));
    let played = |key: u8| vec![(1.0, Note { key, length: 0.5, ..Note::default() })];
    let mut takes = |passes: &[Vec<(f64, Note)>], cut: bool| {
        let c = add_takes(&mut s, t, passes, 0.0, 4.0, cut)?;
        let (_, c) = s.clip(c)?;
        Some((c.takes.iter().map(|t| t.name.clone()).collect::<Vec<_>>(), c.notes.first().map(|n| n.key)))
    };
    // A round to get ready, and then it's played, and stopped before the end of that.
    assert_eq!(takes(&[vec![], played(60)], true), Some((vec![], Some(60))));
    assert_eq!(takes(&[vec![], played(60)], false), Some((vec![], Some(60))));
    // A rest between two is no take either, and the whole one's what's heard.
    let names = |n: &[&str]| n.iter().map(|n| n.to_string()).collect::<Vec<_>>();
    let three = [vec![], played(60), vec![], played(62)];
    assert_eq!(takes(&three, true), Some((names(&["Take 1", "Take 2 (part)"]), Some(60))));
    assert_eq!(takes(&three, false), Some((names(&["Take 1", "Take 2"]), Some(62))));
    assert_eq!(takes(&[vec![], vec![]], false), None);
}

#[test]
fn early_for_the_end_is_the_start() {
    let at = |start: f64| Note { key: 60, start, length: 0.05, ..Note::default() };
    let mut s = Set::default();
    let t = s.add_track("Keys", Instrument::prism(None));
    let id = s.add_clip(t, 0.0, 4.0).unwrap();
    let c = s.clip_mut(id).unwrap();
    c.notes = [0.3, 1.05, 2.06, 3.94].map(at).to_vec();
    let new = in_time_over(c, &c.notes[1..], None).unwrap();
    assert_eq!(new.iter().map(|n| n.start).collect::<Vec<_>>(), [0.3, 1.0, 2.0, 0.0]);
    assert!(in_time_over(c, &c.notes[2..], None).is_none(), "two notes don't say");
    // Only a part going round, it's that part's.
    c.notes = [1.05, 2.06, 2.94].map(at).to_vec();
    let new = in_time_over(c, &c.notes, Some((1.0, 3.0))).unwrap();
    assert_eq!(new.iter().map(|n| n.start).collect::<Vec<_>>(), [1.0, 2.0, 1.0]);
}

#[test]
fn played_notes_are_put_in_time() {
    let clip = |at: &[f64]| Clip {
        id: 1,
        name: "Recorded".into(),
        start: 0.0,
        length: 4.0,
        notes: at.iter().map(|s| Note { key: 60, start: *s, length: 0.2, ..Default::default() }).collect(),
        looped: None,
        moved: vec![],
        carries: vec![],
        groove: None,
        audio: None,
        color: None,
        mute: false,
        takes: vec![],
        script: None,
        from_wish: false,
        live: false,
    };
    let sway = [0.06, -0.05, 0.04, 0.07, -0.04, -0.06, 0.05, 0.03, -0.07];
    let rhythms: [&[f64]; 6] = [
        &[0.0, 1.0, 2.0, 3.0],
        &[0.0, 0.5, 1.0, 1.5, 2.5, 3.0, 3.5],
        &[0.0, 0.75, 1.0, 1.25, 2.0, 2.75, 3.25],
        &[0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0, 4.0 / 3.0, 5.0 / 3.0, 2.0, 3.0],
        &[1.0, 1.0, 1.0, 2.5, 2.5, 2.5],
        // One quick note among slow ones.
        &[0.0, 0.5, 1.0, 1.5, 1.75, 2.0, 2.5, 3.0],
    ];
    for meant in rhythms {
        let played: Vec<f64> = meant.iter().zip(sway).map(|(m, s)| (m + s * 0.8f64).max(0.0)).collect();
        let new = in_time(&clip(&played)).unwrap_or_else(|| panic!("{meant:?}"));
        for (n, m) in new.iter().zip(meant) {
            assert!((n.start - m).abs() < 1e-6, "{meant:?}: {played:?} to {}", n.start);
        }
        assert!(in_time(&clip(meant)).is_none(), "{meant:?} is in time");
    }
    // Early for the bar after, it stays, or it'd not be heard.
    let new = in_time(&clip(&[0.1, 0.9, 2.1, 3.95])).unwrap();
    assert_eq!(new[3].start, 3.95);
    assert!(in_time(&clip(&[0.1, 1.1])).is_none(), "two notes don't say");
}

/// Bars taken out of the beginning of a part leave it its name; all of it, and that's gone too.
#[test]
fn a_part_keeps_its_name() {
    let mut s = Set::demo();
    make_song(&mut s).unwrap();
    let names = |s: &Set| s.markers.iter().map(|m| (m.name.clone(), m.beat / 4.0)).collect::<Vec<_>>();
    remove_bars(&mut s, 0.0, 4);
    assert_eq!(names(&s)[..2], [("Start".to_string(), 0.0), ("Build".to_string(), 4.0)]);
    // From the middle of one to the middle of the next: the second's begins where they meet.
    remove_bars(&mut s, 2.0 * 4.0, 4);
    assert_eq!(names(&s)[..3], [("Start".to_string(), 0.0), ("Build".into(), 2.0), ("Main".into(), 8.0)]);
    remove_bars(&mut s, 2.0 * 4.0, 6);
    assert_eq!(names(&s)[..2], [("Start".to_string(), 0.0), ("Main".to_string(), 2.0)]);
}

/// Backwards plays the piece that was there, not another part of the recording; twice is as it
/// was; and an older song's backwards clips play as they did.
#[test]
fn turned_round() {
    let mut s = Set { tempo: 120.0, ..Set::default() };
    let t = s.add_track_of("Audio", Kind::Audio, Instrument::kit());
    let c = s.add_clip(t, 0.0, 4.0).unwrap();
    s.clip_mut(c).unwrap().audio = Some(AudioPart { sound: 1, offset: 3.0, ..Default::default() });
    let was = s.clone();
    turn(&mut s, c);
    let p = s.clip(c).unwrap().1.audio.clone().unwrap();
    assert!(p.reverse && (p.offset - 5.0).abs() < 1e-9, "from where it ended: {}", p.offset);
    assert_eq!(Set::from_json(&s.to_json()).unwrap(), s);
    turn(&mut s, c);
    assert_eq!(s, was);
    // As it was written before: from the end of the sound.
    let mut v: serde_json::Value = serde_json::from_str(&s.to_json()).unwrap();
    let part = v["tracks"][0]["clips"][0]["audio"].as_object_mut().unwrap();
    part.insert("reverse".into(), true.into());
    part.insert("offset".into(), 1.0.into());
    let mut old = Set::from_json(&v.to_string()).unwrap();
    old.settle(|_| Some(10.0));
    let p = old.clip(c).unwrap().1.audio.clone().unwrap();
    assert!(p.reverse && !p.from_end && p.offset == 9.0, "{p:?}");
}

#[test]
fn split_audio_moves_the_offset() {
    let mut s = Set { tempo: 120.0, ..Set::default() };
    let t = s.add_track_of("Audio", Kind::Audio, Instrument::kit());
    let c = s.add_clip(t, 0.0, 8.0).unwrap();
    s.clip_mut(c).unwrap().audio = Some(AudioPart {
        sound: 1,
        offset: 0.5,
        gain: 0.0,
        fade_in: 1.0,
        fade_out: 1.0,
        reverse: false,
        warp: None,
        transpose: 0.0,
        ..Default::default()
    });
    let r = split(&mut s, c, 2.0).unwrap();
    let p = s.clip(r).unwrap().1.audio.clone().unwrap();
    assert!((p.offset - 1.5).abs() < 1e-9, "a second in: {}", p.offset);
    assert_eq!(p.fade_in, 0.0);
    assert_eq!(s.clip(c).unwrap().1.audio.as_ref().unwrap().fade_out, 0.0);
}

#[test]
fn trimming_keeps_notes_in_place() {
    let (mut s, _, c) = set_with_clip();
    trim(&mut s, c, 6.0, 6.0);
    let (_, x) = s.clip(c).unwrap();
    assert_eq!(x.notes.len(), 2);
    assert_eq!(x.notes[0].start, 1.0, "62 still at beat 7");
}

#[test]
fn trimming_keeps_takes_in_place() {
    let (mut s, _, c) = set_with_clip();
    let x = s.clip_mut(c).unwrap();
    let other = x.notes.iter().map(|n| Note { key: n.key + 1, ..n.clone() }).collect();
    let take = |name: &str, notes| Take { name: name.into(), notes, audio: None };
    x.takes = vec![take("Take 1", other), take("Take 2", x.notes.clone())];
    trim(&mut s, c, 6.0, 6.0);
    assert_eq!(s.clip(c).unwrap().1.playing(), Some(1), "still the one playing");
    let at = |s: &Set| s.clip(c).unwrap().1.notes.iter().map(|n| n.start).collect::<Vec<_>>();
    let was = at(&s);
    use_take(&mut s, c, 0);
    assert_eq!(at(&s), was);
}

#[test]
fn trimming_keeps_a_sound_in_place() {
    let mut s = Set::default();
    let t = s.add_track_of("V", Kind::Audio, Instrument::kit());
    let c = s.add_clip(t, 4.0, 4.0).unwrap();
    let part = |offset| AudioPart { sound: 1, offset, ..Default::default() };
    let take = |k, offset| Take { name: format!("Take {k}"), notes: vec![], audio: Some(part(offset)) };
    let x = s.clip_mut(c).unwrap();
    (x.audio, x.takes) = (Some(part(0.0)), vec![take(1, 0.0), take(2, 5.0)]);
    // 120 bpm: a beat is half a second. Later, then from before the sound begins, then back.
    for (start, want) in [(6.0, 1.0), (2.0, -1.0), (4.0, 0.0)] {
        trim(&mut s, c, start, 8.0 - start);
        let x = s.clip(c).unwrap().1;
        assert!((x.audio.as_ref().unwrap().offset - want).abs() < 1e-9, "from beat {start}");
        assert!((x.takes[1].audio.as_ref().unwrap().offset - 5.0 - want).abs() < 1e-9);
        assert_eq!(x.playing(), Some(0));
    }
}

#[test]
fn moves_across_tracks_of_the_right_kind() {
    let (mut s, a, c) = set_with_clip();
    let au = s.add_track_of("Audio", Kind::Audio, Instrument::kit());
    let b = s.add_track("B", Instrument::kit());
    let order = vec![a, au, b];
    let ids = move_clips(&mut s, &[c], 2.0, 1, &order, false);
    assert_eq!(s.clip(ids[0]).unwrap().0.id, a, "an audio track doesn't take notes");
    let ids = move_clips(&mut s, &ids, 0.0, 2, &order, false);
    assert_eq!(s.clip(ids[0]).unwrap().0.id, b);
    assert_eq!(s.clip(ids[0]).unwrap().1.start, 6.0);
    let copies = duplicate(&mut s, &ids);
    assert_eq!(s.clip(copies[0]).unwrap().1.start, 14.0);
    assert_eq!(s.track(b).unwrap().clips.len(), 2);
}

#[test]
fn clips_moved_together_stay_as_they_were() {
    let (mut s, a, c) = set_with_clip();
    let b = s.add_track("B", Instrument::kit());
    let d = s.add_clip(b, 8.0, 4.0).unwrap();
    // As far as the first of them can go, and no closer together.
    move_clips(&mut s, &[c, d], -6.0, -1, &[a, b], false);
    assert_eq!((s.clip(c).unwrap().1.start, s.clip(d).unwrap().1.start), (0.0, 4.0));
    assert_eq!((s.clip(c).unwrap().0.id, s.clip(d).unwrap().0.id), (a, b));
}

#[test]
fn a_cut_recording_stops_repeating_where_it_was() {
    let mut s = Set::default();
    let t = s.add_track_of("V", Kind::Audio, Instrument::kit());
    let c = s.add_clip(t, 0.0, 4.0).unwrap();
    s.clip_mut(c).unwrap().audio = Some(AudioPart { sound: 1, ..Default::default() });
    set_looping(&mut s, c, true);
    s.clip_mut(c).unwrap().length = 8.0;
    let r = split(&mut s, c, 6.0).unwrap();
    set_looping(&mut s, r, false);
    let x = s.clip(r).unwrap().1;
    // 120 bpm: beat 2 of it is a second in, and there are two beats left.
    assert_eq!((x.audio.as_ref().unwrap().offset, x.length), (1.0, 2.0));
}

#[test]
fn note_tools() {
    let mut n = vec![
        Note { key: 61, start: 0.3, length: 0.4, velocity: 0.5, ..Default::default() },
        Note { key: 66, start: 1.1, length: 1.0, velocity: 0.5, ..Default::default() },
    ];
    quantize(&mut n, 0.5, 1.0, false);
    assert_eq!((n[0].start, n[1].start), (0.5, 1.0));
    assert!((n[0].length - 0.2).abs() < 1e-9, "the end stays");
    let major = crate::ui::roll::SCALES[0].1;
    fit_scale(&mut n, 0, &major);
    assert_eq!((n[0].key, n[1].key), (60, 65));
    let c = chordify(&n[..1], &[0, 4, 7]);
    assert_eq!(c.iter().map(|x| x.key).collect::<Vec<_>>(), [60, 64, 67]);
    legato(&mut n, 4.0);
    assert_eq!(n[0].length, 0.5);
    assert_eq!(n[1].length, 3.0);
}

#[test]
fn recorded_notes_become_a_clip() {
    use crate::audio::RecNote;
    let ev = [
        RecNote { pass: 0, beat: 4.5, key: 60, velocity: 0.7, on: true, what: Default::default(), who: 0 },
        RecNote { pass: 0, beat: 5.0, key: 60, velocity: 0.0, on: false, what: Default::default(), who: 0 },
        RecNote { pass: 0, beat: 6.0, key: 64, velocity: 0.9, on: true, what: Default::default(), who: 0 },
    ];
    let notes = pair_notes(&ev, 7.0);
    assert_eq!(notes.len(), 2);
    let mut s = Set::default();
    let t = s.add_track("K", Instrument::kit());
    let c = add_recorded(&mut s, t, &notes).unwrap();
    let (_, x) = s.clip(c).unwrap();
    assert_eq!((x.start, x.length), (4.0, 4.0));
    assert_eq!(x.notes[0].start, 0.5);
    assert_eq!(x.notes[1].length, 1.0);
}

#[test]
fn takes_and_comping() {
    let mut s = Set::default();
    let t = s.add_track("A", Instrument::kit());
    let n = |k: u8, at: f64| (at, Note { key: k, start: 0.0, length: 0.5, velocity: 0.8, ..Default::default() });
    // Three times round a loop over beats 4-8.
    let passes = vec![vec![n(60, 4.0), n(61, 6.0)], vec![n(62, 4.0), n(63, 6.0)], vec![n(64, 4.0), n(65, 6.0)]];
    let c = add_takes(&mut s, t, &passes, 4.0, 8.0, false).unwrap();
    let clip = s.clip(c).unwrap().1.clone();
    assert_eq!(clip.takes.len(), 3);
    assert_eq!(clip.notes.iter().map(|n| n.key).collect::<Vec<_>>(), vec![64, 65], "the last plays");
    use_take(&mut s, c, 0);
    assert_eq!(s.clip(c).unwrap().1.notes[0].key, 60);
    // The second half from take 2.
    let part = comp(&mut s, c, 1, 6.0, 8.0).unwrap();
    let (_, p) = s.clip(part).unwrap();
    assert_eq!((p.start, p.length), (6.0, 2.0));
    assert_eq!(p.notes.iter().map(|n| (n.key, n.start)).collect::<Vec<_>>(), vec![(63, 0.0)]);
    assert_eq!(p.takes[0].notes[0].key, 61, "takes cut with it");
    let (_, l) = s.clip(c).unwrap();
    assert_eq!(l.notes.iter().map(|n| n.key).collect::<Vec<_>>(), vec![60]);

    // Audio takes: a comp moves into the sound by as much as the part is into the clip.
    let mut s = Set::default();
    let at = s.add_track_of("V", Kind::Audio, Instrument::kit());
    let c = s.add_clip(at, 0.0, 4.0).unwrap();
    let part = |o: f64| AudioPart {
        sound: 1,
        offset: o,
        gain: 0.0,
        fade_in: 0.0,
        fade_out: 0.0,
        reverse: false,
        warp: None,
        transpose: 0.0,
        ..Default::default()
    };
    let cl = s.clip_mut(c).unwrap();
    cl.takes = (0..2)
        .map(|k| Take { name: format!("Take {}", k + 1), notes: vec![], audio: Some(part(k as f64 * 2.0)) })
        .collect();
    cl.audio = Some(part(2.0));
    let p = comp(&mut s, c, 0, 2.0, 4.0).unwrap();
    // 120 bpm: beat 2 is a second in.
    let a = s.clip(p).unwrap().1.audio.clone().unwrap();
    assert!((a.offset - 1.0).abs() < 1e-9, "{}", a.offset);
}

#[test]
fn slicing() {
    // Hits at 0.5, 1.0 and 1.5 s, quiet between.
    let rate = 48000.0;
    let mut a = vec![0.0f32; 2 * 96000];
    for t in [0.5, 1.0, 1.5] {
        let at = (t * rate) as usize;
        for i in 0..4800 {
            let v = 0.8 * (-(i as f32) / 800.0).exp() * if i % 40 < 20 { 1.0 } else { -1.0 };
            a[2 * (at + i)] = v;
            a[2 * (at + i) + 1] = v;
        }
    }
    let on = onsets(&a, rate);
    assert_eq!(on.len(), 3, "{on:?}");
    for (x, want) in on.iter().zip([0.5, 1.0, 1.5]) {
        assert!((x - want).abs() < 0.015, "{x} vs {want}");
    }
    let (mut s, _, c) = set_with_clip();
    let pieces = slice(&mut s, c, &[6.0, 8.0, 10.0]);
    assert_eq!(pieces.len(), 4);
    assert_eq!(pieces[0], c);
    let starts: Vec<f64> = pieces.iter().map(|p| s.clip(*p).unwrap().1.start).collect();
    assert_eq!(starts, vec![4.0, 6.0, 8.0, 10.0]);
}

/// Groups are folders: what's dragged among a group's tracks is in it, and a group takes its own along.
#[test]
fn groups_are_like_folders() {
    let mut s = Set::default();
    let mut add = |n: &str, k| s.add_track_of(n, k, Instrument::kit());
    let (a, g, b, c, d) = (
        add("a", Kind::Instrument),
        add("g", Kind::Group),
        add("b", Kind::Instrument),
        add("c", Kind::Instrument),
        add("d", Kind::Instrument),
    );
    let fx = add("fx", Kind::Return);
    assert!(put_in_group(&mut s, b, Some(g)) && put_in_group(&mut s, c, Some(g)));
    let master = s.master.id;
    // As it's listed: what's in the group in brackets.
    let list = |s: &Set| {
        let one = |t: &Track| if t.output.is_some() { format!("({})", t.name) } else { t.name.clone() };
        s.tracks.iter().map(one).collect::<Vec<_>>().join(" ")
    };
    assert_eq!(list(&s), "a g (b) (c) d fx");
    // Down over the group: into it, along it, and out again.
    for (over, then) in
        [(g, "g (a) (b) (c) d fx"), (b, "g (b) (a) (c) d fx"), (c, "g (b) (c) (a) d fx"), (d, "g (b) (c) d a fx")]
    {
        assert!(move_track(&mut s, a, over));
        assert_eq!(list(&s), then);
    }
    // And back up
    for (over, then) in
        [(d, "g (b) (c) a d fx"), (c, "g (b) (a) (c) d fx"), (b, "g (a) (b) (c) d fx"), (g, "a g (b) (c) d fx")]
    {
        assert!(move_track(&mut s, a, over));
        assert_eq!(list(&s), then);
    }
    // The group, with its own; not into itself; nor among the shared effects.
    assert!(move_track(&mut s, g, d));
    assert_eq!(list(&s), "a d g (b) (c) fx");
    assert!(!move_track(&mut s, g, b) && !move_track(&mut s, g, fx) && !put_in_group(&mut s, g, Some(g)));
    // The last thing there is, out by way of the master.
    assert!(move_track(&mut s, c, master));
    assert_eq!(list(&s), "a d g (b) c fx");
    assert!(!move_track(&mut s, c, master), "it's there already");
    // Folded, it's gone past.
    s.track_mut(g).unwrap().folded = true;
    assert!(move_track(&mut s, d, g));
    assert_eq!(list(&s), "a g (b) d c fx");
    // Out by the list, it's beside it.
    assert!(put_in_group(&mut s, b, None) && !put_in_group(&mut s, b, None));
    assert_eq!(list(&s), "a g b d c fx");
}

/// A group's copy has copies of all that's in it, by names of their own.
#[test]
fn a_group_is_copied_whole() {
    let mut s = Set::demo();
    let (pad, bass) = (s.tracks[0].id, s.tracks[1].id);
    let g = s.add_track_of("Band", Kind::Group, Instrument::kit());
    assert!(put_in_group(&mut s, pad, Some(g)) && put_in_group(&mut s, bass, Some(g)));
    let n = duplicate_track(&mut s, g).unwrap();
    let names: Vec<_> = s.tracks.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["Drums", "Keys", "Band", "Pad", "Bass", "Band 2", "Pad 2", "Bass 2"]);
    assert_eq!(s.children(n).map(|t| t.name.as_str()).collect::<Vec<_>>(), ["Pad 2", "Bass 2"]);
    assert_eq!(s.children(g).count(), 2);
    assert_eq!(s.tracks[6].clips.len(), s.tracks[3].clips.len());
    let mut ids: Vec<u64> = s.tracks.iter().flat_map(|t| t.clips.iter().map(|c| c.id).chain([t.id])).collect();
    let all = ids.len();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), all);
}

/// A track's layers go where it goes, and nothing comes between them.
#[test]
fn layers_stay_with_their_track() {
    let mut s = Set::demo();
    let (pad, bass, drums, keys) = (s.tracks[0].id, s.tracks[1].id, s.tracks[2].id, s.tracks[3].id);
    let hears = crate::model::Hears::all_of(bass);
    let a = s.add_layer(bass, "a", Instrument::kit(), hears).unwrap();
    let b = s.add_layer(bass, "b", Instrument::kit(), hears).unwrap();
    let list = |s: &Set| s.tracks.iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join(" ");
    assert_eq!(list(&s), "Pad Bass a b Drums Keys");
    assert!(move_track(&mut s, bass, drums));
    assert_eq!(list(&s), "Pad Drums Bass a b Keys");
    // Past all of them, down and up.
    assert!(move_track(&mut s, drums, bass));
    assert_eq!(list(&s), "Pad Bass a b Drums Keys");
    assert!(move_track(&mut s, drums, b));
    assert_eq!(list(&s), "Pad Drums Bass a b Keys");
    // A layer, among the layers only.
    assert!(move_track(&mut s, b, a) && !move_track(&mut s, b, bass) && !move_track(&mut s, a, keys));
    assert_eq!(list(&s), "Pad Drums Bass b a Keys");
    // Into a group together, and copied together.
    let g = s.add_track_of("G", Kind::Group, Instrument::kit());
    assert!(put_in_group(&mut s, bass, Some(g)) && !put_in_group(&mut s, a, None));
    assert_eq!(list(&s), "Pad Drums Keys G Bass b a");
    assert!(s.tracks[4..].iter().all(|t| t.output == Some(g)));
    let n = duplicate_track(&mut s, bass).unwrap();
    assert_eq!(list(&s), "Pad Drums Keys G Bass b a Bass 2 b 2 a 2");
    assert_eq!((s.layers(n).count(), s.layers(bass).count()), (2, 2));
    let _ = pad;
}

/// A song from before is put in order as it's opened, and one that is isn't touched.
#[test]
fn older_songs_are_put_in_order() {
    let list = |s: &Set| s.tracks.iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join(" / ");
    let mut s = Set::demo();
    let ids: Vec<u64> = s.tracks.iter().map(|t| t.id).collect();
    let g = s.add_track_of("G", Kind::Group, Instrument::kit());
    let fx = s.add_track_of("Reverb", Kind::Return, Instrument::kit());
    // A group under what's in it, and a layer made of the reverb.
    s.track_mut(ids[0]).unwrap().output = Some(g);
    s.track_mut(ids[2]).unwrap().output = Some(g);
    let l = s.add_track("Bass layer 1", Instrument::kit());
    let hears = crate::model::Hears::all_of(ids[1]);
    s.track_mut(fx).unwrap().hears = Some(hears);
    let t = s.tracks.iter().position(|t| t.id == fx).unwrap();
    let t = s.tracks.remove(t);
    s.tracks.insert(2, t);
    assert_eq!(list(&s), "Pad / Bass / Reverb / Drums / Keys / G / Bass layer 1");
    let s = Set::from_json(&s.to_json()).unwrap();
    assert_eq!(list(&s), "Bass / Bass layer 1 / Keys / G / Pad / Drums / Reverb");
    assert!(s.track(fx).unwrap().hears.is_none() && s.track(l).unwrap().hears == Some(hears));
    assert_eq!(Set::from_json(&s.to_json()).unwrap(), s, "in order already");
    // In itself, in two that are in each other, and in what isn't there.
    let mut s = Set::default();
    let (a, b) =
        (s.add_track_of("a", Kind::Group, Instrument::kit()), s.add_track_of("b", Kind::Group, Instrument::kit()));
    let c = s.add_track("c", Instrument::kit());
    s.tracks[0].output = Some(b);
    s.tracks[1].output = Some(a);
    s.tracks[2].output = Some(999);
    tidy(&mut s);
    assert!(s.tracks.len() == 3 && s.track(c).unwrap().output.is_none());
    assert!(s.tracks.iter().all(|t| s.up_from(t.id).count() < 60));
}
