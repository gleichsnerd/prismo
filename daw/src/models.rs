// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Prismo Instruments (instruments/): harps, horns, organs, drones and animals, each one thing with
//! a few controls of its own. What there is and what its controls are come from the library itself;
//! what they're called here, and what each does in plain words, is below.

use std::collections::HashMap;
use std::ffi::{CStr, CString};
use std::sync::OnceLock;

use crate::ffi;
use crate::params::{MAIN, ParamSpec, spoken};

// FACTORY: every sound in instruments/presets, as (its instrument, its name, its JSON). (build.rs)
include!(concat!(env!("OUT_DIR"), "/instrument_presets.rs"));

/// What an instrument is here, beside what the library says of it.
struct About {
    id: &'static str,
    /// Where it's listed (sounds::GROUPS).
    group: &'static str,
    /// How loud it is till it's turned, to be as loud as the DAW's other sounds: the library's own
    /// are far apart. (The sounds in instruments/presets have theirs.)
    level: f32,
    /// The controls that are its own: an id, a name, and what it does.
    words: &'static [(&'static str, &'static str, &'static str)],
}

const PLAYED: &[(&str, &str, &str)] = &[
    ("env_attack", "Attack", ""),
    ("env_decay", "Decay", ""),
    ("env_sustain", "Sustain", ""),
    ("env_release", "Release", ""),
    ("glide", "Glide", ""),
    ("play_mode", "Play mode", ""),
    ("level", "Loudness", ""),
];

