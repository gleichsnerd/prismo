// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The mixer, and effects.

use super::*;

#[test]
fn devices_and_the_mixer() {
    let mut app = App::new(Set::demo(), None, false);
    let pad = app.set.tracks[0].id;
    let bass = app.set.tracks[1].id;
    let drums = app.set.tracks[2].id;
    let _ = app.update(Message::SelectTrack(bass));
    for d in ["Parametric EQ", "Compressor", "Delay"] {
        let _ = app.update(Message::AddDevice(bass, d.into()));
    }
    let comp = app.set.track(bass).unwrap().devices[1].id;
    let _ = app.update(Message::Sidechain(comp, "Drums".into()));
    assert_eq!(app.set.track(bass).unwrap().devices[1].sidechain, Some(drums));
    let eq = app.set.track(bass).unwrap().devices[0].id;
    let _ = app.update(Message::DeviceParam(eq, 7, 9.0));
    let _ = app.update(Message::Released);
    shot(&app, "devices");
    // An LFO on the delay's mix and the bass's volume.
    let delay = app.set.track(bass).unwrap().devices[2].id;
    let _ = app.update(Message::ModRoute(bass, Target::Device { device: delay, param: 0 }));
    let _ = app.update(Message::ModRoute(bass, Target::Volume));
    let m = &app.set.track(bass).unwrap().mods;
    assert_eq!((m.len(), m[0].routes.len()), (1, 2));
    let _ = app.update(Message::AddMod(bass, true));
    assert_eq!(app.set.track(bass).unwrap().mods.len(), 2);
    let lfo = app.set.track(bass).unwrap().mods[0].id;
    let _ = app.update(Message::ModSelect(lfo));
    let _ = app.update(Message::ModWave(bass, lfo, prismo_daw::model::Wave::Triangle));
    shot(&app, "modulators");
    let _ = app.update(Message::AddModOf(bass, "Steps".into()));
    shot(&app, "modulator-steps");
    let _ = app.update(Message::AddModOf(bass, "Wish".into()));
    let w = app.set.track(bass).unwrap().mods.last().unwrap().id;
    let _ = app.update(Message::ModExpr(bass, w, "x * 2 - 1".into()));
    match &app.set.track(bass).unwrap().mods.last().unwrap().source {
        prismo_daw::model::Source::Wish { table, .. } => assert!((table[0] + 1.0).abs() < 1e-6 && table.len() == 256),
        _ => panic!(),
    }
    shot(&app, "modulator-wish");
    // MIDI learn: move the pad's fader, then CC 21; the knob then moves it.
    let _ = app.update(Message::Learn);
    let _ = app.update(Message::Volume(pad, -3.0));
    let _ = app.update(Message::Released);
    let _ = app.update(Message::MidiIn([0xb0, 21, 64]));
    assert_eq!(app.set.mappings.len(), 1);
    let _ = app.update(Message::MidiIn([0xb0, 21, 0]));
    assert_eq!(app.set.track(pad).unwrap().volume, -60.0);
    let _ = app.update(Message::MidiIn([0xb0, 21, 127]));
    assert!((app.set.track(pad).unwrap().volume - 6.0).abs() < 1e-4);
    let _ = app.update(Message::SetTab(Tab::Setup));
    shot(&app, "setup");
    let _ = app.update(Message::Bounce);
    let _ = app.update(Message::ExportFormat("FLAC 24-bit".into()));
    let _ = app.update(Message::ExportLufs("-14 LUFS (streaming)".into()));
    let o = app.export.unwrap();
    assert_eq!((o.format, o.lufs), (prismo_daw::export::Format::Flac24, Some(-14.0)));
    shot(&app, "export");
    let _ = app.update(Message::ExportClose);
    let _ = app.update(Message::SetTab(Tab::History));
    shot(&app, "history");
    let _ = app.update(Message::SetTab(Tab::Browse));
    let _ = app.update(Message::BrowseQuery("glass".into()));
    shot(&app, "browse");
    let n = app.set.tracks.len();
    let _ = app.update(Message::UseInstrument("Prism · Glass pad".into(), true));
    assert_eq!(app.set.tracks.len(), n + 1);
    let _ = app.update(Message::Undo);
    let _ = app.update(Message::Paper(true));
    shot(&app, "paper");
    let _ = app.update(Message::Paper(false));
    let _ = app.update(Message::AddTrack(Kind::Return, Instrument::kit()));
    let _ = app.update(Message::AddSend(pad, "Reverb".into()));
    assert_eq!(app.set.track(pad).unwrap().sends.len(), 1);
    let _ = app.update(Message::SetView(View::Mixer));
    shot(&app, "mixer");
    // The stage: X/Y on the pad's volume and pan.
    let _ = app.update(Message::SelectTrack(pad));
    let _ = app.update(Message::AddMarker(0.0));
    let _ = app.update(Message::SetView(View::Stage));
    let _ = app.update(Message::XyTarget(false, "Pan".into()));
    let _ = app.update(Message::XyTarget(true, "Volume".into()));
    let _ = app.update(Message::XyMove(1.0, 0.0));
    let _ = app.update(Message::Released);
    let t = app.set.track(pad).unwrap();
    assert_eq!((t.pan, t.volume), (1.0, -60.0));
    let _ = app.update(Message::XyMove(0.25, 0.75));
    let _ = app.update(Message::Released);
    shot(&app, "stage");
    let _ = app.update(Message::SetView(View::Score));
    shot(&app, "score");
    let _ = app.update(Message::Help(Some(1)));
    shot(&app, "help-tour");
    let _ = app.update(Message::Help(Some(3)));
    shot(&app, "help-song");
    let _ = app.update(Message::Help(Some(prismo_daw::ui::help::TOUR.len())));
    shot(&app, "help-wish");
    let _ = app.update(Message::Help(Some(prismo_daw::ui::help::REFERENCE)));
    shot(&app, "help-reference");
    let _ = app.update(Message::Help(None));
    let _ = app.update(Message::SetView(View::Mixer));
    let _ = app.update(Message::SetTab(Tab::Song));
    let _ = app.update(Message::AddTempo);
    let _ = app.update(Message::AddMarker(16.0));
    shot(&app, "song");
    let _ = app.update(Message::SetTab(Tab::Script));
    let _ = app.update(Message::ScriptRun);
    let _ = app.update(Message::ReplInput("host.tracks()".into()));
    let _ = app.update(Message::ReplRun);
    assert!(app.script_log.iter().any(|l| l.to_string().contains("Pad")), "{:?}", app.script_log);
    let before = app.set.tracks.iter().map(|t| t.clips.len()).sum::<usize>();
    let _ = app.update(Message::ScriptBake);
    assert!(app.set.tracks.iter().map(|t| t.clips.len()).sum::<usize>() > before, "{:?}", app.script_log);
    shot(&app, "wish");
    let _ = app.update(Message::OpenPalette);
    let _ = app.update(Message::PaletteQuery("add re".into()));
    shot(&app, "palette");
    let n = app.set.tracks.len();
    let _ = app.update(Message::PaletteRun(0));
    assert!(app.set.tracks.len() == n + 1 || app.set.track(bass).unwrap().devices.len() == 4);
    let n2 = app.set.tracks.len();
    let _ = app.update(Message::ShowHome);
    shot(&app, "home");
    go_on(&mut app, Message::Template("band".into()));
    assert!(
        !app.home && app.set.tracks.iter().filter(|t| t.kind == Kind::Audio).count() == 4 && app.set.tracks.len() != n2
    );
}

