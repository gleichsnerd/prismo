// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The Studio's look: light on black. A page has one colour, and only what's chosen, turned or
//! sounding is lit in it; everything else is thin and grey. It's the same in either theme.

use std::time::Instant;

use iced::mouse::{self, Button, Cursor, Interaction};
use iced::widget::canvas::{self, Action, Event, Frame, Geometry, LineCap, LineDash, LineJoin, Path, Stroke, Text};
use iced::widget::{Space, column, container, row, text, tooltip};
use iced::{
    Alignment, Background, Border, Color, Element, Point, Rectangle, Renderer, Shadow, Size, Theme, Vector, alignment,
    color,
};

use super::Message;
use super::say::{button, pick_list};
use super::style::{LIGHT, MONO, SANS, alpha};
use super::widgets::dragged_to;
use crate::studio::{Dial, Page};

pub const NIGHT: Color = color!(0x040508);
pub const WHITE: Color = color!(0xf3f6ff);
pub const GREY: Color = color!(0x8d95aa);
/// What can be pressed and isn't chosen: brighter than what's only there to be read.
pub const SOFT: Color = color!(0xc4cad8);
pub const RED: Color = color!(0xff3148);

/// A page's colour.
pub fn hue(p: Page) -> Color {
    match p {
        Page::Wave | Page::Recording | Page::Keys => color!(0x19e8ff),
        Page::Body => color!(0xffb020),
        Page::Tones => color!(0xc6ff3d),
        Page::Light => color!(0xa66bff),
        Page::Shape => color!(0xff2d78),
        Page::Motion => color!(0x2bff9a),
        Page::Space => color!(0x5b8cff),
        Page::Effects => color!(0xffd23f),
        Page::Blend => color!(0xff4be1),
        Page::Player => color!(0xffe600),
        Page::Tape => color!(0xff8a1f),
        Page::Hit => color!(0xff5a36),
    }
}

pub fn hair(a: f32) -> Color {
    alpha(WHITE, a)
}

pub fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    Color::from_rgba(a.r + (b.r - a.r) * t, a.g + (b.g - a.g) * t, a.b + (b.b - a.b) * t, a.a + (b.a - a.a) * t)
}

// ---- drawing

pub fn round(color: Color, w: f32) -> Stroke<'static> {
    Stroke::default().with_width(w).with_color(color).with_line_cap(LineCap::Round).with_line_join(LineJoin::Round)
}

pub fn line_of(points: impl Iterator<Item = Point>) -> Path {
    Path::new(|b| {
        for (i, p) in points.enumerate() {
            if i == 0 { b.move_to(p) } else { b.line_to(p) }
        }
    })
}

pub fn thin(f: &mut Frame, a: Point, b: Point, color: Color) {
    f.stroke(&Path::line(a, b), Stroke::default().with_width(1.0).with_color(color));
}

pub fn dotted(f: &mut Frame, a: Point, b: Point, color: Color) {
    let dash = LineDash { segments: &[2.0, 7.0], offset: 0 };
    f.stroke(&Path::line(a, b), Stroke { line_dash: dash, ..Stroke::default().with_width(1.2).with_color(color) });
}

/// A neon tube: the air lit round it, the glass, and the white-hot middle. `k` is how bright.
pub fn tube(f: &mut Frame, p: &Path, c: Color, w: f32, k: f32) {
    for (more, a) in [(44.0, 0.018), (33.0, 0.024), (24.0, 0.034), (16.0, 0.05), (10.0, 0.08), (5.0, 0.17)] {
        f.stroke(p, round(alpha(c, a * k), w + more));
    }
    f.stroke(p, round(alpha(c, k), w));
    f.stroke(p, round(alpha(mix(c, WHITE, 0.78), k), w * 0.5));
}

/// A thinner light, for where there are many.
pub fn trace(f: &mut Frame, p: &Path, c: Color, w: f32, k: f32) {
    for (more, a) in [(12.0, 0.05), (6.0, 0.1)] {
        f.stroke(p, round(alpha(c, a * k), w + more));
    }
    f.stroke(p, round(alpha(c, k), w));
}

