// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The drum grid: a Kit clip as steps, a row per pad. Click a step to set or clear it, or drag along
//! a row to do so to them all. What a click does is chosen under the grid; or, at once, shift-click
//! for an accent, alt-click for a flam. A right-click on a hit has a menu of all that.

use iced::mouse::{self, Button, Cursor};
use iced::widget::canvas::{self, Event, Frame, Geometry, Path, Stroke, Text};
use iced::{Color, Point, Rectangle, Renderer, Size, Theme, keyboard};

use super::Message;
use super::style::*;
use super::widgets::dragged_to;
use crate::model::Clip;

pub const NAMES: f32 = 110.0;
/// The count along the top.
pub const HEAD: f32 = 16.0;

/// A beat to start from, a bar long: the pad's name, and where it's hit.
pub const FIRST: [(&str, &[f64]); 3] =
    [("Kick", &[0.0, 2.0]), ("Snare", &[1.0, 3.0]), ("Closed hat", &[0.0, 0.5, 1.0, 1.5, 2.0, 2.5, 3.0, 3.5])];

/// The drums most beats are made of: the rest are there when they're asked for, or used.
pub const MAIN: [&str; 8] = ["Kick", "Snare", "Clap", "Closed hat", "Open hat", "Low tom", "High tom", "Crash"];

/// What a click on a square makes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Hit {
    #[default]
    Plain,
    Loud,
    Double,
    Sometimes,
}

pub struct Grid<'a> {
    pub hit: Hit,
    pub clip: &'a Clip,
    pub pads: Vec<(u8, String)>,
    pub step: f64,
    pub color: Color,
    pub beats_per_bar: u32,
    /// Where the playhead is in the clip.
    pub playhead: Option<f64>,
    /// Drums with a sound of their own, and what it is.
    pub other: Vec<(u8, String)>,
    /// Outline a first beat to fill in.
    pub first: bool,
    /// Only this much of it goes round.
    pub round: Option<(f64, f64)>,
    /// It can be made to, by the numbers at the top.
    pub can_round: bool,
}

#[derive(Default)]
pub struct State {
    modifiers: keyboard::Modifiers,
    over: Option<(u8, usize)>,
    /// The drum's name that's pointed at.
    name: Option<usize>,
    /// Squares being filled (or cleared) by a drag: the drum, whether filled, and the last of them.
    paint: Option<(u8, bool, usize)>,
    /// Beats being picked along the numbers: where that began, and where it is.
    count: Option<(usize, usize)>,
}

/// Where a drum's name has the way to another sound, across.
const CHANGE: f32 = 62.0;

impl Grid<'_> {
    fn steps(&self) -> usize {
        ((self.clip.extent() / self.step).round() as usize).max(1)
    }
    fn cell(&self, bounds: Rectangle) -> Size {
        let rows = self.pads.len().max(1) as f32;
        Size::new((bounds.width - NAMES) / self.steps() as f32, ((bounds.height - HEAD) / rows).min(32.0))
    }
    /// Which beat's number is there, or nearest.
    fn number(&self, bounds: Rectangle, x: f32) -> usize {
        let beat = ((x - NAMES) / self.cell(bounds).width) as f64 * self.step;
        let last = (self.clip.extent() - 1e-6).max(0.0) as usize;
        (beat.max(0.0) as usize).min(last)
    }
    fn at(&self, bounds: Rectangle, p: Point) -> Option<(u8, f64)> {
        if p.x < NAMES || p.y < HEAD {
            return None;
        }
        let c = self.cell(bounds);
        let row = ((p.y - HEAD) / c.height) as usize;
        let col = ((p.x - NAMES) / c.width) as usize;
        let key = self.pads.get(row)?.0;
        (col < self.steps()).then_some((key, col as f64 * self.step))
    }
    fn paint(&self, key: u8, from: usize, to: usize, on: bool) -> Message {
        Message::GridPaint { key, from: from as f64 * self.step, to: to as f64 * self.step, step: self.step, on }
    }
    /// The note on a step, if there is one.
    fn note(&self, key: u8, start: f64) -> Option<&crate::model::Note> {
        self.clip.notes.iter().find(|n| n.key == key && (n.start - start).abs() < self.step * 0.5)
    }
}

