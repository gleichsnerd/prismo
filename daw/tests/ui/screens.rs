// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The window as a whole: that everything's explained, fits, and can be taken back.

use super::*;

#[test]
fn right_click_menus() {
    let mut app = App::new(Set::demo(), None, false);
    let n = app.set.tracks[0].clips.len();
    let p = Point::new(beat_x(&app, 2.0), row_y(0));
    drive(&mut app, |ui| right_click(ui, p));
    shot(&app, "menu-clip");
    drive(&mut app, |ui| {
        ui.click("Duplicate").unwrap();
    });
    assert!(app.menu.is_none() && app.set.tracks[0].clips.len() == n + 1);
    // A press outside only closes it.
    drive(&mut app, |ui| right_click(ui, p));
    let before = app.set.clone();
    drive(&mut app, |ui| click(ui, Point::new(1200.0, 700.0)));
    assert!(app.menu.is_none() && app.set == before);
    // A track's, from its header; the copy keeps its effects and what they're tied to.
    let pad = app.set.tracks[0].id;
    let _ = app.update(Message::AddDevice(pad, "Delay".into()));
    let d = app.set.tracks[0].devices[0].id;
    let _ = app.update(Message::AddPoint {
        track: pad,
        target: Target::Device { device: d, param: 0 },
        beat: 0.0,
        value: 0.5,
    });
    drive(&mut app, |ui| right_click(ui, Point::new(40.0, row_y(0) + 38.0)));
    shot(&app, "menu-track");
    drive(&mut app, |ui| {
        ui.click("Duplicate the track").unwrap();
    });
    let t = &app.set.tracks[1];
    assert_eq!(t.name, "Pad 2");
    assert!(t.devices[0].id != d);
    assert_eq!(t.automation[0].target, Target::Device { device: t.devices[0].id, param: 0 });
    let ids: Vec<u64> = app.set.tracks.iter().flat_map(|t| t.clips.iter().map(|c| c.id)).collect();
    assert_eq!(ids.iter().collect::<std::collections::HashSet<_>>().len(), ids.len(), "no id twice");
    // An empty place on a lane.
    let p = Point::new(beat_x(&app, 40.0), row_y(2));
    drive(&mut app, |ui| right_click(ui, p));
    drive(&mut app, |ui| {
        ui.click("Add a clip here").unwrap();
    });
    assert_eq!(app.set.clip(app.open.unwrap()).unwrap().1.start, 40.0);
}

/// Every button on every screen has a tooltip.
#[test]
fn every_button_explains_itself() {
    let mut app = App::new(Set::demo(), None, false);
    let pad = app.set.tracks[0].id;
    let _ = app.update(Message::AddDevice(pad, "Delay".into()));
    let _ = app.update(Message::AddDevice(pad, "Compressor".into()));
    for k in ["LFO", "Envelope", "Follower", "Steps", "Wish"] {
        let _ = app.update(Message::AddModOf(pad, k.into()));
        let _ = app.update(Message::ModRoute(pad, Target::Volume));
        let _ = app.view();
    }
    let _ = app.update(Message::AddTrack(Kind::Return, Instrument::kit()));
    let _ = app.update(Message::AddSend(pad, "Reverb".into()));
    let _ = app.update(Message::ShowLane(pad, "Volume".into()));
    let _ = app.update(Message::AddMarker(4.0));
    let _ = app.update(Message::SnapshotTake);
    let _ = app.update(Message::AddTempo);
    let _ = app.update(Message::AddMeter);
    let clips = [app.set.tracks[0].clips[0].id, app.set.tracks[2].clips[0].id];
    for c in clips {
        let _ = app.update(Message::OpenClip(c));
        let _ = app.view();
        let _ = app.update(Message::ClipWish);
        let _ = app.view();
    }
    for v in [View::Arrange, View::Studio, View::Mixer, View::Stage, View::Score] {
        let _ = app.update(Message::SetView(v));
        for t in [Tab::Devices, Tab::Editor, Tab::Song, Tab::Script, Tab::Setup, Tab::History, Tab::Browse] {
            let _ = app.update(Message::SelectTrack(pad));
            let _ = app.update(Message::SetTab(t));
            let _ = app.view();
        }
    }
    for p in 0..prismo_daw::ui::help::TOUR.len() + 2 {
        let _ = app.update(Message::Help(Some(p)));
        let _ = app.view();
    }
    let _ = app.update(Message::Help(None));
    let _ = app.update(Message::ExportOpen);
    let _ = app.view();
    let _ = app.update(Message::Dismiss);
    let _ = app.update(Message::FirstSteps(true));
    let _ = app.view();
    let _ = app.update(Message::ShowHome);
    let _ = app.view();
    assert_eq!(prismo_daw::ui::tips::missing(), Vec::<String>::new());
}

