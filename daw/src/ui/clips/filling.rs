// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! What the squares have in them: clips made, chosen, moved, and brought from elsewhere.

use super::*;

impl App {
    /// Choose a square, and show what's in it below.
    pub(in crate::ui) fn grid_choose(&mut self, track: u64, row: usize) {
        self.launcher.at = Some((track, row));
        self.track = Some(track);
        self.on_notes = false;
        match there(&self.set, track, row).map(|c| c.id) {
            Some(id) => {
                if self.open != Some(id) {
                    let _ = self.update(Message::OpenClip(id));
                }
                self.selected = vec![id];
            }
            None => {
                self.selected.clear();
                self.open = None;
                self.notes.clear();
            }
        }
    }

    /// Put a clip in a square, chosen and open.
    pub(super) fn grid_put(&mut self, track: u64, row: usize, clip: Clip) -> u64 {
        self.grid_put_from(track, row, clip, &[]).0
    }

    /// The same with one that's been copied, and maybe in another song: `files` are its sounds. Those that
    /// are new here are to be read.
    fn grid_put_from(
        &mut self,
        track: u64,
        row: usize,
        mut clip: Clip,
        files: &[crate::model::Sound],
    ) -> (u64, Vec<u64>) {
        let (mut id, mut new) = (0, vec![]);
        let base = self.folder();
        self.edit(|s| {
            new = crate::ui::own_sounds(s, &mut clip, files, &base);
            id = s.new_id();
            let scene = scene(s, row);
            s.put_in_slot(track, scene, Clip { id, ..round(clip) });
        });
        self.grid_choose(track, row);
        (id, new)
    }

    /// An empty square pressed: a clip to fill, or on an armed track, a recording.
    pub(in crate::ui) fn grid_add(&mut self, track: u64, row: usize) {
        let Some(t) = self.set.track(track) else { return };
        if t.kind == Kind::Audio && !t.arm {
            self.grid_choose(track, row);
            self.status = "Press the red button to record here. Or drop a sound file on the window, or add one from Browse, and it goes in this square".into();
            return;
        }
        if t.arm {
            self.take_into(track, row, false);
            return;
        }
        let bar = time::bar_of(&self.set, 0.0).2;
        let name = t.name.clone();
        let blank = blank(&name, bar);
        self.grid_put(track, row, blank);
        self.panel = true;
        self.tab = Tab::Editor;
    }

    /// The square that's chosen, if it's empty and something could be recorded into it.
    pub(in crate::ui) fn empty_square(&self) -> Option<(u64, usize)> {
        let takes = |t: &crate::model::Track| matches!(t.kind, Kind::Instrument | Kind::Audio);
        self.launcher.at.filter(|(t, r)| self.set.track(*t).is_some_and(takes) && there(&self.set, *t, *r).is_none())
    }

    /// A clip from the timeline into the first empty square of its track.
    pub(in crate::ui) fn clip_to_grid(&mut self, clip: u64) {
        let Some((t, c)) = self.set.clip(clip) else { return };
        let (track, c) = (t.id, c.clone());
        let row = (0..).find(|r| there(&self.set, track, *r).is_none()).unwrap_or(0);
        self.view = View::Clips;
        self.grid_put(track, row, c);
    }

    pub(in crate::ui) fn grid_move(&mut self, clip: u64, track: u64, row: usize, copy: bool) {
        let Some((from, slot)) = self.set.slot(clip) else { return };
        let same = self.set.track(track).is_some_and(|t| t.kind == from.kind);
        if !same {
            self.status = "Recordings go on audio tracks, and notes on the others".into();
            return;
        }
        let (from, slot) = (from.id, slot.clone());
        self.edit(|s| {
            let sc = scene(s, row);
            if !copy && let Some(t) = s.track_mut(from) {
                t.slots.retain(|x| x.clip.id != clip);
            }
            let id = if copy { s.new_id() } else { clip };
            if let Some(t) = s.track_mut(track) {
                t.slots.retain(|x| x.scene != sc);
                t.slots.push(crate::model::Slot { scene: sc, clip: Clip { id, ..slot.clip }, launch: slot.launch });
            }
        });
        self.grid_choose(track, row);
    }

    /// Keys that do something else here than on the timeline: what's still to be done, if it's one.
    pub(in crate::ui) fn grid_instead(&mut self, m: &Message) -> Option<Task<Message>> {
        if self.view != View::Clips || self.in_notes() || self.on_notes() {
            return None;
        }
        let (track, row) = self.launcher.at?;
        let clip = there(&self.set, track, row).cloned();
        match (m, clip) {
            (Message::DeleteSelected, Some(c)) => {
                self.edit(|s| {
                    if let Some(t) = s.track_mut(track) {
                        t.slots.retain(|x| x.clip.id != c.id);
                    }
                });
                self.grid_choose(track, row);
                self.status = format!("Deleted {}. Undo ({}) brings it back", c.name, tips::keys("Cmd+Z"));
            }
            (Message::Duplicate, Some(c)) => {
                let to = (row + 1..).find(|r| there(&self.set, track, *r).is_none()).unwrap_or(row + 1);
                self.grid_move(c.id, track, to, true);
            }
            (Message::Copy, Some(c)) => {
                self.note_clipboard.0.clear();
                self.clipboard = vec![(0, c)];
                self.note_sounds();
                self.status = "Copied. Choose another square, then paste".into();
            }
            (Message::Cut, Some(c)) => {
                self.note_clipboard.0.clear();
                self.clipboard = vec![(0, c)];
                self.note_sounds();
                return self.grid_instead(&Message::DeleteSelected);
            }
            (Message::Paste, _) => {
                let (_, c) = self.clipboard.first().cloned()?;
                let audio = self.set.track(track).is_some_and(|t| t.kind == Kind::Audio);
                if audio != c.audio.is_some() {
                    self.status = "Recordings go on audio tracks, and notes on the others".into();
                    return Some(Task::none());
                }
                let (_, new) = self.grid_put_from(track, row, c, &self.copied_sounds.clone());
                return Some(self.read_pasted(&new));
            }
            _ => return None,
        }
        Some(Task::none())
    }

    /// What was just added to the timeline goes in the chosen square instead, if this is where
    /// it was added from.
    pub(in crate::ui) fn put_in_square(&mut self, clip: u64) {
        if self.view != View::Clips {
            return;
        }
        let Some((t, c)) = self.set.clip(clip) else { return };
        let (track, c) = (t.id, c.clone());
        let chosen = self.launcher.at.filter(|a| a.0 == track).map(|a| a.1);
        let to = self.launcher.into.take().or(chosen).unwrap_or(0);
        // One with nothing in it yet is there to be filled.
        let blank = there(&self.set, track, to).is_some_and(|c| c.notes.is_empty() && c.audio.is_none());
        let row = if blank { to } else { free(&self.set, track, to) };
        // One step to undo, with the adding of it.
        let scene = scene(&mut self.set, row);
        if let Some(t) = self.set.track_mut(track) {
            t.clips.retain(|x| x.id != clip);
        }
        self.set.put_in_slot(track, scene, round(c));
        self.sync();
        let browsing = self.tab == Tab::Browse;
        self.grid_choose(track, row);
        if browsing {
            // There may be more to come from there.
            self.tab = Tab::Browse;
        }
        self.status = "It's in the grid. Press its arrow to start it".into();
    }

    pub(in crate::ui) fn grid_rename(&mut self, scene: Option<u64>) -> Task<Message> {
        self.launcher.naming = scene;
        if scene.is_some() { iced::widget::operation::focus("scene") } else { Task::none() }
    }
}
