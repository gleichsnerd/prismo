// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
use super::*;

/// As if it had been recording on a track of this song, these keys having been played.
fn recording(track: usize, keys: &[u8]) -> App {
    let mut app = App::new(Set::demo(), None, false);
    let id = app.set.tracks[track].id;
    let _ = app.update(Message::SelectTrack(id));
    app.set.looping = false;
    app.set.tracks[track].arm = true;
    (app.recording, app.playing, app.rec_from, app.playhead) = (true, true, Some(20.0), 28.0);
    for (i, k) in keys.iter().enumerate() {
        let at = 20.0 + i as f64;
        for (beat, on) in [(at, true), (at + 0.5, false)] {
            let what = audio::Played::Note;
            app.rec_notes.push(RecNote { beat, pass: 0, key: *k, velocity: 0.8, on, what, who: 0 });
        }
    }
    app
}

/// Round a clip that loops, what's played is in it at once, and Undo takes off a round at a time.
#[test]
fn layers_over_a_clip_that_goes_round() {
    let mut app = App::new(Set::demo(), None, false);
    let (t, start) = (app.set.tracks[0].id, app.set.tracks[0].clips[0].start);
    let c = app.set.tracks[0].clips[0].id;
    let _ = app.update(Message::OpenClip(c));
    app.playing = true;
    let _ = app.update(Message::LoopClip);
    app.set.track_mut(t).unwrap().arm = true;
    (app.recording, app.rec_from, app.playhead) = (true, Some(start), start + 3.0);
    let own = app.kept();
    let count = |app: &App| app.set.clip(c).unwrap().1.notes.len();
    let was = count(&app);
    let hit = |app: &mut App, pass: u32, beat: f64, on: bool| {
        let what = audio::Played::Note;
        app.rec_notes.push(RecNote { beat, pass, key: 61, velocity: 0.8, on, what, who: 0 });
        let _ = app.update(Message::Tick);
    };
    hit(&mut app, 0, start + 1.0, true);
    assert_eq!(count(&app), was, "it's not over yet");
    let mut ui = iced_test::simulator(app.view());
    assert!(ui.find("Stop").is_ok() && ui.find("Play").is_err() && ui.find("Pause").is_err());
    drop(ui);
    hit(&mut app, 0, start + 1.5, false);
    hit(&mut app, 0, start + 2.0, true);
    hit(&mut app, 0, start + 2.5, false);
    assert_eq!(count(&app), was + 2, "seen as it's played");
    // A click somewhere else, or a key, doesn't take it out of the loop.
    let at = app.playhead;
    for m in [Message::Seek(200.0), Message::Key("Home".into()), Message::Key("Shift+Right".into())] {
        let _ = app.update(m);
        assert_eq!((app.playhead, app.recording, app.clip_loops().is_some()), (at, true, true));
        assert!(app.status.starts_with("Still recording"), "{}", app.status);
    }
    // Held past the end of the loop, it ends there.
    let end = app.set.loop_end;
    hit(&mut app, 1, end - 0.5, true);
    hit(&mut app, 2, start + 0.25, false);
    let n = app.set.clip(c).unwrap().1.notes.iter().rfind(|n| n.key == 61).unwrap().clone();
    assert_eq!((n.start + start, n.length), (end - 0.5, 0.5));
    // The last time round goes, and it's still recording.
    let _ = app.update(Message::Undo);
    assert_eq!((count(&app), app.recording), (was + 2, true), "{}", app.status);
    hit(&mut app, 2, start + 1.0, true);
    hit(&mut app, 2, start + 1.5, false);
    // Held when it's stopped, it's kept.
    hit(&mut app, 3, start + 2.0, true);
    let _ = app.update(Message::Stop);
    assert_eq!(count(&app), was + 4);
    assert!(app.status.starts_with("Added 3 layers"), "{}", app.status);
    assert_eq!(app.set.tracks[0].clips.len(), own.tracks[0].clips.len());
    for left in [3, 2, 0] {
        let _ = app.update(Message::Undo);
        assert_eq!(count(&app), was + left);
    }
    assert_eq!(app.kept(), own);
}

/// Nothing that's pressed while it records loses what's played, or moves what it's played to.
#[test]
fn a_recording_is_not_disturbed() {
    let others: Vec<fn(&App) -> Message> = vec![
        |a| Message::OpenClip(a.set.tracks[1].clips[0].id),
        |_| Message::CloseEditor,
        |_| Message::ToggleLoop,
        |_| Message::LoopClip,
        |_| Message::SetLoop(0.0, 4.0),
        |_| Message::Nudge(5.0),
        |_| Message::BeatsPerBar(3),
        |a| Message::Arm(a.set.tracks[0].id),
        |_| Message::DeleteSelected,
        |a| Message::SelectTrack(a.set.tracks[1].id),
        |_| Message::SetView(View::Mixer),
    ];
    for (i, other) in others.into_iter().enumerate() {
        let mut app = App::new(Set::demo(), None, false);
        let (t, c) = (app.set.tracks[0].id, app.set.tracks[0].clips[0].id);
        let _ = app.update(Message::OpenClip(c));
        app.playing = true;
        let _ = app.update(Message::LoopClip);
        app.set.track_mut(t).unwrap().arm = true;
        (app.recording, app.rec_from, app.playhead) = (true, Some(0.0), 3.0);
        let loop_of = |a: &App| (a.set.loop_start, a.set.loop_end, a.set.looping, a.set.tempo, a.set.beats_per_bar);
        let (was, notes) = (loop_of(&app), app.set.clip(c).unwrap().1.notes.len());
        let m = other(&app);
        let _ = app.update(m);
        assert_eq!((loop_of(&app), app.clip_loops()), (was, Some((c, false))), "{i}");
        assert_eq!(app.playable().map(|t| t.id), Some(t), "{i}: the letters are for what records");
        for (beat, on) in [(1.0, true), (1.5, false)] {
            let what = audio::Played::Note;
            app.rec_notes.push(RecNote { beat, pass: 0, key: 61, velocity: 0.8, on, what, who: 0 });
        }
        let _ = app.update(Message::Tick);
        let _ = app.update(Message::Stop);
        assert_eq!(app.set.clip(c).unwrap().1.notes.len(), notes + 1, "{i}");
    }
    // To export it, it's stopped, with what's been played kept.
    let mut app = recording(0, &[60, 62]);
    let was = app.set.tracks[0].clips.len();
    let _ = app.update(Message::ExportOpen);
    assert_eq!((app.recording, app.set.tracks[0].clips.len()), (false, was + 1));
}

