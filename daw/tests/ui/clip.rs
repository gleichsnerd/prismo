// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The clip page: notes, chords, and drum squares.

use super::*;

#[test]
fn the_drum_grid() {
    let mut app = App::new(Set::demo(), None, false);
    let beat = app.set.tracks[2].clips[0].id;
    let _ = app.update(Message::OpenClip(beat));
    let notes = |app: &App| app.set.clip(beat).unwrap().1.notes.clone();
    let n = notes(&app).len();
    // A clap (39) on step 3, accented, flammed, at 75%.
    let _ = app.update(Message::GridPaint { key: 39, from: 0.5, to: 0.5, step: 0.25, on: true });
    let _ = app.update(Message::GridAccent(39, 0.5));
    let _ = app.update(Message::GridFlam(39, 0.5));
    let _ = app.update(Message::GridChance(39, 0.5));
    let c = notes(&app).into_iter().find(|x| x.key == 39 && x.start == 0.5).unwrap();
    assert_eq!((c.velocity, c.flam, c.chance), (1.0, true, 0.75));
    assert_eq!(notes(&app).len(), n + 1);
    shot(&app, "drum-grid");
    // The clip written as Wish.
    let _ = app.update(Message::ClipWish);
    let _ = app.update(Message::ClipRun(false));
    let c = app.set.clip(beat).unwrap().1.clone();
    assert!(c.script.is_some() && !c.notes.is_empty(), "{}", app.status);
    shot(&app, "clip-wish");
    let _ = app.update(Message::Undo);
    let _ = app.update(Message::ClipWish);
    let _ = app.update(Message::GridPaint { key: 39, from: 0.5, to: 0.5, step: 0.25, on: false });
    assert_eq!(notes(&app).len(), n);
}

#[test]
fn notes_in_the_piano_roll() {
    let mut app = App::new(Set::demo(), None, false);
    let keys = app.set.tracks[3].clips[0].id;
    let _ = app.update(Message::OpenClip(keys));
    let _ = app.update(Message::ScaleRoot("A".into()));
    let _ = app.update(Message::ScaleKind("Minor".into()));
    shot(&app, "piano-roll");
    let roll_top = PANEL_TOP + 32.0;
    let width = SIZE.width - prismo_daw::ui::roll::KEYS;
    let x = |b: f64| prismo_daw::ui::roll::KEYS + (b / 8.0) as f32 * width;
    let top = app.top;
    let y = |k: u8| roll_top + (top as f32 - k as f32) * prismo_daw::ui::roll::NOTE_ROW + 7.0;
    let before = app.set.clip(keys).unwrap().1.notes.len();
    // Draw a note at beat 2.5, key 64, a beat long.
    let (a, b) = (Point::new(x(2.55), y(64)), Point::new(x(3.45), y(64)));
    drive(&mut app, |ui| drag(ui, a, b));
    let notes = &app.set.clip(keys).unwrap().1.notes;
    assert_eq!(notes.len(), before + 1);
    let n = notes.last().unwrap();
    assert_eq!((n.key, n.start, n.length), (64, 2.5, 1.0));
    // Move the first note (69 at beat 0) up two and right a beat.
    let (a, b) = (Point::new(x(0.3), y(69)), Point::new(x(1.3), y(71)));
    drive(&mut app, |ui| drag(ui, a, b));
    let n = &app.set.clip(keys).unwrap().1.notes[0];
    assert_eq!((n.key, n.start), (71, 1.0));
    // Delete it (it's selected), then quantize and transpose all.
    let _ = app.update(Message::DeleteSelected);
    assert_eq!(app.set.clip(keys).unwrap().1.notes.len(), before);
    let _ = app.update(Message::SelectNotes(vec![]));
    let _ = app.update(Message::Transpose(12));
    assert!(app.set.clip(keys).unwrap().1.notes.iter().any(|n| n.key == 76 + 12 || n.key == 64 + 12));
    shot(&app, "piano-roll-edited");
}

