// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The Studio: a place to make sounds. A sound is a few pages, each with one living picture and
//! four dials. The picture is the sound (its real wave, its filter, its shape in time), moves
//! with what's played, and can be dragged; the dials turn the same things. A tune can play over
//! and over, so everything's heard as it's turned. What the dials do is studio.rs's; the
//! pictures are in pictures.rs, and how it all looks in neon.rs.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use iced::widget::{Space, column, container, row, text};
use iced::{Alignment, Color, Element, Fill};

use super::chain::{Chain, EffectDo};
use super::neon::*;
use super::panel::pick_sound;
use super::pictures::{Lines, Picture};
use super::say::{button, pick_list};
use super::shaping::{ShapeDo, Sheet};
use super::style::{LIGHT, SANS, fill};
use super::waves::{Editor, WaveDo};
use super::{App, Message};
use crate::audio::Command;
use crate::model::{Instrument, Kind, Note, Track};
use crate::selfplay::{MOODS, Player, ROWS, TOYS, Toy};
use crate::studio::{self, Dial, Looped, Page, Tune, effects, mover, osc, recorded, shapes};
use crate::tape::{LAYERS, Layer, Tape};
use crate::waveform::{self, Change, Table};

/// As wide as a window has to be for all that a wave can be to go on one line.
const WIDE: f32 = 1440.0;
/// How many ways of going there and back there are: in a small window they're a list.
const LISTED: usize = 5;

/// A blend being made: the sounds in its corners, and where the light is.
#[derive(Clone, Debug)]
pub struct Blend {
    pub track: u64,
    pub names: [String; 4],
    pub corners: [Instrument; 4],
    pub at: (f32, f32),
}

/// A sample being taken with the microphone.
struct Taking {
    /// None while the microphone's opening.
    onto: Option<std::sync::Arc<Layer>>,
    began: Instant,
    /// Tapped rather than held: it goes on till it's tapped again.
    tapped: bool,
    /// The button's still down.
    down: bool,
}

/// The tape, and how its machine's set.
pub struct Machine {
    pub tape: Tape,
    pub going: bool,
    /// As the dial has it; the tape's own is this, or stopped, or spun by hand.
    speed: f32,
    back: bool,
    bars: u32,
    /// Spun by hand, and when it last was.
    spin: Option<(f32, Instant)>,
    /// Ticks since the layer being recorded was full.
    full: u8,
}

impl Default for Machine {
    fn default() -> Self {
        Machine { tape: Tape::new(1), going: false, speed: 1.0, back: false, bars: 2, spin: None, full: 0 }
    }
}

pub struct Studio {
    pub page: Page,
    /// The wavetable's open to edit, and drawn on in straight lines.
    editing: bool,
    straight: bool,
    /// Which of the sound's waves is being worked on (0: A).
    pub(super) osc: usize,
    /// Which filter's being worked on, and which effect (by its place, from 1).
    pub(super) filter: usize,
    pub effect: usize,
    /// Which of the page's dials has what moves it shown.
    pub(super) moves: usize,
    /// The way it moves is open to draw on, in so many steps (0: smoothly).
    drawing: bool,
    steps: usize,
    /// What the wave's to be made into, once there's a recording to make it from.
    pub(super) wants: recorded::From,
    /// Which of the instrument's recordings is chosen.
    pub zone: usize,
    /// What the last surprise came from.
    seed: u32,
    /// The drum being worked on.
    pub pad: usize,
    pub blend: Option<Blend>,
    pub tune: Option<Looped>,
    pub player: Player,
    /// The lowest note the Player plays, if a key's been pressed to say.
    lowest: Option<u8>,
    pub machine: Machine,
    taking: Option<Taking>,
    /// When the tune last started, as near as the window knows.
    began: Instant,
    /// Notes sounding or just gone: key, when it went down, when it came up.
    notes: Vec<(u8, Instant, Option<Instant>)>,
    /// How far round Motion's swing is.
    swing: f32,
    last: Instant,
    /// The picture's lines, and what they were drawn from.
    lines: RefCell<(String, [Option<Table>; 6], Lines)>,
    /// Whether the panel and the keys were showing before.
    before: Option<(bool, bool)>,
}

impl Default for Studio {
    fn default() -> Self {
        Studio {
            page: Page::Wave,
            editing: false,
            straight: false,
            osc: 0,
            wants: recorded::From::Table,
            filter: 0,
            effect: 1,
            moves: 0,
            drawing: false,
            steps: 0,
            zone: 0,
            seed: 1,
            pad: 0,
            blend: None,
            tune: None,
            player: Player::default(),
            lowest: None,
            machine: Machine::default(),
            taking: None,
            began: Instant::now(),
            notes: Vec::new(),
            swing: 0.0,
            last: Instant::now(),
            lines: RefCell::default(),
            before: None,
        }
    }
}