#[test]
fn nothing_played_is_said() {
    let mut app = recording(0, &[]);
    let was = app.set.tracks[0].clips.len();
    let _ = app.update(Message::Stop);
    assert!(app.status.contains("Nothing was played") && app.status.contains("Keys"), "{}", app.status);
    assert_eq!(app.set.tracks[0].clips.len(), was);
    let mut app = recording(0, &[60, 62]);
    let _ = app.update(Message::Stop);
    assert!(app.status.starts_with("Recorded"), "{}", app.status);
    assert_eq!(app.set.tracks[0].clips.len(), was + 1);
}

/// Played a little out of time, it can be put right at once; played well, nothing's offered.
#[test]
fn loose_playing_can_be_tidied() {
    let mut app = recording(0, &[60, 62, 64, 65]);
    let _ = app.update(Message::Stop);
    assert!(app.loose().is_empty());
    let mut app = recording(0, &[60, 62, 64, 65]);
    for (i, n) in app.rec_notes.iter_mut().enumerate() {
        n.beat += [0.07, 0.07, -0.05, -0.05, 0.08, 0.08, 0.04, 0.04][i];
    }
    let _ = app.update(Message::Stop);
    let c = app.loose()[0];
    let was = app.set.clip(c).unwrap().1.notes.clone();
    let _ = app.update(Message::InTime);
    let starts: Vec<f64> = app.set.clip(c).unwrap().1.notes.iter().map(|n| n.start).collect();
    assert!(starts.iter().all(|s| (s - s.round()).abs() < 1e-6), "{starts:?}");
    assert!(app.loose().is_empty() && app.status.contains("on the beat"));
    let _ = app.update(Message::Undo);
    assert_eq!(app.set.clip(c).unwrap().1.notes, was);
}

/// Played over a clip, only what's been played is put in time, and what was early for the end
/// goes to the start; and that's so whether or not the clip goes round.
#[test]
fn a_loose_layer_can_be_tidied() {
    for round in [true, false] {
        let mut app = App::new(Set::demo(), None, false);
        let t = app.set.tracks[0].id;
        let (c, start) = (app.set.tracks[0].clips[0].id, app.set.tracks[0].clips[0].start);
        // What's there isn't quite in time, and that's how it's meant.
        app.set.clip_mut(c).unwrap().notes.iter_mut().for_each(|n| n.start += 0.05);
        let _ = app.update(Message::OpenClip(c));
        app.playing = true;
        if round {
            let _ = app.update(Message::LoopClip);
        } else {
            app.set.looping = false;
        }
        app.set.track_mut(t).unwrap().arm = true;
        let own = app.set.clip(c).unwrap().1.notes.clone();
        (app.recording, app.rec_from, app.playhead) = (true, Some(start), start + 3.0);
        for at in [1.06, 1.94, 3.07, 3.93] {
            for (beat, on) in [(start + at, true), (start + at + 0.5, false)] {
                let what = audio::Played::Note;
                app.rec_notes.push(RecNote { beat, pass: 0, key: 61, velocity: 0.8, on, what, who: 0 });
            }
        }
        let _ = app.update(Message::Stop);
        assert_eq!(app.loose(), [c], "{round}: {}", app.status);
        let _ = app.update(Message::InTime);
        let notes = &app.set.clip(c).unwrap().1.notes;
        assert_eq!(notes[..own.len()], own, "the rest is let be");
        let starts: Vec<f64> = notes[own.len()..].iter().map(|n| n.start).collect();
        assert_eq!(starts, [1.0, 2.0, 3.0, 4.0]);
        assert!(app.loose().is_empty());
        // Taken back altogether, there's nothing to tidy.
        let _ = app.update(Message::Undo);
        let _ = app.update(Message::Undo);
        assert_eq!(app.set.clip(c).unwrap().1.notes, own);
        assert!(app.loose().is_empty());
    }
}

