// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Arrange: clips on the timeline, the ruler and the parts.

use super::*;

#[test]
fn transport_and_tracks() {
    let mut app = App::new(Set::demo(), None, false);
    drive(&mut app, |ui| {
        click(ui, LOOP);
    });
    assert!(!app.set.looping);
    drive(&mut app, |ui| {
        click(ui, METRONOME);
    });
    assert!(app.set.metronome);
    drive(&mut app, |ui| {
        ui.click("+").unwrap();
    });
    assert_eq!(app.set.tempo, 113.0);
    drive(&mut app, |ui| {
        ui.click("Play").unwrap();
    });
    assert!(!app.playing, "there's nothing here to play through");
    app.playing = true;
    drive(&mut app, |ui| {
        ui.click("Pause").unwrap();
    });
    assert!(!app.playing);
    let m = drive(&mut app, |ui| {
        ui.click("Mute").unwrap();
    });
    assert!(matches!(m[..], [Message::Mute(_)]));
    assert!(app.set.tracks[0].mute);
    drive(&mut app, |ui| {
        assert!(ui.find("Group").is_err(), "not till it's asked for");
        ui.click("More…").unwrap();
    });
    drive(&mut app, |ui| {
        ui.click("Group").unwrap();
    });
    let g = app.set.tracks.iter().find(|t| t.kind == Kind::Group).expect("a group");
    assert!(app.set.tracks[0].id == g.id && app.set.tracks[1].output == Some(g.id), "it took the selected track in");
    for _ in 0..5 {
        let _ = app.update(Message::Undo);
    }
    assert_eq!(app.set, Set::demo());
}

#[test]
fn clips_on_the_timeline() {
    let mut app = App::new(Set::demo(), None, false);
    let bass = app.set.tracks[1].id;
    // Double-click an empty stretch of the bass lane: a two-bar clip at bar 5, opened.
    let p = Point::new(beat_x(&app, 17.5), row_y(1));
    drive(&mut app, |ui| {
        press(ui, p);
        release(ui, p);
        press(ui, p);
        release(ui, p);
    });
    let (t, c) = app.set.clip(app.open.expect("opened")).unwrap();
    assert_eq!((t.id, c.start, c.length), (bass, 16.0, 8.0));
    let made = c.id;
    // Drag it two bars right and down onto the drums.
    let (from, to) = (Point::new(beat_x(&app, 18.0), row_y(1)), Point::new(beat_x(&app, 26.0), row_y(2)));
    drive(&mut app, |ui| drag(ui, from, to));
    let (t, c) = app.set.clip(made).unwrap();
    assert_eq!((t.name.as_str(), c.start), ("Drums", 24.0));
    // Trim its right edge to three bars.
    let (a, b) = (Point::new(beat_x(&app, 32.0) - 3.0, row_y(2)), Point::new(beat_x(&app, 36.0), row_y(2)));
    drive(&mut app, |ui| drag(ui, a, b));
    assert_eq!(app.set.clip(made).unwrap().1.length, 12.0);
    // Split at the playhead, then join.
    let _ = app.update(Message::Seek(28.0));
    let _ = app.update(Message::Split);
    assert!(app.selected.len() == 1 && app.selected != [made], "the part after the cut");
    let _ = app.update(Message::ToggleClip(made));
    let _ = app.update(Message::Join);
    assert_eq!(app.set.clip(made).unwrap().1.length, 12.0);
    // The ruler: a click moves the playhead, a drag sets the loop.
    let ry = TOP - 14.0;
    let at = Point::new(beat_x(&app, 6.0), ry);
    drive(&mut app, |ui| {
        press(ui, at);
        release(ui, at);
    });
    assert_eq!(app.playhead, 6.0);
    let (a, b) = (Point::new(beat_x(&app, 4.0), ry), Point::new(beat_x(&app, 12.0), ry));
    drive(&mut app, |ui| drag(ui, a, b));
    assert_eq!((app.set.loop_start, app.set.loop_end), (4.0, 12.0));
    // Box-select everything in bars 1-2 of the first two tracks.
    let (a, b) = (Point::new(beat_x(&app, 17.0), row_y(0) - 30.0), Point::new(beat_x(&app, 6.0), row_y(1)));
    drive(&mut app, |ui| drag(ui, a, b));
    assert_eq!(app.selected.len(), 2);
    // Copy and paste at bar 9.
    let _ = app.update(Message::Copy);
    let _ = app.update(Message::Seek(32.0));
    let _ = app.update(Message::SelectTrack(app.set.tracks[0].id));
    let _ = app.update(Message::Paste);
    assert_eq!(app.selected.len(), 2);
    assert!(app.selected.iter().all(|c| app.set.clip(*c).unwrap().1.start == 32.0));
    shot(&app, "arranged");
}

#[test]
fn automation_lanes() {
    let mut app = App::new(Set::demo(), None, false);
    let pad = app.set.tracks[0].id;
    let _ = app.update(Message::ShowLane(pad, "Volume".into()));
    // The volume lane sits under the pad's row: click in it to add a point.
    let y = TOP + timeline::ROW + timeline::LANE / 2.0;
    let p = Point::new(beat_x(&app, 8.0), y);
    drive(&mut app, |ui| {
        press(ui, p);
        release(ui, p);
    });
    let lane = app.set.tracks[0].lane(&Target::Volume).expect("a lane");
    assert_eq!(lane.points.len(), 1);
    assert_eq!(lane.points[0].beat, 8.0);
    let _ = app.update(Message::AddPoint { track: pad, target: Target::Volume, beat: 0.0, value: -30.0 });
    shot(&app, "automation");
    let _ = app.update(Message::ShowLane(pad, "Pan".into()));
    let _ = app.update(Message::LaneShape(pad, Target::Pan, 0));
    let lane = app.set.tracks[0].lane(&Target::Pan).expect("a pan lane");
    assert!(lane.points.len() > 30, "{}", lane.points.len());
    let max = lane.points.iter().map(|p| p.value).fold(f32::MIN, f32::max);
    assert!(max > 0.0 && max <= 1.0);
    shot(&app, "automation-shape");
}

/// The ruler's own menu: bars in, out and again; and a tempo that slides.
#[test]
fn bars_and_tempo_from_the_ruler() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::ShowHome);
    let _ = app.update(Message::ShowHome);
    app.home = false;
    app.set.looping = false;
    let long = app.set.length();
    let p = Point::new(beat_x(&app, 5.0), 66.0);
    drive(&mut app, |ui| right_click(ui, p));
    assert!(app.menu.is_some());
    shot(&app, "menu-ruler");
    drive(&mut app, |ui| {
        ui.click("Put an empty bar before it").unwrap();
    });
    assert_eq!((app.set.length(), app.menu.is_none()), (long + 4.0, true));
    let _ = app.update(Message::Undo);
    let _ = app.update(Message::Seek(8.0));
    let _ = app.update(Message::AddTempo);
    let _ = app.update(Message::TempoAt(0, "3".into(), "160".into()));
    let _ = app.update(Message::TempoSmooth(0));
    let _ = app.update(Message::SetTab(Tab::Song));
    assert!(app.set.tempo_changes[0].smooth && prismo_daw::time::sliding(&app.set, 4.0));
    // And a line that bends.
    let t = app.set.tracks[0].id;
    let target = prismo_daw::model::Target::Volume;
    let _ = app.update(Message::ShowLane(t, "Volume".into()));
    for (beat, value) in [(0.0, -50.0), (8.0, 0.0), (16.0, -50.0)] {
        let _ = app.update(Message::AddPoint { track: t, target: target.clone(), beat, value });
    }
    let _ = app.update(Message::BendPoint { track: t, target: target.clone(), index: 0, bend: -0.6 });
    let _ = app.update(Message::BendPoint { track: t, target: target.clone(), index: 1, bend: 0.4 });
    shot(&app, "bent");
    let at = |app: &App| app.set.tracks[0].lane(&target).unwrap().at(4.0).unwrap();
    assert!(at(&app) > -10.0, "{}", at(&app));
}

