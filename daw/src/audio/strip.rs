// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! A track as it's played: its instrument and effects, the notes it holds, and where its fader was.

use std::collections::VecDeque;

use super::*;

/// Frames it takes to go from being held back by so much to being held back by something else.
const SLIDE: usize = 256;
/// Blocks a strip's modulators are remembered for.
const MODDED: usize = 1024;

/// How late a chain makes a sound: its effects one after another, and of a split's parts the
/// latest (the others are held to be as late). One that's off is passed by, and takes no time.
pub(super) fn late(devs: &mut [(u64, devices::Running)], of: &[crate::model::Device]) -> usize {
    let mut all = 0;
    let mut i = 0;
    let d = |id: u64| of.iter().find(|d| d.id == id);
    while i < devs.len() {
        let from = i;
        let on = d(devs[from].0).is_some_and(|d| d.on);
        if on {
            all += devs[from].1.latency();
        }
        i += 1;
        if devs[from].1.split().is_some() {
            let mut by = [0; crate::effects::PARTS];
            while i < devs.len()
                && let Some(x) = d(devs[i].0)
                && let Some(k) = x.part
            {
                if let Some(b) = by.get_mut(k as usize)
                    && on
                    && x.on
                {
                    *b += devs[i].1.latency();
                }
                i += 1;
            }
            all += devs[from].1.split().map_or(0, |s| s.late(by));
        }
    }
    all
}

/// A split the chain's inside of.
pub(super) struct Side {
    /// Which of the strip's devices it is.
    pub(super) at: usize,
    /// One that's off is passed by, with all that's in it.
    pub(super) on: bool,
    pub(super) parts: usize,
    pub(super) params: [f32; 7],
}

impl Side {
    pub(super) fn close(self, devs: &mut [(u64, devices::Running)], sides: &mut Sides, buf: &mut [f32]) {
        if self.on
            && let Some(s) = devs[self.at].1.split()
        {
            std::mem::swap(&mut s.sides, sides);
            s.join(buf, &self.params);
        }
    }
}

/// An envelope modulator's state.
#[derive(Clone, Copy, Default)]
pub(super) struct Env {
    pub(super) level: f32,
    /// 0 resting, 1 rising, 2 falling to sustain, 3 released.
    pub(super) stage: u8,
    pub(super) held: i32,
}

impl Env {
    pub(super) fn note(&mut self, on: bool) {
        if on {
            self.held += 1;
            self.stage = 1;
        } else {
            self.held = (self.held - 1).max(0);
            if self.held == 0 && self.stage != 0 {
                self.stage = 3;
            }
        }
    }
    pub(super) fn step(&mut self, (a, d, s, r): (f32, f32, f32, f32), dt: f32) -> f32 {
        let s = s.clamp(0.0, 1.0);
        match self.stage {
            1 => {
                self.level += dt / a.max(1e-4);
                if self.level >= 1.0 {
                    self.level = 1.0;
                    self.stage = 2;
                }
            }
            2 => {
                self.level -= dt / d.max(1e-4) * (1.0 - s);
                if self.level <= s {
                    self.level = s;
                    if s <= 0.0 {
                        self.stage = 0;
                    }
                }
            }
            3 => {
                self.level -= dt / r.max(1e-4);
                if self.level <= 0.0 {
                    self.level = 0.0;
                    self.stage = 0;
                }
            }
            _ => {}
        }
        self.level
    }
}

#[derive(Clone, Copy)]
pub(super) struct Held {
    pub(super) key: u8,
    pub(super) start: f64,
    pub(super) end: f64,
}