/// Played again over the last try, it's added to it; and one press has it be instead.
#[test]
fn another_try_can_be_instead() {
    let mut app = recording(0, &[60, 62]);
    let _ = app.update(Message::Stop);
    assert!(app.played_over().is_empty(), "it was empty there");
    let c = app.set.tracks[0].clips.last().unwrap().id;
    let keys = |app: &App| app.set.clip(c).unwrap().1.notes.iter().map(|n| n.key).collect::<Vec<_>>();
    (app.recording, app.playing, app.rec_from, app.playhead) = (true, true, Some(20.0), 28.0);
    for (i, k) in [70, 71, 72].iter().enumerate() {
        let at = 20.0 + i as f64;
        for (beat, on) in [(at, true), (at + 0.5, false)] {
            let what = audio::Played::Note;
            app.rec_notes.push(RecNote { beat, pass: 0, key: *k, velocity: 0.8, on, what, who: 0 });
        }
    }
    let _ = app.update(Message::Stop);
    assert_eq!(keys(&app), [60, 62, 70, 71, 72], "{}", app.status);
    assert_eq!(app.played_over().len(), 1);
    assert_eq!(app.playhead, 20.0, "where it was begun, to hear it or try again");
    // Put in time first, which is new is known still.
    app.set.clip_mut(c).unwrap().notes.iter_mut().skip(2).for_each(|n| n.start += 0.06);
    app.fresh.iter_mut().for_each(|f| f.1.start += 0.06);
    assert_eq!(app.loose(), [c]);
    let _ = app.update(Message::InTime);
    assert!(app.loose().is_empty() && app.played_over().len() == 1);
    let _ = app.update(Message::OnlyNew);
    assert_eq!(keys(&app), [70, 71, 72]);
    assert!(app.played_over().is_empty(), "it's done");
    let takes = &app.set.clip(c).unwrap().1.takes;
    assert_eq!((takes.len(), takes[0].notes.len(), app.set.clip(c).unwrap().1.playing()), (2, 2, Some(1)));
    let _ = app.update(Message::Undo);
    assert_eq!(keys(&app), [60, 62, 70, 71, 72]);
}

/// In a song that goes round, playing over the last try adds to it as it goes; and one press has it
/// be instead, unless it's a clip that's looped to be built up.
#[test]
fn another_try_round_the_loop() {
    for built_up in [false, true] {
        let mut app = App::new(Set::demo(), None, false);
        let (t, c) = (app.set.tracks[0].id, app.set.tracks[0].clips[0].id);
        (app.set.loop_start, app.set.loop_end, app.set.looping) = (0.0, 16.0, true);
        app.set.track_mut(t).unwrap().arm = true;
        if built_up {
            let _ = app.update(Message::OpenClip(c));
            app.playing = true;
            let _ = app.update(Message::LoopClip);
        }
        let had = app.set.clip(c).unwrap().1.notes.len();
        (app.recording, app.playing, app.rec_from, app.playhead) = (true, true, Some(0.0), 9.0);
        for (pass, at) in [(0, 1.0), (1, 2.0)] {
            for (beat, on) in [(at, true), (at + 0.5, false)] {
                let what = audio::Played::Note;
                app.rec_notes.push(RecNote { beat, pass, key: 90, velocity: 0.8, on, what, who: 0 });
            }
        }
        let _ = app.update(Message::Stop);
        assert_eq!(app.set.clip(c).unwrap().1.notes.len(), had + 2, "{}", app.status);
        assert_eq!((app.played_over().is_empty(), app.playhead == 0.0), (built_up, !built_up));
        if !built_up {
            let _ = app.update(Message::OnlyNew);
            assert_eq!(app.set.clip(c).unwrap().1.notes.len(), 2);
        }
    }
}

/// A chord's told by one of its notes, and another that fits takes its place, to try one after another.
#[test]
fn a_chord_is_swapped() {
    let mut app = App::new(Set::demo(), None, false);
    let clip = app.set.tracks[0].clips[0].id;
    let _ = app.update(Message::OpenClip(clip));
    let _ = app.update(Message::OtherChords);
    assert!(app.menu.is_none() && app.status.starts_with("Click a note of the chord"), "{}", app.status);
    let _ = app.update(Message::NoteMenu(Some(0)));
    let (of, name) = app.chord_in_hand().unwrap();
    assert_eq!((of.len(), name.as_deref()), (3, Some("A minor")));
    let was = app.set.clip(clip).unwrap().1.notes.clone();
    let _ = app.update(Message::OtherChords);
    for (root, minor, said) in [(5, false, "F major"), (0, false, "C major")] {
        let _ = app.update(Message::MenuDo(vec![Message::SwapChord(root, minor)]));
        assert_eq!(app.chord_in_hand().unwrap().1.as_deref(), Some(said));
        assert!(app.menu.is_some(), "there to try another");
    }
    let now = &app.set.clip(clip).unwrap().1.notes;
    assert!(now[3..] == was[3..], "only that one");
    // The first one again is just as it was.
    let _ = app.update(Message::MenuDo(vec![Message::SwapChord(9, true)]));
    assert_eq!(app.set.clip(clip).unwrap().1.notes, was);
    let _ = app.update(Message::Undo);
    let _ = app.update(Message::Undo);
    let _ = app.update(Message::Undo);
    assert_eq!(app.set.clip(clip).unwrap().1.notes, was);
}

/// With a clip's notes showing, clicking another clip shows that one's.
#[test]
fn whats_chosen_is_whats_open() {
    let mut app = App::new(Set::demo(), None, false);
    let clips: Vec<u64> = app.set.tracks.iter().filter_map(|t| Some(t.clips.first()?.id)).collect();
    let _ = app.update(Message::OpenClip(clips[0]));
    let _ = app.update(Message::SelectClip(Some(clips[1])));
    assert_eq!((app.open, &app.selected[..]), (Some(clips[1]), &clips[1..2]));
    // Not away from what's being recorded, and nothing's opened that wasn't.
    app.recording = true;
    let _ = app.update(Message::SelectClip(Some(clips[0])));
    assert_eq!(app.open, Some(clips[1]));
    app.recording = false;
    let _ = app.update(Message::CloseEditor);
    let _ = app.update(Message::SelectClip(Some(clips[1])));
    assert_eq!(app.open, None);
    // While one goes round, another that's only clicked doesn't take its place; twice, and it does.
    let _ = app.update(Message::OpenClip(clips[0]));
    app.playing = true;
    let _ = app.update(Message::LoopClip);
    let _ = app.update(Message::SelectClip(Some(clips[1])));
    assert_eq!((app.clip_loops().map(|l| l.0), app.open), (Some(clips[0]), Some(clips[0])));
    assert!(app.status.contains("keeps going round"), "{}", app.status);
    let _ = app.update(Message::OpenClip(clips[1]));
    assert_eq!(app.clip_loops().map(|l| l.0), Some(clips[1]));
    assert!(app.status.ends_with("goes round now"), "{}", app.status);
    let _ = app.update(Message::LoopClip);
    app.playing = false;
    // A run of presses on the speed is one thing to undo.
    let was = app.set.tempo;
    for _ in 0..5 {
        let _ = app.update(Message::Nudge(-1.0));
    }
    let _ = app.update(Message::Undo);
    assert_eq!(app.set.tempo, was);
    // But not with something else done in between.
    let _ = app.update(Message::Nudge(-1.0));
    let _ = app.update(Message::Mute(app.set.tracks[0].id));
    let _ = app.update(Message::Nudge(-1.0));
    let _ = app.update(Message::Undo);
    assert_eq!((app.set.tempo, app.set.tracks[0].mute), (was - 1.0, true));
}

