// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The Studio: a place to make sounds. A sound is a few pages, each with one living picture and
//! four coloured dials. The picture is the sound (its real wave, its light, its shape in time),
//! moves with what's played, and can be dragged; the dials turn the same things. A tune can
//! play over and over, so everything's heard as it's turned. What the dials do is studio.rs's.

use std::cell::RefCell;
use std::f32::consts::{PI, TAU};
use std::rc::Rc;
use std::time::Instant;

use iced::mouse::{self, Button, Cursor, Interaction};
use iced::widget::canvas::{self, Action, Event, Frame, Geometry, LineCap, LineJoin, Path, Stroke, Text, path::Arc};
use iced::widget::{Space, button, column, container, pick_list, row, text};
use iced::{Alignment, Color, Element, Fill, Point, Radians, Rectangle, Renderer, Size, Theme, Vector, alignment};

use super::arrange::small;
use super::panel::pick_sound;
use super::style::*;
use super::{App, Message};
use crate::audio::Command;
use crate::model::{Instrument, Kind, Track};
use crate::studio::{self, Dial, Looped, Page, TURN, Tune};

/// The four dials' colours, and what each turns in the picture.
pub fn dial_color(i: usize) -> Color {
    [BLUE(), MINT(), AMBER(), ROSE()][i % 4]
}

/// A blend being made: the sounds in its corners, and where the light is.
#[derive(Clone, Debug)]
pub struct Blend {
    pub track: u64,
    pub names: [String; 4],
    pub corners: [Instrument; 4],
    pub at: (f32, f32),
}

type Lines = Rc<Vec<[f32; studio::POINTS]>>;

pub struct Studio {
    pub page: Page,
    /// the drum being worked on
    pub pad: usize,
    pub blend: Option<Blend>,
    pub tune: Option<Looped>,
    /// when the tune last started, as near as the window knows
    began: Instant,
    /// notes sounding or just gone: key, when it went down, when it came up
    notes: Vec<(u8, Instant, Option<Instant>)>,
    /// how far round Motion's swing is
    swing: f32,
    last: Instant,
    /// the picture's lines, and what they were drawn from
    lines: RefCell<(String, Lines)>,
    /// whether the panel and the keys were showing before
    before: Option<(bool, bool)>,
}

impl Default for Studio {
    fn default() -> Self {
        Studio {
            page: Page::Wave,
            pad: 0,
            blend: None,
            tune: None,
            began: Instant::now(),
            notes: Vec::new(),
            swing: 0.0,
            last: Instant::now(),
            lines: RefCell::new((String::new(), Rc::default())),
            before: None,
        }
    }
}

impl App {
    /// The track being worked on, if it's one whose sound can be.
    fn bench(&self) -> Option<&Track> {
        self.track.and_then(|t| self.set.track(t)).filter(|t| t.kind == Kind::Instrument)
    }

    pub(super) fn enter_studio(&mut self) {
        self.studio.before = Some((self.panel, self.piano_on()));
        self.panel = false;
        if self.bench().is_none() {
            self.track = self.set.tracks.iter().find(|t| t.kind == Kind::Instrument).map(|t| t.id).or(self.track);
        }
        if self.bench().is_some() {
            self.set_piano(true);
        }
        self.studio_page(self.studio.page);
    }

    pub(super) fn leave_studio(&mut self) {
        self.set_tune(None);
        if let Some((panel, piano)) = self.studio.before.take() {
            self.panel = panel;
            if piano != self.piano_on() {
                self.set_piano(piano);
            }
        }
    }

    /// The page shown: the one asked for if the sound has it, else its first.
    fn page(&self) -> Option<Page> {
        let pages = studio::pages(&self.bench()?.instrument);
        pages.iter().find(|p| **p == self.studio.page).or(pages.first()).copied()
    }

    pub(super) fn studio_page(&mut self, p: Page) {
        self.studio.page = p;
        if self.page() == Some(Page::Blend) {
            self.start_blend();
        }
    }

    /// The nth page (the number keys).
    pub(super) fn studio_nth(&mut self, n: usize) {
        if let Some(p) = self.bench().and_then(|t| studio::pages(&t.instrument).get(n)).copied() {
            self.studio_page(p);
        }
    }

    /// Four corners to go between: this sound, and three unlike it. One that's under way, and
    /// hasn't been changed since, goes on.
    fn start_blend(&mut self) {
        let Some(t) = self.bench() else { return };
        if self
            .studio
            .blend
            .as_ref()
            .is_some_and(|b| b.track == t.id && studio::blend(&b.corners, b.at) == t.instrument)
        {
            return;
        }
        let (track, inst, name) = (t.id, t.instrument.clone(), t.sound());
        let own = name.split(" · ").next().unwrap_or("").to_string();
        let mut names = [name, String::new(), String::new(), String::new()];
        let mut n = self.set.next_id as usize * 7 + self.studio.pad;
        for (slot, kind) in
            ["Pad", "Bass", "Pluck", "Lead", "Keys"].iter().filter(|k| !own.starts_with(**k)).take(3).enumerate()
        {
            let like: Vec<&String> = self.choices.iter().filter(|c| c.starts_with(&format!("{kind} · "))).collect();
            n += 5;
            names[slot + 1] = like.get(n % like.len().max(1)).map(|s| s.to_string()).unwrap_or_default();
        }
        let corners = [0, 1, 2, 3]
            .map(|i| if i == 0 { inst.clone() } else { super::instrument_from(&names[i]).unwrap_or(inst.clone()) });
        self.studio.blend = Some(Blend { track, names, corners, at: (0.0, 0.0) });
    }

    /// Put another sound in a corner.
    pub(super) fn blend_corner(&mut self, i: usize, name: String) {
        let Some(inst) = super::instrument_from(&name) else { return };
        let Some(b) = &mut self.studio.blend else { return };
        b.names[i] = name;
        b.corners[i] = inst;
        if studio::shares(b.at)[i] > 0.001 {
            let at = b.at;
            self.blend_at(at);
            let _ = self.update(Message::Released);
        }
    }

    fn blend_at(&mut self, at: (f32, f32)) {
        let Some(b) = &mut self.studio.blend else { return };
        b.at = at;
        let (track, inst) = (b.track, studio::blend(&b.corners, at));
        self.gesture(|s| {
            if let Some(t) = s.track_mut(track) {
                t.instrument = inst;
                t.mine = Some("Blend".into());
            }
        });
        self.hear_turning();
    }

    /// Dials turned (or the picture dragged, which turns some of them).
    pub(super) fn studio_turn(&mut self, turns: Vec<(usize, f32)>) {
        let (Some(page), Some(id)) = (self.page(), self.bench().map(|t| t.id)) else { return };
        if page == Page::Blend {
            let Some(b) = &self.studio.blend else { return };
            let at = turns.iter().fold(b.at, |at, (i, x)| studio::toward(at, *i, *x));
            return self.blend_at(at);
        }
        for (i, x) in turns {
            let Some(t) = self.bench() else { return };
            for (p, v) in studio::turn(&t.instrument, page, self.studio.pad, i, x) {
                let _ = self.update(Message::InstParam(id, p, v));
            }
        }
        self.hear_turning();
    }

