// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
use super::*;

/// Plugins found go on the chosen track, by a button or dragged: an instrument is what it plays,
/// an effect is added to it.
#[cfg(not(target_os = "macos"))]
#[test]
fn plugins_go_on_a_track() {
    crate::au_host::sys::install();
    let info = |id: &str, name: &str, instrument| crate::clap_host::Info {
        path: crate::au_host::PATH.into(),
        id: id.into(),
        name: name.into(),
        vendor: "Prsm".into(),
        instrument,
    };
    let mut app = App::new(Set::demo(), None, false);
    app.found = vec![info("aumu:Psin:Prsm", "Test sine", true), info("aufx:Gain:Prsm", "Test gain", false)];
    let (t, n) = (app.set.tracks[0].id, app.set.tracks.len());
    app.track = Some(t);
    let _ = app.update(Message::AddPlugin(1, false));
    assert_eq!(app.set.tracks[0].devices.len(), 1, "the effect's there");
    let _ = app.update(Message::AddPlugin(0, false));
    assert!(matches!(app.set.tracks[0].instrument, Instrument::Plugin { .. }));
    assert_eq!((app.set.tracks[0].devices.len(), app.set.tracks.len()), (1, n), "as its sound, not an effect");
    let _ = app.update(Message::Undo);
    assert!(!matches!(app.set.tracks[0].instrument, Instrument::Plugin { .. }));
    let _ = app.update(Message::AddPlugin(0, true));
    assert_eq!(app.set.tracks.len(), n + 1);
    // Dragged
    let sine = Hear::Plugin { at: 0, name: "Test sine".into(), plays: true };
    let gain = Hear::Plugin { at: 1, name: "Test gain".into(), plays: false };
    let _ = app.update(Message::PickUp(gain.clone()));
    let _ = app.update(Message::DropOn(Some(app.set.tracks[1].id), 3.0));
    assert_eq!(app.set.tracks[1].devices.len(), 1);
    let _ = app.update(Message::PickUp(sine.clone()));
    let _ = app.update(Message::DropOn(Some(app.set.tracks[1].id), 3.0));
    assert!(matches!(app.set.tracks[1].instrument, Instrument::Plugin { .. }));
    let _ = app.update(Message::PickUp(sine));
    let _ = app.update(Message::DropOn(None, 3.0));
    assert_eq!(app.set.tracks.len(), n + 2);
    // An effect on nothing has nothing to change.
    let was = app.set.clone();
    let _ = app.update(Message::PickUp(gain));
    let _ = app.update(Message::DropOn(None, 3.0));
    assert!(app.set == was && app.status.contains("over a track"), "{}", app.status);
}

/// A plugin's two settings are its own, whatever it keeps to itself, and Undo gives it back the right ones.
#[cfg(not(target_os = "macos"))]
#[test]
fn a_plugin_has_two_settings() {
    crate::au_host::sys::install();
    let mut app = App::new(Set::demo(), None, false);
    app.found = vec![crate::clap_host::Info {
        path: crate::au_host::PATH.into(),
        id: "aufx:Gain:Prsm".into(),
        name: "Test gain".into(),
        vendor: "Prsm".into(),
        instrument: false,
    }];
    app.track = Some(app.set.tracks[0].id);
    let _ = app.update(Message::AddPlugin(0, false));
    let d = app.set.tracks[0].devices[0].id;
    let is = |app: &App| app.plugins[&d].save().unwrap();
    let a = is(&app);
    let _ = app.update(Message::Compare(d));
    // Changed in its own window, where Prismo isn't told.
    let mut b = a.clone();
    b[..4].copy_from_slice(&0.25f32.to_ne_bytes());
    assert!(b != a && app.plugins[&d].load_state(&b));
    assert_eq!(is(&app), b);
    for want in [&a, &b, &a] {
        let _ = app.update(Message::Compare(d));
        assert_eq!(is(&app), *want);
    }
    let _ = app.update(Message::Undo);
    assert_eq!(is(&app), b, "back to B");
    let _ = app.update(Message::Redo);
    assert_eq!(is(&app), a);
    let _ = app.update(Message::Compare(d));
    let _ = app.update(Message::CompareKeep(d));
    assert_eq!(is(&app), b);
    assert!(app.set.device(d).unwrap().1.other.is_none());
}

