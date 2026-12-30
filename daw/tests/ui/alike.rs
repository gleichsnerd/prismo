// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Finding sounds like one, and putting one of them in its place.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use iced_test::futures::futures::StreamExt;
use prismo_daw::preview::Hear;
use prismo_daw::ui::alike::{AlikeDo, Of};
use prismo_daw::{alike::Ears, library::Going, pool, shelf};

use super::*;

/// Do something, and all that comes of it, as the window would.
fn all_of(app: &mut App, m: Message) {
    let rt = tokio::runtime::Builder::new_multi_thread().enable_time().build().unwrap();
    let mut next = vec![m];
    while !next.is_empty() {
        let tasks: Vec<_> = next.drain(..).map(|m| app.update(m)).collect();
        for s in tasks.into_iter().filter_map(iced_test::runtime::task::into_stream) {
            for a in rt.block_on(s.collect::<Vec<_>>()) {
                if let iced_test::runtime::Action::Output(m) = a {
                    next.push(m);
                }
            }
        }
    }
}

/// A drum that falls to a pitch, for so long, this loud.
fn drum(pitch: f32, secs: f32, hiss: f32, level: f32) -> Vec<f32> {
    let (mut turn, mut seed) = (0f32, 1u32);
    (0..(secs * 48000.0) as usize)
        .flat_map(|i| {
            let t = i as f32 / 48000.0;
            turn += pitch * (1.0 + 2.0 * (-t * 30.0).exp()) / 48000.0;
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let noise = (seed >> 16) as f32 / 32768.0 - 1.0;
            let tone = (turn * std::f32::consts::TAU).sin();
            let v = (tone * (1.0 - hiss) + noise * hiss) * (-t * 5.0 / secs).exp() * level;
            [v, v]
        })
        .collect()
}