/// A clip moves its track's volume; a clip becomes audio; a group's tracks are edited as one.
#[test]
fn clips_that_carry_turn_to_audio_and_go_together() {
    use prismo_daw::model::{Point as At, Target};
    let mut app = App::new(Set::demo(), None, false);
    let (bass, keys) = (app.set.tracks[1].clone(), app.set.tracks[3].id);
    let clip = bass.clips[0].id;
    let _ = app.update(Message::OpenClip(clip));
    let _ = app.update(Message::Carry(Target::Volume));
    shot(&app, "carry-empty");
    let line = [(0.0, 0.9), (4.0, 0.2), (8.0, 0.9)].map(|(beat, value)| At { beat, value, bend: 0.0 });
    let _ = app.update(Message::DrawUnder(line.to_vec()));
    assert_eq!(app.set.clip(clip).unwrap().1.carries.len(), 1);
    shot(&app, "carry");
    // Into audio: beneath it, as long, and the notes muted.
    let dir = std::env::temp_dir().join("prismo-to-audio");
    app.path = Some(dir.join("song.prismo"));
    let mix = |app: &App| {
        let x = prismo_daw::audio::bounce(&app.set, &app.pool, app.rate, 0.0);
        x[..96000 * 4]
            .chunks(24000)
            .map(|c| (c.iter().map(|v| v * v).sum::<f32>() / 24000.0).sqrt())
            .collect::<Vec<_>>()
    };
    let was = mix(&app);
    let _ = app.update(Message::ToAudio(clip));
    for (a, b) in was.iter().zip(mix(&app)) {
        assert!((a - b).abs() < 0.12 * a, "it sounds as it did: {a} {b}");
    }
    let made = app.set.tracks.iter().position(|t| t.name == format!("{} audio", bass.name)).unwrap();
    assert_eq!(made, 2);
    let new = app.set.tracks[made].clips[0].clone();
    assert!(new.audio.is_some() && new.start == bass.clips[0].start && new.length >= bass.clips[0].length);
    assert!(app.set.clip(clip).unwrap().1.mute);
    let sound = app.pool.sounds[&new.audio.as_ref().unwrap().sound].clone();
    let peak = |a: usize, b: usize| sound.data[2 * a..2 * b].iter().fold(0f32, |m, v| m.max(v.abs()));
    assert!(peak(0, 48000) > 0.01);
    shot(&app, "to-audio");
    // Turning that into one piece again leaves it where it is, sounding the same.
    let _ = app.update(Message::ToAudio(new.id));
    let again = app.set.clip(new.id).unwrap().1.clone();
    assert_eq!((again.start, again.length), (new.start, new.length));
    let other = app.pool.sounds[&again.audio.as_ref().unwrap().sound].clone();
    for i in (10000..90000).step_by(997) {
        assert!((other.data[2 * i] - sound.data[2 * i]).abs() < 1e-3, "{i}");
    }
    let _ = std::fs::remove_dir_all(&dir);

    // Two tracks in a group, edited as one.
    let group = app.set.add_track_of("Band", Kind::Group, Instrument::kit());
    let ids = [app.set.tracks[0].id, keys];
    for t in ids {
        app.set.track_mut(t).unwrap().output = Some(group);
        app.set.track_mut(t).unwrap().clips.truncate(1);
        let c = app.set.track_mut(t).unwrap().clips.first_mut().unwrap();
        (c.start, c.length) = (0.0, 8.0);
    }
    let clips = |app: &App| {
        ids.map(|t| app.set.track(t).unwrap().clips.iter().map(|c| (c.start, c.length)).collect::<Vec<_>>())
    };
    let first = app.set.track(ids[0]).unwrap().clips[0].id;
    let _ = app.update(Message::Together(group));
    let _ = app.update(Message::SelectClip(Some(first)));
    assert_eq!(app.selected.len(), 2);
    let _ = app.update(Message::MoveClips { by: 4.0, rows: 0, copy: false });
    let _ = app.update(Message::TrimClip { clip: first, left: false, start: 4.0, length: 4.0 });
    assert_eq!(clips(&app), [vec![(4.0, 4.0)], vec![(4.0, 4.0)]]);
    let _ = app.update(Message::Seek(6.0));
    let _ = app.update(Message::SelectClip(Some(first)));
    let _ = app.update(Message::Split);
    assert_eq!(clips(&app).map(|c| c.len()), [2, 2]);
    // Chosen beside what's after the cut, and let go of again: both of them, each time.
    let _ = app.update(Message::ToggleClip(first));
    assert_eq!(app.selected.len(), 4);
    let _ = app.update(Message::ToggleClip(first));
    assert_eq!(app.selected.iter().filter(|c| app.set.clip(**c).unwrap().1.start == 4.0).count(), 0);
}

/// Two clips open at once: the other's notes show behind, a click on one goes to it, and what's
/// done to all the notes is done to both.
#[test]
fn several_clips_at_once() {
    let mut app = App::new(Set::demo(), None, false);
    let (pad, bass) = (app.set.tracks[0].clips[0].id, app.set.tracks[1].clips[0].id);
    let keys = |app: &App, c: u64| app.set.clip(c).unwrap().1.notes.iter().map(|n| n.key).collect::<Vec<_>>();
    let was = (keys(&app, pad), keys(&app, bass));
    let _ = app.update(Message::SelectClip(Some(pad)));
    let _ = app.update(Message::ToggleClip(bass));
    let _ = app.update(Message::OpenClip(pad));
    assert_eq!(app.selected.len(), 2, "opening one keeps them all chosen");
    app.top = 62;
    shot(&app, "clips-together");
    let _ = app.update(Message::Transpose(12));
    assert!(keys(&app, pad).iter().zip(&was.0).all(|(a, b)| *a == b + 12));
    assert!(keys(&app, bass).iter().zip(&was.1).all(|(a, b)| *a == b + 12));
    let _ = app.update(Message::Undo);
    // A click on one of the bass's notes: it's the one that's edited now, and the pad shows behind.
    let n = app.set.clip(bass).unwrap().1.notes.iter().find(|n| n.start >= 1.0).unwrap().clone();
    app.top = n.key + 4;
    let wide = 1480.0 - prismo_daw::ui::roll::KEYS;
    let x = prismo_daw::ui::roll::KEYS + ((n.start + 0.05) / 16.0) as f32 * wide;
    let p = Point::new(x, PANEL_TOP + 32.0 + 4.5 * prismo_daw::ui::roll::NOTE_ROW);
    drive(&mut app, |ui| click(ui, p));
    assert_eq!((app.open, app.selected.len()), (Some(bass), 2));
    assert_eq!((keys(&app, pad), keys(&app, bass)), was, "it adds nothing");
    // Or by its name, wherever its notes are.
    drive(&mut app, |ui| {
        ui.click("Chords").unwrap();
    });
    assert_eq!((app.open, app.selected.len()), (Some(pad), 2));
    // One clip chosen by itself is by itself again.
    let _ = app.update(Message::SelectClip(Some(pad)));
    let _ = app.update(Message::OpenClip(pad));
    let _ = app.update(Message::Transpose(12));
    assert_eq!(keys(&app, bass), was.1);
}

#[test]
fn clips_repeat() {
    let mut app = App::new(Set::demo(), None, false);
    let clip = app.set.tracks[1].clips[0].id;
    let _ = app.update(Message::OpenClip(clip));
    drive(&mut app, |ui| {
        ui.click("Repeat").unwrap();
    });
    let l = app.set.clip(clip).unwrap().1.looped.unwrap();
    assert_eq!((l.start, l.end), (0.0, 16.0));
    // Shorter round, longer on the timeline.
    let _ = app.update(Message::ClipBars(-2));
    let _ = app.update(Message::TrimClip { clip, left: false, start: 0.0, length: 28.0 });
    let c = app.set.clip(clip).unwrap().1;
    assert_eq!((c.looped.unwrap().end, c.length), (8.0, 28.0));
    shot(&app, "repeat");
    // The end of the bar over the notes, pulled in.
    let y = PANEL_TOP + 40.0;
    drive(&mut app, |ui| drag(ui, Point::new(1470.0, y), Point::new(770.0, y)));
    let l = app.set.clip(clip).unwrap().1.looped.unwrap();
    assert!((l.end - 4.0).abs() < 0.6, "{l:?}");
}

/// A click on a track's name that's over at once: the button's up before the name could be let go of. The track
/// isn't carried off by wherever the mouse goes next.
#[test]
fn a_quick_click_carries_nothing() {
    let mut app = App::new(Set::demo(), None, false);
    let order = |app: &App| app.set.tracks.iter().map(|t| t.id).collect::<Vec<_>>();
    let was = order(&app);
    let _ = app.update(Message::TrackHold(was[0]));
    let _ = app.update(Message::ButtonUp);
    let _ = app.update(Message::TrackOver(was[2]));
    assert_eq!(order(&app), was);
    // Held on to, it's carried, and one Undo has it back.
    let _ = app.update(Message::TrackHold(was[0]));
    let _ = app.update(Message::TrackOver(was[2]));
    let _ = app.update(Message::ButtonUp);
    assert_ne!(order(&app), was);
    let now = order(&app);
    let _ = app.update(Message::TrackOver(was[3]));
    assert_eq!(order(&app), now);
    let _ = app.update(Message::Undo);
    assert_eq!(order(&app), was);
}