#[test]
fn effects_are_a_click_away() {
    let mut app = App::new(Set::demo(), None, false);
    let bass = app.set.tracks[1].id;
    let _ = app.update(Message::OpenTrack(bass));
    drive(&mut app, |ui| {
        ui.click("Delay").unwrap();
    });
    assert_eq!(app.set.tracks[1].devices[0].kind, "delay");
    shot(&app, "sound-effect");
    // The times come from the note while it keeps in time with the song.
    let says = |app: &App| prismo_daw::devices::instead(&app.set.tracks[1].devices[0], 1);
    let delay = app.set.tracks[1].devices[0].id;
    assert_eq!(says(&app).as_deref(), Some("1/8D"));
    let _ = app.update(Message::DeviceParam(delay, 6, 0.0));
    assert_eq!(says(&app), None);
    for kind in ["distortion", "comp", "utility"] {
        let _ = app.update(Message::AddDevice(bass, kind.into()));
        shot(&app, &format!("sound-effect-{kind}"));
    }
    // By what it does, for someone who doesn't know what it's called.
    let found = |q: &str| prismo_daw::ui::palette::matches(&app, q).into_iter().map(|m| m.0).collect::<Vec<_>>();
    assert!(found("echo")[0].starts_with("Add Delay"), "{:?}", found("echo"));
    assert!(found("louder").iter().any(|n| n.starts_with("Add Limiter")), "{:?}", found("louder"));
}

#[test]
fn note_effects_have_cards() {
    use prismo_daw::notefx::Does;
    let mut app = App::new(Set::demo(), None, false);
    let t = app.set.tracks[0].id;
    let _ = app.update(Message::SelectTrack(t));
    let _ = app.update(Message::SetTab(Tab::Devices));
    drive(&mut app, |ui| {
        ui.click("Arpeggiator").unwrap();
    });
    assert!(matches!(app.set.tracks[0].note_fx[0].does, Does::Arp { .. }));
    for does in Does::all().into_iter().skip(1) {
        let _ = app.update(Message::AddNoteFx(t, does));
    }
    assert_eq!(app.set.tracks[0].note_fx.len(), 7);
    shot(&app, "notefx");
    drive(&mut app, |ui| {
        ui.click("Remove").unwrap();
    });
    assert_eq!(app.set.tracks[0].note_fx.len(), 6);
    assert_eq!(Set::from_json(&app.set.to_json()).unwrap(), app.set);
    assert_eq!(prismo_daw::ui::tips::missing(), Vec::<String>::new());
}

