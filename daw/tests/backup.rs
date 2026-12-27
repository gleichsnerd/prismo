// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! A song that was never saved, and Prismo gone: it's there when it's opened again.

use std::time::Duration;

use iced_test::Simulator;
use prismo_daw::model::{Instrument, Kind, Set};
use prismo_daw::ui::{App, Close, Message};

/// Prismo opened, at its start page.
fn open() -> App {
    let mut app = App::new(Set::default(), None, false);
    app.home = true;
    app
}

fn has(app: &App, what: &str) -> bool {
    Simulator::with_size(iced::Settings::default(), (1480.0, 940.0), app.view()).find(what).is_ok()
}

/// A song with a track by that name, some seconds later (and with no sound card).
fn made(app: &mut App, name: &str) {
    let _ = app.update(Message::New);
    let _ = app.update(Message::AddTrack(Kind::Instrument, Instrument::kit()));
    let _ = app.update(Message::RenameTrack(app.track.unwrap(), name.into()));
    let _ = app.update(Message::Released);
    let _ = app.update(Message::BackUp);
    std::thread::sleep(Duration::from_millis(400));
}

fn names(app: &App) -> Vec<&str> {
    app.set.tracks.iter().map(|t| t.name.as_str()).collect()
}

#[test]
fn a_lost_song_is_found() {
    let dir = std::env::temp_dir().join(format!("prismo-backup-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // The only test here, so nothing else is reading it.
    unsafe { std::env::set_var("XDG_DATA_HOME", &dir) };
    const LOST: &str = "Carry on with your song";
    assert!(!has(&open(), LOST));

    // It stops without a word: it's the first thing there next time.
    made(&mut open(), "First");
    let mut app = open();
    assert!(has(&app, LOST));
    let _ = app.update(Message::RestoreAutosave);
    assert_eq!(names(&app), ["First"]);
    assert!(!app.home);
    drop(app);

    // Begun again instead, the lost one isn't written over, by what's done or by what's saved.
    let mut app = open();
    let _ = app.update(Message::New);
    made(&mut app, "Second");
    let saved = dir.join("second.prismo");
    let _ = app.update(Message::Saved(Some(saved.clone())));
    assert!(saved.exists(), "{}", app.status);
    let mut app = open();
    assert!(!has(&app, LOST), "it was passed by once: it's among the rest now");
    let _ = app.update(Message::RestoreAutosave);
    assert_eq!(names(&app), ["First"]);

    // Left on purpose, it's kept, but not put in front of anybody.
    let _ = app.update(Message::Close(Close::Ask));
    let _ = app.update(Message::Close(Close::Lose));
    let mut app = open();
    assert!(!has(&app, LOST));
    let _ = app.update(Message::RestoreAutosave);
    assert_eq!(names(&app), ["First"]);

    // One saved before it was ever backed up doesn't do away with one that was lost.
    made(&mut open(), "Third");
    let mut app = open();
    let _ = app.update(Message::New);
    let _ = app.update(Message::AddTrack(Kind::Instrument, Instrument::kit()));
    let _ = app.update(Message::Saved(Some(dir.join("fourth.prismo"))));
    let mut app = open();
    assert!(has(&app, LOST));
    let _ = app.update(Message::RestoreAutosave);
    assert_eq!(names(&app), ["Third"]);
    let _ = std::fs::remove_dir_all(&dir);
}
