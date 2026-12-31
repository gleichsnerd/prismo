// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Writing Wish: the list by the caret, its keys, and its colours.

use super::*;
use iced::keyboard::key::Named;
use iced::widget::text_editor::{Action, Content, Edit, Motion};
use prismo_daw::ui::writing::Pick;

const SCRIPT: &str = "-- a bass line, and hats that come and go\nlocal bass = host.track(\"Bass\")\nseq.tempo(118)\n\n\
                      seq.loop(\"line\", {every = 4}, function(t)\n  t:steps(bass, \"a1 ~ a1 [c2 e2]\", {vel = 0.7})\n  \
                      if t:every(4, 3) then\n    \n  end\nend)";

fn writing(words: &str) -> App {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SetTab(Tab::Script));
    app.panel = true;
    app.editor = Content::with_text(SCRIPT);
    for _ in 0..7 {
        app.editor.perform(Action::Move(Motion::Down));
    }
    app.editor.perform(Action::Move(Motion::End));
    for c in words.chars() {
        let _ = app.update(Message::ScriptEdit(Action::Edit(Edit::Insert(c))));
    }
    app
}

/// Into the page, as it is now: what a click does to the caret is left out.
fn into_page<'a>(app: &'a App) -> Simulator<'a, Message> {
    let mut ui = Simulator::with_size(settings(), SIZE, app.view());
    ui.point_at(Point::new(400.0, SIZE.height - 80.0));
    let _ = ui.simulate(iced_test::simulator::click());
    ui.point_at(Point::new(5.0, 5.0));
    ui
}

fn picture(app: &App, name: &str) {
    let mut ui = into_page(app);
    // (The first look finds the caret.)
    let _ = ui.snapshot(&app.theme()).unwrap();
    let snap = ui.snapshot(&app.theme()).unwrap();
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/ui");
    let file = dir.join(format!("{name}-tiny-skia.png"));
    let _ = std::fs::remove_file(&file);
    assert!(snap.matches_image(dir.join(format!("{name}.png"))).unwrap());
}

fn last(ui: Simulator<'_, Message>) -> Message {
    ui.into_messages().last().unwrap()
}

#[test]
fn its_keys() {
    let app = writing("t:st");
    assert_eq!(app.suggest.as_ref().map(|s| s.found.all[0].name.as_str()), Some("t:steps"));
    for (key, is) in [
        (Named::ArrowDown, "Suggest(Step(1))"),
        (Named::ArrowUp, "Suggest(Step(-1))"),
        (Named::Enter, "Suggest(Take(0))"),
        (Named::Tab, "Suggest(Take(0))"),
        (Named::Escape, "Suggest(Close)"),
        (Named::ArrowLeft, "ScriptEdit(Move(Left))"),
    ] {
        let mut ui = into_page(&app);
        assert_eq!(ui.tap_key(key), iced::event::Status::Captured, "{key:?}");
        assert_eq!(format!("{:?}", last(ui)), is);
    }
    // With Cmd (or Ctrl) held: to run it, and to have the list.
    for (key, is) in [(Named::Enter, "ScriptRun"), (Named::Space, "Suggest(Open(false))")] {
        let mut ui = into_page(&app);
        let mut press = iced_test::simulator::press_key(key, None);
        if let iced::Event::Keyboard(iced::keyboard::Event::KeyPressed { modifiers, .. }) = &mut press {
            *modifiers = iced::keyboard::Modifiers::CTRL;
        }
        let _ = ui.simulate([press]);
        assert_eq!(format!("{:?}", last(ui)), is);
    }
    // Without the list they're for the page.
    let app = writing("");
    let mut ui = into_page(&app);
    let _ = ui.tap_key(Named::Enter);
    assert_eq!(format!("{:?}", last(ui)), "ScriptEdit(Edit(Enter))");
}

#[test]
fn it_can_be_pressed() {
    let app = writing("t:");
    let mut ui = into_page(&app);
    let _ = ui.snapshot(&app.theme()).unwrap();
    ui.click("t:steps").expect("it's in the list");
    let said: Vec<String> = ui.into_messages().map(|m| format!("{m:?}")).collect();
    assert!(said.iter().any(|m| m == "Suggest(Take(1))"), "{said:?}");
}

#[test]
fn how_it_looks() {
    picture(&writing(""), "wish-colours");
    let mut app = writing("t:");
    let _ = app.update(Message::Suggest(Pick::Step(1)));
    picture(&app, "wish-suggests");
    let mut app = writing("t:play(\"Bass\", \"c3\"):set(\"Bass\", \"cut");
    picture(&app, "wish-suggests-control");
    app = writing("host.track(\"Bass\").instrument = \"");
    for _ in 0..12 {
        let _ = app.update(Message::Suggest(Pick::Step(1)));
    }
    picture(&app, "wish-suggests-sound");
    let _ = app.update(Message::Paper(true));
    picture(&app, "wish-suggests-paper");
    let _ = app.update(Message::Paper(false));
}
