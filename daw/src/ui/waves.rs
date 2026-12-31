// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The Studio's wavetable editor: the wave you're on, to draw; its harmonics under it, to drag
//! up and down; and every wave in the table along the bottom, to pick, add, move and remove.
//! What's done with them is studio/waves.rs's; the waves themselves are src/waveform.rs's.

use std::path::{Path as FilePath, PathBuf};
use std::sync::Arc;

use iced::mouse::{self, Button, Cursor, Interaction};
use iced::widget::canvas::{self, Action, Event, Frame, Geometry, Path, Stroke};
use iced::{Color, Point, Rectangle, Renderer, Size, Theme, Vector};

use super::Message;
use super::neon::*;
use super::style::alpha;
use super::widgets::dragged_to;
use crate::studio::recorded;
use crate::waveform::{self, Change, MOST, PARTIALS, POINTS, Table};

/// What's asked of the waves.
#[derive(Clone, Debug)]
pub enum WaveDo {
    /// Work on another of the sound's waves, add one, or take this one out.
    Of(usize),
    Another,
    TakeOut,
    /// Open the editor, or close it.
    Edit(bool),
    /// One of the tables ready made, or (None) the sound's own.
    Table(Option<&'static str>),
    Select(usize),
    /// A wave changed by hand.
    Put(usize, Vec<f32>),
    Shape(&'static str),
    Change(Change),
    Add,
    Remove(usize),
    Move(usize, usize),
    /// Draw freely, or in straight lines.
    Straight(bool),
    /// A second table to morph to: a ready-made one, or what one of the sound's waves has ("Wave B's").
    Morph(Option<String>),
    /// Choose a sound file to make a table of.
    Pick,
    Read(Result<Table, String>),
    /// Make it from a recording: the one it has, or one that's asked for.
    From(recorded::From),
    /// Choose a recording for it.
    PickSample,
    Sample(PathBuf),
    SampleRead(String, Result<Arc<crate::pool::Audio>, String>),
    /// The note it sounds.
    SampleNote(u8),
}

/// A table from a sound file: as it is, if it's a table already, else what the sound does.
pub fn read(path: &FilePath, rate: f64) -> Result<Table, String> {
    let name = path.file_stem().map_or("Sound".into(), |n| n.to_string_lossy().into_owned());
    // Before anything's done to its rate, which would spoil a table.
    if let Ok(mut r) = hound::WavReader::open(path)
        && r.spec().channels == 1
    {
        let most = (1u64 << (r.spec().bits_per_sample.max(1) - 1)) as f32;
        let all: Vec<f32> = match r.spec().sample_format {
            hound::SampleFormat::Float => r.samples::<f32>().filter_map(Result::ok).collect(),
            hound::SampleFormat::Int => r.samples::<i32>().filter_map(Result::ok).map(|v| v as f32 / most).collect(),
        };
        if let Some(t) = waveform::from_table_file(&name, &all) {
            return Ok(t);
        }
    }
    let a = crate::pool::load(&PathBuf::from(path), rate)?;
    let mono: Vec<f32> = a.data.chunks_exact(2).map(|c| (c[0] + c[1]) / 2.0).collect();
    waveform::from_sound(&name, &mono, rate as f32)
}

pub(super) struct Editor {
    pub table: Table,
    /// Where the Wave dial is.
    pub at: f32,
    pub straight: bool,
    /// What comes out once it's been twisted, if it is.
    pub heard: Option<Vec<f32>>,
    /// Where along the waves it's been moved to just now, if something moves it.
    pub moved: Option<f32>,
    pub hue: Color,
}

/// What's been taken hold of.
#[derive(Default)]
enum Held {
    #[default]
    Nothing,
    /// Drawing: the wave so far, what it was, where the pointer started and where it last was.
    Pen { wave: Vec<f32>, was: Vec<f32>, from: (usize, f32), last: (usize, f32) },
    /// The harmonics: the wave so far (however tall that makes it), and the last one done.
    Bars { wave: Vec<f32>, last: (usize, f32) },
    /// A wave along the bottom: which, where it was pressed, and where the pointer is.
    Strip { i: usize, from: f32, now: f32 },
}

#[derive(Default)]
pub(super) struct Hand {
    held: Held,
    shift: bool,
}

struct Places {
    wave: Rectangle,
    bars: Rectangle,
    strip: Rectangle,
    /// How wide each wave is along the bottom.
    cell: f32,
}

const ADD: f32 = 52.0;

impl Editor {
    fn index(&self) -> usize {
        self.table.nearest(self.at)
    }

    fn places(&self, s: Size) -> Places {
        let strip = (s.height * 0.16).clamp(50.0, 84.0);
        let bars = (s.height * 0.2).clamp(48.0, 120.0);
        let gap = 26.0;
        let top = 24.0;
        let wave = (s.height - strip - bars - gap * 2.0 - top - 12.0).max(40.0);
        let at = |y, h| Rectangle::new(Point::new(1.0, y), Size::new(s.width - 2.0, h));
        let n = self.table.waves.len() as f32;
        let room = s.width - 2.0 - if n < MOST as f32 { ADD } else { 0.0 };
        Places {
            wave: at(top, wave),
            bars: at(top + wave + gap, bars),
            strip: at(top + wave + gap * 2.0 + bars, strip),
            cell: (room / n).min(126.0),
        }
    }

    /// Where a point of the wave is, and which is at a place.
    fn on(r: &Rectangle, i: f32, v: f32) -> Point {
        Point::new(r.x + r.width * i / POINTS as f32, r.y + r.height * (0.5 - 0.48 * v))
    }
    fn off(r: &Rectangle, p: Point) -> (usize, f32) {
        let i = ((p.x - r.x) / r.width * POINTS as f32).clamp(0.0, POINTS as f32 - 1.0) as usize;
        (i, ((0.5 - (p.y - r.y) / r.height) / 0.48).clamp(-1.0, 1.0))
    }

    /// Which harmonic is at a place (from 1), and how strong its height there makes it. Small
    /// ones matter more than they look: they're drawn taller than they are.
    fn bar(r: &Rectangle, p: Point) -> (usize, f32) {
        let h = ((p.x - r.x) / r.width * PARTIALS as f32).floor().clamp(0.0, PARTIALS as f32 - 1.0) as usize + 1;
        let y = (1.0 - (p.y - r.y) / r.height).clamp(0.0, 1.0);
        (h, if y < 0.04 { 0.0 } else { y * y })
    }

    /// Which wave is at a place along the bottom (the last and one: the place to add another).
    fn cell(&self, at: &Places, p: Point) -> Option<usize> {
        if !at.strip.contains(p) {
            return None;
        }
        let n = self.table.waves.len();
        let i = ((p.x - at.strip.x) / at.cell) as usize;
        let add = p.x < at.strip.x + at.cell * n as f32 + ADD && n < MOST;
        if i < n { Some(i) } else { add.then_some(n) }
    }

    /// The cross on the wave that's chosen.
    fn cross(&self, at: &Places) -> Option<Point> {
        let i = self.index() as f32;
        (self.table.waves.len() > 1 && at.cell > 34.0)
            .then(|| Point::new(at.strip.x + at.cell * (i + 1.0) - 14.0, at.strip.y + 12.0))
    }

    /// Where a wave that's being moved would go.
    fn lands(&self, at: &Places, from: f32, i: usize, now: f32) -> usize {
        let by = ((now - from) / at.cell).round() as i32;
        (i as i32 + by).clamp(0, self.table.waves.len() as i32 - 1) as usize
    }

    /// The wave, with a line from one point to another put in it.
    fn lined(w: &mut [f32], a: (usize, f32), b: (usize, f32)) {
        let (l, r) = if a.0 <= b.0 { (a, b) } else { (b, a) };
        for (i, y) in w.iter_mut().enumerate().take(r.0 + 1).skip(l.0) {
            let t = if l.0 == r.0 { 1.0 } else { (i - l.0) as f32 / (r.0 - l.0) as f32 };
            *y = l.1 + (r.1 - l.1) * t;
        }
        // Where it's only a point, it's the one that's just been drawn.
        if a.0 == b.0 {
            w[b.0] = b.1;
        }
    }

    fn now<'a>(&'a self, hand: &'a Hand) -> &'a [f32] {
        match &hand.held {
            Held::Pen { wave, .. } | Held::Bars { wave, .. } => wave,
            _ => &self.table.waves[self.index()],
        }
    }
}

impl canvas::Program<Message> for Editor {
    type State = Hand;

    fn update(&self, hand: &mut Hand, event: &Event, bounds: Rectangle, cursor: Cursor) -> Option<Action<Message>> {
        let at = self.places(bounds.size());
        let ask = |w| Some(Action::publish(Message::StudioWave(w)).and_capture());
        let redraw = || Some(Action::request_redraw().and_capture());
        match event {
            Event::Keyboard(iced::keyboard::Event::ModifiersChanged(m)) => {
                hand.shift = m.shift();
                None
            }
            Event::Mouse(mouse::Event::ButtonPressed(Button::Left)) => {
                let p = cursor.position_in(bounds)?;
                let mut wave = self.table.waves[self.index()].clone();
                if at.wave.contains(p) {
                    let from = Self::off(&at.wave, p);
                    let was = wave.clone();
                    Self::lined(&mut wave, from, from);
                    hand.held = Held::Pen { wave, was, from, last: from };
                    return redraw();
                }
                if at.bars.contains(p) {
                    let last = Self::bar(&at.bars, p);
                    waveform::turn_partial(&mut wave, last.0, last.1);
                    hand.held = Held::Bars { wave, last };
                    return redraw();
                }
                if self.cross(&at).is_some_and(|c| (c - p).x.hypot((c - p).y) < 11.0) {
                    return ask(WaveDo::Remove(self.index()));
                }
                let i = self.cell(&at, p)?;
                if i == self.table.waves.len() {
                    return ask(WaveDo::Add);
                }
                hand.held = Held::Strip { i, from: p.x, now: p.x };
                if i == self.index() { redraw() } else { ask(WaveDo::Select(i)) }
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                let p = dragged_to(cursor, bounds)?;
                let straight = self.straight != hand.shift;
                match &mut hand.held {
                    // What's under the pointer lights up.
                    Held::Nothing => return cursor.is_over(bounds).then(Action::request_redraw),
                    Held::Pen { wave, was, from, last } => {
                        let now = Self::off(&at.wave, p);
                        if straight {
                            wave.clone_from(was);
                            Self::lined(wave, *from, now);
                        } else {
                            Self::lined(wave, *last, now);
                        }
                        *last = now;
                    }
                    Held::Bars { wave, last } => {
                        let to = Self::bar(&at.bars, p);
                        // Every one it passed over, however fast it went.
                        let far = to.0.abs_diff(last.0).max(1);
                        for k in 1..=far {
                            let t = k as f32 / far as f32;
                            let h = last.0 as f32 + (to.0 as f32 - last.0 as f32) * t;
                            waveform::turn_partial(wave, h.round() as usize, last.1 + (to.1 - last.1) * t);
                        }
                        *last = to;
                    }
                    Held::Strip { now, .. } => *now = p.x,
                }
                redraw()
            }
            Event::Mouse(mouse::Event::ButtonReleased(Button::Left)) => match std::mem::take(&mut hand.held) {
                Held::Nothing => None,
                Held::Pen { wave, .. } | Held::Bars { wave, .. } => {
                    ask(WaveDo::Put(self.index(), waveform::within(wave)))
                }
                Held::Strip { i, from, now } => match self.lands(&at, from, i, now) {
                    to if to != i => ask(WaveDo::Move(i, to)),
                    _ => redraw(),
                },
            },
            _ => None,
        }
    }

    fn draw(&self, hand: &Hand, r: &Renderer, _: &Theme, bounds: Rectangle, cursor: Cursor) -> Vec<Geometry> {
        let mut f = Frame::new(r, bounds.size());
        let f = &mut f;
        let (at, c, i) = (self.places(bounds.size()), self.hue, self.index());
        let (n, now) = (self.table.waves.len(), self.now(hand));
        let over = cursor.position_in(bounds);

        // ---- the wave
        let w = at.wave;
        for k in 0..=16 {
            let x = POINTS as f32 * k as f32 / 16.0;
            thin(f, Self::on(&w, x, 1.0), Self::on(&w, x, -1.0), hair(if k % 4 == 0 { 0.13 } else { 0.05 }));
        }
        for k in -2..=2 {
            let v = k as f32 / 2.0;
            let (a, b) = (Self::on(&w, 0.0, v), Self::on(&w, POINTS as f32, v));
            thin(f, a, b, hair(if k == 0 { 0.32 } else { 0.05 }));
        }
        let drawn = |w: &Rectangle, wave: &[f32], step: usize| {
            line_of((0..=POINTS).step_by(step).map(|j| Self::on(w, j as f32, wave[j % POINTS])))
        };
        // The ones to either side, to match it to.
        for k in [i.checked_sub(1), Some(i + 1).filter(|k| *k < n)].into_iter().flatten() {
            f.stroke(&drawn(&w, &self.table.waves[k], 2), round(hair(0.17), 1.0));
        }
        if let Some(h) = &self.heard {
            let last = (h.len() - 1).max(1) as f32;
            let line = h.iter().enumerate().map(|(j, v)| Self::on(&w, j as f32 / last * POINTS as f32, *v));
            f.stroke(&line_of(line), round(hair(0.5), 1.3));
        }
        // As tall as it'll be once it's let go of.
        let shown = waveform::within(now.to_vec());
        tube(f, &drawn(&w, &shown, 1), c, 3.4, 1.0);
        let which = if n == 1 { "The only wave".into() } else { format!("Wave {} of {n}", i + 1) };
        say(f, which, Point::new(w.x, w.y - 13.0), WHITE, 14.0, 1);
        if self.heard.is_some() {
            say(f, "White is how it sounds twisted", Point::new(w.x + w.width, w.y - 13.0), GREY, 13.0, -1);
        }

        // ---- its harmonics
        let b = at.bars;
        let parts = waveform::partials(now, PARTIALS);
        let wide = b.width / PARTIALS as f32;
        let pointed = match &hand.held {
            Held::Bars { last, .. } => Some(last.0),
            Held::Nothing => over.filter(|p| b.contains(*p)).map(|p| Self::bar(&b, p).0),
            _ => None,
        };
        say(f, "Harmonics", Point::new(b.x, b.y - 12.0), GREY, 13.0, 1);
        if let Some(h) = pointed {
            let what = match h {
                1 => "The note itself".to_string(),
                _ => format!("{h} times as high"),
            };
            let says = format!("{what}: {:.0}%", parts[h - 1].0 * 100.0);
            say(f, says, Point::new(b.x + 84.0, b.y - 12.0), WHITE, 13.0, 1);
        }
        thin(f, Point::new(b.x, b.y + b.height), Point::new(b.x + b.width, b.y + b.height), hair(0.28));
        for (k, (amp, _)) in parts.iter().enumerate() {
            let x = b.x + wide * (k as f32 + 0.5);
            let on = pointed == Some(k + 1);
            if on {
                f.fill_rectangle(Point::new(x - wide / 2.0, b.y), Size::new(wide, b.height), hair(0.07));
            }
            let h = amp.min(1.0).sqrt() * b.height;
            let foot = Point::new(x, b.y + b.height);
            if h < 1.5 {
                f.fill(&Path::circle(foot - Vector::new(0.0, 3.0), 1.2), alpha(GREY, 0.6));
                continue;
            }
            let bar = Path::line(foot, foot - Vector::new(0.0, h));
            let thick = (wide * 0.34).clamp(1.6, 5.0);
            for (more, a) in [(9.0, 0.06), (4.0, 0.14)] {
                f.stroke(&bar, Stroke::default().with_width(thick + more).with_color(alpha(c, a)));
            }
            let color = if on { WHITE } else { mix(c, WHITE, 0.15) };
            f.stroke(&bar, Stroke::default().with_width(thick).with_color(color));
        }

        // ---- all of them
        let t = at.strip;
        say(f, "Waves in this table. The Wave dial goes along them", Point::new(t.x, t.y - 12.0), GREY, 13.0, 1);
        let box_of = |k: usize| {
            let p = Point::new(t.x + at.cell * k as f32 + 0.5, t.y + 0.5);
            Rectangle::new(p, Size::new(at.cell - 5.0, t.height - 1.0))
        };
        let landing = match &hand.held {
            Held::Strip { i, from, now } => Some((*i, self.lands(&at, *from, *i, *now), now - from)),
            _ => None,
        };
        let pointed = over.filter(|_| landing.is_none()).and_then(|p| self.cell(&at, p));
        for k in 0..n {
            let mut r = box_of(k);
            let moving = landing.is_some_and(|(j, _, by)| j == k && by.abs() > 5.0);
            if moving {
                r.x += landing.map_or(0.0, |l| l.2);
            }
            let chosen = k == i;
            let shape = Path::rectangle(r.position(), r.size());
            if chosen {
                f.fill(&shape, alpha(c, 0.1));
                for (w, a) in [(9.0, 0.06), (5.0, 0.13)] {
                    f.stroke(&shape, Stroke::default().with_width(w).with_color(alpha(c, a)));
                }
            }
            let edge = if chosen { c } else { hair(if pointed == Some(k) { 0.45 } else { 0.16 }) };
            f.stroke(&shape, Stroke::default().with_width(1.0).with_color(edge));
            let inner =
                Rectangle::new(Point::new(r.x + 5.0, r.y + 5.0), Size::new((r.width - 10.0).max(4.0), r.height - 10.0));
            let wave = if chosen { &shown } else { &self.table.waves[k] };
            let color = if chosen { WHITE } else { alpha(GREY, 0.95) };
            f.stroke(&drawn(&inner, wave, 8), round(color, if chosen { 1.6 } else { 1.1 }));
        }
        if let Some((j, to, by)) = landing.filter(|l| l.0 != l.1) {
            let x = box_of(if by > 0.0 { to + 1 } else { to }).x - 3.0;
            let line = Path::line(Point::new(x, t.y - 3.0), Point::new(x, t.y + t.height + 3.0));
            trace(f, &line, WHITE, 2.0, 1.0);
            let _ = j;
        }
        // Where the dial is among them.
        let x = t.x + at.cell * (self.at * (n - 1) as f32) + (at.cell - 5.0) / 2.0;
        let mark = Path::new(|p| {
            let y = t.y + t.height + 3.0;
            p.move_to(Point::new(x - 5.0, y + 7.0));
            p.line_to(Point::new(x + 5.0, y + 7.0));
            p.line_to(Point::new(x, y));
            p.close();
        });
        f.fill(&mark, WHITE);
        // And where it's got to from there.
        if let Some(z) = self.moved {
            let x = t.x + at.cell * (z * (n - 1) as f32) + (at.cell - 5.0) / 2.0;
            trace(f, &Path::line(Point::new(x, t.y), Point::new(x, t.y + t.height)), c, 1.6, 0.9);
        }
        if let Some(p) = self.cross(&at).filter(|_| landing.is_none_or(|l| l.2.abs() <= 5.0)) {
            let on = over.is_some_and(|q| (p - q).x.hypot((p - q).y) < 11.0);
            f.fill(&Path::circle(p, 8.0), if on { RED } else { NIGHT });
            f.stroke(&Path::circle(p, 8.0), Stroke::default().with_width(1.0).with_color(hair(0.35)));
            for s in [-1.0, 1.0] {
                let d = Vector::new(2.8, 2.8 * s);
                f.stroke(&Path::line(p - d, p + d), round(WHITE, 1.4));
            }
        }
        if n < MOST {
            let r = Rectangle::new(
                Point::new(t.x + at.cell * n as f32 + 0.5, t.y + 0.5),
                Size::new(ADD - 6.0, t.height - 1.0),
            );
            let on = pointed == Some(n);
            let edge = Stroke::default().with_width(1.0).with_color(hair(if on { 0.5 } else { 0.2 }));
            f.stroke(&Path::rectangle(r.position(), r.size()), edge);
            let m = r.center();
            for d in [Vector::new(7.0, 0.0), Vector::new(0.0, 7.0)] {
                f.stroke(&Path::line(m - d, m + d), round(if on { WHITE } else { GREY }, 1.6));
            }
        }
        vec![std::mem::replace(f, Frame::new(r, Size::ZERO)).into_geometry()]
    }

    fn mouse_interaction(&self, hand: &Hand, bounds: Rectangle, cursor: Cursor) -> Interaction {
        let at = self.places(bounds.size());
        match (&hand.held, cursor.position_in(bounds)) {
            (Held::Pen { .. }, _) => Interaction::Crosshair,
            (Held::Bars { .. }, _) => Interaction::ResizingVertically,
            (Held::Strip { .. }, _) => Interaction::Grabbing,
            (_, Some(p)) if at.wave.contains(p) => Interaction::Crosshair,
            (_, Some(p)) if at.bars.contains(p) => Interaction::ResizingVertically,
            (_, Some(p)) if self.cell(&at, p).is_some() => Interaction::Pointer,
            _ => Interaction::default(),
        }
    }
}