/// The sound a track has as it came, if it's one of Prismo's and has been changed since.
pub(super) fn as_it_came(t: &Track) -> Option<String> {
    let known = match &t.instrument {
        Instrument::Prism { patch, .. } => patch.is_some(),
        Instrument::Own { sound, .. } => sound.is_some(),
        Instrument::Model { .. } => true,
        Instrument::Kit { .. } => true,
        Instrument::Sampler { sample, .. } => sample.is_none(),
        _ => false,
    };
    let label = t.instrument.label();
    if !known || t.mine.is_some() {
        return None;
    }
    let was = super::instrument_from(&label)?;
    (was != t.instrument).then_some(label)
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
        self.stop_taking();
        self.studio.machine.going = false;
        self.studio.machine.tape.onto = None;
        self.send(Command::Tape(None));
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
        if p != self.studio.page {
            (self.studio.moves, self.studio.drawing) = (0, false);
        }
        self.studio.page = p;
        if self.page() == Some(Page::Blend) {
            self.start_blend();
        }
        // It's called the Player: it plays.
        if self.page() == Some(Page::Player) && !self.playing {
            self.set_tune(Some(Tune::Player));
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
        if page == Page::Player {
            turns.iter().for_each(|(i, x)| self.studio.player.turn(*i, *x));
            return self.player_changed();
        }
        if page == Page::Tape {
            let m = &mut self.studio.machine;
            for (i, x) in turns {
                match i {
                    0 => m.speed = tape_speed(x),
                    1 => m.tape.wobble = x.clamp(0.0, 1.0),
                    2 => m.tape.warmth = x.clamp(0.0, 1.0),
                    _ => m.tape.loudness = x.clamp(0.0, 1.0),
                }
            }
            return self.send_tape();
        }
        let Some(t) = self.bench() else { return };
        if page == Page::Space && !matches!(t.instrument, Instrument::Prism { .. }) {
            return self.turn_track_space(id, turns);
        }
        if page == Page::Recording && !studio::chops(&t.instrument).is_empty() && turns.iter().any(|t| t.0 == 0) {
            let n = 1 + (turns[0].1 * (crate::mine::PIECES - 1) as f32).round() as usize;
            if n != studio::chops(&t.instrument).len() {
                self.chop(Some(n), true);
            }
            return;
        }
        if page == Page::Blend {
            let Some(b) = &self.studio.blend else { return };
            let at = turns.iter().fold(b.at, |at, (i, x)| studio::toward(at, *i, *x));
            return self.blend_at(at);
        }
        for (i, x) in turns {
            let Some(t) = self.bench() else { return };
            if (mover::FIRST..studio::waves::LOUD).contains(&i) {
                let Some(to) = self.moving_to() else { return };
                for (p, v) in mover::turn(&t.instrument, to, i - mover::FIRST, x) {
                    let _ = self.update(Message::InstParam(id, p, v));
                }
                continue;
            }
            for (p, v) in studio::turn(&t.instrument, page, self.part(page), i, x) {
                let _ = self.update(Message::InstParam(id, p, v));
            }
        }
        self.hear_turning();
    }

    /// Space for what has no effects of its own: the track's, put on when they're asked for.
    fn turn_track_space(&mut self, id: u64, turns: Vec<(usize, f32)>) {
        self.gesture(|s| {
            for (i, x) in turns {
                let Some((kind, which)) = studio::TRACK_SPACE.get(i) else { continue };
                let had = s.track(id).and_then(|t| t.devices.iter().find(|d| d.kind == *kind)).map(|d| d.id);
                if had.is_none() && x < 0.005 {
                    continue;
                }
                let Some(d) = had.or_else(|| s.add_device(id, kind)) else { continue };
                if let Some(d) = s.device_mut(d) {
                    d.on = true;
                    if let Some(v) = d.params.get_mut(*which) {
                        *v = studio::track_space_value(i, x);
                    }
                }
            }
        });
        self.hear_turning();
    }

    /// Chop a recording into a piece a key (None: as many as it seems to have), or put it
    /// back together. `turning`: part of a dial's turn, so one step to undo with the rest.
    fn chop(&mut self, n: Option<usize>, turning: bool) {
        let Some(t) = self.bench() else { return };
        let (id, rate) = (t.id, self.rate);
        let Instrument::Sampler { sample: Some(r), .. } = &t.instrument else { return };
        let cuts = match crate::mine::recording(&r.path, rate as f32) {
            Ok(a) => crate::mine::chop(&a.data, rate, n),
            Err(e) => {
                self.status = format!("Couldn't read the recording: {e}");
                return;
            }
        };
        self.set_chops(id, cuts, turning);
    }

    fn set_chops(&mut self, id: u64, cuts: Vec<f32>, turning: bool) {
        let put = |s: &mut crate::model::Set| {
            if let Some(Instrument::Sampler { sample: Some(r), values, .. }) =
                s.track_mut(id).map(|t| &mut t.instrument)
            {
                r.chops = cuts;
                // Each piece has a start of its own.
                values.retain(|v| v.0 != "start");
            }
        };
        if turning {
            self.gesture(put)
        } else {
            self.edit(put)
        }
        // A tune that suits what it is now.
        if let Some(l) = self.studio.tune {
            self.set_tune(Some(l.tune));
        }
        self.hear_turning();
    }

    pub(super) fn studio_chop(&mut self, on: bool) {
        if on {
            self.chop(None, false);
            let n = self.bench().map_or(0, |t| studio::chops(&t.instrument).len());
            self.status = format!("{n} pieces, a piece a key. Click one to hear it");
        } else if let Some(id) = self.bench().map(|t| t.id) {
            self.set_chops(id, vec![], false);
        }
    }

    /// Hear one of the pieces.
    pub(super) fn studio_piece(&mut self, i: usize) {
        if let Some(id) = self.bench().map(|t| t.id) {
            self.sound_note(id, crate::mine::FIRST + i.min(crate::mine::PIECES - 1) as u8);
        }
    }

    /// The table that's played: one that's been picked or made, or the synth's own.
    fn table(&self) -> Option<Table> {
        let (i, o) = (&self.bench()?.instrument, self.osc());
        let own = || matches!(i, Instrument::Prism { .. }).then(|| studio::own_table(i, o));
        i.table(o).cloned().or_else(own)
    }

    /// The wave being worked on: the one that was chosen, if the sound has it.
    fn osc(&self) -> usize {
        let o = self.studio.osc;
        if self.bench().is_some_and(|t| studio::waves::there(&t.instrument, o)) { o } else { 0 }
    }

    /// What a page's dials are for, where it has several: which wave, or which drum.
    fn part(&self, page: Page) -> usize {
        let Some(i) = self.bench().map(|t| &t.instrument) else { return 0 };
        match (page, i) {
            (Page::Wave, _) => self.osc(),
            (Page::Light, Instrument::Prism { .. }) => self.studio.filter.min(usize::from(studio::two_filters(i))),
            (Page::Effects, _) => {
                let (all, n) = (effects::chain(i), self.studio.effect);
                if all.contains(&n) { n } else { all.first().copied().unwrap_or(1) }
            }
            _ => self.studio.pad,
        }
    }

    pub(super) fn studio_filter(&mut self, what: FilterDo) {
        let Some(i) = self.bench().map(|t| t.instrument.clone()) else { return };
        match what {
            FilterDo::Of(n) => self.studio.filter = n,
            FilterDo::Another => {
                self.studio_set(studio::add_filter(&i));
                self.studio.filter = 1;
            }
            FilterDo::TakeOut => {
                self.studio_set(vec![(studio::filter(1, "type"), 0.0)]);
                self.studio.filter = 0;
            }
            FilterDo::Beside(on) => self.studio_set(vec![("route".into(), f32::from(u8::from(on)))]),
        }
    }

    pub(super) fn studio_effect(&mut self, what: EffectDo) {
        let Some(i) = self.bench().map(|t| t.instrument.clone()) else { return };
        let (all, n) = (effects::chain(&i), self.part(Page::Effects));
        let at = all.iter().position(|x| *x == n);
        // Another place among them for one that's there (None: out).
        let order = |from: usize, to: Option<usize>| {
            let mut all = all.clone();
            let x = all.remove(from);
            if let Some(to) = to {
                all.insert(to.min(all.len()), x);
            }
            all
        };
        match (what, at) {
            (EffectDo::Of(n), _) => {
                (self.studio.effect, self.studio.moves, self.studio.drawing) = (n, 0, false);
            }
            (EffectDo::Add(kind), _) => {
                let Some((n, v)) = effects::add(&i, kind) else { return };
                self.arrange_effects(&all, v);
                (self.studio.effect, self.studio.moves, self.studio.drawing) = (n, 0, false);
            }
            (EffectDo::On(x), Some(_)) => self.studio_set(vec![(format!("fx{n}_place"), x)]),
            (EffectDo::TakeOut, Some(at)) => {
                self.arrange_effects(&order(at, None), vec![]);
                (self.studio.effect, self.studio.moves, self.studio.drawing) = (at.max(1), 0, false);
            }
            (EffectDo::Earlier, Some(at)) if at > 0 => self.put_effect(&order(at, Some(at - 1)), n),
            (EffectDo::Later, Some(at)) if at + 1 < all.len() => self.put_effect(&order(at, Some(at + 1)), n),
            (EffectDo::Put(from, to), _) => {
                let Some(from) = all.iter().position(|x| *x == from) else { return };
                self.put_effect(&order(from, Some(to)), all[from]);
            }
            _ => {}
        }
    }

    fn put_effect(&mut self, order: &[usize], n: usize) {
        self.arrange_effects(order, vec![]);
        self.studio.effect = order.iter().position(|x| *x == n).map_or(1, |k| k + 1);
    }

    /// The effects in another order, with whatever's drawn for them in the song.
    fn arrange_effects(&mut self, order: &[usize], and: Vec<(String, f32)>) {
        let Some(id) = self.bench().map(|t| t.id) else { return };
        self.edit(|s| {
            let Some(t) = s.track_mut(id) else { return };
            let v = effects::arranged(&t.instrument, order);
            v.iter().chain(&and).for_each(|(p, v)| t.instrument.set_value(p, *v));
            t.effects_carried(order);
            s.mappings.retain_mut(|m| {
                let crate::model::Target::Instrument { id: control } = &mut m.target else { return true };
                if m.track != id {
                    return true;
                }
                let new = effects::carried(control, order);
                new.is_some_and(|new| {
                    *control = new;
                    true
                })
            });
        });
        self.hear_turning();
    }

    /// Whether the waves are being edited, rather than gone along.
    fn editing(&self) -> bool {
        self.studio.editing
            && self.page() == Some(Page::Wave)
            && self.bench().is_some_and(|t| {
                t.instrument.table(self.osc()).is_some() && !recorded::from(&t.instrument, self.osc()).recorded()
            })
    }

    /// The dial that has what moves it shown: the one that was chosen, if it's there and can be moved.
    fn moving_to(&self) -> Option<mover::To> {
        let (t, page) = (self.bench()?, self.page()?);
        let to = |i| mover::to(&t.instrument, page, self.part(page), i);
        to(self.studio.moves).or_else(|| (0..4).find_map(to))
    }

    /// The LFO whose way of going is being drawn.
    fn shaping(&self) -> Option<usize> {
        let i = &self.bench().filter(|_| self.studio.drawing)?.instrument;
        let l = if self.page()? == Page::Motion { 1 } else { mover::lfo(i, self.moving_to()?)? };
        (studio::at(i, &format!("lfo{l}_shape")) == shapes::DRAWN).then_some(l)
    }

    pub(super) fn studio_shape(&mut self, what: ShapeDo) {
        let Some((id, inst)) = self.bench().map(|t| (t.id, t.instrument.clone())) else { return };
        let mut put = |l: usize, points: &[f32]| {
            let shape = shapes::kept(l, points);
            self.edit(|s| {
                if let Some(t) = s.track_mut(id) {
                    t.instrument.set_shape(shape);
                }
            });
            self.hear_turning();
        };
        match what {
            ShapeDo::Open(l) => {
                (self.studio.drawing, self.studio.editing) = (true, false);
                let v = shapes::drawn(&inst, l);
                if !v.is_empty() {
                    self.studio_set(v);
                }
            }
            ShapeDo::Close => self.studio.drawing = false,
            ShapeDo::Put(l, points) => put(l, &points),
            ShapeDo::Use(l, name) => put(l, &shapes::made(name, &shapes::points(&inst, l))),
            ShapeDo::Steps(n) => self.studio.steps = n,
            ShapeDo::Once(l, on) => self.studio_set(shapes::set_once(l, on)),
        }
    }

    /// Another table (None: the synth's own), with the dial at one of its waves.
    fn set_table(&mut self, table: Option<Table>, on: Option<usize>) {
        let Some(id) = self.bench().map(|t| t.id) else { return };
        let o = self.osc();
        self.edit(|s| {
            let Some(t) = s.track_mut(id) else { return };
            let place = table.as_ref().zip(on).map(|(t, i)| t.place(i));
            t.instrument.set_table(o, table);
            // It played a recording before, say.
            let back = recorded::make(&t.instrument, o, recorded::From::Table);
            back.iter().for_each(|(id, x)| t.instrument.set_value(id, *x));
            if let Some(x) = place {
                t.instrument.set_value(&osc(o, "position"), x);
            }
        });
        self.hear_turning();
    }

    pub(super) fn studio_wave(&mut self, what: WaveDo) {
        let Some(table) = self.table() else { return };
        let position = osc(self.osc(), "position");
        let at = self.bench().map_or(0.0, |t| studio::at(&t.instrument, &position));
        let (i, n) = (table.nearest(at), table.waves.len());
        // The wave that's chosen, changed.
        let put = |i: usize, w: Vec<f32>| {
            table.with(|v| {
                if let Some(x) = v.get_mut(i) {
                    *x = w
                }
            })
        };
        match what {
            WaveDo::Edit(on) => {
                self.studio.editing = on;
                let own = self.bench().is_some_and(|t| t.instrument.table(self.osc()).is_none());
                if on && own {
                    self.set_table(Some(table), Some(i));
                }
            }
            WaveDo::Of(o) => {
                self.studio.osc = o;
                self.studio.drawing = false;
                self.studio.editing = false;
            }
            WaveDo::Another => {
                let Some((o, v)) = self.bench().and_then(|t| studio::waves::add(&t.instrument)) else { return };
                self.studio_set(v);
                self.studio.osc = o;
                self.studio.editing = false;
            }
            WaveDo::TakeOut => {
                let o = self.osc();
                let Some(v) = self.bench().filter(|_| o > 0).map(|t| studio::waves::take_out(&t.instrument, o)) else {
                    return;
                };
                self.studio_set(v);
                self.studio.osc = 0;
                self.studio.editing = false;
            }
            WaveDo::Table(name) => {
                self.studio.editing = false;
                self.set_table(name.and_then(waveform::made), None);
            }
            WaveDo::Morph(name) => {
                let (o, Some((id, i))) = (self.osc(), self.bench().map(|t| (t.id, t.instrument.clone()))) else {
                    return;
                };
                let theirs = |n: &str| (0..3).find(|x| wave_s(*x) == n).and_then(|x| i.table(x).cloned());
                let table = name.and_then(|n| waveform::made(&n).or_else(|| theirs(&n)));
                let start = table.is_some() && studio::at(&i, &osc(o, "morph")) == 0.0;
                self.edit(|s| {
                    let Some(t) = s.track_mut(id) else { return };
                    if start {
                        t.instrument.set_value(&osc(o, "morph"), 0.5);
                    }
                    t.instrument.set_morph(o, table);
                });
                self.studio.moves = 0;
                self.hear_turning();
            }
            WaveDo::Select(k) => {
                if let Some(id) = self.bench().map(|t| t.id) {
                    let _ = self.update(Message::InstParam(id, position, table.place(k)));
                    let _ = self.update(Message::Released);
                    self.hear_turning();
                }
            }
            WaveDo::Put(k, w) => self.set_table(Some(put(k, w)), Some(k)),
            WaveDo::Shape(name) => self.set_table(Some(put(i, waveform::shape(name))), Some(i)),
            WaveDo::Change(how) => {
                self.studio.seed = self.studio.seed.wrapping_mul(31).wrapping_add(self.set.next_id as u32 + 17);
                let w = waveform::changed(&table.waves[i], how, self.studio.seed);
                self.set_table(Some(put(i, w)), Some(i));
            }
            WaveDo::Add if n < waveform::MOST => {
                self.set_table(Some(table.with(|v| v.insert(i + 1, v[i].clone()))), Some(i + 1));
            }
            WaveDo::Remove(k) if n > 1 && k < n => {
                let t = table.with(|v| {
                    v.remove(k);
                });
                self.set_table(Some(t), Some(k.min(n - 2)));
            }
            WaveDo::Move(from, to) if from < n && to < n => {
                let t = table.with(|v| {
                    let w = v.remove(from);
                    v.insert(to, w);
                });
                self.set_table(Some(t), Some(to));
            }
            WaveDo::Straight(on) => self.studio.straight = on,
            WaveDo::Read(Ok(t)) => {
                self.status = match t.waves.len() {
                    1 => format!("One wave from {}", t.name),
                    n => format!("{n} waves from {}. The Wave dial goes along them", t.name),
                };
                self.set_table(Some(t), Some(0));
            }
            WaveDo::Read(Err(e)) => self.status = format!("Couldn't make waves of it: {e}"),
            WaveDo::SampleRead(name, Ok(a)) => self.give_wave(&name, &a.data),
            WaveDo::SampleRead(name, Err(e)) => self.status = format!("Couldn't read {name}: {e}"),
            WaveDo::SampleNote(key) => {
                let o = self.osc();
                let Some(id) = self.bench().map(|t| t.id) else { return };
                self.edit(|s| {
                    let Some(inst) = s.track_mut(id).map(|t| &mut t.instrument) else { return };
                    if let Some(mut g) = inst.sample(o).cloned() {
                        // How far it is from a note is still so.
                        g.note = key as f32 + (g.note - g.note.round());
                        inst.set_sample(o, Some(g));
                    }
                });
                self.hear_turning();
            }
            WaveDo::Add | WaveDo::Remove(_) | WaveDo::Move(..) => {}
            // (These ask for a file first.)
            WaveDo::Pick | WaveDo::PickSample | WaveDo::Sample(_) | WaveDo::From(_) => {}
        }
    }

    /// Have the wave made from its recording another way, or from one that's asked for.
    pub(super) fn wave_from(&mut self, from: recorded::From) -> iced::Task<Message> {
        let o = self.osc();
        let Some(i) = self.bench().map(|t| &t.instrument) else { return iced::Task::none() };
        if from.recorded() && i.sample(o).is_none() {
            self.studio.wants = from;
            return self.pick_wave_sample();
        }
        let v = recorded::make(i, o, from);
        self.studio.editing = false;
        self.studio_set(v);
        iced::Task::none()
    }

    /// A recording for the wave being worked on, made ready and kept with the song.
    fn give_wave(&mut self, name: &str, audio: &[f32]) {
        let o = self.osc();
        let Some(id) = self.bench().map(|t| t.id) else { return };
        let long = audio.len() as f64 / 2.0 / self.rate > crate::mine::LONGEST;
        let Some((audio, heard)) = crate::mine::prepare(audio, self.rate) else {
            self.status = "There's nothing to hear in it".into();
            return;
        };
        let dir = self.recordings_dir();
        let path = crate::mine::free_path(&dir, name);
        if let Err(e) = std::fs::create_dir_all(&dir)
            .map_err(|e| e.to_string())
            .and_then(|_| crate::pool::write_wav(&path, &audio, self.rate as u32))
        {
            self.status = format!("Couldn't write its recording: {e}");
            return;
        }
        let note = crate::mine::which_note(name, heard);
        let new = crate::model::Given { n: o as u8 + 1, path: path.to_string_lossy().into_owned(), note };
        let wants = self.studio.wants;
        self.edit(|s| {
            let Some(inst) = s.track_mut(id).map(|t| &mut t.instrument) else { return };
            if !recorded::from(inst, o).recorded() || wants.recorded() {
                let to = if wants.recorded() { wants } else { recorded::From::Whole };
                recorded::make(inst, o, to).iter().for_each(|(k, x)| inst.set_value(k, *x));
            }
            inst.set_sample(o, Some(new));
        });
        self.studio.wants = recorded::From::Table;
        self.studio.editing = false;
        let cut = if long { format!(" (its first {:.0} seconds)", crate::mine::LONGEST) } else { String::new() };
        self.status = format!("Wave {} is made from {name}{cut} now", studio::waves::NAMES[o]);
        self.hear_turning();
    }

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
        if self.playing || self.studio.tune.is_some() || !self.notes_held().is_empty() || !self.taste.is_empty() {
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
            Some(Looped { track: t.id, tune, low, player: self.tuned() })
        });
        if made != self.studio.tune {
            if !made.zip(self.studio.tune).is_some_and(|(now, was)| now.goes_on(&was)) {
                self.studio.began = Instant::now();
            }
            self.studio.tune = made;
            self.send(Command::Tune(made));
        }
    }

    /// Keeps the pictures going, on every tick.
    pub(super) fn studio_tick(&mut self) {
        // The tune goes with the track that's chosen.
        if let Some(l) = self.studio.tune
            && self.track != Some(l.track)
        {
            self.studio.lowest = None;
            self.set_tune(Some(l.tune));
        }
        self.taking_tick();
        self.tape_tick();
        let now = Instant::now();
        let dt = now.duration_since(self.studio.last).as_secs_f32().min(0.2);
        self.studio.last = now;
        if let Some(t) = self.bench().filter(|t| matches!(t.instrument, Instrument::Prism { .. })) {
            self.studio.swing = (self.studio.swing + dt * studio::speed(&t.instrument, self.set.tempo)).fract();
        }
        let mut held = self.notes_held();
        // A key pressed moves what the Player plays.
        if let Some(k) = held.first()
            && self.studio.tune.is_some_and(|l| l.tune == Tune::Player)
            && self.studio.lowest != Some(*k)
        {
            self.studio.lowest = Some(*k);
            self.player_changed();
        }
        held.extend(self.taste.iter().map(|t| t.1));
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

    /// How far into its tune it is, in beats.
    fn tune_beat(&self) -> f64 {
        self.studio.began.elapsed().as_secs_f64() * self.set.tempo / 60.0
    }

    /// The Player with its rows on this track's notes: a drum each for a kit, else a mood's.
    fn tuned(&self) -> Player {
        let mut p = self.studio.player;
        let Some(t) = self.bench() else { return p };
        if matches!(t.instrument, Instrument::Kit { .. }) {
            // Kick, snare, closed hat, open hat, clap, low tom, high tom, cowbell.
            let drum = |name: &str| {
                crate::instrument::kit_pads().iter().find(|k| k.1.eq_ignore_ascii_case(name)).map_or(36, |k| k.0)
            };
            p.keys = ["Kick", "Snare", "Closed hat", "Open hat", "Clap", "Low tom", "High tom", "Cowbell"].map(drum);
        } else if !studio::chops(&t.instrument).is_empty() {
            p.keys = std::array::from_fn(|i| crate::mine::FIRST + i as u8);
        } else {
            let low = t.name.to_lowercase().contains("bass") || t.instrument.label().starts_with("Bass");
            p.tune(self.studio.lowest.unwrap_or(if low { 33 } else { 57 }));
        }
        p
    }

    /// The Player's been changed: it goes on, as it is now.
    fn player_changed(&mut self) {
        self.studio.player = self.tuned();
        if !self.playing {
            self.set_tune(Some(Tune::Player));
        }
    }

    pub(super) fn studio_toy(&mut self, toy: Toy) {
        self.studio.player.toy = toy;
        self.player_changed();
    }

    pub(super) fn studio_mood(&mut self, mood: usize) {
        self.studio.player.mood = mood;
        self.player_changed();
    }

    pub(super) fn studio_dot(&mut self, step: usize, row: usize, on: bool) {
        if let Some(col) = self.studio.player.dots.get_mut(step).filter(|_| row < ROWS) {
            *col = if on { *col | 1 << row } else { *col & !(1 << row) };
            self.player_changed();
        }
    }

    /// Four bars of what the Player plays, as a clip on its track.
    pub(super) fn keep_player(&mut self) {
        let Some(t) = self.bench() else { return };
        let id = t.id;
        let p = self.tuned();
        let length = 4.0 * self.set.beats_per_bar.max(1) as f64;
        let mut notes: Vec<Note> = Vec::new();
        p.each(0.0, length, |key, start, len, velocity| {
            notes.push(Note { key, start, length: len.min(length - start), velocity, ..Default::default() })
        });
        if notes.is_empty() {
            self.status = "It isn't playing anything yet".into();
            return;
        }
        // One key can't sound twice at once: a note ends where the next of it begins.
        notes.sort_by(|a, b| a.key.cmp(&b.key).then(a.start.total_cmp(&b.start)));
        for i in 1..notes.len() {
            if notes[i].key == notes[i - 1].key {
                let gap = notes[i].start - notes[i - 1].start;
                notes[i - 1].length = notes[i - 1].length.min(gap);
            }
        }
        notes.retain(|n| n.length > 1e-6);
        // At the playhead's bar if there's room, else after everything on the track.
        let bar = crate::time::bar_of(&self.set, self.playhead.max(0.0)).1;
        let busy = t.clips.iter().any(|c| c.start < bar + length && c.start + c.length > bar);
        let last = t.clips.iter().map(|c| c.start + c.length).fold(0.0, f64::max);
        let at = if busy {
            (last / self.set.beats_per_bar.max(1) as f64).ceil() * self.set.beats_per_bar.max(1) as f64
        } else {
            bar
        };
        let name = TOYS.iter().find(|x| x.1 == p.toy).map_or("Player", |x| x.0);
        self.edit(|s| {
            if let Some(c) = s.add_clip(id, at, length).and_then(|c| s.clip_mut(c)) {
                c.name = name.into();
                c.notes = notes;
            }
        });
        let bar = crate::time::position(&self.set, at).0;
        self.status = format!("It's in your song: four bars from bar {bar}");
    }

    // ---- the tape

    /// Tell the player how the tape is now.
    fn send_tape(&mut self) {
        let track = self.track.unwrap_or(0);
        let m = &mut self.studio.machine;
        m.tape.track = track;
        m.tape.speed = match m.spin {
            Some((v, _)) => v,
            None if !m.going => 0.0,
            None if m.back => -m.speed,
            None => m.speed,
        };
        let t = Box::new(m.tape.clone());
        self.send(Command::Tape(Some(t)));
    }

    /// Record a layer, or stop what's being recorded.
    pub(super) fn tape_record(&mut self) {
        if self.output.is_none() {
            self.status = "No sound. Open Setup below to choose where to play".into();
            return;
        }
        if let Some(i) = self.studio.machine.tape.onto.take() {
            // Called off: it was never a whole layer.
            self.studio.machine.tape.layers[i] = None;
            self.status = "Stopped. That layer's gone".into();
            return self.send_tape();
        }
        let (tempo, bar, rate) = (self.set.tempo, self.set.beats_per_bar.max(1) as f64, self.rate);
        if self.studio.machine.tape.mic && !self.microphone() {
            return;
        }
        let m = &mut self.studio.machine;
        if m.tape.empty() {
            m.tape.frames = ((m.bars as f64 * bar * 60.0 / tempo) * rate).round() as usize;
        }
        let Some(i) = m.tape.layers.iter().position(|l| l.is_none()) else {
            self.status = format!("The tape holds {LAYERS} layers. Take one off first");
            return;
        };
        m.tape.layers[i] = Some(Layer::new(m.tape.frames));
        m.tape.on[i] = true;
        m.tape.onto = Some(i);
        m.going = true;
        m.full = 0;
        self.status = match i {
            0 => "Play something: it starts when you do".into(),
            _ => "Recording once round".into(),
        };
        self.send_tape();
    }

    fn tape_tick(&mut self) {
        let m = &mut self.studio.machine;
        // Held still under the finger.
        if let Some((v, when)) = m.spin
            && v != 0.0
            && when.elapsed().as_millis() > 60
        {
            m.spin = Some((0.0, when));
            self.send_tape();
        }
        let m = &mut self.studio.machine;
        if let Some(l) = m.tape.onto.and_then(|i| m.tape.layers[i].as_ref())
            && l.filled() >= m.tape.frames
        {
            m.full += 1;
            // Its end is still being joined to its start on the first.
            if m.full > 1 {
                m.tape.onto = None;
                self.status = "That's a layer. Record another over it, or change the speed".into();
                self.send_tape();
            }
        }
        // What it records from goes with the track that's chosen.
        if self.studio.machine.going && self.track != Some(self.studio.machine.tape.track) {
            self.send_tape();
        }
    }

    pub(super) fn tape_do(&mut self, what: TapeDo) {
        let empty = self.studio.machine.tape.empty();
        let m = &mut self.studio.machine;
        match what {
            TapeDo::Record => return self.tape_record(),
            TapeDo::Go(on) => m.going = on,
            TapeDo::Back => m.back = !m.back,
            TapeDo::Bars(n) if empty => m.bars = n,
            TapeDo::Bars(_) => self.status = "Its length is set by the first layer. Wipe it to change that".into(),
            TapeDo::Mic(on) => {
                m.tape.mic = on;
                if on {
                    self.microphone();
                }
            }
            TapeDo::Mute(i) => {
                m.spin = None;
                if let Some(on) = m.tape.on.get_mut(i) {
                    *on = !*on;
                }
            }
            TapeDo::TakeOff => {
                m.tape.onto = None;
                if let Some(l) = m.tape.layers.iter_mut().rev().find(|l| l.is_some()) {
                    *l = None;
                }
            }
            TapeDo::Wipe => {
                m.tape.layers = Default::default();
                m.tape.onto = None;
                m.going = false;
            }
            TapeDo::Spin(v) => m.spin = v.map(|v| (v, Instant::now())),
            TapeDo::Keys => {
                let sound = m.tape.mixed(self.rate);
                self.studio.machine.going = false;
                self.set_tune(None);
                self.send_tape();
                self.make_keys("Tape", &sound);
                return self.studio_page(Page::Recording);
            }
            TapeDo::Song => return self.tape_to_song(),
        }
        self.send_tape();
    }

    /// Once round the tape, as audio at the playhead.
    fn tape_to_song(&mut self) {
        let sound = self.studio.machine.tape.mixed(self.rate);
        let dir = self.recordings_dir();
        let path = crate::mine::free_path(&dir, "Tape");
        if let Err(e) = std::fs::create_dir_all(&dir)
            .map_err(|e| e.to_string())
            .and_then(|_| crate::pool::write_wav(&path, &sound, self.rate as u32))
        {
            self.status = format!("Couldn't write it: {e}");
            return;
        }
        let here = self.track;
        let _ = self.own_audio(vec![(path, Ok(std::sync::Arc::new(crate::pool::Audio::new(sound))))]);
        self.track = here;
        let bar = crate::time::position(&self.set, self.playhead.max(0.0)).0;
        self.status = format!("The tape's in your song, on a track of its own from bar {bar}");
    }

    // ---- sampling

    /// Whether the microphone's open. If not, it's asked for (and the first time, so are you).
    fn microphone(&mut self) -> bool {
        use crate::audio::InputState;
        let Some(o) = &mut self.output else {
            self.status = "No sound. Open Setup below to choose where to play".into();
            return false;
        };
        o.listen();
        match o.input() {
            InputState::Open(_) => true,
            InputState::Failed(e) => {
                self.status = format!("Can't use the microphone: {e}");
                false
            }
            _ => {
                self.status = "Getting the microphone. Allow it if you're asked".into();
                false
            }
        }
    }

    /// The sample button pressed, or let go of.
    pub(super) fn sample(&mut self, down: bool) {
        match (&mut self.studio.taking, down) {
            // Tapped again: that's the end of it.
            (Some(_), true) => self.finish_taking(),
            (None, true) => {
                // It would hear what's playing.
                self.set_tune(None);
                self.studio.machine.going = false;
                self.send(Command::Tape(None));
                if self.playing {
                    let _ = self.update(Message::Stop);
                }
                let open = self.microphone();
                if !open && self.output.is_none() {
                    return;
                }
                self.studio.taking = Some(Taking { onto: None, began: Instant::now(), tapped: false, down: true });
                if open {
                    self.begin_taking();
                }
            }
            (Some(t), false) => {
                t.down = false;
                if t.began.elapsed().as_millis() < 350 {
                    t.tapped = true;
                } else if t.onto.is_some() {
                    self.finish_taking();
                } else {
                    self.studio.taking = None;
                    self.status = "The microphone wasn't ready. Try again now".into();
                }
            }
            (None, false) => {}
        }
    }

    fn begin_taking(&mut self) {
        let l = Layer::new((crate::mine::LONGEST * self.rate) as usize);
        self.send(Command::Take(Some(l.clone())));
        self.status = "Listening".into();
        if let Some(t) = &mut self.studio.taking {
            t.onto = Some(l);
        }
    }

    fn stop_taking(&mut self) {
        if self.studio.taking.take().is_some() {
            self.send(Command::Take(None));
        }
    }

    /// What was heard becomes an instrument, ready to play.
    fn finish_taking(&mut self) {
        let Some(l) = self.studio.taking.as_mut().and_then(|t| t.onto.take()) else {
            self.studio.taking = None;
            return;
        };
        self.stop_taking();
        let n = self.set.tracks.iter().filter(|t| t.name.starts_with("Sample")).count() + 1;
        if self.on_keys_page() {
            // One more for the instrument that's here.
            let a = std::sync::Arc::new(crate::pool::Audio::new(l.sound()));
            return self.add_zones(vec![("Recorded".into(), Ok(a))], false);
        }
        self.make_keys(&format!("Sample {n}"), &l.sound());
        self.studio_page(Page::Recording);
    }

    fn taking_tick(&mut self) {
        use crate::audio::InputState;
        let Some(t) = &self.studio.taking else { return };
        match &t.onto {
            Some(l) if l.filled() >= l.frames() => self.finish_taking(),
            Some(_) => {}
            None => match self.output.as_ref().map(|o| o.input()) {
                Some(InputState::Open(_)) => self.begin_taking(),
                Some(InputState::Failed(e)) => {
                    self.studio.taking = None;
                    self.status = format!("Can't use the microphone: {e}");
                }
                _ => {}
            },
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
        let dials = self.studio_dials(t, page);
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
    fn studio_faders(&self, dials: Vec<(usize, Dial)>, c: Color) -> Element<'_, Message> {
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
            r = r.push(
                container(super::tips::tip(
                    iced::widget::canvas(Fader { i, dial, hue: c, moves }).width(Fill).height(56),
                    about,
                    "",
                    iced::widget::tooltip::Position::Top,
                ))
                .width(Fill),
            );
        }
        r.into()
    }

    /// The waves the sound's made of, to choose the one to work on, and another to add.
    fn which_wave(&self, t: &Track, c: Color) -> Element<'_, Message> {
        let ask = Message::StudioWave;
        let now = self.osc();
        let mut r = row![label("Wave")].spacing(6).align_y(Alignment::Center);
        for (o, name) in studio::waves::NAMES.iter().enumerate().filter(|x| studio::waves::there(&t.instrument, x.0)) {
            r = r.push(letter(name, o == now, c, ask(WaveDo::Of(o))));
        }
        if !self.editing() {
            let more = studio::waves::add(&t.instrument).is_some();
            r = r
                .push(Space::new().width(2))
                .push(more.then(|| word_in("Add another", WHITE, ask(WaveDo::Another))))
                .push((more && now > 0).then(|| Space::new().width(4)))
                .push((now > 0).then(|| word_in("Take it out", SOFT, ask(WaveDo::TakeOut))));
        }
        container(r).padding(iced::Padding::ZERO.right(20)).into()
    }

    /// The second table a wave goes to, if it's to go to one.
    fn morph_to(&self, t: &Track) -> Element<'_, Message> {
        const NONE: &str = "Nothing";
        let (i, o) = (&t.instrument, self.osc());
        let mut all = vec![Choice(NONE.into())];
        all.extend((0..3).filter(|x| i.table(*x).is_some()).map(|x| Choice(wave_s(x))));
        all.extend(waveform::TABLES.iter().map(|t| Choice(t.0.into())));
        let now = Choice(i.morph(o).map_or(NONE.into(), |t| t.name.clone()));
        if !all.contains(&now) {
            all.insert(1, now.clone());
        }
        let was = now.0.clone();
        let pick = pick_list(all, Some(now), move |c: Choice| match c.0 {
            c if c == was => Message::Noop,
            c => Message::StudioWave(WaveDo::Morph(Some(c).filter(|c| c != NONE))),
        });
        let pick = pick.named("Morph to").text_size(14).padding([4, 6]).width(150).menu_height(320);
        row![
            label("Morph to"),
            super::tips::tip(
                pick.style(plain(WHITE)).menu_style(drop),
                "Another table for its waves to turn into, as far as the Morph dial says",
                "",
                iced::widget::tooltip::Position::Top,
            )
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
    }

    /// The sound's filters: one, or two and how they go together.
    fn which_filter(&self, t: &Track, c: Color) -> Element<'_, Message> {
        let ask = Message::StudioFilter;
        let mut r = row![].spacing(if self.size.0 < 1250.0 { 10 } else { 16 }).align_y(Alignment::Center);
        if studio::two_filters(&t.instrument) {
            let (now, beside) = (self.part(Page::Light), studio::at(&t.instrument, "route") > 0.5);
            r = r
                .push(label("Filter"))
                .push(row![
                    letter("1", now == 0, c, ask(FilterDo::Of(0))),
                    letter("2", now == 1, c, ask(FilterDo::Of(1)))
                ])
                .push(word("In a row", !beside, c, ask(FilterDo::Beside(false))))
                .push(word("Side by side", beside, c, ask(FilterDo::Beside(true))))
                .push((now == 1).then(|| word_in("Take it out", SOFT, ask(FilterDo::TakeOut))));
        } else {
            r = r.push(word_in("Add another filter", WHITE, ask(FilterDo::Another)));
        }
        container(r).padding(iced::Padding::ZERO.right(20)).into()
    }

    /// The effect that's being worked on, and another to add.
    fn which_effect(&self, t: &Track, _: Color) -> Element<'_, Message> {
        let i = &t.instrument;
        let all = effects::chain(i);
        let now = self.part(Page::Effects);
        let name = |n: &usize, k: usize| Named(*n as u64, format!("{}  {}", k + 1, effects::name(i, *n)));
        let there: Vec<Named> = all.iter().enumerate().map(|(k, n)| name(n, k)).collect();
        let at = all.iter().position(|n| *n == now).map(|k| name(&now, k));
        let kinds: Vec<Named> = effects::all().enumerate().map(|(k, d)| Named(k as u64, d.name.into())).collect();
        let add = pick_list(kinds, None::<Named>, |n| {
            let kind = effects::all().nth(n.0 as usize).map_or("", |d| d.kind);
            Message::StudioEffect(EffectDo::Add(kind))
        });
        let mut r = row![].spacing(10).align_y(Alignment::Center);
        if !all.is_empty() {
            let pick = pick_list(there, at, |n| Message::StudioEffect(EffectDo::Of(n.0 as usize)));
            r = r.push(
                pick.named("Effect").text_size(14).padding([4, 6]).width(180).style(plain(WHITE)).menu_style(drop),
            );
        }
        if all.len() < effects::MOST {
            r = r.push(
                add.named("Add an effect")
                    .placeholder("Add an effect")
                    .text_size(14)
                    .padding([4, 6])
                    .width(140)
                    .menu_height(320)
                    .style(plain(WHITE))
                    .menu_style(drop),
            );
        }
        container(r).padding(iced::Padding::ZERO.right(20)).into()
    }

    /// The effects in order, to choose one and to move it.
    fn chain(&self, t: &Track, c: Color) -> Chain {
        let i = &t.instrument;
        let link = |n: usize| super::chain::Link {
            n,
            name: effects::name(i, n),
            kind: crate::devices::inside(i, n).map_or("", |d| d.kind),
            mix: studio::at(i, &format!("fx{n}_mix")),
            moving: (0..=effects::MORE + 5)
                .filter_map(|k| mover::to(i, Page::Effects, n, k))
                .any(|to| mover::mover(i, to) != mover::Mover::Nothing),
        };
        Chain { all: effects::chain(i).into_iter().map(link).collect(), now: self.part(Page::Effects), hue: c }
    }

    /// The page to draw how something moves on.
    fn shape_sheet(&self, t: &Track, l: usize, notes: &[(u8, f32, f32)], time: f32, c: Color) -> Sheet {
        let i = &t.instrument;
        let once = shapes::once(i, l);
        let age = notes.iter().map(|n| n.1).fold(f32::INFINITY, f32::min);
        let round = |t: f32| t * mover::speed(i, l, self.set.tempo) + studio::at(i, &format!("lfo{l}_phase"));
        let now = match (age.is_finite(), once) {
            (true, true) => Some(round(age).min(1.0)),
            (true, false) => Some(round(age).rem_euclid(1.0)),
            (false, false) => Some(round(time).rem_euclid(1.0)),
            (false, true) => None,
        };
        let ends = match self.moving_to().filter(|_| self.page() != Some(Page::Motion)) {
            Some(to) => (format!("{} as far as it goes", to.name), format!("{} where its dial is", to.name)),
            None => ("Up".into(), "Down. The middle is where it was".into()),
        };
        let (steps, straight) = (self.studio.steps, self.studio.straight);
        Sheet { lfo: l, shape: shapes::points(i, l), steps, straight, now, ends, once, hue: c }
    }

    /// What there is to draw it with.
    fn sheet_tools<'a>(&self, r: iced::widget::Row<'a, Message>, l: usize, c: Color) -> Element<'a, Message> {
        let ask = Message::StudioShape;
        let mut r = r;
        for n in shapes::STEPS {
            let name = if n == 0 { "Smooth".to_string() } else { format!("{n} steps") };
            r = r.push(word(name, self.studio.steps == n, c, ask(ShapeDo::Steps(n))));
        }
        let begin = pick_list(shapes::SHAPES.to_vec(), None::<&'static str>, move |s| ask(ShapeDo::Use(l, s)))
            .named("Use a shape")
            .placeholder("Use a shape")
            .text_size(14)
            .padding([4, 6])
            .width(150)
            .style(plain(WHITE))
            .menu_style(drop);
        let once = self.bench().is_some_and(|t| shapes::once(&t.instrument, l));
        r.push(Space::new().width(6))
            .push(super::tips::tip(
                begin,
                "Begin from a shape that's made already",
                "",
                iced::widget::tooltip::Position::Top,
            ))
            .push(word("Over and over", !once, c, ask(ShapeDo::Once(l, false))))
            .push(word("Once a note", once, c, ask(ShapeDo::Once(l, true))))
            .push(Space::new().width(6))
            .push(word("Done", true, c, ask(ShapeDo::Close)))
            .into()
    }

    /// Everything else that moves by itself, to go to.
    fn also_moving(&self, t: &Track) -> Option<Element<'_, Message>> {
        let i = &t.instrument;
        let mut r = row![container(label("Also moving")).padding([7, 0])].spacing(20);
        let mut any = false;
        let mut seen = vec![];
        for page in [Page::Wave, Page::Light, Page::Shape, Page::Space, Page::Effects] {
            let parts: Vec<usize> = match page {
                Page::Wave => (0..3).filter(|o| studio::waves::there(i, *o)).collect(),
                Page::Light if studio::two_filters(i) => vec![0, 1],
                Page::Effects => effects::chain(i),
                _ => vec![0],
            };
            for (o, k) in parts.iter().flat_map(|o| (0..=studio::waves::MORPH).map(move |k| (*o, k))) {
                let Some(to) = mover::to(i, page, o, k) else { continue };
                if matches!(mover::mover(i, to), mover::Mover::Nothing | mover::Mover::Round(1)) {
                    continue;
                }
                // Space's are effects too.
                if seen.contains(&to.turns()) {
                    continue;
                }
                seen.push(to.turns());
                let name = match parts.len() {
                    _ if page == Page::Effects => format!("{} {}", effects::name(i, o), to.name.to_lowercase()),
                    1 => to.name.to_string(),
                    _ if page == Page::Light => format!("{} {}", to.name, o + 1),
                    _ => format!("{} {}", to.name, studio::waves::NAMES[o]),
                };
                (any, r) = (true, r.push(word_in(name, hue(page), Message::StudioGo(page, o, k))));
            }
        }
        any.then(|| r.wrap().into())
    }

    /// What moves a dial by itself, and dials for how.
    fn mover(&self, t: &Track, to: mover::To, c: Color) -> Element<'_, Message> {
        let (narrow, o) = (self.size.0 < 1250.0, self.osc());
        let waves = self.page() == Some(Page::Wave) && to.name == "Wave";
        let words = |all: Vec<mover::Word>| {
            let mut r = row![].spacing(if narrow { 10 } else { 20 });
            for (name, about, on, v) in all {
                r = r.push(word(name, on, c, Message::StudioMover(about, v)));
            }
            r
        };
        let says = if narrow { format!("{} moved by", to.name) } else { format!("What moves {}", to.name) };
        let gap = if narrow { 10 } else { 24 };
        let says = label(says);
        if waves && mover::only_one(&t.instrument, o) {
            let why = label("nothing can: it needs another wave to go to");
            return container(row![says, why].spacing(20)).padding([7, 0]).into();
        }
        // In a small window there isn't room for all of them side by side: they're a list.
        let mut ways = mover::ways(&t.instrument, to);
        let listed = (narrow && ways.len() > LISTED).then(|| self.ways_list(ways.drain(..LISTED).collect()));
        let line = row![]
            .push(says)
            .push(words(mover::movers(&t.instrument, to)))
            .push(Space::new().width(Fill))
            .push(listed)
            .push(words(ways))
            .push(mover::lfo(&t.instrument, to).map(|l| self.draw_it(t, l, c)))
            .spacing(gap)
            .align_y(Alignment::Center);
        // While they're drawn on in a small window, the waves need the room more.
        let mut dials = mover::dials(&t.instrument, to);
        if (self.editing() || self.shaping().is_some()) && self.size.1 < 800.0 {
            dials.clear();
        }
        if dials.is_empty() {
            return line.into();
        }
        // Each under one of the four above.
        let fill = 4 - dials.len().min(4);
        let dials = row![
            container(
                self.studio_faders(dials.into_iter().enumerate().map(|(i, d)| (mover::FIRST + i, d)).collect(), c)
            )
            .width(iced::Length::FillPortion(4 - fill as u16))
        ]
        .push((fill > 0).then(|| Space::new().width(iced::Length::FillPortion(fill as u16))));
        column![line, dials].spacing(4).into()
    }

    /// The ways something goes there and back, as a list.
    fn ways_list(&self, all: Vec<mover::Word>) -> Element<'_, Message> {
        let now = all.iter().find(|w| w.2).map(|w| Choice(w.0.into()));
        let names: Vec<Choice> = all.iter().map(|w| Choice(w.0.into())).collect();
        let about = all.first().map_or("", |w| w.1);
        let pick = pick_list(names, now, move |n: Choice| {
            let way = all.iter().find(|w| w.0 == n.0).filter(|w| !w.2);
            way.map_or(Message::Noop, |w| Message::StudioMover(w.1, w.3.clone()))
        });
        let pick = pick.named("How it goes").placeholder("Drawn").text_size(14).padding([4, 6]).width(108);
        let pick = pick.style(plain(WHITE)).menu_style(drop);
        super::tips::tip(pick, about, "", iced::widget::tooltip::Position::Top)
    }

    /// The word that has a way of moving drawn by hand.
    fn draw_it(&self, t: &Track, l: usize, c: Color) -> Element<'_, Message> {
        let on = studio::at(&t.instrument, &format!("lfo{l}_shape")) == shapes::DRAWN;
        word("Draw it", on, c, Message::StudioShape(ShapeDo::Open(l)))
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
            let notes: Vec<String> = (24..=96).map(super::roll::key_name).collect();
            let now = super::roll::key_name(s.note.round().clamp(0.0, 127.0) as u8);
            if s.zones.is_empty() {
                r = r.push(super::tips::tip(
                    row![
                        label("Its note"),
                        pick_list(notes, Some(now), move |n| {
                            let k = (24..=96).find(|k| super::roll::key_name(*k) == n).unwrap_or(60);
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

    /// Whether several recordings are being put on the keys.
    pub(super) fn on_keys_page(&self) -> bool {
        self.view == super::View::Studio && self.page() == Some(Page::Keys)
    }

    /// Recordings, onto the keys of the instrument in the Studio, or of a new one.
    pub(super) fn add_zones(
        &mut self,
        read: Vec<(String, Result<std::sync::Arc<crate::pool::Audio>, String>)>,
        new: bool,
    ) {
        use crate::model::{Recorded, Zone};
        let dir = self.recordings_dir();
        let (mut zones, mut bad) = (vec![], vec![]);
        for (name, a) in read {
            let made = a.and_then(|a| {
                let loud = crate::mine::loud(&a.data);
                let (audio, heard) = crate::mine::prepare(&a.data, self.rate).ok_or("there's nothing to hear in it")?;
                std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                let path = crate::mine::free_path(&dir, &name);
                crate::pool::write_wav(&path, &audio, self.rate as u32)?;
                let note = crate::mine::which_note(&name, heard);
                let path = path.to_string_lossy().into_owned();
                Ok(Zone { path, name: name.clone(), note, lo: 0, hi: 127, soft: 0, hard: 127, loud })
            });
            match made {
                Ok(z) => zones.push(z),
                Err(e) => bad.push(format!("{name}: {e}")),
            }
        }
        let n = zones.len();
        if n == 0 {
            self.status = bad.first().cloned().unwrap_or_default();
            return;
        }
        let last = zones[n - 1].path.clone();
        let here = self.bench().filter(|_| !new).and_then(|t| match &t.instrument {
            Instrument::Sampler { sample: Some(r), .. } => Some((t.id, r.clone())),
            _ => None,
        });
        let id = match here {
            Some((id, mut r)) => {
                if r.zones.is_empty() {
                    // The one that was all over the keys is one of several now.
                    let name = self.set.track(id).map_or("First".into(), |t| match &t.instrument {
                        Instrument::Sampler { instrument, .. } => instrument.clone(),
                        _ => t.name.clone(),
                    });
                    let first = Zone {
                        path: r.path.clone(),
                        name,
                        note: r.note,
                        lo: 0,
                        hi: 127,
                        soft: 0,
                        hard: 127,
                        loud: -6.0,
                    };
                    r.zones.push(first);
                    r.chops.clear();
                }
                r.zones.extend(zones);
                crate::mine::spread(&mut r.zones, r.turns);
                self.edit(|s| {
                    if let Some(Instrument::Sampler { sample, .. }) = s.track_mut(id).map(|t| &mut t.instrument) {
                        *sample = Some(r);
                    }
                });
                id
            }
            None => {
                crate::mine::spread(&mut zones, false);
                let name = common(&zones);
                let mut inst =
                    crate::mine::from_recording(&name, std::path::Path::new(&zones[0].path), Some(zones[0].note));
                if let Instrument::Sampler { sample: Some(r), .. } = &mut inst {
                    *r = Recorded { zones, ..r.clone() };
                }
                let mut id = 0;
                self.edit(|s| id = s.add_player(&name, inst));
                self.track = Some(id);
                if self.view != super::View::Studio {
                    let _ = self.update(Message::SetView(super::View::Studio));
                }
                self.set_piano(true);
                id
            }
        };
        self.studio_page(Page::Keys);
        let zones = self.set.track(id).map_or(&[][..], |t| studio::zones(&t.instrument));
        let at = zones.iter().position(|z| z.path == last).unwrap_or(0);
        let (key, name) = zones.get(at).map_or((60, String::new()), |z| (z.note.round() as u8, z.name.clone()));
        self.studio.zone = at;
        self.status = match (n, bad.len()) {
            (1, 0) => format!("{name} sounds like {}, so it plays the keys near it", super::roll::key_name(key)),
            (n, 0) => format!("{n} recordings, each on the keys nearest its own note"),
            (n, _) => format!("Added {n}. Left out {}", bad.join("; ")),
        };
        self.sound_note(id, key);
    }

    pub(super) fn zone(&mut self, what: ZoneDo) {
        let Some((id, mut r)) = self.bench().and_then(|t| match &t.instrument {
            Instrument::Sampler { sample: Some(r), .. } => Some((t.id, r.clone())),
            _ => None,
        }) else {
            return;
        };
        let chosen = |s: &Studio, r: &crate::model::Recorded| r.zones.get(s.zone).map(|z| z.path.clone());
        let was = chosen(&self.studio, &r);
        let mut turning = false;
        match what {
            ZoneDo::Choose(i) => {
                self.studio.zone = i;
                if let Some(z) = r.zones.get(i) {
                    // As hard as it's for.
                    let velocity = (z.soft as f32 + z.hard as f32) / 254.0;
                    let key = (z.note.round() as u8).clamp(z.lo, z.hi);
                    self.sound_at(id, key, velocity.max(0.1));
                }
                return;
            }
            ZoneDo::Edge(i, edge, to) => {
                crate::mine::move_edge(&mut r.zones, i, edge, to);
                turning = true;
            }
            ZoneDo::Note(i, k) => {
                if let Some(z) = r.zones.get_mut(i) {
                    z.note = k as f32 + (z.note - z.note.round());
                    crate::mine::spread(&mut r.zones, r.turns);
                }
            }
            ZoneDo::Remove(i) if r.zones.len() > 1 => {
                r.zones.remove(i);
                crate::mine::spread(&mut r.zones, r.turns);
            }
            ZoneDo::Remove(_) => {
                self.status = "It's the only one. Add another first".into();
                return;
            }
            ZoneDo::Spread => crate::mine::spread(&mut r.zones, r.turns),
            ZoneDo::Turns(on) => {
                r.turns = on;
                crate::mine::spread(&mut r.zones, on);
            }
        }
        if let Some(z) = r.zones.first() {
            (r.path, r.note) = (z.path.clone(), z.note);
        }
        // The one that was chosen still is, wherever it's gone.
        self.studio.zone = r.zones.iter().position(|z| Some(&z.path) == was.as_ref()).unwrap_or(0);
        let put = |s: &mut crate::model::Set| {
            if let Some(Instrument::Sampler { sample, .. }) = s.track_mut(id).map(|t| &mut t.instrument) {
                *sample = Some(r);
            }
        };
        if turning {
            self.gesture(put);
        } else {
            self.edit(put);
        }
    }

    /// What there is to say about the recording that's chosen, and to do with them all.
    fn zone_words<'a>(&'a self, r: &'a crate::model::Recorded, c: Color) -> Element<'a, Message> {
        let mut w = row![].spacing(18).align_y(Alignment::Center);
        let i = self.studio.zone.min(r.zones.len().saturating_sub(1));
        if let Some(z) = r.zones.get(i) {
            let notes: Vec<String> = (0..=127).map(super::roll::key_name).collect();
            let now = super::roll::key_name(z.note.round().clamp(0.0, 127.0) as u8);
            let name: String = z.name.chars().take(22).collect();
            w = w.push(text(name).size(14).font(SANS).color(WHITE)).push(super::tips::tip(
                row![
                    label("Its note"),
                    pick_list(notes, Some(now), move |n| {
                        let k = (0..=127).find(|k| super::roll::key_name(*k) == n).unwrap_or(60);
                        Message::Zone(ZoneDo::Note(i, k))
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
                "The note it sounds. If it plays out of tune with the others, change this",
                "",
                iced::widget::tooltip::Position::Bottom,
            ));
            if r.zones.len() > 1 {
                w = w.push(word("Remove", false, SOFT, Message::Zone(ZoneDo::Remove(i))));
                w = w.push(word("Share out the keys", false, SOFT, Message::Zone(ZoneDo::Spread)));
            }
            // Only where two are on one note is there anything to say about it.
            let key = |z: &crate::model::Zone| z.note.round() as i32;
            if (1..r.zones.len()).any(|i| r.zones[..i].iter().any(|z| key(z) == key(&r.zones[i]))) {
                w = w.push(word("Soft and hard", !r.turns, c, Message::Zone(ZoneDo::Turns(false)))).push(word(
                    "Take turns",
                    r.turns,
                    c,
                    Message::Zone(ZoneDo::Turns(true)),
                ));
            }
        }
        w.push(word_in("Add recordings", WHITE, Message::ZonesPick)).into()
    }

    /// The tables to pick from.
    fn tables(&self, now: Option<&Table>) -> Element<'_, Message> {
        const OWN: &str = "Its own waves";
        let from = self.bench().map_or(recorded::From::Table, |t| recorded::from(&t.instrument, self.osc()));
        let recorded = recorded::From::RECORDED.iter().find(|r| r.0 == from);
        let mut all: Vec<Choice> = vec![Choice(OWN.into())];
        all.extend(recorded::From::RECORDED.iter().map(|r| Choice(r.1.into())));
        all.extend(waveform::TABLES.iter().map(|t| Choice(t.0.into())));
        let now = match recorded {
            Some(r) => Choice(r.1.into()),
            None => Choice(now.map_or(OWN.into(), |t| t.name.clone())),
        };
        if !all.contains(&now) {
            all.insert(0, now.clone());
        }
        let says = waveform::TABLES.iter().find(|t| t.0 == now.0).map_or("The waves this sound goes between", |t| t.1);
        let says = recorded.map_or(says, |r| r.2);
        super::tips::tip(
            pick_list(all, Some(now), |c: Choice| {
                if c.0 == OWN {
                    return Message::StudioWave(WaveDo::Table(None));
                }
                if let Some(r) = recorded::From::RECORDED.iter().find(|r| r.1 == c.0) {
                    return Message::StudioWave(WaveDo::From(r.0));
                }
                match waveform::TABLES.iter().find(|t| t.0 == c.0) {
                    Some(t) => Message::StudioWave(WaveDo::Table(Some(t.0))),
                    None => Message::Noop,
                }
            })
            .named("Waves")
            .text_size(14)
            .padding([4, 6])
            .width(150)
            .menu_height(400)
            .style(plain(WHITE))
            .menu_style(drop),
            says,
            "",
            iced::widget::tooltip::Position::Top,
        )
    }

    /// The recording a wave's made from, to choose another, and the note it sounds.
    fn wave_sample(&self, t: &Track, narrow: bool) -> Element<'_, Message> {
        let ask = Message::StudioWave;
        let Some(g) = t.instrument.sample(self.osc()) else {
            return word_in("Choose a recording…", WHITE, ask(WaveDo::PickSample));
        };
        let name = super::widgets::short(&super::drone::called(&g.path));
        let note = |k: u8| Choice(super::roll::key_name(k));
        let now = note(g.note.round().clamp(0.0, 127.0) as u8);
        let notes: Vec<Choice> = (24..=96).map(note).collect();
        let pick = pick_list(notes, Some(now), move |n: Choice| {
            let k = (24..=96).find(|k| super::roll::key_name(*k) == n.0).unwrap_or(60);
            Message::StudioWave(WaveDo::SampleNote(k))
        });
        let note = super::tips::tip(
            pick.named("Its note").text_size(14).padding([4, 0]).menu_height(260).style(plain(WHITE)).menu_style(drop),
            "The note the recording sounds. If it plays out of tune with the song, change this",
            "",
            iced::widget::tooltip::Position::Top,
        );
        let name = if narrow { "Another…".to_string() } else { format!("{name}…") };
        row![word_in(name, WHITE, ask(WaveDo::PickSample)), note].spacing(10).align_y(Alignment::Center).into()
    }

    /// What there is to edit a wave with.
    fn wave_tools<'a>(&self, r: iced::widget::Row<'a, Message>, c: Color) -> Element<'a, Message> {
        let ask = Message::StudioWave;
        let straight = self.studio.straight;
        let list = |all: Vec<&'static str>,
                    says: &'static str,
                    about: &'static str,
                    wide: f32,
                    m: fn(&'static str) -> WaveDo| {
            super::tips::tip(
                pick_list(all, None::<&'static str>, move |s| Message::StudioWave(m(s)))
                    .named(says)
                    .placeholder(says)
                    .text_size(14)
                    .padding([4, 6])
                    .width(wide)
                    .style(plain(WHITE))
                    .menu_style(drop),
                about,
                "",
                iced::widget::tooltip::Position::Top,
            )
        };
        r.push(word("Draw", !straight, c, ask(WaveDo::Straight(false))))
            .push(word("Straight lines", straight, c, ask(WaveDo::Straight(true))))
            .push(Space::new().width(6))
            .push(list(
                waveform::SHAPES.to_vec(),
                "Use a shape",
                "Put a plain shape in place of this wave",
                128.0,
                WaveDo::Shape,
            ))
            .push(list(
                waveform::CHANGES.iter().map(|x| x.0).collect(),
                "Change it",
                "Do something to the whole of this wave",
                180.0,
                |s| WaveDo::Change(waveform::CHANGES.iter().find(|x| x.0 == s).map_or(Change::Smooth, |x| x.1)),
            ))
            .push(word_in("From a sound…", WHITE, ask(WaveDo::Pick)))
            .push(Space::new().width(6))
            .push(word("Done", true, c, ask(WaveDo::Edit(false))))
            .into()
    }

    /// Along the bottom: keys to play it with, something to play it for you, and the button
    /// that takes a sample.
    fn studio_keys<'a>(&'a self, t: &'a Track, c: Color) -> Element<'a, Message> {
        let mut tunes = row![].spacing(16);
        for tune in Tune::all(&t.instrument) {
            let on = self.studio.tune.is_some_and(|l| l.tune == *tune);
            tunes = tunes.push(word(tune.name(), on, c, Message::StudioTune((!on).then_some(*tune))));
        }
        let says = if self.playing { "Your song's playing" } else { "Play for me" };
        let tunes = column![label(says), tunes];
        row![]
            .push(self.neon_keys(c))
            .push((!self.piano_on()).then(|| word("Show the keys", false, SOFT, Message::TogglePiano)))
            .push((!self.piano_on()).then(|| Space::new().width(Fill)))
            .push(tunes)
            .push(self.sampler_button())
            .spacing(24)
            .height(92)
            .align_y(Alignment::Center)
            .into()
    }

    fn studio_dials(&self, t: &Track, page: Page) -> [Dial; 4] {
        match page {
            Page::Blend => {}
            Page::Player => return self.studio.player.dials(),
            Page::Tape => return self.tape_dials(),
            Page::Space if !matches!(t.instrument, Instrument::Prism { .. }) => return studio::track_space(&t.devices),
            _ => return studio::dials(&t.instrument, page, self.part(page)),
        }
        let share = studio::shares(self.studio.blend.as_ref().map_or((0.0, 0.0), |b| b.at));
        let corners = ["Top left", "Top right", "Bottom left", "Bottom right"];
        let about = "How much of this corner's sound there is";
        [0, 1, 2, 3].map(|i| Dial::new(corners[i], share[i], format!("{:.0}%", share[i] * 100.0), about))
    }

    fn tape_dials(&self) -> [Dial; 4] {
        let m = &self.studio.machine;
        let share = |x: f32| if x < 0.005 { "Off".to_string() } else { format!("{:.0}%", x * 100.0) };
        let speed = match m.speed {
            v if (v - 1.0).abs() < 0.01 => "As it was".into(),
            v if (v - 0.5).abs() < 0.005 => "Half".into(),
            v if (v - 2.0).abs() < 0.01 => "Double".into(),
            v if (v - 0.25).abs() < 0.003 => "Quarter".into(),
            v => format!("{v:.2} times"),
        };
        let dial = Dial::new;
        [
            dial("Speed", ((m.speed.log2() + 2.0) / 3.0).clamp(0.0, 1.0), speed, "Slower is lower, faster is higher"),
            dial("Wobble", m.tape.wobble, share(m.tape.wobble), "A tired machine that can't keep its speed"),
            dial("Warmth", m.tape.warmth, share(m.tape.warmth), "Old tape: softer, and thicker"),
            dial("Loudness", m.tape.loudness, share(m.tape.loudness), "The tape against what you play over it"),
        ]
    }

    /// What can be done with the tape, along the top of it.
    fn tape_buttons<'a>(&self, mut r: iced::widget::Row<'a, Message>, c: Color) -> iced::widget::Row<'a, Message> {
        let m = &self.studio.machine;
        let t = |label: &'static str, on, d| word(label, on, c, Message::StudioTape(d));
        let now = |label: &'static str, c, d| word_in(label, c, Message::StudioTape(d));
        let empty = m.tape.empty();
        if empty {
            for n in [1, 2, 4] {
                r = r.push(t(["1 bar", "2 bars", "4 bars"][n as usize / 2], m.bars == n, TapeDo::Bars(n)));
            }
            r = r.push(Space::new().width(6));
        }
        r = r
            .push(t("This track", !m.tape.mic, TapeDo::Mic(false)))
            .push(t("Microphone", m.tape.mic, TapeDo::Mic(true)))
            .push(Space::new().width(6));
        let recording = m.tape.onto.is_some();
        r = r.push(now(if recording { "Stop recording" } else { "Record a layer" }, RED, TapeDo::Record));
        if empty {
            return r;
        }
        r.push(now(if m.going { "Stop" } else { "Play" }, if m.going { c } else { WHITE }, TapeDo::Go(!m.going)))
            .push(t("Backwards", m.back, TapeDo::Back))
            .push(t("Take one off", false, TapeDo::TakeOff))
            .push(t("Wipe it", false, TapeDo::Wipe))
            .push(Space::new().width(6))
            .push(now("Play it on the keys", WHITE, TapeDo::Keys))
            .push(now("Put it in the song", WHITE, TapeDo::Song))
    }

    /// The button that's held to take a sample.
    fn sampler_button(&self) -> Element<'_, Message> {
        let (on, tapped) = self.studio.taking.as_ref().map_or((false, false), |t| (true, t.tapped));
        super::tips::tip(
            iced::widget::canvas(HoldButton { on, tapped }).width(138).height(60),
            "Hold it down and make a noise. Let go, and play it on the keys. Or tap to start, and tap to stop",
            "",
            iced::widget::tooltip::Position::Top,
        )
    }

    /// The sixteen drums, to choose one.
    fn pads(&self, c: Color) -> Element<'_, Message> {
        let showing = self.showing();
        let mut grid = column![].spacing(8);
        for r in (0..4).rev() {
            let mut line = row![].spacing(8);
            for col in 0..4 {
                let i = r * 4 + col;
                let Some((key, name)) = crate::instrument::kit_pads().get(i) else { continue };
                let lit = showing.iter().any(|n| n.0 == *key && n.1 < 0.12);
                line = line.push(
                    button(text(name.clone()).size(13).font(SANS).center().width(Fill).height(Fill))
                        .padding(2)
                        .width(Fill)
                        .height(Fill)
                        .style(pad(i == self.studio.pad, lit, c))
                        .on_press(Message::StudioPad(i)),
                );
            }
            grid = grid.push(line);
        }
        container(grid).width(if self.size.0 < 1250.0 { 320 } else { 420 }).height(Fill).padding([10, 0]).into()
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

/// What's asked of an instrument's recordings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ZoneDo {
    Choose(usize),
    /// Drag a side of one to a key, or to how hard it's played.
    Edge(usize, crate::mine::Edge, u8),
    Note(usize, u8),
    Remove(usize),
    Spread,
    Turns(bool),
}

/// What recordings' names have in common, for a name for them all.
fn common(zones: &[crate::model::Zone]) -> String {
    let first = zones.first().map_or("", |z| z.name.as_str());
    let same = |n: usize| zones.iter().all(|z| z.name.get(..n) == first.get(..n) && first.get(..n).is_some());
    let n = (0..=first.len()).rev().find(|n| same(*n)).unwrap_or(0);
    // Whole words: "Piano C" of "Piano C3" and "Piano C4" is Piano.
    let part = &first[..n];
    let whole = zones.len() == 1 || part.ends_with([' ', '_', '-']);
    let part = if whole { part } else { part.rsplit_once([' ', '_', '-']).map_or("", |p| p.0) };
    let name = part.trim_matches([' ', '_', '-']).to_string();
    if name.is_empty() { "My recordings".into() } else { name }
}

/// What's asked of the tape.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TapeDo {
    /// A layer, or stop recording one.
    Record,
    Go(bool),
    Back,
    /// How long it is, while it's empty.
    Bars(u32),
    Mic(bool),
    Mute(usize),
    /// The last layer
    TakeOff,
    Wipe,
    /// Turned by hand, this fast (None: let go of).
    Spin(Option<f32>),
    Keys,
    Song,
}

/// The Speed dial: a quarter to double, with places that are easy to find.
fn tape_speed(x: f32) -> f32 {
    let v = 2f32.powf(x.clamp(0.0, 1.0) * 3.0 - 2.0);
    [0.25, 0.5, 1.0, 2.0].into_iter().find(|s| (v / s - 1.0).abs() < 0.035).unwrap_or(v)
}

#[derive(Clone, PartialEq)]
struct Choice(String);
impl std::fmt::Display for Choice {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Clone, PartialEq)]
struct Named(u64, String);
impl std::fmt::Display for Named {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}

