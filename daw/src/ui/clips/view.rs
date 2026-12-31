// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The Clips view around its squares: the bar above, the crossfader, and how a clip starts.

use iced::widget::column;

use super::*;

impl App {
    /// The crossfader, if any track's on it.
    pub(in crate::ui) fn crossfader(&self) -> Option<Element<'_, Message>> {
        let on = |side: i8| -> String {
            let v: Vec<&str> = self.set.tracks.iter().filter(|t| t.side == side).map(|t| t.name.as_str()).collect();
            match v[..] {
                [] => "Nothing".into(),
                [one] => one.into(),
                _ => format!("{} tracks", v.len()),
            }
        };
        self.set.tracks.iter().any(|t| t.side != 0).then(|| {
            row![
                text(on(-1)).size(12).font(SANS).color(MINT()),
                crate::ui::say::slider(-1.0..=1.0, self.set.crossfade, Message::Crossfade)
                    .named("Crossfader")
                    .shows(crate::ui::say::side)
                    .step(0.01_f32)
                    .width(140)
                    .on_release(Message::Released)
                    .style(either_way(VIOLET(), (self.set.crossfade + 1.0) / 2.0)),
                text(on(1)).size(12).font(SANS).color(ROSE()),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into()
        })
    }

    pub fn clips_view(&self) -> Element<'_, Message> {
        let waits = pick_list(Wait::ALL.to_vec(), Some(self.set.wait), Message::GridWait)
            .named("Clips start on")
            .text_size(12)
            .padding([4, 8])
            .style(picker);
        let mut tools = row![
            text("Clips start").size(12).font(SANS).color(DIM()),
            tips::tip(
                waits,
                "When a clip you press begins, so that it comes in in time",
                "",
                iced::widget::tooltip::Position::Bottom
            ),
            small("Stop all", false, ROSE(), Message::GridStop(None)),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        if self.grid_going() && self.playing {
            tools = tools.push(small("Back to the song", false, AMBER(), Message::GridSong));
        }
        tools = tools.push(self.crossfader());
        tools = tools.push(small("Keep what I played", false, MINT(), Message::KeepPlayed));
        let empty = self.set.tracks.iter().all(|t| t.slots.is_empty());
        if empty && self.set.tracks.iter().any(|t| !t.clips.is_empty()) {
            tools = tools.push(small("Fill it from the timeline", true, MINT(), Message::GridFromSong));
        }
        tools = tools.push(Space::new().width(Fill));
        if let Some(id) = self.launcher.naming
            && let Some(s) = self.set.scenes.iter().find(|s| s.id == id)
        {
            tools = tools.push(
                text_input("Name", &s.name)
                    .named("Row name")
                    .id("scene")
                    .on_input(move |n| Message::SceneName(id, n))
                    .on_submit(Message::SceneRename(None))
                    .on_escape(Message::NameBack)
                    .size(12)
                    .width(160)
                    .padding([4, 7])
                    .style(field),
            );
        }
        let add = |label: &'static str, k: Kind, inst| small(label, false, VIOLET(), Message::AddTrack(k, inst));
        use crate::model::Instrument;
        tools = tools.push(
            row![
                dim("Add a track"),
                add("Synth", Kind::Instrument, Instrument::prism(Some("Pluck"))),
                add("Drums", Kind::Instrument, Instrument::kit()),
                add("Piano", Kind::Instrument, Instrument::sampler("Grand piano")),
                add("Audio", Kind::Audio, Instrument::kit()),
            ]
            .spacing(5)
            .align_y(Alignment::Center),
        );
        let cols = columns(&self.set);
        let rows = (self.set.scenes.len() + 1).max(LEAST);
        let mut size = Size::new(SCENES + COL * cols.len() as f32 + 8.0, HEAD + ROW * rows as f32 + 6.0);
        if self.holding.is_some() {
            // Room for a track of its own, wherever there's nothing yet.
            size.width = (size.width + COL).max(self.size.0);
        }
        let run = self.player.as_ref().map_or(0.0, |p| p.shared.run());
        let now = cols.iter().map(|t| self.on_grid(t.id)).collect();
        let grid = canvas_of(Squares {
            set: &self.set,
            cols,
            rows,
            now,
            at: self.launcher.at,
            track: self.track,
            taking: self.launcher.taking.map(|t| (t.track, t.row, run >= t.from)),
            blink: run.fract() < 0.5,
            playing: self.playing,
            pads: self.on_pads(),
            holding: self.holding.clone(),
        })
        .width(size.width)
        .height(size.height);
        let grid = crate::ui::say::many("Clip grid", grid, |a| self.square_words(a));
        let both = scrollable::Direction::Both { vertical: Default::default(), horizontal: Default::default() };
        let body: Element<_> = scrollable(grid).id("squares").direction(both).width(Fill).height(Fill).into();
        column![container(tools).padding([8, 12]).width(Fill).style(panel), body].height(Fill).into()
    }