#[test]
fn effect_settings_and_a_looper() {
    use prismo_daw::effects::{Ask, At, Doing};
    use prismo_daw::ui::FxOf;
    let dir = std::env::temp_dir().join(format!("prismo-ui-fx-{}", std::process::id()));
    prismo_daw::presets::keep_in(dir.join("effects"));
    let mut app = App::new(Set::demo(), Some(dir.join("song.json")), false);
    let bass = app.set.tracks[1].id;
    let _ = app.update(Message::SelectTrack(bass));
    let _ = app.update(Message::SetTab(Tab::Devices));
    let had = app.set.track(bass).unwrap().devices.len();
    // A whole set, and another in its place.
    let _ = app.update(Message::UseFx(FxOf::All(bass), "Electric guitar".into()));
    let kinds =
        |app: &App| app.set.track(bass).unwrap().devices[had..].iter().map(|d| d.kind.clone()).collect::<Vec<_>>();
    assert_eq!(kinds(&app), ["gate", "amp", "tape", "reverb"]);
    let _ = app.update(Message::UseFx(FxOf::All(bass), "Old telephone".into()));
    assert_eq!(kinds(&app), ["eq4", "distortion"]);
    shot(&app, "fx-set");
    // One effect's settings, kept by a name and used again.
    let id = app.set.track(bass).unwrap().devices[had + 1].id;
    let of = FxOf::One(id);
    let _ = app.update(Message::UseFx(of, "Fuzz".into()));
    let fuzz = app.set.device(id).unwrap().1.params.clone();
    let _ = app.update(Message::KeepFx(Some(of)));
    let _ = app.update(Message::KeepFxName("My fuzz".into()));
    shot(&app, "fx-naming");
    let _ = app.update(Message::KeepFxAs);
    let _ = app.update(Message::UseFx(of, "A little warmth".into()));
    assert_ne!(app.set.device(id).unwrap().1.params, fuzz);
    let _ = app.update(Message::UseFx(of, "My fuzz".into()));
    assert_eq!(app.set.device(id).unwrap().1.params, fuzz);
    // The track's own set, on another track.
    let _ = app.update(Message::KeepFx(Some(FxOf::All(bass))));
    let _ = app.update(Message::KeepFxName("Bass line".into()));
    let _ = app.update(Message::KeepFxAs);
    let drums = app.set.tracks[0].id;
    let was = app.set.track(drums).unwrap().devices.len();
    let _ = app.update(Message::UseFx(FxOf::All(drums), "Bass line".into()));
    assert_eq!(app.set.track(drums).unwrap().devices.len(), was + had + 2);
    let mut ids: Vec<u64> = app.set.all_tracks().flat_map(|t| &t.devices).map(|d| d.id).collect();
    let n = ids.len();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), n, "every effect is its own");

    // A looper: what it's doing, and its loop as a clip.
    let _ = app.update(Message::AddTrack(Kind::Instrument, Instrument::prism(None)));
    let t = app.track.unwrap();
    let _ = app.update(Message::AddDevice(t, "looper".into()));
    let d = app.set.track(t).unwrap().devices[0].clone();
    let (mut run, _) = prismo_daw::devices::Running::for_device(&d, 48000.0).unwrap();
    let mut go = |from: f64, beats: f64| {
        let frames = (beats * 24000.0) as usize;
        for i in 0..frames / 480 {
            let mut io = [0.25; 960];
            run.process(&mut io, &d.params, None, At::playing(120.0, 48000.0, from + i as f64 * 0.02));
        }
    };
    shot(&app, "looper-empty");
    let _ = drive(&mut app, |ui| {
        let _ = ui.click("Record").unwrap();
    });
    go(4.0, 6.0);
    shot(&app, "looper-recording");
    go(10.0, 3.0);
    assert_eq!(prismo_daw::effects::looper(d.id).unwrap().doing(), Doing::Playing);
    shot(&app, "looper-playing");
    let _ = drive(&mut app, |ui| {
        let _ = ui.click("Add more").unwrap();
    });
    go(13.0, 1.0);
    let _ = drive(&mut app, |ui| {
        let _ = ui.click("Done adding").unwrap();
    });
    let before = app.set.tracks.len();
    let _ = drive(&mut app, |ui| {
        let _ = ui.click("Keep as a clip").unwrap();
    });
    assert_eq!(app.set.tracks.len(), before + 1);
    let new = app.set.tracks.iter().find(|t| t.name.starts_with("Loop")).unwrap();
    let c = &new.clips[0];
    assert_eq!((c.start, c.length), (4.0, 8.0), "where it was played");
    assert!((c.audio.as_ref().unwrap().warp.unwrap() - 120.0).abs() < 0.01);
    assert_eq!(app.track, Some(t), "still on the looper");
    go(14.0, 1.0);
    assert_eq!(prismo_daw::effects::looper(d.id).unwrap().doing(), Doing::Empty);
    prismo_daw::effects::looper(d.id).unwrap().ask(Ask::Nothing);
    #[cfg(debug_assertions)]
    assert!(prismo_daw::ui::tips::missing().is_empty(), "{:?}", prismo_daw::ui::tips::missing());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn effects_side_by_side() {
    use prismo_daw::ui::FxOf;
    let mut app = App::new(Set::demo(), None, false);
    let bass = app.set.tracks[1].id;
    let _ = app.update(Message::SelectTrack(bass));
    let _ = app.update(Message::SetTab(Tab::Devices));
    let had = app.set.track(bass).unwrap().devices.len();
    let _ = app.update(Message::AddDevice(bass, "split".into()));
    let split = app.set.track(bass).unwrap().devices[had].id;
    shot(&app, "split-new");
    let _ = app.update(Message::DeviceParam(split, 0, 3.0));
    let _ = app.update(Message::Released);
    let _ = drive(&mut app, |ui| {
        let _ = ui.click("Highs").unwrap();
    });
    let _ = app.update(Message::AddTo(split, 1, "chorus".into()));
    let _ = app.update(Message::AddTo(split, 0, "compressor".into()));
    // The part last added to is the one that shows.
    drive(&mut app, |ui| {
        assert!(ui.find("Lows · Compressor").is_ok() && ui.find("Highs · Chorus").is_err());
    });
    shot(&app, "split-lows");
    let _ = drive(&mut app, |ui| {
        let _ = ui.click("Highs").unwrap();
    });
    drive(&mut app, |ui| {
        assert!(ui.find("Highs · Chorus").is_ok());
    });
    let _ = app.update(Message::RemoveDevice(split));
    assert_eq!(app.set.track(bass).unwrap().devices.len(), had);
    // One that's ready made.
    let _ = app.update(Message::UseFx(FxOf::All(bass), "Thick bass".into()));
    let parts: Vec<Option<u8>> = app.set.track(bass).unwrap().devices[had..].iter().map(|d| d.part).collect();
    assert_eq!(parts, [None, Some(0), Some(1), Some(1)]);
    #[cfg(debug_assertions)]
    assert!(prismo_daw::ui::tips::missing().is_empty(), "{:?}", prismo_daw::ui::tips::missing());
}

#[test]
fn effects_start_with_a_few() {
    let mut app = App::new(Set::demo(), None, false);
    let first = app.set.tracks[0].id;
    let _ = app.update(Message::SelectTrack(first));
    let _ = app.update(Message::SetTab(Tab::Devices));
    let there = |app: &mut App, s: &'static str| {
        let mut yes = false;
        drive(app, |ui| yes = ui.find(s).is_ok());
        yes
    };
    for (s, few) in [("Reverb", true), ("Echoes", true), ("Vocoder", false), ("+ In time", false)] {
        assert_eq!(there(&mut app, s), few, "{s}");
    }
    drive(&mut app, |ui| {
        ui.click("All effects").unwrap();
    });
    assert!(there(&mut app, "Vocoder") && there(&mut app, "+ In time"));
    // A knob made to move shows what's moving it, wherever that was asked for.
    let _ = app.update(Message::AllFx(false));
    let _ = app.update(Message::AddMod(first, false));
    assert!(there(&mut app, "+ In time"));
}

