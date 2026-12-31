// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The Studio's picture of a synth's effects: boxes along a wire that the sound goes down, each
//! with a likeness of what it does. Press one to work on it, drag it to put it elsewhere. What's
//! done with that is studio/effects.rs's here; the effects themselves are src/studio/effects.rs's.

use std::f32::consts::TAU;

use iced::mouse::{self, Button, Cursor, Interaction};
use iced::widget::canvas::{self, Action, Event, Frame, Geometry, Path};
use iced::{Color, Point, Rectangle, Renderer, Size, Theme, Vector};

use super::Message;
use super::neon::*;
use super::style::alpha;

/// What's asked of a sound's effects. They're known by their places in the engine, from 1.
#[derive(Clone, Debug)]
pub enum EffectDo {
    Of(usize),
    /// Another, by its kind, after the rest.
    Add(&'static str),
    TakeOut,
    Earlier,
    Later,
    /// This one, to be the nth.
    Put(usize, usize),
    /// Which part of the sound it's on.
    On(f32),
}

pub(super) struct Link {
    pub n: usize,
    pub name: &'static str,
    pub kind: &'static str,
    pub mix: f32,
    /// Something moves one of its dials.
    pub moving: bool,
}

pub(super) struct Chain {
    pub all: Vec<Link>,
    pub now: usize,
    pub hue: Color,
}

#[derive(Default)]
pub(super) struct Carry {
    /// Which it has hold of, where it took hold, and where it is.
    held: Option<(usize, Point, Point)>,
}

impl Carry {
    fn moved(&self) -> bool {
        self.held.is_some_and(|(_, a, b)| (a - b).x.hypot((a - b).y) > 6.0)
    }
}

/// The most on a line.
const ACROSS: usize = 6;

impl Chain {
    fn boxes(&self, s: Size) -> Vec<Rectangle> {
        let n = self.all.len().max(1);
        let lines = n.div_ceil(ACROSS);
        let across = n.div_ceil(lines);
        let (lead, gap) = (34.0, 24.0);
        let w = ((s.width - 2.0 * lead + gap) / across as f32 - gap).min(210.0);
        let h = ((s.height - 12.0) / lines as f32 - 16.0).clamp(24.0, 190.0);
        let row = h + 16.0;
        let top = (s.height - row * lines as f32 + 16.0) / 2.0;
        (0..self.all.len())
            .map(|i| {
                let at = Point::new(lead + (i % across) as f32 * (w + gap), top + (i / across) as f32 * row);
                Rectangle::new(at, Size::new(w, h))
            })
            .collect()
    }

    /// Which place among them somewhere is nearest to.
    fn nearest(&self, s: Size, p: Point) -> usize {
        let far = |r: &Rectangle| (r.center() - p).x.hypot((r.center() - p).y * 2.0);
        let all = self.boxes(s);
        (0..all.len()).min_by(|a, b| far(&all[*a]).total_cmp(&far(&all[*b]))).unwrap_or(0)
    }
}

/// A likeness of what an effect does, `t` across (0 .. 1), as high as 1 or as low as -1.
fn likeness(kind: &str, t: f32) -> f32 {
    let wave = |n: f32| (TAU * n * t).sin();
    match kind {
        "reverb" | "hall" => wave(17.0) * (-t * 3.2).exp(),
        "delay" => wave(20.0) * (-((t * 4.0).fract()) * 7.0).exp() * (1.0 - 0.25 * (t * 4.0).floor()),
        "chorus" | "dimension" => 0.55 * wave(3.0) + 0.4 * wave(3.7),
        "flanger" => wave(2.0 + 7.0 * t) * 0.8,
        "phaser" => 0.8 * (1.0 - 1.9 * (-((t * 3.0).fract() - 0.5).powi(2) * 40.0).exp()),
        "comp" | "multiband" => (t * 1.5).min(0.6 + (t - 0.4) * 0.3) * 1.8 - 1.0,
        "eq" => 0.75 * (-((t - 0.3) * 8.0).powi(2)).exp() - 0.65 * (-((t - 0.72) * 8.0).powi(2)).exp(),
        "distortion" => (wave(2.5) * 3.0).clamp(-0.75, 0.75),
        "filter" => 1.4 / (1.0 + ((t - 0.62) * 18.0).exp()) - 0.7,
        "freqshift" => wave(2.0 + 10.0 * t * t) * 0.7,
        _ => wave(1.0) * 0.6,
    }
}

impl canvas::Program<Message> for Chain {
    type State = Carry;

