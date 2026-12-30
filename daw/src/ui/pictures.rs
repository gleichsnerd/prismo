// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The Studio's pictures: each is the sound itself (its waves, its filter's curve, its loudness
//! over a note), lit, moving with what's played, and dragged to change it. neon.rs has the look.

use std::f32::consts::{PI, TAU};
use std::rc::Rc;
use std::time::Instant;

use iced::mouse::{self, Button, Cursor, Interaction};
use iced::widget::canvas::{self, Action, Event, Frame, Geometry, Path, Stroke};
use iced::{Color, Point, Rectangle, Renderer, Size, Theme, Vector};

use super::Message;
use super::neon::*;
use super::studio::{TapeDo, ZoneDo};
use super::style::alpha;
use crate::mine::Edge;
use crate::model::{Instrument, Zone};
use crate::selfplay::{Player, ROWS, Toy};
use crate::studio::{self, Dial, Page, recorded};
use crate::tape::{LAYERS, Tape};

/// The lines of a wave or a recording, as they're worked out.
pub(super) type Lines = Rc<Vec<[f32; studio::POINTS]>>;

/// The lowest key the picture of the keys shows, and the one after the highest.
const KEYS: (f32, f32) = (24.0, 109.0);
/// How tall its keyboard is.
const PIANO: f32 = 46.0;

pub(super) struct Picture {
    pub page: Page,
    pub dials: [Dial; 4],
    pub inst: Instrument,
    pub pad: usize,
    /// Which of the sound's waves is being worked on.
    pub part: usize,
    /// How much of the note below there is, under a wave.
    pub deep: f32,
    pub lines: Lines,
    /// Where the wave's been moved to just now, and the two places it goes between.
    pub heard: Option<f32>,
    pub reach: Option<(f32, f32)>,
    /// What's just been heard.
    pub sound: Vec<f32>,
    pub spectrum: Vec<f32>,
    pub notes: Vec<(u8, f32, f32)>,
    pub swing: f32,
    pub time: f32,
    pub light: (f32, f32),
    pub player: Player,
    pub beat: f64,
    pub tape: Option<Tape>,
    pub rate: f64,
    /// Which of its recordings is chosen.
    pub zone: usize,
    /// Seconds between echoes
    pub echo: f32,
    /// A sample being taken: its outline so far, and whether it was tapped.
    pub taking: Option<(Vec<f32>, bool)>,
    /// Whether the keys start at the first piece of a chopped recording.
    pub letters: bool,
}

impl Picture {
    /// How loud it is just now, 0 .. 1.
    fn level(&self) -> f32 {
        let p = self.sound.iter().fold(0f32, |m, x| m.max(x.abs()));
        (p * 1.6).min(1.0)
    }

    /// The points of Shape's hill: its foot, top, shoulder, the end of the hold, and the end.
    fn hill(&self, s: Size) -> [Point; 5] {
        let d = &self.dials;
        let (left, floor, high) = (s.width * 0.01, s.height * 0.88, s.height * 0.7);
        let w = s.width * 0.98;
        let top = left + (0.01 + d[0].at * 0.27) * w;
        let shoulder = top + (0.03 + d[1].at * 0.24) * w;
        let hold = shoulder + 0.14 * w;
        let y = |v: f32| floor - v * high;
        [
            Point::new(left, floor),
            Point::new(top, y(1.0)),
            Point::new(shoulder, y(d[2].at)),
            Point::new(hold, y(d[2].at)),
            Point::new(hold + (0.02 + d[3].at * 0.29) * w, floor),
        ]
    }

    /// Where a note is on it.
    fn on_hill(&self, h: &[Point; 5], age: f32, held: f32) -> Option<Point> {
        let (a, d, _, r) = studio::envelope(&self.inst);
        let along = |p: Point, q: Point, t: f32, ease: f32| {
            let t = t.clamp(0.0, 1.0);
            let e = 1.0 - (1.0 - t).powf(ease);
            Point::new(p.x + (q.x - p.x) * t, p.y + (q.y - p.y) * e)
        };
        let down = |t: f32| {
            if t < a {
                along(h[0], h[1], t / a.max(1e-4), 1.0)
            } else if t < a + d {
                along(h[1], h[2], (t - a) / d.max(1e-4), 3.0)
            } else {
                // Resting on the ledge, drifting along it.
                along(h[2], h[3], 1.0 - (-(t - a - d) * 0.8).exp(), 1.0)
            }
        };
        if age <= held {
            return Some(down(age));
        }
        let t = (age - held) / r.max(1e-3);
        (t < 1.0).then(|| along(down(held), h[4], t, 3.0))
    }

    /// Motion's pivot, how long its arm is, and how far it swings (radians each way).
    fn arm(&self, s: Size) -> (Point, f32, f32) {
        let long = s.height * (0.8 - 0.42 * self.dials[0].at);
        (Point::new(s.width / 2.0, s.height * 0.1), long, self.dials[1].at * 1.1)
    }

    /// Where Motion's shape is, -1 .. 1, this far round.
    fn wave_at(&self, t: f32) -> f32 {
        studio::mover::going_round(&self.inst, 1, t)
    }

    /// The light's (or the ringing's) handle on Light.
    fn beam(&self, s: Size) -> Point {
        Point::new(s.width * (0.01 + 0.98 * self.dials[0].at), s.height * (0.86 - 0.42 * self.dials[1].at))
    }

    /// What dragging to a place turns. `part` is which of Shape's points it took hold of.
    fn drag(&self, p: Point, s: Size, part: usize) -> Message {
        let (x, y) = ((p.x / s.width).clamp(0.0, 1.0), (p.y / s.height).clamp(0.0, 1.0));
        let across = ((x - 0.01) / 0.98).clamp(0.0, 1.0);
        Message::StudioTurn(match self.page {
            // A recording lies along the picture.
            Page::Wave if self.lying() => match recorded::from(&self.inst, self.part) {
                recorded::From::Grains => vec![(0, across), (1, ((0.9 - y) / 0.8).clamp(0.0, 1.0))],
                _ => vec![(0, across)],
            },
            Page::Wave => {
                let (z, u) = Self::off_row(s, p);
                vec![(0, z), (1, u)]
            }
            Page::Light => vec![(0, across), (1, ((0.86 - y) / 0.42).clamp(0.0, 1.0))],
            Page::Shape => {
                let h = self.hill(s);
                let w = s.width * 0.98;
                let level = ((h[0].y - p.y) / (s.height * 0.7)).clamp(0.0, 1.0);
                match part {
                    0 => vec![(0, ((p.x - h[0].x) / w - 0.01) / 0.27)],
                    1 => vec![(1, ((p.x - h[1].x) / w - 0.03) / 0.24), (2, level)],
                    _ => vec![(3, ((p.x - h[3].x) / w - 0.02) / 0.29)],
                }
            }
            Page::Motion => {
                let (pivot, ..) = self.arm(s);
                let d = p - pivot;
                let long = d.x.hypot(d.y) / s.height;
                let out = d.x.abs().atan2(d.y.max(1.0));
                vec![(0, (0.8 - long) / 0.42), (1, out / 1.1)]
            }
            Page::Body => {
                // From whichever end's nearer.
                let x = (0.5 - (across - 0.5).abs()).clamp(0.02, 0.5);
                vec![(0, (x - 0.02) / 0.48), (1, ((0.88 - y) / 0.76).clamp(0.0, 1.0))]
            }
            Page::Tones => vec![(0, across), (1, ((0.9 - y) / 0.8).clamp(0.0, 1.0))],
            Page::Effects => vec![],
            Page::Space => vec![(0, across), (1, ((0.92 - y) / 0.84).clamp(0.0, 1.0))],
            Page::Recording => vec![(0, across)],
            Page::Hit => vec![(1, across), (0, ((0.9 - y) / 0.8).clamp(0.0, 1.0))],
            Page::Player | Page::Tape | Page::Keys => return Message::Noop,
            Page::Blend => return Message::StudioBlend(across, ((y - 0.01) / 0.98).clamp(0.0, 1.0)),
        })
    }

    /// Where a dot of the Player's grid is, and how big.
    fn dot(&self, s: Size, step: usize, row: usize) -> (Point, f32) {
        let (w, h) = (s.width * 0.98 / self.player.steps() as f32, s.height * 0.9 / ROWS as f32);
        let p = Point::new(s.width * 0.01 + w * (step as f32 + 0.5), s.height * 0.95 - h * (row as f32 + 0.5));
        (p, (w.min(h) * 0.36).min(26.0))
    }

    /// The dot at a place, if there's one.
    fn dot_at(&self, s: Size, p: Point) -> Option<(usize, usize)> {
        let n = self.player.steps();
        let x = ((p.x - s.width * 0.01) / (s.width * 0.98) * n as f32).floor();
        let y = ((s.height * 0.95 - p.y) / (s.height * 0.9) * ROWS as f32).floor();
        (x >= 0.0 && y >= 0.0 && (x as usize) < n && (y as usize) < ROWS).then_some((x as usize, y as usize))
    }

    /// How tall the tape's strip for each layer is, and where the first is.
    fn lanes(&self, s: Size) -> (f32, f32) {
        (s.height * 0.4, s.height * 0.52 / LAYERS as f32)
    }

    // ---- Wave

    /// How far down the picture a wave is, by its place along the dial, and how wide it's drawn:
    /// they come towards you.
    fn row(s: Size, z: f32) -> (f32, f32) {
        let near = z.clamp(0.0, 1.0).powf(1.15);
        (s.height * (0.22 + 0.58 * near), s.width * 0.92 * (0.62 + 0.38 * near))
    }

