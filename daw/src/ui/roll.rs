// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The piano roll: one clip's notes on a grid of keys, the clip fitted to the width, with a
//! velocity lane under it. Click an empty cell to add a note (drag to draw it longer); click a
//! note to select it (shift adds), drag the selection to move it (alt copies), drag a note's
//! right edge to resize the selection, double-click a note to delete it; shift-drag on empty
//! space selects with a box. In the velocity lane, drag a note's bar to set how hard it plays.
//! The keys on the left play the track; a Kit track names its pads there instead. Notes of the
//! chosen scale are shaded. Scroll moves up and down the keyboard.

use super::widgets::{Click, draw_box};
use iced::mouse::{self, Button, Cursor, Interaction};
use iced::widget::canvas::{self, Action, Event, Frame, Geometry, Path, Stroke, Text};
use iced::{Color, Point, Rectangle, Renderer, Size, Theme, alignment, keyboard};

use super::Message;
use super::neon::mix;
use super::style::*;
use crate::instrument::Expression;
use crate::model::{Clip, Ctl, Looped, Note, Point as At, along};

pub const KEYS: f32 = 72.0;
pub const NOTE_ROW: f32 = 14.0;
pub const VEL: f32 = 64.0;
/// The bar over the notes of a clip that goes round.
const HEAD: f32 = 16.0;

/// What the strip under the notes shows, and draws.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Under {
    #[default]
    Velocity,
    Moved(Ctl),
    /// A control of the track that the clip moves, by where it is in its list.
    Carried(usize),
    /// Each note's own
    Touch(Expression),
}

impl std::fmt::Display for Under {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Under::Velocity => f.write_str("How hard"),
            Under::Moved(c) => f.write_str(&c.name()),
            Under::Carried(_) => f.write_str("A control"),
            Under::Touch(Expression::Bend) => f.write_str("Bend, by note"),
            Under::Touch(Expression::Pressure) => f.write_str("Pressure, by note"),
            Under::Touch(Expression::Slide) => f.write_str("Slide, by note"),
        }
    }
}

impl Under {
    /// The bottom and top of the strip.
    pub fn range(self) -> (f32, f32) {
        match self {
            Under::Moved(c) => (c.low(), 1.0),
            Under::Touch(Expression::Bend) => (-12.0, 12.0),
            _ => (0.0, 1.0),
        }
    }
    /// Those worth offering for a clip: the usual ones, and what it has.
    pub fn all(clip: &Clip, mpe: bool) -> Vec<Under> {
        let mut v = vec![Under::Velocity, Under::Moved(Ctl::Bend), Under::Moved(Ctl::WHEEL)];
        for m in &clip.moved {
            if !v.contains(&Under::Moved(m.ctl)) {
                v.push(Under::Moved(m.ctl));
            }
        }
        v.extend((0..clip.carries.len()).map(Under::Carried));
        if mpe || clip.notes.iter().any(|n| n.touch.is_some()) {
            v.extend(Expression::ALL.map(Under::Touch));
        }
        v
    }
}

/// A first bass line to fill in: keys and the beats they're on. It fits the first beat, and
/// itself.
pub const FIRST_BASS: &[(u8, f64)] = &[(45, 0.0), (45, 1.5), (48, 2.0), (43, 3.0)];

pub struct Roll<'a> {
    pub clip: &'a Clip,
    pub color: Color,
    /// The key at the top row.
    pub top: u8,
    pub selected: &'a [usize],
    /// Pad names by note, for a Kit track.
    pub pads: Option<&'a [(u8, String)]>,
    pub beats_per_bar: u32,
    /// The playhead inside the clip (beats), if it's there.
    pub playhead: Option<f64>,
    /// The grid, in beats.
    pub grid: f64,
    /// The scale: its root (0 = C) and which of the twelve are in it.
    pub scale: Option<(u8, [bool; 12])>,
    /// Where step input puts the next note.
    pub step: Option<f64>,
    pub under: Under,
    pub under_name: String,
    /// Notes to outline, for someone who doesn't know where to begin.
    pub try_these: &'a [(u8, f64)],
    /// It's being played into.
    pub recording: bool,
    /// Only this much of it goes round.
    pub round: Option<(f64, f64)>,
    /// Clips edited along with it: each, its colour, and how far after this one it starts.
    pub others: Vec<(&'a Clip, Color, f64)>,
}

#[derive(Clone)]
enum Drag {
    /// A line drawn in the strip, over the clip's beats.
    Line(Vec<At>),
    /// An end of the part that repeats, or all of it.
    Loop {
        end: Part,
        grab: f64,
        now: Looped,
    },
    /// A line put back to rest.
    Wipe {
        from: f64,
        to: f64,
    },
    New {
        key: u8,
        start: f64,
        length: f64,
    },
    Move {
        grab: f64,
        key: u8,
        start: f64,
        origin_key: u8,
        origin_start: f64,
        copy: bool,
    },
    Resize {
        index: usize,
        length: f64,
    },
    Key(u8),
    Box {
        from: Point,
        to: Point,
    },
    Velocity {
        index: usize,
        value: f32,
    },
}

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Start,
    End,
    All,
}

#[derive(Default)]
pub struct State {
    drag: Option<Drag>,
    last: Option<Click>,
    /// The length the last drawn note had, for the next.
    length: Option<f64>,
    modifiers: keyboard::Modifiers,
    /// Where the button went down, until it's plain that something's being dragged.
    still: Option<Point>,
    /// Where a note's being drawn from. Drawn sideways it's a longer note; down or up over other
    /// rows, a box round the notes there.
    drawn: Option<(Point, u8, f64)>,
}

pub const NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

pub fn key_name(k: u8) -> String {
    format!("{}{}", NAMES[k as usize % 12], k as i32 / 12 - 2)
}

fn black(k: u8) -> bool {
    matches!(k % 12, 1 | 3 | 6 | 8 | 10)
}

