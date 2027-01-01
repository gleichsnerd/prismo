// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The arrangement, in two canvases. The ruler: bars, the loop, markers, tempo and meter
//! changes and the playhead; click to move the playhead, drag to set the loop, double-click to
//! drop a marker. The lanes: a row per track holding its clips (notes drawn small, audio as a
//! waveform) and, under a track, the automation lanes it shows.
//!
//! In a track row: click a clip to select it (shift adds), drag to move the selection (alt
//! copies), drag an edge to trim, double-click to open it; drag on empty space to select with
//! a box; double-click empty space on an instrument track for a new clip. In an automation lane:
//! click to add a point, drag one to move it, double-click it to remove it. Shift+scroll pans,
//! ctrl or cmd+scroll zooms; plain scroll scrolls the tracks. Moves snap to the set's grid
//! (hold alt to place freely). A drag is drawn as a ghost and becomes one edit when let go.

mod draw;
mod lanes;
mod ruler;

pub use lanes::Lanes;
pub use ruler::Ruler;

use super::Message;
use super::menus::{Menu, MenuOf};
use super::neon::mix;
use super::style::*;
use super::widgets::{Click, dragged_to, draw_box};
use crate::edit;
use crate::model::{Clip, Kind, Note, Set, Target, Track};
use crate::pool::Pool;
use crate::preview::Hear;
use crate::time;
use iced::mouse::{self, Button, Cursor, Interaction};
use iced::widget::canvas::{self, Action, Event, Frame, Geometry, Path, Stroke, Text};
use iced::{Color, Point, Rectangle, Renderer, Size, Theme, alignment, keyboard};

pub const RULER: f32 = 40.0;
pub const ROW: f32 = 86.0;
/// The master's: it has no sound to choose.
pub const LAST: f32 = 58.0;
/// The place under the tracks, where more are added.
pub const ADD: f32 = 88.0;
pub const LANE: f32 = 52.0;
const EDGE: f32 = 10.0;

/// How much of something this wide is its edge, to stretch it by: never so much that there's nothing
/// left to move it by.
pub fn edge(wide: f32) -> f32 {
    EDGE.min(wide / 3.0)
}

/// A row of the arrangement: a track, or one of its automation lanes.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub track: u64,
    pub lane: Option<Target>,
    pub y: f32,
    pub h: f32,
}

/// What a script's loops play on a track. It isn't in the song, and can't be moved about until it's made into a clip.
pub struct Looped<'a> {
    pub track: u64,
    pub from: f64,
    pub to: f64,
    pub notes: Vec<&'a Note>,
}

/// Where the rows go, top to bottom: every track not folded away, each followed by the lanes it
/// shows.
pub fn rows(set: &Set, shown: &std::collections::HashMap<u64, Vec<Target>>) -> Vec<Row> {
    let mut out = Vec::new();
    let mut y = 0.0;
    for t in set.tracks.iter().chain(std::iter::once(&set.master)) {
        if set.hidden(t.id) {
            continue;
        }
        let h = if t.kind == Kind::Master { LAST } else { ROW };
        out.push(Row { track: t.id, lane: None, y, h });
        y += h;
        for target in shown.get(&t.id).into_iter().flatten() {
            out.push(Row { track: t.id, lane: Some(target.clone()), y, h: LANE });
            y += LANE;
        }
    }
    out
}

pub fn height(rows: &[Row]) -> f32 {
    rows.last().map(|r| r.y + r.h).unwrap_or(0.0) + ADD
}

/// A target's range and default, for drawing and adding points.
pub fn range(set: &Set, track: u64, t: &Target) -> (f32, f32, f32) {
    match t {
        Target::Volume => (-60.0, 6.0, 0.0),
        Target::Pan => (-1.0, 1.0, 0.0),
        Target::Send { .. } => (-60.0, 6.0, -12.0),
        Target::Device { device, param } => set
            .device(*device)
            .and_then(|(_, d)| crate::devices::spec(&d.kind))
            .and_then(|s| s.params.get(*param))
            .map(|p| (p.min, p.max, p.def))
            .unwrap_or((0.0, 1.0, 0.5)),
        Target::Instrument { id } => set
            .track(track)
            .and_then(|tr| {
                crate::params::index_of(&tr.instrument, id).map(|i| &crate::params::instrument(&tr.instrument)[i])
            })
            .map(|p| (p.min, p.max, p.def))
            .unwrap_or((0.0, 1.0, 0.5)),
        Target::Knob { .. } => (0.0, 1.0, 0.0),
    }
}

