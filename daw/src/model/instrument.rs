// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! What a track plays: the synths, drums, recordings and plugins, and what each keeps of its own.

use serde::{Deserialize, Serialize};

use super::From;

/// A recording played as an instrument, at every key.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Recorded {
    pub path: String,
    /// The MIDI note it sounds as it is (cents as the fraction).
    pub note: f32,
    /// The middle of it goes round for as long as a key's held.
    #[serde(default)]
    pub hold: bool,
    /// Where each of its pieces starts, in seconds, if it's chopped: a piece a key, from C3 up.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chops: Vec<f32>,
    /// Several recordings, each on keys of its own, in place of the one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub zones: Vec<Zone>,
    /// Ones on the same note take turns, rather than one being for soft notes and one for hard.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub turns: bool,
}

/// One of an instrument's recordings, and the keys that play it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Zone {
    pub path: String,
    pub name: String,
    /// The MIDI note it sounds as it is (cents as the fraction).
    pub note: f32,
    /// Its lowest key and its highest.
    pub lo: u8,
    pub hi: u8,
    /// How softly and how hard a note's played to be its (0 .. 127).
    pub soft: u8,
    pub hard: u8,
    /// How loud it was before it was made ready (dB).
    #[serde(default)]
    pub loud: f32,
}

impl Recorded {
    /// The files it plays.
    pub fn files(&self) -> Vec<&String> {
        if self.zones.is_empty() { vec![&self.path] } else { self.zones.iter().map(|z| &z.path).collect() }
    }
    pub fn files_mut(&mut self) -> Vec<&mut String> {
        if self.zones.is_empty() { vec![&mut self.path] } else { self.zones.iter_mut().map(|z| &mut z.path).collect() }
    }
}

/// A recording a drone's been given, for any of its layers to play; or one of a synth's oscillators.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Given {
    /// Which of its recordings it is, from 1.
    pub n: u8,
    pub path: String,
    /// The MIDI note it sounds as it is (cents as the fraction).
    pub note: f32,
}

/// The way an LFO goes, drawn by hand: one time round, -1 .. 1.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shape {
    /// Which it's for, from 1.
    pub lfo: u8,
    pub points: Vec<f32>,
}

/// What gear's names start with where sounds are listed.
pub const GEAR: &str = "My gear · ";

/// What sounds from SoundFonts and .sfz files start with.
pub const FONT: &str = "SoundFont · ";

pub const SFZ: &str = "SFZ · ";

/// The DAW's own synths.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Synth {
    /// Strings, bars, bells and tines (bodies.rs).
    Bodies,
    /// Four tones that bend each other (fm.rs).
    Fm,
}

impl Synth {
    pub const ALL: [Synth; 2] = [Synth::Bodies, Synth::Fm];
    /// Its sounds: a group, a name, and what each changes.
    pub fn sounds(self) -> &'static [(&'static str, &'static str, &'static str)] {
        match self {
            Synth::Bodies => crate::bodies::SOUNDS,
            Synth::Fm => crate::fm::SOUNDS,
        }
    }
    /// What its plain sound's called.
    pub fn plain(self) -> &'static str {
        match self {
            Synth::Bodies => "Strings and bells, to build on",
            Synth::Fm => "Four tones, to build on",
        }
    }
    pub fn specs(self) -> &'static [crate::params::ParamSpec] {
        match self {
            Synth::Bodies => crate::bodies::specs(),
            Synth::Fm => crate::fm::specs(),
        }
    }
}

/// A second table for one of the synth's oscillators, that its Morph goes to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Morph {
    /// 1 for A, 2 for B, 3 for C.
    pub n: u8,
    pub table: crate::waveform::Table,
}