/// Another part of the song isn't jumped to in the middle of a recording.
#[test]
fn no_jumping_about_while_it_records() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::AddMarker(8.0));
    (app.recording, app.playing, app.rec_from, app.playhead) = (true, true, Some(0.0), 3.0);
    let _ = app.update(Message::Launch(0));
    assert!(app.status.starts_with("Still recording"), "{}", app.status);
    (app.recording, app.playing) = (false, false);
    let _ = app.update(Message::Launch(0));
    assert!(app.playing && app.playhead == app.set.markers[0].beat);
}

/// A track called after its sound is called after the next one; a name it was given stays.
#[test]
fn a_track_is_called_what_it_plays() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::AddTrack(Kind::Instrument, Instrument::sampler("Grand piano")));
    let _ = app.update(Message::AddTrack(Kind::Instrument, Instrument::sampler("Harpsichord")));
    let (a, b) = (app.set.tracks[0].id, app.set.tracks[1].id);
    let name = |app: &App, id| app.set.track(id).unwrap().name.clone();
    let _ = app.update(Message::SetInstrument(a, "Real · Harp".into()));
    assert_eq!(name(&app, a), "Harp");
    let _ = app.update(Message::SetInstrument(b, "Real · Harp".into()));
    assert_eq!(name(&app, b), "Harp 2");
    let _ = app.update(Message::Undo);
    assert_eq!((name(&app, b), app.set.track(b).unwrap().instrument.label()), {
        ("Harpsichord".into(), "Real · Harpsichord".into())
    });
    let _ = app.update(Message::RenameTrack(a, "The tune".into()));
    let _ = app.update(Message::Released);
    let _ = app.update(Message::SetInstrument(a, "Real · Marimba".into()));
    assert_eq!(name(&app, a), "The tune");
}

/// The test sound's long enough to hear, never sudden, and never loud.
#[test]
fn a_test_sound() {
    let x = test_sound(48000.0);
    let top = x.iter().fold(0f32, |a, b| a.max(b.abs()));
    assert!((0.2..0.35).contains(&top) && x.len() / 2 > 48000, "{top}");
    assert!(x.chunks(2).zip(x.chunks(2).skip(1)).all(|(a, b)| (a[0] - b[0]).abs() < 0.05));
    // With nothing to play through, it goes where that's put right.
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::TestSound);
    assert!(app.tab == Tab::Setup && app.panel && app.status.contains("Plug something in"), "{}", app.status);
    assert!(!app.dirty);
}

/// With everything in the grid, Play is for a row of it; and with something on the timeline, for that.
#[test]
fn play_finds_whats_in_the_grid() {
    let mut app = App::new(Set::default(), None, false);
    assert_eq!(app.row_to_play(), None);
    let _ = app.update(Message::SetView(View::Clips));
    let _ = app.update(Message::AddTrack(Kind::Instrument, Instrument::kit()));
    let t = app.track.unwrap();
    // A clip with nothing in it isn't worth playing; the one that's chosen is what's played.
    let _ = app.update(Message::GridAdd(t, 0));
    assert_eq!(app.row_to_play(), None);
    for row in [1, 2] {
        let _ = app.update(Message::GridAdd(t, row));
        let id = app.set.track(t).unwrap().slots.iter().map(|s| s.clip.id).max().unwrap();
        app.set.clip_mut(id).unwrap().notes.push(Note { key: 36, start: 0.0, ..Default::default() });
    }
    for (at, want) in [(Some((t, 2)), 2), (Some((t, 0)), 1), (None, 1)] {
        app.launcher.at = at;
        assert_eq!(app.row_to_play(), Some(want));
    }
    // Whichever page it's pressed on.
    let _ = app.update(Message::SetView(View::Arrange));
    assert_eq!(app.row_to_play(), Some(1));
    app.playing = true;
    assert_eq!(app.row_to_play(), None);
    app.playing = false;
    let _ = app.update(Message::ReadyMade(t));
    assert_eq!(app.row_to_play(), None);
}

