// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The Studio's page to draw a way of moving on: one time round, from left to right. What's done
//! with it is studio/moving.rs's; the shapes themselves are src/studio/shapes.rs's.

use iced::mouse::{self, Button, Cursor, Interaction};
use iced::widget::canvas::{self, Action, Event, Frame, Geometry, Path};
use iced::{Color, Point, Rectangle, Renderer, Size, Theme};

use super::Message;
use super::neon::*;
use super::style::alpha;
use crate::studio::shapes::POINTS;

/// What's asked of the shape something moves in.
#[derive(Clone, Debug)]
pub enum ShapeDo {
    /// Draw how this LFO goes, or go back to the picture.
    Open(usize),
    Close,
    Put(usize, Vec<f32>),
    /// One of the shapes to begin from.
    Use(usize, &'static str),
    /// Draw in so many steps (0: smoothly).
    Steps(usize),
    /// Each note goes through it once, or it goes round and round.
    Once(usize, bool),
}

pub(super) struct Sheet {
    pub lfo: usize,
    pub shape: Vec<f32>,
    pub steps: usize,
    pub straight: bool,
    /// How far round it is just now.
    pub now: Option<f32>,
    /// What its top and its bottom are.
    pub ends: (String, String),
    /// It stays at its end.
    pub once: bool,
    pub hue: Color,
}

#[derive(Default)]
pub(super) struct Pen {
    held: Option<Stroke>,
    shift: bool,
}

/// A line being drawn.
struct Stroke {
    shape: Vec<f32>,
    /// What the shape was before it.
    was: Vec<f32>,
    /// Where the pointer started, and where it last was.
    from: (f32, f32),
    last: (f32, f32),
}

impl Sheet {
    fn area(s: Size) -> Rectangle {
        Rectangle::new(Point::new(1.0, 30.0), Size::new((s.width - 2.0).max(1.0), (s.height - 60.0).max(1.0)))
    }

    /// Where in the shape a place is: how far round, and how high.
    fn off(r: &Rectangle, p: Point) -> (f32, f32) {
        let y = 1.0 - (p.y - r.y) / r.height * 2.0;
        // The ends and the middle are easy to find.
        let y = [-1.0, 0.0, 1.0].into_iter().find(|v: &f32| (v - y).abs() < 0.03).unwrap_or(y);
        (((p.x - r.x) / r.width).clamp(0.0, 1.0), y.clamp(-1.0, 1.0))
    }

    fn on(r: &Rectangle, x: f32, y: f32) -> Point {
        Point::new(r.x + r.width * x, r.y + r.height * (0.5 - y / 2.0))
    }

    /// A line put in it from one place to another; or, in steps, each step it crosses as high as
    /// the line is there.
    fn lined(&self, w: &mut [f32], a: (f32, f32), b: (f32, f32)) {
        let (l, r) = if a.0 <= b.0 { (a, b) } else { (b, a) };
        let last = (POINTS - 1) as f32;
        let height = |x: f32| {
            let t = if r.0 - l.0 < 1e-4 { 1.0 } else { ((x - l.0) / (r.0 - l.0)).clamp(0.0, 1.0) };
            // Where it's only a point, it's the one that's just been drawn.
            if r.0 - l.0 < 1e-4 { b.1 } else { l.1 + (r.1 - l.1) * t }
        };
        if self.steps > 0 {
            let n = self.steps as f32;
            let step = |x: f32| (x * n).floor().min(n - 1.0);
            for (i, y) in w.iter_mut().enumerate() {
                let k = step(i as f32 / last);
                if (step(l.0)..=step(r.0)).contains(&k) {
                    let under = if k == step(b.0) { b.1 } else { height((k + 0.5) / n) };
                    *y = under;
                }
            }
            return;
        }
        let (from, to) = ((l.0 * last).round() as usize, (r.0 * last).round() as usize);
        for (i, y) in w.iter_mut().enumerate().take(to + 1).skip(from) {
            *y = if from == to { b.1 } else { height(i as f32 / last) };
        }
    }
}

impl canvas::Program<Message> for Sheet {
    type State = Pen;

