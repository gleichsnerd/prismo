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

use super::widgets::{Click, draw_box};
use iced::mouse::{self, Button, Cursor, Interaction};
use iced::widget::canvas::{self, Action, Event, Frame, Geometry, Path, Stroke, Text};
use iced::{Color, Point, Rectangle, Renderer, Size, Theme, alignment, keyboard};

use super::Message;
use super::menus::{Menu, MenuOf};
use super::neon::mix;
use super::style::*;
use crate::edit;
use crate::model::{Clip, Kind, Set, Target, Track};
use crate::pool::Pool;
use crate::preview::Hear;
use crate::time;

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

// ---- the ruler -----------------------------------------------------------------------------

pub struct Ruler<'a> {
    pub set: &'a Set,
    pub zoom: f32,
    pub scroll: f64,
    pub playhead: f64,
}

#[derive(Default)]
pub struct RulerState {
    drag: Option<(f64, f64)>,
    /// A part's flag that's held: which, where it was taken hold of, and where it'd go.
    flag: Option<(usize, f32, Option<f64>)>,
    /// The pointer's where parts are named.
    over: bool,
    last: Option<Click>,
}

impl Ruler<'_> {
    /// The part whose flag, or name beside it, is here.
    fn flag_at(&self, p: Point) -> Option<usize> {
        let over = |m: &crate::model::Marker| {
            let x = self.x(m.beat);
            p.x > x - 6.0 && p.x < x + 14.0 + 6.0 * m.name.chars().count() as f32
        };
        // The last of them's the one on top.
        (p.y < 16.0).then(|| self.set.markers.iter().rposition(over)).flatten()
    }
    fn beat(&self, x: f32) -> f64 {
        self.scroll + (x / self.zoom) as f64
    }
    fn x(&self, b: f64) -> f32 {
        ((b - self.scroll) * self.zoom as f64) as f32
    }
}

impl canvas::Program<Message> for Ruler<'_> {
    type State = RulerState;

    fn update(
        &self,
        state: &mut RulerState,
        event: &Event,
        bounds: Rectangle,
        cursor: Cursor,
    ) -> Option<Action<Message>> {
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(Button::Right)) => {
                let p = cursor.position_in(bounds)?;
                let at = self.flag_at(p).map_or(self.beat(p.x).max(0.0), |i| self.set.markers[i].beat);
                let menu = Menu { at: cursor.position()?, of: MenuOf::Time(at) };
                Some(Action::publish(Message::OpenMenu(menu)).and_capture())
            }
            Event::Mouse(mouse::Event::ButtonPressed(Button::Left)) => {
                let p = cursor.position_in(bounds)?;
                let click = Click::new(p, state.last);
                state.last = Some(click);
                let b = self.beat(p.x).max(0.0);
                if click.double {
                    (state.drag, state.flag) = (None, None);
                    let at = self.flag_at(p).map_or(time::nearest_bar(self.set, b), |i| self.set.markers[i].beat);
                    return Some(Action::publish(Message::AddMarker(at)).and_capture());
                }
                // A part's flag: go there, or drag it to where the part should begin.
                if let Some(i) = self.flag_at(p) {
                    state.flag = Some((i, p.x, None));
                    return Some(Action::request_redraw().and_capture());
                }
                state.drag = Some((b, b));
                Some(Action::request_redraw().and_capture())
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) if state.flag.is_some() => {
                let (i, from, to) = state.flag.as_mut()?;
                let x = position.x - bounds.x;
                if to.is_some() || (x - *from).abs() >= SHAKE {
                    let was = self.set.markers.get(*i)?.beat;
                    let b = was + ((x - *from) / self.zoom) as f64;
                    *to = Some(land(self.set, b.max(0.0), self.zoom, self.set.snap.max(0.25), None).max(0.0));
                }
                Some(Action::request_redraw())
            }
            Event::Mouse(mouse::Event::ButtonReleased(Button::Left)) if state.flag.is_some() => {
                let (i, _, to) = state.flag.take()?;
                Some(Action::publish(match to {
                    Some(b) => Message::MoveMarker(i, b),
                    None => Message::Seek(self.set.markers.get(i)?.beat),
                }))
            }
            // What's said about the place pointed at goes along with the pointer, and away with it.
            Event::Mouse(mouse::Event::CursorMoved { .. }) if state.drag.is_none() => {
                let over = cursor.position_in(bounds).is_some_and(|p| p.y < 16.0);
                let was = std::mem::replace(&mut state.over, over);
                (over || was).then(Action::request_redraw)
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                let d = state.drag.as_mut()?;
                d.1 = self.beat(position.x - bounds.x).max(0.0);
                Some(Action::request_redraw())
            }
            Event::Mouse(mouse::Event::ButtonReleased(Button::Left)) => {
                let (from, to) = state.drag.take()?;
                let grid = self.set.snap.max(0.25);
                Some(Action::publish(if (to - from).abs() * (self.zoom as f64) < 4.0 {
                    Message::Seek(land(self.set, from, self.zoom, 0.25, None))
                } else {
                    let at = |b: f64| land(self.set, b, self.zoom, grid, None);
                    let (a, b) = (at(from.min(to)), at(from.max(to)));
                    if b > a {
                        Message::SetLoop(a, b)
                    } else {
                        Message::Seek(land(self.set, from, self.zoom, 0.25, None))
                    }
                }))
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        state: &RulerState,
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        cursor: Cursor,
    ) -> Vec<Geometry> {
        let mut f = Frame::new(renderer, bounds.size());
        let (w, h) = (bounds.width, bounds.height);
        f.fill_rectangle(Point::ORIGIN, bounds.size(), color_of(0x080a0e));
        // Bars
        let (first, ..) = time::bar_of(self.set, self.scroll.max(0.0));
        let mut bar = first;
        let mut last_label = -1000.0;
        loop {
            let b = time::bar_start(self.set, bar);
            let x = self.x(b).round();
            if x > w {
                break;
            }
            let (num, _) = time::meter_at_bar(self.set, bar);
            let (_, _, len) = time::bar_of(self.set, b);
            f.fill_rectangle(Point::new(x, h - 12.0), Size::new(1.0, 12.0), DIM());
            // One off the left edge would be drawn over what's beside the ruler.
            if x >= -4.0 && x - last_label >= 44.0 {
                f.fill_text(Text {
                    content: format!("{}", bar + 1),
                    position: Point::new(x + 4.0, h - 24.0),
                    color: DIM(),
                    size: 11.0.into(),
                    font: MONO,
                    ..Text::default()
                });
                last_label = x;
            }
            if self.zoom >= 10.0 {
                let step = len / num as f64;
                for k in 1..num {
                    let xb = self.x(b + k as f64 * step).round();
                    f.fill_rectangle(Point::new(xb, h - 5.0), Size::new(1.0, 5.0), alpha(DIM(), 0.5));
                }
            }
            bar += 1;
            if bar > first + 4000 {
                break;
            }
        }
        // The loop
        let (la, lb) = (self.x(self.set.loop_start), self.x(self.set.loop_end));
        let lc = if self.set.punch {
            ROSE()
        } else if self.set.looping {
            VIOLET()
        } else {
            DIM()
        };
        let a = if self.set.looping || self.set.punch { 0.9 } else { 0.4 };
        f.fill_rectangle(Point::new(la, h - 27.0), Size::new(lb - la, 3.0), alpha(lc, a));
        // Markers, tempo and meter changes
        // pointed at where there's no part's name, what there is to do there (where it'd be, and clear of
        // the names beside it).
        let free = cursor.position_in(bounds).filter(|p| p.y < 16.0 && state.drag.is_none() && state.flag.is_none());
        if let Some(p) = free.filter(|p| self.flag_at(*p).is_none()) {
            let at = time::nearest_bar(self.set, self.beat(p.x));
            let x = self.x(at);
            let taken = self.set.markers.iter().any(|m| (m.beat - at).abs() < 1e-3);
            let next = self.set.markers.iter().map(|m| self.x(m.beat)).filter(|m| *m > x + 1.0).fold(w, f32::min);
            let room = next - x - 14.0;
            let says = ["Double-click to name a part", "Double-click", "+"].into_iter();
            let says = says.map(|t| (t, 5.6 * t.len() as f32)).find(|(_, long)| *long < room);
            if let (false, Some((says, _))) = (taken, says) {
                f.fill_rectangle(Point::new(x, 2.0), Size::new(1.5, 12.0), alpha(MINT(), 0.6));
                f.fill_text(Text {
                    content: says.into(),
                    position: Point::new(x + 6.0, -1.0),
                    color: alpha(MINT(), 0.7),
                    size: 10.0.into(),
                    font: SANS,
                    ..Text::default()
                });
            }
        }
        for (i, m) in self.set.markers.iter().enumerate() {
            let held = state.flag.filter(|f| f.0 == i).and_then(|f| f.2);
            let x = self.x(held.unwrap_or(m.beat));
            if x < -100.0 || x > w {
                continue;
            }
            f.fill(
                &Path::new(|p| {
                    p.move_to(Point::new(x, 2.0));
                    p.line_to(Point::new(x + 8.0, 2.0));
                    p.line_to(Point::new(x + 8.0, 10.0));
                    p.line_to(Point::new(x, 14.0));
                    p.close();
                }),
                MINT(),
            );
            f.fill_text(Text {
                content: m.name.clone(),
                position: Point::new(x + 11.0, -1.0),
                color: MINT(),
                size: 10.0.into(),
                font: SANS,
                ..Text::default()
            });
        }
        for c in &self.set.tempo_changes {
            let x = self.x(c.beat);
            if x >= -60.0 && x <= w {
                f.fill_text(Text {
                    content: if c.smooth { format!("\u{2192} {:.0} bpm", c.bpm) } else { format!("{:.0} bpm", c.bpm) },
                    position: Point::new(x + 2.0, -1.0),
                    color: AMBER(),
                    size: 10.0.into(),
                    font: MONO,
                    ..Text::default()
                });
            }
        }
        for m in &self.set.meters {
            let x = self.x(time::bar_start(self.set, m.bar));
            if x >= -60.0 && x <= w {
                f.fill_text(Text {
                    content: format!("{}/{}", m.num, m.den),
                    position: Point::new(x + 2.0, 14.0),
                    color: BLUE(),
                    size: 10.0.into(),
                    font: MONO,
                    ..Text::default()
                });
            }
        }
        if let Some((a, b)) = state.drag {
            let (x0, x1) = (self.x(a.min(b)), self.x(a.max(b)));
            f.fill_rectangle(Point::new(x0, 0.0), Size::new(x1 - x0, h), alpha(VIOLET(), 0.15));
        }
        f.fill_rectangle(Point::new(0.0, h - 1.0), Size::new(w, 1.0), LINE());
        let px = self.x(self.playhead).round();
        if px >= -8.0 && px <= w {
            f.fill(
                &Path::new(|b| {
                    b.move_to(Point::new(px - 6.0, h - 12.0));
                    b.line_to(Point::new(px + 7.5, h - 12.0));
                    b.line_to(Point::new(px + 0.75, h - 2.0));
                    b.close();
                }),
                TEXT(),
            );
        }
        vec![f.into_geometry()]
    }

    fn mouse_interaction(&self, state: &RulerState, bounds: Rectangle, cursor: Cursor) -> Interaction {
        if state.flag.is_some_and(|f| f.2.is_some()) {
            return Interaction::Grabbing;
        }
        if cursor.position_in(bounds).is_some_and(|p| self.flag_at(p).is_some()) {
            return Interaction::Grab;
        }
        if cursor.is_over(bounds) { Interaction::Pointer } else { Interaction::default() }
    }
}

