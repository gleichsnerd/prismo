// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Notes: the piano roll or the drum squares, and the tools over them.

use iced::widget::column;

use super::*;

/// How finely a bar can be divided: what it's called, and how long a step is in beats.
const GRIDS: [(&str, f64); 6] = [
    ("1/4", 1.0),
    ("1/8", 0.5),
    ("1/8 triplet", 1.0 / 3.0),
    ("1/16", 0.25),
    ("1/16 triplet", 1.0 / 6.0),
    ("1/32", 0.125),
];

/// What the strip under the notes can show: one of the clip's, or a control it could move.
#[derive(Clone, PartialEq)]
pub(super) struct Shown {
    of: Result<roll::Under, Target>,
    name: String,
}

impl std::fmt::Display for Shown {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.name)
    }
}

/// Whose the notes are, if a script's loops had to do with them.
fn wishs_line<'a>(track: &Track, clip: &Clip) -> Option<Element<'a, Message>> {
    let line = if clip.live {
        row![dim("Wish is playing this. Change anything here and the part is yours")]
    } else if clip.from_wish && track.by_hand {
        let back = small("Give it back to Wish", false, VIOLET(), Message::GiveBack(track.id));
        row![dim("Yours now: the script leaves it alone"), back]
    } else {
        return None;
    };
    Some(
        container(line.spacing(10).align_y(Alignment::Center))
            .padding(iced::Padding::ZERO.horizontal(10).bottom(6))
            .into(),
    )
}

