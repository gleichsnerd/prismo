// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Stage: playing a set live. Scenes (the markers' sections and the mix snapshots) launch on the
//! bar; an X/Y pad moves two controls at once; a ring per track shows its level, with mute,
//! solo and arm; and a Wish prompt sits underneath.

use iced::mouse::{self, Button, Cursor};
use iced::widget::canvas::{self, Event, Frame, Geometry, Path, Stroke};
use iced::widget::{column, container, row, scrollable, text};
use iced::{Alignment, Color, Element, Fill, Point, Rectangle, Renderer, Size, Theme};

use super::arrange::small;
use super::say::{button, pick_list, text_input};
use super::style::*;
use super::widgets::meter_norm;
use super::{App, Message};
use crate::model::{Kind, Target};

impl App {
    pub fn stage_view(&self) -> Element<'_, Message> {
        // Scenes
        let mut scenes = column![text("Go to a part, on the next bar").size(11).font(SANS).color(DIM())].spacing(8);
        if self.set.markers.is_empty() {
            scenes = scenes.push(
                text("Parts are places in your song you can jump to while it plays, such as the verse. In Arrange, double-click along the top where one begins.")
                    .size(12)
                    .font(SANS)
                    .color(DIM()),
            );
            if self.a_loop() {
                scenes = scenes
                    .push(
                        text("Or have your loop laid out with a start, a main part, a break and an end:")
                            .size(12)
                            .font(SANS)
                            .color(DIM()),
                    )
                    .push(small("Make it a song", true, MINT(), Message::MakeSong));
            }
        }
        for (i, m) in self.set.markers.iter().enumerate() {
            let on = self.current_scene() == Some(i);
            scenes = scenes.push(
                button(text(m.name.clone()).size(16).font(SANS))
                    .padding([10, 16])
                    .width(Fill)
                    .style(chip(on, AMBER()))
                    .on_press(Message::Launch(i)),
            );
        }
        scenes = scenes.push(
            row![
                small("+ Part at the playhead", false, AMBER(), Message::AddMarker(self.playhead.max(0.0))),
                small("+ Save this mix", false, VIOLET(), Message::SnapshotTake),
            ]
            .spacing(6),
        );
        if !self.set.snapshots.is_empty() {
            scenes = scenes.push(text("Mixes").size(11).font(SANS).color(DIM()));
            for (i, m) in self.set.snapshots.iter().enumerate() {
                scenes = scenes.push(
                    button(text(m.name.clone()).size(14).font(SANS))
                        .padding([10, 16])
                        .width(Fill)
                        .style(chip(false, VIOLET()))
                        .on_press(Message::SnapshotLaunch(i)),
                );
            }
        }

