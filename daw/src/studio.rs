// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The Studio's thinking: an instrument seen as a few pages of four dials each. A dial may be
//! one of the engine's controls or several moved together ("Thick" is voices and detune), and
//! whatever it turns is ordinary values, so everything else (undo, automation, saving) works
//! as it does for a knob. Also the wave and filter shapes the pictures draw, and Blend.

use crate::model::{Instrument, Synth};

pub mod effects;
pub mod mover;
pub mod recorded;
pub mod shapes;
pub mod waves;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Page {
    /// Where the sound starts: an oscillator's wave.
    Wave,
    /// Or a recording
    Recording,
    /// Or a drum
    Hit,
    /// A filter
    Light,
    /// How loud, over a note.
    Shape,
    /// Something moving by itself.
    Motion,
    /// Echo and room
    Space,
    /// All that's done to it after, in order.
    Effects,
    /// Four sounds, and anywhere between them.
    Blend,
    /// What rings, and where it's struck.
    Body,
    /// Tones that bend each other.
    Tones,
    /// Several recordings, and the keys that play each.
    Keys,
    /// Toys that play it by themselves (selfplay.rs).
    Player,
    /// A loop to layer it on (tape.rs).
    Tape,
}

impl Page {
    pub fn name(self) -> &'static str {
        match self {
            Page::Wave => "Wave",
            Page::Recording => "Recording",
            Page::Hit => "Hit",
            Page::Light => "Light",
            Page::Shape => "Shape",
            Page::Motion => "Motion",
            Page::Space => "Space",
            Page::Effects => "Effects",
            Page::Keys => "Keys",
            Page::Body => "Body",
            Page::Tones => "Tones",
            Page::Blend => "Blend",
            Page::Player => "Player",
            Page::Tape => "Tape",
        }
    }
    /// What it is in a few words, under its name.
    pub fn what(self) -> &'static str {
        match self {
            Page::Wave => "What it's made of",
            Page::Recording => "What it's made of",
            Page::Hit => "The drum itself",
            Page::Light => "Bright or dark",
            Page::Shape => "How a note goes",
            Page::Motion => "Moves by itself",
            Page::Space => "Echo and room",
            Page::Effects => "All of them",
            Page::Blend => "Between sounds",
            Page::Body => "What rings",
            Page::Tones => "Tones that bend",
            Page::Keys => "A sound a key",
            Page::Player => "Plays for you",
            Page::Tape => "Loop and layer",
        }
    }
    /// Which part of making a sound it belongs to: the sound, what's done to it, or playing with it.
    pub fn part(self) -> usize {
        match self {
            Page::Space | Page::Effects => 1,
            Page::Blend | Page::Player | Page::Tape => 2,
            _ => 0,
        }
    }
    /// What it's for, said over its picture.
    pub fn about(self) -> &'static str {
        match self {
            Page::Wave => "Drag up or down to change the wave, across to twist it.",
            Page::Recording => "Drag to where it should start.",
            Page::Hit => "Press a pad to choose a drum. Drag its skin to tune it.",
            Page::Light => "How bright it is. Drag across for more, up for a sharper edge.",
            Page::Shape => "How a note begins, holds and ends. Drag the points.",
            Page::Motion => "It moves the sound by itself. Drag down for slower, out for further.",
            Page::Space => "The room it's in. Drag across for echo, up for a bigger room.",
            Page::Effects => "It goes through these in order. Drag one to put it before another.",
            Page::Blend => "A sound in each corner. Drag the light anywhere between them.",
            Page::Body => "Drag along it to where it's struck, and up to strike it harder.",
            Page::Tones => "One tone bends another. Drag up for more, across for another colour.",
            Page::Keys => "Each recording plays the keys under it. Drag its sides.",
            Page::Player => "It plays by itself. Press a key to move it higher or lower.",
            Page::Tape => "Record a layer, then another over it. Drag the tape to spin it by hand.",
        }
    }
}

/// The pages an instrument has. A plugin's sound is made in a window of its own.
pub fn pages(inst: &Instrument) -> &'static [Page] {
    use Page::*;
    match inst {
        Instrument::Prism { .. } => &[Wave, Light, Shape, Motion, Space, Effects, Blend, Player, Tape],
        Instrument::Kit { .. } => &[Hit, Light, Space, Player, Tape],
        Instrument::Sampler { sample: Some(r), .. } if !r.zones.is_empty() => {
            &[Keys, Light, Shape, Space, Player, Tape]
        }
        Instrument::Sampler { sample: Some(r), .. } if r.chops.is_empty() => {
            &[Recording, Keys, Light, Shape, Space, Player, Tape]
        }
        Instrument::Sampler { .. } => &[Recording, Light, Shape, Space, Player, Tape],
        Instrument::Font { .. } => &[Light, Shape, Space, Player, Tape],
        Instrument::Own { synth: Synth::Bodies, .. } => &[Body, Space, Player, Tape],
        Instrument::Own { synth: Synth::Fm, .. } => &[Tones, Shape, Space, Player, Tape],
        // The drums have no envelope: a hit's as long as it is.
        Instrument::Model { .. } if spec(inst, "env_attack").is_some() => &[Shape, Space, Player, Tape],
        Instrument::Model { .. } | Instrument::Gear { .. } | Instrument::Plugin { .. } => &[Space, Player, Tape],
    }
}

/// A dial as it stands.
#[derive(Clone, Debug, PartialEq)]
pub struct Dial {
    pub name: &'static str,
    /// 0 .. 1
    pub at: f32,
    pub says: String,
    pub about: &'static str,
    /// Where nothing is: it's lit from there to where it's turned.
    pub from: f32,
    /// How many places it has, if it only goes to a few (0: anywhere).
    pub places: usize,
}

impl Dial {
    pub(crate) fn new(name: &'static str, at: f32, says: String, about: &'static str) -> Dial {
        Dial { name, at, says, about, from: 0.0, places: 0 }
    }
    /// Of one of the engine's controls: it rests and stops where that does.
    fn of(self, p: &crate::params::ParamSpec) -> Dial {
        Dial { from: p.middle().unwrap_or(0.0), places: if p.stepped() { p.choices.len() } else { 0 }, ..self }
    }
}

// What the engine's numbers mean (prismo_engine.h).
const ENV2: f32 = 2.0;
const LFO1: f32 = 4.0;
/// The two filters' brightness.
const CUTOFF: [f32; 2] = [17.0, 21.0];
const DELAY: i32 = 2;
const REVERB: i32 = 1;
const CHORUS: i32 = 3;

// Space's dials, whoever's effects they turn.
const ECHO: (&str, &str) = ("Echo", "It comes back again and again");
const ROOM: (&str, &str) = ("Room", "The space it's played in");
const TIME: (&str, &str) = ("Echo time", "How long before it comes back");
const SWIRL: (&str, &str) = ("Swirl", "Wide and drifting, like several at once");

/// The track effect each of Space's dials turns, for what has none of its own (drums,
/// recordings, plugins), and which of its values.
pub const TRACK_SPACE: [(&str, usize); 4] = [("delay", 0), ("reverb", 0), ("delay", IN_TIME), ("chorus", 0)];
/// Where a delay's note length is among its values.
const IN_TIME: usize = 6;