/// A point of light.
pub fn spark(f: &mut Frame, p: Point, c: Color, r: f32, k: f32) {
    for (by, a) in [(6.4, 0.022), (5.2, 0.028), (4.1, 0.04), (3.2, 0.06), (2.4, 0.1), (1.7, 0.25), (1.3, 0.5)] {
        f.fill(&Path::circle(p, r * by), alpha(c, a * k));
    }
    f.fill(&Path::circle(p, r), alpha(mix(c, WHITE, 0.9), k));
}

/// Something to take hold of.
pub fn grip(f: &mut Frame, p: Point, c: Color) {
    f.fill(&Path::circle(p, 16.0), alpha(c, 0.12));
    f.fill(&Path::circle(p, 9.0), NIGHT);
    f.stroke(&Path::circle(p, 9.0), round(c, 2.0));
    f.fill(&Path::circle(p, 3.0), WHITE);
}

/// Words in a picture. `side`: -1 they end there, 0 they're centred on it, 1 they start there.
pub fn say(f: &mut Frame, words: impl Into<String>, at: Point, color: Color, size: f32, side: i32) {
    f.fill_text(Text {
        content: words.into(),
        position: at,
        color,
        size: size.into(),
        font: SANS,
        align_x: match side {
            -1 => alignment::Horizontal::Right,
            0 => alignment::Horizontal::Center,
            _ => alignment::Horizontal::Left,
        }
        .into(),
        align_y: alignment::Vertical::Center,
        ..Text::default()
    });
}

// ---- widgets

/// A word that does something: lit if it's what's chosen.
pub fn word<'a>(label: impl text::IntoFragment<'a>, on: bool, c: Color, m: Message) -> Element<'a, Message> {
    let on = (on || super::tips::stays(&m)).then_some(on);
    said(label, if on == Some(true) { c } else { SOFT }, on, 0, m)
}

/// What the words after it are about. It's only to be read, so it's smaller and dimmer than they are.
pub fn label<'a>(words: impl text::IntoFragment<'a>) -> text::Text<'a> {
    text(words).size(12).font(SANS).color(GREY)
}

/// A letter to press: with room round it, or there'd be nothing to hit.
pub fn letter<'a>(label: &'a str, on: bool, c: Color, m: Message) -> Element<'a, Message> {
    said(label, if on { c } else { SOFT }, Some(on), 9, m)
}

/// The same in a colour of its own.
pub fn word_in<'a>(label: impl text::IntoFragment<'a>, c: Color, m: Message) -> Element<'a, Message> {
    said(label, c, None, 0, m)
}

/// It, and whether it's the one that's on, for who can't see its colour.
fn said<'a>(
    label: impl text::IntoFragment<'a>,
    c: Color,
    on: Option<bool>,
    room: u16,
    m: Message,
) -> Element<'a, Message> {
    let b = button(text(label).size(14).font(SANS).align_x(Alignment::Center)).padding([7, room]).style(bare(c));
    let b = match on {
        Some(on) => b.on(on),
        None => b,
    };
    super::tips::explained(b, m, tooltip::Position::Bottom)
}

fn bare(c: Color) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let over = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: None,
            text_color: if over { mix(c, WHITE, 0.7) } else { c },
            ..button::Style::default()
        }
    }
}

/// A page's name in the list down the side, with a light beside the one that's open.
pub fn page_name<'a>(p: Page, on: bool, m: Message) -> Element<'a, Message> {
    let c = hue(p);
    let light = container(Space::new()).width(2).height(30).style(move |_: &Theme| container::Style {
        background: on.then_some(Background::Color(c)),
        border: Border { radius: 1.0.into(), ..Border::default() },
        shadow: Shadow {
            color: if on { alpha(c, 0.9) } else { Color::TRANSPARENT },
            offset: Vector::ZERO,
            blur_radius: 14.0,
        },
        ..container::Style::default()
    });
    let name = column![text(p.name()).size(16).font(SANS), text(p.what()).size(11).font(SANS).color(GREY)];
    let b = button(row![light, name].spacing(13).align_y(Alignment::Center))
        .padding([5, 0])
        .width(iced::Fill)
        .style(bare(if on { WHITE } else { SOFT }));
    // The open page says what it's for already, over its picture.
    if on { b.on(true).on_press(m).into() } else { super::tips::explained(b, m, tooltip::Position::Right) }
}

