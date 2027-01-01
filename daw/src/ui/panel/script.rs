// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Wish: the project's script.

use iced::widget::column;

use super::*;

/// What's wrong with some code, under it: what's the matter, what to try, and a way to the line.
pub(super) fn trouble(t: &Trouble, clip: bool) -> Element<'_, Message> {
    let place = t.within.as_ref().map(|l| dim(format!("In the loop \u{201c}{l}\u{201d}")));
    let hint = t.hint.as_ref().map(|h| text(h.as_str()).size(12).font(SANS).color(TEXT()));
    let line = t.line.map(|n| small(format!("Go to line {n}"), false, ROSE(), Message::CodeLine(clip, n)));
    let what = text(format!("{}.", t.what)).size(13).font(SANS).color(ROSE());
    container(row![column![place, what, hint].spacing(3).width(Fill), line].spacing(10).align_y(Alignment::Center))
        .padding([8, 10])
        .width(Fill)
        .style(|_| iced::widget::container::Style {
            background: Some(iced::Background::Color(alpha(ROSE(), 0.08))),
            border: iced::Border { color: alpha(ROSE(), 0.5), width: 1.0, radius: 6.0.into() },
            ..Default::default()
        })
        .into()
}

impl App {
    /// Under the code, what's wrong on the line that's being written, or else the first thing that is. There's always
    /// room for it, so that nothing moves as it's written.
    pub(super) fn mistakes(&self, clip: bool) -> Element<'_, Message> {
        let wrong = self.wrong(clip);
        let caret = if clip { &self.clip_code } else { &self.editor }.cursor().position.line;
        let here = wrong.iter().find(|w| w.1 == caret);
        let line = here.or(wrong.first()).map(|(t, line, _)| {
            let hint = t.hint.as_ref().map(|h| format!(" {h}")).unwrap_or_default();
            let words = text(format!("{}.{hint}", t.what)).size(12).font(SANS).color(ROSE());
            let more = (wrong.len() > 1).then(|| dim(format!("{} mistakes", wrong.len())));
            let go = here.is_none().then(|| {
                let line = line + 1;
                small(format!("Go to line {line}"), false, ROSE(), Message::CodeLine(clip, line))
            });
            row![container(words.wrapping(text::Wrapping::None)).width(Fill).clip(true), more, go]
                .spacing(8)
                .align_y(Alignment::Center)
        });
        container(line).center_y(if clip { 20 } else { 24 }).width(Fill).into()
    }

    pub(super) fn script_tab(&self) -> Element<'_, Message> {
        let tools = row![
            text("Wish").size(11).font(SANS).color(VIOLET()),
            small("Run", false, MINT(), Message::ScriptRun),
            small("Stop loops", false, ROSE(), Message::ScriptStop),
            small("Turn into clips", false, AMBER(), Message::ScriptBake),
            dim(if self.loops.is_empty() {
                "Nothing's playing from it".to_string()
            } else {
                format!("Playing: {}", self.loops.join(", "))
            }),
            // What gives way where there's little room is this, and not the buttons.
            dim(format!("{} runs it, too", tips::keys("Cmd+Enter"))).width(Fill).align_x(Alignment::End),
            small("Reference", false, VIOLET(), Message::Help(Some(help::REFERENCE))),
            small("Open…", false, VIOLET(), Message::WishOpen),
            small("Save as .wish…", false, VIOLET(), Message::SaveWish(self.editor.text())),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        let editor = self.code_editor(false, Fill);
        let mut log = column![].spacing(2);
        for l in self.script_log.iter().rev().take(60).collect::<Vec<_>>().into_iter().rev() {
            let c = match l {
                Said::Trouble(_) => ROSE(),
                Said::Words(w) if w.starts_with('>') => VIOLET(),
                Said::Words(_) => TEXT(),
            };
            log = log.push(text(l.to_string()).size(12).font(MONO).color(c));
        }
        let console = column![
            dim("Console"),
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
        let trouble = match &self.script_trouble {
            Some(t) => trouble(t, false),
            None => self.mistakes(false),
        };
        container(row![column![tools, editor, trouble].spacing(8).width(Length::FillPortion(3)), console].spacing(10))
            .padding(10)
            .into()
    }
}
