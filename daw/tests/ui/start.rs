// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Beginning: the start screen, the first steps, the tour, and what to do next.

use super::*;

/// An empty track has a button for its first clip: one click, no knack to it.
#[test]
fn a_first_clip_is_one_click() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::ShowHome);
    drive(&mut app, |ui| {
        ui.click("Make your first beat").unwrap();
    });
    drive(&mut app, |ui| click(ui, Point::new(336.0, 257.0)));
    let (t, c) = app.set.clip(app.open.unwrap()).unwrap();
    assert_eq!((t.name.as_str(), c.start), ("Bass", 0.0));
    // With a clip there, a click there is only a click.
    let n = app.set.all_tracks().map(|t| t.clips.len()).sum::<usize>();
    drive(&mut app, |ui| click(ui, Point::new(800.0, 257.0)));
    assert_eq!(app.set.all_tracks().map(|t| t.clips.len()).sum::<usize>(), n);
}

/// A newcomer's way through the first steps, clicking what's on screen.
#[test]
fn the_first_steps() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::ShowHome);
    shot(&app, "start-first-time");
    drive(&mut app, |ui| {
        ui.click("Make your first beat").unwrap();
    });
    assert!(!app.home && app.steps.is_some() && app.open.is_some(), "a drum clip's open");
    shot(&app, "steps-start");
    let done = |app: &App| app.steps.as_ref().unwrap().done;
    // Three squares of the grid.
    for x in [130.0, 300.0, 470.0] {
        drive(&mut app, |ui| click(ui, Point::new(x, PANEL_TOP + 60.0)));
    }
    assert!(done(&app)[0], "a beat's drawn");
    drive(&mut app, |ui| {
        ui.click("Play").unwrap();
    });
    // Nothing to play through here: Play goes where that's put right, and claims nothing.
    assert_eq!((app.tab, app.playing, done(&app)[1]), (Tab::Setup, false, false));
    app.playing = true;
    let _ = app.update(Message::Noop);
    assert!(done(&app)[1]);
    // The strip's own button goes to the next step: an empty bass clip, open.
    drive(&mut app, |ui| {
        ui.click("Show me").unwrap();
    });
    let (t, c) = app.set.clip(app.open.unwrap()).unwrap();
    assert_eq!((t.name.as_str(), c.start, c.notes.len()), ("Bass", 0.0, 0));
    for x in [300.0, 700.0] {
        drive(&mut app, |ui| click(ui, Point::new(x, PANEL_TOP + 100.0)));
    }
    assert!(done(&app)[2], "notes in the bass");
    shot(&app, "steps-bass");
    let bass = app.track.unwrap();
    let _ = app.update(Message::SetInstrument(bass, "Synth · Glass pad".into()));
    assert!(done(&app)[3]);
    let _ = app.update(Message::AddDevice(bass, "Delay".into()));
    assert!(done(&app)[4]);
    // Twice as long, and the loop with it.
    assert_eq!((app.set.length(), app.set.loop_end), (4.0, 4.0));
    drive(&mut app, |ui| {
        ui.click("Show me").unwrap();
    });
    assert!(done(&app)[5]);
    assert_eq!((app.set.length(), app.set.loop_end), (8.0, 8.0));
    let _ = app.update(Message::Undo);
    assert_eq!((app.set.length(), app.set.loop_end), (4.0, 4.0), "one step back undoes both");
    // A loop round part of it stays where it was put.
    let _ = app.update(Message::SetLoop(0.0, 2.0));
    let _ = app.update(Message::Duplicate);
    assert_eq!(app.set.loop_end, 2.0);
    let path = std::env::temp_dir().join("prismo-first-steps.json");
    let _ = app.update(Message::Saved(Some(path.clone())));
    let _ = std::fs::remove_file(path);
    assert!(done(&app).iter().all(|d| *d));
    shot(&app, "steps-done");
    drive(&mut app, |ui| {
        ui.click("Done").unwrap();
    });
    assert!(app.steps.is_none());
}

