// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The arrangement: a ruler with the loop and playhead, and a lane per track holding its
//! clips. Double-click a lane to make a clip, drag a clip to move it (across tracks too),
//! drag its right edge to resize it, double-click it to open it in the piano roll. Click the
//! ruler to move the playhead; drag along it to set the loop. Scroll to pan, ctrl or cmd
//! scroll to zoom. A drag is drawn as a ghost and becomes one edit (one undo) when let go.

use iced::advanced::mouse::Click;
use iced::mouse::{self, Button, Cursor, Interaction};
use iced::widget::canvas::{self, Action, Event, Frame, Geometry, Path, Stroke, Text};
use iced::{Color, Point, Rectangle, Renderer, Size, Theme, alignment, keyboard};

use super::Message;
use super::style::*;
use crate::model::{Clip, Set};

pub const RULER: f32 = 28.0;
pub const ROW: f32 = 96.0;
const EDGE: f32 = 7.0;

pub struct Timeline<'a> {
    pub set: &'a Set,
    /// pixels per beat, and the beat at the left edge
    pub zoom: f32,
    pub scroll: f64,
    pub playhead: f64,
    pub selected: Option<u64>,
}

#[derive(Clone, Copy)]
enum Drag {
    Move { clip: u64, grab: f64, start: f64, lane: usize, moved: bool },
    Resize { clip: u64, length: f64 },
    Ruler { from: f64, to: f64 },
}

#[derive(Default)]
pub struct State {
    drag: Option<Drag>,
    last: Option<Click>,
    modifiers: keyboard::Modifiers,
}

impl Timeline<'_> {
    fn beat(&self, x: f32) -> f64 {
        self.scroll + (x / self.zoom) as f64
    }
    fn x(&self, beat: f64) -> f32 {
        ((beat - self.scroll) * self.zoom as f64) as f32
    }
    fn lane(&self, y: f32) -> Option<usize> {
        let i = ((y - RULER) / ROW).floor();
        (i >= 0.0 && (i as usize) < self.set.tracks.len()).then_some(i as usize)
    }
    fn clip_rect(&self, lane: usize, start: f64, length: f64) -> Rectangle {
        let x = self.x(start);
        Rectangle::new(
            Point::new(x, RULER + lane as f32 * ROW + 4.0),
            Size::new((length * self.zoom as f64) as f32, ROW - 8.0),
        )
    }
    /// the clip under a point: its lane, the clip, and whether it's on the clip's right edge
    fn hit(&self, p: Point) -> Option<(usize, &Clip, bool)> {
        let lane = self.lane(p.y)?;
        self.set.tracks[lane].clips.iter().rev().find_map(|c| {
            let r = self.clip_rect(lane, c.start, c.length);
            r.contains(p).then_some((lane, c, p.x > r.x + r.width - EDGE))
        })
    }
    fn bar(&self) -> f64 {
        self.set.beats_per_bar as f64
    }
}

fn snap(b: f64, grid: f64) -> f64 {
    (b / grid).round() * grid
}