/// A list to choose from that looks like the words it says.
pub fn plain(c: Color) -> impl Fn(&Theme, pick_list::Status) -> pick_list::Style {
    move |_, status| {
        let over = !matches!(status, pick_list::Status::Active);
        pick_list::Style {
            text_color: if over { WHITE } else { c },
            placeholder_color: if over { WHITE } else { c },
            handle_color: SOFT,
            background: Background::Color(Color::TRANSPARENT),
            border: Border {
                color: if over { hair(0.22) } else { Color::TRANSPARENT },
                width: 1.0,
                radius: 4.0.into(),
            },
        }
    }
}

/// What drops down from one.
pub fn drop(_: &Theme) -> iced::overlay::menu::Style {
    iced::overlay::menu::Style {
        background: Background::Color(color!(0x0b0d13)),
        border: Border { color: hair(0.22), width: 1.0, radius: 4.0.into() },
        text_color: color!(0xc4cad8),
        selected_text_color: WHITE,
        selected_background: Background::Color(color!(0x232838)),
        shadow: Shadow::default(),
    }
}

/// A square to press: outlined, lit if it's chosen, brighter as it sounds.
pub fn pad(on: bool, lit: bool, c: Color) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let over = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: (on || lit).then_some(Background::Color(alpha(c, if lit { 0.4 } else { 0.14 }))),
            text_color: if on || lit || over { WHITE } else { GREY },
            border: Border {
                color: if on || lit { c } else { hair(if over { 0.45 } else { 0.18 }) },
                width: 1.0,
                radius: 3.0.into(),
            },
            shadow: Shadow {
                color: if on || lit { alpha(c, 0.45) } else { Color::TRANSPARENT },
                offset: Vector::ZERO,
                blur_radius: 14.0,
            },
            ..button::Style::default()
        }
    }
}

/// A dial, as a line that's lit as far as it's turned.
pub struct Fader {
    pub i: usize,
    pub dial: Dial,
    pub hue: Color,
    pub moves: Option<Moves>,
}

/// How a dial that can move by itself is moving.
#[derive(Clone, Copy, Default)]
pub struct Moves {
    /// It's the one whose movement is shown.
    pub chosen: bool,
    /// Where it's got to, and the two places it goes between, if something moves it.
    pub heard: Option<f32>,
    pub reach: Option<(f32, f32)>,
}

#[derive(Default)]
pub struct Sliding {
    /// Where the pointer went down, and where the dial was then.
    from: Option<(f32, f32)>,
    fine: bool,
    /// Where the wheel's got to, and when: a dial with only a few places waits for enough of it.
    wheel: Option<(f32, Instant)>,
}

/// Where its line is, down from the top.
const LINE_AT: f32 = 38.0;
/// Its name is over this: pressed, it says what moves it.
const NAME: f32 = 24.0;

impl canvas::Program<Message> for Fader {
    type State = Sliding;

    fn update(&self, s: &mut Sliding, event: &Event, bounds: Rectangle, cursor: Cursor) -> Option<Action<Message>> {
        let turn = |x: f32| {
            let x = x.clamp(0.0, 1.0);
            (x != self.dial.at).then(|| Action::publish(Message::StudioTurn(vec![(self.i, x)])).and_capture())
        };
        match event {
            Event::Keyboard(iced::keyboard::Event::ModifiersChanged(m)) => {
                s.fine = m.shift();
                None
            }
            Event::Mouse(mouse::Event::ButtonPressed(Button::Left)) => {
                let p = cursor.position_in(bounds)?;
                if self.moves.is_some_and(|m| !m.chosen) && p.y < NAME {
                    return Some(Action::publish(Message::StudioMoves(self.i)).and_capture());
                }
                // Near its handle, it's taken hold of; on the line, it comes to where you pressed.
                let on_line = (p.y - LINE_AT).abs() < 14.0 && (p.x - self.dial.at * bounds.width).abs() > 12.0;
                let at = if on_line { (p.x / bounds.width).clamp(0.0, 1.0) } else { self.dial.at };
                s.from = Some((p.x, at));
                turn(at).or_else(|| Some(Action::request_redraw().and_capture()))
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                let (x, at) = s.from?;
                turn(at + (dragged_to(cursor, bounds)?.x - x) / bounds.width / if s.fine { 6.0 } else { 1.0 })
            }
            Event::Mouse(mouse::Event::ButtonReleased(Button::Left)) => {
                s.from.take()?;
                Some(Action::publish(Message::Released))
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                cursor.position_in(bounds)?;
                let at = s.wheel.filter(|w| w.1.elapsed().as_millis() < 600).map_or(self.dial.at, |w| w.0);
                let to = at
                    + match delta {
                        mouse::ScrollDelta::Lines { y, .. } => *y * 0.02,
                        mouse::ScrollDelta::Pixels { y, .. } => *y * 0.002,
                    };
                s.wheel = Some((to.clamp(0.0, 1.0), Instant::now()));
                turn(to)
            }
            _ => None,
        }
    }