/// What's done to notes is found by reading: a kind of thing, then the thing.
#[test]
fn changing_notes_by_reading() {
    let mut app = App::new(Set::demo(), None, false);
    let press = |app: &mut App, words: &[&str]| {
        for w in words {
            drive(app, |ui| {
                ui.click(*w).unwrap_or_else(|_| panic!("there's no {w} to press, of {words:?}"));
            });
        }
    };
    let clip = app.set.tracks[0].clips[0].id;
    let notes = |app: &App, c: u64| app.set.clip(c).unwrap().1.notes.clone();
    let _ = app.update(Message::OpenClip(clip));
    let was = notes(&app, clip);
    press(&mut app, &["Change the notes…"]);
    shot(&app, "notes-menu");
    press(&mut app, &["Rhythm…"]);
    shot(&app, "notes-rhythm");
    press(&mut app, &["Strum the chords"]);
    assert_eq!(notes(&app, clip).len(), was.len());
    assert!(app.menu.is_none() && notes(&app, clip) != was);
    let _ = app.update(Message::Undo);
    // Only the chosen ones, if some are.
    let _ = app.update(Message::SelectNotes(vec![0, 1, 2]));
    press(&mut app, &["Change the notes…", "Rhythm…", "Play chords note by note"]);
    let now = notes(&app, clip);
    assert!(was[3..].iter().all(|n| now.contains(n)), "the rest are as they were");
    assert!(now.len() > was.len());
    let _ = app.update(Message::Undo);
    // A feel: the notes stay put, and the menu says which it is.
    press(&mut app, &["Change the notes…", "Feel…", "Laid back"]);
    assert_eq!((app.set.clip(clip).unwrap().1.groove.as_deref(), notes(&app, clip)), (Some("Laid back"), was.clone()));
    press(&mut app, &["Change the notes…", "Feel…"]);
    shot(&app, "notes-feel");
    drive(&mut app, |ui| {
        ui.find("Laid back  \u{2713}").unwrap();
    });
    // One of its own, from the drums, for others.
    let _ = app.update(Message::CloseMenu);
    let drums = app.set.tracks[2].clips[0].id;
    let _ = app.update(Message::OpenClip(drums));
    press(&mut app, &["Change the notes…", "Feel…", "Keep this clip's own, for others"]);
    assert_eq!(app.set.grooves.len(), 1);
    press(&mut app, &["Change the notes…", "Give me an idea…", "A beat"]);
    let first = notes(&app, drums);
    press(&mut app, &["Change the notes…", "Give me an idea…", "A beat"]);
    assert!(!first.is_empty() && first != notes(&app, drums));
    let _ = app.update(Message::OpenClip(clip));
    press(&mut app, &["Change the notes…", "Give me an idea…", "A tune"]);
    shot(&app, "notes-idea");
}

/// Delete pressed once too often leaves the clip alone; a right-click takes a note away.
#[test]
fn deleting_notes_never_deletes_the_clip() {
    let mut app = App::new(Set::demo(), None, false);
    let (t, clip) = (0, app.set.tracks[0].clips[0].id);
    let _ = app.update(Message::OpenClip(clip));
    let n = app.set.tracks[t].clips[0].notes.len();
    let _ = app.update(Message::SelectNotes(vec![0]));
    let _ = app.update(Message::DeleteSelected);
    assert_eq!(app.set.tracks[t].clips[0].notes.len(), n - 1);
    let _ = app.update(Message::DeleteSelected);
    assert!(app.set.clip(clip).is_some() && app.status.starts_with("No note"));
    // From its own menu it does go, whatever was touched before.
    let p = Point::new(beat_x(&app, 2.0), row_y(0));
    drive(&mut app, |ui| right_click(ui, p));
    drive(&mut app, |ui| {
        ui.click("Cut").unwrap();
    });
    assert!(app.set.clip(clip).is_none());
    let _ = app.update(Message::Undo);
    // Chosen itself, it goes, and it says how to get it back.
    let _ = app.update(Message::SelectClip(Some(clip)));
    let _ = app.update(Message::DeleteSelected);
    assert!(app.set.clip(clip).is_none() && app.status.contains("Undo"));
}

