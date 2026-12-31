// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Small drawn controls: a knob for any parameter, and a level meter.

use iced::mouse::{self, Button, Cursor, Interaction};
use iced::widget::canvas::{self, Action, Event, Frame, Geometry, Path, Stroke, Text, path::Arc};
use iced::{Color, Element, Point, Radians, Rectangle, Renderer, Size, Theme, alignment, keyboard};

use super::style::*;
use crate::params::ParamSpec;

pub const KNOB_W: f32 = 72.0;
pub const KNOB_H: f32 = 76.0;

/// A control's name, cut to fit under it.
pub fn short(label: &str) -> String {
    if label.chars().count() <= 12 {
        return label.into();
    }
    format!("{}…", label.chars().take(11).collect::<String>().trim_end())
}

/// A press of the mouse, and whether it's the second of a double click. As slow as computers let one
/// be (half a second), and as shaky: many hands aren't quick, and nothing says why nothing opened.
#[derive(Clone, Copy, Debug)]
pub struct Click {
    at: Point,
    when: std::time::Instant,
    pub double: bool,
}

impl Click {
    pub fn new(at: Point, last: Option<Click>) -> Click {
        let when = std::time::Instant::now();
        Click { at, when, double: last.is_some_and(|l| l.then(at, when)) }
    }
    /// Whether this and one there and then are a double click. (A third is a first again.)
    fn then(&self, at: Point, when: std::time::Instant) -> bool {
        !self.double && self.at.distance(at) < 8.0 && soon(self.when, when)
    }
}

/// Whether two presses are close enough in time to be a double click.
pub fn soon(one: std::time::Instant, two: std::time::Instant) -> bool {
    two.saturating_duration_since(one) <= std::time::Duration::from_millis(500)
}

/// Where the pointer is while something's dragged, off what's dragged too. What's in a scrolled place has bounds
/// where it would be if it weren't scrolled, and only the cursor is moved to match: what the event says is where
/// the pointer is in the window, which is somewhere else.
pub(super) fn dragged_to(cursor: Cursor, bounds: Rectangle) -> Option<Point> {
    cursor.land().position_from(bounds.position())
}

/// A knob for a parameter: drag up and down, or right and left (shift for fine), double-click for its default,
/// scroll to nudge.
pub struct Knob<'a, M> {
    pub spec: &'a ParamSpec,
    pub value: f32,
    pub color: Color,
    /// Automated: drawn with a ring.
    pub automated: bool,
    /// Shown in place of its value, when something else decides it.
    pub says: Option<String>,
    pub on_change: std::rc::Rc<dyn Fn(f32) -> M + 'a>,
    pub on_release: Option<M>,
    /// What else can be done with it: a "…" on it while it's pointed at.
    pub menu: Option<M>,
    /// Clicked, and not turned.
    pub still: Option<M>,
}

#[derive(Default)]
pub struct KnobState {
    /// Where it's held, where it was then, and whether it's been turned since.
    drag: Option<(Point, f32, bool)>,
    last: Option<Click>,
    fine: bool,
    /// Cmd or Ctrl is down.
    held: bool,
}

impl<'a, M: Clone + 'a> Knob<'a, M> {
    pub fn new(spec: &'a ParamSpec, value: f32, color: Color, on_change: impl Fn(f32) -> M + 'a) -> Self {
        Knob {
            spec,
            value,
            color,
            automated: false,
            says: None,
            on_change: std::rc::Rc::new(on_change),
            on_release: None,
            menu: None,
            still: None,
        }
    }
    pub fn on_release(mut self, m: M) -> Self {
        self.on_release = Some(m);
        self
    }
    pub fn menu(mut self, m: Option<M>) -> Self {
        self.menu = m;
        self
    }
    pub fn still(mut self, m: M) -> Self {
        self.still = Some(m);
        self
    }
    /// Where its "…" is, in its top corner.
    fn dots(&self) -> Option<Rectangle> {
        self.menu.as_ref().map(|_| Rectangle::new(Point::new(KNOB_W - 24.0, 0.0), Size::new(24.0, 22.0)))
    }
    pub fn automated(mut self, a: bool) -> Self {
        self.automated = a;
        self
    }
    pub fn says(mut self, s: Option<String>) -> Self {
        self.says = s;
        self
    }
}