/// The everyday jobs, done by someone who only reads what's on the screen: how many presses each
/// takes. More than three means it's been buried.
#[test]
fn everyday_jobs_are_in_sight() {
    let fresh = || App::new(Set::demo(), None, false);
    let press = |app: &mut App, words: &[&str]| {
        assert!(words.len() <= 3, "{words:?}");
        for w in words {
            drive(app, |ui| {
                ui.click(*w).unwrap_or_else(|_| panic!("there's no {w} to press, of {words:?}"));
            });
        }
    };
    let open_menu = |app: &mut App, row: usize| {
        let p = Point::new(beat_x(app, 2.0), row_y(row));
        drive(app, |ui| right_click(ui, p));
    };

    // More music
    let mut app = fresh();
    let n = app.set.tracks.len();
    press(&mut app, &["Drums"]);
    // The track that's called that is picked, not another added.
    assert_eq!(app.set.tracks.len(), n);
    press(&mut app, &["Synth"]);
    assert_eq!(app.set.tracks.len(), n + 1);
    // Drawn on the empty track: "+ Add a clip".
    let p = Point::new(330.0, row_y(n));
    drive(&mut app, |ui| click(ui, p));
    assert_eq!(app.set.tracks[n].clips.len(), 1);

    // A clip twice over, round and round, silent, gone.
    let mut app = fresh();
    open_menu(&mut app, 1);
    press(&mut app, &["Duplicate"]);
    assert_eq!(app.set.tracks[1].clips.len(), 2);
    open_menu(&mut app, 0);
    press(&mut app, &["Repeat it"]);
    assert!(app.set.tracks[0].clips[0].looped.is_some());
    open_menu(&mut app, 0);
    // Its tracks say Mute, too: it's the one between these two in the menu.
    drive(&mut app, |ui| {
        let over = ui.find("Leave bar 1 empty").unwrap().bounds();
        let under = ui.find("Copy").unwrap().bounds();
        click(ui, Point::new(under.center_x(), (over.center_y() + under.center_y()) / 2.0));
    });
    assert!(app.set.tracks[0].clips[0].mute);
    open_menu(&mut app, 0);
    press(&mut app, &["Delete"]);
    assert!(app.set.tracks[0].clips.is_empty());

    // An effect, a pattern, sharing it, help.
    let mut app = fresh();
    press(&mut app, &["Bass", "Sound & effects", "Reverb"]);
    assert_eq!(app.set.tracks[1].devices.len(), 1);
    let mut app = fresh();
    press(&mut app, &["Export"]);
    assert!(app.export.is_some());
    let mut app = fresh();
    press(&mut app, &["Mixer"]);
    assert_eq!(app.view, View::Mixer);
    let mut app = fresh();
    press(&mut app, &["?"]);
    assert!(app.help.is_some());
}

