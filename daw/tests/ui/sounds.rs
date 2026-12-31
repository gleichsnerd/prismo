// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Sounds and their knobs: picking one, changing it, and making one's own.

use super::*;

#[test]
fn picking_a_sound_picks_its_track() {
    let mut app = App::new(Set::demo(), None, false);
    let (pad, bass) = (app.set.tracks[0].id, app.set.tracks[1].id);
    let _ = app.update(Message::SelectTrack(pad));
    let _ = app.update(Message::SetInstrument(bass, "Synth · Bell".into()));
    assert_eq!(app.track, Some(bass));
}

/// A knob's own menu: draw its changes, make it move, or put it back.
#[test]
fn a_knobs_menu() {
    let mut app = App::new(Set::demo(), None, false);
    let bass = app.set.tracks[1].id;
    let _ = app.update(Message::OpenTrack(bass));
    let knob = Point::new(130.0, 657.0);
    drive(&mut app, |ui| right_click(ui, knob));
    assert!(app.menu.is_some());
    shot(&app, "menu-knob");
    drive(&mut app, |ui| {
        ui.click("Make it move by itself").unwrap();
    });
    assert!(app.menu.is_none());
    assert_eq!(app.set.tracks[1].mods[0].routes.len(), 1);
    drive(&mut app, |ui| right_click(ui, knob));
    drive(&mut app, |ui| {
        ui.click("Draw its changes over the song").unwrap();
    });
    shot(&app, "knob-drawn");
}

/// A sound's knobs show where that sound has them.
#[test]
fn knobs_start_where_the_sound_has_them() {
    let mut app = App::new(Set::demo(), None, false);
    let pad = app.set.tracks[0].id;
    let _ = app.update(Message::OpenTrack(pad));
    shot(&app, "sound-pad");
    assert_eq!(app.set.tracks[0].instrument.at("f1_cutoff", 2000.0), 3000.0);
}

/// A track's menu has sounds like the one it has, and the rest are a pick away.
#[test]
fn a_tracks_menu_of_sounds_is_short() {
    let mut app = App::new(Set::demo(), None, false);
    let bass = app.set.tracks[1].id;
    let menu = Point::new(125.0, row_y(1));
    let mut ui = Simulator::with_size(settings(), SIZE, app.view());
    click(&mut ui, menu);
    let snap = ui.snapshot(&app.theme()).unwrap();
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/ui/menu-sounds-tiny-skia.png");
    let _ = std::fs::remove_file(&file);
    assert!(snap.matches_image(file.with_file_name("menu-sounds.png")).unwrap());
    // The second there is another bass, not whatever's second of all.
    click(&mut ui, Point::new(125.0, row_y(1) + 45.0));
    let m: Vec<Message> = ui.into_messages().collect();
    assert!(matches!(&m[..], [Message::SetInstrument(t, l)] if *t == bass && l.starts_with("Bass")), "{m:?}");
    let _ = app.update(Message::MoreSounds(bass));
    assert_eq!((app.track, app.tab, app.browse_shelf.as_str()), (Some(bass), Tab::Browse, "Instruments"));
    shot(&app, "shelf-sounds");
}