const ALL: &[About] = &[
    About {
        id: "harp",
        group: "Strings",
        level: 0.7,
        words: &[
            ("tone", "Fingers", "From the soft of the finger, round and warm, to the nail, bright and sharp"),
            ("decay", "Ring", "How long a string rings"),
            ("body", "Body", "How much of the wooden soundboard there is, which makes it warmer"),
            ("shimmer", "Shimmer", "How much the strings nobody plucked ring along"),
            ("run", "Run", "How many strings are swept across on the way to each note"),
            ("action", "Hands", "The snap of a finger leaving a string, and the palm that stops it"),
        ],
    },
    About {
        id: "string",
        group: "Strings",
        level: 1.0,
        words: &[
            ("tension", "Tension", "From slack and dark to tight, bright and a little metallic"),
            ("decay", "Ring", "How long it rings while a key's held"),
            ("detune", "Detune", "How far apart in pitch its two strings are: they beat, and spread left and right"),
            ("impulse", "Pick", "From a soft thumb to a hard pick near the end of the string"),
            ("damp", "Ring after", "How long it goes on ringing once the key's let go"),
        ],
    },
    About {
        id: "bowed",
        group: "Strings",
        level: 0.136,
        words: &[
            ("pressure", "Bow pressure", "How hard the bow presses. Too little whistles, too much scratches"),
            ("speed", "Bow speed", "How fast the bow moves: faster is louder and brighter"),
            ("position", "Bow place", "From near the bridge, glassy, to over the fingerboard, soft"),
            ("body", "Body", "How much of the wooden box rings with the string"),
        ],
    },
    About {
        id: "gurdy",
        group: "Strings",
        level: 0.29,
        words: &[
            ("wheel", "Wheel speed", "How fast the wheel turns against the strings: faster is louder and rougher"),
            ("rosin", "Grip", "How well the wheel grips the strings. Too little whistles, too much scratches"),
            ("drones", "Drones", "How loud the strings are that hold one note under the tune"),
            ("drone_note", "Drone note", "The note the drones hold"),
            ("buzz", "Buzz", "How much the loose bridge rattles"),
            (
                "coup",
                "Buzz every",
                "The wheel's jerked this often, which makes the buzz a rhythm. Off is a steady buzz",
            ),
            ("action", "Works", "The hiss of the wheel, and the clack of the keys on the string"),
        ],
    },
    About {
        id: "brass",
        group: "Wind",
        level: 0.39,
        words: &[
            ("pitches", "Plays", "Bugle has only the few notes a plain tube can blow. Valves has them all"),
            ("key", "Tube", "How long the bugle's tube is, by its lowest note. It sets which notes it has"),
            ("lips", "Lips", "How tight the player's lips are: tighter is brighter and edgier"),
            ("blat", "Blat", "How much each note bursts and scoops up as it starts"),
            ("mute", "Mute", "A mute in the bell: thin, nasal and far away"),
        ],
    },
    About {
        id: "carnyx",
        group: "Wind",
        level: 0.42,
        words: &[
            ("growl", "Growl", "How often the note falls an octave and climbs back: a snarl under it"),
            ("rattle", "Rattle", "The loose tongue in the beast's mouth, buzzing when it's blown hard"),
            ("head", "Head", "How big the beast's head is, from small and bright to a great hollow throat"),
            ("blare", "Blare", "How bright and brassy it gets as it's blown harder"),
            ("tongue", "Tongue", "How hard each note's started, with a burst of air"),
        ],
    },
    About {
        id: "shawm",
        group: "Wind",
        level: 0.186,
        words: &[
            ("bore", "Kind", "A shawm is loud and bright. A crumhorn is soft and buzzes"),
            ("bite", "Bite", "How hard the reed's pinched: brighter and more rasping"),
            ("size", "Size", "How big it is, from a small bright one to a great dark bass"),
            ("breath", "Breath", "The air in the sound, and how unsteady the player is"),
            ("tongue", "Tongue", "How sharply each note starts. At nothing it's breathed in softly"),
        ],
    },
    About {
        id: "pipes",
        group: "Wind",
        level: 0.21,
        words: &[
            ("chanter", "Brightness", "How bright the pipe that plays the tune is"),
            ("drones", "Drones", "How loud the three pipes are that hold one note under the tune"),
            ("drone_note", "Drone note", "The note the lowest drone holds"),
            ("grace", "Grace note", "How long the quick high note is that cuts one note from the next"),
            ("bag", "Unsteadiness", "How much the piper's arm wavers, and how long the pipes groan into tune"),
        ],
    },
    About {
        id: "tube",
        group: "Wind",
        level: 0.39,
        words: &[
            ("mouthpiece", "Mouthpiece", "A reed is dark and hollow, like a clarinet. A jet is breathy, like a flute"),
            ("breath", "Breath", "How hard it's blown. Too little only hisses, a lot growls and jumps up"),
            ("stiffness", "Stiffness", "How stiff the reed is, or how tight the lips are"),
            ("noise", "Air", "How much breath can be heard in it"),
        ],
    },
    About {
        id: "positive",
        group: "Organ",
        level: 0.47,
        words: &[
            (
                "stops",
                "Pipes",
                "Which pipes play: soft wooden flutes, open metal ones, a buzzing reed, or many at once",
            ),
            ("chiff", "Chiff", "The breathy spit as each pipe starts to speak"),
            ("wind", "Wind", "The hiss of the bellows, and how much the pitch sags when many notes are held"),
            ("tremulant", "Tremble", "Shakes the wind, so the sound trembles"),
            ("action", "Works", "The knock of the keys and the thump of the wind as each opens"),
        ],
    },
    About {
        id: "organ",
        group: "Organ",
        level: 0.39,
        words: &[
            ("bar1", "16 foot", "How loud the note an octave down is"),
            ("bar2", "5 1/3 foot", "How loud the note a fifth up is"),
            ("bar3", "8 foot", "How loud the note itself is"),
            ("bar4", "4 foot", "How loud the note an octave up is"),
            ("bar5", "2 2/3 foot", "How loud the note an octave and a fifth up is"),
            ("bar6", "2 foot", "How loud the note two octaves up is"),
            ("bar7", "1 3/5 foot", "How loud the note two octaves and a third up is"),
            ("bar8", "1 1/3 foot", "How loud the note two octaves and a fifth up is"),
            ("bar9", "1 foot", "How loud the note three octaves up is"),
            ("percussion", "Percussion", "A quick extra ping at the start of a phrase: the second or third tone up"),
            ("click", "Key click", "The tick of each key"),
            ("rotary", "Rotary", "The spinning speaker. It takes a moment to speed up and slow down"),
            ("drive", "Drive", ""),
        ],
    },
    About {
        id: "struck",
        group: "Struck",
        level: 0.7,
        words: &[
            ("material", "Made of", "From wood, short and round, through metal, clanging, to glass, pure and long"),
            ("hardness", "Hardness", "What it's struck with: soft like felt, or hard enough to click"),
            ("size", "Size", "How big it is: bigger rings longer"),
            ("position", "Where", "Where it's struck: the middle is round, the edge rings with everything it has"),
        ],
    },
    About {
        id: "field",
        group: "Struck",
        level: 0.34,
        words: &[
            ("drum", "Drum", "One drum, tuned by the keys, or Kit for all of them across the keys"),
            ("tension", "Tension", "How tight the skins are: tighter is higher, shorter and drier"),
            ("snares", "Snares", "How firmly the wires press on the snare drum. At nothing they're off"),
            ("muffle", "Muffle", "A cloth over the drum, as for a funeral"),
            ("roll", "Roll", "A key that's held rolls, faster the higher this is"),
            ("flam", "Flam", "A soft extra stroke just before each hit, further ahead the higher this is"),
            ("action", "Sticks", "The stick's own click, and the snare buzzing when the other drums play"),
        ],
    },
    About {
        id: "forge",
        group: "Struck",
        level: 0.45,
        words: &[
            ("strike", "Sound", "One sound of the smithy, or Kit for all of them across the keys"),
            ("metal", "Metal", "From soft iron, short and dull, to hard steel, long and bright"),
            ("weight", "Weight", "How heavy the hammer is: heavier is lower, with more thump"),
            ("damp", "Hand on it", "A hand on the metal, to stop it ringing"),
        ],
    },
    About {
        id: "moo",
        group: "Animals",
        level: 0.31,
        words: &[
            ("lowing", "Lowing", "How far the pitch sags as it's held"),
            ("cud", "Cud", "A slow, uneven wobble, as if it's chewing"),
            ("herd", "Herd", "How many cows answer each key"),
            ("pasture", "Pasture", "How far off things echo, from a barn wall to an open field"),
        ],
    },
    About {
        id: "goose",
        group: "Animals",
        level: 0.28,
        words: &[
            ("honk", "Honk", "How long and full each honk is"),
            ("anger", "Anger", "From a polite question to a hiss of pure fury"),
            ("honks", "Honks", "How many honks a key gives"),
            ("flap", "Wings", "How much it flaps"),
        ],
    },
    About {
        id: "frogs",
        group: "Animals",
        level: 1.0,
        words: &[
            ("size", "Size", "From a tiny peeper, high and thin, to a bullfrog, low and booming"),
            ("rate", "Croaks", "How often each frog croaks"),
            ("chorus", "Company", "How many frogs a key brings, and how far they stray from each other's time"),
            ("swamp", "Swamp", "How much of the night there is around them"),
        ],
    },
    About { id: "drone", group: "Drone", level: 0.7, words: &[] },
    About {
        id: "vocoder",
        group: "Synth",
        level: 0.7,
        words: &[
            ("waveform", "Wave", "What the voice is made to speak with: a saw, a square, a buzz, then noise"),
            ("formant", "Character", "Makes whoever's speaking smaller and higher, or bigger and deeper"),
            ("bands", "Clearness", "How many parts the voice is cut into: more is easier to make out"),
            ("mix", "Own voice", "How much of the voice itself is heard as well"),
        ],
    },
    About {
        id: "fm",
        group: "Synth",
        level: 0.7,
        words: &[
            ("amount", "Metal", "How hard its tones bend each other: from pure to bright and buzzing"),
            (
                "frequency",
                "Colour",
                "Which tones do the bending. Whole and half numbers are musical, between is like bells",
            ),
            ("topology", "Wiring", "Which tone bends which. Organ has none bend, and brings them in one by one"),
            ("detune", "Detune", "How far its tones are from being in tune: a shimmer, then a beating"),
            ("feedback", "Grit", "How much the top tone bends itself: rough, then noise"),
            ("fade", "Mellows in", "How long it takes to go from bright to mellow after a note starts"),
        ],
    },
    About {
        id: "chip",
        group: "Synth",
        level: 0.5,
        words: &[
            ("wave", "Wave", "The chip's waves, from thin to full, and its two kinds of noise"),
            ("arp", "Chord", "Plays a chord from one key, a note at a time and very fast"),
            ("arp_speed", "Chord speed", "How fast it goes round the chord"),
            ("sweep", "Sweep", "How far the pitch slides after a note starts: lasers and drums"),
            ("sweep_time", "Sweep time", "How long that slide takes"),
            ("crunch", "Crunch", "How rough and old the chip is"),
        ],
    },
    About {
        id: "digital",
        group: "Synth",
        level: 0.51,
        words: &[
            ("shaper", "Fold", "Folds the wave back on itself, from pure to buzzing"),
            ("octave", "Octave", ""),
            ("ring", "Second wave", "Up to half way, another a little out of tune. Past it, the two ring like metal"),
            ("digitalness", "Crush", "Makes it coarser and coarser, as an old computer would"),
        ],
    },
];

