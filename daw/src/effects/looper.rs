// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The looper, and what its card in the window knows of it.

use std::collections::HashMap;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::atomic::{AtomicU32, AtomicU64};
use std::sync::{Arc, Mutex, Weak};

use super::{At, LOOPS, db, pick, slew};

/// What a looper's asked to do.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(u32)]
pub enum Ask {
    Nothing,
    Record,
    Play,
    Stop,
    Clear,
}

/// What it's doing.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
#[repr(u32)]
pub enum Doing {
    #[default]
    Empty,
    /// For the next beat to start on.
    Waiting,
    Recording,
    Playing,
    /// Recording over what's there.
    Adding,
    Stopped,
}

/// The looper's buttons and what it shows: shared by the window and the player.
pub struct Face {
    ask: AtomicU32,
    doing: AtomicU32,
    /// How far through its loop (0..1, f32 bits).
    way: AtomicU32,
    /// Frames in the loop, and beats (f32 bits).
    len: AtomicU32,
    beats: AtomicU32,
    /// The song's beat its start falls on (f64 bits).
    from: AtomicU64,
    /// The loop itself (f32 bits, so the window can read it while it plays).
    sound: Vec<AtomicU32>,
}

/// The longest loop there's room for, in seconds.
pub const LONGEST: f32 = 40.0;

static FACES: Mutex<Option<HashMap<u64, Vec<Weak<Face>>>>> = Mutex::new(None);

/// The looper running for a device, if one is.
pub fn looper(device: u64) -> Option<Arc<Face>> {
    FACES.lock().unwrap().as_ref()?.get(&device)?.iter().rev().find_map(|f| f.upgrade())
}

impl Face {
    pub(super) fn new(rate: f32) -> Face {
        Face {
            ask: AtomicU32::new(0),
            doing: AtomicU32::new(0),
            way: AtomicU32::new(0),
            len: AtomicU32::new(0),
            beats: AtomicU32::new(0),
            from: AtomicU64::new(0),
            sound: (0..(rate * LONGEST) as usize * 2).map(|_| AtomicU32::new(0)).collect(),
        }
    }
    pub fn ask(&self, a: Ask) {
        self.ask.store(a as u32, Relaxed);
    }
    pub fn doing(&self) -> Doing {
        use Doing::*;
        [Empty, Waiting, Recording, Playing, Adding, Stopped][self.doing.load(Relaxed).min(5) as usize]
    }
    pub fn way(&self) -> f32 {
        f32::from_bits(self.way.load(Relaxed))
    }
    /// The loop as it is now, how many beats it is, and the song's beat it starts on.
    pub fn take(&self) -> Option<(Vec<f32>, f32, f64)> {
        let n = self.len.load(Relaxed) as usize * 2;
        (n > 0).then(|| {
            let sound = self.sound[..n].iter().map(|x| f32::from_bits(x.load(Relaxed))).collect();
            (sound, f32::from_bits(self.beats.load(Relaxed)), f64::from_bits(self.from.load(Relaxed)))
        })
    }
}

pub struct Looper {
    pub face: Arc<Face>,
    rate: f32,
    doing: Doing,
    /// Where in the loop it is, and the loop's length in frames.
    here: usize,
    len: usize,
    beats: f64,
    from: f64,
    bpm: f32,
    heard: f32,
    adding: f32,
}

impl Looper {
    pub(super) fn new(rate: f32) -> Looper {
        Looper {
            face: Arc::new(Face::new(rate)),
            rate,
            doing: Doing::Empty,
            here: 0,
            len: 0,
            beats: 4.0,
            from: 0.0,
            bpm: 120.0,
            heard: 0.0,
            adding: 0.0,
        }
    }
    /// Its buttons are this device's.
    pub fn is(&self, device: u64) {
        let mut all = FACES.lock().unwrap();
        let v = all.get_or_insert_with(HashMap::new).entry(device).or_default();
        v.retain(|f| f.strong_count() > 0);
        v.push(Arc::downgrade(&self.face));
    }
    pub(super) fn process(&mut self, io: &mut [f32], p: &[f32], at: At) {
        use Doing::*;
        let ask = self.face.ask.swap(0, Relaxed);
        self.doing = match (ask, self.doing) {
            (1, Empty) => Waiting,
            (1, Playing | Stopped) => Adding,
            (1, Adding) => Playing,
            (2, Playing | Adding | Stopped) => Playing,
            (3, Playing | Adding) => Stopped,
            // One it's still making is given up.
            (3 | 4, Waiting | Recording) | (4, _) => Empty,
            (_, d) => d,
        };
        // It keeps its place in the song, wherever the song's started from.
        if let (Some(b), Playing | Adding | Stopped) = (at.beat, self.doing)
            && (at.bpm - self.bpm).abs() < 0.01
        {
            let due = ((b - self.from).rem_euclid(self.beats) / self.beats * self.len as f64) as usize % self.len;
            let off = due.abs_diff(self.here);
            if off.min(self.len - off) > (self.rate * 0.01) as usize {
                self.here = due;
                self.heard = 0.0;
            }
        }
        let k = slew(4.0, self.rate);
        let level = db(p[1]);
        for (i, f) in io.chunks_exact_mut(2).enumerate() {
            if self.doing == Waiting {
                // On the beat if the song's playing, or as soon as there's something to hear.
                let b = at.beat.map(|b| b + i as f64 * at.step);
                let go = match b {
                    Some(b) => b >= 0.0 && (b + at.step).floor() > b.floor() || b.fract() < at.step,
                    None => f[0].abs().max(f[1].abs()) > 0.003,
                };
                if go {
                    self.beats = pick(LOOPS, p[0]);
                    self.len = ((self.beats / at.step).round() as usize).min(self.face.sound.len() / 2);
                    self.beats = self.len as f64 * at.step;
                    self.from = b.unwrap_or(0.0).round();
                    self.bpm = at.bpm;
                    self.here = 0;
                    self.doing = Recording;
                }
            }
            if matches!(self.doing, Empty | Waiting) {
                self.heard = 0.0;
                self.adding = 0.0;
                continue;
            }
            let at = self.here * 2;
            let s = &self.face.sound[at..at + 2];
            if self.doing == Recording {
                s[0].store(f[0].to_bits(), Relaxed);
                s[1].store(f[1].to_bits(), Relaxed);
            } else {
                self.heard += (if self.doing == Stopped { 0.0 } else { 1.0 } - self.heard) * k;
                self.adding += (if self.doing == Adding { 1.0 } else { 0.0 } - self.adding) * k;
                for c in 0..2 {
                    let was = f32::from_bits(s[c].load(Relaxed));
                    if self.adding > 1e-4 {
                        s[c].store((was + f[c] * self.adding).to_bits(), Relaxed);
                    }
                    f[c] += was * self.heard * level;
                }
            }
            self.here += 1;
            if self.here >= self.len {
                self.here = 0;
                if self.doing == Recording {
                    self.doing = Playing;
                    self.heard = 1.0;
                }
            }
        }
        let f = &self.face;
        f.doing.store(self.doing as u32, Relaxed);
        let whole = !matches!(self.doing, Empty | Waiting | Recording);
        f.len.store(if whole { self.len as u32 } else { 0 }, Relaxed);
        f.beats.store((self.beats as f32).to_bits(), Relaxed);
        f.from.store(self.from.to_bits(), Relaxed);
        let way = if self.len > 0 && self.doing != Empty { self.here as f32 / self.len as f32 } else { 0.0 };
        f.way.store(way.to_bits(), Relaxed);
    }
}
