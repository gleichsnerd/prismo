// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The grid: clips to start as you like, and turning that into a song.

use super::*;

/// The Stage's box does something the first time it's touched.
#[test]
fn the_stages_box_is_ready() {
    let mut app = App::new(Set::demo(), None, false);
    let pad = app.set.tracks[0].id;
    let _ = app.update(Message::SelectTrack(pad));
    let _ = app.update(Message::SetView(View::Stage));
    shot(&app, "stage-new");
    let before = app.set.tracks[0].instrument.clone();
    drive(&mut app, |ui| click(ui, Point::new(1300.0, 130.0)));
    assert!(app.set.tracks[0].instrument != before);
    // To the ends of it, and the dot's where it's taken hold of.
    for (at, want) in [(Point::new(1450.0, 104.0), (1.0, 1.0)), (Point::new(318.0, 355.0), (0.0, 0.0))] {
        drive(&mut app, |ui| click(ui, at));
        let (x, y) = app.xy_values();
        assert!((x - want.0).abs() < 0.01 && (y - want.1).abs() < 0.01, "{at:?}: {x} {y}");
        shot(&app, if want.0 > 0.5 { "stage-top-corner" } else { "stage-bottom-corner" });
    }
    // And from a loop, a song with parts to jump between is one press away.
    assert!(app.set.markers.is_empty());
    drive(&mut app, |ui| {
        ui.click("Make it a song").unwrap();
    });
    drive(&mut app, |ui| assert!(ui.find("Main again").is_ok() && ui.find("Make it a song").is_err()));
    shot(&app, "stage-song");
}

#[test]
fn a_grid_to_play_from() {
    use prismo_daw::ui::View;
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SetView(View::Clips));
    shot(&app, "clips-empty");
    drive(&mut app, |ui| {
        ui.click("Fill it from the timeline").unwrap();
    });
    assert_eq!(app.set.scenes.len(), 2, "clips start in two places");
    assert_eq!(app.set.tracks.iter().map(|t| t.slots.len()).sum::<usize>(), 4);
    // Its left end starts it, the rest opens it.
    let m = drive(&mut app, |ui| click(ui, square(1, 0, true)));
    let bass = app.set.tracks[1].slots[0].clip.id;
    assert!(matches!(m[..], [Message::GridPress(c), Message::GridRelease] if c == bass), "{m:?}");
    drive(&mut app, |ui| click(ui, square(1, 0, false)));
    assert_eq!(app.open, Some(bass));
    shot(&app, "clips");
    // An empty square: a click anywhere on it makes a clip that repeats.
    drive(&mut app, |ui| click(ui, square(1, 1, true)));
    assert_eq!(app.set.tracks[1].slots.len(), 2);
    let _ = app.update(Message::Undo);
    drive(&mut app, |ui| click(ui, square(1, 2, false)));
    assert_eq!(app.set.tracks[1].slots.len(), 2);
    assert!(app.set.scenes.len() >= 3 && app.open_clip().unwrap().1.looped.is_some());
    // Moved to another track, copied, deleted, and back.
    let clip = app.open.unwrap();
    drive(&mut app, |ui| drag(ui, square(1, 2, false), square(0, 3, false)));
    assert_eq!(app.set.slot(clip).unwrap().0.id, app.set.tracks[0].id);
    let _ = app.update(Message::Duplicate);
    assert_eq!(app.set.tracks[0].slots.len(), 3);
    let _ = app.update(Message::DeleteSelected);
    assert_eq!(app.set.tracks[0].slots.len(), 2);
    let _ = app.update(Message::Undo);
    assert_eq!(app.set.tracks[0].slots.len(), 3);
    // What follows it
    let _ = app.update(Message::GridChoose(app.set.tracks[1].id, 0));
    use prismo_daw::model::{Go, Launching, Then};
    let then = Some(Then { after: 16.0, go: Go::Random, chance: 0.5 });
    let _ = app.update(Message::Launching(bass, Launching { then, ..Default::default() }));
    shot(&app, "clips-then");
    // A tune from Browse lands in the grid, not on the timeline.
    let on_timeline = app.set.tracks.iter().map(|t| t.clips.len()).sum::<usize>();
    let _ = app.update(Message::ClipToGrid(app.set.tracks[2].clips[0].id));
    assert_eq!(app.set.tracks.iter().map(|t| t.clips.len()).sum::<usize>(), on_timeline);
    // A beat goes into an empty clip that's been made for it, if that's what's chosen.
    let drums = app.set.tracks[2].id;
    let _ = app.update(Message::GridAdd(drums, 6));
    let (n, blank) = (app.set.tracks[2].slots.len(), app.open.unwrap());
    let beat = prismo_daw::patterns::ALL.iter().position(|p| p.part.name() == "Drums").unwrap();
    let _ = app.update(Message::UsePattern(beat));
    let (t, c) = app.open_clip().unwrap();
    assert!(t.id == drums && t.slots.len() == n && !c.notes.is_empty(), "filled, and no other made: {}", app.status);
    assert!(app.set.clip(blank).is_none());
    let _ = app.update(Message::GridToSong(bass));
    assert!(app.view == View::Arrange && app.set.tracks[1].clips.len() == 2);
    // It all saves
    let again = Set::from_json(&app.set.to_json()).unwrap();
    assert_eq!(again, app.set);
    assert_eq!(prismo_daw::ui::tips::missing(), Vec::<String>::new());
}

