// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The set: what a project is. Tracks, each with an instrument and a mixer strip, holding
//! clips of notes on a timeline measured in beats. Plain data: it saves as JSON
//! (docs/set-format.md), every edit is a new copy (so undo is a list of sets), and the audio
//! thread plays a shared, frozen copy.

use serde::{Deserialize, Serialize};
use std::sync::Arc;

use crate::instrument::Expression;

pub const FORMAT_VERSION: u32 = 3;

/// The most a track can be played early or late, in milliseconds.
pub const MOST_SHIFT: f32 = 100.0;

/// Where a new track that plays an instrument starts (dB): several together leave room, where at
/// full volume four are already too loud.
pub const ROOM: f32 = -6.0;

fn yes() -> bool {
    true
}
fn one() -> f64 {
    1.0
}

/// A note in a clip, in beats from the clip's start.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Note {
    pub key: u8,
    pub start: f64,
    pub length: f64,
    pub velocity: f32,
    /// How likely it plays each time round (0 .. 1).
    #[serde(default = "one_f32", skip_serializing_if = "is_one")]
    pub chance: f32,
    /// A grace hit just before it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flam: bool,
    /// How it was bent, pressed and slid while it sounded (MPE).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub touch: Option<Arc<Touch>>,
}

/// One note's own expression, over beats from its start.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Touch {
    /// Semitones
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bend: Vec<Point>,
    /// 0 .. 1, as slide is.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pressure: Vec<Point>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub slide: Vec<Point>,
}

impl Touch {
    pub fn of(&self, what: Expression) -> &Vec<Point> {
        match what {
            Expression::Bend => &self.bend,
            Expression::Pressure => &self.pressure,
            Expression::Slide => &self.slide,
        }
    }
    pub fn of_mut(&mut self, what: Expression) -> &mut Vec<Point> {
        match what {
            Expression::Bend => &mut self.bend,
            Expression::Pressure => &mut self.pressure,
            Expression::Slide => &mut self.slide,
        }
    }
}

/// What a keyboard moves beside its notes, for the whole track.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Ctl {
    /// The pitch wheel, -1 .. 1.
    Bend,
    /// Pressing on held keys, 0 .. 1, as controllers are.
    Pressure,
    Cc(u8),
}

impl Ctl {
    pub const WHEEL: Ctl = Ctl::Cc(1);
    /// Where it rests when nobody touches it.
    pub fn rest(self) -> f32 {
        match self {
            // Volume and expression pedals are open until they're moved, and a balance is in the middle.
            Ctl::Cc(7 | 11) => 1.0,
            Ctl::Cc(8 | 10) => 0.5,
            _ => 0.0,
        }
    }
    pub fn low(self) -> f32 {
        if self == Ctl::Bend { -1.0 } else { 0.0 }
    }
    pub fn name(self) -> String {
        match self {
            Ctl::Bend => "Pitch bend".into(),
            Ctl::Pressure => "Pressure".into(),
            Ctl::Cc(1) => "Mod wheel".into(),
            Ctl::Cc(7) => "Volume pedal".into(),
            Ctl::Cc(11) => "Expression pedal".into(),
            Ctl::Cc(n) => format!("Controller {n}"),
        }
    }
}

/// The part of a clip that repeats, in beats of what's in the clip.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Looped {
    pub start: f64,
    pub end: f64,
    /// Where it sets off from (before the start: what's there is played once).
    #[serde(default)]
    pub from: f64,
}

/// A stretch of what's in a clip, played through once: `from .. to` of it, `at` beats after the
/// clip starts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pass {
    pub at: f64,
    pub from: f64,
    pub to: f64,
    /// Which time round
    pub round: u32,
}

impl Clip {
    /// How much there is in it, in beats: what an editor shows.
    pub fn extent(&self) -> f64 {
        match &self.looped {
            Some(l) => l.end.max(l.from),
            None => self.length,
        }
    }

    /// Which of its takes plays, if it's still as it was recorded (however loud or faded it's been
    /// made since).
    pub fn playing(&self) -> Option<usize> {
        let from = |a: &Option<AudioPart>| a.as_ref().map(|a| (a.sound, (a.offset * 1e4).round() as i64));
        let same = |t: &Take| t.notes == self.notes && (t.audio.is_none() || from(&t.audio) == from(&self.audio));
        self.takes.iter().position(same)
    }

    /// Its passes that play some of `a .. b` (beats from the clip's start).
    pub fn passes(&self, a: f64, b: f64) -> impl Iterator<Item = Pass> + use<> {
        self.passes_for(self.length, a, b)
    }

    /// The same, if it lasted this long.
    pub fn passes_for(&self, length: f64, a: f64, b: f64) -> impl Iterator<Item = Pass> + use<> {
        let (length, looped) = (length, self.looped.filter(|l| l.end - l.start > 1e-3));
        let first = looped.map_or(length, |l| if l.from < l.end { l.end - l.from } else { length });
        let round = looped.map_or(length, |l| l.end - l.start);
        // The first that reaches `a`
        let k0 = if a < first { 0 } else { 1 + ((a - first) / round + 1e-9).floor() as u32 };
        (k0..).map_while(move |k| {
            let at = if k == 0 { 0.0 } else { first + (k - 1) as f64 * round };
            if at >= length - 1e-9 || at >= b || (k > 0 && looped.is_none()) {
                return None;
            }
            let from = match looped {
                Some(l) if k == 0 => l.from,
                Some(l) => l.start,
                None => 0.0,
            };
            let long = if k == 0 { first } else { round };
            Some(Pass { at, from, to: from + long.min(length - at), round: k })
        })
    }

    /// What's playing `rel` beats after its start, in beats of what's in it.
    pub fn content_at(&self, rel: f64) -> f64 {
        let length = if self.looped.is_some() { f64::INFINITY } else { self.length };
        match self.passes_for(length, rel, rel + 1e-9).next() {
            Some(p) if rel >= 0.0 => p.from + rel - p.at,
            _ => rel,
        }
    }

    /// The same clip with its repeats written out as notes.
    pub fn written_out(&self) -> Clip {
        let mut c = self.clone();
        if self.looped.is_none() || self.audio.is_some() {
            return c;
        }
        c.looped = None;
        c.notes.clear();
        c.moved.iter_mut().for_each(|m| m.points.clear());
        c.carries.iter_mut().for_each(|m| m.points.clear());
        for p in self.passes(0.0, self.length) {
            for n in self.notes.iter().filter(|n| n.start >= p.from - 1e-9 && n.start < p.to - 1e-9) {
                let start = p.at + n.start - p.from;
                c.notes.push(Note { start, length: n.length.min(p.to - n.start), ..n.clone() });
            }
            let moved = self.moved.iter().map(|m| &m.points).zip(c.moved.iter_mut().map(|m| &mut m.points));
            let carried = self.carries.iter().map(|m| &m.points).zip(c.carries.iter_mut().map(|m| &mut m.points));
            for (points, out) in moved.chain(carried) {
                let mut l = crate::edit::piece(points, p.from, p.to);
                // A jump back to the start is a jump, not a slope.
                let end = (p.to - p.from - 0.002).max(0.0);
                if let Some(value) = along(points, p.from + end) {
                    l.retain(|x| x.beat < end);
                    l.push(Point { beat: end, value, bend: 0.0 });
                }
                out.extend(l.into_iter().map(|x| Point { beat: x.beat + p.at, ..x }));
            }
        }
        c
    }
}