/// A track's state on the audio thread.
pub(super) struct Strip {
    pub(super) id: u64,
    pub(super) inst: Option<Running>,
    pub(super) devs: Vec<(u64, devices::Running)>,
    pub(super) events: Vec<Event>,
    pub(super) held: Vec<Held>,
    /// What it plays: the song, or a clip from the grid; and what it will.
    pub(super) on: On,
    pub(super) next: Option<Next>,
    /// What it played before, fading out over these frames.
    pub(super) tail: Option<(On, f64, u32)>,
    /// What its clips move this block, and what they last moved and to where.
    pub(super) moves: Vec<(Ctl, f32)>,
    pub(super) moved: Vec<(Ctl, f32)>,
    /// Single notes' bend, pressure and slide this block.
    pub(super) touches: Vec<(u8, Expression, f32)>,
    /// Its note effects, and keys played by hand on their way into them.
    pub(super) chain: Chain,
    pub(super) inbox: Vec<Event>,
    /// Whose notes it plays along with, as of the last block.
    pub(super) hears: Option<Hears>,
    /// Keys it leaves to its layers, a bit each.
    pub(super) leaves: u128,
    /// Keys down on it from the MIDI input, a bit each.
    pub(super) live: u128,
    /// The fader's gains now (left, right), smoothed per block.
    pub(super) gain: [f32; 2],
    pub(super) sends: [f32; MAX_SENDS],
    /// Each send's gain at this block's start and end: the return adds it in with these.
    pub(super) ramps: [(f32, f32); MAX_SENDS],
    /// The parts of a split it's in the middle of.
    pub(super) sides: Sides,
    /// Device parameters, as automation and modulators have them this block.
    pub(super) params: Vec<f32>,
    /// What the watched device heard this block, for the UI.
    pub(super) heard: Vec<f32>,
    /// Seconds a block of this track takes (falling slowly, so a busy one is remembered).
    pub(super) cost: f32,
    /// Instrument values automation last set, so it sets only changes.
    pub(super) auto: Vec<(usize, f32)>,
    /// Envelope modulators, by the modulator's index.
    pub(super) envs: [Env; MAX_MODS],
    /// Each modulator's value this block.
    pub(super) modv: [f32; MAX_MODS],
    /// Each modulator's value a while ago, by the player's clock: for what moves sound that's held back.
    pub(super) modded: VecDeque<(u64, [f32; MAX_MODS])>,
    /// Delay compensation: frames this strip's sound is held back, and the line holding it.
    pub(super) delay: usize,
    pub(super) line: Vec<f32>,
    pub(super) line_at: usize,
    /// How far it was held back before that changed, and the frames left of going from one to the other.
    pub(super) was: (usize, usize),
    /// How late the sound is that its effects and fader are given, in frames.
    pub(super) behind: usize,
}

impl Strip {
    pub(super) fn new(id: u64, rate: f64) -> Strip {
        Strip {
            id,
            inst: None,
            devs: Vec::with_capacity(MAX_DEVICES),
            events: Vec::with_capacity(1024),
            held: Vec::with_capacity(512),
            on: On::Song,
            next: None,
            tail: None,
            moves: Vec::with_capacity(32),
            moved: Vec::with_capacity(32),
            touches: Vec::with_capacity(256),
            chain: Chain::default(),
            hears: None,
            leaves: 0,
            inbox: Vec::with_capacity(1024 + 256),
            live: 0,
            // Not anywhere yet: a fader doesn't come up from nothing when a song begins.
            gain: [f32::NAN; 2],
            sends: [f32::NAN; MAX_SENDS],
            ramps: [(0.0, 0.0); MAX_SENDS],
            sides: std::array::from_fn(|_| vec![]),
            params: vec![0.0; 256],
            heard: Vec::with_capacity(MAX_BLOCK * 2),
            cost: 0.0,
            auto: Vec::with_capacity(64),
            envs: [Env::default(); MAX_MODS],
            modv: [0.0; MAX_MODS],
            modded: VecDeque::with_capacity(MODDED),
            delay: 0,
            line: vec![0.0; most_delay(rate) * 2],
            line_at: 0,
            was: (0, 0),
            behind: 0,
        }
    }

    /// Its plugins are told where the song is: its instrument's, and its effects' for the sound they're given.
    pub(super) fn begin(&mut self, now: crate::wire::Now, then: crate::wire::Now) {
        if let Some(p) = self.inst.as_mut().and_then(|i| i.plugin.as_deref_mut()) {
            p.begin(now);
        }
        for (_, d) in &mut self.devs {
            if let devices::Running::Plugin(p) = d {
                p.begin(then);
            }
        }
    }

    /// Its modulators as they were when the sound that's coming out of the line now was made.
    pub(super) fn modulated(&mut self, clock: u64) -> [f32; MAX_MODS] {
        if self.behind == 0 {
            self.modded.clear();
            return self.modv;
        }
        if self.modded.len() == MODDED {
            self.modded.pop_front();
        }
        self.modded.push_back((clock, self.modv));
        let then = clock.saturating_sub(self.behind as u64);
        while self.modded.get(1).is_some_and(|m| m.0 <= then) {
            self.modded.pop_front();
        }
        self.modded.front().map_or(self.modv, |m| m.1)
    }

    /// Hold it back by this much. One that's playing slides from one to the other, so it doesn't click.
    pub(super) fn hold(&mut self, delay: usize, playing: bool) {
        let delay = delay.min(self.line.len() / 2 - 1);
        if delay != self.delay {
            self.was = (self.delay, if playing { SLIDE } else { 0 });
            self.delay = delay;
        }
    }

    /// The notes its plugins made this block.
    pub(super) fn made(&self) -> impl Iterator<Item = &Event> {
        let inst = self.inst.as_ref().and_then(|i| i.plugin.as_deref());
        let devs = self.devs.iter().filter_map(|(_, d)| match d {
            devices::Running::Plugin(p) => Some(&**p),
            _ => None,
        });
        inst.into_iter().chain(devs).flat_map(|p| p.wired().notes.iter())
    }

    /// One of its instrument's other outputs, this block.
    pub(super) fn out(&self, k: usize) -> Option<&[f32]> {
        self.inst.as_ref()?.plugin.as_ref()?.wired().outs.get(k).map(|o| &o[..])
    }

