// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
use super::*;
use crate::model::{AudioPart, Take};

fn starts(app: &App, track: usize) -> Vec<f64> {
    let mut v: Vec<f64> = app.set.tracks[track].clips.iter().map(|c| c.start).collect();
    v.sort_by(f64::total_cmp);
    v
}

#[test]
fn pasting_into_nothing() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SelectClip(Some(app.set.tracks[0].clips[0].id)));
    for m in [Message::Copy, Message::New, Message::Paste] {
        let _ = app.update(m);
    }
    assert!(app.status.contains("no tracks"), "{}", app.status);
}

/// Whoever asks for live coding is shown code, and it's running.
#[test]
fn live_coding_starts_with_code() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("live".into()));
    assert_eq!((app.tab, app.panel), (Tab::Script, true));
    assert!(!app.loops.is_empty() && !app.nothing_at_all(), "{:?}", app.script_log);
    assert!(app.status.starts_with("Press Play to hear this code"), "{}", app.status);
    assert!(!app.dirty, "nothing to save yet");
    // And an empty song is known for one (the band's has its click on). The demo's
    // a whole song, its parts named.
    let demo = template("demo");
    assert!(demo.seconds(demo.length()) > 110.0 && !demo.looping, "{}", demo.seconds(demo.length()));
    let parts: Vec<&str> = demo.markers.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(parts, ["Start", "Build", "Main", "Break", "Main again", "End"]);
    for (name, empty) in [("band", false), ("empty", true), ("beat", false), ("demo", false), ("first", true)] {
        let mut app = App::new(Set::default(), None, false);
        let _ = app.update(Message::Template(name.into()));
        assert_eq!(app.nothing_at_all(), empty, "{name}");
    }
}

/// A copy's in step with the song as what it's of was, wherever in a bar the playhead is.
#[test]
fn copies_are_in_step() {
    let paste = |start: f64, length: f64, at: f64| {
        let mut app = App::new(Set::demo(), None, false);
        let t = app.set.tracks[3].id;
        app.set.tracks[3].clips.truncate(1);
        let c = &mut app.set.tracks[3].clips[0];
        (c.start, c.length) = (start, length);
        let id = c.id;
        for m in
            [Message::SelectTrack(t), Message::SelectClip(Some(id)), Message::Copy, Message::Seek(at), Message::Paste]
        {
            let _ = app.update(m);
        }
        (app.set.tracks[3].clips[1].start, app.status)
    };
    let (at, said) = paste(8.0, 8.0, 22.25);
    assert!(at == 20.0 && said.contains("start of bar 6"), "{at} {said}");
    // On a bar already, there's nothing to say.
    let (at, said) = paste(8.0, 8.0, 20.0);
    assert!(at == 20.0 && !said.contains("in step"), "{said}");
    // Straight after another that ends in the middle of one, there; a little on from it, the next bar.
    assert_eq!(paste(8.0, 6.0, 14.0).0, 14.0);
    assert_eq!(paste(8.0, 6.0, 15.0).0, 16.0);
    // One that came in on a beat does so again; one between them's where it's put.
    assert_eq!(paste(9.0, 4.0, 22.25).0, 22.0);
    assert_eq!(paste(9.5, 4.0, 22.25).0, 22.25);
}

