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

/// A square that goes with its row isn't still open below.
#[test]
fn a_row_goes_with_whats_open_in_it() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::GridFromSong);
    let row = app.set.tracks.iter().flat_map(|t| &t.slots).next().map(|s| (s.scene, s.clip.id)).unwrap();
    let _ = app.update(Message::OpenClip(row.1));
    let at = app.set.scenes.iter().position(|s| s.id == row.0).unwrap();
    let _ = app.update(Message::SceneDelete(at));
    assert!(app.set.clip(row.1).is_none());
    assert_eq!((app.open, app.selected.contains(&row.1)), (None, false));
}

/// A cut clip that goes round starts inside what's left when that's made shorter.
#[test]
fn a_cut_loop_made_shorter_still_goes_round() {
    let mut app = App::new(Set::demo(), None, false);
    let t = app.set.tracks[0].id;
    let c = app.set.add_clip(t, 400.0, 8.0).unwrap();
    crate::edit::set_looping(&mut app.set, c, true);
    app.set.clip_mut(c).unwrap().length = 16.0;
    let right = crate::edit::split(&mut app.set, c, 406.0).unwrap();
    let _ = app.update(Message::OpenClip(right));
    let _ = app.update(Message::ClipBars(-1));
    let l = app.set.clip(right).unwrap().1.looped.unwrap();
    assert_eq!((l.from, l.end), (2.0, 4.0));
}

/// The one that moves a control by itself is there to be heard, or it's said that it can't be.
#[test]
fn motion_past_what_a_track_can_have() {
    let mut app = App::new(Set::demo(), None, false);
    let t = app.set.tracks[0].id;
    for _ in 0..crate::audio::MAX_MODS {
        let _ = app.update(Message::AddModOf(t, "Knob".into()));
    }
    let _ = app.update(Message::ModRoute(t, Target::Volume));
    assert_eq!(app.set.track(t).unwrap().mods.len(), crate::audio::MAX_MODS);
    assert!(app.status.contains("all the moving parts"), "{}", app.status);
}
