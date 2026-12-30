// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Settings for effects: ready-made ones, ones of one's own, and whole chains of either. A kept
//! one is a small file in the data folder; a song holds its own settings, so changing or
//! deleting a kept one leaves it be.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::model::Device;
use crate::params::{ParamSpec, Real};

/// A control set as a person would: to an amount, or a choice.
#[derive(Clone, Copy, Debug)]
pub enum V {
    /// In its own unit (a percentage from 0 to 1).
    N(f32),
    S(&'static str),
}
use V::{N, S};

type Set = &'static [(&'static str, V)];

/// Ready-made settings: an effect, then each one's name and what it sets. What isn't said is as
/// it comes.
pub const READY: &[(&str, &[(&str, Set)])] = &[
    (
        "reverb",
        &[
            ("Small room", &[("Size", N(0.2)), ("Decay", N(0.5)), ("Pre-delay", N(3.0)), ("Mix", N(0.13))]),
            ("Bright plate", &[("Size", N(0.45)), ("Decay", N(1.8)), ("Damping", N(0.15)), ("Low cut", N(250.0))]),
            ("Behind a voice", &[("Decay", N(1.6)), ("Pre-delay", N(60.0)), ("Low cut", N(300.0)), ("Mix", N(0.18))]),
            ("Endless", &[("Size", N(1.0)), ("Decay", N(18.0)), ("Damping", N(0.3)), ("Mix", N(0.1))]),
        ],
    ),
    (
        "hall",
        &[
            ("Concert hall", &[("Size", N(0.6)), ("Decay", N(2.4)), ("Pre-delay", N(25.0)), ("Mix", N(0.25))]),
            (
                "Cathedral",
                &[("Size", N(1.0)), ("Decay", N(7.0)), ("Pre-delay", N(50.0)), ("Damping", N(0.6)), ("Mix", N(0.2))],
            ),
            ("Rising cloud", &[("Size", N(1.0)), ("Decay", N(10.0)), ("Bloom", N(500.0)), ("Mix", N(0.14))]),
        ],
    ),
    (
        "delay",
        &[
            ("Slapback", &[("In time", S("Off")), ("Time L", N(95.0)), ("Time R", N(110.0)), ("Feedback", N(0.1))]),
            ("Bouncing eighths", &[("In time", S("1/8")), ("Mode", S("Ping-pong")), ("Feedback", N(0.45))]),
            ("Dotted", &[("In time", S("1/8D")), ("Feedback", N(0.4)), ("Tone", N(5000.0)), ("Mix", N(0.28))]),
            ("Far away", &[("In time", S("1/4")), ("Feedback", N(0.7)), ("Tone", N(1400.0)), ("Mix", N(0.4))]),
        ],
    ),
    (
        "tape",
        &[
            ("One quick echo", &[("Echo every", S("1/16")), ("Feedback", N(0.05)), ("Mix", N(0.35))]),
            ("Dub", &[("Echo every", S("1/8D")), ("Feedback", N(0.85)), ("Age", N(0.65)), ("Mix", N(0.4))]),
            ("Worn out", &[("Echo every", S("1/4")), ("Wobble", N(1.0)), ("Age", N(1.0)), ("Mix", N(0.45))]),
        ],
    ),
    (
        "chorus",
        &[
            ("Gentle", &[("Rate", N(0.4)), ("Depth", N(2.0)), ("Mix", N(0.35))]),
            ("Wide and glassy", &[("Rate", N(0.6)), ("Depth", N(4.5)), ("Width", N(2.0)), ("Mix", N(0.6))]),
            ("Seasick", &[("Rate", N(2.5)), ("Depth", N(8.0)), ("Mix", N(0.8))]),
        ],
    ),
    (
        "flanger",
        &[
            ("Slow jet", &[("Rate", N(0.08)), ("Depth", N(4.0)), ("Feedback", N(0.7)), ("Mix", N(0.28))]),
            (
                "Metal pipe",
                &[("Rate", N(0.03)), ("Depth", N(0.5)), ("Delay", N(4.0)), ("Feedback", N(0.92)), ("Mix", N(0.18))],
            ),
        ],
    ),
    (
        "phaser",
        &[
            (
                "Slow swirl",
                &[("Rate", N(0.12)), ("Depth", N(0.7)), ("Stages", S("6")), ("Feedback", N(0.5)), ("Mix", N(0.32))],
            ),
            ("Fast bubbles", &[("Rate", N(4.0)), ("Depth", N(0.6)), ("Stages", S("4")), ("Mix", N(0.33))]),
            (
                "Deep",
                &[("Rate", N(0.06)), ("Depth", N(1.0)), ("Stages", S("16")), ("Feedback", N(0.7)), ("Mix", N(0.33))],
            ),
        ],
    ),
    (
        "autopan",
        &[
            ("Slow drift", &[("Every", S("16 beats")), ("Amount", N(0.5))]),
            ("Side to side", &[("Every", S("1/2")), ("Amount", N(0.9))]),
            ("Old amp tremolo", &[("Every", S("1/8")), ("Amount", N(0.6)), ("Moves", S("Loudness"))]),
            ("Chopped", &[("Every", S("1/8")), ("Amount", N(1.0)), ("Shape", S("Jump")), ("Moves", S("Loudness"))]),
            ("Pumping", &[("Every", S("1/4")), ("Amount", N(0.8)), ("Shape", S("Rise")), ("Moves", S("Loudness"))]),
        ],
    ),
    (
        "repeat",
        &[
            ("Roll into the next bar", &[("Piece", S("1/16")), ("Every", S("4 beats")), ("Lasts", S("1/4"))]),
            ("Now and then", &[("Piece", S("1/8")), ("Every", S("2 beats")), ("Lasts", S("1/4")), ("Chance", N(0.35))]),
            ("Machine gun", &[("Piece", S("1/32")), ("Every", S("8 beats")), ("Lasts", S("1/2"))]),
            (
                "Falling away",
                &[("Piece", S("1/8")), ("Every", S("8 beats")), ("Lasts", S("4 beats")), ("Dies away", N(0.3))],
            ),
        ],
    ),
    (
        "eq4",
        &[
            ("Clear voice", &[("Low cut", N(100.0)), ("Gain 2", N(-3.0)), ("Freq 3", N(3500.0)), ("Gain 3", N(3.0))]),
            ("Less mud", &[("Freq 2", N(300.0)), ("Gain 2", N(-5.0)), ("Q 2", N(1.0))]),
            ("More air", &[("Freq 4", N(10000.0)), ("Gain 4", N(5.0))]),
            ("More weight", &[("Freq 1", N(80.0)), ("Gain 1", N(4.0))]),
            ("Telephone", &[("Low cut", N(400.0)), ("High cut", N(3200.0)), ("Freq 3", N(1500.0)), ("Gain 3", N(6.0))]),
        ],
    ),
    (
        "filter",
        &[
            ("Next door", &[("Type", S("Low")), ("Cutoff", N(350.0)), ("Resonance", N(0.1))]),
            ("Thin", &[("Type", S("High")), ("Cutoff", N(700.0)), ("Resonance", N(0.2))]),
            ("Whistle", &[("Type", S("Band")), ("Cutoff", N(1500.0)), ("Resonance", N(0.8))]),
        ],
    ),
    (
        "distortion",
        &[
            ("A little warmth", &[("Mode", S("Tube")), ("Drive", N(6.0)), ("Tone", N(12000.0)), ("Output", N(0.0))]),
            ("Fuzz", &[("Mode", S("Hard")), ("Drive", N(30.0)), ("Tone", N(4500.0)), ("Output", N(-8.0))]),
            ("Broken computer", &[("Mode", S("Bits")), ("Drive", N(18.0)), ("Output", N(-4.0))]),
            ("Folded", &[("Mode", S("Sine fold")), ("Drive", N(14.0)), ("Output", N(-5.5))]),
        ],
    ),
    (
        "intune",
        &[
            ("Nobody will notice", &[("Slide", N(140.0)), ("Amount", N(0.7))]),
            ("Firm", &[("Slide", N(35.0)), ("Amount", N(1.0))]),
            ("Robot", &[("Slide", N(0.0)), ("Amount", N(1.0)), ("Scale", S("5 minor"))]),
            ("An octave down", &[("Up or down", N(-12.0)), ("Amount", N(0.0))]),
        ],
    ),
    (
        "vocoder",
        &[
            ("Robot", &[("Robot chord", S("One note")), ("Clearness", N(0.7)), ("Smear", N(15.0))]),
            ("Choir", &[("Robot chord", S("Major")), ("Smear", N(120.0)), ("Breath", N(0.15))]),
            ("Whisper", &[("Robot chord", S("One note")), ("Breath", N(1.0)), ("Clearness", N(0.9))]),
        ],
    ),
    (
        "amp",
        &[
            ("Clean", &[("Amp", S("Clean")), ("Drive", N(0.35)), ("Treble", N(2.0)), ("Output", N(0.0))]),
            ("On the edge", &[("Amp", S("Crunch")), ("Drive", N(0.25)), ("Speaker", S("Small")), ("Output", N(-7.5))]),
            (
                "Loud and heavy",
                &[("Amp", S("Lead")), ("Drive", N(0.6)), ("Middle", N(-3.0)), ("Bass", N(3.0)), ("Output", N(-12.0))],
            ),
            ("Bass guitar", &[("Amp", S("Clean")), ("Drive", N(0.6)), ("Speaker", S("Bass")), ("Output", N(-1.5))]),
            (
                "Tiny radio",
                &[
                    ("Amp", S("Crunch")),
                    ("Drive", N(0.7)),
                    ("Bass", N(-12.0)),
                    ("Speaker", S("Small")),
                    ("Output", N(-14.0)),
                ],
            ),
        ],
    ),
    (
        "compressor",
        &[
            ("Gentle", &[("Threshold", N(-20.0)), ("Ratio", N(2.0)), ("Attack", N(20.0)), ("Knee", N(10.0))]),
            ("A steady voice", &[("Threshold", N(-24.0)), ("Ratio", N(4.0)), ("Attack", N(6.0)), ("Makeup", N(5.0))]),
            (
                "Punchy drums",
                &[
                    ("Threshold", N(-18.0)),
                    ("Ratio", N(4.0)),
                    ("Attack", N(30.0)),
                    ("Release", N(80.0)),
                    ("Makeup", N(4.0)),
                ],
            ),
            (
                "Squashed",
                &[
                    ("Threshold", N(-36.0)),
                    ("Ratio", N(12.0)),
                    ("Attack", N(1.0)),
                    ("Makeup", N(14.0)),
                    ("Mix", N(0.6)),
                ],
            ),
        ],
    ),
    (
        "comp",
        &[
            (
                "Hold it together",
                &[("Threshold", N(-16.0)), ("Ratio", N(2.0)), ("Attack", N(30.0)), ("Makeup", N(2.0))],
            ),
            ("Firmer", &[("Threshold", N(-22.0)), ("Ratio", N(4.0)), ("Attack", N(10.0)), ("Makeup", N(4.0))]),
        ],
    ),
    (
        "limiter",
        &[
            ("Just in case", &[("Gain", N(0.0)), ("Ceiling", N(-1.0))]),
            ("Louder", &[("Gain", N(4.0)), ("Ceiling", N(-1.0))]),
            ("As loud as it goes", &[("Gain", N(10.0)), ("Ceiling", N(-0.5)), ("Release", N(60.0))]),
        ],
    ),
    (
        "gate",
        &[
            ("Quiet between words", &[("Threshold", N(-45.0)), ("Range", N(-20.0)), ("Hold", N(150.0))]),
            ("Tight drums", &[("Threshold", N(-28.0)), ("Hold", N(40.0)), ("Release", N(40.0))]),
        ],
    ),
    ("utility", &[("In the middle", &[("Width", N(0.0))]), ("Wider", &[("Width", N(1.6)), ("Mono below", N(120.0))])]),
];

