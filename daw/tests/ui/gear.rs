// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Setup, and what's plugged in: keyboards, boxes, and other computers.

use super::*;

#[test]
fn bluetooth_says_what_to_do() {
    use prismo_daw::bluetooth::{Found, Say, State};
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SetTab(Tab::Setup));
    let sees = |app: &App, words: &str| Simulator::with_size(settings(), SIZE, app.view()).find(words).is_ok();
    let keys = Found { id: "x".into(), name: "KeyStep Air".into() };
    let n = keys.name.clone();
    let states = [
        (State::Idle, "Find a Bluetooth keyboard"),
        (State::Looking, "Looking…"),
        (State::Connecting(n.clone()), "Cancel"),
        (State::On(n.clone()), "Disconnect"),
        (State::Waiting(n), "Find another"),
        (State::Off, "Bluetooth is off"),
        (State::NotAllowed, "Try again"),
        (State::NoRadio, "Try again"),
        (State::NotInApp, "Only in the Prismo app"),
    ];
    for (i, (s, words)) in states.into_iter().enumerate() {
        app.bluetooth_said(Say::State(s));
        shot(&app, &format!("bluetooth-{i}"));
        assert!(sees(&app, words), "{words}");
    }
    app.bluetooth_said(Say::State(State::Looking));
    app.bluetooth_said(Say::Found(vec![keys]));
    shot(&app, "bluetooth-found");
    assert!(sees(&app, "KeyStep Air"));
    assert_eq!(prismo_daw::ui::tips::missing(), Vec::<String>::new());
}

#[test]
fn gear_outside_the_computer() {
    use prismo_daw::model::From;
    use prismo_daw::ui::GearDo;
    let _port = prismo_daw::gear::pretend("Little Synth");
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SetTab(Tab::Setup));
    shot(&app, "gear-none");
    let _ = app.update(Message::MidiRefresh);
    assert_eq!(app.wires.gear, ["Little Synth"]);
    shot(&app, "gear-setup");
    let _ = drive(&mut app, |ui| {
        let _ = ui.click("Play it from a track").unwrap();
    });
    let t = app.track.unwrap();
    assert_eq!(app.set.track(t).unwrap().sound(), "My gear · Little Synth");
    let _ = app.update(Message::SetTab(Tab::Devices));
    shot(&app, "gear-track");
    let _ = app.update(Message::Gear(t, GearDo::Channel(9)));
    let _ = app.update(Message::Gear(t, GearDo::Program(Some(4))));
    let _ = app.update(Message::Gear(t, GearDo::Hear(Some(From::Main))));
    assert!(app.status.contains("Line it up"), "{}", app.status);
    shot(&app, "gear-back");
    let inst = app.set.track(t).unwrap().instrument.clone();
    assert!(matches!(inst, Instrument::Gear { channel: 9, program: Some(4), hear: Some(From::Main), .. }));
    let again = prismo_daw::ui::instrument_from(&prismo_daw::ui::written(&inst)).unwrap();
    assert_eq!(again, inst);
    let _ = drive(&mut app, |ui| {
        let _ = ui.click("Record it").unwrap();
    });
    let r = app.set.track(app.track.unwrap()).unwrap();
    assert_eq!((r.kind, r.from, r.arm), (Kind::Audio, From::Track(t), true));
    // The export says it isn't in it, once it has something to play.
    let _ = app.update(Message::CreateClip { track: t, start: 0.0 });
    let _ = app.update(Message::ExportOpen);
    drive(&mut app, |ui| {
        assert!(ui.find("Cancel").is_ok());
    });
    shot(&app, "gear-export");
    #[cfg(debug_assertions)]
    assert!(prismo_daw::ui::tips::missing().is_empty(), "{:?}", prismo_daw::ui::tips::missing());
}