/// A menu is short enough to read at a glance, its rarer things a page away.
#[test]
fn menus_stay_short() {
    use prismo_daw::pool::Audio;
    let mut app = App::new(Set::demo(), None, false);
    let x: Vec<f32> = (0..96000 * 4).map(|i| (i as f32 * 0.01).sin() * 0.3).collect();
    let _ = app.update(Message::AudioLoaded(vec![("a.wav".into(), Ok(std::sync::Arc::new(Audio::new(x))))]));
    let row = app.set.tracks.len() - 1;
    let p = Point::new(beat_x(&app, 2.0), row_y(row));
    drive(&mut app, |ui| right_click(ui, p));
    shot(&app, "short-one");
    let has = |app: &mut App, w: &str| {
        let mut there = false;
        drive(app, |ui| there = ui.find(w).is_ok());
        there
    };
    for w in ["Open", "Duplicate", "Repeat it", "Split here", "Leave bar 1 empty", "Mute", "Copy", "Cut", "Delete"] {
        assert!(has(&mut app, w), "{w}");
    }
    assert!(!has(&mut app, "Drums, from its beat"));
    let at = app.menu.as_ref().unwrap().at;
    drive(&mut app, |ui| {
        ui.click("Turn it into\u{2026}").unwrap();
    });
    assert!(has(&mut app, "Drums, from its beat") && !has(&mut app, "Duplicate"));
    assert_eq!(app.menu.as_ref().unwrap().at, at, "the page is where the menu was");
    shot(&app, "short-into");
    drive(&mut app, |ui| {
        ui.click("\u{2190} Turn it into").unwrap();
    });
    assert!(has(&mut app, "Duplicate"));
    let _ = app.update(Message::CloseMenu);
    let _ = app.update(Message::TrackMenu(app.set.tracks[1].id));
    shot(&app, "short-track");
}

#[test]
fn main_screens() {
    use prismo_daw::ui::View;
    let mut app = App::new(Set::demo(), None, false);
    let first = app.set.tracks[0].id;
    let _ = app.update(Message::SelectTrack(first));
    let _ = app.update(Message::SetTab(Tab::Devices));
    shot(&app, "main-sound");
    let clip = app.set.tracks[0].clips[0].id;
    let _ = app.update(Message::OpenClip(clip));
    let _ = app.update(Message::SetTab(Tab::Editor));
    shot(&app, "main-clip");
    let _ = app.update(Message::SetTab(Tab::Song));
    shot(&app, "main-song");
    let _ = app.update(Message::SetView(View::Mixer));
    shot(&app, "main-mixer");
}

/// What's been done says what to, so that one step can be told from another.
#[test]
fn history_says_what_to() {
    use prismo_daw::model::Instrument;
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("beat".into()));
    let (drums, bass) = (app.set.tracks[0].id, app.set.tracks[1].id);
    let _ = app.update(Message::ReadyMade(bass));
    let line = app.set.track(bass).unwrap().clips[0].name.clone();
    let _ = app.update(Message::Louder(drums, -3.0));
    let _ = app.update(Message::AddDevice(bass, "delay".into()));
    let _ = app.update(Message::AddTrack(Kind::Instrument, Instrument::sampler("Harp")));
    let _ = app.update(Message::Nudge(-1.0));
    let _ = app.update(Message::SetTab(Tab::History));
    shot(&app, "history-to");
    drive(&mut app, |ui| {
        for what in ["Drums", "Bass", "Harp", &format!("{line} on Bass")] {
            assert!(ui.find(what).is_ok(), "{what}");
        }
    });
    let mut said = vec![];
    for _ in 0..5 {
        let _ = app.update(Message::Undo);
        said.push(app.status.split(". Redo").next().unwrap().to_string());
    }
    let line = format!("Undone: add a ready-made part ({line} on Bass)");
    let want = [
        "Undone: change the speed",
        "Undone: add a track (Harp)",
        "Undone: add an effect (Bass)",
        "Undone: change the volume (Drums)",
        &line,
    ];
    assert_eq!(said, want);
    let _ = app.update(Message::Redo);
    assert_eq!(app.status, line.replace("Undone", "Done again"));
}

