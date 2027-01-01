// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Tracks: what they are, what they hear and where they go.

use serde::{Deserialize, Serialize};

use super::{Clip, Device, Instrument, Lane, Modulator, Slot, Target, nothing};

/// The most a track can be played early or late, in milliseconds.
pub const MOST_SHIFT: f32 = 100.0;

/// Where a new track that plays an instrument starts (dB): several together leave room, where at
/// full volume four are already too loud.
pub const ROOM: f32 = -6.0;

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
    /// Its notes were a script's, and somebody's changed them: the script's loops leave it alone.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_hand: bool,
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
            by_hand: false,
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
