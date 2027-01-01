// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Writing Wish: the list by the caret, its keys, its colours and what's marked in it, and numbers that are dragged.

use super::*;
use iced::keyboard::key::Named;
use iced::widget::text_editor::{Action, Edit, Motion};
use prismo_daw::ui::marks::Code;
use prismo_daw::ui::writing::Pick;

const SCRIPT: &str = "-- a bass line, and hats that come and go\nlocal bass = host.track(\"Bass\")\nseq.tempo(118)\n\n\
                      seq.loop(\"line\", {every = 4}, function(t)\n  t:steps(bass, \"a1 ~ a1 [c2 e2]\", {vel = 0.7})\n  \
                      if t:every(4, 3) then\n    \n  end\nend)";

fn writing(words: &str) -> App {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SetTab(Tab::Script));
    app.panel = true;
    app.editor = Code::with_text(SCRIPT);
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

/// Where a letter of the script is on the screen.
fn letter(app: &App, line: usize, column: usize) -> Point {
    let mut ui = Simulator::with_size(settings(), SIZE, app.view());
    let page = ui.find(iced_test::selector::id("script")).expect("the script's there").bounds();
    Point::new(page.x + 10.0 + (column as f32 + 0.5) * 7.8, page.y + 10.0 + (line as f32 + 0.5) * 16.9)
}

#[test]
fn a_numbers_dragged() {
    let mut app = writing("");
    let there = letter(&app, 2, 11);
    let by = |x: f32| Point::new(there.x + x, there.y);
    // Two steps to the right, and then back past where it was.
    let _ = drive(&mut app, |ui| drag(ui, there, by(24.0)));
    assert!(app.editor.text().contains("seq.tempo(126)"), "{}", app.editor.text());
    let _ = drive(&mut app, |ui| drag(ui, there, by(-24.0)));
    assert!(app.editor.text().contains("seq.tempo(118)"), "{}", app.editor.text());
    assert!(app.editor.selection().is_none());
    // A press that goes nowhere puts the caret there, and beside a number it selects, as ever.
    let made = drive(&mut app, |ui| click(ui, there));
    assert!(!made.iter().any(|m| matches!(m, Message::TurnNumber(_))), "{made:?}");
    assert_eq!(app.editor.cursor().position.line, 2);
    let _ = drive(&mut app, |ui| drag(ui, letter_of(there, -9.0), by(0.0)));
    assert!(app.editor.selection().is_some() && app.editor.text().contains("seq.tempo(118)"));
    // Escape puts it back.
    let _ = drive(&mut app, |ui| {
        press(ui, there);
        for p in [by(12.0), by(30.0)] {
            ui.point_at(p);
            ui.simulate([iced::Event::Mouse(mouse::Event::CursorMoved { position: p })]);
        }
        let _ = ui.tap_key(Named::Escape);
        release(ui, by(60.0));
    });
    assert!(app.editor.text().contains("seq.tempo(118)"), "{}", app.editor.text());
}

fn letter_of(p: Point, by: f32) -> Point {
    Point::new(p.x + by * 7.8, p.y)
}

#[test]
fn what_it_marks() {
    let mut app = writing("t:ply(bass, \"c3\")");
    let _ = app.update(Message::Suggest(Pick::Close));
    app.look_over_here(false);
    // As the thread that plays it would say.
    let mut w = prismo_daw::script::runtime();
    w.follow();
    w.set_tracks(prismo_daw::script::tracks(&app.set));
    w.run(&app.editor.text(), "script").unwrap();
    let lit = w.tick(0.0, 4.0).into_iter().filter_map(|e| match e {
        wish::Event::Note { beat, length, from: Some(place), .. } => {
            Some(prismo_daw::script::Lit { from: beat, to: beat + length, place })
        }
        _ => None,
    });
    app.script_lights(lit.collect());
    (app.playing, app.playhead) = (true, 3.1);
    picture(&app, "wish-live");
    let _ = app.update(Message::Paper(true));
    picture(&app, "wish-live-paper");
    let _ = app.update(Message::Paper(false));
}

/// What a script's loops play is there in the arrangement, and then as clips.
#[test]
fn loops_in_the_arrangement() {
    let mut app = App::new(Set::default(), None, false);
    let song = include_str!("../../../wish/examples/night-drive.wish");
    let _ = app.update(Message::UseScript(song.into()));
    let _ = app.update(Message::ScriptRun);
    app.look_over_here(false);
    app.zoom = 18.0;
    shot(&app, "wish-loops");
    let id = |app: &App, name: &str| app.set.tracks.iter().find(|t| t.name == name).unwrap().id;
    // One's changed, so it's a clip; one has a clip of its own beside the loop's; and one's nothing to do with Wish.
    let _ = app.update(Message::OpenLoops(id(&app, "Keys")));
    shot(&app, "wish-loops-open");
    let _ = app.update(Message::SelectNotes(vec![0]));
    let _ = app.update(Message::Transpose(12));
    shot(&app, "wish-loops-yours");
    let _ = app.update(Message::CreateClip { track: id(&app, "Pad"), start: 20.0 });
    let _ = app.update(Message::AddTrack(Kind::Instrument, Instrument::prism(Some("Pluck"))));
    let mine = app.track.unwrap();
    let _ = app.update(Message::ReadyMade(mine));
    let _ = app.update(Message::CloseEditor);
    let _ = app.update(Message::SetTab(Tab::Script));
    for (track, name) in [(mine, "wish-tracks"), (id(&app, "Bass"), "wish-tracks-chosen")] {
        let _ = app.update(Message::SelectTrack(track));
        let _ = app.update(Message::SetTab(Tab::Script));
        shot(&app, name);
    }
    let _ = app.update(Message::Paper(true));
    shot(&app, "wish-tracks-paper");
    let _ = app.update(Message::Paper(false));
    let _ = app.update(Message::SetView(View::Mixer));
    shot(&app, "wish-tracks-mixer");
    // Or they're all made into clips at once.
    let _ = app.update(Message::SetView(View::Arrange));
    let _ = app.update(Message::ScriptBake);
    assert!(["Drums", "Bass", "Pad"].iter().all(|n| app.set.track(id(&app, n)).unwrap().by_hand));
    // And all else a script can do.
    let mut app = App::new(Set::default(), None, false);
    let all = "host.add(\"Room\", \"Return\"):device(\"reverb\")\nlocal p = host.add(\"Pad\", \"Pad · Warm pad\")\n\
        p:clip(0, 16, {{\"a2\", 0, 16}, {\"c3\", 4, 8}}, \"Chord\")\np:device(\"chorus\")\np:send(\"Room\", -9)\n\
        p:automate(\"f1_cutoff\", {{0, 300}, {16, 4000}})\np:automate(\"volume\", {{0, -12}, {16, -3}})\n\
        p:motion(\"lfo\", {beats = 8}):move(\"pan\", 0.3)\np.volume = -6\nhost.marker(\"Chorus\", 16)";
    let _ = app.update(Message::UseScript(all.into()));
    let _ = app.update(Message::ScriptRun);
    app.track = app.set.tracks.iter().find(|t| t.name == "Pad").map(|t| t.id);
    let _ = app.update(Message::SetTab(Tab::Devices));
    shot(&app, "wish-all");
    let _ = app.update(Message::SetView(View::Mixer));
    shot(&app, "wish-all-mixer");
}
