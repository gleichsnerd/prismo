// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Effects to play with (a looper, beat repeat, auto pan, a tape echo) and ones for voices and
//! guitars (pitch correction, a vocoder, an amp and its speaker). Everything's allocated when
//! one's made; running it never does.

mod amp;
mod looper;
mod outside;
mod play;
mod split;
#[cfg(test)]
mod tests;
mod voice;

pub use amp::*;
pub use looper::*;
pub use outside::*;
pub use play::*;
pub use split::*;
pub use voice::*;

use crate::devices::DeviceSpec;
use crate::params::ParamSpec;

/// Where the song is as a block starts.
#[derive(Clone, Copy, Debug)]
pub struct At {
    pub bpm: f32,
    /// The beat it starts on (None: it's stopped).
    pub beat: Option<f64>,
    /// Beats a frame
    pub step: f64,
}

impl At {
    pub fn still(bpm: f32, rate: f32) -> At {
        At { bpm, beat: None, step: bpm as f64 / 60.0 / rate as f64 }
    }
    pub fn playing(bpm: f32, rate: f32, beat: f64) -> At {
        At { beat: Some(beat), ..At::still(bpm, rate) }
    }
}

const NOTES: &[(&str, f64)] = &[
    ("1/32", 0.125),
    ("1/16", 0.25),
    ("1/8T", 1.0 / 3.0),
    ("1/8", 0.5),
    ("1/4T", 2.0 / 3.0),
    ("1/8D", 0.75),
    ("1/4", 1.0),
    ("1/4D", 1.5),
    ("1/2", 2.0),
];

const TURNS: &[(&str, f64)] =
    &[("1/16", 0.25), ("1/8", 0.5), ("1/4", 1.0), ("1/2", 2.0), ("4 beats", 4.0), ("8 beats", 8.0), ("16 beats", 16.0)];

const SLICES: &[(&str, f64)] =
    &[("1/4", 1.0), ("1/8", 0.5), ("1/8T", 1.0 / 3.0), ("1/16", 0.25), ("1/16T", 1.0 / 6.0), ("1/32", 0.125)];

const EVERY: &[(&str, f64)] =
    &[("Beat", 1.0), ("2 beats", 2.0), ("4 beats", 4.0), ("8 beats", 8.0), ("16 beats", 16.0)];

const LASTS: &[(&str, f64)] = &[("1/4", 1.0), ("1/2", 2.0), ("3/4", 3.0), ("4 beats", 4.0)];

pub const LOOPS: &[(&str, f64)] = &[("4 beats", 4.0), ("8 beats", 8.0), ("16 beats", 16.0), ("32 beats", 32.0)];

