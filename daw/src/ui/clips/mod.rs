// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Clips: the song as a grid to play. A column is a track, a row is a scene, and a square holds a
//! clip that starts when it's pressed, in time with the rest. One clip plays on a track at once.
//! What's played can be recorded onto the timeline, and what's on the timeline can come here.

mod filling;
mod launching;
mod song;
mod squares;
mod taking;
mod view;

use squares::Squares;

use super::arrange::small;
use super::menus::{Menu, MenuOf};
use super::neon::mix;
use super::say::{pick_list, text_input};
use super::style::*;
use super::widgets::Click;
use super::{App, Message, Tab, View, tips};
use crate::audio::{Command, Grid as Press, Heard, NOTHING, On, Turned};
use crate::edit;
use crate::model::{Clip, Go, How, Kind, Launching, Looped, Marker, Set, Then, Track, Wait};
use crate::preview::Hear;
use crate::time;
use iced::mouse::{self, Button, Cursor, Interaction};
use iced::widget::canvas::{self, Action, Event, Frame, Geometry, Path, Stroke, Text};
use iced::widget::{Space, canvas as canvas_of, container, row, scrollable, text};
use iced::{Alignment, Element, Fill, Point, Rectangle, Renderer, Size, Task, Theme, Vector, alignment, keyboard};

pub(super) const SCENES: f32 = 150.0;
pub(super) const COL: f32 = 142.0;
const HEAD: f32 = 34.0;
const ROW: f32 = 46.0;
/// How much of a square's left end starts it; the rest chooses it.
const START: f32 = 26.0;
/// Rows there are to fill, however few are filled.
pub(super) const LEAST: usize = 6;

/// A square being recorded into: from which beat played, and until which once that's known.
#[derive(Clone, Copy, Debug)]
pub(super) struct Taking {
    pub(super) track: u64,
    pub(super) row: usize,
    from: f64,
    to: Option<f64>,
    /// The clip, once it's there.
    clip: Option<u64>,
}

/// Sound on its way into a square.
struct Caught {
    to: std::sync::Arc<std::sync::atomic::AtomicU64>,
    from: rtrb::Consumer<f32>,
    sound: Vec<f32>,
    /// What it is in the set, once there's a clip of it.
    id: Option<u64>,
}

#[derive(Default)]
pub struct State {
    /// A clip or a row has been started, and it's only for the rest to get going.
    pub said: bool,
    /// The square chosen: its track and row.
    pub at: Option<(u64, usize)>,
    /// A clip that plays only while it's held, and its track.
    holding: Option<u64>,
    pub(super) taking: Option<Taking>,
    /// What's to be recorded into once the microphone's there: a square, and whether with a bar to get ready.
    pub(super) soon: Option<(u64, usize, bool)>,
    /// The sound of it, on an audio track.
    caught: Option<Caught>,
    /// What's been played lately on the keyboards.
    pub heard: std::collections::VecDeque<Heard>,
    /// What the tracks turned to while recording.
    pub turned: Vec<Turned>,
    /// Where what was just laid on the timeline begins, to go to once it's all stopped.
    pub began: Option<f64>,
    pub(super) naming: Option<u64>,
    /// The row something was let go over, until it's there.
    pub into: Option<usize>,
}

/// The row something let go over a square goes in: that one, or the first with room.
fn free(set: &Set, track: u64, row: usize) -> usize {
    std::iter::once(row).chain(0..).find(|r| there(set, track, *r).is_none()).unwrap_or(row)
}

/// Where a square is in the drawing, by its column and row.
pub(super) fn square(c: usize, r: usize) -> Rectangle {
    Rectangle::new(
        Point::new(SCENES + c as f32 * COL + 3.0, HEAD + r as f32 * ROW + 3.0),
        Size::new(COL - 6.0, ROW - 6.0),
    )
}

/// The tracks that have clips, in the order they're shown.
pub(super) fn columns(set: &Set) -> Vec<&Track> {
    set.tracks.iter().filter(|t| matches!(t.kind, Kind::Instrument | Kind::Audio) && !set.hidden(t.id)).collect()
}

/// The clip at a square.
pub(super) fn there(set: &Set, track: u64, row: usize) -> Option<&Clip> {
    let scene = set.scenes.get(row)?.id;
    set.track(track)?.slots.iter().find(|s| s.scene == scene).map(|s| &s.clip)
}

/// The scene in a row, made if there isn't one yet (and those above it).
fn scene(s: &mut Set, row: usize) -> u64 {
    while s.scenes.len() <= row {
        s.add_scene();
    }
    s.scenes[row].id
}

/// A clip as the grid has them: going round all of itself.
fn round(mut c: Clip) -> Clip {
    c.start = 0.0;
    if c.looped.is_none() {
        c.looped = Some(Looped { start: 0.0, end: c.length, from: 0.0 });
    }
    c
}

impl State {
    /// Is it being recorded into?
    pub fn takes(&self, track: u64, row: usize) -> bool {
        self.taking.is_some_and(|t| t.track == track && t.row == row)
    }
}

fn blank(name: &str, length: f64) -> Clip {
    Clip {
        id: 0,
        name: name.into(),
        start: 0.0,
        length,
        notes: vec![],
        looped: Some(Looped { start: 0.0, end: length, from: 0.0 }),
        moved: vec![],
        carries: vec![],
        groove: None,
        audio: None,
        color: None,
        mute: false,
        takes: vec![],
        script: None,
        from_wish: false,
        live: false,
    }
}