/// Echo's put on a track, turned down and taken off again, all by asking for it.
#[test]
fn echo_on_and_off_by_asking() {
    use prismo_daw::ui::palette::matches;
    let mut app = App::new(Set::demo(), None, false);
    app.track = Some(app.set.tracks[0].id);
    let had = app.set.tracks[0].devices.clone();
    let ask = |app: &mut App, what: &str, want: &str| {
        let (name, _, does) = matches(app, what).remove(0);
        assert!(name.starts_with(want), "{what}: {name}");
        let _ = app.update(does);
    };
    let mix = |app: &App| {
        let d = app.set.tracks[0].devices.last().unwrap();
        let spec = prismo_daw::devices::spec(&d.kind).unwrap();
        d.params[spec.params.iter().position(|p| p.label == "Mix").unwrap()]
    };
    ask(&mut app, "put some echo on it", "Add Delay");
    assert_eq!(app.status, "Delay is on Pad now. Turn Mix for more of it, or less");
    let was = mix(&app);
    ask(&mut app, "too much echo", "Less Delay");
    assert!(mix(&app) < was);
    assert_eq!(app.status, "Less Delay: Mix is 18% now, and was 30%. Do it again for less still, or Undo");
    let _ = app.update(Message::Undo);
    assert_eq!(mix(&app), was);
    ask(&mut app, "remove echo", "Take off Delay");
    assert_eq!(app.set.tracks[0].devices, had);
    // And a track that's too loud says what was done about it.
    let _ = app.update(Message::Volume(app.set.tracks[2].id, -6.0));
    let _ = app.update(Message::Released);
    let name = app.set.tracks[2].name.to_lowercase();
    ask(&mut app, &format!("{name} too loud"), "Quieter");
    assert!(app.status.ends_with("went from -6 to -9 dB. Do it again to go quieter still, or Undo"), "{}", app.status);
    let _ = app.update(Message::Undo);
    assert_eq!(app.set.tracks[2].volume, -6.0);
}

/// A track's sent to a shared effect by asking, and what's shared says who goes through it.
#[test]
fn sent_by_asking() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::AddTrack(Kind::Return, prismo_daw::model::Instrument::kit()));
    let shared = app.track.unwrap();
    let name = app.set.track(shared).unwrap().name.clone();
    let _ = app.update(Message::SelectTrack(app.set.tracks[0].id));
    let asked = format!("send to {}", name.to_lowercase());
    let found = prismo_daw::ui::palette::matches(&app, &asked);
    assert!(found[0].0.starts_with(&format!("Send Pad to {name}")), "{}", found[0].0);
    let _ = app.update(found[0].2.clone());
    assert!(app.set.tracks[0].sends.iter().any(|s| s.to == shared));
    assert!(app.status.starts_with(&format!("Pad goes through {name} too now")), "{}", app.status);
    assert!(!prismo_daw::ui::palette::matches(&app, &asked)[0].0.starts_with("Send Pad"), "it's done");
    shot(&app, "shared-effect");
}

#[test]
fn a_crossfader_when_its_wanted() {
    use prismo_daw::ui::View;
    let mut app = App::new(Set::demo(), None, false);
    let (a, b) = (app.set.tracks[0].id, app.set.tracks[1].id);
    // In the menu where there's a crossfader to be seen, and not where there's none.
    for (view, there) in [(View::Arrange, false), (View::Clips, true), (View::Mixer, true)] {
        let _ = app.update(Message::SetView(view));
        let _ = app.update(Message::TrackMenu(a));
        assert_eq!(Simulator::with_size(settings(), SIZE, app.view()).find("Crossfader").is_ok(), there);
    }
    let _ = app.update(Message::CloseMenu);
    let _ = app.update(Message::Side(a, -1));
    let _ = app.update(Message::Side(b, 1));
    let _ = app.update(Message::Crossfade(-1.0));
    let _ = app.update(Message::Released);
    let _ = app.update(Message::SetView(View::Mixer));
    shot(&app, "cross-mixer");
    let _ = app.update(Message::SetView(View::Clips));
    shot(&app, "cross-clips");
    let _ = app.update(Message::TrackMenu(a));
    shot(&app, "cross-menu");
    assert_eq!(Set::from_json(&app.set.to_json()).unwrap(), app.set);
    // Off it again, nothing's left turned down.
    let _ = app.update(Message::Side(a, 0));
    let _ = app.update(Message::Side(b, 0));
    assert_eq!(app.set.crossfade, 0.0);
    #[cfg(debug_assertions)]
    assert!(prismo_daw::ui::tips::missing().is_empty(), "{:?}", prismo_daw::ui::tips::missing());
}

#[test]
fn mixing_a_song() {
    use prismo_daw::ui::View;
    let mut app = App::new(Set::demo(), None, false);
    let t = app.set.tracks[0].id;
    let _ = app.update(Message::SetView(View::Mixer));
    let _ = app.update(Message::SelectTrack(t));
    let _ = app.update(Message::AddDevice(t, "delay".into()));
    let _ = app.update(Message::AddDevice(t, "eq".into()));
    for x in &mut app.set.tracks {
        x.volume = -6.0;
    }
    shot(&app, "mixing-one");
    // Nowhere else to go: it isn't asked.
    drive(&mut app, |ui| {
        assert!(ui.find("Goes to").is_err());
        ui.click("x").unwrap();
    });
    assert_eq!(app.set.tracks[0].devices.len(), 1);
    assert!(app.status.contains("Undo brings it back"), "{}", app.status);
    let _ = app.update(Message::AddTrack(Kind::Group, prismo_daw::model::Instrument::kit()));
    drive(&mut app, |ui| assert!(ui.find("Goes to").is_ok()));
    for _ in 0..12 {
        let _ = app.update(Message::AddDevice(t, "delay".into()));
    }
    shot(&app, "mixing-many");
    #[cfg(debug_assertions)]
    assert!(prismo_daw::ui::tips::missing().is_empty(), "{:?}", prismo_daw::ui::tips::missing());
}

#[test]
fn effects_explain_themselves() {
    let mut app = App::new(Set::demo(), None, false);
    let t = app.set.tracks[0].id;
    for k in ["distortion", "filter"] {
        let _ = app.update(Message::AddDevice(t, k.into()));
    }
    let _ = app.update(Message::SelectTrack(t));
    let _ = app.update(Message::SetTab(Tab::Devices));
    shot(&app, "words-effects");
}