/// The drone's controls that have a name of their own, and which part of it they're in.
const DRONE: &[(&str, &str, &str, &str)] = &[
    (
        "grain_size",
        "Grain length",
        "Grains",
        "How long each grain of sound is, for a layer that's set to Grains or Held",
    ),
    ("grain_density", "Grains", "Grains", "How many grains sound at once"),
    ("grain_scatter", "Scatter", "Grains", "How far from each other the grains are taken"),
    ("grain_jitter", "Jitter", "Grains", "How much the grains' pitch strays"),
    ("grain_position", "Grains from", "Grains", "How far back in the sound the grains are taken from"),
    ("grain_reverse", "Backwards", "Grains", "How many of the grains play backwards"),
    ("comb_mix", "Ringing", "Ringing and filter", "How much of it goes through a tuned pipe, and rings"),
    ("comb_tune", "Ringing tune", "Ringing and filter", "How far from the note the ringing is"),
    ("comb_feedback", "Ringing time", "Ringing and filter", "How long the ringing goes on"),
    ("filter_cutoff", "Brightness", "Ringing and filter", ""),
    ("filter_reso", "Resonance", "Ringing and filter", ""),
    ("beds_space", "Around: distance", "Around it", "How far off what's around it sounds"),
    ("beds_width", "Around: width", "Around it", "How far what's around it spreads between left and right"),
    ("tape_drive", "Tape drive", "Tape", "How hard it's pushed onto the tape: from warm to broken"),
    ("tape_wow", "Tape wobble", "Tape", "How unsteady the tape is"),
    ("delay_mix", "Echo", "Echo", "How much echo there is"),
    ("delay_time", "Echo time", "Echo", "The time between echoes, when Echo every is off"),
    ("delay_sync", "Echo every", "Echo", "The time from one echo to the next, in the song's own time"),
    ("delay_feedback", "Echo repeats", "Echo", "How many times it repeats. Near the top it goes on for ever"),
    ("delay_tone", "Echo tone", "Echo", "Darker echoes or brighter"),
    ("reverb_mix", "Room", "Room", "How much of the room is heard"),
    ("reverb_size", "Room size", "Room", "How big the room is"),
    ("reverb_decay", "Room time", "Room", "How long the room rings on"),
    ("reverb_damp", "Room softness", "Room", "How quickly the walls soak up the highs"),
    ("reverb_shimmer", "Room shimmer", "Room", "How much of the room's sound climbs an octave and goes round again"),
];

