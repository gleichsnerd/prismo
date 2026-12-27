// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The open clip's notes: which are meant, which are in sight, and doing something to them.

use super::*;

/// Whether a note's as good as this one: the same key from the same moment.
pub(super) fn same_place(n: &Note, key: u8, start: f64) -> bool {
    n.key == key && (n.start - start).abs() < 0.02
}

impl App {
    /// Whole rows of notes in sight in the note editor.
    pub(super) fn roll_rows(&self) -> i32 {
        // In the grid, a clip has a row more of controls.
        let tools = if self.view == View::Clips { 146.0 } else { 116.0 };
        ((self.panel_h() - tools) / roll::NOTE_ROW).floor().max(4.0) as i32
    }

    /// How many of the open clip's notes (the chosen ones, if there are any) are in sight.
    pub(super) fn notes_seen(&self) -> usize {
        let (top, rows) = (self.top as i32, self.roll_rows());
        self.notes_shown().iter().filter(|k| (top - rows + 1..=top).contains(&(**k as i32))).count()
    }

    pub(super) fn notes_shown(&self) -> Vec<u8> {
        let Some((_, c)) = self.open_clip() else { return vec![] };
        let of = |(i, n): (usize, &Note)| (self.notes.is_empty() || self.notes.contains(&i)).then_some(n.key);
        c.notes.iter().enumerate().filter_map(of).collect()
    }

    /// Notes have moved: if fewer are in sight than there were, go where they went.
    pub(super) fn follow_notes(&mut self, seen: usize) {
        let keys = self.notes_shown();
        if !keys.is_empty() && self.notes_seen() < seen.min(keys.len()) {
            self.top = roll::best_top(&keys, self.roll_rows());
        }
    }

    /// Where the picked notes begin and end in their clip.
    pub(super) fn notes_span(&self) -> (f64, f64) {
        let Some((_, c)) = self.open_clip() else { return (0.0, 0.0) };
        let picked = self.notes.iter().filter_map(|i| c.notes.get(*i));
        picked.fold((f64::MAX, 0.0), |(a, b), n| (a.min(n.start), b.max(n.start + n.length)))
    }

    /// The picked notes, counted from a beat.
    pub(super) fn picked_notes(&self, from: f64) -> Vec<Note> {
        let Some((_, c)) = self.open_clip() else { return vec![] };
        let picked = self.notes.iter().filter_map(|i| c.notes.get(*i));
        picked.map(|n| Note { start: n.start - from, ..n.clone() }).collect()
    }

    /// Puts notes into the open clip from a beat, those that fit, and picks them.
    pub(super) fn put_notes(&mut self, notes: Vec<Note>, at: f64) {
        let Some(id) = self.open else { return };
        let Some((_, c)) = self.open_clip() else { return };
        let length = c.extent();
        // Where they are already, they go after those instead: two alike in one place look like one, and
        // are only louder.
        let far = (notes.iter().map(|n| n.start + n.length).fold(0.0, f64::max) - 1e-6).ceil().max(1.0);
        let there = |at: f64| notes.iter().any(|x| c.notes.iter().any(|n| same_place(n, x.key, x.start + at)));
        let mut at = at;
        while at < length && there(at) {
            at += far;
        }
        let all = notes.len();
        let fit: Vec<Note> = notes
            .into_iter()
            .map(|n| Note { start: n.start + at, ..n })
            .filter(|n| n.start < length - 1e-6)
            .map(|n| Note { length: n.length.min(length - n.start), ..n })
            .collect();
        if fit.is_empty() {
            self.status = "No room left in the clip. Drag its right edge to make it longer".into();
            return;
        }
        let mut picked = vec![];
        self.edit(|s| {
            if let Some(c) = s.clip_mut(id) {
                picked = (c.notes.len()..c.notes.len() + fit.len()).collect();
                c.notes.extend(fit);
            }
        });
        self.notes = picked;
        if self.notes.len() < all {
            let n = self.notes.len();
            self.status = format!("Only {n} of {all} notes fit before the clip ends. Make it longer, then paste again");
        }
    }

    pub(super) fn notes_op(&mut self, f: impl Fn(&mut [Note], (f64,))) {
        let Some(id) = self.open else { return };
        let all = self.edited();
        let sel = self.notes.clone();
        let grid = self.grid;
        self.edit(|s| {
            if sel.is_empty() {
                for id in all {
                    if let Some(c) = s.clip_mut(id) {
                        f(&mut c.notes, (grid,));
                    }
                }
            } else if let Some(c) = s.clip_mut(id) {
                let mut picked: Vec<Note> = sel.iter().filter_map(|i| c.notes.get(*i).cloned()).collect();
                f(&mut picked, (grid,));
                for (k, i) in sel.iter().enumerate() {
                    if let (Some(n), Some(p)) = (c.notes.get_mut(*i), picked.get(k)) {
                        *n = p.clone();
                    }
                }
            }
        });
    }