#[test]
fn an_empty_project_says_what_to_do() {
    let mut app = App::new(Set::default(), None, false);
    shot(&app, "empty");
    drive(&mut app, |ui| {
        ui.click("A kit and a grid to click").unwrap();
    });
    assert_eq!(app.set.tracks.len(), 1);
    shot(&app, "one-track");
    // At the narrowest the window goes.
    for (w, h) in [(1100.0, 700.0), (1280.0, 800.0)] {
        let _ = app.update(Message::Resized(Size::new(w, h)));
        let mut ui = Simulator::with_size(settings(), Size::new(w, h), app.view());
        // The last button in the bar is still there to press, and in its place.
        ui.click("?").unwrap();
        let m: Vec<Message> = ui.into_messages().collect();
        assert!(matches!(m[..], [Message::Help(Some(0))]), "{w}: {m:?}");
        let mut ui = Simulator::with_size(settings(), Size::new(w, h), app.view());
        let snap = ui.snapshot(&app.theme()).unwrap();
        let f = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("target/ui/narrow{w}.png"));
        let _ = std::fs::remove_file(f.with_file_name(format!("narrow{w}-tiny-skia.png")));
        assert!(snap.matches_image(f).unwrap());
    }
    let _turn = PIANO.lock().unwrap_or_else(|e| e.into_inner());
    let _ = app.update(Message::SetView(View::Studio));
    let _ = app.update(Message::AddTrack(Kind::Instrument, Instrument::prism(None)));
    let _ = app.update(Message::StudioPage(prismo_daw::studio::Page::Motion));
    // And the Studio, at its busiest.
    for (w, h) in [(1100.0, 700.0), (1280.0, 800.0)] {
        let _ = app.update(Message::Resized(Size::new(w, h)));
        let mut ui = Simulator::with_size(settings(), Size::new(w, h), app.view());
        // The last button in the bar is still there to press, and in its place.
        ui.click("?").unwrap();
        let m: Vec<Message> = ui.into_messages().collect();
        assert!(matches!(m[..], [Message::Help(Some(0))]), "{w}: {m:?}");
        let mut ui = Simulator::with_size(settings(), Size::new(w, h), app.view());
        let snap = ui.snapshot(&app.theme()).unwrap();
        let f = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("target/ui/narrow-studio{w}.png"));
        let _ = std::fs::remove_file(f.with_file_name(format!("narrow-studio{w}-tiny-skia.png")));
        assert!(snap.matches_image(f).unwrap());
    }
    let _ = app.update(Message::SetView(View::Arrange));
}

/// Someone who only ever presses Show me gets a song, and one with no silence in it.
#[test]
fn show_me_all_the_way() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::Template("first".into()));
    let show = |app: &mut App| {
        drive(app, |ui| {
            ui.click("Show me").unwrap();
        });
    };
    show(&mut app);
    assert_eq!(app.set.tracks[0].clips[0].notes.len(), 12);
    app.playing = true;
    let _ = app.update(Message::Noop);
    show(&mut app);
    // The notes suggested are where they can be seen.
    for (key, _) in prismo_daw::ui::roll::FIRST_BASS {
        assert!(*key <= app.top && *key + 13 > app.top, "{key} is out of sight (the top's {})", app.top);
    }
    shot(&app, "steps-bass-outlined");
    show(&mut app);
    assert_eq!(app.set.tracks[1].clips[0].notes.len(), 4);
    assert_eq!(app.steps.as_ref().unwrap().now(), Some(3));
    // To where sounds are changed, then a change of one; then an effect, lit up and added.
    show(&mut app);
    let was = app.set.tracks[1].instrument.clone();
    show(&mut app);
    assert!(app.set.tracks[1].instrument != was);
    shot(&app, "steps-effect");
    show(&mut app);
    assert_eq!(app.set.tracks[1].devices.len(), 1);
    // Twice as long, which leaves saving.
    show(&mut app);
    assert_eq!((app.steps.as_ref().unwrap().now(), app.set.loop_end), (Some(6), 8.0));
    let _ = app.update(Message::Undo);
    // Each beat of what goes round has something on it.
    assert_eq!((app.set.loop_start, app.set.loop_end), (0.0, 4.0));
    for b in 0..4 {
        assert!(app.set.tracks[0].clips[0].notes.iter().any(|n| n.start == b as f64));
    }
}