#[test]
fn mistakes_are_taken_back() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::Undo);
    assert_eq!(app.status, "Nothing to undo");
    // Nothing chosen: it says what to do.
    app.selected.clear();
    let _ = app.update(Message::DeleteSelected);
    assert!(app.status.contains("Click a clip first"), "{}", app.status);
    let was = app.set.clone();
    let id = app.set.tracks[1].id;
    let _ = app.update(Message::RemoveTrack(id));
    assert!(app.status.starts_with("Deleted Bass. Undo"), "{}", app.status);
    let _ = app.update(Message::Undo);
    assert_eq!(app.set, was);
    // It no longer offers to bring back what's back.
    assert!(app.status.starts_with("Undone: delete a track (") && !app.status.contains("brings"), "{}", app.status);
    let _ = app.update(Message::Redo);
    assert!(app.status.starts_with("Done again: ") && app.set.track(id).is_none());
    let _ = app.update(Message::Undo);
    // Several at once, and back.
    app.selected = app.set.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id).take(2).collect();
    let _ = app.update(Message::DeleteSelected);
    assert!(app.status.contains("2 clips") && app.status.contains("brings them back"), "{}", app.status);
    let _ = app.update(Message::Undo);
    assert_eq!(app.set, was);
}

#[test]
fn everything_fits_a_small_window() {
    use prismo_daw::ui::View;
    let small = Size::new(1100.0, 700.0);
    let look = |app: &App, name: &str| {
        let mut ui = Simulator::with_size(settings(), small, app.view());
        let snap = ui.snapshot(&app.theme()).unwrap();
        let f = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("target/ui/little-{name}.png"));
        let _ = std::fs::remove_file(f.with_file_name(format!("little-{name}-tiny-skia.png")));
        assert!(snap.matches_image(f).unwrap());
    };
    let fresh = || {
        let mut app = App::new(Set::demo(), None, false);
        let _ = app.update(Message::Resized(small));
        let t = app.set.tracks[0].id;
        let _ = app.update(Message::SelectTrack(t));
        app
    };
    let mut app = fresh();
    look(&app, "arrange");
    let c = app.set.tracks[0].clips[0].id;
    let _ = app.update(Message::OpenClip(c));
    look(&app, "notes");
    let _ = app.update(Message::SetTab(Tab::Setup));
    look(&app, "setup");
    let _ = app.update(Message::SetTab(Tab::Song));
    look(&app, "song");
    let mut app = fresh();
    let _ = app.update(Message::SetView(View::Mixer));
    look(&app, "mixer");
    let t = app.set.tracks[0].id;
    for k in ["distortion", "eq4"] {
        let _ = app.update(Message::AddDevice(t, k.into()));
    }
    look(&app, "mixer-effects");
    // Each effect's card can be drawn there, whatever it has on it.
    for d in prismo_daw::devices::all() {
        let mut app = fresh();
        let _ = app.update(Message::SetView(View::Mixer));
        let _ = app.update(Message::AddDevice(t, d.kind.into()));
        let mut ui = Simulator::with_size(settings(), small, app.view());
        assert!(ui.find("Remove").is_ok(), "{}", d.name);
    }
    let mut app = fresh();
    let _ = app.update(Message::SetView(View::Clips));
    look(&app, "clips");
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Resized(small));
    look(&app, "begin");
    app.home = true;
    look(&app, "home");
}

/// Everything can be bigger, but never so big that the page doesn't fit its window.
#[test]
fn everything_can_be_bigger() {
    let mut app = App::new(Set::demo(), None, false);
    app.big = 1.45;
    let _ = app.update(Message::Resized(Size::new(1480.0, 940.0)));
    // This window has room for a third more, not for half.
    let by = app.scale_window(None);
    assert!((by - 940.0f32 / 700.0).abs() < 0.01, "{by}");
    assert!(app.size.0 >= 1099.0 && app.size.1 >= 699.0, "{:?}", app.size);
    let _ = app.update(Message::Resized(Size::new(2560.0, 1400.0)));
    assert!((app.scale_window(None) - 1.45).abs() < 0.01);
    let _ = app.update(Message::Resized(Size::new(1100.0, 700.0)));
    assert_eq!((app.scale_window(None), app.size), (1.0, (1100.0, 700.0)));
}