    pub(super) fn blend_drag(&mut self, x: f32, y: f32) {
        self.blend_at((x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)));
    }

    /// A few values at once, as one step to undo (a kind of filter, what Motion moves).
    pub(super) fn studio_set(&mut self, values: Vec<(String, f32)>) {
        let Some(id) = self.bench().map(|t| t.id) else { return };
        self.edit(|s| {
            if let Some(t) = s.track_mut(id) {
                values.iter().for_each(|(p, v)| t.instrument.set_value(p, *v));
            }
        });
        self.hear_turning();
    }

    pub(super) fn studio_pad(&mut self, n: usize) {
        self.studio.pad = n.min(15);
        if let Some(id) = self.bench().map(|t| t.id) {
            self.sound_note(id, self.pad_key());
        }
    }

    fn pad_key(&self) -> u8 {
        crate::instrument::kit_pads().get(self.studio.pad).map_or(36, |p| p.0)
    }

    /// Nothing's sounding: play a note, so what's being turned is heard.
    fn hear_turning(&mut self) {
        if self.playing || self.studio.tune.is_some() || !self.notes_held().is_empty() || self.taste.is_some() {
            return;
        }
        let Some(t) = self.bench() else { return };
        let id = t.id;
        if matches!(t.instrument, Instrument::Kit { .. }) {
            self.sound_note(id, self.pad_key());
        } else {
            self.try_sound(id);
        }
    }

    /// Start a tune on the track (None: end it).
    pub(super) fn set_tune(&mut self, tune: Option<Tune>) {
        let made = tune.and_then(|tune| {
            let t = self.bench()?;
            let tune = if studio::Tune::all(&t.instrument).contains(&tune) {
                tune
            } else {
                *studio::Tune::all(&t.instrument).first()?
            };
            let low = t.name.to_lowercase().contains("bass") || t.instrument.label().starts_with("Bass");
            Some(Looped { track: t.id, tune, low })
        });
        if made != self.studio.tune {
            self.studio.tune = made;
            self.studio.began = Instant::now();
            self.send(Command::Tune(made));
        }
    }

    /// Keeps the pictures going, on every tick.
    pub(super) fn studio_tick(&mut self) {
        // the tune goes with the track that's chosen
        if let Some(l) = self.studio.tune
            && self.track != Some(l.track)
        {
            self.set_tune(Some(l.tune));
        }
        let now = Instant::now();
        let dt = now.duration_since(self.studio.last).as_secs_f32().min(0.2);
        self.studio.last = now;
        if let Some(t) = self.bench().filter(|t| matches!(t.instrument, Instrument::Prism { .. })) {
            self.studio.swing = (self.studio.swing + dt * studio::speed(&t.instrument, self.set.tempo)).fract();
        }
        let mut held = self.notes_held();
        held.extend(self.taste.map(|t| t.1));
        for n in &mut self.studio.notes {
            if n.2.is_none() && !held.contains(&n.0) {
                n.2 = Some(now);
            }
        }
        for k in held {
            if !self.studio.notes.iter().any(|n| n.0 == k && n.2.is_none()) {
                self.studio.notes.push((k, now, None));
            }
        }
        self.studio.notes.retain(|n| n.2.is_none_or(|t| now.duration_since(t).as_secs_f32() < 4.0));
        if self.playing {
            self.studio.began = now;
        }
    }

    /// Notes to show: key, how long since it started, and how long it was (or has been) held.
    fn showing(&self) -> Vec<(u8, f32, f32)> {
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
            let at = (now.duration_since(self.studio.began).as_secs_f64() * self.set.tempo / 60.0) % TURN;
            for (k, start, len) in l.tune.notes(l.low) {
                let since = (at - start).rem_euclid(TURN) as f32;
                v.push((*k, since * beat, (*len as f32).min(since) * beat));
            }
        }
        v
    }

    /// The lines a page's picture needs, worked out again only when what they show changes.
    fn lines(&self, t: &Track, page: Page) -> Lines {
        let key = match (page, &t.instrument) {
            (Page::Wave, Instrument::Prism { patch, values }) => {
                let shapes = |id: &str| id.starts_with("a_") && !matches!(id, "a_unison" | "a_detune" | "a_width");
                let v: Vec<_> = values.iter().filter(|(id, _)| shapes(id) || id.starts_with("sub_")).collect();
                format!("{patch:?} {v:?}")
            }
            (Page::Tape, Instrument::Sampler { instrument, sample, .. }) => format!("{instrument} {sample:?}"),
            _ => return Rc::default(),
        };
        let mut had = self.studio.lines.borrow_mut();
        if had.0 != key {
            let lines = match page {
                Page::Wave => studio::waves(&t.instrument),
                _ => tape(&t.instrument),
            };
            *had = (key, Rc::new(lines));
        }
        had.1.clone()
    }

    pub fn studio_view(&self) -> Element<'_, Message> {
        let Some(t) = self.bench() else { return self.studio_door() };
        let id = t.id;
        let tracks: Vec<Named> = self
            .set
            .tracks
            .iter()
            .filter(|t| t.kind == Kind::Instrument)
            .map(|t| Named(t.id, t.name.clone()))
            .collect();
        let head = row![
            container(Space::new()).width(12).height(12).style(fill(track_color(t.color))),
            pick_list(tracks, Some(Named(id, t.name.clone())), |n| Message::SelectTrack(n.0))
                .text_size(15)
                .padding([4, 8])
                .style(picker),
            pick_list(self.sound_menu(t), Some(t.sound()), move |c| pick_sound(id, c))
                .text_size(13)
                .padding([5, 8])
                .menu_height(420)
                .style(picker),
            pick_list(["A synth", "Drums", "A sound file…"], None::<&str>, |what| match what {
                "A synth" => Message::AddTrack(Kind::Instrument, Instrument::prism(None)),
                "Drums" => Message::AddTrack(Kind::Instrument, Instrument::kit()),
                _ => Message::KeysPick,
            })
            .placeholder("+ New sound")
            .text_size(13)
            .padding([5, 8])
            .style(picker),
            Space::new().width(Fill),
            self.make_it_yours(t),
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        let Some(page) = self.page() else {
            let own = text("This is a plugin: its maker's own window is where its sound is made.").size(14).font(SANS);
            let open =
                self.plugins.contains_key(&id).then(|| big("Open its window", MINT(), Message::PluginWindow(id)));
            let middle = column![own.color(DIM())].push(open).spacing(16).align_x(Alignment::Center);
            return container(column![head, container(middle).center(Fill)].spacing(12))
                .padding([14, 24])
                .width(Fill)
                .height(Fill)
                .into();
        };
        // its pages, and something to hear them with
        let mut pages = row![].spacing(6);
        for p in studio::pages(&t.instrument) {
            pages = pages.push(super::tips::explained(
                button(text(p.name()).size(14).font(SANS).align_x(Alignment::Center))
                    .padding([7, 18])
                    .style(chip(*p == page, VIOLET())),
                Message::StudioPage(*p),
                iced::widget::tooltip::Position::Bottom,
            ));
        }
        pages = pages.push(Space::new().width(Fill));
        pages = pages.push(
            text(if self.playing { "Your song's playing" } else { "Play for me" }).size(12).font(SANS).color(DIM()),
        );
        for tune in Tune::all(&t.instrument) {
            let on = self.studio.tune.is_some_and(|l| l.tune == *tune);
            pages = pages.push(small(tune.name(), on, AMBER(), Message::StudioTune((!on).then_some(*tune))));
        }
        let pages = pages.align_y(Alignment::Center);

        let dials = self.studio_dials(t, page);
        let picture = Picture {
            page,
            dials: dials.clone(),
            inst: t.instrument.clone(),
            pad: self.studio.pad,
            lines: self.lines(t, page),
            sound: self.tap.iter().rev().take(1024).rev().copied().collect(),
            spectrum: self.spectrum.clone(),
            notes: self.showing(),
            swing: self.studio.swing,
            time: self.studio.began.elapsed().as_secs_f32(),
            light: self.studio.blend.as_ref().map_or((0.0, 0.0), |b| b.at),
        };
        let picture: Element<_> = iced::widget::canvas(picture).width(Fill).height(Fill).into();
        // what goes round the picture: its corners' sounds for Blend, the drums for a kit
        let picture: Element<_> = match (page, &self.studio.blend) {
            (Page::Blend, Some(b)) => {
                let sounds: Vec<String> = self.choices.iter().filter(|c| blends(c)).cloned().collect();
                let corner = |i: usize| {
                    let mut all = sounds.clone();
                    if !all.contains(&b.names[i]) {
                        all.insert(0, b.names[i].clone());
                    }
                    pick_list(all, Some(b.names[i].clone()), move |n| Message::StudioCorner(i, n))
                        .text_size(12)
                        .padding([4, 8])
                        .menu_height(300)
                        .style(picker)
                };
                column![
                    row![corner(0), Space::new().width(Fill), corner(1)],
                    picture,
                    row![corner(2), Space::new().width(Fill), corner(3)],
                ]
                .spacing(6)
                .into()
            }
            (Page::Hit | Page::Light, _) if matches!(t.instrument, Instrument::Kit { .. }) => {
                row![self.pads(), picture].spacing(12).into()
            }
            _ => picture,
        };
        let mut about = row![text(page.about()).size(12).font(SANS).color(DIM()), Space::new().width(Fill)]
            .spacing(5)
            .align_y(Alignment::Center);
        for (name, on, values) in kinds(&t.instrument, page, self.studio.pad) {
            about = about.push(small(name, on, BLUE(), Message::StudioSet(values)));
        }
        let mut under = row![];
        for (i, d) in dials.into_iter().enumerate() {
            let about = d.about;
            under = under.push(
                container(super::tips::tip(
                    iced::widget::canvas(Knob { i, dial: d, color: dial_color(i) }).width(150).height(112),
                    about,
                    "",
                    iced::widget::tooltip::Position::Top,
                ))
                .center_x(Fill),
            );
        }
        container(column![head, pages, about, picture, under].spacing(10))
            .padding([12, 24])
            .width(Fill)
            .height(Fill)
            .into()
    }

    fn studio_dials(&self, t: &Track, page: Page) -> [Dial; 4] {
        if page != Page::Blend {
            return studio::dials(&t.instrument, page, self.studio.pad);
        }
        let share = studio::shares(self.studio.blend.as_ref().map_or((0.0, 0.0), |b| b.at));
        [0, 1, 2, 3].map(|i| Dial {
            name: ["Top left", "Top right", "Bottom left", "Bottom right"][i],
            at: share[i],
            says: format!("{:.0}%", share[i] * 100.0),
            about: "How much of this corner's sound there is",
        })
    }

    /// The sixteen drums, to choose one.
    fn pads(&self) -> Element<'_, Message> {
        let showing = self.showing();
        let mut grid = column![].spacing(6);
        for r in (0..4).rev() {
            let mut line = row![].spacing(6);
            for c in 0..4 {
                let i = r * 4 + c;
                let Some((key, name)) = crate::instrument::kit_pads().get(i) else { continue };
                let lit = showing.iter().any(|n| n.0 == *key && n.1 < 0.12);
                line = line.push(
                    button(text(name.clone()).size(11).font(SANS).center().width(Fill).height(Fill))
                        .padding(2)
                        .width(74)
                        .height(Fill)
                        .style(chip(lit || i == self.studio.pad, if lit { AMBER() } else { BLUE() }))
                        .on_press(Message::StudioPad(i)),
                );
            }
            grid = grid.push(line);
        }
        container(grid).width(320).height(Fill).into()
    }

    /// Nothing here to work on yet: ways to begin.
    fn studio_door(&self) -> Element<'_, Message> {
        let clip = self.track.and_then(|t| self.set.track(t)).and_then(|t| t.clips.iter().find(|c| c.audio.is_some()));
        let start = row![
            big("A synth", VIOLET(), Message::AddTrack(Kind::Instrument, Instrument::prism(None))),
            big("A sound file", MINT(), Message::KeysPick),
            big("Drums", AMBER(), Message::AddTrack(Kind::Instrument, Instrument::kit())),
        ]
        .push(clip.map(|c| big("The recording on this track", ROSE(), Message::KeysFromClip(c.id))))
        .spacing(12);
        container(
            column![
                text("Make a sound").size(26).font(SANS).color(TEXT()),
                text("Start from").size(13).font(SANS).color(DIM()),
                start,
                text("Or record something in Arrange, right-click it, and choose Play it on the keys.")
                    .size(12)
                    .font(SANS)
                    .color(DIM()),
            ]
            .spacing(14)
            .align_x(Alignment::Center),
        )
        .center(Fill)
        .into()
    }
}