/// Each of its four layers' controls.
const LAYER: &[(&str, &str, &str)] = &[
    ("type", "", "What this layer's made of"),
    ("level", "loudness", "How loud this layer is"),
    ("octave", "octave", "This layer higher or lower, eight notes at a time"),
    ("interval", "interval", "This layer higher or lower, a key at a time"),
    ("beat", "beating", "This layer is three copies: how far apart in pitch they are"),
    ("spread", "spread", "How far this layer spreads between left and right"),
    ("tone", "tone", "Darker or brighter, this layer alone"),
    ("mode", "plays", "As it is, in grains of its last moments, or held on its first moment for ever"),
];

/// And each of the two things that move it.
const MOTION: &[(&str, &str, &str)] = &[
    ("rate", "speed", "How fast it goes round, when its Every is off"),
    ("sync", "every", "Goes round in time with the song, once in this long"),
    ("shape", "shape", "The path it follows as it goes round"),
    ("pitch", "moves pitch", "How far it moves the pitch"),
    ("comb", "moves ringing", "How far it moves the ringing's tune"),
    ("swell", "moves loudness", "How far the sound swells and falls"),
    ("filter", "moves brightness", "How far it moves the brightness"),
    ("position", "moves grains", "How far it moves where the grains are taken from"),
];

/// The first page of the drone's controls. The others' is all of what's their own.
const DRONE_MAIN: &[&str] = &[
    "s1_type",
    "s1_level",
    "s2_type",
    "s2_level",
    "s3_type",
    "s3_level",
    "s4_type",
    "s4_level",
    "filter_cutoff",
    "lfo1_swell",
    "bed1_level",
    "bed2_level",
    "bed15_level",
    "delay_mix",
    "reverb_mix",
];

/// A choice as it's said, where the library's word is short for something.
fn choice(c: &str) -> String {
    match c {
        "2ND" => "Second".into(),
        "3RD" => "Third".into(),
        "7TH" => "Seventh".into(),
        "OCT" => "Octave".into(),
        "MAJ" => "Major".into(),
        "MIN" => "Minor".into(),
        "PWR" => "Power".into(),
        "TRI" => "Triangle".into(),
        "PLENUM" => "Many".into(),
        "PRINCIPAL" => "Open".into(),
        "PLAY" => "As it is".into(),
        "GRAIN" => "Grains".into(),
        "FREEZE" => "Held".into(),
        _ => match c.strip_prefix("SAMPLE ") {
            Some(n) => format!("Recording {n}"),
            None => spoken(c),
        },
    }
}

