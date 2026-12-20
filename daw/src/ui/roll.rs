// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The piano roll: one clip's notes on a grid of keys by sixteenths, the clip fitted to the
//! width. Click an empty cell to add a note (drag to draw it longer), drag a note to move it,
//! drag its right edge to resize it, double-click it to delete it. The keys on the left play
//! the track's instrument; a Kit track names its pads there instead. Scroll to move up and
//! down the keyboard.

use iced::advanced::mouse::Click;
use iced::mouse::{self, Button, Cursor, Interaction};
use iced::widget::canvas::{self, Action, Event, Frame, Geometry, Path, Stroke, Text};
use iced::{Color, Point, Rectangle, Renderer, Size, Theme, alignment};

use super::Message;
use super::style::*;
use crate::model::Clip;

pub const KEYS: f32 = 72.0;
pub const NOTE_ROW: f32 = 14.0;
const EDGE: f32 = 6.0;
const GRID: f64 = 0.25;

pub struct Roll<'a> {
    pub clip: &'a Clip,
    pub color: Color,
    /// the key at the top row
    pub top: u8,
    pub selected: Option<usize>,
    /// pad names by note, for a Kit track
    pub pads: Option<&'a [(u8, String)]>,
    pub beats_per_bar: u32,
    /// the playhead inside the clip (beats), if it's there
    pub playhead: Option<f64>,
}

#[derive(Clone, Copy)]
enum Drag {
    New { key: u8, start: f64, length: f64 },
    Move { index: usize, grab: f64, key: u8, start: f64, moved: bool },
    Resize { index: usize, length: f64 },
    Key(u8),
}

#[derive(Default)]
pub struct State {
    drag: Option<Drag>,
    last: Option<Click>,
    /// the length the last drawn note had, for the next
    length: Option<f64>,
}

const NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

pub fn key_name(k: u8) -> String {
    format!("{}{}", NAMES[k as usize % 12], k as i32 / 12 - 2)
}

fn black(k: u8) -> bool {
    matches!(k % 12, 1 | 3 | 6 | 8 | 10)
}

impl Roll<'_> {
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
        self.clip.notes.iter().enumerate().rev().find_map(|(i, n)| {
            let (x0, x1) = (self.x(bounds, n.start), self.x(bounds, (n.start + n.length).min(self.clip.length)));
            let y = self.y(n.key);
            (p.x >= x0 && p.x <= x1 && p.y >= y && p.y < y + NOTE_ROW).then_some((i, p.x > x1 - EDGE))
        })
    }
}

