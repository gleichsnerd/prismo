// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! History: what's been done, and the saved versions.

use iced::widget::column;

use super::*;

/// How many of the last steps can be kept when the rest are let go of.
const NEAREST: usize = 50;
/// Room for the scroll bar, beside what it scrolls.
const CLEAR: iced::Padding = iced::Padding { top: 0.0, right: 16.0, bottom: 0.0, left: 0.0 };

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
        const PAGE: usize = 100;
        let most = self.earlier * PAGE;
        let called = |n: &str| if n.is_empty() { "Change".to_string() } else { n.to_string() };
        let mut steps = column![self.history_room(), dim("What you've done")].spacing(3).width(Fill).padding(CLEAR);
        let redo: Vec<(&str, &str)> = self.history.redo_names().zip(self.history.redo_to()).take(most).collect();
        for (i, (n, to)) in redo.iter().enumerate().rev() {
            steps = steps.push(
                row![small("Redo to here", false, DIM(), Message::RedoTo(i + 1)), dim(called(n)), dim(to.to_string())]
                    .spacing(6)
                    .align_y(Alignment::Center),
            );
        }
        steps = steps.push(text("· now").size(11).font(SANS).color(MINT()));
        if !self.history.can_undo() && redo.is_empty() {
            steps = steps.push(dim("Each change you make is listed here, to go back to."));
        }
        let mut all = self.history.names().zip(self.history.done_to()).enumerate();
        for (i, (n, to)) in all.by_ref().take(most) {
            steps = steps.push(
                row![
                    small("Back to before", false, VIOLET(), Message::UndoTo(i + 1)),
                    text(called(n)).size(11).font(SANS),
                    text(to.to_string()).size(11).font(SANS).color(BLUE()),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
        }
        if all.next().is_some() {
            steps = steps.push(small("Show earlier", false, DIM(), Message::Earlier));
        }
        let mut vers = column![dim("Saved versions")].spacing(3).padding(CLEAR);
        let saved = self.versions.list();
        if saved.is_empty() {
            vers = vers.push(dim("Each save is kept here, in the song's own file, to go back to."));
        } else {
            vers = vers.push(row![small("Save a copy without history…", false, MINT(), Message::SaveBare)]);
        }
        let now = now_secs();
        for (i, v) in saved.iter().enumerate().rev().take(most) {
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
        if saved.len() > most {
            vers = vers.push(small("Show earlier versions", false, DIM(), Message::Earlier));
        }
        row![section(steps).width(Fill), section(vers).width(360),].spacing(4).into()
    }

    /// How much room the history takes, and what there is to let go of.
    fn history_room(&self) -> Element<'_, Message> {
        let (bare, in_bare) = self.versions.bare();
        let ((all, in_all), (far, in_far)) = (self.history.beyond(0), self.history.beyond(NEAREST));
        let size = self.history_size();
        if !self.compressing || all + bare == 0 {
            let mut line = row![dim(format!("The history takes {}", megabytes(size)))].spacing(8);
            if all + bare > 0 {
                line = line.push(small("Compress…", false, AMBER(), Message::AskCompress(true)));
            }
            return line.align_y(Alignment::Center).into();
        }
        let s = |n: usize, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
        let lets_go = |steps: usize, room: usize| {
            let what: Vec<String> = [(steps, "step"), (bare, "unnamed version")]
                .into_iter()
                .filter(|(n, _)| *n > 0)
                .map(|(n, one)| s(n, one))
                .collect();
            format!("Lets go of {}: {}", what.join(" and "), megabytes(room))
        };
        let mut ask = column![
            text("Compress the history? Versions with a name stay, and so does your last save. It can't be undone.")
                .size(12)
                .font(SANS)
                .color(AMBER())
        ]
        .spacing(4);
        let choice = |words: String, keep, steps, room| {
            row![small(words, false, AMBER(), Message::Compress(keep)), dim(lets_go(steps, room))]
                .spacing(6)
                .align_y(Alignment::Center)
        };
        if all > NEAREST && far + bare > 0 {
            ask = ask.push(choice(format!("Keep the last {NEAREST} steps"), NEAREST, far, in_far + in_bare));
        } else if bare > 0 && all > 0 {
            ask = ask.push(choice("Keep all the steps".into(), usize::MAX, 0, in_bare));
        }
        ask = ask.push(choice("Keep no steps".into(), 0, all, in_all + in_bare));
        ask.push(row![small("Don't compress", false, DIM(), Message::AskCompress(false))]).into()
    }
}