pub fn target_name(set: &Set, track: u64, t: &Target) -> String {
    match t {
        Target::Volume => "Volume".into(),
        Target::Pan => "Pan".into(),
        Target::Send { to } => format!("Send to {}", set.track(*to).map(|x| x.name.as_str()).unwrap_or("?")),
        Target::Device { device, param } => set
            .device(*device)
            .and_then(|(_, d)| crate::devices::spec(&d.kind))
            .map(|s| {
                format!("{} · {}", s.name, s.params.get(*param).map(|p| super::tips::plain(&p.label)).unwrap_or("?"))
            })
            .unwrap_or_else(|| "?".into()),
        Target::Instrument { id } => {
            // A lettered knob of an effect inside is called what it's called there.
            if let Some(((n, k), t)) = crate::devices::lettered(id).zip(set.track(track))
                && let Some(d) = crate::devices::inside(&t.instrument, n)
                && let Some(p) = d.params.get(k + 1).filter(|p| !p.hidden)
            {
                return format!("{} · {}", d.name, super::tips::plain(&p.label));
            }
            set.track(track).and_then(|tr| crate::params::full_name(&tr.instrument, id)).unwrap_or_else(|| id.clone())
        }
        Target::Knob { knob } => {
            set.track(track).and_then(|t| t.mods.iter().find(|m| m.id == *knob)).map_or("?".into(), |m| m.name.clone())
        }
    }
}

fn snap(b: f64, grid: f64, free: bool) -> f64 {
    if free || grid <= 0.0 { b } else { (b / grid).round() * grid }
}

/// How near a bar line something has to be let go of to land on it, in pixels.
const PULL: f64 = 8.0;

/// Where something let go of at this beat lands: on the start of a bar if that's near enough to have
/// been meant, or else on the grid. (From afar a beat's too small to aim at, and what's a beat out
/// is out of time.) What starts partway through a bar (`was`) may do so in another, too.
fn land(set: &Set, b: f64, zoom: f32, grid: f64, was: Option<f64>) -> f64 {
    if set.snap <= 0.0 || grid <= 0.0 {
        return snap(b, grid, false);
    }
    let bar = time::nearest_bar(set, b);
    if set.snap >= 4.0 && was.is_none() {
        // A bar, however many beats it has.
        return bar;
    }
    let same = was.map(|w| {
        let into = w - time::bar_of(set, w).1;
        time::nearest_bar(set, b - into) + into
    });
    let near = [Some(bar), same].into_iter().flatten().min_by(|x, y| (x - b).abs().total_cmp(&(y - b).abs()));
    match near {
        Some(x) if (x - b).abs() * zoom as f64 <= PULL || set.snap >= 4.0 => x,
        _ => snap(b, grid, false),
    }
}

/// A place in the song, as it's said, and whether it's the start of a bar.
pub fn place(set: &Set, beat: f64) -> (String, bool) {
    let (bar, from, _) = time::bar_of(set, beat + 1e-6);
    let into = (beat - from).max(0.0);
    let (whole, part) = ((into + 1e-4).floor(), (into + 1e-4).fract());
    let said = match (whole as u32, part > 1e-3) {
        (0, false) => return (format!("bar {}", bar + 1), true),
        (n, false) => format!("beat {} of bar {}", n + 1, bar + 1),
        (n, true) => format!("just after beat {} of bar {}", n + 1, bar + 1),
    };
    (said, false)
}

/// How long something is that starts at a beat, as it's said: in bars, and beats over.
pub fn how_long(set: &Set, start: f64, length: f64) -> String {
    let (_, _, bar) = time::bar_of(set, start + 1e-6);
    let bars = ((length + 1e-4) / bar).floor();
    let over = ((length - bars * bar).max(0.0) * 100.0).round() / 100.0;
    let many = |n: f64, one: &str| if n == 1.0 { format!("1 {one}") } else { format!("{n} {one}s") };
    match (bars > 0.0, over > 0.0) {
        (true, false) => format!("{} long", many(bars, "bar")),
        (true, true) => format!("{} and {} long", many(bars, "bar"), many(over, "beat")),
        _ => format!("{} long", many(over, "beat")),
    }
}

/// How far a hand may shake in a click.
pub const SHAKE: f32 = 4.0;

fn color_of(hex: u32) -> Color {
    super::style::ink(Color::from_rgb8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn things_land_on_the_bar_they_were_meant_for() {
        let mut s = Set { snap: 1.0, ..Set::default() };
        // From afar (a beat is 4 pixels), a bar whatever's aimed at.
        let far = |s: &Set, b| land(s, b, 4.0, s.snap, None);
        assert_eq!([15.2, 17.1, 18.3].map(|b| far(&s, b)), [16.0, 16.0, 20.0]);
        // Close up, any beat; and the bar when it's right beside it.
        let near = |s: &Set, b| land(s, b, 40.0, s.snap, None);
        assert_eq!([15.2, 16.15, 17.1, 18.3].map(|b| near(&s, b)), [15.0, 16.0, 17.0, 18.0]);
        // What starts on the last beat of a bar can go on doing so.
        assert_eq!([18.8, 20.1].map(|b| land(&s, b, 4.0, s.snap, Some(3.0))), [19.0, 20.0]);
        // Three beats in a bar: "Bar" means those.
        (s.beats_per_bar, s.snap) = (3, 4.0);
        assert_eq!([2.8, 5.0, 8.0].map(|b| near(&s, b)), [3.0, 6.0, 9.0]);
        // And with it off, just there.
        s.snap = 0.0;
        assert_eq!(far(&s, 15.2), 15.2);
    }
}