impl Roll<'_> {
    fn notes_h(&self, bounds: Rectangle) -> f32 {
        (bounds.height - VEL).max(NOTE_ROW * 4.0)
    }
    fn ppb(&self, bounds: Rectangle) -> f64 {
        ((bounds.width - KEYS) as f64 / self.clip.extent()).max(1.0)
    }
    fn beat(&self, bounds: Rectangle, x: f32) -> f64 {
        ((x - KEYS) as f64 / self.ppb(bounds)).clamp(0.0, self.clip.extent())
    }
    fn x(&self, bounds: Rectangle, b: f64) -> f32 {
        KEYS + (b * self.ppb(bounds)) as f32
    }
    fn head(&self) -> f32 {
        if self.clip.looped.is_some() { HEAD } else { 0.0 }
    }
    fn key(&self, y: f32) -> u8 {
        (self.top as i32 - ((y - self.head()) / NOTE_ROW).floor() as i32).clamp(0, 127) as u8
    }
    fn y(&self, key: u8) -> f32 {
        (self.top as f32 - key as f32) * NOTE_ROW + self.head()
    }
    fn hit(&self, bounds: Rectangle, p: Point) -> Option<(usize, bool)> {
        if p.y >= self.notes_h(bounds) || p.y < self.head() {
            return None;
        }
        self.clip.notes.iter().enumerate().rev().find_map(|(i, n)| {
            let (x0, x1) = (self.x(bounds, n.start), self.x(bounds, (n.start + n.length).min(self.clip.extent())));
            let y = self.y(n.key);
            (p.x >= x0 && p.x <= x1 && p.y >= y && p.y < y + NOTE_ROW)
                .then(|| (i, p.x > x1 - super::timeline::edge(x1 - x0)))
        })
    }
    fn snap(&self, b: f64, free: bool) -> f64 {
        if free || self.grid <= 0.0 { b } else { (b / self.grid).round() * self.grid }
    }
    fn floor(&self, b: f64, free: bool) -> f64 {
        if free || self.grid <= 0.0 { b } else { (b / self.grid + 1e-9).floor() * self.grid }
    }
    /// Where a pointer is in the strip under the notes: the beat, and the value there.
    fn under_at(&self, bounds: Rectangle, p: Point) -> At {
        let (lo, hi) = self.under.range();
        let t = 1.0 - ((p.y - self.notes_h(bounds) - 6.0) / (VEL - 10.0)).clamp(0.0, 1.0);
        let mut value = lo + (hi - lo) * t;
        // A bend is easy to put back in the middle.
        if lo < 0.0 && value.abs() < (hi - lo) * 0.05 {
            value = 0.0;
        }
        At { beat: self.beat(bounds, p.x), value, bend: 0.0 }
    }
    fn under_y(&self, bounds: Rectangle, v: f32) -> f32 {
        let (lo, hi) = self.under.range();
        self.vel_y(bounds, (v - lo) / (hi - lo))
    }
    fn vel_y(&self, bounds: Rectangle, v: f32) -> f32 {
        let top = self.notes_h(bounds) + 6.0;
        top + (1.0 - v.clamp(0.0, 1.0)) * (VEL - 10.0)
    }
}

/// The key for the top row, of `rows`, to have as many of these keys in sight as can be, with as
/// much room over them as under.
pub fn best_top(keys: &[u8], rows: i32) -> u8 {
    let seen = |top: i32| keys.iter().map(|k| *k as i32).filter(move |k| (top - rows + 1..=top).contains(k));
    let top = keys.iter().map(|k| *k as i32).max_by_key(|t| (seen(*t).count(), *t)).unwrap_or(69);
    let (lo, hi) = seen(top).fold((top, top), |(lo, hi), k| (lo.min(k), hi.max(k)));
    (hi + (rows - (hi - lo + 1)) / 2).clamp(12, 127) as u8
}

impl Roll<'_> {
    /// Whole rows in sight.
    fn rows(&self, bounds: Rectangle) -> i32 {
        ((self.notes_h(bounds) - self.head()) / NOTE_ROW).floor().max(1.0) as i32
    }
    /// Notes out of sight, over the top and under the bottom: how many, what's pressed to go to
    /// them, and how many rows that is.
    fn away(&self, bounds: Rectangle) -> [Option<(usize, Rectangle, i32)>; 2] {
        let (top, rows) = (self.top as i32, self.rows(bounds));
        let keys = || self.clip.notes.iter().map(|n| n.key as i32);
        let at = |y| Rectangle::new(Point::new(bounds.width - 142.0, y), Size::new(132.0, 22.0));
        // A page at a time, so none's passed over.
        let page = (rows - 2).max(1);
        let over = keys().filter(|k| *k > top).count();
        let under = keys().filter(|k| *k <= top - rows).count();
        [
            (over > 0).then(|| (over, at(self.head() + 5.0), (keys().max().unwrap_or(top) - top + 1).min(page))),
            (under > 0).then(|| {
                let by = (top - rows + 1) - keys().min().unwrap_or(top) + 1;
                (under, at(self.notes_h(bounds) - 27.0), -by.min(page))
            }),
        ]
    }
}