/// Copy, cut, paste and duplicate are for the notes picked, not the clip they're in.
#[test]
fn notes_copy_as_notes() {
    let mut app = App::new(Set::demo(), None, false);
    let clip = app.set.tracks[0].clips[0].id;
    let clips = app.set.tracks[0].clips.len();
    let notes = |app: &App| app.set.clip(clip).unwrap().1.notes.clone();
    let _ = app.update(Message::OpenClip(clip));
    let n = notes(&app).len();
    let first = &notes(&app)[0];
    let _ = app.update(Message::SelectNotes(vec![0]));
    key(&mut app, "Cmd+C");
    key(&mut app, "Cmd+V");
    assert_eq!((notes(&app).len(), app.set.tracks[0].clips.len()), (n + 1, clips));
    let new = notes(&app).last().unwrap().clone();
    assert!(new.key == first.key && new.start >= first.start + first.length - 0.5, "after it, not on top");
    // An arrow moves what's picked, and the playhead stays.
    key(&mut app, "Up");
    assert_eq!((notes(&app).last().unwrap().key, app.playhead), (new.key + 1, 0.0));
    // Cut takes them away and paste brings them back where the playhead is.
    key(&mut app, "Cmd+X");
    assert_eq!(notes(&app).len(), n);
    let _ = app.update(Message::Seek(2.0));
    key(&mut app, "Cmd+V");
    assert_eq!(notes(&app).last().unwrap().start, 2.0);
    key(&mut app, "Cmd+D");
    assert_eq!(notes(&app).len(), n + 2);
    assert_eq!(app.set.tracks[0].clips.len(), clips, "never the clip");
    // Out in the song, the same keys are for clips.
    let _ = app.update(Message::SelectClip(Some(clip)));
    key(&mut app, "Cmd+D");
    assert_eq!(app.set.tracks[0].clips.len(), clips + 1);
}

#[test]
fn drawing_under_the_notes() {
    use prismo_daw::model::{Ctl, Point as At};
    use prismo_daw::ui::roll::Under;
    let mut app = App::new(Set::demo(), None, false);
    let clip = app.set.tracks[1].clips[0].id;
    let _ = app.update(Message::OpenClip(clip));
    assert_eq!(app.under_now(app.set.clip(clip).unwrap().1), Under::Velocity);
    let _ = app.update(Message::Under(Under::Moved(Ctl::Bend)));
    shot(&app, "bend-empty");
    // Across the strip, up to the top.
    let y = SIZE.height - 60.0;
    drive(&mut app, |ui| drag(ui, Point::new(400.0, y), Point::new(900.0, y - 30.0)));
    let m = &app.set.clip(clip).unwrap().1.moved;
    assert_eq!(m.len(), 1, "a bend was drawn");
    assert!(m[0].points.iter().any(|p| p.value > 0.1) && m[0].points[0] == At { beat: 0.0, value: 0.0, bend: 0.0 });
    shot(&app, "bend");
    let _ = app.update(Message::WipeUnder { from: 0.0, to: 64.0 });
    assert!(app.set.clip(clip).unwrap().1.moved.is_empty());
}

#[test]
fn the_clip_toolbar_is_short() {
    let mut app = App::new(Set::demo(), None, false);
    let clip = app.set.tracks[0].clips[0].id;
    let _ = app.update(Message::OpenClip(clip));
    let _ = app.update(Message::SetTab(Tab::Editor));
    drive(&mut app, |ui| {
        ui.click("Tidy timing").unwrap();
    });
    let _ = app.update(Message::ScaleKind(prismo_daw::ui::roll::SCALES[0].0.into()));
    assert!(app.scale.is_some());
    shot(&app, "clip-scale");
    let _ = app.update(Message::ScaleKind("Any notes".into()));
    assert!(app.scale.is_none());
}

