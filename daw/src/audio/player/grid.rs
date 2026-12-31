// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Clips started from the grid: what each track turns to, and when.

use super::*;

impl Player {
    /// The next time (in the song's beats) that this wait is over.
    pub(in crate::audio) fn after(&self, w: Wait) -> f64 {
        let b = self.beat();
        let up = |step: f64| ((b / step - 1e-6).ceil() * step).max(b);
        match w {
            Wait::Now => b,
            Wait::Beats(x) => up(x.max(1.0 / 16.0)),
            Wait::Bar | Wait::Bars(_) => {
                let n = if let Wait::Bars(n) = w { n.max(1) } else { 1 };
                let (k, start, len) = time::bar_of(&self.set, b.max(0.0));
                if (b - start).abs() < 1e-6 && k % n == 0 {
                    return b;
                }
                start + len * (n - k % n) as f64
            }
        }
    }

    pub(in crate::audio) fn grid(&mut self, g: Grid) {
        let set = self.set.clone();
        match g {
            Grid::Start { track, clip, now, stutter } => {
                let Some((_, slot)) = set.slot(clip) else { return };
                let at =
                    if now || !self.playing { self.beat() } else { self.after(slot.launch.wait.unwrap_or(set.wait)) };
                if let Some(s) = self.strips.iter_mut().find(|s| s.id == track) {
                    s.next = Some(Next { on: Some(clip), at, carry_on: slot.launch.carry_on, stutter });
                }
            }
            Grid::Stop { track, now } => {
                let at = if now || !self.playing { self.beat() } else { self.after(set.wait) };
                let turn = Next { on: None, at, carry_on: false, stutter: false };
                if let Some(s) = self.strips.iter_mut().find(|s| s.id == track) {
                    s.next = Some(turn);
                }
            }
            Grid::Join { track, clip, since } => {
                if let Some(i) = self.strips.iter().position(|s| s.id == track) {
                    self.strips[i].next = None;
                    self.turn(i, On::Clip { clip, since });
                }
            }
            Grid::Quiet | Grid::Song => {
                let on = if matches!(g, Grid::Song) { On::Song } else { On::Nothing };
                for i in 0..self.strips.len() {
                    self.strips[i].next = None;
                    self.turn(i, on);
                }
            }
        }
    }

    /// A track plays something else from here.
    pub(in crate::audio) fn turn(&mut self, i: usize, on: On) {
        let (beat, run, playing, recording) = (self.beat(), self.run(), self.playing, self.recording_now());
        let s = &mut self.strips[i];
        if s.on == on {
            return;
        }
        // Its keys come up at once; a recording fades, so it doesn't click.
        let fx = through(&self.set, s.id);
        while let Some(h) = s.held.pop() {
            s.key(fx, h.key, 0.0, false);
        }
        s.tail = playing.then_some((s.on, run, 256));
        s.on = on;
        if recording {
            let into = if let On::Clip { since, .. } = on { run - since } else { 0.0 };
            let _ = self.turned_out.push(Turned { beat, track: s.id, on, into });
        }
    }

    /// When (in the song's beats) a track next turns to something else, by itself or because it
    /// was told to.
    pub(in crate::audio) fn due(&self, i: usize, set: &Set) -> Option<f64> {
        let s = &self.strips[i];
        let own = match s.on {
            On::Clip { clip, since } => match set.slot(clip) {
                Some((_, slot)) => {
                    let start = since - self.lead;
                    let ends = slot.clip.looped.is_none().then_some(start + slot.clip.length);
                    let then = slot.launch.then.map(|t| start + t.after.max(0.25));
                    match (ends, then) {
                        (Some(a), Some(b)) => Some(a.min(b)),
                        (a, b) => a.or(b),
                    }
                }
                // It's been deleted
                None => Some(self.beat()),
            },
            _ => None,
        };
        match (own, s.next.map(|n| n.at)) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// Turn the tracks whose time has come.
    pub(in crate::audio) fn turns(&mut self, set: &Set) {
        let (b, run) = (self.beat(), self.run());
        for i in 0..self.strips.len() {
            if self.due(i, set).is_none_or(|at| at > b + 1e-6) {
                continue;
            }
            let was = self.strips[i].on;
            if let Some(n) = self.strips[i].next.filter(|n| n.at <= b + 1e-6) {
                let on = match (n.on, was) {
                    (None, _) => On::Nothing,
                    (Some(clip), On::Clip { since, .. }) if n.carry_on => On::Clip { clip, since },
                    (Some(clip), _) => On::Clip { clip, since: run },
                };
                self.turn(i, on);
                self.strips[i].next = n.stutter.then(|| {
                    let w = n.on.and_then(|c| set.slot(c)).and_then(|(_, s)| s.launch.wait).unwrap_or(set.wait);
                    let step = match w {
                        Wait::Now => 0.25,
                        Wait::Beats(x) => x,
                        Wait::Bar => time::bar_of(set, b.max(0.0)).2,
                        Wait::Bars(k) => time::bar_of(set, b.max(0.0)).2 * k as f64,
                    };
                    Next { at: n.at + step.max(1.0 / 16.0), ..n }
                });
                continue;
            }
            // By itself: what follows it, or it's over.
            let On::Clip { clip, since } = was else { continue };
            let found = set.slot(clip);
            let go = found.and_then(|(_, s)| s.launch.then).filter(|t| run >= since + t.after.max(0.25) - 1e-6);
            let on = match (found, go) {
                (Some((t, slot)), Some(then)) => {
                    let mut h = (clip ^ (run * 1024.0) as u64 ^ self.clock).wrapping_mul(0x9E37_79B9_7F4A_7C15);
                    h ^= h >> 29;
                    let roll = (h >> 40) as f32 / (1u64 << 24) as f32;
                    if roll >= then.chance {
                        On::Clip { clip, since: run }
                    } else {
                        follow(set, t, slot, then.go, run, h)
                    }
                }
                _ => On::Nothing,
            };
            self.turn(i, on);
        }
    }
}