#[test]
fn going_round_shows_where() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SetTab(Tab::Devices));
    app.round.on = true;
    let at = prismo_daw::ui::say::Node {
        key: 5,
        role: prismo_daw::ui::say::Role::Slider,
        name: "Volume".into(),
        about: String::new(),
        value: "-7.0 decibels".into(),
        on: None,
        off: false,
        range: Some((-60.0, 6.0, -7.0)),
        bounds: iced::Rectangle::new(Point::new(10.0, 226.0), iced::Size::new(160.0, 18.0)),
        scrolls: vec![],
        group: None,
        typing: false,
    };
    let _ = app.update(Message::Seen(vec![at]));
    app.round.at = Some(5);
    shot(&app, "round");
}

/// While a clip's dragged, where it would start is said; and if that's out of step, so is what to do.
#[test]
fn a_dragged_clip_says_where() {
    let mut app = App::new(Set::demo(), None, false);
    let keys = app.set.tracks[3].clips[0].id;
    let _ = app.update(Message::SelectClip(Some(keys)));
    let start = app.set.clip(keys).unwrap().1.start;
    assert_eq!(start % 4.0, 0.0);
    let at = |app: &App, b: f64| Point::new(beat_x(app, b), row_y(3));
    let (from, to) = (at(&app, start + 2.0), at(&app, start + 11.0));
    drag_seen(&mut app, from, to, "dragged-off");
    assert_eq!(app.set.clip(keys).unwrap().1.start, start + 9.0);
    assert!(app.status.starts_with("It starts at beat 2 of bar"), "{}", app.status);
    // Back in step there's nothing to say.
    let (a, b) = (at(&app, start + 11.0), at(&app, start + 10.0));
    app.status.clear();
    drag_seen(&mut app, a, b, "dragged-on");
    assert_eq!((app.set.clip(keys).unwrap().1.start, app.status.as_str()), (start + 8.0, ""));
    // Stretched, it's how long it is.
    let edge = Point::new(beat_x(&app, start + 16.0) - 3.0, row_y(3));
    let to = at(&app, start + 18.0);
    drag_seen(&mut app, edge, to, "stretched");
    let c = app.set.clip(keys).unwrap().1;
    assert_eq!((c.start, c.length), (start + 8.0, 10.0));
    let long = |a, b| timeline::how_long(&app.set, a, b);
    assert_eq!(long(16.0, 10.0), "2 bars and 2 beats long");
    assert_eq!(
        (long(0.0, 4.0), long(0.0, 1.0), long(0.0, 5.5)),
        ("1 bar long".into(), "1 beat long".into(), "1 bar and 1.5 beats long".into())
    );
}

/// A clip made longer is filled by Repeat with what was in it, not with that and the silence after.
#[test]
fn repeat_fills_whats_stretched() {
    let mut app = App::new(Set::demo(), None, false);
    let c = app.set.tracks[2].clips[0].clone();
    let _ = app.update(Message::OpenClip(c.id));
    let heard = |app: &App| app.set.clip(c.id).unwrap().1.written_out().notes.len();
    // A little, a little more, and by a button.
    for length in [c.length + 4.0, c.length * 2.0 - 4.0] {
        let _ = app.update(Message::TrimClip { clip: c.id, left: false, start: c.start, length });
        assert!(app.status.starts_with("The new part's empty"), "{}", app.status);
    }
    let _ = app.update(Message::ClipBars(1));
    assert_eq!((app.set.clip(c.id).unwrap().1.length, heard(&app)), (c.length * 2.0, c.notes.len()));
    let long = app.set.clone();
    drive(&mut app, |ui| drop(ui.click("Repeat").unwrap()));
    assert_eq!(heard(&app), c.notes.len() * 2);
    let _ = app.update(Message::Undo);
    assert_eq!(app.set, long);
    // Cut back to what it was, or shorter, there's nothing to fill.
    app.status.clear();
    let _ = app.update(Message::TrimClip { clip: c.id, left: false, start: c.start, length: c.length });
    assert_eq!(app.status, "");
    let _ = app.update(Message::ClipLoop);
    assert_eq!(app.set.clip(c.id).unwrap().1.looped.unwrap().end, c.length);
}

/// A song goes over to three beats in a bar: what's come ready-made with it, and what's added after is
/// a waltz. What's been changed by hand is left alone, and that's said.
#[test]
fn a_waltz() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("beat".into()));
    let bass = app.set.tracks[1].id;
    let _ = app.update(Message::ReadyMade(bass));
    let four = app.set.clone();
    drive(&mut app, |ui| drop(ui.click("4/4").unwrap()));
    assert_eq!(app.tab, Tab::Song);
    let _ = app.update(Message::BeatsPerBar(3));
    assert!(app.status.contains("made to fit"), "{}", app.status);
    assert_eq!((app.set.loop_end, app.set.length()), (12.0, 12.0));
    for t in &app.set.tracks[..2] {
        assert_eq!((t.clips[0].start, t.clips[0].length), (0.0, 12.0));
    }
    // The bass changes with the bar.
    let line = &app.set.tracks[1].clips[0].notes;
    assert!(line[..6].iter().all(|n| n.key == line[0].key) && line[6].start == 3.0 && line[6].key != line[0].key);
    let _ = app.update(Message::ReadyMade(app.set.tracks[2].id));
    let c = &app.set.tracks[2].clips[0];
    assert_eq!((c.name.as_str(), c.length), ("Waltz chords", 12.0));
    let _ = app.update(Message::AnotherOne);
    assert_eq!(app.set.tracks[2].clips[0].name, "Held chords");
    // And back
    let _ = app.update(Message::Undo);
    let _ = app.update(Message::Undo);
    let _ = app.update(Message::BeatsPerBar(4));
    assert_eq!(app.set, four);
    // One of its notes moved: it's as they made it now.
    let c = app.set.tracks[1].clips[0].id;
    let _ = app.update(Message::OpenClip(c));
    let _ = app.update(Message::SelectNotes(vec![0]));
    let _ = app.update(Message::Transpose(1));
    let _ = app.update(Message::BeatsPerBar(3));
    assert!(app.status.contains("may not line up"), "{}", app.status);
    assert_eq!(app.set.tracks[1].clips[0].length, 16.0);
}

/// A recording made longer than it is can be filled by Repeat, as notes can.
#[test]
fn repeat_fills_a_recording() {
    use prismo_daw::pool::Audio;
    let mut app = App::new(Set::default(), None, false);
    // Two seconds: four beats.
    let x: Vec<f32> = (0..96000 * 2).map(|i| (i as f32 * 0.02).sin() * 0.3).collect();
    let _ = app.update(Message::AudioLoaded(vec![("a.wav".into(), Ok(std::sync::Arc::new(Audio::new(x))))]));
    let c = app.set.tracks[0].clips[0].clone();
    assert!((c.length - 4.0).abs() < 0.01, "{}", c.length);
    // Cut short, and drawn out to where it was, there's nothing empty about it.
    for length in [2.0, 4.0] {
        app.status.clear();
        let _ = app.update(Message::TrimClip { clip: c.id, left: false, start: 0.0, length });
        assert_eq!(app.status, "", "{length}");
    }
    let _ = app.update(Message::TrimClip { clip: c.id, left: false, start: 0.0, length: 12.0 });
    assert!(app.status.starts_with("The new part's empty"), "{}", app.status);
    let _ = app.update(Message::SelectClip(Some(c.id)));
    let _ = app.update(Message::ClipLoop);
    let now = app.set.clip(c.id).unwrap().1;
    assert_eq!((now.length, now.looped.unwrap().end), (12.0, 4.0));
}

/// The Clip page is the chosen clip's: it needn't be opened as well.
#[test]
fn a_chosen_clip_is_on_its_page() {
    let mut app = App::new(Set::demo(), None, false);
    let c = app.set.tracks[1].clips[0].id;
    let _ = app.update(Message::SelectClip(Some(c)));
    assert_eq!(app.open, None);
    drive(&mut app, |ui| drop(ui.click("Clip").unwrap()));
    assert_eq!((app.open, app.tab, app.panel), (Some(c), Tab::Editor, true));
    // With none chosen, it says how.
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SetTab(Tab::Editor));
    drive(&mut app, |ui| assert!(ui.find("No clip open").is_ok()));
}

