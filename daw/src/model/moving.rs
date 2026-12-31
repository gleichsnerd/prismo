// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! What moves a control: lines of automation, and modulators.

use serde::{Deserialize, Serialize};

use super::{nothing, yes};

/// How far along a bent line is, so far through it (both 0 to 1).
pub fn bent(t: f32, bend: f32) -> f32 {
    if bend == 0.0 {
        return t;
    }
    // An exponential, as steep at one end as a decay.
    let k = bend.clamp(-1.0, 1.0) * 6.0;
    ((k * t).exp() - 1.0) / (k.exp() - 1.0)
}

/// The value at `beat` of a line through points (held before the first and after the last).
pub fn along(p: &[Point], beat: f64) -> Option<f32> {
    let first = p.first()?;
    if beat <= first.beat {
        return Some(first.value);
    }
    let i = p.partition_point(|x| x.beat <= beat);
    if i >= p.len() {
        return Some(p[p.len() - 1].value);
    }
    let (a, b) = (p[i - 1], p[i]);
    let t = if b.beat > a.beat { ((beat - a.beat) / (b.beat - a.beat)) as f32 } else { 1.0 };
    Some(a.value + (b.value - a.value) * bent(t, a.bend))
}

/// An LFO's shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Wave {
    #[default]
    Sine,
    Triangle,
    Saw,
    Square,
    /// A new random value each cycle.
    Random,
}

impl Wave {
    pub const ALL: [Wave; 5] = [Wave::Sine, Wave::Triangle, Wave::Saw, Wave::Square, Wave::Random];
    pub fn name(self) -> &'static str {
        match self {
            Wave::Sine => "Sine",
            Wave::Triangle => "Triangle",
            Wave::Saw => "Saw",
            Wave::Square => "Square",
            Wave::Random => "Random",
        }
    }
    /// How it goes, for someone who's never seen one drawn. (The Studio says the same.)
    pub fn plain(self) -> &'static str {
        match self {
            Wave::Sine => "Swing",
            Wave::Triangle => "Up and down",
            Wave::Saw => "Rise",
            Wave::Square => "Switch",
            Wave::Random => "Jump about",
        }
    }
    /// -1 .. 1 at `phase` (cycles); `cycle` numbers the cycle, for Random.
    pub fn at(self, phase: f64) -> f32 {
        let x = phase.rem_euclid(1.0) as f32;
        match self {
            Wave::Sine => (x * std::f32::consts::TAU).sin(),
            Wave::Triangle => 1.0 - tri(x),
            Wave::Saw => 2.0 * x - 1.0,
            Wave::Square => {
                if x < 0.5 {
                    1.0
                } else {
                    -1.0
                }
            }
            Wave::Random => {
                // A hash of the cycle number.
                let mut h = (phase.floor() as i64 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
                h ^= h >> 29;
                h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
                h ^= h >> 32;
                (h >> 40) as f32 / (1u64 << 23) as f32 - 1.0
            }
        }
    }
}

/// A triangle's distance from its peak: 0 at x = 0.25, so 1 - tri is the wave.
fn tri(x: f32) -> f32 {
    let d = (x - 0.25).rem_euclid(1.0);
    if d < 0.5 { 4.0 * d } else { 4.0 * (1.0 - d) }
}

/// Where a modulator's movement comes from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "lowercase")]
pub enum Source {
    /// A wave locked to the song's position: one cycle every `beats`
    Lfo { wave: Wave, beats: f32, phase: f32 },
    /// Rises with each note the track plays (seconds; sustain 0 .. 1).
    Envelope { attack: f32, decay: f32, sustain: f32, release: f32 },
    /// Follows how loud a track is (None: this one, before its devices); seconds, and a gain
    /// in decibels.
    Follower {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        track: Option<u64>,
        attack: f32,
        release: f32,
        gain: f32,
    },
    /// A step sequence, one step every `beats` (-1 .. 1 each).
    Steps { beats: f32, values: Vec<f32> },
    /// A Wish expression of `x` (0 .. 1 round each cycle of `beats`), worked out into a table.
    Wish {
        text: String,
        beats: f32,
        #[serde(default)]
        table: Vec<f32>,
    },
    /// A knob of one's own: turned by hand (0 .. 1), it moves several others.
    Knob { value: f32 },
}

