// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The start screen.

use super::browse::Sketch;
use iced::widget::column;

use super::*;

impl App {
    /// The start screen: new songs from templates, recent ones, the autosave.
    pub fn home_view(&self) -> Element<'_, Message> {
        let tile = |title: &'static str, what: &'static str, m: Message| {
            button(column![text(title).size(17).font(SANS), text(what).size(13).font(SANS).color(DIM())].spacing(4))
                .padding([16, 18])
                .width(Fill)
                .style(chip(false, BLUE()))
                .on_press(m)
        };
        let big = |title: &'static str, what: &'static str, on: bool, m: Message| {
            button(
                column![
                    iced::widget::canvas(Sketch { beat: on }).width(Fill).height(124),
                    text(title).size(30).font(LIGHT).color(if on { BLUE() } else { TEXT() }),
                    text(what).size(14).font(SANS).color(if on { TEXT() } else { DIM() })
                ]
                .spacing(8),
            )
            .padding([22, 24])
            .width(Fill)
            .height(260)
            .style(chip(on, BLUE()))
            .on_press(m)
        };
        let begin = row![
            big(
                "Make your first beat",
                "New here? Start with this: draw some drums, add a bass line, and learn your way around.",
                true,
                Message::Template("first".into())
            ),
            big(
                "Hear the demo song",
                "Two minutes of music made in Prismo. Press Play, and take it apart.",
                false,
                Message::Template("demo".into())
            ),
        ]
        .spacing(14);
        let starts = row![
            tile("Empty", "Nothing in it yet", Message::Template("empty".into())),
            tile("Beat", "Drums going, ready to build on", Message::Template("beat".into())),
            tile("Record a band", "Four tracks for microphones", Message::Template("band".into())),
            tile("Live coding", "Music from code, in Wish", Message::Template("live".into())),
        ]
        .spacing(14);
        let mut opened_before = column![text("Recent").size(14).font(SANS).color(DIM())].spacing(4);
        let list = recent();
        if list.is_empty() {
            opened_before = opened_before.push(text("Projects you save show here.").size(13).font(SANS).color(DIM()));
        }
        for p in list {
            let name = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            opened_before = opened_before.push(
                button(
                    row![
                        text(name).size(15).font(SANS).color(TEXT()).width(260),
                        text(p.parent().map(|d| d.display().to_string()).unwrap_or_default())
                            .size(11)
                            .font(MONO)
                            .color(DIM()),
                    ]
                    .spacing(10),
                )
                .padding([6, 10])
                .style(quiet(false, BLUE()))
                .on_press(Message::OpenPath(p.clone())),
            );
        }
        let mut more = row![
            small("Open…", false, VIOLET(), Message::Open),
            small("Open from another DAW…", false, VIOLET(), Message::ImportProject),
        ]
        .spacing(6);
        let lost = self.lost();
        if let Some((_, age, false)) = &lost {
            more = more.push(small(
                format!("Bring back the song you didn't save ({})", ago(age.as_secs())),
                false,
                AMBER(),
                Message::RestoreAutosave,
            ));
        }
        more = more.push(small("Take the tour", false, VIOLET(), Message::Help(Some(0))));
        // For whoever can't read the rest of this, here where it'd be needed first.
        let (says, size) = match self.big {
            x if x < 1.1 => ("Bigger words", 1.2),
            x if x < 1.3 => ("Bigger still", 1.45),
            _ => ("Normal size words", 1.0),
        };
        more = more.push(small(says, false, VIOLET(), Message::Size(size)));
        // Only once there's something to go back to.
        if self.under_way() {
            more = more.push(Space::new().width(Fill)).push(small(
                "Back to the project",
                false,
                DIM(),
                Message::HomeClose,
            ));
        }
        let known = !recent().is_empty();
        let new = column![text("New project").size(14).font(SANS).color(DIM()), starts].spacing(8);
        let mut page = column![text("prismo").size(56).font(LIGHT).color(TEXT())].spacing(28).max_width(1080);
        // A song that was lost comes before anything: it's what they came for.
        if let Some((_, age, true)) = &lost {
            page = page.push(
                button(
                    column![
                        text("Carry on with your song").size(22).font(SANS).color(AMBER()),
                        text(format!(
                            "Prismo stopped before it was saved. Here it is as it was, {}.",
                            ago(age.as_secs())
                        ))
                        .size(14)
                        .font(SANS)
                        .color(TEXT())
                    ]
                    .spacing(6),
                )
                .padding([18, 24])
                .width(Fill)
                .style(chip(true, AMBER()))
                .on_press(Message::RestoreAutosave),
            );
        }
        // Someone who's been here before finds their own work first, and how to open the rest of it.
        page = if known {
            page.push(column![opened_before, more].spacing(12)).push(begin).push(new)
        } else {
            page.push(begin).push(new).push(opened_before).push(more)
        };
        container(scrollable(container(page).padding([48, 48]).center_x(Fill)))
            .width(Fill)
            .height(Fill)
            .style(|_| iced::widget::container::Style {
                background: Some(iced::Background::Color(BG())),
                ..Default::default()
            })
            .into()
    }
}
