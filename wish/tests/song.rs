// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! How fast the song goes, its swing and its tuning, as a script reads and changes them.

use wish::{Call, Names, Runtime, Tempo, Tuning};

fn runtime() -> Runtime {
    let mut w = Runtime::new();
    let tuning = |name: &str, cents: &[f64]| Tuning { name: name.into(), cents: cents.to_vec(), root: 0 };
    let tunings = vec![tuning("Just: pure", &[386.0, 702.0, 1200.0]), tuning("Five steps, or so", &[240.0, 1200.0])];
    w.set_names(Names { tunings, ..Names::default() });
    w
}

fn run(src: &str) -> Vec<Call> {
    let mut w = runtime();
    w.run(src, "x").unwrap_or_else(|t| panic!("{t}\n{src}"));
    assert!(w.take_log().is_empty(), "{src}");
    w.take_calls()
}

#[test]
fn what_was_set_is_read_back() {
    let calls = run(r#"
        seq.tempo(100)
        host.tempo(140, 48, {smooth = true})
        seq.tempo(100, 32)
        seq.tempo(90, 64)
        seq.tempo(96, 64)
        local t = host.tempos()
        assert(#t == 4 and t[1].beat == 0 and t[1].bpm == 100 and t[2].beat == 32 and not t[2].smooth)
        assert(t[3].bpm == 140 and t[3].smooth and t[4].bpm == 96)
        host.remove_tempo(64)
        assert(#host.tempos() == 3)
        seq.tempo(1000)
        assert(host.tempos()[1].bpm == 400)

        assert(seq.swing() == 0)
        seq.swing(0.3)
        assert(seq.swing() == 0.3)

        assert(host.tuning() == nil)
        host.tuning("JUST", "Bb")
        local now = host.tuning()
        assert(now.name == "Just: pure" and now.root == "a#" and #now.cents == 3)
        host.tuning({name = "Mine", "3/2", 1200}, "d")
        now = host.tuning()
        assert(now.name == "Mine" and now.root == "d" and math.abs(now.cents[1] - 701.955) < 0.001)
        -- What's read can be put back, and built up from another note.
        host.tuning(now)
        assert(host.tuning().root == "d")
        host.tuning(now, "e")
        assert(host.tuning().root == "e" and host.tuning().name == "Mine")
        host.tuning("equal")
        assert(host.tuning() == nil)

        host.tuning("five steps") seq.swing(1) host.clear()
        assert(host.tuning() == nil and seq.swing() == 0 and #host.tempos() == 1 and host.tempos()[1].bpm == 120)
    "#);
    assert_eq!(calls[1], Call::Tempo(Tempo { beat: 48.0, bpm: 140.0, smooth: true }));
    assert!(calls.contains(&Call::Tuning(None)) && calls.contains(&Call::RemoveTempo(64.0)), "{calls:?}");
}

#[test]
fn mistakes_say_what_to_do() {
    for (line, what) in [
        ("seq.tempo(90, -1)", "counted from 0"),
        ("seq.tempo(90, {smooth = true})", "has to be a number"),
        ("seq.tempo(90, 8, true)", "in braces"),
        ("seq.tempo(90, 8, {smoth = true})", "no option called smoth"),
        ("host.tempo(90, 0, {smooth = true})", "none before it"),
        ("host.remove_tempo(0)", "begin with some tempo"),
        ("host.remove_tempo(8)", "the same all through"),
        ("seq.tempo(90, 16) host.remove_tempo(8)", "It does at 16"),
        ("seq.swing(50)", "from 0 to 1"),
        ("host.tuning('jsut')", "Did you mean just"),
        ("host.tuning('just', 'g3')", "isn't a note to build"),
        ("host.tuning('just', 7)", "in quotes"),
        ("host.tuning({})", "1 to 127 steps"),
        ("host.tuning({'3:2', 1200})", "has to be a number"),
        ("host.tuning({1200, 0})", "begins again"),
    ] {
        let mut w = runtime();
        let said = match w.run(line, "x") {
            Err(t) => t.to_string(),
            Ok(()) => w.take_log().first().map(|s| s.to_string()).unwrap_or_else(|| panic!("nothing's wrong: {line}")),
        };
        assert!(said.contains(what), "{line}\n{said}");
    }
}