/// The first steps, doing only what they say: what each speaks of is there to be seen.
#[test]
fn the_first_steps_as_they_say() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("first".into()));
    let now = |app: &App| app.steps.as_ref().unwrap().now();
    let drums = app.set.tracks[0].clips[0].id;
    assert_eq!(app.open, Some(drums));
    for beat in [0.0, 1.0, 2.0] {
        let _ = app.update(Message::GridPaint { key: 36, from: beat, to: beat, step: 0.25, on: true });
    }
    assert_eq!(now(&app), Some(1));
    // As if there were something to play through.
    app.playing = true;
    let _ = app.update(Message::Noop);
    assert_eq!(now(&app), Some(2));
    let bass = app.set.tracks[1].id;
    let _ = app.update(Message::ReadyMade(bass));
    assert_eq!(now(&app), Some(3));
    drive(&mut app, |ui| assert!(ui.find("Add an effect").is_err()));
    // The menu under its name, on the timeline.
    let _ = app.update(Message::SetInstrument(bass, "Bass · Wobble bass".into()));
    assert_eq!(now(&app), Some(4));
    shot(&app, "steps-effect-there");
    drive(&mut app, |ui| {
        ui.click("Delay").unwrap();
    });
    assert_eq!((now(&app), app.set.tracks[1].devices.len()), (Some(5), 1));
    // It says to do it for each track, and waits till it's been done for each.
    for (track, then) in [(1, 5), (0, 6)] {
        let _ = app.update(Message::SelectClip(Some(app.set.tracks[track].clips[0].id)));
        let _ = app.update(Message::Duplicate);
        assert_eq!(now(&app), Some(then));
    }
}

/// After the first steps, a tune goes on the piano that's been waiting for one, and what's there goes on under
/// all of it.
#[test]
fn a_tune_after_the_first_steps() {
    use prismo_daw::ui::guide::Next;
    // Done, or with only the saving left.
    for (browse, saved) in [(true, true), (true, false), (false, true), (false, false)] {
        let mut app = App::new(Set::default(), None, false);
        let _ = app.update(Message::Template("first".into()));
        for _ in 0..12 {
            app.playing = true;
            let _ = app.update(Message::ShowMe);
        }
        assert_eq!(app.steps.as_ref().unwrap().now(), Some(6));
        app.steps.as_mut().unwrap().done[6] = saved;
        assert_eq!((app.set.tracks.len(), app.set.loop_end), (3, 8.0));
        // It's going round, and part-way through.
        app.playhead = 5.0;
        let was = app.set.clone();
        if browse {
            let _ = app.update(Message::NextStep(Next::Tune));
            drive(&mut app, |ui| {
                assert!(ui.find("Add a chord track").is_err());
                ui.click("Add to Piano").unwrap();
            });
            assert!(app.status.ends_with("the rest goes round again to match"), "{}", app.status);
        } else {
            let _ = app.update(Message::ReadyMade(app.set.tracks[2].id));
        }
        shot(&app, "tune-after-steps");
        let ends = |t: &prismo_daw::model::Track| t.clips.iter().map(|c| c.start + c.length).fold(0.0, f64::max);
        let all: Vec<f64> = app.set.tracks.iter().map(ends).collect();
        assert_eq!((all, app.set.loop_end), (vec![16.0; 3], 16.0));
        let _ = app.update(Message::Undo);
        assert_eq!(app.set, was, "one Undo has it all back");
    }
}