/// A control of the track that a clip moves while it plays: points over the clip's beats, from
/// the bottom of the control's range (0) to its top (1).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Carried {
    pub target: Target,
    /// Where it was when it was first drawn, and goes back to.
    pub rest: f32,
    #[serde(default)]
    pub points: Vec<Point>,
}

/// One of those, moving through a clip: points over the clip's beats.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Moved {
    pub ctl: Ctl,
    pub points: Vec<Point>,
}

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

impl Default for Note {
    fn default() -> Self {
        Note { key: 60, start: 0.0, length: 0.25, velocity: 0.8, chance: 1.0, flam: false, touch: None }
    }
}

fn one_f32() -> f32 {
    1.0
}
fn nothing(x: &f32) -> bool {
    *x == 0.0
}
fn is_one(x: &f32) -> bool {
    *x >= 1.0
}

/// Audio in a clip: a stretch of a sound in the set's pool.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AudioPart {
    /// The sound, by id in `Set::sounds`
    pub sound: u64,
    /// Where in the sound the clip starts, in seconds: the moment it plays from, whichever way it
    /// goes from there.
    #[serde(default)]
    pub offset: f64,
    #[serde(default)]
    pub gain: f32,
    /// Fades, in beats
    #[serde(default)]
    pub fade_in: f64,
    #[serde(default)]
    pub fade_out: f64,
    #[serde(default, rename = "backwards", skip_serializing_if = "std::ops::Not::not")]
    pub reverse: bool,
    /// In a song from before that: backwards, with the offset counted from the sound's end. Put
    /// right once how long the sound is is known (`Set::settle`).
    #[serde(default, rename = "reverse", skip_serializing_if = "std::ops::Not::not")]
    pub from_end: bool,
    /// How many semitones the song's been moved since this was sung to it, without it.
    #[serde(default, skip_serializing_if = "is_none_at_all")]
    pub behind: i32,
    /// Warp: the sound's own tempo. Played at the set's tempo, stretched (pitch kept). None:
    /// it plays at its own speed, whatever the tempo.
    #[serde(default)]
    pub warp: Option<f64>,
    /// Semitones, by resampling (with warp off) or on top of the stretch.
    #[serde(default)]
    pub transpose: f32,
    /// Moments of the sound pinned to beats, in order (with warp on).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pins: Vec<Pin>,
    /// How it's stretched
    #[serde(default, skip_serializing_if = "Stretch::is_any")]
    pub stretch: Stretch,
}

/// A moment in a sound (seconds) and the beat it falls on. Beats count along the sound, from
/// anywhere: a clip plays from the beat its offset falls on.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pin {
    pub at: f64,
    pub beat: f64,
}

/// How a recording is stretched to the song.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Stretch {
    /// Chords, whole songs, anything.
    #[default]
    Any,
    /// Drums: the hits are kept as they are.
    Beats,
    /// One voice, or one line.
    Voice,
    /// Faster is higher, like a tape.
    Tape,
}

impl Stretch {
    pub const ALL: [Stretch; 4] = [Stretch::Any, Stretch::Beats, Stretch::Voice, Stretch::Tape];
    fn is_any(&self) -> bool {
        *self == Stretch::Any
    }
}

impl std::fmt::Display for Stretch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Stretch::Any => "Anything",
            Stretch::Beats => "Drums",
            Stretch::Voice => "One voice or line",
            Stretch::Tape => "A tape",
        })
    }
}

/// A clip on a track: where it starts on the timeline and how long it lasts, in beats. Notes
/// for an instrument track, audio for an audio track.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    pub id: u64,
    pub name: String,
    pub start: f64,
    pub length: f64,
    #[serde(default)]
    pub notes: Vec<Note>,
    /// It goes round a part of itself, for as long as it lasts on the timeline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub looped: Option<Looped>,
    /// The pitch wheel and other controllers, moving with the notes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub moved: Vec<Moved>,
    /// Controls of the track that move with it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub carries: Vec<Carried>,
    /// The feel it's played with, by name (none: the song's swing).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub groove: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio: Option<AudioPart>,
    /// A colour of its own (else the track's).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<u8>,
    #[serde(default)]
    pub mute: bool,
    /// Takes recorded into it (going round a loop), to choose from or comp.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub takes: Vec<Take>,
    /// Wish that writes its notes (the body of a loop as long as the clip, `t` its cursor).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script: Option<String>,
}

/// One time round: what a clip held, kept to choose from later.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Take {
    pub name: String,
    #[serde(default)]
    pub notes: Vec<Note>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio: Option<AudioPart>,
}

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

/// What a track is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Plays notes through an instrument.
    #[default]
    Instrument,
    /// Plays audio clips
    Audio,
    /// A bus other tracks route into (a folder of tracks).
    Group,
    /// Takes sends
    Return,
    /// The set's output
    Master,
}

/// An effect on a track, in its chain.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Device {
    pub id: u64,
    /// What it is (see devices.rs: an engine effect by name, "limiter", "gate", ...)
    pub kind: String,
    /// Its values, by the device's own parameter order.
    pub params: Vec<f32>,
    #[serde(default = "yes")]
    pub on: bool,
    /// The track a compressor listens to, if not its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sidechain: Option<u64>,
    /// A plugin's saved state (base64).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    /// The recording of a room Convolution plays through (see rooms.rs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room: Option<String>,
    /// Which part it treats of the split before it in the chain (None: all of the sound, which
    /// ends the split).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<u8>,
    /// Its other settings, while two are being compared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub other: Option<Box<Other>>,
}

/// The settings an effect isn't using, of the two being compared. Where it is, whether it's on and
/// what it listens to are the same for both.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Other {
    /// Whether these are A, and what's heard is B.
    #[serde(default)]
    pub a: bool,
    pub params: Vec<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room: Option<String>,
}

impl Device {
    /// Hear its other settings, and put these by. With none yet, they begin as a copy of these.
    pub fn swap(&mut self) {
        let o = self.other.get_or_insert_with(|| {
            let (params, state, room) = (self.params.clone(), self.state.clone(), self.room.clone());
            Box::new(Other { a: false, params, state, room })
        });
        o.a = !o.a;
        std::mem::swap(&mut o.params, &mut self.params);
        std::mem::swap(&mut o.state, &mut self.state);
        std::mem::swap(&mut o.room, &mut self.room);
    }

    /// The recordings of rooms it plays through, in either of its settings.
    pub fn rooms(&self) -> impl Iterator<Item = &String> {
        self.room.iter().chain(self.other.iter().filter_map(|o| o.room.as_ref()))
    }
    pub fn rooms_mut(&mut self) -> impl Iterator<Item = &mut String> {
        self.room.iter_mut().chain(self.other.iter_mut().filter_map(|o| o.room.as_mut()))
    }

    /// Whether it's B that's heard.
    pub fn is_b(&self) -> bool {
        self.other.as_ref().is_some_and(|o| o.a)
    }

    /// The letter of the settings that are heard, and of the others.
    pub fn letters(&self) -> (&'static str, &'static str) {
        if self.is_b() { ("B", "A") } else { ("A", "B") }
    }
}

