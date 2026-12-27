// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Clip: the open clip's notes, drum squares or recording.

use iced::widget::column;

use super::*;

/// A length, as it's said.
pub(super) fn bars(n: f64) -> String {
    if n.round() == 1.0 { "1 bar".into() } else { format!("{n:.0} bars") }
}

/// What the strip under the notes can show: one of the clip's, or a control it could move.
#[derive(Clone, PartialEq)]
pub(super) struct Shown {
    of: Result<roll::Under, crate::model::Target>,
    name: String,
}

impl std::fmt::Display for Shown {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.name)
    }
}

impl App {
    pub(super) fn strip_name(&self, t: &crate::model::Track, c: &crate::model::Clip, u: roll::Under) -> String {
        match u {
            roll::Under::Carried(i) => {
                c.carries.get(i).map(|x| timeline::target_name(&self.set, t.id, &x.target)).unwrap_or_default()
            }
            u => u.to_string(),
        }
    }

    /// Those to pick from, and the one that's shown.
    pub(super) fn strips_for(&self, t: &crate::model::Track, c: &crate::model::Clip) -> (Vec<Shown>, Shown) {
        let shown = |u| Shown { of: Ok(u), name: self.strip_name(t, c, u) };
        let mut v: Vec<Shown> = roll::Under::all(c, self.mpe).into_iter().map(shown).collect();
        let main = |g: &crate::model::Target| match g {
            crate::model::Target::Instrument { id } => crate::params::main(&t.instrument).iter().any(|p| p.id == *id),
            _ => true,
        };
        let more = arrange::lane_targets(&self.set, t);
        let more = more.into_iter().filter(|(_, g)| main(g) && !c.carries.iter().any(|x| x.target == *g));
        v.extend(more.map(|(name, g)| Shown { of: Err(g), name }));
        (v, shown(self.under_now(c)))
    }

