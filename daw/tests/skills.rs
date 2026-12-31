// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The skills that teach Claude to use Prismo (`skills/`) say what's so: their lists are of what there is, every
//! control they name exists, and their examples play.
//!
//! `make skills`, at the top of the repository, writes the lists again.

use std::collections::BTreeSet;
use std::fmt::Write;
use std::path::{Path, PathBuf};

use prismo_daw::load::{self, Song};
use prismo_daw::params::ParamSpec;
use prismo_daw::pool::Pool;
use prismo_daw::report::Listening;
use prismo_daw::{devices, params, script, ui};

const RATE: f64 = 48000.0;
const SKILLS: [&str; 2] = ["prismo-song", "prismo-sound"];

fn skills() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../skills")
}

const MADE: &str = "<!-- Written by `make skills`, from what's in Prismo. -->\n\n";

/// The sounds, by their groups, and the effects with their knobs.
fn sounds() -> String {
    let mut s = format!("# Sounds and effects\n\n{MADE}## Sounds\n\n");
    s += "For `host.add(name, sound)` and `track.instrument`, by the whole name, like `\"Bass · Deep sub\"`. ";
    s += "`patch.load` takes the synth's own, which are marked *.\n";
    let synth: BTreeSet<String> = {
        let ours = prismo_daw::instrument::PRISM_PATCHES.iter().map(|p| p.0);
        let all = ours.chain(prismo_daw::sounds::SYNTH.iter().map(|x| x.1));
        all.map(|n| prismo_daw::model::Instrument::prism(Some(n)).label()).collect()
    };
    let mut group = String::new();
    for name in ui::choices() {
        // Not what this computer has: its owner's own sounds, and what's plugged in.
        if name.starts_with(prismo_daw::mine::MINE) || name.starts_with(prismo_daw::model::GEAR) {
            continue;
        }
        let of = name.split(" · ").next().unwrap().to_string();
        if of != group {
            write!(s, "\n### {of}\n\n").unwrap();
            group = of;
        }
        writeln!(s, "- {name}{}", if synth.contains(&name) { " *" } else { "" }).unwrap();
    }
    s += "\n## Effects\n\nFor `track:device(kind)`. A knob's range is in brackets, then where it starts.\n";
    for d in devices::all() {
        write!(s, "\n### `{}` ({})\n\n", d.kind, d.name).unwrap();
        for k in script::knobs(d, &d.defaults()) {
            let value = if k.choices.is_empty() {
                format!("({} to {}{}), {}", short(k.min), short(k.max), unit(&k.unit), short(k.value))
            } else {
                k.choices.join(", ")
            };
            writeln!(s, "- `{}`: {value}", k.name).unwrap();
        }
    }
    s
}

fn unit(u: &str) -> String {
    // What's shown as a percentage goes from 0 to 1 here.
    if u.is_empty() || u == "%" { String::new() } else { format!(" {u}") }
}

fn short(v: f32) -> String {
    let places = if v.abs() >= 100.0 { 0 } else { 2 };
    let s = format!("{v:.places$}");
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').into() } else { s }
}

/// The synth's controls. Of those that come in numbers (LFO 1 to 10) only the first is written out.
fn controls() -> String {
    let all = params::prism();
    let mut s = format!("# The synth's controls\n\n{MADE}");
    s += "`p.f1_cutoff`, or `track:set(\"f1_cutoff\", 800)`. Choices are set by name, in small letters or \
          capitals: `p.f1_type = \"Ladder\"`.\n\n";
    s += "Some come in numbers, and only the first is here: `lfo1_` to `lfo10_`, `mod1_` to `mod64_`, `fx1_` to \
          `fx12_`, `macro1` to `macro8`. B and C have what A has.\n";
    let first = |p: &&ParamSpec| {
        let id = &p.id;
        let numbered = ["lfo", "mod", "fx", "macro"].iter().find_map(|f| {
            let n: String = id.strip_prefix(f)?.chars().take_while(char::is_ascii_digit).collect();
            n.parse::<u32>().ok()
        });
        numbered.is_none_or(|n| n == 1) && !id.starts_with("b_") && !id.starts_with("c_")
    };
    let mut told: Vec<(&[String], String)> = vec![];
    let mut groups: Vec<(&str, String)> = vec![];
    for p in all.iter().filter(first) {
        let value = if p.choices.is_empty() {
            format!("({} to {}{}), {}", short(p.min), short(p.max), unit(&p.unit), short(p.def))
        } else if let Some((_, as_in)) = told.iter().find(|t| t.0 == p.choices.as_slice()) {
            format!("the same choices as `{as_in}`")
        } else {
            told.push((&p.choices, p.id.clone()));
            p.choices.join(", ")
        };
        let i = groups.iter().position(|g| g.0 == p.group).unwrap_or_else(|| {
            groups.push((&p.group, String::new()));
            groups.len() - 1
        });
        writeln!(groups[i].1, "- `{}`: {value}", p.id).unwrap();
    }
    for (name, lines) in groups {
        write!(s, "\n## {name}\n\n{lines}").unwrap();
    }
    s
}