    fn draw(&self, s: &Sliding, r: &Renderer, _: &Theme, bounds: Rectangle, cursor: Cursor) -> Vec<Geometry> {
        let mut f = Frame::new(r, bounds.size());
        let on = s.from.is_some() || cursor.is_over(bounds);
        let (w, y) = (bounds.width, LINE_AT);
        let mut left = 0.0;
        if let Some(m) = self.moves {
            // A little wave beside its name: lit if something moves it.
            let over = cursor.position_in(bounds).is_some_and(|p| p.y < NAME);
            let c = match (m.reach.is_some(), m.chosen || over) {
                (true, _) => self.hue,
                (_, true) => WHITE,
                _ => alpha(GREY, 0.55),
            };
            let line = line_of((0..=16).map(|i| {
                let t = i as f32 / 16.0;
                Point::new(1.0 + 13.0 * t, 12.5 - (std::f32::consts::TAU * t).sin() * 4.0)
            }));
            if m.chosen {
                trace(&mut f, &line, c, 1.6, 1.0);
            } else {
                f.stroke(&line, round(c, 1.4));
            }
            left = 21.0;
        }
        say(&mut f, self.dial.name, Point::new(left, 12.0), WHITE, 15.0, 1);
        f.fill_text(Text {
            content: self.dial.says.clone(),
            position: Point::new(w, 12.0),
            color: if on { self.hue } else { GREY },
            size: 13.0.into(),
            font: MONO,
            align_x: alignment::Horizontal::Right.into(),
            align_y: alignment::Vertical::Center,
            ..Text::default()
        });
        thin(&mut f, Point::new(0.0, y), Point::new(w, y), hair(if on { 0.3 } else { 0.16 }));
        let x = self.dial.at * w;
        // One with a few places shows them; one that goes either way from somewhere is lit from there.
        let places = self.dial.places;
        for k in 0..places {
            let at = (k as f32 / (places - 1).max(1) as f32 * w).clamp(2.0, w - 2.0);
            f.fill(&Path::circle(Point::new(at, y), 2.4), if on { GREY } else { alpha(GREY, 0.6) });
        }
        let from = self.dial.from * w;
        if from > 1.0 && places == 0 {
            thin(&mut f, Point::new(from, y - 5.0), Point::new(from, y + 5.0), hair(0.4));
        }
        if (x - from).abs() > 1.0 && places == 0 {
            let p = Path::line(Point::new(from.max(1.0), y), Point::new(x.max(1.0), y));
            for (more, a) in [(13.0, 0.06), (8.0, 0.1), (4.0, 0.2)] {
                f.stroke(&p, round(alpha(self.hue, a), 2.0 + more));
            }
            f.stroke(&p, round(self.hue, 2.0));
        }
        if let Some((lo, hi)) = self.moves.and_then(|m| m.reach) {
            // Under it, how far it goes, and where it is.
            let y = y + 14.0;
            thin(&mut f, Point::new(lo * w, y), Point::new(hi * w, y), alpha(self.hue, 0.7));
            if let Some(at) = self.moves.and_then(|m| m.heard) {
                f.fill(&Path::circle(Point::new((at * w).clamp(3.0, w - 3.0), y), 5.0), alpha(self.hue, 0.3));
                f.fill(&Path::circle(Point::new((at * w).clamp(3.0, w - 3.0), y), 2.6), WHITE);
            }
        }
        let x = x.clamp(1.5, w - 1.5);
        let (tall, wide) = if on { (22.0, 4.0) } else { (18.0, 3.0) };
        for (more, a) in [(12.0, 0.1), (6.0, 0.25)] {
            f.fill_rectangle(
                Point::new(x - (wide + more) / 2.0, y - tall / 2.0),
                Size::new(wide + more, tall),
                alpha(self.hue, a),
            );
        }
        f.fill_rectangle(Point::new(x - wide / 2.0, y - tall / 2.0), Size::new(wide, tall), WHITE);
        vec![f.into_geometry()]
    }