/// A name, what it's for, and the effects in it with their settings.
type Chain = (&'static str, &'static str, &'static [(&'static str, Set)]);

/// Whole chains, ready-made.
pub const CHAINS: &[Chain] = &[
    (
        "Clear voice",
        "Singing or speech that sits on top of the music",
        &[
            ("eq4", &[("Low cut", N(100.0)), ("Gain 2", N(-3.0)), ("Freq 3", N(3500.0)), ("Gain 3", N(3.0))]),
            ("compressor", &[("Threshold", N(-24.0)), ("Ratio", N(4.0)), ("Attack", N(6.0)), ("Makeup", N(5.0))]),
            ("reverb", &[("Decay", N(1.6)), ("Pre-delay", N(60.0)), ("Low cut", N(300.0)), ("Mix", N(0.15))]),
        ],
    ),
    (
        "Voice in a hall",
        "A slow song, with a big room behind it",
        &[
            ("eq4", &[("Low cut", N(100.0)), ("Gain 2", N(-3.0)), ("Freq 3", N(3500.0)), ("Gain 3", N(2.0))]),
            ("compressor", &[("Threshold", N(-24.0)), ("Ratio", N(3.0)), ("Attack", N(10.0)), ("Makeup", N(4.0))]),
            ("hall", &[("Size", N(0.7)), ("Decay", N(3.5)), ("Mix", N(0.25))]),
        ],
    ),
    (
        "Voice with echo",
        "The ends of lines come back, in time with the song",
        &[
            ("eq4", &[("Low cut", N(100.0)), ("Gain 2", N(-3.0)), ("Freq 3", N(3500.0)), ("Gain 3", N(3.0))]),
            ("compressor", &[("Threshold", N(-24.0)), ("Ratio", N(4.0)), ("Attack", N(6.0)), ("Makeup", N(5.0))]),
            ("delay", &[("In time", S("1/4")), ("Feedback", N(0.3)), ("Tone", N(3000.0)), ("Mix", N(0.2))]),
        ],
    ),
    (
        "Old telephone",
        "Small and far away",
        &[
            ("eq4", &[("Low cut", N(400.0)), ("High cut", N(3200.0)), ("Freq 3", N(1500.0)), ("Gain 3", N(6.0))]),
            ("distortion", &[("Mode", S("Diode")), ("Drive", N(12.0)), ("Output", N(-4.0))]),
        ],
    ),
    (
        "Bigger drums",
        "Weight, punch and a room round them",
        &[
            ("eq4", &[("Freq 1", N(70.0)), ("Gain 1", N(3.0)), ("Freq 4", N(8000.0)), ("Gain 4", N(3.0))]),
            (
                "compressor",
                &[
                    ("Threshold", N(-18.0)),
                    ("Ratio", N(4.0)),
                    ("Attack", N(30.0)),
                    ("Release", N(80.0)),
                    ("Makeup", N(1.5)),
                ],
            ),
            ("reverb", &[("Size", N(0.25)), ("Decay", N(0.6)), ("Low cut", N(250.0)), ("Mix", N(0.14))]),
        ],
    ),
    (
        "Worn cassette",
        "Soft, dusty and a little out of tune",
        &[
            ("distortion", &[("Mode", S("Tube")), ("Drive", N(8.0)), ("Tone", N(5500.0)), ("Output", N(-2.0))]),
            ("chorus", &[("Rate", N(0.5)), ("Depth", N(2.5)), ("Mix", N(0.5))]),
            ("eq4", &[("Low cut", N(60.0)), ("High cut", N(7000.0))]),
        ],
    ),
    (
        "Deep space",
        "Turns anything into a slow, wide cloud",
        &[
            ("chorus", &[("Rate", N(0.3)), ("Depth", N(4.0)), ("Width", N(2.0)), ("Mix", N(0.35))]),
            (
                "delay",
                &[
                    ("In time", S("1/4")),
                    ("Mode", S("Ping-pong")),
                    ("Feedback", N(0.6)),
                    ("Tone", N(3000.0)),
                    ("Mix", N(0.18)),
                ],
            ),
            ("hall", &[("Size", N(1.0)), ("Decay", N(10.0)), ("Bloom", N(400.0)), ("Mix", N(0.1))]),
        ],
    ),
    (
        "Electric guitar",
        "Plug one in, or make a synth sound like one",
        &[
            ("gate", &[("Threshold", N(-55.0)), ("Hold", N(80.0)), ("Release", N(200.0))]),
            ("amp", &[("Amp", S("Crunch")), ("Drive", N(0.55)), ("Output", N(-10.0))]),
            ("tape", &[("Echo every", S("1/8D")), ("Feedback", N(0.25)), ("Mix", N(0.18))]),
            ("reverb", &[("Decay", N(1.2)), ("Mix", N(0.1))]),
        ],
    ),
    (
        "Stutter and echo",
        "Breaks a loop up as it plays",
        &[
            ("repeat", &[("Piece", S("1/16")), ("Every", S("4 beats")), ("Lasts", S("1/4"))]),
            ("tape", &[("Echo every", S("1/8D")), ("Feedback", N(0.5)), ("Mix", N(0.25))]),
        ],
    ),
    (
        "Thick bass",
        "The lows stay clean while the rest growls",
        &[
            ("split", &[("Split into", S("Lows and highs")), ("Part 2", N(-3.0)), ("Low split", N(180.0))]),
            ("1:compressor", &[("Threshold", N(-24.0)), ("Ratio", N(4.0)), ("Makeup", N(4.0))]),
            ("2:distortion", &[("Mode", S("Tube")), ("Drive", N(16.0)), ("Output", N(-5.0))]),
            ("2:chorus", &[("Rate", N(0.4)), ("Depth", N(2.0)), ("Mix", N(0.4))]),
        ],
    ),
    (
        "Smashed drums",
        "The drums as they are, with a squashed copy to fill them out",
        &[
            ("split", &[("Split into", S("2 copies")), ("Part 1", N(3.0)), ("Part 2", N(0.0))]),
            ("2:compressor", &[("Threshold", N(-36.0)), ("Ratio", N(12.0)), ("Attack", N(1.0)), ("Makeup", N(14.0))]),
        ],
    ),
    (
        "Finished song",
        "For the whole song: held together, and loud without breaking",
        &[
            ("comp", &[("Threshold", N(-14.0)), ("Ratio", N(2.0)), ("Attack", N(30.0)), ("Makeup", N(1.0))]),
            ("limiter", &[("Gain", N(3.0)), ("Ceiling", N(-1.0))]),
        ],
    ),
];

