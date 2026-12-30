// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Damaged projects: a song with something of everything in it, one thing in its file spoiled at a time.
//! Each opens and can be seen, played and saved, or is turned down; none of them stops Prismo.

use std::sync::Arc;

use prismo_daw::model::{Instrument, Kind, Point, Set, Target};
use prismo_daw::notefx::Does;
use prismo_daw::ui::{App, Message, Tab, View};
use prismo_daw::{audio, plan};
use serde_json::{Value, json};

fn something_of_everything() -> Set {
    let mut app = App::new(Set::demo(), None, false);
    let (pad, bass) = (app.set.tracks[0].id, app.set.tracks[1].id);
    let clip = app.set.tracks[0].clips[0].id;
    let effects = Does::all().into_iter().enumerate();
    for (i, does) in effects {
        let _ = app.update(Message::AddNoteFx(if i % 2 == 0 { pad } else { bass }, does));
    }
    for message in [
        Message::AddDevice(pad, "delay".into()),
        Message::AddMod(bass, false),
        Message::SnapshotTake,
        Message::AddMarker(4.0),
        Message::Seek(8.0),
        Message::AddTempo,
        Message::AddMeter,
        Message::AddTrack(Kind::Return, Instrument::kit()),
        Message::AddTrack(Kind::Group, Instrument::kit()),
        Message::SetView(View::Clips),
        Message::GridFromSong,
        Message::OpenClip(clip),
        Message::ClipLoop,
    ] {
        let _ = app.update(message);
    }
    let mut set = app.set;
    set.tracks[0].devices[0].swap();
    set.tracks[0].lane_mut(&Target::Volume).points.push(Point { beat: 1.0, value: -3.0, bend: 0.0 });
    set
}

/// Where everything is in a file. Of a list, the first two: the rest are like them.
fn places(v: &Value, at: String, all: &mut Vec<String>) {
    match v {
        Value::Object(inside) => inside.iter().for_each(|(name, x)| places(x, format!("{at}/{name}"), all)),
        Value::Array(inside) => {
            inside.iter().enumerate().take(2).for_each(|(i, x)| places(x, format!("{at}/{i}"), all))
        }
        _ => {}
    }
    if !at.is_empty() {
        all.push(at);
    }
}

fn spoiled(was: &Value) -> Vec<Value> {
    match was {
        Value::Number(_) => {
            vec![
                json!(-1),
                json!(0),
                json!(200),
                json!(1e18),
                json!(-1e18),
                json!(1e-300),
                json!(u64::MAX),
                Value::Null,
            ]
        }
        Value::String(_) => vec![json!(""), json!("nonsense"), json!("\u{1F600}é")],
        Value::Array(_) => vec![json!([]), Value::Null],
        _ => vec![json!({}), Value::Null],
    }
}

fn see(set: &Set) {
    let mut app = App::new(set.clone(), None, false);
    for view in [View::Arrange, View::Clips, View::Mixer, View::Stage, View::Score] {
        let _ = app.update(Message::SetView(view));
        drop(app.view());
    }
    for tab in [Tab::Devices, Tab::Editor, Tab::Song] {
        let _ = app.update(Message::SetTab(tab));
        drop(app.view());
    }
}

fn hear(set: &Set) {
    let (mut player, mut handle) = audio::player(48000.0);
    let (instruments, devices) = audio::engines(set, 48000.0);
    let plan = Arc::new(plan::plan(set));
    let song = audio::Command::Song { set: Arc::new(set.clone()), plan, instruments, devices, values: vec![] };
    assert!(handle.send(song) && handle.send(audio::Command::Play));
    let mut out = vec![0f32; 1024];
    for _ in 0..20 {
        player.process(&mut out);
        assert!(out.iter().all(|x| x.is_finite()));
    }
}

#[test]
fn whatever_is_wrong_with_a_file_it_stops_nothing() {
    let whole: Value = serde_json::from_str(&something_of_everything().to_json()).unwrap();
    let mut all = vec![];
    places(&whole, String::new(), &mut all);
    let (mut opened, mut turned_down) = (0, 0);
    for place in &all {
        for with in spoiled(whole.pointer(place).unwrap()) {
            // Shown if it goes wrong, to say where.
            println!("{place} = {with}");
            let mut file = whole.clone();
            *file.pointer_mut(place).unwrap() = with;
            let Ok(set) = Set::from_json(&file.to_string()) else {
                turned_down += 1;
                continue;
            };
            see(&set);
            hear(&set);
            assert_eq!(Set::from_json(&set.to_json()).unwrap(), set, "saved, it's the same");
            opened += 1;
        }
    }
    assert!(opened > 500 && turned_down > 100, "{opened} opened, {turned_down} not");
}

/// The computer stopped as it was being written.
#[test]
fn half_a_file_is_turned_down() {
    let text = something_of_everything().to_json();
    for part in 0..40 {
        let end = text.len() * part / 40;
        assert!(Set::from_json(&String::from_utf8_lossy(&text.as_bytes()[..end])).is_err(), "{part}");
    }
}

/// Nothing that makes sense is changed, and what doesn't can't keep a song from being opened again.
#[test]
fn a_good_song_is_left_alone() {
    let set = something_of_everything();
    let mut same = set.clone();
    prismo_daw::mend::mend(&mut same);
    assert_eq!(same, set);
    for name in ["demo", "beat", "band", "live"] {
        let mut app = App::new(Set::default(), None, false);
        let _ = app.update(Message::Template(name.into()));
        let mut same = app.set.clone();
        prismo_daw::mend::mend(&mut same);
        assert_eq!(same, app.set, "{name}");
    }
    let mut odd = set;
    odd.tracks[0].volume = f32::NAN;
    odd.tracks[1].clips[0].notes[0].start = f64::INFINITY;
    let back = Set::from_json(&odd.to_json()).expect("it opens");
    assert_eq!((back.tracks[0].volume, back.tracks[1].clips[0].notes[0].start), (0.0, 0.0));
}