#[test]
fn a_sound_of_ones_own() {
    let _turn = PIANO.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("prismo-ui-mine-{}", std::process::id()));
    prismo_daw::mine::keep_in(dir.join("sounds"));
    let mut app = App::new(Set::demo(), Some(dir.join("song.json")), false);
    let bass = app.set.tracks[1].id;
    let _ = app.update(Message::SelectTrack(bass));
    let _ = app.update(Message::SetTab(Tab::Devices));
    // Turn something, and keep it by a name.
    let _ = app.update(Message::InstParam(bass, "f1_cutoff".into(), 400.0));
    let _ = drive(&mut app, |ui| {
        let _ = ui.click("Save this sound").unwrap();
    });
    let _ = app.update(Message::KeepName("Big one".into()));
    shot(&app, "own-naming");
    let _ = drive(&mut app, |ui| {
        let _ = ui.click("Cancel").unwrap();
    });
    assert_eq!(app.keeping, None);
    let _ = app.update(Message::KeepSound(Some(bass)));
    let _ = app.update(Message::KeepName("Big one".into()));
    let _ = app.update(Message::KeepSoundAs);
    assert_eq!(app.set.track(bass).unwrap().sound(), "Mine · Big one");
    // It's listed, and is itself on another track.
    let _ = app.update(Message::UseInstrument("Mine · Big one".into(), true));
    let new = app.set.tracks.iter().find(|t| t.name == "Big one").unwrap();
    assert_eq!(new.instrument, app.set.track(bass).unwrap().instrument);
    let new = new.id;
    // Another sound isn't it any more; undo is.
    let _ = app.update(Message::SetInstrument(bass, "Bass · Deep sub".into()));
    assert_eq!(app.set.track(bass).unwrap().sound(), "Bass · Deep sub");
    // By chance
    let before = app.set.track(new).unwrap().instrument.clone();
    let _ = app.update(Message::Surprise(new));
    assert_ne!(app.set.track(new).unwrap().instrument, before);
    let _ = app.update(Message::Undo);
    assert_eq!(app.set.track(new).unwrap().instrument, before);
    // A recording on the keys.
    let hum: Vec<f32> = (0..48000)
        .flat_map(|i| {
            let x = (i as f32 / 48000.0 * 220.0 * std::f32::consts::TAU).sin() * 0.4;
            [x, x]
        })
        .collect();
    let a = std::sync::Arc::new(prismo_daw::pool::Audio::new(hum));
    let _ = app.update(Message::KeysFromRead("Hum".into(), Ok(a)));
    let t = app.set.tracks.iter().find(|t| t.name == "Hum keys").unwrap();
    let id = t.id;
    let Instrument::Sampler { sample: Some(r), .. } = &t.instrument else { panic!("{:?}", t.instrument) };
    assert!((r.note - 57.0).abs() < 0.1, "{}", r.note);
    shot(&app, "own-recording");
    assert_eq!(prismo_daw::ui::tips::missing(), Vec::<String>::new());
    let _ = app.update(Message::TogglePiano);
    // It's written as code by all there is to it, and comes back from a moved folder.
    let i = app.set.track(id).unwrap().instrument.clone();
    let back = prismo_daw::ui::instrument_from(&prismo_daw::ui::written(&i)).unwrap();
    let (Instrument::Sampler { sample: a, .. }, Instrument::Sampler { sample: b, .. }) = (&i, &back) else { panic!() };
    assert_eq!(a, b);
    let to = dir.join("moved");
    std::fs::rename(dir.join("Recordings"), &to).unwrap();
    let mut s = app.set.clone();
    assert_eq!(prismo_daw::mine::locate(&mut s, &dir), vec!["Hum".to_string()]);
    std::fs::create_dir_all(dir.join("new")).unwrap();
    std::fs::rename(&to, dir.join("new/Recordings")).unwrap();
    let mut s = app.set.clone();
    assert!(prismo_daw::mine::locate(&mut s, &dir.join("new")).is_empty());
    std::fs::rename(dir.join("new/Recordings"), dir.join("Recordings")).unwrap();
    let _ = app.update(Message::KeepSound(Some(id)));
    let _ = app.update(Message::KeepSoundAs);
    assert_eq!(prismo_daw::mine::names(), ["Big one", "Hum"]);
    let _ = app.update(Message::SetTab(Tab::Browse));
    let _ = app.update(Message::BrowseShelf("Instruments".into()));
    let _ = app.update(Message::BrowseGroup("Mine".into()));
    shot(&app, "own-browse");
    // Deleting asks twice, and the song keeps its own.
    let _ = app.update(Message::ForgetSound("Hum".into()));
    assert_eq!(prismo_daw::mine::names().len(), 2);
    let _ = app.update(Message::ForgetSound("Hum".into()));
    assert_eq!(prismo_daw::mine::names(), ["Big one"]);
    let Instrument::Sampler { sample: Some(r), .. } = &app.set.track(id).unwrap().instrument else { panic!() };
    assert!(std::path::Path::new(&r.path).exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn layers_and_drums_of_their_own() {
    let mut app = App::new(Set::demo(), None, false);
    let (bass, drums) = (app.set.tracks[1].id, app.set.tracks[2].id);
    let _ = app.update(Message::SelectTrack(bass));
    let _ = app.update(Message::SetTab(Tab::Devices));
    drive(&mut app, |ui| {
        ui.click("+ Layer").unwrap();
    });
    let layer = &app.set.tracks[2];
    assert!(layer.hears.unwrap().track == bass && app.track == Some(layer.id) && app.set.depth(layer.id) == 1);
    shot(&app, "layer");
    // A drum by its name in the grid.
    let clip = app.set.track(drums).unwrap().clips[0].id;
    let _ = app.update(Message::OpenClip(clip));
    drive(&mut app, |ui| right_click(ui, Point::new(40.0, PANEL_TOP + 75.0)));
    drive(&mut app, |ui| drop(ui.click("Any other sound\u{2026}").unwrap()));
    let l = app.set.layers(drums).next().unwrap();
    let h = l.hears.unwrap();
    assert!(h.instead && h.low == h.high && h.low as i32 + h.transpose as i32 == 60);
    let id = l.id;
    // Asked for again, it's the same one.
    let _ = app.update(Message::OpenClip(clip));
    let _ = app.update(Message::PadSound(h.low));
    assert!(app.track == Some(id) && app.set.layers(drums).count() == 1);
    let _ = app.update(Message::OpenClip(clip));
    shot(&app, "pad-sound");
    let _ = app.update(Message::Hears(id, None));
    assert_eq!(app.set.layers(drums).count(), 0);
    assert_eq!(prismo_daw::ui::tips::missing(), Vec::<String>::new());
}

#[test]
fn a_knob_of_ones_own() {
    // (Where sounds are kept is one place for all the tests.)
    let _turn = PIANO.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("prismo-ui-knob-{}", std::process::id()));
    prismo_daw::mine::keep_in(dir.join("sounds"));
    let mut app = App::new(Set::demo(), Some(dir.join("song.json")), false);
    let bass = app.set.tracks[1].id;
    let _ = app.update(Message::SelectTrack(bass));
    let _ = app.update(Message::SetTab(Tab::Devices));
    let inst = |id: &str| Target::Instrument { id: id.into() };
    // From a knob's menu: a new one, then another thing for it to turn.
    let _ = app.update(Message::KnobMenu(bass, inst("f1_cutoff"), "Brightness".into(), 1000.0));
    let _ = drive(&mut app, |ui| {
        let _ = ui.click("Turn it and others with one knob").unwrap();
    });
    let _ = app.update(Message::KnobMenu(bass, inst("f1_reso"), "Resonance".into(), 0.2));
    shot(&app, "ownknob-menu");
    let _ = drive(&mut app, |ui| {
        let _ = ui.click("Turn it with Knob 1").unwrap();
    });
    let m = app.set.track(bass).unwrap().mods.last().unwrap().clone();
    assert_eq!((m.routes.len(), m.turned()), (2, Some(0.0)));
    let _ = app.update(Message::ModName(bass, m.id, "Bite".into()));
    let _ = app.update(Message::ModSet(bass, m.id, 7, 0.6));
    let _ = app.update(Message::Released);
    shot(&app, "ownknob-made");
    let turned = |app: &App, t: u64| app.set.track(t).unwrap().mods.last().and_then(|m| m.turned());
    assert_eq!(turned(&app, bass), Some(0.6));
    let _ = app.update(Message::Undo);
    assert_eq!(turned(&app, bass), Some(0.0));
    let _ = app.update(Message::Redo);
    // A controller's knob turns it.
    let _ = app.update(Message::Learn);
    let _ = app.update(Message::ModSet(bass, m.id, 7, 0.5));
    let _ = app.update(Message::MidiIn([0xb0, 20, 10]));
    let _ = app.update(Message::MidiIn([0xb0, 20, 127]));
    assert_eq!(turned(&app, bass), Some(1.0));
    // It's kept with the sound.
    let _ = app.update(Message::KeepSound(Some(bass)));
    let _ = app.update(Message::KeepName("Biter".into()));
    let _ = app.update(Message::KeepSoundAs);
    let _ = app.update(Message::UseInstrument("Mine · Biter".into(), true));
    let new = app.set.tracks.iter().find(|t| t.name == "Biter").unwrap();
    let k = new.mods.last().unwrap();
    assert_eq!((k.name.as_str(), k.routes.len()), ("Bite", 2));
    assert_ne!(k.id, m.id);
    // A copy of the track has its own.
    let _ = app.update(Message::Automate(bass, Target::Knob { knob: m.id }));
    let _ = app.update(Message::DuplicateTrack(bass));
    let copy = app.set.tracks.iter().find(|t| t.name == "Bass 2").unwrap();
    let id = copy.mods.last().unwrap().id;
    assert_ne!(id, m.id);
    assert!(copy.automation.iter().all(|l| l.target != Target::Knob { knob: m.id }));
    #[cfg(debug_assertions)]
    assert!(prismo_daw::ui::tips::missing().is_empty(), "{:?}", prismo_daw::ui::tips::missing());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_instrument_of_several_recordings() {
    use prismo_daw::mine::Edge;
    use prismo_daw::studio::{Page, zones};
    use prismo_daw::ui::studio::ZoneDo;
    let _turn = PIANO.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("prismo-ui-zones-{}", std::process::id()));
    let mut app = App::new(Set::demo(), Some(dir.join("song.json")), false);
    let hum = |hz: f32, level: f32| {
        let v: Vec<f32> =
            (0..48000).flat_map(|i| [(i as f32 / 48000.0 * hz * std::f32::consts::TAU).sin() * level; 2]).collect();
        Ok(std::sync::Arc::new(prismo_daw::pool::Audio::new(v)))
    };
    // One recording: the page says what to do.
    let _ = app.update(Message::KeysFromRead("Hum".into(), hum(220.0, 0.4)));
    let _ = app.update(Message::SetView(View::Studio));
    let _ = app.update(Message::StudioPage(Page::Keys));
    shot(&app, "zones-one");
    let of = |app: &App| zones(&app.set.track(app.track.unwrap()).unwrap().instrument).to_vec();
    let more = vec![
        ("Hum C4".to_string(), hum(261.63, 0.05)),
        ("Hum C4 loud".into(), hum(261.63, 0.8)),
        ("Hum A4".into(), hum(440.0, 0.4)),
        ("Nothing".into(), Err("it isn't a sound file".into())),
    ];
    let _ = app.update(Message::ZonesFromRead(more, false));
    let z = of(&app);
    let at: Vec<_> = z.iter().map(|z| (z.name.as_str(), z.note.round() as u8, z.lo, z.hi, z.soft)).collect();
    let want =
        [("Hum", 57, 0, 58, 0), ("Hum C4", 60, 59, 64, 0), ("Hum C4 loud", 60, 59, 64, 64), ("Hum A4", 69, 65, 127, 0)];
    assert_eq!(at, want);
    assert!(app.status.contains("Nothing"), "{}", app.status);
    let _ = app.update(Message::Zone(ZoneDo::Choose(2)));
    shot(&app, "zones-four");
    // A side dragged is one step to undo.
    let _ = app.update(Message::Zone(ZoneDo::Edge(0, Edge::High, 50)));
    let _ = app.update(Message::Zone(ZoneDo::Edge(0, Edge::High, 45)));
    let _ = app.update(Message::Released);
    assert_eq!((of(&app)[0].hi, of(&app)[1].lo), (45, 46));
    let _ = app.update(Message::Undo);
    assert_eq!(of(&app), z);
    let _ = drive(&mut app, |ui| {
        let _ = ui.click("Take turns").unwrap();
    });
    assert_eq!(of(&app)[2].soft, 0);
    let _ = drive(&mut app, |ui| {
        let _ = ui.click("Remove").unwrap();
    });
    assert_eq!(of(&app).len(), 3);
    // The song written as code has it all.
    let inst = app.set.track(app.track.unwrap()).unwrap().instrument.clone();
    let again = prismo_daw::ui::instrument_from(&prismo_daw::ui::written(&inst)).unwrap();
    assert!(zones(&again) == zones(&inst));
    // Several files at once make an instrument of their own, called what they share.
    let files = vec![("Piano_C3".to_string(), hum(130.81, 0.4)), ("Piano_C4".into(), hum(261.63, 0.4))];
    let _ = app.update(Message::ZonesFromRead(files, true));
    let t = app.set.track(app.track.unwrap()).unwrap();
    assert_eq!((t.name.as_str(), zones(&t.instrument).len()), ("Piano", 2));
    #[cfg(debug_assertions)]
    assert!(prismo_daw::ui::tips::missing().is_empty(), "{:?}", prismo_daw::ui::tips::missing());
    let _ = app.update(Message::SetView(View::Arrange));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_daws_own_synths() {
    use prismo_daw::studio::Page;
    let _turn = PIANO.lock().unwrap_or_else(|e| e.into_inner());
    let mut app = App::new(Set::demo(), None, false);
    for (label, shown) in [("Keys · Church bell", "own-bell"), ("Lead · Wire lead", "own-tones")] {
        assert!(app.choices.iter().any(|c| c == label), "{label} is listed");
        let _ = app.update(Message::UseInstrument(label.into(), true));
        let t = app.track.unwrap();
        assert_eq!(app.set.track(t).unwrap().sound(), label);
        let _ = app.update(Message::SetView(View::Arrange));
        let _ = app.update(Message::SetTab(Tab::Devices));
        shot(&app, &format!("{shown}-panel"));
        // Every page of its controls can be shown.
        for p in prismo_daw::params::instrument(&app.set.track(t).unwrap().instrument) {
            let _ = app.update(Message::InstGroup(p.group.clone()));
            drive(&mut app, |_| {});
        }
        let _ = app.update(Message::SetView(View::Studio));
        let page = if label.contains("bell") { Page::Body } else { Page::Tones };
        let _ = app.update(Message::StudioPage(page));
        shot(&app, &format!("{shown}-studio"));
        // Dragging the picture turns two of its dials, as one step.
        let was = app.set.track(t).unwrap().instrument.clone();
        let _ = drive(&mut app, |ui| {
            ui.point_at(Point::new(600.0, 300.0));
            ui.simulate([
                iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
                iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
            ]);
        });
        assert_ne!(app.set.track(t).unwrap().instrument, was);
        let _ = app.update(Message::Undo);
        assert_eq!(app.set.track(t).unwrap().instrument, was);
        let _ = app.update(Message::Surprise(t));
        assert_ne!(app.set.track(t).unwrap().instrument, was);
        // Saved and opened, it's the same.
        let again = Set::from_json(&app.set.to_json()).unwrap();
        assert_eq!(again.track(t).unwrap().instrument, app.set.track(t).unwrap().instrument);
        let _ = app.update(Message::SetView(View::Arrange));
    }
    #[cfg(debug_assertions)]
    assert!(prismo_daw::ui::tips::missing().is_empty(), "{:?}", prismo_daw::ui::tips::missing());
}

#[test]
fn a_plugins_outputs_and_notes() {
    use prismo_daw::model::From;
    let Some(path) = plugins::parts() else { return };
    let mut set = Set::default();
    let inst = Instrument::Plugin {
        path: path.to_string_lossy().into_owned(),
        id: "test.parts".into(),
        name: "Parts".into(),
        state: None,
        values: vec![],
    };
    let drums = set.add_track("Drums", inst);
    let mut app = App::new(set, None, false);
    let _ = app.update(Message::SelectTrack(drums));
    let _ = app.update(Message::SetTab(Tab::Devices));
    shot(&app, "outputs-before");
    // One, then the rest.
    let _ = app.update(Message::SplitOut(drums, Some(1)));
    assert!(app.status.contains("Output 3"), "{}", app.status);
    let _ = app.update(Message::SplitOut(drums, None));
    let from: Vec<From> = app.set.tracks.iter().map(|t| t.from).collect();
    assert_eq!(from[1..], [From::Out(drums, 1), From::Out(drums, 0), From::Out(drums, 2)]);
    let _ = app.update(Message::SelectTrack(drums));
    shot(&app, "outputs-after");
    let _ = drive(&mut app, |ui| {
        let _ = ui.click("Play its notes").unwrap();
    });
    let made = app.set.track(app.track.unwrap()).unwrap();
    assert!(made.hears.unwrap().made && app.set.tracks[1].id == made.id);
    shot(&app, "outputs-notes");
    // As an effect, there's room for its name and for the way to its window.
    let kind = prismo_daw::devices::plugin_kind_of(&path.to_string_lossy(), "test.parts");
    let _ = app.update(Message::AddDevice(drums, kind));
    shot(&app, "plugin-effect");
    #[cfg(debug_assertions)]
    assert!(prismo_daw::ui::tips::missing().is_empty(), "{:?}", prismo_daw::ui::tips::missing());
}

/// A sound that's just been picked can be gone on from, one after another, without the menu.
#[test]
fn the_next_sound() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("beat".into()));
    let bass = app.set.tracks[1].id;
    let _ = app.update(Message::ReadyMade(bass));
    drive(&mut app, |ui| assert!(ui.find("Next sound").is_err() && ui.find("Another one").is_ok()));
    let _ = app.update(Message::SetInstrument(bass, "Bass · Round bass".into()));
    assert!(app.status.starts_with("Round bass"), "{}", app.status);
    let label = |a: &App| a.set.tracks[1].instrument.label();
    let mut been = vec![label(&app)];
    for _ in 0..5 {
        drive(&mut app, |ui| {
            assert!(ui.find("Another one").is_err(), "one thing at a time");
            ui.click("Next sound").unwrap();
        });
        assert!(label(&app).starts_with("Bass · ") && !been.contains(&label(&app)), "{}", label(&app));
        been.push(label(&app));
    }
    shot(&app, "next-sound");
    let _ = app.update(Message::Undo);
    assert_eq!(label(&app), been[4]);
    // And from there it's on to one that's not been turned down.
    drive(&mut app, |ui| drop(ui.click("Next sound").unwrap()));
    assert!(!been.contains(&label(&app)), "{}", label(&app));
    // It's the sound that's being tried only till something else is done.
    let _ = app.update(Message::Mute(bass));
    drive(&mut app, |ui| assert!(ui.find("Next sound").is_err() && ui.find("Another one").is_ok()));
    // Asked for, it goes on from whatever there is.
    let now = label(&app);
    let _ = app.update(Message::NextSound);
    assert!(label(&app) != now && !been.contains(&label(&app)));
}