#[test]
fn keeping_what_was_played() {
    use prismo_daw::audio::{Heard, On, RecNote, Turned};
    use prismo_daw::ui::View;
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SetView(View::Clips));
    let play = |app: &mut App, at: f64, key: u8, on: bool, playing: bool| {
        let note = RecNote { beat: at, pass: 0, key, velocity: 0.8, on, what: Default::default(), who: 0 };
        app.launcher.heard.push_back(Heard { note, playing });
    };
    let _ = app.update(Message::KeepPlayed);
    assert!(app.set.scenes.is_empty(), "nothing to keep");
    // While it plays: something long ago, then a phrase over bars 11 and 12 with a long last note.
    for (at, key, on) in
        [(3.0, 50, true), (3.5, 50, false), (40.02, 60, true), (41.0, 60, false), (42.0, 64, true), (47.9, 64, false)]
    {
        play(&mut app, at, key, on, true);
    }
    let _ = app.update(Message::KeepPlayed);
    let c = &app.set.tracks[0].slots[0].clip;
    assert_eq!((c.length, c.notes.len()), (8.0, 2));
    assert!((c.notes[0].start - 0.02).abs() < 1e-6 && c.notes[1].start == 2.0);
    // From a standstill, it's in seconds, and starts where the first note did.
    app.set.tempo = 120.0;
    for (at, on) in [(100.0, true), (100.4, false), (101.0, true), (101.3, false)] {
        play(&mut app, at, 62, on, false);
    }
    let _ = app.update(Message::KeepPlayed);
    let c = &app.set.tracks[0].slots[1].clip;
    assert_eq!((c.length, c.notes.len(), c.notes[0].start, c.notes[1].start), (4.0, 2, 0.0, 2.0));

    // What the grid played, onto the timeline: a clip started late, then quiet, then the song.
    let (t, clip) = (app.set.tracks[0].id, c.id);
    let turn = |beat, on, into| Turned { beat, track: t, on, into };
    app.launcher.turned =
        vec![turn(4.0, On::Clip { clip, since: 0.0 }, 1.0), turn(10.0, On::Nothing, 0.0), turn(12.0, On::Song, 0.0)];
    app.lay_down(16.0);
    let at: Vec<(f64, f64)> = app.set.tracks[0].clips.iter().map(|c| (c.start, c.length)).collect();
    assert!(at.contains(&(0.0, 4.0)) && at.contains(&(12.0, 4.0)) && at.contains(&(4.0, 6.0)), "{at:?}");
    let laid = app.set.tracks[0].clips.iter().find(|c| c.start == 4.0).unwrap();
    assert_eq!(laid.looped.unwrap().from, 1.0);
}

/// On Clips too there's something ready-made to begin with, one click away, and only till there's something there.
#[test]
fn something_ready_made_in_the_grid() {
    use prismo_daw::model::Instrument;
    let second = Point::new(222.0, 187.0);
    for (inst, name) in [(Instrument::kit(), "Four on the floor"), (Instrument::sampler("Grand piano"), "Held chords")]
    {
        let mut app = App::new(Set::default(), None, false);
        let _ = app.update(Message::SetView(View::Clips));
        let _ = app.update(Message::AddTrack(Kind::Instrument, inst));
        shot(&app, "grid-ready-made");
        drive(&mut app, |ui| click(ui, second));
        let slots = |app: &App| app.set.tracks[0].slots.iter().map(|s| s.clip.name.clone()).collect::<Vec<_>>();
        assert_eq!(slots(&app), [name]);
        drive(&mut app, |ui| assert!(ui.find("Another one").is_ok()));
        // The same square after is only a square.
        drive(&mut app, |ui| click(ui, second));
        assert_eq!((slots(&app).len(), app.set.tracks[0].slots[1].clip.notes.len()), (2, 0));
    }
}