    fn mouse_interaction(&self, s: &Sliding, bounds: Rectangle, cursor: Cursor) -> Interaction {
        if s.from.is_none()
            && self.moves.is_some_and(|m| !m.chosen)
            && cursor.position_in(bounds).is_some_and(|p| p.y < NAME)
        {
            Interaction::Pointer
        } else if s.from.is_some() || cursor.is_over(bounds) {
            Interaction::ResizingHorizontally
        } else {
            Interaction::default()
        }
    }
}

/// The button that's held to take a sample.
pub struct HoldButton {
    pub on: bool,
    pub tapped: bool,
}

impl canvas::Program<Message> for HoldButton {
    /// Pressed, and not let go of.
    type State = bool;

    fn update(&self, down: &mut bool, event: &Event, bounds: Rectangle, cursor: Cursor) -> Option<Action<Message>> {
        hold(down, event, bounds, cursor)
    }

    fn draw(&self, _: &bool, r: &Renderer, _: &Theme, bounds: Rectangle, cursor: Cursor) -> Vec<Geometry> {
        let mut f = Frame::new(r, bounds.size());
        let s = bounds.size();
        let lit = self.on || cursor.is_over(bounds);
        let c = Point::new(s.width - 30.0, s.height / 2.0);
        let ring = Path::circle(c, 21.0);
        for (more, a) in [(12.0, 0.06), (7.0, 0.12), (3.0, 0.22)] {
            f.stroke(&ring, round(alpha(RED, if lit { a * 1.8 } else { a }), 2.0 + more));
        }
        f.stroke(&ring, round(RED, 2.0));
        f.fill(&Path::circle(c, if self.on { 14.0 } else { 7.0 }), mix(RED, WHITE, 0.2));
        let (a, b) = match (self.on, self.tapped) {
            (true, true) => ("Tap", "to stop"),
            (true, false) => ("Let go", "to stop"),
            _ => ("Hold", "to sample"),
        };
        say(&mut f, a, Point::new(s.width - 66.0, c.y - 9.0), WHITE, 14.0, -1);
        say(&mut f, b, Point::new(s.width - 66.0, c.y + 9.0), WHITE, 14.0, -1);
        vec![f.into_geometry()]
    }

    fn mouse_interaction(&self, _: &bool, bounds: Rectangle, cursor: Cursor) -> Interaction {
        if cursor.is_over(bounds) { Interaction::Pointer } else { Interaction::default() }
    }
}

fn hold(down: &mut bool, event: &Event, bounds: Rectangle, cursor: Cursor) -> Option<Action<Message>> {
    match event {
        Event::Mouse(mouse::Event::ButtonPressed(Button::Left)) if cursor.is_over(bounds) => {
            *down = true;
            Some(Action::publish(Message::StudioSample(true)).and_capture())
        }
        Event::Mouse(mouse::Event::ButtonReleased(Button::Left)) if std::mem::take(down) => {
            Some(Action::publish(Message::StudioSample(false)).and_capture())
        }
        Event::Mouse(mouse::Event::CursorMoved { .. }) => Some(Action::request_redraw()),
        _ => None,
    }
}

/// A way to begin: a drawing, what it is, and a line about it. It lights up under the pointer.
#[derive(Clone, Copy, PartialEq)]
pub enum Way {
    Synth,
    Drums,
    /// A sample's being taken; it was tapped rather than held.
    Noise(Option<bool>),
    File,
}

pub struct Door {
    pub way: Way,
    /// Lit while nothing's pointed at.
    pub first: bool,
}

impl canvas::Program<Message> for Door {
    type State = bool;