impl Device {
    /// Give Convolution a room, or none. The first is heard whole and as it was recorded, and without
    /// one the knobs that shape it go back to where they came: they mean other things to a plain reverb.
    pub fn set_room(&mut self, room: Option<String>) {
        if room.is_some() != self.room.is_some()
            && let Some(spec) = crate::devices::spec(&self.kind)
        {
            for (p, v) in spec.params.iter().zip(&mut self.params) {
                *v = match p.label.as_str() {
                    "Length" | "High cut" if room.is_some() => p.max,
                    "Low cut" if room.is_some() => p.min,
                    "Length" | "High cut" | "Low cut" => p.def,
                    _ => continue,
                };
            }
        }
        self.room = room;
    }
}

/// A send from a track to a return track.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Send {
    pub to: u64,
    /// DB
    pub level: f32,
    /// Before the track's volume and pan.
    #[serde(default)]
    pub pre: bool,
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub id: u64,
    pub name: String,
    /// An index into the palette.
    pub color: u8,
    #[serde(default)]
    pub kind: Kind,
    /// What plays it (instrument tracks).
    #[serde(default = "Instrument::kit")]
    pub instrument: Instrument,
    /// The name its sound was kept by (mine.rs), if it's one of the user's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mine: Option<String>,
    /// It plays what another track plays, as well as its own clips: a layer of that sound.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hears: Option<Hears>,
    /// The keyboard that plays it, whichever track's chosen, and that plays nothing else.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keyboard: Option<String>,
    /// What its notes go through first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub note_fx: Vec<crate::notefx::NoteFx>,
    #[serde(default)]
    pub devices: Vec<Device>,
    /// Decibels
    pub volume: f32,
    /// -1 .. 1
    pub pan: f32,
    pub mute: bool,
    pub solo: bool,
    /// Which end of the crossfader it's on: -1 its left, 1 its right, 0 neither.
    #[serde(default, skip_serializing_if = "no_side")]
    pub side: i8,
    /// Milliseconds it's played later than it's written, or earlier (below 0). A group's goes for
    /// all that's in it.
    #[serde(default, skip_serializing_if = "nothing")]
    pub shift: f32,
    /// Heard in the headphones, before its fader (where there are some set up).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cue: bool,
    /// Armed: plays and records what comes in (MIDI for instrument tracks, the input for audio).
    #[serde(default)]
    pub arm: bool,
    /// What an audio track records.
    #[serde(default, skip_serializing_if = "From::is_main")]
    pub from: From,
    #[serde(default)]
    pub sends: Vec<Send>,
    /// The group track it plays into (None: the master).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<u64>,
    pub clips: Vec<Clip>,
    /// Clips in the grid, to launch: one for a scene at most.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub slots: Vec<Slot>,
    #[serde(default)]
    pub automation: Vec<Lane>,
    /// A group folded shut in the arrangement.
    #[serde(default)]
    pub folded: bool,
    /// (a group) an edit to a clip in it is made to the ones alongside too.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub together: bool,
    /// LFOs and envelopes moving its controls.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mods: Vec<Modulator>,
}

fn no_side(s: &i8) -> bool {
    *s == 0
}

impl Track {
    /// The files of one's own it plays: its sound's, and its effects' rooms.
    pub fn files(&self) -> Vec<&String> {
        let sound = if self.kind == Kind::Instrument { self.instrument.files() } else { vec![] };
        sound.into_iter().chain(self.devices.iter().flat_map(|d| d.rooms())).collect()
    }
    pub fn files_mut(&mut self) -> Vec<&mut String> {
        let sound = if self.kind == Kind::Instrument { self.instrument.files_mut() } else { vec![] };
        sound.into_iter().chain(self.devices.iter_mut().flat_map(|d| d.rooms_mut())).collect()
    }
    /// Where its first clip begins and its last one ends.
    pub fn span(&self) -> Option<(f64, f64)> {
        let begins = self.clips.iter().map(|c| c.start).min_by(f64::total_cmp)?;
        let ends = self.clips.iter().map(|c| c.start + c.length).max_by(f64::total_cmp)?;
        Some((begins, ends))
    }

    /// How much of it the crossfader lets through. In the middle, all of both sides.
    pub fn crossed(&self, at: f32) -> f32 {
        (1.0 + at.clamp(-1.0, 1.0) * self.side as f32).clamp(0.0, 1.0)
    }
    /// What its sound is called: the name it was kept by, or what it is.
    pub fn sound(&self) -> String {
        match &self.mine {
            Some(n) => format!("{}{n}", crate::mine::MINE),
            None => self.instrument.label(),
        }
    }
    pub fn new(id: u64, name: &str, kind: Kind, instrument: Instrument, color: u8) -> Track {
        Track {
            id,
            name: name.into(),
            color,
            kind,
            instrument,
            mine: None,
            hears: None,
            keyboard: None,
            note_fx: Vec::new(),
            devices: Vec::new(),
            volume: 0.0,
            pan: 0.0,
            mute: false,
            solo: false,
            side: 0,
            shift: 0.0,
            cue: false,
            arm: false,
            from: From::Main,
            sends: Vec::new(),
            output: None,
            clips: Vec::new(),
            slots: Vec::new(),
            automation: Vec::new(),
            mods: Vec::new(),
            folded: false,
            together: false,
        }
    }
    /// The synth's effects are in another order: what's drawn or moved for them goes along, and
    /// what was for one that's gone goes too.
    pub fn effects_carried(&mut self, order: &[usize]) {
        let keep = |t: &mut Target| match t {
            Target::Instrument { id } => match crate::studio::effects::carried(id, order) {
                Some(new) => {
                    *id = new;
                    true
                }
                None => false,
            },
            _ => true,
        };
        self.automation.retain_mut(|l| keep(&mut l.target));
        self.mods.iter_mut().for_each(|m| m.routes.retain_mut(|r| keep(&mut r.target)));
        let clips = self.clips.iter_mut().chain(self.slots.iter_mut().map(|s| &mut s.clip));
        clips.for_each(|c| c.carries.retain_mut(|l| keep(&mut l.target)));
    }
    pub fn lane(&self, t: &Target) -> Option<&Lane> {
        self.automation.iter().find(|l| &l.target == t)
    }
    pub fn lane_mut(&mut self, t: &Target) -> &mut Lane {
        if let Some(i) = self.automation.iter().position(|l| &l.target == t) {
            return &mut self.automation[i];
        }
        self.automation.push(Lane { target: t.clone(), points: vec![], on: true });
        self.automation.last_mut().unwrap()
    }
    /// Whether it can be played early or late: what's shared, and the song itself, can't.
    pub fn can_shift(&self) -> bool {
        matches!(self.kind, Kind::Instrument | Kind::Audio | Kind::Group)
    }
    /// How loud a new one of its kind is.
    pub fn usual_volume(&self) -> f32 {
        if self.kind == Kind::Instrument { ROOM } else { 0.0 }
    }
    pub fn plays_notes(&self) -> bool {
        self.kind == Kind::Instrument
    }
}

/// A tempo from a beat on (the set's tempo before the first).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TempoChange {
    pub beat: f64,
    pub bpm: f64,
    /// The tempo gets there little by little from the change before (or the start).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub smooth: bool,
}

/// A time signature from a bar on (counted from 0).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct MeterChange {
    pub bar: u32,
    pub num: u32,
    pub den: u32,
}