#[test]
fn a_box_outside() {
    let mut app = App::new(Set::demo(), None, false);
    let bass = app.set.tracks[1].id;
    let _ = app.update(Message::SelectTrack(bass));
    let _ = app.update(Message::SetTab(Tab::Devices));
    let _ = app.update(Message::AddDevice(bass, "outside".into()));
    let _ = drive(&mut app, |ui| {
        let _ = ui.click("Line it up").unwrap();
    });
    assert!(app.status.contains("Setup"), "there's no sound card to line it up with: {}", app.status);
    shot(&app, "box-outside");
    #[cfg(debug_assertions)]
    assert!(prismo_daw::ui::tips::missing().is_empty(), "{:?}", prismo_daw::ui::tips::missing());
}

#[test]
fn in_time_with_others() {
    use prismo_daw::ui::With;
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SetTab(Tab::Setup));
    shot(&app, "together-alone");
    let _ = app.update(Message::KeepTime(With::Beat("Drum box".into())));
    assert!(app.status.contains("Drum box"), "{}", app.status);
    let c = prismo_daw::together::hear;
    // It starts: so does the song, at its pace.
    let each = std::time::Duration::from_secs_f64(60.0 / 140.0 / 24.0);
    c("Drum box", &[0xfa]);
    let began = std::time::Instant::now();
    for k in 0..30u32 {
        std::thread::sleep((began + each * k).saturating_duration_since(std::time::Instant::now()));
        c("Drum box", &[0xf8]);
    }
    let _ = app.update(Message::Tick);
    assert!((app.set.tempo - 140.0).abs() < 4.0, "{}", app.set.tempo);
    shot(&app, "together-beat");
    let _ = app.update(Message::KeepTime(With::Link));
    if app.with == With::Link {
        shot(&app, "together-link");
        let _ = drive(&mut app, |ui| {
            let _ = ui.click("Link").unwrap();
        });
        assert_eq!(app.with, With::Alone);
    }
    #[cfg(debug_assertions)]
    assert!(prismo_daw::ui::tips::missing().is_empty(), "{:?}", prismo_daw::ui::tips::missing());
}

#[test]
fn a_controller_just_works() {
    use prismo_daw::surface::{Kind, place};
    // A Launchpad, pressed and watched.
    let lights = prismo_daw::gear::pretend("Launchpad X LPX MIDI In");
    let (press, from) = std::sync::mpsc::channel();
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::GridFromSong);
    let _ = app.update(Message::SetView(View::Clips));
    app.wires.ports = vec!["Launchpad X LPX MIDI Out".into(), "Some box".into()];
    app.decks.plug("Launchpad X LPX MIDI Out", Kind::Launchpad(0x0c), from, None);
    let _ = app.update(Message::Tick);
    let sent: Vec<Vec<u8>> = lights.try_iter().map(|x| x.1).collect();
    assert_eq!(sent[0], [0xf0, 0, 0x20, 0x29, 2, 0x0c, 0x0e, 1, 0xf7], "told a program's here");
    // The first track's first clip is lit in its colour, and an empty square isn't.
    let led = |n: u8| sent.iter().rev().find(|m| m.len() == 13 && m[8] == n).map(|m| [m[9], m[10], m[11]]).unwrap();
    assert!(led(81).iter().any(|x| *x > 10) && led(11) == [0, 0, 0], "{:?}", led(81));
    // Its arrows move what it shows.
    press.send([0xb0, 94, 127]).unwrap();
    let _ = app.update(Message::Tick);
    shot(&app, "controller-grid");
    let _ = app.update(Message::SetTab(Tab::Setup));
    shot(&app, "controller-setup");

    // A fader box: a hand on it moves the track, and the track moves it.
    let motors = prismo_daw::gear::pretend("X-Touch INT");
    let (hand, from) = std::sync::mpsc::channel();
    app.decks.plug("X-Touch INT", Kind::Mackie, from, None);
    let first = app.set.tracks[0].id;
    hand.send([0x90, 104, 127]).unwrap();
    hand.send([0xe0, 0, 0x40]).unwrap();
    hand.send([0x90, 16, 127]).unwrap();
    let _ = app.update(Message::Tick);
    let t = app.set.track(first).unwrap();
    assert!((place(t.volume) - 0.5).abs() < 0.01 && t.mute, "{}", t.volume);
    motors.try_iter().for_each(drop);
    hand.send([0x90, 104, 0]).unwrap();
    let _ = app.update(Message::Volume(first, 0.0));
    std::thread::sleep(std::time::Duration::from_millis(50));
    let _ = app.update(Message::Tick);
    let sent: Vec<Vec<u8>> = motors.try_iter().map(|x| x.1).collect();
    let v = (place(0.0) * 16383.0).round() as u16;
    assert!(sent.contains(&vec![0xe0, (v & 127) as u8, (v >> 7) as u8]), "{sent:?}");

    // A keyboard's knobs turn the sound's main controls, from where they are.
    let (turn, from) = std::sync::mpsc::channel();
    let Some(Kind::Knobs(at)) = prismo_daw::surface::known("MPK mini 3") else { panic!() };
    app.decks.plug("MPK mini 3", Kind::Knobs(at), from, None);
    let _ = app.update(Message::SelectTrack(first));
    let was = app.set.track(first).unwrap().instrument.clone();
    turn.send([0xb0, at[0], 0]).unwrap();
    let _ = app.update(Message::Tick);
    turn.send([0xb0, at[0], 127]).unwrap();
    let _ = app.update(Message::Tick);
    let now = &app.set.track(first).unwrap().instrument;
    let spec = prismo_daw::params::main(now).iter().find(|p| p.choices.is_empty()).unwrap();
    assert_ne!(&was, now);
    assert_eq!(now.value(&spec.id), Some(spec.max));
    // Let go of, the Launchpad's itself again.
    lights.try_iter().for_each(drop);
    app.decks.open.clear();
    assert_eq!(lights.try_iter().last().unwrap().1, [0xf0, 0, 0x20, 0x29, 2, 0x0c, 0x0e, 0, 0xf7]);
    #[cfg(debug_assertions)]
    assert!(prismo_daw::ui::tips::missing().is_empty(), "{:?}", prismo_daw::ui::tips::missing());
}

