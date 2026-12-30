// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The effects inside a synth's sound, as a chain: the sound goes through them in order. The
//! engine has twelve places, each with an effect in it or none, so to put one before another
//! is to swap what's in two places, and what moves them goes along.

use super::{Dial, Values, at, plain};
use crate::devices::{self, DeviceSpec};
use crate::model::Instrument;

/// How many there's room for.
pub const MOST: usize = 12;
/// An effect's dials after its fourth: they come after everything else on the page.
pub const MORE: usize = 10;
/// The control that isn't lettered: how much of it there is.
const MIX: &str = "mix";
/// All that's in one place.
const PARTS: [&str; 16] =
    ["type", MIX, "a", "b", "c", "d", "e", "f", "g", "h", "place", "out", "lo", "hi", "wlo", "whi"];
/// The engine's destinations: what they turn, and the numbers of the first eight places' and of
/// the last four's.
const DESTS: [(&str, i32, i32); 12] = [
    (MIX, 65, 89),
    ("a", 73, 93),
    ("b", 81, 97),
    ("c", 107, 115),
    ("d", 119, 127),
    ("e", 131, 139),
    ("f", 143, 151),
    ("out", 187, 195),
    ("lo", 199, 207),
    ("hi", 211, 219),
    ("wlo", 243, 251),
    ("whi", 255, 263),
];

/// Which of the sound an effect hears: the word, the engine's number, and what that is.
pub const PLACES: [(&str, f32, &str); 6] = [
    ("All of it", 0.0, "It goes on the whole sound"),
    ("Lows", 3.0, "It goes on the low part only"),
    ("Middle", 4.0, "It goes on the middle only, neither low nor high"),
    ("Highs", 5.0, "It goes on the high part only"),
    ("Centre", 6.0, "It goes on what's the same on both sides"),
    ("Sides", 7.0, "It goes on what's different on each side"),
];

fn id(n: usize, what: &str) -> String {
    format!("fx{n}_{what}")
}

/// The places (from 1) that have an effect in them, in order.
pub fn chain(inst: &Instrument) -> Vec<usize> {
    if !matches!(inst, Instrument::Prism { .. }) {
        return vec![];
    }
    (1..=MOST).filter(|n| devices::inside(inst, *n).is_some()).collect()
}

pub fn name(inst: &Instrument, n: usize) -> &'static str {
    devices::inside(inst, n).map_or("", |d| d.name)
}

/// The effects there are to add. (A Convolution's room can't be put inside a sound: on a track it can.)
pub fn all() -> impl Iterator<Item = &'static DeviceSpec> {
    devices::all().iter().filter(|d| d.engine.is_some() && d.kind != "convolve")
}

/// The controls it has, in the order of its dials.
fn controls(d: &DeviceSpec) -> Vec<&'static str> {
    let lettered = PARTS[2..10].iter().enumerate();
    let there = lettered.filter(|(k, _)| d.params.get(k + 1).is_some_and(|p| !p.hidden)).map(|x| *x.1);
    std::iter::once(MIX).chain(there).collect()
}

/// Which of its controls dial `i` of the page is.
fn control(inst: &Instrument, n: usize, i: usize) -> Option<&'static str> {
    let k = if i < 4 { i } else { i.checked_sub(MORE)? + 4 };
    controls(devices::inside(inst, n)?).get(k).copied()
}

/// An effect's dials, each with its number on the page.
pub fn dials(inst: &Instrument, n: usize) -> Vec<(usize, Dial)> {
    let Some(d) = devices::inside(inst, n) else { return vec![] };
    let number = |k: usize| if k < 4 { k } else { MORE + k - 4 };
    let dial = |(k, what): (usize, &'static str)| {
        let id = id(n, what);
        if what == MIX {
            return (number(k), plain(inst, &id, "How much", "How much of it is heard"));
        }
        let p = &d.params[PARTS.iter().position(|p| *p == what).unwrap_or(2) - 1];
        let v = at(inst, &id);
        let says = devices::instead_inside(inst, &id).unwrap_or_else(|| p.show(v));
        (number(k), Dial { name: p.label.as_str(), at: p.to_norm(v), says, about: about(&p.label) })
    };
    controls(d).into_iter().enumerate().map(dial).collect()
}