/// A film to make music to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Film {
    /// Its file, from the project's folder or whole.
    pub path: String,
    /// The beat it begins on.
    pub start: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Marker {
    pub beat: f64,
    pub name: String,
}

/// A sound in the set's pool: a file, read once and shared by every clip that plays it.
/// What an audio track records.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum From {
    /// The microphone, or a sound card's first two inputs.
    #[default]
    Main,
    /// One input of a sound card (from 0), in the middle.
    One(u16),
    /// That one and the next, left and right.
    Pair(u16),
    /// What another track plays, effects and all.
    Track(u64),
    /// One of the other outputs of another track's plugin (from 0): always heard, armed or not.
    Out(u64, u8),
    /// What somebody on the network shares: which of the set's `network`
    Net(u8),
}

impl From {
    fn is_main(&self) -> bool {
        *self == From::Main
    }
    /// It comes by the sound card.
    pub fn of_card(&self) -> bool {
        matches!(self, From::Main | From::One(_) | From::Pair(_))
    }
}

/// A sound shared over the network, by the names it has there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shared {
    pub what: String,
    pub who: String,
}

/// Another track's notes, or some of them.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hears {
    pub track: u64,
    /// The lowest and highest keys it plays.
    pub low: u8,
    pub high: u8,
    /// How hard they have to be, 0 .. 1.
    pub soft: f32,
    pub hard: f32,
    /// Semitones, from what's played there to what's played here.
    #[serde(default)]
    pub transpose: i8,
    /// The other track leaves those keys to this one.
    #[serde(default)]
    pub instead: bool,
    /// Not the notes it plays, but the ones its plugins make.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub made: bool,
}

impl Hears {
    pub fn all_of(track: u64) -> Hears {
        Hears { track, low: 0, high: 127, soft: 0.0, hard: 1.0, transpose: 0, instead: false, made: false }
    }
}

/// A row of the clip grid.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Scene {
    pub id: u64,
    pub name: String,
}

fn is_none_at_all(n: &i32) -> bool {
    *n == 0
}

/// A clip in the grid (its `start` means nothing).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Slot {
    pub scene: u64,
    pub clip: Clip,
    #[serde(default, skip_serializing_if = "Launching::is_plain")]
    pub launch: Launching,
}

/// How a clip in the grid starts and what comes after it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Launching {
    /// When, if not as the whole grid does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait: Option<Wait>,
    #[serde(default)]
    pub how: How,
    /// Go on from where the track's last clip had got to, rather than from the start.
    #[serde(default)]
    pub carry_on: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub then: Option<Then>,
}

impl Launching {
    fn is_plain(&self) -> bool {
        *self == Launching::default()
    }
}

/// When something launched starts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Wait {
    Now,
    /// At the next of these: a fraction of a bar's beats, or 1.
    Beats(f64),
    #[default]
    Bar,
    /// At the next bar that's a multiple of these.
    Bars(u32),
}

impl Wait {
    pub const ALL: [Wait; 7] =
        [Wait::Now, Wait::Beats(0.25), Wait::Beats(1.0), Wait::Bar, Wait::Bars(2), Wait::Bars(4), Wait::Bars(8)];
}

impl std::fmt::Display for Wait {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Wait::Now => f.write_str("Right away"),
            Wait::Beats(b) if *b < 1.0 => f.write_str("Next 1/16"),
            Wait::Beats(_) => f.write_str("Next beat"),
            Wait::Bar => f.write_str("Next bar"),
            Wait::Bars(n) => write!(f, "Every {n} bars"),
        }
    }
}

/// What pressing a clip does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum How {
    /// Starts it, or starts it over.
    #[default]
    Start,
    /// Plays while it's held.
    Hold,
    /// Starts it, then stops it.
    Toggle,
    /// Starts it over and over while it's held.
    Stutter,
}

impl How {
    pub const ALL: [How; 4] = [How::Start, How::Hold, How::Toggle, How::Stutter];
}

impl std::fmt::Display for How {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            How::Start => "Starts it",
            How::Hold => "Plays while held",
            How::Toggle => "Starts, then stops",
            How::Stutter => "Stutters while held",
        })
    }
}

/// What happens by itself after a clip in the grid has played for a while.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Then {
    /// Beats after it starts.
    pub after: f64,
    pub go: Go,
    /// How often it does, 0 .. 1 (else it plays on).
    #[serde(default = "one_f32")]
    pub chance: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Go {
    Next,
    Previous,
    First,
    Random,
    Again,
    Stop,
}

impl Go {
    pub const ALL: [Go; 6] = [Go::Next, Go::Previous, Go::First, Go::Random, Go::Again, Go::Stop];
}

impl std::fmt::Display for Go {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Go::Next => "the next one",
            Go::Previous => "the one before",
            Go::First => "the first",
            Go::Random => "any other",
            Go::Again => "it starts over",
            Go::Stop => "it stops",
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sound {
    pub id: u64,
    pub name: String,
    /// Where it lives (relative to the set's folder when it's under it).
    pub path: String,
}

impl Sound {
    /// Whether it was recorded here, by the name its file was given (its track, and when): what's been
    /// brought in is for playing with. (Asked while playing, so nothing's made to find out.)
    pub fn recorded_here(&self) -> bool {
        let file = self.path.rsplit(['/', '\\']).next().unwrap_or_default();
        let stem = file.rsplit_once('.').map_or(file, |f| f.0);
        self.name.ends_with(" take") && stem.split('-').any(|p| p.len() >= 10 && p.bytes().all(|b| b.is_ascii_digit()))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Set {
    pub version: u32,
    pub name: String,
    pub tempo: f64,
    /// Beats per bar before any meter change (the beat is a quarter note).
    pub beats_per_bar: u32,
    #[serde(default)]
    pub tempo_changes: Vec<TempoChange>,
    #[serde(default)]
    pub meters: Vec<MeterChange>,
    #[serde(default)]
    pub markers: Vec<Marker>,
    /// How far the off-beat sixteenths of MIDI clips are pushed late: 0 straight, 1 a triplet feel.
    #[serde(default)]
    pub swing: f32,
    /// The loop, in beats, and whether it's on.
    pub loop_start: f64,
    pub loop_end: f64,
    pub looping: bool,
    pub metronome: bool,
    /// Bars counted in before recording starts.
    #[serde(default)]
    pub count_in: u32,
    /// Record only between the punch points (the loop's).
    #[serde(default)]
    pub punch: bool,
    pub tracks: Vec<Track>,
    /// The clip grid's rows.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scenes: Vec<Scene>,
    /// When what's launched there starts.
    #[serde(default)]
    pub wait: Wait,
    /// The crossfader: -1 only the tracks on its left are heard, 1 only those on its right.
    #[serde(default, skip_serializing_if = "at_rest")]
    pub crossfade: f32,
    #[serde(default = "Set::default_master")]
    pub master: Track,
    #[serde(default)]
    pub sounds: Vec<Sound>,
    /// The next id for anything with one.
    pub next_id: u64,
    /// The grid edits snap to, in beats (0: off).
    #[serde(default = "one")]
    pub snap: f64,
    /// The set's Wish script.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub script: String,
    /// Mixes kept to go back to, or launch on the bar.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub snapshots: Vec<Snapshot>,
    /// Feels taken from clips and recordings.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub grooves: Vec<crate::groove::Groove>,
    /// What its keys are tuned to (none: twelve equal steps).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tuning: Option<crate::tuning::Tuning>,
    /// A film the song's for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub film: Option<Film>,
    /// Sounds others share that its tracks record.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub network: Vec<Shared>,
    /// Controller knobs and faders, learned onto controls.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mappings: Vec<Mapping>,
}

/// A controller's CC moving a control.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mapping {
    /// 1 .. 16
    pub channel: u8,
    pub cc: u8,
    pub track: u64,
    pub target: Target,
}

/// A mix, kept: every track's fader, pan, mute, sends and devices.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    pub name: String,
    pub tracks: Vec<SnapTrack>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SnapTrack {
    pub id: u64,
    pub volume: f32,
    pub pan: f32,
    pub mute: bool,
    /// Each send's return and level.
    pub sends: Vec<(u64, f32)>,
    /// Each device: on, and its values.
    pub devices: Vec<(u64, bool, Vec<f32>)>,
}

fn at_rest(v: &f32) -> bool {
    *v == 0.0
}

impl Default for Set {
    fn default() -> Self {
        Set {
            version: FORMAT_VERSION,
            name: "Untitled".into(),
            tempo: 120.0,
            beats_per_bar: 4,
            tempo_changes: Vec::new(),
            meters: Vec::new(),
            markers: Vec::new(),
            swing: 0.0,
            loop_start: 0.0,
            loop_end: 16.0,
            looping: true,
            metronome: false,
            count_in: 0,
            punch: false,
            tracks: Vec::new(),
            scenes: Vec::new(),
            wait: Wait::Bar,
            crossfade: 0.0,
            master: Set::default_master(),
            sounds: Vec::new(),
            next_id: 1,
            snap: 1.0,
            script: String::new(),
            snapshots: Vec::new(),
            grooves: Vec::new(),
            tuning: None,
            film: None,
            network: vec![],
            mappings: Vec::new(),
        }
    }
}

/// The master's id: no other track has it (ids start at 1).
pub const MASTER: u64 = 0;

impl Set {
    fn default_master() -> Track {
        let mut m = Track::new(MASTER, "Master", Kind::Master, Instrument::kit(), 0);
        m.clips.clear();
        m
    }