impl canvas::Program<Message> for Roll<'_> {
    type State = State;

    fn update(&self, state: &mut State, event: &Event, bounds: Rectangle, cursor: Cursor) -> Option<Action<Message>> {
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(Button::Left)) => {
                let p = cursor.position_in(bounds)?;
                let click = Click::new(p, Button::Left, state.last);
                state.last = Some(click);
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
                            index,
                            grab: self.beat(bounds, p.x) - n.start,
                            key: n.key,
                            start: n.start,
                            moved: false,
                        }
                    });
                    return Some(Action::publish(Message::SelectNote(Some(index))).and_capture());
                }
                let start = ((self.beat(bounds, p.x) / GRID).floor() * GRID).min(self.clip.length - GRID).max(0.0);
                let length = state.length.unwrap_or(GRID).min(self.clip.length - start);
                state.drag = Some(Drag::New { key, start, length });
                Some(Action::publish(Message::Audition { key, on: true }).and_capture())
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                let drag = state.drag.as_mut()?;
                let p = cursor.position_from(bounds.position())?;
                match drag {
                    Drag::New { start, length, .. } => {
                        let end = (self.beat(bounds, p.x) / GRID).ceil() * GRID;
                        *length = (end - *start).max(GRID).min(self.clip.length - *start);
                    }
                    Drag::Move { grab, key, start, moved, .. } => {
                        let s = ((self.beat(bounds, p.x) - *grab) / GRID).round() * GRID;
                        let s = s.clamp(0.0, (self.clip.length - GRID).max(0.0));
                        let k = self.key(p.y);
                        if s != *start || k != *key {
                            *moved = true;
                        }
                        *start = s;
                        *key = k;
                    }
                    Drag::Resize { index, length } => {
                        let n = self.clip.notes[*index];
                        let end = (self.beat(bounds, p.x) / GRID).round() * GRID;
                        *length = (end - n.start).max(GRID);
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
                    Drag::Move { index, key, start, moved: true, .. } => Message::MoveNote { index, key, start },
                    Drag::Move { .. } => return Some(Action::request_redraw()),
                    Drag::Resize { index, length } => {
                        state.length = Some(length);
                        Message::ResizeNote { index, length }
                    }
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
        let (w, h) = (bounds.width, bounds.height);
        f.fill_rectangle(Point::ORIGIN, bounds.size(), LANE);
        let rows = (h / NOTE_ROW).ceil() as i32 + 1;

        // rows, and the keys (or the kit's pads) down the left
        for r in 0..rows {
            let k = self.top as i32 - r;
            if !(0..=127).contains(&k) {
                continue;
            }
            let k = k as u8;
            let y = r as f32 * NOTE_ROW;
            let pad = self.pads.and_then(|p| p.iter().find(|(n, _)| *n == k));
            let shade = if self.pads.is_some() {
                if pad.is_some() { LANE_ALT } else { BG }
            } else if black(k) {
                BG
            } else {
                LANE_ALT
            };
            f.fill_rectangle(Point::new(KEYS, y), Size::new(w - KEYS, NOTE_ROW), shade);
            if k.is_multiple_of(12) || k % 12 == 5 {
                f.fill_rectangle(Point::new(KEYS, y + NOTE_ROW - 1.0), Size::new(w - KEYS, 1.0), LINE);
            }
            let (keycol, label) = match pad {
                Some((_, name)) => (LANE_ALT, Some(name.clone())),
                None if self.pads.is_some() => (BG, None),
                None => (
                    if black(k) { color(0x14161d) } else { color(0xc9c7d4) },
                    k.is_multiple_of(12).then(|| key_name(k)),
                ),
            };
            f.fill_rectangle(Point::new(0.0, y), Size::new(KEYS - 1.0, NOTE_ROW - 1.0), keycol);
            if let Some(label) = label {
                f.fill_text(Text {
                    content: label,
                    position: Point::new(KEYS - 6.0, y + NOTE_ROW / 2.0),
                    color: if pad.is_some() { TEXT } else { BG },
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
        let steps = (self.clip.length / GRID).round() as i64;
        for s in 0..=steps {
            let b = s as f64 * GRID;
            let x = self.x(bounds, b).round();
            let c = if b % self.beats_per_bar as f64 == 0.0 {
                alpha(DIM, 0.55)
            } else if b.fract() == 0.0 {
                LINE
            } else if ppb * GRID >= 10.0 {
                alpha(LINE, 0.4)
            } else {
                continue;
            };
            f.fill_rectangle(Point::new(x, 0.0), Size::new(1.0, h), c);
        }
        f.fill_rectangle(Point::new(KEYS - 1.0, 0.0), Size::new(1.0, h), LINE);

        // the notes
        let moving = match state.drag {
            Some(Drag::Move { index, moved: true, .. }) | Some(Drag::Resize { index, .. }) => Some(index),
            _ => None,
        };
        let note = |f: &mut Frame, key: u8, start: f64, length: f64, velocity: f32, selected: bool, opacity: f32| {
            let x0 = self.x(bounds, start);
            let x1 = self.x(bounds, (start + length).min(self.clip.length));
            let r = Rectangle::new(
                Point::new(x0 + 0.5, self.y(key) + 1.0),
                Size::new((x1 - x0 - 1.0).max(3.0), NOTE_ROW - 2.0),
            );
            let p = Path::rounded_rectangle(r.position(), r.size(), 3.0.into());
            f.fill(&p, alpha(self.color, (0.45 + 0.55 * velocity) * opacity));
            if selected {
                f.stroke(&p, Stroke::default().with_width(1.5).with_color(TEXT));
            }
        };
        for (i, n) in self.clip.notes.iter().enumerate() {
            if n.start >= self.clip.length {
                continue;
            }
            note(
                &mut f,
                n.key,
                n.start,
                n.length,
                n.velocity,
                self.selected == Some(i),
                if moving == Some(i) { 0.3 } else { 1.0 },
            );
        }
        match state.drag {
            Some(Drag::New { key, start, length }) => note(&mut f, key, start, length, 0.8, true, 1.0),
            Some(Drag::Move { index, key, start, moved: true, .. }) => {
                let n = self.clip.notes[index];
                note(&mut f, key, start, n.length, n.velocity, true, 1.0)
            }
            Some(Drag::Resize { index, length }) => {
                let n = self.clip.notes[index];
                note(&mut f, n.key, n.start, length, n.velocity, true, 1.0)
            }
            _ => {}
        }

        if let Some(b) = self.playhead {
            let x = self.x(bounds, b).round();
            f.fill_rectangle(Point::new(x, 0.0), Size::new(1.5, h), AMBER);
        }
        vec![f.into_geometry()]
    }

    fn mouse_interaction(&self, state: &State, bounds: Rectangle, cursor: Cursor) -> Interaction {
        match state.drag {
            Some(Drag::Move { .. }) => return Interaction::Grabbing,
            Some(Drag::Resize { .. }) | Some(Drag::New { .. }) => return Interaction::ResizingHorizontally,
            _ => {}
        }
        let Some(p) = cursor.position_in(bounds) else { return Interaction::default() };
        if p.x < KEYS {
            return Interaction::Pointer;
        }
        match self.hit(bounds, p) {
            Some((_, true)) => Interaction::ResizingHorizontally,
            Some(_) => Interaction::Grab,
            None => Interaction::Crosshair,
        }
    }
}

fn color(hex: u32) -> Color {
    Color::from_rgb8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}
