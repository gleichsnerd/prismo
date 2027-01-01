// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The Studio as it's drawn: its head, its pages, its dials, and the door you come in by.

use std::rc::Rc;
use std::time::Instant;

use iced::widget::{Space, column, container, row, text};
use iced::{Alignment, Color, Element, Fill};

use super::{Named, TapeDo, WIDE, as_it_came, tape, tape_of};
use crate::model::{Instrument, Kind, Track};
use crate::selfplay::{MOODS, TOYS};
use crate::studio::{self, Dial, Page, Tune, effects, mover, osc, recorded};
use crate::ui::chain::EffectDo;
use crate::ui::neon::*;
use crate::ui::panel::pick_sound;
use crate::ui::pictures::{Lines, Picture};
use crate::ui::say::pick_list;
use crate::ui::style::{LIGHT, fill};
use crate::ui::waves::{Editor, WaveDo};
use crate::ui::{App, Message};
use crate::waveform::Table;

impl App {
    /// What's said over the picture, if there's room.
    fn about(&self, t: &Track, page: Page) -> &'static str {
        match (page, &t.instrument) {
            (Page::Tape, _) if self.size.0 < 1800.0 && !self.studio.machine.tape.empty() => "",
            (Page::Player | Page::Tape | Page::Wave | Page::Motion | Page::Light, _) if self.size.0 < 1400.0 => "",
            // The words for its waves are there.
            (Page::Wave, _) if !self.editing() && (1..3).any(|o| studio::waves::there(&t.instrument, o)) => "",
            _ if self.shaping().is_some() => "",
            (Page::Light, i) if studio::two_filters(i) => "",
            (Page::Effects, i) if effects::chain(i).is_empty() => {
                "Nothing's done to it yet. Add an effect, and it's here."
            }
            (Page::Effects, _) => "",
            (Page::Wave, i) if recorded::from(i, self.osc()).recorded() => "Drag to where in the recording it is.",
            (Page::Wave, _) if self.editing() => "Draw on the wave, or drag its harmonics up and down.",
            (Page::Recording, i) if !studio::chops(i).is_empty() => "A piece a key. Click one to hear it.",
            _ => page.about(),
        }
    }

    /// Notes to show: key, how long since it started, and how long it was (or has been) held.
    pub(super) fn showing(&self) -> Vec<(u8, f32, f32)> {
        let now = Instant::now();
        let mut v: Vec<(u8, f32, f32)> = self
            .studio
            .notes
            .iter()
            .map(|(k, on, off)| {
                let age = now.duration_since(*on).as_secs_f32();
                (*k, age, off.map_or(age, |o| o.duration_since(*on).as_secs_f32()))
            })
            .collect();
        if let Some(l) = self.studio.tune.filter(|_| !self.playing) {
            let beat = 60.0 / self.set.tempo as f32;
            let at = self.tune_beat();
            l.each((at - 4.0).max(0.0), at, |k, start, len, _| {
                let since = (at - start) as f32;
                v.push((k, since * beat, (len as f32).min(since) * beat));
            });
        }
        v
    }

    /// The lines a page's picture needs, worked out again only when what they show changes.
    fn lines(&self, t: &Track, page: Page) -> Lines {
        let key = match (page, &t.instrument) {
            (Page::Wave, Instrument::Prism { patch, values, .. }) => {
                // (The others may bend it.)
                let shapes = |id: &str| {
                    ["a_", "b_", "c_"].iter().any(|o| id.starts_with(o))
                        && !["_unison", "_detune", "_width", "_level"].iter().any(|w| id.ends_with(w))
                };
                let v: Vec<_> = values.iter().filter(|(id, _)| shapes(id) || id.starts_with("sub_")).collect();
                format!("{} {patch:?} {v:?}", self.osc())
            }
            (Page::Recording, Instrument::Sampler { instrument, sample, .. }) => format!("{instrument} {sample:?}"),
            _ => return Rc::default(),
        };
        let key = format!("{key} {:?}", t.instrument.samples());
        let tables: [_; 6] = std::array::from_fn(|k| match k {
            0..3 => t.instrument.table(k).cloned(),
            _ => t.instrument.morph(k - 3).cloned(),
        });
        let same = |a: &Option<Table>, b: &Option<Table>| match (a, b) {
            (Some(a), Some(b)) => a.is(b),
            (a, b) => a.is_none() && b.is_none(),
        };
        let mut had = self.studio.lines.borrow_mut();
        if had.0 != key || !had.1.iter().zip(&tables).all(|(a, b)| same(a, b)) {
            let lines = match page {
                Page::Wave => match recorded::from(&t.instrument, self.osc()) {
                    recorded::From::Table | recorded::From::Tone => studio::waves(&t.instrument, self.osc()),
                    _ => tape_of(t.instrument.sample(self.osc()).map(|g| &*g.path)),
                },
                _ => tape(&t.instrument),
            };
            *had = (key, tables, Rc::new(lines));
        }
        had.2.clone()
    }

    pub fn studio_view(&self) -> Element<'_, Message> {
        let Some(t) = self.bench() else { return self.studio_door() };
        let head = self.studio_head(t);
        let Some(page) = self.page() else {
            return container(head).padding([14, 28]).width(Fill).height(Fill).style(fill(NIGHT)).into();
        };
        let c = hue(page);
        let mut pages = column![];
        let mut part = 0;
        for p in studio::pages(&t.instrument) {
            if p.part() != std::mem::replace(&mut part, p.part()) {
                let line = container(Space::new()).width(Fill).height(1).style(fill(hair(0.12)));
                pages = pages.push(container(line).padding([9, 15]));
            }
            pages = pages.push(page_name(*p, *p == page, Message::StudioPage(*p)));
        }
        if self.studio.machine.going && page != Page::Tape {
            pages = pages.push(word_in("Stop the tape", RED, Message::StudioTape(TapeDo::Go(false))));
        }
        let dials = self.studio_dials(t, page, self.part(page));
        let notes = self.showing();
        let time = self.studio.began.elapsed().as_secs_f32();
        let (wave, o) = (page == Page::Wave, self.osc());
        let own = mover::wave(&t.instrument, o);
        let heard = wave.then(|| mover::heard(&t.instrument, own, self.set.tempo, &notes, time)).flatten();
        let picture = Picture {
            page,
            heard,
            reach: wave.then(|| mover::reach(&t.instrument, own)).flatten(),
            dials: dials.clone(),
            inst: t.instrument.clone(),
            pad: self.part(page),
            part: o,
            deep: if wave && o == 0 { dials[3].at } else { 0.0 },
            lines: self.lines(t, page),
            sound: self.tap.iter().rev().take(1024).rev().copied().collect(),
            spectrum: self.spectrum.clone(),
            notes,
            swing: self.studio.swing,
            time,
            player: self.tuned(),
            // Still, but not at its very start, while nothing's playing it.
            beat: match self.studio.tune {
                Some(l) if l.tune == Tune::Player && !self.playing => self.tune_beat(),
                _ => 0.4,
            },
            tape: (page == Page::Tape).then(|| self.studio.machine.tape.clone()),
            rate: self.rate,
            zone: self.studio.zone,
            echo: studio::echo_beats(&t.instrument, &t.devices) * 60.0 / self.set.tempo as f32,
            taking: self.studio.taking.as_ref().map(|t| {
                let l = t.onto.as_ref();
                (l.map(|l| l.sound_so_far(160)).unwrap_or_default(), t.tapped)
            }),
            light: self.studio.blend.as_ref().map_or((0.0, 0.0), |b| b.at),
            letters: self.piano_on() && self.octave == 0,
        };
        let shaping = self.shaping().filter(|_| self.studio.taking.is_none());
        let picture: Element<_> = match (self.editing() && self.studio.taking.is_none()).then(|| self.table()).flatten()
        {
            Some(table) => {
                let now = |what: &str| studio::at(&t.instrument, &osc(o, what));
                let twisted = now("warp").abs() > 0.005 && now("warp_mode") > 0.0;
                iced::widget::canvas(Editor {
                    table,
                    at: now("position"),
                    straight: self.studio.straight,
                    moved: heard,
                    heard: picture.lines.last().filter(|_| twisted).map(|w| w.to_vec()),
                    hue: c,
                })
                .width(Fill)
                .height(Fill)
                .into()
            }
            None if shaping.is_some() => {
                iced::widget::canvas(self.shape_sheet(t, shaping.unwrap_or(1), &picture.notes, time, c))
                    .width(Fill)
                    .height(Fill)
                    .into()
            }
            None if page == Page::Effects && self.studio.taking.is_none() => {
                iced::widget::canvas(self.chain(t, c)).width(Fill).height(Fill).into()
            }
            None => iced::widget::canvas(picture).width(Fill).height(Fill).into(),
        };
        // What goes round the picture: its corners' sounds for Blend, the drums for a kit.
        let picture: Element<_> = match (page, &self.studio.blend) {
            (Page::Blend, Some(b)) => {
                let sounds: Vec<String> = self.choices.iter().filter(|c| blends(c)).cloned().collect();
                let corner = |i: usize| {
                    let mut all = sounds.clone();
                    if !all.contains(&b.names[i]) {
                        all.insert(0, b.names[i].clone());
                    }
                    pick_list(all, Some(b.names[i].clone()), move |n| Message::StudioCorner(i, n))
                        .named(format!("Corner {}", i + 1))
                        .text_size(14)
                        .padding([4, 6])
                        .width(210)
                        .menu_height(300)
                        .style(plain(WHITE))
                        .menu_style(drop)
                };
                column![
                    row![corner(0), Space::new().width(Fill), corner(1)],
                    picture,
                    row![corner(2), Space::new().width(Fill), corner(3)],
                ]
                .spacing(4)
                .into()
            }
            (Page::Wave, _)
                if !self.editing()
                    && shaping.is_none()
                    && self.studio.taking.is_none()
                    && matches!(t.instrument, Instrument::Prism { .. })
                    && self.size.0 < WIDE
                    && recorded::from(&t.instrument, o) == recorded::From::Table =>
            {
                column![row![Space::new().width(Fill), self.morph_to(t)], picture].into()
            }
            (Page::Hit | Page::Light, _) if matches!(t.instrument, Instrument::Kit { .. }) => {
                row![self.pads(c), picture].spacing(20).into()
            }
            _ => picture,
        };
        let beside = if wave { studio::waves::beside(&t.instrument, o) } else { vec![] };
        let faders: Element<_> = if page == Page::Effects {
            // As many as it has, four to a line, each under one of the four above.
            let all = effects::dials(&t.instrument, self.part(page));
            let lines = all.chunks(if all.len() > 8 { 5 } else { 4 });
            column(lines.map(|l| self.studio_faders(l.to_vec(), c))).spacing(2).into()
        } else {
            self.studio_faders(dials.into_iter().enumerate().chain(beside).collect(), c)
        };
        let moved = match (page, self.moving_to()) {
            (Page::Motion, _) => self.also_moving(t),
            (_, Some(to)) => Some(self.mover(t, to, c)),
            (Page::Wave, None) if matches!(t.instrument, Instrument::Prism { .. }) => Some(
                container(label("Nothing here can move while the recording's played as it is")).padding([8, 0]).into(),
            ),
            _ => None,
        };
        let about = row![]
            .push((wave && matches!(t.instrument, Instrument::Prism { .. })).then(|| self.which_wave(t, c)))
            .push(
                (page == Page::Light && matches!(t.instrument, Instrument::Prism { .. }))
                    .then(|| self.which_filter(t, c)),
            )
            .push((page == Page::Effects).then(|| self.which_effect(t, c)))
            .push(label(self.about(t, page)))
            .push(Space::new().width(Fill))
            .push(self.studio_kinds(t, page))
            .align_y(Alignment::Center);
        let bench = column![head, about, picture, faders].push(moved).push(self.studio_keys(t, c)).spacing(8);
        container(row![container(pages).width(126).padding(iced::padding::top(96)), bench].spacing(18))
            .padding(iced::Padding { top: 12.0, right: 28.0, bottom: 0.0, left: 28.0 })
            .width(Fill)
            .height(Fill)
            .style(fill(NIGHT))
            .into()
    }

    /// Dials side by side, each with its number on the page.
    pub(super) fn studio_faders(&self, dials: Vec<(usize, Dial)>, c: Color) -> Element<'_, Message> {
        let mut r = row![].spacing(if self.size.0 < 1250.0 { 26 } else { 42 });
        let (page, chosen) = (self.page().unwrap_or(Page::Wave), self.moving_to());
        let notes = self.showing();
        let time = self.studio.began.elapsed().as_secs_f32();
        for (i, dial) in dials {
            let about = dial.about;
            let inst = self.bench().map(|t| &t.instrument);
            let own = !(mover::FIRST..studio::waves::LOUD).contains(&i);
            let to = inst.filter(|_| own).and_then(|t| Some((t, mover::to(t, page, self.part(page), i)?)));
            let moves = to.map(|(t, to)| Moves {
                chosen: chosen.is_some_and(|c| c.name == to.name),
                heard: mover::heard(t, to, self.set.tempo, &notes, time),
                reach: mover::reach(t, to),
            });
            let place = self.dial_place(page, i).filter(|_| own && page != Page::Blend);
            let fader: Element<_> = container(crate::ui::tips::tip(
                iced::widget::canvas(Fader { i, dial, hue: c, moves }).width(Fill).height(56),
                about,
                "",
                iced::widget::tooltip::Position::Top,
            ))
            .width(Fill)
            .into();
            r = r.push(match place {
                Some(p) => crate::ui::say::place(p, fader),
                None => fader,
            });
        }
        r.into()
    }

    /// Which sound this is, and what can be done with the whole of it.
    fn studio_head<'a>(&'a self, t: &'a Track) -> Element<'a, Message> {
        let id = t.id;
        let tracks: Vec<Named> = self
            .set
            .tracks
            .iter()
            .filter(|t| t.kind == Kind::Instrument)
            .map(|t| Named(t.id, t.name.clone()))
            .collect();
        let name = t.sound();
        // As wide as its name, and no wider: the list's own idea is as wide as its longest.
        let wide = |s: &str, size: f32| s.chars().count() as f32 * size * 0.54 + 34.0;
        let narrow = self.size.0 < 1250.0;
        let size = if narrow { 22.0 } else { 28.0 };
        let mut r = row![
            pick_list(self.sound_menu(t), Some(name.clone()), move |c| pick_sound(id, c))
                .named("Sound")
                .text_size(size)
                .font(LIGHT)
                .padding([2, 0])
                // Its menu's no wider than it is: room for the longer names.
                .width(wide(&name, size).clamp(size * 11.5, 430.0))
                .menu_height(420)
                .style(plain(WHITE))
                .menu_style(drop),
            label("on"),
            pick_list(tracks, Some(Named(id, t.name.clone())), |n| Message::SelectTrack(n.0))
                .named("Track")
                .text_size(14)
                .padding([4, 0])
                .width(wide(&t.name, 14.0).clamp(100.0, 180.0))
                .style(plain(WHITE))
                .menu_style(drop),
            pick_list(["A synth", "Drums", "Sound files…"], None::<&str>, |what| match what {
                "A synth" => Message::AddTrack(Kind::Instrument, Instrument::prism(None)),
                "Drums" => Message::AddTrack(Kind::Instrument, Instrument::kit()),
                _ => Message::KeysPick,
            })
            .named("New sound")
            .placeholder("New sound")
            .text_size(14)
            .padding([4, 0])
            .width(112)
            .style(plain(SOFT))
            .menu_style(drop),
        ]
        .spacing(12)
        .align_y(Alignment::Center);
        if let Instrument::Plugin { .. } = &t.instrument {
            let open = self.plugins.contains_key(&id);
            return r
                .push(open.then(|| word("Open its window", true, hue(Page::Wave), Message::PluginWindow(id))))
                .into();
        }
        r = r.push(Space::new().width(Fill));
        if self.keeping.as_ref().is_some_and(|k| k.0 == id) {
            return r.push(self.make_it_yours(t)).into();
        }
        if let Instrument::Sampler { sample: Some(s), .. } = &t.instrument
            && s.chops.is_empty()
        {
            let notes: Vec<String> = (24..=96).map(crate::ui::roll::key_name).collect();
            let now = crate::ui::roll::key_name(s.note.round().clamp(0.0, 127.0) as u8);
            if s.zones.is_empty() {
                r = r.push(crate::ui::tips::tip(
                    row![
                        label("Its note"),
                        pick_list(notes, Some(now), move |n| {
                            let k = (24..=96).find(|k| crate::ui::roll::key_name(*k) == n).unwrap_or(60);
                            Message::SampleNote(id, k)
                        })
                        .named("Its note")
                        .text_size(14)
                        .padding([4, 0])
                        .menu_height(260)
                        .style(plain(WHITE))
                        .menu_style(drop)
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                    "The note the recording sounds. If it plays out of tune with the song, change this",
                    "",
                    iced::widget::tooltip::Position::Bottom,
                ));
            }
            r = r.push(word("Keep going while held", s.hold, hue(Page::Recording), Message::SampleHold(id)));
        }
        r.push(as_it_came(t).map(|_| word("Put it back", false, SOFT, Message::PutBack(id))))
            .push(word("Surprise me", false, SOFT, Message::Surprise(id)))
            .push(word_in("Save this sound", WHITE, Message::KeepSound(Some(id))))
            .spacing(20)
            .into()
    }

    /// What a page can be, besides how much: words along the top of its picture.
    fn studio_kinds<'a>(&'a self, t: &'a Track, page: Page) -> Element<'a, Message> {
        let c = hue(page);
        let narrow = self.size.0 < 1250.0;
        let gap = || Space::new().width(if narrow { 4 } else { 12 });
        let mut r = row![].spacing(if narrow { 13 } else { 20 }).align_y(Alignment::Center);
        if self.editing() {
            return self.wave_tools(r, c);
        }
        if let Some(l) = self.shaping() {
            return self.sheet_tools(r, l, c);
        }
        if let (Page::Wave, Instrument::Prism { .. }) = (page, &t.instrument) {
            r = r.push(self.tables(t.instrument.table(self.osc()))).push(gap());
            let from = recorded::from(&t.instrument, self.osc());
            if from.recorded() {
                r = r.push(self.wave_sample(t, narrow));
            } else if self.size.0 >= WIDE {
                r = r.push(self.morph_to(t)).push(gap());
            }
            for (name, on, v) in recorded::ways(&t.instrument, self.osc()) {
                r = r.push(word(name, on, c, Message::StudioSet(v)));
            }
            if matches!(from, recorded::From::Whole | recorded::From::Grains) {
                return r.into();
            }
        }
        for (i, (name, on, values)) in kinds(&t.instrument, page, self.part(page)).into_iter().enumerate() {
            // Motion's are two lots: what it moves, and how.
            if page == Page::Motion && i == 0 {
                r = r.push(label("It moves"));
            }
            if page == Page::Motion && i == studio::MOVES.len() {
                r = r.push(gap()).push(label("How"));
            }
            r = r.push(word(name, on, c, Message::StudioSet(values)));
        }
        match (page, &t.instrument) {
            (Page::Effects, i) if !effects::chain(i).is_empty() => {
                let ask = Message::StudioEffect;
                let (all, now) = (effects::chain(i), self.part(page));
                let on = studio::at(i, &format!("fx{now}_place"));
                r = r.push(label("On"));
                for (name, x, _) in effects::PLACES {
                    r = r.push(word(name, on == x, c, ask(EffectDo::On(x))));
                }
                r = r.push(gap());
                if all.first() != Some(&now) {
                    r = r.push(word_in("Earlier", WHITE, ask(EffectDo::Earlier)));
                }
                if all.last() != Some(&now) {
                    r = r.push(word_in("Later", WHITE, ask(EffectDo::Later)));
                }
                r = r.push(word_in("Take it out", SOFT, ask(EffectDo::TakeOut)));
            }
            (Page::Motion, _) => r = r.push(self.draw_it(t, 1, c)),
            (Page::Wave, i @ Instrument::Prism { .. }) if !recorded::from(i, self.osc()).recorded() => {
                r = r.push(gap()).push(word_in("Edit the waves", WHITE, Message::StudioWave(WaveDo::Edit(true))));
            }
            (Page::Recording, Instrument::Sampler { sample: Some(s), .. }) => {
                r = r.push(word("Whole", s.chops.is_empty(), c, Message::StudioChop(false))).push(word(
                    "Chopped up",
                    !s.chops.is_empty(),
                    c,
                    Message::StudioChop(true),
                ));
            }
            (Page::Keys, Instrument::Sampler { sample: Some(s), .. }) => return self.zone_words(s, c),
            (Page::Player, _) => {
                for (name, toy) in TOYS {
                    r = r.push(word(name, self.studio.player.toy == toy, c, Message::StudioToy(toy)));
                }
                if !matches!(t.instrument, Instrument::Kit { .. }) && studio::chops(&t.instrument).is_empty() {
                    r = r.push(gap());
                    for (i, (name, _)) in MOODS.iter().enumerate() {
                        r = r.push(word(*name, self.studio.player.mood == i, c, Message::StudioMood(i)));
                    }
                }
                r = r.push(gap()).push(word_in("Put it in the song", WHITE, Message::StudioKeep));
            }
            (Page::Tape, _) => r = self.tape_buttons(r, c),
            _ => {}
        }
        r.into()
    }

    pub(super) fn studio_dials(&self, t: &Track, page: Page, part: usize) -> [Dial; 4] {
        match page {
            Page::Blend => {}
            Page::Player => return self.studio.player.dials(),
            Page::Tape => return self.tape_dials(),
            Page::Space if !matches!(t.instrument, Instrument::Prism { .. }) => return studio::track_space(&t.devices),
            _ => return studio::dials(&t.instrument, page, part),
        }
        let share = studio::shares(self.studio.blend.as_ref().map_or((0.0, 0.0), |b| b.at));
        let corners = ["Top left", "Top right", "Bottom left", "Bottom right"];
        let about = "How much of this corner's sound there is";
        [0, 1, 2, 3].map(|i| Dial::new(corners[i], share[i], format!("{:.0}%", share[i] * 100.0), about))
    }

    /// Nothing here to work on yet: ways to begin.
    fn studio_door(&self) -> Element<'_, Message> {
        let clip = self.track.and_then(|t| self.set.track(t)).and_then(|t| t.clips.iter().find(|c| c.audio.is_some()));
        let taking = self.studio.taking.as_ref().map(|t| t.tapped);
        let ways = [Way::Synth, Way::Drums, Way::Noise(taking), Way::File];
        let mut doors = row![];
        for (i, way) in ways.into_iter().enumerate() {
            if i > 0 {
                doors = doors.push(container(Space::new()).width(1).height(Fill).style(fill(hair(0.12))));
            }
            let door = Door { way, first: i == 0 && taking.is_none() };
            doors = doors.push(iced::widget::canvas(door).width(Fill).height(Fill));
        }
        let title = row![text("Make a sound").size(52).font(LIGHT).color(WHITE), Space::new().width(Fill)]
            .push(clip.map(|c| word_in("Use the recording on this track", WHITE, Message::KeysFromClip(c.id))))
            .align_y(Alignment::Center);
        container(column![title, container(doors).max_height(520)].spacing(44))
            .padding([56, 40])
            .width(Fill)
            .height(Fill)
            .style(fill(NIGHT))
            .into()
    }
}

