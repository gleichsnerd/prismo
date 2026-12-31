// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Find: every command, by what it's called or what's asked for.

use iced::widget::column;

use super::*;

impl App {
    pub fn palette_view(&self) -> Element<'_, Message> {
        let (q, at) = self.palette.clone().unwrap_or_default();
        let (list, how) = palette::find(self, &q);
        let mut items = column![].spacing(2);
        let note = match how {
            palette::How::Found => None,
            palette::How::Near => Some("Nothing is called quite that. Did you mean one of these?"),
            palette::How::Lost if self.offer.is_some() => Some("Nothing here is called that. Try fewer letters."),
            palette::How::Lost => Some("Nothing is called that. Try another word, or start from one of these:"),
        };
        if let Some(n) = note {
            items = items.push(container(text(n).size(12).font(SANS).color(DIM())).padding([4, 10]));
        }
        for (i, (name, keys, _)) in list.iter().enumerate().take(palette::SHOWN) {
            items = items.push(
                button(row![
                    text(name.clone()).size(13).font(SANS).width(Fill),
                    text(keys.clone()).size(11).font(MONO).color(DIM())
                ])
                .padding([6, 10])
                .width(Fill)
                .style(chip(i == at, VIOLET()))
                .item(i == at)
                .on_press(Message::PaletteRun(i)),
            );
        }
        // What's offered to choose from is nowhere else to be shown.
        let hint = (self.offer.is_none() && how != palette::How::Lost).then(|| {
            row![
                text("Enter does it, or goes there").size(11).font(SANS).color(DIM()).width(Fill),
                small("Show me where it is (Tab)", false, VIOLET(), Message::PaletteWhere),
            ]
            .align_y(iced::Alignment::Center)
        });
        container(
            column![
                text_input(
                    if self.offer.is_some() {
                        "Search"
                    } else {
                        "What do you want to do, or where to? Try “reverb”, “drums”, “brightness” or “bar 9”"
                    },
                    &q,
                )
                .id("palette")
                .on_input(Message::PaletteQuery)
                .on_submit(Message::PaletteRun(at))
                .on_escape(Message::ClosePalette)
                .stays()
                .size(15)
                .padding([8, 10])
                .style(field),
                hint,
                items,
            ]
            .spacing(8),
        )
        .padding(12)
        .width(560)
        .style(|_| iced::widget::container::Style {
            background: Some(iced::Background::Color(color(0x10131a))),
            border: iced::Border { color: VIOLET(), width: 1.0, radius: 10.0.into() },
            ..Default::default()
        })
        .into()
    }
}