impl canvas::Program<Message> for Timeline<'_> {
    type State = State;

    fn update(&self, state: &mut State, event: &Event, bounds: Rectangle, cursor: Cursor) -> Option<Action<Message>> {
        if let Event::Keyboard(keyboard::Event::ModifiersChanged(m)) = event {
            state.modifiers = *m;
            return None;
        }
        let p = cursor.position_in(bounds);
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(Button::Left)) => {
                let p = p?;
                let click = Click::new(p, Button::Left, state.last);
                state.last = Some(click);
                let double = matches!(click.kind(), iced::advanced::mouse::click::Kind::Double);
                if p.y < RULER {
                    let b = self.beat(p.x).max(0.0);
                    state.drag = Some(Drag::Ruler { from: b, to: b });
                    return Some(Action::request_redraw().and_capture());
                }
                if let Some((lane, clip, edge)) = self.hit(p) {
                    if double {
                        return Some(Action::publish(Message::OpenClip(clip.id)).and_capture());
                    }
                    state.drag = Some(if edge {
                        Drag::Resize { clip: clip.id, length: clip.length }
                    } else {
                        Drag::Move {
                            clip: clip.id,
                            grab: self.beat(p.x) - clip.start,
                            start: clip.start,
                            lane,
                            moved: false,
                        }
                    });
                    return Some(Action::publish(Message::SelectClip(Some(clip.id))).and_capture());
                }
                if let Some(lane) = self.lane(p.y)
                    && double
                {
                    let start = (self.beat(p.x) / self.bar()).floor().max(0.0) * self.bar();
                    return Some(
                        Action::publish(Message::CreateClip { track: self.set.tracks[lane].id, start }).and_capture(),
                    );
                }
                Some(Action::publish(Message::SelectClip(None)).and_capture())
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                let drag = state.drag.as_mut()?;
                let p = cursor.position_from(bounds.position())?;
                match drag {
                    Drag::Move { grab, start, lane, moved, .. } => {
                        let s = snap(self.beat(p.x) - *grab, 1.0).max(0.0);
                        let l = (((p.y - RULER) / ROW).floor().max(0.0) as usize)
                            .min(self.set.tracks.len().saturating_sub(1));
                        if s != *start || l != *lane {
                            *moved = true;
                        }
                        *start = s;
                        *lane = l;
                    }
                    Drag::Resize { clip, length } => {
                        if let Some((_, c)) = self.set.clip(*clip) {
                            *length = (snap(self.beat(p.x), 1.0) - c.start).max(1.0);
                        }
                    }
                    Drag::Ruler { to, .. } => *to = self.beat(p.x).max(0.0),
                }
                Some(Action::request_redraw())
            }
            Event::Mouse(mouse::Event::ButtonReleased(Button::Left)) => {
                let drag = state.drag.take()?;
                let message = match drag {
                    Drag::Move { clip, start, lane, moved: true, .. } => {
                        Message::MoveClip { clip, start, track: self.set.tracks[lane].id }
                    }
                    Drag::Move { .. } => return Some(Action::request_redraw()),
                    Drag::Resize { clip, length } => Message::ResizeClip { clip, length },
                    Drag::Ruler { from, to } => {
                        if (to - from).abs() * (self.zoom as f64) < 4.0 {
                            Message::Seek(snap(from, 0.25))
                        } else {
                            let (a, b) = (snap(from.min(to), 1.0), snap(from.max(to), 1.0));
                            if b > a { Message::SetLoop(a, b) } else { Message::Seek(snap(from, 0.25)) }
                        }
                    }
                };
                Some(Action::publish(message))
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                cursor.position_in(bounds)?;
                let (dx, dy) = match delta {
                    mouse::ScrollDelta::Lines { x, y } => (x * 40.0, y * 40.0),
                    mouse::ScrollDelta::Pixels { x, y } => (*x, *y),
                };
                if state.modifiers.command() || state.modifiers.control() {
                    let anchor = self.beat(p?.x);
                    Some(Action::publish(Message::Zoom { factor: (dy / 200.0).exp(), anchor }).and_capture())
                } else {
                    let d = if dx.abs() > dy.abs() { -dx } else { -dy };
                    Some(Action::publish(Message::Scroll((d / self.zoom) as f64)).and_capture())
                }
            }
            _ => None,
        }
    }

    fn draw(&self, state: &State, renderer: &Renderer, _: &Theme, bounds: Rectangle, _: Cursor) -> Vec<Geometry> {
        let mut f = Frame::new(renderer, bounds.size());
        let (w, h) = (bounds.width, bounds.height);
        f.fill_rectangle(Point::ORIGIN, bounds.size(), BG);

        // lanes
        for (i, _) in self.set.tracks.iter().enumerate() {
            let y = RULER + i as f32 * ROW;
            f.fill_rectangle(Point::new(0.0, y), Size::new(w, ROW), if i % 2 == 0 { LANE } else { LANE_ALT });
            f.fill_rectangle(Point::new(0.0, y + ROW - 1.0), Size::new(w, 1.0), LINE);
        }

        // the loop, behind everything
        let (la, lb) = (self.x(self.set.loop_start), self.x(self.set.loop_end));
        let loop_color = if self.set.looping { VIOLET } else { DIM };
        f.fill_rectangle(Point::new(la, RULER), Size::new(lb - la, h - RULER), alpha(loop_color, 0.04));

        // grid: beats faint, bars strong, labels every bar (or every few when zoomed out)
        let bar = self.bar();
        let first = self.scroll.floor() as i64;
        let last = (self.beat(w)).ceil() as i64;
        let label_every = ((48.0 / (self.zoom as f64 * bar)).ceil() as i64).max(1);
        for b in first..=last {
            let x = self.x(b as f64).round();
            let is_bar = (b as f64 % bar) == 0.0;
            if is_bar || self.zoom >= 12.0 {
                f.fill_rectangle(
                    Point::new(x, RULER),
                    Size::new(1.0, h - RULER),
                    if is_bar { LINE } else { alpha(LINE, 0.45) },
                );
            }
            if is_bar {
                let n = (b as f64 / bar) as i64;
                if n % label_every == 0 {
                    f.fill_text(Text {
                        content: format!("{}", n + 1),
                        position: Point::new(x + 4.0, 8.0),
                        color: DIM,
                        size: 11.0.into(),
                        font: MONO,
                        ..Text::default()
                    });
                }
                f.fill_rectangle(Point::new(x, RULER - 8.0), Size::new(1.0, 8.0), DIM);
            } else if self.zoom >= 12.0 {
                f.fill_rectangle(Point::new(x, RULER - 4.0), Size::new(1.0, 4.0), alpha(DIM, 0.5));
            }
        }

        // the ruler
        f.fill_rectangle(Point::new(0.0, RULER - 1.0), Size::new(w, 1.0), LINE);
        f.fill_rectangle(
            Point::new(la, 0.0),
            Size::new(lb - la, 5.0),
            alpha(loop_color, if self.set.looping { 0.9 } else { 0.4 }),
        );
        if let Some(Drag::Ruler { from, to }) = state.drag {
            let (a, b) = (self.x(from.min(to)), self.x(from.max(to)));
            f.fill_rectangle(Point::new(a, 0.0), Size::new(b - a, RULER), alpha(VIOLET, 0.15));
        }

        // clips
        let dragging = match state.drag {
            Some(Drag::Move { clip, moved: true, .. }) | Some(Drag::Resize { clip, .. }) => Some(clip),
            _ => None,
        };
        for (lane, t) in self.set.tracks.iter().enumerate() {
            let color = track_color(t.color);
            for c in &t.clips {
                let ghosted = dragging == Some(c.id);
                draw_clip(
                    &mut f,
                    self.clip_rect(lane, c.start, c.length),
                    c,
                    color,
                    self.selected == Some(c.id),
                    if ghosted { 0.35 } else { 1.0 },
                    t.mute,
                );
            }
        }
        match state.drag {
            Some(Drag::Move { clip, start, lane, moved: true, .. }) => {
                if let Some((t, c)) = self.set.clip(clip) {
                    draw_clip(&mut f, self.clip_rect(lane, start, c.length), c, track_color(t.color), true, 1.0, false);
                }
            }
            Some(Drag::Resize { clip, length }) => {
                if let Some((t, c)) = self.set.clip(clip) {
                    let lane = self.set.tracks.iter().position(|x| x.id == t.id).unwrap_or(0);
                    draw_clip(&mut f, self.clip_rect(lane, c.start, length), c, track_color(t.color), true, 1.0, false);
                }
            }
            _ => {}
        }

        if self.set.tracks.is_empty() {
            f.fill_text(Text {
                content: "Add a track to start: Prism, Kit or Sampler, on the left.".into(),
                position: Point::new(w / 2.0, RULER + 60.0),
                color: DIM,
                size: 14.0.into(),
                font: SANS,
                align_x: alignment::Horizontal::Center.into(),
                ..Text::default()
            });
        } else {
            f.fill_text(Text {
                content: "double-click a lane for a clip".into(),
                position: Point::new(w - 12.0, h - 20.0),
                color: alpha(DIM, 0.6),
                size: 11.0.into(),
                font: SANS,
                align_x: alignment::Horizontal::Right.into(),
                ..Text::default()
            });
        }

        // the playhead
        let px = self.x(self.playhead).round();
        if px >= -1.0 && px <= w {
            f.fill_rectangle(Point::new(px, 0.0), Size::new(1.5, h), AMBER);
            let head = Path::new(|b| {
                b.move_to(Point::new(px - 6.0, RULER - 12.0));
                b.line_to(Point::new(px + 7.5, RULER - 12.0));
                b.line_to(Point::new(px + 0.75, RULER - 3.0));
                b.close();
            });
            f.fill(&head, AMBER);
        }
        vec![f.into_geometry()]
    }

    fn mouse_interaction(&self, state: &State, bounds: Rectangle, cursor: Cursor) -> Interaction {
        match state.drag {
            Some(Drag::Move { .. }) => return Interaction::Grabbing,
            Some(Drag::Resize { .. }) => return Interaction::ResizingHorizontally,
            _ => {}
        }
        let Some(p) = cursor.position_in(bounds) else { return Interaction::default() };
        match self.hit(p) {
            Some((_, _, true)) => Interaction::ResizingHorizontally,
            Some(_) => Interaction::Grab,
            None if p.y < RULER => Interaction::Pointer,
            None => Interaction::Crosshair,
        }
    }
}

