// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Recording: what to, what of, and what's made of it when it stops.

use super::*;

/// How the song's been too loud.
#[derive(Clone, Copy)]
pub(super) struct Over {
    pub(super) peak: f32,
    pub(super) times: u32,
    pub(super) last: std::time::Instant,
    /// Where Master was
    pub(super) volume: f32,
}

impl App {
    /// Where recordings go: beside the set, or in the data folder.
    pub(super) fn recordings_dir(&self) -> PathBuf {
        match &self.path {
            Some(p) => p.parent().map(|d| d.join("Recordings")).unwrap_or_else(|| data_dir().join("recordings")),
            None => data_dir().join("recordings"),
        }
    }

    /// Whether there's a track to record on. With only one it could be, it needn't be chosen first;
    /// with none, there's nothing to click, and what to do about that is said.
    pub(super) fn somewhere_to_record(&mut self) -> bool {
        let takes = |t: &&crate::model::Track| matches!(t.kind, Kind::Instrument | Kind::Audio);
        let could: Vec<u64> = self.set.tracks.iter().filter(takes).map(|t| t.id).collect();
        let chosen = self.track.is_some_and(|t| could.contains(&t));
        match could[..] {
            [] => {
                let first = match self.view {
                    View::Arrange | View::Clips => "Choose Record",
                    _ => "In Arrange, choose Record",
                };
                self.status = format!(
                    "There's no track to record on yet. {first} for a voice, or Piano to play with the letters"
                );
                return false;
            }
            [one] if !chosen => self.track = Some(one),
            _ => {}
        }
        true
    }

    /// Nothing at all from the microphone for a few seconds is said while there's still time to do
    /// something about it, and no longer than it's so. (A live one's never quite silent.).
    pub(super) fn heed_silence(&mut self) {
        let hears = |f: &&TakeFile| self.set.track(f.track).is_some_and(|t| t.from.of_card());
        let mut sung = self.rec_files.iter().filter(hears).peekable();
        if !self.recording || sung.peek().is_none() {
            return;
        }
        let long = self.rec_files.iter().filter(hears).any(|f| f.wave.len() >= WAVES * 3);
        let silent = sung.all(|f| f.wave.iter().all(|v| *v < 2e-4));
        let said = self.status.starts_with(NO_SOUND_IN);
        if long && silent && !said {
            self.status = format!("{NO_SOUND_IN}. {}", mic_help());
        } else if !silent && said {
            self.status = self.recording_line();
        }
    }

    /// To sing to something that's been brought in, there's to be a track beside it: on its own, the
    /// one would lie on top of the other. (Not if its Rec was pressed: then that's what's wanted.).
    pub(super) fn beside_the_backing(&mut self) {
        let backing = |c: &Clip| {
            let brought = |id: u64| self.set.sounds.iter().any(|s| s.id == id && !s.recorded_here());
            !c.mute && c.start + c.length > self.playhead + 0.25 && c.audio.as_ref().is_some_and(|a| brought(a.sound))
        };
        let on = self.track.and_then(|t| self.set.track(t));
        if on.is_some_and(|t| t.kind == Kind::Audio && t.from.of_card() && t.clips.iter().any(backing)) {
            let _ = self.act_first(Message::AddTrack(Kind::Audio, Instrument::kit()));
        }
    }

    /// Something that has to wait till the recording's done.
    pub(super) fn not_yet(&mut self, what: &str) -> Task<Message> {
        self.tempo = format!("{:.1}", self.set.tempo);
        self.status = format!("Still recording. Press the red button first, then {what}");
        Task::none()
    }

    /// Latch and write: keep writing while it plays.
    pub(super) fn keep_writing(&mut self) {
        if !self.playing {
            return;
        }
        match self.auto_mode {
            AutoMode::Latch => {
                if self.latched.is_empty() {
                    return;
                }
                for (t, g, v) in self.latched.clone() {
                    self.put_point(t, g, v);
                }
                self.dirty = true;
                self.sync();
            }
            AutoMode::Write => {
                let Some(id) = self.track else { return };
                let targets: Vec<Target> = self
                    .set
                    .track(id)
                    .map(|t| t.automation.iter().filter(|l| l.on).map(|l| l.target.clone()).collect())
                    .unwrap_or_default();
                if targets.is_empty() {
                    return;
                }
                for g in targets {
                    if let Some(v) = self.static_value(id, &g) {
                        self.put_point(id, g, v);
                    }
                }
                self.dirty = true;
                self.sync();
            }
            _ => {}
        }
    }