/// What plays a track's notes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Instrument {
    /// Prism, with a patch (a factory patch, if any, then values by the engine's ids).
    Prism {
        patch: Option<String>,
        #[serde(default)]
        values: Vec<(String, f32)>,
        /// A wavetable (waveform.rs) in place of oscillator A's own.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        drawn: Option<crate::waveform::Table>,
        /// And of B's and C's.
        #[serde(default, skip_serializing_if = "none_of")]
        others: [Option<crate::waveform::Table>; 2],
        /// The recordings its oscillators play in place of a table (`n`: 1 for A, 2 for B, 3 for C).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        samples: Vec<Given>,
        /// The ways its LFOs go, where they're drawn.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        shapes: Vec<Shape>,
        /// The tables its oscillators morph to (`n`: 1 for A, 2 for B, 3 for C).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        morphs: Vec<Morph>,
    },
    /// Prismo Kit's sixteen synthesized pads, by note (C1 up). Values by id; a pad's as
    /// "pad3.decay" (pads counted from 1).
    Kit {
        /// Which one (sounds::KITS), or the plain one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default)]
        values: Vec<(String, f32)>,
    },
    /// Prismo Sampler with a built-in instrument, and values by id.
    Sampler {
        instrument: String,
        #[serde(default)]
        values: Vec<(String, f32)>,
        /// A recording it plays instead.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sample: Option<Recorded>,
    },
    /// A sound in a SoundFont or an .sfz (fonts.rs), played by Prismo Sampler, and values by id: all
    /// the file has itself, too, so they're known without it.
    Font {
        path: String,
        /// Which of its sounds: "bank:program", or the key that switches to it ("" where there's one).
        #[serde(default)]
        preset: String,
        name: String,
        #[serde(default)]
        values: Vec<(String, f32)>,
    },
    /// One of the DAW's own synths, with one of its sounds (None: a plain one), and values by id.
    Own {
        synth: Synth,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sound: Option<String>,
        #[serde(default)]
        values: Vec<(String, f32)>,
    },
    /// One of Prismo Instruments (models.rs), by the library's id for it, with one of its sounds
    /// (None: as the library has it), and values by id.
    Model {
        model: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sound: Option<String>,
        #[serde(default)]
        values: Vec<(String, f32)>,
        /// The track a vocoder speaks with.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        voice: Option<u64>,
        /// The recordings a drone's been given, in order.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        samples: Vec<Given>,
    },
    /// A synth or drum machine outside the computer.
    Gear {
        port: String,
        /// From 0
        channel: u8,
        /// Which of its own sounds, by number (None: whatever it's on).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        program: Option<u8>,
        /// Where its sound comes back in (None: it's heard by itself).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hear: Option<From>,
        /// How long that takes, in milliseconds; or how much longer to have it wait.
        #[serde(default)]
        ms: f32,
        #[serde(default)]
        values: Vec<(String, f32)>,
    },
    /// A CLAP plugin: its file, its id, its name, its saved state (base64) and values by
    /// parameter id.
    Plugin {
        path: String,
        id: String,
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        state: Option<String>,
        #[serde(default)]
        values: Vec<(String, f32)>,
    },
}

/// The synth's sounds whose names only a producer would know, and what they're shown as.
/// Files and scripts keep the first; either is understood.
pub const SOUNDS: [(&str, &str); 5] = [
    ("Reese", "Growling bass"),
    ("Wobble", "Wobble bass"),
    ("Wide saws", "Wide lead"),
    ("Comb bell", "Bell"),
    ("Init", "Plain, to build on"),
];

fn none_of(all: &[Option<crate::waveform::Table>; 2]) -> bool {
    all.iter().all(Option::is_none)
}