/// How many layers a drone has, and what a layer's set to for its first recording: the next is one more.
pub const LAYERS: usize = 4;
pub const RECORDING: f32 = 7.0;

/// The recording one of a drone's layers (from 1) plays, from 1, if it's one of those it plays.
pub fn layer_plays(inst: &crate::model::Instrument, layer: usize) -> Option<u8> {
    let id = format!("s{layer}_type");
    let def = crate::params::instrument(inst).iter().find(|p| p.id == id)?.def;
    let kind = inst.at(&id, def).round();
    (inst.given().1 > 0 && kind >= RECORDING).then(|| (kind - RECORDING) as u8 + 1)
}

/// A control's name, which part of the instrument it's in, and what it does.
fn worded(a: &About, name: &str, id: &str, label: &str) -> (String, String, &'static str) {
    if let Some((_, l, about)) = a.words.iter().find(|w| w.0 == id) {
        return (l.to_string(), name.into(), about);
    }
    if let Some((_, l, _)) = PLAYED.iter().find(|w| w.0 == id) {
        let group = if id.starts_with("env_") { "Volume envelope" } else { "Global" };
        return (l.to_string(), group.into(), "");
    }
    if let Some((_, l, group, about)) = DRONE.iter().find(|w| w.0 == id) {
        return (l.to_string(), group.to_string(), about);
    }
    let (head, tail) = id.split_once('_').unwrap_or((id, ""));
    let number = head.trim_start_matches(|c: char| c.is_ascii_alphabetic());
    let of = |list: &'static [(&str, &'static str, &'static str)], what: &str| {
        let (_, l, about) = list.iter().find(|w| w.0 == tail)?;
        let what = format!("{what} {number}");
        Some((format!("{what} {l}").trim().to_string(), what, *about))
    };
    let known = match head.trim_end_matches(|c: char| c.is_ascii_digit()) {
        "s" => of(LAYER, "Layer"),
        "lfo" => of(MOTION, "Motion"),
        "bed" if tail == "tone" => {
            Some((spoken(label), "Around it".into(), "Changes it: brighter, busier or nearer, whichever it is"))
        }
        "bed" => Some((spoken(label), "Around it".into(), "How loud it is, all around the drone. It needs no key")),
        _ => None,
    };
    // One that's new to the library is still there to turn.
    known.unwrap_or_else(|| (spoken(label), name.into(), ""))
}

/// One of the library's instruments, as it's used here.
pub struct Model {
    pub id: &'static str,
    /// What the library calls it: "Hurdy-gurdy".
    pub name: String,
    /// Where it's listed (sounds::GROUPS).
    pub group: &'static str,
    /// How many recordings it can be given.
    pub takes: usize,
    /// Every control, in the library's order.
    pub specs: Vec<ParamSpec>,
    /// The first page's.
    pub main: Vec<ParamSpec>,
}

/// Every one there is, in the order they're listed.
pub fn all() -> &'static [Model] {
    static MODELS: OnceLock<Vec<Model>> = OnceLock::new();
    MODELS.get_or_init(|| ALL.iter().filter_map(read).collect())
}

pub fn get(id: &str) -> Option<&'static Model> {
    all().iter().find(|m| m.id == id)
}

fn text(p: *const std::ffi::c_char) -> String {
    if p.is_null() { String::new() } else { unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned() }
}

fn read(a: &'static About) -> Option<Model> {
    let id = CString::new(a.id).ok()?;
    let (at, name, params) = unsafe {
        let at = ffi::prismo_instruments_find(id.as_ptr());
        if at < 0 {
            return None;
        }
        let n = ffi::prismo_instruments_param_count(at).max(0) as usize;
        let list = ffi::prismo_instruments_params(at);
        if list.is_null() {
            return None;
        }
        (at, text(ffi::prismo_instruments_name(at)), std::slice::from_raw_parts(list, n))
    };
    let takes = unsafe { ffi::prismo_instruments_samples(at) };
    let specs: Vec<ParamSpec> = params.iter().map(|p| control(a, &name, p)).collect();
    // What's its own, then how each note comes and goes.
    let own = specs.iter().map(|p| p.id.as_str()).filter(|id| a.words.iter().any(|w| w.0 == *id));
    let own: Vec<&str> = if a.id == "drone" { DRONE_MAIN.to_vec() } else { own.collect() };
    let last = [("env_attack", "Fade in"), ("env_release", "Fade out"), ("level", "Loudness")];
    let named = own.into_iter().map(|id| (id, None)).chain(last.map(|(id, l)| (id, Some(l))));
    let main = named.filter_map(|(id, label)| {
        let mut p = specs.iter().find(|p| p.id == id)?.clone();
        p.label = label.map_or(p.label, Into::into);
        p.group = MAIN.into();
        Some(p)
    });
    let main = main.collect();
    Some(Model { id: a.id, name, group: a.group, takes: takes.max(0) as usize, specs, main })
}