/// A sound that's been changed says so, says it's kept, and can be put back.
#[test]
fn a_changed_sound() {
    use prismo_daw::model::Instrument;
    use prismo_daw::ui::View;
    let kept = "Your changes are kept with this song. Save this sound to use it in others.";
    let own = Instrument::prism(Some("Pluck"));
    for (inst, knob) in
        [(own, "f1_cutoff"), (Instrument::sampler("Grand piano"), "cutoff"), (Instrument::kit(), "level")]
    {
        let mut app = App::new(Set::default(), None, false);
        let _ = app.update(Message::AddTrack(Kind::Instrument, inst));
        let id = app.track.unwrap();
        let _ = app.update(Message::SetView(View::Studio));
        let was = app.set.tracks[0].instrument.clone();
        app.status.clear();
        drive(&mut app, |ui| assert!(ui.find("Put it back").is_err() && ui.find(kept).is_err(), "{knob}"));
        let p = prismo_daw::params::instrument(&was).iter().find(|p| p.id.contains(knob)).expect(knob);
        let _ = app.update(Message::InstParam(id, p.id.to_string(), p.min + (p.max - p.min) * 0.37));
        let _ = app.update(Message::Released);
        app.status.clear();
        drive(&mut app, |ui| assert!(ui.find(kept).is_ok()));
        shot(&app, "studio-changed");
        drive(&mut app, |ui| {
            ui.click("Put it back").unwrap();
        });
        assert_eq!(app.set.tracks[0].instrument, was);
        let _ = app.update(Message::Undo);
        assert_ne!(app.set.tracks[0].instrument, was);
    }
}

