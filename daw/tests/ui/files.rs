// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Files: saving, opening, exporting, and what comes from elsewhere.

use super::*;

#[test]
fn a_set_saves_and_opens() {
    let mut app = App::new(Set::demo(), None, false);
    let path = std::env::temp_dir().join("prismo-ui-test.json");
    let _ = app.update(Message::Saved(Some(path.clone())));
    let text = std::fs::read_to_string(&path).unwrap();
    let mut other = App::new(Set::default(), None, false);
    let _ = other.update(Message::Opened(Some((path.clone(), text))));
    assert_eq!(other.set, app.set);
    assert!(other.title().contains("prismo-ui-test"));
    let _ = std::fs::remove_file(path);
}

#[test]
fn exporting_by_purpose() {
    use prismo_daw::export::{FOR, Format};
    let mut app = App::new(Set::demo(), None, false);
    drive(&mut app, |ui| {
        ui.click("Export").unwrap();
    });
    assert!(FOR[0].is(&app.export.unwrap()));
    shot(&app, "export-purpose");
    drive(&mut app, |ui| {
        ui.click("Keep working on it").unwrap();
    });
    let o = app.export.unwrap();
    assert!(FOR[2].is(&o) && o.format == Format::Wav24 && o.lufs.is_none());
    drive(&mut app, |ui| {
        ui.click("More choices").unwrap();
    });
    shot(&app, "export-more");
    // A press beside the card closes it.
    drive(&mut app, |ui| click(ui, Point::new(60.0, 800.0)));
    assert!(app.export.is_none());
}

#[test]
fn a_live_set_says_what_it_left_behind() {
    // ALS=a real one, to see how it looks.
    let real = std::env::var_os("ALS").map(std::path::PathBuf::from);
    let made = std::env::temp_dir().join(format!("prismo-ui-{}.als", std::process::id()));
    std::fs::write(
        &made,
        "<Ableton><LiveSet><Tracks><MidiTrack Id=\"1\"><Name><UserName Value=\"Low end\"/></Name><DeviceChain><DeviceChain><Devices><Operator/></Devices></DeviceChain></DeviceChain></MidiTrack></Tracks></LiveSet></Ableton>",
    )
    .unwrap();
    let read = prismo_daw::als::open(real.as_ref().unwrap_or(&made));
    let _ = std::fs::remove_file(&made);
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::ImportedProject(Some(read)));
    shot(&app, "live-opened");
    if real.is_some() {
        return;
    }
    assert_eq!(app.set.tracks[0].name, "Low end");
    drive(&mut app, |ui| {
        assert!(ui.find("Couldn't bring over: Operator on Low end").is_ok());
        ui.click("Got it").unwrap();
    });
    drive(&mut app, |ui| assert!(ui.find("Couldn't bring over: Operator on Low end").is_err()));
    // And undo has the last song back.
    let _ = app.update(Message::Undo);
    assert_eq!(app.set.tracks.len(), Set::demo().tracks.len());
}

