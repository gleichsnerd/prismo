// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! What goes between the player and a plugin besides its notes and its main sound: where the
//! song is, the sound of its other outputs, and the notes it makes itself. The same for every
//! format, and for one in a process of its own.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::notefx::Key as Event;

/// The most outputs besides the first that are carried (each a stereo pair).
pub const OUTS: usize = 31;
/// The most notes a plugin makes in a block that are carried.
pub const NOTES: usize = 256;

/// Where the song is, for a plugin that keeps time with it.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Now {
    pub tempo: f64,
    pub beat: f64,
    /// Beats a frame (as it plays: 0 while it's stopped).
    pub per_frame: f64,
    /// The beat this bar starts on, and which bar that is, from 0.
    pub bar: f64,
    pub bars: i32,
    pub num: u16,
    pub den: u16,
    /// Not a bool: this crosses to another process.
    pub playing: u32,
}

impl Default for Now {
    fn default() -> Now {
        Now { tempo: 120.0, beat: 0.0, per_frame: 0.0, bar: 0.0, bars: 0, num: 4, den: 4, playing: 0 }
    }
}

impl Now {
    /// That, some frames on.
    pub fn on(self, frames: usize) -> Now {
        Now { beat: self.beat + self.per_frame * frames as f64, ..self }
    }
}

/// What a plugin has besides its main sound.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Offers {
    /// Its other outputs, by name.
    pub outs: Vec<String>,
    /// It makes notes
    pub notes: bool,
}

/// One block's worth of all that. It's filled as the block's played, which can be in pieces.
pub struct Wire {
    pub now: Now,
    /// Frames of the block played so far.
    pub at: usize,
    /// Stereo interleaved, a block long each.
    pub outs: Vec<Vec<f32>>,
    pub notes: Vec<Event>,
    /// Where it says which of its controls were moved in its window, if that's how it does (CLAP).
    pub moved: Option<rtrb::Producer<(u32, f64)>>,
}

impl Wire {
    pub fn new(outs: usize, block: usize) -> Wire {
        Wire {
            now: Now::default(),
            at: 0,
            outs: vec![vec![0.0; 2 * block]; outs.min(OUTS)],
            notes: Vec::with_capacity(NOTES),
            moved: None,
        }
    }

    /// Another block starts here.
    pub fn begin(&mut self, now: Now) {
        self.now = now;
        self.at = 0;
        self.notes.clear();
        self.outs.iter_mut().for_each(|o| o.fill(0.0));
    }

    /// Where the song is at the piece that's next.
    pub fn here(&self) -> Now {
        self.now.on(self.at)
    }

    /// A note it made, `frame` into the piece being played.
    pub fn note(&mut self, frame: u32, on: bool, key: i16, velocity: f32) {
        push(&mut self.notes, self.at, frame, on, key, velocity);
    }

    /// A piece of `n` frames has been played: keep what the other outputs had.
    pub fn played(&mut self, ports: &Ports, n: usize) {
        for (k, out) in self.outs.iter_mut().enumerate() {
            for (i, f) in out.chunks_exact_mut(2).skip(self.at).take(n).enumerate() {
                (f[0], f[1]) = ports.get(k + 1, i);
            }
        }
        self.at += n;
    }
}

/// Controls moved in a plugin's own window, by their ids, kept until they've been let go of: the song
/// takes each move as a whole, and never answers one that's still going on.
#[derive(Default)]
pub struct Moves(Mutex<Going>);

/// What's been moved, and when last.
type Going = (Vec<(u32, f64)>, Option<Instant>);

/// How long a control rests before it's been let go of.
const REST: Duration = Duration::from_millis(200);

impl Moves {
    pub fn put(&self, id: u32, v: f64) {
        let mut m = self.0.lock().unwrap();
        match m.0.iter_mut().find(|x| x.0 == id) {
            Some(x) => x.1 = v,
            None => m.0.push((id, v)),
        }
        m.1 = Some(Instant::now());
    }
    /// Those that have come to rest, where they did.
    pub fn take(&self) -> Vec<(u32, f64)> {
        let mut m = self.0.lock().unwrap();
        if m.1.is_none_or(|t| t.elapsed() < REST) {
            return vec![];
        }
        m.1 = None;
        std::mem::take(&mut m.0)
    }
}