/// A control, from the library's own account of it.
fn control(a: &About, name: &str, p: &ffi::prismo_instrument_param) -> ParamSpec {
    let (id, unit) = (text(p.id), text(p.unit));
    let (label, group, about) = worded(a, name, &id, &text(p.label));
    let mut s = ParamSpec::new(&id, &label, &unit, p.min, p.max, p.def);
    (s.group, s.about) = (group, about);
    if id == "level" {
        s.def = a.level;
    }
    s.log = p.flags & ffi::PRISMO_INSTRUMENT_LOG != 0 && p.min > 0.0;
    let whole = || (p.min.round() as i32)..=(p.max.round() as i32);
    if unit.contains('|') {
        s.choices = unit.split('|').map(choice).collect();
        s.max = p.min + s.choices.len().max(1) as f32 - 1.0;
        s.unit.clear();
    } else if p.flags & ffi::PRISMO_INSTRUMENT_TOGGLE != 0 {
        s.choices = vec!["Off".into(), "On".into()];
    } else if unit == "note" {
        s.choices = whole().map(|k| crate::ui::roll::key_name(k as u8)).collect();
        s.unit.clear();
    } else if p.flags & ffi::PRISMO_INSTRUMENT_STEPPED != 0 {
        let plus = p.min < 0.0;
        s.choices = whole().map(|k| if plus && k != 0 { format!("{k:+}") } else { k.to_string() }).collect();
        s.unit.clear();
    }
    s
}

/// A sound's values, in the library's order and by id.
type Sound = (Vec<(String, f32)>, HashMap<String, f32>);

fn sounds() -> &'static HashMap<(&'static str, &'static str), Sound> {
    static SOUNDS: OnceLock<HashMap<(&str, &str), Sound>> = OnceLock::new();
    SOUNDS.get_or_init(|| {
        let read = |json: &str| {
            let v = serde_json::from_str::<serde_json::Value>(json).unwrap_or_default();
            let all = v.get("values").and_then(|v| v.as_object()).cloned().unwrap_or_default();
            let all: Vec<(String, f32)> =
                all.iter().filter_map(|(k, v)| Some((k.clone(), v.as_f64()? as f32))).collect();
            let by_id = all.iter().cloned().collect();
            (all, by_id)
        };
        FACTORY.iter().map(|(of, name, json)| ((*of, *name), read(json))).collect()
    })
}

/// What one of its sounds sets.
pub fn sound(id: &str, name: &str) -> Option<&'static Sound> {
    // (The keys live as long as the program, and what's asked for needn't.)
    let key = FACTORY.iter().find(|(of, n, _)| *of == id && *n == name)?;
    sounds().get(&(key.0, key.1))
}

/// Its sounds, by name.
pub fn sounds_of(id: &str) -> impl Iterator<Item = &'static str> {
    FACTORY.iter().filter(move |f| f.0 == id).map(|f| f.1)
}

/// An instrument that's playing. The library's controls jump to where they're put, so here they're
/// brought there over a moment, or turning one would crackle.
pub struct Playing {
    p: *mut ffi::prismo_instrument,
    /// Each control: where it is, where it's going, and whether it's one that goes by steps.
    at: Vec<(f32, f32, bool)>,
    /// How many are on their way.
    moving: usize,
    /// How much of the way one goes in a step.
    share: f32,
}

/// The frames between a moving control's steps, and how long it takes to be most of the way there.
const STEP: usize = 32;
const SETTLES: f32 = 0.008;

impl Drop for Playing {
    fn drop(&mut self) {
        unsafe { ffi::prismo_instrument_free(self.p) }
    }
}

impl Playing {
    pub fn new(id: &str, rate: f32) -> Option<Playing> {
        let specs = &get(id)?.specs;
        let name = CString::new(id).ok()?;
        let p = unsafe { ffi::prismo_instrument_new(name.as_ptr(), rate, crate::instrument::MAX_BLOCK as i32) };
        if p.is_null() {
            return None;
        }
        let at = specs.iter().map(|s| (s.def, s.def, s.stepped())).collect();
        let mut new = Playing { p, at, moving: 0, share: 1.0 - (-(STEP as f32) / (SETTLES * rate)).exp() };
        specs.iter().enumerate().for_each(|(i, s)| new.set(i, s.def, true));
        Some(new)
    }