/// Not that beat? There's another, and another, till it's changed by hand.
#[test]
fn another_beat_or_tune() {
    use prismo_daw::model::Instrument;
    use prismo_daw::ui::View;
    for view in [View::Arrange, View::Clips] {
        let mut app = App::new(Set::default(), None, false);
        let _ = app.update(Message::SetView(view));
        let _ = app.update(Message::AddTrack(Kind::Instrument, Instrument::kit()));
        let id = app.track.unwrap();
        let _ = app.update(Message::ReadyMade(id));
        let clip = |a: &App| {
            let t = &a.set.tracks[0];
            t.clips.first().or(t.slots.first().map(|s| &s.clip)).unwrap().clone()
        };
        let first = clip(&app);
        let mut been = vec![first.name.clone()];
        for _ in 0..7 {
            drive(&mut app, |ui| {
                ui.click("Another one").unwrap();
            });
            let c = clip(&app);
            assert!(!been.contains(&c.name) && c.id == first.id && c.length >= first.length, "{}", c.name);
            been.push(c.name);
        }
        if view == View::Arrange {
            shot(&app, "another-one");
        }
        // Round to the first again, and Undo goes back one.
        let _ = app.update(Message::AnotherOne);
        assert_eq!((clip(&app).name, clip(&app).notes), (first.name.clone(), first.notes.clone()));
        let _ = app.update(Message::Undo);
        assert_eq!(clip(&app).name, been[7]);
        drive(&mut app, |ui| assert!(ui.find("Another one").is_ok()));
        // Once it's theirs, it isn't offered to be thrown away.
        let mut mine = app.set.clone();
        mine.clip_mut(first.id).unwrap().notes.pop();
        app.set = mine;
        drive(&mut app, |ui| assert!(ui.find("Another one").is_err()));
    }
}

/// With a note chosen, what's said at the bottom is about that note.
#[test]
fn a_note_in_hand() {
    use prismo_daw::model::Instrument;
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::AddTrack(Kind::Instrument, Instrument::sampler("Grand piano")));
    let _ = app.update(Message::ReadyMade(app.track.unwrap()));
    let says = |app: &mut App, what: &str| {
        app.status.clear();
        let mut there = false;
        drive(app, |ui| there = ui.find(what).is_ok());
        there
    };
    let one = |note: &str, chord: &str| {
        format!(
            "This note's {note}, in the chord {chord}. Drag it to move it, and Delete takes it out. “Change the notes…” has other chords that fit."
        )
    };
    let _ = app.update(Message::SelectNotes(vec![0]));
    let key = |app: &App| prismo_daw::ui::roll::key_name(app.set.tracks[0].clips[0].notes[0].key);
    let was = key(&app);
    assert_eq!(app.status, "", "what was said before isn't in the way");
    let chord = app.chord_in_hand().unwrap().1.unwrap();
    assert!(says(&mut app, &one(&was, &chord)));
    shot(&app, "note-in-hand");
    // And it's true: up goes up, and Delete's for the note, not the clip.
    let _ = app.update(Message::MoveNotes { keys: 1, beats: 0.0, copy: false });
    let _ = app.update(Message::SelectNotes(vec![0, 1]));
    let many = "2 notes picked. Drag one to move them all. The arrow keys move them too, and Delete takes them out.";
    assert!(says(&mut app, many));
    let had = app.set.tracks[0].clips[0].notes.len();
    let _ = app.update(Message::DeleteSelected);
    assert_eq!(app.set.tracks[0].clips[0].notes.len(), had - 2);
    assert!(!says(&mut app, many));
}

/// A drum's "Change" has the same drum from every other kit, to try one after another.
#[test]
fn another_kick() {
    use prismo_daw::ui::menus::MenuOf;
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("beat".into()));
    let t = app.set.tracks[0].id;
    let was = app.set.clone();
    let _ = app.update(Message::OpenClip(app.set.tracks[0].clips[0].id));
    let _ = app.update(Message::DrumMenu(36));
    assert_eq!(app.menu.as_ref().unwrap().of, MenuOf::Drum(t, 36));
    assert_eq!(app.drum_from(t, 36), Some(None), "it's the kit's own");
    for kit in ["Deep", "Tight"] {
        drive(&mut app, |ui| drop(ui.click(kit).unwrap()));
        assert_eq!((app.drum_from(t, 36), app.drum_from(t, 38)), (Some(Some(kit)), Some(None)));
        assert!(app.menu.is_some() && app.set.tracks.len() == was.tracks.len());
    }
    shot(&app, "another-kick");
    // A recorded one's played beside the kit, and goes when another's picked.
    drive(&mut app, |ui| drop(ui.click("Real drums").unwrap()));
    assert_eq!((app.drum_from(t, 36), app.set.layers(t).count()), (Some(Some("Real drums")), 1));
    drive(&mut app, |ui| drop(ui.click("Real hand drums").unwrap()));
    assert_eq!((app.drum_from(t, 36), app.set.layers(t).count()), (Some(Some("Real hand drums")), 1));
    drive(&mut app, |ui| drop(ui.click("The plain kit").unwrap()));
    assert_eq!(app.set.tracks[0].instrument, was.tracks[0].instrument);
    assert_eq!(app.set.layers(t).count(), 0);
    // Found by asking for it.
    let _ = app.update(Message::CloseMenu);
    for q in ["different kick", "change the kick", "another kick"] {
        assert!(prismo_daw::ui::palette::matches(&app, q)[0].0.starts_with("Change the kick"), "{q}");
    }
}

