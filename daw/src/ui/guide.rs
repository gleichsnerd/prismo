// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Finding your way without a manual: first steps that watch what you do and tick themselves
//! off.

use iced::widget::{Space, container, row, text, tooltip};
use iced::{Alignment, Element, Fill, Theme};

use super::arrange::small;
use super::say::button;
use super::style::*;
use super::tips::{self};
use super::{App, Message, Tab};
use crate::model::{Instrument, Kind, Set};

pub const STRIP_H: f32 = 46.0;

/// The first steps: a name, and how.
pub const STEPS: [(&str, &str); 7] = [
    (
        "Draw a beat",
        "Click the outlined squares below for a classic one, or any you like. Rows are drums, time runs across.",
    ),
    ("Hear it", "Press Play, or the space bar. Keep adding squares while it plays, if you like."),
    (
        "Add a bass line",
        "On the Bass row, press Add a clip and click the outlined notes below. Or press Start with a line.",
    ),
    ("Change a sound", "Pick another sound from the menu under the track's name. You hear it straight away."),
    ("Add an effect", "Press one of the effects below. Delay, the one that's lit up, gives you echoes."),
    (
        "Make it longer",
        "Click a clip, press the \u{2026} on it and choose Duplicate: a copy goes after it. Do it for each track, or press Show me.",
    ),
    ("Save it", "Press Save. Prismo also keeps a backup as you go."),
];

/// Where to go from there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    Song,
    Tune,
    Sing,
    Mix,
    Share,
}

const NEXT: [(&str, &str, Next); 5] = [
    ("Add a tune", "Ready-made chords and tunes that go with what you have. Click one to hear it", Next::Tune),
    (
        "Make it a song",
        "Your loop laid out with a start, a main part, a break and an end, to change as you like",
        Next::Song,
    ),
    ("Sing over it", "A track for your voice, or anything a microphone hears", Next::Sing),
    ("Balance it", "Sets how loud each track is beside the others, to start from", Next::Mix),
    ("Share it", "Make a file anybody can play", Next::Share),
];

/// How far the first steps have got.
#[derive(Clone, Debug, PartialEq)]
pub struct Steps {
    pub done: [bool; STEPS.len()],
    /// Effects there were to begin with.
    effects: usize,
    /// And how long the song was.
    length: f64,
}

impl Steps {
    pub fn new(set: &Set) -> Steps {
        Steps { done: [false; STEPS.len()], effects: effects(set), length: set.length() }
    }
    /// The first step not done.
    pub fn now(&self) -> Option<usize> {
        self.done.iter().position(|d| !d)
    }
}

fn effects(set: &Set) -> usize {
    set.all_tracks().map(|t| t.devices.len() + t.note_fx.len()).sum()
}

fn is_kit(t: &crate::model::Track) -> bool {
    matches!(t.instrument, Instrument::Kit { .. })
}

/// The most notes in a clip of a drum track (true), or of any other instrument.
fn most_notes(set: &Set, drums: bool) -> usize {
    set.tracks
        .iter()
        .filter(|t| t.kind == Kind::Instrument && is_kit(t) == drums)
        .flat_map(|t| t.clips.iter().map(|c| c.notes.len()))
        .max()
        .unwrap_or(0)
}

/// Whether a track goes on after that, if there's anything on it.
fn goes_on(t: &crate::model::Track, after: f64) -> bool {
    t.clips.is_empty() || t.clips.iter().any(|c| c.start + c.length > after + 1e-6)
}

impl App {
    /// See what's been done, after each message. `m`: its name.
    pub(super) fn step_on(&mut self, m: &str) {
        let Some(s) = &mut self.steps else { return };
        let saved = self.path.is_some() && m == "Saved";
        let now = [
            most_notes(&self.set, true) >= 3,
            self.playing,
            most_notes(&self.set, false) >= 2,
            matches!(m, "SetInstrument" | "InstParam"),
            effects(&self.set) > s.effects,
            // All of it: with only the bass gone on, there'd be no drums under the rest.
            self.set.length() > s.length && self.set.tracks.iter().all(|t| goes_on(t, s.length)),
            saved,
        ];
        let was = s.now();
        for (d, n) in s.done.iter_mut().zip(now) {
            *d |= n;
        }
        // The effects it says are below are to be there.
        if s.now() == Some(4) && was != Some(4) && self.view == super::View::Arrange {
            (self.panel, self.tab) = (true, Tab::Devices);
        }
    }

