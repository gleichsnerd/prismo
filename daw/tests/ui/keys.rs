// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The computer's keyboard, and the mouse's habits.

use super::*;

/// Every key shown anywhere is one that works, and does what it's shown beside.
#[test]
fn keys_shown_are_keys_that_work() {
    use prismo_daw::ui::{keys, palette, tips};
    let mut app = App::new(Set::demo(), None, false);
    app.track = Some(app.set.tracks[0].id);
    for (_, list) in keys::ALL {
        for s in *list {
            if let keys::Act::Do(m) = s.act {
                assert!(keys::of(&m()).is_some(), "{}", s.what);
                // A button that does the same shows the same keys.
                if let Some((_, k)) = tips::about(&m()).and_then(|_| tips::tip_for(&m())) {
                    assert_eq!(k, keys::of(&m()).unwrap(), "{}", s.what);
                }
            }
        }
    }
    let id = app.track.unwrap();
    for m in [Message::Mute(id), Message::Solo(id), Message::Arm(id)] {
        let k = tips::tip_for(&m).unwrap().1;
        let keys::Act::Fit(does) = keys::find(k).unwrap().act else { panic!() };
        assert_eq!(format!("{:?}", does(&app).unwrap()), format!("{m:?}"));
    }
    for (name, k, m) in palette::matches(&app, "") {
        assert_eq!(k, keys::of(&m).map(tips::keys).unwrap_or_default(), "{name}");
    }
}

#[test]
fn getting_about_by_keyboard() {
    let mut app = App::new(Set::demo(), None, false);
    let ids: Vec<u64> = app.set.tracks.iter().map(|t| t.id).collect();
    app.track = None;
    key(&mut app, "Down");
    assert_eq!(app.track, Some(ids[0]));
    key(&mut app, "Down");
    assert_eq!(app.track, Some(ids[1]));
    key(&mut app, "M");
    assert!(app.set.tracks[1].mute && !app.set.tracks[0].mute);
    key(&mut app, "Up");
    key(&mut app, "Up");
    assert_eq!(app.track, Some(ids[0]), "the top is the top");
    // The playhead goes along the grid, and by bars.
    key(&mut app, "Right");
    assert_eq!(app.playhead, 1.0);
    key(&mut app, "Shift+Right");
    assert_eq!(app.playhead, 4.0);
    key(&mut app, "Right");
    key(&mut app, "Shift+Left");
    assert_eq!(app.playhead, 4.0, "to this bar's start first");
    key(&mut app, "Shift+Left");
    key(&mut app, "Left");
    assert_eq!(app.playhead, 0.0);
    key(&mut app, "3");
    assert_eq!(app.tab, Tab::Editor);
    // Nothing gets through a dialog but what puts it away.
    key(&mut app, "?");
    shot(&app, "keys");
    key(&mut app, "M");
    assert!(!app.set.tracks[0].mute);
    key(&mut app, "?");
    assert!(app.help.is_none());
    // The command finder's list, by its arrows.
    key(&mut app, "Cmd+K");
    let _ = app.update(Message::PaletteQuery("track".into()));
    key(&mut app, "Down");
    key(&mut app, "Down");
    assert_eq!(app.palette.as_ref().unwrap().1, 2);
    key(&mut app, "Escape");
    assert!(app.palette.is_none());
}

/// The computer's keyboard plays the chosen track, and lets go when it should.
#[test]
fn letters_are_notes() {
    let _turn = PIANO.lock().unwrap_or_else(|e| e.into_inner());
    use prismo_daw::ui::piano::{Press, press};
    let mut app = App::new(Set::demo(), None, false);
    let (bass, drums) = (app.set.tracks[1].id, app.set.tracks[2].id);
    let _ = app.update(Message::SelectTrack(bass));
    let stroke = |code, on: bool| {
        use iced::keyboard::{Event, Key, Location, Modifiers, key::Physical};
        let (key, physical_key, location) = (Key::Unidentified, Physical::Code(code), Location::Standard);
        let modifiers = Modifiers::empty();
        press(&match on {
            true => Event::KeyPressed {
                key: key.clone(),
                modified_key: key,
                physical_key,
                location,
                modifiers,
                text: None,
                repeat: false,
            },
            false => Event::KeyReleased { key: key.clone(), modified_key: key, physical_key, location, modifiers },
        })
    };
    use iced::keyboard::key::Code;
    assert_eq!(stroke(Code::KeyS, true), None, "a shortcut until it's asked for");
    let _ = app.update(Message::TogglePiano);
    assert_eq!(stroke(Code::KeyS, true), Some(Press::Note(2, true)));
    assert_eq!(stroke(Code::KeyS, false), Some(Press::Note(2, false)));
    assert_eq!(stroke(Code::KeyR, true), None, "R still records");
    let _ = app.update(Message::Piano(Press::Note(0, true)));
    let _ = app.update(Message::Piano(Press::Note(4, true)));
    let _ = app.update(Message::Piano(Press::Note(4, true)));
    assert_eq!(app.notes_held(), [36, 40], "a bass plays low, and held is held once");
    shot(&app, "piano-notes");
    let _ = app.update(Message::Piano(Press::Octave(1)));
    assert!(app.notes_held().is_empty(), "nothing's left sounding");
    let _ = app.update(Message::Piano(Press::Note(0, true)));
    assert_eq!(app.notes_held(), [48]);
    let _ = app.update(Message::SelectTrack(drums));
    assert!(app.notes_held().is_empty());
    shot(&app, "piano-drums");
    let _ = app.update(Message::TogglePiano);
    assert_eq!(stroke(Code::KeyS, true), None);
}