fn track_effect<'a>(devices: &'a [crate::model::Device], kind: &str) -> Option<&'a crate::model::Device> {
    devices.iter().find(|d| d.kind == kind && d.on)
}

/// Space's dials as a track's effects have them.
pub fn track_space(devices: &[crate::model::Device]) -> [Dial; 4] {
    let words = [ECHO, ROOM, TIME, SWIRL];
    std::array::from_fn(|i| {
        let (kind, which) = TRACK_SPACE[i];
        let v = track_effect(devices, kind).and_then(|d| d.params.get(which)).copied();
        if i == 2 {
            return echo_time_dial(v);
        }
        let v = v.unwrap_or(0.0);
        Dial::new(words[i].0, v, percent(v), words[i].1)
    })
}

/// What Motion can move: its name, the engine's number for it, and how far is far.
pub const MOVES: [(&str, f32, f32); 4] =
    [("Brightness", CUTOFF[0], 0.6), ("Pitch", 31.0, 0.02), ("Loudness", 29.0, 0.9), ("Wave", 4.0, 0.6)];

fn spec<'a>(inst: &Instrument, id: &str) -> Option<&'a crate::params::ParamSpec> {
    crate::params::index_of(inst, id).map(|i| &crate::params::instrument(inst)[i])
}

pub(crate) fn at(inst: &Instrument, id: &str) -> f32 {
    inst.at(id, spec(inst, id).map_or(0.0, |p| p.def))
}

type Values = Vec<(String, f32)>;

/// One of an oscillator's controls, by the engine's id (0: A, 1: B, 2: C).
pub fn osc(o: usize, what: &str) -> String {
    format!("{}_{what}", ["a", "b", "c"][o.min(2)])
}

fn one(id: impl Into<String>, v: f32) -> Values {
    vec![(id.into(), v)]
}

/// A dial that's one of the engine's controls.
fn plain(inst: &Instrument, id: &str, name: &'static str, about: &'static str) -> Dial {
    let Some(p) = spec(inst, id) else { return Dial::new(name, 0.0, String::new(), about) };
    let v = at(inst, id);
    // A share of something reads as one.
    let says = if p.unit.is_empty() && p.min == 0.0 && p.max == 1.0 { percent(v) } else { p.show(v) };
    Dial::new(name, p.to_norm(v), says, about).of(p)
}

fn percent(x: f32) -> String {
    if x < 0.005 { "Off".into() } else { format!("{:.0}%", x * 100.0) }
}

/// The modulation that has this source moving this.
fn route(inst: &Instrument, from: f32, to: f32) -> Option<usize> {
    (1..=64).find(|n| at(inst, &format!("mod{n}_source")) == from && at(inst, &format!("mod{n}_dest")) == to)
}

fn free_route(inst: &Instrument) -> Option<usize> {
    (1..=64).find(|n| at(inst, &format!("mod{n}_source")) == 0.0 || at(inst, &format!("mod{n}_dest")) == 0.0)
}

fn set_route(inst: &Instrument, from: f32, to: f32, amount: f32) -> Values {
    if let Some(n) = route(inst, from, to) {
        return one(format!("mod{n}_amount"), amount);
    }
    if amount <= 0.0 {
        return vec![];
    }
    let Some(n) = free_route(inst) else { return vec![] };
    [("source", from), ("dest", to), ("amount", amount), ("aux", 0.0), ("curve", 0.0), ("bipolar", 0.0)]
        .into_iter()
        .map(|(k, v)| (format!("mod{n}_{k}"), v))
        .collect()
}

/// What Motion moves now (an index in MOVES).
pub fn moves(inst: &Instrument) -> usize {
    MOVES
        .iter()
        .position(|m| route(inst, LFO1, m.1).is_some_and(|n| at(inst, &format!("mod{n}_amount")) != 0.0))
        .unwrap_or(0)
}

/// Move something else instead, as far as that goes.
pub fn move_this(inst: &Instrument, what: usize) -> Values {
    let was = moves(inst);
    if was == what {
        // It's the first unless another is: pressed while nothing moves, it's to start it.
        let still = moving(inst) == 0.0;
        return if still { set_route(inst, LFO1, MOVES[what].1, 0.3 * MOVES[what].2) } else { vec![] };
    }
    let depth = moving(inst).max(0.3);
    let mut v = set_route(inst, LFO1, MOVES[was].1, 0.0);
    let mut then = inst.clone();
    v.iter().for_each(|(id, x)| then.set_value(id, *x));
    v.extend(set_route(&then, LFO1, MOVES[what].1, depth * MOVES[what].2));
    v
}

/// How far Motion goes, 0 .. 1.
pub fn moving(inst: &Instrument) -> f32 {
    let (_, to, far) = MOVES[moves(inst)];
    route(inst, LFO1, to).map_or(0.0, |n| (at(inst, &format!("mod{n}_amount")).abs() / far).min(1.0))
}

/// The effect of this type, if the sound has one.
fn effect(inst: &Instrument, kind: i32) -> Option<usize> {
    (1..=12).find(|n| at(inst, &format!("fx{n}_type")) == kind as f32)
}

/// This much of an effect: the sound's own, or one put in the first free place.
fn set_effect(inst: &Instrument, kind: i32, mix: f32) -> Values {
    if let Some(n) = effect(inst, kind) {
        return one(format!("fx{n}_mix"), mix);
    }
    let free = (1..=12).find(|n| at(inst, &format!("fx{n}_type")) == 0.0);
    let (Some(n), true) = (free, mix > 0.0) else { return vec![] };
    let knobs: [f32; 6] = match kind {
        DELAY => [0.5, 0.5, 0.4, 0.5, 0.5, echo_value(0.4)],
        REVERB => [0.6, 0.55, 0.5, 0.08, 1.0, 0.5],
        _ => [0.4, 0.5, 0.5, 0.0, 0.5, 0.8],
    };
    let mut v = vec![(format!("fx{n}_type"), kind as f32), (format!("fx{n}_mix"), mix)];
    v.extend(knobs.iter().enumerate().map(|(k, x)| (format!("fx{n}_{}", (b'a' + k as u8) as char), *x)));
    v
}

/// The echoes the Echo time dial goes between, all in time with the song: the engine's note
/// length, the beats that is, and how it's said.
const ECHOES: [(usize, f32, &str); 6] = [
    (3, 0.25, "1/4 beat"),
    (6, 0.5, "1/2 beat"),
    (8, 0.75, "3/4 beat"),
    (9, 1.0, "1 beat"),
    (11, 1.5, "1.5 beats"),
    (12, 2.0, "2 beats"),
];

/// The engine's number for a place on the dial, and which echo a number's nearest.
fn echo_value(x: f32) -> f32 {
    ECHOES[(x.clamp(0.0, 1.0) * 5.0).round() as usize].0 as f32 / 15.0
}
fn echo_of(v: f32) -> usize {
    let n = (v * 15.0).round() as usize;
    (0..ECHOES.len()).min_by_key(|i| ECHOES[*i].0.abs_diff(n)).unwrap_or(2)
}