/// A clumsy hand does no harm: a shake isn't a drag, a drag can be called off, and what can't be is explained.
#[test]
fn dragging_forgives() {
    use iced::keyboard::key::Named;
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
    let keys = app.set.tracks[3].clips[0].id;
    let start = |app: &App| app.set.clip(keys).unwrap().1.start;
    let _ = app.update(Message::SelectClip(Some(keys)));
    let _ = app.update(Message::MoveClips { by: 0.13, rows: 0, copy: false });
    let was = start(&app);
    let p = Point::new(beat_x(&app, 10.0), row_y(3));
    // A click that shakes, on the clip and on its edge.
    drive(&mut app, |ui| drag(ui, p, Point::new(p.x + 2.0, p.y + 1.0)));
    assert_eq!(start(&app), was);
    let edge = Point::new(beat_x(&app, was + 8.0) - 3.0, p.y);
    let long = app.set.clip(keys).unwrap().1.length;
    drive(&mut app, |ui| drag(ui, edge, Point::new(edge.x - 2.0, p.y)));
    assert_eq!(app.set.clip(keys).unwrap().1.length, long);
    // Called off
    let far = Point::new(p.x + 200.0, p.y);
    drive(&mut app, |ui| {
        press(ui, p);
        ui.point_at(far);
        ui.simulate([iced::Event::Mouse(mouse::Event::CursorMoved { position: far })]);
        let _ = ui.tap_key(Named::Escape);
        release(ui, far);
    });
    assert_eq!(start(&app), was);
    // And one that's meant goes, even let go of outside the tracks.
    drive(&mut app, |ui| drag(ui, p, far));
    assert!(start(&app) > was + 1.0);
    drive(&mut app, |ui| drag(ui, far, Point::new(HEADER - 60.0, p.y)));
    assert_eq!(start(&app), 0.0);
    // Where it can't go, and where another is already.
    let at = Point::new(beat_x(&app, 2.0), row_y(3));
    drive(&mut app, |ui| drag(ui, at, Point::new(at.x, row_y(4))));
    assert!(app.status.contains("notes go on a synth"), "{}", app.status);
    drive(&mut app, |ui| drag(ui, at, Point::new(at.x, row_y(2))));
    assert!(app.status.contains("on top of another"), "{}", app.status);
}

/// Held at the edge, a clip takes the view along, and goes on being where the pointer is.
#[test]
fn dragging_goes_past_the_edge() {
    let mut app = App::new(Set::demo(), None, false);
    let keys = app.set.tracks[3].clips[0].id;
    let p = Point::new(beat_x(&app, 9.0), row_y(3));
    let edge = Point::new(SIZE.width - 6.0, p.y);
    let went = drive(&mut app, |ui| {
        press(ui, p);
        ui.point_at(edge);
        ui.simulate([iced::Event::Mouse(mouse::Event::CursorMoved { position: edge })]);
        ui.simulate([iced::Event::Window(iced::window::Event::RedrawRequested(std::time::Instant::now()))]);
    });
    assert!(app.scroll > 0.0, "{went:?}");
    assert_eq!(app.set.clip(keys).unwrap().1.start, 8.0, "not till it's let go of");
}

/// What can be done to a clip can be found by looking: a chosen one has a "…", as tracks do.
#[test]
fn a_chosen_clip_has_a_menu() {
    use prismo_daw::ui::menus::{Menu, MenuOf};
    let mut app = App::new(Set::demo(), None, false);
    let c = app.set.tracks[0].clips[0].clone();
    // At the right of it, clear of the edge.
    let right = 280.0 + c.length as f32 * app.zoom;
    let dots = Point::new(right - 21.0, TOP + 12.0);
    drive(&mut app, |ui| drag(ui, dots, dots));
    assert!(app.menu.is_none() && app.selected == [c.id], "the first click chooses it");
    drive(&mut app, |ui| drag(ui, dots, dots));
    let Some(Menu { of: MenuOf::Clip(id, None), at }) = app.menu.clone() else { panic!("no menu") };
    assert!(id == c.id && (at.x - dots.x).abs() < 30.0 && at.y > dots.y && at.y < dots.y + 24.0, "{at:?}");
    assert_eq!(app.set, Set::demo());
    shot(&app, "clip-dots");
    app.menu = None;
    // One that goes on past what's in sight has it where it can be seen.
    app.zoom = 200.0;
    let edge = Point::new(SIZE.width - 21.0, TOP + 12.0);
    drive(&mut app, |ui| drag(ui, edge, edge));
    assert!(app.menu.is_some());
}

/// Where a clip's pointed at, it can be cut there, or the bar there left empty.
#[test]
fn a_bar_is_left_empty() {
    use prismo_daw::ui::menus::MenuOf;
    let mut app = App::new(Set::demo(), None, false);
    let track = app.set.tracks[0].id;
    let c = app.set.tracks[0].clips[0].clone();
    assert!(c.start == 0.0 && c.length >= 12.0);
    let spot = Point::new(280.0 + 5.4 * app.zoom, TOP + 30.0);
    let menu = |app: &mut App, does: &str| {
        drive(app, |ui| {
            ui.point_at(spot);
            for e in
                [mouse::Event::ButtonPressed(mouse::Button::Right), mouse::Event::ButtonReleased(mouse::Button::Right)]
            {
                let _ = ui.simulate([iced::Event::Mouse(e)]);
            }
        });
        assert!(matches!(app.menu.as_ref().unwrap().of, MenuOf::Clip(_, Some(b)) if (b - 5.4).abs() < 0.1));
        drive(app, |ui| drop(ui.click(does).unwrap()));
    };
    let spans = |app: &App| {
        let mut all: Vec<_> = app.set.track(track).unwrap().clips.iter().map(|c| (c.start, c.length)).collect();
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        all
    };
    menu(&mut app, "Leave bar 2 empty");
    assert_eq!(spans(&app), [(0.0, 4.0), (8.0, c.length - 8.0)], "{}", app.status);
    let _ = app.update(Message::Undo);
    assert_eq!(app.set, Set::demo());
    menu(&mut app, "Split here");
    assert_eq!(spans(&app), [(0.0, 5.0), (5.0, c.length - 5.0)]);
    // Delete straight after takes the later part, not both.
    let _ = app.update(Message::DeleteSelected);
    assert_eq!(spans(&app), [(0.0, 5.0)]);
    let _ = app.update(Message::Undo);
    let _ = app.update(Message::SelectClip(Some(c.id)));
    // With nothing chosen, or nothing there, it says so.
    let _ = app.update(Message::EmptyBar(400.0));
    assert!(app.status.contains("nothing of it in bar 101"), "{}", app.status);
    let _ = app.update(Message::SelectClip(None));
    let _ = app.update(Message::EmptyBar(0.0));
    assert!(app.status.starts_with("Choose a clip first"), "{}", app.status);
}

/// However short a note or a clip is, there's some of it to move it by, and some to stretch it by.
#[test]
fn short_things_can_be_moved() {
    let mut app = App::new(Set::demo(), None, false);
    let keys = app.set.tracks[3].clips[0].id;
    let key = app.set.clip(keys).unwrap().1.notes[0].key;
    // One short note in a long clip: a few points wide.
    {
        let c = app.set.clip_mut(keys).unwrap();
        c.length = 64.0;
        c.notes.truncate(1);
        (c.notes[0].start, c.notes[0].length) = (8.0, 0.25);
    }
    let _ = app.update(Message::OpenClip(keys));
    let px = (SIZE.width - 72.0) / 64.0;
    let y = PANEL_TOP + 33.0 + (app.top as f32 - key as f32 + 0.5) * 14.0;
    let at = |b: f32| Point::new(72.0 + b * px, y);
    assert!(0.25 * px < 7.0, "narrower than an edge used to be");
    drive(&mut app, |ui| drag(ui, at(8.05), at(12.05)));
    let n = app.set.clip(keys).unwrap().1.notes[0].clone();
    assert_eq!((n.start, n.length), (12.0, 0.25), "it's moved, not stretched");
    drive(&mut app, |ui| drag(ui, at(12.23), at(14.23)));
    let n = app.set.clip(keys).unwrap().1.notes[0].clone();
    assert!(n.start == 12.0 && n.length > 1.5, "and by its end, it's stretched: {n:?}");
}

/// From a loop to a song in one press, and back with one Undo.
#[test]
fn a_loop_made_a_song() {
    let mut app = App::new(Set::demo(), None, false);
    let was = app.set.clone();
    let _ = app.update(Message::SetTab(prismo_daw::ui::Tab::Song));
    shot(&app, "loop-song-before");
    drive(&mut app, |ui| {
        ui.click("Make it a song").unwrap();
    });
    assert_eq!(app.set.markers.len(), 6);
    assert!(app.status.starts_with("Your song has 6 parts and lasts 2:17"), "{}", app.status);
    shot(&app, "loop-song-after");
    // It's not a loop any more, so it isn't offered.
    drive(&mut app, |ui| assert!(ui.find("Make it a song").is_err()));
    let now = app.set.clone();
    let _ = app.update(Message::MakeSong);
    assert!(app.set == now && app.status.contains("already"), "{}", app.status);
    let _ = app.update(Message::Undo);
    assert_eq!(app.set, was);
}

