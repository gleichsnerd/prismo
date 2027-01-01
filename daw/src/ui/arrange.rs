// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The arrangement: the track headers, beside the ruler and the lanes.

use iced::widget::{Space, canvas, column, container, row, scrollable, text};
use iced::{Alignment, Element, Fill, Length};

use super::early::Early;
use super::panel::pick_sound;
use super::places::Place;
use super::say::{self, button, pick_list, slider, text_input};
use super::style::*;
use super::timeline::{self, ADD, LANE, LAST, ROW, RULER};
use super::tips::{Icon, explained, icon, tip};
use super::{App, Message};
use crate::model::{Instrument, Kind, Set, Target, Track};
use iced::widget::tooltip::Position;

pub const HEADER: f32 = 280.0;

/// The lanes a track can show, by name: its fader, its sends, its devices' parameters and its
/// instrument's (the ones already automated first).
pub fn lane_targets(set: &Set, t: &Track) -> Vec<(String, Target)> {
    let mut v = vec![("Volume".to_string(), Target::Volume), ("Pan".to_string(), Target::Pan)];
    for s in &t.sends {
        v.push((timeline::target_name(set, t.id, &Target::Send { to: s.to }), Target::Send { to: s.to }));
    }
    for m in t.mods.iter().filter(|m| m.turned().is_some()) {
        v.push((m.name.clone(), Target::Knob { knob: m.id }));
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
    // What's drawn already first, and an instrument's rarer controls last.
    let rare = |g: &Target| match g {
        Target::Instrument { id } => !crate::params::main(&t.instrument).iter().any(|p| p.id == *id),
        _ => false,
    };
    v.sort_by_key(|(_, tg)| (!automated.contains(tg), rare(tg)));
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
) -> Element<'a, Message> {
    small_at(label, on, accent, m, Position::Bottom)
}

/// The same, its tooltip where there's room for it.
pub fn small_at<'a>(
    label: impl iced::widget::text::IntoFragment<'a>,
    on: bool,
    accent: iced::Color,
    m: Message,
    at: Position,
) -> Element<'a, Message> {
    let b = button(text(label).size(11).font(SANS).align_x(Alignment::Center)).padding([4, 7]).style(chip(on, accent));
    let b = if on || super::tips::stays(&m) { b.on(on) } else { b };
    explained(b, m, at)
}

/// A small word in a row of them: no outline.
pub(super) fn quiet_at<'a>(
    label: &'static str,
    on: bool,
    accent: iced::Color,
    m: Message,
    at: Position,
) -> Element<'a, Message> {
    let b = button(text(label).size(12).font(SANS)).padding([4, 7]).style(quiet(on, accent));
    let b = if on || super::tips::stays(&m) { b.on(on) } else { b };
    explained(b, m, at)
}

/// Something an audio track can record, as it's called.
#[derive(Clone)]
pub struct Choice(pub crate::model::From, pub String);

impl PartialEq for Choice {
    fn eq(&self, o: &Choice) -> bool {
        self.0 == o.0
    }
}

impl std::fmt::Display for Choice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}

impl App {
    /// What an audio track can record: the inputs, then the other tracks.
    pub fn record_choices(&self, track: u64) -> Vec<Choice> {
        use crate::model::From;
        let picked = self.audio_setup.input.as_ref();
        let input = picked.and_then(|n| self.inputs.iter().find(|i| i.0 == *n)).or(self.inputs.first());
        let ch = input.map_or(1, |i| i.1).min(crate::audio::INPUTS as u16);
        let mut v = vec![Choice(From::Main, if ch > 2 { "Inputs 1 and 2".into() } else { "Microphone".into() })];
        if ch >= 2 {
            v.extend((0..ch).map(|i| Choice(From::One(i), format!("Input {}", i + 1))));
            v.extend((2..ch - 1).step_by(2).map(|i| Choice(From::Pair(i), format!("Inputs {} and {}", i + 1, i + 2))));
        }
        for t in self.set.tracks.iter().filter(|t| t.kind == Kind::Instrument) {
            let outs = self.plugins.get(&t.id).map_or(&[][..], |p| &p.offers.outs);
            v.extend(
                outs.iter().enumerate().map(|(k, n)| Choice(From::Out(t.id, k as u8), format!("{n} of {}", t.name))),
            );
        }
        let others = self.set.tracks.iter().filter(|t| t.id != track && t.kind != Kind::Return);
        v.extend(others.map(|t| Choice(From::Track(t.id), format!("The {} track", t.name))));
        v.extend(self.net_choices().map(|(f, name)| Choice(f, name)));
        v
    }

    /// Whether the open clip shows as drum squares.
    pub fn on_drum_grid(&self) -> bool {
        self.drum_grid
            && self
                .open_clip()
                .is_some_and(|(t, c)| c.audio.is_none() && matches!(t.instrument, Instrument::Kit { .. }))
    }

