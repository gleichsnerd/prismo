// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! What a script's writer is told when it goes wrong: the right line, and something to try.

use std::collections::HashMap;
use std::sync::Arc;

use wish::{Call, Names, ParamInfo, Runtime, Said, Tempo, TrackInfo, Trouble};

fn runtime() -> Runtime {
    let mut w = Runtime::new();
    let p = |id: &str, min, max, choices: &[&str]| ParamInfo {
        id: id.into(),
        min,
        max,
        def: min,
        choices: choices.iter().map(|c| c.to_string()).collect(),
    };
    w.set_patches(
        vec![p("f1_cutoff", 20.0, 20000.0, &[]), p("f1_type", 0.0, 2.0, &["LOW", "BAND", "LADDER"])],
        HashMap::from([("Reese".to_string(), vec![])]),
    );
    let params: Arc<[String]> = vec!["f1_cutoff".to_string(), "f1_type".into()].into();
    let track = |name: &str, kind: &str| TrackInfo {
        name: name.into(),
        kind: kind.into(),
        params: Some(params.clone()),
        ..TrackInfo::default()
    };
    w.set_tracks(vec![track("Bass", "instrument"), track("Drums", "instrument"), track("Voice", "audio")]);
    w.set_names(Names {
        instrument: Some(|n| n == "Kit"),
        instruments: Some(|| vec!["Kit".into(), "Prism · Pluck".into()]),
        device: Some(|_| false),
        devices: vec!["reverb".into(), "limiter".into()],
        ..Names::default()
    });
    w
}

fn troubles(w: &mut Runtime) -> Vec<Trouble> {
    w.take_log().into_iter().filter_map(|s| if let Said::Trouble(t) = s { Some(t) } else { None }).collect()
}

/// All that's said of a script as it's run and its loops go round.
fn said(source: &str) -> Vec<Trouble> {
    let mut w = runtime();
    let mut all: Vec<Trouble> = w.run(source, "script").err().into_iter().collect();
    w.tick(0.0, 4.0);
    all.extend(troubles(&mut w));
    all
}

/// A script goes wrong once, on this line, and what's said has these words in it.
#[track_caller]
fn says(source: &str, line: usize, words: &[&str]) {
    let all = said(source);
    assert_eq!(all.len(), 1, "{source}\n{all:?}");
    let shown = all[0].to_string();
    assert_eq!(all[0].line, Some(line), "{source}\n{shown}");
    words.iter().for_each(|w| assert!(shown.contains(w), "{source}\n{shown}\nhasn't {w}"));
    for never in ["prelude", "stack traceback", "attempt to", "__", "<eof>"] {
        assert!(!shown.contains(never), "{source}\n{shown}");
    }
}

fn in_a_loop(line: &str) -> String {
    format!("seq.loop(\"a\", {{every = 1}}, function(t)\n  {line}\nend)")
}

#[test]
fn code_that_cant_be_read() {
    says("seq.loop(\"a\", {every = 1}, function(t)\n  t:play(\"Bass\", \"c3\")\n", 1, &["function", "no end"]);
    says("seq.tempo(120)\nseq.loop(\"a\", {every = 1}, function(t)\nend", 2, &["( is never closed", ")"]);
    says(&in_a_loop("if t:chance(1) then"), 3, &["too soon", "end missing"]);
    says("if a then\nelse if b then\nend", 1, &["elseif"]);
    says("print(\"hi)", 1, &["closing quote"]);
    says("print(“hi”)", 1, &["straight"]);
    says("seq.tempo(120)\n// faster", 2, &["comment", "--"]);
    says("local x = 1\nx += 1", 2, &["x = x + "]);
    says("if 1 != 2 then end", 1, &["~="]);
    says("if a && b then end", 1, &["the word: and"]);
    says("if a = 2 then end", 1, &["=="]);
    says("if a print(1) end", 1, &["no then"]);
    says("for i = 1, 3 print(i) end", 1, &["no do"]);
    says("print({every: 4})", 1, &["{every = 4}"]);
    says("print(\"a\" 2)", 1, &["comma"]);
    says("print(3c)", 1, &["3c", "quotes"]);
    says("end", 1, &["end", "too"]);
}