    /// The place along the dial, and across the wave, of a point in the picture.
    fn off_row(s: Size, p: Point) -> (f32, f32) {
        let z = ((p.y / s.height - 0.22) / 0.58).clamp(0.0, 1.0).powf(1.0 / 1.15);
        let (_, w) = Self::row(s, z);
        (z, ((p.x - s.width / 2.0) / w + 0.5).clamp(0.0, 1.0))
    }

    fn draw_wave(&self, f: &mut Frame, s: Size, c: Color) {
        let Some((now, all)) = self.lines.split_last() else { return };
        if all.is_empty() {
            return;
        }
        let high = s.height * 0.17 * (1.0 + 0.25 * self.level());
        // Two turns of it, the way it sounds: over and over.
        let turns = 2;
        let n = studio::POINTS - 1;
        let place = |z: f32, j: usize, v: f32| {
            let (y, w) = Self::row(s, z);
            Point::new(s.width / 2.0 + w * (j as f32 / (n * turns) as f32 - 0.5), y - v * high * (0.62 + 0.38 * z))
        };
        let points = |z: f32, w: &dyn Fn(usize) -> f32| -> Vec<Point> {
            (0..=n * turns).map(|j| place(z, j, w(if j == n * turns { n } else { j % n }))).collect()
        };
        // A wave between the ones there are.
        let between = |z: f32, j: usize| {
            let from = z.clamp(0.0, 1.0) * (all.len() - 1) as f32;
            let (i, t) = (from as usize, from.fract());
            all[i][j] + (all[(i + 1).min(all.len() - 1)][j] - all[i][j]) * t
        };
        let dial = self.dials[0].at;
        let at = self.heard.unwrap_or(dial);
        let rows = 32;
        let lit = |f: &mut Frame| {
            let p = points(at, &|j| if self.heard.is_some() { between(at, j) } else { now[j] });
            // How many voices: the same again, to either side.
            let thick = self.dials[2].at;
            if thick > 0.0 {
                for k in 1..=3 {
                    for side in [-1.0, 1.0] {
                        let by = Vector::new(side * k as f32 * (3.0 + thick * 9.0), 0.0);
                        let line = line_of(p.iter().map(|q| *q + by));
                        f.stroke(&line, round(alpha(c, 0.5 / k as f32), 1.2));
                    }
                }
            }
            tube(f, &line_of(p.into_iter()), c, 3.4, 1.0);
        };
        let mut shown = false;
        for k in 0..rows {
            let z = k as f32 / (rows - 1) as f32;
            if !shown && z > at {
                lit(f);
                shown = true;
            }
            let p = points(z, &|j| between(z, j));
            if !shown {
                // What's further off is hidden behind it.
                let hide = Path::new(|b| {
                    b.move_to(Point::new(p[0].x, s.height * 0.95));
                    p.iter().for_each(|q| b.line_to(*q));
                    b.line_to(Point::new(p[p.len() - 1].x, s.height * 0.95));
                    b.close();
                });
                f.fill(&hide, alpha(NIGHT, 0.88));
            }
            let near = (-((z - at) * 7.0).powi(2)).exp();
            let k = (0.2 + 0.14 * z + 0.34 * near) * if shown { 0.75 } else { 1.0 };
            f.stroke(&line_of(p.into_iter()), round(alpha(c, k), 1.1));
        }
        if !shown {
            lit(f);
        }
        // The note below, a slow swell under it all.
        let deep = self.deep;
        if deep > 0.0 {
            let line = line_of((0..=120).map(|j| {
                let x = j as f32 / 120.0;
                Point::new(s.width * (0.04 + 0.92 * x), s.height * 0.95 - (TAU * x).sin() * deep * s.height * 0.045)
            }));
            trace(f, &line, c, 1.6, 0.2 + 0.7 * deep);
        }
        // Where it's held: down the stack, and across for the twist.
        let (y, w) = Self::row(s, dial);
        let x = s.width / 2.0 + w * (self.dials[1].at - 0.5);
        // Down either side, how far it goes from there.
        if let Some((lo, hi)) = self.reach {
            for side in [-1.0f32, 1.0] {
                let edge = |z: f32| {
                    let (y, w) = Self::row(s, z);
                    Point::new(s.width / 2.0 + side * (w / 2.0 + 14.0), y)
                };
                let line = line_of((0..=24).map(|i| edge(lo + (hi - lo) * i as f32 / 24.0)));
                trace(f, &line, c, 1.6, 0.55);
                for z in [lo, hi] {
                    thin(f, edge(z) - Vector::new(5.0, 0.0), edge(z) + Vector::new(5.0, 0.0), c);
                }
                spark(f, edge(at), c, 5.0, 1.0);
            }
        }
        thin(f, Point::new((s.width - w) / 2.0, y), Point::new((s.width + w) / 2.0, y), hair(0.22));
        grip(f, Point::new(x, y), c);
    }

    // ---- Light

    fn draw_light(&self, f: &mut Frame, s: Size, c: Color) {
        let floor = s.height * 0.9;
        let x = |t: f32| s.width * (0.01 + 0.98 * t);
        let through = |t: f32| studio::light(&self.inst, self.pad, 20.0 * 1000f32.powf(t));
        // 1 is all of it; a ringing edge goes over.
        let y = |v: f32| floor - v.clamp(0.0, 1.75) * s.height * 0.47;
        for (hz, name) in [(100.0f32, "100 Hz"), (1000.0, "1 kHz"), (10000.0, "10 kHz")] {
            let t = (hz / 20.0).log10() / 3.0;
            thin(f, Point::new(x(t), s.height * 0.08), Point::new(x(t), floor), hair(0.08));
            say(f, name, Point::new(x(t), floor + 15.0), GREY, 12.0, 0);
        }
        dotted(f, Point::new(x(0.0), y(1.0)), Point::new(x(1.0), y(1.0)), hair(0.2));
        thin(f, Point::new(x(0.0), floor), Point::new(x(1.0), floor), hair(0.24));
        // What's sounding now, as bright as it's let through.
        let n = 150;
        for k in 0..=n {
            let t = k as f32 / n as f32;
            let live = self.spectrum.get((t * 95.0) as usize).map_or(0.0, |d| ((d + 72.0) / 66.0).clamp(0.0, 1.0));
            let v = through(t).min(1.4);
            let h = v * (0.1 + 0.9 * live);
            let p = Path::line(Point::new(x(t), floor), Point::new(x(t), y(h)));
            f.stroke(
                &p,
                Stroke::default().with_width(1.6).with_color(alpha(c, 0.1 + 0.2 * v + 0.6 * live * v.min(1.0))),
            );
        }
        // The other filter, if there are two.
        if studio::two_filters(&self.inst) {
            let other = |t: f32| studio::light(&self.inst, 1 - self.pad.min(1), 20.0 * 1000f32.powf(t));
            let curve = line_of((0..=160).map(|i| Point::new(x(i as f32 / 160.0), y(other(i as f32 / 160.0)))));
            f.stroke(&curve, round(alpha(c, 0.45), 1.6));
        }
        // Rougher, the more grit there is.
        let grit = if matches!(self.inst, Instrument::Prism { .. }) { self.dials[2].at } else { 0.0 };
        let steps = 260;
        let curve = line_of((0..=steps).map(|i| {
            let t = i as f32 / steps as f32;
            let rough = grit * 7.0 * if i % 2 == 0 { 1.0 } else { -1.0 } * through(t).min(1.0);
            Point::new(x(t), y(through(t)) + rough)
        }));
        tube(f, &curve, c, 3.4, 1.0);
        // Where it's cut, to take hold of; notes push it open.
        let h = self.beam(s);
        let pluck = if matches!(self.inst, Instrument::Prism { .. }) { self.dials[3].at } else { 0.0 };
        for (_, age, _) in &self.notes {
            let open = (-age * 5.0).exp() * pluck;
            if open > 0.02 {
                spark(f, Point::new((h.x + open * s.width * 0.3).min(x(1.0)), h.y), c, 4.0, open);
            }
        }
        thin(f, Point::new(h.x, floor), Point::new(h.x, s.height * 0.08), hair(0.3));
        grip(f, h, c);
    }

    // ---- Shape

    fn draw_shape(&self, f: &mut Frame, s: Size, c: Color) {
        let h = self.hill(s);
        let bend = |p: Point, q: Point, n: usize| {
            (0..=n).map(move |i| {
                let t = i as f32 / n as f32;
                Point::new(p.x + (q.x - p.x) * t, p.y + (q.y - p.y) * (1.0 - (1.0 - t).powi(3)))
            })
        };
        let line: Vec<Point> = [h[0]].into_iter().chain(bend(h[1], h[2], 32)).chain(bend(h[3], h[4], 40)).collect();
        let floor = h[0].y;
        // What's heard under it, as bright as it's loud.
        let mut x = h[0].x + 3.0;
        let mut i = 0;
        while x < h[4].x {
            while i + 2 < line.len() && line[i + 1].x <= x {
                i += 1;
            }
            let (p, q) = (line[i], line[i + 1]);
            let y = p.y + (q.y - p.y) * ((x - p.x) / (q.x - p.x).max(0.01)).clamp(0.0, 1.0);
            let loud = (floor - y) / (s.height * 0.7);
            let bar = Path::line(Point::new(x, floor), Point::new(x, y));
            f.stroke(&bar, Stroke::default().with_width(1.4).with_color(alpha(c, 0.05 + 0.24 * loud)));
            x += 6.0;
        }
        thin(f, Point::new(h[0].x, floor), Point::new(s.width * 0.99, floor), hair(0.24));
        let top = h[1].y - 8.0;
        dotted(f, Point::new(h[3].x, top), Point::new(h[3].x, floor), hair(0.34));
        say(f, "You let go", Point::new(h[3].x + 12.0, top + 6.0), GREY, 13.0, 1);
        say(f, "You press a key", Point::new(h[0].x, floor + 18.0), GREY, 13.0, 1);
        tube(f, &line_of(line.iter().copied()), c, 3.6, 1.0);
        // Each note, on its way over.
        for (_, age, held) in &self.notes {
            if let Some(p) = self.on_hill(&h, *age, *held) {
                thin(f, Point::new(p.x, floor), p, hair(0.55));
                spark(f, p, c, 5.0, 1.0);
            }
        }
        for (p, says, by, side) in [
            (h[1], self.dials[0].says.clone(), Vector::new(16.0, -10.0), 1),
            (h[2], format!("{}, then {}", self.dials[1].says, self.dials[2].says), Vector::new(4.0, -24.0), 1),
            (h[4], self.dials[3].says.clone(), Vector::new(0.0, -24.0), 0),
        ] {
            grip(f, p, c);
            say(f, says, p + by, WHITE, 13.0, side);
        }
    }

