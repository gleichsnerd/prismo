// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The bottom panel: a page each for the chosen track's sound and effects, the open clip, the song, and so on.
//! Each page is a file of its own here; this one has the frame round them, and what several of them use.

mod browse;
mod clip;
mod effects;
mod export;
mod find;
mod history;
mod motion;
mod script;
mod setup;
mod song;
mod sound;
mod start;

use iced::widget::canvas::{self, Frame, Geometry, Path, Stroke, Text};
use iced::widget::{Space, container, row, scrollable, text};
use iced::{Alignment, Element, Fill, Length, Point, Rectangle, Renderer, Size, Theme, mouse};

pub(super) use self::history::ago;
pub(super) use self::setup::SAME;
use self::sound::plugin_key;
use super::arrange::{color, small};
use super::grid::Hit;
use super::roll;
use super::say::{button, pick_list, slider, text_input};
use super::style::*;
use super::tips::tip;
use super::widgets::{KNOB_H, Knob};
use super::*;
use crate::model::{Device, Kind, Source, Target, Track, Wave};
use crate::params::ParamSpec;
use crate::preview::Hear;
use iced::widget::tooltip::Position;

pub const PANEL_H: f32 = 330.0;

impl App {
    /// How tall it is: less beside the faders in a small window, which need the room more.
    pub fn panel_h(&self) -> f32 {
        if self.view == super::View::Mixer && self.size.1 < 800.0 { 220.0 } else { PANEL_H }
    }

    pub fn panel_view(&self) -> Element<'_, Message> {
        let body = match self.tab {
            Tab::Devices => self.devices_tab(),
            Tab::Editor => self.editor_tab(),
            Tab::Song => self.song_tab(),
            Tab::Script => self.script_tab(),
            Tab::Setup => self.setup_tab(),
            Tab::History => self.history_tab(),
            Tab::Browse => self.browse_tab(),
        };
        let name = match self.tab {
            Tab::Devices => "Sound and effects",
            Tab::Editor => "Clip",
            Tab::Song => "Song",
            Tab::Script => "Wish",
            Tab::Setup => "Setup",
            Tab::History => "History",
            Tab::Browse => "Browse",
        };
        super::say::group(name, container(body).height(self.panel_h()).width(Fill).style(panel))
    }

    /// Scrolls the row to its end, where what moves the knobs is.
    pub(crate) fn show_motion(&self) -> iced::Task<Message> {
        iced::widget::operation::snap_to("devices", scrollable::RelativeOffset { x: 1.0, y: 0.0 })
    }

    /// Scrolls the row of effects so the newest is in view, with the effects to add beside it.
    pub(crate) fn show_newest(&self, track: u64) -> iced::Task<Message> {
        let Some(t) = self.set.track(track) else { return iced::Task::none() };
        let x = (20.0 + self.before_effects(t) + self.effects_w(t) - self.size.0).max(0.0);
        iced::widget::operation::scroll_to("devices", scrollable::AbsoluteOffset { x, y: 0.0 })
    }

    /// Scrolls Browse's list so what's being heard is in the middle.
    pub(crate) fn show_heard(&self) -> iced::Task<Message> {
        let Some(h) = &self.heard else { return iced::Task::none() };
        let Some(i) = self.can_hear().iter().position(|x| *x == h.what) else { return iced::Task::none() };
        // Plugins are listed between the instruments and the files.
        let between = match h.what {
            Hear::File(_) if self.browse_shelf == "All" => self.found.len(),
            Hear::File(_) if self.browse_shelf == "Starred" => {
                self.found.iter().filter(|p| self.shows_star(&plugin_key(p))).count()
            }
            _ => 0,
        };
        let y = ((i + between) as f32 * 25.0 - (self.panel_h() - 60.0) / 2.0).max(0.0);
        iced::widget::operation::scroll_to("browse-list", scrollable::AbsoluteOffset { x: 0.0, y })
    }
}

