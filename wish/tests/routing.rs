// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Groups, sends, lines of automation, motion and time signatures, as a script reads and changes them.

use wish::{Call, Control, Knob, Meter, MotionInfo, Names, Runtime, TrackInfo};

fn runtime() -> Runtime {
    let mut w = Runtime::new();
    let beats = Knob { name: "beats".into(), min: 0.0625, max: 64.0, value: 4.0, ..Knob::default() };
    let wave = Knob { name: "wave".into(), choices: vec!["Sine".into(), "Square".into()], ..Knob::default() };
    let kind = |kind: &str, name: &str| MotionInfo {
        kind: kind.into(),
        name: name.into(),
        knobs: vec![beats.clone(), wave.clone()],
        ..MotionInfo::default()
    };
    let motions = vec![kind("lfo", "Motion"), kind("steps", "Steps"), kind("shape", "Shape"), kind("knob", "Knob")];
    let knobs = |_: &str| {
        let mode = Knob { name: "mode".into(), choices: vec!["Plate".into(), "Room".into()], ..Knob::default() };
        vec![Knob { name: "mix".into(), max: 1.0, ..Knob::default() }, mode]
    };
    w.set_names(Names { devices: vec!["reverb".into()], knobs: Some(knobs), motions, ..Names::default() });
    let params = Some(["f1_cutoff".to_string()].into());
    let track = |id, name: &str, kind: &str| TrackInfo {
        id,
        name: name.into(),
        kind: kind.into(),
        params: params.clone(),
        ..TrackInfo::default()
    };
    let band = track(3, "Band", "group");
    let tracks = [track(1, "Bass", "instrument"), track(2, "Keys", "instrument"), band, track(4, "Room", "return")];
    w.set_tracks(tracks.into_iter().chain([track(0, "Master", "master")]).collect());
    w
}

fn run(src: &str) -> Vec<Call> {
    let mut w = runtime();
    w.run(src, "x").unwrap_or_else(|t| panic!("{t}\n{src}"));
    assert!(w.take_log().is_empty(), "{src}");
    w.take_calls()
}

/// What's said of a line that's wrong: that, and what to try.
fn wrong(line: &str) -> String {
    let mut w = runtime();
    match w.run(line, "x") {
        Err(t) => t.to_string(),
        Ok(()) => w.take_log().first().map(|s| s.to_string()).unwrap_or_else(|| panic!("nothing's wrong with {line}")),
    }
}