fn about(label: &str) -> &'static str {
    match label {
        "Size" => "How big a place it sounds like",
        "Decay" => "How long it rings on",
        "Damping" => "How soon its high part dies away",
        "Low damping" => "How soon its low part dies away",
        "Pre-delay" => "How long before it's heard",
        "Bloom" => "How slowly it swells up",
        "Width" | "Stereo" => "How far apart its left and right are",
        "Low cut" => "Leaves out what's lower than this",
        "High cut" => "Leaves out what's higher than this",
        "Time L" => "How long before it comes back, on the left",
        "Time R" => "How long before it comes back, on the right",
        "In time" => "Comes back in time with the song, this far apart",
        "Feedback" => "How much of it goes round again",
        "Tone" => "Darker or brighter",
        "Rate" => "How fast it moves",
        "Depth" => "How far it moves",
        "Drive" => "How hard it's pushed",
        "Mode" => "Which way it does it",
        "Bias" => "Pushes one side harder: a buzz an octave up",
        "Output" | "Makeup" | "Gain" => "Louder or quieter after it",
        "Threshold" => "How loud it has to be before anything's done",
        "Ratio" => "How firmly it's held down",
        "Attack" => "How soon it takes hold",
        "Release" => "How soon it lets go",
        "Shift" => "How far every tone's moved: bells and robots",
        "Resonance" => "A ring at the edge of what it lets through",
        _ => "One of its own controls",
    }
}

/// What turning one of its dials sets.
pub fn turn(inst: &Instrument, n: usize, i: usize, x: f32) -> Values {
    let Some(what) = control(inst, n, i) else { return vec![] };
    let real = PARTS.iter().position(|p| *p == what).filter(|_| what != MIX);
    let p = real.and_then(|k| devices::inside(inst, n)?.params.get(k - 1));
    vec![(id(n, what), p.map_or(x, |p| p.from_norm(x)))]
}

/// The engine's number for what one of its dials turns, to have it moved. None: nothing can.
pub(super) fn dest(inst: &Instrument, n: usize, i: usize) -> Option<f32> {
    let what = control(inst, n, i)?;
    let d = DESTS.iter().find(|d| d.0 == what)?;
    // What's chosen from a list would jump from one to the next.
    let k = PARTS.iter().position(|p| *p == what)?;
    let list = what != MIX && devices::inside(inst, n)?.params.get(k - 1).is_some_and(|p| !p.choices.is_empty());
    (!list).then(|| number(d, n) as f32)
}

fn number(d: &(&str, i32, i32), n: usize) -> i32 {
    if n <= 8 { d.1 + n as i32 - 1 } else { d.2 + n as i32 - 9 }
}

/// Which place a destination's in, and which of DESTS it is.
pub(super) fn place_of(dest: i32) -> Option<(usize, usize)> {
    (1..=MOST).find_map(|n| DESTS.iter().position(|d| number(d, n) == dest).map(|k| (n, k)))
}

/// The effects in this order, by where they are now, from the first place on; the ones left
/// out are taken out. What moves them goes with them.
pub fn arranged(inst: &Instrument, order: &[usize]) -> Values {
    let mut v: Values = vec![];
    for n in 1..=MOST {
        match order.get(n - 1) {
            Some(from) if *from == n => {}
            Some(from) => v.extend(PARTS.iter().map(|p| (id(n, p), at(inst, &id(*from, p))))),
            None => v.push((id(n, "type"), 0.0)),
        }
    }
    for m in 1..=64 {
        let Some((n, k)) = place_of(at(inst, &format!("mod{m}_dest")) as i32) else { continue };
        match order.iter().position(|from| *from == n) {
            Some(to) => v.push((format!("mod{m}_dest"), number(&DESTS[k], to + 1) as f32)),
            // (One that moves an empty place is left: it's nothing to do with this.)
            None if devices::inside(inst, n).is_some() => v.push((format!("mod{m}_dest"), 0.0)),
            None => {}
        }
    }
    v.retain(|(id, x)| at(inst, id) != *x);
    v
}

/// Where one of their controls is once they're in this order: None if it's gone. (Anything
/// else's control stays as it is.)
pub fn carried(control: &str, order: &[usize]) -> Option<String> {
    let place = control.strip_prefix("fx").and_then(|c| c.split_once('_'));
    let Some((n, what)) = place.and_then(|(n, w)| Some((n.parse::<usize>().ok()?, w))) else {
        return Some(control.into());
    };
    order.iter().position(|from| *from == n).map(|to| id(to + 1, what))
}