impl<'a> Knob<'a, super::Message> {
    pub fn view(self) -> Element<'a, super::Message> {
        use super::say::{Ask, Role, Talk, says};
        let (spec, now, says_so) = (self.spec, self.value, self.says.clone());
        let (set, release) = (self.on_change.clone(), self.on_release.clone());
        says(iced::widget::Canvas::new(self).width(KNOB_W).height(KNOB_H), move |ask| {
            let mut t = Talk {
                value: super::tips::plain_choice(&spec.label, &says_so.clone().unwrap_or_else(|| spec.show(now))),
                range: Some((spec.min, spec.max, now)),
                ..Talk::new(Role::Slider, super::tips::plain(&spec.label))
            };
            let to = match ask {
                Some(Ask::Set(v)) => Some(v.clamp(spec.min, spec.max)),
                Some(Ask::Step(n)) => {
                    let by = if spec.stepped() { 1.0 / (spec.max - spec.min).max(1.0) } else { 0.02 };
                    Some(spec.from_norm(spec.to_norm(now) + n * by))
                }
                _ => None,
            };
            t.answer =
                to.map(|v| [Some(set(v)), release.clone()].into_iter().flatten().map(|m| (String::new(), m)).collect());
            t
        })
    }
}

impl<M: Clone> canvas::Program<M> for Knob<'_, M> {
    type State = KnobState;

    fn update(&self, state: &mut KnobState, event: &Event, bounds: Rectangle, cursor: Cursor) -> Option<Action<M>> {
        match event {
            Event::Keyboard(keyboard::Event::ModifiersChanged(m)) => {
                state.fine = m.shift();
                state.held = m.command() || m.control();
                None
            }
            Event::Mouse(mouse::Event::ButtonPressed(Button::Left)) => {
                let p = cursor.position_in(bounds)?;
                if self.dots().is_some_and(|d| d.contains(p)) {
                    return self.menu.clone().map(|m| Action::publish(m).and_capture());
                }
                let click = Click::new(p, state.last);
                state.last = Some(click);
                if click.double {
                    // Back to its default; the release that follows ends the edit.
                    state.drag = Some((p, self.spec.to_norm(self.spec.def), true));
                    return Some(Action::publish((self.on_change)(self.spec.def)).and_capture());
                }
                state.drag = Some((p, self.spec.to_norm(self.value), false));
                Some(Action::request_redraw().and_capture())
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                let (from, n0, turned) = state.drag.as_mut()?;
                let p = dragged_to(cursor, bounds)?;
                // Some pull a knob up, and some to the right: either's more.
                let by = (from.y - p.y) + (p.x - from.x);
                *turned |= by != 0.0;
                // There and back again rounds it a little: a click isn't to change it.
                if !*turned {
                    return None;
                }
                let v = self.spec.from_norm(*n0 + by / if state.fine { 600.0 } else { 150.0 });
                (v != self.value).then(|| Action::publish((self.on_change)(v)).and_capture())
            }
            Event::Mouse(mouse::Event::ButtonReleased(Button::Left)) => {
                let (_, _, turned) = state.drag.take()?;
                // One that's been turned a little, and is taken hold of again, isn't to go back.
                if turned {
                    state.last = None;
                }
                Some(match self.still.as_ref().filter(|_| !turned).or(self.on_release.as_ref()) {
                    Some(m) => Action::publish(m.clone()),
                    None => Action::request_redraw(),
                })
            }
            // Only with Cmd or Ctrl, as for the sliders: who scrolls a page of knobs means to turn none of them.
            Event::Mouse(mouse::Event::WheelScrolled { delta }) if state.held => {
                cursor.position_in(bounds)?;
                let d = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => *y * 0.02,
                    mouse::ScrollDelta::Pixels { y, .. } => *y * 0.002,
                };
                let step = if self.spec.stepped() { d.signum() / (self.spec.max - self.spec.min).max(1.0) } else { d };
                let v = self.spec.from_norm(self.spec.to_norm(self.value) + step);
                (v != self.value).then(|| Action::publish((self.on_change)(v)).and_capture())
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        state: &KnobState,
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        cursor: Cursor,
    ) -> Vec<Geometry> {
        let mut f = Frame::new(renderer, bounds.size());
        let c = Point::new(bounds.width / 2.0, 26.0);
        let r = 17.0;
        let (a0, a1) = (0.75 * std::f32::consts::PI, 2.25 * std::f32::consts::PI);
        let norm = self.spec.to_norm(self.value);
        let hover = cursor.is_over(bounds) || state.drag.is_some();
        let track =
            Path::new(|b| b.arc(Arc { center: c, radius: r, start_angle: Radians(a0), end_angle: Radians(a1) }));
        f.stroke(&track, Stroke::default().with_width(2.0).with_color(alpha(TEXT(), 0.17)));
        // From the middle for a range that crosses zero, else from the start.
        let from = self.spec.middle().unwrap_or(0.0);
        let (s, e) = if norm >= from { (from, norm) } else { (norm, from) };
        if e > s {
            let arc = Path::new(|b| {
                b.arc(Arc {
                    center: c,
                    radius: r,
                    start_angle: Radians(a0 + (a1 - a0) * s),
                    end_angle: Radians(a0 + (a1 - a0) * e),
                })
            });
            if !paper() {
                for (w, a) in [(9.0, 0.08), (5.5, 0.16)] {
                    f.stroke(&arc, Stroke::default().with_width(w).with_color(alpha(self.color, a)));
                }
            }
            f.stroke(&arc, Stroke::default().with_width(2.2).with_color(self.color));
        }
        if self.automated {
            let ring = Path::circle(c, r + 4.0);
            f.stroke(&ring, Stroke::default().with_width(1.0).with_color(alpha(AMBER(), 0.6)));
        }
        let ang = a0 + (a1 - a0) * norm;
        let at = |q: f32| Point::new(c.x + q * ang.cos(), c.y + q * ang.sin());
        if hover {
            f.fill(&Path::circle(c, r - 4.0), alpha(TEXT(), 0.08));
        }
        if hover
            && state.drag.is_none()
            && let Some(d) = self.dots()
        {
            let on = cursor.position_in(bounds).is_some_and(|p| d.contains(p));
            for i in 0..3 {
                let at = Point::new(d.center_x() + (i as f32 - 1.0) * 4.5, 9.0);
                f.fill(&Path::circle(at, 1.4), if on { TEXT() } else { DIM() });
            }
        }
        let hand = Stroke::default().with_width(2.0).with_color(TEXT()).with_line_cap(canvas::LineCap::Round);
        f.stroke(&Path::line(at(r - 10.0), at(r - 1.0)), hand);
        // The name stays while it's turned: that's when it's needed.
        for (content, y, color, font) in [
            (short(super::tips::plain(&self.spec.label)), 52.0, DIM(), SANS),
            (
                super::tips::plain_choice(
                    &self.spec.label,
                    &self.says.clone().unwrap_or_else(|| self.spec.show(self.value)),
                ),
                64.0,
                if state.drag.is_some() {
                    self.color
                } else {
                    alpha(TEXT(), if self.says.is_some() { 0.5 } else { 0.8 })
                },
                MONO,
            ),
        ] {
            f.fill_text(Text {
                content,
                position: Point::new(bounds.width / 2.0, y),
                color,
                size: 10.0.into(),
                font,
                align_x: alignment::Horizontal::Center.into(),
                ..Text::default()
            });
        }
        vec![f.into_geometry()]
    }

    fn mouse_interaction(&self, state: &KnobState, bounds: Rectangle, cursor: Cursor) -> Interaction {
        if state.drag.is_some() {
            Interaction::ResizingVertically
        } else if cursor.is_over(bounds) {
            Interaction::Pointer
        } else {
            Interaction::default()
        }
    }
}