#[test]
fn the_lists_are_up_to_date() {
    let pages = [
        ("prismo-song/sounds.md", sounds()),
        ("prismo-song/wish.md", wish::reference::page()),
        ("prismo-sound/sounds.md", sounds()),
        ("prismo-sound/controls.md", controls()),
    ];
    for (file, page) in pages {
        let at = skills().join(file);
        if std::env::var_os("PRISMO_WRITE_SKILLS").is_some() {
            std::fs::write(&at, &page).unwrap();
        }
        assert!(
            std::fs::read_to_string(&at).is_ok_and(|t| t == page),
            "{file} is out of date: `make skills` writes it"
        );
    }
}

/// What's between two marks, each time.
fn between<'a>(text: &'a str, from: &str, to: &str) -> Vec<&'a str> {
    text.split(from).skip(1).filter_map(|t| t.split(to).next()).collect()
}

/// What's in backticks.
fn code_names(text: &str) -> impl Iterator<Item = &str> {
    text.split('`').skip(1).step_by(2)
}

fn plays(name: &str, code: &str, beats: f64) {
    let dir = std::env::temp_dir().join(format!("prismo-skills-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let at = dir.join(format!("{}.wish", name.replace(['/', ' '], "-")));
    std::fs::write(&at, code).unwrap();
    let (set, said) = load::script(&at, beats).unwrap_or_else(|e| panic!("{name}: {e}"));
    assert!(said.is_empty() || code.contains("print("), "{name}: {said:?}");
    let song = Song { set, pool: Pool { rate: RATE, ..Pool::default() }, lost: vec![] };
    let report = Listening::to(song, None).unwrap_or_else(|e| panic!("{name}: {e}")).report();
    assert!(report.loudness.is_some_and(|l| l > -40.0), "{name} is silent, or nearly: {:?}", report.loudness);
    assert!(report.peak.is_some_and(|p| p < 0.0), "{name} clips: {:?}", report.peak);
    for t in &report.tracks {
        assert!(!t.plays.is_empty(), "{name}: {} can't be heard", t.name);
    }
}

#[test]
fn their_examples_play() {
    let mut n = 0;
    for skill in SKILLS {
        for f in std::fs::read_dir(skills().join(skill).join("examples")).unwrap().flatten() {
            let name = format!("{skill}/{}", f.file_name().to_string_lossy());
            plays(&name, &std::fs::read_to_string(f.path()).unwrap(), 8.0);
            n += 1;
        }
    }
    assert!(n >= 5, "{n}");
}

/// The code in what's to be read, each piece by itself.
#[test]
fn the_code_in_them_runs() {
    let text = |skill: &str| std::fs::read_to_string(skills().join(skill).join("SKILL.md")).unwrap();
    for skill in SKILLS {
        let text = text(skill);
        let pieces = between(&text, "```lua\n", "```");
        assert!(!pieces.is_empty());
        for (i, code) in pieces.iter().enumerate() {
            let code = if code.contains(":clip(") {
                code.to_string()
            } else {
                format!("{code}\nhost.add(\"Try\", p):clip(0, 4, \"c2 e2\")\n")
            };
            plays(&format!("{skill} {i}"), &code, 8.0);
        }
    }
}

/// Every name in backticks that looks like a control's is one, and so is every kind of effect and choice.
#[test]
fn every_control_named_is_there() {
    let text = std::fs::read_to_string(skills().join("prismo-sound/SKILL.md")).unwrap();
    let ids: BTreeSet<&str> = params::prism().iter().map(|p| p.id.as_str()).collect();
    let choices: BTreeSet<String> = params::prism().iter().flat_map(|p| &p.choices).map(|c| c.to_uppercase()).collect();
    let effects: BTreeSet<&str> = devices::all().iter().map(|d| d.kind).collect();
    // These are of Wish and its report, not the sound.
    let others = ["volume", "sub", "noise", "report", "picture", "track", "against", "run_wish", "patch.load", "0"];
    let table = text.split("## From their words").nth(1).unwrap();
    let main = text.split("## What the main controls do").nth(1).unwrap();
    let mut seen = 0;
    for name in code_names(main).filter(|n| {
        !n.is_empty() && n.len() < 24 && n.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    }) {
        assert!(ids.contains(name) || effects.contains(name) || others.contains(&name), "there's no {name}");
        seen += 1;
    }
    assert!(seen > 50, "{seen}");
    // In capitals: a choice, or some of one's words with others beside it.
    for line in table.lines().filter(|l| l.starts_with("| ")) {
        // (What comes after a comma's another thing.)
        let line = line.replace([';', ',', '|'], " | ");
        let words: Vec<&str> = line.split_whitespace().collect();
        let loud = |w: &&str| w.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
        for run in words.split(|w| !loud(&w)).filter(|r| r.iter().any(|w| w.chars().any(|c| c.is_alphabetic()))) {
            let whole = run.join(" ");
            // (Any of the LFOs is just an LFO.)
            let there = choices.contains(&whole) || choices.contains(&format!("{whole} 1"));
            assert!(there, "there's no choice called {whole}");
        }
    }
}
