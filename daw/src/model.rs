// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The set: what a project is. Tracks, each with an instrument and a mixer strip, holding
//! clips of notes on a timeline measured in beats. Plain data: it saves as JSON
//! (docs/set-format.md), every edit is a new copy (so undo is a list of sets), and the audio
//! thread plays a shared, frozen copy.

use serde::{Deserialize, Serialize};

pub const FORMAT_VERSION: u32 = 1;

/// A note in a clip, in beats from the clip's start.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Note {
    pub key: u8,
    pub start: f64,
    pub length: f64,
    pub velocity: f32,
}

/// A clip on a track: where it starts on the timeline and how long it lasts, in beats.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    pub id: u64,
    pub name: String,
    pub start: f64,
    pub length: f64,
    pub notes: Vec<Note>,
}

/// What plays a track's notes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Instrument {
    /// Prism, with a patch (the engine's values by id; `name` a factory patch, if it is one)
    Prism {
        patch: Option<String>,
        #[serde(default)]
        values: Vec<(String, f32)>,
    },
    /// Prismo Kit's sixteen synthesized pads, by note (C1 up)
    Kit,
    /// Prismo Sampler with a built-in instrument
    Sampler { instrument: String },
}

impl Instrument {
    pub fn label(&self) -> String {
        match self {
            Instrument::Prism { patch, .. } => format!("Prism · {}", patch.as_deref().unwrap_or("Init")),
            Instrument::Kit => "Kit".into(),
            Instrument::Sampler { instrument } => format!("Sampler · {instrument}"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub id: u64,
    pub name: String,
    /// an index into the palette
    pub color: u8,
    pub instrument: Instrument,
    /// decibels
    pub volume: f32,
    /// -1 .. 1
    pub pan: f32,
    pub mute: bool,
    pub solo: bool,
    pub clips: Vec<Clip>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Set {
    pub version: u32,
    pub name: String,
    pub tempo: f64,
    /// beats per bar (the beat is a quarter note)
    pub beats_per_bar: u32,
    /// the loop, in beats, and whether it's on
    pub loop_start: f64,
    pub loop_end: f64,
    pub looping: bool,
    pub metronome: bool,
    pub tracks: Vec<Track>,
    /// the next id for a track or clip
    pub next_id: u64,
}

impl Default for Set {
    fn default() -> Self {
        Set {
            version: FORMAT_VERSION,
            name: "Untitled".into(),
            tempo: 120.0,
            beats_per_bar: 4,
            loop_start: 0.0,
            loop_end: 16.0,
            looping: true,
            metronome: false,
            tracks: Vec::new(),
            next_id: 1,
        }
    }
}

impl Set {
    pub fn new_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn track(&self, id: u64) -> Option<&Track> {
        self.tracks.iter().find(|t| t.id == id)
    }

    pub fn track_mut(&mut self, id: u64) -> Option<&mut Track> {
        self.tracks.iter_mut().find(|t| t.id == id)
    }

    /// the clip with this id, and the track it's on
    pub fn clip(&self, id: u64) -> Option<(&Track, &Clip)> {
        self.tracks.iter().find_map(|t| t.clips.iter().find(|c| c.id == id).map(|c| (t, c)))
    }

    pub fn clip_mut(&mut self, id: u64) -> Option<&mut Clip> {
        self.tracks.iter_mut().find_map(|t| t.clips.iter_mut().find(|c| c.id == id))
    }

    pub fn add_track(&mut self, name: &str, instrument: Instrument) -> u64 {
        let id = self.new_id();
        let color = (self.tracks.len() % 6) as u8;
        self.tracks.push(Track {
            id,
            name: name.into(),
            color,
            instrument,
            volume: 0.0,
            pan: 0.0,
            mute: false,
            solo: false,
            clips: Vec::new(),
        });
        id
    }

    pub fn add_clip(&mut self, track: u64, start: f64, length: f64) -> Option<u64> {
        let id = self.new_id();
        let n = self.track(track)?.clips.len() + 1;
        let t = self.track_mut(track)?;
        t.clips.push(Clip { id, name: format!("{} {n}", t.name), start, length, notes: Vec::new() });
        Some(id)
    }

    /// The end of the last clip, in beats (at least one bar).
    pub fn length(&self) -> f64 {
        self.tracks
            .iter()
            .flat_map(|t| t.clips.iter().map(|c| c.start + c.length))
            .fold(self.beats_per_bar as f64, f64::max)
    }

    /// Seconds for beats at the set's tempo.
    pub fn seconds(&self, beats: f64) -> f64 {
        beats * 60.0 / self.tempo
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("a set always serializes")
    }

    /// A set from JSON: newer sets than this build reads are refused, not misread.
    pub fn from_json(text: &str) -> Result<Set, String> {
        let set: Set = serde_json::from_str(text).map_err(|e| e.to_string())?;
        if set.version > FORMAT_VERSION {
            return Err(format!("this set is format {}, newer than this Prismo reads ({FORMAT_VERSION})", set.version));
        }
        Ok(set)
    }

    /// The demo set a new Prismo opens with: four bars of a pad, a bass line, a beat and keys.
    pub fn demo() -> Set {
        let mut s = Set { name: "First light".into(), tempo: 112.0, loop_end: 16.0, ..Set::default() };
        let pad = s.add_track("Pad", Instrument::Prism { patch: Some("Glass pad".into()), values: vec![] });
        let bass = s.add_track("Bass", Instrument::Prism { patch: Some("Reese".into()), values: vec![] });
        let drums = s.add_track("Drums", Instrument::Kit);
        let keys = s.add_track("Keys", Instrument::Sampler { instrument: "Keys".into() });
        for (t, db) in s.tracks.iter_mut().zip([-9.0, -7.0, -5.0, -6.0]) {
            t.volume = db;
        }
        let chords: [[u8; 3]; 4] = [[57, 60, 64], [53, 57, 60], [55, 59, 62], [52, 55, 59]];
        let c = s.add_clip(pad, 0.0, 16.0).unwrap();
        let clip = s.clip_mut(c).unwrap();
        clip.name = "Chords".into();
        for (bar, chord) in chords.iter().enumerate() {
            for &k in chord {
                clip.notes.push(Note { key: k, start: bar as f64 * 4.0, length: 3.75, velocity: 0.7 });
            }
        }
        let c = s.add_clip(bass, 0.0, 16.0).unwrap();
        let clip = s.clip_mut(c).unwrap();
        clip.name = "Line".into();
        for (bar, root) in [45u8, 41, 43, 40].iter().enumerate() {
            for (k, off) in [(0u8, 0.0), (0, 1.5), (12, 2.5), (0, 3.0)] {
                clip.notes.push(Note { key: root + k, start: bar as f64 * 4.0 + off, length: 0.45, velocity: 0.8 });
            }
        }
        let c = s.add_clip(drums, 0.0, 16.0).unwrap();
        let clip = s.clip_mut(c).unwrap();
        clip.name = "Beat".into();
        for bar in 0..4 {
            let b = bar as f64 * 4.0;
            for k in [0.0, 2.5] {
                clip.notes.push(Note { key: 36, start: b + k, length: 0.25, velocity: 1.0 });
            }
            for k in [1.0, 3.0] {
                clip.notes.push(Note { key: 38, start: b + k, length: 0.25, velocity: 0.9 });
            }
            for i in 0..8 {
                clip.notes.push(Note {
                    key: 40,
                    start: b + i as f64 * 0.5,
                    length: 0.2,
                    velocity: if i % 2 == 0 { 0.6 } else { 0.4 },
                });
            }
        }
        let c = s.add_clip(keys, 8.0, 8.0).unwrap();
        let clip = s.clip_mut(c).unwrap();
        clip.name = "Melody".into();
        for (i, k) in [69u8, 72, 76, 74, 72, 71, 69, 67].iter().enumerate() {
            clip.notes.push(Note { key: *k, start: i as f64, length: 0.9, velocity: 0.75 });
        }
        s
    }
}

/// Undo and redo: every edit pushes the set as it was.
#[derive(Default)]
pub struct History {
    undo: Vec<Set>,
    redo: Vec<Set>,
}

impl History {
    pub fn push(&mut self, before: Set) {
        self.undo.push(before);
        if self.undo.len() > 500 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }
    pub fn undo(&mut self, now: &Set) -> Option<Set> {
        let s = self.undo.pop()?;
        self.redo.push(now.clone());
        Some(s)
    }
    pub fn redo(&mut self, now: &Set) -> Option<Set> {
        let s = self.redo.pop()?;
        self.undo.push(now.clone());
        Some(s)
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
        let t = s.add_track("A", Instrument::Kit);
        let c = s.add_clip(t, 4.0, 4.0).unwrap();
        assert_ne!(t, c);
        assert_eq!(s.clip(c).unwrap().0.id, t);
        assert_eq!(s.length(), 8.0);
        assert_eq!(s.seconds(4.0), 2.0);
    }
}