    /// End a recording: notes into clips on armed instrument tracks, audio into a file and clips
    /// on armed audio tracks, all as one edit.
    pub(super) fn finish_recording(&mut self) {
        self.clicking = false;
        self.tick_audio();
        self.lay_played(true);
        let laid = self.laid();
        self.status.clear();
        let end = self.playhead;
        let (ls, le) = (self.set.loop_start, self.set.loop_end);
        let rounds = self.rec_rounds;
        let cut = |passes: usize| passes > 1 && passes == rounds + 1 && end < le - (le - ls) * 0.03;
        type Played = (u64, Vec<(f64, Note)>, Option<Vec<Vec<(f64, Note)>>>, Vec<crate::model::Moved>);
        // Each armed track has what was played on the keyboard that plays it.
        let played: Vec<Played> = self
            .set
            .tracks
            .iter()
            .filter(|t| t.arm && t.kind == Kind::Instrument)
            .map(|t| {
                let own = |n: &&RecNote| audio::takes_from(&self.set, t, n.who);
                let all: Vec<RecNote> = self.rec_notes.iter().filter(own).cloned().collect();
                // Going round the loop: each time round is a take.
                let passes = all.iter().map(|n| n.pass).max().unwrap_or(0) as usize + 1;
                let of = |p: usize| all.iter().filter(|n| n.pass as usize == p).cloned().collect::<Vec<_>>();
                let takes = (self.set.looping && passes > 1)
                    .then(|| (0..passes).map(|p| edit::pair_notes(&of(p), le)).collect::<Vec<_>>());
                // Stopped part-way round, there's only part of the last.
                let notes_in =
                    |p: &usize| all.iter().any(|n| n.pass as usize == *p && n.what == audio::Played::Note && n.on);
                let before = (0..passes - 1).rev().find(notes_in);
                let heard = before.filter(|_| cut(passes)).unwrap_or(passes - 1);
                let moves = edit::recorded_moves(&if takes.is_some() { of(heard) } else { all.clone() });
                (t.id, edit::pair_notes(&all, end), takes, moves)
            })
            .collect();
        let taken = std::mem::take(&mut self.rec_files);
        let frames = std::mem::take(&mut self.rec_frames) / 2 / taken.len().max(1);
        let from = self.rec_audio_from;
        let mut sounds = vec![];
        for TakeFile { track, file, w, .. } in taken {
            let Some(mut w) = w else { continue };
            // Whole frames only, or the file can't be finished.
            if w.len() % 2 == 1 {
                let _ = w.write_sample(0.0f32);
            }
            let done = w.finalize();
            if let (Err(e), true) = (&done, frames > 0) {
                // What there is of it is kept: it may still be saved by hand.
                self.status = format!("Couldn't finish the recording ({e}). What there is: {}", file.display());
            } else if frames > 0 && self.set.track(track).is_none() {
                self.status = format!("Its track is gone. The recording is in {}", file.display());
            } else if frames > 0 {
                // Read back: a long take streams from disk.
                match pool::load(&file, self.rate) {
                    Ok(a) => sounds.push((track, file, Arc::new(a))),
                    Err(e) => self.status = format!("Couldn't read the recording back: {e}"),
                }
            } else {
                self.status = "Nothing was recorded: it was stopped before it began".into();
                let _ = std::fs::remove_file(&file);
            }
        }
        // A Mac that hasn't let Prismo hear hands it silence, and says nothing.
        let mute = |a: &Audio| a.peaks.iter().all(|(lo, hi)| lo.abs().max(hi.abs()) < 2e-4);
        let silent = !sounds.is_empty() && sounds.iter().all(|(_, _, a)| mute(a));
        let how_loud = sounds.iter().find_map(|(_, _, a)| loud_or_quiet(a));
        let unplayed = laid.is_none()
            && !played.is_empty()
            && sounds.is_empty()
            && played.iter().all(|(_, notes, _, moves)| notes.is_empty() && moves.is_empty());
        let rate = self.rate;
        let shared = self.player.as_ref().map(|p| p.shared.clone());
        let late = |f: crate::model::From| shared.as_ref().map_or(0.0, |s| s.late(f));
        let base = self.path.as_ref().and_then(|p| p.parent()).map(Path::to_path_buf);
        let mut new_sounds = vec![];
        let mut added = None;
        let mut made: Vec<u64> = vec![];
        let mut fresh = std::mem::take(&mut self.fresh);
        let mut over = (0, 0);
        self.edit(|s| {
            for (t, notes, note_takes, _) in &played {
                if notes.is_empty() {
                    continue;
                }
                // Over what's there already, every time round adds to it (a beat built up a drum
                // at a time); on an empty stretch, each time round is a take to choose from.
                let there = s.track(*t).is_some_and(|t| {
                    let over = |c: &Clip| notes.iter().any(|(at, _)| *at >= c.start - 0.06 && *at < c.start + c.length);
                    t.clips.iter().filter(|c| c.audio.is_none()).any(over)
                });
                if there {
                    let had: Vec<(u64, usize)> =
                        s.track(*t).map_or(vec![], |t| t.clips.iter().map(|c| (c.id, c.notes.len())).collect());
                    let into = edit::overdub(s, *t, &notes);
                    for c in &into {
                        // What's played is put after what was there.
                        let from = had.iter().find(|h| h.0 == *c).map_or(0, |h| h.1);
                        let its = s.clip(*c).map_or(&[][..], |(_, c)| &c.notes[from..]);
                        fresh.extend(its.iter().map(|n| (*c, n.clone())));
                    }
                    let name = into.first().and_then(|c| s.clip(*c)).map(|(_, c)| c.name.clone()).unwrap_or_default();
                    let n = notes.len();
                    added = Some(format!("Added {n} note{} to {name}", if n == 1 { "" } else { "s" }));
                    continue;
                }
                match &note_takes {
                    Some(p) => {
                        made.extend(edit::add_takes(s, *t, p, ls, le, cut(p.len())));
                    }
                    None => {
                        made.extend(edit::add_recorded(s, *t, &notes));
                    }
                }
            }
            for (t, _, _, moves) in &played {
                edit::add_moves(s, *t, moves);
            }
            for (track, file, a) in &sounds {
                let id = s.new_id();
                let stored = base
                    .as_ref()
                    .and_then(|b| file.strip_prefix(b).ok())
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_else(|| file.to_string_lossy().into_owned());
                let name = s.track(*track).map_or("Recording".into(), |t| format!("{} take", t.name));
                s.sounds.push(Sound { id, name, path: stored });
                let late = late(s.track(*track).map(|t| t.from).unwrap_or_default());
                let mut new = edit::lay_recording(s, *track, id, from, a.frames as f64 / rate, late);
                if let Some(c) = new.filter(|_| !mute(a)) {
                    let sounds = s.sounds.clone();
                    let ours = |id: u64| sounds.iter().any(|x| x.id == id && x.recorded_here());
                    let (gone, kept) = edit::record_over(s, c, ours);
                    over = (over.0 + gone, over.1 + kept);
                } else if let Some(c) = new
                    && let Some((a, b)) = s.clip(c).map(|(_, c)| (c.start, c.start + c.length))
                    && let Some(t) = s.track_mut(*track)
                    && t.clips.iter().any(|x| x.id != c && x.start < b && x.start + x.length > a)
                {
                    // Silence would only hide what's there.
                    t.clips.retain(|x| x.id != c);
                    new = None;
                }
                made.extend(new);
                new_sounds.push((id, a.clone()));
            }
        });
        let mut lately = made.clone();
        for (c, _) in &fresh {
            if !lately.contains(c) {
                lately.push(*c);
            }
        }
        self.played = Some((lately, std::time::Instant::now()));
        self.fresh = fresh;
        // With a clip looped to be built up, adding is what's meant; if it's only that the song goes
        // round, it may be another try.
        self.fresh_laid = laid.is_some() && self.looping.is_some();
        if let Some(a) = laid.clone().or(added) {
            self.status = a;
        } else if let Some(n) = made.iter().filter_map(|c| self.set.clip(*c)).map(|(_, c)| c.takes.len()).max() {
            let part = made
                .iter()
                .filter_map(|c| self.set.clip(*c))
                .any(|(_, c)| c.takes.last().is_some_and(|t| t.name.ends_with("(part)")));
            self.status = if over.1 > 0 {
                "This one plays now. Double-click the clip to go back to the one before".into()
            } else if over.0 > 0 {
                format!("Recorded in place of what was there. Undo ({}) brings that back", tips::keys("Cmd+Z"))
            } else if n > 1 && part {
                format!("Recorded {n} takes. The last whole one plays: double-click the clip to choose another")
            } else if n > 1 {
                format!("Recorded {n} takes, and the last one plays. Double-click the clip to choose another")
            } else {
                {
                    // Where it can't be seen, that's said.
                    let on = made.iter().find_map(|c| self.set.clip(*c)).map(|(t, _)| t.name.clone());
                    let there = match on.filter(|_| self.view != View::Arrange) {
                        Some(on) => format!("Recorded onto {on}, in Arrange"),
                        None => "Recorded".into(),
                    };
                    format!("{there}. Press Play to hear it, or Undo ({}) to try again", tips::keys("Cmd+Z"))
                }
            };
        }
        if let (false, Some(how)) = (silent, how_loud) {
            self.status = format!("{how}. To try again, press Undo ({}) first", tips::keys("Cmd+Z"));
        }
        if silent {
            self.status = format!("Couldn't hear anything. {}", mic_help());
        } else if unplayed && self.view != View::Clips {
            self.status = if self.piano {
                "Nothing was played. Press Record, then play with the letters: A is the first note"
            } else {
                "Nothing was played. Press Record, then play your keyboard, or press Keys to play with the letters"
            }
            .into();
        }
        if !new_sounds.is_empty() {
            self.pool.sounds.extend(new_sounds);
            self.send_pool();
        }
        self.rec_notes.clear();
        self.rec_from = None;
        self.grid_tick();
        self.lay_down(end);
        if self.view == View::Clips && self.status.is_empty() {
            self.status = "Nothing was recorded: no clip was started. To play one in, click an empty square, then \
                           press the red button"
                .into();
        }
    }

