// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! A recording against the song's beats: its wave, where its hits are, and the moments pinned to
//! beats. Double-click a moment to pin it, then drag the pin to the beat it belongs on.

use super::widgets::{Click, dragged_to};
use iced::mouse::{self, Button, Cursor, Interaction};
use iced::widget::canvas::{self, Action, Event, Frame, Geometry, Path, Text};
use iced::{Color, Point, Rectangle, Renderer, Size, Theme};

use super::Message;
use super::style::*;
use crate::edit;
use crate::model::{AudioPart, Clip, Set};
use crate::pool::Audio;
use crate::stretch;
use crate::time;

/// How tall the strip of pins over the wave is.
const TOP: f32 = 18.0;

pub struct Warp<'a> {
    pub set: &'a Set,
    pub clip: &'a Clip,
    pub part: &'a AudioPart,
    pub sound: Option<&'a Audio>,
    /// Where hits start, in seconds.
    pub hits: &'a [f64],
    pub rate: f64,
    pub color: Color,
    /// The part another take can be put in (song beats), if it has takes: dragged across the wave.
    pub marked: Option<(f64, f64)>,
    /// There are takes to choose between, which change over in time with the song; or else what's
    /// marked is to be taken out, wherever it is.
    pub takes: bool,
}

#[derive(Default)]
pub struct State {
    /// What's shown, once it isn't everything: from a beat of the clip, so many of them.
    view: Option<(f64, f64)>,
    /// The pin held, and the beat it's at now.
    held: Option<(usize, f64)>,
    /// The part being marked: the beat it's dragged from, and to.
    mark: Option<(f64, f64)>,
    last: Option<Click>,
}

impl Warp<'_> {
    fn view(&self, s: &State) -> (f64, f64) {
        s.view.unwrap_or((0.0, self.clip.extent().max(0.25)))
    }
    fn x(&self, s: &State, w: f32, beat: f64) -> f32 {
        let (from, long) = self.view(s);
        ((beat - from) / long * w as f64) as f32
    }
    fn beat(&self, s: &State, w: f32, x: f32) -> f64 {
        let (from, long) = self.view(s);
        from + x as f64 / w as f64 * long
    }
    /// The part as it is with the pin held where it's being dragged.
    fn now(&self, s: &State) -> AudioPart {
        let mut p = self.part.clone();
        if let Some((i, beat)) = s.held {
            edit::move_pin(&mut p, i, beat);
        }
        p
    }
    /// The line nearest an x, as a beat of the song, inside the clip.
    fn line(&self, s: &State, w: f32, x: f32) -> f64 {
        let at = self.clip.start + self.beat(s, w, x);
        let g = self.grid(s, w);
        let at = if self.takes { (at / g).round() * g } else { at };
        at.clamp(self.clip.start, self.clip.start + self.clip.length)
    }
    /// The part marked: as it's being dragged, or as it was left. Not if it's all of it.
    fn part(&self, s: &State) -> Option<(f64, f64)> {
        let (a, b) = s.mark.map(|(a, b)| (a.min(b), a.max(b))).or(self.marked)?;
        let all = a <= self.clip.start + 1e-6 && b >= self.clip.start + self.clip.length - 1e-6;
        (b > a + 1e-6 && !all).then_some((a, b))
    }
    /// Beats between the lines drawn: as fine as there's room for.
    fn grid(&self, s: &State, w: f32) -> f64 {
        let px = w as f64 / self.view(s).1;
        let bar = time::bar_of(self.set, self.clip.start).2;
        [0.25, 0.5, 1.0].into_iter().find(|g| g * px >= 11.0).unwrap_or_else(|| {
            let mut g = bar;
            while g * px < 11.0 {
                g *= 2.0;
            }
            g
        })
    }
    fn pin_x(&self, s: &State, part: &AudioPart, w: f32, i: usize) -> f32 {
        self.x(s, w, stretch::content_of(self.set, self.clip, part, part.pins[i].at))
    }
    fn pin_at(&self, s: &State, w: f32, x: f32) -> Option<usize> {
        let far = |i: usize| (self.pin_x(s, self.part, w, i) - x).abs();
        (0..self.part.pins.len()).filter(|i| far(*i) < 8.0).min_by(|a, b| far(*a).total_cmp(&far(*b)))
    }
    /// The moment to pin at an x: the hit there, if there's one near.
    fn moment(&self, s: &State, w: f32, x: f32) -> f64 {
        let at = |t: f64| self.x(s, w, stretch::content_of(self.set, self.clip, self.part, t));
        let near = self.hits.iter().copied().filter(|h| (at(*h) - x).abs() < 9.0);
        near.min_by(|a, b| (at(*a) - x).abs().total_cmp(&(at(*b) - x).abs()))
            .unwrap_or_else(|| stretch::sound_at(self.set, self.clip, self.part, self.beat(s, w, x)))
    }
}