fn echo_time_dial(v: Option<f32>) -> Dial {
    let i = v.map_or(2, echo_of);
    let says = if v.is_some() { ECHOES[i].2 } else { "No echo" };
    Dial { places: ECHOES.len(), ..Dial::new(TIME.0, i as f32 / 5.0, says.into(), TIME.1) }
}

/// Beats between a sound's echoes (its own, or for what has none, its track's).
pub fn echo_beats(inst: &Instrument, devices: &[crate::model::Device]) -> f32 {
    let v = match inst {
        Instrument::Prism { .. } => effect(inst, DELAY).map(|n| at(inst, &format!("fx{n}_f"))),
        _ => track_effect(devices, "delay").and_then(|d| d.params.get(IN_TIME)).copied(),
    };
    ECHOES[v.map_or(2, echo_of)].1
}

/// The value a track's effect has for a place on dial `i` of Space.
pub fn track_space_value(i: usize, x: f32) -> f32 {
    if i == 2 { echo_value(x) } else { x.clamp(0.0, 1.0) }
}

fn effect_dial(inst: &Instrument, kind: i32, name: &'static str, about: &'static str) -> Dial {
    let mix = effect(inst, kind).map_or(0.0, |n| at(inst, &format!("fx{n}_mix")));
    Dial::new(name, mix, percent(mix), about)
}

/// Where a chopped recording's pieces start, in seconds.
pub fn chops(inst: &Instrument) -> &[f32] {
    match inst {
        Instrument::Sampler { sample: Some(r), .. } => &r.chops,
        _ => &[],
    }
}

/// An instrument's recordings, if it has several.
pub fn zones(inst: &Instrument) -> &[crate::model::Zone] {
    match inst {
        Instrument::Sampler { sample: Some(r), .. } => &r.zones,
        _ => &[],
    }
}

/// How long the recording an instrument plays may be started into, in seconds.
fn tape_length(inst: &Instrument) -> f32 {
    match inst {
        Instrument::Sampler { sample: Some(r), .. } => {
            crate::mine::recording(&r.path, 48000.0).map_or(2.0, |a| a.frames as f32 / 48000.0 * 0.95)
        }
        _ => 2.0,
    }
    .clamp(0.05, 10.0)
}

/// What a page turns, when each dial is one control of the engine: its id, name, and about.
fn controls(inst: &Instrument, page: Page, pad: usize) -> Option<[(String, &'static str, &'static str); 4]> {
    let c = |id: &str, name, about| (id.to_string(), name, about);
    Some(match (page, inst) {
        (Page::Hit, _) => [
            c(&format!("pad{}.tune", pad + 1), "Pitch", "A bigger drum or a smaller one"),
            c(&format!("pad{}.decay", pad + 1), "Ring", "How long it rings"),
            c(&format!("pad{}.tone", pad + 1), "Body", "What the drum is made of"),
            c(&format!("pad{}.snap", pad + 1), "Snap", "How hard the stick hits"),
        ],
        (Page::Body, _) => [
            c("where", "Where", "Near its end is thin and bright, the middle round and hollow"),
            c("hard", "Hardness", "From a soft felt to a steel hammer"),
            c("ring", "Ring", "How long it goes on"),
            c("bright", "Brightness", "How long the high part of it lasts"),
        ],
        (Page::Tones, _) => [
            c("t2_ratio", "Colour", "How high the tone is that does the bending"),
            c("2>1", "Metal", "How far it bends the one you hear"),
            c("2>2", "Buzz", "How far it bends itself"),
            c("t2_decay", "Settle", "How long it takes to calm down"),
        ],
        (Page::Light, Instrument::Kit { .. }) => [
            c(&format!("pad{}.cutoff", pad + 1), "Brightness", "How much light gets through"),
            c(&format!("pad{}.resonance", pad + 1), "Edge", "A ring at the edge of the light"),
            c(&format!("pad{}.drive", pad + 1), "Grit", "Rougher and fuller"),
            c(&format!("pad{}.level", pad + 1), "Loudness", "This drum against the others"),
        ],
        (Page::Light, Instrument::Sampler { .. } | Instrument::Font { .. }) => [
            c("cutoff", "Brightness", "How much light gets through"),
            c("resonance", "Edge", "A ring at the edge of the light"),
            c("fenv_amount", "Pluck", "How far each note opens it"),
            c("fenv_decay", "Pluck time", "How long that takes to close"),
        ],
        (Page::Shape, Instrument::Sampler { .. } | Instrument::Font { .. }) => [
            c("amp_attack", "Fade in", "How gently a note starts"),
            c("amp_decay", "Settle", "How long it takes to settle"),
            c("amp_sustain", "Hold", "How loud it stays while the key's held"),
            c("amp_release", "Fade out", "How long it lasts after the key"),
        ],
        (Page::Shape, _) => [
            c("env_attack", "Fade in", "How gently a note starts"),
            c("env_decay", "Settle", "How long it takes to settle"),
            c("env_sustain", "Hold", "How loud it stays while the key's held"),
            c("env_release", "Fade out", "How long it lasts after the key"),
        ],
        _ => return None,
    })
}

/// The four dials of a page (`pad`: for which drum, or which of the waves on Wave). Blend's come from where its light is, not from the sound.
pub fn dials(inst: &Instrument, page: Page, pad: usize) -> [Dial; 4] {
    if let Some(c) = controls(inst, page, pad) {
        let mut d = c.map(|(id, name, about)| plain(inst, &id, name, about));
        if page == Page::Light && !filtering(inst, pad) {
            (d[0].at, d[0].says) = (1.0, "All of it".into());
        }
        // A drum that isn't stopped rings as long as it does.
        if page == Page::Hit && d[1].at > 0.995 {
            d[1].says = "Full".into();
        }
        return d;
    }
    match page {
        Page::Wave => waves::dials(inst, pad),
        Page::Light => {
            let f = |what: &str| filter(pad, what);
            let pluck = route(inst, ENV2, CUTOFF[pad.min(1)])
                .map_or(0.0, |n| at(inst, &format!("mod{n}_amount")).clamp(0.0, 1.0));
            let mut d = [
                plain(inst, &f("cutoff"), "Brightness", "How much light gets through"),
                plain(inst, &f("reso"), "Edge", "A ring at the edge of the light"),
                plain(inst, &f("drive"), "Grit", "Rougher and fuller"),
                Dial::new("Pluck", pluck, percent(pluck), "How far each note opens it"),
            ];
            if !filtering(inst, pad) {
                (d[0].at, d[0].says) = (1.0, "All of it".into());
            }
            d
        }
        Page::Motion => {
            let mut speed = mover::speed_dial(inst, 1, true);
            let sync = at(inst, "lfo1_sync");
            if let Some(p) = spec(inst, "lfo1_sync").filter(|_| sync > 0.5) {
                speed.says = format!("{} note", p.show(sync)).replace("bar note", "bar");
            }
            let far = moving(inst);
            [
                speed,
                Dial::new("How far", far, percent(far), "How much it moves"),
                {
                    let mut d = plain(inst, "lfo1_rise", "Creep in", "How long each note waits before it moves");
                    d.at = d.at.sqrt();
                    d
                },
                plain(inst, "lfo1_smooth", "Soften", "Rounds its corners off"),
            ]
        }
        Page::Effects => {
            let mut four = effects::dials(inst, pad).into_iter().map(|d| d.1);
            let none = || Dial::new("", 0.0, String::new(), "");
            std::array::from_fn(|_| four.next().unwrap_or_else(none))
        }
        Page::Space => {
            let time = effect(inst, DELAY).map(|n| at(inst, &format!("fx{n}_f")));
            [
                effect_dial(inst, DELAY, ECHO.0, ECHO.1),
                effect_dial(inst, REVERB, ROOM.0, ROOM.1),
                echo_time_dial(time),
                effect_dial(inst, CHORUS, SWIRL.0, SWIRL.1),
            ]
        }
        _ => {
            let len = tape_length(inst);
            let start = at(inst, "start");
            let pieces = chops(inst).len();
            [
                if pieces > 0 {
                    Dial::new(
                        "Pieces",
                        (pieces - 1) as f32 / (crate::mine::PIECES - 1) as f32,
                        if pieces == 1 { "1 piece".into() } else { format!("{pieces} pieces") },
                        "How many it's chopped into, a piece a key",
                    )
                } else {
                    Dial::new(
                        "Start",
                        (start / len).clamp(0.0, 1.0),
                        format!("{:.2} s", start),
                        "Where in the recording a note starts",
                    )
                },
                plain(inst, "tune", "Tune", "Higher or lower"),
                plain(inst, "glide", "Glide", "Slides from one note to the next"),
                plain(inst, "vel_amp", "Touch", "How much playing harder is louder"),
            ]
        }
    }
}