    /// Every track, the master last.
    pub fn all_tracks(&self) -> impl Iterator<Item = &Track> {
        self.tracks.iter().chain(std::iter::once(&self.master))
    }

    pub fn all_tracks_mut(&mut self) -> impl Iterator<Item = &mut Track> {
        self.tracks.iter_mut().chain(std::iter::once(&mut self.master))
    }

    pub fn new_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn track(&self, id: u64) -> Option<&Track> {
        if id == MASTER {
            return Some(&self.master);
        }
        self.tracks.iter().find(|t| t.id == id)
    }

    pub fn track_mut(&mut self, id: u64) -> Option<&mut Track> {
        if id == MASTER {
            return Some(&mut self.master);
        }
        self.tracks.iter_mut().find(|t| t.id == id)
    }

    /// A device anywhere in the set, and its track.
    pub fn device(&self, id: u64) -> Option<(&Track, &Device)> {
        self.all_tracks().find_map(|t| t.devices.iter().find(|d| d.id == id).map(|d| (t, d)))
    }

    pub fn device_mut(&mut self, id: u64) -> Option<&mut Device> {
        self.tracks
            .iter_mut()
            .chain(std::iter::once(&mut self.master))
            .find_map(|t| t.devices.iter_mut().find(|d| d.id == id))
    }

    pub fn sound(&self, id: u64) -> Option<&Sound> {
        self.sounds.iter().find(|s| s.id == id)
    }

    /// The tracks inside a group (directly).
    pub fn children(&self, group: u64) -> impl Iterator<Item = &Track> {
        self.tracks.iter().filter(move |t| t.output == Some(group))
    }

    /// A track, the group it's in, the one that's in, and so on.
    pub fn up_from(&self, id: u64) -> impl Iterator<Item = &Track> {
        std::iter::successors(self.track(id), |t| t.output.and_then(|g| self.track(g))).take(64)
    }

    /// Whether a track is muted: itself, a group it's in, or the track it's a layer of.
    pub fn muted(&self, id: u64) -> bool {
        // A layer's silent with what it plays along with.
        let of = self.source(id).filter(|_| !self.track(id).is_some_and(|t| t.hears.is_some_and(|h| h.made)));
        self.up_from(id).any(|t| t.mute) || of.is_some_and(|s| s.mute)
    }

    /// Whether it's turned all the way down, the same way.
    pub fn turned_down(&self, id: u64) -> bool {
        self.up_from(id).any(|t| t.volume <= -59.5)
    }

    /// How deep in groups a track sits (0: plays into the master).
    pub fn depth(&self, id: u64) -> usize {
        if self.track(id).is_some_and(|t| t.kind == Kind::Return) {
            return 0;
        }
        let mut d = self.source(id).is_some() as usize;
        let mut at = self.track(id).and_then(|t| t.output);
        while let Some(g) = at {
            d += 1;
            if d > 64 {
                break;
            }
            at = self.track(g).and_then(|t| t.output);
        }
        d
    }

    /// The track a layer plays along with.
    pub fn source(&self, id: u64) -> Option<&Track> {
        let from = self.track(self.track(id)?.hears?.track)?;
        // One step only: a layer of a layer would be a riddle.
        (from.id != id && from.hears.is_none() && from.kind == Kind::Instrument).then_some(from)
    }

    /// The layers of a track.
    pub fn layers(&self, id: u64) -> impl Iterator<Item = &Track> {
        self.tracks.iter().filter(move |t| self.source(t.id).is_some_and(|s| s.id == id))
    }

    /// Add a layer to a track, right under it: a track that plays along.
    pub fn add_layer(&mut self, of: u64, name: &str, instrument: Instrument, hears: Hears) -> Option<u64> {
        let i = self.tracks.iter().position(|t| t.id == of)?;
        let at = i + 1 + self.layers(of).count();
        let id = self.add_track(name, instrument);
        // It isn't the last, if there are shared effects.
        let new = self.tracks.iter().position(|t| t.id == id)?;
        let mut t = self.tracks.remove(new);
        t.hears = Some(hears);
        t.output = self.tracks[i].output;
        t.volume = self.tracks[i].volume;
        self.tracks.insert(at.min(self.tracks.len()), t);
        Some(id)
    }

    /// Add a track for one of the other outputs of a track's plugin, under it and those it has.
    pub fn add_out(&mut self, of: u64, k: u8, name: &str) -> Option<u64> {
        let of_it = |t: &Track| matches!(t.from, From::Out(x, _) if x == of);
        if self.tracks.iter().any(|t| t.from == From::Out(of, k)) {
            return None;
        }
        let i = self.tracks.iter().position(|t| t.id == of)?;
        let at = self.tracks.iter().rposition(of_it).unwrap_or(i).max(i) + 1;
        let id = self.add_track_of(name, Kind::Audio, Instrument::kit());
        let was = self.tracks.iter().position(|t| t.id == id)?;
        let mut t = self.tracks.remove(was);
        t.from = From::Out(of, k);
        (t.output, t.color) = (self.tracks[i].output, self.tracks[i].color);
        self.tracks.insert(at.min(self.tracks.len()), t);
        Some(id)
    }

