// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The studio: sounds drawn, chopped and put on tape.

use super::*;

#[test]
fn the_studio() {
    let _turn = PIANO.lock().unwrap_or_else(|e| e.into_inner());
    use prismo_daw::studio::{Page, Tune, dials};
    let mut app = App::new(Set::demo(), None, false);
    let (pad, drums, keys) = (app.set.tracks[0].id, app.set.tracks[2].id, app.set.tracks[3].id);
    let _ = app.update(Message::SelectTrack(pad));
    let _ = app.update(Message::SetTab(Tab::Devices));
    let _ = app.update(Message::SetView(View::Studio));
    assert!(!app.panel && app.piano_on(), "room for the picture, and keys to play");
    let _ = app.update(Message::StudioTune(Some(Tune::Notes)));
    for (p, name) in [
        (Page::Wave, "wave"),
        (Page::Light, "light"),
        (Page::Shape, "shape"),
        (Page::Motion, "motion"),
        (Page::Space, "space"),
        (Page::Blend, "blend"),
    ] {
        let _ = app.update(Message::StudioPage(p));
        if p == Page::Blend {
            let _ = app.update(Message::StudioBlend(0.4, 0.35));
        } else {
            let _ = app.update(Message::StudioTurn(vec![(1, 0.6)]));
        }
        let _ = app.update(Message::Released);
        shot(&app, &format!("studio-{name}"));
    }
    // A blend is a step to undo, like any other.
    let blended = app.set.track(pad).unwrap().instrument.clone();
    let _ = app.update(Message::Undo);
    assert_ne!(app.set.track(pad).unwrap().instrument, blended);
    // The picture's dragged, and the dials under it turn the same things.
    let _ = app.update(Message::Key("2".into()));
    assert_eq!(app.studio.page, Page::Light);
    let before = dials(&app.set.track(pad).unwrap().instrument, Page::Light, 0);
    let _ = drive(&mut app, |ui| {
        press(ui, Point::new(300.0, 500.0));
        release(ui, Point::new(300.0, 500.0));
    });
    let after = dials(&app.set.track(pad).unwrap().instrument, Page::Light, 0);
    assert!((after[0].at - 0.09).abs() < 0.03, "{:?} {:?}", before[0], after[0]);
    // A dial comes to where its line's pressed, and goes on from there.
    let _ = drive(&mut app, |ui| {
        press(ui, Point::new(172.0 + 144.0, 692.0));
        let p = Point::new(172.0 + 216.0, 692.0);
        ui.point_at(p);
        ui.simulate([iced::Event::Mouse(mouse::Event::CursorMoved { position: p })]);
        release(ui, p);
    });
    let turned = dials(&app.set.track(pad).unwrap().instrument, Page::Light, 0)[0].at;
    assert!((turned - 0.75).abs() < 0.02, "{turned}");
    // Drums and recordings have pages of their own.
    let _ = app.update(Message::SelectTrack(drums));
    let _ = app.update(Message::StudioPage(Page::Hit));
    let _ = app.update(Message::StudioPad(1));
    let _ = app.update(Message::StudioTurn(vec![(0, 0.7)]));
    assert!(app.set.track(drums).unwrap().instrument.value("pad2.tune").unwrap() > 5.0);
    shot(&app, "studio-hit");
    let _ = app.update(Message::SelectTrack(keys));
    shot(&app, "studio-tape");
    let _ = app.update(Message::SetView(View::Arrange));
    assert!(app.panel && !app.piano_on(), "as it was");
    // Nothing to work on yet.
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::SetView(View::Studio));
    shot(&app, "studio-door");
    let m = drive(&mut app, |ui| {
        press(ui, Point::new(600.0, 400.0));
        release(ui, Point::new(600.0, 400.0));
    });
    assert!(matches!(m[..], [Message::AddTrack(Kind::Instrument, Instrument::Kit { .. })]), "{m:?}");
    let _ = app.update(Message::SetView(View::Arrange));
    assert_eq!(prismo_daw::ui::tips::missing(), Vec::<String>::new());
}

#[test]
fn the_wave_moves_by_itself() {
    let _turn = PIANO.lock().unwrap_or_else(|e| e.into_inner());
    use prismo_daw::studio::mover::{self, Mover};
    use prismo_daw::ui::waves::WaveDo;
    let mut app = App::new(Set::demo(), None, false);
    let pad = app.set.tracks[0].id;
    let _ = app.update(Message::SelectTrack(pad));
    let _ = app.update(Message::SetView(View::Studio));
    let inst = |app: &App| app.set.track(pad).unwrap().instrument.clone();
    let click = |app: &mut App, what: &str| {
        let _ = drive(app, |ui| {
            let _ = ui.click(what).unwrap_or_else(|e| panic!("{what}: {e:?}"));
        });
    };
    // This one's wave moves as it comes, and that's seen here.
    assert!(matches!(mover::mover(&inst(&app), mover::wave(&inst(&app), 0)), Mover::Round(_)));
    click(&mut app, "Nothing");
    assert_eq!(mover::mover(&inst(&app), mover::wave(&inst(&app), 0)), Mover::Nothing);
    click(&mut app, "Back and forth");
    assert!(matches!(mover::mover(&inst(&app), mover::wave(&inst(&app), 0)), Mover::Round(_)));
    click(&mut app, "In time");
    std::thread::sleep(std::time::Duration::from_millis(400));
    shot(&app, "wave-moves");
    click(&mut app, "Each note");
    assert!(matches!(mover::mover(&inst(&app), mover::wave(&inst(&app), 0)), Mover::Note(_)));
    // Its dials are under the page's own four.
    let _ = drive(&mut app, |ui| {
        press(ui, Point::new(172.0 + 259.0, 793.0));
        release(ui, Point::new(172.0 + 259.0, 793.0));
    });
    let far = mover::dials(&inst(&app), mover::wave(&inst(&app), 0))[0].at;
    assert!((far - 0.9).abs() < 0.02, "{far}");
    shot(&app, "wave-moves-note");
    let _ = app.update(Message::Undo);
    assert!(
        (mover::dials(&inst(&app), mover::wave(&inst(&app), 0))[0].at - far).abs() > 0.02,
        "a turn's a step to undo"
    );
    let _ = app.update(Message::StudioWave(WaveDo::Edit(true)));
    shot(&app, "wave-moves-edit");
    for (edit, name) in [(true, "wave-moves-edit-small"), (false, "wave-moves-small")] {
        let small = Size::new(1100.0, 700.0);
        let _ = app.update(Message::StudioWave(WaveDo::Edit(edit)));
        if !edit {
            let _ = app.update(Message::Resized(SIZE));
            click(&mut app, "Back and forth");
        }
        let _ = app.update(Message::Resized(small));
        let mut ui = Simulator::with_size(settings(), small, app.view());
        let snap = ui.snapshot(&app.theme()).unwrap();
        let f = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("target/ui/{name}.png"));
        let _ = std::fs::remove_file(f.with_file_name(format!("{name}-tiny-skia.png")));
        assert!(snap.matches_image(f).unwrap());
    }
    let _ = app.update(Message::Resized(SIZE));
    click(&mut app, "Nothing");
    assert_eq!(mover::mover(&inst(&app), mover::wave(&inst(&app), 0)), Mover::Nothing);
    // One wave has nowhere to go, and it says so.
    let one = prismo_daw::waveform::Table::new("One", vec![prismo_daw::waveform::shape("Saw")]);
    let _ = app.update(Message::StudioWave(WaveDo::Read(Ok(one))));
    let _ = drive(&mut app, |ui| assert!(ui.find("Back and forth").is_err()));
    assert_eq!(prismo_daw::ui::tips::missing(), Vec::<String>::new());
}