/// What a track sends to a shared effect says where it goes, and can be stopped.
#[test]
fn sends_in_plain_words() {
    let mut app = App::new(Set::demo(), None, false);
    let pad = app.set.tracks[0].id;
    let _ = app.update(Message::AddTrack(Kind::Return, prismo_daw::model::Instrument::kit()));
    let _ = app.update(Message::AddSend(pad, "Reverb".into()));
    let _ = app.update(Message::SelectTrack(pad));
    let _ = app.update(Message::SetView(View::Mixer));
    shot(&app, "mixer-sends");
    assert_eq!(app.set.tracks[0].sends.len(), 1);
    drive(&mut app, |ui| {
        ui.click("Own level").unwrap();
    });
    assert!(app.set.tracks[0].sends[0].pre);
    drive(&mut app, |ui| {
        ui.click("x").unwrap();
    });
    assert!(app.set.tracks[0].sends.is_empty());
}

/// Two ways of setting an effect, by its buttons.
#[test]
fn comparing_an_effect() {
    let mut app = App::new(Set::demo(), None, false);
    let bass = app.set.tracks[1].id;
    let _ = app.update(Message::SelectTrack(bass));
    let _ = app.update(Message::AddDevice(bass, "Reverb".into()));
    let _ = app.update(Message::AddDevice(bass, "Compressor".into()));
    let d = app.set.track(bass).unwrap().devices[0].id;
    let is = |app: &App| app.set.device(d).unwrap().1.clone();
    let a = is(&app).params;
    shot(&app, "ab-before");
    let _ = app.update(Message::Compare(d));
    shot(&app, "ab-same");
    let _ = app.update(Message::DeviceParam(d, 0, 0.9));
    let _ = app.update(Message::Released);
    shot(&app, "ab-two");
    let press = |app: &mut App, name: &str| {
        let _ = drive(app, |ui| {
            let _ = ui.click(name).unwrap();
        });
    };
    press(&mut app, "A");
    assert_eq!(is(&app).params, a);
    press(&mut app, "A");
    assert_eq!(is(&app).params[0], 0.9);
    press(&mut app, "B");
    press(&mut app, "Copy to B");
    assert_eq!(is(&app).other.unwrap().params, a);
    press(&mut app, "Keep A");
    assert_eq!((is(&app).params, is(&app).other), (a, None));
    for (kind, has) in [("tuner", false), ("spectrum", false), ("looper", false), ("split", false), ("eq4", true)] {
        let _ = app.update(Message::AddDevice(app.set.tracks[2].id, kind.into()));
        let offered = Simulator::with_size(settings(), SIZE, app.view()).find("A/B").is_ok();
        assert_eq!(offered, has, "{kind}");
    }
    // The tallest has room for it.
    let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
    let _ = app.update(Message::AddDevice(app.track.unwrap(), "eq4".into()));
    let d = app.set.track(app.track.unwrap()).unwrap().devices[0].id;
    let _ = app.update(Message::Compare(d));
    shot(&app, "ab-eq");
}

/// An effect's knob that couldn't be heard says why, or is made to be.
#[test]
fn effects_say_why_theyre_quiet() {
    let mut app = App::new(Set::demo(), None, false);
    let t = app.set.tracks[0].id;
    for (kind, freq, gain) in [("eq4", 6, 7), ("eq", 4, 5)] {
        let d = app.set.add_device(t, kind).unwrap();
        let spec = prismo_daw::devices::spec(kind).unwrap();
        assert!(spec.params[freq].label.starts_with("Freq") && spec.params[gain].label.starts_with("Gain"));
        let _ = app.update(Message::DeviceParam(d, freq, spec.params[freq].from_norm(0.4)));
        assert!(app.status.contains("Gain"), "{kind}: {}", app.status);
        app.status.clear();
        let _ = app.update(Message::DeviceParam(d, gain, spec.params[gain].from_norm(0.8)));
        let _ = app.update(Message::DeviceParam(d, freq, spec.params[freq].from_norm(0.5)));
        assert_eq!(app.status, "", "{kind}");
    }
    let _ = app.update(Message::Released);
    let d = app.set.add_device(t, "delay").unwrap();
    let was = app.set.clone();
    assert!(prismo_daw::devices::instead(app.set.device(d).unwrap().1, 1).is_some(), "it's added in time");
    let _ = app.update(Message::DeviceParam(d, 1, 0.7));
    let _ = app.update(Message::Released);
    assert!(prismo_daw::devices::instead(app.set.device(d).unwrap().1, 1).is_none());
    assert!(app.status.contains("In time"), "{}", app.status);
    let _ = app.update(Message::Undo);
    assert_eq!(app.set, was, "one step");
}

/// A sound and the effects to add to it are both in sight, however small the window is.
#[test]
fn effects_to_add_are_in_sight() {
    for w in [1100.0, 1120.0, 1150.0, 1200.0, 1480.0] {
        let size = iced::Size::new(w, 700.0);
        let mut app = App::new(Set::demo(), None, false);
        let _ = app.update(Message::Resized(size));
        let _ = app.update(Message::SetTab(prismo_daw::ui::Tab::Devices));
        let mut ui = Simulator::with_size(settings(), size, app.view());
        let b = ui.find("All effects").unwrap().bounds();
        assert!(b.x + b.width + 30.0 <= w, "{w}: {b:?}");
        // And with an effect, where there's nearly the room for it.
        drop(ui);
        if w == 1480.0 {
            let _ = app.update(Message::AddDevice(app.set.tracks[0].id, "delay".into()));
            let mut ui = Simulator::with_size(settings(), size, app.view());
            let b = ui.find("Save this set").unwrap().bounds();
            assert!(b.x + b.width + 30.0 <= w, "with one: {b:?}");
        }
    }
}

