// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The mixer: a strip per track (groups and returns too) and the master, each with its output,
//! its devices, its sends, pan, a meter beside its fader, and mute, solo and arm.

use iced::widget::{Space, canvas, column, container, row, scrollable, text};
use iced::{Alignment, Element, Fill};

use super::arrange::{color, small};
use super::say::{button, pick_list, slider, vertical_slider};
use super::style::*;
use super::widgets::Meter;
use super::{App, Message};
use crate::model::{Kind, Track};

pub(super) const STRIP: f32 = 112.0;

impl App {
    pub fn mixer_view(&self) -> Element<'_, Message> {
        let mut strips = row![].spacing(2);
        for (i, t) in self.set.tracks.iter().enumerate() {
            strips = strips.push(super::say::group(t.name.clone(), self.strip(t, i)));
        }
        let master = self.plan.slots.len().saturating_sub(1);
        let cross = self.crossfader().map(|c| container(c).center_x(Fill).padding(4));
        container(column![
            cross,
            row![
                super::say::sideways(
                    scrollable(strips)
                        .id("strips")
                        // (under them, not over what's at the bottom of each)
                        .direction(scrollable::Direction::Horizontal(scrollable::Scrollbar::new().spacing(4)))
                        .width(Fill)
                        .height(Fill)
                ),
                super::say::group(self.set.master.name.clone(), self.strip(&self.set.master, master)),
            ]
            .spacing(6),
        ])
        .padding(8)
        .width(Fill)
        .height(Fill)
        .style(fill(BG()))
        .into()
    }

    fn strip<'a>(&'a self, t: &'a Track, slot: usize) -> Element<'a, Message> {
        let id = t.id;
        let col = track_color(t.color);
        let sel = self.track == Some(id);
        // (held, its name moves it along; only pressed, it opens)
        let moved = self.carry.is_some_and(|c| c.1);
        let said = text(t.name.clone()).size(12).font(SANS).width(Fill).align_x(Alignment::Center);
        let said: Element<'a, Message> = if t.kind == Kind::Master {
            said.into()
        } else {
            iced::widget::mouse_area(said)
                .on_press(Message::TrackHold(id))
                .on_release(if moved { Message::TrackDrop } else { Message::OpenTrack(id) })
                .into()
        };
        let name: Element<'a, Message> = if self.renaming == Some(id) {
            super::say::text_input("Name", &t.name)
                .named("Track name")
                .id("rename")
                .on_input(move |s| Message::RenameTrack(id, s))
                .on_submit(Message::Rename(None))
                .on_escape(Message::NameBack)
                .font(SANS)
                .size(12)
                .padding([4, 4])
                .style(field)
                .width(Fill)
                .into()
        } else {
            button(said)
                .named(t.name.clone())
                .padding([4, 4])
                .width(Fill)
                .style(chip(sel, col))
                .on_press(Message::OpenTrack(id))
                .into()
        };
        let kind = text(match t.kind {
            Kind::Instrument => t.sound(),
            Kind::Audio => "Audio".into(),
            Kind::Group => "Group".into(),
            Kind::Return => "Shared effect".into(),
            Kind::Master => "The whole song".into(),
        })
        .size(11)
        .font(SANS)
        .color(DIM());
        let mut out_col = column![name, kind].spacing(3).align_x(Alignment::Center);
        // (without groups there's nowhere else for it to go)
        let choice = t.output.is_some() || self.set.tracks.iter().any(|g| g.kind == Kind::Group && g.id != id);
        if t.kind != Kind::Master && choice {
            let mut outs: Vec<String> = vec!["Master".into()];
            outs.extend(self.set.tracks.iter().filter(|g| g.kind == Kind::Group && g.id != id).map(|g| g.name.clone()));
            let current = t.output.and_then(|g| self.set.track(g)).map(|g| g.name.clone()).or(Some("Master".into()));
            out_col = out_col.push(text("Goes to").size(11).font(SANS).color(DIM())).push(
                pick_list(outs, current, move |n| Message::Output(id, n))
                    .named("Goes to")
                    .text_size(11)
                    .padding([4, 5])
                    .width(Fill)
                    .style(picker),
            );
        }
        // devices
        let mut devs = column![].spacing(2);
        for d in &t.devices {
            let label = crate::devices::spec(&d.kind).map(|s| s.name).unwrap_or("?");
            let quick = |m| super::tips::about(&m).map_or("", |t| t.0);
            devs = devs.push(
                row![
                    super::tips::tip(
                        button(text(label).size(11).font(SANS).wrapping(iced::widget::text::Wrapping::None))
                            .clip(true)
                            .padding([4, 5])
                            .width(Fill)
                            .style(chip(d.on, col))
                            .on_press(Message::DeviceOn(d.id)),
                        quick(Message::DeviceOn(d.id)),
                        "",
                        iced::widget::tooltip::Position::Bottom,
                    ),
                    super::tips::tip(
                        button(text("x").size(11).font(SANS))
                            .named(format!("Take off {label}"))
                            .padding([4, 5])
                            .style(quiet(false, ROSE()))
                            .on_press(Message::RemoveDevice(d.id)),
                        quick(Message::RemoveDevice(d.id)),
                        "",
                        iced::widget::tooltip::Position::Bottom,
                    ),
                ]
                .spacing(2),
            );
        }
        let names: Vec<String> = crate::devices::all().iter().map(|d| d.name.to_string()).collect();
        devs = devs.push(
            pick_list(names, None::<String>, move |n| Message::AddDevice(id, n))
                .named("Add an effect")
                .placeholder("+ effect")
                .text_size(11)
                .padding([4, 5])
                .width(Fill)
                .style(picker),
        );
        // sends
        let mut sends = column![].spacing(2);
        if !matches!(t.kind, Kind::Return | Kind::Master) {
            for (k, s) in t.sends.iter().enumerate() {
                let to = self.set.track(s.to).map(|r| r.name.clone()).unwrap_or_default();
                sends = sends
                    .push(
                        row![
                            text(to.clone())
                                .size(11)
                                .font(SANS)
                                .width(Fill)
                                .wrapping(iced::widget::text::Wrapping::None),
                            super::tips::tip(
                                button(text("x").size(11).font(SANS))
                                    .named(format!("Stop sending to {to}"))
                                    .padding([4, 5])
                                    .style(quiet(false, ROSE()))
                                    .on_press(Message::RemoveSend(id, k)),
                                "Stop sending",
                                "",
                                iced::widget::tooltip::Position::Bottom,
                            ),
                        ]
                        .align_y(Alignment::Center),
                    )
                    .push(super::tips::tip(
                        slider(-60.0..=6.0, s.level, move |v| Message::SendLevel(id, k, v))
                            .named(format!("How much goes to {to}"))
                            .shows(super::say::db)
                            .step(0.5_f32)
                            .on_release(Message::Released)
                            .style(fader(BLUE())),
                        if s.level <= -60.0 {
                            format!("How much of this track goes to {to}. None yet: drag it to the right")
                        } else {
                            format!("How much of this track goes to {to}: {:+.1} dB", s.level)
                        },
                        "",
                        iced::widget::tooltip::Position::Bottom,
                    ));
                // (few want this: it's there on the track that's chosen, and wherever it's on)
                if sel || s.pre {
                    sends = sends.push(small("Own level", s.pre, BLUE(), Message::SendPre(id, k)));
                }
            }
            let free: Vec<String> = self
                .set
                .tracks
                .iter()
                .filter(|r| r.kind == Kind::Return && !t.sends.iter().any(|s| s.to == r.id))
                .map(|r| r.name.clone())
                .collect();
            if !free.is_empty() {
                sends = sends.push(
                    pick_list(free, None::<String>, move |n| Message::AddSend(id, n))
                        .named("Send to")
                        .placeholder("Send to…")
                        .text_size(11)
                        .padding([4, 5])
                        .width(Fill)
                        .style(picker),
                );
            }
        }
        let pan = slider(-1.0..=1.0, t.pan, move |v| Message::Pan(id, v))
            .named("Pan")
            .shows(super::say::side)
            .step(0.01_f32)
            .on_release(Message::Released)
            .style(fader(col));
        let (l, r) = self.meters.get(slot).copied().unwrap_or((0.0, 0.0));
        let meter = canvas(Meter { left: l, right: r }).width(12).height(Fill);
        let fader_w = vertical_slider(-60.0..=6.0, t.volume, move |v| Message::Volume(id, v))
            .rests(t.usual_volume())
            .named("Volume")
            .shows(super::say::db)
            .step(0.5_f32)
            .on_release(Message::Released)
            .style(fader(col))
            .height(Fill);
        let peak = 20.0 * l.max(r).max(1e-6).log10();
        let level = column![
            text(if t.volume <= -60.0 { "Silent".into() } else { format!("{:+.1}", t.volume) }).size(11).font(MONO),
            text(if peak < -59.0 { "-".into() } else { format!("{peak:.1}") })
                .size(11)
                .font(MONO)
                .color(if peak > 0.0 { ROSE() } else { DIM() }),
        ]
        .align_x(Alignment::Center);
        let mut buttons = row![small("Mute", t.mute, AMBER(), Message::Mute(id))].spacing(3);
        if t.kind != Kind::Master {
            buttons = buttons.push(small("Solo", t.solo, MINT(), Message::Solo(id)));
        }
        let mut also = row![].spacing(3);
        if t.kind == Kind::Master {
            // (here it's in sight however small the window)
            also = also.push(small("Balance it", false, MINT(), Message::Balance));
        }
        if matches!(t.kind, Kind::Instrument | Kind::Audio) {
            also = also.push(small("Rec", t.arm, ROSE(), Message::Arm(id)));
        }
        if self.can_cue() && t.kind != Kind::Master {
            also = also.push(small("Phones", t.cue, BLUE(), Message::Cue(id)));
        }
        let mut body = column![
            container(Space::new()).height(2).width(Fill).style(lit(col, sel)),
            out_col,
            text("Effects").size(11).font(SANS).color(DIM()),
            devs,
        ]
        .spacing(5);
        // (nothing to send to till there's a shared effect)
        if !matches!(t.kind, Kind::Return | Kind::Master) && self.set.tracks.iter().any(|r| r.kind == Kind::Return) {
            body = body.push(text("Shared effects").size(11).font(SANS).color(DIM())).push(sends);
        }
        if t.kind == Kind::Master {
            let (m, s, i) = self.lufs;
            body = body.push(
                column![
                    text("Loudness").size(11).font(SANS).color(DIM()),
                    loud("now", m, TEXT()),
                    loud("lately", s, TEXT()),
                    loud("overall", i, MINT()),
                ]
                .spacing(2),
            );
        }
        // what's over the faders has the same room on every track, however much it is: faders as loud
        // as each other are as high as each other
        let body = scrollable(body.width(Fill).align_x(Alignment::Center))
            .direction(scrollable::Direction::Vertical(scrollable::Scrollbar::new().width(3).scroller_width(3)))
            .height(iced::Length::FillPortion(2));
        let faders = column![]
            .spacing(5)
            .align_x(Alignment::Center)
            .height(iced::Length::FillPortion(3))
            .push(row![text("Pan").size(11).font(SANS).color(DIM()), pan].spacing(4).align_y(Alignment::Center))
            .push(row![meter, fader_w].spacing(6).height(Fill))
            .push(level)
            .push(buttons)
            // (as tall on every strip, so the faders are)
            .push(container(also).height(24));
        let carried = moved && self.carry.is_some_and(|c| c.0 == id);
        let strip = container(column![body, faders].spacing(5).align_x(Alignment::Center))
            .padding(6)
            .width(STRIP)
            .height(Fill)
            .style(move |_| iced::widget::container::Style {
                background: Some(iced::Background::Color(if sel { color(0x0d111a) } else { PANEL() })),
                border: iced::Border {
                    color: match (carried, sel) {
                        (true, _) => TEXT(),
                        (_, true) => alpha(col, 0.7),
                        _ => LINE(),
                    },
                    width: if carried { 1.5 } else { 1.0 },
                    radius: 3.0.into(),
                },
                ..Default::default()
            });
        let area = iced::widget::mouse_area(strip).on_right_press(Message::TrackMenu(id));
        if self.carry.is_some() {
            return area
                .on_enter(Message::TrackOver(id))
                .on_release(Message::TrackDrop)
                .interaction(iced::mouse::Interaction::Grabbing)
                .into();
        }
        area.into()
    }
}

/// A loudness and which one it is.
fn loud<'a>(what: &'static str, v: f32, c: iced::Color) -> Element<'a, Message> {
    row![
        text(what).size(11).font(SANS).color(DIM()).width(40),
        text(if v <= -69.0 { "-".into() } else { format!("{v:.1}") }).size(11).font(MONO).color(c),
    ]
    .align_y(Alignment::Center)
    .into()
}