// ---- the lanes -----------------------------------------------------------------------------

pub struct Lanes<'a> {
    /// How far down is in sight: from and to.
    pub seen: (f32, f32),
    pub set: &'a Set,
    pub pool: &'a Pool,
    pub rows: Vec<Row>,
    pub zoom: f32,
    pub scroll: f64,
    pub playhead: f64,
    pub selected: &'a [u64],
    pub track: Option<u64>,
    pub recording: Option<(f64, f64)>,
    /// How loud what's being recorded has been, by track, a fiftieth of a second each, up to now.
    pub waves: Vec<(u64, &'a [f32])>,
    /// What's being dragged here from Browse.
    pub holding: Option<Hear>,
}

#[derive(Clone, Copy, Debug)]
enum Drag {
    /// Moving the selection: where the grabbed clip started, the pointer's offset into it, the
    /// row it started on, and the move so far (beats, track rows).
    Move {
        grab: f64,
        start: f64,
        row: usize,
        by: f64,
        rows: i32,
        copy: bool,
    },
    Trim {
        clip: u64,
        left: bool,
        start: f64,
        length: f64,
    },
    Box {
        from: Point,
        to: Point,
    },
    Point {
        row: usize,
        index: usize,
        beat: f64,
        value: f32,
    },
    /// The line after a point, bent.
    Bend {
        row: usize,
        index: usize,
        bend: f32,
    },
}

#[derive(Default)]
pub struct LaneState {
    drag: Option<Drag>,
    last: Option<Click>,
    modifiers: keyboard::Modifiers,
    /// Where the button went down, until it's plain that something's being dragged.
    still: Option<Point>,
}

/// How far a hand may shake in a click.
pub const SHAKE: f32 = 4.0;

