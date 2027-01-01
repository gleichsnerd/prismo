// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Effects and clips, as a script reads and changes them.

use std::rc::Rc;
use std::sync::Arc;

use wish::{Call, ClipInfo, EffectInfo, Inside, Kept, Knob, Names, NoteInfo, Runtime, TrackInfo};

fn knobs(_: &str) -> Vec<Knob> {
    let gain = Knob { name: "gain".into(), unit: "dB".into(), min: -24.0, max: 24.0, ..Knob::default() };
    let shape = Knob { name: "shape".into(), choices: vec!["Bell".into(), "Low shelf".into()], ..Knob::default() };
    vec![gain, shape]
}

fn note(key: u8, start: f64) -> NoteInfo {
    NoteInfo { key, start, length: 0.5, velocity: 0.7, chance: 1.0, flam: false, touch: None }
}

fn runtime() -> Runtime {
    let mut w = Runtime::new();
    w.set_names(Names {
        devices: vec!["eq".into(), "split".into()],
        knobs: Some(knobs),
        device: Some(|_| false),
        ..Names::default()
    });
    let bent = NoteInfo { chance: 0.5, flam: true, touch: Some(Kept(Arc::new(7u8))), ..note(62, 1.0) };
    let clip = |id, name: &str, start| ClipInfo { id, name: name.into(), start, length: 4.0, ..ClipInfo::default() };
    let inside = Inside {
        effects: vec![EffectInfo {
            id: 5,
            kind: "eq".into(),
            name: "EQ".into(),
            on: true,
            knobs: knobs("eq"),
            ..Default::default()
        }],
        clips: vec![
            ClipInfo { notes: vec![note(60, 0.0), bent], ..clip(8, "Verse", 0.0) },
            ClipInfo { recording: true, ..clip(9, "Take", 4.0) },
        ],
        ..Inside::default()
    };
    let track = |id, name: &str| TrackInfo { id, name: name.into(), ..TrackInfo::default() };
    w.set_tracks(vec![track(1, "Bass"), track(2, "Keys")]);
    w.set_look_in(Rc::new(move |id| if id == 1 { inside.clone() } else { Inside::default() }));
    w
}

fn wrong(line: &str) -> String {
    runtime().run(line, "x").unwrap_err().to_string()
}