/// In the mixer too, by their names; and a name that's only clicked opens its track.
#[test]
fn tracks_are_dragged_along_the_mixer() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SetView(prismo_daw::ui::View::Mixer));
    app.panel = false;
    let was = app.set.clone();
    let names = |app: &App| app.set.tracks.iter().map(|t| t.name.clone()).collect::<Vec<_>>();
    let mut at = std::collections::HashMap::new();
    drive(&mut app, |ui| {
        for n in ["Pad", "Bass", "Drums", "Keys"] {
            at.insert(n, ui.find(n).unwrap().bounds().center());
        }
    });
    let m = drive(&mut app, |ui| click(ui, at["Drums"]));
    assert!(matches!(m[..], [Message::TrackHold(_), Message::OpenTrack(_)]), "{m:?}");
    assert!(app.set == was && app.panel && app.track == Some(was.tracks[2].id) && app.carry.is_none());
    drive(&mut app, |ui| press(ui, at["Pad"]));
    for n in ["Bass", "Drums"] {
        drive(&mut app, |ui| {
            ui.point_at(at[n]);
            ui.simulate([iced::Event::Mouse(mouse::Event::CursorMoved { position: at[n] })]);
        });
    }
    shot(&app, "strip-carried");
    drive(&mut app, |ui| release(ui, at["Drums"]));
    assert_eq!(names(&app), ["Bass", "Drums", "Pad", "Keys"]);
    assert!(app.carry.is_none() && app.status.starts_with("Moved"), "{}", app.status);
    let _ = app.update(Message::Undo);
    assert_eq!(app.set, was, "one step");
}

/// The effects inside a synth are numbered as the ones a track can have are: the names are the right ones.
#[test]
fn effects_inside_are_the_same_ones() {
    let mut i = Instrument::prism(None);
    let kinds = prismo_daw::params::instrument(&i).iter().find(|p| p.id == "fx1_type").unwrap().choices.clone();
    let mut pairs = vec![];
    for (n, name) in kinds.iter().enumerate().skip(1) {
        i.set_value("fx1_type", n as f32);
        let d = prismo_daw::devices::inside(&i, 1).unwrap_or_else(|| panic!("no {name}"));
        // One's shorter than the other, here and there.
        let start = |s: &str| s.to_lowercase().chars().filter(|c| c.is_alphabetic()).take(2).collect::<String>();
        let same =
            start(name) == start(d.name) || matches!((name.as_str(), d.name), ("Comp", "Glue") | ("EQ", "Two-band EQ"));
        pairs.push(format!("{name} = {}", d.name));
        assert!(same, "{pairs:?}");
    }
    assert_eq!(pairs.len(), 15, "{pairs:?}");
}

/// A voice's ready-made effects are there to be tried, one after another, and taken off again.
#[test]
fn a_voice_made_to_sound_better() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
    let t = app.track.unwrap();
    let _ = app.update(Message::SetTab(prismo_daw::ui::Tab::Devices));
    shot(&app, "ready-made");
    let kinds = |app: &App| app.set.track(t).unwrap().devices.iter().map(|d| d.kind.clone()).collect::<Vec<_>>();
    for (press, has) in [
        ("Clear voice", vec!["eq4", "compressor", "reverb"]),
        ("Voice in a hall", vec!["eq4", "compressor", "hall"]),
        ("None", vec![]),
        ("Voice with echo", vec!["eq4", "compressor", "delay"]),
    ] {
        drive(&mut app, |ui| {
            ui.click(press).unwrap();
        });
        assert_eq!(kinds(&app), has, "{press}");
    }
    shot(&app, "ready-trying");
    // With one more of one's own, it's theirs, and they're out of the way.
    let _ = app.update(Message::AddDevice(t, "filter".into()));
    drive(&mut app, |ui| assert!(ui.find("Clear voice").is_err()));
    // The master has its own; instruments have them in a list.
    let _ = app.update(Message::SelectTrack(prismo_daw::model::MASTER));
    shot(&app, "ready-master");
    drive(&mut app, |ui| assert!(ui.find("Finished song").is_ok() && ui.find("Clear voice").is_err()));
}

/// Between two others, with all its buttons, an effect's name still has its room.
#[test]
fn effects_names_have_room() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
    let t = app.track.unwrap();
    let _ = app.update(Message::SetTab(prismo_daw::ui::Tab::Devices));
    let mut bad = vec![];
    for d in prismo_daw::devices::all().iter().filter(|d| !["split", "outside", "looper"].contains(&d.kind)) {
        app.set.track_mut(t).unwrap().devices.clear();
        for kind in ["utility", d.kind, "utility"] {
            app.set.add_device(t, kind);
        }
        let mut ui = Simulator::with_size(settings(), iced::Size::new(3000.0, 940.0), app.view());
        // Where it's cut or wrapped it's taller than a line, or it's hard against the button.
        let long = d.name.chars().count() as f32 * 6.6;
        let b = ui.find(d.name).unwrap().bounds();
        if b.height > 20.0 || b.width < long {
            bad.push(format!("{}: {b:?}", d.name));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// A song that's too loud says so while it plays, and one press makes it fit.
#[test]
fn too_loud_is_said_and_put_right() {
    let mut app = App::new(Set::demo(), None, false);
    app.peaked(1.3);
    drive(&mut app, |ui| assert!(ui.find("Too loud, so it crackles. Turn it down").is_err(), "once isn't heard"));
    for peak in [1.2, 0.4, 1.5, 1.1] {
        app.peaked(peak);
    }
    shot(&app, "too-loud");
    let was = app.set.master.volume;
    drive(&mut app, |ui| {
        ui.click("Too loud, so it crackles. Turn it down").unwrap();
    });
    // 1.5 is 3.5 dB over.
    let by = was - app.set.master.volume;
    assert!((3.6..=4.6).contains(&by), "{by}");
    assert!(1.5 * 10f32.powf(-by / 20.0) < 1.0);
    drive(&mut app, |ui| assert!(ui.find("Too loud, so it crackles. Turn it down").is_err()));
    // Turned down by hand, it's settled as well.
    (0..5).for_each(|_| app.peaked(1.4));
    assert!(app.too_loud().is_some());
    let _ = app.update(Message::Volume(prismo_daw::model::MASTER, -20.0));
    assert!(app.too_loud().is_none());
}

/// The faders are set for what each track's for, in one step, once they've been listened to.
#[test]
fn balanced_in_one_press() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SetView(View::Mixer));
    let was: Vec<f32> = app.set.tracks.iter().map(|t| t.volume).collect();
    drive(&mut app, |ui| {
        ui.click("Balance it").unwrap();
    });
    assert!(app.status.starts_with("Listening"), "{}", app.status);
    // In the smallest window it's in sight as well, with the faders.
    let small = iced::Size::new(1100.0, 700.0);
    let _ = app.update(Message::Resized(small));
    {
        let mut ui = Simulator::with_size(settings(), small, app.view());
        let (b, mute) = (ui.find("Balance it").unwrap().bounds(), ui.find("Mute").unwrap().bounds());
        assert!(b.y > mute.y && b.y < 450.0, "{b:?} {mute:?}");
        let _ = ui.snapshot(&app.theme()).unwrap().matches_image("target/ui/balance-small");
    }
    let _ = app.update(Message::Resized(SIZE));
    let to = prismo_daw::balance::balance(&app.set, &app.pool, 48000);
    let _ = app.update(Message::Balanced(to.clone()));
    assert!(to.iter().all(|(id, v)| app.set.track(*id).unwrap().volume == *v));
    assert!(app.status.contains("in front"), "{}", app.status);
    shot(&app, "balanced");
    let _ = app.update(Message::Balanced(to));
    assert!(app.status.contains("well balanced"), "{}", app.status);
    let _ = app.update(Message::Undo);
    assert_eq!(app.set.tracks.iter().map(|t| t.volume).collect::<Vec<_>>(), was);
    let _ = app.update(Message::Balanced(vec![]));
    assert!(app.status.contains("nothing on the timeline"));
}

