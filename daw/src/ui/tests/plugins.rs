// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Plugins on tracks: what's turned in their own windows.

use super::*;

/// What's turned in a plugin's own window is in the song, as one step, for an instrument and an effect.
#[test]
fn turned_in_its_own_window() {
    let Some(path) = crate::test_plugins::parts() else { return };
    let path = path.to_string_lossy().into_owned();
    let mut app = App::new(Set::demo(), None, false);
    let kind = crate::devices::plugin_kind_of(&path, "test.parts");
    let inst = Instrument::Plugin { path, id: "test.parts".into(), name: "Parts".into(), state: None, values: vec![] };
    let _ = app.update(Message::AddTrack(Kind::Instrument, inst));
    let t = app.track.unwrap();
    let _ = app.update(Message::AddDevice(t, kind));
    let d = app.set.track(t).unwrap().devices[0].id;
    let now = |a: &App| (a.set.track(t).unwrap().instrument.at("7", 0.5), a.set.device(d).unwrap().1.params[0]);
    assert_eq!(now(&app), (0.5, 0.5));
    let n = app.history_names().len();
    app.moved_in_window(t, &[(7, 0.75), (99, 1.0)]);
    app.moved_in_window(d, &[(7, 0.25)]);
    assert_eq!((now(&app), app.history_names().len()), ((0.75, 0.25), n + 2));
    // Told again what it knows, there's nothing to undo.
    app.moved_in_window(d, &[(7, 0.25)]);
    assert_eq!(app.history_names().len(), n + 2);
    let _ = app.update(Message::Undo);
    assert_eq!(now(&app), (0.75, 0.5));
    // Its window goes when it does.
    let w = iced::window::Id::unique();
    app.windows.insert(w, d);
    app.plugin_gone(d);
    assert!(app.windows.is_empty() && app.left_open == [w]);
}
