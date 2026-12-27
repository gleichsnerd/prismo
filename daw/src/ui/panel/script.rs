// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Wish: the project's script.

use iced::widget::column;

use super::*;

impl App {
    pub(super) fn script_tab(&self) -> Element<'_, Message> {
        let tools = row![
            text("Wish").size(11).font(SANS).color(VIOLET()),
            small("Run", false, MINT(), Message::ScriptRun),
            small("Stop loops", false, ROSE(), Message::ScriptStop),
            small("Turn into clips", false, AMBER(), Message::ScriptBake),
            text(if self.loops.is_empty() {
                "Nothing's playing from it".to_string()
            } else {
                format!("Playing: {}", self.loops.join(", "))
            })
            .size(11)
            .font(SANS)
            .color(DIM()),
            // What gives way where there's little room is this, and not the buttons.
            text(format!("{} runs it, too", tips::keys("Cmd+Enter")))
                .size(11)
                .font(SANS)
                .color(DIM())
                .width(Fill)
                .align_x(Alignment::End),
            small("Open…", false, VIOLET(), Message::WishOpen),
            small("Save as .wish…", false, VIOLET(), Message::SaveWish(self.editor.text())),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        let editor = iced::widget::text_editor(&self.editor)
            .on_action(Message::ScriptEdit)
            .font(MONO)
            .size(13)
            .height(Fill)
            .padding(10)
            .style(|_, _| iced::widget::text_editor::Style {
                background: iced::Background::Color(color(0x090b10)),
                border: iced::Border { color: LINE(), width: 1.0, radius: 6.0.into() },
                placeholder: DIM(),
                value: TEXT(),
                selection: alpha(VIOLET(), 0.35),
            });
        let editor = say::page("The song's Wish script", &self.editor, editor);
        let mut log = column![].spacing(2);
        for l in self.script_log.iter().rev().take(60).collect::<Vec<_>>().into_iter().rev() {
            let c = if l.starts_with('>') {
                VIOLET()
            } else if l.contains("error") || l.contains(':') && l.contains("script") {
                ROSE()
            } else {
                TEXT()
            };
            log = log.push(text(l.clone()).size(12).font(MONO).color(c));
        }
        let console = column![
            text("Console").size(11).font(SANS).color(DIM()),
            container(scrollable(log).anchor_bottom().height(Fill))
                .padding(8)
                .height(Fill)
                .width(Fill)
                .style(fill(color(0x090b10))),
            text_input("Wish: try  host.tracks()  or  seq.stop()", &self.repl)
                .on_input(Message::ReplInput)
                .on_submit(Message::ReplRun)
                .stays()
                .font(MONO)
                .size(13)
                .padding([5, 8])
                .style(field),
        ]
        .spacing(6)
        .width(Length::FillPortion(2));
        container(row![column![tools, editor].spacing(8).width(Length::FillPortion(3)), console].spacing(10))
            .padding(10)
            .into()
    }
}
