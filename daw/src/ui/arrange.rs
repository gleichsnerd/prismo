// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The arrangement view: the transport across the top, then the track headers beside the
//! ruler and lanes, and the footer.

use iced::widget::{
    Space, button, canvas, column, container, pick_list, progress_bar, row, scrollable, slider, text, text_input,
};
use iced::{Alignment, Element, Fill, Length};

use super::style::*;
use super::timeline::{self, LANE, ROW, RULER};
use super::{App, Message, Tab, View};
use crate::model::{Instrument, Kind, Set, Target, Track};
use crate::time;

pub const HEADER: f32 = 280.0;

/// The lanes a track can show, by name: its fader, its sends, its devices' parameters and its
/// instrument's (the ones already automated first).
pub fn lane_targets(set: &Set, t: &Track) -> Vec<(String, Target)> {
    let mut v = vec![("Volume".to_string(), Target::Volume), ("Pan".to_string(), Target::Pan)];
    for s in &t.sends {
        v.push((timeline::target_name(set, t.id, &Target::Send { to: s.to }), Target::Send { to: s.to }));
    }
    for d in &t.devices {
        if let Some(spec) = crate::devices::spec(&d.kind) {
            for (i, p) in spec.params.iter().enumerate() {
                if !p.hidden {
                    let tg = Target::Device { device: d.id, param: i };
                    v.push((timeline::target_name(set, t.id, &tg), tg));
                }
            }
        }
    }
    if t.kind == Kind::Instrument {
        for (id, _) in t.instrument.values() {
            let tg = Target::Instrument { id: id.clone() };
            v.push((timeline::target_name(set, t.id, &tg), tg));
        }
    }
    let automated: Vec<Target> =
        t.automation.iter().filter(|l| !l.points.is_empty()).map(|l| l.target.clone()).collect();
    v.sort_by_key(|(_, tg)| !automated.contains(tg));
    v
}

/// Shapes to draw into an automation lane over the loop: a wave and how many beats a cycle
/// (0: once over the loop).
pub const SHAPES: &[(&str, crate::model::Wave, f64)] = &[
    ("Sine · a bar", crate::model::Wave::Sine, 4.0),
    ("Sine · 2 bars", crate::model::Wave::Sine, 8.0),
    ("Triangle · a bar", crate::model::Wave::Triangle, 4.0),
    ("Saw · a beat", crate::model::Wave::Saw, 1.0),
    ("Square · half a beat", crate::model::Wave::Square, 0.5),
    ("Random · a quarter", crate::model::Wave::Random, 0.25),
    ("Rise over the loop", crate::model::Wave::Saw, 0.0),
];

pub fn small<'a>(
    label: impl iced::widget::text::IntoFragment<'a>,
    on: bool,
    accent: iced::Color,
    m: Message,
) -> iced::widget::Button<'a, Message> {
    button(text(label).size(11).font(SANS).align_x(Alignment::Center))
        .padding([2, 6])
        .style(chip(on, accent))
        .on_press(m)
}

