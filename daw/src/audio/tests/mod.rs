// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The player, checked to the frame.

mod cores;
mod cuts;
mod grid;
mod late;
mod mixing;
mod outside;
mod sounds;
mod takes;
mod timing;

use super::card::{Catch, push_frame};
use super::*;
use crate::model::{AudioPart, Instrument, Note, Point, Send, Target, TempoChange};

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

/// The frame the first sound starts at (left channel above `floor`).
fn onset(x: &[f32], floor: f32) -> Option<usize> {
    x.chunks(2).position(|f| f[0].abs() > floor)
}

fn one_note_set(inst: Instrument, at: f64) -> Set {
    let mut s = Set { tempo: 120.0, ..Set::default() };
    let t = s.add_track("T", inst);
    let c = s.add_clip(t, 0.0, 4.0).unwrap();
    s.clip_mut(c).unwrap().notes.push(Note { key: 60, start: at, length: 0.5, velocity: 1.0, ..Default::default() });
    s
}

fn kick_at(at: f64) -> Set {
    let mut s = one_note_set(Instrument::kit(), at);
    s.tracks[0].clips[0].notes[0].key = 36;
    s
}

fn none() -> Pool {
    Pool { rate: 48000.0, ..Pool::default() }
}

fn start(s: &Set) -> (Player, Handle) {
    let (p, mut h) = player(48000.0);
    let (instruments, devices) = engines(s, 48000.0);
    let plan = Arc::new(crate::plan::plan(s));
    h.send(Command::Song { set: Arc::new(s.clone()), plan, instruments, devices, values: vec![] });
    (p, h)
}
