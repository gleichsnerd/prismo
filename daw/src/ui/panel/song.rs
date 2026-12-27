// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Song: its speeds, bars, parts, mixes and key.

use super::motion::RECORD;
use iced::widget::column;

use super::*;

impl App {
    pub(super) fn song_tab(&self) -> Element<'_, Message> {
        let mut tempos = column![
            row![
                text("Speed").size(11).font(SANS).color(DIM()).width(Fill),
                small("+ Change here", false, AMBER(), Message::AddTempo)
            ]
            .align_y(Alignment::Center),
            note("To speed up or slow down part-way: click there on the ruler, then press + Change here."),
            text(format!("From the start: {:.1} BPM", self.set.tempo)).size(12).font(SANS),
        ]
        .spacing(6);
        for (i, c) in self.set.tempo_changes.iter().enumerate() {
            let bpm = format!("{:.1}", c.bpm);
            let beat = crate::time::said(&self.set, c.beat);
            let (b2, t2) = (beat.clone(), bpm.clone());
            tempos = tempos.push(
                row![
                    text("From bar").size(11).font(SANS).color(DIM()),
                    self.written(format!("tempo bar {i}"), "From bar", &beat, |v| Message::TempoAt(i, v, t2.clone()))
                        .size(12)
                        .width(60)
                        .padding([2, 4])
                        .style(field),
                    self.written(format!("tempo {i}"), "Tempo from there", &bpm, |v| Message::TempoAt(
                        i,
                        b2.clone(),
                        v
                    ))
                    .size(12)
                    .width(60)
                    .padding([2, 4])
                    .style(field),
                    text("BPM").size(11).font(SANS).color(DIM()),
                    small("Gradually", c.smooth, MINT(), Message::TempoSmooth(i)),
                    small("x", false, ROSE(), Message::RemoveTempo(i)),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
        }
        let bpb: Vec<String> = (1..=12).map(|n| format!("{n}/4")).collect();
        let mut meters = column![
            row![
                text("Beats in a bar").size(11).font(SANS).color(DIM()).width(Fill),
                small("+ Change here", false, BLUE(), Message::AddMeter)
            ]
            .align_y(Alignment::Center),
            note("The time signature. Most songs are in 4/4, and a waltz is in 3/4."),
            row![
                text("From the start").size(12).font(SANS),
                pick_list(bpb, Some(format!("{}/4", self.set.beats_per_bar)), |s: String| Message::BeatsPerBar(
                    s.split('/').next().and_then(|n| n.parse().ok()).unwrap_or(4)
                ))
                .named("Time signature")
                .text_size(12)
                .padding([4, 7])
                .style(picker),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ]
        .spacing(6);
        for (i, m) in self.set.meters.iter().enumerate() {
            let (bar, num, den) = (format!("{}", m.bar + 1), format!("{}", m.num), format!("{}", m.den));
            let (b1, n1, d1) = (bar.clone(), num.clone(), den.clone());
            let (b2, n2, d2) = (bar.clone(), num.clone(), den.clone());
            meters = meters.push(
                row![
                    text("bar").size(11).font(SANS).color(DIM()),
                    self.written(format!("meter bar {i}"), "Bar", &bar, |v| Message::MeterAt(
                        i,
                        v,
                        n1.clone(),
                        d1.clone()
                    ))
                    .size(12)
                    .width(44)
                    .padding([2, 4])
                    .style(field),
                    self.written(format!("meter {i}"), "Beats in a bar", &num, |v| Message::MeterAt(
                        i,
                        b1.clone(),
                        v,
                        d2.clone()
                    ))
                    .size(12)
                    .width(36)
                    .padding([2, 4])
                    .style(field),
                    text("/").size(12),
                    self.written(format!("meter of {i}"), "Kind of beat", &den, |v| Message::MeterAt(
                        i,
                        b2.clone(),
                        n2.clone(),
                        v
                    ))
                    .size(12)
                    .width(36)
                    .padding([2, 4])
                    .style(field),
                    small("x", false, ROSE(), Message::RemoveMeter(i)),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
        }
        let mut markers = column![
            row![
                text("Parts of the song").size(11).font(SANS).color(DIM()).width(Fill),
                small("+ Name a part here", false, MINT(), Message::AddMarker(self.playhead))
            ]
            .align_y(Alignment::Center),
            note("Name the verse or the chorus, and jump to it here or on the Stage."),
            self.a_loop().then(|| {
                row![
                    small("Make it a song", false, MINT(), Message::MakeSong),
                    note("Lays your loop out with a start, a main part, a break and an end."),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
            }),
        ]
        .spacing(6);
        for (i, m) in self.set.markers.iter().enumerate() {
            let (bar, beat, _) = crate::time::position(&self.set, m.beat);
            markers = markers.push(
                row![
                    small("Play", false, MINT(), Message::Launch(i)),
                    text(if beat == 1 { format!("bar {bar}") } else { format!("bar {bar}.{beat}") })
                        .size(11)
                        .font(MONO)
                        .color(DIM())
                        .width(64),
                    text_input("", &m.name)
                        .named("Part name")
                        .id(part_box(i))
                        .on_input(move |v| Message::RenameMarker(i, v))
                        .on_submit(Message::Released)
                        .on_escape(Message::NameBack)
                        .size(12)
                        .width(150)
                        .padding([2, 4])
                        .style(field),
                    small("x", false, ROSE(), Message::RemoveMarker(i)),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
        }
        markers = markers.push(
            row![
                text("Saved mixes").size(11).font(SANS).color(DIM()).width(Fill),
                small("+ Save this mix", false, VIOLET(), Message::SnapshotTake)
            ]
            .align_y(Alignment::Center),
        );
        markers = markers.push(note("Every fader and effect as it is now, to come back to."));
        for (i, m) in self.set.snapshots.iter().enumerate() {
            markers = markers.push(
                row![
                    small("Use", false, VIOLET(), Message::SnapshotLaunch(i)),
                    text_input("", &m.name)
                        .named("Mix name")
                        .on_input(move |v| Message::SnapshotRename(i, v))
                        .on_submit(Message::Released)
                        .on_escape(Message::NameBack)
                        .size(12)
                        .width(Fill)
                        .padding([2, 4])
                        .style(field),
                    small("x", false, ROSE(), Message::SnapshotRemove(i)),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
        }
        let counts: Vec<String> = ["Off", "1 bar", "2 bars", "4 bars"].iter().map(|s| s.to_string()).collect();
        let cur = Some(match self.set.count_in {
            0 => "Off".to_string(),
            1 => "1 bar".to_string(),
            n => format!("{n} bars"),
        });
        const NOTES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
        let mut tunings = vec![USUAL.to_string()];
        tunings.extend(crate::tuning::BUILT_IN.iter().map(|t| t.0.to_string()));
        let tuning = self.set.tuning.as_ref().map_or(USUAL.to_string(), |t| t.name.clone());
        if !tunings.contains(&tuning) {
            tunings.push(tuning.clone());
        }
        tunings.push(SCALA.into());
        let feel = column![
            text("Feel and recording").size(11).font(SANS).color(DIM()),
            self.song_key_name().map(|key| {
                row![
                    text("Key").size(12).font(SANS).width(80),
                    small("Lower", false, MINT(), Message::ShiftSong(-1)),
                    text(key).size(12).font(SANS).width(56).align_x(Alignment::Center),
                    small("Higher", false, MINT(), Message::ShiftSong(1)),
                ]
                .spacing(4)
                .align_y(Alignment::Center)
            }),
            crate::edit::left_behind_key(&self.set).then(|| {
                row![Space::new().width(80), small("Recordings too", true, MINT(), Message::ShiftSung)].spacing(4)
            }),
            row![
                text("Swing").size(12).font(SANS).width(80),
                slider(0.0..=1.0, self.set.swing, Message::Swing)
                    .rests(0.0)
                    .named("Swing")
                    .shows(say::percent)
                    .step(0.01_f32)
                    .on_release(Message::Released)
                    .style(fader(AMBER()))
                    .width(160),
                text(format!("{:.0}%", self.set.swing * 100.0)).size(11).font(MONO),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            row![
                text("Count-in").size(12).font(SANS).width(80),
                pick_list(counts, cur, |s: String| Message::CountIn(
                    s.chars().next().and_then(|c| c.to_digit(10)).unwrap_or(0)
                ))
                .named("Count-in")
                .text_size(12)
                .padding([4, 7])
                .style(picker),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            row![
                text("Tuning").size(12).font(SANS).width(80),
                pick_list(tunings, Some(tuning), Message::Tuning)
                    .named("Tuning")
                    .text_size(12)
                    .padding([4, 7])
                    .width(210)
                    .style(picker),
                self.set.tuning.as_ref().map(|t| {
                    pick_list(NOTES, Some(NOTES[(t.root % 12) as usize]), |n| {
                        Message::TuningRoot(NOTES.iter().position(|x| *x == n).unwrap_or(0) as u8)
                    })
                    .named("Tuned from")
                    .text_size(12)
                    .padding([4, 7])
                    .style(picker)
                }),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            row![
                text("Knob moves").size(12).font(SANS).width(80),
                pick_list(AutoMode::ALL.map(|m| m.words()), Some(self.auto_mode.words()), |w| {
                    Message::AutoSet(AutoMode::ALL.into_iter().find(|m| m.words() == w).unwrap_or(AutoMode::Read))
                })
                .named("Knob moves")
                .text_size(12)
                .padding([4, 7])
                .style(picker),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            row![
                text("Record").size(12).font(SANS).width(80),
                pick_list(RECORD, Some(RECORD[self.set.punch as usize]), |w| Message::PunchSet(w == RECORD[1]))
                    .named("Record")
                    .text_size(12)
                    .padding([4, 7])
                    .style(picker),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ]
        .spacing(8);
        row![section(tempos), section(meters), section(markers), section(feel)].spacing(4).into()
    }
}