fn section(c: iced::widget::Column<'_, Message>) -> iced::widget::Container<'_, Message> {
    container(scrollable(c)).padding(12).width(Fill).height(Fill)
}

/// The last thing in a track's menu of sounds: all the others.
pub(super) const MORE: &str = "More sounds…";

/// What picking something in that menu does.
pub(super) fn pick_sound(track: u64, picked: String) -> Message {
    if picked == MORE { Message::MoreSounds(track) } else { Message::SetInstrument(track, picked) }
}

/// What a card in front of the page looks like.
pub(super) fn before(_: &iced::Theme) -> iced::widget::container::Style {
    iced::widget::container::Style {
        background: Some(iced::Background::Color(color(0x10131a))),
        border: iced::Border { color: VIOLET(), width: 1.0, radius: 10.0.into() },
        ..Default::default()
    }
}

/// A stretch of the song in words: "bar 2", "bars 2 to 3", or to the beat if it isn't whole bars.
pub(super) fn stretch(set: &crate::model::Set, from: f64, to: f64) -> String {
    use crate::time::bar_of;
    let (a, a0, _) = bar_of(set, from + 1e-6);
    let (b, b0, _) = bar_of(set, to + 1e-6);
    if (from - a0).abs() < 1e-3 && (to - b0).abs() < 1e-3 {
        // It goes up to bar b, not through it.
        return if b == a + 1 { format!("bar {}", a + 1) } else { format!("bars {} to {b}", a + 1) };
    }
    let at = |bar, beat: f64| {
        let n = (beat + 1.0 + 1e-3).floor();
        format!("bar {} beat {n}", bar + 1)
    };
    format!("{} to {}", at(a, from - a0), at(b, to - b0))
}

/// The kind of part a track most likely wants.
pub(super) fn part_for(t: &Track) -> crate::patterns::Part {
    use crate::patterns::Part;
    // These play a note at a time.
    const ONE: [&str; 5] = ["Lead", "Real · Saxophone", "Real · Recorder", "Real · Ocarina", "Real · Harmonica"];
    let sound = t.instrument.label();
    match &t.instrument {
        crate::model::Instrument::Kit { .. } => Part::Drums,
        _ if sound.starts_with("Bass") => Part::Bass,
        _ if t.name.starts_with(Part::Melody.name()) || ONE.iter().any(|o| sound.starts_with(o)) => Part::Melody,
        _ => Part::Chords,
    }
}

/// What there is ready-made for a track.
pub(super) fn ready_made(t: &Track) -> &'static str {
    use crate::patterns::Part;
    match part_for(t) {
        Part::Drums => "Start with a beat",
        Part::Bass => "Start with a line",
        Part::Chords => "Start with chords",
        Part::Melody => "Start with a tune",
    }
}

/// A line that says what something's for.
fn note<'a>(s: &'a str) -> Element<'a, Message> {
    text(s).size(11).font(SANS).color(DIM()).into()
}

fn card<'a>(body: impl Into<Element<'a, Message>>, width: f32) -> Element<'a, Message> {
    container(body)
        .padding(10)
        .width(width)
        .height(Fill)
        .style(|_| iced::widget::container::Style {
            background: Some(iced::Background::Color(color(0x0e1118))),
            border: iced::Border { color: LINE(), width: 1.0, radius: 8.0.into() },
            ..Default::default()
        })
        .into()
}

/// A heading in Setup.
fn heading<'a>(t: &'static str) -> Element<'a, Message> {
    container(text(t).size(11).font(SANS).color(VIOLET()))
        .padding(iced::Padding { top: 6.0, ..Default::default() })
        .into()
}

/// A setting: its name, its control, and what to know about it.
pub(super) fn line<'a>(name: &'static str, what: Element<'a, Message>, words: &'static str) -> Element<'a, Message> {
    row![text(name).size(12).font(SANS).color(TEXT()).width(110), what, text(words).size(11).font(SANS).color(DIM()),]
        .spacing(10)
        .align_y(Alignment::Center)
        .into()
}