    /// How a clip in the grid starts, over its notes.
    pub(in crate::ui) fn launch_line(&self, clip: u64) -> Option<Element<'_, Message>> {
        let (_, slot) = self.set.slot(clip)?;
        let l = slot.launch.clone();
        let word = |s: &'static str| dim(s);
        let a = l.clone();
        let how = pick_list(How::ALL.to_vec(), Some(l.how), move |how| {
            Message::Launching(clip, Launching { how, ..a.clone() })
        })
        .named("Pressing it");
        #[derive(Clone, PartialEq)]
        struct When(Option<Wait>);
        impl std::fmt::Display for When {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                match self.0 {
                    Some(w) => w.fmt(f),
                    None => f.write_str("As the grid does"),
                }
            }
        }
        let whens: Vec<When> = std::iter::once(None).chain(Wait::ALL.map(Some)).map(When).collect();
        let a = l.clone();
        let when = pick_list(whens, Some(When(l.wait)), move |w| {
            Message::Launching(clip, Launching { wait: w.0, ..a.clone() })
        })
        .named("When it starts");
        #[derive(Clone, PartialEq)]
        struct What(Option<Go>);
        impl std::fmt::Display for What {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                match self.0 {
                    Some(g) => g.fmt(f),
                    None => f.write_str("it plays on"),
                }
            }
        }
        let whats: Vec<What> = std::iter::once(None).chain(Go::ALL.map(Some)).map(What).collect();
        let bar = time::bar_of(&self.set, 0.0).2;
        let long = slot.clip.looped.map_or(slot.clip.length, |x| x.end - x.start);
        let a = l.clone();
        let go = pick_list(whats, Some(What(l.then.map(|t| t.go))), move |g| {
            let then = g.0.map(|go| Then { go, ..a.then.unwrap_or(Then { after: long, go, chance: 1.0 }) });
            Message::Launching(clip, Launching { then, ..a.clone() })
        })
        .named("And then");
        let mut line = row![
            word("Pressing it"),
            how.text_size(11).padding([4, 7]).style(picker),
            word("When"),
            when.text_size(11).padding([4, 7]).style(picker),
            small(
                "Carry on",
                l.carry_on,
                VIOLET(),
                Message::Launching(clip, Launching { carry_on: !l.carry_on, ..l.clone() })
            ),
            word("Then"),
            go.text_size(11).padding([4, 7]).style(picker),
        ]
        .spacing(6)
        .align_y(Alignment::Center);
        if let Some(t) = l.then {
            let after =
                |after: f64| Message::Launching(clip, Launching { then: Some(Then { after, ..t }), ..l.clone() });
            let bars = t.after / bar;
            line = line.push(word("after"));
            line = line.push(small("-", false, VIOLET(), after((t.after - bar).max(bar))));
            line = line.push(text(format!("{bars:.0} bar{}", if bars == 1.0 { "" } else { "s" })).size(11).font(MONO));
            line = line.push(small("+", false, VIOLET(), after(t.after + bar)));
            let to = if t.chance > 0.99 {
                0.75
            } else if t.chance > 0.6 {
                0.5
            } else if t.chance > 0.3 {
                0.25
            } else {
                1.0
            };
            let words = if t.chance > 0.99 {
                "every time".to_string()
            } else {
                format!("{:.0}% of the time", t.chance * 100.0)
            };
            line = line.push(small(
                words,
                t.chance < 0.99,
                AMBER(),
                Message::Launching(clip, Launching { then: Some(Then { chance: to, ..t }), ..l.clone() }),
            ));
        }
        Some(container(line).padding([0, 10]).into())
    }
}