/// One of a filter's controls, by the engine's id (0: the first, 1: the second).
pub fn filter(which: usize, what: &str) -> String {
    format!("f{}_{what}", which.min(1) + 1)
}

/// Whether the sound has a second filter.
pub fn two_filters(inst: &Instrument) -> bool {
    matches!(inst, Instrument::Prism { .. }) && filtering(inst, 1)
}

/// A second one after the first, that leaves the lowest out to begin with. What went through
/// the first alone goes through both.
pub fn add_filter(inst: &Instrument) -> Values {
    let mut v: Values = [("type", 4.0), ("cutoff", 200.0), ("reso", 0.2), ("drive", 0.0), ("mix", 1.0), ("out", 1.0)]
        .map(|(k, x)| (filter(1, k), x))
        .into();
    v.push(("route".into(), 0.0));
    let ways = ["a_route", "b_route", "c_route", "sub_route", "noise_route"];
    v.extend(ways.iter().filter(|id| at(inst, id) == 0.0).map(|id| (id.to_string(), 2.0)));
    v
}

/// Whether its filter (a drum's, for a kit) does anything.
pub fn filtering(inst: &Instrument, pad: usize) -> bool {
    at(inst, &filter_id(inst, pad)) > 0.0
}

fn filter_id(inst: &Instrument, pad: usize) -> String {
    match inst {
        Instrument::Prism { .. } => filter(pad, "type"),
        Instrument::Kit { .. } => format!("pad{}.filter", pad + 1),
        _ => "filter".into(),
    }
}
/// What has to be so for a dial to be heard, where it isn't: something to move for how fast it
/// moves, and somewhere to settle to. Turned from nothing, a dial brings it along.
fn before(inst: &Instrument, page: Page, i: usize) -> Values {
    let v = |list: &[(&str, f32)]| list.iter().map(|(id, x)| (id.to_string(), *x)).collect::<Values>();
    let none = |id: &str| at(inst, id).abs() < 0.001;
    match (page, i, inst) {
        (Page::Motion, 0 | 2 | 3, _) if moving(inst) < 0.005 => {
            let (_, to, far) = MOVES[moves(inst)];
            set_route(inst, LFO1, to, 0.3 * far)
        }
        (Page::Shape, 1, Instrument::Sampler { .. } | Instrument::Font { .. }) if at(inst, "amp_sustain") > 0.99 => {
            v(&[("amp_sustain", 0.5)])
        }
        (Page::Shape, 1, Instrument::Sampler { .. } | Instrument::Font { .. }) => vec![],
        (Page::Shape, 1, _) if at(inst, "env_sustain") > 0.99 => v(&[("env_sustain", 0.5)]),
        (Page::Tones, 0 | 2 | 3, _) => {
            let mut all = if none("2>1") { v(&[("2>1", 0.3)]) } else { vec![] };
            if i == 3 && at(inst, "t2_sustain") > 0.99 {
                all.extend(v(&[("t2_sustain", 0.2)]));
            }
            all
        }
        // It opens a filter, which has to be there, and to be closed.
        (Page::Light, 2 | 3, Instrument::Sampler { .. } | Instrument::Font { .. }) => {
            let mut all = if filtering(inst, 0) { vec![] } else { v(&[("filter", 2.0), ("cutoff", 700.0)]) };
            if i == 3 && none("fenv_amount") {
                all.extend(v(&[("fenv_amount", 3.0)]));
            }
            all
        }
        _ => vec![],
    }
}

/// What turning dial `i` of a page (`pad`: of which drum, or of which of the waves on Wave) to `x` (0 .. 1) sets.
pub fn turn(inst: &Instrument, page: Page, pad: usize, i: usize, x: f32) -> Values {
    if page == Page::Wave && i >= mover::FIRST {
        return match i {
            waves::LOUD => waves::set_loud(inst, pad, x),
            waves::LAST => waves::turn_last(inst, pad, x.clamp(0.0, 1.0)),
            waves::MORPH => one(osc(pad, "morph"), x.clamp(0.0, 1.0)),
            _ => mover::turn(inst, mover::wave(inst, pad), i - mover::FIRST, x),
        };
    }
    let mut first = before(inst, page, i);
    let mut then = inst.clone();
    first.iter().for_each(|(id, x)| then.set_value(id, *x));
    first.extend(turned(&then, page, pad, i, x));
    first
}