/// A double click puts a fader back, as it does a knob; a single one still moves it.
#[test]
fn a_double_click_puts_a_fader_back() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("demo".into()));
    let pad = |a: &App| (a.set.tracks[0].volume, a.set.tracks[0].pan);
    let (fader, pan) = (Point::new(60.0, 155.0), Point::new(232.0, 155.0));
    drive(&mut app, |ui| click(ui, fader));
    let one = pad(&app).0;
    assert!(one < -20.0, "{one}");
    drive(&mut app, |ui| {
        click(ui, fader);
        click(ui, fader);
    });
    assert_eq!(pad(&app).0, prismo_daw::model::ROOM);
    drive(&mut app, |ui| click(ui, pan));
    assert!(pad(&app).1 < -0.2);
    drive(&mut app, |ui| {
        click(ui, pan);
        click(ui, pan);
    });
    assert_eq!(pad(&app).1, 0.0);
    // And it's let go of: what's undone is that, not a drag that never ended.
    let _ = app.update(Message::Undo);
    assert!(pad(&app).1 != 0.0);
}

/// A track's renamed from wherever it's seen: in the mixer on its strip, by its menu or a double click.
#[test]
fn a_track_is_renamed_in_the_mixer() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("demo".into()));
    let bass = app.set.tracks[1].id;
    let _ = app.update(Message::SetView(View::Mixer));
    let name = Point::new(180.0, 78.0);
    drive(&mut app, |ui| click(ui, name));
    assert_eq!((app.track, app.renaming), (Some(bass), None), "once shows it");
    // A while after, so that it isn't the second of two.
    std::thread::sleep(std::time::Duration::from_millis(600));
    drive(&mut app, |ui| click(ui, name));
    assert_eq!(app.renaming, None);
    drive(&mut app, |ui| click(ui, name));
    assert_eq!((app.renaming, app.view), (Some(bass), View::Mixer));
    shot(&app, "mixer-rename");
    let _ = app.update(Message::RenameTrack(bass, "Low end".into()));
    let _ = app.update(Message::Rename(None));
    assert_eq!(app.set.track(bass).unwrap().name, "Low end");
    // The menu's words go the way the tracks do.
    let _ = app.update(Message::TrackMenu(bass));
    drive(&mut app, |ui| {
        assert!(ui.find("Left").is_ok() && ui.find("Up").is_err());
        ui.click("Rename").unwrap();
    });
    assert_eq!((app.renaming, app.view), (Some(bass), View::Mixer));
    // From the grid, it's where there's somewhere to write it.
    let _ = app.update(Message::Rename(None));
    let _ = app.update(Message::SetView(View::Clips));
    let _ = app.update(Message::Rename(Some(bass)));
    assert_eq!((app.renaming, app.view), (Some(bass), View::Arrange));
}

/// Code that's gone wrong, in the Wish tab and in a clip.
#[test]
fn wish_says_whats_wrong() {
    let mut app = App::new(Set::demo(), None, false);
    app.panel = true;
    let script = "seq.loop(\"bass\", {every = 4}, function(t)\n  t:steps(\"Bass\", \"a1 ~ a1 c2\")\nend)\n\nseq.lop(\"hats\", {every = 1}, function(t)\n  t:play(\"Drums\", \"f#1\")\nend)\n";
    let _ = app.update(Message::UseScript(script.into()));
    let _ = app.update(Message::ScriptRun);
    let _ = app.update(Message::CodeLine(false, 5));
    shot(&app, "trouble-wish");
    let c = app.set.tracks[0].clips[0].id;
    let _ = app.update(Message::OpenClip(c));
    let _ = app.update(Message::ClipWish);
    app.clip_code = iced::widget::text_editor::Content::with_text("t:steps(here, \"c3 ~ e3 h3\")");
    let _ = app.update(Message::ClipRun(false));
    assert!(app.clip_trouble.is_some());
    shot(&app, "trouble-clip");
}

#[test]
fn a_track_is_played_early_or_late() {
    let mut app = App::new(Set::demo(), None, false);
    let (pad, bass) = (app.set.tracks[0].id, app.set.tracks[1].id);
    let _ = app.update(Message::ShowShift(bass));
    assert_eq!((app.track, app.view), (Some(bass), View::Mixer));
    for ms in [-3.0, -9.0, -15.0] {
        let _ = app.update(Message::Shift(bass, ms));
    }
    let _ = app.update(Message::Released);
    assert_eq!(app.set.track(bass).unwrap().shift, -15.0);
    assert!(app.status.contains("15 ms early"), "{}", app.status);
    shot(&app, "timing");
    // It's all one step to undo.
    let _ = app.update(Message::Undo);
    assert_eq!(app.set.track(bass).unwrap().shift, 0.0);
    let _ = app.update(Message::Shift(pad, 500.0));
    assert_eq!(app.set.track(pad).unwrap().shift, 100.0);
    // A song without any has nothing of it in its file.
    let file = serde_json::to_string(&Set::demo()).unwrap();
    assert!(!file.contains("shift"));
    let back: Set = serde_json::from_str(&serde_json::to_string(&app.set).unwrap()).unwrap();
    assert_eq!(back.track(pad).unwrap().shift, 100.0);
}