        // The X/Y pad, on the selected track's controls.
        let targets: Vec<String> = self
            .track
            .and_then(|id| self.set.track(id))
            .map(|t| super::arrange::lane_targets(&self.set, t).into_iter().map(|(n, _)| n).collect())
            .unwrap_or_default();
        let name_of =
            |x: &Option<(u64, Target)>| x.as_ref().map(|(t, g)| super::timeline::target_name(&self.set, *t, g));
        let (xv, yv) = self.xy_values();
        let pad = column![
            row![
                text(match self.xy.0.as_ref().or(self.xy.1.as_ref()).and_then(|(t, _)| self.set.track(*t)) {
                    Some(t) => format!("Drag in the box to play with {}", t.name),
                    None => "Pick what the box moves".into(),
                })
                .size(11)
                .font(SANS)
                .color(DIM()),
                text("Left to right").size(11).font(SANS).color(DIM()),
                pick_list(targets.clone(), name_of(&self.xy.0), |n| Message::XyTarget(false, n))
                    .named("Left and right moves")
                    .placeholder("Pick a control")
                    .text_size(11)
                    .padding([4, 6])
                    .style(picker),
                text("Up and down").size(11).font(SANS).color(DIM()),
                pick_list(targets, name_of(&self.xy.1), |n| Message::XyTarget(true, n))
                    .named("Up and down moves")
                    .placeholder("Pick a control")
                    .text_size(11)
                    .padding([4, 6])
                    .style(picker),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
            iced::widget::canvas(Pad {
                x: xv,
                y: yv,
                names: (name_of(&self.xy.0), name_of(&self.xy.1)),
                color: VIOLET()
            })
            .width(Fill)
            .height(Fill),
        ]
        .spacing(6);

        // A ring per track.
        let mut rings = row![].spacing(10);
        for (si, t) in self.set.tracks.iter().enumerate() {
            if t.kind == Kind::Return || self.set.hidden(t.id) {
                continue;
            }
            let (l, r) = self.meters.get(si).copied().unwrap_or((0.0, 0.0));
            let id = t.id;
            let mut buttons = row![
                small("Mute", t.mute, AMBER(), Message::Mute(id)),
                small("Solo", t.solo, MINT(), Message::Solo(id)),
            ]
            .spacing(3);
            if matches!(t.kind, Kind::Instrument | Kind::Audio) {
                buttons = buttons.push(small("Rec", t.arm, ROSE(), Message::Arm(id)));
            }
            rings = rings.push(
                column![
                    iced::widget::canvas(Ring {
                        level: meter_norm(l.max(r)),
                        color: track_color(t.color),
                        muted: t.mute,
                    })
                    .width(84)
                    .height(84),
                    text(t.name.clone()).size(12).font(SANS),
                    buttons,
                ]
                .spacing(4)
                .align_x(Alignment::Center),
            );
        }

        // The Wish prompt
        let last: Vec<String> = self.script_log.iter().rev().take(3).rev().cloned().collect();
        let prompt = column![
            text(last.join("\n")).size(11).font(MONO).color(DIM()),
            text_input(
                "Type Wish code to play live: seq.stop(\"hats\")  host.track(\"Bass\").volume = -12",
                &self.repl
            )
            .on_input(Message::ReplInput)
            .on_submit(Message::ReplRun)
            .stays()
            .font(MONO)
            .size(13)
            .padding([6, 8])
            .style(field),
        ]
        .spacing(4);

        let top = row![
            // Beside the buttons, not over them.
            container(scrollable(scenes).spacing(6)).width(280).height(Fill).padding(12),
            container(pad).width(Fill).height(Fill).padding(12),
        ]
        .spacing(8)
        .height(Fill);
        container(
            column![
                top,
                super::say::sideways(
                    scrollable(rings)
                        .direction(scrollable::Direction::Horizontal(scrollable::Scrollbar::new().spacing(4)))
                ),
                prompt
            ]
            .spacing(10),
        )
        .padding(10)
        .width(Fill)
        .height(Fill)
        .into()
    }

    /// The scene the playhead is in (the last marker at or before it).
    fn current_scene(&self) -> Option<usize> {
        if !self.playing {
            return None;
        }
        let mut best: Option<(usize, f64)> = None;
        for (i, m) in self.set.markers.iter().enumerate() {
            if m.beat <= self.playhead + 1e-6 && best.is_none_or(|(_, b)| m.beat >= b) {
                best = Some((i, m.beat));
            }
        }
        best.map(|(i, _)| i)
    }

    /// Where the pad's two controls are, 0 .. 1.
    pub fn xy_values(&self) -> (f32, f32) {
        let at = |x: &Option<(u64, Target)>| -> f32 {
            let Some((t, g)) = x else { return 0.5 };
            let Some(track) = self.set.track(*t) else { return 0.5 };
            match crate::plan::range_of(track, g) {
                Some((_, r, v)) if r.max > r.min => {
                    if r.log && r.min > 0.0 {
                        (v.max(r.min) / r.min).ln() / (r.max / r.min).ln()
                    } else {
                        (v - r.min) / (r.max - r.min)
                    }
                }
                _ => 0.5,
            }
        };
        (at(&self.xy.0), at(&self.xy.1))
    }
}

/// The X/Y pad: drag to move both controls.
struct Pad {
    x: f32,
    y: f32,
    /// What each way moves.
    names: (Option<String>, Option<String>),
    color: Color,
}

/// The dot stays this far inside, so that all of it's there to be seen and got hold of at the ends too.
const EDGE: f32 = 20.0;

#[derive(Default)]
struct PadState {
    down: bool,
}