/// A key that's only tapped sounds for long enough to be heard, and then stops; one that's held stops when it's
/// let go of.
#[test]
fn a_tap_is_heard() {
    use futures::StreamExt;
    use prismo_daw::ui::piano::Press;
    use std::time::{Duration, Instant};
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SelectTrack(app.set.tracks[0].id));
    let _ = app.update(Message::TogglePiano);
    let press = |app: &mut App, on: bool| app.update(Message::Piano(Press::Note(0, on)));
    let _ = press(&mut app, true);
    let began = Instant::now();
    let first = press(&mut app, false);
    assert_eq!(app.notes_held().len(), 1, "it's hardly begun");
    // What's to come of it: that note's end, when it's had its time.
    let comes = |task| {
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let mut s = iced_test::runtime::task::into_stream(task).expect("something to come");
            loop {
                match s.next().await.expect("a message") {
                    iced_test::runtime::Action::Output(m) => return m,
                    _ => continue,
                }
            }
        })
    };
    let end = comes(first);
    assert!(began.elapsed() >= Duration::from_millis(95), "{:?}", began.elapsed());
    // Tapped again meanwhile, it's a new note: the first one's end isn't the end of it.
    let _ = press(&mut app, true);
    let _ = app.update(end);
    assert_eq!(app.notes_held().len(), 1);
    let second = press(&mut app, false);
    let end = comes(second);
    let _ = app.update(end);
    assert!(app.notes_held().is_empty());
    // Held, there's nothing to wait for.
    let _ = press(&mut app, true);
    std::thread::sleep(Duration::from_millis(120));
    let _ = press(&mut app, false);
    assert!(app.notes_held().is_empty());
}

/// Enter's the end of writing: what's pressed next is for the song, not the box.
#[test]
fn enter_finishes_with_a_box() {
    use iced::keyboard::key::Named;
    let mut app = App::new(Set::demo(), None, false);
    let went = drive(&mut app, |ui| {
        ui.click("First light").expect("the song's name");
        let _ = ui.tap_key(Named::Enter);
        let _ = ui.typewrite(" x");
    });
    assert!(!went.iter().any(|m| matches!(m, Message::SetName(_))), "{went:?}");
    // The tempo's the same.
    let went = drive(&mut app, |ui| {
        ui.click("112.0").expect("the tempo");
        let _ = ui.typewrite("9");
        let _ = ui.tap_key(Named::Enter);
        let _ = ui.typewrite(" 7");
    });
    assert_eq!(went.iter().filter(|m| matches!(m, Message::TempoInput(_))).count(), 1, "{went:?}");
}

/// So is a click anywhere else.
#[test]
fn a_click_away_finishes_with_a_box() {
    let mut app = App::new(Set::demo(), None, false);
    let pad = app.set.tracks[0].id;
    let clip = app.set.tracks[0].clips[0].id;
    for (tab, view) in [(Tab::Devices, View::Arrange), (Tab::Editor, View::Arrange), (Tab::Browse, View::Mixer)] {
        let _ = app.update(Message::OpenTrack(pad));
        let _ = app.update(Message::OpenClip(clip));
        let _ = app.update(Message::SetView(view));
        let _ = app.update(Message::SetTab(tab));
        for y in [90.0, 130.0, 200.0, 400.0, 480.0, 620.0, 660.0, 800.0, 921.0] {
            for x in [30.0, 140.0, 330.0, 700.0, 1200.0] {
                let name = app.set.name.clone();
                let mut ui = Simulator::with_size(settings(), SIZE, app.view());
                ui.click(name.as_str()).expect("the song's name");
                click(&mut ui, Point::new(x, y));
                let _ = ui.typewrite("z");
                let went: Vec<Message> = ui.into_messages().collect();
                assert!(!went.iter().any(|m| matches!(m, Message::SetName(_))), "{tab:?} {view:?} {x} {y}: {went:?}");
            }
        }
    }
}