#[test]
fn what_was_set_is_read_back() {
    run(r#"
        local bass, keys = host.track("Bass"), host.track("Keys")
        assert(bass.group == nil)
        bass.group = "Band"
        assert(bass.group == "Band")
        bass:send("Room", -12):send("Room", -9, {pre = true})
        local s = bass:sends()
        assert(#s == 1 and s[1].to == "Room" and s[1].level == -9 and s[1].pre)
        bass:automate("Volume", {{16, -6}, {0, -20, 0.5}}):automate("send to Room", {on = false, {0, -60}})
        local line = bass:automation("volume")
        assert(#line == 2 and line[1].beat == 0 and line[1].bend == 0.5 and line[2].value == -6 and line.on)
        assert(bass:automation("pan") == nil and not bass:automation("send to Room").on)
        -- What's read can be put back.
        bass:automate("volume", bass:automation("volume"))
        assert(table.concat(bass:automated(), ",") == "send to Room,volume")
        local verb = keys:device("reverb")
        verb:automate("mode", {{0, "room"}, {8, "Plate"}}):automate("mix", {{0, 2}})
        assert(verb:automation("mode")[1].value == "Room" and verb:automation("mix")[1].value == 1)
        assert(#verb:automated() == 2 and #keys:automated() == 0)
        local m = keys:motion("lfo", {beats = 2, wave = "square"})
        assert(m.beats == 2 and m.wave == "Square" and m.kind == "lfo" and m.on and m.name == "Motion 1")
        m:move("f1_cutoff", 0.25):move(verb, "mix", -0.5):move("pan", 1):move("pan", 0)
        local x = m:moved()
        assert(#x == 2 and x[1].control == "f1_cutoff" and x[2].effect.kind == "reverb" and x[2].depth == -0.5)
        keys:motion("steps").steps = {1, -2, 0}
        assert(keys:motions()[2].steps[2] == -1)
        local k = keys:motion("knob"):automate({{0, 0}, {4, 1}})
        assert(#k:automation() == 2)
        -- What's taken out takes what moved it along.
        verb:remove()
        assert(#m:moved() == 1)
        host.track("Room"):remove()
        assert(#bass:sends() == 0 and #bass:automated() == 1)
        host.track("Band").name = "Rhythm"
        assert(bass.group == "Rhythm")
        host.track("Rhythm"):remove()
        assert(bass.group == nil)
        bass.volume = -3
        bass.volume = bass.volume - 3
        assert(bass.volume == -6)
    "#);
}

#[test]
fn what_is_asked_of_the_app() {
    let all = run("host.track('Bass'):automate('f1_cutoff', {{4, 90}, {0, 800}})");
    let [Call::Automate(t, line)] = all.as_slice() else { panic!("{all:?}") };
    assert!(t == "Bass" && line.control == Control::Sound("f1_cutoff".into()) && line.on);
    assert_eq!(line.points.iter().map(|p| (p.beat, p.value)).collect::<Vec<_>>(), [(0.0, 800.0), (4.0, 90.0)]);
    assert_eq!(run("host.track('Bass').group = nil"), [Call::Group("Bass".into(), None)]);
    assert_eq!(run("host.track('Bass'):unsend('Room')"), []);
}

#[test]
fn bars_of_any_length() {
    let all = run(r#"
        assert(host.bar(1) == 0 and host.bar(5) == 16)
        host.time_signature("3/4")
        host.time_signature("6/8", 9)
        host.time_signature("7/8", 11)
        assert(host.bar(9) == 24 and host.bar(11) == 30 and host.bar(12) == 33.5)
        -- As it was before, it's no change.
        host.time_signature("3/4", 9)
        local t = host.time_signatures()
        assert(#t == 2 and t[1].signature == "3/4" and t[2].bar == 11 and t[2].signature == "7/8")
    "#);
    assert_eq!(all[1], Call::Meter(Meter { bar: 9, num: 6, den: 8 }));
}

#[test]
fn mistakes_say_what_to_do() {
    for (line, what) in [
        ("host.track('Bass').group = 'Keys'", "Keys isn't a group"),
        ("host.track('Band').group = 'Band'", "itself"),
        ("host.add('More', 'Group').group = 'Band' host.track('Band').group = 'More'", "in it already"),
        ("host.track('Bass').group = 'Bnad'", "Did you mean \"Band\""),
        ("host.track('Bass'):send('Keys', -6)", "isn't a shared effect"),
        ("host.track('Room'):send('Room', -6)", "Room can't send"),
        ("host.track('Bass'):send('Room')", "How much to send"),
        ("host.track('Bass'):send('Room', -6, {before = true})", "no option called before"),
        ("host.track('Bass'):automate('f1_cutof', {{0, 1}})", "Did you mean f1_cutoff"),
        ("host.track('Bass'):automate('send to Room', {{0, 1}})", "doesn't send to Room"),
        ("host.track('Band'):automate('f1_cutoff', {{0, 1}})", "no control called"),
        ("host.track('Bass'):automate('volume', {0, -6, 4, -3})", "a list of its own"),
        ("host.track('Bass'):automate('volume', {from = 1})", "no points"),
        ("host.track('Bass'):automate('volume', {{-1, 1}})", "before the song starts"),
        ("host.track('Bass'):automate('volume')", "a list of points"),
        ("host.track('Bass'):device('reverb'):automate('mode', {{0, 'Hall'}})", "no choice called Hall"),
        ("host.track('Bass'):motion('lof')", "Did you mean lfo"),
        ("host.track('Bass'):motion('lfo', {speed = 2})", "has no speed"),
        ("host.track('Bass'):motion('lfo').steps = {1}", "has no steps"),
        ("host.track('Bass'):motion('lfo'):move('pan', 50)", "from -1 to 1"),
        ("host.track('Bass'):motion('lfo'):move('pan')", "How far to move it"),
        ("host.track('Bass'):motion('lfo'):move(host.track('Keys'):device('reverb'), 'mix', 1)", "its own track"),
        ("host.track('Bass'):motion('lfo'):automate({{0, 1}})", "Only motion that's a knob"),
        ("host.track('Bass'):motion('shape').shape = 'x +'", "doesn't come to a number"),
        ("host.track('Bass'):motion('steps').steps = {}", "1 to 32"),
        ("host.time_signature('waltz')", "isn't a time signature"),
        ("host.time_signature('3/5')", "1, 2, 4, 8 or 16"),
        ("host.time_signature('3/4', 0)", "Bars are counted"),
        ("host.time_signature(3, 4)", "in quotes"),
    ] {
        let said = wrong(line);
        assert!(said.contains(what), "{line}\n{said}");
    }
}

/// A clean slate, which the script goes on from: nothing's there that was.
#[test]
fn a_clean_slate() {
    let src = "host.time_signature('3/4', 5)\nseq.loop('l', {every = 1}, function(t) end)\nhost.clear()
        assert(#host.tracks() == 0 and #seq.loops() == 0 and #host.time_signatures() == 1)
        assert(#host.track('Master'):devices() == 0)
        local bass = host.add('Bass', 'Prism · Pluck')
        assert(#bass:clips() == 0 and #bass:devices() == 0)
        host.remove_marker('Drop')";
    let calls = run(src);
    assert!(calls.contains(&Call::Clear) && calls.last() == Some(&Call::RemoveMarker("Drop".into())), "{calls:?}");
    assert!(wrong("host.clear() host.track('Bass').volume = 1").contains("Bass"));
}
