// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Recording: what's recorded, and picking the best of it.

use super::*;

/// Nothing cuts a first take short, and the hints fit what's there.
#[test]
fn recording_a_band() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::ShowHome);
    drive(&mut app, |ui| {
        ui.click("Record a band").unwrap();
    });
    assert!(!app.set.looping && app.set.count_in == 1);
    let vocal = app.set.tracks[0].id;
    let _ = app.update(Message::SelectTrack(vocal));
    shot(&app, "band");
    // Nothing to play through: it says so, and doesn't pretend to record.
    let _ = app.update(Message::Record);
    assert!(!app.recording && app.tab == Tab::Setup);
}

/// Each audio track says what it records, and can record another track.
#[test]
fn choosing_what_a_track_records() {
    use prismo_daw::model::From;
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::ShowHome);
    drive(&mut app, |ui| {
        ui.click("Record a band").unwrap();
    });
    app.inputs = vec![("Eight In".into(), 8)];
    let ids: Vec<u64> = app.set.tracks.iter().filter(|t| t.kind == Kind::Audio).map(|t| t.id).collect();
    let _ = app.update(Message::RecordFrom(ids[1], From::One(2)));
    let _ = app.update(Message::RecordFrom(ids[2], From::Track(ids[0])));
    assert_eq!(app.set.track(ids[1]).unwrap().from, From::One(2));
    shot(&app, "record-from");
    let _ = app.update(Message::SetTab(Tab::Setup));
    shot(&app, "record-from-setup");
}

/// A recording's own tempo: its beats found, pinned and dragged, and the song made to follow.
#[test]
fn pinning_a_recording_to_the_beat() {
    use prismo_daw::pool::Audio;
    let mut app = App::new(Set::demo(), None, false);
    app.set = Set { tempo: 120.0, looping: false, ..Set::default() };
    // A click that slows down, a deeper one on each bar.
    let mut x = vec![0f32; 96000 * 24];
    let mut at = 0.4;
    let mut n = 0;
    while at < 23.0 {
        let hz = if n % 4 == 0 { 60.0 } else { 240.0 };
        for i in 0..9000 {
            let v = 0.7 * (-(i as f32) / 2500.0).exp() * (i as f32 / 48000.0 * hz * std::f32::consts::TAU).sin();
            let k = 2 * ((at * 48000.0) as usize + i);
            x[k] = v;
            x[k + 1] = v;
        }
        at += 60.0 / (108.0 - n as f64 * 0.4);
        n += 1;
    }
    let sound = std::sync::Arc::new(Audio::new(x));
    let _ = app.update(Message::AudioLoaded(vec![("song.wav".into(), Ok(sound.clone()))]));
    let clip = app.set.tracks[0].clips[0].id;
    let _ = app.update(Message::OpenClip(clip));
    shot(&app, "warp-none");
    let found = prismo_daw::tempo::follow(&sound.data, app.rate, 4);
    let _ = app.update(Message::BeatsFound(clip, found));
    let part = |app: &App| app.set.clip(clip).unwrap().1.audio.clone().unwrap();
    let pins = part(&app).pins;
    assert!(pins.len() > 6 && (100.0..108.0).contains(&part(&app).warp.unwrap()), "{pins:?}");
    shot(&app, "warp-pinned");
    // One dragged a quarter of the way to the next, then taken out.
    let _ = app.update(Message::PinTo(1, pins[1].beat + 1.0));
    assert_eq!(part(&app).pins[1].beat, pins[1].beat + 1.0);
    let _ = app.update(Message::Undo);
    let _ = app.update(Message::PinOut(1));
    assert_eq!(part(&app).pins.len(), pins.len() - 1);
    let _ = app.update(Message::Undo);
    let _ = app.update(Message::FollowClip);
    assert!(app.set.tempo_changes.len() > 4 && app.set.tempo > 100.0);
}