    // ---- Motion

    fn draw_motion(&self, f: &mut Frame, s: Size, c: Color) {
        let (pivot, long, far) = self.arm(s);
        let tip = |a: f32| pivot + Vector::new(a.sin() * long, a.cos() * long);
        dotted(f, pivot, Point::new(pivot.x, s.height * 0.98), hair(0.2));
        // How far it goes.
        f.stroke(&line_of((0..=60).map(|i| tip(1.1 * (i as f32 / 30.0 - 1.0)))), round(hair(0.14), 1.0));
        trace(f, &line_of((0..=60).map(|i| tip(far * (i as f32 / 30.0 - 1.0)))), c, 1.6, 0.55);
        for side in [-1.0f32, 1.0] {
            let v = Vector::new((far * side).sin(), far.cos());
            thin(f, pivot + v * (long - 9.0), pivot + v * (long + 9.0), c);
        }
        // Where it's just been.
        for k in (1..=14).rev() {
            let a = far * self.wave_at(self.swing - k as f32 * 0.014);
            f.stroke(&Path::line(pivot, tip(a)), round(alpha(c, 0.13 * (1.0 - k as f32 / 15.0)), 1.2));
        }
        let a = far * self.wave_at(self.swing);
        f.stroke(&Path::line(pivot, tip(a)), round(WHITE, 1.6));
        f.fill(&Path::circle(pivot, 3.5), WHITE);
        spark(f, tip(a), c, 8.0, 1.0);
        // And what that does over time, trailing off to either side.
        for side in [-1.0f32, 1.0] {
            let at = |t: f32| {
                let y = self.wave_at(self.swing - t * 2.0) * self.dials[1].at * s.height * 0.16;
                Point::new(s.width * (0.5 + side * (0.27 + 0.22 * t)), s.height * 0.5 - y)
            };
            thin(f, Point::new(at(0.0).x, s.height * 0.5), Point::new(at(1.0).x, s.height * 0.5), hair(0.14));
            for part in 0..6 {
                // Their ends cut square, or they'd show where they meet.
                let line = line_of((0..=24).map(|i| at((part as f32 + i as f32 / 24.0) / 6.0)));
                let k = 0.95 - part as f32 * 0.14;
                for (w, a) in [(14.0, 0.05), (8.0, 0.1), (2.0, 1.0)] {
                    f.stroke(&line, Stroke::default().with_width(w).with_color(alpha(c, a * k)));
                }
            }
        }
    }

    // ---- Space