/// Music that's only in the grid is one press from being a song, and a file that isn't silent.
#[test]
fn a_song_from_the_grid() {
    use prismo_daw::model::Instrument;
    let start = |tracks: &[Instrument]| {
        let mut app = App::new(Set::default(), None, false);
        let _ = app.update(Message::SetView(View::Clips));
        for i in tracks {
            let _ = app.update(Message::AddTrack(Kind::Instrument, i.clone()));
            let _ = app.update(Message::ReadyMade(app.track.unwrap()));
        }
        app
    };
    let ends = |app: &App| {
        let end = |t: &prismo_daw::model::Track| t.clips.iter().map(|c| c.start + c.length).fold(0.0, f64::max);
        app.set.tracks.iter().map(end).collect::<Vec<_>>()
    };
    let two = [Instrument::kit(), Instrument::sampler("Grand piano")];
    let mut app = start(&two);
    let was = app.set.clone();
    // Wherever else a loop's offered to be made into one.
    for go in [Message::SetView(View::Stage), Message::SetTab(prismo_daw::ui::Tab::Song)] {
        let _ = app.update(go);
        drive(&mut app, |ui| assert!(ui.find("Make it a song").is_ok()));
    }
    let _ = app.update(Message::SetTab(prismo_daw::ui::Tab::Devices));
    let _ = app.update(Message::SetView(View::Clips));
    let _ = app.update(Message::ExportOpen);
    shot(&app, "export-from-grid");
    drive(&mut app, |ui| {
        ui.click("Make it a song").unwrap();
    });
    drive(&mut app, |ui| assert!(ui.find("Export your song").is_ok() && ui.find("Make it a song").is_err()));
    assert!(app.set.markers.iter().any(|m| m.name == "Main") && app.set.length() > 100.0);
    assert_eq!(app.set.tracks[0].slots, was.tracks[0].slots, "the grid's as it was");
    let _ = app.update(Message::Undo);
    assert_eq!(app.set, was);
    // Two rows are two parts, one after another, and nothing stops part-way.
    for t in &was.tracks {
        let _ = app.update(Message::GridMove { clip: t.slots[0].clip.id, track: t.id, row: 1, copy: true });
    }
    assert_eq!(app.set.tracks[0].slots.len(), 2);
    let _ = app.update(Message::MakeSong);
    assert_eq!((ends(&app), app.set.markers.len(), app.set.looping), (vec![64.0; 2], 2, false), "{}", app.status);
    assert!(app.set.tracks.iter().all(|t| t.clips.len() == 2 && t.clips[1].start == 32.0));
    shot(&app, "song-from-rows");
    // One part by itself goes on the timeline, and it says what it wants.
    let mut app = start(&two[..1]);
    let _ = app.update(Message::MakeSong);
    assert!(ends(&app)[0] > 0.0 && app.status.contains("Add another track"), "{}", app.status);
    // Asked for by its name, it's the first thing found.
    let app = start(&two);
    for name in ["make it a song", "Add a drum track", "save as"] {
        let first = prismo_daw::ui::palette::matches(&app, name)[0].0.to_lowercase();
        assert!(first.starts_with(&name.to_lowercase()), "{name}: {first}");
    }
}

/// In a short window the Stage has room to play in: the panel's put away there, and is back after.
#[test]
fn room_on_the_stage() {
    for (high, stays) in [(620.0, false), (940.0, true)] {
        let mut app = App::new(Set::demo(), None, false);
        app.size = (1100.0, high);
        app.panel = true;
        let _ = app.update(Message::SetView(View::Stage));
        assert_eq!(app.panel, stays, "{high}");
        if !stays {
            shot(&app, "stage-short");
        }
        // It can be had all the same.
        let _ = app.update(Message::SetTab(Tab::Devices));
        assert!(app.panel);
        let _ = app.update(Message::TogglePanel);
        for next in [View::Studio, View::Stage, View::Arrange] {
            let _ = app.update(Message::SetView(next));
        }
        assert_eq!(app.panel, !stays, "as it was before");
    }
}

