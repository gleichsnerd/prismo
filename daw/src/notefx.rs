// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Note effects: what a track's notes go through before its instrument plays them. An
//! arpeggiator, chords, a scale to keep to, and so on, one after another. They hear clips and
//! keyboards alike, and nothing in the clip changes.

use serde::{Deserialize, Serialize};

/// The most a track has in a row.
pub const MOST: usize = 8;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NoteFx {
    pub id: u64,
    #[serde(default = "yes")]
    pub on: bool,
    pub does: Does,
}

fn yes() -> bool {
    true
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Order {
    #[default]
    Up,
    Down,
    /// Up, then down again.
    There,
    /// As they were pressed.
    Played,
    Random,
    /// All of them at once.
    Together,
}

impl Order {
    pub const ALL: [Order; 6] = [Order::Up, Order::Down, Order::There, Order::Played, Order::Random, Order::Together];
}

impl std::fmt::Display for Order {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Order::Up => "Up",
            Order::Down => "Down",
            Order::There => "Up and down",
            Order::Played => "As played",
            Order::Random => "Random",
            Order::Together => "All at once",
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Does {
    /// The held keys one after another: a step every `rate` beats, each `gate` of a step long.
    Arp {
        order: Order,
        rate: f64,
        gate: f64,
        octaves: u8,
    },
    /// Each note a chord: semitones from it.
    Chord {
        notes: Vec<i8>,
    },
    /// Notes outside the scale go to the nearest one in it.
    Scale {
        root: u8,
        scale: usize,
    },
    /// Every note this long, in beats.
    Length {
        beats: f64,
    },
    /// Harder or softer by this much (-1 .. 1), and by chance by up to `random`
    Velocity {
        add: f32,
        random: f32,
    },
    /// Now and then a note moves by up to so many semitones.
    Random {
        chance: f32,
        range: u8,
    },
    Pitch {
        semitones: i8,
    },
}

impl Does {
    /// Each of them, as it's added.
    pub fn all() -> [Does; 7] {
        [
            Does::Arp { order: Order::Up, rate: 0.25, gate: 0.5, octaves: 1 },
            Does::Chord { notes: vec![0, 4, 7] },
            Does::Scale { root: 0, scale: 1 },
            Does::Length { beats: 0.25 },
            Does::Velocity { add: 0.0, random: 0.2 },
            Does::Random { chance: 0.3, range: 12 },
            Does::Pitch { semitones: 12 },
        ]
    }
    pub fn name(&self) -> &'static str {
        match self {
            Does::Arp { .. } => "Arpeggiator",
            Does::Chord { .. } => "Chord",
            Does::Scale { .. } => "Scale",
            Does::Length { .. } => "Note length",
            Does::Velocity { .. } => "Velocity",
            Does::Random { .. } => "Random",
            Does::Pitch { .. } => "Pitch",
        }
    }
    pub fn words(&self) -> &'static str {
        match self {
            Does::Arp { .. } => "Hold a chord, and it plays the notes one after another",
            Does::Chord { .. } => "Play one key, and hear a chord",
            Does::Scale { .. } => "Keeps every note in a scale, so none is wrong",
            Does::Length { .. } => "Makes every note the same length",
            Does::Velocity { .. } => "Notes harder or softer, or a little different each time",
            Does::Random { .. } => "Now and then, a different note",
            Does::Pitch { .. } => "Notes higher or lower",
        }
    }
}

/// A key going down or coming up, `frame` into the block.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Key {
    pub frame: u32,
    pub on: bool,
    pub key: u8,
    pub velocity: f32,
}

/// Where a block is: its beat, how many beats a frame is, how long it is, and frames so far.
#[derive(Clone, Copy, Debug)]
pub struct At {
    pub beat: f64,
    pub per_frame: f64,
    pub n: u32,
    pub clock: u64,
}

