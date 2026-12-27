// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Finding your way without a manual: first steps that watch what you do and tick themselves
//! off, and the menus a right-click opens.

use iced::widget::{Space, column, container, mouse_area, pin, row, text, tooltip};
use iced::{Alignment, Element, Fill, Point, Theme};

use super::arrange::small;
use super::say::{button, pick_list};
use super::style::*;
use super::tips::{self, keys};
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

/// A kind of thing to do to notes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Timing,
    Feel,
    Rhythm,
    Pitch,
    Chords,
    /// Another chord in place of the one in hand.
    Swap,
    Ideas,
}

impl Tool {
    fn name(self) -> &'static str {
        match self {
            Tool::Timing => "Timing",
            Tool::Feel => "Feel",
            Tool::Rhythm => "Rhythm",
            Tool::Pitch => "Pitch",
            Tool::Chords => "Make chords",
            Tool::Swap => "Change this chord",
            Tool::Ideas => "Give me an idea",
        }
    }
}

/// What a right-click menu is for.
#[derive(Clone, Debug, PartialEq)]
pub enum MenuOf {
    /// A clip, and the beat of the song that was pointed at in it.
    Clip(u64, Option<f64>),
    /// What a clip can be made into.
    ClipInto(u64, Option<f64>),
    Track(u64),
    /// What can be done to the open clip's notes, and a kind of it.
    Notes(Option<Tool>),
    /// A hit in the drum squares: which drum, and when.
    Hit(u8, f64),
    /// A drum of a kit: its track and key.
    Drum(u64, u8),
    /// A square of the clip grid: its track and row.
    Square(u64, usize),
    /// A row of it.
    Scene(usize),
    /// A place in the song, on the ruler.
    Time(f64),
    /// An empty place on a track, and its beat.
    Lane(u64, f64),
    /// A knob: its track, what it turns, its name, and where it starts.
    Knob(u64, crate::model::Target, String, f32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Menu {
    pub at: Point,
    pub of: MenuOf,
}

const MENU_W: f32 = 236.0;
const ITEM_H: f32 = 27.0;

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

    /// The open clip's copies that are still as it was. (Not one that's been made different.).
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

    /// The menu that's open, over everything; a press anywhere else closes it.
    pub fn menu_view<'a>(&'a self, m: &'a Menu) -> Element<'a, Message> {
        let mut items: Vec<Element<'a, Message>> = Vec::new();
        let mut n = 0.0;
        let item = |label: &str, key: &str, danger: bool, what: Vec<Message>| -> Element<'a, Message> {
            button(
                row![
                    text(label.to_string()).size(12).font(SANS).color(if danger { ROSE() } else { TEXT() }).width(Fill),
                    text(keys(key)).size(11).font(MONO).color(DIM()),
                ]
                .align_y(Alignment::Center),
            )
            .padding([5, 10])
            .width(Fill)
            .style(|_, st| button::Style {
                background: matches!(st, button::Status::Hovered | button::Status::Pressed)
                    .then(|| iced::Background::Color(ink(iced::color!(0x242938)))),
                border: iced::Border { radius: 4.0.into(), ..Default::default() },
                ..Default::default()
            })
            .on_press(Message::MenuDo(what))
            .into()
        };
        let colors = |of: fn(u64, u8) -> Message, id: u64, now: Option<u8>| -> Element<'a, Message> {
            // By name: under "Turn it into", they'd seem to be what it's turned into.
            let name = text("Colour").size(11).font(SANS).color(DIM());
            let all = row(TRACK().iter().enumerate().map(|(i, k)| {
                let k = *k;
                let on = now == Some(i as u8);
                button(Space::new().width(28).height(22))
                    .named(TRACK_NAMES[i])
                    .on(on)
                    .padding(0)
                    .style(move |_, _| button::Style {
                        background: Some(iced::Background::Color(k)),
                        // The one it has is ringed.
                        border: iced::Border {
                            color: if on { TEXT() } else { iced::Color::TRANSPARENT },
                            width: 2.0,
                            radius: 4.0.into(),
                        },
                        ..Default::default()
                    })
                    .on_press(Message::MenuDo(vec![of(id, i as u8)]))
                    .into()
            }))
            .spacing(6);
            container(column![name, all].spacing(4)).padding([4, 10]).into()
        };
        // A thin line between kinds of thing.
        let rule = || -> Element<'a, Message> {
            container(container(Space::new()).height(1).width(Fill).style(fill(LINE()))).padding([4, 10]).into()
        };
        // More of the menu, in its place.
        let page = |label: &str, of: MenuOf| -> Element<'a, Message> {
            button(text(label.to_string()).size(12).font(SANS).width(Fill))
                .padding([5, 10])
                .width(Fill)
                .style(quiet(false, VIOLET()))
                .on_press(Message::MenuPage(of))
                .into()
        };
        match &m.of {
            MenuOf::Clip(id, at) => {
                let Some((_, c)) = self.set.clip(*id) else { return Space::new().into() };
                items.push(item("Open", "Double-click", false, vec![Message::OpenClip(*id)]));
                if self.can_loop(*id) {
                    let words = if self.clip_loops().is_some() { "Stop looping" } else { "Loop it" };
                    items.push(item(words, "Shift+Space", false, vec![Message::OpenClip(*id), Message::LoopClip]));
                }
                items.push(rule());
                items.push(item("Duplicate", "Cmd+D", false, vec![Message::Duplicate]));
                let words = if c.looped.is_some() { "Stop repeating it" } else { "Repeat it" };
                items.push(item(words, "Shift+L", false, vec![Message::ClipLoop]));
                if let Some((_, part)) = crate::edit::to_fill(&self.set, *id) {
                    let part: String = part.chars().take(14).collect();
                    items.push(item(&format!("Repeat to the end of {part}"), "", false, vec![Message::FillPart(*id)]));
                }
                let inside = |b: f64| b > c.start + 1e-6 && b < c.start + c.length - 1e-6;
                if let Some(b) = at.map(|b| self.set.near(b)).filter(|b| inside(*b)) {
                    items.push(item("Split here", "", false, vec![Message::SplitAt(b)]));
                }
                // It's of use only where the playhead's over it, unless there's no other way.
                if at.is_none() || inside(self.playhead) {
                    items.push(item("Split at the playhead", "Cmd+E", false, vec![Message::Split]));
                }
                if let Some(b) = at {
                    let (bar, from, long) = crate::time::bar_of(&self.set, *b);
                    if c.start < from - 1e-6 || c.start + c.length > from + long + 1e-6 {
                        let words = format!("Leave bar {} empty", bar + 1);
                        items.push(item(&words, "", false, vec![Message::EmptyBar(*b)]));
                    }
                }
                items.push(item(if c.mute { "Unmute" } else { "Mute" }, "Shift+M", false, vec![Message::ClipMute]));
                items.push(item("Copy", "Cmd+C", false, vec![Message::Copy]));
                items.push(item("Cut", "Cmd+X", false, vec![Message::Cut]));
                items.push(rule());
                items.push(page("Turn it into\u{2026}", MenuOf::ClipInto(*id, *at)));
                items.push(colors(|_, i| Message::ClipColor(i), *id, c.color));
                items.push(item("Delete", "Delete", true, vec![Message::DeleteSelected]));
            }
            MenuOf::ClipInto(id, at) => {
                let Some((_, c)) = self.set.clip(*id) else { return Space::new().into() };
                items.push(page("\u{2190} Turn it into", MenuOf::Clip(*id, *at)));
                items.push(rule());
                use crate::hear::What;
                if c.audio.is_some() {
                    items.push(item("Drums, from its beat", "", false, vec![Message::HearNotes(*id, What::Beat)]));
                    items.push(item("Notes, from its tune", "", false, vec![Message::HearNotes(*id, What::Tune)]));
                    items.push(item("Notes, from its chords", "", false, vec![Message::HearNotes(*id, What::Chords)]));
                    items.push(item("Its parts: drums, bass, voice, rest", "", false, vec![Message::SplitParts(*id)]));
                    items.push(item("A sound to play on the keys", "", false, vec![Message::KeysFromClip(*id)]));
                    items.push(item(
                        "A feel, for other clips to play with",
                        "",
                        false,
                        vec![Message::TakeFeel(Some(*id))],
                    ));
                    items.push(item("One plain recording, edits and all", "", false, vec![Message::ToAudio(*id)]));
                } else {
                    items.push(item("Audio", "", false, vec![Message::ToAudio(*id)]));
                }
                items.push(item("A square in the clip grid", "", false, vec![Message::ClipToGrid(*id)]));
            }
            MenuOf::Hit(key, start) => {
                let (key, start) = (*key, *start);
                let hit = self.open_clip().and_then(|(_, c)| {
                    c.notes.iter().find(|n| n.key == key && (n.start - start).abs() < 1e-6).cloned()
                });
                let Some(n) = hit else { return Space::new().into() };
                let mark = |name: &str, on: bool| if on { format!("{name}  \u{2713}") } else { name.to_string() };
                items.push(container(text("This hit").size(11).font(SANS).color(DIM())).padding([4, 10]).into());
                let loud = n.velocity > 0.95;
                items.push(item(&mark("Louder", loud), "", false, vec![Message::GridAccent(key, start)]));
                items.push(item(&mark("A quick double", n.flam), "", false, vec![Message::GridFlam(key, start)]));
                items.push(rule());
                let now = (n.chance * 4.0).round() as u8;
                for (of4, name) in
                    [(4, "Plays every time"), (3, "3 times in 4"), (2, "Half the time"), (1, "1 time in 4")]
                {
                    items.push(item(&mark(name, now == of4), "", false, vec![Message::HitPlays(key, start, of4)]));
                }
                items.push(rule());
                let step = self.grid;
                let gone = Message::GridPaint { key, from: start, to: start, step, on: false };
                items.push(item("Take it out", "", true, vec![gone]));
            }
            MenuOf::Notes(None) => {
                let clips = self.edited().len();
                let some = match (self.notes.is_empty(), clips) {
                    (false, _) => "The notes you've chosen".to_string(),
                    (_, 0 | 1) => "All the notes".to_string(),
                    (_, n) => format!("All the notes, in {n} clips"),
                };
                items.push(container(text(some).size(11).font(SANS).color(DIM())).padding([4, 10]).into());
                if !self.notes.is_empty() && !self.on_drum_grid() {
                    items.push(item("Duplicate", "Cmd+D", false, vec![Message::Duplicate]));
                    items.push(item("Delete", "Delete", true, vec![Message::DeleteSelected]));
                    if self.chord_in_hand().is_some() {
                        items.push(page("Change this chord\u{2026}", MenuOf::Notes(Some(Tool::Swap))));
                    }
                    items.push(rule());
                }
                let mut tools = vec![Tool::Timing, Tool::Feel, Tool::Rhythm, Tool::Pitch, Tool::Chords, Tool::Ideas];
                if self.on_drum_grid() {
                    tools.retain(|t| !matches!(t, Tool::Pitch | Tool::Chords));
                }
                items.extend(tools.into_iter().map(|t| page(&format!("{}\u{2026}", t.name()), MenuOf::Notes(Some(t)))));
                items.push(rule());
                if !self.on_drum_grid() {
                    items.push(item("Step them in from a keyboard", "", false, vec![Message::StepInput]));
                }
                items.push(item("Write them as code (Wish)", "", false, vec![Message::ClipWish]));
            }
            MenuOf::Notes(Some(tool)) => {
                use crate::edit::Idea;
                items.push(page(&format!("\u{2190} {}", tool.name()), MenuOf::Notes(None)));
                items.push(rule());
                let mut add = |list: &[(&str, Message)]| {
                    items.extend(list.iter().map(|(name, m)| item(name, "", false, vec![m.clone()])));
                };
                match tool {
                    Tool::Timing => add(&[
                        ("Onto the grid", Message::Quantize),
                        ("A little looser", Message::Humanize),
                        ("Join them up", Message::Legato),
                    ]),
                    Tool::Feel => {
                        let now = self.open_clip().and_then(|(_, c)| c.groove.clone());
                        let mark =
                            |name: &str, on: bool| if on { format!("{name}  \u{2713}") } else { name.to_string() };
                        add(&[(&mark("As the song has it", now.is_none()), Message::Feel(None))]);
                        for g in crate::groove::built_in().iter().chain(&self.set.grooves) {
                            let on = now.as_ref() == Some(&g.name);
                            add(&[(&mark(&g.name, on), Message::Feel(Some(g.name.clone())))]);
                        }
                        items.push(rule());
                        items.push(item("Keep this clip's own, for others", "", false, vec![Message::TakeFeel(None)]));
                    }
                    Tool::Rhythm => add(&[
                        ("Strum the chords", Message::Strum),
                        ("Play chords note by note", Message::Arpeggio),
                        ("Repeat them as eighths", Message::Chop(0.5)),
                        ("Repeat them as sixteenths", Message::Chop(0.25)),
                        ("Lead into each with a quick one", Message::Ornament),
                    ]),
                    Tool::Pitch => add(&[
                        ("Up an octave", Message::Transpose(12)),
                        ("Down an octave", Message::Transpose(-12)),
                        ("Up a semitone", Message::Transpose(1)),
                        ("Down a semitone", Message::Transpose(-1)),
                        ("Into the scale", Message::FitScale),
                    ]),
                    Tool::Chords => {
                        for (name, _) in super::roll::CHORDS {
                            add(&[(name, Message::Chord(name.to_string()))]);
                        }
                    }
                    Tool::Swap => {
                        let (root, scale) = self.chord_key();
                        let kind = super::roll::SCALES[scale].0.to_lowercase();
                        let key = format!("{} {kind}", super::roll::NAMES[root as usize]);
                        let about = match self.chord_in_hand() {
                            None => "Click a note of a chord first.".to_string(),
                            Some((_, name)) => {
                                for (r, minor) in crate::chords::that_fit(root, scale) {
                                    let of = super::chord_name(r, minor);
                                    let mark = if name.as_ref() == Some(&of) { "  \u{2713}" } else { "" };
                                    add(&[(&format!("{of}{mark}"), Message::SwapChord(r, minor))]);
                                }
                                format!("These go with {}. Try a few: you hear each.", key)
                            }
                        };
                        let about = text(about).size(11).font(SANS).color(DIM());
                        items.push(container(about).padding([4, 10]).into());
                    }
                    Tool::Ideas => {
                        if self.on_drum_grid() {
                            add(&[("A beat", Message::Idea(Idea::Beat))]);
                        } else {
                            add(&[
                                ("A tune", Message::Idea(Idea::Tune)),
                                ("A bass line", Message::Idea(Idea::Bass)),
                                ("Some chords", Message::Idea(Idea::Chords)),
                            ]);
                        }
                        items.push(
                            container(
                                text("It takes the place of what's in the clip. Ask again for another.")
                                    .size(11)
                                    .font(SANS)
                                    .color(DIM()),
                            )
                            .padding([4, 10])
                            .into(),
                        );
                    }
                }
            }
            MenuOf::Drum(track, key) => {
                let name = crate::drums::name(*key).unwrap_or("Drum");
                items.push(
                    container(text(format!("{name} from")).size(11).font(SANS).color(DIM())).padding([4, 10]).into(),
                );
                let now = self.drum_from(*track, *key);
                for k in crate::drums::kits() {
                    let mark = if now == Some(k) { "  \u{2713}" } else { "" };
                    let label = format!("{}{mark}", k.unwrap_or("The plain kit"));
                    items.push(item(&label, "", false, vec![Message::DrumFrom(*track, *key, k.map(Into::into))]));
                }
                items.push(rule());
                let other = if self.drum_layer(*track, *key).is_some() && now.is_none() {
                    "Show the sound it has"
                } else {
                    "Any other sound\u{2026}"
                };
                items.push(item(other, "", false, vec![Message::SelectTrack(*track), Message::PadSound(*key)]));
            }
            MenuOf::Square(track, r) => {
                let clip = self.set.scenes.get(*r).and_then(|s| {
                    self.set.track(*track)?.slots.iter().find(|x| x.scene == s.id).map(|x| x.clip.clone())
                });
                let (t, r) = (*track, *r);
                let pick = Message::GridChoose(t, r);
                let audio = self.set.track(t).is_some_and(|t| t.kind == Kind::Audio);
                match clip {
                    Some(c) => {
                        items.push(item("Start it", "", false, vec![Message::GridPress(c.id), Message::GridRelease]));
                        items.push(item("Put it on the timeline", "", false, vec![Message::GridToSong(c.id)]));
                        items.push(item("Duplicate", "Cmd+D", false, vec![pick.clone(), Message::Duplicate]));
                        items.push(item("Copy", "Cmd+C", false, vec![pick.clone(), Message::Copy]));
                        items.push(item("Cut", "Cmd+X", false, vec![pick.clone(), Message::Cut]));
                        let words = if c.looped.is_some() { "Play it once" } else { "Repeat" };
                        items.push(item(words, "Shift+L", false, vec![pick.clone(), Message::ClipLoop]));
                        items.push(colors(|_, i| Message::ClipColor(i), c.id, c.color));
                        items.push(item("Delete", "Delete", true, vec![pick, Message::DeleteSelected]));
                    }
                    None => {
                        if !audio {
                            items.push(item("Add a clip", "Click", false, vec![Message::GridAdd(t, r)]));
                        }
                        items.push(item("Record here", "", false, vec![Message::GridTake(t, r)]));
                        if self.has_copied() {
                            items.push(item("Paste", "Cmd+V", false, vec![pick, Message::Paste]));
                        }
                    }
                }
            }
            MenuOf::Scene(r) => {
                let id = self.set.scenes.get(*r).map(|s| s.id);
                items.push(item("Start them all", "", false, vec![Message::GridScene(*r)]));
                items.push(item("Rename", "Double-click", false, vec![Message::SceneRename(id)]));
                items.push(item("Delete the row", "", true, vec![Message::SceneDelete(*r)]));
            }
            MenuOf::Lane(id, beat) => {
                let Some(t) = self.set.track(*id) else { return Space::new().into() };
                if t.kind == Kind::Instrument {
                    let (_, start, _) = crate::time::bar_of(&self.set, *beat);
                    items.push(item(
                        "Add a clip here",
                        "Double-click",
                        false,
                        vec![Message::CreateClip { track: *id, start }],
                    ));
                }
                if self.has_copied() {
                    items.push(item(
                        "Paste here",
                        "Cmd+V",
                        false,
                        vec![Message::Seek(beat.floor()), Message::SelectTrack(*id), Message::Paste],
                    ));
                }
                items.push(item(
                    "Bring in a sound file\u{2026}",
                    "Cmd+I",
                    false,
                    vec![Message::Seek(beat.floor()), Message::ImportAudio],
                ));
                items.push(item(
                    "Name a part from here",
                    "",
                    false,
                    vec![Message::AddMarker(crate::time::nearest_bar(&self.set, *beat))],
                ));
                items.push(item("Track options\u{2026}", "", false, vec![Message::TrackMenu(*id)]));
            }
            MenuOf::Time(beat) => {
                let (bar, start, _) = crate::time::bar_of(&self.set, *beat);
                // The bars marked on the ruler, if it's one of several.
                let (a, b) = (self.set.loop_start, self.set.loop_end);
                let first = crate::time::bar_of(&self.set, a).0;
                let last = crate::time::bar_of(&self.set, (b - 1e-6).max(a)).0;
                let marked = (self.set.looping && *beat >= a && *beat < b && last > first)
                    .then(|| (crate::time::bar_start(&self.set, first), last - first + 1));
                let bar = bar + 1;
                let part = self.set.markers.iter().position(|m| (m.beat - *beat).abs() < 1e-6);
                if let Some(i) = part {
                    // A part: what's done to it, not to the bar it begins with.
                    let name = &self.set.markers[i].name;
                    items.push(item(&format!("Rename {name}"), "Double-click", false, vec![Message::AddMarker(*beat)]));
                    let whole = crate::edit::part_bars(&self.set, i).is_some();
                    if whole {
                        items.push(item(&format!("Play {name} twice"), "", false, vec![Message::PartTwice(i)]));
                    }
                    if i > 0 && crate::edit::can_go_later(&self.set, i - 1) {
                        let to = format!("Move {name} earlier");
                        items.push(item(&to, "", false, vec![Message::PartLater(i - 1, i)]));
                    }
                    if crate::edit::can_go_later(&self.set, i) {
                        items.push(item(&format!("Move {name} later"), "", false, vec![Message::PartLater(i, i)]));
                    }
                    items.push(item("Put an empty bar before it", "", false, vec![Message::InsertBars(start, 1)]));
                    items.push(item("Put four before it", "", false, vec![Message::InsertBars(start, 4)]));
                    items.push(item(
                        "Change the speed here",
                        "",
                        false,
                        vec![Message::Seek(start), Message::AddTempo, Message::SetTab(Tab::Song)],
                    ));
                    if whole {
                        items.push(item(&format!("Take out {name}"), "", true, vec![Message::PartOut(i)]));
                    }
                    items.push(item("Only take off its name", "", true, vec![Message::RemoveMarker(i)]));
                } else {
                    if self.a_loop() {
                        items.push(item("Make it a song", "", false, vec![Message::MakeSong]));
                    }
                    if let Some((at, n)) = marked {
                        let which = format!("Play bars {} to {} twice", first + 1, last + 1);
                        items.push(item(&which, "", false, vec![Message::RepeatBars(at, n)]));
                    }
                    items.push(item(&format!("Play bar {bar} twice"), "", false, vec![Message::RepeatBars(start, 1)]));
                    items.push(item("Put an empty bar before it", "", false, vec![Message::InsertBars(start, 1)]));
                    items.push(item("Put four before it", "", false, vec![Message::InsertBars(start, 4)]));
                    items.push(item(
                        "Change the speed here",
                        "",
                        false,
                        vec![Message::Seek(start), Message::AddTempo, Message::SetTab(Tab::Song)],
                    ));
                    items.push(item(
                        "Name a part from here",
                        "Double-click",
                        false,
                        vec![Message::AddMarker(crate::time::nearest_bar(&self.set, *beat))],
                    ));
                    items.push(item(&format!("Take out bar {bar}"), "", true, vec![Message::RemoveBars(start, 1)]));
                    if let Some((at, n)) = marked {
                        let which = format!("Take out bars {} to {}", first + 1, last + 1);
                        items.push(item(&which, "", true, vec![Message::RemoveBars(at, n)]));
                    }
                }
            }
            MenuOf::Knob(id, target, name, def) => {
                use crate::model::Target;
                items.push(
                    container(text(name.clone()).size(11).font(SANS).color(DIM()))
                        .padding([4, 10])
                        .height(ITEM_H)
                        .into(),
                );
                items.push(item(
                    "Draw its changes over the song",
                    "",
                    false,
                    vec![Message::Automate(*id, target.clone())],
                ));
                if !matches!(target, Target::Knob { .. }) {
                    items.push(item("Make it move by itself", "", false, vec![Message::ModRoute(*id, target.clone())]));
                    let mods = self.set.track(*id).map_or(&[][..], |t| &t.mods[..]);
                    for k in mods.iter().filter(|m| m.turned().is_some()).take(4) {
                        if k.routes.iter().any(|r| r.target == *target) {
                            continue;
                        }
                        items.push(item(
                            &format!("Turn it with {}", k.name),
                            "",
                            false,
                            vec![Message::KnobRoute(*id, Some(k.id), target.clone())],
                        ));
                    }
                    items.push(item(
                        "Turn it and others with one knob",
                        "",
                        false,
                        vec![Message::KnobRoute(*id, None, target.clone())],
                    ));
                }
                let back = match target {
                    Target::Instrument { id: p } => Some(Message::InstParam(*id, p.clone(), *def)),
                    Target::Device { device, param } => Some(Message::DeviceParam(*device, *param, *def)),
                    Target::Knob { knob } => Some(Message::ModSet(*id, *knob, 7, *def)),
                    _ => None,
                };
                if let Some(m) = back {
                    items.push(item("Reset", "Double-click", false, vec![m, Message::Released]));
                }
            }
            MenuOf::Track(id) => {
                let Some(t) = self.set.track(*id) else { return Space::new().into() };
                let id = *id;
                items.push(item(
                    "Sound & effects",
                    "",
                    false,
                    vec![Message::SelectTrack(id), Message::SetTab(Tab::Devices)],
                ));
                if t.kind == Kind::Instrument {
                    items.push(item(
                        "Add a clip",
                        "",
                        false,
                        vec![Message::CreateClip {
                            track: id,
                            start: crate::time::bar_of(&self.set, self.playhead.max(0.0)).1,
                        }],
                    ));
                }
                let lanes: Vec<String> =
                    super::arrange::lane_targets(&self.set, t).into_iter().map(|(n, _)| n).collect();
                items.push(
                    container(
                        pick_list(lanes, None::<String>, move |n| Message::MenuDo(vec![Message::ShowLane(id, n)]))
                            .named("Draw changes to")
                            .placeholder("Draw changes to…")
                            .text_size(11)
                            .padding([4, 8])
                            .width(Fill)
                            .style(picker),
                    )
                    .padding([4, 7])
                    .into(),
                );
                // With one keyboard there's nothing to choose.
                let mut boards: Vec<String> =
                    self.wires.ports.iter().filter(|p| !p.contains("Through")).cloned().collect();
                if self.air_is_on() {
                    boards.push(crate::bluetooth::AIR.into());
                }
                if t.kind == Kind::Instrument && (boards.len() > 1 || t.keyboard.is_some()) {
                    const ANY: &str = "Any keyboard, when it's chosen";
                    let now = t.keyboard.clone().unwrap_or(ANY.into());
                    boards.insert(0, ANY.into());
                    if !boards.contains(&now) {
                        boards.push(now.clone());
                    }
                    items.push(
                        container(
                            column![
                                text("Played by").size(11).font(SANS).color(DIM()),
                                pick_list(boards, Some(now), move |n| {
                                    Message::MenuDo(vec![Message::Keyboard(id, (n != ANY).then_some(n))])
                                })
                                .named("Played by")
                                .text_size(11)
                                .padding([4, 8])
                                .width(Fill)
                                .style(picker)
                            ]
                            .spacing(3),
                        )
                        .padding([4, 7])
                        .into(),
                    );
                }
                if t.kind == Kind::Group {
                    let word = if t.together { "Edit its tracks one by one" } else { "Edit its tracks as one" };
                    items.push(item(word, "", false, vec![Message::Together(id)]));
                }
                if t.kind != Kind::Master {
                    items.push(item("Rename", "F2", false, vec![Message::Rename(Some(id))]));
                    items.push(item("Duplicate the track", "Shift+Cmd+D", false, vec![Message::DuplicateTrack(id)]));
                    if t.kind == Kind::Instrument {
                        items.push(item("Freeze to audio (spares the CPU)", "", false, vec![Message::Freeze(id)]));
                    }
                    // The way they're laid out here.
                    let down = self.view == super::View::Arrange;
                    let (before, after) = if down { ("Up", "Down") } else { ("Left", "Right") };
                    items.push(
                        container(
                            row![
                                text("Move it").size(12).font(SANS).width(Fill),
                                small(before, false, VIOLET(), Message::MenuDo(vec![Message::MoveTrack(id, -1)])),
                                small(after, false, VIOLET(), Message::MenuDo(vec![Message::MoveTrack(id, 1)])),
                            ]
                            .spacing(6)
                            .align_y(Alignment::Center),
                        )
                        .padding([4, 10])
                        .into(),
                    );
                    let side = |name, to: i8| {
                        small(name, t.side == to, VIOLET(), Message::MenuDo(vec![Message::Side(id, to)]))
                    };
                    // It's for playing live: where it's to be seen, or where it's been used.
                    if self.view != super::View::Arrange || t.side != 0 {
                        items.push(
                            container(
                                row![
                                    text("Crossfader").size(12).font(SANS).width(Fill),
                                    side("Left", -1),
                                    side("Off", 0),
                                    side("Right", 1),
                                ]
                                .spacing(4)
                                .align_y(Alignment::Center),
                            )
                            .padding([4, 10])
                            .into(),
                        );
                    }
                    items.push(colors(Message::TrackColor, id, self.set.track(id).map(|t| t.color % 6)));
                    items.push(item("Delete the track", "", true, vec![Message::RemoveTrack(id)]));
                }
            }
        }
        // And what's named over the colours.
        n += items.len() as f32 * ITEM_H + 30.0;
        let at = m.at;
        let mut list = column![].width(Fill);
        for i in items {
            list = list.push(i);
        }
        let card = container(list).padding(6).width(MENU_W).style(|_: &Theme| container::Style {
            background: Some(iced::Background::Color(ink(iced::color!(0x141822)))),
            border: iced::Border { color: ink(iced::color!(0x343a4c)), width: 1.0, radius: 8.0.into() },
            // No shadow: the software renderer repaints it over the menu's own words.
            ..Default::default()
        });
        // Kept inside the window, whatever its size.
        let card = iced::widget::opaque(card);
        let (w, h) = self.size;
        let x = at.x.min(w - MENU_W - 6.0).max(4.0);
        let y = at.y.min(h - n - 6.0).max(4.0);
        iced::widget::stack![
            mouse_area(container(Space::new()).width(Fill).height(Fill))
                .on_press(Message::CloseMenu)
                .on_right_press(Message::CloseMenu),
            pin(card).x(x).y(y),
        ]
        .into()
    }
}