#[derive(Clone, PartialEq)]
struct Named(u64, String);
impl std::fmt::Display for Named {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}

fn big<'a>(label: &'a str, c: Color, m: Message) -> Element<'a, Message> {
    button(text(label).size(16).font(SANS)).padding([14, 22]).style(chip(true, c)).on_press(m).into()
}

/// Sounds of the synth's, which are what can be blended.
fn blends(label: &str) -> bool {
    !(label.starts_with("Drum kit") || label.starts_with("Sampler"))
        && matches!(super::instrument_from(label), Some(Instrument::Prism { .. }))
}

type Kinds = Vec<(&'static str, bool, Vec<(String, f32)>)>;

/// What a page can be, besides how much: by its name, whether it's that now, and what it sets.
fn kinds(inst: &Instrument, page: Page, pad: usize) -> Kinds {
    let of = |id: String, all: &[(&'static str, f32)]| -> Kinds {
        let now = inst.at(&id, 0.0);
        all.iter().map(|(n, v)| (*n, now == *v, vec![(id.clone(), *v)])).collect()
    };
    match (page, inst) {
        (Page::Wave, _) => of(
            "a_warp_mode".into(),
            &[("Bend", 1.0), ("Pinch", 3.0), ("Mirror", 5.0), ("Growl", 9.0), ("Fold", 13.0), ("Crush", 7.0)],
        ),
        (Page::Light, Instrument::Prism { .. }) => {
            let mut v = of(
                "f1_type".into(),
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
            // the engine has more kinds than this: each lights up the one it's like
            let like = match inst.at("f1_type", 2.0) as i32 {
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
        (Page::Light, _) => of(
            "filter".into(),
            &[("All of it", 0.0), ("Keep lows", 2.0), ("Keep middle", 4.0), ("Keep highs", 3.0), ("Hollow", 5.0)],
        ),
        (Page::Motion, _) => {
            let now = studio::moves(inst);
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

/// The outline of a sampler's sound: a recording's own, or a note of a built-in one.
fn tape(inst: &Instrument) -> Vec<[f32; studio::POINTS]> {
    let audio: Vec<f32> = match inst {
        Instrument::Sampler { sample: Some(r), .. } => match crate::mine::recording(&r.path, 48000.0) {
            Ok(a) => a.data.to_vec(),
            Err(_) => return vec![],
        },
        _ => {
            let Some(mut r) = crate::instrument::Running::new(inst, 48000.0) else { return vec![] };
            r.note_on(57, 0.8);
            let mut out = vec![0f32; 48000 * 2 * 2];
            for b in out.chunks_mut(512) {
                let n = b.len() / 2;
                r.render_add(b, n);
            }
            out
        }
    };
    // four lines' worth of points, end to end: finer than one
    let n = studio::POINTS * 4;
    let step = (audio.len() / n).max(1);
    let mut v: Vec<f32> = audio.chunks(step).take(n).map(|c| c.iter().fold(0f32, |m, x| m.max(x.abs()))).collect();
    v.resize(n, 0.0);
    let peak = v.iter().fold(1e-4f32, |m, x| m.max(*x));
    v.chunks(studio::POINTS).map(|c| std::array::from_fn(|i| c[i] / peak)).collect()
}

// ---- a dial

struct Knob {
    i: usize,
    dial: Dial,
    color: Color,
}

#[derive(Default)]
struct Turning {
    /// where the pointer went down, and where the dial was
    from: Option<(f32, f32)>,
    fine: bool,
}

impl canvas::Program<Message> for Knob {
    type State = Turning;

    fn update(&self, s: &mut Turning, event: &Event, bounds: Rectangle, cursor: Cursor) -> Option<Action<Message>> {
        let turn = |x: f32| {
            let x = x.clamp(0.0, 1.0);
            (x != self.dial.at).then(|| Action::publish(Message::StudioTurn(vec![(self.i, x)])).and_capture())
        };
        match event {
            Event::Keyboard(iced::keyboard::Event::ModifiersChanged(m)) => {
                s.fine = m.shift();
                None
            }
            Event::Mouse(mouse::Event::ButtonPressed(Button::Left)) => {
                let p = cursor.position_in(bounds)?;
                s.from = Some((p.y, self.dial.at));
                Some(Action::request_redraw().and_capture())
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                let (y, at) = s.from?;
                turn(at + (y - (position.y - bounds.y)) / if s.fine { 800.0 } else { 200.0 })
            }
            Event::Mouse(mouse::Event::ButtonReleased(Button::Left)) => {
                s.from.take()?;
                Some(Action::publish(Message::Released))
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                cursor.position_in(bounds)?;
                turn(
                    self.dial.at
                        + match delta {
                            mouse::ScrollDelta::Lines { y, .. } => *y * 0.02,
                            mouse::ScrollDelta::Pixels { y, .. } => *y * 0.002,
                        },
                )
            }
            _ => None,
        }
    }

    fn draw(&self, s: &Turning, r: &Renderer, _: &Theme, bounds: Rectangle, cursor: Cursor) -> Vec<Geometry> {
        let mut f = Frame::new(r, bounds.size());
        let c = Point::new(bounds.width / 2.0, 38.0);
        let on = s.from.is_some() || cursor.is_over(bounds);
        let (a0, sweep) = (0.75 * PI, 1.5 * PI);
        let ring = |f: &mut Frame, from: f32, to: f32, w: f32, color: Color| {
            let p = Path::new(|b| {
                b.arc(Arc {
                    center: c,
                    radius: 33.0,
                    start_angle: Radians(a0 + sweep * from),
                    end_angle: Radians(a0 + sweep * to),
                })
            });
            f.stroke(&p, Stroke::default().with_width(w).with_color(color).with_line_cap(LineCap::Round));
        };
        ring(&mut f, 0.0, 1.0, 3.0, alpha(self.color, 0.18));
        if self.dial.at > 0.003 {
            ring(&mut f, 0.0, self.dial.at, 3.0, self.color);
        }
        // a cap of its own colour, with a notch
        f.fill(&Path::circle(c, 25.0), if on { self.color } else { alpha(self.color, 0.85) });
        let a = a0 + sweep * self.dial.at;
        let (sin, cos) = a.sin_cos();
        f.stroke(
            &Path::line(c + Vector::new(cos * 11.0, sin * 11.0), c + Vector::new(cos * 21.0, sin * 21.0)),
            Stroke::default().with_width(4.0).with_color(BG()).with_line_cap(LineCap::Round),
        );
        let say = |f: &mut Frame, content: String, y: f32, size: f32, color: Color, font| {
            f.fill_text(Text {
                content,
                position: Point::new(c.x, y),
                color,
                size: size.into(),
                font,
                align_x: alignment::Horizontal::Center.into(),
                ..Text::default()
            })
        };
        say(&mut f, self.dial.name.into(), 74.0, 13.0, TEXT(), SANS);
        say(&mut f, self.dial.says.clone(), 93.0, 11.0, if on { self.color } else { DIM() }, MONO);
        vec![f.into_geometry()]
    }

    fn mouse_interaction(&self, s: &Turning, bounds: Rectangle, cursor: Cursor) -> Interaction {
        if s.from.is_some() {
            Interaction::ResizingVertically
        } else if cursor.is_over(bounds) {
            Interaction::Pointer
        } else {
            Interaction::default()
        }
    }
}

// ---- the pictures

struct Picture {
    page: Page,
    dials: [Dial; 4],
    inst: Instrument,
    pad: usize,
    lines: Lines,
    /// what's just been heard
    sound: Vec<f32>,
    spectrum: Vec<f32>,
    notes: Vec<(u8, f32, f32)>,
    swing: f32,
    time: f32,
    light: (f32, f32),
}

fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    Color::from_rgba(a.r + (b.r - a.r) * t, a.g + (b.g - a.g) * t, a.b + (b.b - a.b) * t, a.a + (b.a - a.a) * t)
}

/// White light split: red at 0, violet at 1.
fn rainbow(x: f32) -> Color {
    let stops = [ROSE(), AMBER(), MINT(), BLUE(), VIOLET()];
    let p = x.clamp(0.0, 1.0) * 4.0;
    let i = (p as usize).min(3);
    mix(stops[i], stops[i + 1], p - i as f32)
}

fn glow(f: &mut Frame, c: Point, r: f32, color: Color) {
    for k in [3.2, 2.2, 1.5] {
        f.fill(&Path::circle(c, r * k), alpha(color, 0.09));
    }
    f.fill(&Path::circle(c, r), color);
}

fn round(color: Color, w: f32) -> Stroke<'static> {
    Stroke::default().with_width(w).with_color(color).with_line_cap(LineCap::Round).with_line_join(LineJoin::Round)
}

fn line_of(points: impl Iterator<Item = Point>) -> Path {
    Path::new(|b| {
        for (i, p) in points.enumerate() {
            if i == 0 { b.move_to(p) } else { b.line_to(p) }
        }
    })
}

impl Picture {
    /// How loud it is just now, 0 .. 1.
    fn level(&self) -> f32 {
        let p = self.sound.iter().fold(0f32, |m, x| m.max(x.abs()));
        (p * 1.6).min(1.0)
    }

    /// The points of Shape's hill: its foot, top, shoulder, the end of the hold, and the end.
    fn hill(&self, s: Size) -> [Point; 5] {
        let d = &self.dials;
        let (left, floor, high) = (s.width * 0.05, s.height * 0.86, s.height * 0.7);
        let w = s.width * 0.9;
        let top = left + (0.01 + d[0].at * 0.27) * w;
        let shoulder = top + (0.03 + d[1].at * 0.24) * w;
        let hold = shoulder + 0.14 * w;
        let y = |v: f32| floor - v * high;
        [
            Point::new(left, floor),
            Point::new(top, y(1.0)),
            Point::new(shoulder, y(d[2].at)),
            Point::new(hold, y(d[2].at)),
            Point::new(hold + (0.02 + d[3].at * 0.29) * w, floor),
        ]
    }

    /// Where a note is on it.
    fn on_hill(&self, h: &[Point; 5], age: f32, held: f32) -> Option<Point> {
        let (a, d, _, r) = studio::envelope(&self.inst);
        let along = |p: Point, q: Point, t: f32, ease: f32| {
            let t = t.clamp(0.0, 1.0);
            let e = 1.0 - (1.0 - t).powf(ease);
            Point::new(p.x + (q.x - p.x) * t, p.y + (q.y - p.y) * e)
        };
        let down = |t: f32| {
            if t < a {
                along(h[0], h[1], t / a.max(1e-4), 1.0)
            } else if t < a + d {
                along(h[1], h[2], (t - a) / d.max(1e-4), 3.0)
            } else {
                // resting on the ledge, drifting along it
                along(h[2], h[3], 1.0 - (-(t - a - d) * 0.8).exp(), 1.0)
            }
        };
        if age <= held {
            return Some(down(age));
        }
        let t = (age - held) / r.max(1e-3);
        (t < 1.0).then(|| along(down(held), h[4], t, 3.0))
    }

    /// Motion's pivot, how long its arm is, and how far it swings (radians each way).
    fn arm(&self, s: Size) -> (Point, f32, f32) {
        let long = s.height * (0.8 - 0.42 * self.dials[0].at);
        (Point::new(s.width / 2.0, s.height * 0.1), long, self.dials[1].at * 1.1)
    }

    /// Where Motion's shape is, -1 .. 1, this far round.
    fn wave_at(&self, t: f32) -> f32 {
        let t = t.rem_euclid(1.0);
        match self.inst.at("lfo1_shape", 0.0) as i32 {
            1 => 1.0 - 4.0 * (t - 0.5).abs(),
            2 => 2.0 * t - 1.0,
            3 => 1.0 - 2.0 * t,
            4 => {
                if t < 0.5 {
                    1.0
                } else {
                    -1.0
                }
            }
            _ => (TAU * t).sin(),
        }
    }

    /// The light's (or the ringing's) handle on Light.
    fn beam(&self, s: Size) -> Point {
        Point::new(s.width * (0.06 + 0.88 * self.dials[0].at), s.height * (0.86 - 0.42 * self.dials[1].at))
    }

    /// What dragging to a place turns. `part` is which of Shape's points it took hold of.
    fn drag(&self, p: Point, s: Size, part: usize) -> Message {
        let (x, y) = ((p.x / s.width).clamp(0.0, 1.0), (p.y / s.height).clamp(0.0, 1.0));
        let across = ((x - 0.06) / 0.88).clamp(0.0, 1.0);
        Message::StudioTurn(match self.page {
            Page::Wave => vec![(0, across), (1, ((0.9 - y) / 0.8).clamp(0.0, 1.0))],
            Page::Light => vec![(0, across), (1, ((0.86 - y) / 0.42).clamp(0.0, 1.0))],
            Page::Shape => {
                let h = self.hill(s);
                let w = s.width * 0.9;
                let level = ((h[0].y - p.y) / (s.height * 0.7)).clamp(0.0, 1.0);
                match part {
                    0 => vec![(0, ((p.x - h[0].x) / w - 0.01) / 0.27)],
                    1 => vec![(1, ((p.x - h[1].x) / w - 0.03) / 0.24), (2, level)],
                    _ => vec![(3, ((p.x - h[3].x) / w - 0.02) / 0.29)],
                }
            }
            Page::Motion => {
                let (pivot, ..) = self.arm(s);
                let d = p - pivot;
                let long = d.x.hypot(d.y) / s.height;
                let out = d.x.abs().atan2(d.y.max(1.0));
                vec![(0, (0.8 - long) / 0.42), (1, out / 1.1)]
            }
            Page::Space => vec![(0, across), (1, ((0.92 - y) / 0.84).clamp(0.0, 1.0))],
            Page::Tape => vec![(0, across)],
            Page::Hit => vec![(1, across), (0, ((0.9 - y) / 0.8).clamp(0.0, 1.0))],
            Page::Blend => return Message::StudioBlend(across, ((y - 0.06) / 0.88).clamp(0.0, 1.0)),
        })
    }

    fn draw_wave(&self, f: &mut Frame, s: Size) {
        let Some((now, all)) = self.lines.split_last() else { return };
        let n = all.len();
        let level = self.level();
        // the furthest at the back; the one it's at stands out, at its place among them
        let place = |z: f32, j: usize, v: f32| {
            let deep = 1.0 - z;
            let w = s.width * (0.72 - 0.2 * deep);
            let left = s.width * (0.06 + 0.88 * z) - w * z;
            let base = s.height * (0.76 - 0.5 * (1.0 - z));
            Point::new(
                left + w * j as f32 / (studio::POINTS - 1) as f32,
                base - v * s.height * (0.12 + 0.06 * z) * (1.0 + 0.3 * level),
            )
        };
        let at = self.dials[0].at;
        let mut shown = false;
        let draw_now = |f: &mut Frame| {
            let z = at;
            let floor = place(z, 0, 0.0).y;
            let mut pts: Vec<Point> = now.iter().enumerate().map(|(j, v)| place(z, j, *v)).collect();
            let line = line_of(pts.iter().copied());
            let (first, last) = (pts[0].x, pts[pts.len() - 1].x);
            pts.push(Point::new(last, floor));
            pts.push(Point::new(first, floor));
            let mut body = canvas::path::Builder::new();
            pts.iter().enumerate().for_each(|(i, p)| if i == 0 { body.move_to(*p) } else { body.line_to(*p) });
            body.close();
            f.fill(&body.build(), alpha(BLUE(), 0.16));
            f.stroke(&line, round(alpha(BLUE(), 0.22), 9.0));
            f.stroke(&line, round(BLUE(), 3.0));
        };
        for (k, w) in all.iter().enumerate() {
            let z = k as f32 / (n - 1) as f32;
            if !shown && z > at {
                draw_now(f);
                shown = true;
            }
            let near = 1.0 - (z - at).abs();
            let line = line_of(w.iter().enumerate().map(|(j, v)| place(z, j, *v)));
            f.stroke(&line, round(alpha(mix(VIOLET(), BLUE(), z), 0.22 + 0.4 * near * near), 1.6));
        }
        if !shown {
            draw_now(f);
        }
        // how many voices: echoes of it, spread apart
        let thick = self.dials[2].at;
        if thick > 0.0 {
            for k in 1..=3 {
                for side in [-1.0, 1.0] {
                    let dx = side * k as f32 * thick * 9.0;
                    let line = line_of(now.iter().enumerate().map(|(j, v)| place(at, j, *v) + Vector::new(dx, 0.0)));
                    f.stroke(&line, round(alpha(AMBER(), 0.3 / k as f32), 1.3));
                }
            }
        }
        // the note below, a slow swell under it all
        let deep = self.dials[3].at;
        if deep > 0.0 {
            let y = s.height * 0.9;
            let line = line_of((0..=80).map(|j| {
                let x = j as f32 / 80.0;
                Point::new(s.width * (0.1 + 0.8 * x), y - (TAU * x).sin() * deep * s.height * 0.07)
            }));
            f.stroke(&line, round(alpha(ROSE(), 0.25 + 0.6 * deep), 3.0));
        }
    }

    fn draw_light(&self, f: &mut Frame, s: Size) {
        let top = Point::new(s.width / 2.0, s.height * 0.2);
        let r = s.height * 0.1;
        let floor = s.height * 0.92;
        let level = self.level();
        // it comes in from above, white
        f.stroke(&Path::line(Point::new(top.x, 0.0), top), round(alpha(TEXT(), 0.1 + 0.3 * level), 14.0));
        f.stroke(&Path::line(Point::new(top.x, 0.0), top), round(alpha(TEXT(), 0.85), 3.0));
        // and leaves in colours, each as bright as it's let through
        let n = 56;
        for k in 0..n {
            let x = k as f32 / (n - 1) as f32;
            let hz = 20.0 * 1000f32.powf(x);
            let through = studio::light(&self.inst, self.pad, hz);
            let live = self.spectrum.get((x * 95.0) as usize).map_or(0.0, |d| ((d + 72.0) / 66.0).clamp(0.0, 1.0));
            let c = rainbow(x);
            let at = s.width * (0.06 + 0.88 * x);
            let ray = 1.0 - (1.0 - through.min(1.0)) * 0.72;
            let from = top + Vector::new((x - 0.5) * r * 1.2, r * 0.5);
            let end = Point::new(from.x + (at - from.x) * ray, from.y + (floor - from.y) * ray);
            f.stroke(
                &Path::line(from, end),
                round(alpha(c, 0.05 + 0.34 * through.min(1.3) + 0.3 * live * through.min(1.0)), 2.0 + 3.0 * live),
            );
            // what's there now, standing on the floor
            if live > 0.02 {
                let h = live * s.height * 0.3;
                f.fill_rectangle(
                    Point::new(at - s.width * 0.005, floor - h),
                    Size::new(s.width * 0.01, h),
                    alpha(c, 0.55),
                );
            }
        }
        // rougher glass, the more grit there is
        let grit = if self.inst.label().starts_with("Mine") || matches!(self.inst, Instrument::Sampler { .. }) {
            0.0
        } else {
            self.dials[2].at
        };
        let glass = Path::new(|b| {
            let corners = [(-PI / 2.0), (PI / 6.0), (5.0 * PI / 6.0)]
                .map(|a: f32| top + Vector::new(a.cos() * r * 1.25, a.sin() * r * 1.25 + r * 0.2));
            for (i, p) in corners.iter().enumerate() {
                let q = corners[(i + 1) % 3];
                if i == 0 {
                    b.move_to(*p);
                }
                for j in 1..=12 {
                    let t = j as f32 / 12.0;
                    let rough = if j == 12 { 0.0 } else { grit * 7.0 * if j % 2 == 0 { 1.0 } else { -1.0 } };
                    b.line_to(Point::new(p.x + (q.x - p.x) * t + rough, p.y + (q.y - p.y) * t + rough));
                }
            }
            b.close();
        });
        f.fill(&glass, mix(PANEL(), VIOLET(), 0.25));
        f.stroke(&glass, round(VIOLET(), 2.5));
        // where it's cut, to take hold of; notes push it open
        let h = self.beam(s);
        let pluck = if matches!(self.inst, Instrument::Kit { .. }) { 0.0 } else { self.dials[3].at };
        for (_, age, _) in &self.notes {
            let open = (-age * 5.0).exp() * pluck;
            if open > 0.02 && matches!(self.inst, Instrument::Prism { .. }) {
                f.fill(
                    &Path::circle(Point::new((h.x + open * s.width * 0.3).min(s.width * 0.94), h.y), 5.0),
                    alpha(ROSE(), open),
                );
            }
        }
        f.stroke(&Path::line(Point::new(h.x, floor), h), round(alpha(TEXT(), 0.35), 1.5));
        glow(f, h, 9.0, TEXT());
        words(f, "low", Point::new(s.width * 0.06, floor + 4.0), DIM(), false);
        words(f, "high", Point::new(s.width * 0.94, floor + 4.0), DIM(), true);
    }

    fn draw_shape(&self, f: &mut Frame, s: Size) {
        let h = self.hill(s);
        let bend = |p: Point, q: Point| {
            (0..=24).map(move |i| {
                let t = i as f32 / 24.0;
                Point::new(p.x + (q.x - p.x) * t, p.y + (q.y - p.y) * (1.0 - (1.0 - t).powi(3)))
            })
        };
        let line = || [h[0], h[1]].into_iter().chain(bend(h[1], h[2])).chain(bend(h[3], h[4]));
        let hill = Path::new(|b| {
            line().enumerate().for_each(|(i, p)| if i == 0 { b.move_to(p) } else { b.line_to(p) });
            b.close();
        });
        // hills behind hills, as each note's falls away
        for k in (1..=3).rev() {
            f.with_save(|f| {
                f.translate(Vector::new(k as f32 * s.width * 0.02, -(k as f32) * s.height * 0.025));
                f.fill(&hill, alpha(mix(BLUE(), VIOLET(), k as f32 / 3.0), 0.07));
            });
        }
        f.fill(&hill, alpha(BLUE(), 0.16));
        let ground = Path::line(Point::new(s.width * 0.02, h[0].y), Point::new(s.width * 0.98, h[0].y));
        f.stroke(&ground, round(alpha(DIM(), 0.4), 1.5));
        let seg = |f: &mut Frame, p: Path, c: Color| f.stroke(&p, round(c, 3.5));
        seg(f, Path::line(h[0], h[1]), dial_color(0));
        seg(f, line_of(bend(h[1], h[2])), dial_color(1));
        seg(f, Path::line(h[2], h[3]), dial_color(2));
        seg(f, line_of(bend(h[3], h[4])), dial_color(3));
        for (p, c) in [(h[1], dial_color(0)), (h[2], dial_color(2)), (h[4], dial_color(3))] {
            f.fill(&Path::circle(p, 8.0), BG());
            f.stroke(&Path::circle(p, 8.0), round(c, 3.0));
        }
        // a ball for every note, rolling over it
        for (key, age, held) in &self.notes {
            if let Some(p) = self.on_hill(&h, *age, *held) {
                let c = rainbow((*key as f32 - 30.0) / 50.0);
                glow(f, p - Vector::new(0.0, 10.0), 9.0, c);
            }
        }
        words(f, "key down", Point::new(h[0].x, h[0].y + 6.0), DIM(), false);
        words(f, "key up", Point::new(h[3].x, h[0].y + 6.0), DIM(), false);
    }

    fn draw_motion(&self, f: &mut Frame, s: Size) {
        let (pivot, long, far) = self.arm(s);
        let tip = |a: f32| pivot + Vector::new(a.sin() * long, a.cos() * long);
        // how far it goes
        let arc = line_of((0..=40).map(|i| tip(far * (i as f32 / 20.0 - 1.0))));
        f.stroke(&arc, round(alpha(MINT(), 0.22), 10.0));
        for k in -4..=4 {
            let a = 1.1 * k as f32 / 4.0;
            let (p, q) = (
                pivot + Vector::new(a.sin(), a.cos()) * (s.height * 0.85),
                pivot + Vector::new(a.sin(), a.cos()) * (s.height * 0.88),
            );
            f.stroke(&Path::line(p, q), round(alpha(DIM(), 0.4), 2.0));
        }
        // where it's just been
        for k in (1..=10).rev() {
            let a = far * self.wave_at(self.swing - k as f32 * 0.018);
            f.fill(&Path::circle(tip(a), 15.0 * (1.0 - k as f32 / 13.0)), alpha(BLUE(), 0.07));
        }
        let a = far * self.wave_at(self.swing);
        f.stroke(
            &Path::line(pivot, pivot + Vector::new(a.sin(), a.cos()) * (s.height * 0.8)),
            round(alpha(TEXT(), 0.7), 3.0),
        );
        f.fill(&Path::circle(pivot, 6.0), DIM());
        glow(f, tip(a), 15.0, BLUE());
        // and what that does over time, trailing off to either side
        for side in [-1.0f32, 1.0] {
            let line = line_of((0..=90).map(|i| {
                let t = i as f32 / 90.0;
                let y = self.wave_at(self.swing - t * 2.0) * self.dials[1].at * s.height * 0.16;
                Point::new(s.width * (0.5 + side * (0.28 + 0.2 * t)), s.height * 0.5 - y)
            }));
            f.stroke(&line, round(alpha(MINT(), 0.5), 2.5));
        }
    }

    fn draw_space(&self, f: &mut Frame, s: Size) {
        let [echo, room, time, swirl] = [0, 1, 2, 3].map(|i| self.dials[i].at);
        let c = Point::new(s.width / 2.0, s.height * 0.5);
        // a room seen down its length: the more room, the further its end wall
        let (w, h) = (s.width * 0.46, s.height * 0.47);
        let end = 0.8 - 0.62 * room;
        let wall = |k: f32| Path::rectangle(c - Vector::new(w * k, h * k), Size::new(2.0 * w * k, 2.0 * h * k));
        let n = 3 + (room * 7.0) as i32;
        for i in 0..=n {
            // evenly spaced away from us
            let deep = i as f32 / n as f32;
            let k = 1.0 / (1.0 + deep * (1.0 / end - 1.0));
            f.stroke(&wall(k), round(alpha(MINT(), 0.42 - 0.3 * deep), 1.6));
        }
        for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            let from = c + Vector::new(w * x, h * y);
            f.stroke(&Path::line(from, c + Vector::new(w * x, h * y) * end), round(alpha(MINT(), 0.3), 1.6));
        }
        f.fill(&wall(end), alpha(MINT(), 0.05));
        // each note is a ring let go in it, and comes back fainter
        let gap = 0.1 + 0.5 * time;
        let ring = |f: &mut Frame, age: f32, strong: f32, color: Color| {
            let r = age * s.height * 0.55;
            let a = strong * (1.0 - age / 1.2).max(0.0);
            if a < 0.01 {
                return;
            }
            let p = Path::new(|b| {
                for i in 0..=60 {
                    let t = TAU * i as f32 / 60.0;
                    let wobble = 1.0 + swirl * 0.16 * (t * 5.0 + self.time * 3.0).sin();
                    let p = c + Vector::new(t.cos(), t.sin() * 0.8) * (r * wobble);
                    if i == 0 { b.move_to(p) } else { b.line_to(p) }
                }
            });
            f.stroke(&p, round(alpha(color, a), 2.0 + 4.0 * a));
        };
        let idle = [(60u8, self.time % 3.0, 0.1)];
        let notes = if self.notes.is_empty() { &idle[..] } else { &self.notes[..] };
        for (_, age, _) in notes {
            for k in 0..6 {
                let t = age - k as f32 * gap;
                if t > 0.0 {
                    let strong = if k == 0 { 0.7 } else { echo * 0.9f32.powi(k) * 0.9 };
                    ring(f, t, strong, if k == 0 { TEXT() } else { mix(BLUE(), ROSE(), swirl * 0.8) });
                }
            }
        }
        glow(f, c, 7.0 + 8.0 * self.level(), TEXT());
    }

    fn draw_blend(&self, f: &mut Frame, s: Size) {
        let place = |x: f32, y: f32| Point::new(s.width * (0.06 + 0.88 * x), s.height * (0.06 + 0.88 * y));
        let share = |x: f32, y: f32| {
            let w = studio::shares((x, y));
            let sum = |g: fn(Color) -> f32| (0..4).map(|i| w[i] * g(dial_color(i))).sum::<f32>();
            Color::from_rgb(sum(|c| c.r), sum(|c| c.g), sum(|c| c.b))
        };
        let level = self.level();
        let (cols, rows) = (46, 18);
        for i in 0..=cols {
            for j in 0..=rows {
                let (x, y) = (i as f32 / cols as f32, j as f32 / rows as f32);
                let p = place(x, y);
                let d = p - place(self.light.0, self.light.1);
                let far = d.x.hypot(d.y) / s.height;
                // what's heard spreads out from the light
                let k = ((far * 700.0) as usize).min(self.sound.len().saturating_sub(1));
                let live = self.sound.get(k).map_or(0.0, |v| v.abs()) * (1.0 - far).max(0.0);
                let near = (1.0 - far * 1.7).max(0.0);
                f.fill(&Path::circle(p, 1.6 + 4.5 * near * near + 9.0 * live), alpha(share(x, y), 0.3 + 0.6 * near));
            }
        }
        let w = studio::shares(self.light);
        let p = place(self.light.0, self.light.1);
        for (i, w) in w.iter().enumerate() {
            let c = place((i % 2) as f32, (i / 2) as f32);
            f.stroke(&Path::line(p, c), round(alpha(dial_color(i), 0.15 + 0.7 * w), 1.0 + 7.0 * w));
        }
        glow(f, p, 15.0 + 8.0 * level, TEXT());
        f.fill(&Path::circle(p, 9.0), share(self.light.0, self.light.1));
    }

    fn draw_tape(&self, f: &mut Frame, s: Size) {
        let all: Vec<f32> = self.lines.iter().flatten().copied().collect();
        if all.is_empty() {
            words(f, "Its recording couldn't be found", Point::new(s.width * 0.06, s.height * 0.5), DIM(), false);
            return;
        }
        let (mid, high) = (s.height * 0.5, s.height * 0.36);
        let start = self.dials[0].at;
        let x = |t: f32| s.width * (0.06 + 0.88 * t);
        let w = s.width * 0.88 / all.len() as f32;
        for (i, v) in all.iter().enumerate() {
            let t = i as f32 / all.len() as f32;
            let c = if t < start { alpha(DIM(), 0.3) } else { mix(BLUE(), VIOLET(), t) };
            let h = (v * high).max(1.0);
            f.fill_rectangle(Point::new(x(t), mid - h), Size::new((w * 0.7).max(1.0), h * 2.0), c);
        }
        // where each note is in it
        let secs = match &self.inst {
            Instrument::Sampler { sample: Some(r), .. } => {
                crate::mine::recording(&r.path, 48000.0).map_or(2.0, |a| a.frames as f32 / 48000.0)
            }
            _ => 2.0,
        };
        let root = match &self.inst {
            Instrument::Sampler { sample: Some(r), .. } => r.note,
            _ => 57.0,
        };
        for (key, age, held) in &self.notes {
            let t = start + age.min(held + 0.2) * 2f32.powf((*key as f32 - root) / 12.0) / secs;
            if t < 1.0 && *age < held + 0.2 {
                f.stroke(&Path::line(Point::new(x(t), mid - high), Point::new(x(t), mid + high)), round(AMBER(), 2.0));
            }
        }
        let h = x(start);
        f.stroke(&Path::line(Point::new(h, mid - high * 1.15), Point::new(h, mid + high * 1.15)), round(TEXT(), 2.5));
        glow(f, Point::new(h, mid - high * 1.15), 8.0, TEXT());
        words(f, "starts here", Point::new(h + 14.0, mid - high * 1.15 - 8.0), TEXT(), false);
    }

    fn draw_hit(&self, f: &mut Frame, s: Size) {
        let [pitch, ring, body, snap] = [0, 1, 2, 3].map(|i| self.dials[i].at);
        let key = crate::instrument::kit_pads().get(self.pad).map_or(36, |p| p.0);
        let age = self.notes.iter().filter(|n| n.0 == key).map(|n| n.1).fold(9.0, f32::min);
        // a lower drum is a bigger one
        let r = (s.height * (0.46 - 0.24 * pitch)).min(s.width * 0.4);
        let c = Point::new(s.width / 2.0, s.height * 0.42);
        let lasts = 0.08 + ring * 1.4;
        let shake = (-age / lasts * 2.5).exp();
        let oval = |r: f32, dy: f32| {
            line_of((0..=72).map(move |i| {
                let t = TAU * i as f32 / 72.0;
                c + Vector::new(t.cos() * r * 1.5, t.sin() * r * 0.62 + dy)
            }))
        };
        // its shell
        let deep = s.height * (0.1 + 0.26 * body);
        let shell = Path::new(|b| {
            for i in 0..=36 {
                let t = PI * i as f32 / 36.0;
                let p = c + Vector::new(t.cos() * r * 1.5, t.sin() * r * 0.62);
                if i == 0 { b.move_to(p) } else { b.line_to(p) }
            }
            for i in (0..=36).rev() {
                let t = PI * i as f32 / 36.0;
                b.line_to(c + Vector::new(t.cos() * r * 1.4, t.sin() * r * 0.62 + deep));
            }
            b.close();
        });
        f.fill(&shell, mix(PANEL(), AMBER(), 0.22 + 0.2 * body));
        f.stroke(&shell, round(alpha(AMBER(), 0.7), 2.0));
        f.fill(&oval(r, 0.0), mix(PANEL(), BLUE(), 0.2 + 0.25 * shake));
        f.stroke(&oval(r, 0.0), round(BLUE(), 3.5));
        // the skin, in rings that ripple when it's hit; the more it rings, the more of them
        let n = 2 + (ring * 6.0) as i32;
        for k in 1..=n {
            let q = k as f32 / (n + 1) as f32;
            let dy = shake * s.height * 0.09 * (q * PI * 2.0 - age * 40.0).cos() * (1.0 - q);
            f.stroke(&oval(r * q, dy), round(alpha(MINT(), 0.25 + 0.5 * shake), 1.6 + 1.6 * shake));
        }
        // the stick's snap
        for k in 0..12 {
            let t = TAU * k as f32 / 12.0 + 0.2;
            let near = r * (0.12 + 0.5 * (1.0 - shake));
            let far = near + snap * r * (0.12 + 0.35 * shake);
            let at = |q: f32| c + Vector::new(t.cos() * q * 1.5, t.sin() * q * 0.62);
            if snap > 0.02 {
                f.stroke(&Path::line(at(near), at(far)), round(alpha(ROSE(), 0.2 + 0.8 * shake), 2.5));
            }
        }
        let name = crate::instrument::kit_pads().get(self.pad).map_or("", |p| p.1.as_str());
        f.fill_text(Text {
            content: name.into(),
            position: Point::new(c.x, s.height * 0.9),
            color: TEXT(),
            size: 18.0.into(),
            font: SANS,
            align_x: alignment::Horizontal::Center.into(),
            ..Text::default()
        });
    }
}

fn words(f: &mut Frame, s: &str, at: Point, color: Color, right: bool) {
    f.fill_text(Text {
        content: s.into(),
        position: at,
        color,
        size: 11.0.into(),
        font: SANS,
        align_x: if right { alignment::Horizontal::Right } else { alignment::Horizontal::Left }.into(),
        ..Text::default()
    });
}

impl canvas::Program<Message> for Picture {
    /// what's been taken hold of
    type State = Option<usize>;

    fn update(
        &self,
        held: &mut Option<usize>,
        event: &Event,
        bounds: Rectangle,
        cursor: Cursor,
    ) -> Option<Action<Message>> {
        let s = bounds.size();
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(Button::Left)) => {
                let p = cursor.position_in(bounds)?;
                let part = if self.page == Page::Shape {
                    let h = self.hill(s);
                    let far = |q: Point| (p - q).x.hypot((p - q).y);
                    [h[1], h[2], h[4]].iter().enumerate().min_by(|a, b| far(*a.1).total_cmp(&far(*b.1)))?.0
                } else {
                    0
                };
                *held = Some(part);
                Some(Action::publish(self.drag(p, s, part)).and_capture())
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                let part = (*held)?;
                let p = Point::new(position.x - bounds.x, position.y - bounds.y);
                Some(Action::publish(self.drag(p, s, part)).and_capture())
            }
            Event::Mouse(mouse::Event::ButtonReleased(Button::Left)) => {
                held.take()?;
                Some(Action::publish(Message::Released))
            }
            _ => None,
        }
    }

    fn draw(&self, _: &Option<usize>, r: &Renderer, _: &Theme, bounds: Rectangle, _: Cursor) -> Vec<Geometry> {
        let mut f = Frame::new(r, bounds.size());
        let s = bounds.size();
        f.fill(&Path::rounded_rectangle(Point::ORIGIN, s, 14.0.into()), PANEL());
        match self.page {
            Page::Wave => self.draw_wave(&mut f, s),
            Page::Light => self.draw_light(&mut f, s),
            Page::Shape => self.draw_shape(&mut f, s),
            Page::Motion => self.draw_motion(&mut f, s),
            Page::Space => self.draw_space(&mut f, s),
            Page::Blend => self.draw_blend(&mut f, s),
            Page::Tape => self.draw_tape(&mut f, s),
            Page::Hit => self.draw_hit(&mut f, s),
        }
        vec![f.into_geometry()]
    }

    fn mouse_interaction(&self, held: &Option<usize>, bounds: Rectangle, cursor: Cursor) -> Interaction {
        if held.is_some() {
            Interaction::Grabbing
        } else if cursor.is_over(bounds) {
            Interaction::Grab
        } else {
            Interaction::default()
        }
    }
}