/// Scrolling scrolls: no knob turns under it, and a wheel moves a row that goes on sideways.
#[test]
fn a_wheel_only_scrolls() {
    let wheel = |y| {
        iced::Event::Mouse(iced::mouse::Event::WheelScrolled { delta: iced::mouse::ScrollDelta::Lines { x: 0.0, y } })
    };
    let mut app = App::new(Set::demo(), None, false);
    let pad = app.set.tracks[0].id;
    let _ = app.update(Message::OpenTrack(pad));
    for kind in ["reverb", "delay", "chorus", "compressor"] {
        let _ = app.update(Message::AddDevice(pad, kind.into()));
    }
    // Over every part of the panel, each time afresh: once a row's moving, nothing in it hears the wheel.
    for x in (110..1480).step_by(89) {
        for y in [600, 650, 700, 760, 820] {
            let mut ui = Simulator::with_size(settings(), SIZE, app.view());
            ui.point_at(Point::new(x as f32, y as f32));
            let _ = ui.simulate([wheel(-1.0)]);
            let turned: Vec<_> = ui.into_messages().filter(|m| !matches!(m, Message::LanesScrolled(_))).collect();
            assert!(turned.is_empty(), "{x} {y}: {turned:?}");
        }
    }
    // The row goes along: what's drawn isn't what was.
    let mut ui = Simulator::with_size(settings(), SIZE, app.view());
    let before = ui.find("Reverb").map(|b| b.bounds());
    ui.point_at(Point::new(700.0, 780.0));
    let was = ui.snapshot(&app.theme()).unwrap();
    let _ = ui.simulate([wheel(-6.0)]);
    let is = ui.snapshot(&app.theme()).unwrap();
    let dir = std::env::temp_dir().join(format!("prismo-wheel-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    assert!(was.matches_image(dir.join("row.png")).unwrap());
    assert!(!is.matches_image(dir.join("row.png")).unwrap(), "it stayed where it was: {before:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// On a Mac, a click with Ctrl held is a right click: on a track, a clip, a knob and a note alike.
#[test]
fn ctrl_clicks_open_menus() {
    use iced::keyboard::{Event as Key, Modifiers};
    use iced::mouse::{Button, Event as Mouse};
    let mut app = App::new(Set::demo(), None, false);
    let pad = app.set.tracks[0].id;
    let _ = app.update(Message::OpenTrack(pad));
    let go = |app: &App, p: Point, by: &[iced::Event]| {
        let mut ui = Simulator::with_size(settings(), SIZE, app.view());
        ui.point_at(p);
        let _ = ui.simulate(by.to_vec());
        ui.into_messages().map(|m| format!("{m:?}")).collect::<Vec<_>>()
    };
    let mouse = iced::Event::Mouse;
    let keys = |m| iced::Event::Keyboard(Key::ModifiersChanged(m));
    let right = [mouse(Mouse::ButtonPressed(Button::Right)), mouse(Mouse::ButtonReleased(Button::Right))];
    let left = [mouse(Mouse::ButtonPressed(Button::Left)), mouse(Mouse::ButtonReleased(Button::Left))];
    let ctrl = [keys(Modifiers::CTRL), left[0].clone(), keys(Modifiers::empty()), left[1].clone()];
    let mut menus = 0;
    for p in [(40.0, row_y(0) - 20.0), (400.0, row_y(0)), (1000.0, row_y(1)), (110.0, 650.0)] {
        let p = Point::new(p.0, p.1);
        prismo_daw::ui::say::CTRL_CLICKS.set(true);
        let (a, b, c) = (go(&app, p, &right), go(&app, p, &ctrl), go(&app, p, &left));
        assert_eq!(a, b, "{p:?}");
        assert_ne!(b, c, "{p:?}: an ordinary click stays one");
        menus += a.iter().any(|m| m.contains("Menu")) as usize;
        // Elsewhere, Ctrl's for choosing several.
        prismo_daw::ui::say::CTRL_CLICKS.set(false);
        assert_ne!(go(&app, p, &ctrl), a, "{p:?}");
    }
    assert!(menus >= 3, "{menus}");
}

/// A number's typed as anyone would: rubbed out, written again, and taken when it's done.
#[test]
fn numbers_can_be_typed() {
    use iced::keyboard::key::Named;
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::Seek(8.0));
    let _ = app.update(Message::AddTempo);
    let _ = app.update(Message::AddMeter);
    let _ = app.update(Message::SetTab(Tab::Song));
    // The page is made anew after each key, as it is in the window.
    let box_at = |app: &App, name: &str| {
        let mut ui = Simulator::with_size(settings(), SIZE, app.view());
        let b = ui.find(name).unwrap_or_else(|_| panic!("no {name}")).bounds();
        Point::new(b.x - 50.0, b.y + 8.0)
    };
    let keys = |app: &mut App, at: Point, ks: &str, end: Option<Named>| {
        for k in ks.chars() {
            drive(app, |ui| {
                click(ui, at);
                let _ = ui.tap_key(Named::End);
                if k == '<' {
                    let _ = ui.tap_key(Named::Backspace);
                } else {
                    let _ = ui.typewrite(&k.to_string());
                }
            });
        }
        drive(app, |ui| {
            click(ui, at);
            match end {
                Some(k) => drop(ui.tap_key(k)),
                None => click(ui, Point::new(1000.0, 480.0)),
            }
        });
    };
    let at = box_at(&app, "Gradually");
    keys(&mut app, at, "<<<<<90", Some(Named::Enter));
    assert_eq!(app.set.tempo_changes[0].bpm, 90.0);
    keys(&mut app, at, "<<<<87,5", None);
    assert_eq!(app.set.tempo_changes[0].bpm, 87.5, "a click elsewhere takes it too");
    keys(&mut app, at, "<<<<60", Some(Named::Escape));
    assert_eq!(app.set.tempo_changes[0].bpm, 87.5, "Escape leaves it");
    keys(&mut app, at, "<<<<fast", Some(Named::Enter));
    assert!(app.set.tempo_changes[0].bpm == 87.5 && app.status.contains("from 20 to 400"), "{}", app.status);
    // The song's own, at the top.
    let top = {
        let mut ui = Simulator::with_size(settings(), SIZE, app.view());
        ui.find("112.0").expect("the tempo").bounds().center()
    };
    keys(&mut app, top, "<<<<<95", None);
    assert_eq!((app.set.tempo, app.tempo_text()), (95.0, "95.0"));
    keys(&mut app, top, "<<<<9999", None);
    assert_eq!((app.set.tempo, app.tempo_text()), (95.0, "95.0"));
    keys(&mut app, top, "<<<<70", Some(Named::Escape));
    assert_eq!((app.set.tempo, app.tempo_text()), (95.0, "95.0"));
    // A waltz from here on.
    let four = {
        let mut ui = Simulator::with_size(settings(), SIZE, app.view());
        let slash = ui.find("/").expect("the time signature").bounds();
        Point::new(slash.x - 20.0, slash.y + 8.0)
    };
    keys(&mut app, four, "<3", Some(Named::Enter));
    assert_eq!((app.set.meters[0].num, app.set.meters[0].den), (3, 4), "{}", app.status);
}

/// Escape while a name's being written gives back the one there was, with nothing to undo.
#[test]
fn escape_gives_the_name_back() {
    let mut app = App::new(Set::demo(), None, false);
    let (t, c) = (app.set.tracks[1].id, app.set.tracks[1].clips[0].id);
    let _ = app.update(Message::OpenClip(c));
    let _ = app.update(Message::Rename(Some(t)));
    let boxes = [("Track name", Some("rename")), ("Project name", None), ("Clip name", None)];
    for (what, id) in boxes {
        let mut spot = None;
        drive(&mut app, |ui| {
            spot = match (id, what) {
                (Some(id), _) => ui.find(iced_test::selector::id(id)).ok().map(|b| b.bounds().center()),
                (_, "Project name") => Some(Point::new(120.0, 23.0)),
                _ => Some(Point::new(80.0, ui.find("Loop while I work").unwrap().bounds().center_y())),
            };
        });
        let spot = spot.unwrap();
        drive(&mut app, |ui| {
            click(ui, spot);
            ui.typewrite("zz");
        });
        assert_ne!(app.set, Set::demo(), "{what} was written in");
        drive(&mut app, |ui| {
            click(ui, spot);
            ui.tap_key(iced::keyboard::key::Named::Escape);
        });
        assert_eq!(app.set, Set::demo(), "{what}");
        assert!(app.renaming.is_none() && app.open == Some(c));
        let _ = app.update(Message::Undo);
        assert_eq!(app.set, Set::demo());
    }
    // Enter keeps it
    let _ = app.update(Message::Rename(Some(t)));
    let _ = app.update(Message::RenameTrack(t, "Low".into()));
    let _ = app.update(Message::Rename(None));
    let _ = app.update(Message::NameBack);
    assert_eq!(app.set.track(t).unwrap().name, "Low");
}

/// A double click may be a slow one. And what's just been made isn't deleted by taking hold of it.
#[test]
fn slow_double_clicks_count() {
    let twice = |app: &mut App, p: Point, wait: u64| {
        let mut ui = Simulator::with_size(settings(), SIZE, app.view());
        click(&mut ui, p);
        std::thread::sleep(std::time::Duration::from_millis(wait));
        click(&mut ui, p);
        for m in ui.into_messages().collect::<Vec<_>>() {
            let _ = app.update(m);
        }
    };
    let clip = Point::new(500.0, row_y(1));
    for (wait, opens) in [(380, true), (650, false)] {
        let mut app = App::new(Set::demo(), None, false);
        twice(&mut app, clip, wait);
        assert_eq!(app.open.is_some(), opens, "{wait} ms apart");
    }
    // A name
    let mut app = App::new(Set::demo(), None, false);
    twice(&mut app, Point::new(40.0, row_y(1) - 22.0), 380);
    assert_eq!(app.renaming, Some(app.set.tracks[1].id));
    // A note that's made and pressed again is still there.
    let mut app = App::new(Set::demo(), None, false);
    let keys = app.set.tracks[3].clips[0].id;
    let _ = app.update(Message::OpenClip(keys));
    let n = app.set.clip(keys).unwrap().1.notes.len();
    let empty = Point::new(1300.0, PANEL_TOP + 60.0);
    drive(&mut app, |ui| click(ui, empty));
    assert_eq!(app.set.clip(keys).unwrap().1.notes.len(), n + 1);
    drive(&mut app, |ui| click(ui, empty));
    assert_eq!(app.set.clip(keys).unwrap().1.notes.len(), n + 1);
}

/// Keys say what they did: what's cut isn't gone, and a track that's made may not be in sight.
#[test]
fn keys_say_what_they_did() {
    use prismo_daw::ui::View;
    let mut app = App::new(Set::demo(), None, false);
    let key = |app: &mut App, k: &str| drop(app.update(Message::Key(k.into())));
    let (t, c) = (app.set.tracks[3].id, app.set.tracks[3].clips[0].id);
    let _ = app.update(Message::SelectTrack(t));
    let _ = app.update(Message::SelectClip(Some(c)));
    key(&mut app, "Cmd+X");
    assert!(app.status.starts_with("Cut the clip. ") && app.set.clip(c).is_none(), "{}", app.status);
    key(&mut app, "Cmd+V");
    assert_eq!(app.set.tracks[3].clips.len(), 1);
    // Notes, too
    let c = app.set.tracks[3].clips[0].id;
    let _ = app.update(Message::OpenClip(c));
    let n = app.set.clip(c).unwrap().1.notes.len();
    key(&mut app, "Cmd+A");
    key(&mut app, "Cmd+X");
    assert!(app.status.starts_with(&format!("Cut {n} notes. ")), "{}", app.status);
    key(&mut app, "Cmd+V");
    assert_eq!(app.set.clip(c).unwrap().1.notes.len(), n);
    // Near the end, some don't fit, and that's said.
    let (start, long) = app.set.clip(c).map(|(_, c)| (c.start, c.length)).unwrap();
    key(&mut app, "Cmd+A");
    key(&mut app, "Cmd+C");
    let _ = app.update(Message::Seek(start + long - 1.0));
    key(&mut app, "Cmd+V");
    assert!(app.status.starts_with("Only ") && app.status.contains(&format!("of {n} notes fit")), "{}", app.status);
    let name = app.set.tracks[3].name.clone();
    key(&mut app, "Shift+Cmd+D");
    assert!(app.status.starts_with(&format!("{name} 2 is a copy of {name}. ")), "{}", app.status);
    // Where tracks are listed, one more is seen; elsewhere it's said.
    for (view, says) in [(View::Arrange, false), (View::Mixer, false), (View::Studio, true), (View::Stage, true)] {
        let _ = app.update(Message::SetView(view));
        key(&mut app, "Cmd+T");
        assert_eq!(app.status.contains("is a new track. It's in Arrange"), says, "{view:?}: {}", app.status);
    }
}