impl Lanes<'_> {
    fn beat(&self, x: f32) -> f64 {
        self.scroll + (x / self.zoom) as f64
    }
    fn x(&self, beat: f64) -> f32 {
        ((beat - self.scroll) * self.zoom as f64) as f32
    }
    /// The buttons on an instrument track with nothing on it: an empty clip, and one already filled.
    fn add_buttons(&self, row: &Row) -> Option<[Rectangle; 2]> {
        let t = self.set.track(row.track)?;
        (row.lane.is_none()
            && t.kind == Kind::Instrument
            && t.hears.is_none()
            && t.clips.is_empty()
            && self.recording.is_none())
        .then(|| {
            let at = |x, w| Rectangle::new(Point::new(x, row.y + row.h / 2.0 - 13.0), Size::new(w, 26.0));
            [at(10.0, 94.0), at(112.0, 126.0)]
        })
    }
    fn row_at(&self, y: f32) -> Option<usize> {
        self.rows.iter().position(|r| y >= r.y && y < r.y + r.h)
    }
    fn clip_rect(&self, row: &Row, start: f64, length: f64) -> Rectangle {
        Rectangle::new(
            Point::new(self.x(start), row.y + 3.0),
            Size::new((length * self.zoom as f64) as f32, row.h - 6.0),
        )
    }
    /// The clip under a point: its row, the clip, and which edge (-1 left, 1 right, 0 body).
    fn hit(&self, p: Point) -> Option<(usize, &Clip, i8)> {
        let ri = self.row_at(p.y)?;
        let row = &self.rows[ri];
        if row.lane.is_some() {
            return None;
        }
        let t = self.set.track(row.track)?;
        t.clips.iter().rev().find_map(|c| {
            let r = self.clip_rect(row, c.start, c.length);
            r.contains(p).then(|| {
                let edge = if p.x > r.x + r.width - edge(r.width) {
                    1
                } else if p.x < r.x + edge(r.width) {
                    -1
                } else {
                    0
                };
                (ri, c, edge)
            })
        })
    }
    /// Where a chosen clip's "…" is, as on a track: at the right of what's in sight of it, in a
    /// view this wide, and clear of the edge that makes it longer. A tiny clip has no room for one.
    fn dots(&self, r: Rectangle, wide: f32) -> Option<Rectangle> {
        let (from, to) = (r.x.max(0.0), (r.x + r.width).min(wide));
        (to - from >= 52.0).then(|| Rectangle::new(Point::new(to - EDGE - 28.0, r.y), Size::new(28.0, 22.0)))
    }
    /// The chosen clip whose "…" is under a point, and where its menu goes.
    fn dots_at(&self, p: Point, wide: f32) -> Option<(u64, Point)> {
        let (ri, c, _) = self.hit(p)?;
        let d = self.dots(self.clip_rect(&self.rows[ri], c.start, c.length), wide)?;
        (self.selected.contains(&c.id) && d.contains(p)).then(|| (c.id, Point::new(d.x, d.y + d.height)))
    }
    fn lane_y(&self, row: &Row, v: f32) -> f32 {
        let (lo, hi, _) = range(self.set, row.track, row.lane.as_ref().unwrap());
        let n = if hi > lo { (v - lo) / (hi - lo) } else { 0.5 };
        row.y + 14.0 + (1.0 - n.clamp(0.0, 1.0)) * (row.h - 20.0)
    }
    fn lane_value(&self, row: &Row, y: f32) -> f32 {
        let (lo, hi, _) = range(self.set, row.track, row.lane.as_ref().unwrap());
        let n = 1.0 - ((y - row.y - 14.0) / (row.h - 20.0)).clamp(0.0, 1.0);
        lo + (hi - lo) * n
    }
    /// The handle that bends the line after a point: halfway along, where the line is.
    fn bender(&self, row: &Row, p: &[crate::model::Point], i: usize) -> Option<Point> {
        let (a, b) = (p.get(i)?, p.get(i + 1)?);
        let (x0, x1) = (self.x(a.beat), self.x(b.beat));
        let (y0, y1) = (self.lane_y(row, a.value), self.lane_y(row, b.value));
        // Nothing to bend on a flat one, and no room on a short one.
        if x1 - x0 < 28.0 || (y1 - y0).abs() < 8.0 {
            return None;
        }
        Some(Point::new((x0 + x1) / 2.0, y0 + (y1 - y0) * crate::model::bent(0.5, a.bend)))
    }
    fn lane_points(&self, row: &Row) -> &[crate::model::Point] {
        self.set
            .track(row.track)
            .and_then(|t| t.lane(row.lane.as_ref().unwrap()))
            .map(|l| l.points.as_slice())
            .unwrap_or(&[])
    }
}