/// The tour's pages turn with the arrow keys, and its buttons don't move about.
#[test]
fn turning_the_tours_pages() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::Help(Some(0)));
    let n = prismo_daw::ui::help::TOUR.len();
    let mut at = vec![];
    for page in 0..n {
        assert_eq!(app.help, Some(page));
        let button = if page + 1 < n { "Next" } else { "Done" };
        let mut ui = Simulator::with_size(settings(), SIZE, app.view());
        at.push(ui.find(button).unwrap().bounds());
        drop(ui);
        let _ = app.update(Message::Key("Right".into()));
    }
    assert_eq!(app.help, Some(n - 1), "it stops at the last");
    assert!(at.windows(2).all(|w| w[0].y == w[1].y && (w[0].x - w[1].x).abs() < 6.0), "{at:?}");
    let _ = app.update(Message::Key("Left".into()));
    assert_eq!(app.help, Some(n - 2));
    shot(&app, "tour-turned");
}

/// A song that's begun from "Beat" has one, to be heard at once, or changed for another.
#[test]
fn the_beat_card_has_a_beat() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("beat".into()));
    let beat = |app: &App| app.set.tracks[0].clips[0].clone();
    let first = beat(&app);
    assert!(!first.notes.is_empty() && first.length == app.set.loop_end, "it goes all the way round");
    assert!(app.set.tracks[1..].iter().all(|t| t.clips.is_empty()));
    shot(&app, "beat-card");
    drive(&mut app, |ui| {
        ui.click("Another one").unwrap();
    });
    assert_ne!(beat(&app).name, first.name);
    assert_eq!(beat(&app).length, first.length);
}

/// The start page: its words can be made bigger there, and Find opens over it, to be seen.
#[test]
fn finding_from_the_start_page() {
    let mut app = App::new(Set::demo(), None, false);
    app.home = true;
    for (press, big) in [("Bigger words", 1.2), ("Bigger still", 1.45), ("Normal size words", 1.0)] {
        drive(&mut app, |ui| {
            ui.click(press).unwrap();
        });
        assert_eq!((app.big, app.home), (big, true));
    }
    key(&mut app, "Cmd+K");
    let _ = app.update(Message::PaletteQuery("bigger words".into()));
    shot(&app, "home-find");
    drive(&mut app, |ui| {
        ui.click("Bigger words and buttons").unwrap();
    });
    assert!(app.home && app.big == 1.2 && app.palette.is_none());
    let _ = app.update(Message::Size(1.0));
    // Anything else is for a new song, and goes to it.
    key(&mut app, "Cmd+K");
    let _ = app.update(Message::PaletteQuery("add a drum track".into()));
    let _ = app.update(Message::PaletteRun(0));
    assert!(!app.home && app.set.tracks.len() == 1, "{:?}", app.set.tracks.len());
    // But with one under way, for that.
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::Mute(app.set.tracks[0].id));
    app.home = true;
    key(&mut app, "Cmd+K");
    let _ = app.update(Message::PaletteQuery("add a drum track".into()));
    let _ = app.update(Message::PaletteRun(0));
    assert_eq!(app.set.tracks.len(), 5);
}