/// A modulator: something that moves controls on its own, each by a depth.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Modulator {
    pub id: u64,
    pub name: String,
    pub source: Source,
    /// What it moves, and how far: a fraction of the control's range (-1 .. 1).
    #[serde(default)]
    pub routes: Vec<Route>,
    #[serde(default = "yes")]
    pub on: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Route {
    pub target: Target,
    pub depth: f32,
}

impl Modulator {
    pub fn lfo(id: u64) -> Modulator {
        Modulator {
            id,
            name: "Motion".into(),
            source: Source::Lfo { wave: Wave::Sine, beats: 4.0, phase: 0.0 },
            routes: Vec::new(),
            on: true,
        }
    }
    pub fn envelope(id: u64) -> Modulator {
        Modulator {
            id,
            name: "On each note".into(),
            source: Source::Envelope { attack: 0.01, decay: 0.3, sustain: 0.0, release: 0.2 },
            routes: Vec::new(),
            on: true,
        }
    }
    /// Its value at a beat, for the ones that follow the song (LFO, steps, Wish; -1 .. 1).
    pub fn lfo_at(&self, beat: f64) -> Option<f32> {
        match &self.source {
            Source::Lfo { wave, beats, phase } => Some(wave.at(beat / beats.max(1e-3) as f64 + *phase as f64)),
            Source::Steps { beats, values } if !values.is_empty() => {
                let i = (beat / beats.max(1e-3) as f64).floor().rem_euclid(values.len() as f64) as usize;
                Some(values[i.min(values.len() - 1)])
            }
            Source::Wish { beats, table, .. } if !table.is_empty() => {
                let x = (beat / beats.max(1e-3) as f64).rem_euclid(1.0) * table.len() as f64;
                let i = x.floor() as usize % table.len();
                let f = (x - x.floor()) as f32;
                Some(table[i] + (table[(i + 1) % table.len()] - table[i]) * f)
            }
            _ => None,
        }
    }
    /// A knob of one's own, all the way down.
    pub fn knob(id: u64) -> Modulator {
        Modulator { id, name: "Knob".into(), source: Source::Knob { value: 0.0 }, routes: Vec::new(), on: true }
    }
    /// Where it's turned to, if it's a knob.
    pub fn turned(&self) -> Option<f32> {
        if let Source::Knob { value } = self.source { Some(value) } else { None }
    }
    pub fn follower(id: u64) -> Modulator {
        Modulator {
            id,
            name: "Follows".into(),
            source: Source::Follower { track: None, attack: 0.01, release: 0.2, gain: 0.0 },
            routes: Vec::new(),
            on: true,
        }
    }
    pub fn steps(id: u64) -> Modulator {
        Modulator {
            id,
            name: "Steps".into(),
            source: Source::Steps { beats: 0.25, values: vec![1.0, -0.5, 0.25, -1.0, 0.75, 0.0, -0.25, 0.5] },
            routes: Vec::new(),
            on: true,
        }
    }
    pub fn wish(id: u64) -> Modulator {
        Modulator {
            id,
            name: "Wish".into(),
            source: Source::Wish { text: "math.sin(x * 2 * math.pi) ^ 3".into(), beats: 4.0, table: Vec::new() },
            routes: Vec::new(),
            on: true,
        }
    }
}

/// What an automation lane moves.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "of", rename_all = "lowercase")]
pub enum Target {
    Volume,
    Pan,
    /// A send's level, by its return track.
    Send {
        to: u64,
    },
    /// A device's parameter, by index.
    Device {
        device: u64,
        param: usize,
    },
    /// An instrument parameter, by id.
    Instrument {
        id: String,
    },
    /// A knob of one's own, by its modulator's id.
    Knob {
        knob: u64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub beat: f64,
    pub value: f32,
    /// How the line from here to the next bends, -1 to 1: quick at first, or late.
    #[serde(default, skip_serializing_if = "nothing")]
    pub bend: f32,
}

/// An automation lane: points in beats, a straight line between them, in the target's units.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Lane {
    pub target: Target,
    pub points: Vec<Point>,
    #[serde(default = "yes")]
    pub on: bool,
}

impl Lane {
    /// The lane's value at `beat` (None with no points).
    pub fn at(&self, beat: f64) -> Option<f32> {
        along(&self.points, beat)
    }
    pub fn sort(&mut self) {
        self.points.sort_by(|a, b| a.beat.total_cmp(&b.beat));
    }
}