    fn update(&self, g: &mut Carry, event: &Event, bounds: Rectangle, cursor: Cursor) -> Option<Action<Message>> {
        let s = bounds.size();
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(Button::Left)) => {
                let p = cursor.position_in(bounds)?;
                let i = self.boxes(s).iter().position(|r| r.contains(p))?;
                g.held = Some((i, p, p));
                Some(Action::publish(Message::StudioEffect(EffectDo::Of(self.all[i].n))).and_capture())
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                g.held.as_mut()?.2 = Point::new(position.x - bounds.x, position.y - bounds.y);
                Some(Action::request_redraw().and_capture())
            }
            Event::Mouse(mouse::Event::ButtonReleased(Button::Left)) => {
                let moved = g.moved();
                let (i, _, p) = g.held.take()?;
                let to = self.nearest(s, p);
                if !moved || to == i || i >= self.all.len() {
                    return Some(Action::request_redraw());
                }
                Some(Action::publish(Message::StudioEffect(EffectDo::Put(self.all[i].n, to))).and_capture())
            }
            _ => None,
        }
    }

    fn draw(&self, g: &Carry, r: &Renderer, _: &Theme, bounds: Rectangle, _: Cursor) -> Vec<Geometry> {
        let mut frame = Frame::new(r, bounds.size());
        let (f, s, c) = (&mut frame, bounds.size(), self.hue);
        let all = self.boxes(s);
        let (Some(first), Some(last)) = (all.first(), all.last()) else {
            // A wire with nothing on it.
            let y = s.height / 2.0;
            tube(f, &Path::line(Point::new(20.0, y), Point::new(s.width - 20.0, y)), c, 2.4, 0.6);
            return vec![frame.into_geometry()];
        };
        // The wire: in on the left, through each, and out.
        let mut wire = vec![(Point::new(0.0, first.center_y()), Point::new(first.x, first.center_y()))];
        for w in all.windows(2) {
            let (a, b) = (w[0], w[1]);
            let from = Point::new(a.x + a.width, a.center_y());
            if (a.y - b.y).abs() < 1.0 {
                wire.push((from, Point::new(b.x, b.center_y())));
            } else {
                // On to the next line.
                wire.push((from, Point::new(s.width - 4.0, from.y)));
                wire.push((Point::new(0.0, b.center_y()), Point::new(b.x, b.center_y())));
            }
        }
        wire.push((Point::new(last.x + last.width, last.center_y()), Point::new(s.width, last.center_y())));
        for (a, b) in wire {
            trace(f, &Path::line(a, b), c, 1.8, 0.8);
        }
        let carried = g.held.filter(|_| g.moved());
        for (i, (at, l)) in all.iter().zip(&self.all).enumerate() {
            let away = carried.is_some_and(|h| h.0 == i);
            self.one(f, *at, l, if away { 0.3 } else { 1.0 });
        }
        if let Some((i, from, now)) = carried.filter(|h| h.0 < all.len()) {
            let to = all[self.nearest(s, now)];
            f.stroke(&Path::rectangle(to.position(), to.size()), round(WHITE, 2.0));
            let at = Rectangle::new(all[i].position() + Vector::new(now.x - from.x, now.y - from.y), all[i].size());
            self.one(f, at, &self.all[i], 1.0);
        }
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(&self, g: &Carry, bounds: Rectangle, cursor: Cursor) -> Interaction {
        match cursor.position_in(bounds) {
            _ if g.moved() => Interaction::Grabbing,
            Some(p) if self.boxes(bounds.size()).iter().any(|r| r.contains(p)) => Interaction::Pointer,
            _ => Interaction::default(),
        }
    }
}

impl Chain {
    fn one(&self, f: &mut Frame, at: Rectangle, l: &Link, k: f32) {
        let (c, on) = (self.hue, l.n == self.now);
        let shape = Path::rounded_rectangle(at.position(), at.size(), 8.0.into());
        f.fill(&shape, NIGHT);
        f.fill(&shape, alpha(c, if on { 0.09 } else { 0.03 } * k));
        if on {
            trace(f, &shape, c, 1.8, k);
        } else {
            f.stroke(&shape, round(alpha(WHITE, 0.25 * k), 1.0));
        }
        let ink = |x: Color| alpha(x, k);
        // What it does, as bright as there is of it; where there's no room, its name's enough.
        let tall = at.height > 70.0;
        if tall {
            let (mid, high) = (at.y + (at.height - 26.0) * 0.52, (at.height - 26.0) * 0.36);
            let (x, w) = (at.x + 12.0, at.width - 24.0);
            let line = line_of((0..=120).map(|i| {
                let t = i as f32 / 120.0;
                Point::new(x + w * t, mid - high * likeness(l.kind, t))
            }));
            trace(f, &line, c, 1.8, k * (0.25 + 0.75 * l.mix));
        }
        let y = if tall { at.y + at.height - 18.0 } else { at.center_y() };
        // As much of the name as there's room for.
        let room = ((at.width - 14.0) / 7.4) as usize;
        let name: String = if l.name.chars().count() <= room {
            l.name.into()
        } else {
            l.name.chars().take(room.saturating_sub(1)).chain(['…']).collect()
        };
        say(f, name, Point::new(at.center_x(), y), ink(if on { WHITE } else { GREY }), 13.0, 0);
        // How much of it there is, along its foot.
        let foot = Point::new(at.x + 8.0, at.y + at.height - 4.0);
        let along = (at.width - 16.0) * l.mix.clamp(0.0, 1.0);
        f.stroke(&Path::line(foot, foot + Vector::new(along, 0.0)), round(ink(c), 2.0));
        if l.moving {
            f.fill(&Path::circle(Point::new(at.x + at.width - 10.0, at.y + 10.0), 3.0), ink(c));
        }
    }
}