#[test]
fn an_opened_song_is_in_sight() {
    let mut app = App::new(Set::default(), None, false);
    // One that starts far along the timeline.
    let mut far = Set::demo();
    far.tracks.iter_mut().flat_map(|t| &mut t.clips).for_each(|c| c.start += 185.0);
    go_on(&mut app, Message::ImportedProject(Some(Ok((far, vec![])))));
    assert_eq!((app.playhead, app.scroll), (184.0, 180.0));
    assert_eq!(app.track, Some(app.set.tracks[0].id));
    shot(&app, "far-opened");
    // One that's only in the grid.
    let mut grid = Set::demo();
    let scene = grid.add_scene();
    let t = grid.tracks[0].id;
    let clip = grid.tracks[0].clips[0].clone();
    grid.tracks.iter_mut().for_each(|t| t.clips.clear());
    grid.put_in_slot(t, scene, clip);
    go_on(&mut app, Message::ImportedProject(Some(Ok((grid, vec![])))));
    assert!(app.view == View::Clips);
    // An ordinary one, from its start.
    go_on(&mut app, Message::ImportedProject(Some(Ok((Set::demo(), vec![])))));
    assert_eq!((app.view == View::Arrange, app.playhead, app.scroll), (true, 0.0, 0.0));
    // And one that's a script says so, and runs with one click.
    app.home = true;
    let dir = std::env::temp_dir().join(format!("prismo-script-{}.wish", std::process::id()));
    std::fs::write(&dir, "host.add(\"Drums\", \"Kit\")\n").unwrap();
    go_on(&mut app, Message::OpenPath(dir.clone()));
    let _ = std::fs::remove_file(&dir);
    shot(&app, "script-opened");
    drive(&mut app, |ui| {
        ui.click("Run it").unwrap();
    });
    assert_eq!(app.set.tracks.len(), 1);
}

#[test]
fn a_piano_from_nothing() {
    let mut app = App::new(Set::default(), None, false);
    drive(&mut app, |ui| {
        ui.click("Or sax, harp, organ").unwrap();
    });
    assert_eq!(app.set.tracks[0].name, "Grand piano");
    shot(&app, "path-one");
    // The Clip page has ways on, and a ready-made part is one press from being heard.
    let _ = app.update(Message::SetTab(Tab::Editor));
    shot(&app, "path-two");
    drive(&mut app, |ui| {
        assert!(ui.find("Play it yourself").is_ok() && ui.find("+ Add a clip").is_ok());
        ui.click("Start with chords").unwrap();
    });
    let c = &app.set.tracks[0].clips[0];
    assert!(!c.notes.is_empty() && app.set.tracks.len() == 1);
    assert!(app.status.contains("Press Play"));
    shot(&app, "path-three");
    // Each kind of track gets its own kind of part.
    use prismo_daw::model::Instrument;
    for (inst, part) in [(Instrument::kit(), 36), (Instrument::prism(Some("Reese")), 0)] {
        let _ = app.update(Message::AddTrack(Kind::Instrument, inst));
        let id = app.track.unwrap();
        let _ = app.update(Message::ReadyMade(id));
        let notes = &app.set.track(id).unwrap().clips[0].notes;
        assert!(notes.iter().any(|n| part == 0 && n.key < 55 || n.key == part));
    }
    #[cfg(debug_assertions)]
    assert!(prismo_daw::ui::tips::missing().is_empty(), "{:?}", prismo_daw::ui::tips::missing());
}

#[test]
fn a_voice_from_nothing() {
    let mut app = App::new(Set::default(), None, false);
    drive(&mut app, |ui| {
        ui.click("A voice or an instrument").unwrap();
    });
    shot(&app, "voice-one");
    let _ = app.update(Message::SetTab(Tab::Editor));
    shot(&app, "voice-two");
    drive(&mut app, |ui| {
        assert!(ui.find("Record now").is_ok() && ui.find("Bring in a recording you have").is_ok());
    });
    let _ = app.update(Message::ExportOpen);
    shot(&app, "voice-three");
    let silent = "There's nothing on the timeline yet, so the file would be silent.";
    drive(&mut app, |ui| assert!(ui.find(silent).is_ok()));
    let mut full = App::new(Set::demo(), None, false);
    let _ = full.update(Message::ExportOpen);
    drive(&mut full, |ui| assert!(ui.find(silent).is_err()));
    #[cfg(debug_assertions)]
    assert!(prismo_daw::ui::tips::missing().is_empty(), "{:?}", prismo_daw::ui::tips::missing());
}

