// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The mixer: a strip per track (groups and returns too) and the master, each with its output,
//! its devices, its sends, pan, a meter beside its fader, and mute, solo and arm.

use iced::widget::text::Wrapping;
use iced::widget::tooltip::Position;
use iced::widget::{Column, Space, canvas, column, container, row, scrollable, text};
use iced::{Alignment, Element, Fill};

use super::arrange::{color as hex, small};
use super::places::Place;
use super::say::{button, pick_list, place, slider, vertical_slider};
use super::style::*;
use super::widgets::Meter;
use super::{App, Message};
use crate::model::{Kind, MOST_SHIFT, Target, Track};

pub(super) const STRIP: f32 = 112.0;

impl App {
    pub fn mixer_view(&self) -> Element<'_, Message> {
        let mut strips = row![].spacing(2);
        for (i, t) in self.set.tracks.iter().enumerate() {
            strips = strips.push(super::say::group(t.name.clone(), place(Place::Track(t.id), self.strip(t, i))));
        }
        let master = self.plan.slots.len().saturating_sub(1);
        let cross = self.crossfader().map(|c| container(c).center_x(Fill).padding(4));
        container(column![
            cross,
            row![
                super::say::sideways(
                    scrollable(strips)
                        .id("strips")
                        // Under them, not over what's at the bottom of each.
                        .direction(scrollable::Direction::Horizontal(scrollable::Scrollbar::new().spacing(4)))
                        .width(Fill)
                        .height(Fill)
                ),
                super::say::group(
                    self.set.master.name.clone(),
                    place(Place::Track(self.set.master.id), self.strip(&self.set.master, master))
                ),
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
        let color = track_color(t.color);
        let chosen = self.track == Some(id);
        let above = column![
            container(Space::new()).height(2).width(Fill).style(lit(color, chosen)),
            column![self.name_plate(t), dim(kind_of(t)).wrapping(Wrapping::None), self.goes_to(t)]
                .spacing(3)
                .align_x(Alignment::Center),
            dim("Effects"),
            self.effects_of(t),
            self.sends_of(t),
            self.timing_of(t),
            (t.kind == Kind::Master).then(|| self.loudness()),
        ];
        // What's over the faders has the same room on every track, however much it is: faders as loud
        // as each other are as high as each other.
        let above = scrollable(above.spacing(5).width(Fill).align_x(Alignment::Center))
            .direction(scrollable::Direction::Vertical(scrollable::Scrollbar::new().width(3).scroller_width(3)))
            .height(iced::Length::FillPortion(2));
        let body = column![above, self.faders(t, slot).height(iced::Length::FillPortion(3))];
        let carried = self.carry.is_some_and(|c| c.1 && c.0 == id);
        let wishs = self.is_wishs(t);
        let strip = container(body.spacing(5).align_x(Alignment::Center))
            .padding(6)
            .width(STRIP)
            .height(Fill)
            .style(move |_| strip_look(color, chosen, carried, wishs));
        let area = iced::widget::mouse_area(strip).on_right_press(Message::TrackMenu(id));
        if self.carry.is_none() {
            return area.into();
        }
        area.on_enter(Message::TrackOver(id))
            .on_release(Message::TrackDrop)
            .interaction(iced::mouse::Interaction::Grabbing)
            .into()
    }

    /// Held, its name moves the track along; only pressed, it opens it.
    fn name_plate<'a>(&'a self, t: &'a Track) -> Element<'a, Message> {
        let id = t.id;
        if self.renaming == Some(id) {
            return super::say::text_input("Name", &t.name)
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
                .into();
        }
        let words = text(t.name.clone()).size(12).font(SANS).width(Fill).align_x(Alignment::Center);
        let words: Element<'a, Message> = if t.kind == Kind::Master {
            words.into()
        } else {
            let moved = self.carry.is_some_and(|c| c.1);
            iced::widget::mouse_area(words)
                .on_press(Message::TrackHold(id))
                .on_release(if moved { Message::TrackDrop } else { Message::OpenTrack(id) })
                .into()
        };
        button(words)
            .named(t.name.clone())
            .padding([4, 4])
            .width(Fill)
            .style(chip(self.track == Some(id), track_color(t.color)))
            .on_press(Message::OpenTrack(id))
            .into()
    }

    /// Which group it plays into. Without groups there's nowhere else for it to go.
    fn goes_to(&self, t: &Track) -> Option<Element<'_, Message>> {
        const MASTER: &str = "Master";
        let id = t.id;
        let groups: Vec<&Track> = self.set.tracks.iter().filter(|g| g.kind == Kind::Group && g.id != id).collect();
        if t.kind == Kind::Master || t.output.is_none() && groups.is_empty() {
            return None;
        }
        let now = t.output.and_then(|g| self.set.track(g)).map_or(MASTER.into(), |g| g.name.clone());
        let all: Vec<String> = [MASTER.into()].into_iter().chain(groups.iter().map(|g| g.name.clone())).collect();
        let list = pick_list(all, Some(now), move |n| Message::Output(id, n))
            .named("Goes to")
            .text_size(11)
            .padding([4, 5])
            .width(Fill)
            .style(picker);
        Some(column![dim("Goes to"), list].spacing(3).align_x(Alignment::Center).into())
    }