impl App {
    pub fn transport(&self) -> Element<'_, Message> {
        let b = |label: &'static str, m: Message, on: bool, accent| {
            button(text(label).size(12).font(SANS)).padding([5, 10]).style(chip(on, accent)).on_press(m)
        };
        let (bar, beat, six) = time::position(&self.set, self.playhead);
        let pos = format!("{bar:03}.{beat}.{six}");
        let secs = self.set.seconds(self.playhead.max(0.0));
        let clock = format!("{}:{:05.2}", (secs / 60.0) as i64, secs % 60.0);
        let (bar0, ..) = time::bar_of(&self.set, self.playhead.max(0.0));
        let (num, den) = time::meter_at_bar(&self.set, bar0);
        let logo = row![
            text("prismo").size(18).font(SANS).color(VIOLET()),
            text_input("Set name", &self.set.name)
                .on_input(Message::SetName)
                .on_submit(Message::Released)
                .font(SANS)
                .size(13)
                .width(130)
                .padding([3, 6])
                .style(field),
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        let transport = row![
            b("|<", Message::ToStart, false, VIOLET()),
            b(
                if self.playing && !self.recording { "Pause" } else { "Play" },
                Message::TogglePlay,
                self.playing && !self.recording,
                MINT()
            ),
            b("Stop", Message::Stop, false, VIOLET()),
            b("Rec", Message::Record, self.recording, ROSE()),
            b("Loop", Message::ToggleLoop, self.set.looping, VIOLET()),
            b("Punch", Message::TogglePunch, self.set.punch, ROSE()),
            b("Click", Message::ToggleMetronome, self.set.metronome, AMBER()),
            b(
                match self.auto_mode {
                    super::AutoMode::Read => "Auto",
                    super::AutoMode::Touch => "Touch",
                    super::AutoMode::Latch => "Latch",
                    super::AutoMode::Write => "Write",
                },
                Message::AutoWrite,
                self.auto_mode != super::AutoMode::Read,
                AMBER(),
            ),
        ]
        .spacing(5);
        let tempo = row![
            b("-", Message::Nudge(-1.0), false, VIOLET()),
            text_input("", self.tempo_text())
                .on_input(Message::TempoInput)
                .on_submit(Message::TempoSubmit)
                .font(MONO)
                .size(13)
                .width(62)
                .padding([4, 6])
                .style(field),
            b("+", Message::Nudge(1.0), false, VIOLET()),
            text(format!("{num}/{den}")).font(MONO).size(13).color(BLUE()),
        ]
        .spacing(5)
        .align_y(Alignment::Center);
        let position = container(
            row![text(pos).font(MONO).size(15).color(AMBER()), text(clock).font(MONO).size(12).color(DIM())]
                .spacing(10)
                .align_y(Alignment::Center),
        )
        .padding([4, 12])
        .style(fill(color(0x10131a)));
        let views = row![
            b("Arrange", Message::SetView(View::Arrange), self.view == View::Arrange, BLUE()),
            b("Mixer", Message::SetView(View::Mixer), self.view == View::Mixer, BLUE()),
            b("Stage", Message::SetView(View::Stage), self.view == View::Stage, BLUE()),
            b("Score", Message::SetView(View::Score), self.view == View::Score, BLUE()),
        ]
        .spacing(4);
        let files = row![
            b("Save", Message::Save, false, VIOLET()),
            b("Export", Message::Bounce, false, MINT()),
            b("Commands", Message::OpenPalette, false, VIOLET()),
        ]
        .spacing(5);
        container(
            row![logo, Space::new().width(Fill), transport, tempo, position, views, Space::new().width(Fill), files]
                .spacing(10)
                .align_y(Alignment::Center),
        )
        .padding([9, 12])
        .width(Fill)
        .style(panel)
        .into()
    }

    pub fn arrange_view(&self) -> Element<'_, Message> {
        let rows = self.rows();
        let h = timeline::height(&rows);
        // the ruler row: the grid and zoom controls over the headers
        let grids: &[(&str, f64)] = &[("Bar", 4.0), ("Beat", 1.0), ("1/8", 0.5), ("1/16", 0.25), ("Off", 0.0)];
        let grid_names: Vec<String> = grids.iter().map(|g| g.0.to_string()).collect();
        let current = grids.iter().find(|g| (g.1 - self.set.snap).abs() < 1e-9).map(|g| g.0.to_string());
        let snap = pick_list(grid_names, current, move |n: String| {
            Message::Snap(grids.iter().find(|g| g.0 == n).map(|g| g.1).unwrap_or(1.0))
        })
        .text_size(11)
        .padding([2, 6])
        .style(picker);
        let tools = container(
            row![
                text("SNAP").size(9).font(SANS).color(DIM()),
                snap,
                Space::new().width(Fill),
                super::arrange::small("-", false, VIOLET(), Message::Zoom { factor: 0.8, anchor: self.scroll }),
                super::arrange::small("+", false, VIOLET(), Message::Zoom { factor: 1.25, anchor: self.scroll }),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .padding([0, 10])
        .height(RULER)
        .width(HEADER)
        .center_y(RULER)
        .style(panel);
        let ruler =
            canvas(timeline::Ruler { set: &self.set, zoom: self.zoom, scroll: self.scroll, playhead: self.playhead })
                .width(Fill)
                .height(RULER);
        let lanes = canvas(timeline::Lanes {
            set: &self.set,
            pool: &self.pool,
            rows: rows.clone(),
            zoom: self.zoom,
            scroll: self.scroll,
            playhead: self.playhead,
            selected: &self.selected,
            track: self.track,
            recording: self.recording_span(),
        })
        .width(Fill)
        .height(h);
        let mut heads = column![];
        for r in &rows {
            heads = heads.push(match &r.lane {
                None => self.track_header(r.track),
                Some(t) => self.lane_header(r.track, t),
            });
        }
        heads = heads.push(self.add_bar());
        let body = scrollable(row![container(heads).width(HEADER).style(panel), lanes]).height(Fill);
        column![row![tools, ruler], body].height(Fill).into()
    }

    fn add_bar(&self) -> Element<'_, Message> {
        let add =
            |label: &'static str, k: Kind, inst: Instrument| small(label, false, VIOLET(), Message::AddTrack(k, inst));
        container(
            column![
                text("ADD A TRACK").size(9).font(SANS).color(DIM()),
                row![
                    add("Prism", Kind::Instrument, Instrument::prism(Some("Pluck"))),
                    add("Kit", Kind::Instrument, Instrument::kit()),
                    add("Sampler", Kind::Instrument, Instrument::sampler("Keys")),
                ]
                .spacing(5),
                row![
                    add("Audio", Kind::Audio, Instrument::kit()),
                    add("Group", Kind::Group, Instrument::kit()),
                    add("Return", Kind::Return, Instrument::kit()),
                    small("Import…", false, MINT(), Message::ImportAudio),
                ]
                .spacing(5),
            ]
            .spacing(6),
        )
        .padding([10, 12])
        .height(80)
        .into()
    }

    fn track_header(&self, id: u64) -> Element<'_, Message> {
        let Some(t) = self.set.track(id) else { return Space::new().into() };
        let tc = track_color(t.color);
        let selected = self.track == Some(id);
        let depth = self.set.depth(id) as f32;
        let h = if t.kind == Kind::Master { ROW * 0.6 } else { ROW };
        let mut top = row![];
        if t.kind == Kind::Group {
            top = top.push(small(if t.folded { ">" } else { "v" }, false, VIOLET(), Message::Fold(id)));
        }
        top = top.push(
            text_input("", &t.name)
                .on_input(move |s| Message::RenameTrack(id, s))
                .on_submit(Message::Released)
                .font(SANS)
                .size(13)
                .padding([2, 4])
                .style(field)
                .width(Fill),
        );
        top = top.push(small("M", t.mute, AMBER(), Message::Mute(id)));
        if t.kind != Kind::Master {
            top = top.push(small("S", t.solo, MINT(), Message::Solo(id)));
        }
        if matches!(t.kind, Kind::Instrument | Kind::Audio) {
            top = top.push(small("R", t.arm, ROSE(), Message::Arm(id)));
        }
        let top = top.spacing(3).align_y(Alignment::Center);
        let second: Element<_> = match t.kind {
            Kind::Instrument => {
                // a plugin isn't among the choices, but it's still what's chosen
                let selected = Some(t.instrument.label());
                pick_list(self.choices.as_slice(), selected, move |c| Message::SetInstrument(id, c))
                    .text_size(11)
                    .font(SANS)
                    .padding([2, 6])
                    .width(Fill)
                    .style(picker)
                    .into()
            }
            k => text(match k {
                Kind::Audio => "Audio",
                Kind::Group => "Group",
                Kind::Return => "Return",
                _ => "Master",
            })
            .size(11)
            .font(SANS)
            .color(DIM())
            .into(),
        };
        let lanes: Vec<String> = lane_targets(&self.set, t).into_iter().map(|(n, _)| n).collect();
        let auto = pick_list(lanes, None::<String>, move |n| Message::ShowLane(id, n))
            .placeholder("A")
            .text_size(10)
            .padding([1, 4])
            .width(46)
            .style(picker);
        let mut second_row = row![second, auto].spacing(4).align_y(Alignment::Center);
        if t.kind != Kind::Master {
            second_row = second_row.push(small("x", false, ROSE(), Message::RemoveTrack(id)));
        }
        let faders = row![
            slider(-60.0..=6.0, t.volume, move |v| Message::Volume(id, v))
                .step(0.5_f32)
                .on_release(Message::Released)
                .style(fader(tc)),
            text(if t.volume <= -60.0 { "-inf".into() } else { format!("{:+.1}", t.volume) })
                .size(10)
                .font(MONO)
                .color(DIM())
                .width(34),
            slider(-1.0..=1.0, t.pan, move |v| Message::Pan(id, v))
                .step(0.01_f32)
                .on_release(Message::Released)
                .style(fader(tc))
                .width(52),
        ]
        .spacing(6)
        .align_y(Alignment::Center);
        let body = if t.kind == Kind::Master { column![top, faders] } else { column![top, second_row, faders] };
        let strip = row![
            Space::new().width(depth * 10.0),
            container(Space::new()).width(4).height(Fill).style(fill(tc)),
            body.spacing(5).padding([6, 8]).width(Fill),
        ];
        let bg = if selected { color(0x151924) } else { PANEL() };
        iced::widget::mouse_area(container(strip).height(h).width(Fill).style(move |_| {
            iced::widget::container::Style {
                background: Some(iced::Background::Color(bg)),
                border: iced::Border { color: LINE(), width: 1.0, radius: 0.0.into() },
                ..Default::default()
            }
        }))
        .on_press(Message::SelectTrack(id))
        .into()
    }

    fn lane_header(&self, id: u64, target: &Target) -> Element<'_, Message> {
        let name = timeline::target_name(&self.set, id, target);
        let on = self.set.track(id).and_then(|t| t.lane(target)).is_none_or(|l| l.on);
        container(
            row![
                text(name).size(11).font(SANS).color(DIM()).width(Fill),
                small("On", on, AMBER(), Message::LaneOn(id, target.clone())),
                pick_list(SHAPES.iter().map(|s| s.0).collect::<Vec<_>>(), None::<&str>, {
                    let t = target.clone();
                    move |n: &str| match SHAPES.iter().position(|s| s.0 == n) {
                        Some(i) => Message::LaneShape(id, t.clone(), i),
                        None => Message::Noop,
                    }
                })
                .placeholder("Shape")
                .text_size(10)
                .width(64)
                .padding([1, 4])
                .style(picker),
                small("Clear", false, ROSE(), Message::ClearLane(id, target.clone())),
                small("Hide", false, VIOLET(), Message::HideLane(id, target.clone())),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        )
        .padding([4, 10])
        .height(LANE)
        .width(Fill)
        .center_y(Length::Fixed(LANE))
        .style(fill(color(0x090b10)))
        .into()
    }

    pub fn footer(&self) -> Element<'_, Message> {
        let hint = match (self.view, self.tab, self.panel && self.open.is_some()) {
            (View::Mixer, ..) => "Drag a fader, click a strip's name to show its devices. Cmd+K for every command.",
            (_, Tab::Editor, true) => {
                "Click to add, drag to move, shift-drag to select, double-click to delete. Q quantizes, alt+arrows transpose."
            }
            _ => {
                "Space plays, R records. Double-click a lane for a clip. Cmd+E splits at the playhead, Cmd+K for every command."
            }
        };
        let (m, s, i) = self.lufs;
        let tabs = row![
            small("Devices", self.panel && self.tab == Tab::Devices, VIOLET(), Message::SetTab(Tab::Devices)),
            small("Editor", self.panel && self.tab == Tab::Editor, VIOLET(), Message::SetTab(Tab::Editor)),
            small("Song", self.panel && self.tab == Tab::Song, VIOLET(), Message::SetTab(Tab::Song)),
            small("Wish", self.panel && self.tab == Tab::Script, VIOLET(), Message::SetTab(Tab::Script)),
            small("Setup", self.panel && self.tab == Tab::Setup, VIOLET(), Message::SetTab(Tab::Setup)),
            small("History", self.panel && self.tab == Tab::History, VIOLET(), Message::SetTab(Tab::History)),
            small("Browse", self.panel && self.tab == Tab::Browse, VIOLET(), Message::SetTab(Tab::Browse)),
            small(if self.panel { "Hide" } else { "Show" }, false, VIOLET(), Message::TogglePanel),
        ]
        .spacing(4);
        let master = self.plan.slots.len().saturating_sub(1);
        let (ml, mr) = self.meters.get(master).copied().unwrap_or((0.0, 0.0));
        container(
            row![
                tabs,
                text(hint).size(11).font(SANS).color(DIM()).width(Fill),
                text(self.status.clone()).size(11).font(SANS).color(MINT()),
                text(format!("{m:.0} M  {s:.0} S  {i:.1} LUFS")).size(11).font(MONO).color(if s > -9.0 {
                    AMBER()
                } else {
                    DIM()
                }),
                text(format!("CPU {:.0}%", self.load * 100.0)).size(11).font(MONO).color(DIM()),
                column![
                    progress_bar(0.0..=1.0, super::widgets::meter_norm(ml)).girth(3).length(110),
                    progress_bar(0.0..=1.0, super::widgets::meter_norm(mr)).girth(3).length(110),
                ]
                .spacing(2),
            ]
            .spacing(14)
            .align_y(Alignment::Center),
        )
        .padding([5, 12])
        .width(Fill)
        .style(panel)
        .into()
    }
}

pub fn color(hex: u32) -> iced::Color {
    super::style::ink(iced::Color::from_rgb8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8))
}