#[test]
fn setup_shows_what_matters() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SetTab(Tab::Setup));
    let there = |app: &mut App, s: &'static str| {
        let mut yes = false;
        drive(app, |ui| yes = ui.find(s).is_ok());
        yes
    };
    for s in ["Buffer", "Sample rate", "Computer", "Knobs", "Keep time with", "If one crashes"] {
        assert!(!there(&mut app, s), "{s}");
    }
    drive(&mut app, |ui| {
        ui.click("More settings").unwrap();
    });
    shot(&app, "setup-more");
    for s in ["Buffer", "Sample rate", "Computer", "Knobs", "Keep time with", "If one crashes"] {
        assert!(there(&mut app, s), "{s}");
    }
    // One that's been changed stays in sight.
    let _ = app.update(Message::MoreSetup(false));
    app.audio_setup.buffer = Some(512);
    assert!(there(&mut app, "Buffer") && !there(&mut app, "Sample rate"));
}

/// What's still being tried isn't offered anywhere until it's switched on.
#[test]
fn early_features_wait_to_be_asked_for() {
    use prismo_daw::ui::early::Early;
    let mut app = App::new(Set::demo(), None, false);
    let there = |app: &mut App, s: &'static str| {
        let mut yes = false;
        drive(app, |ui| yes = ui.find(s).is_ok());
        yes
    };
    let film = |app: &mut App| {
        let _ = app.update(Message::MoreTracks(true));
        there(app, "Film\u{2026}")
    };
    let _ = app.update(Message::SetTab(Tab::Setup));
    assert!(!there(&mut app, "Early features") && !film(&mut app));
    let _ = app.update(Message::MoreSetup(true));
    shot(&app, "early");
    for e in Early::ALL {
        assert!(!app.early.has(e) && there(&mut app, e.name()), "{e:?}");
        let _ = app.update(Message::Early(e, true));
        assert!(app.early.has(e));
    }
    assert!(film(&mut app));
    let _ = app.update(Message::Early(Early::Film, false));
    assert!(!film(&mut app));
}