    fn effects_of(&self, t: &Track) -> Element<'_, Message> {
        let id = t.id;
        let mut list = column![].spacing(2);
        for d in &t.devices {
            let name = crate::devices::spec(&d.kind).map_or("?", |s| s.name);
            let on = button(text(name).size(11).font(SANS).wrapping(Wrapping::None))
                .clip(true)
                .padding([4, 5])
                .width(Fill)
                .style(chip(d.on, track_color(t.color)))
                .on_press(Message::DeviceOn(d.id));
            let about = super::tips::about(&Message::DeviceOn(d.id)).map_or("", |t| t.0);
            let remove = take_off(format!("Take off {name}"), Message::RemoveDevice(d.id));
            list = list.push(row![super::tips::tip(on, about, "", Position::Bottom), remove].spacing(2));
        }
        let names: Vec<String> = crate::devices::all().iter().map(|d| d.name.to_string()).collect();
        list.push(
            pick_list(names, None::<String>, move |n| Message::AddDevice(id, n))
                .named("Add an effect")
                .placeholder("+ effect")
                .text_size(11)
                .padding([4, 5])
                .width(Fill)
                .style(picker),
        )
        .into()
    }

    /// How much of it goes to each shared effect. There's nothing to send to till there is one.
    fn sends_of(&self, t: &Track) -> Option<Element<'_, Message>> {
        let id = t.id;
        let returns = || self.set.tracks.iter().filter(|r| r.kind == Kind::Return);
        if matches!(t.kind, Kind::Return | Kind::Master) || returns().next().is_none() {
            return None;
        }
        let mut list = column![].spacing(2);
        for (i, send) in t.sends.iter().enumerate() {
            let to = self.set.track(send.to).map(|r| r.name.clone()).unwrap_or_default();
            let name = text(to.clone()).size(11).font(SANS).width(Fill).wrapping(Wrapping::None);
            let stop = take_off(format!("Stop sending to {to}"), Message::RemoveSend(id, i));
            let level = slider(-60.0..=6.0, send.level, move |v| Message::SendLevel(id, i, v))
                .named(format!("How much goes to {to}"))
                .shows(super::say::db)
                .step(0.5_f32)
                .on_release(Message::Released)
                .style(fader(BLUE()));
            let about = if send.level <= -60.0 {
                format!("How much of this track goes to {to}. None yet: drag it to the right")
            } else {
                format!("How much of this track goes to {to}: {:+.1} dB", send.level)
            };
            list = list.push(row![name, stop].align_y(Alignment::Center)).push(super::tips::tip(
                level,
                about,
                "",
                Position::Bottom,
            ));
            // Few want this: it's there on the track that's chosen, and wherever it's on.
            if self.track == Some(id) || send.pre {
                list = list.push(small("Own level", send.pre, BLUE(), Message::SendPre(id, i)));
            }
        }
        let free: Vec<String> =
            returns().filter(|r| t.sends.iter().all(|s| s.to != r.id)).map(|r| r.name.clone()).collect();
        if !free.is_empty() {
            list = list.push(
                pick_list(free, None::<String>, move |n| Message::AddSend(id, n))
                    .named("Send to")
                    .placeholder("Send to…")
                    .text_size(11)
                    .padding([4, 5])
                    .width(Fill)
                    .style(picker),
            );
        }
        Some(column![dim("Shared effects"), list].spacing(5).align_x(Alignment::Center).into())
    }

    /// How early or late it's played. Few want this either: it's there on the track that's chosen, and
    /// wherever it's been moved.
    fn timing_of(&self, t: &Track) -> Option<Element<'_, Message>> {
        let id = t.id;
        if !t.can_shift() || self.track != Some(id) && t.shift == 0.0 {
            return None;
        }
        let timing = slider(-MOST_SHIFT..=MOST_SHIFT, t.shift, move |ms| Message::Shift(id, ms))
            .rests(0.0)
            .named("Timing")
            .shows(super::say::early_or_late)
            .step(1.0_f32)
            .on_release(Message::Released)
            .style(either_way(track_color(t.color), (t.shift / MOST_SHIFT + 1.0) / 2.0));
        let about = "Play this track a little earlier (left) or later (right). Double-click: as it's written";
        let now = text(super::say::early_or_late(t.shift)).size(11).font(MONO).color(DIM());
        let timing = super::tips::tip(timing, about, "", Position::Bottom);
        Some(column![dim("Timing"), timing, now].spacing(3).align_x(Alignment::Center).into())
    }

    fn loudness(&self) -> Element<'_, Message> {
        let (now, lately, overall) = self.lufs;
        column![
            dim("Loudness"),
            loud("now", now, TEXT()),
            loud("lately", lately, TEXT()),
            loud("overall", overall, MINT()),
        ]
        .spacing(2)
        .into()
    }

    /// Pan, the fader and its meter, and the buttons under them.
    fn faders(&self, t: &Track, slot: usize) -> Column<'_, Message> {
        let id = t.id;
        let color = track_color(t.color);
        let pan = slider(-1.0..=1.0, t.pan, move |v| Message::Pan(id, v))
            .named("Pan")
            .shows(super::say::side)
            .step(0.01_f32)
            .on_release(Message::Released)
            .style(either_way(color, (t.pan + 1.0) / 2.0));
        let volume = vertical_slider(-60.0..=6.0, t.volume, move |v| Message::Volume(id, v))
            .rests(t.usual_volume())
            .named("Volume")
            .shows(super::say::db)
            .step(0.5_f32)
            .on_release(Message::Released)
            .style(fader(color))
            .height(Fill);
        let (left, right) = self.meters.get(slot).copied().unwrap_or((0.0, 0.0));
        let meter = canvas(Meter { left, right }).width(12).height(Fill);
        let peak = 20.0 * left.max(right).max(1e-6).log10();
        let set_to = if t.volume <= -60.0 { "Silent".into() } else { format!("{:+.1}", t.volume) };
        let peak_words = if peak < -59.0 { "-".into() } else { format!("{peak:.1}") };
        let levels = column![
            text(set_to).size(11).font(MONO),
            text(peak_words).size(11).font(MONO).color(if peak > 0.0 { ROSE() } else { DIM() }),
        ];
        let master = t.kind == Kind::Master;
        let buttons = row![
            small("Mute", t.mute, AMBER(), Message::Mute(id)),
            (!master).then(|| small("Solo", t.solo, MINT(), Message::Solo(id))),
        ];
        let records = matches!(t.kind, Kind::Instrument | Kind::Audio);
        let also = row![
            // Here it's in sight however small the window.
            master.then(|| small("Balance it", false, MINT(), Message::Balance)),
            records.then(|| small("Rec", t.arm, ROSE(), Message::Arm(id))),
            (self.can_cue() && !master).then(|| small("Phones", t.cue, BLUE(), Message::Cue(id))),
        ];
        column![
            place(Place::Control(id, Target::Pan), row![dim("Pan"), pan].spacing(4).align_y(Alignment::Center)),
            row![meter, place(Place::Control(id, Target::Volume), volume)].spacing(6).height(Fill),
            levels.align_x(Alignment::Center),
            buttons.spacing(3),
            // As tall on every strip, so the faders are.
            container(also.spacing(3)).height(24),
        ]
        .spacing(5)
        .align_x(Alignment::Center)
    }
}