#[test]
fn projects_and_scripts_have_files_of_their_own() {
    let dir = std::env::temp_dir().join(format!("prismo-files-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut app = App::new(Set::demo(), None, false);
    // A name without its ending is given one; an old project keeps its own.
    let _ = app.update(Message::Saved(Some(dir.join("Tune no. 2"))));
    let made = dir.join("Tune no. 2.prismo");
    assert_eq!(app.path.as_ref(), Some(&made));
    let _ = app.update(Message::Saved(Some(dir.join("old.json"))));
    let _ = app.update(Message::Saved(Some(dir.join("old.json"))));
    let mut names: Vec<_> =
        std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    names.sort();
    assert_eq!(names, ["Tune no. 2.prismo", "old.json"], "and nothing beside them");
    // Both open, however they come.
    for p in [made, dir.join("old.json")] {
        let mut app = App::new(Set::default(), None, false);
        let _ = app.update(Message::FileDropped(p.clone()));
        assert_eq!((app.set.tracks.len(), app.path), (Set::demo().tracks.len(), Some(p)));
    }
    // A script goes to the Wish tab, and isn't run till it's asked to be.
    let wish = dir.join("Beat.wish");
    std::fs::write(&wish, "tempo(99)\n").unwrap();
    go_on(&mut app, Message::OpenPath(wish.clone()));
    assert_eq!((app.set.script.as_str(), app.set.tempo, app.tab), ("tempo(99)\n", 112.0, Tab::Script));
    shot(&app, "wish-opened");
    let _ = app.update(Message::Undo);
    assert_eq!(app.set.script, Set::demo().script);
    // And from the start screen it has a project to itself.
    app.home = true;
    go_on(&mut app, Message::OpenPath(wish));
    assert_eq!((app.set.name.as_str(), app.set.tracks.len(), app.path.clone()), ("Beat", 0, None));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_film_beside_the_timeline() {
    if !prismo_daw::film::has_ffmpeg() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("prismo-screen-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("Scene.mp4");
    let ok = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "gradients=s=1280x720:d=6:speed=0.05:c0=0x201040:c1=0x20c0d0"])
        .args(["-f", "lavfi", "-i", "sine=330:duration=6", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac"])
        .arg(&p)
        .status();
    assert!(ok.unwrap().success());
    let mut app = App::new(Set::demo(), Some(dir.join("song.prismo")), false);
    app.playhead = 4.0;
    let _ = app.update(Message::FileDropped(p.clone()));
    assert!(app.set.film.is_none() && app.status.contains("early feature"), "{}", app.status);
    let _ = app.update(Message::Early(prismo_daw::ui::early::Early::Film, true));
    let _ = app.update(Message::FileDropped(p.clone()));
    let f = app.set.film.clone().unwrap();
    assert_eq!((f.path.as_str(), f.start), ("Scene.mp4", 4.0));
    // As it's done on a thread of its own.
    let film = prismo_daw::film::Film::open(&p).unwrap();
    let _ = app.update(Message::FilmOpened(p.clone(), Ok(prismo_daw::ui::screen::Opened::new(film))));
    app.playhead = 8.0;
    let from = std::time::Instant::now();
    while !app.screen.has_picture() {
        let _ = app.update(Message::FilmLook);
        assert!(from.elapsed().as_secs() < 5);
    }
    shot(&app, "film");
    // Two seconds and a bit in, at 112 beats a minute.
    drive(&mut app, |ui| {
        assert!(ui.find("00:00:02:03").is_ok());
        ui.click("Start it at the playhead").unwrap();
    });
    assert_eq!(app.set.film.as_ref().unwrap().start, 8.0);
    // Its own sound, where it begins and at its own pace.
    let a = prismo_daw::pool::load(&p, 48000.0).map(std::sync::Arc::new);
    let _ = app.update(Message::FilmSound(8.0, p.clone(), a));
    let c = app.set.tracks.iter().flat_map(|t| &t.clips).find(|c| c.audio.is_some()).unwrap();
    assert_eq!((c.start, c.audio.as_ref().unwrap().warp), (8.0, None));
    // It's in the file, and not in one that has none.
    let again = Set::from_json(&app.set.to_json()).unwrap();
    assert_eq!(again.film, app.set.film);
    assert!(!Set::demo().to_json().contains("\"film\""));
    drive(&mut app, |ui| {
        ui.click("Take it away").unwrap();
    });
    assert!(app.set.film.is_none());
    let _ = app.update(Message::Undo);
    assert!(app.set.film.is_some());
    // A song that has one shows it, whether or not films are switched on here.
    let _ = app.update(Message::Early(prismo_daw::ui::early::Early::Film, false));
    drive(&mut app, |ui| assert!(ui.find("Take it away").is_ok()));
    // One that's gone says so.
    app.set.film.as_mut().unwrap().path = "Gone.mp4".into();
    let _ = app.update(Message::FilmLook);
    let _ = app.update(Message::FilmOpened(dir.join("Gone.mp4"), Err("no".into())));
    drive(&mut app, |ui| assert!(ui.find("Choose a film…").is_ok()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn closing_never_loses_work_unasked() {
    use prismo_daw::ui::Close;
    let dir = std::env::temp_dir().join(format!("prismo-closing-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("Song.prismo");
    let mut app = App::new(Set::demo(), None, false);
    app.set.name = "Song".into();
    let _ = app.update(Message::Saved(Some(path.clone())));
    // Nothing to lose: nothing to ask.
    let _ = app.update(Message::Close(Close::Ask));
    assert!(app.closing.is_none());
    let _ = app.update(Message::RemoveTrack(app.set.tracks[0].id));
    let _ = app.update(Message::Close(Close::Ask));
    shot(&app, "closing");
    drive(&mut app, |ui| {
        assert!(ui.find("Save Song before closing?").is_ok());
        ui.click("Cancel").unwrap();
    });
    assert!(app.closing.is_none());
    // Escape is Cancel, and nothing else typed gets through to the song behind.
    let _ = app.update(Message::Close(Close::Ask));
    let _ = app.update(Message::KeyAsked("Cmd+Z".into()));
    assert_eq!((app.closing, app.set.tracks.len()), (Some(false), 3));
    let _ = app.update(Message::KeyAsked("Escape".into()));
    assert!(app.closing.is_none());
    let on_disk = || Set::from_json(&std::fs::read_to_string(&path).unwrap()).unwrap().tracks.len();
    assert_eq!(on_disk(), 4);
    // The computer stops here, a backup later than the file: opened again, it's offered.
    std::thread::sleep(std::time::Duration::from_millis(30));
    let _ = app.update(Message::Autosave);
    let mut next = App::new(Set::default(), None, false);
    let _ = next.update(Message::OpenPath(path.clone()));
    assert_eq!(next.set.tracks.len(), 4);
    shot(&next, "later-version");
    drive(&mut next, |ui| {
        ui.click("Open the later one").unwrap();
    });
    assert_eq!((next.set.tracks.len(), next.newer.is_none()), (3, true));
    // Saved and closed: it's in the file, and there's no backup left to be asked about.
    let _ = next.update(Message::Close(Close::Ask));
    drive(&mut next, |ui| {
        ui.click("Save and close").unwrap();
    });
    assert_eq!(on_disk(), 3);
    let mut last = App::new(Set::default(), None, false);
    let _ = last.update(Message::OpenPath(path.clone()));
    assert!(last.newer.is_none());
    // Somewhere it can't be saved: it stays open, and says why.
    let _ = last.update(Message::RemoveTrack(last.set.tracks[0].id));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = last.update(Message::Close(Close::Ask));
    let _ = last.update(Message::Close(Close::Save));
    assert!(last.closing.is_none() && last.status.starts_with("Couldn't save"), "{}", last.status);
    #[cfg(debug_assertions)]
    assert!(prismo_daw::ui::tips::missing().is_empty(), "{:?}", prismo_daw::ui::tips::missing());
}

/// What goes wrong with files is said in plain words, and a damaged song isn't lost.
#[test]
fn trouble_with_files_is_plain() {
    let d = std::env::temp_dir().join(format!("prismo-trouble-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let whole = Set::demo().to_json();
    for (name, holds) in [
        ("cut.prismo", &whole[..3000]),
        ("words.prismo", "hello"),
        ("empty.prismo", ""),
        ("other.prismo", "{\"tracks\": 4}"),
        ("newer.prismo", "{\"version\": 900}"),
    ] {
        std::fs::write(d.join(name), holds).unwrap();
    }
    std::fs::write(d.join("binary.prismo"), [0xffu8, 0xfe, 0x00, 0x90]).unwrap();
    std::fs::write(d.join("words.wav"), "hello").unwrap();
    let plain = |s: &str| {
        for w in ["os error", "EOF", " line ", "column", "expected", "invalid", "UTF", "core (", "format", "/tmp"] {
            assert!(!s.contains(w), "{s}");
        }
    };
    let mut app = App::new(Set::demo(), None, false);
    let had = app.set.to_json();
    for (name, says) in [
        ("cut", "damaged"),
        ("words", "damaged"),
        ("empty", "damaged"),
        ("other", "damaged"),
        ("newer", "newer Prismo"),
        ("binary", "isn't a Prismo song"),
        ("gone", "isn't there any more"),
    ] {
        let _ = app.update(Message::OpenPath(d.join(format!("{name}.prismo"))));
        println!("## {name}: {}", app.status);
        assert!(app.status.starts_with("Couldn't open") && app.status.contains(says), "{name}: {}", app.status);
        plain(&app.status);
        assert_eq!(app.set.to_json(), had, "{name}: what was open stays");
    }
    // A sound that isn't one, and several.
    let bad = |n: &str| (d.join(n), prismo_daw::pool::load(&d.join(n), 48000.0).map(std::sync::Arc::new));
    let _ = app.update(Message::AudioLoaded(vec![bad("words.wav")]));
    println!("## {}", app.status);
    assert!(app.status.starts_with("Couldn't bring in words.wav: it isn't a sound"), "{}", app.status);
    let _ = app.update(Message::AudioLoaded(vec![bad("words.wav"), bad("gone.wav"), bad("gone.mp3")]));
    assert!(app.status.ends_with("2 more had trouble too"), "{}", app.status);
    plain(&app.status);
    // A damaged song with earlier saves opens as the last that can be read.
    let kept = d.join("cut.prismo.versions");
    std::fs::create_dir_all(&kept).unwrap();
    std::fs::write(kept.join("1000.prismo"), &whole).unwrap();
    std::fs::write(kept.join("2000.prismo"), "hello").unwrap();
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::OpenPath(d.join("cut.prismo")));
    println!("## {}", app.status);
    assert!(app.status.starts_with("The file was damaged") && app.set.tracks.len() == 4, "{}", app.status);
    assert_eq!(app.path.as_deref(), Some(d.join("cut.prismo").as_path()));
    // The damaged file is as it was until it's saved.
    assert_eq!(std::fs::read_to_string(d.join("cut.prismo")).unwrap().len(), 3000);
    shot(&app, "trouble");
    // And closing asks, for it isn't saved yet.
    let _ = app.update(Message::Close(prismo_daw::ui::Close::Ask));
    assert!(app.closing.is_some());
    let _ = std::fs::remove_dir_all(&d);
}

/// A MIDI file's track is in hand once it's in, and all of it goes round.
#[test]
fn a_midi_file_comes_in() {
    for beats in [6, 24] {
        let mut s = Set::default();
        let t = s.add_track("Tune", Instrument::prism(None));
        let c = s.add_clip(t, 0.0, beats as f64).unwrap();
        let note = |i: i32| prismo_daw::model::Note {
            key: 60,
            start: i as f64,
            length: 1.0,
            velocity: 0.8,
            ..Default::default()
        };
        s.clip_mut(c).unwrap().notes = (0..beats).map(note).collect();
        let bytes = prismo_daw::midi::export(&s);
        let mut app = App::new(Set::default(), None, false);
        let _ = app.update(Message::MidiFile(Some(bytes)));
        assert_eq!((app.set.tracks.len(), app.track), (1, Some(app.set.tracks[0].id)));
        assert_eq!(app.set.loop_end, if beats == 6 { 8.0 } else { 24.0 }, "whole bars of it, and no more");
        assert!(app.status.starts_with("Its notes are on a track"), "{}", app.status);
    }
}

/// Exporting to its end: called off, to where it can't go, and to where it can.
#[test]
fn exporting_all_the_way() {
    use iced_test::futures::futures::StreamExt;
    let dir = std::env::temp_dir().join(format!("prismo-export-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let to = |app: &mut App, p: std::path::PathBuf| {
        let task = app.update(Message::ExportTo(Some(p)));
        assert_eq!(app.status, "Exporting…");
        let all = rt.block_on(iced_test::runtime::task::into_stream(task).expect("work").collect::<Vec<_>>());
        for a in all {
            if let iced_test::runtime::Action::Output(m) = a {
                let _ = app.update(m);
            }
        }
    };
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::ExportOpen);
    let _ = app.update(Message::ExportFor(0));
    // Called off, the choices are still there and nothing says it's at work.
    let _ = app.update(Message::ExportTo(None));
    assert!(app.export.is_some() && !app.status.contains("Exporting"), "{}", app.status);
    to(&mut app, dir.join("not there").join("song"));
    assert!(app.status.starts_with("Couldn't export it: it isn't there"), "{}", app.status);
    assert!(!app.just_made());
    let _ = app.update(Message::ExportOpen);
    let _ = app.update(Message::ExportFor(0));
    to(&mut app, dir.join("My song"));
    assert!(app.just_made() && app.status.starts_with("Exported: My song.mp3, in prismo-export"), "{}", app.status);
    assert!(std::fs::metadata(dir.join("My song.mp3")).unwrap().len() > 10_000);
    shot(&app, "exported");
    // The way to it goes when there's something else to say.
    let _ = app.update(Message::ToggleLoop);
    assert!(!app.just_made());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The export box says what wouldn't be in the file, while there's time to do something about it.
#[test]
fn exporting_says_what_is_left_out() {
    let mut app = App::new(Set::demo(), None, false);
    let (bass, drums) = (app.set.tracks[1].id, app.set.tracks[2].id);
    let _ = app.update(Message::Mute(drums));
    let _ = app.update(Message::ExportOpen);
    drive(&mut app, |ui| {
        ui.find("Left out, being muted: Drums").unwrap();
    });
    let _ = app.update(Message::Solo(bass));
    shot(&app, "exporting-solo");
    drive(&mut app, |ui| {
        ui.find("Only Bass is heard, and it'd be the same in the file.").unwrap();
        ui.click("Hear all").unwrap();
    });
    assert!(app.export.is_some() && app.hushed().is_none());
    // One that's too loud to fit says so.
    let _ = app.update(Message::Bounced(Ok(("/tmp/song.wav".into(), true))));
    assert!(app.status.contains("too loud") && app.just_made(), "{}", app.status);
}

/// Every track to a file of its own, from choosing the folder on.
#[test]
fn tracks_to_files() {
    let dir = std::env::temp_dir().join(format!("prismo-stems-{}", std::process::id()));
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::ExportOpen);
    let _ = app.update(Message::StemsTo(None));
    assert!(app.export.is_some() && app.status.is_empty(), "called off, nothing's changed");
    let _ = app.update(Message::StemsTo(Some(dir.clone())));
    assert!(app.export.is_none() && app.status.ends_with('\u{2026}'));
    let drums = app.set.tracks[2].id;
    let _ = app.update(Message::Mute(drums));
    let _ = app.update(Message::StemsDone(Ok((dir, 3, Some(4.2)))));
    assert!(app.status.starts_with("Exported 3 tracks") && app.just_made(), "{}", app.status);
    assert!(app.status.contains("4.2 dB quieter") && app.status.contains("left out"), "{}", app.status);
    for t in app.set.tracks.iter().map(|t| t.id).collect::<Vec<_>>() {
        if t != drums {
            let _ = app.update(Message::Mute(t));
        }
    }
    let _ = app.update(Message::ExportStems);
    assert!(app.status.contains("every track is muted"), "{}", app.status);
}

/// What the song hasn't got is listed first; the tunes, if a tune's what was asked for. It stays so
/// while things are added.
#[test]
fn whats_missing_is_first() {
    use prismo_daw::patterns::Part;
    let mut set = Set::demo();
    set.tracks.truncate(3);
    let mut app = App::new(set, None, false);
    let _ = app.update(Message::BrowseShelf("Beats & tunes".into()));
    let _ = app.update(Message::SetTab(Tab::Browse));
    let first = |app: &App| match app.can_hear()[0] {
        prismo_daw::preview::Hear::Pattern(i) => prismo_daw::patterns::ALL[i].part,
        ref h => panic!("{h:?}"),
    };
    assert_eq!(first(&app), Part::Melody, "there are drums, a bass and chords");
    let tune = prismo_daw::patterns::ALL.iter().position(|p| p.part == Part::Melody).unwrap();
    let _ = app.update(Message::UsePattern(tune));
    assert_eq!(first(&app), Part::Melody, "it doesn't move about");
    let _ = app.update(Message::BrowseShelf("Instruments".into()));
    let _ = app.update(Message::BrowseShelf("Beats & tunes".into()));
    assert_eq!(first(&app), Part::Drums, "there's one of each");
    // An empty song starts with a beat; but a tune asked for is a tune.
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::BrowseShelf("Beats & tunes".into()));
    assert_eq!(first(&app), Part::Drums);
    let _ = app.update(Message::NextStep(prismo_daw::ui::guide::Next::Tune));
    assert_eq!(first(&app), Part::Chords);
}

/// How much to export is only asked when there's more than one answer.
#[test]
fn exporting_asks_only_what_matters() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("demo".into()));
    let _ = app.update(Message::ExportOpen);
    drive(&mut app, |ui| {
        assert!(ui.find("Send it to someone").is_ok() && ui.find("How much").is_err());
    });
    let _ = app.update(Message::SetLoop(48.0, 112.0));
    drive(&mut app, |ui| {
        assert!(ui.find("Only the loop (bars 13 to 28)").is_ok());
    });
    shot(&app, "export-a-loop");
}

/// Do something that's finished elsewhere, to its end.
fn wait(app: &mut App, m: Message) {
    use iced_test::futures::futures::StreamExt;
    let rt = tokio::runtime::Runtime::new().unwrap();
    let task = app.update(m);
    let all = rt.block_on(iced_test::runtime::task::into_stream(task).expect("work").collect::<Vec<_>>());
    for a in all {
        if let iced_test::runtime::Action::Output(m) = a {
            let _ = app.update(m);
        }
    }
}

/// Choosing tracks of another song, and having them here with their sounds.
#[test]
fn tracks_from_another_song() {
    let dir = std::env::temp_dir().join(format!("prismo-bring-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("Recordings")).unwrap();
    prismo_daw::pool::write_wav(&dir.join("Recordings/hum.wav"), &vec![0.2f32; 2 * 48000], 48000).unwrap();
    // The other song: the demo, with a recording, and effects it shares.
    let mut old = Set { tempo: 90.0, ..Set::demo() };
    let hum = old.new_id();
    old.sounds.push(prismo_daw::model::Sound { id: hum, name: "hum".into(), path: "Recordings/hum.wav".into() });
    let voice = old.add_track_of("Humming", Kind::Audio, Instrument::kit());
    let c = old.add_clip(voice, 0.0, 1.5).unwrap();
    old.clip_mut(c).unwrap().audio = Some(prismo_daw::model::AudioPart { sound: hum, ..Default::default() });
    let room = old.add_track_of("Big room", Kind::Return, Instrument::kit());
    old.add_device(room, "reverb").unwrap();
    old.track_mut(voice).unwrap().sends.push(prismo_daw::model::Send { to: room, level: -9.0, pre: false });
    let file = dir.join("Old tune.prismo");
    std::fs::write(&file, old.to_json()).unwrap();

    let mut app = App::new(Set::demo(), None, false);
    let was = app.set.clone();
    wait(&mut app, Message::BringFrom(file.clone()));
    assert!(app.bringing.is_some() && app.set == was, "{}", app.status);
    drive(&mut app, |ui| {
        ui.click("Humming").unwrap();
    });
    shot(&app, "bring-tracks");
    drive(&mut app, |ui| {
        assert!(ui.find("With the shared effects they go through: Big room").is_ok());
        assert!(ui.find("Old tune goes at 90. Here, what you bring goes at 112, as this song does").is_ok());
        assert!(ui.find("Bring it in").is_ok());
    });
    wait(&mut app, Message::BringIn);
    assert!(app.bringing.is_none());
    let new = app.set.tracks.iter().find(|t| t.name == "Humming").unwrap().clone();
    assert_eq!(app.track, Some(new.id));
    assert_eq!(app.set.tracks.len(), was.tracks.len() + 2);
    assert!(app.status.starts_with("Humming is in, from Old tune, with Big room"), "{}", app.status);
    let sound = new.clips[0].audio.as_ref().unwrap().sound;
    assert_eq!(app.set.sound(sound).unwrap().path, dir.join("Recordings/hum.wav").to_string_lossy());
    shot(&app, "bring-tracks-done");
    drive(&mut app, |ui| assert!(ui.find("hum.wav is missing").is_err()));
    // One step to undo.
    let _ = app.update(Message::Undo);
    assert_eq!(app.set, was);
    // From an Ableton Live set, too, and Escape leaves it.
    let live = dir.join("Live one.als");
    std::fs::write(
        &live,
        "<Ableton><LiveSet><Tracks><MidiTrack Id=\"1\"><Name><UserName Value=\"Low end\"/></Name></MidiTrack></Tracks></LiveSet></Ableton>",
    )
    .unwrap();
    wait(&mut app, Message::BringFrom(live));
    drive(&mut app, |ui| assert!(ui.find("Low end").is_ok() && ui.find("Bring in from Live one").is_ok()));
    key(&mut app, "Escape");
    assert!(app.bringing.is_none() && app.set == was);
    // A file that isn't a song is said to be no such thing.
    std::fs::write(&file, "nonsense").unwrap();
    wait(&mut app, Message::BringFrom(file));
    assert!(app.bringing.is_none() && app.status.starts_with("Couldn't read it"), "{}", app.status);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Its saves and what there is to undo are in a song's own file, and go where it goes.
#[test]
fn a_song_keeps_its_history() {
    let dir = std::env::temp_dir().join(format!("prismo-history-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (first, moved) = (dir.join("song.prismo"), dir.join("moved.prismo"));
    let louder = |app: &mut App, db: f32| {
        let _ = app.update(Message::Volume(app.set.tracks[0].id, db));
        let _ = app.update(Message::Released);
    };
    let volume = |app: &App| app.set.tracks[0].volume;
    let mut app = App::new(Set::demo(), None, false);
    let began = volume(&app);
    louder(&mut app, -20.0);
    let _ = app.update(Message::Saved(Some(first.clone())));
    let _ = app.update(Message::Save);
    louder(&mut app, -30.0);
    louder(&mut app, -40.0);
    let _ = app.update(Message::Undo);
    let _ = app.update(Message::Save);
    let _ = app.update(Message::SetTab(Tab::History));
    drive(&mut app, |ui| assert!(ui.find("Name it").is_ok() && ui.find("Go back").is_ok()));
    let _ = app.update(Message::NameVersion(0, "The quiet one".into()));
    assert!(app.status.starts_with("Named"));
    let _ = app.update(Message::Save);
    std::fs::rename(&first, &moved).unwrap();

    // Opened anywhere, there's all there was to undo, and to redo.
    let open = |p: &std::path::Path| {
        let mut app = App::new(Set::default(), None, false);
        let _ = app.update(Message::OpenPath(p.to_path_buf()));
        app
    };
    let mut app = open(&moved);
    assert_eq!(volume(&app), -30.0);
    let _ = app.update(Message::Redo);
    assert_eq!(volume(&app), -40.0);
    let names = app.history_names();
    for was in [-30.0, -20.0, began] {
        let _ = app.update(Message::Undo);
        assert_eq!(volume(&app), was, "{names:?}: {}", app.status);
    }
    // Under that's what was open before it.
    let _ = app.update(Message::Undo);
    assert!(app.set.tracks.is_empty() && app.path.is_none());
    for _ in 0..4 {
        let _ = app.update(Message::Redo);
    }
    assert_eq!((volume(&app), app.path.as_deref()), (-40.0, Some(moved.as_path())));
    // So it is for a song that's started with, and after another save.
    let _ = app.update(Message::Save);
    let set = Set::from_json(&std::fs::read_to_string(&moved).unwrap()).unwrap();
    let mut app = App::new(set, Some(moved.clone()), false);
    let _ = app.update(Message::SetTab(Tab::History));
    shot(&app, "history");
    drive(&mut app, |ui| assert!(ui.find("The quiet one").is_ok()));
    let _ = app.update(Message::BackToVersion(0));
    assert_eq!(volume(&app), -20.0);
    for was in [-40.0, -30.0, -20.0, began] {
        let _ = app.update(Message::Undo);
        assert_eq!(volume(&app), was);
    }

    // A copy without it has the song and no more, and the song's own file won't lose its own.
    let bare = dir.join("bare.prismo");
    let _ = app.update(Message::SavedBare(Some(moved.clone())));
    assert!(app.status.contains("own file"), "{}", app.status);
    let _ = app.update(Message::SavedBare(Some(bare.clone())));
    assert_eq!(app.path.as_deref(), Some(moved.as_path()));
    let text = std::fs::read_to_string(&bare).unwrap();
    assert!(!text.contains("\"history\"") && !text.contains("quiet one"));
    assert_eq!(text, app.set.to_json());

    // Changed by something else, that's a step, and how it was is there still.
    let text = std::fs::read_to_string(&moved).unwrap();
    std::fs::write(&moved, text.replacen("\"tempo\": 112.0", "\"tempo\": 99.0", 1)).unwrap();
    let mut app = open(&moved);
    assert_eq!((app.set.tempo, app.history_names()[0].as_str()), (99.0, "Changed outside Prismo"));
    let _ = app.update(Message::Undo);
    assert_eq!((app.set.tempo, volume(&app)), (112.0, -40.0));
    let _ = app.update(Message::Undo);
    assert_eq!(volume(&app), -30.0);

    // Damaged in the song itself, the last save's still to be had.
    std::fs::write(&moved, text.replacen("\"tempo\"", "<<<<<<< ours \"tempo\"", 1)).unwrap();
    let app = open(&moved);
    assert!(app.status.starts_with("The file was damaged") && volume(&app) == -40.0, "{}", app.status);
    // And in what came before, the song is.
    std::fs::write(&moved, text.replacen("\"saved\": \"", "\"saved\": \"x", 1)).unwrap();
    let mut app = open(&moved);
    assert_eq!((volume(&app), app.status.as_str()), (-40.0, "Opened"));
    let _ = app.update(Message::Undo);
    assert!(app.set.tracks.is_empty());

    // The versions an older Prismo put beside a song come into it.
    let (old, beside) = (dir.join("old.prismo"), dir.join("old.prismo.versions"));
    std::fs::create_dir_all(&beside).unwrap();
    let mut s = Set::demo();
    for (when, tempo) in [(1000, 90.0), (2000, 95.0), (3000, 100.0)] {
        s.tempo = tempo;
        std::fs::write(beside.join(format!("{when}.prismo")), s.to_json()).unwrap();
    }
    std::fs::write(&old, s.to_json()).unwrap();
    let mut app = open(&old);
    let _ = app.update(Message::BackToVersion(0));
    assert_eq!(app.set.tempo, 90.0);
    let _ = app.update(Message::Save);
    std::fs::remove_dir_all(&beside).unwrap();
    let mut app = open(&old);
    for (i, tempo) in [90.0, 95.0, 100.0, 90.0].into_iter().enumerate() {
        let _ = app.update(Message::BackToVersion(i));
        assert_eq!(app.set.tempo, tempo);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// There's no end to what's kept, until whoever's song it is says to let go of some.
#[test]
fn history_is_compressed_when_you_say() {
    let dir = std::env::temp_dir().join(format!("prismo-compress-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("song.prismo");
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::Saved(Some(file.clone())));
    for i in 0..620 {
        let _ = app.update(Message::Volume(app.set.tracks[i % 4].id, -(i as f32) / 20.0));
        let _ = app.update(Message::Released);
        if i % 10 == 0 {
            let _ = app.update(Message::Save);
        }
    }
    let _ = app.update(Message::NameVersion(30, "Chorus".into()));
    let _ = app.update(Message::Save);
    let open = || {
        let mut app = App::new(Set::default(), None, false);
        let _ = app.update(Message::OpenPath(file.clone()));
        app
    };
    let size = || std::fs::metadata(&file).unwrap().len();
    let was = size();
    let mut app = open();
    assert_eq!(app.history_names().len(), 621, "and the one that opened it");
    let _ = app.update(Message::SetTab(Tab::History));
    drive(&mut app, |ui| {
        assert!(ui.find("Show earlier").is_ok());
        ui.click("Compress…").unwrap();
    });
    shot(&app, "compress");
    drive(&mut app, |ui| {
        ui.click("Don't compress").unwrap();
    });
    drive(&mut app, |ui| {
        ui.click("Compress…").unwrap();
    });
    drive(&mut app, |ui| {
        ui.click("Keep the last 50 steps").unwrap();
    });
    // Nothing's gone from the file until it's saved.
    assert!(app.status.starts_with("The history's compressed") && size() == was, "{}", app.status);
    assert_eq!(open().history_names().len(), 621);
    let _ = app.update(Message::Save);
    assert!(size() < was, "{} of {was}", size());
    let mut app = open();
    assert_eq!(app.history_names().len(), 51);
    let _ = app.update(Message::SetTab(Tab::History));
    drive(&mut app, |ui| assert!(ui.find("Chorus").is_ok()));
    let now = app.set.clone();
    let _ = app.update(Message::BackToVersion(0));
    assert!(app.set != now && app.set.tracks.len() == 4);
    let _ = app.update(Message::Undo);
    let _ = app.update(Message::Compress(0));
    let _ = app.update(Message::Save);
    let mut app = open();
    assert_eq!(app.history_names().len(), 1);
    assert!(app.set == now);
    // The way back to what was open before isn't part of it.
    let _ = app.update(Message::Compress(0));
    let _ = app.update(Message::Undo);
    assert!(app.set.tracks.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}