impl App {
    pub(super) fn notes_page<'a>(&'a self, track: &'a Track, clip: &'a Clip) -> Element<'a, Message> {
        let is_kit = matches!(track.instrument, Instrument::Kit { .. });
        // What comes and goes: in a small window it's a line of its own, for the rest to stay as they were.
        let extra = self.extra_tools(clip);
        let (beside, under) = if self.size.0 < 1400.0 { (None, extra) } else { (extra, None) };
        let drum_view = is_kit.then(|| {
            let other = if self.drum_grid { "Piano roll" } else { "Drum squares" };
            small(other, false, AMBER(), Message::DrumView)
        });
        let tools = row![
            dot(color_of(track, clip)),
            self.clip_name(clip),
            self.loop_buttons(clip),
            self.length_buttons(clip),
            self.grid_list(),
            self.pitch_tools(),
            // The squares have no strip under them.
            (!self.on_drum_grid()).then(|| self.strip_list(track, clip)),
            beside,
            Space::new().width(Fill),
            drum_view,
            small("Close", false, VIOLET(), Message::CloseEditor),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        let body = column![
            container(tools).padding([6, 10]),
            under.map(|u| container(u).padding(iced::Padding::ZERO.horizontal(10).bottom(6))),
            self.launch_line(clip.id),
            wishs_line(track, clip),
            self.takes_row(clip).map(|takes| container(takes).padding([0, 10])),
            self.clip_wish.then(|| self.code_box()),
        ];
        if is_kit && self.drum_grid {
            let squares = container(self.drum_squares(track, clip)).padding([0, 10]);
            body.push(squares).push(self.hit_buttons(color_of(track, clip))).into()
        } else {
            body.push(self.piano_roll(track, clip)).into()
        }
    }

    // ---- the tools

    fn grid_list(&self) -> Element<'_, Message> {
        let (squares, close) = (self.on_drum_grid(), self.tools_are_close());
        let name = move |g: &(&str, f64)| match (squares, close) {
            (true, _) => format!("{} squares", g.0),
            // The words make way for the buttons after them.
            (_, true) => g.0.to_string(),
            _ => format!("Snap to {}", g.0),
        };
        let now = GRIDS.iter().find(|g| (g.1 - self.grid).abs() < 1e-9).map(name);
        let choose = move |n: String| Message::Grid(GRIDS.iter().find(|g| name(g) == n).map_or(0.25, |g| g.1));
        let list = pick_list(GRIDS.iter().map(name).collect::<Vec<_>>(), now, choose)
            .named("Grid")
            .text_size(11)
            .padding([4, 7])
            .style(picker);
        let about = if squares {
            "How long each square is: 1/16 makes sixteen to a bar, and triplets fit three in the time of two"
        } else {
            "How finely the bar is divided. Triplets fit three in the time of two"
        };
        tip(list, about, "", Position::Top)
    }

    /// What can be done to the notes, which is a menu of its own, and the key they're in.
    fn pitch_tools(&self) -> Element<'_, Message> {
        let mut tools = row![
            small("Tidy timing", false, VIOLET(), Message::Quantize),
            small("Change the notes\u{2026}", false, MINT(), Message::NotesMenu),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        if self.on_drum_grid() {
            return tools.into();
        }
        // The key matters once there's a scale: they're one choice till then.
        if let Some((root, _)) = self.scale {
            let roots = roll::NAMES.map(String::from).to_vec();
            let now = roots[root as usize].clone();
            let list = pick_list(roots, Some(now), Message::ScaleRoot)
                .named("Key")
                .placeholder("Key")
                .text_size(11)
                .padding([4, 7])
                .style(picker);
            tools = tools.push(tip(list, "The song's key: its notes are lit in the editor", "", Position::Top));
        }
        tools.push(self.scale_list()).into()
    }

    fn scale_list(&self) -> Element<'_, Message> {
        const ANY: &str = "Any notes";
        let song = self
            .song_key()
            .map(|(root, scale)| format!("In {} {}", roll::NAMES[root as usize], roll::SCALES[scale].0.to_lowercase()));
        let scales = roll::SCALES.iter().map(|s| s.0.to_string());
        let kinds: Vec<String> = song.iter().cloned().chain([ANY.into()]).chain(scales).collect();
        let now = match self.scale {
            Some((_, scale)) => roll::SCALES[scale].0.to_string(),
            None => song.filter(|_| !self.any_notes).unwrap_or(ANY.into()),
        };
        let list =
            pick_list(kinds, Some(now), Message::ScaleKind).named("Scale").text_size(11).padding([4, 7]).style(picker);
        let about = "Which notes are lit: those that go with the rest of your song, or a scale you pick";
        tip(list, about, "", Position::Top)
    }

    fn strip_list(&self, track: &Track, clip: &Clip) -> Element<'_, Message> {
        let (all, now) = self.strips_for(track, clip);
        let choose = |s: Shown| match s.of {
            Ok(under) => Message::Under(under),
            Err(target) => Message::Carry(target),
        };
        let list = pick_list(all, Some(now), choose)
            .named("Strip under the notes")
            .menu_height(420)
            .text_size(11)
            .padding([4, 7])
            .style(picker);
        let about = "What the strip under the notes shows and draws: how hard they're played, bends, or any of the \
                     track's controls";
        tip(list, about, "", Position::Top)
    }

    /// What's only there while it's of use. The first two are in the menu, and here to be seen and turned off.
    fn extra_tools(&self, clip: &Clip) -> Option<Element<'_, Message>> {
        let with = self.open_with(clip);
        let copies = self.copies_button();
        if self.step.is_none() && !self.clip_wish && with.is_none() && copies.is_none() {
            return None;
        }
        let line = row![
            self.step.map(|_| small("Step by step", true, MINT(), Message::StepInput)),
            self.clip_wish.then(|| small("As code", true, VIOLET(), Message::ClipWish)),
            with,
            copies,
        ];
        Some(line.spacing(8).align_y(Alignment::Center).into())
    }

    /// The clips open along with it: a press goes to one, wherever its notes are.
    fn open_with(&self, clip: &Clip) -> Option<Element<'_, Message>> {
        let mut others = self.others_open(clip).peekable();
        others.peek()?;
        let mut line = row![dim("Along with")].spacing(4).align_y(Alignment::Center);
        for (track, other) in others.take(4) {
            let name: String = other.name.chars().take(14).collect();
            line = line.push(small(name, true, color_of(track, other), Message::OpenClip(other.id)));
        }
        Some(line.into())
    }

    fn others_open(&self, clip: &Clip) -> impl Iterator<Item = (&Track, &Clip)> + use<'_> {
        let this = clip.id;
        self.edited().into_iter().filter(move |id| *id != this).filter_map(|id| self.set.clip(id))
    }

    /// The clip as code, to change it that way.
    fn code_box(&self) -> Element<'_, Message> {
        let line = row![
            self.code_editor(true, 96.0),
            column![
                small("Write the notes", true, MINT(), Message::ClipRun(false)),
                small("Again", false, VIOLET(), Message::ClipRun(true)),
            ]
            .spacing(4),
        ];
        let trouble = match &self.clip_trouble {
            Some(t) => script::trouble(t, true),
            None => self.mistakes(true),
        };
        container(iced::widget::column![line.spacing(8), trouble].spacing(4)).padding([0, 10]).into()
    }

    // ---- the strip under the notes

    pub(super) fn strip_name(&self, t: &Track, c: &Clip, u: roll::Under) -> String {
        match u {
            roll::Under::Carried(i) => {
                c.carries.get(i).map(|x| timeline::target_name(&self.set, t.id, &x.target)).unwrap_or_default()
            }
            u => u.to_string(),
        }
    }

    /// Those to pick from, and the one that's shown.
    pub(super) fn strips_for(&self, t: &Track, c: &Clip) -> (Vec<Shown>, Shown) {
        let shown = |u| Shown { of: Ok(u), name: self.strip_name(t, c, u) };
        let mut v: Vec<Shown> = roll::Under::all(c, self.mpe).into_iter().map(shown).collect();
        let main = |g: &Target| match g {
            Target::Instrument { id } => crate::params::main(&t.instrument).iter().any(|p| p.id == *id),
            _ => true,
        };
        let more = arrange::lane_targets(&self.set, t);
        let more = more.into_iter().filter(|(_, g)| main(g) && !c.carries.iter().any(|x| x.target == *g));
        v.extend(more.map(|(name, g)| Shown { of: Err(g), name }));
        (v, shown(self.under_now(c)))
    }

    // ---- the notes

    /// Where the song is in a clip, if it's in it.
    pub(in crate::ui) fn playhead_in(&self, clip: &Clip) -> Option<f64> {
        let at = self.playhead - clip.start;
        (at >= 0.0 && at < clip.length).then(|| clip.content_at(at))
    }

    fn piano_roll<'a>(&'a self, track: &'a Track, clip: &'a Clip) -> Element<'a, Message> {
        let is_kit = matches!(track.instrument, Instrument::Kit { .. });
        // Till there are as many notes as those: then there's a line, whoever's it is.
        let shows_how = self.helping() && !is_kit && clip.notes.len() < roll::FIRST_BASS.len();
        let roll = iced::widget::canvas(roll::Roll {
            clip,
            color: color_of(track, clip),
            top: self.top,
            selected: &self.notes,
            pads: is_kit.then(crate::instrument::kit_pads),
            beats_per_bar: self.set.beats_per_bar,
            playhead: self.playhead_in(clip),
            recording: self.recording && track.arm,
            round: self.goes_round(clip),
            grid: self.grid,
            scale: self.key_now().map(|(root, scale)| (root, roll::SCALES[scale].1)),
            step: self.step,
            under: self.under_now(clip),
            try_these: if shows_how { roll::FIRST_BASS } else { &[] },
            others: self.others_open(clip).map(|(t, c)| (c, color_of(t, c), c.start - clip.start)).collect(),
            under_name: self.strip_name(track, clip, self.under_now(clip)),
        });
        say::many("Notes", roll.width(Fill).height(Fill), move |a| self.note_words(clip, a))
    }

    fn drum_squares<'a>(&'a self, track: &'a Track, clip: &'a Clip) -> Element<'a, Message> {
        // The drums that another sound plays instead, and what it's called.
        let instead = |layer: &Track| layer.hears.filter(|h| h.instead).map(|h| (h, layer.name.clone()));
        let other = self
            .set
            .layers(track.id)
            .filter_map(instead)
            .flat_map(|(h, name)| (h.low..=h.high.min(127)).map(move |key| (key, name.clone())))
            .collect();
        iced::widget::canvas(grid::Grid {
            hit: self.hit,
            clip,
            pads: self.drums_shown(track),
            step: self.grid,
            color: color_of(track, clip),
            beats_per_bar: self.set.beats_per_bar,
            playhead: self.playhead_in(clip),
            other,
            first: self.helping(),
            can_round: self.can_loop(clip.id),
            round: self.goes_round(clip),
        })
        .width(Fill)
        .height(Fill)
        .into()
    }

    /// Under the squares: what a click puts in one.
    fn hit_buttons(&self, color: iced::Color) -> Element<'_, Message> {
        let hit = |name, hit| small(name, self.hit == hit, color, Message::GridHit(hit));
        let drums = if self.all_drums { "Fewer drums" } else { "All 16 drums" };
        let line = row![
            text("A click makes").size(12).font(SANS).color(DIM()),
            hit("A hit", Hit::Plain),
            hit("A loud one", Hit::Loud),
            hit("A quick double", Hit::Double),
            hit("One that plays sometimes", Hit::Sometimes),
            Space::new().width(Fill),
            small(drums, false, VIOLET(), Message::AllDrums(!self.all_drums)),
        ];
        container(line.spacing(6).align_y(Alignment::Center)).padding([4, 10]).into()
    }
}
