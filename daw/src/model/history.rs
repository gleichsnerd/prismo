// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Undo: the sets there were before, and what's different between two.

use super::{Clip, Set, Track};

/// What's different between a song and how it was, as you'd say it: a clip that's been added and the track it's on,
/// or the tracks that have changed. Nothing, if it's the song itself or most of what's in it.
pub fn changed(was: &Set, is: &Set) -> String {
    fn all(s: &Set) -> Vec<&Track> {
        s.tracks.iter().chain(std::iter::once(&s.master)).collect()
    }
    fn clips(t: &Track) -> impl Iterator<Item = &Clip> {
        t.clips.iter().chain(t.slots.iter().map(|s| &s.clip))
    }
    let (a, b) = (all(was), all(is));
    let before = |t: &Track| a.iter().find(|x| x.id == t.id).copied();
    // Those that are there still, then those that aren't.
    let now = b.iter().filter(|t| before(t) != Some(**t));
    let gone = a.iter().filter(|t| !b.iter().any(|x| x.id == t.id));
    let of: Vec<&&Track> = now.chain(gone).collect();
    match of[..] {
        [one] => {
            let had = |c: &Clip| before(one).is_some_and(|t| clips(t).any(|h| h.id == c.id));
            let new: Vec<&Clip> = clips(one).filter(|c| !had(c)).collect();
            match new[..] {
                [c] if !c.name.is_empty() && !one.name.starts_with(&c.name) => format!("{} on {}", c.name, one.name),
                _ => one.name.clone(),
            }
        }
        [one, two] => format!("{} and {}", one.name, two.name),
        _ => String::new(),
    }
}

/// Undo and redo: every edit pushes the set as it was.
#[derive(Default)]
pub struct History {
    undo: Vec<Set>,
    redo: Vec<Set>,
    /// What each step did, beside `undo` and `redo`
    undo_names: Vec<String>,
    redo_names: Vec<String>,
    /// And what to: a track, or a clip on one.
    undo_to: Vec<String>,
    redo_to: Vec<String>,
    /// For a step that put another song in this one's place, the file of the one on its other side.
    undo_files: Vec<Option<File>>,
    redo_files: Vec<Option<File>>,
    /// How many of the oldest have been let go of.
    dropped: usize,
}

/// Where a song's kept, if it's been saved.
type File = Option<std::path::PathBuf>;

pub(super) fn swap(step: Option<&mut Option<File>>, file: &mut File) -> bool {
    let Some(Some(other)) = step else { return false };
    std::mem::swap(other, file);
    true
}

impl History {
    pub fn push(&mut self, before: Set) {
        self.push_named(before, String::new(), String::new());
    }
    /// `to`: what it was done to, as `changed` has it.
    pub fn push_named(&mut self, before: Set, name: String, to: String) {
        self.undo.push(before);
        self.undo_names.push(name);
        self.undo_to.push(to);
        self.undo_files.push(None);
        if self.undo.len() > 500 {
            self.dropped += 1;
            self.undo.remove(0);
            self.undo_names.remove(0);
            self.undo_to.remove(0);
            self.undo_files.remove(0);
        }
        self.redo.clear();
        self.redo_names.clear();
        self.redo_to.clear();
        self.redo_files.clear();
    }
    /// The last step's been put back by hand: it's no step any more.
    pub fn forget_last(&mut self) {
        self.undo.pop();
        self.undo_names.pop();
        self.undo_to.pop();
        self.undo_files.pop();
    }
    /// The last step put another song in place of the one kept in `file`.
    pub fn was_in(&mut self, file: File) {
        if let Some(f) = self.undo_files.last_mut() {
            *f = Some(file);
        }
    }
    /// After an undo, whether it led back to another song: `file` is then that one's.
    pub fn undid_to(&mut self, file: &mut File) -> bool {
        swap(self.redo_files.last_mut(), file)
    }
    /// And after a redo.
    pub fn redid_to(&mut self, file: &mut File) -> bool {
        swap(self.undo_files.last_mut(), file)
    }
    pub fn undo(&mut self, now: &Set) -> Option<Set> {
        let s = self.undo.pop()?;
        let n = self.undo_names.pop().unwrap_or_default();
        self.redo.push(now.clone());
        self.redo_names.push(n);
        self.redo_to.push(self.undo_to.pop().unwrap_or_default());
        self.redo_files.push(self.undo_files.pop().flatten());
        Some(s)
    }
    pub fn redo(&mut self, now: &Set) -> Option<Set> {
        let s = self.redo.pop()?;
        let n = self.redo_names.pop().unwrap_or_default();
        self.undo.push(now.clone());
        self.undo_names.push(n);
        self.undo_to.push(self.redo_to.pop().unwrap_or_default());
        self.undo_files.push(self.redo_files.pop().flatten());
        Some(s)
    }
    /// Call the last step something else.
    pub fn name_last(&mut self, name: String) {
        if let Some(n) = self.undo_names.last_mut() {
            *n = name;
        }
    }
    /// The song as it was before the last step.
    pub fn before_last(&self) -> Option<&Set> {
        self.undo.last().filter(|_| !self.undo_changes_song())
    }
    /// Whether the next undo (or redo) puts another song in this one's place.
    pub fn undo_changes_song(&self) -> bool {
        self.undo_files.last().is_some_and(Option::is_some)
    }
    pub fn redo_changes_song(&self) -> bool {
        self.redo_files.last().is_some_and(Option::is_some)
    }
    /// Where it's got to, for [`History::as_one`].
    pub fn mark(&self) -> usize {
        self.dropped + self.undo.len()
    }
    /// Make one step of all there have been since then, unless one of them led to another song.
    pub fn as_one(&mut self, since: usize) {
        let first = since.saturating_sub(self.dropped);
        if self.undo.len() <= first + 1 || self.undo_files[first..].iter().any(Option::is_some) {
            return;
        }
        // What the last was called is what they were for.
        let (name, to) = (self.undo_names.pop().unwrap_or_default(), self.undo_to.pop().unwrap_or_default());
        self.undo.truncate(first + 1);
        self.undo_files.truncate(first + 1);
        self.undo_names.truncate(first);
        self.undo_to.truncate(first);
        self.undo_names.push(name);
        self.undo_to.push(to);
    }
    /// What the steps did, the latest first.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.undo_names.iter().rev().map(String::as_str)
    }
    /// What undone steps did, the next to redo first.
    pub fn redo_names(&self) -> impl Iterator<Item = &str> {
        self.redo_names.iter().rev().map(String::as_str)
    }
    /// What those were done to, beside their names. (Empty: to the song.)
    pub fn done_to(&self) -> impl Iterator<Item = &str> {
        self.undo_to.iter().rev().map(String::as_str)
    }
    pub fn redo_to(&self) -> impl Iterator<Item = &str> {
        self.redo_to.iter().rev().map(String::as_str)
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}