    /// Give it a recording, `n` from 1, that sounds `note` as it is.
    pub fn give(&mut self, n: u8, a: &crate::pool::Audio, note: f32, rate: f32) {
        let mono: Vec<f32> = a.data.chunks_exact(2).map(|f| 0.5 * (f[0] + f[1])).collect();
        // No longer than the handheld app has it, or a song would go round at another point there.
        let frames = mono.len().min((crate::mine::LONGEST_DRONE * rate as f64) as usize) as i32;
        let root = note.round();
        // It wants a whole note: what's left over is made up in how fast it's read.
        let rate = rate * 2f32.powf((root - note) / 12.0);
        unsafe {
            ffi::prismo_instrument_load_sample(self.p, n as i32 - 1, mono.as_ptr(), frames, rate, root as i32);
        }
    }

    pub fn set(&mut self, i: usize, v: f32, now: bool) {
        let Some((is, to, steps)) = self.at.get_mut(i) else { return };
        if !v.is_finite() {
            return;
        }
        let was = is != to;
        // The library takes a step as it comes, and what's drawn for one can be between two.
        let v = if *steps { v.round() } else { v };
        *to = v;
        if now || *steps {
            *is = v;
            unsafe { ffi::prismo_instrument_set(self.p, i as i32, v) };
        }
        self.moving = self.moving + (is != to) as usize - was as usize;
    }

    /// One step nearer, for each that's on its way.
    fn step(&mut self) {
        for (i, (is, to, _)) in self.at.iter_mut().enumerate().filter(|(_, c)| c.0 != c.1) {
            let next = *is + (*to - *is) * self.share;
            // Near enough, or as near as it'll ever get.
            let there = (*to - next).abs() <= 1e-4 * to.abs().max(1e-2) || next == *is;
            *is = if there { *to } else { next };
            self.moving -= there as usize;
            unsafe { ffi::prismo_instrument_set(self.p, i as i32, *is) };
        }
    }

    pub fn render_add(&mut self, out: &mut [f32], frames: usize) {
        let mut at = 0;
        while at < frames {
            let n = if self.moving > 0 { STEP.min(frames - at) } else { frames - at };
            if self.moving > 0 {
                self.step();
            }
            let part = &mut out[at * 2..(at + n) * 2];
            unsafe { ffi::prismo_instrument_render_add(self.p, part.as_mut_ptr(), n as i32) };
            at += n;
        }
    }

