// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The reference says what's so: it has everything there is, nothing there isn't, and its
//! examples work.

use std::collections::{BTreeSet, HashMap};

use wish::reference::{self, SECTIONS};
use wish::{ParamInfo, Runtime, TrackInfo};

fn runtime() -> Runtime {
    let mut w = Runtime::new();
    let p = |id: &str, choices: &[&str]| ParamInfo {
        id: id.into(),
        min: 0.0,
        max: 20000.0,
        def: 1.0,
        choices: choices.iter().map(|c| c.to_string()).collect(),
    };
    w.set_patches(
        vec![p("f1_cutoff", &[]), p("a_unison", &[]), p("f1_type", &["LOW", "LADDER"])],
        HashMap::from([("Reese".to_string(), vec![("f1_cutoff".to_string(), 400.0)])]),
    );
    let track = |name: &str| TrackInfo { name: name.into(), ..TrackInfo::default() };
    w.set_tracks(["Bass", "Drums", "Keys", "Pad", "Master"].map(track).to_vec());
    w
}

#[test]
fn its_examples_work() {
    for e in SECTIONS.iter().flat_map(|s| s.entries) {
        let mut w = runtime();
        if e.name() == "seq.stop" {
            w.run("seq.loop(\"hats\", function(t) end)", "before").unwrap();
        }
        w.run(e.example, "example").unwrap_or_else(|t| panic!("{}: {t}", e.name()));
        w.tick(0.0, 32.0);
        w.midi([0xb0, 21, 64]);
        w.midi([0x90, 60, 64]);
        let wrong: Vec<_> = w.take_log().into_iter().filter(|s| matches!(s, wish::Said::Trouble(_))).collect();
        assert!(wrong.is_empty(), "{}: {wrong:?}", e.name());
        // The example's of the thing itself, by whatever name it has there.
        let last = e.name().rsplit(['.', ':']).next().unwrap();
        if e.name().contains(['.', ':']) && !["control", ""].contains(&last) {
            assert!(e.example.contains(last), "{} isn't in its example", e.name());
        }
    }
}

#[test]
fn everything_is_in_it() {
    let source = include_str!("../src/prelude.lua");
    let mut there = BTreeSet::from(["key".to_string(), "print".into()]);
    for line in source.lines() {
        let Some(name) = line.strip_prefix("function ").and_then(|l| l.split('(').next()) else { continue };
        for (own, called) in [("own_", ""), ("cursor:", "t:"), ("on_track:", "track:"), ("Patch:", "p:")] {
            if let Some(rest) = name.strip_prefix(own).filter(|r| !r.contains("__")) {
                there.insert(format!("{called}{rest}"));
            }
        }
    }
    assert!(there.len() > 40, "{there:?}");
    let written: BTreeSet<String> = reference::names().map(String::from).collect();
    let missing: Vec<_> = there.difference(&written).collect();
    assert!(missing.is_empty(), "not in the reference: {missing:?}");
    let functions = SECTIONS.iter().flat_map(|s| s.entries).filter(|e| e.how[e.name().len()..].starts_with('('));
    let gone: Vec<_> = functions.map(|e| e.name()).filter(|n| !there.contains(*n)).collect();
    assert!(gone.is_empty(), "in the reference, and nowhere else: {gone:?}");
}

/// docs/reference.md is this, written out. (`make docs` writes it.)
#[test]
fn the_page_is_up_to_date() {
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/docs/reference.md");
    if std::env::var_os("WISH_WRITE_DOCS").is_some() {
        std::fs::write(file, reference::page()).unwrap();
    }
    assert!(std::fs::read_to_string(file).is_ok_and(|t| t == reference::page()), "make docs writes it again");
}
