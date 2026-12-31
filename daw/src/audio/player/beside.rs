// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! What's heard beside the song: the click, a tune to try a sound with, the tape, previews and headphones.

use super::*;

impl Player {
    /// Let go of what the Studio's tune holds.
    pub(in crate::audio) fn end_tune(&mut self) {
        let Some(t) = self.tune else { return };
        let fx = through(&self.set, t.track);
        if let Some(s) = self.strips.iter_mut().find(|s| s.id == t.track) {
            for (key, _) in self.tune_held.drain(..) {
                s.key(fx, key, 0.0, false);
            }
        }
        self.tune_held.clear();
    }

    /// This block's part of the Studio's tune. The song playing is enough to hear by, so it
    /// rests while that does.
    pub(in crate::audio) fn play_tune(&mut self, per_frame: f64, n: usize) {
        let Some(t) = self.tune else { return };
        if self.playing {
            if !self.tune_held.is_empty() {
                self.end_tune();
            }
            self.tune_at = 0.0;
            return;
        }
        let Some(strip) = self.strips.iter_mut().find(|s| s.id == t.track) else { return };
        let (from, to) = (self.tune_at, self.tune_at + n as f64 * per_frame);
        let frame = |b: f64| (((b - from) / per_frame) as u32).min(n as u32 - 1);
        self.tune_held.retain(|(key, end)| {
            let over = *end < to;
            if over && strip.events.len() < strip.events.capacity() {
                strip.events.push(Event { frame: frame(*end), on: false, key: *key, velocity: 0.0 });
            }
            !over
        });
        let held = &mut self.tune_held;
        t.each(from, to, |key, start, length, velocity| {
            if strip.events.len() + 1 < strip.events.capacity() && held.len() < held.capacity() {
                // The same note again lets go of itself first.
                if let Some(i) = held.iter().position(|h| h.0 == key) {
                    held.swap_remove(i);
                    strip.events.push(Event { frame: frame(start), on: false, key, velocity: 0.0 });
                }
                strip.events.push(Event { frame: frame(start), on: true, key, velocity });
                held.push((key, start + length));
            }
        });
        self.tune_at = to;
    }

    pub(in crate::audio) fn play_tape(&mut self, plan: &Plan, out: &mut [f32], n: usize) {
        if let Some(l) = &self.take {
            l.take(&self.input[..n * 2]);
        }
        if let Some(t) = &self.tape {
            let from: &[f32] = match plan.slot_of(t.track) {
                _ if t.mic => &self.input[..n * 2],
                Some(i) if i < MAX_SLOTS => &self.bufs[i][..n * 2],
                _ => &[],
            };
            self.deck.play(t, from, &mut out[..n * 2]);
        }
    }

    /// What's in the headphones: the tracks chosen for them, before their faders.
    pub(in crate::audio) fn mix_cue(&mut self, set: &Set, plan: &Plan, n: usize) {
        self.cue_buf[..n * 2].fill(0.0);
        for (si, slot) in plan.slots.iter().enumerate().take(MAX_SLOTS) {
            if set.track(slot.id).is_some_and(|t| t.cue) {
                for (c, x) in self.cue_buf[..n * 2].iter_mut().zip(&self.pre[si]) {
                    *c += x;
                }
            }
        }
    }

    /// What's being tried in Browse, over the top. It isn't metered.
    pub(in crate::audio) fn play_preview(&mut self, out: &mut [f32], n: usize) {
        let mut done = false;
        if let Some((a, at)) = &mut self.preview {
            let k = n.min(a.frames.saturating_sub(*at));
            let to = if self.cue.is_some() { &mut self.cue_buf[..] } else { &mut out[..] };
            for i in 0..k {
                to[2 * i] += a.data[2 * (*at + i)] * 0.7;
                to[2 * i + 1] += a.data[2 * (*at + i) + 1] * 0.7;
            }
            *at += k;
            done = *at >= a.frames;
        }
        if done && let Some((a, _)) = self.preview.take() {
            self.throw(Garbage::Sound(a));
        }
    }

    /// Always during a count-in.
    pub(in crate::audio) fn play_click(&mut self, set: &Set, out: &mut [f32], block: Block) {
        let Block { b0, per_frame, n, .. } = block;
        let counting = self.counts && self.record.is_some_and(|r| b0 < r);
        if !self.playing {
            return;
        }
        let clicks = set.metronome || self.click || counting;
        let late = self.latency.min(self.click_line.len() - 1);
        let step = time::click_step(set, b0.max(0.0));
        let mut next = ((b0 - 1e-9) / step).ceil() * step;
        for i in 0..n {
            let b = b0 + i as f64 * per_frame;
            if clicks && b + 1e-9 >= next {
                let accent = if next < 0.0 {
                    next.rem_euclid(set.beats_per_bar.max(1) as f64).abs() < 1e-6
                } else {
                    (time::bar_of(set, next).1 - next).abs() < 1e-6
                };
                self.click_left = (0.03 * self.rate) as u32;
                self.click_phase = 0.0;
                self.click_accent = accent;
                next += time::click_step(set, next.max(0.0) + 1e-6);
            }
            let mut v = 0.0;
            if clicks && self.click_left > 0 {
                let hz = if self.click_accent { 1760.0 } else { 1320.0 };
                self.click_phase += hz / self.rate as f32;
                let env = self.click_left as f32 / (0.03 * self.rate) as f32;
                v = 0.25 * env * env * (self.click_phase * std::f32::consts::TAU).sin();
                self.click_left -= 1;
            }
            // With the song, which may be late.
            let (w, len) = (self.click_at, self.click_line.len());
            self.click_line[w] = v;
            let v = self.click_line[(w + len - late) % len];
            self.click_at = (w + 1) % len;
            let to = if self.cue.is_some() { &mut self.cue_buf[..] } else { &mut out[..] };
            to[i * 2] += v;
            to[i * 2 + 1] += v;
        }
    }
}