/// A recorded beat becomes drums, on a track beside it and in time with it.
#[test]
fn a_recording_becomes_notes() {
    use prismo_daw::hear::{self, What};
    use prismo_daw::pool::Audio;
    // A bar of the kit, recorded.
    let mut s = Set { tempo: 120.0, looping: false, ..Set::default() };
    let t = s.add_track("Kit", Instrument::kit());
    let c = s.add_clip(t, 0.0, 4.0).unwrap();
    s.clip_mut(c).unwrap().notes = [(36, 0.0), (40, 0.5), (38, 1.0), (40, 1.5), (36, 2.0), (38, 3.0)]
        .map(|(key, start)| prismo_daw::model::Note { key, start, length: 0.25, velocity: 0.8, ..Default::default() })
        .to_vec();
    let beat = prismo_daw::audio::bounce(&s, &Default::default(), 48000.0, 0.0);
    let mut app = App::new(Set { tempo: 100.0, looping: false, ..Set::default() }, None, false);
    let sound = std::sync::Arc::new(Audio::new(beat));
    let _ = app.update(Message::AudioLoaded(vec![("beat 120bpm.wav".into(), Ok(sound.clone()))]));
    let clip = app.set.tracks[0].clips[0].id;
    let heard = hear::notes(&sound.data, app.rate, What::Beat);
    let _ = app.update(Message::NotesHeard(clip, What::Beat, heard));
    let made = &app.set.tracks[1];
    assert!(matches!(made.instrument, Instrument::Kit { .. }) && app.open == Some(made.clips[0].id));
    let notes: Vec<(u8, f64)> = made.clips[0].notes.iter().map(|n| (n.key, (n.start * 8.0).round() / 8.0)).collect();
    assert_eq!(notes, [(36, 0.0), (40, 0.5), (38, 1.0), (40, 1.5), (36, 2.0), (38, 3.0)]);
    shot(&app, "heard-beat");
}

