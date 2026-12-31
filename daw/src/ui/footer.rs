// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The bar along the bottom: the panel's pages, then what's just happened, or else what there is to
//! do here, and anything that needs putting right.

use iced::widget::tooltip::Position;
use iced::widget::{column, container, progress_bar, row, text};
use iced::{Alignment, Element, Fill};

use super::arrange::{quiet_at, small_at};
use super::say::button;
use super::style::*;
use super::tips::tip;
use super::widgets::meter_norm;
use super::{App, AutoMode, Message, Tab, View};
use crate::model::Kind;

impl App {
    pub fn footer(&self) -> Element<'_, Message> {
        // What's on elsewhere makes way for a message there'd be no room for: that's gone again in a moment.
        let tight = self.footer_is_tight();
        let modes = if self.status.is_empty() || !tight { self.modes_on() } else { vec![] };
        let bar = row![self.page_buttons(), self.footer_words(tight)]
            .extend(self.next_things())
            .extend(self.to_put_right())
            .push((!modes.is_empty()).then(|| row(modes).spacing(4)))
            .push(self.how_loud())
            .push(self.how_busy())
            .push(self.master_meter());
        container(bar.spacing(14).align_y(Alignment::Center))
            // Two lines of words fit, and it's no taller for them: nothing above moves as they change.
            .height(29.6)
            .align_y(Alignment::Center)
            .padding([0, 12])
            .clip(true)
            .width(Fill)
            .style(panel)
            .into()
    }

    fn page_buttons(&self) -> Element<'_, Message> {
        let page =
            |name, tab| quiet_at(name, self.panel && self.tab == tab, BLUE(), Message::SetTab(tab), Position::Top);
        let show = if self.panel { "Hide" } else { "Show" };
        row![
            page("Browse", Tab::Browse),
            page("Sound & effects", Tab::Devices),
            page("Clip", Tab::Editor),
            page("Song", Tab::Song),
            page("Wish", Tab::Script),
            page("History", Tab::History),
            page("Setup", Tab::Setup),
            // Not a page of its own: it's for whichever's there.
            container(iced::widget::Space::new()).width(1).height(14).style(fill(LINE())),
            quiet_at(show, false, VIOLET(), Message::TogglePanel, Position::Top),
        ]
        .spacing(4)
        .align_y(Alignment::Center)
        .into()
    }

    /// One thing at a time: what's just happened, or else what there is to do here. It gives way to the
    /// buttons beside it, which can't be read if they aren't there.
    fn footer_words(&self, tight: bool) -> Element<'_, Message> {
        if self.status.is_empty() {
            // With a note in hand, it's about that one.
            let hint = self.about_notes().unwrap_or_else(|| self.hint().into());
            return dim(hint).width(Fill).into();
        }
        let color = if bad_news(&self.status) { AMBER() } else { MINT() };
        let words = text(self.status.clone()).size(11).font(SANS).color(color).width(Fill);
        // All of it, where there's not the room.
        if tight { tip(words, self.status.clone(), "", Position::Top) } else { words.into() }
    }

    /// Whether what's just happened has less room than it needs, going by how many letters there are.
    fn footer_is_tight(&self) -> bool {
        let wide = |chars: usize| chars as f32 * 6.0;
        let buttons = [
            (self.hushed().is_some(), wide(self.hushed().map_or(0, |h| h.len() + 14))),
            (self.output.is_none(), 110.0),
            (self.too_loud().is_some(), 250.0),
            (!self.loose().is_empty(), 135.0),
            (!self.played_over().is_empty(), 95.0),
        ];
        let beside: f32 = buttons.iter().filter(|b| b.0).map(|b| b.1).sum();
        (self.size.0 - 1000.0 - beside) * 2.0 < wide(self.status.chars().count())
    }

    /// What there is to do here.
    fn hint(&self) -> &'static str {
        let clip = self.open_clip().map(|(_, c)| c);
        let track = self.track.and_then(|id| self.set.track(id));
        if self.recording {
            return if self.piano_on() {
                "Recording. Play with the letters: A is the first note. The space bar stops."
            } else {
                "Recording. Press the red button again, or the space bar, to stop."
            };
        }
        match self.view {
            View::Mixer => {
                return "Drag a fader, or double-click it to put it back. Click a track's name to see its effects, \
                        double-click to rename it, or drag it along.";
            }
            View::Studio if track.is_some_and(|t| super::studio::as_it_came(t).is_some()) => {
                return "Your changes are kept with this song. Save this sound to use it in others.";
            }
            View::Studio if self.piano_on() && self.key_now().is_some() => {
                return "Turn a dial or drag the picture, and listen. The marked keys go with your song.";
            }
            View::Studio => return "Turn a dial or drag the picture, and listen. Play with your computer's keys.",
            View::Stage => {
                return "Play your song live: jump between its parts, and drag in the box to change the sound.";
            }
            View::Score => return "The song as code: change it and run it, or copy it somewhere.",
            View::Clips => return self.grid_hint(),
            View::Arrange => {}
        }
        match self.tab {
            Tab::Editor if self.panel && clip.is_some() => self.clip_hint(),
            Tab::Browse if self.panel => {
                "Click a name to hear it, double-click to add it, or drag it onto the song. Type to search."
            }
            Tab::Song if self.panel => "What goes for the whole song: its speed, its beat and its parts.",
            Tab::Script if self.panel => "Music written as code. Press Run to hear it with the song.",
            Tab::History if self.panel => "Go back to before anything you've done, or open an earlier save.",
            Tab::Setup if self.panel => "Where sound comes out and goes in, keyboards, plugins and the look.",
            _ if self.set.tracks.is_empty() => "Add a track to start, or drop a sound file on the window.",
            _ if track.is_some_and(|t| t.kind == Kind::Audio) => {
                "Press the red button to record on the chosen track. Rec picks out several."
            }
            _ => "Double-click a row to add a clip. A track and a chosen clip each have a \u{2026} for more",
        }
    }

    /// The same, on the page of clips to start.
    fn grid_hint(&self) -> &'static str {
        let empty_clip = self.open_clip().is_some_and(|(_, c)| c.notes.is_empty() && c.audio.is_none());
        if self.panel && self.tab == Tab::Browse {
            "Click a name to hear it, double-click to add it, or drag it onto a square. Type to search."
        } else if self.set.tracks.iter().all(|t| t.slots.is_empty()) {
            "Click a square to put a clip in it, or press the red button and play one in. Clips go round and round."
        } else if self.panel && self.tab == Tab::Editor && empty_clip {
            "Click in the clip below to add notes, or press the red button and play them."
        } else if self.empty_square().is_some() {
            "Press the red button to record into this square, or right-click it for more."
        } else if self.grid_going() {
            "Like it? Press the red button, and what you start and stop here is laid out as a song in Arrange."
        } else {
            "Press the arrow to start a clip, or the clip to change it. Its \u{2026} has more."
        }
    }

    /// The same, for the clip that's open.
    fn clip_hint(&self) -> &'static str {
        let clip = self.open_clip().map(|(_, c)| c);
        if self.on_drum_grid() {
            "Click a square for a hit, or drag along a row for several. Drag along the numbers to loop just those beats."
        } else if clip.is_some_and(|c| c.audio.is_some() && !c.takes.is_empty()) {
            "Pick the take that plays. For only part of it, drag across that part of the wave first."
        } else if clip.is_some_and(|c| c.audio.is_some()) {
            "Drag across part of the wave to take it out. Scroll to zoom in. Double-click a moment to pin it to a beat."
        } else if self.key_now().is_some() {
            "Click to add a note: the coloured rows go with your song. Double-click one to delete it. Drag a box to pick \
             several."
        } else {
            "Click to add a note, and double-click it to delete it. Drag a box round several to pick them."
        }
    }

    /// What the chosen notes are, and what's to be done with them.
    fn about_notes(&self) -> Option<String> {
        let here = matches!(self.view, View::Arrange | View::Clips);
        if self.recording || self.on_drum_grid() || !self.on_notes() || !here {
            return None;
        }
        let (_, clip) = self.open_clip()?;
        let key = |i: usize| Some(super::roll::key_name(clip.notes.get(i)?.key));
        Some(match (&self.notes[..], self.chord_in_hand()) {
            ([], _) => return None,
            ([one], Some((_, Some(name)))) => format!(
                "This note's {}, in the chord {name}. Drag it to move it, and Delete takes it out. “Change the notes…” \
                 has other chords that fit.",
                key(*one)?
            ),
            (all, Some((of, Some(name)))) if all.len() == of.len() => {
                format!("That's {name}. Drag a note to move the whole chord. “Change the notes…” has others that fit.")
            }
            ([one], _) => format!(
                "This note's {}. Drag it to move it, or its end to make it longer. The arrow keys move it too, and \
                 Delete takes it out.",
                key(*one)?
            ),
            (all, _) => format!(
                "{} notes picked. Drag one to move them all. The arrow keys move them too, and Delete takes them out.",
                all.len()
            ),
        })
    }

    /// What may be wanted after what's just been done.
    fn next_things(&self) -> Vec<Element<'_, Message>> {
        let next = |name, does| small_at(name, true, MINT(), does, Position::Top);
        let mut all = vec![];
        if !self.played_over().is_empty() {
            all.push(next("Only the new", Message::OnlyNew));
        }
        // A sound that's just been picked is what's being tried, before the part it plays.
        if self.next_sound().is_some() {
            all.push(next("Next sound", Message::NextSound));
        } else if self.another().is_some() {
            all.push(next("Another one", Message::AnotherOne));
        }
        if !self.loose().is_empty() {
            all.push(next("Tidy what I played", Message::InTime));
        }
        if self.just_made() {
            all.push(next("Show it", Message::ShowMade));
        }
        all
    }

    /// Why it may not sound as it should, each with a press to put it right.
    fn to_put_right(&self) -> Vec<Element<'_, Message>> {
        let mut all = vec![];
        // The timeline goes by in silence while the grid has its tracks, and the way back is on another page.
        if self.playing && self.view == View::Arrange && self.grid_going() {
            all.push(alert(
                "Playing from Clips. Back to the song",
                "Clips started or stopped on the Clips page play instead of what's here. This hands their tracks back",
                Message::GridSong,
            ));
        }
        if let Some(what) = self.hushed() {
            all.push(alert(
                format!("{what}. Hear all"),
                "Solo on a track silences the others, and Mute silences that one. This puts them all back",
                Message::HearAll,
            ));
        }
        // More than fits comes out as crackling, and whoever hears it can't tell what from.
        if self.too_loud().is_some() {
            all.push(alert(
                "Too loud, so it crackles. Turn it down",
                "All the tracks together are more than fits. This turns Master down by just enough",
                Message::TurnDown,
            ));
        }
        // No sound is the first thing to put right, so it stays until it is.
        if self.output.is_none() {
            all.push(alert(
                "No sound. Fix it",
                "Prismo can't find anything to play through. Setup has the choices",
                Message::SetTab(Tab::Setup),
            ));
        }
        all
    }

    /// What's been set elsewhere, and changes what happens here. A press turns it off.
    fn modes_on(&self) -> Vec<Element<'_, Message>> {
        // How many others there are to keep time with.
        const LINK: [&str; 9] =
            ["Link", "Link 1", "Link 2", "Link 3", "Link 4", "Link 5", "Link 6", "Link 7", "Link 8+"];
        let on = |name, color, does| small_at(name, true, color, does, Position::Top);
        let mut all = vec![];
        if self.set.punch {
            all.push(on("Records in the loop", ROSE(), Message::TogglePunch));
        }
        match self.agents_here() {
            0 => {}
            1 => all.push(on("Agent connected ×", MINT(), Message::SendAgentsAway)),
            _ => all.push(on("Agents connected ×", MINT(), Message::SendAgentsAway)),
        }
        if self.auto_mode != AutoMode::Read {
            all.push(on("Records knobs", AMBER(), Message::AutoSet(AutoMode::Read)));
        }
        if let Some(crate::together::Lead::Link(link)) = &self.lead_shown() {
            all.push(on(LINK[link.others().min(8)], MINT(), Message::KeepTime(super::With::Alone)));
        }
        all
    }

    /// How loud it is belongs with mixing.
    fn how_loud(&self) -> Option<Element<'_, Message>> {
        let (now, lately, overall) = self.lufs;
        if self.view != View::Mixer || overall <= -69.0 {
            return None;
        }
        let color = if lately > -9.0 { AMBER() } else { DIM() };
        Some(tip(
            text(format!("{overall:.1} LUFS")).size(11).font(MONO).color(color),
            format!(
                "How loud the song is so far. Streaming sites play at about -14. Now: {now:.0}, last 3 seconds: \
                 {lately:.0}"
            ),
            "",
            Position::Top,
        ))
    }

    /// How hard the computer works only matters near the end of it.
    fn how_busy(&self) -> Option<Element<'_, Message>> {
        if self.load <= 0.6 {
            return None;
        }
        Some(tip(
            text(format!("Computer {:.0}% busy", self.load * 100.0)).size(11).font(SANS).color(AMBER()),
            "How hard the sound is working the computer. Near 100% it crackles: freeze a track, or raise the buffer: \
             Setup, More settings",
            "",
            Position::Top,
        ))
    }

    fn master_meter(&self) -> Element<'_, Message> {
        let master = self.plan.slots.len().saturating_sub(1);
        let (left, right) = self.meters.get(master).copied().unwrap_or((0.0, 0.0));
        let bar = |level| progress_bar(0.0..=1.0, meter_norm(level)).girth(3).length(110);
        column![bar(left), bar(right)].spacing(2).into()
    }
}

/// Something that's wrong, and what a press does about it.
fn alert<'a>(words: impl text::IntoFragment<'a>, about: &'static str, does: Message) -> Element<'a, Message> {
    let press = button(text(words).size(11).font(SANS)).padding([4, 8]).style(chip(true, AMBER())).on_press(does);
    tip(press, about, "", Position::Top)
}

/// Whether what's just happened is something going wrong.
pub(super) fn bad_news(s: &str) -> bool {
    ["Can't", "Couldn't", "The file was damaged", "No ", "It has no", "Nothing", "Save the project first"]
        .iter()
        .any(|w| s.starts_with(w))
}