#[test]
fn sounds_that_moved() {
    use prismo_daw::model::{AudioPart, Sound};
    let dir = std::env::temp_dir().join(format!("prismo-moved-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("packs/909")).unwrap();
    let file = dir.join("packs/909/kick.wav");
    prismo_daw::pool::write_wav(&file, &vec![0.5; 2 * 4800], 48000).unwrap();
    let mut set = Set::demo();
    let t = set.add_track_of("Kick", prismo_daw::model::Kind::Audio, Instrument::kit());
    let c = set.add_clip(t, 0.0, 4.0).unwrap();
    let id = set.new_id();
    set.sounds.push(Sound { id, name: "kick".into(), path: "/old/disk/909/kick.wav".into() });
    set.clip_mut(c).unwrap().audio = Some(AudioPart { sound: id, ..Default::default() });
    let mut app = App::new(set, None, false);
    let _ = app.update(Message::SoundsLoaded(vec![(id, Err("gone".into()))]));
    assert_eq!(app.lost, ["/old/disk/909/kick.wav"]);
    shot(&app, "lost");
    // It can be put off; and found.
    drive(&mut app, |ui| {
        ui.click("Not now").unwrap();
    });
    let nowhere = |app: &mut App| {
        let mut gone = false;
        drive(app, |ui| gone = ui.find("kick.wav is missing").is_err());
        gone
    };
    assert!(nowhere(&mut app));
    let found = prismo_daw::lost::look(&dir, &app.lost).into_iter().collect();
    let _ = app.update(Message::LostFound(found, true));
    assert_eq!(app.set.sound(id).unwrap().path, file.to_string_lossy());
    assert!(app.status.contains("Found 1 sound"), "{}", app.status);
    let a = prismo_daw::pool::load(&file, 48000.0).unwrap();
    let _ = app.update(Message::SoundsLoaded(vec![(id, Ok(std::sync::Arc::new(a)))]));
    assert!(app.lost.is_empty() && nowhere(&mut app));
    let _ = std::fs::remove_dir_all(&dir);
    // A new song has nothing to do with it.
    let _ = app.update(Message::SoundsLoaded(vec![]));
    app.pool.sounds.clear();
    let _ = app.update(Message::SoundsLoaded(vec![]));
    assert!(!nowhere(&mut app));
    app.set = Set::default();
    assert!(nowhere(&mut app));
}

#[test]
fn prismo_makes_sounds_of_its_own() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SetTab(Tab::Browse));
    let _ = app.update(Message::BrowseShelf("Samples".into()));
    app.library = None;
    app.library_wants = 644;
    shot(&app, "library-offer");
    drive(&mut app, |ui| assert!(ui.find("Make 644 sounds").is_ok()));
    // While they're made: how far it's got, and a way to stop.
    let going = std::sync::Arc::new(prismo_daw::library::Going::default());
    going.of.store(644, std::sync::atomic::Ordering::Relaxed);
    going.done.store(200, std::sync::atomic::Ordering::Relaxed);
    app.library = Some(going.clone());
    let list = std::env::var("LIBRARY").map(|d| prismo_daw::shelf::find(&[(d.into(), 9)])).unwrap_or_default();
    let _ = app.update(Message::BrowseFound(list));
    shot(&app, "library-making");
    drive(&mut app, |ui| {
        assert!(ui.find("Making sounds: 200 of 644").is_ok());
        ui.click("Stop").unwrap();
    });
    assert!(going.stop.load(std::sync::atomic::Ordering::Relaxed));
    let _ = app.update(Message::LibraryMade(Err("no room left".into())));
    assert!(app.library.is_none() && app.status.contains("no room left"));
}