fn turned(inst: &Instrument, page: Page, pad: usize, i: usize, x: f32) -> Values {
    let x = x.clamp(0.0, 1.0);
    let set = |id: &str, x: f32| spec(inst, id).map_or(vec![], |p| one(id, p.from_norm(x)));
    // A filter that's off is put on by asking anything of it.
    let lit = |mut v: Values| {
        if page == Page::Light && !filtering(inst, pad) && i < 2 {
            v.insert(0, (filter_id(inst, pad), if matches!(inst, Instrument::Kit { .. }) { 1.0 } else { 2.0 }));
            if i == 1 {
                // And its edge is no use where nobody can hear it.
                let prism = matches!(inst, Instrument::Prism { .. });
                let id = if prism { filter(pad, "cutoff") } else { "cutoff".into() };
                if !matches!(inst, Instrument::Kit { .. }) {
                    v.push((id, 3000.0));
                }
            }
        }
        v
    };
    if page == Page::Tones && i == 0 {
        // In whole steps: anywhere between, it's out of tune with itself (the knobs go there).
        let r = spec(inst, "t2_ratio").map_or(1.0, |p| p.from_norm(x));
        return one("t2_ratio", if r < 0.75 { 0.5 } else { r.round() });
    }
    if let Some(c) = controls(inst, page, pad) {
        return lit(set(&c[i].0, x));
    }
    match (page, i) {
        (Page::Wave, _) => waves::turn(inst, pad, i, x),
        (Page::Light, 0) => lit(set(&filter(pad, "cutoff"), x)),
        (Page::Light, 1) => lit(set(&filter(pad, "reso"), x)),
        (Page::Light, 2) => set(&filter(pad, "drive"), x),
        (Page::Light, _) => set_route(inst, ENV2, CUTOFF[pad.min(1)], x),
        (Page::Effects, _) => effects::turn(inst, pad, i, x),
        (Page::Motion, 0) => {
            let mut v = mover::set_speed(inst, 1, x, true);
            v.push(("lfo1_sync".into(), 0.0));
            v
        }
        (Page::Motion, 1) => {
            let (_, to, far) = MOVES[moves(inst)];
            set_route(inst, LFO1, to, x * far)
        }
        (Page::Motion, 2) => set("lfo1_rise", x * x),
        (Page::Motion, _) => set("lfo1_smooth", x),
        (Page::Space, 0) => set_effect(inst, DELAY, x),
        (Page::Space, 1) => set_effect(inst, REVERB, x),
        (Page::Space, 2) => match effect(inst, DELAY) {
            Some(n) => one(format!("fx{n}_f"), echo_value(x)),
            None => {
                let mut v = set_effect(inst, DELAY, 0.3);
                v.iter_mut().filter(|v| v.0.ends_with("_f")).for_each(|v| v.1 = echo_value(x));
                v
            }
        },
        (Page::Space, _) => set_effect(inst, CHORUS, x),
        (Page::Recording | Page::Keys, 0) => one("start", x * tape_length(inst)),
        (Page::Recording | Page::Keys, 1) => {
            // Whole semitones: it stays in a key.
            spec(inst, "tune").map_or(vec![], |p| one("tune", p.from_norm(x).round()))
        }
        (Page::Recording | Page::Keys, 2) => set("glide", x),
        (Page::Recording | Page::Keys, _) => set("vel_amp", x),
        _ => vec![],
    }
}

#[cfg(test)]
fn instrument_with(inst: &Instrument, v: Values) -> Instrument {
    let mut i = inst.clone();
    v.iter().for_each(|(id, x)| i.set_value(id, *x));
    i
}

// ---- what the pictures draw

/// How many waves are drawn, one behind another, and points in each.
pub const WAVES: usize = 16;
pub const POINTS: usize = 96;

/// One turn of an oscillator's wave, as the engine makes it: at every place along the Wave
/// dial, then where it is now.
pub fn waves(inst: &Instrument, o: usize) -> Vec<[f32; POINTS]> {
    let as_drawn = |w: Vec<f32>| -> [f32; POINTS] { std::array::from_fn(|i| w[i]) };
    turns(inst, o, WAVES, POINTS).into_iter().map(as_drawn).collect()
}

/// An oscillator's own waves as a table, to change.
pub fn own_table(inst: &Instrument, o: usize) -> crate::waveform::Table {
    let mut plain = inst.clone();
    plain.set_value(&osc(o, "warp"), 0.0);
    plain.set_value(&osc(o, "warp2"), 0.0);
    plain.set_value("sub_level", 0.0);
    let n = crate::waveform::POINTS;
    let mut w = turns(&plain, o, 8, n + 1);
    w.pop();
    w.iter_mut().for_each(|w| w.truncate(n));
    crate::waveform::Table::new(crate::waveform::YOURS, w)
}

fn turns(inst: &Instrument, o: usize, count: usize, points: usize) -> Vec<Vec<f32>> {
    if !matches!(inst, Instrument::Prism { .. }) {
        return vec![];
    }
    let mut bare = inst.clone();
    for (what, v) in [
        ("unison", 1.0),
        ("random", 0.0),
        ("phase", 0.0),
        ("octave", 0.0),
        ("semi", 0.0),
        ("fine", 0.0),
        ("level", 0.8),
    ] {
        bare.set_value(&osc(o, what), v);
    }
    for other in (0..3).filter(|x| *x != o) {
        bare.set_value(&osc(other, "level"), 0.0);
    }
    if o > 0 {
        // It goes under the first.
        bare.set_value("sub_level", 0.0);
    }
    for (id, v) in [
        ("noise_level", 0.0),
        ("sub_octave", 0.0),
        ("f1_type", 0.0),
        ("f2_type", 0.0),
        ("env_attack", 0.5),
        ("env_sustain", 1.0),
        ("env_release", 5.0),
        ("glide", 0.0),
        ("out_gain", 0.0),
    ] {
        bare.set_value(id, v);
    }
    for n in 1..=64 {
        if at(&bare, &format!("mod{n}_source")) != 0.0 {
            bare.set_value(&format!("mod{n}_amount"), 0.0);
        }
    }
    for n in 1..=12 {
        if at(&bare, &format!("fx{n}_type")) != 0.0 {
            bare.set_value(&format!("fx{n}_type"), 0.0);
        }
    }
    let now = at(inst, &osc(o, "position"));
    let position = crate::params::index_of(&bare, &osc(o, "position"));
    let rate = 48000.0;
    let Some(mut r) = crate::instrument::Running::new(&bare, rate) else { return vec![] };
    // A low A: 110 Hz.
    let turn = rate as f64 / 110.0;
    let mut out = Vec::new();
    for k in 0..=count {
        let p = if k == count { now } else { k as f32 / (count - 1) as f32 };
        if let Some(i) = position {
            r.set_param(i, p, true);
        }
        r.note_on(45, 1.0);
        let start = (turn * 3.0) as usize;
        let mut buf = vec![0f32; (start + turn as usize + 2) * 2];
        for b in buf.chunks_mut(256 * 2) {
            let n = b.len() / 2;
            r.render_add(b, n);
        }
        // Let go, and quiet before the next.
        r.note_off(45);
        let mut rest = vec![0f32; 256 * 2];
        for _ in 0..12 {
            r.render_add(&mut rest, 256);
        }
        let mut w = vec![0f32; points];
        for (j, x) in w.iter_mut().enumerate() {
            let i = turn * 3.0 + j as f64 / (points - 1) as f64 * turn;
            let (a, t) = (i as usize, i.fract() as f32);
            *x = buf[a * 2] * (1.0 - t) + buf[a * 2 + 2] * t;
        }
        out.push(w);
    }
    let peak = out.iter().flatten().fold(1e-4f32, |m, x| m.max(x.abs()));
    out.iter_mut().flatten().for_each(|x| *x /= peak);
    out
}

