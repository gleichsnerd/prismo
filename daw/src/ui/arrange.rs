// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The arrangement view: the transport across the top, then the track headers beside the
//! ruler and lanes, and the footer.

use iced::widget::{Space, canvas, column, container, progress_bar, row, scrollable, text};
use iced::{Alignment, Element, Fill, Length};

use super::panel::pick_sound;
use super::say::{button, pick_list, slider, text_input};
use super::style::*;
use super::timeline::{self, ADD, LANE, LAST, ROW, RULER};
use super::tips::{Icon, explained, icon, tip, tool, tool_as};
use super::{App, Message, Tab, View};
use crate::model::{Instrument, Kind, Set, Target, Track};
use crate::time;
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
    // what's drawn already first, and an instrument's rarer controls last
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
fn quiet_at<'a>(label: &'static str, on: bool, accent: iced::Color, m: Message, at: Position) -> Element<'a, Message> {
    let b = button(text(label).size(12).font(SANS)).padding([4, 7]).style(quiet(on, accent));
    let b = if on || super::tips::stays(&m) { b.on(on) } else { b };
    explained(b, m, at)
}

/// An icon that does something, its tooltip left to whoever draws it.
fn tool_plain<'a>(ic: Icon, m: Message) -> Element<'a, Message> {
    let about = super::tips::tip_for(&m).map_or("", |a| a.0);
    button(container(icon(ic, TEXT())).center_y(16))
        .padding([5, 8])
        .style(quiet(false, VIOLET()))
        .named(ic.name())
        .about(about)
        .on_press(m)
        .into()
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

    pub fn transport(&self) -> Element<'_, Message> {
        let b = |label: &'static str, m: Message, on: bool, accent| tool(None, label, on, accent, Some(m));
        // a narrow window goes without what can be done without
        let wide = self.size.0 >= 1330.0 && !(1400.0..1460.0).contains(&self.size.0);
        let (bar, beat, six) = time::position(&self.set, self.playhead);
        let pos = format!("{bar:03}.{beat}.{six}");
        let secs = self.set.seconds(self.playhead.max(0.0));
        let clock = format!("{}:{:05.2}", (secs / 60.0) as i64, secs % 60.0);
        let (bar0, ..) = time::bar_of(&self.set, self.playhead.max(0.0));
        let (num, den) = time::meter_at_bar(&self.set, bar0);
        let logo = row![
            tip(
                button(text("prismo").size(18).font(SANS).color(TEXT()))
                    .padding(0)
                    .style(|_, _| button::Style::default())
                    .on_press(Message::ShowHome),
                "The start screen: new projects and recent ones",
                "",
                Position::Bottom,
            ),
            tip(
                text_input("Project name", &self.set.name)
                    .on_input(Message::SetName)
                    .on_submit(Message::Released)
                    .on_escape(Message::NameBack)
                    .font(SANS)
                    .size(13)
                    .width(if self.size.0 >= 1580.0 { 130 } else { 96 })
                    .padding([4, 6])
                    .style(field),
                "The project's name. Click to change it",
                "",
                Position::Bottom,
            ),
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        let undo = |ic: Icon, m: Message, what: Option<String>, key: &str, verb: &str| match what {
            Some(w) => tip(tool_plain(ic, m), format!("{verb}: {w}"), key, Position::Bottom),
            None => tip(
                tool(Some(ic), "", false, VIOLET(), None),
                format!("Nothing to {}", verb.to_lowercase()),
                "",
                Position::Bottom,
            ),
        };
        let edits = row![
            undo(
                Icon::Undo,
                Message::Undo,
                super::with(self.history.names().next(), self.history.done_to().next()),
                "Cmd+Z",
                "Undo"
            ),
            undo(
                Icon::Redo,
                Message::Redo,
                super::with(self.history.redo_names().next(), self.history.redo_to().next()),
                "Shift+Cmd+Z",
                "Redo"
            ),
        ]
        .spacing(4);
        // (it says what pressing it does: while it records, that's to stop)
        let (icon, does, lit) = match (self.recording, self.playing) {
            (true, _) => (Icon::Stop, "Stop", ROSE()),
            (_, true) => (Icon::Pause, "Pause", MINT()),
            _ => (Icon::Play, "Play", AMBER()),
        };
        let transport = row![
            tool(Some(Icon::Start), "", false, VIOLET(), Some(Message::ToStart)),
            // (with the first steps under it, what it says about itself would cover what they say)
            tool_as(
                self.steps.is_none(),
                Some(icon),
                does,
                self.playing || self.recording || self.pointing_at(1),
                lit,
                Some(Message::TogglePlay),
            ),
            tool(Some(Icon::Stop), "", false, VIOLET(), Some(Message::Stop)),
            tool(Some(Icon::Record), "", self.recording || self.taking_square(), ROSE(), Some(Message::Record)),
            tool(Some(Icon::Loop), "", self.set.looping, VIOLET(), Some(Message::ToggleLoop)),
            tool(
                Some(Icon::Metronome),
                "",
                self.set.metronome || self.clicking,
                AMBER(),
                Some(Message::ToggleMetronome)
            ),
            tool(
                Some(Icon::Keys),
                if wide { "Keys" } else { "" },
                self.piano_on(),
                AMBER(),
                Some(Message::TogglePiano)
            ),
        ]
        .spacing(4);
        let mut tempo = row![
            // (in place of "bpm", where there's not room for both)
            (self.size.0 >= 1460.0 && self.size.0 < 1580.0).then(|| text("Speed").size(12).font(SANS).color(DIM())),
            b("-", Message::Nudge(-1.0), false, VIOLET()),
            tip(
                text_input("", self.tempo_text())
                    .named("Tempo")
                    .on_input(Message::TempoInput)
                    .on_submit(Message::TempoSubmit)
                    .on_leave(Message::TempoSubmit, Message::DraftDrop)
                    .font(MONO)
                    .size(13)
                    .width(58)
                    .padding([4, 6])
                    .style(field),
                "Tempo: beats a minute. Type a number and press Enter",
                "",
                Position::Bottom,
            ),
            b("+", Message::Nudge(1.0), false, VIOLET()),
        ]
        .spacing(4)
        .align_y(Alignment::Center);
        // the narrowest window goes without these (tapping is T, and in Find too)
        if self.size.0 >= 1200.0 {
            if self.size.0 >= 1580.0 {
                tempo = tempo.push(text("bpm").size(11).font(SANS).color(DIM()));
            }
            // (in time with others, there's nothing to tap out; and "Speed" has its room, where it's tight)
            if self.lead_shown().is_none() && !(1400.0..1580.0).contains(&self.size.0) {
                tempo = tempo.push(b("Tap", Message::Tap, !self.taps_empty(), VIOLET()));
            }
            tempo = tempo.push(tip(
                button(text(format!("{num}/{den}")).font(MONO).size(13))
                    .padding([6, 0])
                    .style(quiet(false, DIM()))
                    .named("Beats in a bar")
                    .on_press(Message::SetTab(Tab::Song)),
                "Beats in a bar (time signature). Press to change it, in Song below",
                "",
                Position::Bottom,
            ));
        }
        let mut place = row![text(pos).font(MONO).size(15).color(TEXT())].spacing(10).align_y(Alignment::Center);
        if self.size.0 >= 1580.0 {
            place = place.push(text(clock).font(MONO).size(12).color(DIM()));
        }
        let position = tip(
            container(place).padding([4, 6]),
            "Where the playhead is: bar, beat, sixteenth; then minutes and seconds",
            "",
            Position::Bottom,
        );
        let all = [
            ("Arrange", View::Arrange),
            ("Clips", View::Clips),
            ("Studio", View::Studio),
            ("Mixer", View::Mixer),
            ("Stage", View::Stage),
            ("Code", View::Score),
        ];
        let views: Element<_> = if self.size.0 >= 1400.0 {
            row(all.into_iter().map(|(n, v)| b(n, Message::SetView(v), self.view == v, BLUE()))).spacing(3).into()
        } else {
            tip(
                pick_list(
                    all.map(|a| a.0).to_vec(),
                    all.into_iter().find(|a| a.1 == self.view).map(|a| a.0),
                    move |n: &str| {
                        Message::SetView(all.into_iter().find(|a| a.0 == n).map(|a| a.1).unwrap_or(View::Arrange))
                    },
                )
                .named("View")
                .text_size(12)
                .padding([4, 8])
                .style(picker),
                "Ways of looking at the song",
                "",
                Position::Bottom,
            )
        };
        let files = row![
            b("Save", Message::Save, self.pointing_at(6), AMBER()),
            b("Export", Message::Bounce, false, MINT()),
            b(if wide { "Find" } else { "Find" }, Message::OpenPalette, false, VIOLET()),
            b("?", Message::Help(Some(0)), false, VIOLET()),
        ]
        .spacing(4);
        container(
            row![
                logo,
                edits,
                Space::new().width(Fill),
                transport,
                tempo,
                position,
                Space::new().width(Fill),
                views,
                files
            ]
            .spacing(if wide { 12 } else { 8 })
            .align_y(Alignment::Center),
        )
        .padding([0, 12])
        .height(46)
        .center_y(46)
        .width(Fill)
        .style(panel)
        .into()
    }

    pub fn arrange_view(&self) -> Element<'_, Message> {
        let rows = self.rows();
        // (down to the panel, however few tracks there are)
        let h = timeline::height(&rows).max(self.lanes_h());
        // the ruler row: the grid and zoom controls over the headers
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
                text("Snap to").size(11).font(SANS).color(DIM()),
                tip(snap, "What clips line up with as you move them. Hold Alt to move freely", "", Position::Bottom),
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
            track: self.track,
            recording: self.recording_span(),
            waves: self.recording_waves(),
            holding: self.holding.clone(),
        })
        .width(Fill)
        .height(h);
        // (only what's in sight, and a little more: a hundred tracks' menus take long to lay out)
        let mut heads = column![];
        for r in &rows {
            if r.y > seen.1 || r.y + r.h < seen.0 {
                heads = heads.push(Space::new().width(HEADER).height(r.h));
                continue;
            }
            heads = heads.push(match &r.lane {
                None => super::say::group(
                    self.set.track(r.track).map_or(String::new(), |t| format!("Track {}", t.name)),
                    self.track_header(r.track),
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
            button(
                column![text(title).size(15).font(SANS).color(TEXT()), text(words).size(11).font(SANS).color(DIM())]
                    .spacing(4),
            )
            .padding([12, 14])
            .width(176)
            .style(chip(false, VIOLET()))
            .on_press(m)
        };
        // a script that makes the song: it only has to be run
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
                text("Add a track").size(11).font(SANS).color(DIM()),
                row![
                    add("Synth", Kind::Instrument, Instrument::prism(Some("Pluck"))),
                    add("Drums", Kind::Instrument, Instrument::kit()),
                    add("Piano", Kind::Instrument, Instrument::sampler("Grand piano")),
                    add("Audio", Kind::Audio, Instrument::kit()),
                ]
                .spacing(5),
                // (what a first song has no use for waits to be asked for)
                if self.more_tracks {
                    row![
                        add("Group", Kind::Group, Instrument::kit()),
                        add("Shared effect", Kind::Return, Instrument::kit()),
                        small("Film…", false, MINT(), Message::FilmPick),
                        small("Fewer", false, BLUE(), Message::MoreTracks(false)),
                    ]
                } else {
                    row![
                        small("Sound file…", false, MINT(), Message::ImportAudio),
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
        let tc = track_color(t.color);
        let selected = self.track == Some(id);
        let depth = self.set.depth(id) as f32;
        let h = if t.kind == Kind::Master { LAST } else { ROW };
        let mut top = row![];
        if t.kind == Kind::Group {
            top = top.push(small(if t.folded { ">" } else { "v" }, false, VIOLET(), Message::Fold(id)));
        }
        // a press on the name picks the track, as anywhere on its header; a double one renames it
        let name: Element<_> = if self.renaming == Some(id) {
            text_input("Name", &t.name)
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
                .into()
        } else {
            iced::widget::mouse_area(
                container(text(&t.name).size(13).font(SANS).wrapping(iced::widget::text::Wrapping::None))
                    .padding([3, 4])
                    .width(Fill)
                    .clip(true),
            )
            .on_press(Message::NamePress(id))
            .on_right_press(Message::TrackMenu(id))
            .into()
        };
        top = top.push(name);
        top = top.push(small("Mute", t.mute, AMBER(), Message::Mute(id)));
        if t.kind != Kind::Master {
            top = top.push(small("Solo", t.solo, MINT(), Message::Solo(id)));
        }
        if matches!(t.kind, Kind::Instrument | Kind::Audio) {
            top = top.push(small("Rec", t.arm, ROSE(), Message::Arm(id)));
        }
        let top = top.spacing(3).align_y(Alignment::Center);
        let second: Element<_> = match t.kind {
            Kind::Instrument => {
                // a plugin isn't among the choices, but it's still what's chosen
                let selected = Some(t.sound());
                pick_list(self.sound_menu(t), selected, move |c| pick_sound(id, c))
                    .named("Sound")
                    .text_size(11)
                    .font(SANS)
                    .padding([4, 7])
                    .width(Fill)
                    .style(picker)
                    .into()
            }
            Kind::Audio => {
                let all = self.record_choices(id);
                let now = all.iter().find(|c| c.0 == t.from).cloned().unwrap_or_else(|| {
                    let gone = match t.from {
                        crate::model::From::Out(..) => "An output that isn't there".into(),
                        crate::model::From::Net(i) => match self.set.network.get(i as usize) {
                            Some(n) => format!("Gone: {} from {}", n.what, n.who),
                            None => "Something that isn't there".into(),
                        },
                        _ => "An input that isn't there".into(),
                    };
                    Choice(t.from, gone)
                });
                // (on its own, "Microphone" would seem to be what's heard on the track)
                let now = match now.0 {
                    crate::model::From::Out(..) => now,
                    _ if now.1.starts_with("Gone: ") => now,
                    _ => Choice(now.0, format!("Records: {}", now.1)),
                };
                pick_list(all, Some(now), move |c| Message::RecordFrom(id, c.0))
                    .named("Records from")
                    .text_size(11)
                    .font(SANS)
                    .padding([4, 7])
                    .width(Fill)
                    .style(picker)
                    .into()
            }
            k => text(match k {
                Kind::Audio => "Audio",
                Kind::Group => "Group",
                Kind::Return => "Shared effect",
                _ => "Master",
            })
            .size(11)
            .font(SANS)
            .color(DIM())
            .into(),
        };
        let more = explained(
            button(icon(Icon::More, DIM())).padding([4, 7]).style(quiet(false, VIOLET())),
            Message::TrackMenu(id),
            Position::Bottom,
        );
        let second: Element<_> = if t.kind == Kind::Audio {
            tip(second, "What this track records. Press Rec, then the red button", "", Position::Top)
        } else if t.kind == Kind::Instrument {
            tip(second, "The sound this track plays. Click to pick another", "", Position::Top)
        } else {
            container(second).width(Fill).into()
        };
        let second_row = row![second, more].spacing(4).align_y(Alignment::Center);
        let faders = row![
            tip(
                slider(-60.0..=6.0, t.volume, move |v| Message::Volume(id, v))
                    .rests(t.usual_volume())
                    .named("Volume")
                    .shows(super::say::db)
                    .step(0.5_f32)
                    .on_release(Message::Released)
                    .style(fader(tc)),
                "Volume",
                "",
                Position::Bottom,
            ),
            text(if t.volume <= -60.0 { "Silent".into() } else { format!("{:+.1}", t.volume) })
                .size(11)
                .font(MONO)
                .color(DIM())
                .width(34),
            tip(
                slider(-1.0..=1.0, t.pan, move |v| Message::Pan(id, v))
                    .named("Pan")
                    .shows(super::say::side)
                    .step(0.01_f32)
                    .on_release(Message::Released)
                    .style(fader(tc))
                    .width(52),
                "Pan: left or right",
                "",
                Position::Bottom,
            ),
        ]
        .spacing(6)
        .align_y(Alignment::Center);
        let body = if t.kind == Kind::Master { column![top, faders] } else { column![top, second_row, faders] };
        let strip = row![
            Space::new().width(depth * 10.0),
            container(Space::new()).width(if selected { 3 } else { 2 }).height(Fill).style(lit(tc, selected)),
            body.spacing(5).padding([6, 8]).width(Fill),
        ];
        let bg = if selected { color(0x10141f) } else { PANEL() };
        // (dragged, it goes up or down among the others)
        let carried = self.carry.is_some_and(|c| c.0 == id && c.1);
        let area = iced::widget::mouse_area(container(strip).height(h).width(Fill).style(move |_| {
            iced::widget::container::Style {
                background: Some(iced::Background::Color(bg)),
                border: iced::Border {
                    color: if carried { TEXT() } else { LINE() },
                    width: if carried { 1.5 } else { 1.0 },
                    radius: 0.0.into(),
                },
                ..Default::default()
            }
        }))
        .on_press(Message::TrackHold(id))
        .on_right_press(Message::TrackMenu(id));
        if self.carry.is_some() {
            area.on_enter(Message::TrackOver(id))
                .on_release(Message::TrackDrop)
                .interaction(iced::mouse::Interaction::Grabbing)
                .into()
        } else if t.kind == Kind::Master {
            area.into()
        } else {
            area.interaction(iced::mouse::Interaction::Grab).into()
        }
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

    /// What the chosen notes are, and what's to be done with them.
    fn about_notes(&self) -> Option<String> {
        if self.recording
            || self.on_drum_grid()
            || !self.on_notes()
            || !matches!(self.view, View::Arrange | View::Clips)
        {
            return None;
        }
        let (_, c) = self.open_clip()?;
        let chord = self.chord_in_hand();
        Some(match (&self.notes[..], chord) {
            ([], _) => return None,
            ([one], Some((_, Some(name)))) => format!(
                "This note's {}, in the chord {name}. Drag it to move it, and Delete takes it out. “Change the notes…” has other chords that fit.",
                super::roll::key_name(c.notes.get(*one)?.key)
            ),
            (all, Some((of, Some(name)))) if all.len() == of.len() => {
                format!("That's {name}. Drag a note to move the whole chord. “Change the notes…” has others that fit.")
            }
            ([one], _) => format!(
                "This note's {}. Drag it to move it, or its end to make it longer. The arrow keys move it too, and Delete takes it out.",
                super::roll::key_name(c.notes.get(*one)?.key)
            ),
            (all, _) => format!(
                "{} notes picked. Drag one to move them all. The arrow keys move them too, and Delete takes them out.",
                all.len()
            ),
        })
    }

    pub fn footer(&self) -> Element<'_, Message> {
        let kind = self.track.and_then(|id| self.set.track(id)).map(|t| t.kind);
        let hint = match (self.view, self.tab, self.panel && self.open.is_some()) {
            _ if self.recording && self.piano_on() => {
                "Recording. Play with the letters: A is the first note. The space bar stops."
            }
            _ if self.recording => "Recording. Press the red button again, or the space bar, to stop.",
            (View::Mixer, ..) => {
                "Drag a fader, or double-click it to put it back. Click a track's name to see its effects, double-click to rename it, or drag it along."
            }
            (View::Studio, ..)
                if self
                    .track
                    .and_then(|t| self.set.track(t))
                    .is_some_and(|t| super::studio::as_it_came(t).is_some()) =>
            {
                "Your changes are kept with this song. Save this sound to use it in others."
            }
            (View::Studio, ..) if self.piano_on() && self.key_now().is_some() => {
                "Turn a dial or drag the picture, and listen. The marked keys go with your song."
            }
            (View::Studio, ..) => "Turn a dial or drag the picture, and listen. Play with your computer's keys.",
            (View::Clips, Tab::Browse, _) if self.panel => {
                "Click a name to hear it, double-click to add it, or drag it onto a square. Type to search."
            }
            (View::Clips, ..) if self.set.tracks.iter().all(|t| t.slots.is_empty()) => {
                "Click a square to put a clip in it, or press the red button and play one in. Clips go round and round."
            }
            (View::Clips, Tab::Editor, true)
                if self.open_clip().is_some_and(|(_, c)| c.notes.is_empty() && c.audio.is_none()) =>
            {
                "Click in the clip below to add notes, or press the red button and play them."
            }
            (View::Clips, ..) if self.empty_square().is_some() => {
                "Press the red button to record into this square, or right-click it for more."
            }
            (View::Clips, ..) if self.grid_going() => {
                "Like it? Press the red button, and what you start and stop here is laid out as a song in Arrange."
            }
            (View::Clips, ..) => "Press the arrow to start a clip, or the clip to change it. Its \u{2026} has more.",
            (View::Stage, ..) => {
                "Play your song live: jump between its parts, and drag in the box to change the sound."
            }
            (View::Score, ..) => "The song as code: change it and run it, or copy it somewhere.",
            (_, Tab::Editor, true) if self.on_drum_grid() => {
                "Click a square for a hit, or drag along a row for several. Drag along the numbers to loop just those beats."
            }
            (_, Tab::Editor, true)
                if self.open_clip().is_some_and(|(_, c)| c.audio.is_some() && !c.takes.is_empty()) =>
            {
                "Pick the take that plays. For only part of it, drag across that part of the wave first."
            }
            (_, Tab::Editor, true) if self.open_clip().is_some_and(|(_, c)| c.audio.is_some()) => {
                "Drag across part of the wave to take it out. Scroll to zoom in. Double-click a moment to pin it to a beat."
            }
            (_, Tab::Editor, true) if self.key_now().is_some() => {
                "Click to add a note: the coloured rows go with your song. Double-click one to delete it. Drag a box to pick several."
            }
            (_, Tab::Editor, true) => {
                "Click to add a note, and double-click it to delete it. Drag a box round several to pick them."
            }
            (_, Tab::Browse, _) if self.panel => {
                "Click a name to hear it, double-click to add it, or drag it onto the song. Type to search."
            }
            (_, Tab::Song, _) if self.panel => "What goes for the whole song: its speed, its beat and its parts.",
            (_, Tab::Script, _) if self.panel => "Music written as code. Press Run to hear it with the song.",
            (_, Tab::History, _) if self.panel => "Go back to before anything you've done, or open an earlier save.",
            (_, Tab::Setup, _) if self.panel => "Where sound comes out and goes in, keyboards, plugins and the look.",
            _ if self.set.tracks.is_empty() => "Add a track to start, or drop a sound file on the window.",
            _ if kind == Some(Kind::Audio) => {
                "Press the red button to record on the chosen track. Rec picks out several."
            }
            _ => "Double-click a row to add a clip. A track and a chosen clip each have a \u{2026} for more",
        };
        // with a note in hand, it's about that one
        let hint = self.about_notes().unwrap_or_else(|| hint.into());
        // no sound is the first thing to put right, so it stays until it is
        let silent: Element<_> = if self.output.is_none() {
            tip(
                button(text("No sound. Fix it").size(11).font(SANS))
                    .padding([4, 8])
                    .style(chip(true, AMBER()))
                    .on_press(Message::SetTab(Tab::Setup)),
                "Prismo can't find anything to play through. Setup has the choices",
                "",
                Position::Top,
            )
        } else {
            Space::new().into()
        };
        let hushed = self.hushed().map(|what| {
            tip(
                button(text(format!("{what}. Hear all")).size(11).font(SANS))
                    .padding([4, 8])
                    .style(chip(true, AMBER()))
                    .on_press(Message::HearAll),
                "Solo on a track silences the others, and Mute silences that one. This puts them all back",
                "",
                Position::Top,
            )
        });
        // more than fits comes out as crackling, and whoever hears it can't tell what from
        let loud = self.too_loud().map(|_| {
            tip(
                button(text("Too loud, so it crackles. Turn it down").size(11).font(SANS))
                    .padding([4, 8])
                    .style(chip(true, AMBER()))
                    .on_press(Message::TurnDown),
                "All the tracks together are more than fits. This turns Master down by just enough",
                "",
                Position::Top,
            )
        });
        // the timeline goes by in silence while the grid has its tracks, and the way back is on another page
        let taken = (self.playing && self.view == View::Arrange && self.grid_going()).then(|| {
            tip(
                button(text("Playing from Clips. Back to the song").size(11).font(SANS))
                    .padding([4, 8])
                    .style(chip(true, AMBER()))
                    .on_press(Message::GridSong),
                "Clips started or stopped on the Clips page play instead of what's here. This hands their tracks back",
                "",
                Position::Top,
            )
        });
        // these are set elsewhere, and show only while they change what happens
        let on = |label, m, c| small_at(label, true, c, m, Position::Top);
        let mut set = row![];
        if self.set.punch {
            set = set.push(on("Records in the loop", Message::TogglePunch, ROSE()));
        }
        if self.auto_mode != super::AutoMode::Read {
            set = set.push(on("Records knobs", Message::AutoSet(super::AutoMode::Read), AMBER()));
        }
        if let Some(crate::together::Lead::Link(l)) = &self.lead_shown() {
            // (and how many others)
            const SAYS: [&str; 9] =
                ["Link", "Link 1", "Link 2", "Link 3", "Link 4", "Link 5", "Link 6", "Link 7", "Link 8+"];
            set = set.push(on(SAYS[l.others().min(8)], Message::KeepTime(super::With::Alone), MINT()));
        }
        // (they make way for a message there'd be no room for: that's gone again in a moment)
        let wide = |chars: usize| chars as f32 * 6.0;
        let beside = wide(self.hushed().map_or(0, |h| h.len() + 14))
            + if self.output.is_none() { 110.0 } else { 0.0 }
            + if self.too_loud().is_some() { 250.0 } else { 0.0 }
            + if self.loose().is_empty() { 0.0 } else { 135.0 }
            + if self.played_over().is_empty() { 0.0 } else { 95.0 };
        let tight = (self.size.0 - 700.0 - beside - 300.0) * 2.0 < wide(self.status.chars().count());
        let set = (self.status.is_empty() || !tight).then(|| set.spacing(4));
        let (m, s, i) = self.lufs;
        let tab = |label: &'static str, t: Tab| {
            quiet_at(label, self.panel && self.tab == t, BLUE(), Message::SetTab(t), Position::Top)
        };
        let tabs = row![
            tab("Browse", Tab::Browse),
            tab("Sound & effects", Tab::Devices),
            tab("Clip", Tab::Editor),
            tab("Song", Tab::Song),
            tab("Wish", Tab::Script),
            tab("History", Tab::History),
            tab("Setup", Tab::Setup),
            quiet_at(if self.panel { "Hide" } else { "Show" }, false, VIOLET(), Message::TogglePanel, Position::Top),
        ]
        .spacing(4);
        let master = self.plan.slots.len().saturating_sub(1);
        let (ml, mr) = self.meters.get(master).copied().unwrap_or((0.0, 0.0));
        container(
            row![
                tabs,
                // one thing at a time: what's just happened, or else what there is to do here. It gives
                // way to the buttons beside it, which can't be read if they aren't there
                if self.status.is_empty() {
                    Element::from(text(hint).size(11).font(SANS).color(DIM()).width(Fill))
                } else {
                    let c = if bad_news(&self.status) { AMBER() } else { MINT() };
                    let said = text(self.status.clone()).size(11).font(SANS).color(c).width(Fill);
                    // (all of it, where there's not the room)
                    if tight { tip(said, self.status.clone(), "", Position::Top) } else { said.into() }
                },
                (!self.played_over().is_empty()).then(|| small_at("Only the new", true, MINT(), Message::OnlyNew, Position::Top)),
                // (a sound that's just been picked is what's being tried, before the part it plays)
                match self.next_sound() {
                    Some(_) => Some(small_at("Next sound", true, MINT(), Message::NextSound, Position::Top)),
                    None => self.another().map(|_| small_at("Another one", true, MINT(), Message::AnotherOne, Position::Top)),
                },
                (!self.loose().is_empty()).then(|| small_at("Tidy what I played", true, MINT(), Message::InTime, Position::Top)),
                self.just_made().then(|| small_at("Show it", true, MINT(), Message::ShowMade, Position::Top)),
                taken,
                hushed,
                loud,
                set,
                silent,
                // (how loud it is belongs with mixing, and how hard the computer works only matters near the end of it)
                (self.view == View::Mixer && i > -69.0).then(|| tip(
                    text(format!("{i:.1} LUFS"))
                        .size(11)
                        .font(MONO)
                        .color(if s > -9.0 { AMBER() } else { DIM() }),
                    format!(
                        "How loud the song is so far. Streaming sites play at about -14. Now: {m:.0}, last 3 seconds: {s:.0}"
                    ),
                    "",
                    Position::Top,
                )),
                (self.load > 0.6).then(|| tip(
                    text(format!("Computer {:.0}% busy", self.load * 100.0)).size(11).font(SANS).color(AMBER()),
                    "How hard the sound is working the computer. Near 100% it crackles: freeze a track, or raise the buffer: Setup, More settings",
                    "",
                    Position::Top,
                )),
                column![
                    progress_bar(0.0..=1.0, super::widgets::meter_norm(ml)).girth(3).length(110),
                    progress_bar(0.0..=1.0, super::widgets::meter_norm(mr)).girth(3).length(110),
                ]
                .spacing(2),
            ]
            .spacing(14)
            .align_y(Alignment::Center),
        )
        // (two lines of words fit, and it's no taller for them: nothing above moves as they change)
        .height(29.6)
        .align_y(Alignment::Center)
        .padding([0, 12])
        .clip(true)
        .width(Fill)
        .style(panel)
        .into()
    }
}

pub fn color(hex: u32) -> iced::Color {
    super::style::ink(iced::Color::from_rgb8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8))
}

/// Whether a status line says something went wrong.
pub(super) fn bad_news(s: &str) -> bool {
    ["Can't", "Couldn't", "The file was damaged", "No ", "It has no", "Nothing", "Save the project first"]
        .iter()
        .any(|w| s.starts_with(w))
}
