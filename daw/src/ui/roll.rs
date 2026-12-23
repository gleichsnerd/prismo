// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The piano roll: one clip's notes on a grid of keys, the clip fitted to the width, with a
//! velocity lane under it. Click an empty cell to add a note (drag to draw it longer); click a
//! note to select it (shift adds), drag the selection to move it (alt copies), drag a note's
//! right edge to resize the selection, double-click a note to delete it; shift-drag on empty
//! space selects with a box. In the velocity lane, drag a note's bar to set how hard it plays.
//! The keys on the left play the track; a Kit track names its pads there instead. Notes of the
//! chosen scale are shaded. Scroll moves up and down the keyboard.

use iced::advanced::mouse::Click;
use iced::mouse::{self, Button, Cursor, Interaction};
use iced::widget::canvas::{self, Action, Event, Frame, Geometry, Path, Stroke, Text};
use iced::{Color, Point, Rectangle, Renderer, Size, Theme, alignment, keyboard};

use super::Message;
use super::style::*;
use crate::model::Clip;

pub const KEYS: f32 = 72.0;
pub const NOTE_ROW: f32 = 14.0;
pub const VEL: f32 = 64.0;
const EDGE: f32 = 6.0;

pub struct Roll<'a> {
    pub clip: &'a Clip,
    pub color: Color,
    /// the key at the top row
    pub top: u8,
    pub selected: &'a [usize],
    /// pad names by note, for a Kit track
    pub pads: Option<&'a [(u8, String)]>,
    pub beats_per_bar: u32,
    /// the playhead inside the clip (beats), if it's there
    pub playhead: Option<f64>,
    /// the grid, in beats
    pub grid: f64,
    /// the scale: its root (0 = C) and which of the twelve are in it
    pub scale: Option<(u8, [bool; 12])>,
    /// where step input puts the next note
    pub step: Option<f64>,
}

#[derive(Clone, Copy)]
enum Drag {
    New { key: u8, start: f64, length: f64 },
    Move { grab: f64, key: u8, start: f64, origin_key: u8, origin_start: f64, copy: bool },
    Resize { index: usize, length: f64 },
    Key(u8),
    Box { from: Point, to: Point },
    Velocity { index: usize, value: f32 },
}

#[derive(Default)]
pub struct State {
    drag: Option<Drag>,
    last: Option<Click>,
    /// the length the last drawn note had, for the next
    length: Option<f64>,
    modifiers: keyboard::Modifiers,
}

const NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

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
        ((bounds.width - KEYS) as f64 / self.clip.length).max(1.0)
    }
    fn beat(&self, bounds: Rectangle, x: f32) -> f64 {
        ((x - KEYS) as f64 / self.ppb(bounds)).clamp(0.0, self.clip.length)
    }
    fn x(&self, bounds: Rectangle, b: f64) -> f32 {
        KEYS + (b * self.ppb(bounds)) as f32
    }
    fn key(&self, y: f32) -> u8 {
        (self.top as i32 - (y / NOTE_ROW).floor() as i32).clamp(0, 127) as u8
    }
    fn y(&self, key: u8) -> f32 {
        (self.top as f32 - key as f32) * NOTE_ROW
    }
    fn hit(&self, bounds: Rectangle, p: Point) -> Option<(usize, bool)> {
        if p.y >= self.notes_h(bounds) {
            return None;
        }
        self.clip.notes.iter().enumerate().rev().find_map(|(i, n)| {
            let (x0, x1) = (self.x(bounds, n.start), self.x(bounds, (n.start + n.length).min(self.clip.length)));
            let y = self.y(n.key);
            (p.x >= x0 && p.x <= x1 && p.y >= y && p.y < y + NOTE_ROW).then(|| (i, p.x > x1 - EDGE))
        })
    }
    fn snap(&self, b: f64, free: bool) -> f64 {
        if free || self.grid <= 0.0 { b } else { (b / self.grid).round() * self.grid }
    }
    fn floor(&self, b: f64, free: bool) -> f64 {
        if free || self.grid <= 0.0 { b } else { (b / self.grid + 1e-9).floor() * self.grid }
    }
    fn vel_y(&self, bounds: Rectangle, v: f32) -> f32 {
        let top = self.notes_h(bounds) + 6.0;
        top + (1.0 - v.clamp(0.0, 1.0)) * (VEL - 10.0)
    }
}