/// And onto the squares of the grid.
#[test]
fn sounds_are_dragged_into_the_grid() {
    use prismo_daw::{preview::Hear, ui::View};
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SetView(View::Clips));
    let _ = app.update(Message::SetTab(prismo_daw::ui::Tab::Browse));
    let beat = |name: &str| Hear::Pattern(prismo_daw::patterns::ALL.iter().position(|p| p.name == name).unwrap());
    let put = |app: &mut App, what: Hear, p: Point| {
        let _ = app.update(Message::PickUp(what));
        drive(app, |ui| release(ui, p));
        assert!(app.holding.is_none());
    };
    let row_of = |app: &App, t: usize, name: &str| {
        let slot = app.set.tracks[t].slots.iter().find(|s| s.clip.name == name)?;
        app.set.scenes.iter().position(|x| x.id == slot.scene)
    };
    let song = app.set.tracks[2].clips.clone();
    put(&mut app, beat("Trap"), square(2, 3, false));
    assert_eq!(row_of(&app, 2, "Trap"), Some(3));
    assert!(app.tab == prismo_daw::ui::Tab::Browse, "still there to drag the next from");
    assert_eq!(app.set.tracks[2].clips, song, "the song itself is as it was");
    // A full square keeps what it has.
    put(&mut app, beat("Funk"), square(2, 3, false));
    assert_eq!((row_of(&app, 2, "Trap"), row_of(&app, 2, "Funk")), (Some(3), Some(0)));
    // Over a track that can't play it, or none: a new track, in that row.
    put(&mut app, beat("Reggaeton"), square(0, 2, false));
    assert_eq!((app.set.tracks.len(), row_of(&app, 4, "Reggaeton")), (5, Some(2)));
    put(&mut app, beat("Trap"), Point::new(1150.0, square(0, 1, false).y));
    assert_eq!((app.set.tracks.len(), row_of(&app, 5, "Trap")), (6, Some(1)));
    // A sound changes what the track plays.
    let _ = app.update(Message::Undo);
    put(&mut app, Hear::Sound("Keys · Church organ".into()), square(0, 4, false));
    assert_eq!(app.set.tracks[0].instrument.label(), "Keys · Church organ");
    // The next thing added isn't sent to that row.
    let _ = app.update(Message::PickUp(beat("Half-time")));
    let _ = app.update(Message::TrackDrop);
    assert!(app.status.contains("drag it up"), "{}", app.status);
}

/// The song in the grid is a row for each part of it, each with all that's played there.
#[test]
fn a_song_fills_the_grid_part_by_part() {
    use prismo_daw::ui::View;
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("demo".into()));
    let song = app.set.clone();
    let _ = app.update(Message::SetView(View::Clips));
    let _ = app.update(Message::GridFromSong);
    let rows: Vec<&str> = app.set.scenes.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(rows, ["Start", "Build", "Main", "Break", "Main again", "End"]);
    shot(&app, "grid-of-the-demo");
    // Started and left to go round, a row plays the very notes the song does there.
    for (from, to, name) in prismo_daw::edit::parts(&song) {
        let scene = app.set.scenes.iter().find(|s| s.name == name).unwrap().id;
        for t in &song.tracks {
            let when = |x: f64| (x * 1000.0).round() as i64;
            let mut wanted: Vec<_> = t
                .clips
                .iter()
                .flat_map(|c| {
                    let c = c.written_out();
                    c.notes.iter().map(|n| (c.start + n.start, n.key)).collect::<Vec<_>>()
                })
                .filter(|(at, _)| *at >= from - 1e-6 && *at < to - 1e-6)
                .map(|(at, key)| (when(at - from), key))
                .collect();
            let slot = app.set.track(t.id).unwrap().slots.iter().find(|s| s.scene == scene);
            let mut got: Vec<_> = slot
                .map(|s| prismo_daw::model::Clip { length: to - from, ..s.clip.clone() }.written_out())
                .iter()
                .flat_map(|c| c.notes.iter().map(|n| (when(n.start), n.key)))
                .collect();
            wanted.sort();
            got.sort();
            assert_eq!(got, wanted, "{} in {name}", t.name);
            // What repeats is there once.
            if t.name == "Keys" && name == "Main" {
                assert_eq!(slot.unwrap().clip.looped.unwrap().end, 16.0);
            }
        }
    }
}