    fn draw_space(&self, f: &mut Frame, s: Size, c: Color) {
        let [echo, room, _, swirl] = [0, 1, 2, 3].map(|i| self.dials[i].at);
        let mid = Point::new(s.width / 2.0, s.height * 0.5);
        // A room seen down its length: the more room, the further its end wall.
        let (w, h) = (s.width * 0.49, s.height * 0.48);
        let end = 0.8 - 0.66 * room;
        let wall = |k: f32| Path::rectangle(mid - Vector::new(w * k, h * k), Size::new(2.0 * w * k, 2.0 * h * k));
        let n = 4 + (room * 10.0) as i32;
        for i in 0..n {
            // Evenly spaced away from us.
            let k = 1.0 / (1.0 + i as f32 / n as f32 * (1.0 / end - 1.0));
            f.stroke(&wall(k), round(hair(0.09 + 0.12 * i as f32 / n as f32), 1.0));
        }
        for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            thin(f, mid + Vector::new(w * x, h * y), mid + Vector::new(w * x, h * y) * end, hair(0.16));
        }
        trace(f, &wall(end), c, 1.8, 0.9);
        // Each note is a ring let go in it, and comes back fainter, for as long as it
        // really does.
        let gap = self.echo;
        let ring = |f: &mut Frame, age: f32, strong: f32, first: bool| {
            let r = age * s.height * 0.46;
            let k = strong * (1.0 - age / 1.3).max(0.0);
            if k < 0.015 {
                return;
            }
            let p = line_of((0..=80).map(|i| {
                let t = TAU * i as f32 / 80.0;
                let wobble = 1.0 + swirl * 0.16 * (t * 5.0 + self.time * 3.0).sin();
                mid + Vector::new(t.cos() * 1.5, t.sin() * 0.8) * (r * wobble)
            }));
            trace(f, &p, if first { WHITE } else { c }, 1.4 + 1.6 * k, (k * 1.5).min(1.0));
        };
        let idle = [(60u8, self.time % 3.0, 0.1)];
        let notes = if self.notes.is_empty() { &idle[..] } else { &self.notes[..] };
        for (_, age, _) in notes {
            for k in 0..6 {
                let t = age - k as f32 * gap;
                if t > 0.0 {
                    ring(f, t, if k == 0 { 0.7 } else { echo * 0.9f32.powi(k) * 0.9 }, k == 0);
                }
            }
        }
        spark(f, mid, c, 5.0 + 5.0 * self.level(), 1.0);
        // Where it's held: across for echo, up for room.
        let p = Point::new(s.width * (0.01 + 0.98 * echo), s.height * (0.92 - 0.84 * room));
        dotted(f, Point::new(p.x, s.height * 0.97), p, hair(0.25));
        grip(f, p, c);
    }

    // ---- Blend

    fn draw_blend(&self, f: &mut Frame, s: Size, c: Color) {
        let place = |x: f32, y: f32| Point::new(s.width * (0.01 + 0.98 * x), s.height * (0.01 + 0.98 * y));
        let p = place(self.light.0, self.light.1);
        let (cols, rows) = (56, 18);
        for i in 0..=cols {
            for j in 0..=rows {
                let q = place(i as f32 / cols as f32, j as f32 / rows as f32);
                let d = q - p;
                let far = d.x.hypot(d.y) / s.height;
                // What's heard spreads out from the light.
                let k = ((far * 700.0) as usize).min(self.sound.len().saturating_sub(1));
                let live = self.sound.get(k).map_or(0.0, |v| v.abs()) * (1.0 - far).max(0.0);
                let near = (1.0 - far * 1.5).max(0.0);
                f.fill(
                    &Path::circle(q, 0.9 + 1.8 * near * near + 6.0 * live),
                    if near > 0.0 { alpha(mix(GREY, c, near * 1.6), 0.3 + 0.6 * near) } else { alpha(GREY, 0.3) },
                );
            }
        }
        for (i, w) in studio::shares(self.light).iter().enumerate() {
            let (x, y) = ((i % 2) as f32, (i / 2) as f32);
            let q = place(x, y);
            trace(f, &Path::line(p, q), c, 1.0 + 2.4 * w, 0.1 + 0.9 * w);
            spark(f, q, c, 3.0 + 3.0 * w, 0.25 + 0.75 * w);
            let by = Vector::new(16.0 - 32.0 * x, 18.0 - 36.0 * y);
            say(f, format!("{:.0}%", w * 100.0), q + by, WHITE, 13.0, 1 - 2 * x as i32);
        }
        spark(f, p, c, 8.0 + 5.0 * self.level(), 1.0);
        f.stroke(&Path::circle(p, 17.0), round(c, 1.6));
    }

    // ---- the DAW's own synths

    /// What rings, swaying as it does: every tone it has, each for as long as it lasts.
    fn draw_body(&self, f: &mut Frame, s: Size, c: Color) {
        let p: Vec<f32> = crate::bodies::specs().iter().map(|p| self.inst.at(&p.id, p.def)).collect();
        let mid = s.height * 0.5;
        let string = p[0].round() < 2.0;
        // The newest note, or as it'd be a moment after being struck.
        let note = self.notes.iter().min_by(|a, b| a.1.total_cmp(&b.1)).copied();
        let (key, age) = note.map_or((57, 0.06), |n| (n.0, n.1));
        let hz = 440.0 * 2f32.powf((key as f32 - 69.0) / 12.0);
        let at = self.dials[0].at * 0.48 + 0.02;
        let force = 0.35 + 0.65 * self.dials[1].at;
        let of: Vec<(f32, f32)> = (0..crate::bodies::TONES)
            .filter_map(|k| crate::bodies::tone(&p, hz, k))
            .map(|(f, loud, secs)| {
                // Its own turning is far too fast to see: slowed till it isn't.
                let sway = (TAU * (0.9 * f / hz) * (self.time + 0.13)).cos();
                (loud * 0.001f32.powf(age / secs.max(0.05)), sway)
            })
            .collect();
        let all = of.iter().map(|o| o.0).sum::<f32>().max(0.6);
        let shape = |x: f32, sway: bool| -> f32 {
            of.iter()
                .enumerate()
                .map(|(k, (loud, now))| {
                    let n = (k + 1) as f32;
                    // A string's held at its ends; a bar's free there.
                    let bend = if string { (PI * n * x).sin() } else { (PI * n * x).cos() };
                    let side = (PI * n * at).sin().signum();
                    loud * bend * side * if sway { *now } else { 1.0 }
                })
                .sum::<f32>()
                / all
        };
        let x = |t: f32| s.width * (0.03 + 0.94 * t);
        let high = s.height * 0.3 * force;
        let n = 180;
        let line = |k: f32, sway: bool| {
            line_of((0..=n).map(|i| {
                let t = i as f32 / n as f32;
                Point::new(x(t), mid - shape(t, sway) * high * k)
            }))
        };
        // As far as it goes each way, and where it is.
        for k in [1.0, 0.66, 0.33, -0.33, -0.66, -1.0] {
            f.stroke(&line(k, false), round(alpha(c, 0.13), 1.0));
        }
        let thick = if string { 2.2 } else { 7.0 };
        tube(f, &line(1.0, true), c, thick, 1.0);
        if string {
            for t in [0.0, 1.0] {
                thin(f, Point::new(x(t), mid - 26.0), Point::new(x(t), mid + 26.0), hair(0.5));
            }
        }
        // What strikes it: higher for harder.
        let y = s.height * (0.88 - 0.76 * self.dials[1].at);
        let hit = Point::new(x(at), y);
        dotted(f, hit, Point::new(hit.x, mid - shape(at, true) * high), hair(0.5));
        grip(f, hit, c);
        let says = if hit.y < 40.0 { hit + Vector::new(18.0, 0.0) } else { hit + Vector::new(18.0, -2.0) };
        say(f, "Strikes here", says, WHITE, 13.0, 1);
    }

    /// The four tones and who bends whom, over the wave they make.
    fn draw_tones(&self, f: &mut Frame, s: Size, c: Color) {
        let p: Vec<f32> = crate::fm::specs().iter().map(|p| self.inst.at(&p.id, p.def)).collect();
        let mid = s.height * 0.5;
        let (x0, x1) = (s.width * 0.02, s.width * 0.98);
        let high = s.height * 0.33 * (1.0 + 0.2 * self.level());
        let draw = |start: bool| {
            let w = crate::fm::turn(&p, 220, start);
            line_of((0..=440).map(move |i| Point::new(x0 + (x1 - x0) * i as f32 / 440.0, mid - w[i % 220] * high)))
        };
        thin(f, Point::new(x0, mid), Point::new(x1, mid), hair(0.14));
        // As a note starts, and as it settles.
        f.stroke(&draw(true), round(alpha(c, 0.35), 1.2));
        tube(f, &draw(false), c, 3.0, 1.0);
        let hold = Point::new(x0 + (x1 - x0) * self.dials[0].at, s.height * (0.9 - 0.8 * self.dials[1].at));
        grip(f, hold, c);
        let side = if hold.x > s.width * 0.8 { -1 } else { 1 };
        say(f, "More metal is up", hold + Vector::new(18.0 * side as f32, 0.0), WHITE, 13.0, side);
    }

    // ---- several recordings over the keys

    /// The recordings: several, or one that's all over the keys.
    fn on_the_keys(&self) -> Vec<Zone> {
        match &self.inst {
            Instrument::Sampler { sample: Some(r), .. } if !r.zones.is_empty() => r.zones.clone(),
            Instrument::Sampler { sample: Some(r), instrument, .. } => vec![Zone {
                path: r.path.clone(),
                name: instrument.clone(),
                note: r.note,
                lo: 0,
                hi: 127,
                soft: 0,
                hard: 127,
                loud: 0.0,
            }],
            _ => vec![],
        }
    }

    /// Where a key is across the picture, and how hard a note is up it.
    fn key_x(s: Size, k: f32) -> f32 {
        s.width * (0.01 + 0.98 * (k - KEYS.0) / (KEYS.1 - KEYS.0)).clamp(0.01, 0.99)
    }
    fn hard_y(s: Size, v: f32) -> f32 {
        let floor = s.height - PIANO;
        floor - (floor - 14.0) * v / 128.0 - 6.0
    }
    fn zone_box(s: Size, z: &Zone) -> Rectangle {
        let (x0, x1) = (Self::key_x(s, z.lo as f32), Self::key_x(s, z.hi as f32 + 1.0));
        let (y0, y1) = (Self::hard_y(s, z.hard as f32 + 1.0), Self::hard_y(s, z.soft as f32));
        Rectangle::new(Point::new(x0, y0), Size::new(x1 - x0, y1 - y0))
    }

    /// The side of a recording that's under the pointer.
    fn edge_at(&self, s: Size, p: Point) -> Option<(usize, Edge)> {
        let near = |a: f32, b: f32| (a - b).abs() < 7.0;
        let all = self.on_the_keys();
        let order = std::iter::once(self.zone).chain(0..all.len());
        for i in order.filter(|i| *i < all.len()) {
            let (z, b) = (&all[i], Self::zone_box(s, &all[i]));
            let (across, up) =
                (p.x > b.x - 7.0 && p.x < b.x + b.width + 7.0, p.y > b.y - 7.0 && p.y < b.y + b.height + 7.0);
            if up && near(p.x, b.x) && z.lo > 0 {
                return Some((i, Edge::Low));
            }
            if up && near(p.x, b.x + b.width) && z.hi < 127 {
                return Some((i, Edge::High));
            }
            if across && near(p.y, b.y) && z.hard < 127 {
                return Some((i, Edge::Hard));
            }
            if across && near(p.y, b.y + b.height) && z.soft > 0 {
                return Some((i, Edge::Soft));
            }
        }
        None
    }

    fn arrange_keys(&self, g: &mut Grip, event: &Event, b: Rectangle, cursor: Cursor) -> Option<Action<Message>> {
        let s = b.size();
        let ask = |z| Action::publish(Message::Zone(z)).and_capture();
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(Button::Left)) => {
                let p = cursor.position_in(b)?;
                if p.y > s.height - PIANO {
                    let k = KEYS.0 + (p.x / s.width - 0.01) / 0.98 * (KEYS.1 - KEYS.0);
                    return Some(Action::publish(Message::StudioKey(k.clamp(0.0, 127.0) as u8)).and_capture());
                }
                g.edge = self.edge_at(s, p);
                if g.edge.is_some() {
                    return Some(Action::request_redraw().and_capture());
                }
                let i = self.on_the_keys().iter().position(|z| Self::zone_box(s, z).contains(p))?;
                Some(ask(ZoneDo::Choose(i)))
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                let (i, edge) = g.edge?;
                let p = Point::new(position.x - b.x, position.y - b.y);
                let key = KEYS.0 + (p.x / s.width - 0.01) / 0.98 * (KEYS.1 - KEYS.0);
                let floor = s.height - PIANO;
                let hard = (floor - 6.0 - p.y) / (floor - 14.0) * 128.0;
                // A side is between two keys.
                let to = match edge {
                    Edge::Low => key.round(),
                    Edge::High => key.round() - 1.0,
                    Edge::Soft => hard.round(),
                    Edge::Hard => hard.round() - 1.0,
                };
                Some(ask(ZoneDo::Edge(i, edge, to.clamp(0.0, 127.0) as u8)))
            }
            Event::Mouse(mouse::Event::ButtonReleased(Button::Left)) => {
                g.edge.take()?;
                Some(Action::publish(Message::Released))
            }
            _ => None,
        }
    }

    fn draw_keys(&self, f: &mut Frame, s: Size, c: Color) {
        let all = self.on_the_keys();
        let sounding = |k: u8| self.notes.iter().any(|(n, age, held)| *n == k && *age < held + 0.15);
        for (i, z) in all.iter().enumerate() {
            let b = Self::zone_box(s, z);
            let on = i == self.zone.min(all.len() - 1);
            let lit = self.notes.iter().any(|(n, age, held)| (z.lo..=z.hi).contains(n) && *age < held + 0.15);
            let inside = Rectangle::new(
                b.position() + Vector::new(2.0, 2.0),
                Size::new((b.width - 4.0).max(1.0), (b.height - 4.0).max(1.0)),
            );
            f.fill_rectangle(
                inside.position(),
                inside.size(),
                alpha(
                    c,
                    if lit {
                        0.24
                    } else if on {
                        0.13
                    } else {
                        0.05
                    },
                ),
            );
            let edge = Path::rectangle(inside.position(), inside.size());
            if on {
                trace(f, &edge, c, 1.6, 1.0);
            } else {
                f.stroke(&edge, round(alpha(c, 0.45), 1.0));
            }
            // Its name, as much as there's room for.
            let room = ((b.width - 18.0) / 7.6).max(0.0) as usize;
            if room >= 3 && b.height > 26.0 {
                let name: String = z.name.chars().take(room).collect();
                say(f, name, Point::new(b.x + 12.0, b.y + 18.0), if on { WHITE } else { GREY }, 14.0, 1);
            }
            // The key it's truest on.
            let r = Point::new(Self::key_x(s, z.note.round() + 0.5), b.y + b.height - 12.0);
            if b.width > 16.0 && b.height > 40.0 {
                spark(f, r, if on { WHITE } else { c }, 3.0, if on { 1.0 } else { 0.5 });
                if on && b.width > 60.0 {
                    let side = if r.x > b.x + b.width - 50.0 { -1 } else { 1 };
                    let name = super::roll::key_name(z.note.round().clamp(0.0, 127.0) as u8);
                    say(f, name, r + Vector::new(10.0 * side as f32, 0.0), WHITE, 13.0, side);
                }
            }
        }
        // The keyboard they're over.
        let (top, tall) = (s.height - PIANO + 4.0, PIANO - 6.0);
        for black in [false, true] {
            for k in KEYS.0 as u8..KEYS.1 as u8 {
                if matches!(k % 12, 1 | 3 | 6 | 8 | 10) != black {
                    continue;
                }
                let (x0, x1) = (Self::key_x(s, k as f32), Self::key_x(s, k as f32 + 1.0));
                let at = Point::new(x0 + 0.5, top);
                let size = Size::new((x1 - x0 - 1.0).max(1.0), if black { tall * 0.62 } else { tall });
                let color = match (sounding(k), black) {
                    (true, _) => c,
                    (_, true) => hair(0.07),
                    _ => hair(0.3),
                };
                f.fill_rectangle(at, size, color);
                if k % 12 == 0 {
                    let name = super::roll::key_name(k);
                    say(
                        f,
                        name,
                        Point::new((x0 + x1) / 2.0, top + tall - 9.0),
                        if sounding(k) { NIGHT } else { WHITE },
                        11.0,
                        0,
                    );
                }
            }
        }
        if all.iter().any(|z| z.soft > 0) {
            say(f, "Played hard", Point::new(s.width * 0.98, 32.0), GREY, 12.0, -1);
            say(f, "Played softly", Point::new(s.width * 0.98, s.height - PIANO - 22.0), GREY, 12.0, -1);
        }
        if all.len() == 1 {
            let at = Point::new(s.width * 0.5, (s.height - PIANO) * 0.5);
            say(f, "Drop more sound files here, or record one. Each will find its own keys", at, GREY, 15.0, 0);
        }
    }

    // ---- a recording

    /// Whether the wave's a recording, drawn from its start to its end.
    fn lying(&self) -> bool {
        matches!(recorded::from(&self.inst, self.part), recorded::From::Whole | recorded::From::Grains)
    }

    /// A recording a wave's made from: where it starts and goes round, or where the pieces come from.
    fn draw_wave_recording(&self, f: &mut Frame, s: Size, c: Color) {
        let all: Vec<f32> = self.lines.iter().flatten().copied().collect();
        if all.is_empty() {
            let says = match self.inst.sample(self.part) {
                None => "It needs a recording. Choose one above, or press Into the synth beside a sound in Browse",
                Some(_) => "Its recording couldn't be found",
            };
            return say(f, says, Point::new(s.width * 0.5, s.height * 0.5), GREY, 14.0, 0);
        }
        let at = |what: &str| studio::at(&self.inst, &studio::osc(self.part, what));
        let cloud = recorded::from(&self.inst, self.part) == recorded::From::Grains;
        let round = !cloud && at("loop") > 0.5;
        let (from, to) = (at("loop_start").min(at("loop_end")), at("loop_start").max(at("loop_end")));
        let place = self.heard.unwrap_or(self.dials[0].at);
        // How far either side of its place a piece may come from.
        let wide = if cloud { 0.01 + at("blend") * 0.25 } else { 0.0 };
        let (mid, high) = (s.height * 0.5, s.height * 0.36 * (1.0 + 0.1 * self.level()));
        let x = |t: f32| s.width * (0.01 + 0.98 * t);
        let bars = ((s.width * 0.98 / 5.0) as usize).clamp(1, all.len());
        thin(f, Point::new(x(0.0), mid), Point::new(x(1.0), mid), hair(0.16));
        for i in 0..bars {
            let t = i as f32 / bars as f32;
            let part = &all[i * all.len() / bars..((i + 1) * all.len() / bars).max(i * all.len() / bars + 1)];
            let h = (part.iter().fold(0f32, |m, v| m.max(*v)) * high).max(0.8);
            let used = match cloud {
                true => (-((t - place) / wide).powi(2)).exp(),
                false if t < self.dials[0].at && !(round && t >= from) => 0.0,
                false if round && t > to => 0.0,
                false => 1.0,
            };
            f.fill_rectangle(
                Point::new(x(t) - 2.0, mid - h - 3.0),
                Size::new(6.0, h * 2.0 + 6.0),
                alpha(c, 0.09 * used),
            );
            let color = if used < 0.05 { alpha(GREY, 0.35) } else { alpha(c, 0.35 + 0.55 * used) };
            f.fill_rectangle(Point::new(x(t), mid - h), Size::new(2.0, h * 2.0), color);
        }
        if round {
            for t in [from, to] {
                thin(f, Point::new(x(t), mid - high * 1.05), Point::new(x(t), mid + high * 1.05), c);
            }
            thin(f, Point::new(x(from), mid + high * 1.05), Point::new(x(to), mid + high * 1.05), c);
        }
        if let Some((lo, hi)) = self.reach.filter(|_| cloud) {
            let y = mid + high * 1.12;
            trace(f, &Path::line(Point::new(x(lo), y), Point::new(x(hi), y)), c, 1.6, 0.55);
            spark(f, Point::new(x(place), y), c, 5.0, 1.0);
        }
        if cloud {
            // The pieces: more of them the bigger the crowd, longer the bigger the grain.
            let n = (4.0 + self.dials[2].at * 40.0) as usize;
            let long = 4.0 + self.dials[1].at * 60.0;
            for k in 0..n {
                let any = |by: f32| ((k as f32 * by + 4.1).sin() * 43758.547).rem_euclid(1.0);
                let life = (self.time * (0.6 + any(3.7)) + any(9.1)).rem_euclid(1.0);
                let p = Point::new(x((place + (any(12.9) * 2.0 - 1.0) * wide).clamp(0.0, 1.0)), 0.0);
                let y = mid + (any(5.3) * 2.0 - 1.0) * high * 0.9;
                let lit = (PI * life).sin();
                let line = Path::line(Point::new(p.x - long / 2.0, y), Point::new(p.x + long / 2.0, y));
                f.stroke(&line, super::neon::round(alpha(mix(c, WHITE, 0.5), lit), 2.0));
            }
        }
        let start = x(self.dials[0].at);
        let y = if cloud { s.height * (0.9 - 0.8 * self.dials[1].at) } else { mid - high * 1.15 };
        thin(f, Point::new(start, mid - high * 1.15), Point::new(start, mid + high * 1.15), WHITE);
        grip(f, Point::new(start, y), c);
    }

    fn draw_recording(&self, f: &mut Frame, s: Size, c: Color) {
        let all: Vec<f32> = self.lines.iter().flatten().copied().collect();
        if all.is_empty() {
            say(f, "Its recording couldn't be found", Point::new(s.width * 0.5, s.height * 0.5), GREY, 14.0, 0);
            return;
        }
        let (mid, high) = (s.height * 0.5, s.height * 0.36);
        let chops = studio::chops(&self.inst);
        let start = if chops.is_empty() { self.dials[0].at } else { 0.0 };
        let x = |t: f32| s.width * (0.01 + 0.98 * t);
        let secs = match &self.inst {
            Instrument::Sampler { sample: Some(r), .. } => {
                crate::mine::recording(&r.path, 48000.0).map_or(2.0, |a| a.frames as f32 / 48000.0)
            }
            _ => 2.0,
        };
        let root = match &self.inst {
            Instrument::Sampler { sample: Some(r), .. } => r.note,
            _ => 57.0,
        };
        // How brightly each part of it's lit: the pieces that are sounding, most.
        let piece = |i: usize| {
            let end = chops.get(i + 1).copied().unwrap_or(secs);
            let key = crate::mine::FIRST + i as u8;
            let ago = self.notes.iter().filter(|n| n.0 == key).map(|n| n.1).fold(99.0f32, f32::min);
            (chops[i], end, (ago < end - chops[i]).then_some(ago))
        };
        let pieces: Vec<_> = (0..chops.len()).map(piece).collect();
        for (a, b, on) in &pieces {
            if on.is_some() {
                f.fill_rectangle(
                    Point::new(x(a / secs), mid - high * 1.15),
                    Size::new((x(b / secs) - x(a / secs)).max(1.0), high * 2.3),
                    alpha(c, 0.13),
                );
            }
        }
        let bars = ((s.width * 0.98 / 5.0) as usize).clamp(1, all.len());
        thin(f, Point::new(x(0.0), mid), Point::new(x(1.0), mid), hair(0.16));
        for i in 0..bars {
            let t = i as f32 / bars as f32;
            let part = &all[i * all.len() / bars..((i + 1) * all.len() / bars).max(i * all.len() / bars + 1)];
            let h = (part.iter().fold(0f32, |m, v| m.max(*v)) * high).max(0.8);
            let lit = pieces.iter().any(|(a, b, on)| on.is_some() && (*a..*b).contains(&(t * secs)));
            let color = match (t < start, lit) {
                (true, _) => alpha(GREY, 0.35),
                (_, true) => mix(c, WHITE, 0.6),
                _ => alpha(c, if chops.is_empty() { 0.9 } else { 0.62 }),
            };
            if t >= start {
                f.fill_rectangle(Point::new(x(t) - 2.0, mid - h - 3.0), Size::new(6.0, h * 2.0 + 6.0), alpha(c, 0.09));
            }
            f.fill_rectangle(Point::new(x(t), mid - h), Size::new(2.0, h * 2.0), color);
        }
        for (i, (a, _, on)) in pieces.iter().enumerate() {
            let at = Point::new(x(a / secs), mid - high * 1.15);
            thin(f, at, Point::new(at.x, mid + high * 1.15), if on.is_some() { c } else { hair(0.4) });
            // The key that plays it, while the keys start there.
            let name = match super::piano::LETTERS.get(i) {
                Some(l) if self.letters => l.1.to_string(),
                _ => format!("{}", i + 1),
            };
            say(f, name, at + Vector::new(9.0, 9.0), if on.is_some() { WHITE } else { GREY }, 14.0, 1);
            if let Some(ago) = on {
                let h = x((a + ago) / secs);
                let p = Path::line(Point::new(h, mid - high), Point::new(h, mid + high));
                trace(f, &p, WHITE, 1.6, 1.0);
            }
        }
        if !pieces.is_empty() {
            return;
        }
        // Where each note is in it.
        for (key, age, held) in &self.notes {
            let t = start + age.min(held + 0.2) * 2f32.powf((*key as f32 - root) / 12.0) / secs;
            if t < 1.0 && *age < held + 0.2 {
                trace(f, &Path::line(Point::new(x(t), mid - high), Point::new(x(t), mid + high)), WHITE, 1.6, 0.9);
            }
        }
        let top = Point::new(x(start), mid - high * 1.15);
        thin(f, top, Point::new(top.x, mid + high * 1.15), WHITE);
        say(f, "Starts here", top + Vector::new(18.0, 0.0), WHITE, 13.0, 1);
        grip(f, top, c);
    }

    /// A sample coming in.
    fn draw_taking(&self, f: &mut Frame, s: Size) {
        let Some((so_far, tapped)) = &self.taking else { return };
        let mid = Point::new(s.width / 2.0, s.height * 0.46);
        let last = so_far.last().copied().unwrap_or(0.0).min(1.0);
        thin(f, Point::new(s.width * 0.03, mid.y), Point::new(s.width * 0.97, mid.y), alpha(RED, 0.35));
        // The newest in the middle, going off to both sides.
        let w = s.width * 0.47 / 160.0;
        for (i, v) in so_far.iter().rev().enumerate() {
            let h = (v.powf(0.7) * s.height * 0.38).max(0.8);
            let fade = 1.0 - i as f32 / 165.0;
            for side in [-1.0, 1.0] {
                let x = mid.x + side * i as f32 * w;
                let (at, tall) = (Point::new(x - 3.0, mid.y - h - 3.0), Size::new(6.0, h * 2.0 + 6.0));
                f.fill_rectangle(at, tall, alpha(RED, 0.12 * fade));
                f.fill_rectangle(
                    Point::new(x - 1.0, mid.y - h),
                    Size::new(2.0, h * 2.0),
                    alpha(mix(RED, WHITE, 0.25), fade),
                );
            }
        }
        tube(f, &Path::circle(mid, s.height * (0.1 + 0.07 * last)), RED, 2.6, 1.0);
        let says = match (so_far.is_empty(), tapped) {
            (true, _) => "Getting the microphone",
            (_, true) => "Listening. Tap the button to stop",
            _ => "Listening. Let go when you're done",
        };
        say(f, says, Point::new(mid.x, s.height * 0.93), WHITE, 16.0, 0);
    }

    // ---- the Player

    fn draw_player(&self, f: &mut Frame, s: Size, c: Color) {
        let p = &self.player;
        // How long ago each key was last played.
        let ago = |key: u8| self.notes.iter().filter(|n| n.0 == key).map(|n| n.1).fold(9.0f32, f32::min);
        let name = |key: u8| match &self.inst {
            Instrument::Kit { .. } => {
                crate::instrument::kit_pads().iter().find(|p| p.0 == key).map(|p| p.1.clone()).unwrap_or_default()
            }
            _ => super::roll::key_name(key),
        };
        let across = |k: usize, n: usize| s.width * (0.01 + 0.98 * (k as f32 + 0.5) / n as f32);
        let oval = |at: Point, r: f32, flat: f32| {
            line_of((0..=48).map(move |i| {
                let t = TAU * i as f32 / 48.0;
                at + Vector::new(t.cos() * r, t.sin() * r * flat)
            }))
        };
        // Rings going out from where a note's just been.
        let rings = |f: &mut Frame, at: Point, t: f32, flat: f32| {
            for late in [0.0, 0.13, 0.26] {
                let t = t - late;
                if (0.0..0.9).contains(&t) {
                    trace(f, &oval(at, 9.0 + t * 80.0, flat), c, 1.5, (1.0 - t / 0.9).powi(2));
                }
            }
        };
        match p.toy {
            Toy::Dots => {
                let pace = 1.0 / [1.0, 2.0, 3.0, 4.0, 6.0, 8.0][(p.dials[0][1] * 5.0).round() as usize % 6];
                let now = (self.beat / pace).floor().max(0.0) as usize % p.steps();
                let running = !self.notes.is_empty();
                for step in 0..p.steps() {
                    let here = running && step == now;
                    if here {
                        let (a, b) = (self.dot(s, step, ROWS - 1).0, self.dot(s, step, 0).0);
                        trace(f, &Path::line(a - Vector::new(0.0, 16.0), b + Vector::new(0.0, 16.0)), c, 1.2, 0.6);
                    }
                    for row in 0..ROWS {
                        let (at, r) = self.dot(s, step, row);
                        if p.dots[step] >> row & 1 == 1 {
                            let hit = if here { (-ago(p.keys[row]) * 6.0).exp() } else { 0.0 };
                            f.fill(&Path::circle(at, r * 0.82), NIGHT);
                            f.fill(&Path::circle(at, r * 0.82), alpha(c, 0.16 + 0.3 * hit));
                            trace(f, &Path::circle(at, r * 0.82), c, 1.6, 0.9);
                            if hit > 0.05 {
                                spark(f, at, c, r * 0.5, hit);
                            }
                        } else {
                            f.fill(&Path::circle(at, 1.8), if here { WHITE } else { alpha(GREY, 0.5) });
                        }
                    }
                }
            }
            Toy::Planets => {
                let mid = Point::new(s.width / 2.0, s.height * 0.53);
                let n = p.count();
                let flat = (s.height * 0.44) / (s.width * 0.47);
                let far = |k: usize| s.width * 0.47 * (0.2 + 0.8 * (k + 1) as f32 / n as f32);
                let at = |r: f32, t: f32| mid + Vector::new((TAU * t).sin() * r, -(TAU * t).cos() * r * flat);
                for k in 0..n {
                    f.stroke(&line_of((0..=120).map(|i| at(far(k), i as f32 / 120.0))), round(hair(0.16), 1.0));
                }
                f.fill(&Path::circle(mid, 2.0), hair(0.6));
                // They ring as they cross the line.
                thin(f, mid - Vector::new(0.0, 12.0), at(far(n - 1), 0.0) - Vector::new(0.0, 14.0), hair(0.5));
                for k in 0..n {
                    let (r, phase) = (far(k), (self.beat / p.year(k)).fract() as f32);
                    let since = phase * p.year(k) as f32;
                    rings(f, at(r, 0.0), since * 0.7, 0.4);
                    // The way it's come.
                    let long = 0.17;
                    for j in 0..22 {
                        let (a, b) = (j as f32 / 22.0, (j + 1) as f32 / 22.0);
                        let line = line_of((0..=3).map(|i| at(r, phase - long * (1.0 - a - (b - a) * i as f32 / 3.0))));
                        let k = a * a;
                        f.stroke(&line, Stroke::default().with_width(1.0 + 2.0 * k).with_color(alpha(c, k)));
                    }
                    let hit = (-since * 2.5).exp();
                    spark(f, at(r, phase), c, 4.4 + 3.0 * hit, 1.0);
                    let color = if hit > 0.2 { c } else { GREY };
                    say(f, name(p.plays(k)), at(r, 0.0) + Vector::new(14.0, -11.0), color, 12.0, 1);
                }
            }
            Toy::Balls => {
                let n = p.count();
                let (floor, high) = (s.height * 0.86, s.height * 0.76);
                thin(f, Point::new(s.width * 0.01, floor), Point::new(s.width * 0.99, floor), hair(0.3));
                for k in 0..n {
                    let x = across(k, n);
                    let (h, bounced) = p.height(k, self.beat);
                    let first = p.keys.iter().position(|q| *q == p.plays(k)).unwrap_or(0);
                    let key = p.keys[(first + bounced.saturating_sub(1)) % ROWS];
                    let y = |h: f32| floor - 6.0 - h * high;
                    dotted(f, Point::new(x, floor), Point::new(x, y(1.0)), hair(0.18));
                    thin(f, Point::new(x - 9.0, y(1.0)), Point::new(x + 9.0, y(1.0)), hair(0.5));
                    if bounced > 0 {
                        rings(f, Point::new(x, floor), ago(key), 0.25);
                    }
                    // Where it's been
                    let back = p.falling(k, self.beat).min(0.36);
                    for j in 0..12 {
                        let at = |j: usize| Point::new(x, y(p.height(k, self.beat - back * j as f64 / 12.0).0));
                        let k = (1.0 - j as f32 / 12.0).powi(2);
                        f.stroke(&Path::line(at(j), at(j + 1)), round(alpha(c, 0.75 * k), 1.0 + 2.0 * k));
                    }
                    spark(f, Point::new(x, y(h)), c, 5.4, 1.0);
                    let lit = bounced > 0 && ago(key) < 0.3;
                    say(f, name(key), Point::new(x, floor + 20.0), if lit { c } else { GREY }, 12.0, 0);
                }
            }
            Toy::Rain => {
                let (floor, top) = (s.height * 0.84, s.height * 0.03);
                for (row, key) in p.keys.iter().enumerate() {
                    let at = Point::new(across(row, ROWS), floor);
                    let a = ago(*key);
                    f.stroke(&oval(at, 34.0, 0.26), round(hair(0.2), 1.0));
                    rings(f, at, a, 0.26);
                    if a < 0.35 {
                        spark(f, at, c, 4.0, 1.0 - a / 0.35);
                    }
                    say(f, name(*key), at + Vector::new(0.0, 26.0), if a < 0.3 { c } else { GREY }, 12.0, 0);
                }
                // And the drops that are on their way.
                const FALLS: f64 = 1.5;
                p.each(self.beat, self.beat + FALLS, |key, start, _, vel| {
                    let row = p.keys.iter().position(|k| *k == key).unwrap_or(0);
                    let t = 1.0 - ((start - self.beat) / FALLS) as f32;
                    let at = Point::new(across(row, ROWS), top + (floor - top) * t * t);
                    let long = 20.0 + 90.0 * t;
                    for j in 0..10 {
                        let (a, b) = (j as f32 / 10.0, (j + 1) as f32 / 10.0);
                        let line = Path::line(at - Vector::new(0.0, long * a), at - Vector::new(0.0, long * b));
                        f.stroke(
                            &line,
                            Stroke::default().with_width(2.0).with_color(alpha(c, 0.9 * (1.0 - a).powi(2))),
                        );
                    }
                    spark(f, at, c, 2.2 + 2.0 * vel, 1.0);
                });
            }
            Toy::Pendulums => {
                let n = p.count();
                let pivot = Point::new(s.width / 2.0, s.height * 0.04);
                thin(f, pivot, Point::new(pivot.x, s.height * 0.99), hair(0.3));
                for k in 0..n {
                    // The slower, the longer.
                    let long = s.height * (0.92 - 0.62 * k as f32 / n.max(2) as f32);
                    let turn = (self.beat / p.swing(k)).fract() as f32;
                    let at = |a: f32| pivot + Vector::new(a.sin() * long, a.cos() * long);
                    let swung = |turn: f32| 1.05 * (TAU * turn).cos();
                    f.stroke(&line_of((0..=40).map(|i| at(1.05 * (i as f32 / 20.0 - 1.0)))), round(hair(0.1), 1.0));
                    let q = at(swung(turn));
                    f.stroke(&Path::line(pivot, q), round(alpha(c, 0.4), 1.0));
                    for j in 0..12 {
                        let (a, b) = (turn - j as f32 * 0.008, turn - (j + 1) as f32 * 0.008);
                        let k = (1.0 - j as f32 / 12.0).powi(2);
                        f.stroke(&Path::line(at(swung(a)), at(swung(b))), round(alpha(c, k), 1.0 + 2.0 * k));
                    }
                    // How lately it passed the middle.
                    let since = (turn - 0.25).rem_euclid(0.5) * p.swing(k) as f32;
                    rings(f, at(0.0), since * 0.7, 0.4);
                    let hit = (-since * 3.0).exp();
                    spark(f, q, c, 5.0 + 3.0 * hit, 1.0);
                    let color = if hit > 0.2 { c } else { GREY };
                    say(f, name(p.plays(k)), at(0.0) + Vector::new(14.0, -13.0), color, 12.0, 1);
                }
                f.fill(&Path::circle(pivot, 3.5), WHITE);
            }
            Toy::Frog => {
                let floor = s.height * 0.82;
                let at = |row: usize| Point::new(across(row, ROWS), floor);
                thin(f, Point::new(s.width * 0.01, floor), Point::new(s.width * 0.99, floor), hair(0.16));
                for (row, key) in p.keys.iter().enumerate() {
                    let a = ago(*key);
                    rings(f, at(row), a, 0.26);
                    f.fill(&Path::circle(at(row), 6.0), NIGHT);
                    f.stroke(&Path::circle(at(row), 6.0), round(if a < 0.4 { c } else { hair(0.5) }, 1.4));
                    say(f, name(*key), at(row) + Vector::new(0.0, 26.0), if a < 0.3 { c } else { GREY }, 12.0, 0);
                }
                // From one to the next, in the last part of each step.
                let step = self.beat / p.hop();
                let n = step.floor() as i64;
                let t = ((step.fract() as f32 - 0.35) / 0.65).clamp(0.0, 1.0);
                let leap = |n: i64, t: f32| {
                    let (a, b) = (at(p.pad(n)), at(p.pad(n + 1)));
                    let far = (b.x - a.x).abs();
                    let up = (s.height * 0.14 + far * 0.55).min(s.height * 0.74);
                    Point::new(a.x + (b.x - a.x) * t, floor - 4.0 * t * (1.0 - t) * up)
                };
                // The way it's come, fading.
                for k in (1..=6).rev() {
                    let line = line_of((0..=40).map(|i| leap(n - k, i as f32 / 40.0)));
                    trace(f, &line, c, 1.3, 0.5 * (1.0 - (k as f32 - 1.0 + t) / 6.5).max(0.0).powf(1.5));
                }
                if t > 0.0 {
                    tube(f, &line_of((0..=40).map(|i| leap(n, t * i as f32 / 40.0))), c, 2.0, 0.9);
                }
                spark(f, leap(n, t), c, 6.5, 1.0);
            }
        }
    }

    // ---- the tape

    fn draw_tape(&self, f: &mut Frame, s: Size, c: Color) {
        let Some(t) = &self.tape else { return };
        let at = (t.position() / t.frames as f64) as f32;
        let (top, lane) = self.lanes(s);
        let mid = s.width / 2.0;
        let on = t.onto.is_some();
        // The reels: one empties as the other fills.
        let r = s.height * 0.155;
        let turn = at * TAU * 3.0;
        let (left, right) = (Point::new(s.width * 0.22, s.height * 0.19), Point::new(s.width * 0.78, s.height * 0.19));
        let head = Point::new(mid, s.height * 0.35);
        for (o, full) in [(left, 1.0 - at), (right, at)] {
            let wound = r * (0.42 + 0.5 * full);
            let mut q = r * 0.42;
            while q < wound {
                f.stroke(&Path::circle(o, q), round(alpha(c, 0.3), 1.0));
                q += 4.0;
            }
            f.stroke(&Path::circle(o, r), round(hair(0.3), 1.0));
            trace(f, &Path::circle(o, wound), c, 1.8, 0.95);
            for k in 0..3 {
                let a = turn + TAU * k as f32 / 3.0;
                let v = Vector::new(a.cos(), a.sin());
                f.stroke(&Path::line(o + v * (r * 0.1), o + v * (r * 0.34)), round(WHITE, 2.0));
            }
        }
        let (l, w) = (r * (0.42 + 0.5 * (1.0 - at)), r * (0.42 + 0.5 * at));
        let path = [
            left + Vector::new(0.0, l),
            Point::new(s.width * 0.36, head.y),
            head,
            Point::new(s.width * 0.64, head.y),
            right + Vector::new(0.0, w),
        ];
        trace(f, &line_of(path.into_iter()), c, 1.6, 0.9);
        // The layers, going by under the head.
        let n = 240;
        let w = s.width * 0.98;
        for (k, l) in t.layers.iter().enumerate() {
            let y = top + lane * (k as f32 + 0.5);
            thin(
                f,
                Point::new(s.width * 0.01, y),
                Point::new(s.width * 0.99, y),
                hair(if l.is_some() { 0.16 } else { 0.07 }),
            );
            let Some(l) = l else { continue };
            let color = if t.onto == Some(k) { mix(RED, WHITE, 0.15) } else { c };
            let bright = if t.on[k] { 1.0 } else { 0.22 };
            // As tall as there's room for: a quiet layer's still one to see.
            let shape = l.outline(n);
            let most = shape.iter().fold(0.05f32, |m, v| m.max(*v));
            for (i, v) in shape.into_iter().map(|v| v / most).enumerate() {
                // Each part of it, from the head.
                let from = (i as f32 / n as f32 - at + 1.5).fract() - 0.5;
                let h = (v.powf(0.7) * lane * 0.42).max(0.8);
                let x = mid + from * w;
                // Brightest as it passes.
                let near = (-(from * 16.0).powi(2)).exp();
                f.fill_rectangle(
                    Point::new(x - 2.0, y - h - 2.0),
                    Size::new(6.0, h * 2.0 + 4.0),
                    alpha(color, 0.1 * bright),
                );
                f.fill_rectangle(
                    Point::new(x, y - h),
                    Size::new(2.0, h * 2.0),
                    alpha(mix(color, WHITE, near * 0.7), bright * (0.65 + 0.35 * near)),
                );
            }
            // Where it begins and ends.
            let x = mid + ((1.5 - at).fract() - 0.5) * w;
            thin(f, Point::new(x, y - lane * 0.42), Point::new(x, y + lane * 0.42), hair(0.5));
        }
        if t.empty() {
            say(f, "Press Record a layer, then play", Point::new(mid, top + lane * 3.0 - 14.0), WHITE, 15.0, 0);
        } else {
            let p = Path::line(head, Point::new(mid, top + lane * LAYERS as f32));
            trace(f, &p, if on { RED } else { WHITE }, 1.6, 0.9);
        }
        spark(f, head, if on { RED } else { c }, 5.0, 1.0);
    }

    // ---- a drum

    fn draw_hit(&self, f: &mut Frame, s: Size, c: Color) {
        let [pitch, ring, body, snap] = [0, 1, 2, 3].map(|i| self.dials[i].at);
        let key = crate::instrument::kit_pads().get(self.pad).map_or(36, |p| p.0);
        let age = self.notes.iter().filter(|n| n.0 == key).map(|n| n.1).fold(9.0, f32::min);
        // A lower drum is a bigger one.
        let r = (s.height * (0.5 - 0.24 * pitch)).min(s.width * 0.3);
        let mid = Point::new(s.width / 2.0, s.height * 0.4);
        let lasts = 0.08 + ring * 1.4;
        let shake = (-age / lasts * 2.5).exp();
        let oval = |r: f32, dy: f32| {
            line_of((0..=90).map(move |i| {
                let t = TAU * i as f32 / 90.0;
                mid + Vector::new(t.cos() * r * 1.5, t.sin() * r * 0.5 + dy)
            }))
        };
        // Its shell, as deep as it has body.
        let deep = s.height * (0.08 + 0.3 * body);
        let under = |dy: f32| {
            line_of((0..=45).map(move |i| {
                let t = PI * i as f32 / 45.0;
                mid + Vector::new(t.cos() * r * 1.5, t.sin() * r * 0.5 + dy)
            }))
        };
        for k in 1..=4 {
            f.stroke(&under(deep * k as f32 / 4.0), round(hair(if k == 4 { 0.42 } else { 0.12 }), 1.0));
        }
        for side in [-1.5, 1.5] {
            let p = mid + Vector::new(side * r, 0.0);
            thin(f, p, p + Vector::new(0.0, deep), hair(0.42));
        }
        // The skin, in rings that ripple when it's hit; the more it rings, the more of them.
        let n = 2 + (ring * 6.0) as i32;
        for k in 1..=n {
            let q = k as f32 / (n + 1) as f32;
            let dy = shake * s.height * 0.1 * (q * PI * 2.0 - age * 40.0).cos() * (1.0 - q);
            trace(f, &oval(r * q, dy), c, 1.2 + shake, 0.3 + 0.7 * shake);
        }
        tube(f, &oval(r, 0.0), c, 3.2, 1.0);
        // The stick's snap
        if snap > 0.02 {
            for k in 0..16 {
                let t = TAU * k as f32 / 16.0 + 0.2;
                let near = r * (0.1 + 0.5 * (1.0 - shake));
                let far = near + snap * r * (0.12 + 0.35 * shake);
                let at = |q: f32| mid + Vector::new(t.cos() * q * 1.5, t.sin() * q * 0.5);
                f.stroke(&Path::line(at(near), at(far)), round(alpha(WHITE, 0.25 + 0.75 * shake), 1.4));
            }
        }
        if shake > 0.05 {
            spark(f, mid, c, 7.0, shake);
        }
        let name = crate::instrument::kit_pads().get(self.pad).map_or("", |p| p.1.as_str());
        say(f, name, Point::new(mid.x, s.height * 0.95), WHITE, 18.0, 0);
    }
}