    /// Whether the open clip is one the first steps are helping to fill.
    pub(super) fn helping(&self) -> bool {
        self.steps.as_ref().is_some_and(|s| s.now().is_some_and(|n| n <= 3))
    }

    /// The control the first steps are pointing at.
    pub(super) fn pointing_at(&self, step: usize) -> bool {
        self.steps.as_ref().is_some_and(|s| s.now() == Some(step))
    }

    /// The open clip's copies that are still as it was. (Not one that's been made different.)
    pub fn behind_it(&self) -> Vec<u64> {
        let known = self.open.and_then(|c| Some((c, self.twins.get(&c)?)));
        known.map_or(vec![], |(c, (was, others))| crate::edit::left_behind(&self.set, c, was, others))
    }

    /// Remembers which clips are the same as one, and how they are.
    pub(super) fn know_twins(&mut self, c: u64) {
        let now = crate::edit::twins(&self.set, c);
        let Some((_, clip)) = self.set.clip(c).filter(|_| !now.is_empty()) else { return };
        let (was, others) = self.twins.entry(c).or_default();
        if !was.iter().any(|w| crate::edit::same_inside(w, clip)) {
            was.push(clip.clone());
        }
        others.extend(now.into_iter().filter(|x| !others.contains(x)).collect::<Vec<_>>());
    }

    /// Whether what's there is a loop of several parts that could be laid out as a song.
    pub(super) fn a_loop(&self) -> bool {
        // Or in the grid, if that's where it all is.
        if crate::edit::only_in_grid(&self.set) {
            return self.set.tracks.iter().filter(|t| !t.slots.is_empty()).count() > 1;
        }
        let playing = self.set.tracks.iter().filter(|t| !t.clips.is_empty()).count();
        let bars = crate::time::bar_of(&self.set, (self.set.length() - 1e-6).max(0.0)).0 as usize + 1;
        playing > 1 && bars <= crate::edit::LOOP_BARS
    }

    /// Take the user to where the current step happens.
    pub(super) fn next_step(&mut self, n: Next) -> iced::Task<Message> {
        match n {
            Next::Song => self.update(Message::MakeSong),
            Next::Tune => {
                let _ = self.update(Message::SetView(super::View::Arrange));
                self.panel = true;
                self.browse_query.clear();
                let first = self.update(Message::SetTab(super::Tab::Browse));
                let task = self.update(Message::BrowseShelf("Beats & tunes".into()));
                self.sort_tunes(true);
                self.status = "Click a name to hear it, double-click to add it, or drag it onto the song".into();
                iced::Task::batch([first, task])
            }
            Next::Sing => {
                let _ = self.update(Message::SetView(super::View::Arrange));
                // One that's there and empty will do.
                let spare = self.set.tracks.iter().find(|t| t.kind == Kind::Audio && t.clips.is_empty()).map(|t| t.id);
                let task = match spare {
                    Some(t) => self.update(Message::SelectTrack(t)),
                    None => self.update(Message::AddTrack(Kind::Audio, crate::model::Instrument::kit())),
                };
                let _ = self.update(Message::ToStart);
                self.status =
                    "Put headphones on, press the red button at the top, and sing. Press it again to stop".into();
                task
            }
            Next::Mix => {
                let there = self.update(Message::SetView(super::View::Mixer));
                iced::Task::batch([there, self.update(Message::Balance)])
            }
            Next::Share => self.update(Message::ExportOpen),
        }
    }