#[test]
fn real_instruments_are_among_the_sounds() {
    let mut app = App::new(Set::demo(), None, false);
    let t = app.set.tracks[0].id;
    let _ = app.update(Message::SetInstrument(t, "Real · Grand piano".into()));
    assert_eq!(app.set.track(t).unwrap().instrument, prismo_daw::model::Instrument::sampler("Grand piano"));
    let _ = app.update(Message::SelectTrack(t));
    let _ = app.update(Message::SetTab(Tab::Devices));
    shot(&app, "real-piano");
    app.panel = true;
    let _ = app.update(Message::SetTab(Tab::Browse));
    let _ = app.update(Message::BrowseShelf("Instruments".into()));
    let _ = app.update(Message::BrowseGroup("Real".into()));
    shot(&app, "real-browse");
    shot(&App::new(Set::default(), None, false), "start-with");
}

/// A knob turns whichever way it's pulled, says how when it's only clicked, and has its menu there
/// to be seen.
#[test]
fn a_knob_explains_itself() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::OpenTrack(app.set.tracks[0].id));
    let was = app.set.clone();
    let knob = Point::new(130.0, 657.0);
    let m = drive(&mut app, |ui| drag(ui, knob, knob));
    assert!(matches!(m[..], [Message::KnobStill]), "{m:?}");
    assert!(app.set == was && app.status.contains("drag"), "{}", app.status);
    let at = |app: &App| app.set.tracks[0].instrument.at("f1_cutoff", 0.0);
    let start = at(&app);
    assert!(start > 0.0);
    for (x, y, more) in [(20.0, 0.0, true), (-20.0, 0.0, false), (0.0, -20.0, true), (0.0, 20.0, false)] {
        drive(&mut app, |ui| drag(ui, knob, Point::new(knob.x + x, knob.y + y)));
        assert!(app.set != was, "{x},{y}");
        assert_eq!(at(&app) > start, more, "{x},{y}");
        let _ = app.update(Message::Undo);
        assert_eq!(app.set.tracks, was.tracks, "one step");
    }
    let dots = Point::new(knob.x + 24.0, knob.y - 16.0);
    let m = drive(&mut app, |ui| {
        ui.point_at(dots);
        click(ui, dots)
    });
    assert!(m.iter().any(|m| matches!(m, Message::KnobMenu(..))), "{m:?}");
    shot(&app, "knob-dots");
}