/// Changing a clip that's there several times offers to change the rest, and only then.
#[test]
fn copies_can_follow() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::MakeSong);
    let beats: Vec<u64> = app.set.tracks[2].clips.iter().map(|c| c.id).collect();
    let _ = app.update(Message::OpenClip(beats[1]));
    drive(&mut app, |ui| assert!(ui.find("Change the other 2 to match").is_err(), "nothing's been changed"));
    let _ = app.update(Message::DeleteNote(0));
    shot(&app, "copies-changed");
    let n = app.set.clip(beats[1]).unwrap().1.notes.len();
    assert_eq!(app.set.clip(beats[0]).unwrap().1.notes.len(), n + 1);
    drive(&mut app, |ui| {
        ui.click("Change the other 2 to match").unwrap();
    });
    assert!(beats.iter().all(|c| app.set.clip(*c).unwrap().1.notes.len() == n));
    assert_eq!(app.status, "The other 2 are the same now");
    drive(&mut app, |ui| assert!(ui.find("Change the other 2 to match").is_err()));
    let _ = app.update(Message::Undo);
    assert_eq!(app.set.clip(beats[0]).unwrap().1.notes.len(), n + 1);
    // Off to another clip and back, it's still offered; there, where nothing's changed, it isn't.
    let _ = app.update(Message::OpenClip(beats[0]));
    assert!(app.behind_it().is_empty());
    let _ = app.update(Message::OpenClip(beats[1]));
    assert_eq!(app.behind_it(), [beats[0], beats[2]]);
    // One that's been made different since is meant to be.
    let _ = app.update(Message::OpenClip(beats[2]));
    (0..3).for_each(|_| drop(app.update(Message::DeleteNote(0))));
    let _ = app.update(Message::OpenClip(beats[1]));
    assert_eq!(app.behind_it(), [beats[0]]);
    drive(&mut app, |ui| {
        ui.click("Change the other one to match").unwrap();
    });
    // And changed once more, the one that followed can follow again.
    let _ = app.update(Message::DeleteNote(0));
    assert_eq!(app.behind_it(), [beats[0]]);
}

/// A tune added to a song that has parts plays all through one, where there's room for it.
#[test]
fn a_tune_fills_a_part() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::MakeSong);
    let tune = prismo_daw::patterns::ALL.iter().position(|p| p.part == prismo_daw::patterns::Part::Melody).unwrap();
    let main = app.set.markers[2].beat;
    let _ = app.update(Message::Seek(main + 5.0));
    let _ = app.update(Message::UsePattern(tune));
    assert!(app.status.contains("over your chords, all through Main"), "{}", app.status);
    shot(&app, "tune-in-part");
    let made = |app: &App| {
        let t = app.set.track(app.track.unwrap()).unwrap();
        t.clips.iter().map(|c| (c.start, c.length)).collect::<Vec<_>>()
    };
    let first = made(&app);
    assert!(first.contains(&(main, 64.0)), "{first:?}");
    // Once more, and it's in the next that's free.
    let _ = app.update(Message::UsePattern(tune));
    assert!(made(&app).len() == first.len() + 1 && !app.status.contains("through Main."), "{}", app.status);
    // Each bar of it's over the chord that's there: A minor, F, G, E minor.
    let c = &app.set.track(app.track.unwrap()).unwrap().clips[0];
    for (bar, chord) in [[9, 0, 4], [5, 9, 0], [7, 11, 2], [4, 7, 11]].iter().enumerate() {
        let on = |n: &&prismo_daw::model::Note| (n.start / 4.0) as usize == bar;
        let fit = c.notes.iter().filter(on).filter(|n| chord.contains(&(n.key % 12))).count();
        assert_eq!(fit, c.notes.iter().filter(on).count(), "bar {bar}");
    }
    // A plain loop has no parts: it goes where it did.
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::UsePattern(tune));
    assert!(app.status.contains("Double-click it"), "{}", app.status);
}

/// A part of the song is called a part wherever it's met, and is there to be named once it's made.
#[test]
fn parts_are_named_when_theyre_made() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::AddMarker(16.0));
    assert!(app.status.contains("Type what to call it"), "{}", app.status);
    let named = |app: &App| app.set.markers.iter().map(|m| m.name.clone()).collect::<Vec<_>>();
    assert!(named(&app).iter().any(|n| n == "Part 1"), "{:?}", named(&app));
    shot(&app, "naming-a-part");
    let i = named(&app).iter().position(|n| n == "Part 1").unwrap();
    let _ = app.update(Message::RenameMarker(i, "Verse".into()));
    let _ = app.update(Message::Released);
    let _ = app.update(Message::AddMarker(32.0));
    let _ = app.update(Message::AddMarker(48.0));
    let all = named(&app);
    let one_each: std::collections::HashSet<_> = all.iter().collect();
    assert_eq!(one_each.len(), all.len(), "{all:?}");
    // Where there's one already, that's the one to name.
    let _ = app.update(Message::AddMarker(16.0));
    assert_eq!(named(&app), all);
    assert!(app.status.starts_with("Verse starts here"), "{}", app.status);
    // And pointing somewhere near the start of a bar means the bar.
    assert_eq!([0.4, 5.9, 6.1].map(|b| prismo_daw::time::nearest_bar(&app.set, b)), [0.0, 4.0, 8.0]);
    // Stopped, it starts there and then; playing, it waits for the bar.
    let _ = app.update(Message::Launch(i));
    assert_eq!(app.status, "Playing from Verse");
    let _ = app.update(Message::Launch(i));
    assert_eq!(app.status, "Going to “Verse” when this bar's done");
    // And the keys aren't taken away from playing.
    let _ = app.update(Message::AddMarker(64.0));
    assert!(app.status.contains("Name it in Song"), "{}", app.status);
    // Nobody's shown the old words.
    let odd = |n: &str| ["marker", "snapshot", "launch"].iter().any(|w| n.to_lowercase().contains(w));
    let found: Vec<_> =
        prismo_daw::ui::palette::matches(&app, "").into_iter().filter(|f| odd(&f.0)).map(|f| f.0).collect();
    assert!(found.is_empty(), "{found:?}");
}

/// Too high to sing? The whole song goes lower, in one press.
#[test]
fn a_song_goes_down_to_suit_a_voice() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("demo".into()));
    for asked in ["too high", "change key", "transpose"] {
        let found = prismo_daw::ui::palette::matches(&app, asked);
        assert!(found.iter().take(4).any(|f| f.0 == "Change the song's key: lower"), "{asked}: {:?}", found.first());
    }
    let _ = app.update(Message::SetView(View::Clips));
    let _ = app.update(Message::GridFromSong);
    let _ = app.update(Message::SetView(View::Arrange));
    let _ = app.update(Message::SetTab(Tab::Song));
    let pad = app.set.tracks[0].id;
    let _ = app.update(Message::AddNoteFx(pad, prismo_daw::notefx::Does::Scale { root: 0, scale: 1 }));
    let _ = app.update(Message::SetTab(Tab::Song));
    let was = app.set.clone();
    let key = app.song_key_name().unwrap();
    shot(&app, "song-key");
    drive(&mut app, |ui| {
        ui.click("Lower").unwrap();
    });
    drive(&mut app, |ui| {
        ui.click("Lower").unwrap();
    });
    assert_ne!(app.song_key_name().unwrap(), key);
    assert!(app.status.contains(&app.song_key_name().unwrap()), "{}", app.status);
    for (t, w) in app.set.tracks.iter().zip(&was.tracks) {
        let by = if matches!(t.instrument, Instrument::Kit { .. }) { 0 } else { 2 };
        let keys = |t: &prismo_daw::model::Track| -> Vec<u8> {
            let clips = t.clips.iter().chain(t.slots.iter().map(|s| &s.clip));
            clips.flat_map(|c| c.notes.iter().map(|n| n.key)).collect()
        };
        assert_eq!(keys(t), keys(w).iter().map(|k| k - by).collect::<Vec<_>>(), "{}", t.name);
    }
    let scale = |a: &App| a.set.tracks[0].note_fx[0].does.clone();
    assert_eq!(scale(&app), prismo_daw::notefx::Does::Scale { root: 10, scale: 1 });
    // Up again is where it was; and it stops where there are no more keys, all of it together.
    let _ = app.update(Message::ShiftSong(2));
    assert_eq!(app.set.tracks, was.tracks);
    for _ in 0..20 {
        let _ = app.update(Message::ShiftSong(-12));
    }
    assert!(app.status.contains("as low as"), "{}", app.status);
    let _ = app.update(Message::ShiftSong(100));
    assert!(app.status.contains("as high as"), "{}", app.status);
    assert_eq!(prismo_daw::ui::tips::missing(), Vec::<String>::new());
}