    /// The track another's sound or notes come out of, within the same block: the one whose
    /// plugin it's an output of, or whose plugins make its notes.
    pub fn behind(&self, t: &Track) -> Option<u64> {
        match (t.kind, t.from, t.hears) {
            (Kind::Audio, From::Out(of, _), _) => {
                self.track(of).filter(|x| x.kind == Kind::Instrument && x.id != t.id).map(|x| x.id)
            }
            (Kind::Instrument, _, Some(h)) if h.made => self.source(t.id).map(|s| s.id),
            _ => None,
        }
    }

    /// Whether a group is folded shut above this track (it's hidden in the arrangement).
    pub fn hidden(&self, id: u64) -> bool {
        // A shared effect has its own place, under the rest, whatever it goes to.
        if self.track(id).is_some_and(|t| t.kind == Kind::Return) {
            return false;
        }
        let mut at = self.track(id).and_then(|t| t.output);
        let mut n = 0;
        while let Some(g) = at {
            let Some(t) = self.track(g) else { return false };
            if t.folded {
                return true;
            }
            at = t.output;
            n += 1;
            if n > 64 {
                break;
            }
        }
        false
    }

    /// The clip with this id, and the track it's on.
    pub fn clip(&self, id: u64) -> Option<(&Track, &Clip)> {
        self.tracks
            .iter()
            .find_map(|t| t.clips.iter().chain(t.slots.iter().map(|s| &s.clip)).find(|c| c.id == id).map(|c| (t, c)))
    }

    pub fn clip_mut(&mut self, id: u64) -> Option<&mut Clip> {
        self.tracks
            .iter_mut()
            .find_map(|t| t.clips.iter_mut().chain(t.slots.iter_mut().map(|s| &mut s.clip)).find(|c| c.id == id))
    }

    /// The grid's slot with this clip, and its track.
    pub fn slot(&self, clip: u64) -> Option<(&Track, &Slot)> {
        self.tracks.iter().find_map(|t| t.slots.iter().find(|s| s.clip.id == clip).map(|s| (t, s)))
    }

    pub fn slot_mut(&mut self, clip: u64) -> Option<&mut Slot> {
        self.tracks.iter_mut().find_map(|t| t.slots.iter_mut().find(|s| s.clip.id == clip))
    }

    /// Where in the grid's rows a scene is.
    pub fn scene_at(&self, scene: u64) -> Option<usize> {
        self.scenes.iter().position(|s| s.id == scene)
    }

    /// Another row for the grid.
    pub fn add_scene(&mut self) -> u64 {
        let id = self.new_id();
        let n = self.scenes.len() + 1;
        self.scenes.push(Scene { id, name: format!("Scene {n}") });
        id
    }

    /// Put a clip in the grid, in place of what's there.
    pub fn put_in_slot(&mut self, track: u64, scene: u64, clip: Clip) {
        if let Some(t) = self.track_mut(track) {
            t.slots.retain(|s| s.scene != scene);
            t.slots.push(Slot { scene, clip, launch: Launching::default() });
        }
    }

    /// The line of the timeline's grid nearest a beat (the beat itself, if it's off).
    pub fn near(&self, beat: f64) -> f64 {
        if self.snap <= 0.0 { beat } else { (beat / self.snap).round() * self.snap }
    }

    /// How late a track's heard in all, in milliseconds: by its own, and those of the groups it's in.
    pub fn shift_of(&self, id: u64) -> f32 {
        let mut all = 0.0;
        let mut at = self.track(id);
        for _ in 0..64 {
            let Some(t) = at else { break };
            all += if t.can_shift() { t.shift } else { 0.0 };
            at = t.output.and_then(|g| self.track(g));
        }
        all.clamp(-2.0 * MOST_SHIFT, 2.0 * MOST_SHIFT)
    }

    /// The mix as it is now.
    pub fn snapshot(&self, name: &str) -> Snapshot {
        Snapshot {
            name: name.into(),
            tracks: self
                .all_tracks()
                .map(|t| SnapTrack {
                    id: t.id,
                    volume: t.volume,
                    pan: t.pan,
                    mute: t.mute,
                    sends: t.sends.iter().map(|s| (s.to, s.level)).collect(),
                    devices: t.devices.iter().map(|d| (d.id, d.on, d.params.clone())).collect(),
                })
                .collect(),
        }
    }

    /// Back to a kept mix (tracks and devices made since are left as they are).
    pub fn recall(&mut self, snap: &Snapshot) {
        for st in &snap.tracks {
            let t = if st.id == MASTER { Some(&mut self.master) } else { self.track_mut(st.id) };
            let Some(t) = t else { continue };
            t.volume = st.volume;
            t.pan = st.pan;
            t.mute = st.mute;
            for (to, level) in &st.sends {
                if let Some(s) = t.sends.iter_mut().find(|s| s.to == *to) {
                    s.level = *level;
                }
            }
            for (id, on, params) in &st.devices {
                if let Some(d) = t.devices.iter_mut().find(|d| d.id == *id) {
                    d.on = *on;
                    if d.params.len() == params.len() {
                        d.params.clone_from(params);
                    }
                }
            }
        }
    }

    pub fn add_track(&mut self, name: &str, instrument: Instrument) -> u64 {
        self.add_track_of(name, Kind::Instrument, instrument)
    }

    pub fn add_track_of(&mut self, name: &str, kind: Kind, instrument: Instrument) -> u64 {
        let id = self.new_id();
        let color = (self.tracks.len() % 6) as u8;
        let t = Track::new(id, name, kind, instrument, color);
        // Returns stay at the bottom, the rest above them.
        let at = if kind == Kind::Return {
            self.tracks.len()
        } else {
            self.tracks.iter().position(|t| t.kind == Kind::Return).unwrap_or(self.tracks.len())
        };
        self.tracks.insert(at, t);
        id
    }

    pub fn add_device(&mut self, track: u64, kind: &str) -> Option<u64> {
        let spec = crate::devices::spec(kind)?;
        let id = self.new_id();
        let t = self.track_mut(track)?;
        let mut params = spec.defaults();
        // Where it's shared, each track says how much of it it wants: there's more there to have.
        if t.kind == Kind::Return
            && spec.family == "Space"
            && let Some(mix) = spec.params.iter().position(|p| p.label == "Mix")
        {
            params[mix] = params[mix].max(0.3);
        }
        t.devices.push(Device {
            id,
            kind: kind.into(),
            params,
            on: true,
            sidechain: None,
            state: None,
            room: None,
            part: None,
            other: None,
        });
        Some(id)
    }

    /// A new track for an instrument, that leaves room for others.
    pub fn add_player(&mut self, name: &str, inst: Instrument) -> u64 {
        let id = self.add_track_of(name, Kind::Instrument, inst);
        if let Some(t) = self.track_mut(id) {
            t.volume = ROOM;
        }
        id
    }

    /// An effect at the end of one part of a split.
    pub fn add_device_to(&mut self, split: u64, part: u8, kind: &str) -> Option<u64> {
        let spec = crate::devices::spec(kind).filter(|_| kind != "split")?;
        let id = self.new_id();
        let t = self.tracks.iter_mut().chain(std::iter::once(&mut self.master));
        let devs = &mut t.into_iter().find(|t| t.devices.iter().any(|d| d.id == split))?.devices;
        let from = devs.iter().position(|d| d.id == split)? + 1;
        let to = from + devs[from..].iter().take_while(|d| d.part.is_some()).count();
        let at = devs[from..to].iter().rposition(|d| d.part == Some(part)).map_or(to, |i| from + i + 1);
        devs.insert(
            at,
            Device {
                id,
                kind: kind.into(),
                params: spec.defaults(),
                on: true,
                sidechain: None,
                state: None,
                room: None,
                part: Some(part),
                other: None,
            },
        );
        Some(id)
    }

