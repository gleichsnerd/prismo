// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The export window.

use iced::widget::column;

use super::*;

impl App {
    /// The tracks that are muted, and so won't be in a file, by name.
    pub(super) fn left_out(&self) -> Option<String> {
        if self.hushed().is_some() {
            return None;
        }
        let of: Vec<&str> =
            self.set.tracks.iter().filter(|t| t.mute && !t.clips.is_empty()).map(|t| t.name.as_str()).collect();
        (!of.is_empty()).then(|| of.join(", "))
    }

    /// Export: the song or the loop, a format, a loudness, then where.
    pub fn export_view(&self) -> Element<'_, Message> {
        use crate::export::{Format, Range};
        let o = self.export.unwrap_or_default();
        let formats: Vec<&'static str> = Format::ALL.iter().map(|f| f.name()).collect();
        let lufs = vec![
            "Off".to_string(),
            "-14 LUFS (streaming)".into(),
            "-16 LUFS (podcasts)".into(),
            "-23 LUFS (broadcast)".into(),
            "-9 LUFS (loud)".into(),
        ];
        let cur_lufs = Some(match o.lufs {
            None => "Off".to_string(),
            Some(v) => {
                lufs.iter().find(|l| l.starts_with(&format!("{v:.0} "))).cloned().unwrap_or(format!("{v:.0} LUFS"))
            }
        });
        let rates = vec![44100u32, 48000, 88200, 96000];
        let label = |t: &str| text(t.to_string()).size(11).font(SANS).color(DIM()).width(90);
        let bar = |b: f64| crate::time::bar_of(&self.set, b).0 + 1;
        let mut purposes = row![].spacing(8);
        for (i, f) in crate::export::FOR.iter().enumerate() {
            purposes = purposes.push(
                button(
                    column![
                        text(f.name).size(14).font(SANS).color(TEXT()),
                        text(f.words).size(11).font(SANS).color(DIM())
                    ]
                    .spacing(4),
                )
                .padding(12)
                .width(Fill)
                .height(74)
                .style(chip(f.is(&o), MINT()))
                .on(f.is(&o))
                .on_press(Message::ExportFor(i)),
            );
        }
        let mut page = column![
            text("Export your song").size(18).font(SANS).color(TEXT()),
            text("What's it for?").size(12).font(SANS).color(DIM()),
            purposes,
            self.set.all_tracks().all(|t| t.clips.is_empty()).then(|| {
                let grid = crate::edit::only_in_grid(&self.set);
                let why = if grid {
                    "Your music's in Clips, and the file is made from the timeline."
                } else {
                    "There's nothing on the timeline yet, so the file would be silent."
                };
                row![
                    text(why).size(12).font(SANS).color(AMBER()),
                    grid.then(|| small("Make it a song", true, MINT(), Message::MakeSong)),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
            }),
            // What was only for listening, and would be found out too late.
            self.hushed().map(|what| {
                row![
                    text(format!("{what}, and it'd be the same in the file.")).size(12).font(SANS).color(AMBER()),
                    small("Hear all", false, AMBER(), Message::HearAll),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
            }),
            self.left_out().map(|who| text(format!("Left out, being muted: {who}")).size(12).font(SANS).color(DIM())),
            // Asked only when it makes a difference: the loop may be all there is.
            (self.set.loop_start > 1e-6 || self.set.loop_end < self.set.length() - 1e-6 || o.range == Range::Loop)
                .then(|| {
                    row![
                        label("How much"),
                        small("The whole song", o.range == Range::Song, VIOLET(), Message::ExportRange(false)),
                        small(
                            format!(
                                "Only the loop (bars {} to {})",
                                bar(self.set.loop_start),
                                bar((self.set.loop_end - 1e-6).max(self.set.loop_start))
                            ),
                            o.range == Range::Loop,
                            VIOLET(),
                            Message::ExportRange(true)
                        ),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center)
                }),
        ]
        .spacing(12);
        if self.export_more {
            page = page.push(
                row![
                    label("Format"),
                    pick_list(formats, Some(o.format.name()), |n: &str| Message::ExportFormat(n.into()))
                        .named("Format")
                        .text_size(12)
                        .padding([4, 7])
                        .style(picker),
                    pick_list(rates, Some(o.rate), Message::ExportRate)
                        .named("Sample rate")
                        .text_size(12)
                        .padding([4, 7])
                        .style(picker),
                    small("Dither", o.dither, MINT(), Message::ExportDither),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
            page = page.push(
                row![
                    label("Loudness"),
                    pick_list(lufs, cur_lufs, Message::ExportLufs)
                        .named("Loudness")
                        .text_size(12)
                        .padding([4, 7])
                        .style(picker),
                    text("Turned up or down to this. The loudest moments are held, so it never crackles")
                        .size(11)
                        .font(SANS)
                        .color(DIM()),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
        }
        let outside: Vec<&str> = self
            .set
            .tracks
            .iter()
            .filter(|t| !t.mute && !t.clips.is_empty())
            .filter(|t| matches!(t.instrument, crate::model::Instrument::Gear { .. }) && t.kind == Kind::Instrument)
            .map(|t| t.name.as_str())
            .collect();
        if !outside.is_empty() {
            page = page.push(
                text(format!(
                    "{} plays on your own gear, so it won't be in the file. Record it first: its Record it button is under Sound & effects",
                    outside.join(" and ")
                ))
                .size(12)
                .font(SANS)
                .color(AMBER()),
            );
        }
        page = page.push(
            row![
                small(
                    if self.export_more { "Fewer choices" } else { "More choices" },
                    false,
                    VIOLET(),
                    Message::ExportMore
                ),
                small("Each track separately…", false, VIOLET(), Message::ExportStems),
                Space::new().width(Fill),
                small("Cancel", false, VIOLET(), Message::ExportClose),
                tips::tool(None, "Export…", true, MINT(), Some(Message::ExportGo)),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        );
        container(page)
            .padding(18)
            .width(680)
            .style(|_| iced::widget::container::Style {
                background: Some(iced::Background::Color(color(0x10131a))),
                border: iced::Border { color: VIOLET(), width: 1.0, radius: 10.0.into() },
                ..Default::default()
            })
            .into()
    }
}