/// However wide the window, the bar along the top has its last button on it.
#[test]
fn the_top_bar_fits() {
    for (w, more) in (1100..=1700).step_by(10).flat_map(|w| [(w, false), (w, true)]) {
        let size = iced::Size::new(w as f32, 800.0);
        let mut app = App::new(Set::demo(), None, false);
        let _ = app.update(Message::Resized(size));
        // With the two that are there only while they're on.
        if more {
            let _ = app.update(Message::PunchSet(true));
            let _ = app.update(Message::AutoSet(prismo_daw::ui::AutoMode::Touch));
        }
        let mut ui = Simulator::with_size(settings(), size, app.view());
        let help = ui.find("?").unwrap_or_else(|_| panic!("no ? at {w} {more}")).bounds();
        assert!(help.x + help.width <= size.width, "{w}: {help:?}");
        ui.click("?").unwrap_or_else(|_| panic!("? is off the edge at {w} {more}"));
        assert!(ui.into_messages().any(|m| matches!(m, Message::Help(_))), "{w}");
    }
}

/// However much there is to say, the buttons along the bottom are all there.
#[test]
fn the_bottom_bar_fits() {
    for w in [1100.0, 1280.0, 1440.0, 1512.0, 1728.0] {
        let size = iced::Size::new(w, 800.0);
        let mut app = App::new(Set::demo(), None, false);
        let _ = app.update(Message::Resized(size));
        let _ = app.update(Message::Solo(app.set.tracks[1].id));
        let _ = app.update(Message::PunchSet(true));
        let _ = app.update(Message::AutoSet(prismo_daw::ui::AutoMode::Touch));
        app.status =
            "Something long to say about what's just been done, and what to do about it if it wasn't what you \
                      meant to do, which goes on for longer than anyone would want it to"
                .into();
        // The message can be read, too.
        {
            let mut ui = Simulator::with_size(settings(), size, app.view());
            let said = ui.find(app.status.as_str()).unwrap().bounds();
            assert!(said.width > 150.0, "{w}: {said:?}");
            ui.click("Only Bass is heard. Hear all").unwrap();
            assert!(ui.into_messages().any(|m| matches!(m, Message::HearAll)));
        }
        app.status.clear();
        for (b, want) in [
            ("Only Bass is heard. Hear all", "HearAll"),
            ("Records in the loop", "TogglePunch"),
            ("Records knobs", "AutoSet(Read)"),
            ("No sound. Fix it", ""),
            ("Hide", "TogglePanel"),
        ] {
            let mut ui = Simulator::with_size(settings(), size, app.view());
            let at = ui.find(b).unwrap_or_else(|_| panic!("no {b} at {w}")).bounds();
            assert!(at.x + at.width <= w, "{b} at {w}: {at:?}");
            ui.click(b).unwrap_or_else(|_| panic!("{b} can't be pressed at {w}"));
            let m: Vec<String> = ui.into_messages().map(|m| format!("{m:?}")).collect();
            assert!(m.iter().any(|m| m.starts_with(want)), "{b} at {w}: {m:?}");
        }
    }
}

/// What was said about something earlier doesn't stay as if it were about what's just been done.
#[test]
fn old_words_go_when_the_song_changes() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("demo".into()));
    let first = app.status.clone();
    assert!(first.contains("Press Play"), "{first}");
    // Looking about changes nothing, so it's still so.
    let _ = app.update(Message::SetTab(Tab::Browse));
    let _ = app.update(Message::Tick);
    assert_eq!(app.status, first);
    let _ = app.update(Message::UseInstrument("Real · Grand piano".into(), true));
    assert!(app.status.starts_with("Grand piano is on a new track"), "{}", app.status);
    let pad = app.set.tracks[0].id;
    let _ = app.update(Message::Mute(pad));
    assert!(!app.status.contains("Grand piano"), "{}", app.status);
    // The same thing done twice is said twice.
    let clip = |a: &App| a.set.tracks[3].clips[0].id;
    for _ in 0..2 {
        let c = clip(&app);
        let _ = app.update(Message::SelectClip(Some(c)));
        let _ = app.update(Message::DeleteSelected);
        assert!(app.status.starts_with("Deleted the clip"), "{}", app.status);
    }
}

