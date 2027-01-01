// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Playing over a clip that goes round, a layer at a time: each note's in the clip as soon as it's let
//! go of, so it's seen, and heard the next time round. Each time round is a step for Undo.

use super::{App, Message, View, tips};
use crate::audio::{self, Played, RecNote};
use crate::edit;
use crate::model::{Kind, Note};

/// What's been put in clips by the recording that's going on.
#[derive(Default)]
pub struct Layers {
    /// The notes, each with the clip it went in.
    pub(super) fresh: Vec<(u64, Note)>,
    /// What the last of those is called.
    name: String,
    /// How many times round had something played.
    rounds: usize,
    /// The last of them, and how many changes the song had had by the end of it.
    last: Option<(u32, u64)>,
}

/// The notes that have been let go of, each with where it is in the song: they're taken out of
/// what's been played. The loop's end is the end of any that's held past it; `now`, if it's all
/// over, of any that's held still.
pub fn let_go(
    played: &mut Vec<RecNote>,
    mine: impl Fn(&RecNote) -> bool,
    end: f64,
    now: Option<f64>,
) -> Vec<(u32, f64, Note)> {
    let mut out = vec![];
    let mut i = 0;
    while i < played.len() {
        let on = played[i];
        if on.what != Played::Note || !on.on || on.velocity <= 0.0 || !mine(&on) {
            i += 1;
            continue;
        }
        let same = |n: &RecNote| n.key == on.key && n.who == on.who;
        let off = (i + 1..played.len()).find(|k| {
            let n = &played[*k];
            n.what == Played::Note && same(n) && (!n.on || n.velocity <= 0.0)
        });
        if off.is_none() && now.is_none() {
            i += 1;
            continue;
        }
        let to = match off {
            Some(k) if played[k].pass == on.pass => played[k].beat,
            None => now.filter(|n| *n > on.beat).unwrap_or(end),
            _ => end,
        };
        // With how it was bent and pressed meanwhile, in that time round.
        let last = off.unwrap_or(played.len() - 1);
        let its: Vec<usize> = (i..=last)
            .filter(|k| *k == i || Some(*k) == off || matches!(played[*k].what, Played::Touch(_)) && same(&played[*k]))
            .collect();
        let events: Vec<RecNote> =
            its.iter().filter(|k| Some(**k) != off).map(|k| played[*k]).filter(|n| n.pass == on.pass).collect();
        out.extend(edit::pair_notes(&events, to).into_iter().map(|(at, n)| (on.pass, at, n)));
        for k in its.into_iter().rev() {
            played.remove(k);
        }
    }
    out
}

impl App {
    /// The tracks being recorded on that have a clip all the way round the loop.
    fn layered(&self) -> Vec<u64> {
        let s = &self.set;
        if !s.looping || s.punch || self.view == View::Clips {
            return vec![];
        }
        let round = |c: &crate::model::Clip| {
            c.audio.is_none() && c.start <= s.loop_start + 1e-6 && c.start + c.length >= s.loop_end - 1e-6
        };
        let on = s.tracks.iter().filter(|t| t.arm && t.kind == Kind::Instrument && t.clips.iter().any(round));
        on.map(|t| t.id).collect()
    }

    /// Put what's just been played into the clips it was played over. When it's all over, what's
    /// still held is let go of.
    pub(super) fn lay_played(&mut self, over: bool) {
        if !self.recording || self.rec_notes.is_empty() {
            return;
        }
        let (from, end) = (self.set.loop_start, self.set.loop_end);
        for t in self.layered() {
            let mut played = std::mem::take(&mut self.rec_notes);
            let mine = |n: &RecNote| {
                (from - 0.06..end).contains(&n.beat)
                    && self.set.track(t).is_some_and(|t| audio::takes_from(&self.set, t, n.who))
            };
            let new = let_go(&mut played, mine, end, over.then_some(self.playhead));
            self.rec_notes = played;
            for (pass, at, note) in new {
                self.lay(t, pass, at, note);
            }
        }
    }

    fn lay(&mut self, track: u64, pass: u32, at: f64, note: Note) {
        let seen = self.notes_seen().max(1);
        let mut into = vec![];
        // As long as nothing else has been done since, it's all one step.
        if self.layers.last == Some((pass, self.edits)) {
            into = edit::overdub(&mut self.set, track, &[(at, note)]);
            self.edits += 1;
            self.sync();
        } else {
            self.doing = super::step_name(&Message::Record);
            self.edit(|s| into = edit::overdub(s, track, &[(at, note)]));
            self.layers.rounds += 1;
        }
        self.layers.last = Some((pass, self.edits));
        if let Some((_, c)) = into.first().and_then(|c| self.set.clip(*c)) {
            self.layers.name = c.name.clone();
            let n = c.notes.last().cloned();
            self.layers.fresh.extend(into.first().copied().zip(n));
        }
        if into.first() == self.open.as_ref() && self.notes_seen() < seen {
            self.follow_notes(seen);
        }
    }

    /// Take away what was played the last time round, and go on. Whether there was any.
    pub(super) fn unlay(&mut self) -> bool {
        let Some((_, edits)) = self.layers.last else { return false };
        if edits != self.edits || self.layers.rounds == 0 {
            return false;
        }
        let Some(s) = self.history.undo(&self.to_keep(self.set.clone())) else { return false };
        self.set = s;
        self.loop_was();
        self.dirty = true;
        self.after_history();
        self.keep_looping();
        self.layers.rounds -= 1;
        // What's played next is a step of its own.
        self.layers.last = Some((u32::MAX, self.edits));
        self.status = "The last layer's gone. Still recording: play it again".into();
        true
    }

    /// What there is to say of it, when it's over.
    pub(super) fn laid(&mut self) -> Option<String> {
        let l = std::mem::take(&mut self.layers);
        self.fresh = l.fresh;
        (l.rounds > 0).then(|| {
            let what = if self.fresh.len() == 1 { "a note" } else { "what you played" };
            let undo = tips::keys("Cmd+Z");
            match l.rounds {
                1 => format!("Added {what} to {}. Undo ({undo}) takes it out", l.name),
                n => format!("Added {n} layers to {}. Undo ({undo}) takes them off one at a time", l.name),
            }
        })
    }

    pub(super) fn recording_line(&self) -> String {
        if self.view == View::Clips && !self.set.tracks.iter().any(|t| t.arm) {
            return "Recording which clips you start and stop. Press the red button again to end it".into();
        }
        let more = if self.layered().is_empty() { "" } else { ": each time round adds to it" };
        format!("Recording {}{more}. Press the red button again to stop", self.taking())
    }
}