    pub(super) fn show_me(&mut self) -> iced::Task<Message> {
        let Some(step) = self.steps.as_ref().and_then(|s| s.now()) else { return iced::Task::none() };
        let _ = self.update(Message::SetView(super::View::Arrange));
        let track = |app: &App, drums: bool| {
            app.set.tracks.iter().find(|t| t.kind == Kind::Instrument && is_kit(t) == drums).map(|t| t.id)
        };
        match step {
            0 | 2 => {
                let Some(id) = track(self, step == 0) else { return iced::Task::none() };
                match self.set.track(id).and_then(|t| t.clips.first()).map(|c| c.id) {
                    // There already: the outlined ones, filled in.
                    Some(c) if self.open == Some(c) && self.panel && self.tab == Tab::Editor => {
                        let these: Vec<(u8, f64)> = if step == 0 {
                            let pads = crate::instrument::kit_pads();
                            let key = |name: &str| pads.iter().find(|p| p.1 == name).map(|p| p.0);
                            let mut v = vec![];
                            for (name, at) in super::grid::FIRST {
                                if let Some(k) = key(name) {
                                    v.extend(at.iter().map(|b| (k, *b)));
                                }
                            }
                            v
                        } else {
                            super::roll::FIRST_BASS.to_vec()
                        };
                        self.edit(|s| {
                            let Some(c) = s.clip_mut(c) else { return };
                            for (key, start) in these {
                                if !c.notes.iter().any(|n| n.key == key && (n.start - start).abs() < 0.01) {
                                    c.notes.push(crate::model::Note { key, start, ..Default::default() });
                                }
                            }
                        });
                        iced::Task::none()
                    }
                    Some(c) => self.update(Message::OpenClip(c)),
                    None => self.update(Message::CreateClip { track: id, start: 0.0 }),
                }
            }
            1 => self.update(Message::TogglePlay),
            3 | 4 => {
                let there = self.panel && self.tab == Tab::Devices;
                let Some(id) = (if there { self.track } else { track(self, false).or(track(self, true)) }) else {
                    return iced::Task::none();
                };
                self.track = Some(id);
                // There already: it's done, to be heard.
                if there && step == 4 {
                    return self.update(Message::AddDevice(id, "delay".into()));
                }
                if there {
                    let drums = self.set.track(id).is_some_and(is_kit);
                    let other = if drums { "Drum kit \u{b7} Deep" } else { "Bass \u{b7} Round bass" };
                    return self.update(Message::SetInstrument(id, other.into()));
                }
                self.panel = true;
                self.tab = Tab::Devices;
                iced::Task::none()
            }
            5 => {
                self.selected = self.set.tracks.iter().flat_map(|t| t.clips.iter().map(|c| c.id)).collect();
                self.update(Message::Duplicate)
            }
            _ => self.update(Message::Save),
        }
    }

    /// The strip under the transport that says what to try next.
    pub fn steps_view(&self) -> Option<Element<'_, Message>> {
        let s = self.steps.as_ref()?;
        let mut dots = row![].spacing(5).align_y(Alignment::Center);
        for (i, (name, _)) in STEPS.iter().enumerate() {
            let on = s.done[i];
            let col = if on {
                MINT()
            } else if s.now() == Some(i) {
                AMBER()
            } else {
                LINE()
            };
            let dot = container(Space::new()).width(9).height(9).style(move |_: &Theme| container::Style {
                background: Some(iced::Background::Color(col)),
                border: iced::Border { radius: 5.0.into(), ..Default::default() },
                ..Default::default()
            });
            dots = dots.push(tips::tip(
                dot,
                if on { format!("{name}: done") } else { name.to_string() },
                "",
                tooltip::Position::Bottom,
            ));
        }
        let (title, words) = match s.now() {
            Some(i) => STEPS[i],
            None => ("That's a song under way", "What would you like to do next?"),
        };
        let mut line = row![
            dots,
            text(title).size(14).font(SANS).color(if s.now().is_some() { AMBER() } else { MINT() }),
            text(words).size(12).font(SANS).color(TEXT()).width(if s.now().is_some() { Fill } else { iced::Shrink }),
        ]
        .spacing(12)
        .align_y(Alignment::Center);
        if let Some(i) = s.now() {
            let word = match i {
                1 => "Play",
                6 => "Save",
                _ => "Show me",
            };
            line = line.push(small(word, true, AMBER(), Message::ShowMe));
        } else {
            // What's been laid out as a song isn't a loop to make one of.
            for (word, about, next) in NEXT.into_iter().filter(|n| n.2 != Next::Song || self.a_loop()) {
                line = line.push(tips::tip(
                    button(text(word).size(11).font(SANS))
                        .padding([4, 7])
                        .style(chip(false, MINT()))
                        .on_press(Message::NextStep(next)),
                    about,
                    "",
                    tooltip::Position::Bottom,
                ));
            }
            line = line.push(Space::new().width(Fill));
        }
        line = line.push(small(
            if s.now().is_some() { "Hide" } else { "Done" },
            false,
            VIOLET(),
            Message::FirstSteps(false),
        ));
        Some(
            container(line)
                .padding([0, 14])
                .height(STRIP_H)
                .center_y(STRIP_H)
                .width(Fill)
                .style(|_| container::Style {
                    background: Some(iced::Background::Color(alpha(AMBER(), 0.07))),
                    border: iced::Border { color: alpha(AMBER(), 0.35), width: 1.0, radius: 0.0.into() },
                    ..Default::default()
                })
                .into(),
        )
    }
}