/// How much light gets through a filter at a frequency, 0 (none) .. 1 (all of it) and over
/// at a ringing edge. A likeness, not a measurement.
pub fn light(inst: &Instrument, pad: usize, hz: f32) -> f32 {
    let kind = at(inst, &filter_id(inst, pad)).round() as i32;
    let (cut, edge) = match inst {
        Instrument::Prism { .. } => (at(inst, &filter(pad, "cutoff")), at(inst, &filter(pad, "reso"))),
        Instrument::Kit { .. } => {
            (at(inst, &format!("pad{}.cutoff", pad + 1)), at(inst, &format!("pad{}.resonance", pad + 1)))
        }
        _ => (at(inst, "cutoff"), at(inst, "resonance")),
    };
    // The kit's and the sampler's have fewer kinds, in an order of their own.
    let kind = match (inst, kind) {
        (Instrument::Prism { .. }, k) => k,
        (Instrument::Kit { .. }, k) => [0, 1, 3, 5][k.clamp(0, 3) as usize],
        (_, k) => [0, 1, 2, 3, 5, 6][k.clamp(0, 5) as usize],
    };
    let x = (hz / cut.max(20.0)).log2();
    let ring = edge * edge * 0.9 * (-(x * 3.5).powi(2)).exp();
    let low = |steep: f32| 1.0 / (1.0 + (x * steep).exp());
    match kind {
        0 | 12 | 16 | 17 => 1.0,
        1 | 8 => low(3.5) + ring,
        2 | 9 | 14 => low(6.0) + ring,
        3 => 1.0 - low(3.5) + ring,
        4 => 1.0 - low(6.0) + ring,
        5 | 10 => (-(x * 1.1).powi(2)).exp() + ring,
        6 => 1.0 - (-(x * 1.8).powi(2)).exp(),
        7 | 15 => 0.55 + 0.45 * (std::f32::consts::TAU * hz / cut.max(20.0)).cos() * (0.4 + 0.6 * edge),
        11 => 0.55 + 0.6 * (-(x * 1.6).powi(2)).exp(),
        _ => [-1.2f32, 0.4, 1.6].iter().map(|c| (-((x - c) * 3.0).powi(2)).exp()).sum::<f32>().min(1.0),
    }
}

/// How loud a note is `t` seconds after its key goes down, let go after `held` seconds.
pub fn loudness(inst: &Instrument, t: f32, held: f32) -> f32 {
    let (a, d, s, r) = envelope(inst);
    let down = |t: f32| {
        if t < a { t / a } else { s + (1.0 - s) * (-(t - a) / (d * 0.35).max(1e-4)).exp() }
    };
    if t <= held { down(t) } else { down(held) * (-(t - held) / (r * 0.35).max(1e-4)).exp() }
}

/// Attack, decay and release in seconds, and sustain third.
pub fn envelope(inst: &Instrument) -> (f32, f32, f32, f32) {
    match inst {
        Instrument::Prism { .. } => (
            at(inst, "env_attack") / 1000.0,
            at(inst, "env_decay") / 1000.0,
            at(inst, "env_sustain"),
            at(inst, "env_release") / 1000.0,
        ),
        _ => (at(inst, "amp_attack"), at(inst, "amp_decay"), at(inst, "amp_sustain"), at(inst, "amp_release")),
    }
}

/// Motion's turns a second, at this tempo.
pub fn speed(inst: &Instrument, tempo: f64) -> f32 {
    mover::speed(inst, 1, tempo)
}

// ---- Blend

/// How much of each corner there is at a place: left top, right top, left bottom, right bottom.
pub fn shares((x, y): (f32, f32)) -> [f32; 4] {
    [(1.0 - x) * (1.0 - y), x * (1.0 - y), (1.0 - x) * y, x * y]
}

/// The place nearest along the way to (or from) a corner that has this much of it.
pub fn toward(from: (f32, f32), corner: usize, share: f32) -> (f32, f32) {
    let c = ((corner % 2) as f32, (corner / 2) as f32);
    // From the corner, through here, to the far edge.
    let (mut dx, mut dy) = (from.0 - c.0, from.1 - c.1);
    if dx.abs() + dy.abs() < 1e-3 {
        (dx, dy) = (1.0 - 2.0 * c.0, 1.0 - 2.0 * c.1);
    }
    let most = 1.0 / dx.abs().max(dy.abs());
    let place = |t: f32| ((c.0 + dx * t).clamp(0.0, 1.0), (c.1 + dy * t).clamp(0.0, 1.0));
    let (mut lo, mut hi) = (0.0, most);
    for _ in 0..24 {
        let mid = (lo + hi) / 2.0;
        if shares(place(mid))[corner] > share { lo = mid } else { hi = mid }
    }
    place(lo)
}

/// The synth's effects and modulations: how many of each a corner may bring.
const EFFECTS: usize = 12;
const ROUTES: usize = 64;

/// A sound between four: what can be between is, and what can't is the nearest's. Each brings
/// its own movement and effects, as much of them as there is of it.
pub fn blend(corners: &[Instrument; 4], place: (f32, f32)) -> Instrument {
    let w = shares(place);
    let near = (0..4).max_by(|a, b| w[*a].total_cmp(&w[*b])).unwrap_or(0);
    let mut out = Instrument::prism(None);
    // A drawn wave can't be between: the nearest's.
    for o in 0..3 {
        out.set_table(o, corners[near].table(o).cloned());
        out.set_morph(o, corners[near].morph(o).cloned());
        out.set_sample(o, corners[near].sample(o).cloned());
    }
    corners[near].shapes().iter().for_each(|s| out.set_shape(s.clone()));
    let specs = crate::params::instrument(&out);
    // The group ("fx3", "mod12") and what of it, for the numbered ones.
    fn numbered(id: &str) -> Option<(&'static str, usize, &str)> {
        for g in ["fx", "mod"] {
            if let Some((n, what)) = id.strip_prefix(g).and_then(|r| r.split_once('_'))
                && let Ok(n) = n.parse()
            {
                return Some((g, n, what));
            }
        }
        None
    }
    for p in specs {
        if numbered(&p.id).is_some() {
            continue;
        }
        // Tuning moves in steps: anything between is out of tune.
        let whole = p.stepped() || p.id.ends_with("_octave") || p.id.ends_with("_semi") || p.id.ends_with("_fine");
        let v = if whole || w[near] > 0.999 {
            at(&corners[near], &p.id)
        } else {
            let x = (0..4).map(|k| w[k] * p.to_norm(at(&corners[k], &p.id))).sum();
            p.from_norm(x)
        };
        if v != p.def {
            out.set_value(&p.id, v);
        }
    }
    let dests = specs.iter().find(|p| p.id == "mod1_dest").map(|p| p.choices.as_slice()).unwrap_or(&[]);
    let (mut fx, mut mods) = (0, 0);
    // The most of a sound first, so if there isn't room it's the least that goes without.
    let mut order = [0, 1, 2, 3];
    order.sort_by(|a, b| w[*b].total_cmp(&w[*a]));
    // Where each has its places, whatever the order: moving the light mustn't swap them about.
    let mut had: Vec<(usize, usize, usize)> = Vec::new();
    for k in order.into_iter().filter(|k| w[*k] > 0.001) {
        let c = &corners[k];
        for n in 1..=EFFECTS {
            if at(c, &format!("fx{n}_type")) == 0.0 || fx == EFFECTS {
                continue;
            }
            fx += 1;
            had.push((k, n, 0));
        }
    }
    had.sort();
    had.iter_mut().enumerate().for_each(|(i, h)| h.2 = i + 1);
    for &(k, from, to) in &had {
        for p in specs.iter().filter(|p| numbered(&p.id).is_some_and(|(g, n, _)| g == "fx" && n == from)) {
            let what = numbered(&p.id).unwrap().2;
            let v = at(&corners[k], &p.id);
            out.set_value(&format!("fx{to}_{what}"), if what == "mix" { v * w[k] } else { v });
        }
    }
    for k in 0..4 {
        if w[k] <= 0.001 {
            continue;
        }
        let c = &corners[k];
        for n in 1..=ROUTES {
            let get = |what: &str| at(c, &format!("mod{n}_{what}"));
            let mut dest = get("dest");
            if get("source") == 0.0 || dest == 0.0 || get("amount") == 0.0 || mods == ROUTES {
                continue;
            }
            // What moves an effect follows it to its new place.
            let name = dests.get(dest.round() as usize).map(String::as_str).unwrap_or("");
            if let Some((n, what)) = name.strip_prefix("FX ").and_then(|r| r.split_once(' ')) {
                let to = n.parse().ok().and_then(|n: usize| had.iter().find(|h| h.0 == k && h.1 == n)).map(|h| h.2);
                let Some(i) = to.and_then(|to| dests.iter().position(|d| *d == format!("FX {to} {what}"))) else {
                    continue;
                };
                dest = i as f32;
            }
            mods += 1;
            for what in ["source", "dest", "amount", "aux", "curve", "bipolar"] {
                let v = match what {
                    "dest" => dest,
                    "amount" => get(what) * w[k],
                    _ => get(what),
                };
                out.set_value(&format!("mod{mods}_{what}"), v);
            }
        }
    }
    out
}