    pub fn arrange_view(&self) -> Element<'_, Message> {
        let rows = self.rows();
        // Down to the panel, however few tracks there are.
        let h = timeline::height(&rows).max(self.lanes_h());
        // The ruler row: the grid and zoom controls over the headers.
        let grids: &[(&str, f64)] = &[("Bar", 4.0), ("Beat", 1.0), ("1/8", 0.5), ("1/16", 0.25), ("Off", 0.0)];
        let grid_names: Vec<String> = grids.iter().map(|g| g.0.to_string()).collect();
        let current = grids.iter().find(|g| (g.1 - self.set.snap).abs() < 1e-9).map(|g| g.0.to_string());
        let snap = pick_list(grid_names, current, move |n: String| {
            Message::Snap(grids.iter().find(|g| g.0 == n).map(|g| g.1).unwrap_or(1.0))
        })
        .named("Snap clips to")
        .text_size(11)
        .padding([4, 7])
        .style(picker);
        let tools = container(
            row![
                dim("Snap to"),
                tip(snap, "What clips line up with as you move them. Hold Alt to move freely", "", Position::Bottom),
                Space::new().width(Fill),
                dim("Zoom"),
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
        let seen = (self.lanes_y - 400.0, self.lanes_y + self.size.1 + 400.0);
        let lanes = canvas(timeline::Lanes {
            seen,
            set: &self.set,
            pool: &self.pool,
            rows: rows.clone(),
            zoom: self.zoom,
            scroll: self.scroll,
            playhead: self.playhead,
            selected: &self.selected,
            looped: self.looped(),
            track: self.track,
            recording: self.recording_span(),
            waves: self.recording_waves(),
            to_go: self.clicks_to_go(),
            holding: self.holding.clone(),
        })
        .width(Fill)
        .height(h);
        // Only what's in sight, and a little more: a hundred tracks' menus take long to lay out.
        let mut heads = column![];
        for r in &rows {
            if r.y > seen.1 || r.y + r.h < seen.0 {
                heads = heads.push(Space::new().width(HEADER).height(r.h));
                continue;
            }
            heads = heads.push(match &r.lane {
                None => say::group(
                    self.set.track(r.track).map_or(String::new(), |t| {
                        format!("Track {}{}", t.name, if self.is_wishs(t) { ", played by Wish" } else { "" })
                    }),
                    say::place(Place::Track(r.track), self.track_header(r.track)),
                ),
                Some(t) => {
                    super::say::group(timeline::target_name(&self.set, r.track, t), self.lane_header(r.track, t))
                }
            });
        }
        heads = heads.push(self.add_bar());
        let body = scrollable(row![
            container(heads).width(HEADER).height(h).style(panel),
            super::say::many("Clips", lanes, |a| self.clip_words(a))
        ])
        .id("lanes")
        .on_scroll(|v| Message::LanesScrolled(v.absolute_offset().y))
        .height(Fill);
        let page = row![column![row![tools, ruler], body].height(Fill)].push(self.film_view());
        if self.set.tracks.is_empty() {
            return iced::widget::stack![
                page,
                container(self.first_track())
                    .padding(iced::Padding { left: HEADER, ..Default::default() })
                    .center(Fill)
            ]
            .into();
        }
        page.into()
    }

    /// A project with nothing in it: what to add first.
    pub(super) fn first_track(&self) -> Element<'_, Message> {
        let choice = |title: &'static str, words: &'static str, m: Message| {
            button(column![text(title).size(15).font(SANS).color(TEXT()), dim(words)].spacing(4))
                .padding([12, 14])
                .width(176)
                .style(chip(false, VIOLET()))
                .on_press(m)
        };
        // A script that makes the song: it only has to be run.
        if !self.set.script.trim().is_empty() {
            return column![
                text("This song is written as a script").size(20).font(SANS).color(TEXT()),
                choice("Run it", "Its tracks appear here", Message::ScriptRun),
                text("Its words are in the Wish tab below. You can change them and run it again.")
                    .size(12)
                    .font(SANS)
                    .color(DIM()),
            ]
            .spacing(16)
            .align_x(Alignment::Center)
            .into();
        }
        column![
            text("What would you like to start with?").size(20).font(SANS).color(TEXT()),
            row![
                choice("Drums", "A kit and a grid to click", Message::AddTrack(Kind::Instrument, Instrument::kit())),
                choice(
                    "Synth",
                    "Basses, pads, leads",
                    Message::AddTrack(Kind::Instrument, Instrument::prism(Some("Pluck")))
                ),
                choice(
                    "Piano",
                    "Or sax, harp, organ",
                    Message::AddTrack(Kind::Instrument, Instrument::sampler("Grand piano"))
                ),
                choice("Record", "A voice or an instrument", Message::AddTrack(Kind::Audio, Instrument::kit())),
            ]
            .spacing(10),
            text("Or drag sound files here.").size(12).font(SANS).color(DIM()),
        ]
        .spacing(16)
        .align_x(Alignment::Center)
        .into()
    }

