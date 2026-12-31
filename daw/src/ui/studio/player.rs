// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The Studio's Player: tunes to try a sound with, and the toys that play it.

use std::time::Instant;

use crate::audio::Command;
use crate::model::{Instrument, Note};
use crate::selfplay::{Player, ROWS, TOYS, Toy};
use crate::studio::{self, Looped, Tune};
use crate::ui::App;

impl App {
    /// Start a tune on the track (None: end it).
    pub(in crate::ui) fn set_tune(&mut self, tune: Option<Tune>) {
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

    /// How far into its tune it is, in beats.
    pub(super) fn tune_beat(&self) -> f64 {
        self.studio.began.elapsed().as_secs_f64() * self.set.tempo / 60.0
    }

    /// The Player with its rows on this track's notes: a drum each for a kit, else a mood's.
    pub(super) fn tuned(&self) -> Player {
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
    pub(super) fn player_changed(&mut self) {
        self.studio.player = self.tuned();
        if !self.playing {
            self.set_tune(Some(Tune::Player));
        }
    }

    pub(in crate::ui) fn studio_toy(&mut self, toy: Toy) {
        self.studio.player.toy = toy;
        self.player_changed();
    }

    pub(in crate::ui) fn studio_mood(&mut self, mood: usize) {
        self.studio.player.mood = mood;
        self.player_changed();
    }

    pub(in crate::ui) fn studio_dot(&mut self, step: usize, row: usize, on: bool) {
        if let Some(col) = self.studio.player.dots.get_mut(step).filter(|_| row < ROWS) {
            *col = if on { *col | 1 << row } else { *col & !(1 << row) };
            self.player_changed();
        }
    }

    /// Four bars of what the Player plays, as a clip on its track.
    pub(in crate::ui) fn keep_player(&mut self) {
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
}