impl Roll<'_> {
    /// What of the bar over the notes is at `x`.
    fn loop_part(&self, bounds: Rectangle, x: f32) -> Part {
        let Some(l) = self.clip.looped else { return Part::All };
        let (x0, x1) = (self.x(bounds, l.start), self.x(bounds, l.end));
        let near = (x1 - x0) * 0.25;
        match x {
            _ if (x - x1).abs() < near.min(12.0) || x > x1 => Part::End,
            _ if (x - x0).abs() < near.min(12.0) || x < x0 => Part::Start,
            _ => Part::All,
        }
    }

    // ---- the mouse

    fn right_press(&self, state: &mut State, bounds: Rectangle, p: Point) -> Option<Action<Message>> {
        let notes_h = self.notes_h(bounds);
        if p.y >= notes_h && p.x >= KEYS && self.under != Under::Velocity {
            let b = self.beat(bounds, p.x);
            state.drag = Some(Drag::Wipe { from: b, to: b });
            return Some(Action::request_redraw().and_capture());
        }
        if p.x < KEYS || p.y >= notes_h {
            return None;
        }
        // What can be done to the note, or to them all, as a right-click says anywhere.
        state.drag = None;
        Some(Action::publish(Message::NoteMenu(self.hit(bounds, p).map(|(i, _)| i))).and_capture())
    }

    fn press(&self, state: &mut State, bounds: Rectangle, p: Point) -> Option<Action<Message>> {
        let notes_h = self.notes_h(bounds);
        let click = Click::new(p, state.last);
        state.last = Some(click);
        if p.y >= notes_h {
            return self.press_strip(state, bounds, p);
        }
        if let Some(now) = self.clip.looped
            && p.y < HEAD
        {
            if p.x < KEYS {
                return None;
            }
            let end = self.loop_part(bounds, p.x);
            state.drag = Some(Drag::Loop { end, grab: self.beat(bounds, p.x), now });
            return Some(Action::request_redraw().and_capture());
        }
        if let Some((_, _, by)) = self.away(bounds).into_iter().flatten().find(|(_, r, _)| r.contains(p)) {
            state.drag = None;
            state.last = None;
            return Some(Action::publish(Message::RollScroll(by)).and_capture());
        }
        let key = self.key(p.y);
        if p.x < KEYS {
            state.drag = Some(Drag::Key(key));
            return Some(Action::publish(Message::Audition { key, on: true }).and_capture());
        }
        if let Some((index, edge)) = self.hit(bounds, p) {
            return self.press_note(state, bounds, p, (index, edge), click.double);
        }
        // Another clip's note, behind: that's the one to edit now.
        let b = self.beat(bounds, p.x);
        let there = |(c, _, by): &&(&Clip, Color, f64)| {
            c.notes.iter().any(|n| n.key == key && b >= n.start + by && b < n.start + by + n.length)
        };
        if let Some((c, ..)) = self.others.iter().find(there) {
            state.drag = None;
            return Some(Action::publish(Message::OpenClip(c.id)).and_capture());
        }
        if state.modifiers.shift() {
            state.drag = Some(Drag::Box { from: p, to: p });
            return Some(Action::request_redraw().and_capture());
        }
        self.begin_note(state, bounds, p)
    }

    fn press_strip(&self, state: &mut State, bounds: Rectangle, p: Point) -> Option<Action<Message>> {
        if p.x < KEYS {
            return None;
        }
        if self.under != Under::Velocity {
            state.drag = Some(Drag::Line(vec![self.under_at(bounds, p)]));
            return Some(Action::request_redraw().and_capture());
        }
        let b = self.beat(bounds, p.x);
        // The nearest note starting before the pointer (selected ones first).
        let pick = self
            .clip
            .notes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.start <= b + 0.05 && n.start + n.length.max(0.1) >= b - 0.05)
            .min_by(|a, b2| {
                let s = |i: usize| if self.selected.contains(&i) { 0 } else { 1 };
                s(a.0).cmp(&s(b2.0)).then((b - a.1.start).abs().total_cmp(&(b - b2.1.start).abs()))
            })
            .map(|(i, _)| i)?;
        let v = self.vel_at(bounds, p.y);
        state.drag = Some(Drag::Velocity { index: pick, value: v });
        Some(Action::request_redraw().and_capture())
    }

    /// `edge`: on the end of it, to make it longer.
    fn press_note(
        &self,
        state: &mut State,
        bounds: Rectangle,
        p: Point,
        (index, edge): (usize, bool),
        double: bool,
    ) -> Option<Action<Message>> {
        if double {
            state.drag = None;
            return Some(Action::publish(Message::DeleteNote(index)).and_capture());
        }
        let n = &self.clip.notes[index];
        state.drag = Some(if edge {
            Drag::Resize { index, length: n.length }
        } else {
            Drag::Move {
                grab: self.beat(bounds, p.x) - n.start,
                key: n.key,
                start: n.start,
                origin_key: n.key,
                origin_start: n.start,
                copy: state.modifiers.alt(),
            }
        });
        let pick = if state.modifiers.shift() {
            Message::ToggleNote(index)
        } else if self.selected.contains(&index) {
            Message::Noop
        } else {
            Message::SelectNotes(vec![index])
        };
        Some(Action::publish(pick).and_capture())
    }

    fn begin_note(&self, state: &mut State, bounds: Rectangle, p: Point) -> Option<Action<Message>> {
        let (key, free) = (self.key(p.y), state.modifiers.alt());
        let start = self.floor(self.beat(bounds, p.x), free).min(self.clip.extent() - self.grid.max(0.0625)).max(0.0);
        let length = state.length.unwrap_or(self.grid.max(0.0625)).min(self.clip.extent() - start);
        // A note just made, pressed again to be moved, isn't to be deleted.
        state.last = None;
        state.drag = Some(Drag::New { key, start, length });
        state.drawn = Some((p, key, start));
        Some(Action::publish(Message::Audition { key, on: true }).and_capture())
    }

    /// The pointer's moved, with something held.
    fn pull(&self, state: &mut State, bounds: Rectangle, p: Point) -> Option<Action<Message>> {
        let free = state.modifiers.alt();
        let g = self.grid.max(0.0625);
        if let (Some((from, key, start)), Some(drag)) = (state.drawn, state.drag.as_mut()) {
            let across = (p.y - from.y).abs() >= 2.0 * NOTE_ROW;
            match drag {
                Drag::New { .. } if across => {
                    *drag = Drag::Box { from, to: p };
                    // It isn't a note, so it's not to go on sounding.
                    return Some(Action::publish(Message::Audition { key, on: false }));
                }
                Drag::Box { .. } if !across => *drag = Drag::New { key, start, length: g },
                _ => {}
            }
        }
        match state.drag.as_mut()? {
            Drag::New { start, length, .. } => {
                let end = if free { self.beat(bounds, p.x) } else { (self.beat(bounds, p.x) / g).ceil() * g };
                *length = (end - *start).max(if free { 0.01 } else { g }).min(self.clip.extent() - *start);
            }
            Drag::Move { grab, key, start, .. } => {
                let s = self.snap(self.beat(bounds, p.x) - *grab, false);
                *start = s.clamp(0.0, (self.clip.extent() - 0.01).max(0.0));
                *key = self.key(p.y.min(self.notes_h(bounds) - 1.0));
            }
            Drag::Resize { index, length } => {
                let n = &self.clip.notes[*index];
                let end = self.snap(self.beat(bounds, p.x), free);
                *length = (end - n.start).max(if free { 0.01 } else { g });
            }
            Drag::Box { to, .. } => *to = p,
            Drag::Velocity { value, .. } => {
                *value = self.vel_at(bounds, p.y);
            }
            Drag::Line(l) => {
                let at = self.under_at(bounds, p);
                // Going back over it draws it again.
                let last = l.last().map_or(at.beat, |x| x.beat);
                let (lo, hi) = (last.min(at.beat), last.max(at.beat));
                l.retain(|x| x.beat == last || x.beat < lo || x.beat > hi);
                l.push(at);
            }
            Drag::Loop { end, grab, now } => *now = self.pull_loop(bounds, p.x, *end, *grab, *now, free)?,
            Drag::Wipe { to, .. } => *to = self.beat(bounds, p.x),
            Drag::Key(_) => return None,
        }
        Some(Action::request_redraw())
    }

    /// The part that repeats, with an end of it or all of it taken to `x`.
    fn pull_loop(
        &self,
        bounds: Rectangle,
        x: f32,
        end: Part,
        grab: f64,
        mut now: Looped,
        free: bool,
    ) -> Option<Looped> {
        let was = self.clip.looped?;
        let g = if free { 0.0 } else { self.grid.max(0.25) };
        let least = g.max(0.25);
        // Past the right edge, it gets longer.
        let raw = ((x - KEYS) as f64 / self.ppb(bounds)).max(0.0);
        let b = if g > 0.0 { (raw / g).round() * g } else { raw };
        match end {
            Part::Start => now.start = b.min(was.end - least).max(0.0),
            Part::End => now.end = b.max(was.start + least),
            Part::All => {
                let by = self.snap(raw - grab, free).max(-was.start);
                (now.start, now.end) = (was.start + by, was.end + by);
            }
        }
        // It sets off from the start, unless it was told otherwise.
        if was.from == was.start || now.from >= now.end {
            now.from = now.start;
        }
        Some(now)
    }

    fn let_go(&self, state: &mut State, bounds: Rectangle) -> Option<Action<Message>> {
        state.drawn = None;
        if state.still.take().is_some() && state.can_be_shaken() {
            state.drag = None;
            return Some(Action::request_redraw());
        }
        let drag = state.drag.take()?;
        Some(Action::publish(match drag {
            Drag::Line(mut l) => {
                l.sort_by(|a, b| a.beat.total_cmp(&b.beat));
                Message::DrawUnder(l)
            }
            Drag::Wipe { .. } => return None,
            Drag::Loop { now, .. } => Message::LoopPart(now),
            Drag::Key(key) => Message::Audition { key, on: false },
            Drag::New { key, start, length } => {
                state.length = Some(length);
                Message::AddNote { key, start, length }
            }
            Drag::Move { key, start, origin_key, origin_start, copy, .. } => {
                if key == origin_key && start == origin_start {
                    return Some(Action::request_redraw());
                }
                Message::MoveNotes { keys: key as i32 - origin_key as i32, beats: start - origin_start, copy }
            }
            Drag::Resize { index, length } => {
                state.length = Some(length);
                Message::ResizeNotes { index, length }
            }
            Drag::Box { from, to } => {
                let (b0, b1) = (self.beat(bounds, from.x.min(to.x)), self.beat(bounds, from.x.max(to.x)));
                let (k0, k1) = (self.key(from.y.max(to.y)), self.key(from.y.min(to.y)));
                let ids = self
                    .clip
                    .notes
                    .iter()
                    .enumerate()
                    .filter(|(_, n)| n.key >= k0 && n.key <= k1 && n.start < b1 && n.start + n.length > b0)
                    .map(|(i, _)| i)
                    .collect();
                Message::SelectNotes(ids)
            }
            Drag::Velocity { index, value } => Message::SetVelocity { index, value },
        }))
    }

    /// How hard, at this height in the strip.
    fn vel_at(&self, bounds: Rectangle, y: f32) -> f32 {
        1.0 - ((y - self.notes_h(bounds) - 6.0) / (VEL - 10.0)).clamp(0.0, 1.0)
    }

    // ---- drawing, from the back

    /// The keys down the side, and a row for each.
    fn draw_keys(&self, f: &mut Frame, bounds: Rectangle) {
        let w = bounds.width;
        let notes_h = self.notes_h(bounds);
        let rows = (notes_h / NOTE_ROW).ceil() as i32 + 1;
        for r in 0..rows {
            let k = self.top as i32 - r;
            if !(0..=127).contains(&k) {
                continue;
            }
            let k = k as u8;
            let y = r as f32 * NOTE_ROW + self.head();
            if y >= notes_h {
                break;
            }
            let pad = self.pads.and_then(|p| p.iter().find(|(n, _)| *n == k));
            let in_scale =
                self.scale.is_some_and(|(root, mask)| mask[((k as i32 - root as i32).rem_euclid(12)) as usize]);
            let shade = if self.pads.is_some() {
                if pad.is_some() { LANE_ALT() } else { BG() }
            } else if self.scale.is_some() {
                // In the track's colour, as the piano's keys are marked: that's so in any look.
                if in_scale { mix(BG(), self.color, 0.11) } else { BG() }
            } else if black(k) {
                BG()
            } else {
                LANE_ALT()
            };
            f.fill_rectangle(Point::new(KEYS, y), Size::new(w - KEYS, NOTE_ROW), shade);
            if k.is_multiple_of(12) || k % 12 == 5 {
                f.fill_rectangle(Point::new(KEYS, y + NOTE_ROW - 1.0), Size::new(w - KEYS, 1.0), LINE());
            }
            let (keycol, label) = match pad {
                Some((_, name)) => (LANE_ALT(), Some(name.clone())),
                None if self.pads.is_some() => (BG(), None),
                None => (
                    // Piano keys are black and white in any theme.
                    if black(k) { iced::color!(0x14161d) } else { iced::color!(0xdedbe6) },
                    k.is_multiple_of(12).then(|| key_name(k)),
                ),
            };
            f.fill_rectangle(Point::new(0.0, y), Size::new(KEYS - 1.0, NOTE_ROW - 1.0), keycol);
            if in_scale && self.pads.is_none() {
                f.fill_rectangle(
                    Point::new(KEYS - 4.0, y + 2.0),
                    Size::new(3.0, NOTE_ROW - 5.0),
                    alpha(self.color, 0.8),
                );
            }
            if let Some(label) = label {
                f.fill_text(Text {
                    content: label,
                    position: Point::new(KEYS - 8.0, y + NOTE_ROW / 2.0),
                    color: if pad.is_some() { TEXT() } else { iced::color!(0x06070a) },
                    size: 10.0.into(),
                    font: MONO,
                    align_x: alignment::Horizontal::Right.into(),
                    align_y: alignment::Vertical::Center,
                    ..Text::default()
                });
            }
        }
    }

    /// A line for each bar and beat, and for the steps between if there's room.
    fn draw_grid(&self, f: &mut Frame, bounds: Rectangle) {
        let notes_h = self.notes_h(bounds);
        let ppb = self.ppb(bounds);
        let g = self.grid.max(1.0 / 64.0);
        let steps = (self.clip.extent() / g).round() as i64;
        for s in 0..=steps {
            let b = s as f64 * g;
            let x = self.x(bounds, b).round();
            let c = if (b % self.beats_per_bar as f64).abs() < 1e-9 {
                alpha(DIM(), 0.55)
            } else if b.fract().abs() < 1e-9 {
                LINE()
            } else if ppb * g >= 8.0 {
                alpha(LINE(), 0.4)
            } else {
                continue;
            };
            f.fill_rectangle(Point::new(x, 0.0), Size::new(1.0, notes_h), c);
        }
        f.fill_rectangle(Point::new(KEYS - 1.0, 0.0), Size::new(1.0, bounds.height), LINE());
    }

    /// The bar over a clip that repeats.
    fn draw_repeat(&self, f: &mut Frame, bounds: Rectangle, looped: Looped) {
        let w = bounds.width;
        let notes_h = self.notes_h(bounds);
        let (x0, x1) = (self.x(bounds, looped.start), self.x(bounds, looped.end));
        f.fill_rectangle(Point::ORIGIN, Size::new(w, HEAD), BG());
        f.fill_rectangle(Point::new(0.0, HEAD - 1.0), Size::new(w, 1.0), LINE());
        f.fill_text(Text {
            content: "Repeats".into(),
            position: Point::new(8.0, HEAD / 2.0),
            color: DIM(),
            size: 9.0.into(),
            font: SANS,
            align_y: alignment::Vertical::Center,
            ..Text::default()
        });
        f.fill_rectangle(Point::new(x0, 4.0), Size::new((x1 - x0).max(2.0), 7.0), alpha(self.color, 0.55));
        for x in [x0, x1 - 3.0] {
            f.fill_rectangle(Point::new(x, 2.0), Size::new(3.0, 11.0), TEXT());
        }
        // What's outside it isn't played again.
        let dark = alpha(BG(), 0.55);
        f.fill_rectangle(Point::new(KEYS, HEAD), Size::new((x0 - KEYS).max(0.0), notes_h - HEAD), dark);
        f.fill_rectangle(Point::new(x1, HEAD), Size::new((w - x1).max(0.0), notes_h - HEAD), dark);
    }

    /// The notes of the clips that are open along with it.
    fn draw_others(&self, f: &mut Frame, bounds: Rectangle) {
        let w = bounds.width;
        let notes_h = self.notes_h(bounds);
        for (c, color, by) in &self.others {
            for n in c.notes.iter().filter(|n| n.start < c.extent()) {
                let row = self.top as i32 - n.key as i32;
                let y = row as f32 * NOTE_ROW + self.head();
                let (x0, x1) = (self.x(bounds, n.start + by).max(KEYS), self.x(bounds, n.start + by + n.length));
                if row < 0 || y + NOTE_ROW > notes_h || x1 <= KEYS || x0 >= w {
                    continue;
                }
                let size = Size::new((x1 - x0 - 1.0).max(2.0), NOTE_ROW - 2.0);
                let p = Path::rounded_rectangle(Point::new(x0 + 0.5, y + 1.0), size, 3.0.into());
                f.fill(&p, alpha(*color, 0.16));
                f.stroke(&p, Stroke::default().with_width(1.0).with_color(alpha(*color, 0.45)));
            }
        }
    }

    /// The clip's own, as they'll be if they're let go of here.
    fn draw_notes(&self, f: &mut Frame, state: &State, bounds: Rectangle) {
        let (dk, db, copying) = match state.drag {
            Some(Drag::Move { key, start, origin_key, origin_start, copy, .. }) => {
                (key as i32 - origin_key as i32, start - origin_start, copy)
            }
            _ => (0, 0.0, false),
        };
        let moving = dk != 0 || db != 0.0;
        let resize = match state.drag {
            Some(Drag::Resize { index, length }) => Some((self.clip.notes[index].length, length)),
            _ => None,
        };
        for (i, n) in self.clip.notes.iter().enumerate() {
            if n.start >= self.clip.extent() {
                continue;
            }
            let sel = self.selected.contains(&i);
            let ghost = sel && moving && !copying;
            let len = match resize {
                Some((from, to)) if sel => (n.length + to - from).max(0.01),
                _ => n.length,
            };
            self.draw_note(f, bounds, &Note { length: len, ..n.clone() }, sel, if ghost { 0.3 } else { 1.0 });
        }
        if moving {
            for (i, n) in self.clip.notes.iter().enumerate() {
                if self.selected.contains(&i) {
                    let Ok(key) = u8::try_from(n.key as i32 + dk) else { continue };
                    self.draw_note(f, bounds, &Note { key, start: (n.start + db).max(0.0), ..n.clone() }, true, 1.0);
                }
            }
        }
        if let Some(Drag::New { key, start, length }) = state.drag {
            self.draw_note(f, bounds, &Note { key, start, length, velocity: 0.8, ..Default::default() }, true, 1.0);
        }
    }

    fn draw_note(&self, f: &mut Frame, bounds: Rectangle, note: &Note, selected: bool, opacity: f32) {
        let x0 = self.x(bounds, note.start);
        let x1 = self.x(bounds, (note.start + note.length).min(self.clip.extent()));
        // Over the top it would be on the bar that repeats.
        if note.key > self.top.min(127) || self.y(note.key) > self.notes_h(bounds) {
            return;
        }
        let at = Point::new(x0 + 0.5, self.y(note.key) + 1.0);
        let p = Path::rounded_rectangle(at, Size::new((x1 - x0 - 1.0).max(3.0), NOTE_ROW - 2.0), 3.0.into());
        f.fill(&p, alpha(self.color, (0.45 + 0.55 * note.velocity) * opacity));
        if selected {
            f.stroke(&p, Stroke::default().with_width(1.5).with_color(TEXT()));
        }
    }

    /// The strip under the notes.
    fn draw_strip(&self, f: &mut Frame, state: &State, bounds: Rectangle) {
        let w = bounds.width;
        let notes_h = self.notes_h(bounds);
        f.fill_rectangle(Point::new(0.0, notes_h), Size::new(w, VEL), BG());
        f.fill_rectangle(Point::new(0.0, notes_h), Size::new(w, 1.0), LINE());
        f.fill_text(Text {
            content: self.under_name.clone(),
            position: Point::new(8.0, notes_h + 8.0),
            color: DIM(),
            size: 9.0.into(),
            font: SANS,
            ..Text::default()
        });
        if self.under == Under::Velocity {
            self.draw_velocities(f, state, bounds);
        } else {
            self.draw_under(f, state, bounds);
        }
    }

    fn draw_velocities(&self, f: &mut Frame, state: &State, bounds: Rectangle) {
        let notes_h = self.notes_h(bounds);
        let vel_drag = match state.drag {
            Some(Drag::Velocity { index, value }) => Some((index, value)),
            _ => None,
        };
        for (i, n) in self.clip.notes.iter().enumerate() {
            if n.start >= self.clip.extent() {
                continue;
            }
            let v = match vel_drag {
                Some((k, v)) if k == i || (self.selected.contains(&k) && self.selected.contains(&i)) => {
                    if k == i {
                        v
                    } else {
                        (n.velocity + v - self.clip.notes[k].velocity).clamp(0.0, 1.0)
                    }
                }
                _ => n.velocity,
            };
            let x = self.x(bounds, n.start);
            let y = self.vel_y(bounds, v);
            let c = if self.selected.contains(&i) { TEXT() } else { self.color };
            f.fill_rectangle(Point::new(x, y), Size::new(2.0, notes_h + VEL - 4.0 - y), alpha(c, 0.8));
            f.fill(&Path::circle(Point::new(x + 1.0, y), 3.0), c);
        }
    }

    /// Where the next step goes, the part that goes round, and where the song is.
    fn draw_places(&self, f: &mut Frame, bounds: Rectangle) {
        let w = bounds.width;
        let notes_h = self.notes_h(bounds);
        if let Some(b) = self.step {
            let x = self.x(bounds, b).round();
            f.fill_rectangle(Point::new(x, 0.0), Size::new(2.0, notes_h), alpha(MINT(), 0.8));
        }
        if let Some((a, b)) = self.round {
            let (a, b) = (self.x(bounds, a).max(KEYS), self.x(bounds, b).min(w));
            f.fill_rectangle(Point::new(KEYS, 0.0), Size::new(a - KEYS, notes_h), alpha(BG(), 0.65));
            f.fill_rectangle(Point::new(b, 0.0), Size::new((w - b).max(0.0), notes_h), alpha(BG(), 0.65));
        }
        if let Some(b) = self.playhead {
            let x = self.x(bounds, b).round();
            f.fill_rectangle(Point::new(x, 0.0), Size::new(1.5, bounds.height), TEXT());
        }
    }

    fn draw_try_these(&self, f: &mut Frame, bounds: Rectangle) {
        let notes_h = self.notes_h(bounds);
        for (key, start) in self.try_these {
            if self.clip.notes.iter().any(|n| n.key == *key && (n.start - start).abs() < 0.01) {
                continue;
            }
            let row = self.top as i32 - *key as i32;
            let y = row as f32 * NOTE_ROW + self.head();
            if row < 0 || y + NOTE_ROW > notes_h {
                continue;
            }
            let (x0, x1) = (self.x(bounds, *start), self.x(bounds, start + 0.25));
            let r = Rectangle::new(Point::new(x0 + 0.5, y + 1.0), Size::new(x1 - x0 - 1.0, NOTE_ROW - 2.0));
            let p = Path::rounded_rectangle(r.position(), r.size(), 3.0.into());
            f.fill(&p, alpha(AMBER(), 0.12));
            f.stroke(&p, Stroke::default().with_width(1.5).with_color(AMBER()));
        }
    }

    fn draw_how_to_begin(&self, f: &mut Frame, bounds: Rectangle) {
        let w = bounds.width;
        let notes_h = self.notes_h(bounds);
        f.fill_text(Text {
            content: if self.recording {
                "Play something: it shows here as you go."
            } else {
                "Click to add a note. Drag as you click to make it longer."
            }
            .into(),
            position: Point::new(KEYS + (w - KEYS) / 2.0, notes_h / 2.0),
            color: DIM(),
            size: 13.0.into(),
            font: SANS,
            align_x: iced::advanced::text::Alignment::Center,
            align_y: alignment::Vertical::Center,
            ..Text::default()
        });
    }

    /// How many notes are out of sight, above and below.
    fn draw_away(&self, f: &mut Frame, bounds: Rectangle) {
        for (i, (n, r, _)) in self.away(bounds).into_iter().enumerate().filter_map(|(i, a)| Some((i, a?))) {
            let pill = Path::rounded_rectangle(r.position(), r.size(), 4.0.into());
            f.fill(&pill, BG());
            f.stroke(&pill, Stroke::default().with_width(1.0).with_color(alpha(self.color, 0.7)));
            let notes = if n == 1 { "note" } else { "notes" };
            f.fill_text(Text {
                content: format!("{n} {notes} {}", ["higher up", "lower down"][i]),
                position: r.center(),
                color: TEXT(),
                size: 12.0.into(),
                font: SANS,
                align_x: iced::advanced::text::Alignment::Center,
                align_y: alignment::Vertical::Center,
                ..Text::default()
            });
        }
    }

    /// The strip under the notes when it holds a line: the clip's, or one for each note.
    fn draw_under(&self, f: &mut Frame, state: &State, bounds: Rectangle) {
        let rest = match self.under {
            Under::Moved(c) => c.rest(),
            Under::Carried(i) => self.clip.carries.get(i).map_or(0.0, |x| x.rest),
            _ => 0.0,
        };
        let y0 = self.under_y(bounds, rest).round();
        f.fill_rectangle(Point::new(KEYS, y0), Size::new(bounds.width - KEYS, 1.0), alpha(DIM(), 0.4));
        let mut line = |p: &[At], from: f64, to: f64| {
            if along(p, 0.0).is_none() || to <= from {
                return;
            }
            let at = |b: f64| {
                let v = along(p, b - from).unwrap_or(rest);
                Point::new(self.x(bounds, b), self.under_y(bounds, v))
            };
            let mut beats = vec![from];
            beats.extend(p.iter().map(|x| x.beat + from).filter(|b| *b > from && *b < to));
            beats.push(to);
            let top = Path::new(|b| {
                b.move_to(at(from));
                beats.iter().for_each(|x| b.line_to(at(*x)));
            });
            let body = Path::new(|b| {
                b.move_to(Point::new(self.x(bounds, from), y0));
                beats.iter().for_each(|x| b.line_to(at(*x)));
                b.line_to(Point::new(self.x(bounds, to), y0));
                b.close();
            });
            f.fill(&body, alpha(self.color, 0.16));
            f.stroke(&top, Stroke::default().with_width(1.5).with_color(self.color));
        };
        let mut any = false;
        match self.under {
            Under::Moved(c) => {
                if let Some(m) = self.clip.moved.iter().find(|m| m.ctl == c) {
                    any = !m.points.is_empty();
                    line(&m.points, 0.0, self.clip.extent());
                }
            }
            Under::Carried(i) => {
                if let Some(x) = self.clip.carries.get(i) {
                    any = !x.points.is_empty();
                    line(&x.points, 0.0, self.clip.extent());
                }
            }
            Under::Touch(what) => {
                for n in &self.clip.notes {
                    if let Some(t) = &n.touch {
                        any |= !t.of(what).is_empty();
                        line(t.of(what), n.start, (n.start + n.length).min(self.clip.extent()));
                    }
                }
            }
            Under::Velocity => {}
        }
        match &state.drag {
            Some(Drag::Line(l)) => {
                any = true;
                let p = Path::new(|b| {
                    for (i, a) in l.iter().enumerate() {
                        let p = Point::new(self.x(bounds, a.beat), self.under_y(bounds, a.value));
                        if i == 0 { b.move_to(p) } else { b.line_to(p) }
                    }
                });
                f.stroke(&p, Stroke::default().with_width(2.0).with_color(TEXT()));
            }
            Some(Drag::Wipe { from, to }) => {
                any = true;
                let (a, b) = (self.x(bounds, from.min(*to)), self.x(bounds, from.max(*to)));
                f.fill_rectangle(
                    Point::new(a, self.notes_h(bounds) + 1.0),
                    Size::new((b - a).max(1.0), VEL),
                    alpha(ROSE(), 0.2),
                );
            }
            _ => {}
        }
        if !any {
            f.fill_text(Text {
                content: match self.under {
                    Under::Touch(_) => "Draw across a note, or play one on an MPE keyboard",
                    Under::Carried(_) => {
                        "Draw here: the control moves with the clip, wherever it goes. Right-click clears it."
                    }
                    _ => "Draw here, or move it while you record. Right-click clears it.",
                }
                .into(),
                position: Point::new(KEYS + 10.0, self.notes_h(bounds) + VEL - 12.0),
                color: DIM(),
                size: 11.0.into(),
                font: SANS,
                align_y: alignment::Vertical::Center,
                ..Text::default()
            });
        }
    }
}