    /// The pictures of what's being recorded: how loud each has been, this time round, up to now.
    pub(super) fn recording_waves(&self) -> Vec<(u64, &[f32])> {
        let Some((from, to)) = self.recording_span() else { return vec![] };
        let secs = time::seconds(&self.set, to) - time::seconds(&self.set, from);
        let n = (secs.max(0.0) * WAVES as f64) as usize;
        self.rec_files.iter().map(|f| (f.track, &f.wave[f.wave.len().saturating_sub(n)..])).collect()
    }

    pub fn recording_span(&self) -> Option<(f64, f64)> {
        // Been round once, it's from the start of the loop.
        let from = if self.rec_rounds > 0 { Some(self.set.loop_start) } else { self.rec_from };
        if self.recording { from.map(|f| (f, self.playhead.max(f))) } else { None }
    }

    /// How much of the song there is to come in on when singing or playing from here, in beats: the bar
    /// before, if something's heard in it. (Recording only inside the loop, there's what's before that;
    /// and with it playing already, or a clip going round, it's from there and then.).
    pub(super) fn run_up(&self, from: f64) -> f64 {
        let by_hand = |t: &crate::model::Track| t.kind == Kind::Instrument || t.kind == Kind::Audio && t.from.of_card();
        let sung = self.set.tracks.iter().any(|t| t.arm && by_hand(t));
        let bar = time::bar_of(&self.set, (from - 1e-6).max(0.0)).2.min(from);
        let going = self.playing || self.looping.is_some();
        if !sung || going || self.set.punch || self.view == View::Clips || bar < 1.0 {
            return 0.0;
        }
        let plays = |c: &Clip| {
            !c.mute
                && (!c.notes.is_empty() || c.audio.is_some())
                && c.start < from - 1e-6
                && c.start + c.length > from - bar + 1e-6
        };
        let heard = self.set.tracks.iter().any(|t| !self.set.muted(t.id) && t.clips.iter().any(plays));
        if heard { bar } else { 0.0 }
    }