impl Lanes<'_> {
    /// A clip that's held, where the pointer has it.
    fn follow(&self, drag: &mut Drag, p: Point, grid: f64, free: bool) -> Option<()> {
        match drag {
            Drag::Move { grab, start, row, by, rows, .. } => {
                let to = self.beat(p.x) - *grab;
                let s = if free { to } else { land(self.set, to, self.zoom, grid, Some(*start)) }.max(0.0);
                *by = s - *start;
                let now = self.row_at(p.y).unwrap_or(if p.y < 0.0 { 0 } else { self.rows.len().saturating_sub(1) });
                // Count only track rows.
                let tracks = |i: usize| self.rows[..i].iter().filter(|r| r.lane.is_none()).count() as i32;
                let order: Vec<u64> = self.track_rows().iter().map(|r| r.track).collect();
                (*by, *rows) = edit::as_far(self.set, self.selected, *by, tracks(now) - tracks(*row), &order);
            }
            Drag::Trim { clip, left, start, length } => {
                let (_, c) = self.set.clip(*clip)?;
                let b = self.beat(p.x);
                let b = if free { b } else { land(self.set, b, self.zoom, grid, None) };
                if *left {
                    let s = b.clamp(0.0, c.start + c.length - 0.25);
                    *start = s;
                    *length = c.start + c.length - s;
                } else {
                    *length = (b - c.start).max(0.25);
                }
            }
            _ => {}
        }
        Some(())
    }

    /// Where something let go of at `x` goes.
    fn dropped(&self, x: f32, free: bool) -> f64 {
        let b = self.beat(x);
        if free { b } else { land(self.set, b, self.zoom, self.set.snap, None) }.max(0.0)
    }

    /// How far along the view's to go, for a clip held at `x` in something this wide.
    fn past(&self, x: f32, wide: f32) -> f32 {
        const EDGE: f32 = 24.0;
        let over = if x < 0.0 { x } else { (x - (wide - EDGE)).max(0.0) };
        (over * 0.25).clamp(-16.0, 16.0)
    }

    // ---- the mouse

    /// A press on an automation lane: on a point, on the middle of a line to bend it, or for a new one.
    fn press_lane(
        &self,
        state: &mut LaneState,
        ri: usize,
        target: &Target,
        p: Point,
        double: bool,
    ) -> Option<Action<Message>> {
        let (free, grid) = (state.modifiers.alt(), self.set.snap);
        let row = &self.rows[ri];
        let pts = self.lane_points(row);
        // The nearest, of those a hand might have meant.
        let far = |q: &crate::model::Point| Point::new(self.x(q.beat), self.lane_y(row, q.value)).distance(p);
        let near =
            (0..pts.len()).filter(|i| far(&pts[*i]) < 10.0).min_by(|a, b| far(&pts[*a]).total_cmp(&far(&pts[*b])));
        if let Some(i) = near {
            if double {
                state.drag = None;
                let m = Message::RemovePoint { track: row.track, target: target.clone(), index: i };
                return Some(Action::publish(m).and_capture());
            }
            state.drag = Some(Drag::Point { row: ri, index: i, beat: pts[i].beat, value: pts[i].value });
            return Some(Action::request_redraw().and_capture());
        }
        let bend = (0..pts.len())
            .find(|i| self.bender(row, pts, *i).is_some_and(|q| (q.x - p.x).abs() < 8.0 && (q.y - p.y).abs() < 8.0));
        if let Some(i) = bend {
            if double {
                state.drag = None;
                let m = Message::BendPoint { track: row.track, target: target.clone(), index: i, bend: 0.0 };
                return Some(Action::publish(m).and_capture());
            }
            state.drag = Some(Drag::Bend { row: ri, index: i, bend: pts[i].bend });
            return Some(Action::request_redraw().and_capture());
        }
        let beat = snap(self.beat(p.x), grid, free).max(0.0);
        // One just made, pressed again to be moved, isn't to be taken off.
        state.last = None;
        let m = Message::AddPoint { track: row.track, target: target.clone(), beat, value: self.lane_value(row, p.y) };
        Some(Action::publish(m).and_capture())
    }

    /// `edge`: which end of the clip, if it's one of them: -1 or 1.
    fn press_clip(
        &self,
        state: &mut LaneState,
        (ri, clip, edge): (usize, &Clip, i8),
        p: Point,
        bounds: Rectangle,
        double: bool,
    ) -> Option<Action<Message>> {
        if double {
            state.drag = None;
            return Some(Action::publish(Message::OpenClip(clip.id)).and_capture());
        }
        if !state.modifiers.shift()
            && let Some((id, below)) = self.dots_at(p, bounds.width)
        {
            state.drag = None;
            let at = Point::new(bounds.x + below.x, bounds.y + below.y);
            let menu = Menu { at, of: MenuOf::Clip(id, None) };
            return Some(Action::publish(Message::OpenMenu(menu)).and_capture());
        }
        let pick = if state.modifiers.shift() {
            Message::ToggleClip(clip.id)
        } else if self.selected.contains(&clip.id) {
            Message::HoldClips(self.rows[ri].track)
        } else {
            Message::SelectClip(Some(clip.id))
        };
        state.drag = Some(if edge != 0 {
            Drag::Trim { clip: clip.id, left: edge < 0, start: clip.start, length: clip.length }
        } else {
            Drag::Move {
                grab: self.beat(p.x) - clip.start,
                start: clip.start,
                row: ri,
                by: 0.0,
                rows: 0,
                copy: state.modifiers.alt(),
            }
        });
        Some(Action::publish(pick).and_capture())
    }

    fn press_empty(&self, state: &mut LaneState, row: &Row, p: Point, double: bool) -> Option<Action<Message>> {
        let over = self.add_buttons(row).and_then(|b| b.iter().position(|r| r.contains(p)));
        if over == Some(1) {
            state.drag = None;
            return Some(Action::publish(Message::ReadyMade(row.track)).and_capture());
        }
        if over == Some(0) {
            state.drag = None;
            // At the first bar that's all in view.
            let (_, bar, len) = time::bar_of(self.set, self.scroll.max(0.0));
            let start = if self.scroll > bar + 1e-6 { bar + len } else { bar };
            return Some(Action::publish(Message::CreateClip { track: row.track, start }).and_capture());
        }
        if double {
            let t = self.set.track(row.track)?;
            if t.kind == Kind::Instrument {
                let (_, start, _) = time::bar_of(self.set, self.beat(p.x).max(0.0));
                return Some(Action::publish(Message::CreateClip { track: row.track, start }).and_capture());
            }
            return None;
        }
        state.drag = Some(Drag::Box { from: p, to: p });
        Some(Action::publish(Message::SelectTrack(row.track)).and_capture())
    }

    /// How much a line between two points bends, for it to go through this height halfway along.
    fn bend_to(&self, row: usize, index: usize, y: f32) -> Option<f32> {
        let r = &self.rows[row];
        let pts = self.lane_points(r);
        let (a, b) = (pts.get(index)?, pts.get(index + 1)?);
        let (y0, y1) = (self.lane_y(r, a.value), self.lane_y(r, b.value));
        // How far along it should be, halfway through.
        let t = ((y - y0) / (y1 - y0)).clamp(0.05, 0.95);
        let bend = (2.0 * (1.0 / t - 1.0).ln() / 6.0).clamp(-1.0, 1.0);
        Some(if bend.abs() < 0.04 { 0.0 } else { bend })
    }

    fn let_go(&self, state: &mut LaneState) -> Option<Action<Message>> {
        let free = state.modifiers.alt();
        let drag = state.drag.take()?;
        if state.still.take().is_some() && !matches!(drag, Drag::Box { .. }) {
            return Some(Action::request_redraw());
        }
        let message = match drag {
            Drag::Move { by, rows, copy, .. } if by != 0.0 || rows != 0 => Message::MoveClips { by, rows, copy },
            Drag::Move { .. } => return Some(Action::request_redraw()),
            Drag::Trim { clip, left, start, length } => Message::TrimClip { clip, left, start, length },
            Drag::Box { from, to } => {
                if (from.x - to.x).abs() < 3.0 && (from.y - to.y).abs() < 3.0 {
                    return Some(Action::publish(Message::Seek(
                        if free { self.beat(from.x) } else { land(self.set, self.beat(from.x), self.zoom, 0.25, None) }
                            .max(0.0),
                    )));
                }
                let (b0, b1) = (self.beat(from.x.min(to.x)), self.beat(from.x.max(to.x)));
                let (y0, y1) = (from.y.min(to.y), from.y.max(to.y));
                let ids = self
                    .rows
                    .iter()
                    .filter(|r| r.lane.is_none() && r.y + r.h > y0 && r.y < y1)
                    .filter_map(|r| self.set.track(r.track))
                    .flat_map(|t| t.clips.iter().filter(|c| c.start < b1 && c.start + c.length > b0).map(|c| c.id))
                    .collect();
                Message::SelectClips(ids)
            }
            Drag::Bend { row, index, bend } => {
                let r = &self.rows[row];
                if self.lane_points(r).get(index).is_none_or(|p| p.bend == bend) {
                    return Some(Action::request_redraw());
                }
                Message::BendPoint { track: r.track, target: r.lane.clone().unwrap(), index, bend }
            }
            Drag::Point { row, index, beat, value } => {
                let r = &self.rows[row];
                Message::MovePoint { track: r.track, target: r.lane.clone().unwrap(), index, beat, value }
            }
        };
        Some(Action::publish(message))
    }

    fn wheel(&self, state: &LaneState, p: Point, delta: &mouse::ScrollDelta) -> Option<Action<Message>> {
        let (dx, dy) = match delta {
            mouse::ScrollDelta::Lines { x, y } => (x * 40.0, y * 40.0),
            mouse::ScrollDelta::Pixels { x, y } => (*x, *y),
        };
        if state.modifiers.command() || state.modifiers.control() {
            let anchor = self.beat(p.x);
            Some(Action::publish(Message::Zoom { factor: (dy / 200.0).exp(), anchor }).and_capture())
        } else if state.modifiers.shift() || dx.abs() > dy.abs() {
            let d = if dx.abs() > dy.abs() { -dx } else { -dy };
            Some(Action::publish(Message::Scroll((d / self.zoom) as f64)).and_capture())
        } else {
            None
        }
    }

    // ---- drawing, from the back

    fn draw_rows(&self, f: &mut Frame, size: Size) {
        let (w, h) = (size.width, size.height);
        for (i, row) in self.rows.iter().enumerate() {
            let shade = if row.lane.is_some() {
                color_of(0x080a0f)
            } else if Some(row.track) == self.track {
                color_of(0x0c1019)
            } else if i % 2 == 0 {
                LANE_BG()
            } else {
                LANE_ALT()
            };
            f.fill_rectangle(Point::new(0.0, row.y), Size::new(w, row.h), shade);
            f.fill_rectangle(Point::new(0.0, row.y + row.h - 1.0), Size::new(w, 1.0), LINE());
        }
        let (la, lb) = (self.x(self.set.loop_start), self.x(self.set.loop_end));
        if self.set.looping || self.set.punch {
            f.fill_rectangle(
                Point::new(la, 0.0),
                Size::new(lb - la, h),
                alpha(if self.set.punch { ROSE() } else { VIOLET() }, 0.035),
            );
        }
    }

    /// Bars strong, beats faint, and a line where each part begins.
    fn draw_grid(&self, f: &mut Frame, size: Size) {
        let (w, h) = (size.width, size.height);
        let (first, ..) = time::bar_of(self.set, self.scroll.max(0.0));
        let mut bar = first;
        loop {
            let b = time::bar_start(self.set, bar);
            let x = self.x(b).round();
            if x > w {
                break;
            }
            f.fill_rectangle(Point::new(x, 0.0), Size::new(1.0, h), LINE());
            if self.zoom >= 12.0 {
                let (num, _) = time::meter_at_bar(self.set, bar);
                let (_, _, len) = time::bar_of(self.set, b);
                for k in 1..num {
                    let xb = self.x(b + k as f64 * len / num as f64).round();
                    f.fill_rectangle(Point::new(xb, 0.0), Size::new(1.0, h), alpha(LINE(), 0.45));
                }
            }
            bar += 1;
            if bar > first + 4000 {
                break;
            }
        }
        for m in &self.set.markers {
            f.fill_rectangle(Point::new(self.x(m.beat), 0.0), Size::new(1.0, h), alpha(MINT(), 0.25));
        }
    }

    /// On a shared effect: whose sound comes here; or how any's to.
    fn draw_who_shares(&self, f: &mut Frame, row: &Row, t: &Track) {
        // Whose sound comes here; or how any's to.
        let from: Vec<&str> =
            self.set.tracks.iter().filter(|x| x.sends.iter().any(|s| s.to == t.id)).map(|x| x.name.as_str()).collect();
        let says = match from[..] {
            [] => "Any track can go through this too: in the Mixer, press Send to\u{2026} on it".to_string(),
            [one] => format!("{one} goes through this too"),
            [one, two] => format!("{one} and {two} go through this too"),
            _ => format!("{} tracks go through this too", from.len()),
        };
        f.fill_text(Text {
            content: says,
            position: Point::new(8.0, row.y + row.h - 18.0),
            color: FAINT(),
            size: 10.0.into(),
            font: SANS,
            ..Text::default()
        });
    }

    /// An empty track says how to fill it.
    fn draw_how_to_fill(&self, f: &mut Frame, row: &Row, t: &Track) {
        let color = track_color(t.color);
        let from = match (self.set.behind(t).and_then(|id| self.set.track(id)), self.set.source(t.id)) {
            (Some(s), _) if t.kind == Kind::Audio => {
                format!("Plays one of the outputs of the plugin on {}. Mix it here", s.name)
            }
            (Some(s), _) => format!("Plays the notes the plugin on {} makes", s.name),
            (_, Some(s)) => format!("Plays what {} plays", s.name),
            _ => String::new(),
        };
        let how = match t.kind {
            _ if !from.is_empty() => from.as_str(),
            Kind::Audio if t.arm => "Ready to record: press the red button above",
            // The red button readies the chosen track itself, if none is.
            Kind::Audio if Some(t.id) == self.track && !self.set.tracks.iter().any(|t| t.arm) => {
                "Press the red button above to record here, or drag in a sound file"
            }
            Kind::Audio => "Press Rec on the left to record here, or drag in a sound file",
            _ => "",
        };
        let buttons = self.add_buttons(row).into_iter().flatten().zip(["+ Add a clip", super::panel::ready_made(t)]);
        for (r, word) in buttons {
            let shape = Path::rounded_rectangle(r.position(), r.size(), 6.0.into());
            f.fill(&shape, alpha(color, 0.14));
            f.stroke(&shape, Stroke::default().with_color(alpha(color, 0.6)).with_width(1.0));
            f.fill_text(Text {
                content: word.into(),
                position: r.center(),
                color: TEXT(),
                size: 12.0.into(),
                font: SANS,
                align_x: alignment::Horizontal::Center.into(),
                align_y: alignment::Vertical::Center,
                ..Text::default()
            });
        }
        if t.clips.is_empty() && !how.is_empty() && self.recording.is_none() {
            f.fill_text(Text {
                content: how.into(),
                position: Point::new(14.0, row.y + row.h / 2.0),
                color: if Some(t.id) == self.track { DIM() } else { FAINT() },
                size: 12.0.into(),
                font: SANS,
                align_y: alignment::Vertical::Center,
                ..Text::default()
            });
        }
    }

    fn draw_clips(&self, f: &mut Frame, state: &LaneState, row: &Row, t: &Track, w: f32) {
        let color = track_color(t.color);
        let moving = state.moving();
        for c in &t.clips {
            let sel = self.selected.contains(&c.id);
            let (mut start, mut length) = (c.start, c.length);
            if let Some(Drag::Trim { clip, start: s, length: l, .. }) = state.drag
                && clip == c.id
            {
                start = s;
                length = l;
            }
            let ghost = sel && moving.is_some_and(|(_, _, copy)| !copy);
            let r = self.clip_rect(row, start, length);
            draw_clip(f, self, r, c, t.kind, color, sel, if ghost { 0.3 } else { 1.0 }, t.mute);
            if sel
                && moving.is_none()
                && let Some(d) = self.dots(r, w)
            {
                for i in 0..3 {
                    let at = Point::new(d.center_x() + (i as f32 - 1.0) * 5.5, d.y + 9.0);
                    f.fill(&Path::circle(at, 1.6), TEXT());
                }
            }
        }
    }

    /// The rows of the tracks themselves, without their automation.
    fn track_rows(&self) -> Vec<&Row> {
        self.rows.iter().filter(|r| r.lane.is_none()).collect()
    }

    /// The clips that are being moved, where they'd go.
    fn draw_carried(&self, f: &mut Frame, by: f64, rows: i32) {
        let track_rows = self.track_rows();
        for t in &self.set.tracks {
            let Some(from) = track_rows.iter().position(|r| r.track == t.id) else { continue };
            let to = (from as i32 + rows).clamp(0, track_rows.len() as i32 - 1) as usize;
            for c in t.clips.iter().filter(|c| self.selected.contains(&c.id)) {
                let r = self.clip_rect(track_rows[to], c.start + by, c.length);
                draw_clip(f, self, r, c, t.kind, track_color(t.color), true, 0.9, false);
            }
        }
    }

    /// Where the clip that's held would start, or how long the one that's stretched would be.
    fn label(&self, state: &LaneState) -> Option<Label<'_>> {
        let track_rows = self.track_rows();
        match (&state.drag, state.moving()) {
            (Some(Drag::Move { start, row, by, rows, .. }), Some(_)) => {
                let (said, on) = place(self.set, start + by);
                let from = self.rows[..*row].iter().filter(|r| r.lane.is_none()).count() as i32;
                let r = track_rows[(from + rows).clamp(0, track_rows.len() as i32 - 1) as usize];
                Some(Label { row: r, beat: start + by, words: format!("Starts at {said}"), on_the_beat: on })
            }
            (Some(Drag::Trim { clip, left, start, length }), _) if state.still.is_none() => {
                let edge = if *left { *start } else { start + length };
                let row = self.set.clip(*clip).and_then(|(t, _)| track_rows.iter().find(|r| r.track == t.id));
                row.map(|r| Label {
                    row: r,
                    beat: edge,
                    words: how_long(self.set, *start, *length),
                    on_the_beat: place(self.set, edge).1,
                })
            }
            _ => None,
        }
    }

    fn draw_label(&self, f: &mut Frame, size: Size, label: Label) {
        let (w, h) = (size.width, size.height);
        let color = if label.on_the_beat { MINT() } else { AMBER() };
        let x = self.x(label.beat);
        f.fill_rectangle(Point::new(x - 1.0, 0.0), Size::new(2.0, h), alpha(color, 0.8));
        let size = Size::new(label.words.chars().count() as f32 * 5.8 + 14.0, 20.0);
        let at = Point::new(x.min(w - size.width - 4.0).max(4.0), label.row.y + label.row.h - 26.0);
        let tag = Path::rounded_rectangle(at, size, 4.0.into());
        f.fill(&tag, BG());
        f.stroke(&tag, Stroke::default().with_width(1.0).with_color(color));
        f.fill_text(Text {
            content: label.words,
            position: Point::new(at.x + 7.0, at.y + 3.5),
            color: TEXT(),
            size: 11.0.into(),
            font: SANS,
            ..Text::default()
        });
    }

    fn draw_recording(&self, f: &mut Frame, from: f64, to: f64) {
        let (x0, x1) = (self.x(from), self.x(to));
        for row in self.rows.iter().filter(|r| r.lane.is_none()) {
            if self.set.track(row.track).is_some_and(|t| t.arm) {
                f.fill_rectangle(
                    Point::new(x0, row.y + 3.0),
                    Size::new((x1 - x0).max(1.0), row.h - 6.0),
                    alpha(ROSE(), 0.25),
                );
                // What's heard, as it comes: a straight line is a microphone that hears nothing.
                let Some((_, wave)) = self.waves.iter().find(|w| w.0 == row.track) else { continue };
                let each = self.zoom as f64 * self.set.tempo / 60.0 / 50.0;
                let (mid, tall) = (row.y + row.h / 2.0, row.h / 2.0 - 8.0);
                for (i, v) in wave.iter().rev().enumerate() {
                    let x = x1 - (i as f64 * each) as f32;
                    if x < 0.0 {
                        break;
                    }
                    let up = (v.sqrt() * tall).clamp(0.75, tall);
                    f.fill_rectangle(Point::new(x, mid - up), Size::new((each as f32).max(1.0), up * 2.0), ROSE());
                }
            }
        }
    }

    fn draw_playhead(&self, f: &mut Frame, size: Size) {
        let (w, h) = (size.width, size.height);
        let px = self.x(self.playhead).round();
        if px >= -1.0 && px <= w {
            f.fill_rectangle(Point::new(px - 3.0, 0.0), Size::new(7.5, h), alpha(TEXT(), 0.09));
            f.fill_rectangle(Point::new(px, 0.0), Size::new(1.5, h), TEXT());
        }
    }

    /// Where what's being dragged here would go.
    fn draw_held(&self, f: &mut Frame, size: Size, what: &Hear, p: Point) {
        let (w, h) = (size.width, size.height);
        let on = self.row_at(p.y).map(|i| &self.rows[i]);
        let on = on.and_then(|r| Some((r, self.set.track(r.track).filter(|t| what.suits(t))?)));
        let (y, tall) =
            on.map_or_else(|| self.rows.last().map_or((0.0, h), |r| (r.y + r.h, h - r.y - r.h)), |(r, _)| (r.y, r.h));
        f.fill_rectangle(Point::new(0.0, y), Size::new(w, tall), alpha(MINT(), 0.1));
        // A sound is for the whole track: only what has notes or a recording goes somewhere.
        let sound = what.whole();
        let beat = self.dropped(p.x, false);
        let x = match what {
            Hear::Sound(_) | Hear::Plugin { .. } => p.x,
            // A ready-made part starts with a bar.
            Hear::Pattern(_) => self.x(time::bar_of(self.set, beat).1),
            Hear::File(_) => self.x(beat),
        };
        if !sound {
            f.fill_rectangle(Point::new(x, y), Size::new(2.0, tall), MINT());
        }
        let name = what.name();
        f.fill_text(Text {
            content: match on {
                None if what.effect() => format!("{name} goes on a track"),
                Some((_, t)) if what.effect() => format!("{name} on {}", t.name),
                Some((_, t)) if sound => format!("{} will play {name}", t.name),
                Some(_) => name,
                None => format!("{name}, on a track of its own"),
            },
            position: Point::new(x + 9.0, y + 8.0),
            color: TEXT(),
            size: 12.0.into(),
            font: SANS,
            ..Text::default()
        });
    }
}