    fn update(&self, down: &mut bool, event: &Event, bounds: Rectangle, cursor: Cursor) -> Option<Action<Message>> {
        use crate::model::{Instrument, Kind};
        if let Way::Noise(_) = self.way {
            return hold(down, event, bounds, cursor);
        }
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(Button::Left)) if cursor.is_over(bounds) => {
                Some(Action::capture())
            }
            Event::Mouse(mouse::Event::ButtonReleased(Button::Left)) if cursor.is_over(bounds) => {
                Some(Action::publish(match self.way {
                    Way::Synth => Message::AddTrack(Kind::Instrument, Instrument::prism(None)),
                    Way::Drums => Message::AddTrack(Kind::Instrument, Instrument::kit()),
                    _ => Message::KeysPick,
                }))
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => Some(Action::request_redraw()),
            _ => None,
        }
    }

    fn draw(&self, _: &bool, r: &Renderer, _: &Theme, bounds: Rectangle, cursor: Cursor) -> Vec<Geometry> {
        let mut f = Frame::new(r, bounds.size());
        let s = bounds.size();
        let taking = matches!(self.way, Way::Noise(Some(_)));
        let on = taking || cursor.is_over(bounds) || (self.first && cursor.position().is_none());
        let hue = match self.way {
            Way::Synth => hue(Page::Wave),
            Way::Drums => hue(Page::Hit),
            Way::Noise(_) => RED,
            Way::File => hue(Page::Player),
        };
        let c = Point::new(s.width / 2.0, s.height * 0.32);
        // As big as there's room for.
        let k = (s.width / 340.0).min(s.height / 460.0).clamp(0.5, 1.3);
        let at = |x: f32, y: f32| c + Vector::new(x, y) * k;
        let drawing = match self.way {
            Way::Synth => line_of((0..=120).map(|i| {
                let u = i as f32 / 120.0 - 0.5;
                let near = (u * std::f32::consts::PI).cos().max(0.0).powf(0.6);
                at(u * 250.0, -(u * std::f32::consts::TAU * 2.0).sin() * 84.0 * near)
            })),
            Way::Drums => Path::new(|b| [98.0, 65.0, 31.0].iter().for_each(|r| b.circle(c, r * k))),
            Way::Noise(_) => Path::new(|b| {
                b.rounded_rectangle(at(-26.0, -84.0), Size::new(52.0 * k, 98.0 * k), (26.0 * k).into());
                for i in 0..=24 {
                    let t = std::f32::consts::PI * i as f32 / 24.0;
                    let p = at(46.0 * t.cos(), -14.0 + 46.0 * t.sin());
                    if i == 0 { b.move_to(p) } else { b.line_to(p) }
                }
                b.move_to(at(0.0, 32.0));
                b.line_to(at(0.0, 68.0));
                b.move_to(at(-26.0, 68.0));
                b.line_to(at(26.0, 68.0));
            }),
            Way::File => Path::new(|b| {
                for (i, h) in [14.0, 30.0, 52.0, 74.0, 40.0, 62.0, 28.0, 46.0, 20.0, 10.0].iter().enumerate() {
                    b.move_to(at(-90.0 + i as f32 * 20.0, -h));
                    b.line_to(at(-90.0 + i as f32 * 20.0, *h));
                }
            }),
        };
        if on {
            tube(&mut f, &drawing, hue, 3.4, 1.0);
        } else {
            f.stroke(&drawing, round(alpha(color!(0xc9d1e6), 0.72), 1.6));
        }
        let (name, about) = match self.way {
            Way::Synth => ("A synth", "Start from a wave"),
            Way::Drums => ("Drums", "Sixteen, each its own"),
            Way::Noise(None) => ("Any noise", "Hold, make it, let go"),
            Way::Noise(Some(true)) => ("Listening", "Tap to stop"),
            Way::Noise(Some(false)) => ("Listening", "Let go to stop"),
            Way::File => ("A sound file", "From your computer"),
        };
        let y = (c.y + 175.0 * k).min(s.height - 60.0);
        f.fill_text(Text {
            content: name.into(),
            position: Point::new(c.x, y),
            color: if on { hue } else { WHITE },
            size: 26.0.into(),
            font: LIGHT,
            align_x: alignment::Horizontal::Center.into(),
            align_y: alignment::Vertical::Center,
            ..Text::default()
        });
        say(&mut f, about, Point::new(c.x, y + 32.0), GREY, 14.0, 0);
        vec![f.into_geometry()]
    }

    fn mouse_interaction(&self, _: &bool, bounds: Rectangle, cursor: Cursor) -> Interaction {
        if cursor.is_over(bounds) { Interaction::Pointer } else { Interaction::default() }
    }
}
