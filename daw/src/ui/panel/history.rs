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
        let mut steps = column![text("What you've done").size(11).font(SANS).color(DIM())].spacing(3);
        let redo: Vec<&str> = self.history.redo_names().collect();
        for (i, n) in redo.iter().enumerate().rev() {
            steps = steps.push(
                row![
                    small("Redo to here", false, DIM(), Message::RedoTo(i + 1)),
                    text(if n.is_empty() { "Change" } else { n }.to_string()).size(11).font(SANS).color(DIM()),
                    text(self.history.redo_to().nth(i).unwrap_or_default().to_string())
                        .size(11)
                        .font(SANS)
                        .color(DIM()),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
        }
        steps = steps.push(text("· now").size(11).font(SANS).color(MINT()));
        if self.history.names().next().is_none() && redo.is_empty() {
            steps = steps.push(note("Each change you make is listed here, to go back to."));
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
        let mut vers = column![text("Saved versions").size(11).font(SANS).color(DIM())].spacing(3);
        match &self.path {
            None => {
                vers = vers.push(text("Save the project, and each save is kept here.").size(11).font(SANS).color(DIM()))
            }
            Some(p) => {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                for (f, t) in versions(p) {
                    vers = vers.push(
                        row![
                            small("Open", false, VIOLET(), Message::OpenPath(f.clone())),
                            text(ago(now.saturating_sub(t))).size(11).font(SANS),
                        ]
                        .spacing(6)
                        .align_y(Alignment::Center),
                    );
                }
            }
        }
        row![section(steps).width(Fill), section(vers).width(320),].spacing(4).into()
    }
}