/// The value a control has to be to mean this.
fn value(p: &ParamSpec, v: V) -> Option<f32> {
    match v {
        S(name) => p.choices.iter().position(|c| c == name).map(|i| p.choice_value(i)),
        N(x) => Some(match p.real {
            Some(Real::Lin(a, b)) => (x - a) / (b - a),
            Some(Real::Log(a, b)) => (x / a).ln() / (b / a).ln(),
            Some(Real::Curve(m)) => 0.5 + 0.5 * x.signum() * (x.abs() / m).sqrt(),
            None => x,
        })
        .filter(|x| (p.min - 1e-4..=p.max + 1e-4).contains(x))
        .map(|x| x.clamp(p.min, p.max)),
    }
}

/// The controls a name stands for. (The parametric EQ's bands each have a Freq, a Gain and a Q:
/// "Gain 2" is the second band's.)
fn find(params: &[ParamSpec], label: &str) -> Option<usize> {
    params.iter().position(|p| p.label == label).or_else(|| {
        let (name, band) = label.rsplit_once(' ')?;
        params.iter().position(|p| p.label == name && p.group == format!("Band {band}"))
    })
}

fn made(kind: &str, set: Set) -> Option<Device> {
    // "2:reverb" is for the second part of the split before it.
    let (part, kind) = match kind.split_once(':') {
        Some((n, k)) => (Some(n.parse::<u8>().ok()? - 1), k),
        None => (None, kind),
    };
    let spec = crate::devices::spec(kind)?;
    let mut params = spec.defaults();
    for (label, v) in set {
        let i = find(&spec.params, label)?;
        params[i] = value(&spec.params[i], *v)?;
    }
    Some(Device {
        id: 0,
        kind: kind.into(),
        params,
        on: true,
        sidechain: None,
        state: None,
        room: None,
        part,
        other: None,
    })
}