/// A folder of sounds whose names say nothing true, and a window that knows of them.
fn with_sounds(name: &str) -> (PathBuf, App) {
    let dir = std::env::temp_dir().join(format!("prismo-alike-ui-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (name, x) in [
        ("Thud", drum(50.0, 0.4, 0.02, 0.8)),
        ("Boof", drum(54.0, 0.6, 0.03, 0.3)),
        ("Tonk", drum(170.0, 0.4, 0.02, 0.8)),
        ("Crack", drum(200.0, 0.25, 0.6, 0.8)),
        ("Kick, it says", drum(9000.0, 0.06, 0.95, 0.8)),
    ] {
        pool::write_wav(&dir.join(format!("{name}.wav")), &x, 48000).unwrap();
    }
    let mut app = App::new(Set::demo(), None, false);
    app.shelf = Default::default();
    app.ears = Arc::new(Ears::new(dir.join("prints")));
    let _ = app.update(Message::SetTab(Tab::Browse));
    // (As if they'd been looked for: what else is on this computer isn't to do with it.)
    let _ = app.update(Message::BrowseShelf("Samples".into()));
    let _ = app.update(Message::BrowseFound(shelf::find(&[(dir.clone(), 1)])));
    (dir, app)
}

fn listed(app: &App) -> Vec<String> {
    app.can_hear().iter().map(Hear::name).collect()
}

fn to(of: Of) -> Message {
    Message::Alike(AlikeDo::To(of))
}

fn sound_of(app: &App, clip: u64) -> String {
    let part = app.set.clip(clip).unwrap().1.audio.clone().unwrap();
    app.set.sound(part.sound).unwrap().name.clone()
}

/// By what they sound like, not what they're called; narrowed down by a search; and back.
#[test]
fn a_file_and_those_like_it() {
    let (dir, mut app) = with_sounds("file");
    assert_eq!(listed(&app).len(), 5);
    all_of(&mut app, to(Of::File(dir.join("Thud.wav"))));
    assert_eq!(
        (listed(&app).len(), &listed(&app)[..2]),
        (4, &["Boof".to_string(), "Tonk".into()][..]),
        "{}",
        app.status
    );
    assert!(app.listening.is_none());
    shot(&app, "alike-file");
    drive(&mut app, |ui| {
        assert!(ui.find("Sounds like Thud").is_ok() && ui.find("Use instead").is_err());
        ui.click("Hear it").unwrap();
    });
    // The arrows go down it, from the nearest.
    let _ = app.update(Message::Hear(Some(Hear::File(dir.join("Boof.wav")))));
    key(&mut app, "Down");
    assert!(app.hearing(&Hear::File(dir.join("Tonk.wav"))));
    let _ = app.update(Message::BrowseQuery("crack".into()));
    assert_eq!(listed(&app), ["Crack"]);
    let _ = app.update(Message::BrowseQuery(String::new()));
    // Those like one of them.
    all_of(&mut app, to(Of::File(dir.join("Kick, it says.wav"))));
    assert_eq!((listed(&app).len(), listed(&app)[0].as_str()), (4, "Crack"));
    drive(&mut app, |ui| {
        ui.click("Back to every sound").unwrap();
    });
    assert_eq!(listed(&app).len(), 5);
    // One that can't be heard says so, and leaves the list as it was.
    std::fs::write(dir.join("Broken.wav"), "no").unwrap();
    all_of(&mut app, to(Of::File(dir.join("Broken.wav"))));
    assert!(app.status.contains("Couldn't listen to Broken"), "{}", app.status);
    assert_eq!(listed(&app).len(), 5);
    #[cfg(debug_assertions)]
    assert!(prismo_daw::ui::tips::missing().is_empty(), "{:?}", prismo_daw::ui::tips::missing());
    let _ = std::fs::remove_dir_all(dir);
}

/// While they're listened to it says how far it's got, and can be stopped.
#[test]
fn listening_can_be_stopped() {
    let (dir, mut app) = with_sounds("stop");
    all_of(&mut app, to(Of::File(dir.join("Thud.wav"))));
    let going = Arc::new(Going::default());
    going.of.store(9000, std::sync::atomic::Ordering::Relaxed);
    going.done.store(1200, std::sync::atomic::Ordering::Relaxed);
    app.listening = Some(going.clone());
    shot(&app, "alike-listening");
    drive(&mut app, |ui| {
        assert!(ui.find("Listening: 1200 of 9000").is_ok());
        ui.click("Stop").unwrap();
    });
    assert!(going.stop.load(std::sync::atomic::Ordering::Relaxed));
    let _ = app.update(Message::Alike(AlikeDo::Listened));
    assert!(app.listening.is_none() && listed(&app).len() == 4);
    let _ = std::fs::remove_dir_all(dir);
}

/// A recording in the song: here, or everywhere it plays; as loud as it was; and one step to undo.
#[test]
fn a_recording_is_swapped() {
    let (dir, mut app) = with_sounds("clip");
    let thud = dir.join("Thud.wav");
    let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
    let t = app.track.unwrap();
    for at in [0.0, 4.0, 4.5] {
        app.playhead = at;
        app.track = Some(t);
        all_of(&mut app, Message::AddSample(thud.clone()));
    }
    // (Too close to the last for there to be room for it: put on the same track by hand.)
    let clips: Vec<u64> =
        app.set.tracks.iter().flat_map(|t| &t.clips).filter(|c| c.name == "Thud").map(|c| c.id).collect();
    assert_eq!(clips.len(), 3);
    let secs = |app: &App, id: u64| {
        let c = app.set.clip(id).unwrap().1;
        app.set.seconds(c.start + c.length) - app.set.seconds(c.start)
    };
    assert!((secs(&app, clips[0]) - 0.4).abs() < 0.01);
    let _ = app.update(Message::OpenMenu(prismo_daw::ui::menus::Menu {
        at: Point::new(400.0, 200.0),
        of: prismo_daw::ui::menus::MenuOf::Clip(clips[0], None),
    }));
    let asked = drive(&mut app, |ui| {
        ui.click("Find sounds like it").unwrap();
    });
    assert!(matches!(asked[..], [Message::MenuDo(_)]), "{asked:?}");
    all_of(&mut app, to(Of::Clip(clips[0])));
    assert_eq!(listed(&app)[0], "Boof", "{}", app.status);
    shot(&app, "alike-clip");
    let was = app.set.clone();
    let boof = dir.join("Boof.wav");
    all_of(&mut app, Message::Alike(AlikeDo::Use(boof.clone(), false)));
    assert_eq!((sound_of(&app, clips[0]), sound_of(&app, clips[1])), ("Boof".into(), "Thud".into()), "{}", app.status);
    let c = app.set.clip(clips[0]).unwrap().1.clone();
    assert_eq!(c.name, "Boof");
    assert!((secs(&app, clips[0]) - 0.6).abs() < 0.01, "it rings to its end too: {}", secs(&app, clips[0]));
    let louder = c.audio.unwrap().gain;
    assert!((6.0..=11.0).contains(&louder), "it's under half as loud as a file: {louder}");
    let sound = app.set.clip(clips[0]).unwrap().1.audio.as_ref().unwrap().sound;
    assert!(app.pool.sounds.contains_key(&sound), "it's there to be played: {sound} {:?}", app.pool.sounds.keys());
    let _ = app.update(Message::Undo);
    assert_eq!(app.set, was, "one step");
    // Another after that is that one, though it has the number the first had.
    all_of(&mut app, Message::Alike(AlikeDo::Use(dir.join("Crack.wav"), false)));
    let sound = app.set.clip(clips[0]).unwrap().1.audio.as_ref().unwrap().sound;
    assert_eq!(app.pool.sounds[&sound].frames, 12000, "Crack's, and not Boof's");
    let _ = app.update(Message::Undo);
    // Everywhere, and then another, with the list still there.
    all_of(&mut app, Message::Alike(AlikeDo::Use(boof, true)));
    assert!(clips.iter().all(|c| sound_of(&app, *c) == "Boof"), "{}", app.status);
    assert_eq!(app.set.sounds.iter().filter(|s| s.name == "Boof").count(), 1);
    all_of(&mut app, Message::Alike(AlikeDo::Use(dir.join("Tonk.wav"), true)));
    assert!(clips.iter().all(|c| sound_of(&app, *c) == "Tonk"));
    assert!((secs(&app, clips[0]) - 0.4).abs() < 0.01);
    // The clip's gone: so are the buttons.
    let _ = app.update(Message::RemoveTrack(app.set.clip(clips[0]).unwrap().0.id));
    drive(&mut app, |ui| assert!(ui.find("Use instead").is_err()));
    let _ = std::fs::remove_dir_all(dir);
}

/// What a track plays for a key, as the song would.
fn hit(app: &App, key: u8) -> Vec<f32> {
    let mut s = app.set.clone();
    for t in &mut s.tracks {
        t.clips.clear();
    }
    let drums = s.tracks[2].id;
    let c = s.add_clip(drums, 0.0, 2.0).unwrap();
    s.clip_mut(c).unwrap().notes =
        vec![prismo_daw::model::Note { key, start: 1.0, length: 0.1, velocity: 0.8, ..Default::default() }];
    prismo_daw::audio::bounce(&s, &Default::default(), 48000.0, 1.0)
}

/// A drum of a kit: another's played instead, as it is and as loud, and the rest of the kit's left alone.
#[test]
fn a_drum_is_swapped() {
    let (dir, mut app) = with_sounds("drum");
    let track = app.set.tracks[2].id;
    let (kick, snare) = (hit(&app, 36), hit(&app, 38));
    all_of(&mut app, to(Of::Drum(track, 36)));
    let first = listed(&app)[0].clone();
    assert!(["Thud", "Boof"].contains(&first.as_str()), "{first}");
    shot(&app, "alike-drum");
    drive(&mut app, |ui| assert!(ui.find("Use as the kick").is_ok()));
    let was = app.set.clone();
    let use_it = |app: &mut App, name: &str| {
        all_of(app, Message::Alike(AlikeDo::Use(dir.join(format!("{name}.wav")), false)));
    };
    use_it(&mut app, "Boof");
    assert_eq!(app.set.tracks.len(), was.tracks.len() + 1, "{}", app.status);
    let loud = |x: &[f32]| prismo_daw::alike::loud(x, 2, 48000.0);
    let new = hit(&app, 36);
    assert!((loud(&new) - loud(&kick)).abs() < 1.5, "{} {}", loud(&new), loud(&kick));
    // It's what's in the file, at its own pitch, and rings past the end of a short note.
    let print = |x: &[f32]| prismo_daw::alike::Print::of(x, 2, 48000.0).unwrap();
    let file = pool::load(&dir.join("Boof.wav"), 48000.0).unwrap();
    assert!(print(&new).from(&print(&file.data)) < 0.12, "{}", print(&new).from(&print(&file.data)));
    let apart = hit(&app, 38).iter().zip(&snare).map(|(a, b)| (a - b).abs()).fold(0f32, f32::max);
    assert!(apart < 1e-3, "the snare's as it was: {apart}");
    // Another in its place takes the last one's, and it's found from what's there now.
    use_it(&mut app, "Thud");
    assert_eq!(app.set.tracks.len(), was.tracks.len() + 1);
    all_of(&mut app, to(Of::Drum(track, 36)));
    assert_eq!(listed(&app)[0], "Boof", "Thud's what it is now: {:?}", listed(&app));
    let _ = app.update(Message::Undo);
    let _ = app.update(Message::Undo);
    assert_eq!(app.set, was);
    let _ = std::fs::remove_dir_all(dir);
}

/// Going to another shelf is the end of it.
#[test]
fn another_shelf_ends_it() {
    let (dir, mut app) = with_sounds("shelf");
    all_of(&mut app, to(Of::File(dir.join("Thud.wav"))));
    let _ = app.update(Message::BrowseShelf("All".into()));
    let _ = app.update(Message::BrowseShelf("Samples".into()));
    assert_eq!(listed(&app).len(), 5);
    assert!(Path::new(&dir).is_dir());
    let _ = std::fs::remove_dir_all(dir);
}