/// A room of one's own in Convolution: chosen, shown, undone, taken out, and found again with the song.
#[test]
fn a_room_in_convolution() {
    use prismo_daw::ui::room::RoomDo;
    let dir = std::env::temp_dir().join(format!("prismo-ui-room-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("Stairwell.wav");
    let mut seed = 1u32;
    let clap: Vec<f32> = (0..48000 * 3)
        .map(|i| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            ((seed >> 16) as f32 / 32768.0 - 1.0) * (-(i as f32) / 20000.0).exp()
        })
        .collect();
    prismo_daw::pool::write_wav(&file, &clap, 48000).unwrap();
    let mut app = App::new(Set::demo(), Some(dir.join("song.json")), false);
    let id = app.set.tracks[0].id;
    app.set.tracks[0].devices.clear();
    let _ = app.update(Message::AddDevice(id, "convolve".into()));
    let of = app.set.tracks[0].devices[0].id;
    let room = |app: &App| app.set.device(of).unwrap().1.room.clone();
    // With none it's a plain reverb.
    drive(&mut app, |ui| assert!(ui.find("Choose a room…").is_ok()));
    shot(&app, "room-none");
    let read = |p: &std::path::Path| {
        Message::Room(of, RoomDo::Read(p.into(), prismo_daw::rooms::read(&p.to_string_lossy(), 48000.0)))
    };
    let _ = app.update(read(&dir.join("nowhere.wav")));
    assert!(room(&app).is_none() && app.status.contains("Couldn't read nowhere"), "{}", app.status);
    let _ = app.update(read(&file));
    assert_eq!(room(&app).as_deref(), file.to_str());
    // All of it, as it was recorded.
    let knobs = |app: &App| app.set.device(of).unwrap().1.params[1..5].to_vec();
    assert_eq!(knobs(&app), [1.0, 0.5, 0.0, 1.0]);
    drive(&mut app, |ui| assert!(ui.find("Stairwell").is_ok() && ui.find("Choose a room…").is_err()));
    shot(&app, "room");
    assert_eq!(prismo_daw::ui::tips::missing(), Vec::<String>::new());
    let _ = app.update(Message::Undo);
    assert!(room(&app).is_none());
    let _ = app.update(Message::Redo);
    // It's saved in the song, copied beside it when that's asked for, and found where the song has gone.
    assert_eq!(Set::from_json(&app.set.to_json()).unwrap(), app.set);
    let _ = app.update(Message::Collect);
    let to = dir.join("Samples/Stairwell.wav");
    assert_eq!(room(&app).as_deref(), to.to_str(), "{}", app.status);
    std::fs::create_dir_all(dir.join("new")).unwrap();
    std::fs::rename(dir.join("Samples"), dir.join("new/Samples")).unwrap();
    let mut s = app.set.clone();
    assert_eq!(prismo_daw::mine::locate(&mut s, &dir.join("elsewhere")), ["Stairwell"]);
    assert!(prismo_daw::mine::locate(&mut s, &dir.join("new")).is_empty());
    assert!(s.device(of).unwrap().1.room.as_ref().unwrap().contains("new"));
    // B can do without it, and A has it still.
    let _ = app.update(Message::Compare(of));
    let _ = app.update(Message::Room(of, RoomDo::Leave));
    assert!(room(&app).is_none() && knobs(&app) == [0.5; 4]);
    let _ = app.update(Message::Compare(of));
    assert!(room(&app).as_deref() == to.to_str() && knobs(&app) == [1.0, 0.5, 0.0, 1.0]);
    let _ = app.update(Message::Compare(of));
    // The one that isn't heard goes with the song too.
    app.set.device_mut(of).unwrap().other.as_mut().unwrap().room = file.to_str().map(Into::into);
    std::fs::remove_file(dir.join("new/Samples/Stairwell.wav")).unwrap();
    let _ = app.update(Message::Collect);
    let other = app.set.device(of).unwrap().1.other.clone().unwrap().room;
    assert_eq!((room(&app), other.as_deref()), (None, to.to_str()), "{}", app.status);
    let mut s = app.set.clone();
    std::fs::remove_file(&to).unwrap();
    std::fs::remove_file(&file).unwrap();
    assert_eq!(prismo_daw::mine::locate(&mut s, &dir.join("elsewhere")), ["Stairwell"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Turned up, a knob goes up, however far along the effects have been scrolled.
#[test]
fn knobs_turn_where_theyre_scrolled_to() {
    use iced::mouse::{Event::WheelScrolled, ScrollDelta};
    let mut app = App::new(Set::demo(), None, false);
    let bass = app.set.tracks[1].id;
    let _ = app.update(Message::SelectTrack(bass));
    let _ = app.update(Message::SetTab(Tab::Devices));
    for _ in 0..6 {
        let _ = app.update(Message::AddDevice(bass, "chorus".into()));
    }
    for along in [0.0, 400.0, 1100.0] {
        let set = app.set.clone();
        let mut turned = 0;
        for x in (40..1440).step_by(35) {
            let p = Point::new(x as f32, PANEL_TOP + 95.0);
            let to = Point::new(p.x, p.y - 15.0);
            let said = drive(&mut app, |ui| {
                ui.point_at(p);
                let delta = ScrollDelta::Pixels { x: -along, y: 0.0 };
                ui.simulate([iced::Event::Mouse(WheelScrolled { delta })]);
                drag(ui, p, to);
            });
            for m in said {
                if let Message::DeviceParam(d, i, v) = m {
                    let was = set.device(d).unwrap().1.params[i];
                    let most = prismo_daw::devices::spec("chorus").unwrap().params[i].max;
                    assert!(v > was || was == most, "scrolled {along}, at {x}: {was} went to {v}");
                    turned += 1;
                }
            }
            app.set = set.clone();
        }
        assert!(turned > 10, "scrolled {along}: only {turned}");
    }
    shot(&app, "effects-scrolled");
}