/// A song that's to fade away does, and does so once however often it's asked.
#[test]
fn the_end_fades_out() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::FadeOut);
    assert!(app.status.contains("no song"), "{}", app.status);
    let _ = app.update(Message::Template("demo".into()));
    let _ = app.update(Message::FadeOut);
    let line = |a: &App| a.set.master.automation[0].points.clone();
    let first = line(&app);
    assert_eq!((first[0].beat, first.last().unwrap().beat), (208.0, 240.0));
    assert!(app.status.contains("last 8 bars"), "{}", app.status);
    shot(&app, "fades-out");
    let _ = app.update(Message::FadeOut);
    assert_eq!(line(&app), first);
    // Longer, and asked again: the fade's at the new end, and only there.
    let last = app.set.tracks[0].clips.iter().max_by(|a, b| a.start.total_cmp(&b.start)).unwrap().id;
    app.set.clip_mut(last).unwrap().length += 16.0;
    let _ = app.update(Message::FadeOut);
    let now = line(&app);
    assert_eq!((now.len(), now[0].beat, now.last().unwrap().beat), (3, 224.0, 256.0));
    // And it's heard
    let mut s = app.set.clone();
    s.looping = false;
    let pool = prismo_daw::pool::Pool { rate: 48000.0, ..Default::default() };
    let out = prismo_daw::audio::bounce(&s, &pool, 48000.0, 0.0);
    let loud = |beat: f64| {
        let i = (s.seconds(beat) * 48000.0) as usize * 2;
        out[i..(i + 48000).min(out.len())].iter().fold(0.0f32, |m, x| m.max(x.abs()))
    };
    assert!(loud(222.0) > 0.02 && loud(254.0) < loud(222.0) * 0.1, "{} {}", loud(222.0), loud(254.0));
}

/// What's been sung can go along when the song changes key: as far, and no faster.
#[test]
fn singing_goes_along_to_a_new_key() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("demo".into()));
    let _ = app.update(Message::ShiftSong(-1));
    assert!(!prismo_daw::edit::left_behind_key(&app.set), "nothing's been sung");
    let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
    let (voice, id) = (app.track.unwrap(), 9001);
    let c = prismo_daw::edit::lay_recording(&mut app.set, voice, id, 0.0, 20.0, 0.0).unwrap();
    let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
    let loops = app.track.unwrap();
    let d = prismo_daw::edit::lay_recording(&mut app.set, loops, 9002, 0.0, 20.0, 0.0).unwrap();
    app.set.track_mut(loops).unwrap().name = "Drum loop".into();
    app.set.clip_mut(c).unwrap().audio.as_mut().unwrap().warp = None;
    let _ = app.update(Message::ShiftSong(-1));
    let _ = app.update(Message::ShiftSong(-1));
    assert!(app.tab == Tab::Song && app.panel && app.status.contains("Recordings too"), "{}", app.status);
    shot(&app, "key-and-recordings");
    drive(&mut app, |ui| {
        ui.click("Recordings too").unwrap();
    });
    let part = |a: &App, c: u64| a.set.clip(c).unwrap().1.audio.clone().unwrap();
    assert_eq!((part(&app, c).transpose, part(&app, c).warp), (-2.0, Some(app.set.tempo)));
    assert_eq!(part(&app, d).transpose, 0.0);
    drive(&mut app, |ui| assert!(ui.find("Recordings too").is_err()));
    let _ = app.update(Message::Undo);
    assert_eq!((part(&app, c).transpose, part(&app, c).behind), (0.0, -2));
    // One of the two taken back, and it's still one out; and so it is when it's opened again.
    let _ = app.update(Message::Undo);
    assert_eq!(part(&app, c).behind, -1);
    assert_eq!(Set::from_json(&app.set.to_json()).unwrap(), app.set);
    // What's sung in the new key is right as it is: only the old goes along.
    let e = prismo_daw::edit::lay_recording(&mut app.set, voice, 9003, 100.0, 5.0, 0.0).unwrap();
    let _ = app.update(Message::ShiftSung);
    assert_eq!((part(&app, c).transpose, part(&app, e).transpose), (-1.0, 0.0));
    let _ = app.update(Message::Undo);
    let _ = app.update(Message::Undo);
    // There and back again leaves nothing to bring along.
    let _ = app.update(Message::ShiftSong(1));
    let _ = app.update(Message::ShiftSong(-1));
    assert!(!prismo_daw::edit::left_behind_key(&app.set));
    assert_eq!(prismo_daw::ui::tips::missing(), Vec::<String>::new());
}

/// A part's flag can be pressed, to go there, or dragged to where the part should begin.
#[test]
fn a_parts_flag_moves() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("demo".into()));
    let at = |app: &App, beat: f64| Point::new(HEADER + ((beat - app.scroll) * app.zoom as f64) as f32 + 4.0, 53.0);
    let begins = |app: &App, name: &str| app.set.markers.iter().find(|m| m.name == name).unwrap().beat;
    let main = begins(&app, "Main");
    let (from, to) = (at(&app, main), at(&app, main + 16.0));
    drive(&mut app, |ui| click(ui, from));
    assert_eq!((app.playhead, begins(&app, "Main")), (main, main));
    drive(&mut app, |ui| drag(ui, from, to));
    assert_eq!(begins(&app, "Main"), main + 16.0);
    assert!(app.status.contains("begins at bar 17"), "{}", app.status);
    let clips: Vec<f64> = app.set.tracks[1].clips.iter().map(|c| c.start).collect();
    assert!(clips.contains(&main), "the music stays: {clips:?}");
    // Not on top of another; past another, they stay in order.
    let _ = app.update(Message::MoveMarker(2, begins(&app, "Break")));
    assert!(app.status.contains("Break begins there already"), "{}", app.status);
    let _ = app.update(Message::MoveMarker(2, 124.0));
    let names: Vec<&str> = app.set.markers.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(names[..4], ["Start", "Build", "Break", "Main"]);
}

/// Parts of the song are played again, moved and taken out whole: what's heard is those parts, in
/// their new order, and nothing else.
#[test]
fn parts_are_moved_music_and_all() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("demo".into()));
    // What's heard in each part of the song, by the names of the parts as they come.
    type Heard = Vec<(usize, i64, u8, i64)>;
    let heard = |s: &Set| -> Vec<(String, i64, Heard)> {
        let mut all = vec![];
        for (from, to, name) in prismo_daw::edit::parts(s) {
            let mut notes: Heard = vec![];
            for (i, t) in s.tracks.iter().enumerate() {
                for c in &t.clips {
                    for n in c.written_out().notes {
                        let at = c.start + n.start;
                        if at >= from - 1e-6 && at < to - 1e-6 {
                            let long = n.length.min(to - at);
                            notes.push((i, ((at - from) * 1e3).round() as i64, n.key, (long * 1e3).round() as i64));
                        }
                    }
                }
            }
            notes.sort();
            all.push((name, (to - from).round() as i64, notes));
        }
        all
    };
    let was = heard(&app.set);
    let in_order = |is: &[usize]| is.iter().map(|i| was[*i].clone()).collect::<Vec<_>>();
    // Start, Build, Main, Break, Main again, End.
    let _ = app.update(Message::PartTwice(2));
    assert_eq!(heard(&app.set), in_order(&[0, 1, 2, 2, 3, 4, 5]));
    assert!(app.status.contains("Main plays twice"), "{}", app.status);
    let _ = app.update(Message::Undo);
    let _ = app.update(Message::PartLater(2, 2));
    assert_eq!(heard(&app.set), in_order(&[0, 1, 3, 2, 4, 5]));
    assert_eq!(app.status, "Main comes after Break now");
    let _ = app.update(Message::PartLater(4, 5));
    assert_eq!(heard(&app.set), in_order(&[0, 1, 3, 2, 5, 4]));
    assert_eq!(app.status, "End comes before Main again now");
    let _ = app.update(Message::PartOut(0));
    assert_eq!(heard(&app.set), in_order(&[1, 3, 2, 5, 4]));
    let _ = app.update(Message::PartOut(4));
    assert_eq!(heard(&app.set), in_order(&[1, 3, 2, 5]));
    for _ in 0..4 {
        let _ = app.update(Message::Undo);
    }
    assert_eq!(heard(&app.set), was);
    // The menu says so by name.
    let at = app.set.markers[2].beat;
    let menu = prismo_daw::ui::menus::Menu { at: Point::new(620.0, 52.0), of: prismo_daw::ui::menus::MenuOf::Time(at) };
    let _ = app.update(Message::OpenMenu(menu));
    shot(&app, "menu-of-a-part");
    drive(&mut app, |ui| {
        for said in ["Rename Main", "Play Main twice", "Move Main earlier", "Take out Main"] {
            assert!(ui.find(said).is_ok(), "{said}");
        }
        ui.click("Move Main later").unwrap();
    });
    assert_eq!(app.status, "Main comes after Break now");
}