// ---- something to hear it with

/// A tune that plays over and over while a sound is worked on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tune {
    Notes,
    Chords,
    Long,
    Beat,
    /// A chopped recording's pieces, one after another.
    Order,
    /// Whatever the Player's doing.
    Player,
}

impl Tune {
    pub fn name(self) -> &'static str {
        match self {
            Tune::Notes => "A tune",
            Tune::Chords => "Chords",
            Tune::Long => "One note",
            Tune::Beat => "A beat",
            Tune::Order => "Each piece",
            Tune::Player => "Player",
        }
    }
    pub fn all(inst: &Instrument) -> &'static [Tune] {
        match inst {
            i if i.is_drums() => &[Tune::Beat, Tune::Player],
            Instrument::Sampler { sample: Some(r), .. } if !r.chops.is_empty() => &[Tune::Order, Tune::Player],
            _ => &[Tune::Notes, Tune::Chords, Tune::Long, Tune::Player],
        }
    }
    /// Its notes (key, beat, length), over four beats. `low` for a bass.
    pub fn notes(self, low: bool) -> &'static [(u8, f64, f64)] {
        match (self, low) {
            (Tune::Player, _) => &[],
            (Tune::Order, _) => &[
                (60, 0.0, 0.45),
                (61, 0.5, 0.45),
                (62, 1.0, 0.45),
                (63, 1.5, 0.45),
                (64, 2.0, 0.45),
                (65, 2.5, 0.45),
                (66, 3.0, 0.45),
                (67, 3.5, 0.45),
            ],
            (Tune::Beat, _) => &[
                (36, 0.0, 0.2),
                (40, 0.0, 0.2),
                (40, 0.5, 0.2),
                (38, 1.0, 0.2),
                (40, 1.0, 0.2),
                (40, 1.5, 0.2),
                (36, 1.75, 0.2),
                (40, 2.0, 0.2),
                (36, 2.5, 0.2),
                (40, 2.5, 0.2),
                (38, 3.0, 0.2),
                (40, 3.0, 0.2),
                (41, 3.5, 0.4),
            ],
            (Tune::Notes, true) => {
                &[(33, 0.0, 0.7), (33, 0.75, 0.2), (45, 1.5, 0.4), (40, 2.0, 0.7), (43, 2.75, 0.2), (45, 3.25, 0.5)]
            }
            (Tune::Notes, false) => &[
                (57, 0.0, 0.4),
                (60, 0.5, 0.4),
                (64, 1.0, 0.4),
                (67, 1.5, 0.4),
                (72, 2.0, 0.7),
                (67, 2.75, 0.2),
                (64, 3.0, 0.4),
                (60, 3.5, 0.4),
            ],
            (Tune::Chords, true) => &[(33, 0.0, 1.8), (40, 0.0, 1.8), (29, 2.0, 1.8), (36, 2.0, 1.8)],
            (Tune::Chords, false) => {
                &[(57, 0.0, 1.8), (60, 0.0, 1.8), (64, 0.0, 1.8), (53, 2.0, 1.8), (57, 2.0, 1.8), (60, 2.0, 1.8)]
            }
            (Tune::Long, true) => &[(33, 0.0, 3.2)],
            (Tune::Long, false) => &[(57, 0.0, 3.2)],
        }
    }
}

/// A tune on a track, as the player has it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Looped {
    pub track: u64,
    pub tune: Tune,
    pub low: bool,
    pub player: crate::selfplay::Player,
}

impl Looped {
    /// What starts from one beat up to another, counted from when it began: key, beat, length
    /// and velocity.
    pub fn each(&self, from: f64, to: f64, mut play: impl FnMut(u8, f64, f64, f32)) {
        if self.tune == Tune::Player {
            return self.player.each(from, to, play);
        }
        for round in (from / TURN).floor() as i64..=(to / TURN).floor() as i64 {
            for (key, start, length) in self.tune.notes(self.low) {
                let start = start + round as f64 * TURN;
                if start >= from && start < to {
                    play(*key, start, *length, 0.8);
                }
            }
        }
    }
    /// Whether this goes on from another without starting again: the same toy, changed.
    pub fn goes_on(&self, from: &Looped) -> bool {
        self.track == from.track && self.tune == Tune::Player && from.tune == Tune::Player
    }
}