/// In the notes too: a click that shakes doesn't put what was played on the grid.
#[test]
fn a_shaky_click_leaves_a_note() {
    let mut app = App::new(Set::demo(), None, false);
    let clip = app.set.tracks[3].clips[0].id;
    let _ = app.update(Message::OpenClip(clip));
    let _ = app.update(Message::SelectNotes(vec![0]));
    let _ = app.update(Message::MoveNotes { keys: 0, beats: 0.07, copy: false });
    let notes = |app: &App| app.set.clip(clip).unwrap().1.notes.clone();
    let was = notes(&app);
    let (mut picked, mut moved) = (0, 0);
    for x in (300..900).step_by(12) {
        for y in (640..880).step_by(7) {
            let p = Point::new(x as f32, y as f32);
            let mut ui = Simulator::with_size(settings(), SIZE, app.view());
            drag(&mut ui, p, Point::new(p.x + 2.0, p.y));
            let ms: Vec<Message> = ui.into_messages().collect();
            picked += ms.iter().any(|m| matches!(m, Message::SelectNotes(v) if v.len() == 1)) as usize;
            moved += ms.iter().any(|m| matches!(m, Message::MoveNotes { .. } | Message::ResizeNotes { .. })) as usize;
        }
    }
    assert!(picked > 5 && moved == 0, "{picked} picked, {moved} moved");
    assert_eq!(notes(&app), was);
}

/// Notes that are out of sight say so, and one press goes to them; and the view follows notes
/// that are moved, there and back.
#[test]
fn notes_out_of_sight_say_so() {
    let mut app = App::new(Set::demo(), None, false);
    let (t, c) = (app.set.tracks[3].id, app.set.tracks[3].clips[0].id);
    let _ = app.update(Message::OpenClip(c));
    let keys = |app: &App| app.set.track(t).unwrap().clips[0].notes.iter().map(|n| n.key).collect::<Vec<_>>();
    let seen = |app: &App| keys(app).iter().filter(|k| **k <= app.top && **k + 16 > app.top).count();
    let all = keys(&app).len();
    assert_eq!(seen(&app), all, "all of them, to begin with");
    let _ = app.update(Message::Transpose(12));
    assert_eq!(seen(&app), all);
    let _ = app.update(Message::Undo);
    assert_eq!(seen(&app), all);
    // Somewhere else on the keyboard, the way back is there to be pressed.
    for by in [40, -40] {
        let _ = app.update(Message::RollScroll(by));
        assert_eq!(seen(&app), 0);
        shot(&app, if by > 0 { "notes-lower" } else { "notes-higher" });
        let was = keys(&app);
        for _ in 0..12 {
            let y = if by > 0 { SIZE.height - 28.0 - 64.0 - 16.0 } else { PANEL_TOP + 52.0 };
            let p = Point::new(SIZE.width - 76.0, y);
            if seen(&app) < all {
                drive(&mut app, |ui| drag(ui, p, p));
            }
        }
        assert_eq!((seen(&app), keys(&app)), (all, was), "{by}");
    }
}

