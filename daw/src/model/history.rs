// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Undo: the sets there were before, and what's different between two.

use std::sync::Arc;
use std::time::{Duration, Instant};

use super::past::{Json, Line, Versions, between_songs, plain};
use super::patch::{apply, between};
use super::{Clip, Set, Track};

/// How many of the nearest steps are kept as whole songs. The rest are only what's different, so that there can be as
/// many as there are.
const NEAR: usize = 100;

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
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// How many there have been, to tell them apart.
    made: u64,
}

/// A step: the song on its other side, what it did, and what to (a track, or a clip on one).
pub struct Step {
    pub(super) song: State,
    pub(super) name: String,
    pub(super) to: String,
    /// For a step that put another song in this one's place: where the one on its other side is kept.
    home: Option<Home>,
    id: u64,
    /// What's different between it and the step after it (by its `id`), once that's been worked out.
    patch: Option<(u64, Arc<str>)>,
}

/// A song as a step has it.
pub(super) enum State {
    Whole(Box<Set>),
    /// From a file, or a long way back, and not unpacked until it's gone back to: what makes it of the one after it. If
    /// that isn't the step above, it's here too.
    Packed {
        patch: Arc<str>,
        after: Option<Json>,
    },
}

/// Where a song's kept, if it's been saved, and the versions in its file.
#[derive(Default)]
pub struct Home {
    pub file: Option<std::path::PathBuf>,
    pub versions: Versions,
}

fn swap(step: Option<&mut Step>, file: &mut Option<std::path::PathBuf>, versions: &mut Versions) -> bool {
    let Some(other) = step.and_then(|s| s.home.as_mut()) else { return false };
    std::mem::swap(&mut other.file, file);
    std::mem::swap(&mut other.versions, versions);
    true
}

/// The last of these as a song, and the one before it made ready to be next.
fn pop(steps: &mut Vec<Step>) -> Option<(Set, Step)> {
    let mut step = steps.pop()?;
    let (patch, after) = match std::mem::replace(&mut step.song, State::Whole(Box::default())) {
        State::Whole(s) => {
            next_is_after(steps, || Json::Song(s.clone()));
            return Some((*s, step));
        }
        State::Packed { patch, after } => (patch, after),
    };
    let read = || {
        let mut v = after?.open()?;
        apply(&mut v, &serde_json::from_str(&patch).ok()?)?;
        Some((Set::from_value(&v).ok()?, v))
    };
    let Some((set, v)) = read() else {
        // None before it can be read either, back to the song before this.
        while matches!(steps.last(), Some(Step { song: State::Packed { .. }, .. })) {
            steps.pop();
        }
        return None;
    };
    next_is_after(steps, || Json::Open(v));
    Some((set, step))
}

/// The step that's next, if it's packed, is made of this.
fn next_is_after(steps: &mut [Step], song: impl FnOnce() -> Json) {
    if let Some(Step { song: State::Packed { after: after @ None, .. }, .. }) = steps.last_mut() {
        *after = Some(song());
    }
}

/// What makes a step's song of the one after it, if they're both whole. It's worked out once.
fn patch_of(steps: &mut [Step], i: usize) -> Option<Arc<str>> {
    let (before, after) = steps.split_at_mut(i + 1);
    let (step, after) = (before.last_mut()?, after.first()?);
    let (State::Whole(b), State::Whole(a)) = (&step.song, &after.song) else { return None };
    if step.patch.as_ref().is_none_or(|p| p.0 != after.id) {
        step.patch = Some((after.id, between_songs(a, b).to_string().into()));
    }
    step.patch.as_ref().map(|p| p.1.clone())
}

/// One more's a long way back: what's different is all that's kept of it. (Not of another song's last step.)
fn pack(steps: &mut [Step]) {
    let whole = |s: &&Step| matches!(s.song, State::Whole(_));
    let near = steps.iter().rev().take_while(whole).count();
    let first = steps.len() - near;
    if near > NEAR
        && let Some(i) = (first..steps.len() - 1).find(|i| steps[*i].home.is_none())
        && (i == first || steps[i - 1].home.is_some())
        && let Some(patch) = patch_of(steps, i)
    {
        // The one below is to be of this one, and not of a song it has to itself.
        let (below, this) = steps.split_at_mut(i);
        if let (Some(below), State::Whole(song)) = (below.last_mut(), &this[0].song)
            && let State::Packed { patch, after: after @ Some(_) } = &mut below.song
            && let Some(p) = after.as_ref().and_then(|a| made_of(song, patch, a))
        {
            (*patch, *after) = (p, None);
        }
        steps[i].song = State::Packed { patch, after: None };
    }
}

