// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The bar across the top: the project, undo, playing and recording, the speed, and the views. A
//! narrow window goes without what can be done without.

use iced::widget::tooltip::Position;
use iced::widget::{Row, Space, container, row, text};
use iced::{Alignment, Element, Fill};

use super::say::{button, pick_list, text_input};
use super::style::*;
use super::tips::{Icon, icon, tip, tool, tool_as};
use super::{App, Message, Tab, View};
use crate::time;

const VIEWS: [(&str, View); 6] = [
    ("Arrange", View::Arrange),
    ("Clips", View::Clips),
    ("Studio", View::Studio),
    ("Mixer", View::Mixer),
    ("Stage", View::Stage),
    ("Code", View::Score),
];

impl App {
    pub fn top_bar(&self) -> Element<'_, Message> {
        let wide = self.bar_is_wide();
        let files = row![
            word("Save", self.pointing_at(6), AMBER(), Message::Save),
            word("Export", false, MINT(), Message::Bounce),
            word("Find", false, VIOLET(), Message::OpenPalette),
            word("?", false, VIOLET(), Message::Help(Some(0))),
        ];
        let bar = row![
            self.project_name(),
            self.undo_buttons(),
            Space::new().width(Fill),
            self.play_buttons(),
            self.tempo_box(),
            self.place(),
            Space::new().width(Fill),
            self.view_buttons(),
            files.spacing(4),
        ];
        container(bar.spacing(if wide { 12 } else { 8 }).align_y(Alignment::Center))
            .padding([0, 12])
            .height(46)
            .center_y(46)
            .width(Fill)
            .style(panel)
            .into()
    }

    /// From 1400 the views are buttons, not a list, which takes the room again for a while.
    fn bar_is_wide(&self) -> bool {
        self.size.0 >= 1330.0 && !(1400.0..1460.0).contains(&self.size.0)
    }

    fn project_name(&self) -> Element<'_, Message> {
        let home = button(text("prismo").size(18).font(SANS).color(TEXT()))
            .padding(0)
            .style(|_, _| button::Style::default())
            .on_press(Message::ShowHome);
        let name = text_input("Project name", &self.set.name)
            .id("project-name")
            .on_input(Message::SetName)
            .on_submit(Message::Released)
            .on_escape(Message::NameBack)
            .font(SANS)
            .size(13)
            .width(if self.size.0 >= 1580.0 { 130 } else { 96 })
            .padding([4, 6])
            .style(field);
        row![
            tip(home, "The start screen: new projects and recent ones", "", Position::Bottom),
            tip(name, "The project's name. Click to change it", "", Position::Bottom),
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .into()
    }

    fn undo_buttons(&self) -> Element<'_, Message> {
        let h = &self.history;
        let undo = super::with(h.names().next(), h.done_to().next());
        let redo = super::with(h.redo_names().next(), h.redo_to().next());
        row![
            step_button(Icon::Undo, "Undo", undo, "Cmd+Z", Message::Undo),
            step_button(Icon::Redo, "Redo", redo, "Shift+Cmd+Z", Message::Redo),
        ]
        .spacing(4)
        .into()
    }

    fn play_buttons(&self) -> Element<'_, Message> {
        // It says what pressing it does: while it records, that's to stop.
        let (icon, does, color) = match (self.recording, self.playing) {
            (true, _) => (Icon::Stop, "Stop", ROSE()),
            (_, true) => (Icon::Pause, "Pause", MINT()),
            _ => (Icon::Play, "Play", AMBER()),
        };
        let lit = self.playing || self.recording || self.pointing_at(1);
        // With the first steps under it, what it says about itself would cover what they say.
        let play = tool_as(self.steps.is_none(), Some(icon), does, lit, color, Some(Message::TogglePlay));
        let recording = self.recording || self.taking_square();
        let clicking = self.set.metronome || self.clicking;
        let keys = if self.bar_is_wide() { "Keys" } else { "" };
        row![
            tool(Some(Icon::Start), "", false, VIOLET(), Some(Message::ToStart)),
            play,
            tool(Some(Icon::Stop), "", false, VIOLET(), Some(Message::Stop)),
            tool(Some(Icon::Record), "", recording, ROSE(), Some(Message::Record)),
            tool(Some(Icon::Loop), "", self.set.looping, VIOLET(), Some(Message::ToggleLoop)),
            tool(Some(Icon::Metronome), "", clicking, AMBER(), Some(Message::ToggleMetronome)),
            tool(Some(Icon::Keys), keys, self.piano_on(), AMBER(), Some(Message::TogglePiano)),
        ]
        .spacing(4)
        .into()
    }

    fn tempo_box(&self) -> Row<'_, Message> {
        let width = self.size.0;
        let tempo = text_input("", self.tempo_text())
            .named("Tempo")
            .on_input(Message::TempoInput)
            .on_submit(Message::TempoSubmit)
            .on_leave(Message::TempoSubmit, Message::DraftDrop)
            .font(MONO)
            .size(13)
            .width(58)
            .padding([4, 6])
            .style(field);
        // In place of "bpm", where there's not room for both.
        let name = (1460.0..1580.0).contains(&width).then(|| text("Speed").size(12).font(SANS).color(DIM()));
        let line = row![
            name,
            word("-", false, VIOLET(), Message::Nudge(-1.0)),
            tip(tempo, "Tempo: beats a minute. Type a number and press Enter", "", Position::Bottom),
            word("+", false, VIOLET(), Message::Nudge(1.0)),
        ]
        .spacing(4)
        .align_y(Alignment::Center);
        // The narrowest window goes without the rest. Tapping is T, and in Find too.
        if width < 1200.0 {
            return line;
        }
        // In time with others, there's nothing to tap out; and "Speed" has its room, where it's tight.
        let taps = self.lead_shown().is_none() && !(1400.0..1580.0).contains(&width);
        let (bar, ..) = time::bar_of(&self.set, self.playhead.max(0.0));
        let (num, den) = time::meter_at_bar(&self.set, bar);
        let meter = button(text(format!("{num}/{den}")).font(MONO).size(13))
            .padding([6, 0])
            .style(quiet(false, DIM()))
            .named("Beats in a bar")
            .on_press(Message::SetTab(Tab::Song));
        let about = "Beats in a bar (time signature). Press to change it, in Song below";
        line.push((width >= 1580.0).then(|| dim("bpm")))
            .push(taps.then(|| word("Tap", !self.taps_empty(), VIOLET(), Message::Tap)))
            .push(tip(meter, about, "", Position::Bottom))
    }

    /// Where the song is.
    fn place(&self) -> Element<'_, Message> {
        let (bar, beat, sixteenth) = time::position(&self.set, self.playhead);
        let secs = self.set.seconds(self.playhead.max(0.0));
        let clock = (self.size.0 >= 1580.0)
            .then(|| text(format!("{}:{:05.2}", (secs / 60.0) as i64, secs % 60.0)).font(MONO).size(12).color(DIM()));
        let place = row![text(format!("{bar:03}.{beat}.{sixteenth}")).font(MONO).size(15).color(TEXT()), clock];
        let about = "Where the playhead is: bar, beat, sixteenth; then minutes and seconds";
        tip(container(place.spacing(10).align_y(Alignment::Center)).padding([4, 6]), about, "", Position::Bottom)
    }

    fn view_buttons(&self) -> Element<'_, Message> {
        if self.size.0 >= 1400.0 {
            let buttons = VIEWS.map(|(name, view)| word(name, self.view == view, BLUE(), Message::SetView(view)));
            return row(buttons).spacing(3).into();
        }
        let now = VIEWS.iter().find(|v| v.1 == self.view).map(|v| v.0);
        let named = |name| VIEWS.iter().find(|v| v.0 == name).map_or(View::Arrange, |v| v.1);
        let list = pick_list(VIEWS.map(|v| v.0).to_vec(), now, move |name| Message::SetView(named(name)))
            .named("View")
            .text_size(12)
            .padding([4, 8])
            .style(picker);
        tip(list, "Ways of looking at the song", "", Position::Bottom)
    }
}

fn word<'a>(name: &'static str, on: bool, color: iced::Color, does: Message) -> Element<'a, Message> {
    tool(None, name, on, color, Some(does))
}

/// Undo or Redo. `what`: the step it would be, if there is one.
fn step_button<'a>(
    ic: Icon,
    verb: &'static str,
    what: Option<String>,
    key: &str,
    does: Message,
) -> Element<'a, Message> {
    let Some(what) = what else {
        let nothing = format!("Nothing to {}", verb.to_lowercase());
        return tip(tool(Some(ic), "", false, VIOLET(), None), nothing, "", Position::Bottom);
    };
    let about = super::tips::tip_for(&does).map_or("", |a| a.0);
    let step = button(container(icon(ic, TEXT())).center_y(16))
        .padding([5, 8])
        .style(quiet(false, VIOLET()))
        .named(ic.name())
        .about(about)
        .on_press(does);
    tip(step, format!("{verb}: {what}"), key, Position::Bottom)
}