    /// Other notes in place of the chosen ones, or all of them, made from those and the grid.
    pub(super) fn notes_made(&mut self, f: impl Fn(&[Note], f64) -> Vec<Note>) {
        let Some(id) = self.open else { return };
        let sel = std::mem::take(&mut self.notes);
        let all = if sel.is_empty() { self.edited() } else { vec![id] };
        let grid = self.grid;
        self.edit(|s| {
            for id in all {
                let Some(c) = s.clip_mut(id) else { continue };
                let notes = std::mem::take(&mut c.notes).into_iter().enumerate();
                let (picked, keep): (Vec<_>, Vec<_>) = notes.partition(|(i, _)| sel.is_empty() || sel.contains(i));
                let picked: Vec<Note> = picked.into_iter().map(|p| p.1).collect();
                c.notes = keep.into_iter().map(|p| p.1).collect();
                c.notes.extend(f(&picked, grid));
            }
        });
    }

    /// The key of what the open clip plays along with, if there's anything to tell by.
    pub fn song_key(&self) -> Option<(u8, usize)> {
        // Named for where the song sets off from, wherever in it this is.
        let h = Harmony::of_all_but(&self.set, 0.0, self.open)?;
        Some((h.first(), h.minor() as usize))
    }

    /// The same, as it's said.
    pub fn song_key_name(&self) -> Option<String> {
        let (root, minor) = self.song_mood()?;
        Some(format!("{} {}", roll::NAMES[root as usize % 12], roll::SCALES[minor as usize].0.to_lowercase()))
    }

    /// The first note of the song's key, and whether it's minor.
    pub fn song_mood(&self) -> Option<(u8, bool)> {
        Harmony::of(&self.set, 0.0).map(|h| (h.first(), h.minor()))
    }

    /// The key whose notes are lit: the one picked, or the song's.
    pub fn key_now(&self) -> Option<(u8, usize)> {
        self.scale.or_else(|| self.song_key().filter(|_| !self.any_notes))
    }

    /// The clips being edited together: those chosen, if the open one's among them, that have
    /// notes to edit.
    pub fn edited(&self) -> Vec<u64> {
        let Some(open) = self.open else { return vec![] };
        let notes = |c: &u64| {
            self.set.clip(*c).is_some_and(|(t, c)| c.audio.is_none() && !matches!(t.instrument, Instrument::Kit { .. }))
        };
        if !self.selected.contains(&open) || !notes(&open) {
            return vec![open];
        }
        self.selected.iter().copied().filter(notes).collect()
    }

    /// Whether it's the open clip's notes that were touched last, and they're on screen.
    pub fn in_notes(&self) -> bool {
        self.on_notes && self.tab == Tab::Editor && self.panel && self.open.is_some()
    }

    pub(super) fn has_notes(&self) -> bool {
        self.open_clip().is_some_and(|(_, c)| c.audio.is_none() && !c.notes.is_empty())
    }

    /// Open the clip of notes on the chosen track: the one the playhead's in, or else its first.
    pub(super) fn open_some_notes(&mut self) {
        let Some(t) = self.track.and_then(|t| self.set.track(t)) else { return };
        let with = |c: &&Clip| c.audio.is_none() && !c.notes.is_empty();
        let here = |c: &&Clip| (c.start..c.start + c.length).contains(&self.playhead);
        let c = t.clips.iter().filter(with).find(here).or(t.clips.iter().find(with)).map(|c| c.id);
        if let Some(c) = c {
            let _ = self.act(Message::OpenClip(c));
        }
    }

    /// What's been done to the notes chosen, or to them all if none are.
    pub(super) fn notes_said(&self, one: &str, many: &str) -> String {
        let which = match self.notes.len() {
            0 => format!("Every note in the clip {one}"),
            1 => format!("The note {one}"),
            n => format!("Those {n} notes {many}"),
        };
        format!("{which}. Undo ({}) puts it back", tips::keys("Cmd+Z"))
    }

    /// The chord the chosen notes are of, or are part of: its notes, and its name if it has one.
    pub fn chord_in_hand(&self) -> Option<(Vec<usize>, Option<String>)> {
        let (_, c) = self.open_clip()?;
        let of = crate::chords::around(&c.notes, &self.notes)?;
        let name = crate::chords::name(&of.iter().map(|i| c.notes[*i].key).collect::<Vec<_>>());
        Some((of, name))
    }

    /// The key a chord's to go with: the one that's lit, or else what the notes there are make.
    pub(super) fn chord_key(&self) -> (u8, usize) {
        let all = || Harmony::of(&self.set, 0.0).map(|h| (h.first(), h.minor() as usize));
        self.key_now().or_else(all).unwrap_or((9, 1))
    }

    /// What the strip under this clip's notes shows (what was chosen, if it's there to show).
    pub fn under_now(&self, c: &Clip) -> roll::Under {
        if roll::Under::all(c, self.mpe).contains(&self.under) { self.under } else { roll::Under::Velocity }
    }
}
