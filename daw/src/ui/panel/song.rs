// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Song: its speeds, bars, parts, mixes and key.

use iced::widget::{Column, column};

use super::motion::RECORD;
use super::*;
use crate::time;

impl App {
    pub(super) fn song_tab(&self) -> Element<'_, Message> {
        let parts = self.parts().extend(self.mixes());
        row![section(self.speeds()), section(self.meters()), section(parts), section(self.feel())].spacing(4).into()
    }

    fn speeds(&self) -> Column<'_, Message> {
        let mut list = column![
            title("Speed", small("+ Change here", false, AMBER(), Message::AddTempo)),
            dim("To speed up or slow down part-way: click there on the ruler, then press + Change here."),
            text(format!("From the start: {:.1} BPM", self.set.tempo)).size(12).font(SANS),
        ]
        .spacing(6);
        for (i, change) in self.set.tempo_changes.iter().enumerate() {
            let (bar, bpm) = (time::said(&self.set, change.beat), format!("{:.1}", change.bpm));
            let set_bar = {
                let bpm = bpm.clone();
                move |v| Message::TempoAt(i, v, bpm.clone())
            };
            let set_bpm = {
                let bar = bar.clone();
                move |v| Message::TempoAt(i, bar.clone(), v)
            };
            list = list.push(entry(row![
                dim("From bar"),
                self.box_for(format!("tempo bar {i}"), "From bar", &bar, 60, set_bar),
                self.box_for(format!("tempo {i}"), "Tempo from there", &bpm, 60, set_bpm),
                dim("BPM"),
                small("Gradually", change.smooth, MINT(), Message::TempoSmooth(i)),
                small("x", false, ROSE(), Message::RemoveTempo(i)),
            ]));
        }
        list
    }

    fn meters(&self) -> Column<'_, Message> {
        let choices: Vec<String> = (1..=12).map(|n| format!("{n}/4")).collect();
        let beats = |s: String| s.split('/').next().and_then(|n| n.parse().ok()).unwrap_or(4);
        let from_the_start =
            pick_list(choices, Some(format!("{}/4", self.set.beats_per_bar)), move |s| Message::BeatsPerBar(beats(s)))
                .named("Time signature")
                .text_size(12)
                .padding([4, 7])
                .style(picker);
        let mut list = column![
            title("Beats in a bar", small("+ Change here", false, BLUE(), Message::AddMeter)),
            dim("The time signature. Most songs are in 4/4, and a waltz is in 3/4."),
            row![text("From the start").size(12).font(SANS), from_the_start].spacing(8).align_y(Alignment::Center),
        ]
        .spacing(6);
        for (i, change) in self.set.meters.iter().enumerate() {
            let now = [change.bar + 1, change.num, change.den].map(|n| n.to_string());
            // Each box changes its own of the three, and leaves the others.
            let set = |which: usize| {
                let now = now.clone();
                move |v| {
                    let mut new = now.clone();
                    new[which] = v;
                    let [bar, num, den] = new;
                    Message::MeterAt(i, bar, num, den)
                }
            };
            list = list.push(entry(row![
                dim("bar"),
                self.box_for(format!("meter bar {i}"), "Bar", &now[0], 44, set(0)),
                self.box_for(format!("meter {i}"), "Beats in a bar", &now[1], 36, set(1)),
                text("/").size(12),
                self.box_for(format!("meter of {i}"), "Kind of beat", &now[2], 36, set(2)),
                small("x", false, ROSE(), Message::RemoveMeter(i)),
            ]));
        }
        list
    }

    fn parts(&self) -> Column<'_, Message> {
        let lay_out = self.a_loop().then(|| {
            row![
                small("Make it a song", false, MINT(), Message::MakeSong),
                dim("Lays your loop out with a start, a main part, a break and an end."),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
        });
        let mut list = column![
            title("Parts of the song", small("+ Name a part here", false, MINT(), Message::AddMarker(self.playhead)),),
            dim("Name the verse or the chorus, and jump to it here or on the Stage."),
            lay_out,
        ]
        .spacing(6);
        for (i, part) in self.set.markers.iter().enumerate() {
            let at = match time::position(&self.set, part.beat) {
                (bar, 1, _) => format!("bar {bar}"),
                (bar, beat, _) => format!("bar {bar}.{beat}"),
            };
            let name = text_input("", &part.name)
                .named("Part name")
                .id(part_box(i))
                .on_input(move |v| Message::RenameMarker(i, v))
                .on_submit(Message::Released)
                .on_escape(Message::NameBack)
                .size(12)
                .width(150)
                .padding([2, 4])
                .style(field);
            list = list.push(entry(row![
                small("Play", false, MINT(), Message::Launch(i)),
                text(at).size(11).font(MONO).color(DIM()).width(64),
                name,
                small("x", false, ROSE(), Message::RemoveMarker(i)),
            ]));
        }
        list
    }

    fn mixes(&self) -> Vec<Element<'_, Message>> {
        let mut list = vec![
            title("Saved mixes", small("+ Save this mix", false, VIOLET(), Message::SnapshotTake)),
            dim("Every fader and effect as it is now, to come back to.").into(),
        ];
        for (i, mix) in self.set.snapshots.iter().enumerate() {
            let name = text_input("", &mix.name)
                .named("Mix name")
                .on_input(move |v| Message::SnapshotRename(i, v))
                .on_submit(Message::Released)
                .on_escape(Message::NameBack)
                .size(12)
                .width(Fill)
                .padding([2, 4])
                .style(field);
            list.push(entry(row![
                small("Use", false, VIOLET(), Message::SnapshotLaunch(i)),
                name,
                small("x", false, ROSE(), Message::SnapshotRemove(i)),
            ]));
        }
        list
    }

    fn feel(&self) -> Column<'_, Message> {
        let swing = slider(0.0..=1.0, self.set.swing, Message::Swing)
            .rests(0.0)
            .named("Swing")
            .shows(say::percent)
            .step(0.01_f32)
            .on_release(Message::Released)
            .style(fader(AMBER()))
            .width(160);
        const COUNTS: [(&str, u32); 4] = [("Off", 0), ("1 bar", 1), ("2 bars", 2), ("4 bars", 4)];
        let bars = |word| COUNTS.iter().find(|c| c.0 == word).map_or(0, |c| c.1);
        let count = COUNTS.iter().find(|c| c.1 == self.set.count_in).map(|c| c.0);
        let mode = |word| AutoMode::ALL.into_iter().find(|m| m.words() == word).unwrap_or(AutoMode::Read);
        column![
            dim("Feel and recording"),
            self.key_line(),
            self.song_mood().map(|(_, minor)| {
                let turn = if minor { "Make it major" } else { "Make it minor" };
                row![Space::new().width(80), small(turn, false, MINT(), Message::TurnSong(!minor))].spacing(4)
            }),
            crate::edit::left_behind_key(&self.set).then(|| {
                row![Space::new().width(80), small("Recordings too", true, MINT(), Message::ShiftSung)].spacing(4)
            }),
            setting(
                "Swing",
                row![swing, text(format!("{:.0}%", self.set.swing * 100.0)).size(11).font(MONO)]
                    .spacing(8)
                    .align_y(Alignment::Center),
            ),
            setting(
                "Count-in",
                pick_list(COUNTS.map(|c| c.0), count, move |w| Message::CountIn(bars(w)))
                    .named("Count-in")
                    .text_size(12)
                    .padding([4, 7])
                    .style(picker),
            ),
            setting("Tuning", self.tuning_lists()),
            setting(
                "Knob moves",
                pick_list(AutoMode::ALL.map(|m| m.words()), Some(self.auto_mode.words()), move |w| {
                    Message::AutoSet(mode(w))
                })
                .named("Knob moves")
                .text_size(12)
                .padding([4, 7])
                .style(picker),
            ),
            setting(
                "Record",
                pick_list(RECORD, Some(RECORD[self.set.punch as usize]), |w| Message::PunchSet(w == RECORD[1]))
                    .named("Record")
                    .text_size(12)
                    .padding([4, 7])
                    .style(picker),
            ),
        ]
        .spacing(8)
    }

    /// The song's key, to go up or down from. Once it's known.
    fn key_line(&self) -> Option<Element<'_, Message>> {
        let key = self.song_key_name()?;
        let line = row![
            text("Key").size(12).font(SANS).width(80),
            small("Lower", false, MINT(), Message::ShiftSong(-1)),
            text(key).size(12).font(SANS).width(56).align_x(Alignment::Center),
            small("Higher", false, MINT(), Message::ShiftSong(1)),
        ];
        Some(line.spacing(4).align_y(Alignment::Center).into())
    }

    fn tuning_lists(&self) -> Element<'_, Message> {
        let now = self.set.tuning.as_ref().map_or(USUAL.to_string(), |t| t.name.clone());
        let mut all = vec![USUAL.to_string()];
        all.extend(crate::tuning::BUILT_IN.iter().map(|t| t.0.to_string()));
        if !all.contains(&now) {
            all.push(now.clone());
        }
        all.push(SCALA.into());
        let root = self.set.tuning.as_ref().map(|t| {
            pick_list(roll::NAMES, Some(roll::NAMES[(t.root % 12) as usize]), |n| {
                Message::TuningRoot(roll::NAMES.iter().position(|x| *x == n).unwrap_or(0) as u8)
            })
            .named("Tuned from")
            .text_size(12)
            .padding([4, 7])
            .style(picker)
        });
        let tuning = pick_list(all, Some(now), Message::Tuning)
            .named("Tuning")
            .text_size(12)
            .padding([4, 7])
            .width(210)
            .style(picker);
        row![tuning, root].spacing(8).align_y(Alignment::Center).into()
    }

    /// A small box to type a number in.
    fn box_for<'a>(
        &'a self,
        id: String,
        name: &'static str,
        now: &str,
        width: u32,
        set: impl Fn(String) -> Message + 'a,
    ) -> Element<'a, Message> {
        self.written(id, name, now, set).size(12).width(width).padding([2, 4]).style(field).into()
    }
}

/// The top of a list: what's in it, and the button that adds to it.
fn title<'a>(name: &'static str, add: Element<'a, Message>) -> Element<'a, Message> {
    say::place(Place::Setting(Tab::Song, name), row![dim(name).width(Fill), add].align_y(Alignment::Center))
}

fn entry(line: iced::widget::Row<'_, Message>) -> Element<'_, Message> {
    line.spacing(6).align_y(Alignment::Center).into()
}

fn setting<'a>(name: &'static str, control: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    let line = row![text(name).size(12).font(SANS).width(80), control.into()];
    say::place(Place::Setting(Tab::Song, name), line.spacing(8).align_y(Alignment::Center))
}