/// In the grid, too, what can be done to a clip, a scene or a track is there to be seen.
#[test]
fn the_grid_has_menus() {
    use prismo_daw::ui::menus::MenuOf;
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SetView(View::Clips));
    drive(&mut app, |ui| {
        ui.click("Fill it from the timeline").unwrap();
    });
    let bass = app.set.tracks[1].id;
    drive(&mut app, |ui| click(ui, square(1, 0, false)));
    let start = square(1, 0, true);
    let corner = square(1, 0, false);
    // A square's left end to its right one, and its top.
    let clip = Point::new(start.x - 13.0 + 136.0 - 14.0, start.y - 14.0);
    let scene = Point::new(130.0, corner.y);
    let track = Point::new(start.x - 13.0 - 3.0 + 142.0 - 54.0, start.y - 23.0 - 19.0);
    for (p, want) in [(clip, MenuOf::Square(bass, 0)), (scene, MenuOf::Scene(0)), (track, MenuOf::Track(bass))] {
        app.menu = None;
        shot(&app, "grid-dots");
        drive(&mut app, |ui| click(ui, p));
        assert_eq!(app.menu.as_ref().map(|m| format!("{:?}", m.of)), Some(format!("{want:?}")), "{p:?}");
    }
    shot(&app, "grid-dots-menu");
}

/// Drums are painted by dragging along a row, as one step; and what else a click can make is there
/// to be pressed.
#[test]
fn drums_are_painted() {
    let mut app = App::new(Set::demo(), None, false);
    app.all_drums = true;
    let beat = app.set.tracks[2].clips[0].id;
    let _ = app.update(Message::OpenClip(beat));
    let was = app.set.clone();
    let rims = |app: &App| {
        let c = app.set.clip(beat).unwrap().1;
        let mut v: Vec<f64> = c.notes.iter().filter(|n| n.key == 37).map(|n| n.start).collect();
        v.sort_by(f64::total_cmp);
        v
    };
    assert!(rims(&app).is_empty());
    // The grid: names 110 across, then 64 squares; the rim's the second row.
    let wide = (SIZE.width - 20.0 - 110.0) / 64.0;
    let at = |s: f32, y: f32| Point::new(10.0 + 110.0 + wide * (s + 0.5), 582.0 + 35.0 + 16.0 + y);
    let rim = 24.0;
    drive(&mut app, |ui| drag(ui, at(2.0, rim), at(9.0, rim + 40.0)));
    assert_eq!(rims(&app), (2..=9).map(|s| s as f64 * 0.25).collect::<Vec<_>>(), "all along the row, and only it");
    shot(&app, "drums-painted");
    // Back over some, they go; and each drag's one step.
    drive(&mut app, |ui| drag(ui, at(9.0, rim), at(6.0, rim)));
    assert_eq!(rims(&app).len(), 4);
    let _ = app.update(Message::Undo);
    assert_eq!(rims(&app).len(), 8);
    let _ = app.update(Message::Undo);
    assert_eq!(app.set, was);
    // A loud one, by its button.
    drive(&mut app, |ui| {
        ui.click("A loud one").unwrap();
    });
    drive(&mut app, |ui| drag(ui, at(4.0, rim), at(4.0, rim)));
    assert!(app.set.clip(beat).unwrap().1.notes.iter().any(|n| n.key == 37 && n.velocity > 0.95));
    assert!(app.status.contains("loud"), "{}", app.status);
    // And another sound for a drum.
    let name = Point::new(10.0 + 85.0, at(0.0, rim).y);
    drive(&mut app, |ui| drag(ui, name, name));
    let of = app.menu.as_ref().map(|m| m.of.clone());
    assert!(matches!(of, Some(prismo_daw::ui::menus::MenuOf::Drum(_, 37))), "{of:?}");
}