/// Something in a picture that's been taken hold of.
#[derive(Default)]
pub(super) struct Grip {
    /// Which part of it (Shape's), if anything's held.
    part: Option<usize>,
    /// Whether the grid's being filled in or cleared, and the last dot done.
    dots: Option<(bool, (usize, usize))>,
    /// The tape: where the pointer last was, when, and how far it's come.
    tape: Option<(f32, Instant, f32)>,
    /// A side of one of the recordings on the keys.
    edge: Option<(usize, Edge)>,
}

impl Picture {
    fn grid(&self, g: &mut Grip, event: &Event, bounds: Rectangle, cursor: Cursor) -> Option<Action<Message>> {
        let dot = |p: Point| self.dot_at(bounds.size(), p);
        let set = |(step, row): (usize, usize), on| Action::publish(Message::StudioDot(step, row, on)).and_capture();
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(Button::Left)) => {
                let at = dot(cursor.position_in(bounds)?)?;
                let on = self.player.dots[at.0] >> at.1 & 1 == 0;
                g.dots = Some((on, at));
                Some(set(at, on))
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                let (on, last) = g.dots?;
                let at = dot(Point::new(position.x - bounds.x, position.y - bounds.y))?;
                if at == last {
                    return None;
                }
                g.dots = Some((on, at));
                Some(set(at, on))
            }
            Event::Mouse(mouse::Event::ButtonReleased(Button::Left)) => {
                g.dots.take()?;
                Some(Action::request_redraw())
            }
            _ => None,
        }
    }

    /// A press on a chopped recording: that piece is heard.
    fn piece(&self, event: &Event, bounds: Rectangle, cursor: Cursor) -> Option<Action<Message>> {
        let Event::Mouse(mouse::Event::ButtonPressed(Button::Left)) = event else { return None };
        let p = cursor.position_in(bounds)?;
        let Instrument::Sampler { sample: Some(r), .. } = &self.inst else { return None };
        let secs = crate::mine::recording(&r.path, 48000.0).ok()?.frames as f32 / 48000.0;
        let t = ((p.x / bounds.width - 0.01) / 0.98).clamp(0.0, 1.0) * secs;
        let i = r.chops.iter().rposition(|c| *c <= t).unwrap_or(0);
        Some(Action::publish(Message::StudioPiece(i)).and_capture())
    }

    /// The tape turned by hand; a press that doesn't move it hushes a layer.
    fn reel(&self, g: &mut Grip, event: &Event, bounds: Rectangle, cursor: Cursor) -> Option<Action<Message>> {
        let t = self.tape.as_ref()?;
        let ask = |d| Action::publish(Message::StudioTape(d)).and_capture();
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(Button::Left)) => {
                let p = cursor.position_in(bounds)?;
                g.tape = Some((p.x, Instant::now(), 0.0));
                Some(ask(TapeDo::Spin(Some(0.0))))
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                let (x, when, far) = g.tape?;
                let now = position.x - bounds.x;
                let dt = when.elapsed().as_secs_f32().max(0.004);
                let frames = (x - now) / (bounds.width * 0.98) * t.frames as f32;
                g.tape = Some((now, Instant::now(), far + (now - x).abs()));
                Some(ask(TapeDo::Spin(Some((frames / dt / self.rate as f32).clamp(-6.0, 6.0)))))
            }
            Event::Mouse(mouse::Event::ButtonReleased(Button::Left)) => {
                let (_, _, far) = g.tape.take()?;
                let (top, lane) = self.lanes(bounds.size());
                let layer =
                    cursor.position_in(bounds).map(|p| (p.y - top) / lane).filter(|y| *y >= 0.0).map(|y| y as usize);
                match layer.filter(|k| far < 4.0 && t.layers.get(*k).is_some_and(|l| l.is_some())) {
                    Some(k) => Some(ask(TapeDo::Mute(k))),
                    None => Some(ask(TapeDo::Spin(None))),
                }
            }
            _ => None,
        }
    }
}