/// The ready-made settings an effect has, by name.
pub fn ready(kind: &str) -> impl Iterator<Item = &'static str> {
    READY.iter().filter(move |r| r.0 == kind).flat_map(|r| r.1.iter().map(|s| s.0))
}

// ---- one's own

#[derive(Serialize, Deserialize)]
struct Kept {
    name: String,
    devices: Vec<Device>,
}

static ELSEWHERE: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Keep them in this folder instead (tests do).
pub fn keep_in(dir: PathBuf) {
    *ELSEWHERE.lock().unwrap() = Some(dir);
}

/// Where an effect's are kept, or chains'.
fn dir(kind: Option<&str>) -> PathBuf {
    let all = ELSEWHERE.lock().unwrap().clone().unwrap_or_else(|| crate::ui::data_dir().join("effects"));
    all.join(kind.map_or("Chains".into(), crate::ui::sanitize))
}
fn file(kind: Option<&str>, name: &str) -> PathBuf {
    dir(kind).join(format!("{}.json", crate::ui::sanitize(name.trim())))
}
fn read(p: &Path) -> Option<Kept> {
    serde_json::from_str(&std::fs::read_to_string(p).ok()?).ok()
}

pub fn exists(kind: Option<&str>, name: &str) -> bool {
    !name.trim().is_empty() && file(kind, name).exists()
}