/// A clip that's dragged to another track takes what's shown below along with it.
#[test]
fn the_track_follows_a_clip_thats_moved() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("demo".into()));
    let id = |a: &App, name: &str| a.set.tracks.iter().find(|t| t.name == name).unwrap().id;
    let (keys, music_box) = (id(&app, "Keys"), id(&app, "Music box"));
    let tune = app.set.track(music_box).unwrap().clips[0].id;
    let _ = app.update(Message::SelectClip(Some(tune)));
    assert_eq!(app.track, Some(music_box));
    let _ = app.update(Message::MoveClips { by: 0.0, rows: -1, copy: false });
    assert_eq!((app.track, app.set.clip(tune).unwrap().0.id), (Some(keys), keys));
    // Along its own track, or where it can't go, it's as it was.
    let _ = app.update(Message::MoveClips { by: 4.0, rows: 0, copy: false });
    assert_eq!(app.track, Some(keys));
    let _ = app.update(Message::MoveClips { by: 0.0, rows: -1, copy: true });
    assert_eq!(app.track, Some(app.set.clip(app.selected[0]).unwrap().0.id));
}

/// A clip chosen on the timeline isn't changed from where it can't be seen.
#[test]
fn a_clip_out_of_sight_is_left_alone() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("demo".into()));
    let c = app.set.tracks[3].clips[0].id;
    let _ = app.update(Message::SelectClip(Some(c)));
    let was = app.set.clone();
    for v in [View::Mixer, View::Studio, View::Stage, View::Score, View::Clips] {
        let _ = app.update(Message::SetView(v));
        for m in [Message::DeleteSelected, Message::Cut, Message::Duplicate, Message::ClipMute] {
            let _ = app.update(m.clone());
            assert_eq!(app.set, was, "{v:?} {m:?}");
            assert!(app.status.contains("is in Arrange"), "{v:?} {m:?}: {}", app.status);
        }
    }
    // It's still the one that's chosen, back where it is.
    let _ = app.update(Message::SetView(View::Arrange));
    let _ = app.update(Message::DeleteSelected);
    assert!(app.set.clip(c).is_none());
    let _ = app.update(Message::Undo);
    // And open below, it can be seen, and changed.
    let _ = app.update(Message::OpenClip(c));
    let _ = app.update(Message::SetView(View::Mixer));
    let _ = app.update(Message::ClipMute);
    assert!(app.set.clip(c).unwrap().1.mute);
}