impl canvas::Program<Message> for Roll<'_> {
    type State = State;

    fn update(&self, state: &mut State, event: &Event, bounds: Rectangle, cursor: Cursor) -> Option<Action<Message>> {
        if let Event::Keyboard(keyboard::Event::ModifiersChanged(m)) = event {
            state.modifiers = *m;
            return None;
        }
        let free = state.modifiers.alt() && !matches!(state.drag, Some(Drag::Move { .. }));
        let notes_h = self.notes_h(bounds);
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(Button::Right)) => {
                let p = cursor.position_in(bounds)?;
                let (index, _) = (p.x >= KEYS && p.y < notes_h).then(|| self.hit(bounds, p)).flatten()?;
                state.drag = None;
                Some(Action::publish(Message::DeleteNote(index)).and_capture())
            }
            Event::Mouse(mouse::Event::ButtonPressed(Button::Left)) => {
                let p = cursor.position_in(bounds)?;
                let click = Click::new(p, Button::Left, state.last);
                state.last = Some(click);
                // the velocity lane
                if p.y >= notes_h {
                    if p.x < KEYS {
                        return None;
                    }
                    let b = self.beat(bounds, p.x);
                    // the nearest note starting before the pointer (selected ones first)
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
                    let v = 1.0 - ((p.y - notes_h - 6.0) / (VEL - 10.0)).clamp(0.0, 1.0);
                    state.drag = Some(Drag::Velocity { index: pick, value: v });
                    return Some(Action::request_redraw().and_capture());
                }
                let key = self.key(p.y);
                if p.x < KEYS {
                    state.drag = Some(Drag::Key(key));
                    return Some(Action::publish(Message::Audition { key, on: true }).and_capture());
                }
                if let Some((index, edge)) = self.hit(bounds, p) {
                    if matches!(click.kind(), iced::advanced::mouse::click::Kind::Double) {
                        state.drag = None;
                        return Some(Action::publish(Message::DeleteNote(index)).and_capture());
                    }
                    let n = self.clip.notes[index];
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
                    return Some(Action::publish(pick).and_capture());
                }
                if state.modifiers.shift() {
                    state.drag = Some(Drag::Box { from: p, to: p });
                    return Some(Action::request_redraw().and_capture());
                }
                let start =
                    self.floor(self.beat(bounds, p.x), free).min(self.clip.length - self.grid.max(0.0625)).max(0.0);
                let length = state.length.unwrap_or(self.grid.max(0.0625)).min(self.clip.length - start);
                state.drag = Some(Drag::New { key, start, length });
                Some(Action::publish(Message::Audition { key, on: true }).and_capture())
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                let drag = state.drag.as_mut()?;
                let p = cursor.position_from(bounds.position())?;
                let g = self.grid.max(0.0625);
                match drag {
                    Drag::New { start, length, .. } => {
                        let end = if free { self.beat(bounds, p.x) } else { (self.beat(bounds, p.x) / g).ceil() * g };
                        *length = (end - *start).max(if free { 0.01 } else { g }).min(self.clip.length - *start);
                    }
                    Drag::Move { grab, key, start, .. } => {
                        let s = self.snap(self.beat(bounds, p.x) - *grab, state.modifiers.alt() && false);
                        *start = s.clamp(0.0, (self.clip.length - 0.01).max(0.0));
                        *key = self.key(p.y.min(notes_h - 1.0));
                    }
                    Drag::Resize { index, length } => {
                        let n = self.clip.notes[*index];
                        let end = self.snap(self.beat(bounds, p.x), free);
                        *length = (end - n.start).max(if free { 0.01 } else { g });
                    }
                    Drag::Box { to, .. } => *to = p,
                    Drag::Velocity { value, .. } => {
                        *value = 1.0 - ((p.y - notes_h - 6.0) / (VEL - 10.0)).clamp(0.0, 1.0);
                    }
                    Drag::Key(_) => return None,
                }
                Some(Action::request_redraw())
            }
            Event::Mouse(mouse::Event::ButtonReleased(Button::Left)) => {
                let drag = state.drag.take()?;
                Some(Action::publish(match drag {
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
        let mut f = Frame::new(renderer, bounds.size());
        let w = bounds.width;
        let notes_h = self.notes_h(bounds);
        f.fill_rectangle(Point::ORIGIN, bounds.size(), LANE_BG());
        let rows = (notes_h / NOTE_ROW).ceil() as i32 + 1;

        for r in 0..rows {
            let k = self.top as i32 - r;
            if !(0..=127).contains(&k) {
                continue;
            }
            let k = k as u8;
            let y = r as f32 * NOTE_ROW;
            if y >= notes_h {
                break;
            }
            let pad = self.pads.and_then(|p| p.iter().find(|(n, _)| *n == k));
            let in_scale =
                self.scale.is_some_and(|(root, mask)| mask[((k as i32 - root as i32).rem_euclid(12)) as usize]);
            let shade = if self.pads.is_some() {
                if pad.is_some() { LANE_ALT() } else { BG() }
            } else if self.scale.is_some() {
                if in_scale { color_hex(0x141824) } else { BG() }
            } else if black(k) {
                BG()
            } else {
                LANE_ALT()
            };
            f.fill_rectangle(Point::new(KEYS, y), Size::new(w - KEYS, NOTE_ROW), shade);
            if k % 12 == 0 || k % 12 == 5 {
                f.fill_rectangle(Point::new(KEYS, y + NOTE_ROW - 1.0), Size::new(w - KEYS, 1.0), LINE());
            }
            let (keycol, label) = match pad {
                Some((_, name)) => (LANE_ALT(), Some(name.clone())),
                None if self.pads.is_some() => (BG(), None),
                None => (
                    // piano keys are black and white in any theme
                    if black(k) { iced::color!(0x14161d) } else { iced::color!(0xdedbe6) },
                    (k % 12 == 0).then(|| key_name(k)),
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

        // the grid
        let ppb = self.ppb(bounds);
        let g = self.grid.max(1.0 / 64.0);
        let steps = (self.clip.length / g).round() as i64;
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

        // the notes
        let (dk, db, copying) = match state.drag {
            Some(Drag::Move { key, start, origin_key, origin_start, copy, .. }) => {
                (key as i32 - origin_key as i32, start - origin_start, copy)
            }
            _ => (0, 0.0, false),
        };
        let moving = dk != 0 || db != 0.0;
        let note = |f: &mut Frame, key: i32, start: f64, length: f64, velocity: f32, selected: bool, opacity: f32| {
            if !(0..=127).contains(&key) {
                return;
            }
            let x0 = self.x(bounds, start);
            let x1 = self.x(bounds, (start + length).min(self.clip.length));
            let y = self.y(key as u8);
            if y < -NOTE_ROW || y > notes_h {
                return;
            }
            let r = Rectangle::new(Point::new(x0 + 0.5, y + 1.0), Size::new((x1 - x0 - 1.0).max(3.0), NOTE_ROW - 2.0));
            let p = Path::rounded_rectangle(r.position(), r.size(), 3.0.into());
            f.fill(&p, alpha(self.color, (0.45 + 0.55 * velocity) * opacity));
            if selected {
                f.stroke(&p, Stroke::default().with_width(1.5).with_color(TEXT()));
            }
        };
        let resize = match state.drag {
            Some(Drag::Resize { index, length }) => Some((self.clip.notes[index].length, length)),
            _ => None,
        };
        let vel_drag = match state.drag {
            Some(Drag::Velocity { index, value }) => Some((index, value)),
            _ => None,
        };
        for (i, n) in self.clip.notes.iter().enumerate() {
            if n.start >= self.clip.length {
                continue;
            }
            let sel = self.selected.contains(&i);
            let ghost = sel && moving && !copying;
            let len = match resize {
                Some((from, to)) if sel => (n.length + to - from).max(0.01),
                _ => n.length,
            };
            note(&mut f, n.key as i32, n.start, len, n.velocity, sel, if ghost { 0.3 } else { 1.0 });
        }
        if moving {
            for (i, n) in self.clip.notes.iter().enumerate() {
                if self.selected.contains(&i) {
                    note(&mut f, n.key as i32 + dk, (n.start + db).max(0.0), n.length, n.velocity, true, 1.0);
                }
            }
        }
        if let Some(Drag::New { key, start, length }) = state.drag {
            note(&mut f, key as i32, start, length, 0.8, true, 1.0);
        }
        if let Some(Drag::Box { from, to }) = state.drag {
            let pos = Point::new(from.x.min(to.x), from.y.min(to.y));
            let size = Size::new((from.x - to.x).abs(), (from.y - to.y).abs());
            f.fill_rectangle(pos, size, alpha(VIOLET(), 0.08));
            f.stroke(&Path::rectangle(pos, size), Stroke::default().with_width(1.0).with_color(alpha(VIOLET(), 0.6)));
        }

        // velocities
        f.fill_rectangle(Point::new(0.0, notes_h), Size::new(w, VEL), BG());
        f.fill_rectangle(Point::new(0.0, notes_h), Size::new(w, 1.0), LINE());
        f.fill_text(Text {
            content: "VELOCITY".into(),
            position: Point::new(8.0, notes_h + 8.0),
            color: DIM(),
            size: 9.0.into(),
            font: SANS,
            ..Text::default()
        });
        for (i, n) in self.clip.notes.iter().enumerate() {
            if n.start >= self.clip.length {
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

        if let Some(b) = self.step {
            let x = self.x(bounds, b).round();
            f.fill_rectangle(Point::new(x, 0.0), Size::new(2.0, notes_h), alpha(MINT(), 0.8));
        }
        if let Some(b) = self.playhead {
            let x = self.x(bounds, b).round();
            f.fill_rectangle(Point::new(x, 0.0), Size::new(1.5, bounds.height), AMBER());
        }
        if self.clip.notes.is_empty() {
            f.fill_text(Text {
                content: "Click to add a note. Drag as you click to make it longer.".into(),
                position: Point::new(KEYS + (w - KEYS) / 2.0, notes_h / 2.0),
                color: DIM(),
                size: 13.0.into(),
                font: SANS,
                align_x: iced::advanced::text::Alignment::Center,
                align_y: alignment::Vertical::Center,
                ..Text::default()
            });
        }
        vec![f.into_geometry()]
    }

    fn mouse_interaction(&self, state: &State, bounds: Rectangle, cursor: Cursor) -> Interaction {
        match state.drag {
            Some(Drag::Move { .. }) => return Interaction::Grabbing,
            Some(Drag::Resize { .. }) | Some(Drag::New { .. }) => return Interaction::ResizingHorizontally,
            Some(Drag::Velocity { .. }) => return Interaction::ResizingVertically,
            _ => {}
        }
        let Some(p) = cursor.position_in(bounds) else { return Interaction::default() };
        if p.x < KEYS {
            return Interaction::Pointer;
        }
        if p.y >= self.notes_h(bounds) {
            return Interaction::ResizingVertically;
        }
        match self.hit(bounds, p) {
            Some((_, true)) => Interaction::ResizingHorizontally,
            Some(_) => Interaction::Grab,
            None => Interaction::Crosshair,
        }
    }
}

fn color_hex(hex: u32) -> Color {
    super::style::ink(Color::from_rgb8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8))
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