/// The notes that go with the rest of the song are lit without having to know its key.
#[test]
fn the_songs_key_is_known() {
    let mut app = App::new(Set::demo(), None, false);
    let tune = app.set.tracks[3].clips[0].id;
    let _ = app.update(Message::OpenClip(tune));
    assert_eq!(app.key_now(), Some((9, 1)), "A minor");
    shot(&app, "songs-key");
    let hint = "Click to add a note: the coloured rows go with your song. Double-click one to delete it. Drag a box to pick several.";
    drive(&mut app, |ui| assert!(ui.find(hint).is_ok()));
    // Up two, all but the tune: that's what it's to go with.
    for t in &mut app.set.tracks[..2] {
        t.clips[0].notes.iter_mut().for_each(|n| n.key += 2);
    }
    assert_eq!(app.key_now(), Some((11, 1)));
    let _ = app.update(Message::Idea(prismo_daw::edit::Idea::Tune));
    let b_minor = [11, 1, 2, 4, 6, 7, 9];
    assert!(app.set.clip(tune).unwrap().1.notes.iter().all(|n| b_minor.contains(&(n.key % 12))));
    // A scale of one's own starts where the song does; any notes is any notes.
    let _ = app.update(Message::ScaleKind("Dorian".into()));
    assert_eq!(app.key_now(), Some((11, 2)));
    let _ = app.update(Message::ScaleKind("Any notes".into()));
    assert_eq!(app.key_now(), None);
    let _ = app.update(Message::ScaleKind("In B minor".into()));
    assert_eq!(app.key_now(), Some((11, 1)));
    // Nothing else to go by: nothing's lit.
    app.set.tracks.retain(|t| t.clips.iter().any(|c| c.id == tune));
    assert_eq!(app.key_now(), None);
}

/// The keys that go with the song are marked, and said to be; not on drums, nor with no song.
#[test]
fn keys_that_suit_are_marked() {
    let words = "Press the letters. The marked ones suit your song. R records.";
    let said = |app: &App| {
        let mut ui = Simulator::with_size(settings(), SIZE, app.view());
        ui.find(words).is_ok()
    };
    let mut app = App::new(Set::demo(), None, false);
    let (pad, drums) = (app.set.tracks[0].id, app.set.tracks[2].id);
    let _ = app.update(Message::SelectTrack(pad));
    let _ = app.update(Message::TogglePiano);
    // Another key than C's, or they'd be the white ones.
    for t in &mut app.set.tracks {
        t.clips.iter_mut().flat_map(|c| &mut c.notes).for_each(|n| n.key += 2);
    }
    assert!(said(&app));
    shot(&app, "keys-marked");
    let tall = {
        let mut ui = Simulator::with_size(settings(), SIZE, app.view());
        ui.find(words).unwrap().bounds().height
    };
    assert!(tall < 18.0, "on one line: {tall}");
    let _ = app.update(Message::SelectTrack(drums));
    assert!(!said(&app));
    let _ = app.update(Message::SelectTrack(pad));
    app.set.tracks.iter_mut().for_each(|t| t.clips.clear());
    assert!(!said(&app));
    let _ = app.update(Message::TogglePiano);
}

/// Dragging sideways in the notes draws a long one; dragging over several rows is a box round what's
/// there.
#[test]
fn a_box_round_notes_picks_them() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("demo".into()));
    let tune = app.set.tracks[4].clips[0].id;
    let _ = app.update(Message::OpenClip(tune));
    let notes = |a: &App| a.set.clip(tune).unwrap().1.notes.len();
    let had = notes(&app);
    let (from, to) = (Point::new(420.0, 700.0), Point::new(760.0, 830.0));
    drive(&mut app, |ui| drag(ui, from, to));
    assert_eq!(notes(&app), had, "nothing's drawn");
    assert!(app.notes.len() >= 2, "{:?}", app.notes);
    let picked = app.notes.clone();
    shot(&app, "notes-boxed");
    // From the bottom up, it's the same ones.
    drive(&mut app, |ui| drag(ui, to, from));
    assert_eq!((notes(&app), &app.notes), (had, &picked));
    // Sideways, with a hand that isn't quite steady, it's a note.
    drive(&mut app, |ui| drag(ui, from, Point::new(700.0, 712.0)));
    assert_eq!(notes(&app), had + 1);
    assert!(app.set.clip(tune).unwrap().1.notes[had].length > 2.0);
}

