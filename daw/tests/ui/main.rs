// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The window, driven headless: clicks and drags go through iced's simulator, the messages
//! they make go back into the app, and screenshots land in `target/ui/` to look at (set
//! ICED_TEST_BACKEND=tiny-skia to draw them without a GPU).

mod agents;
mod alike;
mod arrange;
mod browse;
mod clip;
mod files;
mod find;
mod gear;
mod grid;
mod keys;
mod mixing;
#[path = "../plugins/mod.rs"]
mod plugins;
mod recording;
mod screens;
mod sounds;
mod start;
mod studio;
mod tracks;
mod writing;

use iced::{Point, Settings, Size, mouse};
use iced_test::simulator::Simulator;
use prismo_daw::model::{Instrument, Kind, Set, Target};
use prismo_daw::ui::{App, Message, Tab, View, arrange::HEADER, style, timeline};

/// Whether letters play notes is the whole program's: tests that turn it on take turns.
static PIANO: std::sync::Mutex<()> = std::sync::Mutex::new(());

const SIZE: Size = Size { width: 1480.0, height: 940.0 };

fn settings() -> Settings {
    Settings {
        fonts: style::FONTS.iter().map(|f| (*f).into()).collect(),
        default_font: style::SANS,
        ..Settings::default()
    }
}

/// To another song, whatever becomes of this one.
fn go_on(app: &mut App, m: Message) {
    let _ = app.update(m);
    if app.closing.is_some() {
        let _ = app.update(Message::Close(prismo_daw::ui::Close::Lose));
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

#[test]
fn the_demo_set() {
    let app = App::new(Set::demo(), None, false);
    shot(&app, "timeline");
}

const TOP: f32 = 86.0; // the lanes' top: under the transport and the ruler
const PANEL_TOP: f32 = 582.0;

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

fn click(ui: &mut Simulator<'_, Message>, p: Point) {
    press(ui, p);
    release(ui, p);
}

fn right_click(ui: &mut Simulator<'_, Message>, p: Point) {
    ui.point_at(p);
    ui.simulate([iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right))]);
}

// The icons in the top bar.
const LOOP: Point = Point::new(474.0, 23.0);
const METRONOME: Point = Point::new(508.0, 23.0);
fn beat_x(app: &App, beat: f64) -> f32 {
    HEADER + ((beat - app.scroll) * app.zoom as f64) as f32
}

fn row_y(lane: usize) -> f32 {
    TOP + lane as f32 * timeline::ROW + timeline::ROW / 2.0
}

fn key(app: &mut App, k: &str) {
    assert!(prismo_daw::ui::keys::find(k).is_some(), "{k} isn't a shortcut");
    let _ = app.update(Message::Key(k.into()));
}

/// The middle of a square of the clip grid, or of its starting end.
fn square(col: usize, row: usize, start: bool) -> Point {
    Point::new(
        150.0 + 142.0 * col as f32 + if start { 14.0 } else { 80.0 },
        45.0 + 41.0 + 34.0 + 46.0 * row as f32 + 23.0,
    )
}

/// Hold something, take it to a place, and have a picture taken there before it's let go of.
fn drag_seen(app: &mut App, from: Point, to: Point, name: &str) {
    let pic = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("target/ui/{name}-tiny-skia.png"));
    let _ = std::fs::create_dir_all(pic.parent().unwrap());
    let _ = std::fs::remove_file(&pic);
    let theme = app.theme();
    drive(app, |ui| {
        press(ui, from);
        for p in [Point::new((from.x + to.x) / 2.0, to.y), to] {
            ui.point_at(p);
            ui.simulate([iced::Event::Mouse(mouse::Event::CursorMoved { position: p })]);
        }
        let snap = ui.snapshot(&theme).unwrap();
        assert!(snap.matches_image(pic.with_file_name(format!("{name}.png"))).unwrap());
        release(ui, to);
    });
}