/// Getting ready to record isn't a step of its own: one Undo's for the recording, and the next for
/// what was done before it.
#[test]
fn there_is_a_count_to_sing_from() {
    let mut app = App::new(Set::demo(), None, false);
    assert!(!app.comes_in(8.0), "nothing's to be recorded");
    let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
    let id = app.track.unwrap();
    app.set.track_mut(id).unwrap().arm = true;
    assert!(app.comes_in(8.0) && app.comes_in(6.0));
    // With it playing already, it's from there and then.
    app.playing = true;
    assert!(!app.comes_in(8.0));
    app.playing = false;
    // To play with the keys, it's the same: there's the way from the mouse to them, too.
    let mut keys = App::new(Set::demo(), None, false);
    keys.set.tracks[3].arm = true;
    assert!(keys.comes_in(8.0));
    let _ = keys.update(Message::OpenClip(keys.set.tracks[3].clips[0].id));
    keys.playing = true;
    let _ = keys.update(Message::LoopClip);
    keys.playing = false;
    assert!(!keys.comes_in(8.0), "a clip that goes round comes round again");
    // From the start too: the count comes before it.
    assert!(app.comes_in(0.0) && app.comes_in(2.0));
    // Nor is there after the end, or with nothing to be heard.
    assert!(!app.comes_in(400.0));
    app.set.tracks.iter_mut().for_each(|t| t.mute = true);
    assert!(!app.comes_in(8.0));
}

#[test]
fn a_recording_is_one_step() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::AddTrack(Kind::Instrument, Instrument::prism(None)));
    let (steps, id) = (app.history_names().len(), app.track.unwrap());
    app.set_piano(true);
    app.arm_for_piano();
    app.quietly(|s| s.looping = false);
    assert!(app.set.track(id).unwrap().arm);
    assert_eq!(app.history_names().len(), steps);
    (app.recording, app.playing, app.rec_from, app.playhead) = (true, true, Some(0.0), 8.0);
    for (beat, on) in [(1.0, true), (2.0, false)] {
        let what = audio::Played::Note;
        app.rec_notes.push(RecNote { beat, pass: 0, key: 60, velocity: 0.8, on, what, who: 0 });
    }
    let _ = app.update(Message::Stop);
    assert_eq!((app.history_names().len(), app.set.track(id).unwrap().clips.len()), (steps + 1, 1));
    let _ = app.update(Message::Undo);
    let t = app.set.track(id).unwrap();
    assert!(t.clips.is_empty() && t.arm, "ready for another go");
    let _ = app.update(Message::Undo);
    assert!(app.set.track(id).is_none(), "and that's the track");
}

#[test]
fn undo_takes_away_the_take() {
    let mut app = recording(0, &[60, 62]);
    app.edit(|s| s.tempo = 99.0);
    let clips = app.set.tracks[0].clips.len();
    let _ = app.update(Message::Undo);
    assert!(!app.recording && !app.playing);
    assert_eq!((app.set.tracks[0].clips.len(), app.set.tempo), (clips, 99.0), "only the take: {}", app.status);
    let _ = app.update(Message::Redo);
    assert_eq!(app.set.tracks[0].clips.len(), clips + 1);
    // With nothing played there's nothing to take away.
    let mut app = recording(0, &[]);
    app.edit(|s| s.tempo = 99.0);
    let _ = app.update(Message::Undo);
    assert_eq!((app.recording, app.set.tempo), (false, 99.0));
}

#[test]
fn what_was_played_is_kept() {
    for m in [Message::New, Message::Template("band".into()), Message::RemoveTrack(Set::demo().tracks[0].id)] {
        let mut app = recording(0, &[60, 62]);
        app.dirty = true;
        let clips = app.set.tracks[0].clips.len();
        let _ = app.update(m.clone());
        if app.closing.is_some() {
            let _ = app.update(Message::Close(Close::Lose));
        }
        assert!(!app.recording, "{m:?}");
        let _ = app.update(Message::Undo);
        assert_eq!(app.set.tracks[0].clips.len(), clips + 1, "{m:?}: undone, it's there with the take");
    }
}