#[test]
fn several_waves_in_a_sound() {
    let _turn = PIANO.lock().unwrap_or_else(|e| e.into_inner());
    use prismo_daw::studio::{mover, waves};
    use prismo_daw::ui::waves::WaveDo;
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::AddTrack(Kind::Instrument, Instrument::prism(None)));
    let id = app.set.tracks[0].id;
    let _ = app.update(Message::SelectTrack(id));
    let _ = app.update(Message::SetView(View::Studio));
    let inst = |app: &App| app.set.track(id).unwrap().instrument.clone();
    let click = |app: &mut App, what: &str| {
        let _ = drive(app, |ui| {
            let _ = ui.click(what).unwrap_or_else(|e| panic!("{what}: {e:?}"));
        });
    };
    let _ = app.update(Message::StudioWave(WaveDo::Table(Some("Voices"))));
    click(&mut app, "Add another");
    let _ = app.update(Message::StudioWave(WaveDo::Table(Some("Bells"))));
    let names = |i: &Instrument| [0, 1, 2].map(|o| i.table(o).map(|t| t.name.clone()).unwrap_or_default());
    assert_eq!(names(&inst(&app)), ["Voices", "Bells", ""]);
    click(&mut app, "Back and forth");
    let i = inst(&app);
    assert!(
        mover::mover(&i, mover::wave(&i, 0)) == mover::Mover::Nothing
            && mover::mover(&i, mover::wave(&i, 1)) != mover::Mover::Nothing
    );
    let _ = app.update(Message::StudioTurn(vec![(3, 0.75), (waves::LOUD, 0.6)]));
    let _ = app.update(Message::Released);
    assert_eq!((inst(&app).at("b_octave", 0.0), inst(&app).at("b_level", 0.0)), (1.0, 0.6));
    std::thread::sleep(std::time::Duration::from_millis(500));
    shot(&app, "waves-two");
    // Drawing on one leaves the other.
    click(&mut app, "Edit the waves");
    let _ = app.update(Message::StudioWave(WaveDo::Shape("Square")));
    assert_eq!(names(&inst(&app)), ["Voices", "Yours", ""]);
    let _ = app.update(Message::StudioWave(WaveDo::Edit(false)));
    click(&mut app, "Add another");
    let small = Size::new(1100.0, 700.0);
    for (edit, name) in [(false, "waves-three-small"), (true, "waves-three-edit-small")] {
        let _ = app.update(Message::StudioWave(WaveDo::Edit(edit)));
        let _ = app.update(Message::Resized(small));
        let mut ui = Simulator::with_size(settings(), small, app.view());
        let snap = ui.snapshot(&app.theme()).unwrap();
        let f = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("target/ui/{name}.png"));
        let _ = std::fs::remove_file(f.with_file_name(format!("{name}-tiny-skia.png")));
        assert!(snap.matches_image(f).unwrap());
    }
    let _ = app.update(Message::Resized(SIZE));
    let _ = app.update(Message::StudioWave(WaveDo::Edit(false)));
    click(&mut app, "Take it out");
    assert!(waves::there(&inst(&app), 1) && !waves::there(&inst(&app), 2));
    let _ = app.update(Message::Undo);
    assert!(waves::there(&inst(&app), 2));
    assert_eq!(prismo_daw::ui::tips::missing(), Vec::<String>::new());
}