/// A stereo peak meter, bottom to top, -60 dB to +6.
pub struct Meter {
    pub left: f32,
    pub right: f32,
}

pub fn meter_norm(x: f32) -> f32 {
    if x <= 1e-6 {
        return 0.0;
    }
    let db = 20.0 * x.log10();
    ((db + 60.0) / 66.0).clamp(0.0, 1.0)
}

impl<M> canvas::Program<M> for Meter {
    type State = ();
    fn draw(&self, _: &(), renderer: &Renderer, _: &Theme, bounds: Rectangle, _: Cursor) -> Vec<Geometry> {
        let mut f = Frame::new(renderer, bounds.size());
        let w = (bounds.width - 1.0) / 2.0;
        let zero = bounds.height * (1.0 - meter_norm(1.0));
        for (i, v) in [self.left, self.right].into_iter().enumerate() {
            let x = i as f32 * (w + 1.0);
            f.fill_rectangle(Point::new(x, 0.0), Size::new(w, bounds.height), alpha(TEXT(), 0.06));
            let h = bounds.height * meter_norm(v);
            let c = if v >= 1.0 {
                ROSE()
            } else if v > 0.5 {
                AMBER()
            } else {
                MINT()
            };
            f.fill_rectangle(Point::new(x, bounds.height - h), Size::new(w, h), c);
        }
        f.fill_rectangle(Point::new(0.0, zero), Size::new(bounds.width, 1.0), alpha(TEXT(), 0.4));
        vec![f.into_geometry()]
    }
}