impl canvas::Program<Message> for Picture {
    type State = Grip;

    fn update(&self, g: &mut Grip, event: &Event, bounds: Rectangle, cursor: Cursor) -> Option<Action<Message>> {
        if self.taking.is_some() {
            return None;
        }
        match self.page {
            Page::Player if self.player.toy == Toy::Dots => return self.grid(g, event, bounds, cursor),
            Page::Tape => return self.reel(g, event, bounds, cursor),
            Page::Keys => return self.arrange_keys(g, event, bounds, cursor),
            Page::Recording if !studio::chops(&self.inst).is_empty() => return self.piece(event, bounds, cursor),
            _ => {}
        }
        let held = &mut g.part;
        let s = bounds.size();
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(Button::Left)) => {
                let p = cursor.position_in(bounds)?;
                let part = if self.page == Page::Shape {
                    let h = self.hill(s);
                    let far = |q: Point| (p - q).x.hypot((p - q).y);
                    [h[1], h[2], h[4]].iter().enumerate().min_by(|a, b| far(*a.1).total_cmp(&far(*b.1)))?.0
                } else {
                    0
                };
                *held = Some(part);
                Some(Action::publish(self.drag(p, s, part)).and_capture())
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                let part = (*held)?;
                let p = Point::new(position.x - bounds.x, position.y - bounds.y);
                Some(Action::publish(self.drag(p, s, part)).and_capture())
            }
            Event::Mouse(mouse::Event::ButtonReleased(Button::Left)) => {
                held.take()?;
                Some(Action::publish(Message::Released))
            }
            _ => None,
        }
    }

    fn draw(&self, _: &Grip, r: &Renderer, _: &Theme, bounds: Rectangle, _: Cursor) -> Vec<Geometry> {
        let mut f = Frame::new(r, bounds.size());
        let (s, c) = (bounds.size(), hue(self.page));
        if self.taking.is_some() {
            self.draw_taking(&mut f, s);
            return vec![f.into_geometry()];
        }
        match self.page {
            Page::Wave if self.lying() => self.draw_wave_recording(&mut f, s, c),
            Page::Wave => self.draw_wave(&mut f, s, c),
            Page::Light => self.draw_light(&mut f, s, c),
            Page::Shape => self.draw_shape(&mut f, s, c),
            Page::Motion => self.draw_motion(&mut f, s, c),
            Page::Space => self.draw_space(&mut f, s, c),
            // It has a picture of its own (chain.rs).
            Page::Effects => {}
            Page::Blend => self.draw_blend(&mut f, s, c),
            Page::Recording => self.draw_recording(&mut f, s, c),
            Page::Keys => self.draw_keys(&mut f, s, c),
            Page::Body => self.draw_body(&mut f, s, c),
            Page::Tones => self.draw_tones(&mut f, s, c),
            Page::Hit => self.draw_hit(&mut f, s, c),
            Page::Player => self.draw_player(&mut f, s, c),
            Page::Tape => self.draw_tape(&mut f, s, c),
        }
        vec![f.into_geometry()]
    }

    fn mouse_interaction(&self, g: &Grip, bounds: Rectangle, cursor: Cursor) -> Interaction {
        if self.page == Page::Keys {
            let over = cursor.position_in(bounds).and_then(|p| self.edge_at(bounds.size(), p));
            return match g.edge.or(over) {
                Some((_, Edge::Low | Edge::High)) => Interaction::ResizingHorizontally,
                Some(_) => Interaction::ResizingVertically,
                None if cursor.is_over(bounds) => Interaction::Pointer,
                None => Interaction::default(),
            };
        }
        if g.part.is_some() || g.tape.is_some() {
            Interaction::Grabbing
        } else if cursor.is_over(bounds) {
            Interaction::Grab
        } else {
            Interaction::default()
        }
    }
}
