// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Clips and rows started and stopped, in time with the rest.

use super::*;

impl App {
    /// What a track plays from the grid (0: the song), what it's about to, and how far into it.
    pub(in crate::ui) fn on_grid(&self, track: u64) -> (u64, u64, f64) {
        let Some(i) = self.plan.slots.iter().position(|s| s.id == track) else { return (0, 0, 0.0) };
        self.player.as_ref().map_or((0, 0, 0.0), |p| p.shared.grid(i))
    }

    /// Is any track playing from the grid?
    pub(in crate::ui) fn grid_going(&self) -> bool {
        columns(&self.set).iter().any(|t| self.on_grid(t.id).0 != 0)
    }

    /// Before the first press from a standstill: only what's pressed is to be heard.
    pub(super) fn grid_from_stopped(&mut self) -> bool {
        if self.playing {
            return true;
        }
        if self.output.is_none() && self.silence.is_none() {
            let _ = self.update(Message::TogglePlay);
            return false;
        }
        self.send(Command::Grid(Press::Quiet));
        true
    }

    pub(super) fn grid_play(&mut self) {
        if !self.playing {
            // What's to be heard has been said already.
            self.launcher.said = true;
            let _ = self.update(Message::TogglePlay);
            self.launcher.said = false;
        }
    }

    /// The row that Play is for, when all there is to hear is in the grid and none of it's going: the row of the
    /// square that's chosen, or the first with something in it. (The timeline would only be silent.)
    pub(in crate::ui) fn row_to_play(&self) -> Option<usize> {
        let full = |c: &Clip| !c.notes.is_empty() || c.audio.is_some();
        let along = self.set.tracks.iter().any(|t| t.clips.iter().any(full));
        if self.launcher.said || self.playing || along || self.grid_going() || self.taking_square() {
            return None;
        }
        if !self.loops.is_empty() || self.set.film.is_some() {
            return None;
        }
        let rows = &self.set.scenes;
        let holds = |r: &usize| {
            let scene = rows.get(*r).map(|s| s.id);
            self.set.tracks.iter().flat_map(|t| &t.slots).any(|s| Some(s.scene) == scene && full(&s.clip))
        };
        self.launcher.at.map(|a| a.1).filter(holds).or_else(|| (0..rows.len()).find(holds))
    }

    pub(in crate::ui) fn grid_press(&mut self, clip: u64) {
        let Some((t, slot)) = self.set.slot(clip) else { return };
        let (track, how) = (t.id, slot.launch.how);
        self.leave_square();
        let stopped = !self.playing;
        if !self.grid_from_stopped() {
            return;
        }
        if how == How::Toggle && self.on_grid(track).0 == clip {
            self.send(Command::Grid(Press::Stop { track, now: false }));
            return;
        }
        self.send(Command::Grid(Press::Start { track, clip, now: stopped, stutter: how == How::Stutter }));
        self.launcher.holding = matches!(how, How::Hold | How::Stutter).then_some(track);
        self.grid_play();
    }

    /// Start a clip, or stop it if it's going.
    pub(in crate::ui) fn grid_or_stop(&mut self, clip: u64) {
        let Some(track) = self.set.slot(clip).map(|(t, _)| t.id) else { return };
        if self.on_grid(track).0 == clip {
            self.send(Command::Grid(Press::Stop { track, now: false }));
            self.status = "It stops in time with the rest".into();
            return;
        }
        let when = if self.playing { "It starts in time with the rest, and goes round" } else { "It goes round" };
        self.grid_press(clip);
        self.launcher.holding = None;
        if self.playing {
            self.status = format!("{when}. {} stops it", tips::keys("Shift+Space"));
        }
    }

    pub(in crate::ui) fn grid_release(&mut self) {
        if let Some(track) = self.launcher.holding.take() {
            self.send(Command::Grid(Press::Stop { track, now: false }));
        }
    }

    /// Start a row: its clips start together, and tracks with nothing in it stop.
    pub(in crate::ui) fn grid_scene(&mut self, row: usize) {
        let Some(scene) = self.set.scenes.get(row).map(|s| s.id) else { return };
        self.leave_square();
        let stopped = !self.playing;
        if !self.grid_from_stopped() {
            return;
        }
        let what: Vec<(u64, Option<u64>)> = columns(&self.set)
            .iter()
            .map(|t| (t.id, t.slots.iter().find(|s| s.scene == scene).map(|s| s.clip.id)))
            .collect();
        for (track, clip) in what {
            self.send(Command::Grid(match clip {
                Some(clip) => Press::Start { track, clip, now: stopped, stutter: false },
                None => Press::Stop { track, now: stopped },
            }));
        }
        self.grid_play();
    }

    pub(in crate::ui) fn grid_stop(&mut self, track: Option<u64>) {
        let all: Vec<u64> = match track {
            Some(t) => vec![t],
            None => columns(&self.set).iter().map(|t| t.id).collect(),
        };
        if track.is_none() {
            self.status = if self.playing { "Every track stops, in time" } else { "Nothing is playing" }.into();
        }
        for track in all {
            self.send(Command::Grid(Press::Stop { track, now: false }));
        }
    }
}
