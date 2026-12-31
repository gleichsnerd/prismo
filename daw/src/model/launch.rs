// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The grid of clips to start as you like: its scenes and squares, and when and how a clip starts.

use serde::{Deserialize, Serialize};

use super::{Clip, one_f32};

/// A row of the clip grid.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Scene {
    pub id: u64,
    pub name: String,
}

pub(super) fn is_none_at_all(n: &i32) -> bool {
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