impl canvas::Program<Message> for Grid<'_> {
    type State = State;

    fn update(
        &self,
        state: &mut State,
        event: &Event,
        bounds: Rectangle,
        cursor: Cursor,
    ) -> Option<canvas::Action<Message>> {
        if let Event::Keyboard(keyboard::Event::ModifiersChanged(m)) = event {
            state.modifiers = *m;
            return None;
        }
        if let Event::Mouse(mouse::Event::ButtonReleased(Button::Left)) = event
            && let Some((a, b)) = state.count.take()
        {
            // One that's only clicked is for its bar.
            let bar = self.beats_per_bar.max(1) as usize;
            let (from, to) = if a == b { (a / bar * bar, (a / bar + 1) * bar) } else { (a.min(b), a.max(b) + 1) };
            return Some(canvas::Action::publish(Message::LoopBeats(from as f64, to as f64)).and_capture());
        }
        if let Event::Mouse(mouse::Event::CursorMoved { .. }) = event
            && let Some((a, was)) = state.count
        {
            let b = self.number(bounds, dragged_to(cursor, bounds)?.x);
            state.count = Some((a, b));
            return (b != was).then(|| canvas::Action::request_redraw().and_capture());
        }
        if let Event::Mouse(mouse::Event::ButtonReleased(Button::Left)) = event {
            state.paint.take()?;
            return Some(canvas::Action::publish(Message::Released));
        }
        if let Event::Mouse(mouse::Event::CursorMoved { .. }) = event
            && let Some((key, on, last)) = state.paint
        {
            // Along its own row, however the hand wanders; and none's missed by a quick one.
            let x = dragged_to(cursor, bounds)?.x - NAMES;
            let s = ((x / self.cell(bounds).width).max(0.0) as usize).min(self.steps() - 1);
            state.over = Some((key, s));
            if s == last {
                return None;
            }
            state.paint = Some((key, on, s));
            let from = if s > last { last + 1 } else { s };
            let to = if s > last { s } else { last - 1 };
            return Some(canvas::Action::publish(self.paint(key, from, to, on)).and_capture());
        }
        if let Event::Mouse(mouse::Event::CursorMoved { .. }) = event {
            let name = cursor
                .position_in(bounds)
                .filter(|p| p.x < NAMES && p.y >= HEAD)
                .map(|p| ((p.y - HEAD) / self.cell(bounds).height) as usize);
            if name != state.name {
                state.name = name;
                state.over = None;
                return Some(canvas::Action::request_redraw());
            }
            // The square under the pointer lights up.
            let over = cursor
                .position_in(bounds)
                .and_then(|p| self.at(bounds, p))
                .map(|(k, s)| (k, (s / self.step).round() as usize));
            if over != state.over {
                state.over = over;
                return Some(canvas::Action::request_redraw());
            }
            return None;
        }
        let Event::Mouse(mouse::Event::ButtonPressed(b)) = event else { return None };
        let p = cursor.position_in(bounds)?;
        if self.can_round && *b == Button::Left && p.x >= NAMES && p.y < HEAD {
            let n = self.number(bounds, p.x);
            state.count = Some((n, n));
            return Some(canvas::Action::request_redraw().and_capture());
        }
        if p.x < NAMES {
            if p.y < HEAD {
                return None;
            }
            let row = ((p.y - HEAD) / self.cell(bounds).height) as usize;
            let key = self.pads.get(row)?.0;
            let m = if *b == Button::Right || p.x >= CHANGE {
                Message::DrumMenu(key)
            } else {
                Message::Audition { key, on: true }
            };
            return Some(canvas::Action::publish(m).and_capture());
        }
        let (key, start) = self.at(bounds, p)?;
        let m = match b {
            Button::Right => {
                let start = self.note(key, start).map(|n| n.start);
                Message::HitMenu(start.map(|s| (key, s)))
            }
            Button::Left if state.modifiers.shift() => Message::GridAccent(key, start),
            Button::Left if state.modifiers.alt() => Message::GridFlam(key, start),
            Button::Left => match self.hit {
                Hit::Plain => {
                    let (on, s) = (self.note(key, start).is_none(), (start / self.step).round() as usize);
                    state.paint = Some((key, on, s));
                    self.paint(key, s, s, on)
                }
                Hit::Loud => Message::GridAccent(key, start),
                Hit::Double => Message::GridFlam(key, start),
                Hit::Sometimes => Message::GridChance(key, start),
            },
            _ => return None,
        };
        Some(canvas::Action::publish(m).and_capture())
    }

    fn draw(&self, state: &State, renderer: &Renderer, _: &Theme, bounds: Rectangle, _: Cursor) -> Vec<Geometry> {
        let mut f = Frame::new(renderer, bounds.size());
        let c = self.cell(bounds);
        let steps = self.steps();
        let per_beat = (1.0 / self.step).round().max(1.0) as usize;
        let per_bar = per_beat * self.beats_per_bar.max(1) as usize;
        if let Some((a, b)) = state.count {
            let x = |beat: usize| NAMES + (beat as f64 / self.step) as f32 * c.width;
            let (from, to) = (x(a.min(b)), x(a.max(b) + 1).min(bounds.width));
            f.fill_rectangle(Point::new(from, 0.0), Size::new(to - from, HEAD - 2.0), alpha(MINT(), 0.35));
        }
        // The count: 1 2 3 4.
        for s in (0..steps).step_by(per_beat) {
            f.fill_text(Text {
                content: format!("{}", (s % per_bar) / per_beat + 1),
                position: Point::new(NAMES + s as f32 * c.width + 4.0, HEAD / 2.0),
                color: if s % per_bar == 0 { TEXT() } else { DIM() },
                size: 10.0.into(),
                font: SANS,
                align_y: iced::alignment::Vertical::Center,
                ..Text::default()
            });
        }
        for (r, (key, name)) in self.pads.iter().enumerate() {
            let y = HEAD + r as f32 * c.height;
            let first = FIRST.iter().find(|(n, _)| self.first && n == name).map(|(_, at)| *at).unwrap_or(&[]);
            f.fill_text(Text {
                content: self.other.iter().find(|o| o.0 == *key).map_or(name, |o| &o.1).clone(),
                position: Point::new(8.0, y + c.height / 2.0),
                color: if self.other.iter().any(|o| o.0 == *key) { AMBER() } else { DIM() },
                size: 11.0.into(),
                font: SANS,
                align_y: iced::alignment::Vertical::Center,
                ..Text::default()
            });
            if state.name == Some(r) {
                f.fill_rectangle(Point::new(CHANGE, y), Size::new(NAMES - CHANGE, c.height), PANEL());
                f.fill_text(Text {
                    content: "Change".into(),
                    position: Point::new(CHANGE + 4.0, y + c.height / 2.0),
                    color: TEXT(),
                    size: 11.0.into(),
                    font: SANS,
                    align_y: iced::alignment::Vertical::Center,
                    ..Text::default()
                });
            }
            for s in 0..steps {
                let x = NAMES + s as f32 * c.width;
                let beat_start = s % per_beat == 0;
                let shade = if state.over == Some((*key, s)) {
                    alpha(self.color, 0.3)
                } else if (s / per_beat).is_multiple_of(2) {
                    ink(iced::color!(0x1a1e29))
                } else {
                    ink(iced::color!(0x12151d))
                };
                f.fill_rectangle(Point::new(x + 1.0, y + 1.0), Size::new(c.width - 2.0, c.height - 2.0), shade);
                if s % per_bar == 0 {
                    f.fill_rectangle(Point::new(x, y), Size::new(1.0, c.height), LINE());
                } else if beat_start {
                    f.fill_rectangle(Point::new(x, y), Size::new(1.0, c.height), alpha(LINE(), 0.6));
                }
                let at = s as f64 * self.step;
                if first.iter().any(|b| (b - at).abs() < 1e-6) && self.note(*key, at).is_none() {
                    f.stroke(
                        &Path::rectangle(Point::new(x + 3.0, y + 3.0), Size::new(c.width - 6.0, c.height - 6.0)),
                        Stroke::default().with_color(alpha(AMBER(), 0.8)).with_width(1.0),
                    );
                }
                if let Some(n) = self.note(*key, s as f64 * self.step) {
                    let a = 0.35 + 0.65 * n.velocity.clamp(0.0, 1.0);
                    // Chance: the share of the cell filled, from the bottom.
                    let h = (c.height - 6.0) * n.chance.clamp(0.1, 1.0);
                    f.fill_rectangle(
                        Point::new(x + 3.0, y + 3.0 + (c.height - 6.0 - h)),
                        Size::new(c.width - 6.0, h),
                        alpha(self.color, a),
                    );
                    if n.chance < 1.0 {
                        f.stroke(
                            &Path::rectangle(Point::new(x + 3.0, y + 3.0), Size::new(c.width - 6.0, c.height - 6.0)),
                            Stroke::default().with_color(alpha(self.color, 0.6)).with_width(1.0),
                        );
                    }
                    if n.velocity > 0.95 {
                        f.fill(&Path::circle(Point::new(x + c.width / 2.0, y + c.height / 2.0), 2.5), BG());
                    }
                    if n.flam {
                        f.fill_rectangle(Point::new(x + 3.0, y + 3.0), Size::new(3.0, c.height - 6.0), TEXT());
                    }
                }
            }
        }
        if let Some((a, b)) = self.round {
            let at = |b: f64| (NAMES + (b / self.step) as f32 * c.width).clamp(NAMES, bounds.width);
            let tall = c.height * self.pads.len() as f32;
            f.fill_rectangle(Point::new(NAMES, HEAD), Size::new(at(a) - NAMES, tall), alpha(BG(), 0.65));
            f.fill_rectangle(Point::new(at(b), HEAD), Size::new(bounds.width - at(b), tall), alpha(BG(), 0.65));
        }
        if let Some(ph) = self.playhead {
            let x = NAMES + (ph / self.step) as f32 * c.width;
            f.fill_rectangle(Point::new(x, HEAD), Size::new(1.5, c.height * self.pads.len() as f32), TEXT());
        }
        vec![f.into_geometry()]
    }

    fn mouse_interaction(&self, _: &State, bounds: Rectangle, cursor: Cursor) -> mouse::Interaction {
        if cursor.is_over(bounds) { mouse::Interaction::Pointer } else { mouse::Interaction::default() }
    }
}