fn kind_of(t: &Track) -> String {
    match t.kind {
        // One line of it: "Growling bass" says enough without "Bass" before it.
        Kind::Instrument => {
            let sound = t.sound();
            let name = sound.rsplit(" · ").next().unwrap_or(&sound);
            if name.chars().count() <= 17 {
                name.into()
            } else {
                format!("{}…", name.chars().take(16).collect::<String>().trim_end())
            }
        }
        Kind::Audio => "Audio".into(),
        Kind::Group => "Group".into(),
        Kind::Return => "Shared effect".into(),
        Kind::Master => "The whole song".into(),
    }
}

/// The small x that takes something off the strip.
fn take_off<'a>(name: String, does: Message) -> Element<'a, Message> {
    let about = super::tips::about(&does).map_or("Stop sending", |t| t.0);
    let x =
        button(text("x").size(11).font(SANS)).named(name).padding([4, 5]).style(quiet(false, ROSE())).on_press(does);
    super::tips::tip(x, about, "", Position::Bottom)
}

fn strip_look(color: iced::Color, chosen: bool, carried: bool, wishs: bool) -> container::Style {
    let back = if chosen { hex(0x0d111a) } else { PANEL() };
    let edge = match (carried, chosen) {
        (true, _) => TEXT(),
        (_, true) => alpha(color, 0.7),
        _ => LINE(),
    };
    container::Style {
        background: Some(iced::Background::Color(if wishs { super::neon::mix(back, color, WISHS) } else { back })),
        border: iced::Border { color: edge, width: if carried { 1.5 } else { 1.0 }, radius: 3.0.into() },
        ..Default::default()
    }
}

/// A loudness and which one it is.
fn loud<'a>(what: &'static str, v: f32, c: iced::Color) -> Element<'a, Message> {
    row![
        dim(what).width(40),
        text(if v <= -69.0 { "-".into() } else { format!("{v:.1}") }).size(11).font(MONO).color(c),
    ]
    .align_y(Alignment::Center)
    .into()
}