    pub fn add_clip(&mut self, track: u64, start: f64, length: f64) -> Option<u64> {
        let id = self.new_id();
        let n = self.track(track)?.clips.len() + 1;
        let t = self.track_mut(track)?;
        t.clips.push(Clip {
            id,
            name: format!("{} {n}", t.name),
            start,
            length,
            notes: Vec::new(),
            looped: None,
            moved: Vec::new(),
            carries: Vec::new(),
            groove: None,
            audio: None,
            color: None,
            mute: false,
            takes: Vec::new(),
            script: None,
        });
        Some(id)
    }

    /// The end of the last clip, in beats (at least one bar).
    pub fn length(&self) -> f64 {
        self.tracks
            .iter()
            .flat_map(|t| t.clips.iter().map(|c| c.start + c.length))
            .fold(self.beats_per_bar as f64, f64::max)
    }

    /// Seconds from the start to `beats`, through the tempo changes.
    pub fn seconds(&self, beats: f64) -> f64 {
        crate::time::seconds(self, beats)
    }

    /// What's written is sure to open again: JSON has no way to write a number that isn't one.
    pub fn to_json(&self) -> String {
        let mut sure = self.clone();
        crate::mend::mend(&mut sure);
        serde_json::to_string_pretty(&sure).expect("a set always serializes")
    }

    /// Backwards clips from older songs, brought up to date, given how long sounds are in seconds.
    pub fn settle(&mut self, long: impl Fn(u64) -> Option<f64>) {
        fn all(s: &mut Set) -> impl Iterator<Item = &mut Clip> {
            s.tracks.iter_mut().flat_map(|t| t.clips.iter_mut().chain(t.slots.iter_mut().map(|s| &mut s.clip)))
        }
        let old = |c: &Clip| c.audio.as_ref().is_some_and(|p| p.from_end);
        if !all(self).any(|c| old(c)) {
            return;
        }
        let was = self.clone();
        for c in all(self).filter(|c| old(c)) {
            let now = c.clone();
            let Some(p) = c.audio.as_mut() else { continue };
            let Some(total) = long(p.sound) else { continue };
            (p.from_end, p.reverse, p.offset) = (false, true, total - p.offset);
            // Its takes were kept the way they were sung.
            let used = p.offset - crate::stretch::sound_at(&was, &now, p, now.extent());
            for t in c.takes.iter_mut().filter_map(|t| t.audio.as_mut()).filter(|t| !t.reverse) {
                (t.reverse, t.offset) = (true, t.offset + used);
            }
        }
    }

    /// A set from JSON: newer sets than this build reads are refused, not misread; older ones
    /// come up to date.
    pub fn from_json(text: &str) -> Result<Set, String> {
        let v: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let version = v.get("version").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
        if version > FORMAT_VERSION {
            return Err(format!("this set is format {version}, newer than this Prismo reads ({FORMAT_VERSION})"));
        }
        let mut set: Set = serde_json::from_value(v).map_err(|e| e.to_string())?;
        if version < 3 {
            // The built-in sounds were made as loud as each other: a song from before keeps its own.
            set.tracks.iter_mut().for_each(|t| crate::sounds::as_loud_as_before(&mut t.instrument));
        }
        set.version = FORMAT_VERSION;
        set.master.id = MASTER;
        set.master.kind = Kind::Master;
        crate::mend::mend(&mut set);
        crate::edit::tidy(&mut set);
        Ok(set)
    }