/// A knob on a sound's first page is heard when it's turned: what it needs comes on with it, and
/// goes again with it.
#[test]
fn no_knob_is_silent() {
    for (sound, id, to, with, on) in [
        (prismo_daw::model::Instrument::sampler("Marimba"), "cutoff", 900.0, "filter", 1.0),
        (prismo_daw::model::Instrument::prism(None), "a_detune", 40.0, "a_unison", 2.0),
    ] {
        let mut app = App::new(Set::default(), None, false);
        let _ = app.update(Message::AddTrack(Kind::Instrument, sound));
        let was = app.set.clone();
        let t = app.set.tracks[0].id;
        let at = |app: &App, id: &str| app.set.track(t).unwrap().instrument.at(id, 0.0);
        let rest = if id == "cutoff" { 20000.0 } else { 15.0 };
        // Put where it is, nothing's asked for.
        let _ = app.update(Message::InstParam(t, id.into(), rest));
        let _ = app.update(Message::Released);
        assert!(at(&app, with) < 1.5 && at(&app, with) == was.track(t).unwrap().instrument.at(with, 0.0));
        let _ = app.update(Message::InstParam(t, id.into(), to));
        let _ = app.update(Message::Released);
        assert_eq!((at(&app, id), at(&app, with)), (to, on));
        assert!(app.status.contains("now"), "{}", app.status);
        let _ = app.update(Message::Undo);
        assert_eq!(at(&app, with), was.track(t).unwrap().instrument.at(with, 0.0), "one step");
    }
}

/// A blank synth's knobs say what they're waiting for.
#[test]
fn a_blank_synth_says_where_to_start() {
    let mut app = App::new(Set::default(), None, false);
    let blank = prismo_daw::model::Instrument::own("Four tones, to build on").unwrap();
    let _ = app.update(Message::AddTrack(Kind::Instrument, blank));
    let t = app.set.tracks[0].id;
    for (id, v, word) in [("bright", 1.5, "Metal"), ("t2_ratio", 3.0, "Metal"), ("env_decay", 90.0, "Hold")] {
        app.status.clear();
        let _ = app.update(Message::InstParam(t, id.into(), v));
        assert!(app.status.contains(word), "{id}: {}", app.status);
    }
    // Heard for itself, the second tone's pitch is.
    let _ = app.update(Message::InstParam(t, "t2_heard".into(), 0.5));
    app.status.clear();
    let _ = app.update(Message::InstParam(t, "t2_ratio".into(), 4.0));
    assert_eq!(app.status, "");
    let _ = app.update(Message::InstParam(t, "t2_heard".into(), 0.0));
    let _ = app.update(Message::InstParam(t, "2>1".into(), 0.5));
    let _ = app.update(Message::InstParam(t, "env_sustain".into(), 0.3));
    app.status.clear();
    for (id, v) in [("bright", 1.2), ("t2_ratio", 2.0), ("env_decay", 120.0)] {
        let _ = app.update(Message::InstParam(t, id.into(), v));
        assert_eq!(app.status, "", "{id}");
    }
}

/// Having a knob move by itself says so, shows it on the knob, and is in plain words.
#[test]
fn a_knob_that_moves_by_itself_says_so() {
    let mut app = App::new(Set::demo(), None, false);
    let t = app.set.tracks[0].id;
    let _ = app.update(Message::OpenTrack(t));
    let cut = prismo_daw::model::Target::Instrument { id: "f1_cutoff".into() };
    let _ = app.update(Message::ModRoute(t, cut));
    assert!(app.status.starts_with("Brightness moves by itself"), "{}", app.status);
    shot(&app, "moves-itself");
    drive(&mut app, |ui| {
        for w in ["Motion", "Motion 1", "What it moves, and how far"] {
            ui.find(w).unwrap_or_else(|_| panic!("no {w}"));
        }
        for w in ["LFO 1", "Sine", "Phase"] {
            assert!(ui.find(w).is_err(), "{w}");
        }
    });
}

/// A control that follows a line says so when it's turned by hand, and the line can be seen.
#[test]
fn a_drawn_control_says_why_it_wont_turn() {
    use prismo_daw::model::Target;
    let mut app = App::new(Set::demo(), None, false);
    let last = app.set.tracks.iter().rposition(|t| t.kind == Kind::Instrument).unwrap();
    let t = app.set.tracks[last].id;
    let _ = app.update(Message::Volume(t, -8.0));
    let _ = app.update(Message::Released);
    assert!(!app.status.contains("line"), "{}", app.status);
    let _ = app.update(Message::Automate(t, Target::Volume));
    assert!(app.status.contains("draw a line"), "{}", app.status);
    let _ = app.update(Message::AddPoint { track: t, target: Target::Volume, beat: 1.0, value: -20.0 });
    let _ = app.update(Message::Volume(t, -3.0));
    let _ = app.update(Message::Released);
    assert!(app.status.starts_with("Volume follows its line"), "{}", app.status);
    shot(&app, "follows-line");
    // Let go of, it turns.
    drive(&mut app, |ui| {
        ui.click("On").unwrap();
    });
    app.status.clear();
    let _ = app.update(Message::Volume(t, -5.0));
    assert_eq!(app.status, "");
}

