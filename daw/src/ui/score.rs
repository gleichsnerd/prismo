// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Score: the song as a Wish document. The set's tracks and devices, then each section (from a
//! marker to the next) as the code that writes its clips. Live values sit beside it, the
//! section playing is lit, and the whole of it can go to the Wish tab or a .wish file: run, it
//! builds the song again.

use iced::widget::{column, container, row, scrollable, text};
use iced::{Alignment, Element, Fill};

use super::arrange::small;
use super::style::*;
use super::{App, Message};

impl App {
    pub fn score_view(&self) -> Element<'_, Message> {
        let parts = crate::script::describe(&self.set);
        let whole: String = parts.iter().map(|(_, b)| b.as_str()).collect::<Vec<_>>().join("\n");
        let playing = self.section_playing();
        let playing_name = format!("{playing} · ");
        let mut doc = column![
            row![
                text("SCORE · the song as Wish").size(9).font(SANS).color(DIM()).width(Fill),
                small("Open in the Wish tab", false, VIOLET(), Message::UseScript(whole.clone())),
                small("Save as .wish…", false, MINT(), Message::SaveWish(whole)),
            ]
            .spacing(6)
            .align_y(Alignment::Center)
        ]
        .spacing(10);
        for (i, (name, body)) in parts.iter().enumerate() {
            let lit = i > 0 && self.playing && name.starts_with(&playing_name);
            let marker = self.set.markers.iter().position(|m| name.starts_with(&m.name));
            let mut head = row![text(name.clone()).size(13).font(SANS).color(if lit { AMBER() } else { TEXT() }).width(Fill)]
                .spacing(6)
                .align_y(Alignment::Center);
            if let Some(m) = marker {
                head = head.push(small("Launch", false, AMBER(), Message::Launch(m)));
            }
            let lines = body.lines().count();
            doc = doc.push(
                container(
                    column![
                        head,
                        text(body.trim_end().to_string()).size(12).font(MONO).color(if lit { TEXT() } else { DIM() }),
                        text(format!("{lines} lines")).size(9).font(SANS).color(DIM()),
                    ]
                    .spacing(6),
                )
                .padding(12)
                .width(Fill)
                .style(move |_| iced::widget::container::Style {
                    background: Some(iced::Background::Color(LANE_BG())),
                    border: iced::Border {
                        color: if lit { AMBER() } else { LINE() },
                        width: 1.0,
                        radius: 8.0.into(),
                    },
                    ..Default::default()
                }),
            );
        }
        // live values beside it
        let mut live = column![text("LIVE").size(9).font(SANS).color(DIM())].spacing(6);
        for (si, t) in self.set.tracks.iter().enumerate() {
            let (l, r) = self.meters.get(si).copied().unwrap_or((0.0, 0.0));
            let peak = l.max(r);
            let db = if peak > 1e-5 { 20.0 * peak.log10() } else { -70.0 };
            live = live.push(
                row![
                    text(t.name.clone()).size(12).font(SANS).width(Fill),
                    text(format!("{:+.1} dB", t.volume)).size(11).font(MONO).color(DIM()),
                    text(format!("{db:.0}")).size(11).font(MONO).color(if db > -6.0 { AMBER() } else { MINT() }),
                ]
                .spacing(8),
            );
        }
        let (bar, beat, _) = crate::time::position(&self.set, self.playhead);
        live = live.push(text(format!("{bar}.{beat}")).size(14).font(MONO).color(AMBER()));
        row![
            scrollable(container(doc).padding(14)).width(Fill).height(Fill),
            container(live).width(240).padding(14),
        ]
        .into()
    }

    /// The name of the section the playhead is in (as `describe` names them).
    fn section_playing(&self) -> String {
        let mut best = ("Start".to_string(), f64::MIN);
        for m in &self.set.markers {
            if m.beat <= self.playhead + 1e-6 && m.beat >= best.1 {
                best = (m.name.clone(), m.beat);
            }
        }
        best.0
    }
}