/// Sounds of the synth's, which are what can be blended.
fn blends(label: &str) -> bool {
    !(label.starts_with("Drum kit") || label.starts_with("Sampler"))
        && matches!(super::instrument_from(label), Some(Instrument::Prism { .. }))
}

type Kinds = Vec<(&'static str, bool, Vec<(String, f32)>)>;

/// What a wave's own table is called in the list of those to morph to.
fn wave_s(o: usize) -> String {
    format!("What {} has", studio::waves::NAMES[o])
}

/// What's asked of a sound's filters.
#[derive(Clone, Copy, Debug)]
pub enum FilterDo {
    Of(usize),
    Another,
    TakeOut,
    /// Each hears the whole sound, or the second what the first lets through.
    Beside(bool),
}

/// What a page can be, besides how much: by its name, whether it's that now, and what it sets.
fn kinds(inst: &Instrument, page: Page, pad: usize) -> Kinds {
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
    outline(&audio)
}

/// The same, of a sound file.
fn tape_of(path: Option<&str>) -> Vec<[f32; studio::POINTS]> {
    let read = path.and_then(|p| crate::mine::recording(p, 48000.0).ok());
    read.map_or(vec![], |a| outline(&a.data))
}

fn outline(audio: &[f32]) -> Vec<[f32; studio::POINTS]> {
    // Four lines' worth of points, end to end: finer than one.
    let n = studio::POINTS * 4;
    let step = (audio.len() / n).max(1);
    let mut v: Vec<f32> = audio.chunks(step).take(n).map(|c| c.iter().fold(0f32, |m, x| m.max(x.abs()))).collect();
    v.resize(n, 0.0);
    let peak = v.iter().fold(1e-4f32, |m, x| m.max(*x));
    v.chunks(studio::POINTS).map(|c| std::array::from_fn(|i| c[i] / peak)).collect()
}
