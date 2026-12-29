// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The window to choose another song's tracks in.

use iced::widget::column;

use super::*;
use crate::bring::{self, Other};

impl App {
    pub fn bring_view<'a>(&'a self, other: &'a Other) -> Element<'a, Message> {
        let line = |words: String, color| text(words).size(12).font(SANS).color(color);
        let mut rows = column![].spacing(4).width(Fill);
        for t in other.tracks() {
            rows = rows.push(track_row(other, t));
        }
        let all = other.tracks().all(|t| other.picked.contains(&t.id));
        let head = row![
            text(format!("Bring in from {}", other.name)).size(18).font(SANS).color(TEXT()),
            Space::new().width(Fill),
            if all {
                small("None", false, VIOLET(), Message::BringAll(false))
            } else {
                small("All", false, VIOLET(), Message::BringAll(true))
            },
        ]
        .align_y(Alignment::Center);
        let what = row![
            small("With what's on them", !other.bare, MINT(), Message::BringBare(false)),
            small("Only their sounds and effects", other.bare, MINT(), Message::BringBare(true)),
        ]
        .spacing(6);
        let mut page = column![head, scrollable(rows).height(Length::Shrink), what].spacing(12);
        for words in self.about_bringing(other) {
            page = page.push(line(words, DIM()));
        }
        let mut missed = bring::missed(&other.song, &other.picked);
        let more = missed.len().saturating_sub(3);
        missed.truncate(3);
        for words in missed {
            page = page.push(line(format!("{words}, which isn't chosen"), AMBER()));
        }
        if more > 0 {
            page = page.push(line(format!("And {more} more like that"), AMBER()));
        }
        page = page.push(other.left.clone().map(|words| line(words, AMBER())));
        let n = other.picked.len();
        let go = match n {
            0 => "Choose a track",
            1 => "Bring it in",
            _ => "Bring them in",
        };
        page = page.push(
            row![
                Space::new().width(Fill),
                small("Cancel", false, VIOLET(), Message::BringOff),
                tips::tool(None, go, n > 0, MINT(), (n > 0).then_some(Message::BringIn)),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        );
        container(page)
            .padding(18)
            .width(560)
            .max_height((self.size.1 - 110.0).max(300.0))
            .style(|_| container::Style {
                background: Some(iced::Background::Color(color(0x10131a))),
                border: iced::Border { color: VIOLET(), width: 1.0, radius: 10.0.into() },
                ..Default::default()
            })
            .into()
    }

    /// What comes with them, and at what speed.
    fn about_bringing(&self, other: &Other) -> Vec<String> {
        let mut out = vec![];
        let come = bring::along(&other.song, &other.picked);
        let come = come.iter().filter_map(|t| other.song.track(*t));
        let shared: Vec<&str> = come.filter(|t| t.kind == Kind::Return).map(|t| t.name.as_str()).collect();
        if !shared.is_empty() {
            out.push(format!("With the shared effects they go through: {}", shared.join(", ")));
        }
        let (there, here) = (other.song.tempo, self.set.tempo);
        let empty = self.set.tracks.iter().all(|t| t.clips.is_empty() && t.slots.is_empty());
        if !other.bare && !empty && (there - here).abs() > 0.05 {
            out.push(format!(
                "{} goes at {}. Here, what you bring goes at {}, as this song does",
                other.name,
                speed(there),
                speed(here)
            ));
        }
        out
    }
}

fn speed(bpm: f64) -> String {
    format!("{bpm:.1}").trim_end_matches(".0").to_string()
}

fn track_row<'a>(other: &Other, t: &'a Track) -> Element<'a, Message> {
    let on = other.picked.contains(&t.id);
    let clips = t.clips.len() + t.slots.len();
    let is = match t.kind {
        Kind::Group => "Group".to_string(),
        Kind::Audio => "Recordings".into(),
        _ => t.sound(),
    };
    let layers = other.song.layers(t.id).count();
    let has = match (clips, layers) {
        (_, 1) => "1 layer".to_string(),
        (_, n) if n > 1 => format!("{n} layers"),
        (0, _) if t.kind == Kind::Group => String::new(),
        (0, _) => "empty".into(),
        (1, _) => "1 clip".into(),
        (n, _) => format!("{n} clips"),
    };
    let tick = text(if on { "✓" } else { "" }).size(13).font(SANS).color(MINT()).width(14);
    let mark = container(Space::new()).width(4).height(16).style({
        let c = track_color(t.color);
        move |_| container::Style { background: Some(iced::Background::Color(c)), ..Default::default() }
    });
    let line = row![
        tick,
        Space::new().width(other.song.depth(t.id) as f32 * 14.0),
        mark,
        text(&t.name).size(13).font(SANS).color(TEXT()).width(Fill),
        dim(is.clone()),
        dim(has).width(56).align_x(Alignment::End),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    button(line)
        .padding([6, 10])
        .width(Fill)
        .style(chip(on, MINT()))
        .named(t.name.clone())
        .about(is)
        .on(on)
        .on_press(Message::BringPick(t.id))
        .into()
}