impl State {
    /// Whether what's held only moves once the hand means it to.
    fn can_be_shaken(&self) -> bool {
        matches!(self.drag, Some(Drag::Move { .. } | Drag::Resize { .. }))
    }
}

impl canvas::Program<Message> for Roll<'_> {
    type State = State;

    fn update(&self, state: &mut State, event: &Event, bounds: Rectangle, cursor: Cursor) -> Option<Action<Message>> {
        match event {
            Event::Keyboard(keyboard::Event::ModifiersChanged(m)) => {
                state.modifiers = *m;
                None
            }
            // Escape gives up a drag. A key that's sounding is still to be let go of.
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(keyboard::key::Named::Escape),
                ..
            }) if !matches!(state.drag, None | Some(Drag::Key(_))) => {
                state.drag = None;
                Some(Action::request_redraw().and_capture())
            }
            Event::Mouse(mouse::Event::ButtonPressed(Button::Right)) => {
                self.right_press(state, bounds, cursor.position_in(bounds)?)
            }
            Event::Mouse(mouse::Event::ButtonPressed(Button::Left)) => {
                state.still = cursor.position();
                self.press(state, bounds, cursor.position_in(bounds)?)
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                // A hand shakes a little in a click, and that's no reason to move what was played.
                if let (Some(from), Some(to)) = (state.still, cursor.position())
                    && state.can_be_shaken()
                    && from.distance(to) < super::timeline::SHAKE
                {
                    return None;
                }
                state.still = None;
                self.pull(state, bounds, cursor.position_from(bounds.position())?)
            }
            Event::Mouse(mouse::Event::ButtonReleased(Button::Right)) => {
                let Some(Drag::Wipe { from, to }) = state.drag else { return None };
                state.drag = None;
                // A click clears the beat it's in; a drag what it goes over.
                let (a, b) = if (from - to).abs() < 0.02 {
                    (from.floor(), from.floor() + 1.0)
                } else {
                    (from.min(to), from.max(to))
                };
                Some(Action::publish(Message::WipeUnder { from: a, to: b }))
            }
            Event::Mouse(mouse::Event::ButtonReleased(Button::Left)) => self.let_go(state, bounds),
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                cursor.position_in(bounds)?;
                let rows = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => (y * 3.0).round(),
                    mouse::ScrollDelta::Pixels { y, .. } => (y / NOTE_ROW).round(),
                };
                (rows != 0.0).then(|| Action::publish(Message::RollScroll(rows as i32)).and_capture())
            }
            _ => None,
        }
    }

    fn draw(&self, state: &State, renderer: &Renderer, _: &Theme, bounds: Rectangle, _: Cursor) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let f = &mut frame;
        f.fill_rectangle(Point::ORIGIN, bounds.size(), LANE_BG());
        self.draw_keys(f, bounds);
        self.draw_grid(f, bounds);
        if let Some(looped) = self.clip.looped {
            let looped = if let Some(Drag::Loop { now, .. }) = &state.drag { *now } else { looped };
            self.draw_repeat(f, bounds, looped);
        }
        self.draw_others(f, bounds);
        self.draw_notes(f, state, bounds);
        if let Some(Drag::Box { from, to }) = state.drag {
            draw_box(f, from, to);
        }
        self.draw_strip(f, state, bounds);
        self.draw_places(f, bounds);
        self.draw_try_these(f, bounds);
        if self.clip.notes.is_empty() && self.try_these.is_empty() {
            self.draw_how_to_begin(f, bounds);
        }
        if state.drag.is_none() {
            self.draw_away(f, bounds);
        }
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(&self, state: &State, bounds: Rectangle, cursor: Cursor) -> Interaction {
        match state.drag {
            Some(Drag::Move { .. }) => return Interaction::Grabbing,
            Some(Drag::Resize { .. }) | Some(Drag::New { .. }) => return Interaction::ResizingHorizontally,
            Some(Drag::Velocity { .. }) => return Interaction::ResizingVertically,
            Some(Drag::Loop { .. }) => return Interaction::ResizingHorizontally,
            Some(Drag::Line(_) | Drag::Wipe { .. }) => return Interaction::Crosshair,
            _ => {}
        }
        let Some(p) = cursor.position_in(bounds) else { return Interaction::default() };
        if p.y < self.head() {
            return if self.loop_part(bounds, p.x) == Part::All {
                Interaction::Grab
            } else {
                Interaction::ResizingHorizontally
            };
        }
        if p.x < KEYS || self.away(bounds).iter().flatten().any(|(_, r, _)| r.contains(p)) {
            return Interaction::Pointer;
        }
        if p.y >= self.notes_h(bounds) {
            return if self.under == Under::Velocity {
                Interaction::ResizingVertically
            } else {
                Interaction::Crosshair
            };
        }
        match self.hit(bounds, p) {
            Some((_, true)) => Interaction::ResizingHorizontally,
            Some(_) => Interaction::Grab,
            None => Interaction::Crosshair,
        }
    }
}