/// A right-click on a note says what can be done to it, and takes nothing away by itself.
#[test]
fn a_right_click_on_a_note_is_a_menu() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("demo".into()));
    let tune = app.set.tracks[4].clips[0].id;
    let _ = app.update(Message::OpenClip(tune));
    let notes = |a: &App| a.set.clip(tune).unwrap().1.notes.len();
    let had = notes(&app);
    let right = |ui: &mut Simulator<Message>, at: Point| {
        ui.point_at(at);
        ui.simulate([iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right))]);
    };
    drive(&mut app, |ui| right(ui, Point::new(330.0, 808.0)));
    assert_eq!((notes(&app), app.notes.len()), (had, 1), "it's chosen, and still there");
    shot(&app, "note-menu");
    drive(&mut app, |ui| {
        ui.click("Delete").unwrap();
    });
    assert_eq!(notes(&app), had - 1);
    let _ = app.update(Message::Undo);
    // One of several is all of them.
    let _ = app.update(Message::SelectNotes(vec![3, 4, 5]));
    let _ = app.update(Message::NoteMenu(Some(4)));
    assert_eq!(app.notes, [3, 4, 5]);
    // And where there's no note, it's about them all.
    let _ = app.update(Message::CloseMenu);
    drive(&mut app, |ui| right(ui, Point::new(700.0, 700.0)));
    assert!(app.notes.is_empty());
    drive(&mut app, |ui| assert!(ui.find("All the notes").is_ok()));
}

/// A right-click on a drum hit says what can be done to it, and changes nothing by itself.
#[test]
fn a_right_click_on_a_drum_hit_is_a_menu() {
    let mut app = App::new(Set::demo(), None, false);
    let beat = app.set.tracks[2].clips[0].id;
    let _ = app.update(Message::OpenClip(beat));
    let was = app.set.clone();
    let kick = was.clip(beat).unwrap().1.notes.iter().find(|n| n.key == 36).unwrap().clone();
    let now = |a: &App| {
        let notes = &a.set.clip(beat).unwrap().1.notes;
        notes.iter().find(|n| n.key == 36 && n.start == kick.start).cloned()
    };
    // The first square of the first row.
    drive(&mut app, |ui| {
        ui.point_at(Point::new(12.0 + 110.0 + 8.0, PANEL_TOP + 70.0));
        ui.simulate([iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right))]);
    });
    assert_eq!(app.set, was, "nothing's changed yet");
    let _ = app.update(Message::HitMenu(Some((36, kick.start))));
    shot(&app, "drum-hit-menu");
    drive(&mut app, |ui| {
        assert!(ui.find("Plays every time  \u{2713}").is_ok());
        ui.click("Half the time").unwrap();
    });
    assert_eq!(now(&app).unwrap().chance, 0.5);
    assert!(app.status.contains("half the time"), "{}", app.status);
    let _ = app.update(Message::HitMenu(Some((36, kick.start))));
    drive(&mut app, |ui| {
        ui.click("Take it out").unwrap();
    });
    assert!(now(&app).is_none());
    assert_eq!(app.set.clip(beat).unwrap().1.notes.len(), was.clip(beat).unwrap().1.notes.len() - 1);
}

/// Dragged along the numbers over the drums, those beats go round; clicked, it's that number's bar.
#[test]
fn drums_loop_by_their_numbers() {
    let mut app = App::new(Set::demo(), None, false);
    let c = app.set.tracks[2].clips[0].clone();
    let _ = app.update(Message::OpenClip(c.id));
    app.playing = true;
    let around = |a: &App| (a.set.loop_start - c.start, a.set.loop_end - c.start);
    // Sixteen beats across the grid.
    let at = |beat: f32| Point::new(116.0 + (SIZE.width - 116.0) / 16.0 * (beat + 0.5), PANEL_TOP + 46.0);
    let was = app.set.clip(c.id).unwrap().1.notes.len();
    drive(&mut app, |ui| drag(ui, at(5.0), at(6.0)));
    assert_eq!(around(&app), (5.0, 7.0), "{}", app.status);
    drive(&mut app, |ui| drag(ui, at(3.0), at(1.0)));
    assert_eq!(around(&app), (1.0, 4.0));
    drive(&mut app, |ui| click(ui, at(9.0)));
    assert_eq!(around(&app), (8.0, 12.0), "its bar");
    assert_eq!(app.set.clip(c.id).unwrap().1.notes.len(), was, "and no drum's hit");
}