/// A patch that was for `after`, as one for this song. They're mostly the same, but this may have been gone on with.
fn made_of(song: &Set, patch: &Arc<str>, after: &Json) -> Option<Arc<str>> {
    let (mut v, now) = (after.open()?, plain(song));
    if v == now {
        return Some(patch.clone());
    }
    apply(&mut v, &serde_json::from_str(patch).ok()?)?;
    Some(between(&now, &v).to_string().into())
}

/// These as a file has them, the oldest first, up to where there was another song.
fn packed(steps: &mut [Step], now: &Set) -> Vec<Line> {
    enum After<'a> {
        Song(&'a Set, Option<u64>),
        Packed,
    }
    let mut after = After::Song(now, None);
    let mut out = vec![];
    for step in steps.iter_mut().rev() {
        if step.home.is_some() {
            break;
        }
        let patch = match (&after, &step.song) {
            (_, State::Packed { patch, after: None }) => patch.clone(),
            (After::Song(s, id), State::Whole(b)) => match &step.patch {
                Some((of, patch)) if Some(*of) == *id => patch.clone(),
                _ => {
                    let patch: Arc<str> = between_songs(s, b).to_string().into();
                    step.patch = id.map(|id| (id, patch.clone()));
                    patch
                }
            },
            (After::Song(s, _), State::Packed { patch, after: Some(was) }) => match made_of(s, patch, was) {
                Some(patch) => patch,
                None => break,
            },
            _ => break,
        };
        out.push(Line { did: step.name.clone(), to: step.to.clone(), patch });
        after = match &step.song {
            State::Whole(s) => After::Song(s, Some(step.id)),
            State::Packed { .. } => After::Packed,
        };
    }
    out.reverse();
    out
}

