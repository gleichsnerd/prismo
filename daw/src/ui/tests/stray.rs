// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
use super::*;

/// A key pressed by mistake says what it did, whenever it's the song that it changed.
#[test]
fn keys_say_what_they_did() {
    let mut ks: Vec<String> = ('A'..='Z').flat_map(|c| [c.to_string(), format!("Shift+{c}")]).collect();
    ks.extend(["Delete", "Backspace", "Shift+Up", "Shift+Down", "Alt+Up", "Alt+Down"].map(String::from));
    for k in ks {
        for note in [false, true] {
            let mut app = App::new(Set::demo(), None, false);
            let (t, c) = (app.set.tracks[1].id, app.set.tracks[1].clips[0].id);
            let _ = app.update(Message::SelectTrack(t));
            let _ = app.update(Message::OpenClip(c));
            let _ = app.update(if note { Message::SelectNotes(vec![0]) } else { Message::SelectClip(Some(c)) });
            app.status.clear();
            let was = app.set.clone();
            let _ = app.update(Message::Key(k.clone()));
            let said = !app.status.is_empty() || app.hushed().is_some();
            // A note that's moved can be seen to have.
            let seen = note && (k.contains("Up") || k.contains("Down") || k == "Delete" || k == "Backspace");
            assert!(app.set == was || said || seen, "{k} says nothing (a note chosen: {note})");
        }
    }
}

#[test]
fn a_take_thats_too_quiet_or_too_loud_is_said_to_be() {
    let of = |v: f32| {
        let tone = (0..48000).flat_map(|i| [(i as f32 * 0.05).sin() * v; 2]).map(|x| x.clamp(-1.0, 1.0));
        loud_or_quiet(&Audio::new(tone.collect()))
    };
    assert!(of(0.01).unwrap().contains("quietly"));
    assert_eq!((of(0.1), of(0.9)), (None, None));
    assert!(of(1.6).unwrap().contains("too loud"));
    // One loud knock isn't a loud recording.
    let mut knock = vec![0.2f32; 48000];
    knock[4000] = 1.0;
    assert_eq!(loud_or_quiet(&Audio::new(knock)), None);
}

#[test]
fn silence_is_explained() {
    let mut app = App::new(Set::demo(), None, false);
    let ids: Vec<u64> = app.set.tracks.iter().map(|t| t.id).collect();
    assert_eq!(app.hushed(), None);
    let _ = app.update(Message::Mute(ids[2]));
    assert_eq!(app.hushed(), None, "one that's muted was meant to be");
    let _ = app.update(Message::Solo(ids[1]));
    assert_eq!(app.hushed().as_deref(), Some("Only Bass is heard"));
    let _ = app.update(Message::Solo(ids[0]));
    assert_eq!(app.hushed().as_deref(), Some("Only Pad and Bass are heard"));
    let _ = app.update(Message::HearAll);
    assert_eq!((app.hushed(), app.set.tracks[2].mute), (None, true));
    for i in [0, 1, 3] {
        let _ = app.update(Message::Mute(ids[i]));
    }
    assert_eq!(app.hushed().as_deref(), Some("Every track is muted"));
    let _ = app.update(Message::HearAll);
    assert!(app.hushed().is_none() && app.set.tracks.iter().all(|t| !t.mute));
    let _ = app.update(Message::Mute(crate::model::MASTER));
    assert_eq!(app.hushed().as_deref(), Some("Everything is muted"));
    let _ = app.update(Message::HearAll);
    assert_eq!(app.hushed(), None);
    // Turned down, too
    let _ = app.update(Message::Volume(crate::model::MASTER, -60.0));
    assert_eq!(app.hushed().as_deref(), Some("Master is turned all the way down"));
    let _ = app.update(Message::HearAll);
    assert_eq!((app.hushed(), app.set.master.volume), (None, 0.0));
    let _ = app.update(Message::Volume(ids[0], -60.0));
    assert_eq!(app.hushed(), None, "one that's down was meant to be");
    for i in [1, 2, 3] {
        let _ = app.update(Message::Volume(ids[i], -60.0));
    }
    assert_eq!(app.hushed().as_deref(), Some("Every track is turned all the way down"));
    let _ = app.update(Message::HearAll);
    assert!(app.hushed().is_none() && app.set.tracks.iter().all(|t| t.volume > -1.0));
}

/// Play says so when what it's about to play is empty, and says nothing when it isn't.
#[test]
fn a_silent_part_is_explained() {
    let mut app = App::new(Set::demo(), None, false);
    assert_eq!(app.nothing_here(), None);
    let end = app.set.length();
    (app.set.looping, app.set.loop_start, app.set.loop_end) = (true, end + 4.0, end + 8.0);
    app.playhead = end + 4.0;
    assert!(app.nothing_here().unwrap().contains("loop button"));
    app.playhead = 0.0;
    assert_eq!(app.nothing_here(), None, "there's the song before it");
    app.set.looping = false;
    app.set.tracks.iter_mut().flat_map(|t| &mut t.clips).for_each(|c| c.mute = true);
    assert!(app.nothing_here().unwrap().contains("Every clip is muted"));
    assert_eq!(App::new(Set::default(), None, false).nothing_here(), None, "that's said another way");
}