    fn add_bar(&self) -> Element<'_, Message> {
        let add =
            |label: &'static str, k: Kind, inst: Instrument| small(label, false, VIOLET(), Message::AddTrack(k, inst));
        container(
            column![
                dim("Add a track"),
                row![
                    add("Synth", Kind::Instrument, Instrument::prism(Some("Pluck"))),
                    add("Drums", Kind::Instrument, Instrument::kit()),
                    add("Piano", Kind::Instrument, Instrument::sampler("Grand piano")),
                    add("Audio", Kind::Audio, Instrument::kit()),
                ]
                .spacing(5),
                // What a first song has no use for waits to be asked for.
                if self.more_tracks {
                    row![
                        add("Group", Kind::Group, Instrument::kit()),
                        add("Shared effect", Kind::Return, Instrument::kit()),
                        self.early.has(Early::Film).then(|| small("Film…", false, MINT(), Message::FilmPick)),
                        small("Fewer", false, BLUE(), Message::MoreTracks(false)),
                    ]
                } else {
                    row![
                        small("Sound file…", false, MINT(), Message::ImportAudio),
                        small("From a song…", false, MINT(), Message::BringFind),
                        small("More…", false, BLUE(), Message::MoreTracks(true)),
                    ]
                }
                .spacing(5),
            ]
            .spacing(6),
        )
        .padding([7, 12])
        .height(ADD)
        .into()
    }

    fn track_header(&self, id: u64) -> Element<'_, Message> {
        let Some(t) = self.set.track(id) else { return Space::new().into() };
        let master = t.kind == Kind::Master;
        let color = track_color(t.color);
        let chosen = self.track == Some(id);
        let records = matches!(t.kind, Kind::Instrument | Kind::Audio);
        let fold = if t.folded { ">" } else { "v" };
        let top = row![
            (t.kind == Kind::Group).then(|| small(fold, false, VIOLET(), Message::Fold(id))),
            self.header_name(t),
            small("Mute", t.mute, AMBER(), Message::Mute(id)),
            (!master).then(|| small("Solo", t.solo, MINT(), Message::Solo(id))),
            records.then(|| small("Rec", t.arm, ROSE(), Message::Arm(id))),
        ]
        .spacing(3)
        .align_y(Alignment::Center);
        let second = (!master).then(|| {
            let more = button(icon(Icon::More, DIM())).padding([4, 7]).style(quiet(false, VIOLET()));
            row![self.what_it_plays(t), explained(more, Message::TrackMenu(id), Position::Bottom)]
                .spacing(4)
                .align_y(Alignment::Center)
        });
        let body = column![top].push(second).push(volume_and_pan(t));
        let header = row![
            Space::new().width(self.set.depth(id) as f32 * 10.0),
            container(Space::new()).width(if chosen { 3 } else { 2 }).height(Fill).style(lit(color, chosen)),
            body.spacing(5).padding([6, 8]).width(Fill),
        ];
        // Dragged, it goes up or down among the others.
        let carried = self.carry.is_some_and(|c| c.0 == id && c.1);
        let back = if chosen { self::color(0x10141f) } else { PANEL() };
        let back = if self.is_wishs(t) { super::neon::mix(back, color, WISHS) } else { back };
        let header =
            container(header).height(if master { LAST } else { ROW }).width(Fill).style(move |_| container::Style {
                background: Some(iced::Background::Color(back)),
                border: iced::Border {
                    color: if carried { TEXT() } else { LINE() },
                    width: if carried { 1.5 } else { 1.0 },
                    radius: 0.0.into(),
                },
                ..Default::default()
            });
        let area =
            iced::widget::mouse_area(header).on_press(Message::TrackHold(id)).on_right_press(Message::TrackMenu(id));
        if self.carry.is_some() {
            area.on_enter(Message::TrackOver(id))
                .on_release(Message::TrackDrop)
                .interaction(iced::mouse::Interaction::Grabbing)
                .into()
        } else if master {
            area.into()
        } else {
            area.interaction(iced::mouse::Interaction::Grab).into()
        }
    }

    /// A press on the name picks the track, as anywhere on its header; a double one renames it.
    fn header_name<'a>(&'a self, t: &'a Track) -> Element<'a, Message> {
        let id = t.id;
        if self.renaming == Some(id) {
            return text_input("Name", &t.name)
                .named("Track name")
                .id("rename")
                .on_input(move |s| Message::RenameTrack(id, s))
                .on_submit(Message::Rename(None))
                .on_escape(Message::NameBack)
                .font(SANS)
                .size(13)
                .padding([2, 4])
                .style(field)
                .width(Fill)
                .into();
        }
        let name = text(&t.name).size(13).font(SANS).wrapping(iced::widget::text::Wrapping::None);
        iced::widget::mouse_area(container(name).padding([3, 4]).width(Fill).clip(true))
            .on_press(Message::NamePress(id))
            .on_right_press(Message::TrackMenu(id))
            .into()
    }

    /// The sound a track plays, or what it records, to choose from. Of the others, only what they are.
    fn what_it_plays(&self, t: &Track) -> Element<'_, Message> {
        let id = t.id;
        match t.kind {
            Kind::Instrument => {
                // A plugin isn't among the choices, but it's still what's chosen.
                let list = pick_list(self.sound_menu(t), Some(t.sound()), move |c| pick_sound(id, c))
                    .named("Sound")
                    .text_size(11)
                    .font(SANS)
                    .padding([4, 7])
                    .width(Fill)
                    .style(picker);
                tip(list, "The sound this track plays. Click to pick another", "", Position::Top)
            }
            Kind::Audio => {
                let choices = self.record_choices(id);
                let now = self.records_now(t, &choices);
                let list = pick_list(choices, Some(now), move |c| Message::RecordFrom(id, c.0))
                    .named("Records from")
                    .text_size(11)
                    .font(SANS)
                    .padding([4, 7])
                    .width(Fill)
                    .style(picker);
                tip(list, "What this track records. Press Rec, then the red button", "", Position::Top)
            }
            Kind::Group => dim("Group").width(Fill).into(),
            Kind::Return => dim("Shared effect").width(Fill).into(),
            Kind::Master => dim("Master").width(Fill).into(),
        }
    }

    /// What a track's set to record, as it's called. It may not be there any more.
    fn records_now(&self, t: &Track, choices: &[Choice]) -> Choice {
        use crate::model::From;
        let name = match (choices.iter().find(|c| c.0 == t.from), t.from) {
            (Some(c), From::Out(..)) => c.1.clone(),
            // On its own, "Microphone" would seem to be what's heard on the track.
            (Some(c), _) => format!("Records: {}", c.1),
            (None, From::Out(..)) => "An output that isn't there".into(),
            (None, From::Net(i)) => match self.set.network.get(i as usize) {
                Some(n) => format!("Gone: {} from {}", n.what, n.who),
                None => "Records: Something that isn't there".into(),
            },
            (None, _) => "Records: An input that isn't there".into(),
        };
        Choice(t.from, name)
    }

    fn lane_header(&self, id: u64, target: &Target) -> Element<'_, Message> {
        let name = timeline::target_name(&self.set, id, target);
        let on = self.set.track(id).and_then(|t| t.lane(target)).is_none_or(|l| l.on);
        container(
            row![
                dim(name).width(Fill),
                small("On", on, AMBER(), Message::LaneOn(id, target.clone())),
                pick_list(SHAPES.iter().map(|s| s.0).collect::<Vec<_>>(), None::<&str>, {
                    let t = target.clone();
                    move |n: &str| match SHAPES.iter().position(|s| s.0 == n) {
                        Some(i) => Message::LaneShape(id, t.clone(), i),
                        None => Message::Noop,
                    }
                })
                .named("Draw a shape")
                .placeholder("Shape")
                .text_size(11)
                .width(64)
                .padding([4, 5])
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
}

pub fn color(hex: u32) -> iced::Color {
    super::style::ink(iced::Color::from_rgb8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8))
}

fn volume_and_pan<'a>(t: &Track) -> Element<'a, Message> {
    let id = t.id;
    let color = track_color(t.color);
    let volume = slider(-60.0..=6.0, t.volume, move |v| Message::Volume(id, v))
        .rests(t.usual_volume())
        .named("Volume")
        .shows(super::say::db)
        .step(0.5_f32)
        .on_release(Message::Released)
        .style(fader(color));
    let pan = slider(-1.0..=1.0, t.pan, move |v| Message::Pan(id, v))
        .named("Pan")
        .shows(super::say::side)
        .step(0.01_f32)
        .on_release(Message::Released)
        .style(either_way(color, (t.pan + 1.0) / 2.0))
        .width(52);
    let set_to = if t.volume <= -60.0 { "Silent".into() } else { format!("{:+.1}", t.volume) };
    row![
        say::place(Place::Control(id, Target::Volume), tip(volume, "Volume", "", Position::Bottom)),
        text(set_to).size(11).font(MONO).color(DIM()).width(34),
        say::place(Place::Control(id, Target::Pan), tip(pan, "Pan: left or right", "", Position::Bottom)),
    ]
    .spacing(6)
    .align_y(Alignment::Center)
    .into()
}