/// One more, after the others: what that sets, once they've been arranged as they are.
pub fn add(inst: &Instrument, kind: &str) -> Option<(usize, Values)> {
    let n = chain(inst).len() + 1;
    let d = all().find(|d| d.kind == kind).filter(|_| n <= MOST)?;
    let mut v = vec![(id(n, "type"), d.engine? as f32)];
    let knobs = d.defaults();
    v.extend((1..10).map(|k| (id(n, PARTS[k]), knobs.get(k - 1).copied().unwrap_or(0.0))));
    let plain = [("place", 0.0), ("out", 0.0), ("lo", 20.0), ("hi", 20000.0), ("wlo", 20.0), ("whi", 20000.0)];
    v.extend(plain.map(|(p, x)| (id(n, p), x)));
    Some((n, v))
}

#[cfg(test)]
mod tests {
    use super::super::instrument_with;
    use super::*;

    fn with(kinds: &[&str]) -> Instrument {
        kinds.iter().fold(Instrument::prism(None), |i, k| {
            let (_, v) = add(&i, k).unwrap();
            instrument_with(&i, v)
        })
    }

    #[test]
    fn the_engine_calls_them_what_this_does() {
        let p = crate::params::prism();
        let dests = &p.iter().find(|p| p.id == "mod1_dest").unwrap().choices;
        let names = [
            ("mix", "MIX"),
            ("out", "LEVEL"),
            ("lo", "LOW CUT"),
            ("hi", "HIGH CUT"),
            ("wlo", "WET LOW"),
            ("whi", "WET HIGH"),
        ];
        for d in &DESTS {
            for n in 1..=MOST {
                let what = names.iter().find(|x| x.0 == d.0).map_or(d.0.to_uppercase(), |x| x.1.into());
                assert_eq!(dests[number(d, n) as usize].to_uppercase(), format!("FX {n} {what}"));
                assert_eq!(place_of(number(d, n)).map(|x| x.0), Some(n));
            }
        }
        assert!(PARTS.iter().all(|w| p.iter().any(|p| p.id == id(12, w))));
        assert_eq!(p.iter().filter(|p| p.id.starts_with("fx3_")).count(), PARTS.len());
    }

    #[test]
    fn one_goes_before_another_with_what_moves_it() {
        let mut i = with(&["delay", "distortion", "reverb"]);
        assert_eq!(chain(&i), [1, 2, 3]);
        i.set_value("fx2_a", 0.9);
        i.set_value("mod5_source", 6.0);
        i.set_value("mod5_dest", dest(&i, 2, 1).unwrap());
        i.set_value("mod5_amount", 0.3);
        let j = instrument_with(&i, arranged(&i, &[2, 1, 3]));
        assert_eq!((name(&j, 1), name(&j, 2), name(&j, 3)), ("Distortion", "Delay", "Reverb"));
        assert_eq!(at(&j, "fx1_a"), 0.9);
        assert_eq!(Some(at(&j, "mod5_dest")), dest(&j, 1, 1));
        assert_eq!(instrument_with(&j, arranged(&j, &[2, 1, 3])), instrument_with(&i, vec![]));
        assert_eq!(carried("fx2_a", &[2, 1, 3]).as_deref(), Some("fx1_a"));
        assert_eq!(carried("f1_cutoff", &[2, 1, 3]).as_deref(), Some("f1_cutoff"));
        // Taken out, it's gone, and so is what moved it.
        let j = instrument_with(&i, arranged(&i, &[1, 3]));
        assert_eq!((chain(&j).len(), name(&j, 2), at(&j, "mod5_dest")), (2, "Reverb", 0.0));
        assert_eq!(carried("fx2_a", &[1, 3]), None);
    }

    #[test]
    fn every_dial_of_every_effect() {
        for d in all() {
            let i = with(&[d.kind]);
            let dials = dials(&i, 1);
            assert!((4..=9).contains(&dials.len()), "{}: {}", d.name, dials.len());
            for (k, was) in &dials {
                assert!(!was.name.is_empty() && !was.says.is_empty(), "{} {k}", d.name);
                for x in [0.0, 1.0] {
                    let j = instrument_with(&i, turn(&i, 1, *k, x));
                    let now = super::dials(&j, 1).into_iter().find(|n| n.0 == *k).unwrap().1;
                    assert!((now.at - x).abs() < 0.01, "{} {}: {x} {}", d.name, was.name, now.at);
                }
            }
        }
        let full = with(&["chorus"; MOST]);
        assert!(add(&full, "delay").is_none());
        assert!(!all().any(|d| d.kind == "convolve"));
    }
}