/// The scales the roll can show and quantize to.
pub const SCALES: &[(&str, [bool; 12])] = &[
    ("Major", [true, false, true, false, true, true, false, true, false, true, false, true]),
    ("Minor", [true, false, true, true, false, true, false, true, true, false, true, false]),
    ("Dorian", [true, false, true, true, false, true, false, true, false, true, true, false]),
    ("Phrygian", [true, true, false, true, false, true, false, true, true, false, true, false]),
    ("Lydian", [true, false, true, false, true, false, true, true, false, true, false, true]),
    ("Mixolydian", [true, false, true, false, true, true, false, true, false, true, true, false]),
    ("Harmonic minor", [true, false, true, true, false, true, false, true, true, false, false, true]),
    ("Pentatonic", [true, false, true, false, true, false, false, true, false, true, false, false]),
    ("Minor pentatonic", [true, false, false, true, false, true, false, true, false, false, true, false]),
    ("Blues", [true, false, false, true, false, true, true, true, false, false, true, false]),
];

/// Chords: intervals from the root.
pub const CHORDS: &[(&str, &[u8])] = &[
    ("Major", &[0, 4, 7]),
    ("Minor", &[0, 3, 7]),
    ("Sus2", &[0, 2, 7]),
    ("Sus4", &[0, 5, 7]),
    ("Maj7", &[0, 4, 7, 11]),
    ("Min7", &[0, 3, 7, 10]),
    ("Dom7", &[0, 4, 7, 10]),
    ("Dim", &[0, 3, 6]),
    ("Aug", &[0, 4, 8]),
    ("Add9", &[0, 4, 7, 14]),
    ("Octave", &[0, 12]),
];