/// The way something moves, drawn by hand; and any dial moved by itself.
#[test]
fn drawn_motion_and_dials_that_move() {
    let _turn = PIANO.lock().unwrap_or_else(|e| e.into_inner());
    use prismo_daw::studio::{Page, mover, shapes, waves};
    use prismo_daw::ui::shaping::ShapeDo;
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::AddTrack(Kind::Instrument, Instrument::prism(None)));
    let id = app.set.tracks[0].id;
    let _ = app.update(Message::SelectTrack(id));
    let _ = app.update(Message::SetView(View::Studio));
    let inst = |app: &App| app.set.track(id).unwrap().instrument.clone();
    let click = |app: &mut App, what: &str| {
        let _ = drive(app, |ui| {
            let _ = ui.click(what).unwrap_or_else(|e| panic!("{what}: {e:?}"));
        });
    };
    let small_shot = |app: &mut App, name: &str| {
        let small = Size::new(1100.0, 700.0);
        let _ = app.update(Message::Resized(small));
        let mut ui = Simulator::with_size(settings(), small, app.view());
        let snap = ui.snapshot(&app.theme()).unwrap();
        let f = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("target/ui/{name}.png"));
        let _ = std::fs::remove_file(f.with_file_name(format!("{name}-tiny-skia.png")));
        assert!(snap.matches_image(f).unwrap());
        drop(ui);
        let _ = app.update(Message::Resized(SIZE));
    };
    // The wave goes back and forth as it's drawn.
    click(&mut app, "Back and forth");
    click(&mut app, "Draw it");
    let l = mover::lfo(&inst(&app), mover::wave(&inst(&app), 0)).unwrap();
    assert!(inst(&app).shape(l).is_none());
    let _ = app.update(Message::StudioShape(ShapeDo::Steps(8)));
    let before = inst(&app);
    let _ = drive(&mut app, |ui| {
        press(ui, Point::new(400.0, 200.0));
        let p = Point::new(900.0, 430.0);
        ui.point_at(p);
        ui.simulate([iced::Event::Mouse(mouse::Event::CursorMoved { position: p })]);
        release(ui, p);
    });
    let drawn = shapes::points(&inst(&app), l);
    assert_ne!(drawn, shapes::points(&before, l));
    let levels = drawn[..drawn.len() - 1].chunks(16).filter(|c| c.windows(2).all(|w| w[0] == w[1])).count();
    assert!(levels >= 3, "level steps: {drawn:?}");
    shot(&app, "draw-motion");
    small_shot(&mut app, "draw-motion-small");
    let _ = app.update(Message::StudioShape(ShapeDo::Use(l, "Gallop")));
    click(&mut app, "Once a note");
    assert!(shapes::once(&inst(&app), l));
    let _ = app.update(Message::Undo);
    assert!(!shapes::once(&inst(&app), l));
    click(&mut app, "Done");
    // Another dial, by its name: under the picture, second along.
    let _ = app.update(Message::StudioMoves(1));
    click(&mut app, "Each note");
    let i = inst(&app);
    let twist = mover::to(&i, Page::Wave, 0, 1).unwrap();
    assert!(matches!(mover::mover(&i, twist), mover::Mover::Note(_)));
    assert_eq!(mover::lfo(&i, mover::wave(&i, 0)), Some(l), "the wave goes on as it did");
    let _ = app.update(Message::StudioTurn(vec![(mover::FIRST, 0.8)]));
    let _ = app.update(Message::Released);
    let i = inst(&app);
    assert!((mover::dials(&i, mover::to(&i, Page::Wave, 0, 1).unwrap())[0].at - 0.8).abs() < 0.01);
    shot(&app, "moves-twist");
    // On the other pages too.
    for (page, k, how) in [(Page::Light, 0, "Back and forth"), (Page::Shape, 3, "Playing harder")] {
        let _ = app.update(Message::StudioPage(page));
        let _ = app.update(Message::StudioMoves(k));
        click(&mut app, how);
        let i = inst(&app);
        assert_ne!(mover::mover(&i, mover::to(&i, page, 0, k).unwrap()), mover::Mover::Nothing);
        shot(&app, &format!("moves-{}", page.name().to_lowercase()));
        small_shot(&mut app, &format!("moves-{}-small", page.name().to_lowercase()));
    }
    // An effect that isn't there can't be moved, till it is.
    let _ = app.update(Message::StudioPage(Page::Space));
    assert!(mover::to(&inst(&app), Page::Space, 0, 1).is_none());
    let _ = app.update(Message::StudioTurn(vec![(1, 0.5)]));
    let _ = app.update(Message::Released);
    let _ = app.update(Message::StudioMoves(1));
    click(&mut app, "Mod wheel");
    // Motion says what else moves, and goes to it.
    let _ = app.update(Message::StudioPage(Page::Motion));
    shot(&app, "also-moving");
    click(&mut app, "Fade out");
    assert_eq!(app.studio.page, Page::Shape);
    let _ = app.update(Message::StudioPage(Page::Motion));
    click(&mut app, "Draw it");
    shot(&app, "draw-motion-page");
    assert_eq!(inst(&app).at("lfo1_shape", 0.0), shapes::DRAWN);
    assert!(waves::there(&inst(&app), 0));
    assert_eq!(prismo_daw::ui::tips::missing(), Vec::<String>::new());
}