#[test]
fn a_recording_comes_apart() {
    let dir = std::env::temp_dir().join(format!("prismo-parts-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut app = App::new(Set::default(), Some(dir.join("song.prismo")), false);
    let mut x = prismo_daw::audio::bounce(&Set::demo(), &Default::default(), 48000.0, 0.0);
    // Louder than a file holds, it'd be cut there.
    x.iter_mut().for_each(|v| *v *= 0.5);
    let path = dir.join("song.wav");
    prismo_daw::pool::write_wav(&path, &x, 48000).unwrap();
    let a = prismo_daw::pool::load(&path, 48000.0).map(std::sync::Arc::new);
    let _ = app.update(Message::AudioLoaded(vec![(path, a)]));
    let (track, clip) = (app.set.tracks[0].id, app.set.tracks[0].clips[0].id);
    app.set.track_mut(track).unwrap().volume = -3.0;
    // As it was recorded: stretched, each part is stretched its own way.
    app.set.clip_mut(clip).unwrap().audio.as_mut().unwrap().warp = None;
    let was = app.set.clone();
    app.apart = Some(std::sync::Arc::new(400.into()));
    shot(&app, "parts-being-made");
    drive(&mut app, |ui| assert!(ui.find("Taking it apart: 40%").is_ok()));
    // As it's done when it's been asked for.
    let parts = prismo_daw::parts::split(&x, 48000.0, |_| true).unwrap();
    let files = parts.into_iter().zip(prismo_daw::parts::NAMES).map(|(x, n)| {
        let p = dir.join(format!("{n}.wav"));
        prismo_daw::pool::write_wav24(&p, &x, 48000).unwrap();
        (p, std::sync::Arc::new(prismo_daw::pool::Audio::new(x)))
    });
    let _ = app.update(Message::PartsMade(clip, Ok(files.collect())));
    let names: Vec<_> = app.set.tracks.iter().map(|t| t.name.clone()).collect();
    assert_eq!(names[1..], ["song parts", "Drums", "Bass", "Voice", "Rest"]);
    let c = &app.set.tracks[2].clips[0];
    let whole = app.set.clip(clip).unwrap().1;
    assert_eq!((c.start, c.length, whole.mute, c.mute), (whole.start, whole.length, true, false));
    assert_eq!(app.set.tracks[2].output, Some(app.set.tracks[1].id));
    // The four together are what was there.
    let play = |s: &Set| prismo_daw::audio::bounce(s, &app.pool, 48000.0, 0.0);
    let (a, b) = (play(&was), play(&app.set));
    let off = a.iter().zip(&b).fold(0f32, |m, (a, b)| m.max((a - b).abs()));
    let at = a.iter().zip(&b).position(|(a, b)| (a - b).abs() == off).unwrap();
    let many = a.iter().zip(&b).filter(|(a, b)| (**a - **b).abs() > 2e-3).count();
    assert!(off < 2e-3, "{off} at {} of {}, {many} of them, {} {}", at / 2, a.len() / 2, a[at], b[at]);
    shot(&app, "parts-made");
    let _ = app.update(Message::Undo);
    assert_eq!(app.set.tracks.len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn takes_are_chosen_between() {
    use prismo_daw::model::{Instrument, Take};
    let mut app = App::new(Set { loop_end: 8.0, ..Set::default() }, None, false);
    let t = app.set.add_track("Piano", Instrument::sampler("Grand piano"));
    let c = app.set.add_clip(t, 0.0, 8.0).unwrap();
    let n =
        |key: u8, start: f64| prismo_daw::model::Note { key, start, length: 1.0, velocity: 0.8, ..Default::default() };
    let take = |k: u8| Take {
        name: format!("Take {k}"),
        notes: (0..8).map(|i| n(55 + k + i, i as f64)).collect(),
        audio: None,
    };
    let clip = app.set.clip_mut(c).unwrap();
    clip.takes = (1..=3).map(take).collect();
    clip.notes = clip.takes[2].notes.clone();
    app.track = Some(t);
    let _ = app.update(Message::OpenClip(c));
    shot(&app, "takes-three");
    drive(&mut app, |ui| {
        // With the loop round all of it, there's only one choice to make.
        assert!(ui.find("Which take plays").is_ok());
        ui.click("Take 1").unwrap();
    });
    assert_eq!(app.set.clip(c).unwrap().1.notes, app.set.clip(c).unwrap().1.takes[0].notes);
    // Over one bar of it, that bar can come from another.
    (app.set.loop_start, app.set.loop_end) = (4.0, 8.0);
    shot(&app, "takes-part");
    drive(&mut app, |ui| assert!(ui.find("Only in bar 2, use").is_ok()));
    let _ = app.update(Message::CompTake(1));
    assert_eq!(app.status, "Take 2 plays in bar 2");
    let keys: Vec<u8> = app.set.tracks[0].clips.iter().flat_map(|c| c.notes.iter().map(|n| n.key)).collect();
    assert_eq!(keys, [56, 57, 58, 59, 61, 62, 63, 64]);
}

/// A recording's takes are in sight as it's opened, and what's been done to one goes for the next.
#[test]
fn takes_of_a_recording() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
    let t = app.track.unwrap();
    let id = app.set.new_id();
    app.set.sounds.push(prismo_daw::model::Sound { id, name: "Voice".into(), path: "v.wav".into() });
    let x: Vec<f32> = (0..48000 * 2 * 22).map(|i| (i as f32 * 0.01).sin() * 0.3).collect();
    app.pool.sounds.insert(id, std::sync::Arc::new(prismo_daw::pool::Audio::new(x)));
    let c = prismo_daw::edit::lay_recording(&mut app.set, t, id, 0.0, 21.0, 0.0).unwrap();
    let _ = app.update(Message::OpenClip(c));
    shot(&app, "voice-all");
    for size in [SIZE, iced::Size::new(1100.0, 700.0)] {
        let _ = app.update(Message::Resized(size));
        let mut ui = Simulator::with_size(settings(), size, app.view());
        let b = ui.find("Take 1").unwrap().bounds();
        assert!(b.y + b.height < size.height - 60.0, "{size:?}: {b:?}");
    }
    let part = |app: &App| app.set.clip(c).unwrap().1.audio.clone().unwrap();
    let was = part(&app);
    let _ = app.update(Message::ClipGain(-6.0));
    let _ = app.update(Message::Released);
    drive(&mut app, |ui| {
        ui.click("Take 1").unwrap();
    });
    assert!(part(&app).offset != was.offset && part(&app).gain == -6.0);
    assert!(app.status.starts_with("Take 1 plays now"), "{}", app.status);
    // Dragged across the wave, one bar of it is another's, and that's the piece that's chosen.
    let y = {
        let mut ui = Simulator::with_size(settings(), SIZE, app.view());
        ui.find("Which take plays").unwrap().bounds().y + 80.0
    };
    let (from, to) = (iced::Point::new(12.0 + 364.0, y), iced::Point::new(12.0 + 728.0, y));
    drive(&mut app, |ui| {
        use iced::mouse::{Button, Event as M};
        ui.point_at(from);
        ui.simulate([iced::Event::Mouse(M::ButtonPressed(Button::Left))]);
        ui.point_at(to);
        ui.simulate([
            iced::Event::Mouse(M::CursorMoved { position: to }),
            iced::Event::Mouse(M::ButtonReleased(Button::Left)),
        ]);
    });
    let over = (app.set.loop_start, app.set.loop_end);
    shot(&app, "voice-part");
    drive(&mut app, |ui| assert!(ui.find("Only in bar 2, use").is_ok()));
    let _ = app.update(Message::CompTake(1));
    assert_eq!((app.set.loop_start, app.set.loop_end), over, "the loop's left alone");
    shot(&app, "voice-pieces");
    let clips = &app.set.track(t).unwrap().clips;
    let mut plays: Vec<_> = clips.iter().map(|c| (c.start, c.playing())).collect();
    plays.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert_eq!(plays, [(0.0, Some(0)), (4.0, Some(1)), (8.0, Some(0))]);
    let _ = app.update(Message::DeleteSelected);
    let left: Vec<_> = app.set.track(t).unwrap().clips.iter().map(|c| c.start).collect();
    assert_eq!(left, [0.0, 8.0], "Delete is for the piece that's open");
}

/// A song from before, with something backwards in it, is brought up to date as its sounds come
/// in; and the Backwards button turns round what's in the clip.
#[test]
fn backwards() {
    let mut set = Set::demo();
    let t = set.add_track_of("Voice", Kind::Audio, Instrument::kit());
    let id = set.new_id();
    set.sounds.push(prismo_daw::model::Sound { id, name: "Voice".into(), path: "v.wav".into() });
    let c = set.add_clip(t, 0.0, 4.0).unwrap();
    let old = prismo_daw::model::AudioPart { sound: id, offset: 1.0, from_end: true, ..Default::default() };
    set.clip_mut(c).unwrap().audio = Some(old);
    let set = Set::from_json(&set.to_json()).unwrap();
    let mut app = App::new(set, None, false);
    let x = (0..48000 * 2 * 10).map(|i| (i as f32 * 0.01).sin() * i as f32 / 960000.0).collect();
    let _ = app.update(Message::SoundsLoaded(vec![(id, Ok(std::sync::Arc::new(prismo_daw::pool::Audio::new(x))))]));
    let part = |app: &App| app.set.clip(c).unwrap().1.audio.clone().unwrap();
    assert!(part(&app).reverse && !part(&app).from_end && (part(&app).offset - 9.0).abs() < 0.01, "{:?}", part(&app));
    let _ = app.update(Message::OpenClip(c));
    shot(&app, "backwards");
    let secs = 4.0 * 60.0 / app.set.tempo;
    let _ = app.update(Message::ClipReverse);
    assert!(!part(&app).reverse && (part(&app).offset - (9.0 - secs)).abs() < 0.01, "{:?}", part(&app));
}

/// Notes recorded with nothing to keep time to get a click, and not otherwise.
#[test]
fn a_click_when_theres_nothing_else() {
    let mut app = App::new(prismo_daw::ui::template("beat"), None, false);
    app.set.tracks[0].clips.clear();
    let (drums, bass) = (app.set.tracks[0].id, app.set.tracks[1].id);
    assert!(!app.needs_click(0.0), "nothing's to be recorded");
    app.set.track_mut(bass).unwrap().arm = true;
    assert!(app.needs_click(0.0));
    // A beat to play to is enough; but not one that's muted, or over by then.
    let c = app.set.add_clip(drums, 0.0, 4.0).unwrap();
    assert!(app.needs_click(0.0), "it's empty");
    app.set.clip_mut(c).unwrap().notes.push(Default::default());
    assert!(!app.needs_click(0.0));
    app.set.track_mut(drums).unwrap().mute = true;
    assert!(app.needs_click(0.0));
    app.set.track_mut(drums).unwrap().mute = false;
    app.set.looping = false;
    assert!(app.needs_click(8.0));
    // The song's own click will do; and a microphone would hear one.
    app.set.metronome = true;
    assert!(!app.needs_click(8.0));
    app.set.metronome = false;
    let voice = app.set.add_track_of("Voice", Kind::Audio, Instrument::kit());
    app.set.track_mut(voice).unwrap().arm = true;
    assert!(!app.needs_click(8.0));
}

/// A mistake in a recording is dragged across and taken out, with the rest where it was, or moved up.
#[test]
fn a_mistake_is_taken_out_of_a_recording() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
    let t = app.track.unwrap();
    (app.set.tempo, app.set.looping) = (120.0, false);
    let c = prismo_daw::edit::lay_recording(&mut app.set, t, 7001, 0.0, 20.0, 0.0).unwrap();
    let _ = app.update(Message::OpenClip(c));
    shot(&app, "recording-to-cut");
    let y = PANEL_TOP + 110.0;
    drive(&mut app, |ui| drag(ui, Point::new(400.0, y), Point::new(560.0, y)));
    let (_, (a, b)) = app.part.expect("something's marked");
    assert!(a > 5.0 && b > a + 2.0 && b < 25.0, "{a} {b}");
    shot(&app, "recording-marked");
    // Where each piece is, and from what moment in the recording it plays.
    let pieces = |app: &App| -> Vec<(f64, f64, f64)> {
        let mut v: Vec<_> = app.set.track(t).unwrap().clips.iter().collect();
        v.sort_by(|a, b| a.start.total_cmp(&b.start));
        v.iter().map(|c| (c.start, c.length, c.audio.as_ref().unwrap().offset)).collect()
    };
    let near = |a: &[(f64, f64, f64)], b: &[(f64, f64, f64)]| {
        a.len() == b.len()
            && a.iter().zip(b).all(|(x, y)| (x.0 - y.0).abs() + (x.1 - y.1).abs() + (x.2 - y.2).abs() < 1e-6)
    };
    // Delete takes out what's marked, and only that.
    let _ = app.update(Message::DeleteSelected);
    let want = [(0.0, a, 0.0), (b, 40.0 - b, b / 2.0)];
    assert!(near(&pieces(&app), &want), "{:?} and not {want:?}", pieces(&app));
    assert!(app.status.contains("the rest stays in time"), "{}", app.status);
    assert!((app.open_clip().unwrap().1.start - b).abs() < 1e-6, "on to what's after");
    assert!((app.playhead - (a - 4.0)).abs() < 1e-6, "two seconds before it: {}", app.playhead);
    let _ = app.update(Message::Undo);
    let _ = app.update(Message::OpenClip(c));
    let _ = app.update(Message::MarkPart(Some((a, b))));
    drive(&mut app, |ui| {
        ui.click("Take it out and close the gap").unwrap();
    });
    let want = [(0.0, a, 0.0), (a, 40.0 - b, b / 2.0)];
    assert!(near(&pieces(&app), &want), "{:?} and not {want:?}", pieces(&app));
    // Another, earlier: what's been cut already comes along too.
    let _ = app.update(Message::OpenClip(c));
    let _ = app.update(Message::MarkPart(Some((1.0, 2.0))));
    let _ = app.update(Message::CutMarked(true));
    let now = pieces(&app);
    let end = now.last().map(|p| p.0 + p.1).unwrap();
    assert!(now.len() == 3 && (end - (40.0 - (b - a) - 1.0)).abs() < 1e-6, "{now:?}");
    assert!(now.windows(2).all(|w| (w[0].0 + w[0].1 - w[1].0).abs() < 1e-6), "no gaps: {now:?}");
    assert_eq!(prismo_daw::ui::tips::missing(), Vec::<String>::new());
}