    pub fn note_on(&mut self, key: u8, velocity: f32) {
        unsafe { ffi::prismo_instrument_note_on(self.p, key as i32, velocity) }
    }
    pub fn note_off(&mut self, key: u8) {
        unsafe { ffi::prismo_instrument_note_off(self.p, key as i32) }
    }
    pub fn all_notes_off(&mut self) {
        unsafe { ffi::prismo_instrument_all_off(self.p) }
    }
    pub fn pitch_bend(&mut self, semitones: f32) {
        unsafe { ffi::prismo_instrument_bend(self.p, semitones) }
    }
    pub fn note_bend(&mut self, key: u8, semitones: f32) {
        unsafe { ffi::prismo_instrument_note_bend(self.p, key as i32, semitones) }
    }
    /// One note's, or every note's.
    pub fn pressure(&mut self, key: Option<u8>, v: f32) {
        unsafe { ffi::prismo_instrument_pressure(self.p, key.map_or(-1, |k| k as i32), v) }
    }
    pub fn slide(&mut self, key: u8, v: f32) {
        unsafe { ffi::prismo_instrument_slide(self.p, key as i32, v) }
    }
    pub fn tune(&mut self, key: usize, semitones: f32) {
        unsafe { ffi::prismo_instrument_tune(self.p, key as i32, semitones) }
    }
    pub fn set_tempo(&mut self, bpm: f32) {
        unsafe { ffi::prismo_instrument_set_tempo(self.p, bpm) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Instrument;

    fn every() -> Vec<Instrument> {
        let sounds = |m: &'static Model| sounds_of(m.id).map(|s| Instrument::model(m.id, Some(s)));
        all().iter().flat_map(|m| std::iter::once(Instrument::model(m.id, None)).chain(sounds(m))).collect()
    }

    /// The library's all here, and there's nothing here that it hasn't.
    #[test]
    fn all_the_library_has() {
        let there = unsafe { ffi::prismo_instruments_count() } as usize;
        assert_eq!((all().len(), ALL.len()), (there, there));
        assert!(FACTORY.iter().all(|f| get(f.0).is_some()));
        for (m, a) in all().iter().zip(ALL) {
            assert!(crate::sounds::GROUPS.contains(&m.group), "{}", m.id);
            for w in a.words {
                assert!(m.specs.iter().any(|p| p.id == w.0), "{}: there's no {}", m.id, w.0);
            }
        }
        for (id, ..) in DRONE {
            assert!(get("drone").unwrap().specs.iter().any(|p| p.id == *id), "{id}");
        }
        assert_eq!(get("drone").unwrap().main.len(), DRONE_MAIN.len() + 3);
    }

    /// Every control has a name of its own and says what it does.
    #[test]
    fn every_control_is_explained() {
        for m in all() {
            let i = Instrument::model(m.id, None);
            let mut names = std::collections::HashSet::new();
            for p in m.specs.iter().chain(&m.main) {
                assert!(crate::ui::tips::explains(p).is_some(), "{} {}", m.id, p.label);
                let mut said = p.choices.clone();
                said.dedup();
                assert_eq!(said.len(), p.choices.len(), "{} {}", m.id, p.label);
            }
            for p in &m.specs {
                assert!(names.insert(crate::params::full_name(&i, &p.id).unwrap()), "{} {}", m.id, p.label);
            }
        }
    }

    #[test]
    fn every_sound_sets_real_controls() {
        for i in every() {
            let label = i.label();
            assert_eq!(crate::ui::instrument_from(&label).as_ref(), Some(&i), "{label}");
            let Instrument::Model { sound, .. } = &i else { panic!() };
            assert_eq!(crate::sounds::values(&i).is_empty(), sound.is_none(), "{label}");
            for (id, v) in crate::sounds::values(&i) {
                let p = crate::params::instrument(&i).iter().find(|p| p.id == *id).unwrap_or_else(|| panic!("{id}"));
                assert!((p.min - 1e-3..=p.max + 1e-3).contains(v), "{label}: {id} {v}");
            }
        }
    }

    /// A drone's recording is in tune whatever note it's of, and one it hasn't got is silent.
    #[test]
    fn a_drone_plays_what_its_given() {
        let rate = 48000.0;
        let index = |id: &str| get("drone").unwrap().specs.iter().position(|s| s.id == id).unwrap();
        let hz = 440.0 * 2f32.powf((57.3 - 69.0) / 12.0);
        let hum: Vec<f32> =
            (0..96000).flat_map(|i| [(i as f32 / rate * hz * std::f32::consts::TAU).sin() * 0.5; 2]).collect();
        let heard = |given: bool, key: u8| {
            let mut p = Playing::new("drone", rate).unwrap();
            let quiet = ["s2_type", "s1_beat", "lfo1_swell", "reverb_mix", "delay_mix"];
            quiet.iter().for_each(|id| p.set(index(id), 0.0, true));
            p.set(index("s1_type"), RECORDING + 1.0, true);
            p.set(index("env_attack"), 1.0, true);
            if given {
                p.give(2, &crate::pool::Audio::new(hum.clone()), 57.3, rate);
            }
            p.note_on(key, 0.9);
            let mut out = vec![0.0; 2 * 48000];
            out.chunks_exact_mut(512).for_each(|b| p.render_add(b, 256));
            out.chunks(2).map(|f| f[0]).skip(12000).take(24000).collect::<Vec<f32>>()
        };
        assert!(heard(false, 57).iter().all(|x| x.abs() < 1e-4));
        for (key, want) in [(57, 220.0), (69, 440.0)] {
            let got = crate::ui::yin(&heard(true, key)[..8192], rate).unwrap();
            assert!((got / want - 1.0).abs() < 0.004, "{key}: {got}");
        }
    }

    /// A control that's turned goes there without a step in the sound, and arrives.
    #[test]
    fn a_turned_control_glides() {
        let mut p = Playing::new("organ", 48000.0).unwrap();
        let level = get("organ").unwrap().specs.iter().position(|s| s.id == "level").unwrap();
        p.set(level, 0.0, true);
        p.set(level, 1.0, false);
        assert_eq!((p.moving, p.at[level].0), (1, 0.0));
        let mut out = vec![0.0; 2 * 256];
        p.render_add(&mut out, 256);
        assert!((0.1..0.9).contains(&p.at[level].0), "{}", p.at[level].0);
        (0..40).for_each(|_| p.render_add(&mut out, 256));
        assert_eq!((p.moving, p.at[level].0), (0, 1.0));
        // One that goes by steps is there at once, on a step.
        let rotary = get("organ").unwrap().specs.iter().position(|s| s.id == "rotary").unwrap();
        p.set(rotary, 1.7, false);
        assert_eq!((p.moving, p.at[rotary].0), (0, 2.0));
    }
}