/// Two filters, and the effects in order.
#[test]
fn filters_and_effects_in_the_studio() {
    let _turn = PIANO.lock().unwrap_or_else(|e| e.into_inner());
    use prismo_daw::model::{Lane, Target};
    use prismo_daw::studio::{self, Page, effects, mover};
    use prismo_daw::ui::chain::EffectDo;
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::AddTrack(Kind::Instrument, Instrument::prism(None)));
    let id = app.set.tracks[0].id;
    let _ = app.update(Message::SelectTrack(id));
    let _ = app.update(Message::SetView(View::Studio));
    let _ = app.update(Message::StudioPage(Page::Light));
    let inst = |app: &App| app.set.track(id).unwrap().instrument.clone();
    let click = |app: &mut App, what: &str| {
        let _ = drive(app, |ui| {
            let _ = ui.click(what).unwrap_or_else(|e| panic!("{what}: {e:?}"));
        });
    };
    let small_shot = |app: &mut App, name: &str| {
        let small = Size::new(1100.0, 700.0);
        let _ = app.update(Message::Resized(small));
        let mut ui = Simulator::with_size(settings(), small, app.view());
        let snap = ui.snapshot(&app.theme()).unwrap();
        let f = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("target/ui/{name}.png"));
        let _ = std::fs::remove_file(f.with_file_name(format!("{name}-tiny-skia.png")));
        assert!(snap.matches_image(f).unwrap());
        drop(ui);
        let _ = app.update(Message::Resized(SIZE));
    };
    // A second filter, with dials and movement of its own.
    let first = inst(&app).at("f1_cutoff", 0.0);
    click(&mut app, "Add another filter");
    assert!(studio::two_filters(&inst(&app)));
    let _ = app.update(Message::StudioTurn(vec![(0, 0.5), (3, 0.4)]));
    let _ = app.update(Message::Released);
    click(&mut app, "Back and forth");
    let i = inst(&app);
    assert_eq!(i.at("f1_cutoff", 0.0), first, "the first is as it was");
    assert!((i.at("f2_cutoff", 0.0) - 632.0).abs() < 10.0, "{}", i.at("f2_cutoff", 0.0));
    assert!(mover::lfo(&i, mover::to(&i, Page::Light, 1, 0).unwrap()).is_some());
    assert_eq!(mover::mover(&i, mover::to(&i, Page::Light, 0, 0).unwrap()), mover::Mover::Nothing);
    shot(&app, "two-filters");
    small_shot(&mut app, "two-filters-small");
    click(&mut app, "Side by side");
    assert_eq!(inst(&app).at("route", 0.0), 1.0);
    click(&mut app, "Take it out");
    assert!(!studio::two_filters(&inst(&app)));
    // Effects: none yet, then a few.
    let _ = app.update(Message::StudioPage(Page::Effects));
    shot(&app, "effects-none");
    for kind in ["distortion", "delay", "reverb"] {
        let _ = app.update(Message::StudioEffect(EffectDo::Add(kind)));
    }
    assert_eq!(app.studio.effect, 3);
    let _ = app.update(Message::StudioEffect(EffectDo::Of(1)));
    click(&mut app, "Each note");
    let _ = app.update(Message::StudioTurn(vec![(effects::MORE, 0.7)]));
    let _ = app.update(Message::Released);
    click(&mut app, "Highs");
    assert_eq!(inst(&app).at("fx1_place", 0.0), 5.0);
    let lane = Lane { target: Target::Instrument { id: "fx1_a".into() }, points: vec![], on: true };
    app.set.track_mut(id).unwrap().automation.push(lane);
    shot(&app, "effects");
    small_shot(&mut app, "effects-small");
    // Dragged past the others: it's last, still what's worked on, and what moves it and what's
    // drawn for it are there too.
    let before = inst(&app);
    let _ = drive(&mut app, |ui| {
        press(ui, Point::new(300.0, 360.0));
        let p = Point::new(780.0, 370.0);
        ui.point_at(p);
        ui.simulate([iced::Event::Mouse(mouse::Event::CursorMoved { position: p })]);
        release(ui, p);
    });
    let i = inst(&app);
    let names = |i: &Instrument| effects::chain(i).into_iter().map(|n| effects::name(i, n)).collect::<Vec<_>>();
    assert_eq!(names(&i), ["Delay", "Reverb", "Distortion"]);
    assert_eq!((app.studio.effect, i.at("fx3_place", 0.0)), (3, 5.0));
    assert!(matches!(mover::mover(&i, mover::to(&i, Page::Effects, 3, 0).unwrap()), mover::Mover::Note(_)));
    assert_eq!(app.set.track(id).unwrap().automation[0].target, Target::Instrument { id: "fx3_a".into() });
    let _ = app.update(Message::Undo);
    assert_eq!(inst(&app), before);
    let _ = app.update(Message::StudioEffect(EffectDo::Of(1)));
    click(&mut app, "Later");
    assert_eq!(names(&inst(&app)), ["Delay", "Distortion", "Reverb"]);
    click(&mut app, "Take it out");
    assert_eq!(names(&inst(&app)), ["Delay", "Reverb"]);
    assert!(app.set.track(id).unwrap().automation.is_empty());
    // All there's room for.
    for d in effects::all().chain(effects::all()).take(10) {
        let _ = app.update(Message::StudioEffect(EffectDo::Add(d.kind)));
    }
    assert_eq!(effects::chain(&inst(&app)).len(), effects::MOST);
    small_shot(&mut app, "effects-full-small");
    shot(&app, "effects-full");
    let _ = app.update(Message::StudioPage(Page::Motion));
    assert_eq!(prismo_daw::ui::tips::missing(), Vec::<String>::new());
}

/// A table that turns into another, and dials moved as fast as sound.
#[test]
fn a_morph_and_movement_as_fast_as_sound() {
    let _turn = PIANO.lock().unwrap_or_else(|e| e.into_inner());
    use prismo_daw::studio::{Page, mover, waves};
    use prismo_daw::ui::waves::WaveDo;
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::AddTrack(Kind::Instrument, Instrument::prism(None)));
    let id = app.set.tracks[0].id;
    let _ = app.update(Message::SelectTrack(id));
    let _ = app.update(Message::SetView(View::Studio));
    let inst = |app: &App| app.set.track(id).unwrap().instrument.clone();
    let click = |app: &mut App, what: &str| {
        let _ = drive(app, |ui| {
            let _ = ui.click(what).unwrap_or_else(|e| panic!("{what}: {e:?}"));
        });
    };
    let small_shot = |app: &mut App, name: &str| {
        let small = Size::new(1100.0, 700.0);
        let _ = app.update(Message::Resized(small));
        let mut ui = Simulator::with_size(settings(), small, app.view());
        let snap = ui.snapshot(&app.theme()).unwrap();
        let f = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("target/ui/{name}.png"));
        let _ = std::fs::remove_file(f.with_file_name(format!("{name}-tiny-skia.png")));
        assert!(snap.matches_image(f).unwrap());
        drop(ui);
        let _ = app.update(Message::Resized(SIZE));
    };
    let _ = app.update(Message::StudioWave(WaveDo::Table(Some("Voices"))));
    let before = inst(&app);
    let _ = app.update(Message::StudioWave(WaveDo::Morph(Some("Bells".into()))));
    let i = inst(&app);
    assert_eq!((i.morph(0).unwrap().name.as_str(), i.at("a_morph", 0.0)), ("Bells", 0.5));
    assert_eq!(i.table(0).unwrap().name, "Voices");
    let _ = app.update(Message::Undo);
    assert_eq!(inst(&app), before, "one step");
    let _ = app.update(Message::Redo);
    // Its dial moves by itself like the rest.
    let _ = app.update(Message::StudioMoves(waves::MORPH));
    click(&mut app, "Back and forth");
    let to = mover::to(&inst(&app), Page::Wave, 0, waves::MORPH).unwrap();
    let l = mover::lfo(&inst(&app), to).unwrap();
    shot(&app, "morph");
    // Up to a tone.
    let _ = app.update(Message::StudioTurn(vec![(mover::FIRST + 1, 1.0)]));
    let _ = app.update(Message::Released);
    assert!((mover::speed(&inst(&app), l, 120.0) - 1000.0).abs() < 1.0);
    small_shot(&mut app, "morph-small");
    // Another wave's table can be what it goes to.
    let _ = app.update(Message::StudioWave(WaveDo::Another));
    let _ = app.update(Message::StudioWave(WaveDo::Morph(Some("What A has".into()))));
    assert_eq!(inst(&app).morph(1).unwrap().name, "Voices");
    let _ = app.update(Message::StudioWave(WaveDo::Morph(None)));
    assert!(inst(&app).morph(1).is_none() && inst(&app).morph(0).is_some());
    // And one wave can move another.
    let _ = app.update(Message::StudioWave(WaveDo::Of(0)));
    click(&mut app, "Sound");
    let wave = mover::wave(&inst(&app), 0);
    assert_eq!(mover::mover(&inst(&app), wave), mover::Mover::Sound(36));
    shot(&app, "moved-by-sound");
    small_shot(&mut app, "moved-by-sound-small");
    click(&mut app, "Filter 1");
    assert_eq!(mover::mover(&inst(&app), wave), mover::Mover::Sound(40));
    assert_eq!(prismo_daw::ui::tips::missing(), Vec::<String>::new());
}

