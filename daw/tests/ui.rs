// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The Timeline, driven headless: clicks and drags go through iced's simulator, the messages
//! they make go back into the app, and screenshots land in `target/ui/` to look at (set
//! ICED_TEST_BACKEND=tiny-skia to draw them without a GPU).

use iced::{Point, Settings, Size, mouse};
use iced_test::simulator::Simulator;
use prismo_daw::model::{Instrument, Set};
use prismo_daw::ui::{App, HEADER, Message, style, timeline};

const SIZE: Size = Size { width: 1440.0, height: 900.0 };

fn settings() -> Settings {
    Settings {
        fonts: style::FONTS.iter().map(|f| (*f).into()).collect(),
        default_font: style::SANS,
        ..Settings::default()
    }
}

/// Run `events` against the app's view, then apply the messages they made.
fn drive(app: &mut App, events: impl FnOnce(&mut Simulator<'_, Message>)) -> Vec<Message> {
    let messages: Vec<Message> = {
        let mut ui = Simulator::with_size(settings(), SIZE, app.view());
        events(&mut ui);
        ui.into_messages().collect()
    };
    for m in &messages {
        let _ = app.update(m.clone());
    }
    messages
}

fn shot(app: &App, name: &str) {
    let mut ui = Simulator::with_size(settings(), SIZE, app.view());
    let snap = ui.snapshot(&app.theme()).expect("a snapshot");
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/ui");
    let _ = std::fs::create_dir_all(&dir);
    for e in std::fs::read_dir(&dir).unwrap().flatten() {
        if e.file_name().to_string_lossy().starts_with(&format!("{name}-")) {
            let _ = std::fs::remove_file(e.path());
        }
    }
    assert!(snap.matches_image(dir.join(format!("{name}.png"))).unwrap());
}

fn press(ui: &mut Simulator<'_, Message>, p: Point) {
    ui.point_at(p);
    ui.simulate([iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))]);
}
fn release(ui: &mut Simulator<'_, Message>, p: Point) {
    ui.point_at(p);
    ui.simulate([
        iced::Event::Mouse(mouse::Event::CursorMoved { position: p }),
        iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
    ]);
}
fn drag(ui: &mut Simulator<'_, Message>, from: Point, to: Point) {
    press(ui, from);
    for i in 1..=4 {
        let t = i as f32 / 4.0;
        let p = Point::new(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t);
        ui.point_at(p);
        ui.simulate([iced::Event::Mouse(mouse::Event::CursorMoved { position: p })]);
    }
    release(ui, to);
}

/// where the timeline canvas starts on screen: right of the headers, under the transport
fn timeline_origin(app: &App) -> Point {
    // the transport bar's height, found by where the TRACKS label sits
    let _ = app;
    Point::new(HEADER, 51.0)
}

fn beat_x(app: &App, beat: f64) -> f32 {
    timeline_origin(app).x + ((beat - app.scroll) * app.zoom as f64) as f32
}
fn lane_y(app: &App, lane: usize) -> f32 {
    timeline_origin(app).y + timeline::RULER + lane as f32 * timeline::ROW + timeline::ROW / 2.0
}

#[test]
fn the_demo_set() {
    let app = App::new(Set::demo(), None, false);
    shot(&app, "timeline");
}

#[test]
fn transport_and_tracks() {
    let mut app = App::new(Set::demo(), None, false);
    drive(&mut app, |ui| {
        ui.click("Loop").unwrap();
    });
    assert!(!app.set.looping);
    drive(&mut app, |ui| {
        ui.click("Click").unwrap();
    });
    assert!(app.set.metronome);
    drive(&mut app, |ui| {
        ui.click("+").unwrap();
    });
    assert_eq!(app.set.tempo, 113.0);
    drive(&mut app, |ui| {
        ui.click("Play").unwrap();
    });
    assert!(app.playing);
    drive(&mut app, |ui| {
        ui.click("Pause").unwrap();
    });
    assert!(!app.playing);

    // mute and solo, and a new track
    drive(&mut app, |ui| {
        ui.click("+ Kit").unwrap();
    });
    assert_eq!(app.set.tracks.len(), 5);
    assert!(matches!(app.set.tracks[4].instrument, Instrument::Kit));
    assert_eq!(app.set.tracks[4].name, "Drums 2");
    let m = drive(&mut app, |ui| {
        ui.click("M").unwrap();
    });
    assert!(matches!(m[..], [Message::Mute(_)]));
    assert!(app.set.tracks[0].mute);

    // undo all of it, one step at a time
    for _ in 0..5 {
        drive(&mut app, |ui| {
            ui.click("Undo").unwrap();
        });
    }
    assert_eq!(app.set, Set::demo());
    drive(&mut app, |ui| {
        ui.click("Redo").unwrap();
    });
    assert!(!app.set.looping);
}

