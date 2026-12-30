// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Routes: what a wheel, a pedal, the key or how hard it's hit does to a place, as the sampler has
//! them (`prismo_sampler_route`; the numbers are its own).

use crate::ffi;

pub(super) type Route = ffi::prismo_sampler_route;

/// Where they're from, besides controllers by their number.
pub(super) const PRESSURE: i32 = 128;
pub(super) const VELOCITY: i32 = 129;
pub(super) const KEY: i32 = 130;
pub(super) const NOTHING: i32 = 131;

pub(super) const LINEAR: i32 = 0;
pub(super) const POWER: i32 = 4;
pub(super) const SQUARE: i32 = 5;

/// An LFO's shapes.
pub(super) const SINE: i32 = 0;
pub(super) const TRIANGLE: i32 = 1;
pub(super) const BLOCKY: i32 = 2;
pub(super) const SAW: i32 = 3;

/// And where to. An LFO's are the first one's, the second's and the third's.
pub(super) const PITCH: i32 = 0;
pub(super) const LEVEL: i32 = 1;
pub(super) const PAN: i32 = 2;
pub(super) const CUTOFF: i32 = 3;
pub(super) const RESONANCE: i32 = 4;
pub(super) const SWEEP: i32 = 5;
pub(super) const PITCH_ENV: i32 = 6;
pub(super) const LFO_PITCH: i32 = 7;
pub(super) const LFO_LEVEL: i32 = 10;
pub(super) const LFO_CUTOFF: i32 = 13;
pub(super) const LFO_RATE: i32 = 16;
pub(super) const ATTACK: i32 = 19;
pub(super) const HOLD: i32 = 20;
pub(super) const DECAY: i32 = 21;
pub(super) const RELEASE: i32 = 22;
pub(super) const SWEEP_ATTACK: i32 = 23;
pub(super) const SWEEP_DECAY: i32 = 24;
pub(super) const SWEEP_RELEASE: i32 = 25;
pub(super) const GAIN: i32 = 26;
pub(super) const PLAYS: i32 = 27;

/// All the way from 0 to 1, by so much.
pub(super) fn route(from: i32, to: i32, amount: f32) -> Route {
    Route { from, to, curve: LINEAR, lo: 0.0, hi: 1.0, both_ways: 0, by: NOTHING, amount }
}

/// Whether any of them reaches the filter.
pub(super) fn filters(all: &[Route]) -> bool {
    all.iter().any(|r| [CUTOFF, SWEEP].contains(&r.to) || (LFO_CUTOFF..LFO_CUTOFF + 3).contains(&r.to))
}

/// Whether the wheel has something of its own to do.
pub(super) fn wheeled(all: &[Route]) -> bool {
    all.iter().any(|r| r.from == 1 || r.by == 1)
}

/// Where a controller is before it's moved.
fn at(knobs: &[(i32, f32)], cc: i32) -> f32 {
    let plain = match cc {
        7 | 11 => 1.0,
        8 | 10 => 0.5,
        _ => 0.0,
    };
    knobs.iter().rev().find(|k| k.0 == cc).map_or(plain, |k| k.1)
}

/// Whether a place is played with every controller where it begins.
pub(super) fn rests(all: &[Route], knobs: &[(i32, f32)]) -> bool {
    all.iter().filter(|r| r.to == PLAYS && r.from < PRESSURE).all(|r| (r.lo..=r.hi).contains(&at(knobs, r.from)))
}

/// Controllers that nothing's heard without, all the way up: many a keyboard hasn't got a breath controller,
/// say. (One that only brings in a louder layer is let be.) `knobs` are those the file puts somewhere.
pub(super) fn opened<'a>(all: impl Iterator<Item = &'a Vec<Route>>, knobs: &[(i32, f32)]) -> Vec<(i32, f32)> {
    let mut out: Vec<(i32, f32)> = vec![];
    for r in all.flatten() {
        let silent = match r.to {
            GAIN => r.lo <= 0.0 && r.hi >= 1.0,
            LEVEL => r.lo > r.hi && r.amount <= -40.0 || r.lo < r.hi && r.amount >= 60.0,
            _ => false,
        };
        let known = |k: &(i32, f32)| k.0 == r.from;
        if silent
            && r.from < PRESSURE
            && ![7, 11].contains(&r.from)
            && !knobs.iter().any(known)
            && !out.iter().any(known)
        {
            out.push((r.from, 1.0));
        }
    }
    out
}