/// Copies go one after another, however often it's asked for, and never unsaid on top of each other.
#[test]
fn copies_make_a_row() {
    let mut app = App::new(Set::demo(), None, false);
    let clip = app.set.tracks[3].clips[0].id;
    let _ = app.update(Message::SelectTrack(app.set.tracks[3].id));
    let _ = app.update(Message::SelectClip(Some(clip)));
    for m in [Message::Copy, Message::Seek(16.0), Message::Paste, Message::Paste, Message::Paste] {
        let _ = app.update(m);
    }
    assert_eq!(starts(&app, 3), [8.0, 16.0, 24.0, 32.0]);
    // The last of them's in sight, start and end, and so are copies made after it.
    let wide = ((app.size.0 - arrange::HEADER) / app.zoom) as f64;
    let seen = |app: &App| {
        let (_, c) = app.set.clip(app.selected[0]).unwrap();
        app.scroll <= c.start && c.start + c.length < app.scroll + wide
    };
    assert!(seen(&app), "{}", app.scroll);
    let many = app.set.clone();
    for _ in 0..6 {
        let _ = app.update(Message::Duplicate);
        assert!(seen(&app), "{}", app.scroll);
    }
    app.set = many;
    // Into a row that's full, it goes to the end.
    let _ = app.update(Message::SelectClip(Some(clip)));
    let _ = app.update(Message::Duplicate);
    assert_eq!(starts(&app, 3), [8.0, 16.0, 24.0, 32.0, 40.0]);
    // On top of one, it's said.
    let _ = app.update(Message::Seek(8.0));
    let _ = app.update(Message::Paste);
    assert!(app.status.contains("on top of another"), "{}", app.status);
    // And where it can't go.
    let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
    let was = app.set.clone();
    let _ = app.update(Message::Paste);
    assert!(app.set == was && app.status.contains("notes go on a synth"), "{}", app.status);
}

/// A recording that's copied is the same recording in another song, whatever has its number there.
#[test]
fn a_recording_goes_to_another_song() {
    let dir = std::env::temp_dir().join(format!("prismo-between-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("Recordings")).unwrap();
    let song = |name: &str| {
        let wav = dir.join(format!("Recordings/{name}.wav"));
        pool::write_wav(&wav, &vec![0.2f32; 9600], 48000).unwrap();
        let mut s = Set::default();
        let t = s.add_track_of("Voice", Kind::Audio, Instrument::kit());
        let sound = s.new_id();
        s.sounds.push(Sound { id: sound, name: name.into(), path: format!("Recordings/{name}.wav") });
        let c = s.add_clip(t, 0.0, 2.0).unwrap();
        s.clip_mut(c).unwrap().audio = Some(AudioPart { sound, ..Default::default() });
        // A take of it, too, is of the same file.
        let take = Take { name: "Take 1".into(), notes: vec![], audio: s.clip(c).unwrap().1.audio.clone() };
        s.clip_mut(c).unwrap().takes.push(take);
        let p = dir.join(format!("{name}.prismo"));
        std::fs::write(&p, s.to_json()).unwrap();
        (s, p)
    };
    let ((mine, at), (_, other)) = (song("mine"), song("other"));
    for grid in [false, true] {
        let mut app = App::new(mine.clone(), Some(at.clone()), false);
        let _ = app.update(Message::SelectClip(Some(mine.tracks[0].clips[0].id)));
        let _ = app.update(Message::Copy);
        // Here, it's the sound it was.
        let _ = app.update(Message::Paste);
        assert_eq!((app.set.sounds.len(), app.set.tracks[0].clips.len()), (1, 2));
        app.dirty = false;
        let _ = app.update(Message::OpenPath(other.clone()));
        let was = app.set.clone();
        app.track = Some(app.set.tracks[0].id);
        if grid {
            let _ = app.update(Message::SetView(View::Clips));
            app.launcher.at = Some((app.set.tracks[0].id, 0));
        }
        let _ = app.update(Message::Paste);
        let t = &app.set.tracks[0];
        let new = if grid { &t.slots[0].clip } else { t.clips.last().unwrap() };
        for a in [new.audio.as_ref(), new.takes[0].audio.as_ref()] {
            let sound = app.set.sound(a.unwrap().sound).expect("it's in the song");
            assert_eq!(resolve(&dir, &sound.path), dir.join("Recordings/mine.wav"), "grid: {grid}");
        }
        assert_eq!(app.set.sounds.len(), 2);
        // Once is enough for the file, and it's all one step.
        let _ = app.update(Message::Undo);
        assert_eq!(app.set, was);
        let _ = app.update(Message::Paste);
        let _ = app.update(Message::Paste);
        assert_eq!(app.set.sounds.len(), 2);
    }
    let _ = std::fs::remove_dir_all(&dir);
}