#[test]
fn names_that_arent_there() {
    says("tempo(120)", 1, &["tempo", "Did you mean seq.tempo?"]);
    says("\n\nseq.tmepo(120)", 3, &["Did you mean seq.tempo?"]);
    says("print(math.flor(2))", 1, &["Did you mean math.floor?"]);
    says("local n = missing + 1", 1, &["missing is empty"]);
    says("t:play(\"Bass\", \"c3\")", 1, &["inside a loop"]);
    says(&in_a_loop("t:paly(\"Bass\", \"c3\")"), 2, &["in the loop \"a\"", "Did you mean t:play?"]);
    says("patch.load(\"Rees\")", 1, &["Did you mean \"Reese\"?"]);
    says("patch.new().f1_cutof = 3", 1, &["Did you mean f1_cutoff?"]);
    says("patch.new().f1.cutof = 3", 1, &["Did you mean f1_cutoff?"]);
    says("patch.new().f1_type = \"ladde\"", 1, &["Did you mean LADDER?"]);
    says("host.track(\"Bass\").volum = 3", 1, &["Did you mean volume?"]);
    says("host.track(\"Bass\"):device(\"revreb\")", 1, &["Did you mean \"reverb\"?"]);
}

#[test]
fn a_dot_for_a_colon_and_the_like() {
    says(&in_a_loop("t.play(\"Bass\", \"c3\")"), 2, &["t:play("]);
    says("seq:tempo(120)", 1, &["seq.tempo"]);
    says("seq.tempo = 120", 1, &["seq.tempo(120)"]);
    says("host.track(\"Bass\").clip(0, 4, \"c3\")", 1, &["track:clip("]);
    // And it isn't lost.
    let mut w = runtime();
    assert!(w.run("seq.tempo = 120", "script").is_err());
    w.run("seq.tempo(120)", "script").unwrap();
    assert_eq!(w.take_calls(), [Call::Tempo(Tempo { beat: 0.0, bpm: 120.0, smooth: false })]);
    // Something of one's own can be added.
    w.run("function pattern.mine() return 3 end", "script").unwrap();
    assert_eq!(w.eval("pattern.mine()").unwrap(), "3");
}

#[test]
fn what_goes_in_the_brackets() {
    says("seq.tempo(\"fast\")", 1, &["\"fast\"", "seq.tempo(120)"]);
    says("seq.loop(\"a\", {every = 4})", 1, &["function(t)"]);
    says("seq.loop(\"a\", 4, function(t) end)", 1, &["{every = 4}"]);
    says("seq.loop(\"a\", {every = 0}, function(t) end)", 1, &["more than 0"]);
    says(&in_a_loop("t:play(\"Bass\")"), 2, &["no note"]);
    says(&in_a_loop("t:play(\"Bass\", \"h3\")"), 2, &["\"h3\" isn't a note", "\"c3\""]);
    says(&in_a_loop("t:play(\"Bass\", \"c\")"), 2, &["needs a number"]);
    says(&in_a_loop("t:steps(\"Bass\", \"c3 [e3 g3\")"), 2, &["never closed"]);
    says(&in_a_loop("t:steps(\"Bass\", \"c3 ] e3\")"), 2, &["no [ before it"]);
    says(&in_a_loop("t:steps(\"Bass\", \"c3 - e3\")"), 2, &["A rest is ~"]);
    says(&in_a_loop("t:wait()"), 2, &["t:wait(1)"]);
    says(&in_a_loop("t:pick(\"c3\")"), 2, &["t:pick({"]);
    says("host.track(\"Bass\").volume = \"loud\"", 1, &["\"loud\""]);
    says("host.track(\"Bass\").patch = \"Reese\"", 1, &["patch.load"]);
    says("host.track(\"Bass\"):clip(0, 4, {\"c3\", \"e3\"})", 1, &["a list of its own"]);
    says("host.marker(16, \"Drop\")", 1, &["host.marker(\"Drop\", 16)"]);
    says("midi.cc(21)", 1, &["midi.cc(21, function"]);
}

/// What's only a slip is said, and the rest still plays.
#[test]
fn a_slip_doesnt_stop_the_music() {
    let one = |line: &str, words: &str| {
        let mut w = runtime();
        w.run(&in_a_loop(&format!("{line} t:play(\"Bass\", \"c3\")")), "script").unwrap();
        assert_eq!(
            w.tick(0.0, 4.0).iter().filter(|e| matches!(e, wish::Event::Note { track, .. } if track == "Bass")).count(),
            4
        );
        let all = troubles(&mut w);
        assert_eq!(all.len(), 1, "said once, though it goes round four times: {all:?}");
        assert!(all[0].line == Some(2) && all[0].to_string().contains(words), "{}", all[0]);
    };
    one("t:play(\"Bas\", \"c3\")", "Did you mean \"Bass\"?");
    one("t:play(\"Strings\", \"c3\")", "host.add(\"Strings\"");
    one("t:play(\"Voice\", \"c3\")", "doesn't play notes");
    one("t:set(\"Bass\", \"cutoff\", 300)", "Did you mean f1_cutoff?");
    one("t:play(\"Drums\", \"c1\", {velocity = 1})", "Did you mean vel?");
    says("host.track(\"Bas\").volume = -3", 1, &["Did you mean \"Bass\"?"]);
    says("host.add(\"Lead\", \"Kitt\")", 1, &["Did you mean \"Kit\"?"]);
}