#[test]
fn no_page_is_a_dead_end() {
    use prismo_daw::ui::View;
    for (v, n) in [(View::Clips, "clips"), (View::Mixer, "mixer"), (View::Stage, "stage")] {
        let mut app = App::new(Set::default(), None, false);
        let _ = app.update(Message::SetView(v));
        shot(&app, &format!("empty-{n}"));
        drive(&mut app, |ui| {
            ui.click("Or sax, harp, organ").unwrap();
        });
        // What was asked for is there, on the page it was asked for on.
        assert_eq!((app.set.tracks.len(), app.view), (1, v), "{n}");
        drive(&mut app, |ui| assert!(ui.find("What would you like to start with?").is_err()));
        shot(&app, &format!("begun-{n}"));
    }
    // On the page of squares, what's added goes into one, and its page knows it's there.
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::SetView(View::Clips));
    let _ = app.update(Message::AddTrack(Kind::Instrument, prismo_daw::model::Instrument::sampler("Harp")));
    let _ = app.update(Message::SetTab(Tab::Editor));
    drive(&mut app, |ui| {
        ui.click("Start with chords").unwrap();
    });
    let t = &app.set.tracks[0];
    assert_eq!((t.slots.len(), t.clips.len()), (1, 0));
    assert!(!t.slots[0].clip.notes.is_empty());
    shot(&app, "squares-filled");
    // The code there is to try is heard, in a song with nothing in it.
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::SetTab(Tab::Script));
    let _ = app.update(Message::ScriptRun);
    let names = |a: &App| a.set.tracks.iter().map(|t| t.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&app), ["Drums", "Bass"]);
    let _ = app.update(Message::ScriptRun);
    assert_eq!(app.set.tracks.len(), 2, "once");
    let _ = app.update(Message::Undo);
    assert!(app.set.tracks.is_empty());
}

#[test]
fn the_first_steps_with_a_ready_made_line() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::ShowHome);
    drive(&mut app, |ui| {
        ui.click("Make your first beat").unwrap();
    });
    let _ = drive(&mut app, |ui| {
        ui.click("Show me").unwrap();
    });
    app.playing = true;
    let _ = app.update(Message::Noop);
    shot(&app, "steps-line-before");
    let bass = app.set.tracks.iter().find(|t| t.name == "Bass").unwrap().id;
    let _ = app.update(Message::ReadyMade(bass));
    shot(&app, "steps-line-after");
    let s = app.steps.as_ref().unwrap();
    assert_eq!((s.now(), app.set.length(), app.set.loop_end), (Some(3), 4.0, 4.0));
    assert!(!s.done[5], "it isn't any longer yet");
    assert!(!app.status.contains("Press Play"), "it's playing");
    let line = &app.set.tracks.iter().find(|t| t.name == "Bass").unwrap().clips[0];
    assert!(line.notes.len() >= 2 && line.notes.iter().all(|n| n.start + n.length <= 4.0 + 1e-6));
}

/// Find opens on what people come for most, and a copy's called by the next number.
#[test]
fn first_things_first() {
    let mut app = App::new(Set::demo(), None, false);
    let list = prismo_daw::ui::palette::matches(&app, "");
    assert!(
        list[0].0.starts_with("Add a drum") && list[7].0 == "Save" && list[8].0.starts_with("Export the song"),
        "{:?}",
        list[7].0
    );
    assert!(list.iter().take(9).all(|x| !x.0.contains("utomation") && !x.0.contains("Punch")));
    for _ in 0..3 {
        let _ = app.update(Message::DuplicateTrack(app.track.unwrap_or(app.set.tracks[0].id)));
    }
    let names: Vec<&str> = app.set.tracks.iter().map(|t| t.name.as_str()).filter(|n| n.starts_with("Pad")).collect();
    assert_eq!(names, ["Pad", "Pad 2", "Pad 3", "Pad 4"]);
}

