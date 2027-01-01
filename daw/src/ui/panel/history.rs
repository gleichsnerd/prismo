// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! History: what's been done, and the saved versions.

use iced::widget::column;

use super::*;

/// "3 minutes ago", "yesterday"…
pub(in crate::ui) fn ago(secs: u64) -> String {
    match secs {
        0..60 => "just now".into(),
        60..3600 => format!("{} min ago", secs / 60),
        3600..86400 => format!("{} h ago", secs / 3600),
        86400..172800 => "yesterday".into(),
        _ => format!("{} days ago", secs / 86400),
    }
}

impl App {
    /// Undo steps (go back to any), and saved versions of the set.
    pub(super) fn history_tab(&self) -> Element<'_, Message> {
        let mut steps = column![dim("What you've done")].spacing(3);
        let redo: Vec<&str> = self.history.redo_names().collect();
        for (i, n) in redo.iter().enumerate().rev() {
            steps = steps.push(
                row![
                    small("Redo to here", false, DIM(), Message::RedoTo(i + 1)),
                    dim(if n.is_empty() { "Change" } else { n }.to_string()),
                    dim(self.history.redo_to().nth(i).unwrap_or_default().to_string()),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
        }
        steps = steps.push(text("· now").size(11).font(SANS).color(MINT()));
        if self.history.names().next().is_none() && redo.is_empty() {
            steps = steps.push(dim("Each change you make is listed here, to go back to."));
        }
        for (i, n) in self.history.names().enumerate().take(200) {
            steps = steps.push(
                row![
                    small("Back to before", false, VIOLET(), Message::UndoTo(i + 1)),
                    text(if n.is_empty() { "Change".to_string() } else { n.to_string() }).size(11).font(SANS),
                    text(self.history.done_to().nth(i).unwrap_or_default().to_string())
                        .size(11)
                        .font(SANS)
                        .color(BLUE()),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
        }
        let mut vers = column![dim("Saved versions")].spacing(3);
        let saved = self.versions.list();
        if saved.is_empty() {
            vers = vers.push(dim("Each save is kept here, in the song's own file, to go back to."));
        }
        let now = now_secs();
        for (i, v) in saved.iter().enumerate().rev() {
            let name = self
                .written_or(format!("version {}", v.when), "Name this version", "Name it", &v.name, move |n| {
                    Message::NameVersion(i, n)
                })
                .size(11)
                .width(Fill)
                .padding([2, 4]);
            let when = ago(now.saturating_sub(v.when));
            vers = vers.push(
                row![
                    small("Go back", false, VIOLET(), Message::BackToVersion(i)),
                    name,
                    dim(if v.agent { format!("{when}, by an agent") } else { when }),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
        }
        if !saved.is_empty() {
            vers = vers.push(row![small("Save a copy without history…", false, MINT(), Message::SaveBare)]);
        }
        row![section(steps).width(Fill), section(vers).width(360),].spacing(4).into()
    }
}