/// Going back and forth between two settings, and what Undo makes of it.
#[test]
fn an_effect_has_two_settings() {
    let mut app = App::new(Set::demo(), None, false);
    let t = app.set.tracks[0].id;
    let _ = app.update(Message::AddDevice(t, "delay".into()));
    let d = app.set.tracks[0].devices[0].id;
    let mix = |app: &App| app.set.device(d).unwrap().1.params[0];
    let turn = |app: &mut App, v| {
        let _ = app.update(Message::DeviceParam(d, 0, v));
        let _ = app.update(Message::Released);
    };
    turn(&mut app, 0.2);
    let before = app.set.clone();
    let _ = app.update(Message::Compare(d));
    assert_eq!((mix(&app), app.set.device(d).unwrap().1.is_b()), (0.2, true));
    turn(&mut app, 0.8);
    let n = app.history_names().len();
    for (v, steps) in [(0.2, 1), (0.8, 0), (0.2, 1), (0.8, 0), (0.2, 1)] {
        let _ = app.update(Message::Compare(d));
        assert_eq!((mix(&app), app.history_names().len()), (v, n + steps));
    }
    // One turned between is a step of its own, and stays one.
    turn(&mut app, 0.3);
    let _ = app.update(Message::Compare(d));
    assert_eq!((mix(&app), app.history_names().len()), (0.8, n + 3));
    // It's all saved with the song, and doesn't go along with a preset.
    assert_eq!(Set::from_json(&app.set.to_json()).unwrap(), app.set);
    for v in [0.3, 0.2, 0.8, 0.2] {
        let _ = app.update(Message::Undo);
        assert_eq!(mix(&app), v);
    }
    let _ = app.update(Message::Undo);
    assert!(app.set == before);
    for _ in 0..5 {
        let _ = app.update(Message::Redo);
    }
    assert_eq!(mix(&app), 0.8);
    let _ = app.update(Message::CompareCopy(d));
    let _ = app.update(Message::Compare(d));
    assert_eq!(mix(&app), 0.8);
    assert!(app.status.contains("same"), "{}", app.status);
    let _ = app.update(Message::CompareKeep(d));
    assert!(app.set.device(d).unwrap().1.other.is_none());
}

/// What's changed by a switch, a menu or half a name is a step like any other, in its place.
#[test]
fn undo_goes_back_in_order() {
    let mut app = App::new(Set::demo(), None, false);
    let t = app.set.tracks[0].id;
    let _ = app.update(Message::AddDevice(t, "delay".into()));
    let d = app.set.tracks[0].devices[0].id;
    let mut was = vec![app.set.clone()];
    // As a switch does it: nothing's let go of after.
    for m in [
        Message::DeviceParam(d, 0, 0.9),
        Message::Nudge(1.0),
        Message::Volume(t, -20.0),
        Message::DeviceParam(d, 0, 0.1),
        Message::Mute(t),
    ] {
        let _ = app.update(m);
        was.push(app.set.clone());
    }
    let last = was.pop().unwrap();
    for (i, w) in was.iter().enumerate().rev() {
        let _ = app.update(Message::Undo);
        assert!(app.set == *w, "back to {i}: {}", app.status);
    }
    for _ in 0..was.len() {
        let _ = app.update(Message::Redo);
    }
    assert!(app.set == last, "and on again");
}

/// Two switches are two steps, and a knob that's turned is one however far it goes.
#[test]
fn a_switch_is_a_step() {
    let mut app = App::new(Set::demo(), None, false);
    let t = app.set.tracks[0].id;
    let _ = app.update(Message::AddDevice(t, "delay".into()));
    let d = app.set.tracks[0].devices[0].id;
    let n = app.history_names().len();
    for v in [0.2, 0.9] {
        let _ = app.update(Message::Once(Box::new(Message::DeviceParam(d, 0, v))));
    }
    assert_eq!(app.history_names().len(), n + 2);
    for v in [0.3, 0.4, 0.5] {
        let _ = app.update(Message::DeviceParam(d, 0, v));
    }
    let _ = app.update(Message::Released);
    assert_eq!(app.history_names().len(), n + 3);
    assert_eq!(app.history_names()[0], "Turn a knob");
}