impl canvas::Program<Message> for Warp<'_> {
    type State = State;

    fn update(&self, s: &mut State, event: &Event, bounds: Rectangle, cursor: Cursor) -> Option<Action<Message>> {
        let w = bounds.width;
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(Button::Left)) => {
                let p = cursor.position_in(bounds)?;
                let click = Click::new(p, s.last);
                s.last = Some(click);
                let pin = self.pin_at(s, w, p.x);
                if click.double {
                    s.last = None;
                    s.held = None;
                    s.mark = None;
                    return Some(Action::publish(match pin {
                        Some(i) => Message::PinOut(i),
                        None => Message::PinIn(self.moment(s, w, p.x)),
                    }));
                }
                s.held = pin.map(|i| (i, self.part.pins[i].beat));
                // One that goes round and round has the same part several times over.
                s.mark = (pin.is_none() && self.clip.looped.is_none()).then(|| self.line(s, w, p.x)).map(|b| (b, b));
                Some(Action::request_redraw().and_capture())
            }
            Event::Mouse(mouse::Event::ButtonPressed(Button::Right)) => {
                let p = cursor.position_in(bounds)?;
                Some(Action::publish(Message::PinOut(self.pin_at(s, w, p.x)?)).and_capture())
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if let Some((a, _)) = s.mark {
                    s.mark = Some((a, self.line(s, w, dragged_to(cursor, bounds)?.x)));
                    return Some(Action::request_redraw().and_capture());
                }
                let (i, _) = s.held?;
                // A beat of the clip, onto a line when it's near one.
                let mut b = self.beat(s, w, dragged_to(cursor, bounds)?.x);
                let g = self.grid(s, w);
                let at = self.clip.start + b;
                let line = (at / g).round() * g;
                if ((line - at) * w as f64 / self.view(s).1).abs() < 7.0 {
                    b = line - self.clip.start;
                }
                let first = stretch::beat_of(self.part, self.part.offset);
                s.held = Some((i, if self.part.reverse { first - b } else { first + b }));
                Some(Action::request_redraw().and_capture())
            }
            Event::Mouse(mouse::Event::ButtonReleased(Button::Left)) => {
                if s.mark.is_some() {
                    // A click takes the mark away.
                    let px = w as f64 / self.view(s).1;
                    let part = s
                        .mark
                        .filter(|(a, b)| (a - b).abs() * px >= super::timeline::SHAKE as f64)
                        .map(|(a, b)| (a.min(b), a.max(b)));
                    s.mark = None;
                    return Some(Action::publish(Message::MarkPart(part)));
                }
                let (i, beat) = s.held.take()?;
                if (beat - self.part.pins.get(i)?.beat).abs() < 1e-6 {
                    return Some(Action::request_redraw());
                }
                Some(Action::publish(Message::PinTo(i, beat)))
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                let p = cursor.position_in(bounds)?;
                let (dx, dy) = match delta {
                    mouse::ScrollDelta::Lines { x, y } => (*x * 40.0, *y),
                    mouse::ScrollDelta::Pixels { x, y } => (*x, *y / 40.0),
                };
                let all = self.clip.extent().max(0.25);
                let (from, long) = self.view(s);
                let under = self.beat(s, w, p.x);
                let to = (long * 0.85f64.powf(dy as f64)).clamp(1.0f64.min(all), all);
                let from = under - (under - from) * to / long - dx as f64 / w as f64 * to;
                s.view = (to < all).then_some((from.clamp(0.0, all - to), to));
                Some(Action::request_redraw().and_capture())
            }
            _ => None,
        }
    }

    fn draw(&self, s: &State, r: &Renderer, _: &Theme, bounds: Rectangle, cursor: Cursor) -> Vec<Geometry> {
        let mut f = Frame::new(r, bounds.size());
        let (w, h) = (bounds.width, bounds.height);
        f.fill_rectangle(Point::ORIGIN, bounds.size(), LANE_BG());
        let part = self.now(s);
        // The song's beats
        let (from, long) = self.view(s);
        let g = self.grid(s, w);
        let mut b = ((self.clip.start + from) / g).ceil() * g;
        while b < self.clip.start + from + long {
            let x = self.x(s, w, b - self.clip.start);
            let (bar, start, _) = time::bar_of(self.set, b);
            let first = (b - start).abs() < 1e-6;
            let whole = (b - b.round()).abs() < 1e-6;
            f.fill_rectangle(
                Point::new(x, TOP),
                Size::new(1.0, h - TOP),
                alpha(
                    TEXT(),
                    if first {
                        0.3
                    } else if whole {
                        0.13
                    } else {
                        0.06
                    },
                ),
            );
            if first {
                f.fill_text(Text {
                    content: (bar + 1).to_string(),
                    position: Point::new(x + 4.0, h - 14.0),
                    color: DIM(),
                    size: 10.0.into(),
                    font: MONO,
                    ..Text::default()
                });
            }
            b += g;
        }
        // The wave, as it will be heard.
        let mid = TOP + (h - TOP) / 2.0;
        if let Some(sound) = self.sound {
            let gain = 10f32.powf(part.gain / 20.0);
            let secs = |x: f32| stretch::sound_at(self.set, self.clip, &part, self.beat(s, w, x));
            for x in 0..w as usize {
                let (a, b) = (secs(x as f32), secs(x as f32 + 1.0));
                let (a, b) = (a.min(b), a.max(b));
                let at = |t: f64| (t.max(0.0) * self.rate) as usize / crate::pool::PEAK;
                let Some(some) = sound.peaks.get(at(a)..(at(b) + 1).min(sound.peaks.len())) else { continue };
                let (lo, hi) = some.iter().fold((0f32, 0f32), |m, p| (m.0.min(p.0), m.1.max(p.1)));
                let half = (h - TOP) / 2.0 - 4.0;
                let (y0, y1) = (mid - (hi * gain).min(1.0) * half, mid - (lo * gain).max(-1.0) * half);
                f.fill_rectangle(Point::new(x as f32, y0), Size::new(1.0, (y1 - y0).max(1.0)), alpha(self.color, 0.85));
            }
        }
        // The part marked
        if let Some((a, b)) = self.part(s) {
            let (x0, x1) = (self.x(s, w, a - self.clip.start), self.x(s, w, b - self.clip.start));
            f.fill_rectangle(Point::new(x0, TOP), Size::new(x1 - x0, h - TOP), alpha(AMBER(), 0.16));
            for x in [x0, x1 - 1.5] {
                f.fill_rectangle(Point::new(x, TOP), Size::new(1.5, h - TOP), AMBER());
            }
        }
        // Its hits, and the pins.
        let at = |t: f64| self.x(s, w, stretch::content_of(self.set, self.clip, &part, t));
        for t in self.hits {
            let x = at(*t);
            if (0.0..w).contains(&x) {
                f.fill_rectangle(Point::new(x - 0.5, TOP - 5.0), Size::new(1.0, 5.0), alpha(TEXT(), 0.4));
            }
        }
        let over = cursor.position_in(bounds).and_then(|p| self.pin_at(s, w, p.x));
        for i in 0..part.pins.len() {
            let x = self.pin_x(s, &part, w, i);
            if !(-6.0..w + 6.0).contains(&x) {
                continue;
            }
            let lit = s.held.is_some_and(|d| d.0 == i) || over == Some(i);
            let c = if lit { TEXT() } else { AMBER() };
            f.fill_rectangle(Point::new(x - 0.5, 8.0), Size::new(1.0, h - 8.0), alpha(c, if lit { 1.0 } else { 0.7 }));
            let head = Path::new(|p| {
                p.move_to(Point::new(x - 5.0, 2.0));
                p.line_to(Point::new(x + 5.0, 2.0));
                p.line_to(Point::new(x, 11.0));
                p.close();
            });
            f.fill(&head, c);
        }
        // Where one would go.
        if let (None, None, None, Some(p)) = (s.held, s.mark, over, cursor.position_in(bounds)) {
            let x = at(self.moment(s, w, p.x));
            f.fill_rectangle(Point::new(x - 0.5, 0.0), Size::new(1.0, h), alpha(AMBER(), 0.35));
        }
        vec![f.into_geometry()]
    }

    fn mouse_interaction(&self, s: &State, bounds: Rectangle, cursor: Cursor) -> Interaction {
        match cursor.position_in(bounds) {
            _ if s.held.is_some() => Interaction::ResizingHorizontally,
            Some(p) if self.pin_at(s, bounds.width, p.x).is_some() => Interaction::ResizingHorizontally,
            Some(_) => Interaction::Pointer,
            None => Interaction::default(),
        }
    }
}