/// A synth's effects have knobs called what they are, and what moves what is a line each.
#[test]
fn a_synths_insides_are_named() {
    use prismo_daw::ui::Tab;
    let mut app = App::new(Set::demo(), None, false);
    let t = app.set.tracks[0].id;
    let _ = app.update(Message::SelectTrack(t));
    let _ = app.update(Message::SetTab(Tab::Devices));
    let at = |app: &App, id: &str| app.set.tracks[0].instrument.at(id, -1.0);
    // An effect that's off shows only what it could be.
    let free = (1..=12).find(|n| at(&app, &format!("fx{n}_type")) <= 0.0).unwrap();
    let _ = app.update(Message::InstGroup(format!("Effect {free}")));
    let said = |app: &App| prismo_daw::ui::tips::plain_group(&app.set.tracks[0].instrument, &format!("Effect {free}"));
    assert_eq!(said(&app), format!("Effect {free} (off)"));
    let was = app.set.clone();
    let _ = app.update(Message::Once(Box::new(Message::InstParam(t, format!("fx{free}_type"), 2.0))));
    assert_eq!(said(&app), format!("Effect {free}: Delay"));
    shot(&app, "inside-effect");
    let first = |app: &App| prismo_daw::devices::instead_inside(&app.set.tracks[0].instrument, &format!("fx{free}_a"));
    assert_eq!(first(&app).as_deref(), Some("1/8D"));
    // It starts where a delay does, and is one step to undo.
    assert!(
        (at(&app, &format!("fx{free}_d")) - 0.35).abs() < 0.01
            || (at(&app, &format!("fx{free}_c")) - 0.35).abs() < 0.01
    );
    let to = prismo_daw::model::Target::Instrument { id: format!("fx{free}_a") };
    assert_eq!(timeline::target_name(&app.set, t, &to), "Delay · Time left");
    let _ = app.update(Message::Undo);
    assert_eq!(app.set, was);
    // Moved by something: some, rather than none; and gone, it's all gone.
    let _ = app.update(Message::InstGroup("Modulation".into()));
    let n = (1..=64).find(|n| at(&app, &format!("mod{n}_source")) <= 0.0).unwrap();
    let once = |id: String, v: f32| Message::Once(Box::new(Message::InstParam(t, id, v)));
    let _ = app.update(once(format!("mod{n}_source"), 4.0));
    let _ = app.update(once(format!("mod{n}_dest"), 17.0));
    assert!(at(&app, &format!("mod{n}_amount")) > 0.2);
    shot(&app, "what-moves-what");
    let _ = app.update(once(format!("mod{n}_source"), 0.0));
    assert!(at(&app, &format!("mod{n}_amount")) == 0.0 && at(&app, &format!("mod{n}_dest")) == 0.0);
}

/// The drum grid has the main drums, at a size to click; the rest come when asked for, or once used.
#[test]
fn the_main_drums_first() {
    let mut app = App::new(Set::demo(), None, false);
    let drums = app.set.tracks[2].clips[0].id;
    let _ = app.update(Message::OpenClip(drums));
    shot(&app, "main-drums");
    // The second row's the snare's, and nowhere near as thin as with all sixteen.
    let at = |app: &App, row: usize, of: usize| {
        let _ = app;
        let tall = ((SIZE.height - 28.0 - 32.0 - (PANEL_TOP + 35.0 + 16.0)) / of as f32).min(32.0);
        assert!(tall > 15.0 || of == 16, "{tall}");
        Point::new(10.0 + 110.0 + 20.0, PANEL_TOP + 35.0 + 16.0 + tall * (row as f32 + 0.5))
    };
    let key = |m: &[Message]| match m {
        [Message::GridPaint { key, .. }, ..] => *key,
        m => panic!("{m:?}"),
    };
    let m = drive(&mut app, |ui| click(ui, at(&App::new(Set::demo(), None, false), 1, 8)));
    assert_eq!(key(&m), 38, "the snare");
    drive(&mut app, |ui| {
        ui.click("All 16 drums").unwrap();
    });
    assert!(app.all_drums);
    shot(&app, "all-drums");
    // One that's been used stays, with the others put away, and while it's being taken out again.
    let rim = 37;
    let _ = app.update(Message::GridPaint { key: rim, from: 0.0, to: 0.0, step: 0.25, on: true });
    let _ = app.update(Message::AllDrums(false));
    drive(&mut app, |ui| assert!(ui.find("All 16 drums").is_ok()));
    let m = drive(&mut app, |ui| click(ui, at(&App::new(Set::demo(), None, false), 1, 9)));
    assert_eq!(key(&m), rim);
    let m = drive(&mut app, |ui| click(ui, at(&App::new(Set::demo(), None, false), 1, 9)));
    assert_eq!(key(&m), rim, "still there");
}