/// One effect running: what's down, and what it's to let go of.
struct State {
    id: u64,
    /// Keys down, in the order pressed: the key, how hard, and what it sounds as.
    down: Vec<(u8, f32, [u8; 8], u8)>,
    /// Keys to let go of, at these frames of the clock.
    ends: Vec<(u64, u8)>,
    step: u64,
    /// The arpeggiator's steps are counted from here when the song isn't playing.
    from: f64,
    seed: u64,
}

impl State {
    fn new() -> State {
        State {
            id: 0,
            down: Vec::with_capacity(128),
            ends: Vec::with_capacity(256),
            step: 0,
            from: 0.0,
            seed: 0x9E37_79B9_7F4A_7C15,
        }
    }
    fn clear(&mut self) {
        self.down.clear();
        self.ends.clear();
        self.step = 0;
    }
    fn chance(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        (self.seed >> 40) as f32 / (1u64 << 24) as f32
    }
}

/// A track's note effects, running. Nothing is allocated once it's made.
pub struct Chain {
    states: Vec<State>,
    a: Vec<Key>,
    b: Vec<Key>,
    /// Is there anything in it?
    busy: bool,
}

impl Default for Chain {
    fn default() -> Self {
        Chain {
            states: (0..MOST).map(|_| State::new()).collect(),
            a: Vec::with_capacity(1024),
            b: Vec::with_capacity(1024),
            busy: false,
        }
    }
}

fn put(out: &mut Vec<Key>, k: Key) {
    if out.len() < out.capacity() {
        out.push(k);
    }
}

fn moved(key: u8, by: i32) -> u8 {
    // By octaves back into range, rather than onto one edge note.
    let mut k = key as i32 + by;
    while k > 127 {
        k -= 12;
    }
    while k < 0 {
        k += 12;
    }
    k as u8
}

impl Chain {
    /// Forget everything held (what sounds is being stopped by other means).
    pub fn clear(&mut self) {
        self.states.iter_mut().for_each(State::clear);
        self.busy = false;
    }

    /// Is it still to let go of something?
    pub fn busy(&self) -> bool {
        self.busy
    }

    /// Are these the effects it's been running? If not, it starts afresh: true.
    pub fn changed(&mut self, fx: &[NoteFx]) -> bool {
        let ids = || fx.iter().filter(|f| f.on).take(MOST).map(|f| f.id).chain(std::iter::repeat(0)).take(MOST);
        if self.states.iter().map(|s| s.id).eq(ids()) {
            return false;
        }
        for (s, id) in self.states.iter_mut().zip(ids()) {
            s.clear();
            s.id = id;
        }
        self.busy = false;
        true
    }

    /// A block's keys through the effects. `playing`: the song is, so steps keep to its beats.
    pub fn run(&mut self, fx: &[NoteFx], keys: &[Key], at: At, playing: bool) -> &[Key] {
        self.a.clear();
        self.a.extend(keys.iter().take(self.a.capacity()));
        for (f, s) in fx.iter().filter(|f| f.on).zip(&mut self.states) {
            self.b.clear();
            one(&f.does, s, &self.a, &mut self.b, at, playing);
            // A key comes up before one goes down.
            self.b.sort_unstable_by_key(|k| (k.frame, k.on));
            std::mem::swap(&mut self.a, &mut self.b);
        }
        self.busy = self.states.iter().any(|s| !s.down.is_empty() || !s.ends.is_empty());
        &self.a
    }
}