/// A recording in place of a table: as it is, as a cloud, or its tone.
#[test]
fn a_wave_made_from_a_recording() {
    let _turn = PIANO.lock().unwrap_or_else(|e| e.into_inner());
    use prismo_daw::studio::recorded::{From, from, waiting};
    use prismo_daw::ui::waves::WaveDo;
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::AddTrack(Kind::Instrument, Instrument::prism(None)));
    let id = app.set.tracks[0].id;
    let _ = app.update(Message::SelectTrack(id));
    let _ = app.update(Message::SetView(View::Studio));
    let inst = |app: &App| app.set.track(id).unwrap().instrument.clone();
    let ask = |app: &mut App, w| {
        let _ = app.update(Message::StudioWave(w));
    };
    let click = |app: &mut App, what: &str| {
        let _ = drive(app, |ui| {
            let _ = ui.click(what).unwrap_or_else(|e| panic!("{what}: {e:?}"));
        });
    };
    let bell = |hz: f32| -> std::sync::Arc<prismo_daw::pool::Audio> {
        let x = |i: usize| {
            let t = i as f32 / 48000.0;
            (t * hz * std::f32::consts::TAU).sin() * (0.4 + 0.3 * (t * 9.0).sin())
                + (t * hz * 3.0 * std::f32::consts::TAU).sin() * 0.2 * (-t).exp()
        };
        std::sync::Arc::new(prismo_daw::pool::Audio::new((0..144000).flat_map(|i| [x(i); 2]).collect::<Vec<f32>>()))
    };
    // Asked for with nothing to make it from, it's the file that's asked for, and nothing's changed yet.
    ask(&mut app, WaveDo::From(From::Grains));
    assert_eq!(from(&inst(&app), 0), From::Table);
    ask(&mut app, WaveDo::SampleRead("Bell".into(), Ok(bell(220.0))));
    let i = inst(&app);
    assert!(from(&i, 0) == From::Grains && i.sample(0).unwrap().note.round() == 57.0, "{:?}", i.samples());
    click(&mut app, "Back and forth");
    std::thread::sleep(std::time::Duration::from_millis(300));
    shot(&app, "wave-cloud");
    ask(&mut app, WaveDo::From(From::Tone));
    shot(&app, "wave-tone");
    ask(&mut app, WaveDo::From(From::Whole));
    click(&mut app, "Round");
    let _ = app.update(Message::StudioTurn(vec![(0, 0.2), (1, 0.4), (2, 0.8)]));
    let _ = app.update(Message::Released);
    shot(&app, "wave-whole");
    ask(&mut app, WaveDo::SampleNote(60));
    assert_eq!(inst(&app).sample(0).unwrap().note.round(), 60.0);
    // Another wave has a recording of its own, or a table.
    click(&mut app, "Add another");
    ask(&mut app, WaveDo::SampleRead("Bowl".into(), Ok(bell(330.0))));
    assert!(from(&inst(&app), 1) == From::Whole && inst(&app).samples().len() == 2);
    let small = Size::new(1100.0, 700.0);
    let _ = app.update(Message::Resized(small));
    let mut ui = Simulator::with_size(settings(), small, app.view());
    let snap = ui.snapshot(&app.theme()).unwrap();
    let f = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/ui/wave-whole-small.png");
    let _ = std::fs::remove_file(f.with_file_name("wave-whole-small-tiny-skia.png"));
    assert!(snap.matches_image(f).unwrap());
    drop(ui);
    let _ = app.update(Message::Resized(SIZE));
    ask(&mut app, WaveDo::Table(Some("Voices")));
    assert!(from(&inst(&app), 1) == From::Table && inst(&app).sample(1).is_some(), "kept, to go back to");
    // Chosen among all the controls, it says what it's waiting for.
    let _ = app.update(Message::InstParam(id, "c_type".into(), 2.0));
    assert!(waiting(&inst(&app), 2));
    let _ = app.update(Message::SetView(View::Arrange));
    let _ = app.update(Message::SetTab(Tab::Devices));
    let _ = app.update(Message::Resized(SIZE));
    let mut ui = Simulator::with_size(settings(), SIZE, app.view());
    assert!(ui.find("Wave C is silent till it has a recording").is_ok());
    drop(ui);
    assert_eq!(prismo_daw::ui::tips::missing(), Vec::<String>::new());
}