fn draw_clip(f: &mut Frame, r: Rectangle, c: &Clip, color: Color, selected: bool, opacity: f32, muted: bool) {
    let color = if muted { DIM } else { color };
    let body = Path::rounded_rectangle(r.position(), r.size(), 5.0.into());
    f.fill(&body, alpha(color, 0.16 * opacity));
    f.fill(&Path::rounded_rectangle(r.position(), Size::new(r.width, 18.0), 5.0.into()), alpha(color, 0.55 * opacity));
    f.stroke(
        &body,
        Stroke::default().with_width(if selected { 1.5 } else { 1.0 }).with_color(if selected {
            alpha(TEXT, opacity)
        } else {
            alpha(color, 0.8 * opacity)
        }),
    );
    // (drawn in place rather than in a clip region: renderers disagree on whether one moves
    // the origin)
    {
        let fits = ((r.width - 12.0) / 6.5).max(0.0) as usize;
        let name: String = if c.name.chars().count() > fits {
            c.name.chars().take(fits.saturating_sub(1)).chain(std::iter::once('…')).collect()
        } else {
            c.name.clone()
        };
        f.fill_text(Text {
            content: name,
            position: Point::new(r.x + 6.0, r.y + 3.0),
            color: alpha(BG, opacity),
            size: 11.0.into(),
            font: SANS,
            ..Text::default()
        });
        // the notes, scaled into the body
        if c.notes.is_empty() {
            return;
        }
        let lo = c.notes.iter().map(|n| n.key).min().unwrap_or(60) as f32;
        let hi = c.notes.iter().map(|n| n.key).max().unwrap_or(60) as f32;
        let (top, height) = (r.y + 24.0, r.height - 30.0);
        let span = (hi - lo).max(11.0);
        let row = (height / (span + 1.0)).clamp(2.0, 6.0);
        let ppb = r.width as f64 / c.length;
        for n in &c.notes {
            if n.start >= c.length {
                continue;
            }
            let x = r.x + (n.start * ppb) as f32;
            let len = ((n.length.min(c.length - n.start)) * ppb) as f32;
            let y = top + (hi + (span - (hi - lo)) / 2.0 - n.key as f32) / span * (height - row);
            f.fill_rectangle(
                Point::new(x, y),
                Size::new((len - 1.0).max(1.5), row),
                alpha(color, (0.55 + 0.45 * n.velocity) * opacity),
            );
        }
    }
}