    /// The demo set a new Prismo opens with: four bars of a pad, a bass line, a beat and keys.
    pub fn demo() -> Set {
        let mut s = Set { name: "First light".into(), tempo: 112.0, loop_end: 16.0, ..Set::default() };
        let pad = s.add_track("Pad", Instrument::prism(Some("Glass pad")));
        let bass = s.add_track("Bass", Instrument::prism(Some("Reese")));
        let drums = s.add_track("Drums", Instrument::kit());
        let keys = s.add_track("Keys", Instrument::sampler("Keys"));
        for (t, db) in s.tracks.iter_mut().zip([-7.0, -13.0, -5.0, -6.0]) {
            t.volume = db;
        }
        let chords: [[u8; 3]; 4] = [[57, 60, 64], [53, 57, 60], [55, 59, 62], [52, 55, 59]];
        let c = s.add_clip(pad, 0.0, 16.0).unwrap();
        let clip = s.clip_mut(c).unwrap();
        clip.name = "Chords".into();
        for (bar, chord) in chords.iter().enumerate() {
            for &k in chord {
                clip.notes.push(Note {
                    key: k,
                    start: bar as f64 * 4.0,
                    length: 3.75,
                    velocity: 0.7,
                    ..Default::default()
                });
            }
        }
        let c = s.add_clip(bass, 0.0, 16.0).unwrap();
        let clip = s.clip_mut(c).unwrap();
        clip.name = "Line".into();
        for (bar, root) in [45u8, 41, 43, 40].iter().enumerate() {
            for (k, off) in [(0u8, 0.0), (0, 1.5), (12, 2.5), (0, 3.0)] {
                clip.notes.push(Note {
                    key: root + k,
                    start: bar as f64 * 4.0 + off,
                    length: 0.45,
                    velocity: 0.8,
                    ..Default::default()
                });
            }
        }
        let c = s.add_clip(drums, 0.0, 16.0).unwrap();
        let clip = s.clip_mut(c).unwrap();
        clip.name = "Beat".into();
        for bar in 0..4 {
            let b = bar as f64 * 4.0;
            for k in [0.0, 2.5] {
                clip.notes.push(Note { key: 36, start: b + k, length: 0.25, velocity: 1.0, ..Default::default() });
            }
            for k in [1.0, 3.0] {
                clip.notes.push(Note { key: 38, start: b + k, length: 0.25, velocity: 0.9, ..Default::default() });
            }
            for i in 0..8 {
                clip.notes.push(Note {
                    key: 40,
                    start: b + i as f64 * 0.5,
                    length: 0.2,
                    velocity: if i % 2 == 0 { 0.6 } else { 0.4 },
                    ..Default::default()
                });
            }
        }
        let c = s.add_clip(keys, 8.0, 8.0).unwrap();
        let clip = s.clip_mut(c).unwrap();
        clip.name = "Melody".into();
        for (i, k) in [69u8, 72, 76, 74, 72, 71, 69, 67].iter().enumerate() {
            clip.notes.push(Note { key: *k, start: i as f64, length: 0.9, velocity: 0.75, ..Default::default() });
        }
        s
    }
}

/// What's different between a song and how it was, as you'd say it: a clip that's been added and the track it's on,
/// or the tracks that have changed. Nothing, if it's the song itself or most of what's in it.
pub fn changed(was: &Set, is: &Set) -> String {
    fn all(s: &Set) -> Vec<&Track> {
        s.tracks.iter().chain(std::iter::once(&s.master)).collect()
    }
    fn clips(t: &Track) -> impl Iterator<Item = &Clip> {
        t.clips.iter().chain(t.slots.iter().map(|s| &s.clip))
    }
    let (a, b) = (all(was), all(is));
    let before = |t: &Track| a.iter().find(|x| x.id == t.id).copied();
    // Those that are there still, then those that aren't.
    let now = b.iter().filter(|t| before(t) != Some(**t));
    let gone = a.iter().filter(|t| !b.iter().any(|x| x.id == t.id));
    let of: Vec<&&Track> = now.chain(gone).collect();
    match of[..] {
        [one] => {
            let had = |c: &Clip| before(one).is_some_and(|t| clips(t).any(|h| h.id == c.id));
            let new: Vec<&Clip> = clips(one).filter(|c| !had(c)).collect();
            match new[..] {
                [c] if !c.name.is_empty() && !one.name.starts_with(&c.name) => format!("{} on {}", c.name, one.name),
                _ => one.name.clone(),
            }
        }
        [one, two] => format!("{} and {}", one.name, two.name),
        _ => String::new(),
    }
}

/// Undo and redo: every edit pushes the set as it was.
#[derive(Default)]
pub struct History {
    undo: Vec<Set>,
    redo: Vec<Set>,
    /// What each step did, beside `undo` and `redo`
    undo_names: Vec<String>,
    redo_names: Vec<String>,
    /// And what to: a track, or a clip on one.
    undo_to: Vec<String>,
    redo_to: Vec<String>,
    /// For a step that put another song in this one's place, the file of the one on its other side.
    undo_files: Vec<Option<File>>,
    redo_files: Vec<Option<File>>,
}

/// Where a song's kept, if it's been saved.
type File = Option<std::path::PathBuf>;

fn swap(step: Option<&mut Option<File>>, file: &mut File) -> bool {
    let Some(Some(other)) = step else { return false };
    std::mem::swap(other, file);
    true
}

impl History {
    pub fn push(&mut self, before: Set) {
        self.push_named(before, String::new(), String::new());
    }
    /// `to`: what it was done to, as `changed` has it.
    pub fn push_named(&mut self, before: Set, name: String, to: String) {
        self.undo.push(before);
        self.undo_names.push(name);
        self.undo_to.push(to);
        self.undo_files.push(None);
        if self.undo.len() > 500 {
            self.undo.remove(0);
            self.undo_names.remove(0);
            self.undo_to.remove(0);
            self.undo_files.remove(0);
        }
        self.redo.clear();
        self.redo_names.clear();
        self.redo_to.clear();
        self.redo_files.clear();
    }
    /// The last step's been put back by hand: it's no step any more.
    pub fn forget_last(&mut self) {
        self.undo.pop();
        self.undo_names.pop();
        self.undo_to.pop();
        self.undo_files.pop();
    }
    /// The last step put another song in place of the one kept in `file`.
    pub fn was_in(&mut self, file: File) {
        if let Some(f) = self.undo_files.last_mut() {
            *f = Some(file);
        }
    }
    /// After an undo, whether it led back to another song: `file` is then that one's.
    pub fn undid_to(&mut self, file: &mut File) -> bool {
        swap(self.redo_files.last_mut(), file)
    }
    /// And after a redo.
    pub fn redid_to(&mut self, file: &mut File) -> bool {
        swap(self.undo_files.last_mut(), file)
    }
    pub fn undo(&mut self, now: &Set) -> Option<Set> {
        let s = self.undo.pop()?;
        let n = self.undo_names.pop().unwrap_or_default();
        self.redo.push(now.clone());
        self.redo_names.push(n);
        self.redo_to.push(self.undo_to.pop().unwrap_or_default());
        self.redo_files.push(self.undo_files.pop().flatten());
        Some(s)
    }
    pub fn redo(&mut self, now: &Set) -> Option<Set> {
        let s = self.redo.pop()?;
        let n = self.redo_names.pop().unwrap_or_default();
        self.undo.push(now.clone());
        self.undo_names.push(n);
        self.undo_to.push(self.redo_to.pop().unwrap_or_default());
        self.undo_files.push(self.redo_files.pop().flatten());
        Some(s)
    }
    /// What the steps did, the latest first.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.undo_names.iter().rev().map(String::as_str)
    }
    /// What undone steps did, the next to redo first.
    pub fn redo_names(&self) -> impl Iterator<Item = &str> {
        self.redo_names.iter().rev().map(String::as_str)
    }
    /// What those were done to, beside their names. (Empty: to the song.)
    pub fn done_to(&self) -> impl Iterator<Item = &str> {
        self.undo_to.iter().rev().map(String::as_str)
    }
    pub fn redo_to(&self) -> impl Iterator<Item = &str> {
        self.redo_to.iter().rev().map(String::as_str)
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_and_loads() {
        let s = Set::demo();
        let back = Set::from_json(&s.to_json()).unwrap();
        assert_eq!(s, back);
        assert_eq!(back.tracks.len(), 4);
        assert_eq!(back.length(), 16.0);
    }

    #[test]
    fn refuses_a_newer_format() {
        let mut s = Set::demo();
        s.version = FORMAT_VERSION + 1;
        assert!(Set::from_json(&s.to_json()).is_err());
        assert!(Set::from_json("{ not json").is_err());
    }

    #[test]
    fn undo_and_redo() {
        let mut h = History::default();
        let a = Set::default();
        let mut b = a.clone();
        b.tempo = 90.0;
        h.push(a.clone());
        assert_eq!(h.undo(&b).unwrap(), a);
        assert_eq!(h.redo(&a).unwrap(), b);
        assert!(!h.can_redo());
    }

    #[test]
    fn ids_and_clips() {
        let mut s = Set::default();
        let t = s.add_track("A", Instrument::kit());
        let c = s.add_clip(t, 4.0, 4.0).unwrap();
        assert_ne!(t, c);
        assert_eq!(s.clip(c).unwrap().0.id, t);
        assert_eq!(s.length(), 8.0);
        assert_eq!(s.seconds(4.0), 2.0);
    }

    #[test]
    fn snapshots_bring_a_mix_back() {
        let mut s = Set::demo();
        let bass = s.tracks[1].id;
        let d = s.add_device(bass, "delay").unwrap();
        let snap = s.snapshot("Verse");
        let t = s.track_mut(bass).unwrap();
        t.volume = -30.0;
        t.mute = true;
        t.devices[0].on = false;
        t.devices[0].params[0] = 0.9;
        s.master.volume = -6.0;
        s.recall(&snap);
        let t = s.track(bass).unwrap();
        assert_eq!((t.volume, t.mute, t.devices[0].on), (snap.tracks[1].volume, false, true));
        assert_eq!(t.devices[0].id, d);
        assert_eq!(t.devices[0].params, snap.tracks[1].devices[0].2);
        assert_eq!(s.master.volume, 0.0);
    }

    /// A layer's a new track, and the shared effects are left as they were.
    #[test]
    fn a_layer_beside_a_shared_effect() {
        let mut s = Set::demo();
        let fx = s.add_track_of("Reverb", Kind::Return, Instrument::kit());
        let was = s.track(fx).cloned();
        let of = s.tracks[0].id;
        let l = s.add_layer(of, "l", Instrument::kit(), Hears::all_of(of)).unwrap();
        assert_eq!((s.track(fx).cloned(), s.tracks.len(), s.tracks[1].id), (was, 6, l));
    }
}