#[test]
fn what_was_set_is_read_back() {
    let mut w = runtime();
    let src = r#"
        local eq = host.track("Bass"):devices("eq")[1]
        assert(eq.gain == 0 and eq.shape == "Bell" and eq.on and eq.kind == "eq" and eq.name == "EQ")
        eq.gain = -3.5
        eq.shape = "low shelf"
        eq.on = false
        assert(eq.gain == -3.5 and eq.shape == "Low shelf" and not eq.on)
        eq.gain = 100
        assert(eq.gain == 24)
        new = host.track("Keys"):device("eq")
        new.gain = 2
        assert(new.gain == 2 and #host.track("Keys"):devices() == 1)
    "#;
    w.run(src, "x").unwrap();
    let calls = w.take_calls();
    assert_eq!(calls[0], Call::Knob(5, "gain".into(), -3.5));
    assert_eq!(calls[1], Call::Knob(5, "shape".into(), 1.0));
    let Call::Device(_, _, id) = &calls[4] else { panic!("{calls:?}") };
    assert!(*id < 0);
    // The app hears of something else before it's made it, and then it has.
    let tracks = |name: &str| vec![TrackInfo { id: 2, name: name.into(), ..TrackInfo::default() }];
    w.set_tracks(tracks("Keys"));
    w.run("assert(new.gain == 2)", "x").unwrap();
    w.made(&[(*id, 40)]);
    let there = EffectInfo { id: 40, kind: "eq".into(), knobs: knobs("eq"), ..Default::default() };
    w.set_look_in(Rc::new(move |_| Inside { effects: vec![there.clone()], ..Inside::default() }));
    w.set_tracks(tracks("Piano"));
    w.run("assert(new.gain == 0 and #host.track('Piano'):devices() == 1) new.gain = 1 new:remove()", "x").unwrap();
    assert!(w.run("print(new.gain)", "x").unwrap_err().to_string().contains("isn't in the song any more"));
}

#[test]
fn notes_go_there_and_back() {
    let mut w = runtime();
    let src = r#"
        local c = host.track("Bass"):find("Verse")
        local notes = c.notes
        assert(#notes == 2 and notes[1].vel == 0.7 and notes[2].chance == 0.5 and notes[2].flam)
        for _, n in ipairs(notes) do n.key = n.key + 12 end
        c.notes = notes
        assert(c.notes[1].key == 72)
    "#;
    w.run(src, "x").unwrap();
    let calls = w.take_calls();
    let [Call::ClipNotes(8, notes)] = calls.as_slice() else { panic!("{calls:?}") };
    assert_eq!(notes[0], note(72, 0.0));
    let touch = notes[1].touch.as_ref().unwrap().0.downcast_ref::<u8>();
    assert_eq!((notes[1].key, notes[1].chance, notes[1].flam, touch), (74, 0.5, true, Some(&7)));
}

#[test]
fn clips_and_tracks_are_changed() {
    let mut w = runtime();
    let src = r#"
        local bass = host.track("Bass")
        bass:clip(8, 4, "c3 e3")
        assert(#bass:clips() == 3 and #bass:find(9).notes == 2)
        local take = bass:find("Take")
        assert(take.kind == "recording" and take.start == 4 and take.length == 4)
        take.start = 12
        take.mute = true
        take.name = "Voice"
        assert(bass:find("Voice").start == 12 and take.mute)
        take:remove()
        bass.name = "Low"
        assert(bass.name == "Low" and #bass:clips() == 2 and host.tracks()[1] == "Low")
        bass:remove()
        assert(#host.tracks() == 1)
    "#;
    w.run(src, "x").unwrap();
    let calls = w.take_calls();
    let rest = [
        Call::ClipStart(9, 12.0),
        Call::ClipMute(9, true),
        Call::ClipName(9, "Voice".into()),
        Call::RemoveClip(9),
        Call::Rename("Bass".into(), "Low".into()),
        Call::RemoveTrack("Low".into()),
    ];
    assert_eq!(calls[1..], rest);
}

#[test]
fn whats_wrong_is_said_with_whats_near() {
    for (line, says) in [
        ("host.track('Bass'):devices()[1].gian = 3", "Did you mean gain?"),
        ("host.track('Bass'):devices()[1].shape = 'bel'", "Did you mean Bell?"),
        ("host.track('Bass'):devices('eqq')", "Did you mean \"eq\"?"),
        ("host.track('Bass'):find('Vers')", "Did you mean \"Verse\"?"),
        ("host.track('Bass'):find('Zzz')", "There's Verse and Take"),
        ("host.track('Bass'):find(30)", "Take (from 4 to 8)"),
        ("host.track('Keys'):find('Verse')", "Keys has no clips yet"),
        ("print(host.track('Bass'):find('Take').notes)", "is a recording"),
        ("host.track('Bass'):find('Verse').strat = 3", "Did you mean start?"),
        ("host.track('Bass').name = 'Keys'", "already"),
        ("host.track('Bass'):find('Verse').remove()", "Write clip:remove"),
    ] {
        let t = wrong(line);
        assert!(t.contains(says), "{line}: {t}");
    }
    // A track that isn't there is said once, and what's done to an effect on it does nothing.
    let mut w = runtime();
    w.run("local e = host.track('Bas'):device('eq') e.gain = 3 e:remove()", "x").unwrap();
    assert!(w.take_calls().is_empty() && w.take_log().len() == 1);
}

/// Scripts from before an effect was given back went on to the track from it.
#[test]
fn an_older_script_is_told_what_to_write() {
    let mut w = runtime();
    for (line, words) in [
        ("host.track('Bass'):device('eq'):set('f1_cutoff', 300)", "host.track(\"Bass\"):set(…)"),
        ("host.track('Bass'):device('eq'):clip(0, 4, 'c3')", "host.track(\"Bass\"):clip(…)"),
        ("host.track('Bass'):device('eq').volume = -3", "host.track(\"Bass\").volume"),
    ] {
        let t = w.run(&format!("seq.tempo(100)\n{line}"), "x").unwrap_err();
        assert_eq!(t.line, Some(2));
        assert!(t.to_string().contains(words) && t.to_string().contains("gives the effect now"), "{t}");
    }
}

/// What a script did is taken back: its loops, and what it made.
#[test]
fn a_script_is_put_back() {
    let mut w = runtime();
    w.run("n = 0 seq.loop('a', {every = 1}, function(t) t:play('Bass', 60) end)", "x").unwrap();
    assert_eq!(w.tick(0.0, 2.0).len(), 2);
    w.hold();
    let src = "seq.loop('a', {every = 1}, function(t) t:play('Bass', 72) end) seq.loop('b', {}, function() end)
        midi.cc(1, function() end) host.track('Bass'):device('eq') host.track('Bass'):find('Verse'):remove()";
    w.run(src, "x").unwrap();
    assert!(w.loops().len() == 2 && w.wants_midi());
    w.put_back();
    assert!(w.take_calls().is_empty() && !w.wants_midi());
    assert_eq!(w.loops(), ["a"]);
    let e = w.tick(2.0, 4.0);
    assert!(e.len() == 2 && e.iter().all(|e| matches!(e, wish::Event::Note { key: 60, .. })), "{e:?}");
    w.run("assert(#host.track('Bass'):devices() == 1 and host.track('Bass'):find('Verse'))", "x").unwrap();
}