impl LaneState {
    /// How far the chosen clips have been moved, along and down, and whether they're to be copied.
    fn moving(&self) -> Option<(f64, i32, bool)> {
        match self.drag {
            Some(Drag::Move { by, rows, copy, .. }) if by != 0.0 || rows != 0 => Some((by, rows, copy)),
            _ => None,
        }
    }
}

/// What's said beside a clip as it's dragged.
struct Label<'a> {
    row: &'a Row,
    beat: f64,
    words: String,
    on_the_beat: bool,
}

impl canvas::Program<Message> for Lanes<'_> {
    type State = LaneState;

    fn update(
        &self,
        state: &mut LaneState,
        event: &Event,
        bounds: Rectangle,
        cursor: Cursor,
    ) -> Option<Action<Message>> {
        if let Event::Keyboard(keyboard::Event::ModifiersChanged(m)) = event {
            state.modifiers = *m;
            return None;
        }
        // Something from Browse, let go of over a track, or under them all.
        if self.holding.is_some() {
            return match event {
                Event::Mouse(mouse::Event::ButtonReleased(Button::Left)) => {
                    let p = cursor.position_in(bounds)?;
                    let track = self.row_at(p.y).map(|i| self.rows[i].track);
                    let beat = self.dropped(p.x, state.modifiers.alt());
                    Some(Action::publish(Message::DropOn(track, beat)).and_capture())
                }
                Event::Mouse(mouse::Event::CursorMoved { .. }) => Some(Action::request_redraw()),
                _ => None,
            };
        }
        // Never mind
        if state.drag.is_some()
            && matches!(
                event,
                Event::Keyboard(keyboard::Event::KeyPressed {
                    key: keyboard::Key::Named(keyboard::key::Named::Escape),
                    ..
                })
            )
        {
            state.drag = None;
            return Some(Action::request_redraw().and_capture());
        }
        // A drag goes on past the edges, where the pointer's over something else.
        let cursor = if state.drag.is_some() { cursor.land() } else { cursor };
        if let Event::Mouse(mouse::Event::ButtonPressed(Button::Left)) = event {
            state.still = cursor.position();
        }
        let free = state.modifiers.alt();
        let grid = self.set.snap;
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(Button::Right)) => {
                let p = cursor.position_in(bounds)?;
                let at = cursor.position()?;
                let of = match (self.hit(p), self.row_at(p.y).map(|i| &self.rows[i])) {
                    (Some((_, c, _)), _) => MenuOf::Clip(c.id, Some(self.beat(p.x))),
                    (_, Some(r)) if r.lane.is_none() => MenuOf::Lane(r.track, self.beat(p.x).max(0.0)),
                    _ => return None,
                };
                Some(Action::publish(Message::OpenMenu(Menu { at, of })).and_capture())
            }
            Event::Mouse(mouse::Event::ButtonPressed(Button::Left)) => {
                let p = cursor.position_in(bounds)?;
                let click = Click::new(p, state.last);
                state.last = Some(click);
                let double = click.double;
                let ri = self.row_at(p.y);
                // Automation lanes
                if let Some(ri) = ri
                    && let Some(target) = &self.rows[ri].lane
                {
                    return self.press_lane(state, ri, target, p, double);
                }
                if let Some((ri, clip, edge)) = self.hit(p) {
                    return self.press_clip(state, (ri, clip, edge), p, bounds, double);
                }
                if let Some(ri) = ri {
                    return self.press_empty(state, &self.rows[ri], p, double);
                }
                state.drag = Some(Drag::Box { from: p, to: p });
                Some(Action::publish(Message::SelectClip(None)).and_capture())
            }
            // Held at the edge of what's in view, a clip takes the view along.
            Event::Window(iced::window::Event::RedrawRequested(_))
                if state.still.is_none() && matches!(state.drag, Some(Drag::Move { .. } | Drag::Trim { .. })) =>
            {
                let p = cursor.position_from(bounds.position())?;
                self.follow(state.drag.as_mut()?, p, grid, free)?;
                let by = self.past(p.x, bounds.width);
                if by == 0.0 || by < 0.0 && self.scroll <= 0.0 {
                    return None;
                }
                Some(Action::publish(Message::Scroll((by / self.zoom) as f64)))
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                let drag = state.drag.as_mut()?;
                if let (Some(from), Some(to)) = (state.still, cursor.position())
                    && !matches!(drag, Drag::Box { .. })
                    && from.distance(to) < SHAKE
                {
                    return None;
                }
                state.still = None;
                let p = cursor.position_from(bounds.position())?;
                match drag {
                    Drag::Move { .. } | Drag::Trim { .. } => self.follow(drag, p, grid, free)?,
                    Drag::Box { to, .. } => *to = p,
                    Drag::Bend { row, index, bend } => {
                        *bend = self.bend_to(*row, *index, p.y)?;
                    }
                    Drag::Point { row, beat, value, .. } => {
                        let r = &self.rows[*row];
                        *beat = snap(self.beat(p.x), grid, free).max(0.0);
                        *value = self.lane_value(r, p.y);
                    }
                }
                Some(Action::request_redraw())
            }
            Event::Mouse(mouse::Event::ButtonReleased(Button::Left)) => self.let_go(state),
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                self.wheel(state, cursor.position_in(bounds)?, delta)
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        state: &LaneState,
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        cursor: Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let (f, size) = (&mut frame, bounds.size());
        f.fill_rectangle(Point::ORIGIN, size, BG());
        self.draw_rows(f, size);
        self.draw_grid(f, size);
        for (i, row) in self.rows.iter().enumerate() {
            // A clip being moved can come from a row that's out of sight.
            let in_sight = row.y <= self.seen.1 && row.y + row.h >= self.seen.0;
            let Some(track) = self.set.track(row.track).filter(|_| in_sight || state.moving().is_some()) else {
                continue;
            };
            if let Some(target) = &row.lane {
                draw_lane(f, self, row, i, target, track_color(track.color), state);
                continue;
            }
            if track.kind == Kind::Return {
                self.draw_who_shares(f, row, track);
            }
            self.draw_how_to_fill(f, row, track);
            self.draw_clips(f, state, row, track, size.width);
        }
        if let Some((by, rows, _)) = state.moving() {
            self.draw_carried(f, by, rows);
        }
        if let Some(label) = self.label(state) {
            self.draw_label(f, size, label);
        }
        if let Some(Drag::Box { from, to }) = state.drag {
            draw_box(f, from, to);
        }
        if let Some((from, to)) = self.recording {
            self.draw_recording(f, from, to);
        }
        self.draw_playhead(f, size);
        if let (Some(what), Some(p)) = (&self.holding, cursor.position_in(bounds)) {
            self.draw_held(f, size, what, p);
        }
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(&self, state: &LaneState, bounds: Rectangle, cursor: Cursor) -> Interaction {
        match state.drag {
            Some(Drag::Bend { .. }) => return Interaction::ResizingVertically,
            Some(Drag::Move { .. }) | Some(Drag::Point { .. }) => return Interaction::Grabbing,
            Some(Drag::Trim { .. }) => return Interaction::ResizingHorizontally,
            _ => {}
        }
        let Some(p) = cursor.position_in(bounds) else { return Interaction::default() };
        if self.holding.is_some() {
            return Interaction::Grabbing;
        }
        match self.hit(p) {
            Some(_) if self.dots_at(p, bounds.width).is_some() => Interaction::Pointer,
            Some((_, _, e)) if e != 0 => Interaction::ResizingHorizontally,
            Some(_) => Interaction::Grab,
            None if self.rows.iter().any(|r| self.add_buttons(r).is_some_and(|b| b.iter().any(|b| b.contains(p)))) => {
                Interaction::Pointer
            }
            None => Interaction::Crosshair,
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_clip(
    f: &mut Frame,
    l: &Lanes,
    r: Rectangle,
    c: &Clip,
    kind: Kind,
    color: Color,
    selected: bool,
    opacity: f32,
    muted: bool,
) {
    let color = if muted || c.mute { DIM() } else { c.color.map(track_color).unwrap_or(color) };
    let body = Path::rounded_rectangle(r.position(), r.size(), 3.0.into());
    // What's behind it, like the grid, would be mistaken for notes.
    f.fill(&body, alpha(BG(), 0.8 * opacity));
    f.fill(&body, alpha(color, if selected { 0.17 } else { 0.08 } * opacity));
    let head = 15.0f32.min(r.height / 3.0);
    if selected && !paper() {
        for (w, a) in [(9.0, 0.06), (5.0, 0.13)] {
            f.stroke(&body, Stroke::default().with_width(w).with_color(alpha(color, a * opacity)));
        }
    }
    let edge = if selected { mix(color, TEXT(), 0.45) } else { alpha(color, 0.6) };
    let edge = Color { a: edge.a * opacity, ..edge };
    f.stroke(&body, Stroke::default().with_width(if selected { 1.5 } else { 1.0 }).with_color(edge));
    let fits = ((r.width - if selected { 44.0 } else { 12.0 }) / 6.0).max(0.0) as usize;
    // Others to choose from are said, or nobody would know they're there.
    let called = match (c.takes.len(), c.playing()) {
        (0 | 1, _) => c.name.clone(),
        // Which one is what tells the pieces of a recording apart, so there's room for it first.
        (n, Some(i)) if c.name == "Recording" => format!("Take {} of {n}", i + 1),
        (n, Some(i)) => format!("{} · Take {} of {n}", c.name, i + 1),
        (n, None) => format!("{} · {n} takes", c.name),
    };
    let name: String = if called.chars().count() > fits {
        called.chars().take(fits.saturating_sub(1)).chain(std::iter::once('…')).collect()
    } else {
        called
    };
    let named = r.x + 5.0 + name.chars().count() as f32 * 6.2;
    f.fill_text(Text {
        content: name,
        position: Point::new(r.x + 5.0, r.y + 1.5),
        color: alpha(if selected { TEXT() } else { color }, opacity),
        size: 10.5.into(),
        font: SANS,
        ..Text::default()
    });
    let (top, height) = (r.y + head + 3.0, r.height - head - 6.0);
    if c.looped.is_some() {
        // A notch where it goes round again.
        let long = Clip { length: r.width as f64 / l.zoom as f64, notes: vec![], moved: vec![], ..c.clone() };
        for p in long.passes(0.0, long.length).skip(1) {
            let x = r.x + (p.at * l.zoom as f64) as f32;
            // Never through its name.
            let under = if x - 5.0 < named { head } else { 1.0 };
            let line = Size::new(1.0, r.height - 1.0 - under);
            f.fill_rectangle(Point::new(x, r.y + under), line, alpha(color, 0.35 * opacity));
            if x - 5.0 < named {
                continue;
            }
            let notch = Path::new(|b| {
                b.move_to(Point::new(x - 4.0, r.y + 1.0));
                b.line_to(Point::new(x + 5.0, r.y + 1.0));
                b.line_to(Point::new(x + 0.5, r.y + 6.0));
                b.close();
            });
            f.fill(&notch, alpha(color, 0.8 * opacity));
        }
    }
    if let Some(part) = &c.audio {
        // The waveform, from the pool's overview.
        let Some(sound) = l.pool.sounds.get(&part.sound) else {
            // A short clip has room only for its name.
            if r.width < 46.0 {
                return;
            }
            f.fill_text(Text {
                content: "missing".into(),
                position: Point::new(r.x + 5.0, top),
                color: ROSE(),
                size: 10.0.into(),
                font: SANS,
                ..Text::default()
            });
            return;
        };
        let rate = l.pool.rate.max(1.0);
        let mid = top + height / 2.0;
        let g = 10f32.powf(part.gain / 20.0);
        let mut x = r.x.max(0.0);
        let end = (r.x + r.width).min(f.width());
        // All there is between one dot and the next, or a short hit would be there at one zoom and not at
        // another.
        let slice = |x: f32| {
            let into = (l.beat(x) - c.start).max(0.0);
            let into = if c.looped.is_some() { c.content_at(into) } else { into };
            (crate::stretch::sound_at(l.set, c, part, into) * rate).max(0.0) as usize / crate::pool::PEAK
        };
        let mut next = slice(x);
        while x < end {
            let at = next;
            next = slice(x + 1.0);
            // Where it goes round again, or is turned about, the next is before it.
            let to = if next > at && next - at < 4096 { next } else { at + 1 };
            if let Some(some) = sound.peaks.get(at..to.min(sound.peaks.len())).filter(|s| !s.is_empty()) {
                let (lo, hi) = some.iter().fold((0f32, 0f32), |m, p| (m.0.min(p.0), m.1.max(p.1)));
                let y0 = mid - (hi * g).clamp(-1.0, 1.0) * height / 2.0;
                let y1 = mid - (lo * g).clamp(-1.0, 1.0) * height / 2.0;
                f.fill_rectangle(Point::new(x, y0), Size::new(1.0, (y1 - y0).max(1.0)), alpha(color, 0.9 * opacity));
            }
            x += 1.0;
        }
        let fx = |beats: f64| (beats * l.zoom as f64) as f32;
        let line = Stroke::default().with_width(1.0).with_color(TEXT());
        if part.fade_in > 0.0 {
            f.stroke(&Path::line(Point::new(r.x, r.y + r.height), Point::new(r.x + fx(part.fade_in), top)), line);
        }
        if part.fade_out > 0.0 {
            f.stroke(
                &Path::line(
                    Point::new(r.x + r.width - fx(part.fade_out), top),
                    Point::new(r.x + r.width, r.y + r.height),
                ),
                line,
            );
        }
        return;
    }
    if kind != Kind::Instrument || c.notes.is_empty() {
        return;
    }
    let lo = c.notes.iter().map(|n| n.key).min().unwrap_or(60) as f32;
    let hi = c.notes.iter().map(|n| n.key).max().unwrap_or(60) as f32;
    let span = (hi - lo).max(11.0);
    let row = (height / (span + 1.0)).clamp(2.0, 5.0);
    let ppb = l.zoom as f64;
    let shown = r.width as f64 / ppb;
    // As long as it's being dragged to.
    let long = Clip { length: shown, notes: vec![], moved: vec![], ..c.clone() };
    for (p, n) in long.passes(0.0, shown).flat_map(|p| c.notes.iter().map(move |n| (p, n))) {
        if n.start < p.from - 1e-9 || n.start >= p.to - 1e-9 {
            continue;
        }
        let opacity = if p.round > 0 { opacity * 0.6 } else { opacity };
        let x = r.x + ((p.at + n.start - p.from) * ppb) as f32;
        let len = ((n.length.min(p.to - n.start)) * ppb) as f32;
        let y = top + (hi + (span - (hi - lo)) / 2.0 - n.key as f32) / span * (height - row);
        let (at, size) = (Point::new(x, y), Size::new((len - 1.0).max(1.5), row));
        if !paper() {
            let round = Size::new(size.width + 4.0, row + 4.0);
            f.fill_rectangle(at - iced::Vector::new(2.0, 2.0), round, alpha(color, 0.13 * opacity));
        }
        f.fill_rectangle(at, size, alpha(mix(color, TEXT(), 0.15), (0.55 + 0.45 * n.velocity) * opacity));
    }
}

fn draw_lane(f: &mut Frame, l: &Lanes, row: &Row, ri: usize, target: &Target, color: Color, state: &LaneState) {
    let Some(t) = l.set.track(row.track) else { return };
    let lane = t.lane(target);
    let on = lane.is_none_or(|x| x.on);
    let mut pts: Vec<crate::model::Point> = lane.map(|x| x.points.clone()).unwrap_or_default();
    if let Some(Drag::Point { row: r, index, beat, value }) = state.drag
        && r == ri
        && index < pts.len()
    {
        pts[index] = crate::model::Point { beat, value, ..pts[index] };
        pts.sort_by(|a, b| a.beat.total_cmp(&b.beat));
    }
    if let Some(Drag::Bend { row: r, index, bend }) = state.drag
        && r == ri
        && let Some(p) = pts.get_mut(index)
    {
        p.bend = bend;
    }
    let c = if on { color } else { DIM() };
    if l.lane_points(row).is_empty() {
        f.fill_text(Text {
            content: "Click to add points: the control follows the line between them".into(),
            position: Point::new(14.0, row.y + row.h / 2.0 + 4.0),
            color: DIM(),
            size: 11.0.into(),
            font: SANS,
            align_y: alignment::Vertical::Center,
            ..Text::default()
        });
    }
    f.fill_text(Text {
        content: target_name(l.set, row.track, target),
        position: Point::new(6.0, row.y + 2.0),
        color: c,
        size: 10.0.into(),
        font: SANS,
        ..Text::default()
    });
    let w = f.width();
    if pts.is_empty() {
        let (_, _, def) = range(l.set, row.track, target);
        let y = l.lane_y(row, def);
        f.stroke(
            &Path::line(Point::new(0.0, y), Point::new(w, y)),
            Stroke::default().with_width(1.0).with_color(alpha(c, 0.3)),
        );
        return;
    }
    let path = Path::new(|b| {
        b.move_to(Point::new(0.0, l.lane_y(row, pts[0].value)));
        for (i, p) in pts.iter().enumerate() {
            let (x, y) = (l.x(p.beat), l.lane_y(row, p.value));
            b.line_to(Point::new(x, y));
            if let Some(next) = pts.get(i + 1).filter(|_| p.bend != 0.0) {
                let (x1, y1) = (l.x(next.beat), l.lane_y(row, next.value));
                for k in 1..24 {
                    let t = k as f32 / 24.0;
                    b.line_to(Point::new(x + (x1 - x) * t, y + (y1 - y) * crate::model::bent(t, p.bend)));
                }
            }
        }
        b.line_to(Point::new(w, l.lane_y(row, pts[pts.len() - 1].value)));
    });
    f.stroke(&path, Stroke::default().with_width(1.5).with_color(c));
    for q in (0..pts.len()).filter_map(|i| l.bender(row, &pts, i)) {
        let ring = Path::circle(q, 3.5);
        f.fill(&ring, BG());
        f.stroke(&ring, Stroke::default().with_width(1.0).with_color(alpha(c, 0.8)));
    }
    for p in &pts {
        f.fill(&Path::circle(Point::new(l.x(p.beat), l.lane_y(row, p.value)), 3.5), c);
    }
}

fn color_of(hex: u32) -> Color {
    super::style::ink(Color::from_rgb8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8))
}

#[allow(unused)]
const _ALIGN: alignment::Horizontal = alignment::Horizontal::Left;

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
