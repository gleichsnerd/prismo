// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Effects on a track.

use serde::{Deserialize, Serialize};

use super::yes;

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