/// Once the first steps are done there's somewhere to go from there, each a press away.
#[test]
fn what_to_do_next() {
    use prismo_daw::ui::{Tab, View};
    let done = || {
        let mut app = App::new(Set::demo(), None, false);
        let _ = app.update(Message::FirstSteps(true));
        app.steps.as_mut().unwrap().done.fill(true);
        app
    };
    let press = |name: &str| {
        let mut app = done();
        drive(&mut app, |ui| {
            ui.click(name).unwrap();
        });
        app
    };
    shot(&done(), "what-next");
    let app = press("Add a tune");
    assert!(app.panel && app.tab == Tab::Browse && app.browse_shelf == "Beats & tunes");
    let app = press("Sing over it");
    let t = app.set.track(app.track.unwrap()).unwrap();
    assert!(t.kind == Kind::Audio && app.status.contains("red button"), "{}", app.status);
    assert!(press("Balance it").view == View::Mixer && press("Share it").export.is_some());
}

/// What's offered after the first steps: a song's made of a loop, so not of what is one already.
#[test]
fn what_comes_next() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::FirstSteps(true));
    app.steps.as_mut().unwrap().done.fill(true);
    let at = |app: &App, words: &str| {
        let mut ui = Simulator::with_size(settings(), SIZE, app.view());
        ui.find(words).ok().map(|t| t.bounds().x)
    };
    assert!(at(&app, "Add a tune") < at(&app, "Make it a song"));
    assert!(at(&app, "Make it a song") < at(&app, "Share it"));
    drive(&mut app, |ui| {
        ui.click("Make it a song").unwrap();
    });
    shot(&app, "what-next-song");
    assert!(at(&app, "Make it a song").is_none() && at(&app, "Share it").is_some());
}

/// A new song says the last can be brought back only if there was one.
#[test]
fn a_new_song_promises_only_what_it_can() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::New);
    assert_eq!(app.status, "A new song. Choose what to start with");
    let _ = app.update(Message::Template("demo".into()));
    let _ = app.update(Message::New);
    assert!(app.status.contains("brings the last one back") && app.set.tracks.is_empty(), "{}", app.status);
    let _ = app.update(Message::Undo);
    assert_eq!(app.set.tracks.len(), 5);
}

/// The opening plays over the start screen, and nothing under it is pressed by the click that ends it.
#[test]
fn the_opening() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::ShowHome);
    app.splash = Some(Default::default());
    let window = iced::window::Id::unique();
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/ui");
    let _ = std::fs::create_dir_all(&dir);
    let (mut now, mut pictures) = (std::time::Instant::now(), 0);
    let mut go_on = |app: &mut App| {
        now += std::time::Duration::from_millis(50);
        let _ = app.update(Message::SplashNext(now));
    };
    while app.splash.is_some() {
        go_on(&mut app);
        pictures += 1;
        assert!(pictures < 100, "it ends");
        if pictures % 5 == 0 && app.splash.is_some() {
            let mut ui = Simulator::with_size(settings(), SIZE, app.view_window(window));
            let snap = ui.snapshot(&app.theme()).unwrap();
            let name = format!("splash-{:02}", pictures / 5);
            for e in std::fs::read_dir(&dir).unwrap().flatten() {
                if e.file_name().to_string_lossy().starts_with(&name) {
                    let _ = std::fs::remove_file(e.path());
                }
            }
            assert!(snap.matches_image(dir.join(format!("{name}.png"))).unwrap());
        }
    }
    assert!(app.home);

    let press = |app: &mut App| {
        let messages: Vec<Message> = {
            let mut ui = Simulator::with_size(settings(), SIZE, app.view_window(window));
            ui.click("Make your first beat").unwrap();
            ui.into_messages().collect()
        };
        for m in messages {
            let _ = app.update(m);
        }
    };
    app.splash = Some(Default::default());
    go_on(&mut app);
    press(&mut app);
    assert!(app.home && app.splash.as_ref().is_some_and(|s| s.is_leaving()), "the click only ends it");
    press(&mut app);
    assert!(!app.home, "what's under it can be pressed as it fades");

    app.splash = Some(Default::default());
    let _ = app.update(Message::OpenPath("no-such-song.prismo".into()));
    assert!(app.splash.is_none(), "a song that's asked for doesn't wait");
}