/// The names of those kept, in order.
pub fn mine(kind: Option<&str>) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir(kind))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| Some(read(&e.path())?.name))
        .collect();
    v.sort_by_key(|n| n.to_lowercase());
    v
}

/// Keep an effect's settings (or a chain's, with no kind) by a name, in place of any that has it.
pub fn keep(kind: Option<&str>, name: &str, devices: &[Device]) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("it needs a name".into());
    }
    std::fs::create_dir_all(dir(kind)).map_err(|e| e.to_string())?;
    // What one listens to is a track of this song's, and means nothing in another. One effect by itself is no
    // part of anything.
    let part = |d: &Device| d.part.filter(|_| kind.is_none());
    let devices =
        devices.iter().map(|d| Device { id: 0, sidechain: None, part: part(d), other: None, ..d.clone() }).collect();
    let text = serde_json::to_string_pretty(&Kept { name: name.into(), devices }).map_err(|e| e.to_string())?;
    let file = file(kind, name);
    let part = file.with_extension("part");
    std::fs::write(&part, text).and_then(|_| std::fs::rename(&part, file)).map_err(|e| e.to_string())
}

pub fn forget(kind: Option<&str>, name: &str) -> Result<(), String> {
    std::fs::remove_file(file(kind, name)).map_err(|e| e.to_string())
}

