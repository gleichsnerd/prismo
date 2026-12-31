// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! A note, and what's done to it while it's held.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::{Point, is_one, one_f32};
use crate::instrument::Expression;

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

impl Default for Note {
    fn default() -> Self {
        Note { key: 60, start: 0.0, length: 0.25, velocity: 0.8, chance: 1.0, flam: false, touch: None }
    }
}