/// Add a note to those made this block, if it's one and there's room.
pub fn push(to: &mut Vec<Event>, at: usize, frame: u32, on: bool, key: i16, velocity: f32) {
    // One that hits at nothing is a key coming up, as MIDI has it.
    let on = on && velocity > 0.0;
    if (0..128).contains(&key) && to.len() < to.capacity() {
        let velocity = if on { velocity.min(1.0) } else { 0.0 };
        to.push(Event { frame: at as u32 + frame, on, key: key as u8, velocity });
    }
}

/// The same from MIDI's three bytes (others than notes are left).
pub fn midi(b: [u8; 3]) -> Option<(bool, i16, f32)> {
    match b[0] & 0xf0 {
        0x90 => Some((b[2] > 0, b[1] as i16, b[2] as f32 / 127.0)),
        0x80 => Some((false, b[1] as i16, 0.0)),
        _ => None,
    }
}

/// A plugin's inputs or its outputs: all of them, with the channels each has, as every format
/// asks for them, and pointers to those that stay put.
pub struct Ports {
    channels: Vec<Vec<f32>>,
    pointers: Vec<*mut f32>,
    /// Each port's first channel, and how many it has.
    ports: Vec<(usize, usize)>,
}
unsafe impl Send for Ports {}

impl Ports {
    pub fn new(counts: &[usize], block: usize) -> Ports {
        let mut ports = vec![];
        let mut first = 0;
        for &c in counts {
            ports.push((first, c));
            first += c;
        }
        let mut channels = vec![vec![0f32; block]; first];
        let pointers = channels.iter_mut().map(|c| c.as_mut_ptr()).collect();
        Ports { channels, pointers, ports }
    }
    pub fn len(&self) -> usize {
        self.ports.len()
    }
    pub fn is_empty(&self) -> bool {
        self.ports.is_empty()
    }
    /// A port's channels, as C has them: a list of pointers, and how many.
    pub fn of(&mut self, k: usize) -> (*mut *mut f32, usize) {
        let (first, n) = self.ports[k];
        (self.pointers[first..].as_mut_ptr(), n)
    }
    pub fn clear(&mut self, n: usize) {
        for c in &mut self.channels {
            c[..n].fill(0.0);
        }
    }
    /// A frame of a port: its first two channels, or its only one on both sides.
    pub fn get(&self, k: usize, i: usize) -> (f32, f32) {
        match self.ports.get(k) {
            Some(&(first, n)) if n > 0 => (self.channels[first][i], self.channels[first + 1.min(n - 1)][i]),
            _ => (0.0, 0.0),
        }
    }
    pub fn set(&mut self, k: usize, i: usize, l: f32, r: f32) {
        match self.ports.get(k) {
            Some(&(c, 1)) => self.channels[c][i] = 0.5 * (l + r),
            Some(&(c, n)) if n > 1 => {
                self.channels[c][i] = l;
                self.channels[c + 1][i] = r;
            }
            _ => {}
        }
    }
}

/// What a plugin calls an output, or its number.
pub fn named(name: &str, k: usize) -> String {
    let name = name.trim();
    if name.is_empty() { format!("Output {}", k + 1) } else { name.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ports_of_any_width() {
        let mut p = Ports::new(&[2, 1, 0, 6], 8);
        for k in 0..4 {
            p.set(k, 3, 1.0, 0.5);
        }
        assert_eq!(
            [p.get(0, 3), p.get(1, 3), p.get(2, 3), p.get(3, 3)],
            [(1.0, 0.5), (0.75, 0.75), (0.0, 0.0), (1.0, 0.5)]
        );
        assert_eq!(p.get(9, 3), (0.0, 0.0));
        assert_eq!((0..4).map(|k| p.of(k).1).collect::<Vec<_>>(), [2, 1, 0, 6]);
        // A block played in two pieces, and a note in each.
        let mut w = Wire::new(3, 8);
        w.begin(Now { beat: 4.0, per_frame: 0.5, ..Now::default() });
        w.note(1, true, 60, 0.5);
        w.played(&p, 4);
        assert_eq!(w.here().beat, 6.0);
        w.note(1, true, 60, 0.0);
        w.note(1, true, 200, 1.0);
        w.played(&p, 4);
        assert_eq!(w.notes.iter().map(|e| (e.frame, e.on)).collect::<Vec<_>>(), [(1, true), (5, false)]);
        assert_eq!((w.outs[0][6], w.outs[0][14], w.outs[2][15]), (0.75, 0.75, 0.5));
    }
}