/// An effect's settings, or a chain, by name: one's own before a ready-made one. (Their ids are
/// all 0: they're for whoever adds them to give.)
pub fn get(kind: Option<&str>, name: &str) -> Option<Vec<Device>> {
    if let Some(k) = read(&file(kind, name)) {
        // From a newer Prismo, or by hand: only what's known here.
        return Some(k.devices.into_iter().filter(|d| crate::devices::spec(&d.kind).is_some()).collect());
    }
    match kind {
        Some(kind) => {
            let set = READY.iter().find(|r| r.0 == kind)?.1.iter().find(|s| s.0 == name)?.1;
            Some(vec![made(kind, set)?])
        }
        None => CHAINS.iter().find(|c| c.0 == name)?.2.iter().map(|(k, set)| made(k, set)).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ready_made_ones_are_what_they_say() {
        for (kind, sets) in READY {
            for (name, set) in *sets {
                // One is what the effect comes as, named so it can be gone back to.
                let same = *name == "Roll into the next bar";
                let d = made(kind, set).unwrap_or_else(|| panic!("{kind}: {name}"));
                let new = crate::devices::spec(kind).unwrap().defaults();
                assert_eq!(d.params == new, same, "{kind}: {name} does nothing");
            }
        }
        for (name, _, of) in CHAINS {
            for (kind, set) in *of {
                assert!(made(kind, set).is_some(), "{name}: {kind}");
            }
        }
        let show = |kind: &str, name: &str, label: &str| {
            let d = &get(Some(kind), name).unwrap()[0];
            let p = &crate::devices::spec(kind).unwrap().params;
            let i = find(p, label).unwrap();
            p[i].show(d.params[i])
        };
        assert_eq!(show("delay", "Slapback", "Time L"), "95 ms");
        assert_eq!(show("delay", "Dotted", "In time"), "1/8D");
        assert_eq!(show("compressor", "Squashed", "Ratio"), "12");
        assert_eq!(show("eq4", "Less mud", "Gain 2"), "-5.0 dB");
        assert_eq!(show("comp", "Firmer", "Attack"), "10 ms");
    }

    #[test]
    fn a_ready_made_one_is_never_too_loud() {
        let mut s = crate::model::Set::demo();
        s.tracks.truncate(1);
        for (name, ..) in CHAINS {
            s.tracks[0].devices = get(None, name).unwrap();
            for (i, d) in s.tracks[0].devices.iter_mut().enumerate() {
                d.id = 9000 + i as u64;
            }
            let x = crate::audio::bounce(&s, &Default::default(), 48000.0, 0.0);
            let peak = x.iter().fold(0f32, |m, v| m.max(v.abs()));
            assert!((0.02..2.0).contains(&peak), "{name}: {peak}");
        }
    }
}
