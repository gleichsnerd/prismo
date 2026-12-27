// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Clip: what's in the clip that's open. Notes and recordings have a page each. This is what they
//! share, and what there is when nothing's open.

mod notes;
mod recording;

use iced::widget::column;

use super::*;
use crate::model::{Clip, Instrument};

/// A length, as it's said.
pub(super) fn bars(n: f64) -> String {
    if n.round() == 1.0 { "1 bar".into() } else { format!("{n:.0} bars") }
}

impl App {
    pub(super) fn editor_tab(&self) -> Element<'_, Message> {
        match self.open_clip() {
            None => container(self.nothing_open()).padding(20).into(),
            Some((track, clip)) => match &clip.audio {
                Some(part) => self.recording_page(track, clip, part),
                None => self.notes_page(track, clip),
            },
        }
    }

    /// What can be done about it, for the track that's chosen.
    fn nothing_open(&self) -> Element<'_, Message> {
        let track = self.track.and_then(|t| self.set.track(t));
        let first = track.and_then(|t| t.clips.first().or(t.slots.first().map(|s| &s.clip)));
        match (track, first) {
            (Some(t), None) if t.kind == Kind::Audio && self.set.behind(t).is_none() => self.ways_to_record(t),
            (Some(t), None) if t.kind == Kind::Instrument && t.hears.is_none() => self.ways_to_begin(t),
            (Some(t), Some(clip)) if t.kind == Kind::Instrument && t.hears.is_none() => column![
                tips::empty("No clip open", "Double-click any clip to see its notes and change them."),
                small("Open this track's first clip", false, MINT(), Message::OpenClip(clip.id)),
            ]
            .spacing(12)
            .into(),
            _ => tips::empty(
                "No clip open",
                "Double-click a clip to edit what's in it, or an empty stretch of a track to make one.",
            ),
        }
    }

    fn ways_to_record<'a>(&'a self, track: &'a Track) -> Element<'a, Message> {
        let how = if self.set.count_in > 0 {
            "Starts after a count. Press Stop when you're done"
        } else {
            "Starts at once. Press Stop when you're done"
        };
        column![
            text(format!("{} has nothing on it yet", track.name)).size(15).font(SANS).color(TEXT()),
            way("Record now", ROSE(), Message::Record, how),
            way("Sound file\u{2026}", ROSE(), Message::ImportAudio, "Bring in a recording you have"),
        ]
        .spacing(12)
        .into()
    }

    fn ways_to_begin<'a>(&'a self, track: &'a Track) -> Element<'a, Message> {
        let (_, start, _) = crate::time::bar_of(&self.set, self.playhead.max(0.0));
        // On the page of squares, into one of those.
        let add = match self.view {
            View::Clips => Message::GridAdd(track.id, 0),
            _ => Message::CreateClip { track: track.id, start },
        };
        column![
            text(format!("{} has nothing to play yet", track.name)).size(15).font(SANS).color(TEXT()),
            way(ready_made(track), MINT(), Message::ReadyMade(track.id), "Ready-made, to play and change"),
            way("+ Add a clip", MINT(), add, "Empty, to click notes into"),
            way("Play it yourself", MINT(), Message::TogglePiano, "The letters on your keyboard become its keys"),
        ]
        .spacing(12)
        .into()
    }

    // ---- what both pages begin with

    fn clip_name(&self, clip: &Clip) -> Element<'_, Message> {
        text_input("", &clip.name)
            .named("Clip name")
            .on_input(Message::RenameClip)
            .on_submit(Message::Released)
            .on_escape(Message::NameBack)
            .size(13)
            .font(SANS)
            .padding([4, 7])
            .width(if self.tools_are_close() { 104 } else { 130 })
            .style(field)
            .into()
    }

    /// In a small window the tools are close together.
    fn tools_are_close(&self) -> bool {
        self.size.0 < 1240.0
    }

    /// Round and round while it's worked on. In the grid it goes round by itself.
    fn loop_buttons(&self, clip: &Clip) -> Option<Element<'_, Message>> {
        if !self.can_loop(clip.id) {
            return None;
        }
        let on = self.clip_loops();
        let words = match on {
            Some(_) => "Stop looping",
            None if self.part_to_loop().is_some() => "Loop this part",
            None => "Loop while I work",
        };
        let alone = on.map(|(_, alone)| small("Alone", alone, MINT(), Message::LoopAlone));
        Some(row![small(words, on.is_some(), MINT(), Message::LoopClip), alone].spacing(4).into())
    }

    fn length_buttons(&self, clip: &Clip) -> Element<'_, Message> {
        let (_, _, bar) = crate::time::bar_of(&self.set, clip.start);
        let length = clip.looped.as_ref().map_or(clip.length, |l| l.end - l.start);
        row![
            (!self.tools_are_close()).then(|| dim("Length")),
            small("-", false, VIOLET(), Message::ClipBars(-1)),
            text(bars(length / bar)).size(12).font(MONO),
            small("+", false, VIOLET(), Message::ClipBars(1)),
            small("Repeat", clip.looped.is_some(), MINT(), Message::ClipLoop),
        ]
        .spacing(4)
        .align_y(Alignment::Center)
        .into()
    }

    /// A clip's copies elsewhere stay as they were, till they're asked to follow.
    fn copies_button(&self) -> Option<Element<'_, Message>> {
        let words = match self.behind_it().len() {
            0 => return None,
            1 => "Change the other one to match".to_string(),
            n => format!("Change the other {n} to match"),
        };
        Some(small(words, true, MINT(), Message::MatchTwins))
    }

    /// What's marked in a recording's wave.
    pub(in crate::ui) fn marked_in(&self, c: &Clip) -> Option<(f64, f64)> {
        self.part.filter(|p| p.0 == c.id).map(|p| p.1)
    }

    /// The part of a clip another take can be put in, in the song's beats: what's marked in its
    /// wave, or else what the loop's over.
    pub(in crate::ui) fn part_of(&self, c: &Clip) -> (f64, f64) {
        let (a, b) = match self.part {
            Some((id, p)) if id == c.id => p,
            _ => (self.set.loop_start, self.set.loop_end),
        };
        (a.max(c.start), b.min(c.start + c.length))
    }

    /// A clip's takes: which plays, and taking only a stretch from one.
    pub(super) fn takes_row<'a>(&'a self, c: &'a Clip) -> Option<Element<'a, Message>> {
        if c.takes.is_empty() {
            return None;
        }
        let word = |w: String| dim(w);
        let mut r = row![word("Which take plays".into())].spacing(4).align_y(Alignment::Center);
        for (i, t) in c.takes.iter().enumerate() {
            r = r.push(small(&t.name, c.playing() == Some(i), MINT(), Message::UseTake(i)));
        }
        // A stretch of it can come from another: the one marked, if that's not all of it.
        let (from, to) = self.part_of(c);
        let all = from <= c.start + 1e-6 && to >= c.start + c.length - 1e-6;
        r = r.push(Space::new().width(16));
        if all || to <= from + 1e-6 {
            return Some(
                r.push(word(
                    match c.audio {
                        Some(_) => "To change only part of it, drag across that part of the wave",
                        None => "To change only part of it, drag the loop bar at the top over that part",
                    }
                    .into(),
                ))
                .into(),
            );
        }
        r = r.push(word(format!("Only in {}, use", stretch(&self.set, from, to))));
        for (i, t) in c.takes.iter().enumerate() {
            r = r.push(small(&t.name, false, AMBER(), Message::CompTake(i)));
        }
        Some(r.into())
    }
}

/// One way to go on: a button, and what comes of it.
fn way<'a>(name: &'static str, color: iced::Color, does: Message, words: &'static str) -> Element<'a, Message> {
    row![small(name, false, color, does), dim(words)].spacing(10).align_y(Alignment::Center).into()
}

/// The clip's colour, at the start of its tools.
fn dot<'a>(color: iced::Color) -> Element<'a, Message> {
    container(Space::new()).width(10).height(10).style(fill(color)).into()
}

/// Its own colour, or its track's.
fn color_of(track: &Track, clip: &Clip) -> iced::Color {
    track_color(clip.color.unwrap_or(track.color))
}