const KEYS: &[&str] = &["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

/// The scales a voice can be put in, as the notes they have.
const SCALES: &[(&str, u16)] = &[
    ("All notes", 0b1111_1111_1111),
    ("Major", 0b1010_1011_0101),
    ("Minor", 0b0101_1010_1101),
    ("5 major", 0b0010_1001_0101),
    ("5 minor", 0b0100_1010_1001),
];

const CHORDS: &[(&str, &[f32])] = &[
    ("One note", &[0.0]),
    ("Octaves", &[-12.0, 0.0, 12.0]),
    ("Fifths", &[0.0, 7.0, 12.0]),
    ("Major", &[0.0, 4.0, 7.0, 12.0]),
    ("Minor", &[0.0, 3.0, 7.0, 12.0]),
];

/// The pairs of outputs and of inputs a box outside can be plugged into.
const OUTS: &[&str] = &["3 and 4", "5 and 6", "7 and 8"];

const INS: &[&str] = &["1 and 2", "3 and 4", "5 and 6", "7 and 8", "1", "2", "3", "4", "5", "6", "7", "8"];

fn names(v: &[(&'static str, f64)]) -> Vec<&'static str> {
    v.iter().map(|x| x.0).collect()
}

fn pick(v: &[(&str, f64)], p: f32) -> f64 {
    v[(p.round().max(0.0) as usize).min(v.len() - 1)].1
}

pub fn specs() -> Vec<DeviceSpec> {
    let p = ParamSpec::new;
    let choice = |id: &str, label: &str, of: &[&str], def: f32| p(id, label, "", 0.0, 1.0, def).choices(of);
    let mix = |v| p("mix", "Mix", "%", 0.0, 1.0, v);
    let spec = |kind, name, params, sidechain| DeviceSpec {
        kind,
        name,
        family: match kind {
            "tape" => "Space",
            "autopan" => "Modulation",
            "repeat" | "looper" | "split" | "outside" => "Playing",
            _ => "Voice and guitar",
        },
        params,
        engine: None,
        analyzer: false,
        sidechain,
    };
    vec![
        spec(
            "autopan",
            "Auto pan",
            vec![
                choice("turn", "Every", &names(TURNS), 4.0),
                p("amount", "Amount", "%", 0.0, 1.0, 0.7),
                choice("wave", "Shape", &["Smooth", "Straight", "Jump", "Fall", "Rise"], 0.0),
                choice("does", "Moves", &["Sides", "Loudness"], 0.0),
            ],
            false,
        ),
        spec(
            "repeat",
            "Beat repeat",
            vec![
                choice("size", "Piece", &names(SLICES), 3.0),
                choice("every", "Every", &names(EVERY), 2.0),
                choice("lasts", "Lasts", &names(LASTS), 0.0),
                p("chance", "Chance", "%", 0.0, 1.0, 1.0),
                p("fade", "Dies away", "%", 0.0, 1.0, 0.0),
                choice("now", "Now", &["Off", "On"], 0.0),
                mix(1.0),
            ],
            false,
        ),
        spec(
            "tape",
            "Tape echo",
            vec![
                choice("time", "Echo every", &names(NOTES), 5.0),
                p("repeats", "Feedback", "%", 0.0, 1.1, 0.45),
                p("wobble", "Wobble", "%", 0.0, 1.0, 0.3),
                p("age", "Age", "%", 0.0, 1.0, 0.4),
                mix(0.3),
            ],
            false,
        ),
        spec(
            "looper",
            "Looper",
            vec![choice("beats", "Loop is", &names(LOOPS), 1.0), p("level", "Loop level", "dB", -60.0, 6.0, 0.0)],
            false,
        ),
        spec(
            "outside",
            "Outside box",
            vec![
                choice("out", "Out by", OUTS, 0.0),
                choice("in", "Back in by", INS, 0.0),
                p("send", "Send", "dB", -24.0, 12.0, 0.0),
                p("back", "Return", "dB", -24.0, 24.0, 0.0),
                p("ms", "Delay", "ms", 0.0, 200.0, 0.0),
                mix(1.0),
            ],
            false,
        ),
        spec(
            "split",
            "Side by side",
            vec![
                choice("into", "Split into", &SPLITS.iter().map(|s| s.0).collect::<Vec<_>>(), 0.0),
                p("part1", "Part 1", "dB", -60.0, 12.0, 0.0),
                p("part2", "Part 2", "dB", -60.0, 12.0, 0.0),
                p("part3", "Part 3", "dB", -60.0, 12.0, 0.0),
                p("part4", "Part 4", "dB", -60.0, 12.0, 0.0),
                p("low", "Low split", "Hz", 40.0, 1000.0, 200.0).log(),
                p("high", "High split", "Hz", 1000.0, 12000.0, 2500.0).log(),
            ],
            false,
        ),
        spec(
            "intune",
            "In tune",
            vec![
                choice("key", "Key", KEYS, 0.0),
                choice("scale", "Scale", &SCALES.iter().map(|s| s.0).collect::<Vec<_>>(), 0.0),
                p("amount", "Amount", "%", 0.0, 1.0, 1.0),
                p("speed", "Slide", "ms", 0.0, 400.0, 60.0),
                p("shift", "Up or down", "st", -12.0, 12.0, 0.0),
                mix(1.0),
            ],
            false,
        ),
        spec(
            "vocoder",
            "Vocoder",
            vec![
                p("note", "Robot note", "", 24.0, 72.0, 45.0).choices(
                    &(24..=72)
                        .map(|k| format!("{}{}", KEYS[k % 12], k as i32 / 12 - 1))
                        .collect::<Vec<_>>()
                        .iter()
                        .map(|s| s.as_str())
                        .collect::<Vec<_>>(),
                ),
                choice("chord", "Robot chord", &CHORDS.iter().map(|s| s.0).collect::<Vec<_>>(), 2.0),
                p("clear", "Clearness", "%", 0.0, 1.0, 0.6),
                p("breath", "Breath", "%", 0.0, 1.0, 0.3),
                p("smear", "Smear", "ms", 5.0, 400.0, 25.0).log(),
                mix(1.0),
            ],
            true,
        ),
        spec(
            "amp",
            "Amp",
            vec![
                choice("amp", "Amp", &["Clean", "Crunch", "Lead"], 1.0),
                p("drive", "Drive", "%", 0.0, 1.0, 0.5),
                p("bass", "Bass", "dB", -12.0, 12.0, 0.0),
                p("middle", "Middle", "dB", -12.0, 12.0, 0.0),
                p("treble", "Treble", "dB", -12.0, 12.0, 0.0),
                choice("speaker", "Speaker", &["None", "Small", "Big", "Bass"], 2.0),
                p("output", "Output", "dB", -24.0, 12.0, -9.0),
            ],
            false,
        ),
    ]
    .into_iter()
    .map(|mut d| {
        // The robot's note is a choice of 49, starting on A2.
        if let Some(n) = d.params.iter_mut().find(|p| p.id == "note") {
            n.def = 21.0;
        }
        d
    })
    .collect()
}

/// One of them, running.
pub enum Effect {
    Pan(Pan),
    Repeat(Repeat),
    Tape(Tape),
    Looper(Looper),
    InTune(InTune),
    Vocoder(Vocoder),
    Amp(Amp),
    /// The chain runs what's in its parts: see audio/track.rs.
    Split(Split),
    /// Its input comes from the sound card: see audio/track.rs.
    Outside(Outside),
}

impl Effect {
    pub fn new(kind: &str, rate: f32) -> Option<Effect> {
        Some(match kind {
            "autopan" => Effect::Pan(Pan::new(rate)),
            "repeat" => Effect::Repeat(Repeat::new(rate)),
            "tape" => Effect::Tape(Tape::new(rate)),
            "looper" => Effect::Looper(Looper::new(rate)),
            "intune" => Effect::InTune(InTune::new(rate)),
            "vocoder" => Effect::Vocoder(Vocoder::new(rate)),
            "amp" => Effect::Amp(Amp::new(rate)),
            "split" => Effect::Split(Split::new(rate)),
            "outside" => Effect::Outside(Outside::new(rate)),
            _ => return None,
        })
    }
    pub fn latency(&self) -> usize {
        match self {
            Effect::InTune(t) => t.behind,
            Effect::Outside(o) => o.late,
            _ => 0,
        }
    }
    pub fn process(&mut self, io: &mut [f32], p: &[f32], key: Option<&[f32]>, at: At) {
        match self {
            Effect::Pan(x) if p.len() >= 4 => x.process(io, p, at),
            Effect::Repeat(x) if p.len() >= 7 => x.process(io, p, at),
            Effect::Tape(x) if p.len() >= 5 => x.process(io, p, at),
            Effect::Looper(x) if p.len() >= 2 => x.process(io, p, at),
            Effect::InTune(x) if p.len() >= 6 => x.process(io, p),
            Effect::Vocoder(x) if p.len() >= 6 => x.process(io, p, key),
            Effect::Amp(x) if p.len() >= 7 => x.process(io, p),
            _ => {}
        }
    }
}

fn db(x: f32) -> f32 {
    10f32.powf(x / 20.0)
}

/// How much of the way there to go each frame, to be most of it in this long.
fn slew(ms: f32, rate: f32) -> f32 {
    1.0 - (-1.0 / (ms.max(0.01) * 0.001 * rate)).exp()
}

/// What a cubic through four samples is, between the middle two.
fn between(a: f32, b: f32, c: f32, d: f32, t: f32) -> f32 {
    b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)))
}

/// The last while of a stereo sound.
struct Ring {
    data: Vec<f32>,
    len: usize,
    w: usize,
}

impl Ring {
    fn new(len: usize) -> Ring {
        Ring { data: vec![0.0; len * 2], len, w: 0 }
    }
    fn push(&mut self, l: f32, r: f32) {
        self.data[self.w * 2] = l;
        self.data[self.w * 2 + 1] = r;
        self.w = (self.w + 1) % self.len;
    }
    /// The sound `lag` frames before the newest (at least 1).
    fn back(&self, lag: f32) -> [f32; 2] {
        let lag = lag.clamp(1.0, self.len as f32 - 4.0);
        let whole = lag.floor();
        let t = 1.0 - (lag - whole);
        let i = self.w + 2 * self.len - 1 - whole as usize;
        // Between the one a frame older and this.
        let at = |k: usize, c: usize| self.data[((i + k + self.len - 2) % self.len) * 2 + c];
        std::array::from_fn(|c| between(at(0, c), at(1, c), at(2, c), at(3, c), t))
    }
}