    /// A key by hand, or let go of outside a block: through its note effects, if it has any.
    pub(super) fn key(&mut self, fx: bool, key: u8, velocity: f32, on: bool) {
        if fx {
            if self.inbox.len() < 256 {
                self.inbox.push(Event { frame: 0, on, key, velocity });
            }
        } else if let Some(i) = &mut self.inst {
            if on { i.note_on(key, velocity) } else { i.note_off(key) }
        }
    }

    /// Keep only the moves that change something, and put back what no clip moves any more.
    pub(super) fn settle(&mut self) {
        let inst = &self.inst;
        let rest = |ctl: Ctl| inst.as_ref().map_or(ctl.rest(), |i| i.rest(ctl));
        let mut i = 0;
        while i < self.moved.len() {
            let (ctl, v) = self.moved[i];
            if self.moves.iter().any(|m| m.0 == ctl) {
                i += 1;
                continue;
            }
            self.moved.swap_remove(i);
            if v != rest(ctl) {
                self.moves.push((ctl, rest(ctl)));
            }
        }
        let moved = &mut self.moved;
        self.moves.retain(|(ctl, v)| match moved.iter_mut().find(|m| m.0 == *ctl) {
            Some(m) => std::mem::replace(&mut m.1, *v) != *v,
            None => {
                if *v != rest(*ctl) && moved.len() < moved.capacity() {
                    moved.push((*ctl, *v));
                }
                true
            }
        });
    }

    /// Nothing plays: what clips moved goes back to rest.
    pub(super) fn rest(&mut self) {
        for (ctl, _) in self.moved.drain(..) {
            if let Some(i) = &mut self.inst {
                i.control(ctl, i.rest(ctl));
            }
        }
    }

    /// A note shorter than the block ends in it too. One that would end on the frame it starts ends a block
    /// later, at its first frame.
    pub(super) fn end_early(&mut self, block: Block) {
        let mut i = 0;
        while i < self.held.len() {
            let h = self.held[i];
            let after_start = h.start < block.b0 || block.offset(h.end) > block.offset(h.start);
            if block.frame(h.end) < block.end() && after_start && self.events.len() < self.events.capacity() {
                self.events.push(Event { frame: block.offset(h.end), on: false, key: h.key, velocity: 0.0 });
                self.held.swap_remove(i);
            } else {
                i += 1;
            }
        }
    }

    /// The same for a script's, which may have been ended already.
    pub(super) fn end_in(&mut self, block: Block) {
        let mut i = 0;
        while i < self.held.len() {
            let h = self.held[i];
            let end = block.offset(h.end);
            let ends_here = h.start >= block.b0 && end > block.offset(h.start) && block.frame(h.end) < block.end();
            if ends_here && self.events.len() < self.events.capacity() {
                if !self.events.iter().any(|e| !e.on && e.key == h.key && e.frame == end) {
                    self.events.push(Event { frame: end, on: false, key: h.key, velocity: 0.0 });
                }
                self.held.swap_remove(i);
            } else {
                i += 1;
            }
        }
    }

    /// The bends and pedals drawn in a clip, this far into it.
    pub(super) fn move_with(&mut self, clip: &Clip, into: f64) {
        for m in &clip.moved {
            if let Some(v) = along(&m.points, clip.content_at(into))
                && self.moves.len() < self.moves.capacity()
            {
                self.moves.push((m.ctl, v));
            }
        }
    }

    /// A note's own bend, pressure and slide, if it's sounding. `s`: where it starts in the song.
    pub(super) fn touch_with(&mut self, note: &Note, s: f64, block: Block) {
        let Some(touch) = note.touch.as_ref().filter(|_| s < block.b1 && s + note.length > block.b0) else { return };
        for what in Expression::ALL {
            if let Some(v) = along(touch.of(what), (block.b0 - s).max(0.0))
                && self.touches.len() < self.touches.capacity()
            {
                self.touches.push((note.key, what, v));
            }
        }
    }

    /// Late by as much as the slowest track is, so that they're all together.
    pub(super) fn wait(&mut self, buf: &mut [f32]) {
        let len = self.line.len() / 2;
        for f in buf.chunks_exact_mut(2) {
            let w = self.line_at;
            self.line[w * 2] = f[0];
            self.line[w * 2 + 1] = f[1];
            let back = |by: usize| {
                let r = (w + len - by) % len;
                [self.line[r * 2], self.line[r * 2 + 1]]
            };
            let mut out = back(self.delay);
            let (was, left) = self.was;
            if left > 0 {
                let k = left as f32 / SLIDE as f32;
                let old = back(was);
                out = [out[0] + (old[0] - out[0]) * k, out[1] + (old[1] - out[1]) * k];
                self.was.1 -= 1;
            }
            f.copy_from_slice(&out);
            self.line_at = (w + 1) % len;
        }
    }
}