    fn update(&self, pen: &mut Pen, event: &Event, bounds: Rectangle, cursor: Cursor) -> Option<Action<Message>> {
        let r = Self::area(bounds.size());
        let redraw = || Some(Action::request_redraw().and_capture());
        match event {
            Event::Keyboard(iced::keyboard::Event::ModifiersChanged(m)) => {
                pen.shift = m.shift();
                None
            }
            Event::Mouse(mouse::Event::ButtonPressed(Button::Left)) => {
                let from = Self::off(&r, cursor.position_in(bounds)?);
                let mut shape = self.shape.clone();
                self.lined(&mut shape, from, from);
                pen.held = Some(Stroke { shape, was: self.shape.clone(), from, last: from });
                redraw()
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                let straight = self.straight != pen.shift;
                let Stroke { shape, was, from, last } = pen.held.as_mut()?;
                let now = Self::off(&r, Point::new(position.x - bounds.x, position.y - bounds.y));
                if straight {
                    shape.clone_from(was);
                    self.lined(shape, *from, now);
                } else {
                    self.lined(shape, *last, now);
                }
                *last = now;
                redraw()
            }
            Event::Mouse(mouse::Event::ButtonReleased(Button::Left)) => {
                let Stroke { shape, .. } = pen.held.take()?;
                Some(Action::publish(Message::StudioShape(ShapeDo::Put(self.lfo, shape))).and_capture())
            }
            _ => None,
        }
    }

    fn draw(&self, pen: &Pen, r: &Renderer, _: &Theme, bounds: Rectangle, _: Cursor) -> Vec<Geometry> {
        let mut frame = Frame::new(r, bounds.size());
        let f = &mut frame;
        let (r, c) = (Self::area(bounds.size()), self.hue);
        let shape = pen.held.as_ref().map_or(&self.shape, |h| &h.shape);
        let lines = if self.steps > 0 { self.steps } else { 8 };
        for k in 0..=lines {
            let x = k as f32 / lines as f32;
            thin(f, Self::on(&r, x, 1.0), Self::on(&r, x, -1.0), hair(if k * 4 % lines == 0 { 0.16 } else { 0.07 }));
        }
        for (v, a) in [(1.0, 0.16), (0.5, 0.05), (0.0, 0.3), (-0.5, 0.05), (-1.0, 0.16)] {
            thin(f, Self::on(&r, 0.0, v), Self::on(&r, 1.0, v), hair(a));
        }
        let last = (shape.len() - 1).max(1) as f32;
        let at = |i: usize| Self::on(&r, i as f32 / last, shape[i]);
        let under = Path::new(|b| {
            b.move_to(Self::on(&r, 0.0, -1.0));
            (0..shape.len()).for_each(|i| b.line_to(at(i)));
            b.line_to(Self::on(&r, 1.0, -1.0));
            b.close();
        });
        f.fill(&under, alpha(c, 0.07));
        tube(f, &line_of((0..shape.len()).map(at)), c, 3.0, 1.0);
        say(f, &*self.ends.0, Point::new(r.x, r.y - 14.0), GREY, 13.0, 1);
        say(f, &*self.ends.1, Point::new(r.x, r.y + r.height + 14.0), GREY, 13.0, 1);
        let end = if self.once { "Then it stays here" } else { "Then round again" };
        say(f, end, Point::new(r.x + r.width, r.y + r.height + 14.0), GREY, 13.0, -1);
        if let Some(x) = self.now {
            let x = x.clamp(0.0, 1.0);
            let i = x * last;
            let (a, b) = (shape[i as usize], shape[(i as usize + 1).min(shape.len() - 1)]);
            thin(f, Self::on(&r, x, 1.0), Self::on(&r, x, -1.0), hair(0.35));
            spark(f, Self::on(&r, x, a + (b - a) * i.fract()), c, 7.0, 1.0);
        }
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(&self, _: &Pen, bounds: Rectangle, cursor: Cursor) -> Interaction {
        if cursor.is_over(bounds) { Interaction::Crosshair } else { Interaction::default() }
    }
}