#[test]
fn clips_on_the_timeline() {
    let mut app = App::new(Set::demo(), None, false);
    let bass = app.set.tracks[1].id;

    // double-click an empty stretch of the bass lane: a two-bar clip at bar 5, opened
    let p = Point::new(beat_x(&app, 17.5), lane_y(&app, 1));
    drive(&mut app, |ui| {
        press(ui, p);
        release(ui, p);
        press(ui, p);
        release(ui, p);
    });
    let (t, c) = app.set.clip(app.open.expect("opened")).unwrap();
    assert_eq!((t.id, c.start, c.length), (bass, 16.0, 8.0));
    let made = c.id;
    shot(&app, "piano-roll-empty");

    // drag it two bars right and down onto the drums
    let from = Point::new(beat_x(&app, 18.0), lane_y(&app, 1));
    let to = Point::new(beat_x(&app, 26.0), lane_y(&app, 2));
    drive(&mut app, |ui| drag(ui, from, to));
    let (t, c) = app.set.clip(made).unwrap();
    assert_eq!((t.name.as_str(), c.start), ("Drums", 24.0));

    // resize it by its right edge to three bars
    let edge = Point::new(beat_x(&app, 32.0) - 3.0, lane_y(&app, 2));
    let to = Point::new(beat_x(&app, 36.0), lane_y(&app, 2));
    drive(&mut app, |ui| drag(ui, edge, to));
    assert_eq!(app.set.clip(made).unwrap().1.length, 12.0);

    // the ruler: a click moves the playhead, a drag sets the loop
    let ry = timeline_origin(&app).y + 14.0;
    let at = Point::new(beat_x(&app, 6.0), ry);
    drive(&mut app, |ui| {
        press(ui, at);
        release(ui, at);
    });
    assert_eq!(app.playhead, 6.0);
    let (a, b) = (Point::new(beat_x(&app, 4.0), ry), Point::new(beat_x(&app, 12.0), ry));
    drive(&mut app, |ui| drag(ui, a, b));
    assert_eq!((app.set.loop_start, app.set.loop_end), (4.0, 12.0));

    // delete it, then undo brings it back
    let _ = app.update(Message::SelectClip(Some(made)));
    let _ = app.update(Message::DeleteSelected);
    assert!(app.set.clip(made).is_none());
    let _ = app.update(Message::Undo);
    let _ = app.update(Message::Undo);
    assert!(app.set.clip(made).is_some());
}

#[test]
fn notes_in_the_piano_roll() {
    let mut app = App::new(Set::demo(), None, false);
    let keys = app.set.tracks[3].clips[0].id;
    let _ = app.update(Message::OpenClip(keys));
    shot(&app, "piano-roll");

    // the roll sits above the footer: find a cell from the clip's geometry
    let roll_top = SIZE.height - 30.0 - 330.0 + 41.0;
    let width = SIZE.width - prismo_daw::ui::roll::KEYS;
    let x = |b: f64| prismo_daw::ui::roll::KEYS + (b / 8.0) as f32 * width;
    let top = app.top;
    let y = |k: u8| roll_top + (top as f32 - k as f32) * prismo_daw::ui::roll::NOTE_ROW + 7.0;
    let before = app.set.clip(keys).unwrap().1.notes.len();

    // draw a note at beat 2.5, key 64, a beat long
    let (a, b) = (Point::new(x(2.55), y(64)), Point::new(x(3.45), y(64)));
    drive(&mut app, |ui| drag(ui, a, b));
    let notes = &app.set.clip(keys).unwrap().1.notes;
    assert_eq!(notes.len(), before + 1);
    let n = notes.last().unwrap();
    assert_eq!((n.key, n.start, n.length), (64, 2.5, 1.0));

    // move the first note (69 at beat 0) up two and right a beat
    let (a, b) = (Point::new(x(0.3), y(69)), Point::new(x(1.3), y(71)));
    drive(&mut app, |ui| drag(ui, a, b));
    let n = app.set.clip(keys).unwrap().1.notes[0];
    assert_eq!((n.key, n.start), (71, 1.0));

    // delete it with Delete (it's selected)
    let _ = app.update(Message::DeleteSelected);
    assert_eq!(app.set.clip(keys).unwrap().1.notes.len(), before);
    shot(&app, "piano-roll-edited");
}

#[test]
fn the_kit_names_its_pads() {
    let mut app = App::new(Set::demo(), None, false);
    let beat = app.set.tracks[2].clips[0].id;
    let _ = app.update(Message::OpenClip(beat));
    shot(&app, "kit-roll");
}

#[test]
fn an_empty_set() {
    let app = App::new(Set::default(), None, false);
    shot(&app, "empty");
}

#[test]
fn a_set_saves_and_opens() {
    let mut app = App::new(Set::demo(), None, false);
    let path = std::env::temp_dir().join("prismo-ui-test.json");
    let _ = app.update(Message::Saved(Some(path.clone())));
    let text = std::fs::read_to_string(&path).unwrap();
    let mut other = App::new(Set::default(), None, false);
    let _ = other.update(Message::Opened(Some((path.clone(), text))));
    assert_eq!(other.set, app.set);
    assert!(other.title().starts_with("prismo-ui-test"));
    let _ = std::fs::remove_file(path);
}