impl Instrument {
    pub fn label(&self) -> String {
        match self {
            Instrument::Prism { patch, .. } => {
                let group = crate::sounds::group(patch.as_deref());
                let patch = patch.as_deref().unwrap_or("Init");
                let plain = SOUNDS.iter().find(|(n, _)| *n == patch).map_or(patch, |(_, plain)| *plain);
                format!("{group} · {plain}")
            }
            Instrument::Kit { name: None, .. } => "Drum kit".into(),
            Instrument::Kit { name: Some(n), .. } => format!("Drum kit · {n}"),
            Instrument::Sampler { instrument, sample: Some(_), .. } => format!("{}{instrument}", crate::mine::MINE),
            Instrument::Sampler { instrument, .. } if crate::real::INSTRUMENTS.contains(&instrument.as_str()) => {
                format!("Real · {instrument}")
            }
            Instrument::Sampler { instrument, .. } => format!("Sampler · {instrument}"),
            Instrument::Font { path, name, .. } => format!("{}{name}", Instrument::font_kind(path)),
            Instrument::Own { synth, sound, .. } => {
                let known = sound.as_deref().and_then(|n| synth.sounds().iter().find(|x| x.1 == n));
                match known {
                    Some((group, name, _)) => format!("{group} · {name}"),
                    None => format!("Synth · {}", synth.plain()),
                }
            }
            Instrument::Model { model, sound, .. } => {
                let known = crate::models::get(model);
                let (group, name) = known.map_or(("Synth", model.as_str()), |m| (m.group, m.name.as_str()));
                match sound {
                    Some(s) => format!("{group} · {name}: {s}"),
                    None => format!("{group} · {name}"),
                }
            }
            Instrument::Gear { port, .. } => format!("{GEAR}{port}"),
            Instrument::Plugin { name, .. } => format!("Plugin · {name}"),
        }
    }
    /// What the names of a file's sounds start with where they're listed.
    pub fn font_kind(path: &str) -> &'static str {
        if path.to_ascii_lowercase().ends_with(".sfz") { SFZ } else { FONT }
    }
    pub fn gear(port: &str) -> Instrument {
        Instrument::Gear { port: port.into(), channel: 0, program: None, hear: None, ms: 0.0, values: vec![] }
    }
    /// One of the DAW's own synths by a sound's name.
    pub fn own(name: &str) -> Option<Instrument> {
        Synth::ALL.into_iter().find_map(|synth| {
            let sound = synth.sounds().iter().find(|s| s.1 == name).map(|s| s.1.to_string());
            (sound.is_some() || synth.plain() == name).then_some(Instrument::Own { synth, sound, values: vec![] })
        })
    }
    /// One of Prismo Instruments, by its id and one of its sounds.
    pub fn model(id: &str, sound: Option<&str>) -> Instrument {
        // One with no sound chosen says how loud it is, for whatever else opens the song (the
        // library itself would have it another way).
        let level = || crate::models::get(id)?.specs.iter().find(|p| p.id == "level");
        let values = sound.is_none().then(level).flatten().map(|p| (p.id.clone(), p.def)).into_iter().collect();
        Instrument::Model { model: id.into(), sound: sound.map(Into::into), values, voice: None, samples: vec![] }
    }
    /// The same by what it's called: "Harp", or "Harp: Elven court".
    pub fn model_named(group: &str, name: &str) -> Option<Instrument> {
        let (name, sound) = name.split_once(": ").map_or((name, None), |(n, s)| (n, Some(s)));
        let m = crate::models::all().iter().find(|m| m.group == group && m.name == name)?;
        sound.is_none_or(|s| crate::models::sound(m.id, s).is_some()).then(|| Instrument::model(m.id, sound))
    }
    /// Whether each key's a drum of its own, and not a note of a tune.
    pub fn is_drums(&self) -> bool {
        match self {
            Instrument::Kit { .. } => true,
            Instrument::Font { path, preset, name, .. } => {
                // A SoundFont has its kits in a bank of their own; an .sfz can only be gone by its name.
                let drums = ["drum", "drums", "drumkit", "kit", "percussion", "perc"];
                let mut words = name.split(|c: char| !c.is_alphabetic()).map(str::to_lowercase);
                preset.starts_with("128:") || Self::font_kind(path) == SFZ && words.any(|w| drums.contains(&w.as_str()))
            }
            // Set to one drum, the keys tune it.
            Instrument::Model { model, .. } => match model.as_str() {
                "field" => self.at("drum", 5.0) > 4.5,
                "forge" => self.at("strike", 5.0) > 4.5,
                _ => false,
            },
            _ => false,
        }
    }
    /// Whether it makes nothing of its own: it speaks with another track's sound.
    pub fn wants_voice(&self) -> bool {
        matches!(self, Instrument::Model { model, .. } if model == "vocoder")
    }
    /// The track it speaks with.
    pub fn voice(&self) -> Option<u64> {
        if let Instrument::Model { voice, .. } = self { *voice } else { None }
    }
    pub fn voice_mut(&mut self) -> Option<&mut Option<u64>> {
        if let Instrument::Model { voice, .. } = self { Some(voice) } else { None }
    }
    /// The recordings it's been given, and how many it can take.
    pub fn given(&self) -> (&[Given], usize) {
        match self {
            Instrument::Model { model, samples, .. } => (samples, crate::models::get(model).map_or(0, |m| m.takes)),
            _ => (&[], 0),
        }
    }
    pub fn given_mut(&mut self) -> Option<&mut Vec<Given>> {
        if let Instrument::Model { samples, .. } = self { Some(samples) } else { None }
    }
    /// The files of one's own it plays.
    pub fn files(&self) -> Vec<&String> {
        match self {
            Instrument::Sampler { sample: Some(r), .. } => r.files(),
            Instrument::Font { path, .. } => vec![path],
            Instrument::Model { samples, .. } | Instrument::Prism { samples, .. } => {
                samples.iter().map(|g| &g.path).collect()
            }
            _ => vec![],
        }
    }
    pub fn files_mut(&mut self) -> Vec<&mut String> {
        match self {
            Instrument::Sampler { sample: Some(r), .. } => r.files_mut(),
            Instrument::Font { path, .. } => vec![path],
            Instrument::Model { samples, .. } | Instrument::Prism { samples, .. } => {
                samples.iter_mut().map(|g| &mut g.path).collect()
            }
            _ => vec![],
        }
    }
    pub fn kit() -> Instrument {
        Instrument::Kit { name: None, values: vec![] }
    }
    /// A drum kit by name (sounds::KITS).
    pub fn drums(name: &str) -> Instrument {
        Instrument::Kit { name: Some(name.into()), values: vec![] }
    }
    /// Where one of its controls is: turned there, or where its sound has it, or its default.
    pub fn at(&self, id: &str, def: f32) -> f32 {
        self.value(id).or_else(|| crate::sounds::resting(self, id)).unwrap_or(def)
    }
    pub fn sampler(name: &str) -> Instrument {
        Instrument::Sampler { instrument: name.into(), values: vec![], sample: None }
    }
    pub fn prism(patch: Option<&str>) -> Instrument {
        let patch = patch.map(Into::into);
        Instrument::Prism {
            patch,
            values: vec![],
            drawn: None,
            others: [None, None],
            samples: vec![],
            shapes: vec![],
            morphs: vec![],
        }
    }
    /// The wavetable that's in place of an oscillator's own (0: A, 1: B, 2: C).
    pub fn table(&self, osc: usize) -> Option<&crate::waveform::Table> {
        let Instrument::Prism { drawn, others, .. } = self else { return None };
        if osc == 0 { drawn.as_ref() } else { others.get(osc - 1)?.as_ref() }
    }
    pub fn set_table(&mut self, osc: usize, table: Option<crate::waveform::Table>) {
        let Instrument::Prism { drawn, others, .. } = self else { return };
        if osc == 0 {
            *drawn = table;
        } else if let Some(x) = others.get_mut(osc - 1) {
            *x = table;
        }
    }
    /// The table an oscillator morphs to, if it has one.
    pub fn morph(&self, osc: usize) -> Option<&crate::waveform::Table> {
        self.morphs().iter().find(|m| m.n as usize == osc + 1).map(|m| &m.table)
    }
    pub fn morphs(&self) -> &[Morph] {
        if let Instrument::Prism { morphs, .. } = self { morphs } else { &[] }
    }
    pub fn set_morph(&mut self, osc: usize, table: Option<crate::waveform::Table>) {
        let Instrument::Prism { morphs, .. } = self else { return };
        morphs.retain(|m| m.n as usize != osc + 1);
        morphs.extend(table.map(|table| Morph { n: osc as u8 + 1, table }));
        morphs.sort_by_key(|m| m.n);
    }
    /// The recording an oscillator has to play, and all of them.
    pub fn sample(&self, osc: usize) -> Option<&Given> {
        self.samples().iter().find(|g| g.n as usize == osc + 1)
    }
    pub fn samples(&self) -> &[Given] {
        if let Instrument::Prism { samples, .. } = self { samples } else { &[] }
    }
    /// The way one of its LFOs (from 1) goes, if it's been drawn.
    pub fn shape(&self, lfo: usize) -> Option<&Shape> {
        self.shapes().iter().find(|s| s.lfo as usize == lfo)
    }
    pub fn shapes(&self) -> &[Shape] {
        if let Instrument::Prism { shapes, .. } = self { shapes } else { &[] }
    }
    pub fn set_shape(&mut self, shape: Shape) {
        let Instrument::Prism { shapes, .. } = self else { return };
        shapes.retain(|s| s.lfo != shape.lfo);
        shapes.push(shape);
        shapes.sort_by_key(|s| s.lfo);
    }
    pub fn set_sample(&mut self, osc: usize, sample: Option<Given>) {
        let Instrument::Prism { samples, .. } = self else { return };
        samples.retain(|g| g.n as usize != osc + 1);
        samples.extend(sample.map(|g| Given { n: osc as u8 + 1, ..g }));
        samples.sort_by_key(|g| g.n);
    }
    pub fn values(&self) -> &[(String, f32)] {
        match self {
            Instrument::Prism { values, .. }
            | Instrument::Kit { values, .. }
            | Instrument::Sampler { values, .. }
            | Instrument::Font { values, .. }
            | Instrument::Own { values, .. }
            | Instrument::Model { values, .. }
            | Instrument::Gear { values, .. }
            | Instrument::Plugin { values, .. } => values,
        }
    }
    pub fn values_mut(&mut self) -> &mut Vec<(String, f32)> {
        match self {
            Instrument::Prism { values, .. }
            | Instrument::Kit { values, .. }
            | Instrument::Sampler { values, .. }
            | Instrument::Font { values, .. }
            | Instrument::Own { values, .. }
            | Instrument::Model { values, .. }
            | Instrument::Gear { values, .. }
            | Instrument::Plugin { values, .. } => values,
        }
    }
    /// The same instrument with other values: what can change on a running engine without
    /// making a new one.
    pub fn same_base(&self, other: &Instrument) -> bool {
        match (self, other) {
            (
                Instrument::Prism { patch: a, drawn: x, others: m, samples: s, shapes: c, morphs: e, .. },
                Instrument::Prism { patch: b, drawn: y, others: n, samples: t, shapes: d, morphs: f, .. },
            ) => a == b && x == y && m == n && s == t && c == d && e == f,
            (Instrument::Kit { name: a, .. }, Instrument::Kit { name: b, .. }) => a == b,
            (Instrument::Own { synth: a, sound: x, .. }, Instrument::Own { synth: b, sound: y, .. }) => {
                a == b && x == y
            }
            // (Whose voice it is, is the plan's to know.)
            (
                Instrument::Model { model: a, sound: x, samples: s, .. },
                Instrument::Model { model: b, sound: y, samples: t, .. },
            ) => a == b && x == y && s == t,
            (
                Instrument::Sampler { instrument: a, sample: x, .. },
                Instrument::Sampler { instrument: b, sample: y, .. },
            ) => a == b && x == y,
            (Instrument::Font { path: a, preset: x, .. }, Instrument::Font { path: b, preset: y, .. }) => {
                a == b && x == y
            }
            (
                Instrument::Plugin { path: a, id: x, state: s, .. },
                Instrument::Plugin { path: b, id: y, state: t, .. },
            ) => a == b && x == y && s == t,
            (
                Instrument::Gear { port: a, channel: b, program: c, hear: d, ms: e, .. },
                Instrument::Gear { port: v, channel: w, program: x, hear: y, ms: z, .. },
            ) => (a, b, c, d, e) == (v, w, x, y, z),
            _ => false,
        }
    }
    pub fn value(&self, id: &str) -> Option<f32> {
        self.values().iter().rev().find(|(k, _)| k == id).map(|(_, v)| *v)
    }
    pub fn set_value(&mut self, id: &str, v: f32) {
        let values = self.values_mut();
        match values.iter_mut().find(|(k, _)| k == id) {
            Some(x) => x.1 = v,
            None => values.push((id.to_string(), v)),
        }
    }
}