/// Sounds of the synth's, which are what can be blended.
fn blends(label: &str) -> bool {
    !(label.starts_with("Drum kit") || label.starts_with("Sampler"))
        && matches!(crate::ui::instrument_from(label), Some(Instrument::Prism { .. }))
}

type Kinds = Vec<(&'static str, bool, Vec<(String, f32)>)>;

/// What a page can be, besides how much: by its name, whether it's that now, and what it sets.
pub(super) fn kinds(inst: &Instrument, page: Page, pad: usize) -> Kinds {
    let of = |id: String, all: &[(&'static str, f32)]| -> Kinds {
        let now = studio::at(inst, &id);
        all.iter().map(|(n, v)| (*n, now == *v, vec![(id.clone(), *v)])).collect()
    };
    match (page, inst) {
        (Page::Wave, _) => of(
            osc(pad, "warp_mode"),
            &[("Bend", 1.0), ("Pinch", 3.0), ("Mirror", 5.0), ("Growl", 9.0), ("Fold", 13.0), ("Crush", 7.0)],
        ),
        (Page::Light, Instrument::Prism { .. }) => {
            let id = studio::filter(pad, "type");
            let mut v = of(
                id.clone(),
                &[
                    ("All of it", 0.0),
                    ("Keep lows", 2.0),
                    ("Keep middle", 5.0),
                    ("Keep highs", 4.0),
                    ("Hollow", 6.0),
                    ("Comb", 7.0),
                    ("Vowel", 13.0),
                ],
            );
            // The engine has more kinds than this: each lights up the one it's like.
            let like = match studio::at(inst, &id) as i32 {
                1 | 2 | 8 | 9 | 14 => 1,
                5 | 10 | 11 => 2,
                3 | 4 => 3,
                6 => 4,
                7 | 15 => 5,
                13 => 6,
                _ => 0,
            };
            v.iter_mut().enumerate().for_each(|(i, k)| k.1 = i == like);
            v
        }
        (Page::Light, Instrument::Kit { .. }) => of(
            format!("pad{}.filter", pad + 1),
            &[("All of it", 0.0), ("Keep lows", 1.0), ("Keep middle", 3.0), ("Keep highs", 2.0)],
        ),
        (Page::Body, _) => of(
            "thing".into(),
            &[
                ("Plucked", 0.0),
                ("Hammered", 1.0),
                ("Wood", 2.0),
                ("Metal", 3.0),
                ("Bell", 4.0),
                ("Bowl", 5.0),
                ("Electric piano", 6.0),
            ],
        ),
        (Page::Light, _) => of(
            "filter".into(),
            &[("All of it", 0.0), ("Keep lows", 2.0), ("Keep middle", 4.0), ("Keep highs", 3.0), ("Hollow", 5.0)],
        ),
        (Page::Motion, _) => {
            let now = if studio::moving(inst) > 0.0 { studio::moves(inst) } else { usize::MAX };
            let mut v: Kinds =
                studio::MOVES.iter().enumerate().map(|(i, m)| (m.0, i == now, studio::move_this(inst, i))).collect();
            v.extend(of(
                "lfo1_shape".into(),
                &[("Swing", 0.0), ("Rise", 2.0), ("Fall", 3.0), ("Switch", 4.0), ("Jump about", 5.0)],
            ));
            v
        }
        _ => vec![],
    }
}