/// A sound's shape, bright as far as it's been heard.
pub struct Wave {
    pub audio: std::sync::Arc<crate::pool::Audio>,
    pub at: Option<f32>,
    pub color: Color,
}

impl<M> canvas::Program<M> for Wave {
    type State = ();
    fn draw(
        &self,
        _: &(),
        renderer: &iced::Renderer,
        _: &iced::Theme,
        bounds: iced::Rectangle,
        _: iced::mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut f = canvas::Frame::new(renderer, bounds.size());
        let peaks = &self.audio.peaks;
        let bars = (bounds.width / 3.0) as usize;
        let top = peaks.iter().fold(1e-6f32, |m, p| m.max(p.1).max(-p.0));
        for b in 0..bars {
            let (from, to) = (b * peaks.len() / bars, ((b + 1) * peaks.len() / bars).min(peaks.len()));
            let loud = peaks[from..to.max(from)].iter().fold(0f32, |m, p| m.max(p.1).max(-p.0)) / top;
            let h = (loud * bounds.height).max(1.0);
            let heard = self.at.is_some_and(|a| (b as f32) < a * bars as f32);
            f.fill_rectangle(
                Point::new(b as f32 * 3.0, (bounds.height - h) / 2.0),
                iced::Size::new(2.0, h),
                if heard { self.color } else { alpha(self.color, 0.35) },
            );
        }
        vec![f.into_geometry()]
    }
}

/// A box being dragged round things, to pick them.
pub fn draw_box(f: &mut Frame, from: Point, to: Point) {
    let pos = Point::new(from.x.min(to.x), from.y.min(to.y));
    let size = Size::new((from.x - to.x).abs(), (from.y - to.y).abs());
    f.fill_rectangle(pos, size, alpha(VIOLET(), 0.08));
    f.stroke(&Path::rectangle(pos, size), Stroke::default().with_width(1.0).with_color(alpha(VIOLET(), 0.6)));
}

#[cfg(test)]
mod clicks {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_slow_double_click_is_one() {
        let one = Click::new(Point::new(10.0, 10.0), None);
        let (near, far) = (Point::new(15.0, 12.0), Point::new(30.0, 10.0));
        assert!(!one.double);
        for (ms, at, is) in [(80, near, true), (450, near, true), (700, near, false), (80, far, false)] {
            assert_eq!(one.then(at, one.when + Duration::from_millis(ms)), is, "{ms}");
        }
        let two = Click { double: true, ..one };
        assert!(!two.then(near, two.when + Duration::from_millis(80)), "a third is a first");
    }
}