impl History {
    fn step(&mut self, song: Set, name: String, to: String, home: Option<Home>) -> Step {
        self.made += 1;
        Step { song: State::Whole(Box::new(song)), name, to, home, id: self.made, patch: None }
    }
    pub fn push(&mut self, before: Set) {
        self.push_named(before, String::new(), String::new());
    }
    /// `to`: what it was done to, as `changed` has it.
    pub fn push_named(&mut self, before: Set, name: String, to: String) {
        let step = self.step(before, name, to, None);
        self.undo.push(step);
        pack(&mut self.undo);
        self.redo.clear();
    }
    /// The last step's been put back by hand: it's no step any more.
    pub fn forget_last(&mut self) {
        pop(&mut self.undo);
    }
    /// The last step put another song in place of the one kept there.
    pub fn was_in(&mut self, home: Home) {
        if let Some(s) = self.undo.last_mut() {
            s.home = Some(home);
        }
    }
    /// A song's been opened, as the last step: what was done to it before goes on top, to be undone first. (If it
    /// wasn't a step, it's the same song again, and its file knows all there was.)
    pub fn take_up(&mut self, undo: Vec<Step>, redo: Vec<Step>, stepped: bool) {
        if !stepped && !undo.is_empty() {
            self.undo.clear();
        }
        for mut s in undo {
            self.made += 1;
            s.id = self.made;
            self.undo.push(s);
        }
        self.redo = redo;
    }
    /// The steps as the song's file keeps them: what there is to undo, and to redo.
    pub fn packed(&mut self, now: &Set) -> (Vec<Line>, Vec<Line>) {
        (packed(&mut self.undo, now), packed(&mut self.redo, now))
    }
    /// Work out ahead some of what saving will want, for so long: for hundreds of steps in a big song it takes seconds.
    pub fn get_ready(&mut self, long: Duration) {
        let began = Instant::now();
        for i in (0..self.undo.len().saturating_sub(1)).rev() {
            let another = self.undo[i].home.is_some() || self.undo[i + 1].home.is_some();
            if another || began.elapsed() > long || patch_of(&mut self.undo, i).is_none() {
                return;
            }
        }
    }
    /// How many steps of this song there are to undo and redo beyond the nearest `keep` of each, and about how many
    /// bytes they take in its file.
    pub fn beyond(&self, keep: usize) -> (usize, usize) {
        let size = |s: &Step| {
            let patch = match &s.song {
                State::Packed { patch, .. } => patch.len(),
                State::Whole(_) => s.patch.as_ref().map_or(0, |p| p.1.len()),
            };
            s.name.len() + s.to.len() + patch
        };
        let all = [&self.undo, &self.redo];
        let far = all.into_iter().flat_map(|l| l.iter().rev().take_while(|s| s.home.is_none()).skip(keep));
        far.fold((0, 0), |(n, all), s| (n + 1, all + size(s)))
    }
    /// Let go of all but the nearest `keep`. The way back to a song that was open before stays.
    pub fn compress(&mut self, keep: usize) {
        for steps in [&mut self.undo, &mut self.redo] {
            let own = steps.iter().rev().take_while(|s| s.home.is_none()).count();
            let first = steps.len() - own;
            steps.drain(first..first + own.saturating_sub(keep));
        }
    }
    /// After an undo, whether it led back to another song: `file` and `versions` are then that one's.
    pub fn undid_to(&mut self, file: &mut Option<std::path::PathBuf>, versions: &mut Versions) -> bool {
        swap(self.redo.last_mut(), file, versions)
    }
    /// And after a redo.
    pub fn redid_to(&mut self, file: &mut Option<std::path::PathBuf>, versions: &mut Versions) -> bool {
        swap(self.undo.last_mut(), file, versions)
    }
    pub fn undo(&mut self, now: &Set) -> Option<Set> {
        let (song, s) = pop(&mut self.undo)?;
        let back = self.step(now.clone(), s.name, s.to, s.home);
        self.redo.push(back);
        pack(&mut self.redo);
        Some(song)
    }
    pub fn redo(&mut self, now: &Set) -> Option<Set> {
        let (song, s) = pop(&mut self.redo)?;
        let back = self.step(now.clone(), s.name, s.to, s.home);
        self.undo.push(back);
        pack(&mut self.undo);
        Some(song)
    }
    /// Call the last step something else.
    pub fn name_last(&mut self, name: String) {
        if let Some(s) = self.undo.last_mut() {
            s.name = name;
        }
    }
    /// The song as it was before the last step.
    pub fn before_last(&self) -> Option<Set> {
        let step = self.undo.last().filter(|s| s.home.is_none())?;
        match &step.song {
            State::Whole(s) => Some((**s).clone()),
            State::Packed { patch, after } => {
                let mut v = after.as_ref()?.open()?;
                apply(&mut v, &serde_json::from_str(patch).ok()?)?;
                Set::from_value(&v).ok()
            }
        }
    }
    /// Whether the next undo (or redo) puts another song in this one's place.
    pub fn undo_changes_song(&self) -> bool {
        self.undo.last().is_some_and(|s| s.home.is_some())
    }
    pub fn redo_changes_song(&self) -> bool {
        self.redo.last().is_some_and(|s| s.home.is_some())
    }
    /// Where it's got to, for [`History::as_one`].
    pub fn mark(&self) -> usize {
        self.undo.len()
    }
    /// Make one step of all there have been since then, unless one of them led to another song.
    pub fn as_one(&mut self, since: usize) {
        if self.undo.len() <= since + 1 || self.undo[since..].iter().any(|s| s.home.is_some()) {
            return;
        }
        // What the last was called is what they were for.
        let Some((mut song, last)) = pop(&mut self.undo) else { return };
        if matches!(self.undo[since].song, State::Whole(_)) {
            self.undo.truncate(since + 1);
        }
        while self.undo.len() > since {
            let Some((before, _)) = pop(&mut self.undo) else { break };
            song = before;
        }
        let one = self.step(song, last.name, last.to, None);
        self.undo.push(one);
    }
    /// What the steps did, the latest first.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.undo.iter().rev().map(|s| s.name.as_str())
    }
    /// What undone steps did, the next to redo first.
    pub fn redo_names(&self) -> impl Iterator<Item = &str> {
        self.redo.iter().rev().map(|s| s.name.as_str())
    }
    /// What those were done to, beside their names. (Empty: to the song.)
    pub fn done_to(&self) -> impl Iterator<Item = &str> {
        self.undo.iter().rev().map(|s| s.to.as_str())
    }
    pub fn redo_to(&self) -> impl Iterator<Item = &str> {
        self.redo.iter().rev().map(|s| s.to.as_str())
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}

/// A step from a file. `after` is the song after it, for the one that's next.
pub(super) fn from_file(line: Line, after: Option<Json>) -> Step {
    let song = State::Packed { patch: line.patch, after };
    Step { song, name: line.did, to: line.to, home: None, id: 0, patch: None }
}