/// A track that's just been asked for is there, as far as the script goes.
#[test]
fn a_track_thats_on_its_way() {
    assert_eq!(
        said(
            "host.add(\"Lead\", \"Kit\").volume = -3\nseq.loop(\"a\", {every = 1}, function(t) t:play(\"Lead\", 60) end)"
        ),
        []
    );
    assert_eq!(said("host.command(\"Add a track\")\nhost.track(\"Track 4\").volume = -3"), []);
}

#[test]
fn what_never_ends_is_stopped() {
    let started = std::time::Instant::now();
    let runs: Vec<_> = [
        "while true do end",
        "while true do pcall(function() while true do end end) end",
        "local t = {} while true do t[#t + 1] = (\"x\"):rep(100000) .. #t end",
    ]
    .map(|code| std::thread::spawn(move || (code, runtime().run(code, "script").unwrap_err())))
    .into_iter()
    .map(|t| t.join().unwrap())
    .collect();
    assert!(runs.iter().all(|(_, t)| t.endless), "{runs:?}");
    assert!(started.elapsed().as_secs() < 20);
    assert!(runs[0].1.to_string().starts_with("Line 1: This was stopped"), "{}", runs[0].1);
    // A loop that does is taken out, and the others go on.
    let mut w = runtime();
    w.run("seq.loop(\"bad\", {}, function(t)\n while true do end\nend)\nseq.loop(\"good\", {}, function(t) t:play(\"Bass\", 60) end)", "script").unwrap();
    assert_eq!(w.tick(0.0, 4.0).len(), 4);
    assert_eq!(w.loops(), ["good"]);
    let all = troubles(&mut w);
    assert!(all.len() == 1 && all[0].line == Some(2) && all[0].to_string().contains("been stopped"), "{all:?}");
}

/// A loop that's changed for the worse plays as it did, and only that.
#[test]
fn a_change_that_goes_wrong() {
    let mut w = runtime();
    w.run(&in_a_loop("t:play(\"Bass\", 60)"), "script").unwrap();
    w.tick(0.0, 1.0);
    w.run(&in_a_loop("t:play(\"Bass\", 72) t:wait()"), "script").unwrap();
    let e = w.tick(1.0, 3.0);
    assert!(e.len() == 2 && e.iter().all(|e| matches!(e, wish::Event::Note { key: 60, .. })), "{e:?}");
    let all = troubles(&mut w);
    assert!(all.len() == 1 && all[0].to_string().ends_with("it plays as it did before"), "{all:?}");
}

/// A line typed on its own has no number, and is run once.
#[test]
fn a_line_on_its_own() {
    let mut w = runtime();
    let t = w.eval("host.trak(\"Bass\")").unwrap_err();
    assert_eq!(t.to_string(), "There's nothing called host.trak. Did you mean host.track?");
    let t = w.eval("seq.tempo(").unwrap_err();
    assert_eq!(t.line, None);
    let _ = w.eval("print(\"once\"), missing()").unwrap_err();
    assert_eq!(w.take_log(), [Said::Words("once".into())]);
    assert_eq!(w.eval("local x = 2").unwrap(), "");
}

#[test]
fn shapes() {
    let mut w = runtime();
    for (expr, words) in
        [("x +", "finished"), ("", "yet"), ("math.sine(x)", "math.sin"), ("\"x\"", "number"), ("y * 2", "y is empty")]
    {
        let t = w.table(expr, 8).unwrap_err();
        assert!(t.line.is_none() && t.to_string().contains(words), "{expr}: {t}");
    }
    assert!(w.table("x -- a ramp", 4).is_ok());
}

/// A knob whose code goes wrong says so once, and the others still hear.
#[test]
fn controllers() {
    let mut w = runtime();
    w.run("midi.cc(21, function(v)\n  host.trak(\"Bass\")\nend)\nmidi.cc(21, function(v) host.track(\"Bass\").pan = v end)", "script").unwrap();
    w.midi([0xb0, 21, 127]);
    w.midi([0xb0, 21, 0]);
    assert_eq!(w.take_calls().len(), 2);
    let all = troubles(&mut w);
    assert!(all.len() == 1 && all[0].line == Some(2), "{all:?}");
}
