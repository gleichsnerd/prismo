// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! What's suggested as code's written: from this song, heard, and written in its place.

use super::marks::Code;
use super::writing::Pick;
use super::*;
use iced::widget::text_editor::{Action, Edit, Motion};

fn with(src: &str) -> App {
    let mut app = App::new(Set::demo(), None, false);
    app.editor = Code::with_text(src);
    app.editor.perform(Action::Move(Motion::DocumentEnd));
    app
}

fn write(app: &mut App, words: &str) {
    for c in words.chars() {
        let _ = app.update(Message::ScriptEdit(Action::Edit(Edit::Insert(c))));
    }
}

fn names(app: &App) -> Vec<&str> {
    app.suggest.iter().flat_map(|s| s.found.all.iter().map(|s| s.name.as_str())).collect()
}

fn take(app: &mut App, name: &str) {
    let i = names(app).iter().position(|n| *n == name).unwrap_or_else(|| panic!("{name}: {:?}", names(app)));
    let _ = app.update(Message::Suggest(Pick::Take(i)));
}

/// A whole loop, by its first letters and what's suggested after them.
#[test]
fn a_loop_from_suggestions() {
    let mut app = with("");
    write(&mut app, "  loo");
    take(&mut app, "seq.loop");
    // Its name's its writer's.
    assert!(app.suggest.is_none());
    write(&mut app, "kick");
    assert_eq!(app.editor.text(), "  seq.loop(\"kick\", {every = 4}, function(t)\n    \n  end)");
    app.editor.perform(Action::Move(Motion::Down));
    app.editor.perform(Action::Move(Motion::End));
    write(&mut app, "pla");
    take(&mut app, "t:play");
    let track = app.set.tracks.iter().find(|t| matches!(t.instrument, Instrument::Kit { .. })).unwrap().name.clone();
    take(&mut app, &track);
    // A kit's notes are its drums.
    let kick = &app.suggest.as_ref().unwrap().found.all[0];
    assert!(kick.name == "c1" && kick.what.contains("Kick"), "{kick:?}");
    take(&mut app, "c1");
    let line = app.editor.line(1).unwrap().text.into_owned();
    assert_eq!(line, format!("    t:play(\"{track}\", \"c1\")"));
    // It's the song's script, and it runs.
    assert_eq!(app.set.script, app.editor.text());
    let _ = app.update(Message::ScriptRun);
    assert!(app.script_trouble.is_none() && app.suggest.is_none(), "{:?}", app.script_trouble);
}

#[test]
fn going_down_the_list() {
    let mut app = with("");
    write(&mut app, "host.add(\"New\", \"bass");
    let first = names(&app)[0].to_string();
    let second = names(&app)[1].to_string();
    // Nothing's heard till it's moved in.
    assert!(app.heard.is_none());
    let _ = app.update(Message::Suggest(Pick::Step(1)));
    assert_eq!(app.heard.as_ref().map(|h| h.what.clone()), Some(Hear::Sound(second)));
    let _ = app.update(Message::Suggest(Pick::Step(-1)));
    assert_eq!(app.heard.as_ref().map(|h| h.what.clone()), Some(Hear::Sound(first.clone())));
    // Up from the top is the bottom, and that's in sight.
    let _ = app.update(Message::Suggest(Pick::Step(-1)));
    let s = app.suggest.as_ref().unwrap();
    assert!(s.at == s.found.all.len() - 1 && s.at < s.top + writing::ROWS && s.top > 0);
    let _ = app.update(Message::Suggest(Pick::Scroll(-500)));
    let s = app.suggest.as_ref().unwrap();
    assert!(s.top == 0 && s.at < writing::ROWS);
    let _ = app.update(Message::Suggest(Pick::Close));
    assert!(app.suggest.is_none() && app.heard.is_none());
    // One fewer letter doesn't bring it back, and one more does.
    let _ = app.update(Message::ScriptEdit(Action::Edit(Edit::Backspace)));
    assert!(app.suggest.is_none());
    write(&mut app, "s");
    assert!(app.suggest.is_some());
    // Other code brought in, what's in the list isn't about it.
    app.editor = Code::with_text("x");
    let _ = app.update(Message::Suggest(Pick::Take(0)));
    assert_eq!(app.editor.text(), "x");
}

#[test]
fn a_clips_code_has_its_track() {
    let mut app = with("");
    let kit = app.set.tracks.iter().find(|t| matches!(t.instrument, Instrument::Kit { .. })).unwrap();
    let clip = kit.clips[0].id;
    let _ = app.update(Message::OpenClip(clip));
    let _ = app.update(Message::ClipWish);
    app.clip_code = Code::with_text("");
    for c in "t:play(here, ".chars() {
        let _ = app.update(Message::ClipCode(Action::Edit(Edit::Insert(c))));
    }
    let s = app.suggest.as_ref().unwrap();
    assert!(s.clip && s.found.all[0].what.contains("Kick"), "{s:?}");
    let _ = app.update(Message::Suggest(Pick::Take(0)));
    assert_eq!(app.clip_code.text(), "t:play(here, \"c1\"");
    let _ = app.update(Message::Suggest(Pick::Open(true)));
}

/// Everything there is to choose is something Wish takes, by the name it's given here.
#[test]
fn what_theres_to_choose_from_works() {
    use wish::suggest::Known;
    let app = with("");
    let song = writing::Song { app: &app, clip: false };
    let mut w = crate::script::runtime();
    w.set_tracks(crate::script::tracks(&app.set));
    for e in song.effects() {
        w.run(&format!("host.track(\"Master\"):device({:?})", e.name), "script").unwrap();
    }
    for p in song.patches() {
        w.run(&format!("patch.load({:?})", p.name), "script").unwrap();
    }
    for c in song.controls(None) {
        let choices = song.choices(&c.name);
        let to = choices.first().map_or("1".into(), |c| format!("{c:?}"));
        w.run(&format!("patch.new().{} = {to}", c.name), "script").unwrap();
    }
    for t in song.tracks() {
        for c in song.controls(Some(&t.name)) {
            w.run(&format!("host.track({:?}):set({:?}, 1)", t.name, c.name), "script").unwrap();
        }
    }
    assert_eq!(w.take_log(), []);
    let known = palette::names(&app);
    assert!(song.commands().iter().all(|c| known.contains(&c.name)) && known.contains(&"Undo".to_string()));
}