fn one(does: &Does, s: &mut State, keys: &[Key], out: &mut Vec<Key>, at: At, playing: bool) {
    // What's due to end in this block.
    s.ends.retain(|(when, key)| {
        let due = *when < at.clock + at.n as u64;
        if due {
            put(out, Key { frame: when.saturating_sub(at.clock) as u32, on: false, key: *key, velocity: 0.0 });
        }
        !due
    });
    if let Does::Arp { order, rate, gate, octaves } = does {
        arp(s, keys, out, at, playing, (*order, rate.max(1.0 / 32.0), *gate, *octaves));
        return;
    }
    for k in keys {
        if let Does::Length { beats } = does {
            if !k.on {
                continue;
            }
            // The same key again lets go of itself first.
            if let Some(i) = s.ends.iter().position(|e| e.1 == k.key) {
                s.ends.swap_remove(i);
                put(out, Key { on: false, velocity: 0.0, ..*k });
            }
            put(out, *k);
            let long = ((beats / at.per_frame) as u64).max(1);
            if s.ends.len() < s.ends.capacity() {
                s.ends.push((at.clock + k.frame as u64 + long, k.key));
            }
            continue;
        }
        // A key that goes down twice came up in between, whether or not it said so.
        if !k.on || s.down.iter().any(|d| d.0 == k.key) {
            // Up goes to whatever down became.
            if let Some(i) = s.down.iter().position(|d| d.0 == k.key) {
                let (.., sounds, n) = s.down.remove(i);
                for key in &sounds[..n as usize] {
                    // Unless another key is holding that note too.
                    if !s.down.iter().any(|d| d.2[..d.3 as usize].contains(key)) {
                        put(out, Key { key: *key, on: false, ..*k });
                    }
                }
            }
        }
        if !k.on {
            continue;
        }
        let mut sounds = [k.key; 8];
        let mut n = 1;
        let mut velocity = k.velocity;
        match does {
            Does::Chord { notes } => {
                n = 0;
                for by in notes.iter().take(8) {
                    let key = k.key as i32 + *by as i32;
                    if (0..=127).contains(&key) && !sounds[..n].contains(&(key as u8)) {
                        sounds[n] = key as u8;
                        n += 1;
                    }
                }
            }
            Does::Scale { root, scale } => {
                let mask = &crate::ui::roll::SCALES[(*scale).min(crate::ui::roll::SCALES.len() - 1)].1;
                let inside = |k: i32| mask[(k - *root as i32).rem_euclid(12) as usize];
                let near = (0..12).flat_map(|d| [-d, d]).find(|d| inside(k.key as i32 + d)).unwrap_or(0);
                sounds[0] = moved(k.key, near);
            }
            Does::Velocity { add, random } => {
                let by = (s.chance() * 2.0 - 1.0) * random;
                velocity = (velocity + add + by).clamp(1.0 / 127.0, 1.0);
            }
            Does::Random { chance, range } => {
                if s.chance() < *chance {
                    let by = (s.chance() * (2 * *range as i32 + 1) as f32) as i32 - *range as i32;
                    sounds[0] = moved(k.key, by);
                }
            }
            Does::Pitch { semitones } => sounds[0] = moved(k.key, *semitones as i32),
            Does::Arp { .. } | Does::Length { .. } => {}
        }
        if s.down.len() < s.down.capacity() {
            s.down.push((k.key, velocity, sounds, n as u8));
        }
        for key in &sounds[..n] {
            put(out, Key { key: *key, velocity, ..*k });
        }
    }
}