#[test]
fn a_silent_microphone_is_said() {
    let dir = std::env::temp_dir().join(format!("prismo-silent-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (loud, says) in [
        (0.0f32, "Couldn't hear anything"),
        (0.2, "Recorded. "),
        (0.01, "Recorded, but very quietly"),
        (1.2, "Recorded, but too loud"),
    ] {
        let mut app = App::new(Set::demo(), None, false);
        let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
        let id = app.set.tracks.last().unwrap().id;
        app.edit(|s| s.track_mut(id).unwrap().arm = true);
        let file = dir.join(format!("{loud}.wav"));
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: app.rate as u32,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let mut w = hound::WavWriter::create(&file, spec).unwrap();
        for i in 0..48000 {
            w.write_sample((i as f32 * 0.05).sin() * loud).unwrap();
        }
        app.rec_files = vec![TakeFile::new(id, file, Some(w))];
        (app.rec_frames, app.recording, app.playing, app.playhead) = (48000, true, true, 4.0);
        let _ = app.update(Message::Stop);
        assert!(app.status.starts_with(says), "{loud}: {}", app.status);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A microphone that's off is said while it's recording, not after a whole song's been sung to it.
#[test]
fn silence_is_said_while_it_records() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
    let track = app.track.unwrap();
    app.set.track_mut(track).unwrap().arm = true;
    let take = |wave| TakeFile::heard(track, wave);
    (app.recording, app.playing, app.rec_from, app.playhead) = (true, true, Some(0.0), 2.0);
    app.status = app.recording_line();
    app.rec_files = vec![take(vec![0.0; WAVES])];
    let _ = app.update(Message::Tick);
    assert!(app.status.starts_with("Recording"), "it's early yet: {}", app.status);
    app.rec_files[0].wave = vec![0.0; WAVES * 4];
    let _ = app.update(Message::Tick);
    assert!(app.status.starts_with(NO_SOUND_IN) && footer::bad_news(&app.status), "{}", app.status);
    // It's switched on
    app.rec_files[0].wave.push(0.1);
    let _ = app.update(Message::Tick);
    assert!(app.status.starts_with("Recording"), "{}", app.status);
    // A rest in the middle's only a rest.
    app.rec_files[0].wave.extend([0.0; WAVES * 10]);
    let _ = app.update(Message::Tick);
    assert!(app.status.starts_with("Recording"), "{}", app.status);
    app.rec_files.clear();
}

/// Recorded again in the same place, the new one's heard, and the one before can be gone back to;
/// but silence takes nobody's place, nor does singing to something brought in.
#[test]
fn again_is_instead() {
    let dir = std::env::temp_dir().join(format!("prismo-again-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let sing = |app: &mut App, id: u64, name: &str, loud: f32| {
        app.set.track_mut(id).unwrap().arm = true;
        let file = dir.join(name);
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: app.rate as u32,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let mut w = hound::WavWriter::create(&file, spec).unwrap();
        for i in 0..app.rate as usize * 4 {
            w.write_sample((i as f32 * 0.05).sin() * loud).unwrap();
        }
        app.rec_files = vec![TakeFile::new(id, file, Some(w))];
        (app.rec_frames, app.recording, app.playing) = (app.rate as usize * 4, true, true);
        (app.rec_audio_from, app.playhead) = (0.0, 4.0);
        let _ = app.update(Message::Stop);
    };
    let song = || {
        let mut app = App::new(Set { looping: false, ..Set::default() }, None, false);
        let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
        let id = app.track.unwrap();
        (app, id)
    };
    let clips = |app: &App| app.set.tracks[0].clips.iter().map(|c| c.takes.len()).collect::<Vec<_>>();
    let (mut app, id) = song();
    sing(&mut app, id, "Song-Audio-1766700001.wav", 0.2);
    assert_eq!(clips(&app), [0]);
    sing(&mut app, id, "Song-Audio-1766700002.wav", 0.2);
    assert_eq!(clips(&app), [2], "{}", app.status);
    assert!(app.status.starts_with("This one plays now"), "{}", app.status);
    assert_eq!(app.set.tracks[0].clips[0].playing(), Some(1));
    // The one before's a click away, or an Undo.
    let _ = app.update(Message::OpenClip(app.set.tracks[0].clips[0].id));
    let _ = app.update(Message::UseTake(0));
    assert_eq!(app.set.tracks[0].clips[0].playing(), Some(0));
    let _ = app.update(Message::Undo);
    let _ = app.update(Message::Undo);
    assert_eq!(clips(&app), [0]);
    // The microphone was off.
    sing(&mut app, id, "Song-Audio-1766700003.wav", 0.0);
    assert_eq!(clips(&app), [0], "what was good is there still, with nothing over it");
    assert!(app.status.starts_with("Couldn't hear anything"), "{}", app.status);
    // Something to sing to.
    let (mut app, id) = song();
    sing(&mut app, id, "backing.wav", 0.2);
    sing(&mut app, id, "Song-Audio-1766700004.wav", 0.2);
    assert_eq!(clips(&app), [0, 0]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// What's been brought in to sing to isn't sung on top of; another take of one's own is.
#[test]
fn a_backing_track_has_one_beside_it() {
    for (path, name, beside) in [("/x/band.wav", "band", true), ("/x/Song-Audio-1766700001.wav", "Audio take", false)] {
        let mut app = App::new(Set { looping: false, ..Set::default() }, None, false);
        let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
        let first = app.track.unwrap();
        app.set.sounds.push(Sound { id: 7001, name: name.into(), path: path.into() });
        edit::lay_recording(&mut app.set, first, 7001, 0.0, 8.0, 0.0);
        app.beside_the_backing();
        assert_eq!((app.set.tracks.len(), app.track != Some(first)), (1 + beside as usize, beside), "{name}");
        // After it's over, there's nothing to be on top of.
        let n = app.set.tracks.len();
        (app.track, app.playhead) = (Some(first), 100.0);
        app.beside_the_backing();
        assert_eq!(app.set.tracks.len(), n);
    }
}

/// What's being recorded is seen as it comes, this time round the loop and no more.
#[test]
fn a_recording_is_seen_as_it_comes() {
    let mut app = App::new(Set { looping: true, loop_end: 4.0, tempo: 120.0, ..Set::default() }, None, false);
    let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
    let track = app.track.unwrap();
    app.rec_files = vec![TakeFile::heard(track, vec![0.5; 170])];
    (app.recording, app.rec_from, app.playhead) = (true, Some(2.0), 3.0);
    let seen = |app: &App| app.recording_waves().first().map(|w| w.1.len());
    assert_eq!((app.recording_span(), seen(&app)), (Some((2.0, 3.0)), Some(25)), "half a second");
    (app.rec_rounds, app.playhead) = (1, 1.0);
    assert_eq!((app.recording_span(), seen(&app)), (Some((0.0, 1.0)), Some(25)));
    app.recording = false;
    assert!(app.recording_waves().is_empty());
}

/// The bar before a recording is a wait, and looks like one: it isn't the loop come round, with nothing
/// heard. Stopped too soon, that's said.
#[test]
fn the_bar_before_it_records_is_seen_to_be_one() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
    let track = app.track.unwrap();
    app.set.track_mut(track).unwrap().arm = true;
    let (mut player, handle) = audio::player_with_input(app.rate, None);
    app.player = Some(handle);
    app.sync();
    let mut out = vec![0.0; 9600];
    app.send(Command::Seek(8.0));
    player.process(&mut out);
    let _ = app.update(Message::Tick);
    assert_eq!(app.playhead, 8.0);
    // As the red button does, with a sound card.
    let tracks = audio::Recorded::of(&app.set);
    app.rec_files = vec![TakeFile::new(track, PathBuf::new(), None)];
    (app.recording, app.playing, app.rec_from, app.rec_led) = (true, true, Some(8.0), true);
    app.send(Command::Record { from: 8.0, count_in: 4.0, tracks });
    player.process(&mut out);
    let _ = app.update(Message::Tick);
    assert_eq!((app.clicks_to_go(), app.recording_span()), (Some(4), Some((8.0, 8.0))));
    assert_eq!(app.rec_rounds, 0, "it only went back to come in");
    // A bar at 112 is a little over two seconds.
    for _ in 0..24 {
        player.process(&mut out);
        let _ = app.update(Message::Tick);
    }
    assert!(app.clicks_to_go().is_none() && app.recording_span().unwrap().1 > 8.0);
    // Round the loop, it's counted as it was.
    for _ in 0..50 {
        player.process(&mut out);
        let _ = app.update(Message::Tick);
    }
    assert_eq!(app.rec_rounds, 1);

    // Half a second's what was left of a try that was stopped as soon as it began.
    let dir = std::env::temp_dir().join(format!("prismo-soon-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for frames in [0, 24000] {
        let mut app = App::new(Set::demo(), None, false);
        let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
        let id = app.track.unwrap();
        let file = dir.join(format!("{frames}.wav"));
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: app.rate as u32,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let mut w = hound::WavWriter::create(&file, spec).unwrap();
        (0..frames * 2).for_each(|i| w.write_sample((i as f32 * 0.05).sin() * 0.2).unwrap());
        app.rec_files = vec![TakeFile::new(id, file, Some(w))];
        (app.rec_frames, app.recording, app.playing, app.rec_led) = (frames * 2, true, true, true);
        let _ = app.update(Message::Stop);
        assert!(app.status.starts_with("Nothing") && app.status.contains("get ready by"), "{}", app.status);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// It's the chosen track that's recorded, not the last one that was; but R lit by hand is meant.
#[test]
fn the_light_goes_with_the_choice() {
    let mut app = App::new(Set::demo(), None, false);
    let (a, b) = (app.set.tracks[0].id, app.set.tracks[1].id);
    let lit = |app: &App| app.set.tracks.iter().filter(|t| t.arm).map(|t| t.id).collect::<Vec<_>>();
    app.set.tracks[0].arm = true;
    (app.lit, app.track) = (Some(a), Some(a));
    app.relight();
    assert_eq!(lit(&app), [a], "again on the same");
    app.track = Some(b);
    app.relight();
    assert!(lit(&app).is_empty(), "free for the one that's chosen");
    let _ = app.update(Message::Arm(a));
    app.relight();
    assert_eq!(lit(&app), [a], "lit by hand");
}

/// Recording a synth with no keyboard plugged in, the letters play.
/// Stopped, it's back where the recording starts, and in sight, for Play to play it.
#[test]
fn play_plays_what_was_recorded() {
    let mut app = recording(0, &[60, 62]);
    app.scroll = 40.0;
    let _ = app.update(Message::Stop);
    let start = app.set.tracks[0].clips.last().unwrap().start;
    assert_eq!(app.playhead, start);
    assert!(app.scroll <= start, "in sight: {}", app.scroll);
    assert!(app.status.contains("Press Play to hear it"), "{}", app.status);
    // From a page that doesn't show it, where it is is said.
    let mut app = recording(0, &[60, 62]);
    let _ = app.update(Message::SetView(View::Studio));
    let _ = app.update(Message::Stop);
    assert!(app.status.starts_with("Recorded onto Pad, in Arrange. Press Play"), "{}", app.status);
    // With nothing played, it stays.
    let mut app = recording(0, &[]);
    let _ = app.update(Message::Stop);
    assert_eq!(app.playhead, 28.0);
}

/// On the Clips page with nothing on it, the red button's for playing the first clip in.
#[test]
fn the_first_clip_is_played_in() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::AddTrack(Kind::Instrument, Instrument::prism(None)));
    assert!(!app.record_in_square(), "not in Arrange");
    let _ = app.update(Message::SetView(View::Clips));
    app.playing = true;
    assert!(app.record_in_square() && app.taking_square());
    assert!(app.piano_on() && app.clicking, "with letters to play, and clicks to keep time");
    // What'd spoil it waits, and the letters are for it, whatever's looked at.
    let (synth, tempo) = (app.track, app.set.tempo);
    let _ = app.update(Message::Nudge(5.0));
    assert!(app.set.tempo == tempo && app.status.starts_with("Still recording"), "{}", app.status);
    let _ = app.update(Message::AddTrack(Kind::Instrument, Instrument::kit()));
    assert!(app.track != synth && app.playable().map(|t| t.id) == synth);
    app.track = synth;
    // Undo's for the recording, and not for what was done before it.
    let n = app.set.tracks.len();
    let _ = app.update(Message::Undo);
    assert!(!app.taking_square() && !app.clicking && app.set.tracks.len() == n, "{}", app.status);
    assert!(app.record_in_square() && app.clicking);
    // From another page, the red button ends it all the same.
    let _ = app.update(Message::SetView(View::Arrange));
    assert!(app.record_in_square() && app.status.starts_with("Until the next bar"), "{}", app.status);
    let _ = app.update(Message::SetView(View::Clips));
    let _ = app.update(Message::Undo);
    assert!(app.record_in_square());
    assert!(app.status.contains("Press the red button or the square to end it"), "{}", app.status);
    // Again, for its end.
    assert!(app.record_in_square() && app.status.starts_with("Until the next bar"), "{}", app.status);
    // With clips to start, it's for recording that.
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SetView(View::Clips));
    let _ = app.update(Message::GridFromSong);
    assert!(!app.record_in_square());
    // But with a new one open and nothing in it, that's to be played in.
    let drums = app.set.tracks[2].id;
    let _ = app.update(Message::GridAdd(drums, 5));
    let new = app.open.unwrap();
    app.playing = true;
    assert!(app.record_in_square() && app.taking_square() && app.track == Some(drums));
    app.launcher.taking = None;
    // Or an empty square that's only been chosen.
    let _ = app.update(Message::GridChoose(drums, 6));
    assert!(app.record_in_square());
    assert_eq!(app.launcher.taking.map(|t| (t.track, t.row)), Some((drums, 6)));
    app.launcher.taking = None;
    // But not once clips are being started: then it's that that's to be recorded.
    let first = app.set.tracks[0].slots[0].clip.id;
    let _ = app.update(Message::GridPress(first));
    assert!(app.empty_square().is_none() && !app.record_in_square());
    let _ = app.update(Message::OpenClip(new));
    let _ = app.update(Message::GridChoose(drums, 5));
    let _ = app.update(Message::AddNote { key: 36, start: 0.0, length: 0.25 });
    assert!(app.open == Some(new) && !app.record_in_square(), "it has something in it now");
    app.playing = false;
    assert!(app.recording_line().starts_with("Recording which clips"), "{}", app.recording_line());
    // And if none is, nothing's said to be recording any more.
    (app.recording, app.playing) = (true, true);
    app.status = app.recording_line();
    let _ = app.update(Message::Stop);
    assert!(app.status.starts_with("Nothing was recorded: no clip was started"), "{}", app.status);
}

#[test]
fn there_is_somewhere_to_record() {
    let mut app = App::new(Set::default(), None, false);
    assert!(!app.somewhere_to_record());
    assert!(app.status.starts_with("There's no track to record on yet. Choose Record"), "{}", app.status);
    let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
    let one = app.track;
    app.track = app.set.all_tracks().find(|t| t.kind == Kind::Master).map(|t| t.id);
    assert_ne!(app.track, one);
    assert!(app.somewhere_to_record());
    assert_eq!(app.track, one, "it's the only one it could be");
    // Of two, it's for you to say.
    let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
    app.track = None;
    assert!(app.somewhere_to_record() && app.track.is_none());
}

#[test]
fn letters_are_there_to_record_with() {
    let mut app = App::new(Set::demo(), None, false);
    let id = app.set.tracks[0].id;
    let _ = app.update(Message::SelectTrack(id));
    app.letters_to_play();
    assert!(app.piano_on());
    app.set_piano(false);
    // But not when it's a voice that's recorded.
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
    app.track = app.set.tracks.last().map(|t| t.id);
    app.letters_to_play();
    assert!(!app.piano_on());
}

/// A song with a track being recorded on, and that much of it come in so far.
fn singing(file: &std::path::Path, secs: f64) -> (App, u64) {
    let mut app = App::new(Set { looping: false, ..Set::default() }, None, false);
    let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
    let id = app.track.unwrap();
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: app.rate as u32,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    app.rec_files = vec![TakeFile::new(id, file.into(), Some(hound::WavWriter::create(file, spec).unwrap()))];
    (app.recording, app.playing, app.rec_audio_from, app.playhead) = (true, true, 4.0, 8.0);
    app.path = Some(file.with_file_name("song.prismo"));
    let sung: Vec<f32> = (0..(app.rate * secs) as usize * 2).map(|i| (i as f32 * 0.05).sin() * 0.2).collect();
    app.take_in(&sung);
    (app, id)
}

/// Prismo or the computer stops in the middle of a take: it's in the song when that's opened again.
#[test]
fn a_take_cut_off_comes_back() {
    let dir = std::env::temp_dir().join(format!("prismo-cut-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for track_saved in [true, false] {
        let file = dir.join(format!("Song-Audio-176670000{}.wav", track_saved as u8));
        let (mut app, id) = singing(&file, 3.5);
        let saved = if track_saved { app.set.to_json() } else { Set::default().to_json() };
        let song = app.path.clone().unwrap();
        // Gone, with nothing finished.
        std::mem::forget(std::mem::take(&mut app.rec_files));
        drop(app);
        let mut app = App::new(Set::default(), None, false);
        let _ = app.update(Message::Opened(Some((song.clone(), saved.clone()))));
        let t = &app.set.tracks[0];
        assert!(app.status.starts_with("Prismo stopped while you were recording"), "{}", app.status);
        assert_eq!((t.clips.len(), t.clips[0].start, t.id == id || !track_saved), (1, 4.0, true));
        let secs = app.pool.sounds.values().next().unwrap().frames as f64 / app.rate;
        assert_eq!(secs, 3.0, "all but the last moment");
        // Only the once, and it can be taken out again.
        let _ = app.update(Message::Undo);
        assert!(app.set.tracks.iter().all(|t| t.clips.is_empty()));
        let mut app = App::new(Set::default(), None, false);
        let _ = app.update(Message::Opened(Some((song, saved))));
        assert_eq!(app.status, "Opened");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// With no room left on the disk, that's said there and then, not after it's all been sung.
#[cfg(target_os = "linux")]
#[test]
fn a_full_disk_is_said_at_once() {
    let (mut app, _) = singing(std::path::Path::new("/dev/full"), 1.5);
    assert!(app.status.starts_with("Can't record any more") && footer::bad_news(&app.status), "{}", app.status);
    app.rec_files.clear();
}

/// What was recorded before it filled up is kept, and it's said that it isn't all of it.
#[test]
fn what_there_was_room_for_is_kept() {
    let dir = std::env::temp_dir().join(format!("prismo-room-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (mut app, id) = singing(&dir.join("Song-Audio-1766700009.wav"), 2.0);
    app.rec_files[0].fill_up();
    let _ = app.update(Message::Stop);
    assert!(app.status.starts_with("Couldn't record all of it"), "{}", app.status);
    assert_eq!(app.set.track(id).unwrap().clips.len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}