/// Singing over the song comes along: each part has the piece of the recording that's sung there.
#[test]
fn recordings_fill_the_grid_too() {
    use prismo_daw::model::{AudioPart, Clip};
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("demo".into()));
    let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::prism(None)));
    let voice = app.track.unwrap();
    let mut s = app.set.clone();
    let sung = |s: &mut Set, start: f64, length: f64, sound: u64| Clip {
        id: s.new_id(),
        name: "Voice".into(),
        start,
        length,
        audio: Some(AudioPart { sound, ..AudioPart::default() }),
        ..s.tracks[0].clips[0].clone()
    };
    // One take right through Build and Main, two lines in Main again.
    let clips = [sung(&mut s, 16.0, 96.0, 7001), sung(&mut s, 144.0, 32.0, 7002), sung(&mut s, 176.0, 32.0, 7003)];
    s.track_mut(voice).unwrap().clips.extend(clips.map(|c| Clip { notes: vec![], looped: None, ..c }));
    app.set = s;
    let _ = app.update(Message::GridFromSong);
    let rows: Vec<&str> = app.set.scenes.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(rows, ["Start", "Build", "Main", "Break", "Main again", "Main again 2", "End"]);
    let at = |track: u64, row: usize| {
        let scene = app.set.scenes[row].id;
        app.set.track(track).unwrap().slots.iter().find(|x| x.scene == scene).map(|x| x.clip.clone())
    };
    let heard = |row: usize| at(voice, row).and_then(|c| c.audio).map(|a| (a.sound, a.offset));
    assert_eq!((heard(0), heard(3), heard(6)), (None, None, None));
    assert_eq!(heard(1), Some((7001, 0.0)));
    // Main has it from where Main begins: eight bars in.
    let (sound, from) = heard(2).unwrap();
    let secs = 32.0 * 60.0 / app.set.tempo;
    assert!(sound == 7001 && (from - secs).abs() < 0.01, "{from} and not {secs}");
    assert_eq!((heard(4).unwrap().0, heard(5).unwrap().0), (7002, 7003));
    assert!(app.status.ends_with("to play it"), "{}", app.status);
    // And the second line has the band behind it.
    for t in app.set.tracks.iter().filter(|t| t.id != voice) {
        assert_eq!(at(t.id, 4).map(|c| c.notes), at(t.id, 5).map(|c| c.notes), "{}", t.name);
    }
    // One that comes in partway can't wait here, and that's said.
    let first = app.set.track(voice).unwrap().clips[1].id;
    app.set.clip_mut(first).unwrap().start = 148.0;
    app.set.clip_mut(first).unwrap().length = 28.0;
    let _ = app.update(Message::GridFromSong);
    assert!(app.status.contains("starts with its row"), "{}", app.status);
}

/// Rows played while recording are the parts of the song they make.
#[test]
fn rows_that_are_played_become_a_song() {
    use prismo_daw::audio::{On, Turned};
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("demo".into()));
    let _ = app.update(Message::SetView(View::Clips));
    let _ = app.update(Message::GridFromSong);
    let row = |app: &App, name: &str, beat: f64| -> Vec<Turned> {
        let scene = app.set.scenes.iter().find(|s| s.name == name).unwrap().id;
        let tracks = app.set.tracks.iter().filter(|t| matches!(t.kind, Kind::Instrument | Kind::Audio));
        let on = |t: &prismo_daw::model::Track| match t.slots.iter().find(|s| s.scene == scene) {
            Some(s) => On::Clip { clip: s.clip.id, since: beat },
            None => On::Nothing,
        };
        tracks.map(|t| Turned { beat, track: t.id, on: on(t), into: 0.0 }).collect()
    };
    let named = |app: &App| app.set.markers.iter().map(|m| (m.beat, m.name.clone())).collect::<Vec<_>>();
    let was = app.set.clone();
    app.launcher.turned = [row(&app, "Break", 0.0), row(&app, "Main", 16.0), row(&app, "Main", 32.0)].concat();
    app.lay_down(56.0);
    let now = named(&app);
    let begins: Vec<(f64, &str)> = now.iter().map(|(b, n)| (*b, n.as_str())).collect();
    // The old Main began at 48 and went on past where the playing stopped.
    assert_eq!(begins[..3], [(0.0, "Break"), (16.0, "Main"), (56.0, "Main")], "{begins:?}");
    assert_eq!(begins[3], (112.0, "Break"));
    assert!(app.status.contains("in place of what was there"), "{}", app.status);
    // Once it's stopped, it's there to be seen and heard from where it begins.
    (app.playing, app.playhead, app.scroll) = (true, 56.0, 40.0);
    let _ = app.update(Message::Stop);
    assert!(app.playhead == 0.0 && app.scroll == 0.0);
    let _ = app.update(Message::Undo);
    assert_eq!((&app.set.markers, &app.set.tracks), (&was.markers, &was.tracks), "one step back");
    // One track from the grid, with the song going on under it, leaves the parts as they are.
    app.launcher.turned = row(&app, "Break", 16.0).into_iter().take(1).collect();
    app.lay_down(32.0);
    assert_eq!(app.set.markers, was.markers);
}