fn arp(s: &mut State, keys: &[Key], out: &mut Vec<Key>, at: At, playing: bool, set: (Order, f64, f64, u8)) {
    let (order, rate, gate, octaves) = set;
    // The song's beats, or if it isn't playing, a count of our own.
    let b0 = if playing { at.beat } else { at.clock as f64 * at.per_frame };
    let mut i = 0;
    let mut f = 0u32;
    while f < at.n {
        let next = keys.get(i).map_or(at.n, |k| k.frame.min(at.n - 1));
        if next > f || i >= keys.len() {
            // The steps before the next key.
            let to = if i >= keys.len() { at.n } else { next };
            let base = if playing { 0.0 } else { s.from };
            let mut k = ((b0 + f as f64 * at.per_frame - base) / rate - 1e-6).ceil();
            loop {
                let frame = ((base + k * rate - b0) / at.per_frame - 1e-6).ceil().max(0.0) as u32;
                if frame >= to {
                    break;
                }
                if frame >= f {
                    step(s, out, at, frame, order, octaves, rate * gate);
                }
                k += 1.0;
            }
            f = to;
            continue;
        }
        let k = keys[i];
        i += 1;
        if k.on {
            if s.down.is_empty() {
                s.step = 0;
                if !playing {
                    // It starts when you do.
                    s.from = b0 + k.frame as f64 * at.per_frame;
                }
            }
            if s.down.len() < s.down.capacity() && !s.down.iter().any(|d| d.0 == k.key) {
                s.down.push((k.key, k.velocity, [k.key; 8], 1));
            }
        } else {
            s.down.retain(|d| d.0 != k.key);
        }
    }
}