    pub(super) fn editor_tab(&self) -> Element<'_, Message> {
        let Some((t, c)) = self.open_clip() else {
            // What can be done about it, for the track that's chosen.
            let t = self.track.and_then(|t| self.set.track(t));
            if let Some(t) = t.filter(|t| {
                t.kind == Kind::Audio && t.clips.is_empty() && t.slots.is_empty() && self.set.behind(t).is_none()
            }) {
                let way = |what, on, m, words| {
                    row![small(what, on, ROSE(), m), note(words)].spacing(10).align_y(Alignment::Center)
                };
                return container(
                    column![
                        text(format!("{} has nothing on it yet", t.name)).size(15).font(SANS).color(TEXT()),
                        way(
                            "Record now",
                            false,
                            Message::Record,
                            if self.set.count_in > 0 {
                                "Starts after a count. Press Stop when you're done"
                            } else {
                                "Starts at once. Press Stop when you're done"
                            },
                        ),
                        way("Sound file\u{2026}", false, Message::ImportAudio, "Bring in a recording you have"),
                    ]
                    .spacing(12),
                )
                .padding(20)
                .into();
            }
            let Some(t) = t.filter(|t| t.kind == Kind::Instrument && t.hears.is_none()) else {
                return container(tips::empty(
                    "No clip open",
                    "Double-click a clip to edit what's in it, or an empty stretch of a track to make one.",
                ))
                .padding(20)
                .into();
            };
            if let Some(c) = t.clips.first().or(t.slots.first().map(|s| &s.clip)) {
                return container(
                    column![
                        tips::empty("No clip open", "Double-click any clip to see its notes and change them."),
                        small("Open this track's first clip", false, MINT(), Message::OpenClip(c.id)),
                    ]
                    .spacing(12),
                )
                .padding(20)
                .into();
            }
            let start = crate::time::bar_of(&self.set, self.playhead.max(0.0)).1;
            // On the page of squares, into one of those.
            let add = match self.view {
                View::Clips => Message::GridAdd(t.id, 0),
                _ => Message::CreateClip { track: t.id, start },
            };
            let way = |what, m, words| {
                row![small(what, false, MINT(), m), note(words)].spacing(10).align_y(Alignment::Center)
            };
            return container(
                column![
                    text(format!("{} has nothing to play yet", t.name)).size(15).font(SANS).color(TEXT()),
                    way(ready_made(t), Message::ReadyMade(t.id), "Ready-made, to play and change"),
                    way("+ Add a clip", add, "Empty, to click notes into"),
                    way("Play it yourself", Message::TogglePiano, "The letters on your keyboard become its keys"),
                ]
                .spacing(12),
            )
            .padding(20)
            .into();
        };
        let col = c.color.map(track_color).unwrap_or(track_color(t.color));
        // In a small window the tools are close together.
        let close = self.size.0 < 1240.0;
        let name = text_input("", &c.name)
            .named("Clip name")
            .on_input(Message::RenameClip)
            .on_submit(Message::Released)
            .on_escape(Message::NameBack)
            .size(13)
            .font(SANS)
            .padding([4, 7])
            .width(if close { 104 } else { 130 })
            .style(field);
        let (_, _, bar) = crate::time::bar_of(&self.set, c.start);
        // Round and round while it's worked on (in the grid it goes round by itself).
        let on = self.clip_loops();
        let around = self.can_loop(c.id).then(|| {
            row![
                small(
                    match on {
                        Some(_) => "Stop looping",
                        // What's picked, if something is.
                        None if self.part_to_loop().is_some() => "Loop this part",
                        None => "Loop it",
                    },
                    on.is_some(),
                    MINT(),
                    Message::LoopClip
                ),
                on.map(|(_, alone)| small("Alone", alone, MINT(), Message::LoopAlone)),
            ]
            .spacing(4)
        });
        let length = row![
            (!close).then(|| text("Length").size(11).font(SANS).color(DIM())),
            small("-", false, VIOLET(), Message::ClipBars(-1)),
            text(match c.looped {
                Some(l) => bars((l.end - l.start) / bar),
                None => bars(c.length / bar),
            })
            .size(12)
            .font(MONO),
            small("+", false, VIOLET(), Message::ClipBars(1)),
            small("Repeat", c.looped.is_some(), MINT(), Message::ClipLoop),
        ]
        .spacing(4)
        .align_y(Alignment::Center);
        // Its copies elsewhere stay as they were, till they're asked to follow.
        let behind = match self.behind_it().len() {
            0 => None,
            1 => Some(small("Change the other one to match", true, MINT(), Message::MatchTwins)),
            n => Some(small(format!("Change the other {n} to match"), true, MINT(), Message::MatchTwins)),
        };
        if let Some(p) = &c.audio {
            let warp_on = p.warp.is_some();
            let tools = row![
                container(Space::new()).width(10).height(10).style(fill(col)),
                name,
                around,
                length,
                behind,
                Space::new().width(Fill),
                small("Close", false, VIOLET(), Message::CloseEditor),
            ]
            .spacing(10)
            .align_y(Alignment::Center);
            let sound = self.set.sound(p.sound).map(|s| s.name.clone()).unwrap_or_default();
            let frames = self.pool.sounds.get(&p.sound).map(|a| a.frames).unwrap_or(0);
            let label = |s| text(s).size(11).font(SANS).color(DIM()).width(70);
            let said = |s: String| text(s).size(11).font(SANS).width(80);
            let beats = |b: f64| match b {
                b if b < 0.01 => "None".to_string(),
                b if (b - 1.0).abs() < 0.01 => "1 beat".into(),
                b => format!("{} beats", (b * 100.0).round() / 100.0),
            };
            let mut stretch = row![
                label("Speed"),
                small("Follow the song", warp_on, MINT(), Message::ClipWarp),
                (!warp_on).then(|| text("At its own speed now").size(11).font(SANS).color(DIM())),
            ];
            if warp_on {
                let kind = pick_list(crate::model::Stretch::ALL, Some(p.stretch), Message::ClipStretch)
                    .named("Stretched as")
                    .text_size(11)
                    .padding([4, 7])
                    .style(picker);
                stretch = stretch.push(text("Stretch it as").size(11).font(SANS).color(DIM()));
                stretch = stretch.push(tip(
                    kind,
                    "What's in it, so it's stretched to suit. As a tape, its pitch moves with its speed",
                    "",
                    Position::Top,
                ));
                if p.pins.is_empty() {
                    stretch = stretch.push(text("Its tempo").size(11).font(SANS).color(DIM())).push(
                        self.written("warp".into(), "Its tempo", &self.warp_text, Message::WarpBpm)
                            .size(12)
                            .width(64)
                            .padding([4, 7])
                            .style(field),
                    );
                }
            }
            stretch = stretch.push(small("Find its beats", false, AMBER(), Message::FindBeats));
            if p.pins.len() > 1 {
                stretch = stretch.push(small("Make the song follow it", false, AMBER(), Message::FollowClip));
            }
            let stretch = stretch.spacing(8).align_y(Alignment::Center);
            let mut pitch = row![label("Pitch")];
            pitch = if warp_on && p.stretch == crate::model::Stretch::Tape {
                pitch.push(text("Moves with the speed").size(11).font(SANS).color(DIM()))
            } else {
                pitch
                    .push(
                        slider(-24.0..=24.0, p.transpose, Message::ClipTranspose)
                            .named("Pitch")
                            .shows(|v| format!("{v:+.0} semitones"))
                            .step(1.0_f32)
                            .on_release(Message::Released)
                            .style(fader(col))
                            .width(200),
                    )
                    .push(said(match p.transpose.round() as i32 {
                        0 => "As it was".into(),
                        n @ (1 | -1) => format!("{n:+} semitone"),
                        n => format!("{n:+} semitones"),
                    }))
            };
            let pitch = pitch
                .push(small("Backwards", p.reverse, AMBER(), Message::ClipReverse))
                .spacing(8)
                .align_y(Alignment::Center);
            let sounding = self.pool.sounds.get(&p.sound);
            let wave = iced::widget::canvas(warp::Warp {
                set: &self.set,
                clip: c,
                part: p,
                sound: sounding.map(|a| a.as_ref()),
                hits: if self.hits.0 == p.sound { &self.hits.1 } else { &[] },
                rate: self.rate,
                color: col,
                marked: if c.takes.is_empty() { self.marked_in(c) } else { Some(self.part_of(c)) },
                takes: !c.takes.is_empty(),
            })
            .width(Fill)
            .height(104);
            let controls = column![
                row![
                    label("Loudness"),
                    slider(-36.0..=12.0, p.gain, Message::ClipGain)
                        .rests(0.0)
                        .named("Loudness")
                        .shows(say::db)
                        .step(0.1_f32)
                        .on_release(Message::Released)
                        .style(fader(col))
                        .width(200),
                    said(if p.gain.abs() < 0.05 { "As it was".into() } else { format!("{:+.1} dB", p.gain) }),
                    small("As loud as it goes", false, MINT(), Message::Normalize),
                    Space::new().width(16),
                    text("Cut it up").size(11).font(SANS).color(DIM()),
                    small("At each hit", false, AMBER(), Message::SliceTransients),
                    small("On every beat", false, AMBER(), Message::SliceEvery(1.0)),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
                row![
                    label("Fade in"),
                    slider(0.0..=8.0, p.fade_in as f32, |v| Message::ClipFadeIn(v as f64))
                        .rests(0.0)
                        .named("Fade in")
                        .shows(|v| format!("{v:.2} beats"))
                        .step(0.0625)
                        .on_release(Message::Released)
                        .style(fader(col))
                        .width(200),
                    said(beats(p.fade_in)),
                    text("Fade out").size(11).font(SANS).color(DIM()),
                    slider(0.0..=8.0, p.fade_out as f32, |v| Message::ClipFadeOut(v as f64))
                        .rests(0.0)
                        .named("Fade out")
                        .shows(|v| format!("{v:.2} beats"))
                        .step(0.0625)
                        .on_release(Message::Released)
                        .style(fader(col))
                        .width(200),
                    said(beats(p.fade_out)),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
                stretch,
                pitch,
                text(match p.offset {
                    o if o < 0.01 => format!("From {sound}, {:.1} seconds long", frames as f64 / self.rate),
                    o => format!("From {sound}, {:.1} seconds long, starting {o:.1} in", frames as f64 / self.rate),
                })
                .size(11)
                .font(SANS)
                .color(DIM()),
            ]
            .spacing(10);
            let hint = match p.pins.len() {
                0 => "Off the beat somewhere? Double-click the wave there, and drag the pin to where it belongs",
                _ => "Drag a pin to the beat it belongs on. Double-click one to take it out",
            };
            let wave = column![wave, text(hint).size(11).font(SANS).color(DIM())].spacing(4);
            // Which take it is comes before anything done to it; and in a low window the rest scrolls.
            let controls = scrollable(controls.width(Fill)).height(Fill);
            return container(
                column![tools, self.takes_row(c).or_else(|| self.cut_row(c)), wave, controls].spacing(10),
            )
            .padding(12)
            .into();
        }
        let grids: &[(&str, f64)] =
            &[("1/4", 1.0), ("1/8", 0.5), ("1/8T", 1.0 / 3.0), ("1/16", 0.25), ("1/16T", 1.0 / 6.0), ("1/32", 0.125)];
        let gnames: Vec<String> = grids.iter().map(|g| format!("Snap to {}", g.0)).collect();
        let gcur = grids.iter().find(|g| (g.1 - self.grid).abs() < 1e-9).map(|g| format!("Snap to {}", g.0));
        let roots: Vec<String> =
            ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"].iter().map(|s| s.to_string()).collect();
        // The key matters once there's a scale: they're one choice till then.
        let song =
            self.song_key().map(|(r, i)| format!("In {} {}", roots[r as usize], roll::SCALES[i].0.to_lowercase()));
        let mut kinds: Vec<String> = song.iter().cloned().collect();
        kinds.push("Any notes".into());
        kinds.extend(roll::SCALES.iter().map(|s| s.0.to_string()));
        let root = self.scale.map(|s| roots[s.0 as usize].clone());
        let own = song.filter(|_| !self.any_notes).unwrap_or("Any notes".into());
        let kind = Some(self.scale.map(|s| roll::SCALES[s.1].0.to_string()).unwrap_or(own));
        let drums = self.on_drum_grid();
        // What can be done to the notes is a menu of its own, by kind.
        let change = small("Change the notes\u{2026}", false, MINT(), Message::NotesMenu);
        // The clips open along with it: a press goes to one, wherever its notes are.
        let with = self.edited();
        let with = (with.len() > 1).then(|| {
            let mut r = row![text("Along with").size(11).font(SANS).color(DIM())].spacing(4).align_y(Alignment::Center);
            for (t, x) in with.iter().filter(|x| **x != c.id).filter_map(|x| self.set.clip(*x)).take(4) {
                let col = x.color.map(track_color).unwrap_or(track_color(t.color));
                let name: String = x.name.chars().take(14).collect();
                r = r.push(small(name, true, col, Message::OpenClip(x.id)));
            }
            r
        });
        let (strips, strip) = self.strips_for(t, c);
        let quantize = small("Tidy timing", false, VIOLET(), Message::Quantize);
        let pitch_tools: Element<_> = if drums {
            row![quantize, change].spacing(8).into()
        } else {
            row![
                quantize,
                change,
                self.scale.map(|_| tip(
                    pick_list(roots, root, Message::ScaleRoot)
                        .named("Key")
                        .placeholder("Key")
                        .text_size(11)
                        .padding([4, 7])
                        .style(picker),
                    "The song's key: its notes are lit in the editor",
                    "",
                    Position::Top
                )),
                tip(
                    pick_list(kinds, kind, Message::ScaleKind)
                        .named("Scale")
                        .text_size(11)
                        .padding([4, 7])
                        .style(picker),
                    "Which notes are lit: those that go with the rest of your song, or a scale you pick",
                    "",
                    Position::Top
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into()
        };
        // What comes and goes: in a small window, it's a line of its own, for the rest to stay as they were.
        // The first two are in the menu, and here only while they're on, to be seen and turned off.
        let some = self.step.is_some() || self.clip_wish || with.is_some() || behind.is_some();
        let extra = some.then(|| {
            row![
                self.step.map(|_| small("Step by step", true, MINT(), Message::StepInput)),
                self.clip_wish.then(|| small("As code", true, VIOLET(), Message::ClipWish)),
                with,
                behind,
            ]
            .spacing(8)
            .align_y(Alignment::Center)
        });
        let (beside, under) = if self.size.0 < 1400.0 { (None, extra) } else { (extra, None) };
        let tools = row![
            container(Space::new()).width(10).height(10).style(fill(col)),
            name,
            around,
            length,
            tip(
                pick_list(gnames, gcur, move |n| Message::Grid(
                    grids.iter().find(|g| n.ends_with(&format!(" {}", g.0))).map(|g| g.1).unwrap_or(0.25)
                )).named("Grid")
                .text_size(11)
                .padding([4, 7])
                .style(picker),
                "How finely the bar is divided",
                "",
                Position::Top
            ),
            pitch_tools,
            tip(
                pick_list(strips, Some(strip), |s| match s.of {
                    Ok(u) => Message::Under(u),
                    Err(t) => Message::Carry(t),
                }).named("Strip under the notes")
                    .menu_height(420)
                    .text_size(11)
                    .padding([4, 7])
                    .style(picker),
                "What the strip under the notes shows and draws: how hard they're played, bends, or any of the track's controls",
                "",
                Position::Top
            ),
            beside,
            Space::new().width(Fill),
            small("Close", false, VIOLET(), Message::CloseEditor),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        let pads = matches!(t.instrument, crate::model::Instrument::Kit { .. }).then(crate::instrument::kit_pads);
        let playhead = (self.playhead >= c.start && self.playhead < c.start + c.length)
            .then(|| c.content_at(self.playhead - c.start));
        let roll = iced::widget::canvas(roll::Roll {
            clip: c,
            color: col,
            top: self.top,
            selected: &self.notes,
            pads,
            beats_per_bar: self.set.beats_per_bar,
            playhead,
            recording: self.recording && t.arm,
            round: self.goes_round(c),
            grid: self.grid,
            scale: self.key_now().map(|(r, i)| (r, roll::SCALES[i].1)),
            step: self.step,
            under: self.under_now(c),
            // Till there are as many notes as those: then there's a line, whoever's it is.
            try_these: if self.helping()
                && c.notes.len() < roll::FIRST_BASS.len()
                && !matches!(t.instrument, crate::model::Instrument::Kit { .. })
            {
                roll::FIRST_BASS
            } else {
                &[]
            },
            others: self
                .edited()
                .into_iter()
                .filter(|x| *x != c.id)
                .filter_map(|x| self.set.clip(x))
                .map(|(t, x)| (x, x.color.map(track_color).unwrap_or(track_color(t.color)), x.start - c.start))
                .collect(),
            under_name: self.strip_name(t, c, self.under_now(c)),
        })
        .width(Fill)
        .height(Fill);
        let roll = say::many("Notes", roll, move |a| self.note_words(c, a));
        let tools = if pads.is_some() {
            tools.push(small(
                if self.drum_grid { "Piano roll" } else { "Drum squares" },
                false,
                AMBER(),
                Message::DrumView,
            ))
        } else {
            tools
        };
        let mut body = column![container(tools).padding([6, 10])];
        if let Some(u) = under {
            body = body.push(container(u).padding(iced::Padding::ZERO.horizontal(10).bottom(6)));
        }
        if let Some(l) = self.launch_line(c.id) {
            body = body.push(l);
        }
        if let Some(tk) = self.takes_row(c) {
            body = body.push(container(tk).padding([0, 10]));
        }
        if self.clip_wish {
            body = body.push(
                container(
                    row![
                        say::page(
                            "This clip's notes as Wish",
                            &self.clip_code,
                            iced::widget::text_editor(&self.clip_code)
                                .on_action(Message::ClipCode)
                                .font(MONO)
                                .size(12)
                                .height(96),
                        ),
                        column![
                            small("Write the notes", true, MINT(), Message::ClipRun(false)),
                            small("Again", false, VIOLET(), Message::ClipRun(true)),
                        ]
                        .spacing(4),
                    ]
                    .spacing(8),
                )
                .padding([0, 10]),
            );
        }
        match pads {
            Some(_) if self.drum_grid => body
                .push(
                    container(
                        iced::widget::canvas(grid::Grid {
                            hit: self.hit,
                            clip: c,
                            pads: self.drums_shown(t),
                            step: self.grid,
                            color: col,
                            beats_per_bar: self.set.beats_per_bar,
                            playhead,
                            other: self
                                .set
                                .layers(t.id)
                                .filter_map(|l| l.hears.filter(|h| h.instead).map(|h| (h, l.name.clone())))
                                .flat_map(|(h, n)| (h.low..=h.high.min(127)).map(move |k| (k, n.clone())))
                                .collect(),
                            first: self.helping(),
                            can_round: self.can_loop(c.id),
                            round: self.goes_round(c),
                        })
                        .width(Fill)
                        .height(Fill),
                    )
                    .padding([0, 10]),
                )
                .push(
                    container(
                        row![
                            text("A click makes").size(12).font(SANS).color(DIM()),
                            small("A hit", self.hit == Hit::Plain, col, Message::GridHit(Hit::Plain)),
                            small("A loud one", self.hit == Hit::Loud, col, Message::GridHit(Hit::Loud)),
                            small("A quick double", self.hit == Hit::Double, col, Message::GridHit(Hit::Double)),
                            small(
                                "One that plays sometimes",
                                self.hit == Hit::Sometimes,
                                col,
                                Message::GridHit(Hit::Sometimes)
                            ),
                            Space::new().width(Fill),
                            small(
                                if self.all_drums { "Fewer drums" } else { "All 16 drums" },
                                false,
                                VIOLET(),
                                Message::AllDrums(!self.all_drums)
                            ),
                        ]
                        .spacing(6)
                        .align_y(Alignment::Center),
                    )
                    .padding([4, 10]),
                )
                .into(),
            _ => body.push(roll).into(),
        }
    }

    /// What's marked in a recording's wave.
    pub(in crate::ui) fn marked_in(&self, c: &crate::model::Clip) -> Option<(f64, f64)> {
        self.part.filter(|p| p.0 == c.id).map(|p| p.1)
    }

    /// What can be done with a stretch of a recording: a cough, or a line gone wrong.
    pub(super) fn cut_row<'a>(&'a self, c: &'a crate::model::Clip) -> Option<Element<'a, Message>> {
        if c.audio.is_none() || c.looped.is_some() {
            return None;
        }
        let word = |w: String| text(w).size(11).font(SANS).color(DIM());
        let Some((a, b)) = self.marked_in(c) else {
            // As high as the buttons, so that the wave stays put as it's marked.
            let how = word("To take out a mistake, drag across it in the wave".into());
            return Some(container(how).center_y(Length::Fixed(24.0)).into());
        };
        let secs = self.set.seconds(b) - self.set.seconds(a);
        Some(
            row![
                word(format!("{secs:.1} seconds marked")),
                small("Take it out", true, MINT(), Message::CutMarked(false)),
                small("Take it out and close the gap", false, MINT(), Message::CutMarked(true)),
            ]
            .spacing(8)
            .height(24)
            .align_y(Alignment::Center)
            .into(),
        )
    }

    /// The part of a clip another take can be put in, in the song's beats: what's marked in its
    /// wave, or else what the loop's over.
    pub(in crate::ui) fn part_of(&self, c: &crate::model::Clip) -> (f64, f64) {
        let (a, b) = match self.part {
            Some((id, p)) if id == c.id => p,
            _ => (self.set.loop_start, self.set.loop_end),
        };
        (a.max(c.start), b.min(c.start + c.length))
    }

    /// A clip's takes: which plays, and taking only a stretch from one.
    pub(super) fn takes_row<'a>(&'a self, c: &'a crate::model::Clip) -> Option<Element<'a, Message>> {
        if c.takes.is_empty() {
            return None;
        }
        let word = |w: String| text(w).size(11).font(SANS).color(DIM());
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