/// With a clip just opened, everything is its notes; the song's clips are what's chosen from the
/// timeline.
#[test]
fn everything_is_what_is_in_front_of_you() {
    let mut app = App::new(Set::demo(), None, false);
    let key = |app: &mut App, k: &str| drop(app.update(Message::Key(k.into())));
    let clips = |app: &App| app.set.tracks.iter().map(|t| t.clips.len()).sum::<usize>();
    let (c, all) = (app.set.tracks[0].clips[0].id, clips(&app));
    let _ = app.update(Message::OpenClip(c));
    key(&mut app, "Cmd+A");
    assert!(app.status.starts_with("All ") && app.status.contains("notes are chosen"), "{}", app.status);
    key(&mut app, "Delete");
    assert_eq!(clips(&app), all);
    assert!(app.set.clip(c).unwrap().1.notes.is_empty());
    key(&mut app, "Cmd+A");
    assert_eq!(app.status, "There are no notes in this clip yet");
    key(&mut app, "Cmd+Z");
    // Just opened, Delete's for the clip still.
    let _ = app.update(Message::OpenClip(c));
    key(&mut app, "Delete");
    assert_eq!(clips(&app), all - 1);
    key(&mut app, "Cmd+Z");
    // From the timeline, it's all the clips.
    let _ = app.update(Message::OpenClip(c));
    let _ = app.update(Message::SelectClip(None));
    key(&mut app, "Cmd+A");
    assert_eq!((app.selected.len(), app.status.as_str()), (all, &*format!("All {all} clips in the song are chosen")));
    // A recording that's open is all of what's in front of you, too.
    let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
    let t = app.track.unwrap();
    app.set.looping = false;
    let sung = prismo_daw::edit::lay_recording(&mut app.set, t, 7001, 0.0, 20.0, 0.0).unwrap();
    for k in ["Delete", "Cmd+X"] {
        let _ = app.update(Message::OpenClip(sung));
        key(&mut app, "Cmd+A");
        assert!(app.status.starts_with("All of the recording is chosen") && app.part.is_some(), "{}", app.status);
        shot(&app, "recording-all-chosen");
        key(&mut app, k);
        assert_eq!((clips(&app), app.set.clip(sung).is_none()), (all, true), "only that goes");
        let says = if k == "Delete" { "Deleted the clip. " } else { "Cut the clip. " };
        assert!(app.status.starts_with(says), "{}", app.status);
        key(&mut app, "Cmd+Z");
    }
}

/// A menu isn't covered by what the button that opened it says about itself: with the pointer still on that
/// button, it looks just as it does with the pointer away.
#[test]
fn a_menu_has_no_words_over_it() {
    let mut app = App::new(Set::demo(), None, false);
    let track = app.set.tracks[2].id;
    let more = Point::new(258.0, row_y(2) + 3.0);
    let picture = |app: &App, name: &str, pointer: Point| {
        let mut ui = Simulator::with_size(settings(), SIZE, app.view());
        ui.point_at(pointer);
        for _ in 0..3 {
            ui.simulate([iced::Event::Window(iced::window::Event::RedrawRequested(iced::time::Instant::now()))]);
            std::thread::sleep(std::time::Duration::from_millis(400));
        }
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/ui");
        let file = folder.join(format!("{name}-tiny-skia.png"));
        let _ = std::fs::remove_file(&file);
        assert!(ui.snapshot(&app.theme()).unwrap().matches_image(folder.join(format!("{name}.png"))).unwrap());
        std::fs::read(file).unwrap()
    };
    let away = Point::new(1200.0, 500.0);
    assert!(picture(&app, "words-on", more) != picture(&app, "words-off", away), "it says what it's for");
    let _ = app.update(Message::TrackMenu(track));
    // It opens beside the button.
    app.menu.as_mut().unwrap().at = more + iced::Vector::new(15.0, -10.0);
    assert!(picture(&app, "words-menu-on", more) == picture(&app, "words-menu-off", away));
}