fn step(s: &mut State, out: &mut Vec<Key>, at: At, frame: u32, order: Order, octaves: u8, long: f64) {
    let n = s.down.len();
    if n == 0 {
        return;
    }
    let octaves = octaves.clamp(1, 4) as usize;
    let all = n * octaves;
    // The `i`th of them from the bottom, without sorting what's held.
    let nth = |s: &State, i: usize| {
        let (o, i) = (i / n, i % n);
        let d = if matches!(order, Order::Played) {
            s.down[i]
        } else {
            let below = |k: u8| s.down.iter().filter(|d| d.0 < k).count();
            *s.down.iter().find(|d| below(d.0) == i).unwrap_or(&s.down[0])
        };
        (moved(d.0, 12 * o as i32), d.1)
    };
    let i = s.step as usize;
    s.step += 1;
    let mut sound = |s: &mut State, (key, velocity): (u8, f32)| {
        if let Some(e) = s.ends.iter().position(|e| e.1 == key) {
            s.ends.swap_remove(e);
            put(out, Key { frame, on: false, key, velocity: 0.0 });
        }
        put(out, Key { frame, on: true, key, velocity });
        let long = ((long / at.per_frame) as u64).max(1);
        if s.ends.len() < s.ends.capacity() {
            s.ends.push((at.clock + frame as u64 + long, key));
        }
    };
    let which = match order {
        Order::Together => {
            for k in 0..n {
                let (key, v) = nth(s, k);
                sound(s, (moved(key, 12 * (i % octaves) as i32), v));
            }
            return;
        }
        Order::Up | Order::Played => i % all,
        Order::Down => all - 1 - i % all,
        Order::There => {
            // The ends aren't played twice.
            let round = (2 * all).saturating_sub(2).max(1);
            let k = i % round;
            if k < all { k } else { round - k }
        }
        Order::Random => (s.chance() * all as f32) as usize % all,
    };
    let k = nth(s, which);
    sound(s, k);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fx(does: Does) -> Vec<NoteFx> {
        vec![NoteFx { id: 1, on: true, does }]
    }

    /// Two seconds at 120 BPM and 48 kHz in small blocks, with keys at these frames; what went
    /// down, and when.
    fn play(fx: &[NoteFx], keys: &[(u64, u8, bool)], playing: bool) -> Vec<(u64, u8)> {
        let mut c = Chain::default();
        c.changed(fx);
        let (n, per_frame) = (100u32, 2.0 / 48000.0);
        let mut down = [0i32; 128];
        let mut out = vec![];
        for b in 0..960u64 {
            let clock = b * n as u64;
            let now: Vec<Key> = keys
                .iter()
                .filter(|k| k.0 >= clock && k.0 < clock + n as u64)
                .map(|k| Key { frame: (k.0 - clock) as u32, key: k.1, on: k.2, velocity: 0.8 })
                .collect();
            let at = At { beat: clock as f64 * per_frame, per_frame, n, clock };
            for k in c.run(fx, &now, at, playing) {
                assert!(k.frame < n);
                down[k.key as usize] = if k.on { 1 } else { 0 };
                if k.on {
                    out.push((clock + k.frame as u64, k.key));
                }
            }
        }
        assert!(down.iter().all(|d| *d == 0), "every note ends");
        assert!(!c.busy());
        out
    }

    #[test]
    fn the_arpeggiator_keeps_time() {
        let does = |order, octaves| fx(Does::Arp { order, rate: 0.25, gate: 0.5, octaves });
        // Three keys from the start for a beat: four steps of a sixteenth.
        let held =
            [(0, 64, true), (0, 60, true), (0, 67, true), (23990, 64, false), (23990, 60, false), (23990, 67, false)];
        let up = play(&does(Order::Up, 1), &held, true);
        assert_eq!(up, [(0, 60), (6000, 64), (12000, 67), (18000, 60)]);
        let keys = |o, n| play(&does(o, n), &held, true).iter().map(|k| k.1).collect::<Vec<_>>();
        assert_eq!(keys(Order::Down, 1), [67, 64, 60, 67]);
        assert_eq!(keys(Order::Played, 1), [64, 60, 67, 64]);
        assert_eq!(keys(Order::There, 1), [60, 64, 67, 64]);
        assert_eq!(keys(Order::Up, 2), [60, 64, 67, 72]);
        assert_eq!(keys(Order::Together, 1).len(), 12);
        // Late, it waits for the next step while the song plays, and starts at once if not.
        let late = [(100, 60, true), (13000, 60, false)];
        assert_eq!(play(&does(Order::Up, 1), &late, true), [(6000, 60), (12000, 60)]);
        assert_eq!(play(&does(Order::Up, 1), &late, false), [(100, 60), (6100, 60), (12100, 60)]);
    }

    #[test]
    fn chords_scales_and_lengths() {
        let one = [(0, 61, true), (5000, 61, false)];
        assert_eq!(play(&fx(Does::Chord { notes: vec![0, 4, 7] }), &one, true).len(), 3);
        // C#, in C minor, is C; and two keys on one note don't cut each other off.
        let near = play(&fx(Does::Scale { root: 0, scale: 1 }), &one, true);
        assert_eq!(near, [(0, 60)]);
        play(
            &fx(Does::Scale { root: 0, scale: 1 }),
            &[(0, 60, true), (10, 61, true), (20, 60, false), (30, 61, false)],
            true,
        );
        assert_eq!(play(&fx(Does::Length { beats: 1.0 }), &one, true), [(0, 61)]);
        assert_eq!(play(&fx(Does::Pitch { semitones: 100 }), &one, true)[0].1 % 12, (61 + 100) % 12);
        // One into the next: a chord from one key, played one note at a time.
        let mut both = fx(Does::Chord { notes: vec![0, 4, 7] });
        both.push(NoteFx { id: 2, ..fx(Does::Arp { order: Order::Up, rate: 0.25, gate: 0.5, octaves: 1 })[0].clone() });
        let k: Vec<u8> = play(&both, &[(0, 60, true), (17000, 60, false)], true).iter().map(|k| k.1).collect();
        assert_eq!(k, [60, 64, 67]);
    }

    #[test]
    fn anything_ends() {
        // Every effect at once, played at random.
        let all: Vec<NoteFx> =
            Does::all().into_iter().enumerate().map(|(i, does)| NoteFx { id: i as u64 + 1, on: true, does }).collect();
        for skip in 0..all.len() {
            let mut some = all.clone();
            some[skip].on = false;
            let mut keys = vec![];
            for i in 0..200u64 {
                let k = (i * 37 % 128) as u8;
                keys.push((i * 173 % 60000, k, true));
                keys.push((i * 173 % 60000 + 900 + i * 7, k, false));
            }
            keys.sort_by_key(|k| (k.0, k.2));
            play(&some, &keys, skip % 2 == 0);
        }
    }
}