/// Prismo Instruments: among the sounds, with their own controls, and a vocoder that asks whose voice it has.
#[test]
fn prismo_instruments_are_sounds_like_any_other() {
    let mut app = App::new(Set::demo(), None, false);
    let (pad, bass) = (app.set.tracks[0].id, app.set.tracks[1].id);
    let _ = app.update(Message::SetTab(Tab::Browse));
    drive(&mut app, |ui| {
        ui.click("Instruments").unwrap();
    });
    drive(&mut app, |ui| {
        ui.click("Strings").unwrap();
    });
    assert_eq!(app.can_hear().len(), 12, "each of the four, and its two sounds");
    drive(&mut app, |_| {});
    shot(&app, "browse-strings");
    let _ = app.update(Message::SetInstrument(pad, "Strings · Harp: Elven court".into()));
    assert_eq!(app.set.tracks[0].instrument, Instrument::model("harp", Some("Elven court")));
    let _ = app.update(Message::OpenTrack(pad));
    shot(&app, "sound-harp");
    let _ = app.update(Message::SetInstrument(pad, "Synth · Vocoder".into()));
    shot(&app, "sound-vocoder");
    drive(&mut app, |ui| {
        ui.find("Speaks with").expect("somewhere to choose its voice");
    });
    let _ = app.update(Message::SpeaksWith(pad, Some(bass)));
    assert_eq!(app.set.tracks[0].instrument.voice(), Some(bass));
    let _ = app.update(Message::Undo);
    assert_eq!(app.set.tracks[0].instrument.voice(), None);
}

/// The song that comes with it, made of them, opens with all it needs.
#[test]
fn the_village_fair() {
    let text = include_str!("../../examples/village-fair.prismo");
    let set = Set::from_json(text).unwrap();
    for t in set.tracks.iter().filter(|t| !t.clips.is_empty()) {
        let Instrument::Model { model, sound: Some(s), .. } = &t.instrument else { panic!("{}", t.name) };
        assert!(prismo_daw::models::sound(model, s).is_some(), "{}", t.name);
    }
    shot(&App::new(set, None, false), "village-fair");
}

/// Sound files of one's own in a drone: each goes to a layer that's silent, and they stay with the song.
#[test]
fn recordings_in_a_drone() {
    use prismo_daw::models::layer_plays;
    use prismo_daw::ui::drone::DroneDo;
    let dir = std::env::temp_dir().join(format!("prismo-ui-drone-{}", std::process::id()));
    let mut app = App::new(Set::demo(), Some(dir.join("song.json")), false);
    let hum = |hz: f32| {
        let wave = |i: i32| (i as f32 / 48000.0 * hz * std::f32::consts::TAU).sin() * 0.05;
        let sound: Vec<f32> = (0..48000).flat_map(|i| [wave(i); 2]).collect();
        Ok(std::sync::Arc::new(prismo_daw::pool::Audio::new(sound)))
    };
    let id = app.set.tracks[0].id;
    let label = Instrument::model("drone", None).label();
    let _ = app.update(Message::SetInstrument(id, label));
    let _ = app.update(Message::SetTab(Tab::Devices));
    let given = |app: &App| app.set.track(id).unwrap().instrument.given().0.to_vec();
    let _ = drive(&mut app, |ui| assert!(ui.find("Add a recording…").is_ok()));
    // The first two layers are its own, so it's the third.
    let _ = app.update(Message::Drone(id, DroneDo::Read(None, "Rain on tin".into(), hum(220.0))));
    let g = given(&app);
    assert_eq!((g.len(), g[0].n, g[0].note.round()), (1, 1, 57.0));
    assert!(app.status.starts_with("Layer 3 plays Rain on tin"), "{}", app.status);
    let inst = |app: &App| app.set.track(id).unwrap().instrument.clone();
    let plays = |app: &App| (1..=4).map(|l| layer_plays(&inst(app), l)).collect::<Vec<_>>();
    assert_eq!(plays(&app), [None, None, Some(1), None]);
    let _ = app.update(Message::Drone(id, DroneDo::Read(None, "Bell C5".into(), hum(523.25))));
    let _ = app.update(Message::Drone(id, DroneDo::Read(None, "Third".into(), hum(300.0))));
    assert!(app.status.contains("Every layer's in use"), "{}", app.status);
    let notes: Vec<_> = given(&app).iter().map(|g| (g.n, g.note.round())).collect();
    assert_eq!(notes, [(1, 57.0), (2, 72.0), (3, 62.0)]);
    shot(&app, "drone-recordings");
    assert_eq!(prismo_daw::ui::tips::missing(), Vec::<String>::new());
    // Another note, and back again; one that can't be read changes nothing.
    let _ = app.update(Message::Drone(id, DroneDo::Note(2, 60)));
    assert_eq!(given(&app)[1].note.round(), 60.0);
    let _ = app.update(Message::Undo);
    assert_eq!(given(&app)[1].note.round(), 72.0);
    let _ = app.update(Message::Drone(id, DroneDo::Read(None, "Bad".into(), Err("it isn't a sound file".into()))));
    assert!(given(&app).len() == 3 && app.status.contains("Bad"));
    // As code, as a file, and from a folder that's moved, it's the same.
    let i = inst(&app);
    let mut back = prismo_daw::ui::instrument_from(&prismo_daw::ui::written(&i)).unwrap();
    *back.values_mut() = i.values().to_vec();
    assert_eq!(back, i);
    assert_eq!(Set::from_json(&app.set.to_json()).unwrap().track(id).unwrap().instrument, i);
    let to = dir.join("new/Recordings");
    std::fs::create_dir_all(dir.join("new")).unwrap();
    std::fs::rename(dir.join("Recordings"), &to).unwrap();
    let mut s = app.set.clone();
    assert_eq!(prismo_daw::mine::locate(&mut s, &dir).len(), 1);
    assert!(prismo_daw::mine::locate(&mut s, &dir.join("new")).is_empty());
    assert!(s.track(id).unwrap().instrument.files().iter().all(|f| std::path::Path::new(f).starts_with(&to)));
    // Taken out, its layer's off.
    let _ = app.update(Message::Drone(id, DroneDo::Take(1)));
    assert_eq!((given(&app).len(), layer_plays(&inst(&app), 3)), (2, None));
    let _ = std::fs::remove_dir_all(&dir);
}