/// Beats in every tune.
pub const TURN: f64 = 4.0;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::instrument_from;

    fn set(i: &mut Instrument, v: Values) {
        for (id, x) in v {
            let p = spec(i, &id).unwrap_or_else(|| panic!("there's no {id}"));
            assert!((p.min..=p.max).contains(&x), "{id} {x}");
            i.set_value(&id, x);
        }
    }

    /// Not one of the pages the Studio turns some other way.
    fn of_its_own(i: &Instrument, p: Page) -> bool {
        !matches!(p, Page::Blend | Page::Player | Page::Tape)
            && (p != Page::Space || matches!(i, Instrument::Prism { .. }))
    }

    fn some() -> Vec<Instrument> {
        ["Bass · Growling bass", "Keys · Bell", "Synth · Plain, to build on", "Drum kit", "Sampler · Keys"]
            .iter()
            .map(|l| instrument_from(l).unwrap())
            .collect()
    }

    #[test]
    fn twist_always_twists() {
        let mut i = Instrument::prism(None);
        i.set_value("a_warp_mode", 0.0);
        let before = waves(&i, 0);
        for (id, v) in turn(&i, Page::Wave, 0, 1, 0.9) {
            i.set_value(&id, v);
        }
        assert_ne!(before.last(), waves(&i, 0).last());
    }

    #[test]
    fn every_dial_goes_where_it_is_turned() {
        for inst in some() {
            // (An effect's are as many as it has: effects.rs turns them all.)
            let there = |p: &&Page| of_its_own(&inst, **p) && **p != Page::Effects;
            for &page in pages(&inst).iter().filter(there) {
                for i in 0..4 {
                    for x in [0.0, 0.31, 0.5, 0.9] {
                        let mut t = inst.clone();
                        set(&mut t, turn(&inst, page, 2, i, x));
                        let d = &dials(&t, page, 2)[i];
                        // Echo time has six places to be.
                        let near = if d.name == TIME.0 { 0.11 } else { 0.03 };
                        assert!((d.at - x).abs() < near, "{} {page:?} {}: {x} is {}", inst.label(), d.name, d.at);
                        assert!(!d.says.is_empty());
                    }
                }
            }
        }
    }

    #[test]
    fn dials_change_what_is_heard() {
        let level = |i: &Instrument| crate::preview::raw(i.clone(), 24000.0);
        let inst = Instrument::prism(None);
        for &page in pages(&inst).iter().filter(|p| of_its_own(&inst, **p)) {
            for i in 0..4 {
                // These shape something that has to be there first.
                let mut from = inst.clone();
                if page == Page::Space && i == 2 {
                    set(&mut from, turn(&inst, page, 0, 0, 0.6));
                }
                if page == Page::Motion {
                    set(&mut from, turn(&inst, page, 0, 1, 0.8));
                }
                let part = usize::from(page == Page::Effects);
                if page == Page::Effects {
                    let (_, v) = effects::add(&from, "distortion").unwrap();
                    set(&mut from, v);
                }
                let mut to = from.clone();
                let x = if dials(&from, page, part)[i].at > 0.5 { 0.2 } else { 0.9 };
                set(&mut to, turn(&from, page, part, i, x));
                let (a, b) = (level(&from), level(&to));
                let d: f32 = a.iter().zip(&b).map(|(x, y)| (x - y).abs()).sum::<f32>() / a.len() as f32;
                assert!(d > 1e-5, "{page:?} {i} makes no difference");
            }
        }
    }

    #[test]
    fn motion_moves_one_thing_at_a_time() {
        let mut i = Instrument::prism(None);
        let v = turn(&i, Page::Motion, 0, 1, 0.5);
        set(&mut i, v);
        assert_eq!(moves(&i), 0);
        for what in [1, 3, 0, 2] {
            let v = move_this(&i, what);
            set(&mut i, v);
            assert_eq!(moves(&i), what);
            assert!((moving(&i) - 0.5).abs() < 0.01, "{}", moving(&i));
        }
    }

    #[test]
    fn a_corner_of_a_blend_is_its_sound() {
        let c = ["Bass · Growling bass", "Keys · Bell", "Pad · Glass pad", "Lead · Wide lead"]
            .map(|l| instrument_from(l).unwrap());
        let rate = 24000.0;
        for k in 0..4 {
            let place = ((k % 2) as f32, (k / 2) as f32);
            let b = blend(&c, place);
            for p in crate::params::instrument(&b) {
                let numbered = p.id.starts_with("fx") || p.id.starts_with("mod");
                assert!(numbered || at(&b, &p.id) == at(&c[k], &p.id), "{k}: {}", p.id);
            }
            let rms = |i: &Instrument| {
                let a = crate::preview::raw(i.clone(), rate);
                (a.iter().map(|x| x * x).sum::<f32>() / a.len() as f32).sqrt()
            };
            let db = 20.0 * (rms(&b) / rms(&c[k])).log10();
            // Each is played its own phrase, so a bass is only roughly the same.
            assert!(db.abs() < 6.0, "{k}: {db} dB");
        }
        // Between them there's sound, in range, and never too much of it.
        for place in [(0.5, 0.5), (0.2, 0.7), (0.9, 0.4)] {
            let b = blend(&c, place);
            for (id, v) in b.values() {
                let p = spec(&b, id).unwrap();
                assert!((p.min..=p.max).contains(v), "{id} {v}");
            }
            let peak = crate::preview::raw(b, rate).iter().fold(0f32, |m, x| m.max(x.abs()));
            assert!((0.02..2.0).contains(&peak), "{place:?}: {peak}");
        }
    }

    #[test]
    fn a_blends_dials_reach_what_they_say() {
        for from in [(0.5, 0.5), (0.2, 0.9), (0.0, 0.0), (1.0, 0.3)] {
            for k in 0..4 {
                for x in [0.0, 0.3, 0.7, 1.0] {
                    let got = shares(toward(from, k, x))[k];
                    // A side has no more of a corner than there is on the way to it.
                    assert!((got - x).abs() < 0.02 || x < 0.3, "{from:?} {k} {x}: {got}");
                }
            }
        }
    }

    #[test]
    fn the_waves_are_waves() {
        for i in ["Bass · Growling bass", "Synth · Plain, to build on", "Keys · Bell"] {
            let w = waves(&instrument_from(i).unwrap(), 0);
            assert_eq!(w.len(), WAVES + 1);
            for x in &w {
                let peak = x.iter().fold(0f32, |m, v| m.max(v.abs()));
                assert!((0.05..=1.0).contains(&peak), "{i}: {peak}");
            }
        }
    }
}

#[cfg(test)]
mod heard {
    use super::*;

    fn turned_to(i: &Instrument, page: Page, dials: &[(usize, f32)]) -> Instrument {
        let mut i = i.clone();
        for (d, x) in dials {
            for (id, v) in turn(&i, page, 0, *d, *x) {
                i.set_value(&id, v);
            }
        }
        i
    }

    /// A dial that waits on another brings it along, and leaves it be where it's already so.
    #[test]
    fn dials_bring_what_they_need() {
        let pad = Instrument::prism(None);
        let far = |i: &Instrument| dials(i, Page::Motion, 0)[1].at;
        assert!(far(&pad) < 0.005);
        for d in [0, 2, 3] {
            assert!((far(&turned_to(&pad, Page::Motion, &[(d, 0.7)])) - 0.3).abs() < 0.01, "{d}");
        }
        assert!((far(&turned_to(&pad, Page::Motion, &[(1, 0.8), (0, 0.7)])) - 0.8).abs() < 0.01);
        // Turned down to nothing, it's still.
        assert!(far(&turned_to(&pad, Page::Motion, &[(0, 0.7), (1, 0.0)])) < 0.005);
        // The picture's point, dragged along the top, stays at the top.
        let hold = |i: &Instrument| dials(i, Page::Shape, 0)[2].at;
        let marimba = Instrument::sampler("Marimba");
        assert!(hold(&marimba) > 0.99 && hold(&turned_to(&marimba, Page::Shape, &[(1, 0.4)])) < 0.6);
        assert!(hold(&turned_to(&marimba, Page::Shape, &[(1, 0.4), (2, 1.0)])) > 0.99);
        // A filter to open.
        assert!(!filtering(&marimba, 0) && filtering(&turned_to(&marimba, Page::Light, &[(3, 0.5)]), 0));
    }
}