    /// The tracks being recorded, by name.
    pub fn taking(&self) -> String {
        let of: Vec<&str> = self.set.tracks.iter().filter(|t| t.arm).map(|t| t.name.as_str()).collect();
        match of[..] {
            [] => "what's played".into(),
            [one] => one.into(),
            [a, b] => format!("{a} and {b}"),
            _ => format!("{} tracks", of.len()),
        }
    }

    /// A clip's notes with what's just been played in it put in time, if it's out of it.
    pub(super) fn tidied(&self, clip: u64) -> Option<Vec<Note>> {
        let (_, c) = self.set.clip(clip)?;
        let fresh: Vec<Note> = self.fresh.iter().filter(|f| f.0 == clip).map(|f| f.1.clone()).collect();
        match () {
            _ if c.audio.is_some() => None,
            _ if fresh.is_empty() => edit::in_time(c),
            _ => edit::in_time_over(c, &fresh, self.goes_round(c)),
        }
    }

    /// The clips that had notes in them already when they were just played over, with what's new: it may
    /// have been another try. (Going round and round, it's for adding to.).
    pub fn played_over(&self) -> Vec<(u64, Vec<Note>)> {
        let lately = self.played.as_ref().is_some_and(|p| !self.recording && p.1.elapsed().as_secs() < 90);
        if !lately || self.fresh_laid {
            return vec![];
        }
        let mut out: Vec<(u64, Vec<Note>)> = vec![];
        for (id, n) in &self.fresh {
            let Some((_, c)) = self.set.clip(*id) else { continue };
            // Moved or taken back since, it's no longer just been played.
            if !c.notes.contains(n) {
                continue;
            }
            match out.iter_mut().find(|o| o.0 == *id) {
                Some(o) => o.1.push(n.clone()),
                None => out.push((*id, vec![n.clone()])),
            }
        }
        out.retain(|(id, new)| self.set.clip(*id).is_some_and(|(_, c)| c.notes.len() > new.len()));
        out
    }

    /// What's just been played in, if it's out of time.
    pub fn loose(&self) -> Vec<u64> {
        let lately = self.played.as_ref().filter(|p| !self.recording && p.1.elapsed().as_secs() < 90);
        let out = |c: &&u64| self.tidied(**c).is_some();
        lately.map_or(vec![], |p| p.0.iter().filter(out).copied().collect())
    }
}