impl canvas::Program<Message> for Pad {
    type State = PadState;
    fn update(
        &self,
        st: &mut PadState,
        event: &Event,
        bounds: Rectangle,
        cursor: Cursor,
    ) -> Option<canvas::Action<Message>> {
        let at = |p: Point| {
            let part = |at: f32, of: f32| ((at - EDGE) / (of - 2.0 * EDGE).max(1.0)).clamp(0.0, 1.0);
            Message::XyMove(part(p.x, bounds.width), 1.0 - part(p.y, bounds.height))
        };
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(Button::Left)) => {
                let p = cursor.position_in(bounds)?;
                st.down = true;
                Some(canvas::Action::publish(at(p)).and_capture())
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) if st.down => {
                let p = cursor.position_from(bounds.position())?;
                Some(canvas::Action::publish(at(p)).and_capture())
            }
            Event::Mouse(mouse::Event::ButtonReleased(Button::Left)) if st.down => {
                st.down = false;
                Some(canvas::Action::publish(Message::Released))
            }
            _ => None,
        }
    }
    fn draw(&self, _: &PadState, renderer: &Renderer, _: &Theme, bounds: Rectangle, _: Cursor) -> Vec<Geometry> {
        let mut f = Frame::new(renderer, bounds.size());
        let (w, h) = (bounds.width, bounds.height);
        f.fill_rectangle(Point::ORIGIN, bounds.size(), LANE_BG());
        for k in 1..8 {
            let x = w * k as f32 / 8.0;
            let y = h * k as f32 / 8.0;
            f.fill_rectangle(Point::new(x, 0.0), Size::new(1.0, h), LINE());
            f.fill_rectangle(Point::new(0.0, y), Size::new(w, 1.0), LINE());
        }
        // Which way is more of what, where it's moved.
        let mut name = |words: String, at: Point, mid: bool| {
            f.fill_text(canvas::Text {
                content: words,
                position: at,
                color: DIM(),
                size: 12.0.into(),
                font: SANS,
                align_x: if mid { iced::Alignment::Center.into() } else { iced::Alignment::Start.into() },
                ..Default::default()
            });
        };
        if let Some(x) = &self.names.0 {
            name(format!("{x} \u{2192}"), Point::new(w / 2.0, h - EDGE - 22.0), true);
        }
        if let Some(y) = &self.names.1 {
            name(format!("\u{2191} {y}"), Point::new(10.0, EDGE + 8.0), false);
        }
        let p = Point::new(EDGE + self.x * (w - 2.0 * EDGE), EDGE + (1.0 - self.y) * (h - 2.0 * EDGE));
        f.stroke(
            &Path::line(Point::new(p.x, 0.0), Point::new(p.x, h)),
            Stroke::default().with_color(alpha(self.color, 0.4)),
        );
        f.stroke(
            &Path::line(Point::new(0.0, p.y), Point::new(w, p.y)),
            Stroke::default().with_color(alpha(self.color, 0.4)),
        );
        f.fill(&Path::circle(p, 14.0), alpha(self.color, 0.35));
        f.fill(&Path::circle(p, 6.0), self.color);
        vec![f.into_geometry()]
    }
}

/// A track's level as a ring.
struct Ring {
    level: f32,
    color: Color,
    muted: bool,
}

impl canvas::Program<Message> for Ring {
    type State = ();
    fn draw(&self, _: &(), renderer: &Renderer, _: &Theme, bounds: Rectangle, _: Cursor) -> Vec<Geometry> {
        let mut f = Frame::new(renderer, bounds.size());
        let c = Point::new(bounds.width / 2.0, bounds.height / 2.0);
        let r = bounds.width.min(bounds.height) / 2.0 - 6.0;
        f.stroke(&Path::circle(c, r), Stroke::default().with_color(LINE()).with_width(6.0));
        let col = if self.muted { DIM() } else { self.color };
        let start = -std::f32::consts::FRAC_PI_2;
        let end = start + self.level.clamp(0.0, 1.0) * std::f32::consts::TAU;
        if self.level > 0.001 {
            let arc = Path::new(|p| {
                p.arc(canvas::path::Arc { center: c, radius: r, start_angle: start.into(), end_angle: end.into() });
            });
            f.stroke(&arc, Stroke::default().with_color(col).with_width(6.0));
        }
        f.fill(&Path::circle(c, r - 12.0), alpha(col, 0.12 + 0.3 * self.level));
        vec![f.into_geometry()]
    }
}
