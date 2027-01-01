// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Where things are in a script: what each note's written as, and the word that's wrong.

use wish::{Event, Place, Runtime, Said, TrackInfo};

fn runtime() -> Runtime {
    let mut w = Runtime::new();
    w.set_tracks(["Bass", "Drums"].map(|n| TrackInfo { name: n.into(), ..Default::default() }).into());
    w
}

fn shown(p: &Place) -> String {
    let line = p.source.split('\n').nth(p.line).unwrap();
    format!("{}:{}:{}", p.line + 1, p.at.start, &line[p.at.clone()])
}

/// What's lit by each note of a loop's first turn: its line, where it is there and what it is.
fn lit(body: &str) -> Vec<String> {
    let mut w = runtime();
    w.follow();
    w.run(&format!("seq.loop(\"a\", {{every = 4}}, function(t)\n{body}\nend)"), "script").unwrap();
    let all = w.tick(0.0, 4.0);
    all.iter()
        .map(|e| match e {
            Event::Note { from: Some(p), .. } => shown(p),
            e => panic!("{e:?}"),
        })
        .collect()
}

#[test]
fn where_each_note_is() {
    assert_eq!(lit(r#"t:steps("Bass", "a1 ~ [c2 a1]")"#), ["2:17:a1", "2:23:c2", "2:26:a1"]);
    assert_eq!(lit(r#"t:steps("Bass", [[c2 e2]])"#), ["2:18:c2", "2:21:e2"]);
    assert_eq!(lit(r#"t:play("Bass", {"c3", 64})"#), ["2:16:\"c3\"", "2:22:64"]);
    assert_eq!(lit(r#"t:euclid("Drums", 'c1', 2, 4)"#), ["2:18:'c1'", "2:18:'c1'"]);
    // Two that are the same on a line take turns.
    assert_eq!(lit(r#"t:play("Bass", "c3"):wait(1):play("Bass", "c3")"#), ["2:15:\"c3\"", "2:42:\"c3\""]);
    // Over some lines, and from a name.
    assert_eq!(lit("t:steps(\"Bass\",\n  \"c3\")"), ["3:3:c3"]);
    assert_eq!(lit("local riff = \"c3 e3\"\nt:steps(\"Bass\", riff)"), ["2:14:c3", "2:17:e3"]);
    // One that's worked out isn't written anywhere, so it's the call.
    assert_eq!(lit("t:play(\"Bass\", 60 + 1)"), ["2:2:play"]);
    assert_eq!(lit("t:steps(\"Bass\", pattern.rev(pattern.parse(\"c3 e3\")))"), ["2:2:steps", "2:2:steps"]);
    assert_eq!(lit("t:steps(\"Bass\", \"60 ~\")"), ["2:17:60"]);
}

/// A loop that's left from the last time it was run is shown in the script it was in, and so is one that's gone back.
#[test]
fn whose_script_it_is() {
    let mut w = runtime();
    w.follow();
    let old = "seq.loop(\"a\", {every = 1}, function(t) t:play(\"Bass\", \"c3\") end)";
    w.run(old, "script").unwrap();
    w.tick(0.0, 1.0);
    let sources = |w: &mut Runtime, from: f64| -> Vec<String> {
        w.tick(from, from + 1.0)
            .iter()
            .filter_map(|e| if let Event::Note { from, .. } = e { from.as_ref() } else { None })
            .map(|p| p.source.to_string())
            .collect()
    };
    w.run("-- another", "script").unwrap();
    assert_eq!(sources(&mut w, 1.0), [old]);
    w.run("seq.loop(\"a\", {every = 1}, function(t) t:ply() end)", "script").unwrap();
    assert_eq!(sources(&mut w, 2.0), [old]);
    assert_eq!(sources(&mut w, 3.0), [old]);
    // Nobody's asked, so nothing's said.
    let mut w = runtime();
    w.run(old, "script").unwrap();
    assert!(matches!(w.tick(0.0, 1.0)[0], Event::Note { from: None, .. }));
}

/// The word that's marked for a mistake, or the whole line.
fn marked(code: &str) -> String {
    let mut w = runtime();
    let t = match w.run(code, "script") {
        Err(t) => t,
        Ok(()) => {
            w.tick(0.0, 4.0);
            w.take_log().into_iter().find_map(|s| if let Said::Trouble(t) = s { Some(t) } else { None }).expect(code)
        }
    };
    let (line, at) = t.place(code).unwrap();
    format!("{}:{}", line + 1, &code.split('\n').nth(line).unwrap()[at])
}

#[test]
fn what_is_wrong() {
    assert_eq!(marked("\nseq.lop(\"a\")"), "2:lop");
    assert_eq!(marked("tempo(3)"), "1:tempo");
    assert_eq!(marked("host.track(\"Bas\").volume = 1"), "1:\"Bas\"");
    let in_loop = |s: &str| marked(&format!("seq.loop(\"a\", {{every = 1}}, function(t)\n  {s} -- here\nend)"));
    assert_eq!(in_loop("t:ply(\"Bass\", \"c3\")"), "2:ply");
    assert_eq!(in_loop("t:steps(\"Bass\", \"c3 h3 c#h3\")"), "2:h3");
    assert_eq!(in_loop("t:play(\"Bass\", \"c3\", {velocity = 1})"), "2:velocity");
    assert_eq!(in_loop("t:play(\"Low end\", \"c3\")"), "2:\"Low end\"");
    // As it's read.
    assert_eq!(marked("x = 1\nif x then\n\n"), "2:if");
    assert_eq!(marked("if 1 != 2 then end"), "1:!=");
    assert_eq!(marked("seq.loop(\"a\", {every: 1})"), "1::");
    // (There's nothing in these to point at.)
    assert_eq!(marked("seq.tempo(120"), "1:seq.tempo(120");
    assert_eq!(marked("  x = 1 < {} -- no"), "1:x = 1 < {}");
}
