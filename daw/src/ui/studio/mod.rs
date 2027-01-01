// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The Studio: a place to make sounds. A sound is a few pages, each with one living picture and
//! four dials. The picture is the sound (its real wave, its filter, its shape in time), moves
//! with what's played, and can be dragged; the dials turn the same things. A tune can play over
//! and over, so everything's heard as it's turned. What the dials do is src/studio.rs's;
//! the pictures are in pictures.rs, and how it all looks in neon.rs.

mod effects;
mod finding;
mod moving;
mod player;
mod sampling;
mod tape;
mod view;
mod waves;
mod zones;

pub use effects::FilterDo;
pub(super) use finding::Bench;
pub use tape::TapeDo;
pub use zones::ZoneDo;

use std::cell::RefCell;
use std::time::Instant;

use self::tape::{tape, tape_of, tape_speed};
use super::pictures::Lines;
use super::{App, Message};
use crate::audio::Command;
use crate::model::{Instrument, Kind, Track};
use crate::selfplay::Player;
use crate::studio::{self, Looped, Page, Tune, mover, recorded};
use crate::tape::{Layer, Tape};
use crate::waveform::Table;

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
}