#[test]
fn the_player_and_the_tape() {
    let _turn = PIANO.lock().unwrap_or_else(|e| e.into_inner());
    use prismo_daw::selfplay::Toy;
    use prismo_daw::studio::{Page, Tune};
    use prismo_daw::ui::studio::TapeDo;
    let mut app = App::new(Set::demo(), None, false);
    let pad = app.set.tracks[0].id;
    let _ = app.update(Message::SelectTrack(pad));
    let _ = app.update(Message::SetView(View::Studio));
    let _ = app.update(Message::StudioPage(Page::Player));
    assert_eq!(app.studio.tune.unwrap().tune, Tune::Player, "it plays");
    std::thread::sleep(std::time::Duration::from_millis(700));
    shot(&app, "toy-dots");
    // A dot's put in with a click, and dragging puts in more.
    let before = app.studio.player.dots;
    let _ = drive(&mut app, |ui| {
        press(ui, Point::new(254.0, 615.0));
        ui.point_at(Point::new(394.0, 615.0));
        ui.simulate([iced::Event::Mouse(mouse::Event::CursorMoved { position: Point::new(394.0, 615.0) })]);
        release(ui, Point::new(394.0, 615.0));
    });
    let changed = before.iter().zip(&app.studio.player.dots).filter(|(a, b)| a != b).count();
    assert_eq!(changed, 2, "{:?}", app.studio.player.dots);
    for (toy, name) in [(Toy::Planets, "planets"), (Toy::Balls, "balls")] {
        let _ = app.update(Message::StudioToy(toy));
        shot(&app, &format!("toy-{name}"));
        // Kept: a clip of what it plays, after what's there.
        let n = app.set.track(pad).unwrap().clips.len();
        let _ = app.update(Message::StudioKeep);
        let t = app.set.track(pad).unwrap();
        assert_eq!(t.clips.len(), n + 1);
        let c = t.clips.last().unwrap();
        assert!(c.length == 16.0 && c.notes.len() > 4, "{} notes", c.notes.len());
        assert!(t.clips[..n].iter().all(|o| o.start + o.length <= c.start));
        for a in &c.notes {
            assert!(
                c.notes.iter().all(|b| b.key != a.key || b.start <= a.start || b.start >= a.start + a.length - 1e-9)
            );
        }
    }
    // The tape, with something on it.
    let _ = app.update(Message::StudioPage(Page::Tape));
    shot(&app, "tape-empty");
    let mut tape = prismo_daw::tape::Tape::new(96000);
    for k in 0..3 {
        let l = prismo_daw::tape::Layer::new(96000);
        let hz = [110.0, 220.0, 331.0][k];
        let sound: Vec<f32> = (0..96000)
            .flat_map(|i| {
                let t = i as f32 / 48000.0;
                let x = (t * hz * std::f32::consts::TAU).sin() * (-(t * (2.0 + k as f32)).fract() * 4.0).exp() * 0.5;
                [x, x]
            })
            .collect();
        l.take(&sound);
        tape.layers[k] = Some(l);
    }
    app.studio.machine.tape = tape;
    let _ = app.update(Message::StudioTape(TapeDo::Go(true)));
    let _ = app.update(Message::StudioTape(TapeDo::Mute(1)));
    let _ = app.update(Message::StudioTurn(vec![(0, 1.0 / 3.0), (2, 0.4)]));
    shot(&app, "tape-layers");
    assert!((app.studio.machine.tape.speed - 0.5).abs() < 1e-3, "{}", app.studio.machine.tape.speed);
    for w in [1100.0, 1280.0] {
        let size = Size::new(w, 700.0);
        let _ = app.update(Message::Resized(size));
        let mut ui = Simulator::with_size(settings(), size, app.view());
        let snap = ui.snapshot(&app.theme()).unwrap();
        let f = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("target/ui/tape-narrow{w}.png"));
        let _ = std::fs::remove_file(f.with_file_name(format!("tape-narrow{w}-tiny-skia.png")));
        assert!(snap.matches_image(f).unwrap());
    }
    let _ = app.update(Message::Resized(SIZE));
    let _ = app.update(Message::StudioTape(TapeDo::Back));
    assert!(app.studio.machine.tape.speed < 0.0);
    // Spun by hand, and let go of.
    let _ = drive(&mut app, |ui| {
        press(ui, Point::new(700.0, 500.0));
        ui.point_at(Point::new(600.0, 500.0));
        ui.simulate([iced::Event::Mouse(mouse::Event::CursorMoved { position: Point::new(600.0, 500.0) })]);
    });
    assert!(app.studio.machine.tape.speed > 0.0, "{}", app.studio.machine.tape.speed);
    let _ = app.update(Message::StudioTape(TapeDo::Spin(None)));
    assert!((app.studio.machine.tape.speed + 0.5).abs() < 1e-3);
    // Into the song, and onto the keys: twice as long, at half speed.
    let dir = std::env::temp_dir().join(format!("prismo-ui-tape-{}", std::process::id()));
    app.path = Some(dir.join("song.json"));
    let _ = app.update(Message::StudioTape(TapeDo::Song));
    let t = app.set.tracks.iter().find(|t| t.name == "Tape").expect("a track of its own");
    assert_eq!(t.kind, Kind::Audio);
    let secs = t.clips[0].length * 60.0 / app.set.tempo;
    assert!((secs - 4.0).abs() < 0.01, "{secs}");
    let _ = app.update(Message::StudioTape(TapeDo::Keys));
    assert!(app.set.tracks.iter().any(|t| t.name == "Tape keys"));
    assert_eq!(app.studio.page, Page::Recording);
    let _ = app.update(Message::SetView(View::Arrange));
    assert_eq!(prismo_daw::ui::tips::missing(), Vec::<String>::new());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn drawing_chopping_and_space_for_all() {
    let _turn = PIANO.lock().unwrap_or_else(|e| e.into_inner());
    use prismo_daw::selfplay::Toy;
    use prismo_daw::studio::{Page, chops};
    let dir = std::env::temp_dir().join(format!("prismo-ui-chop-{}", std::process::id()));
    let mut app = App::new(Set::demo(), Some(dir.join("song.json")), false);
    let (pad, drums) = (app.set.tracks[0].id, app.set.tracks[2].id);
    let _ = app.update(Message::SelectTrack(pad));
    let _ = app.update(Message::SetView(View::Studio));
    // The wavetable: one picked, then opened up.
    use prismo_daw::ui::waves::WaveDo;
    use prismo_daw::waveform::{Table, partials};
    let table = |app: &App| match &app.set.track(pad).unwrap().instrument {
        Instrument::Prism { drawn, .. } => drawn.clone(),
        _ => None,
    };
    let dial = |app: &App| app.set.track(pad).unwrap().instrument.at("a_position", 0.0);
    let to = |ui: &mut Simulator<'_, Message>, p: Point| {
        ui.point_at(p);
        ui.simulate([iced::Event::Mouse(mouse::Event::CursorMoved { position: p })]);
    };
    let _ = app.update(Message::StudioWave(WaveDo::Table(Some("Voices"))));
    assert_eq!(table(&app).unwrap().name, "Voices");
    shot(&app, "wave-voices");
    let _ = app.update(Message::StudioWave(WaveDo::Table(None)));
    assert_eq!(table(&app), None);
    let _ = drive(&mut app, |ui| {
        let _ = ui.click("Edit the waves").unwrap();
    });
    // Still, so there's more room to draw in.
    let _ = drive(&mut app, |ui| {
        let _ = ui.click("Nothing").unwrap();
    });
    let before: Table = table(&app).expect("it starts from the waves it had");
    let i = before.nearest(dial(&app));
    assert_eq!((before.waves.len(), i), (8, 1));
    shot(&app, "wave-edit");
    // Drawn on
    let _ = drive(&mut app, |ui| {
        press(ui, Point::new(300.0, 200.0));
        for (x, y) in [(500.0, 200.0), (510.0, 380.0), (760.0, 380.0), (1000.0, 220.0), (1300.0, 300.0)] {
            to(ui, Point::new(x, y));
        }
        release(ui, Point::new(1300.0, 300.0));
    });
    let after = table(&app).unwrap();
    let changed = |a: &Table, b: &Table| (0..a.waves.len()).filter(|k| a.waves[*k] != b.waves[*k]).collect::<Vec<_>>();
    assert_eq!(changed(&before, &after), [1], "only the one that's open");
    assert!(
        after.waves[1][60..120].iter().all(|v| (v - after.waves[1][60]).abs() < 0.01),
        "straight where it was drawn straight"
    );
    // A harmonic turned up.
    let _ = drive(&mut app, |ui| {
        // Each is a sixty-fourth of the width: this is the sixth.
        let x = 173.0 + 1278.0 * 5.5 / 64.0;
        press(ui, Point::new(x, 555.0));
        to(ui, Point::new(x, 530.0));
        release(ui, Point::new(x, 530.0));
    });
    let louder = |t: &Table| partials(&t.waves[1], 6)[5].0;
    let turned = table(&app).unwrap();
    assert!(louder(&turned) > louder(&after) + 0.1, "{} {}", louder(&after), louder(&turned));
    // The last one picked along the bottom, and one more after it.
    let _ = drive(&mut app, |ui| {
        press(ui, Point::new(172.0 + 126.0 * 7.5, 680.0));
        release(ui, Point::new(172.0 + 126.0 * 7.5, 680.0));
    });
    assert_eq!(dial(&app), 1.0);
    let _ = drive(&mut app, |ui| press(ui, Point::new(172.0 + 126.0 * 8.0 + 20.0, 680.0)));
    let t = table(&app).unwrap();
    assert_eq!((t.waves.len(), t.waves[8] == t.waves[7], t.nearest(dial(&app))), (9, true, 8));
    let _ = app.update(Message::StudioWave(WaveDo::Shape("Square")));
    let _ = app.update(Message::StudioWave(WaveDo::Move(8, 0)));
    assert_eq!(table(&app).unwrap().waves[0], prismo_daw::waveform::shape("Square"));
    assert_eq!(dial(&app), 0.0, "the dial goes with it");
    let _ = app.update(Message::StudioTurn(vec![(1, 0.7)]));
    let _ = app.update(Message::Released);
    shot(&app, "own-wave");
    let _ = app.update(Message::StudioTurn(vec![(1, 0.5)]));
    let _ = app.update(Message::Released);
    let _ = app.update(Message::StudioWave(WaveDo::Remove(0)));
    assert_eq!(table(&app).unwrap().waves.len(), 8);
    let small = Size::new(1100.0, 700.0);
    let _ = app.update(Message::Resized(small));
    let mut ui = Simulator::with_size(settings(), small, app.view());
    let snap = ui.snapshot(&app.theme()).unwrap();
    let f = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/ui/wave-small.png");
    let _ = std::fs::remove_file(f.with_file_name("wave-small-tiny-skia.png"));
    assert!(snap.matches_image(f).unwrap());
    drop(ui);
    let _ = app.update(Message::Resized(SIZE));
    // It's all there in the code, and in a project.
    let i = app.set.track(pad).unwrap().instrument.clone();
    let back = prismo_daw::ui::instrument_from(&prismo_daw::ui::written(&i)).unwrap();
    let Instrument::Prism { drawn: Some(b), .. } = back else { panic!() };
    assert_eq!(b.waves.len(), 8);
    let kept: Instrument = serde_json::from_str(&serde_json::to_string(&i).unwrap()).unwrap();
    assert!(matches!(kept, Instrument::Prism { drawn: Some(k), .. } if k == b));
    // A table from a sound.
    std::fs::create_dir_all(&dir).unwrap();
    let wav = dir.join("hum.wav");
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 44100,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(&wav, spec).unwrap();
    for i in 0..44100 {
        let t = i as f32 / 44100.0 * 150.0 * std::f32::consts::TAU;
        w.write_sample(((t.sin() + (t * 2.0).sin() * i as f32 / 44100.0) * 12000.0) as i16).unwrap();
    }
    w.finalize().unwrap();
    let _ = app.update(Message::StudioWave(WaveDo::Read(prismo_daw::ui::waves::read(&wav, 48000.0))));
    let t = table(&app).unwrap();
    assert_eq!((t.name.as_str(), t.waves.len()), ("hum", 16));
    let _ = app.update(Message::Undo);
    assert_eq!((table(&app).unwrap().name.as_str(), table(&app).unwrap().waves.len()), ("Yours", 8));
    let _ = app.update(Message::StudioWave(WaveDo::Edit(false)));
    // The toys
    let _ = app.update(Message::StudioPage(Page::Player));
    std::thread::sleep(std::time::Duration::from_millis(900));
    for (toy, name) in [(Toy::Rain, "rain"), (Toy::Pendulums, "pendulums"), (Toy::Frog, "frog")] {
        let _ = app.update(Message::StudioToy(toy));
        shot(&app, &format!("toy-{name}"));
    }
    let _ = app.update(Message::Resized(Size::new(1100.0, 700.0)));
    let mut ui = Simulator::with_size(settings(), Size::new(1100.0, 700.0), app.view());
    let snap = ui.snapshot(&app.theme()).unwrap();
    let f = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/ui/small-toys.png");
    let _ = std::fs::remove_file(f.with_file_name("small-toys-tiny-skia.png"));
    assert!(snap.matches_image(f).unwrap());
    drop(ui);
    let _ = app.update(Message::Resized(SIZE));
    // A room for the drums: the track's own effects, put on when they're asked for.
    let _ = app.update(Message::SelectTrack(drums));
    let _ = app.update(Message::StudioPage(Page::Space));
    let had = app.set.track(drums).unwrap().devices.len();
    let _ = app.update(Message::StudioTurn(vec![(0, 0.0)]));
    assert_eq!(app.set.track(drums).unwrap().devices.len(), had, "none of it needs no effect");
    let _ = app.update(Message::StudioTurn(vec![(0, 0.4), (1, 0.6)]));
    let _ = app.update(Message::StudioTurn(vec![(0, 0.5), (1, 0.5)]));
    let _ = app.update(Message::Released);
    let t = app.set.track(drums).unwrap();
    let mix = |kind: &str| t.devices.iter().filter(|d| d.kind == kind).map(|d| d.params[0]).collect::<Vec<_>>();
    assert_eq!((mix("delay"), mix("reverb")), (vec![0.5], vec![0.5]));
    let echo = t.devices.iter().find(|d| d.kind == "delay").unwrap();
    assert_eq!(prismo_daw::devices::spec("delay").unwrap().params[6].show(echo.params[6]), "1/8D");
    let id = echo.id;
    let _ = app.update(Message::StudioTurn(vec![(2, 0.6)]));
    let _ = app.update(Message::Released);
    let v = app.set.device(id).unwrap().1.params[6];
    assert_eq!(prismo_daw::devices::spec("delay").unwrap().params[6].show(v), "1/4");
    shot(&app, "studio-room");
    // A beat, chopped a piece a key.
    let beat: Vec<f32> = (0..96000)
        .flat_map(|i| {
            let t = i as f32 / 48000.0;
            let k = (t * 2.0) as usize;
            let x = (t * [90.0, 400.0, 130.0, 700.0][k.min(3)] * std::f32::consts::TAU).sin()
                * (-(t * 2.0).fract() * 6.0).exp()
                * 0.7;
            [x, x]
        })
        .collect();
    let beat = std::sync::Arc::new(prismo_daw::pool::Audio::new(beat));
    let _ = app.update(Message::KeysFromRead("Beat".into(), Ok(beat)));
    let id = app.set.tracks.iter().find(|t| t.name == "Beat keys").unwrap().id;
    let _ = app.update(Message::StudioPage(Page::Recording));
    let _ = drive(&mut app, |ui| {
        let _ = ui.click("Chopped up").unwrap();
    });
    let pieces = |app: &App| chops(&app.set.track(id).unwrap().instrument).len();
    assert_eq!(pieces(&app), 4);
    let m = drive(&mut app, |ui| press(ui, Point::new(900.0, 400.0)));
    assert!(matches!(m[..], [Message::StudioPiece(2)]), "{m:?}");
    shot(&app, "chopped");
    let _ = app.update(Message::StudioTurn(vec![(0, 7.0 / 15.0)]));
    let _ = app.update(Message::Released);
    assert_eq!(pieces(&app), 8);
    let _ = app.update(Message::StudioChop(false));
    assert_eq!(pieces(&app), 0);
    let _ = app.update(Message::SetView(View::Arrange));
    assert_eq!(prismo_daw::ui::tips::missing(), Vec::<String>::new());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_modular_is_played_by_voltage() {
    let mut app = App::new(Set::demo(), None, false);
    let port = prismo_daw::volts::PORTS[0];
    app.wires.gear = vec![port.into()];
    let _ = app.update(Message::AddTrack(Kind::Instrument, prismo_daw::model::Instrument::gear(port)));
    let _ = app.update(Message::SetTab(Tab::Devices));
    shot(&app, "modular");
    drive(&mut app, |ui| {
        assert!(ui.find("Channel").is_err(), "it has no channels");
        assert!(ui.find("It has no controls to show here. Its window has them all").is_err());
        assert!(ui.find("Main controls").is_err(), "nor kinds of control to pick from");
        assert!(ui.find("Heard from").is_ok());
    });
    // It goes with the song, and it's written out without it.
    let again = Set::from_json(&app.set.to_json()).unwrap();
    assert_eq!(again.tracks.last().unwrap().instrument, app.set.tracks.last().unwrap().instrument);
    assert_eq!(prismo_daw::volts::ports(2).count(), 0);
    assert_eq!(prismo_daw::volts::ports(6).last(), Some(prismo_daw::volts::PORTS[1]));
}

/// Every page says what it's for before it's opened, and a dial's movement says whose it is, however
/// small the window.
#[test]
fn the_studio_explains_itself() {
    let mut app = App::new(Set::demo(), None, false);
    let pad = app.set.tracks[0].id;
    let _ = app.update(Message::SelectTrack(pad));
    let _ = app.update(Message::SetView(View::Studio));
    let small = Size::new(1100.0, 700.0);
    for size in [SIZE, small] {
        let _ = app.update(Message::Resized(size));
        let mut ui = Simulator::with_size(settings(), size, app.view());
        for p in prismo_daw::studio::pages(&app.set.tracks[0].instrument) {
            let (name, what) = (ui.find(p.name()), ui.find(p.what()));
            assert!(name.is_ok() && what.is_ok(), "{}", p.name());
            let foot = what.unwrap().bounds();
            assert!(foot.y + foot.height < size.height - 30.0, "{} is off the bottom", p.name());
        }
    }
    drive(&mut app, |ui| {
        ui.click("Back and forth").unwrap();
    });
    let mut ui = Simulator::with_size(settings(), small, app.view());
    assert!(ui.find("Wave moved by").is_ok() && ui.find("In time").is_ok() && ui.find("Draw it").is_ok());
}