/// The clip that's open goes round while it's worked on, by itself if that's wanted, and the song's
/// own loop is as it was after.
#[test]
fn a_clip_loops_while_its_worked_on() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("demo".into()));
    let _ = app.update(Message::SetLoop(48.0, 112.0));
    let _ = app.update(Message::ToggleLoop);
    let own = |a: &App| (a.set.loop_start, a.set.loop_end, a.set.looping);
    let was = own(&app);
    assert_eq!(was, (48.0, 112.0, false));
    let (keys, tune) = (app.set.tracks[3].clips[0].clone(), app.set.tracks[4].clips[0].clone());
    let _ = app.update(Message::OpenClip(tune.id));
    drive(&mut app, |ui| {
        ui.click("Loop while I work").unwrap();
    });
    // With no sound here, that's shown how to put right.
    let _ = app.update(Message::SetTab(Tab::Editor));
    // It repeats every four bars: once round is what's worked on.
    assert_eq!(own(&app), (tune.start, tune.start + 16.0, true));
    assert_eq!(app.playhead, tune.start);
    shot(&app, "clip-looping");
    // What's changed is undone, and the loop isn't.
    let _ = app.update(Message::AddNote { key: 70, start: 1.0, length: 0.5 });
    let notes = |a: &App| a.set.clip(tune.id).unwrap().1.notes.len();
    let had = notes(&app);
    let _ = app.update(Message::Undo);
    assert_eq!((notes(&app), own(&app)), (had - 1, (tune.start, tune.start + 16.0, true)));
    // Longer, and it goes round all of it.
    let _ = app.update(Message::ClipBars(1));
    assert!(app.set.loop_end > tune.start + 16.0, "{:?}", own(&app));
    // By itself, and then another's opened: it's that one, by itself.
    drive(&mut app, |ui| {
        ui.click("Alone").unwrap();
    });
    let solo = |a: &App| a.set.tracks.iter().map(|t| t.solo).collect::<Vec<_>>();
    assert_eq!(solo(&app), [false, false, false, false, true]);
    let _ = app.update(Message::OpenClip(keys.id));
    assert_eq!(own(&app), (keys.start, keys.start + keys.length, true));
    assert_eq!(solo(&app), [false, false, false, true, false]);
    // What's saved is the song as it is without this.
    let dir = std::env::temp_dir().join(format!("prismo-loop-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("song.prismo");
    let _ = app.update(Message::Saved(Some(file.clone())));
    let saved = Set::from_json(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!((saved.loop_start, saved.loop_end, saved.looping), was);
    assert!(saved.tracks.iter().all(|t| !t.solo));
    let _ = std::fs::remove_dir_all(&dir);
    // Stopped, all's as it was; and so it is when what's open is closed.
    drive(&mut app, |ui| {
        ui.click("Stop looping").unwrap();
    });
    assert_eq!((own(&app), solo(&app)), (was, vec![false; 5]));
    let _ = app.update(Message::LoopClip);
    assert_ne!(own(&app), was);
    let _ = app.update(Message::CloseEditor);
    assert_eq!((own(&app), app.clip_loops()), (was, None));
    // Choosing a loop on the ruler is choosing that instead.
    let _ = app.update(Message::OpenClip(keys.id));
    let _ = app.update(Message::LoopClip);
    let _ = app.update(Message::SetLoop(0.0, 16.0));
    assert_eq!((own(&app), app.clip_loops()), ((0.0, 16.0, true), None));
    // And from a chosen clip, with nothing open.
    let _ = app.update(Message::CloseEditor);
    let _ = app.update(Message::SelectClip(Some(keys.id)));
    let _ = app.update(Message::LoopClip);
    assert_eq!((app.open, app.clip_loops()), (Some(keys.id), Some((keys.id, false))));
    assert_eq!(prismo_daw::ui::tips::missing(), Vec::<String>::new());
}

/// With another track chosen, by its name or the arrows, Delete isn't for the clip that was chosen
/// before it.
#[test]
fn another_track_lets_go_of_the_clip() {
    let mut app = App::new(Set::demo(), None, false);
    let key = |app: &mut App, k: &str| drop(app.update(Message::Key(k.into())));
    let (keys, pad) = (app.set.tracks[3].id, app.set.tracks[0].id);
    let c = app.set.tracks[3].clips[0].id;
    for by_name in [true, false] {
        let _ = app.update(Message::SelectTrack(keys));
        let _ = app.update(Message::SelectClip(Some(c)));
        // Its own track's name changes nothing.
        let _ = app.update(Message::TrackHold(keys));
        assert_eq!(app.selected, [c]);
        if by_name {
            let _ = app.update(Message::TrackHold(pad));
        } else {
            key(&mut app, "Up");
        }
        key(&mut app, "Delete");
        assert!(app.set.clip(c).is_some() && app.status.contains(" has music on it"), "{}", app.status);
        // But what's been copied can be pasted there.
        let _ = app.update(Message::SelectClip(Some(c)));
        key(&mut app, "Cmd+C");
        let _ = app.update(Message::TrackHold(pad));
        let n = app.set.tracks[0].clips.len();
        key(&mut app, "Cmd+V");
        assert_eq!(app.set.tracks[0].clips.len(), n + 1);
    }
    // Several, on different tracks, are still dragged together by any of them.
    let mut app = App::new(Set::demo(), None, false);
    app.set.looping = false;
    let two: Vec<u64> = [0, 1].map(|i| app.set.tracks[i].clips[0].id).to_vec();
    let at = |app: &App| two.iter().map(|c| app.set.clip(*c).unwrap().1.start).collect::<Vec<_>>();
    let was = at(&app);
    let _ = app.update(Message::SelectClip(Some(two[0])));
    let _ = app.update(Message::ToggleClip(two[1]));
    let (from, to) = (Point::new(beat_x(&app, 2.0), row_y(0)), Point::new(beat_x(&app, 6.0), row_y(0)));
    drive(&mut app, |ui| drag(ui, from, to));
    assert_eq!(at(&app), was.iter().map(|b| b + 4.0).collect::<Vec<_>>(), "both");
}

/// With a clip going round, choosing somewhere else to play from is leaving it; somewhere in it
/// isn't.
#[test]
fn playing_from_elsewhere_leaves_the_loop() {
    let mut app = App::new(Set::demo(), None, false);
    let id = app.set.tracks[3].clips[0].id;
    let _ = app.update(Message::SelectClip(Some(id)));
    let _ = app.update(Message::ClipLoop);
    app.set.clip_mut(id).unwrap().length *= 3.0;
    let c = app.set.clip(id).unwrap().1.clone();
    let own = (app.set.loop_start, app.set.loop_end, app.set.looping);
    let now = |a: &App| (a.set.loop_start, a.set.loop_end, a.set.looping);
    let _ = app.update(Message::OpenClip(c.id));
    app.playing = true;
    let _ = app.update(Message::LoopClip);
    let round = app.set.loop_end - app.set.loop_start;
    assert!(c.length > round, "it repeats");
    // The same moment of another time round.
    let _ = app.update(Message::Seek(c.start + round * 2.0 + 3.0));
    assert_eq!((app.playhead, app.clip_loops().is_some()), (c.start + 3.0, true));
    // The start of what goes round, by its button.
    let _ = app.update(Message::ToStart);
    assert_eq!((app.playhead, app.clip_loops().is_some()), (c.start, true));
    for by_key in [false, true] {
        if by_key {
            let _ = app.update(Message::LoopClip);
            let _ = app.update(Message::Key("Cmd+Right".into()));
        } else {
            let _ = app.update(Message::Seek(2.0));
            assert_eq!(app.playhead, 2.0);
        }
        assert_eq!((now(&app), app.clip_loops()), (own, None));
        assert!(app.status.contains("stopped looping"), "{}", app.status);
    }
}

/// "The drums start later" is asked for in those words, and is one press: nothing to split or delete.
#[test]
fn a_track_comes_in_later() {
    use prismo_daw::ui::palette::matches;
    let mut app = App::new(Set::demo(), None, false);
    let drums = app.set.tracks.iter().find(|t| t.name == "Drums").unwrap().id;
    let span = |app: &App| {
        let clips = &app.set.track(drums).unwrap().clips;
        (clips.len(), clips[0].start, clips[0].start + clips[0].length, clips[0].notes.len())
    };
    let (_, _, end, notes) = span(&app);
    for asked in ["drums start later", "start drums later", "drums come in later", "delay the drums", "drums later"] {
        let found = matches(&app, asked);
        assert_eq!(found[0].0, "Bring in Drums later: start at bar 2, silent till then", "{asked}");
    }
    let later = matches(&app, "drums start later")[0].2.clone();
    let _ = app.update(later);
    assert_eq!((span(&app).0, span(&app).1, span(&app).2), (1, 4.0, end), "what's after stays where it was");
    assert!(span(&app).3 < notes && app.status.starts_with("Drums: silent until bar 2"), "{}", app.status);
    // Again, from the track's own menu.
    let _ = app.update(Message::TrackMenu(drums));
    shot(&app, "come-in-later");
    drive(&mut app, |ui| drop(ui.click("Keep it silent until bar 3").unwrap()));
    assert_eq!(span(&app).1, 8.0);
    let _ = app.update(Message::Undo);
    let _ = app.update(Message::Undo);
    assert_eq!(app.set, Set::demo());
    // With the playhead part-way through it, that's where; and what's open stays open.
    let clip = app.set.track(drums).unwrap().clips[0].id;
    let _ = app.update(Message::OpenClip(clip));
    let _ = app.update(Message::Seek(12.5));
    let _ = app.update(Message::ComeInLater(drums));
    assert_eq!(span(&app).1, 12.0, "{}", app.status);
    assert_eq!(app.open, Some(app.set.track(drums).unwrap().clips[0].id));
    // With only a bar left there's no later to come in at.
    let _ = app.update(Message::ComeInLater(drums));
    assert_eq!(span(&app).1, 12.0);
    assert!(app.status.contains("no more than a bar"), "{}", app.status);
    assert!(!matches(&app, "drums later")[0].0.starts_with("Bring in Drums"));
}

/// The other end of the same: a track that stops sooner, and a song that's a bar too long.
#[test]
fn a_track_ends_sooner() {
    use prismo_daw::ui::palette::matches;
    let mut app = App::new(Set::demo(), None, false);
    let drums = app.set.tracks.iter().find(|t| t.name == "Drums").unwrap().id;
    let span = |app: &App| app.set.track(drums).unwrap().span().unwrap();
    for asked in ["end the drums early", "drums end sooner", "stop drums at the end", "drums stop before the end"] {
        assert_eq!(matches(&app, asked)[0].0, "End Drums sooner: stop at bar 4, silent from then", "{asked}");
    }
    let sooner = matches(&app, "end the drums early")[0].2.clone();
    let _ = app.update(sooner);
    assert_eq!(span(&app), (0.0, 12.0));
    assert!(app.status.starts_with("Drums: silent from bar 4"), "{}", app.status);
    let _ = app.update(Message::TrackMenu(drums));
    drive(&mut app, |ui| drop(ui.click("Silence it from bar 3").unwrap()));
    assert_eq!(span(&app), (0.0, 8.0));
    let _ = app.update(Message::Undo);
    let _ = app.update(Message::Undo);
    assert_eq!(app.set, Set::demo());
    // Down to a bar, and no further.
    for _ in 0..5 {
        let _ = app.update(Message::EndEarlier(drums));
    }
    assert_eq!(span(&app), (0.0, 4.0));
    assert!(app.status.contains("can't end sooner"), "{}", app.status);
    let mut app = App::new(Set::demo(), None, false);
    for asked in ["remove the last bar", "cut the end off", "trim the song", "shorten the song"] {
        assert_eq!(matches(&app, asked)[0].0, "Take out the last bar, on every track", "{asked}");
    }
    let last = matches(&app, "remove the last bar")[0].2.clone();
    let _ = app.update(last);
    assert_eq!(app.set.length(), 12.0);
    for (asked, first) in [
        ("rename the song", "Rename the song"),
        ("swap two tracks", "Move the track up"),
        ("change drum sound", "Change the kick"),
        ("slow down at the end", "Add a tempo change"),
        ("make the chorus louder", "Draw changes to the track's volume"),
    ] {
        let _ = app.update(Message::SelectTrack(app.set.tracks[0].id));
        assert!(matches(&app, asked)[0].0.starts_with(first), "{asked}: {}", matches(&app, asked)[0].0);
    }
}

/// A song's turned from sad to happy and back in one press: the notes that make the difference, and no others.
#[test]
fn a_song_is_made_minor_or_major() {
    use prismo_daw::{notefx::Does, ui::palette::matches};
    let mut app = App::new(Set::demo(), None, false);
    let pad = app.set.tracks[0].id;
    let (root, minor) = app.song_mood().unwrap();
    let _ = app.update(Message::AddNoteFx(pad, Does::Scale { root, scale: minor as usize }));
    let was = app.set.clone();
    let _ = app.update(Message::SetTab(Tab::Song));
    shot(&app, "song-mood");
    let (asked, name, other) = if minor {
        ("make it happier", "Make it major", "Make it minor")
    } else {
        ("make it sad", "Make it minor", "Make it major")
    };
    let found = matches(&app, asked)[0].clone();
    assert!(found.0.starts_with(&name.replace("it", "the song")), "{asked}: {}", found.0);
    drive(&mut app, |ui| drop(ui.click(name).unwrap()));
    assert_eq!(app.song_mood(), Some((root, !minor)), "the same first note: {}", app.status);
    assert_eq!(app.set.tracks[0].note_fx[0].does, Does::Scale { root, scale: !minor as usize });
    let differ = if minor { [3, 8, 10] } else { [4, 9, 11] };
    let by = if minor { 1 } else { -1 };
    let mut moved = 0;
    for (t, w) in app.set.tracks.iter().zip(&was.tracks) {
        let drums = matches!(t.instrument, Instrument::Kit { .. });
        for (n, o) in t.clips.iter().zip(&w.clips).flat_map(|(a, b)| a.notes.iter().zip(&b.notes)) {
            let turns = !drums && differ.contains(&((o.key + 12 - root) % 12));
            assert_eq!(n.key as i32, o.key as i32 + if turns { by } else { 0 }, "{}", t.name);
            moved += turns as i32;
        }
    }
    assert!(moved > 5);
    drive(&mut app, |ui| drop(ui.click(other).unwrap()));
    assert_eq!(app.set.tracks, was.tracks, "and back");
    // Asked for what it is already, or with nothing there, it says so.
    let _ = app.update(Message::TurnSong(minor));
    assert!(app.status.contains("already"), "{}", app.status);
    let mut none = App::new(Set::default(), None, false);
    let _ = none.update(Message::TurnSong(true));
    assert!(none.status.contains("no notes"), "{}", none.status);
}
