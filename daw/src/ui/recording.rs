// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Recording: what to, what of, and what's made of it when it stops.

use super::*;
use crate::model::Track;

/// What to do about a recording that was stopped while it was still counting.
const WAIT_FOR_IT: &str = "The clicks are to get ready by: it records after them";

/// How the song's been too loud.
#[derive(Clone, Copy)]
pub(super) struct Over {
    pub(super) peak: f32,
    pub(super) times: u32,
    pub(super) last: std::time::Instant,
    /// Where Master was
    pub(super) volume: f32,
}

/// A track's notes as they were played.
struct PlayedOn {
    track: u64,
    /// Each with the beat it's at.
    notes: Vec<(f64, Note)>,
    /// The same by each time round the loop, if it went round.
    takes: Option<Vec<Vec<(f64, Note)>>>,
    /// The bends and pedals.
    moves: Vec<crate::model::Moved>,
}

/// A recording of a track, finished and read back.
pub(super) struct Taken {
    pub(super) track: u64,
    pub(super) file: PathBuf,
    pub(super) audio: Arc<Audio>,
    /// Its file stopped before the recording did.
    pub(super) cut: bool,
}

impl Taken {
    fn is_silent(&self) -> bool {
        self.audio.peaks.iter().all(|(lo, hi)| lo.abs().max(hi.abs()) < 2e-4)
    }
}

/// What came of a recording.
#[derive(Default)]
pub(super) struct Recorded {
    /// The new clips.
    pub(super) made: Vec<u64>,
    /// Notes put into clips that were there, with the clip.
    fresh: Vec<(u64, Note)>,
    /// What's said of those.
    added: Option<String>,
    pub(super) sounds: Vec<(u64, Arc<Audio>)>,
    /// How many recordings it took the place of, and how many of those were kept as takes.
    gone: usize,
    kept: usize,
}

impl Recorded {
    /// Over notes that are there already, every time round adds to them: a beat built up a drum at a time.
    /// On an empty stretch, each time round is a take to choose from.
    fn lay_notes(&mut self, s: &mut Set, played: &PlayedOn, cut_short: bool) {
        let PlayedOn { track, notes, takes, .. } = played;
        if notes.is_empty() {
            return;
        }
        let Some(t) = s.track(*track) else { return };
        let over = |c: &&Clip| notes.iter().any(|(at, _)| *at >= c.start - 0.06 && *at < c.start + c.length);
        if !t.clips.iter().filter(|c| c.audio.is_none()).any(|c| over(&c)) {
            let (start, end) = (s.loop_start, s.loop_end);
            match takes {
                Some(takes) => self.made.extend(edit::add_takes(s, *track, takes, start, end, cut_short)),
                None => self.made.extend(edit::add_recorded(s, *track, notes)),
            }
            return;
        }
        let had: Vec<(u64, usize)> = t.clips.iter().map(|c| (c.id, c.notes.len())).collect();
        let into = edit::overdub(s, *track, notes);
        for (_, clip) in into.iter().filter_map(|c| s.clip(*c)) {
            // What's played is put after what was there.
            let from = had.iter().find(|h| h.0 == clip.id).map_or(0, |h| h.1);
            self.fresh.extend(clip.notes[from..].iter().map(|n| (clip.id, n.clone())));
        }
        let name = into.first().and_then(|c| s.clip(*c)).map_or("", |(_, c)| c.name.as_str());
        let count = notes.len();
        self.added = Some(format!("Added {count} note{} to {name}", if count == 1 { "" } else { "s" }));
    }

    /// `at`: the beat it began at, how late it came in, and its rate.
    pub(super) fn lay_sound(
        &mut self,
        s: &mut Set,
        taken: &Taken,
        folder: Option<&Path>,
        (from, late, rate): (f64, f64, f64),
    ) {
        let Taken { track, file, audio, .. } = taken;
        let id = s.new_id();
        // One beside the project is written without its folder, so that they can be moved together.
        let beside = folder.and_then(|f| file.strip_prefix(f).ok()).unwrap_or(file);
        let name = s.track(*track).map_or("Recording".into(), |t| format!("{} take", t.name));
        s.sounds.push(Sound { id, name, path: beside.to_string_lossy().into_owned() });
        self.sounds.push((id, audio.clone()));
        let Some(clip) = edit::lay_recording(s, *track, id, from, audio.frames as f64 / rate, late) else { return };
        if !taken.is_silent() {
            let sounds = s.sounds.clone();
            let ours = |id: u64| sounds.iter().any(|x| x.id == id && x.recorded_here());
            let (gone, kept) = edit::record_over(s, clip, ours);
            self.gone += gone;
            self.kept += kept;
        } else if let Some((start, end)) = s.clip(clip).map(|(_, c)| (c.start, c.start + c.length))
            && let Some(t) = s.track_mut(*track)
            && t.clips.iter().any(|x| x.id != clip && x.start < end && x.start + x.length > start)
        {
            // Silence would only hide what's there.
            t.clips.retain(|x| x.id != clip);
            return;
        }
        self.made.push(clip);
    }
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
    /// something about it, and no longer than it's so. (A live one's never quite silent.)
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
    /// one would lie on top of the other. (Not if its Rec was pressed: then that's what's wanted.)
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
        let played = self.played_on_each(end);
        let files: Vec<PathBuf> = self.rec_files.iter().map(|f| f.file.clone()).collect();
        let sounds = self.close_takes();
        let mut done = self.lay_recorded(&played, &sounds);
        let mut lately = done.made.clone();
        for (clip, _) in &done.fresh {
            if !lately.contains(clip) {
                lately.push(*clip);
            }
        }
        self.played = Some((lately, std::time::Instant::now()));
        forget_unfinished(&files);
        self.fresh = std::mem::take(&mut done.fresh);
        // With a clip looped to be built up, adding is what's meant; if it's only that the song goes
        // round, it may be another try.
        self.fresh_laid = laid.is_some() && self.looping.is_some();
        let nothing_played = laid.is_none()
            && !played.is_empty()
            && sounds.is_empty()
            && played.iter().all(|p| p.notes.is_empty() && p.moves.is_empty());
        self.say_recorded(laid, &done, &sounds, nothing_played);
        if !done.sounds.is_empty() {
            self.pool.sounds.extend(done.sounds);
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

    /// Whether the last time round the loop was only begun, so that it's not a take to be heard.
    fn last_cut_short(&self, passes: usize) -> bool {
        let (start, end) = (self.set.loop_start, self.set.loop_end);
        passes > 1 && passes == self.rec_rounds + 1 && self.playhead < end - (end - start) * 0.03
    }

    /// What was played on each armed track, by the keyboard that plays it.
    fn played_on_each(&self, end: f64) -> Vec<PlayedOn> {
        let armed = self.set.tracks.iter().filter(|t| t.arm && t.kind == Kind::Instrument);
        armed.map(|t| self.played_on(t, end)).collect()
    }

    fn played_on(&self, t: &Track, end: f64) -> PlayedOn {
        let own = |n: &&RecNote| audio::takes_from(&self.set, t, n.who);
        let all: Vec<RecNote> = self.rec_notes.iter().filter(own).cloned().collect();
        let notes = edit::pair_notes(&all, end);
        // Going round the loop, each time round is a take.
        let passes = all.iter().map(|n| n.pass).max().unwrap_or(0) as usize + 1;
        if !self.set.looping || passes == 1 {
            return PlayedOn { track: t.id, notes, takes: None, moves: edit::recorded_moves(&all) };
        }
        let of = |pass: usize| all.iter().filter(|n| n.pass as usize == pass).cloned().collect::<Vec<_>>();
        let takes = (0..passes).map(|p| edit::pair_notes(&of(p), self.set.loop_end)).collect();
        // Stopped part-way round, there's only part of the last: the one before is what's heard.
        let has_notes = |p: &usize| of(*p).iter().any(|n| n.what == audio::Played::Note && n.on);
        let before = (0..passes - 1).rev().find(has_notes).filter(|_| self.last_cut_short(passes));
        let moves = edit::recorded_moves(&of(before.unwrap_or(passes - 1)));
        PlayedOn { track: t.id, notes, takes: Some(takes), moves }
    }

    /// Finish the files being recorded into, and read them back: a long take streams from disk.
    fn close_takes(&mut self) -> Vec<Taken> {
        let files = std::mem::take(&mut self.rec_files);
        let frames = std::mem::take(&mut self.rec_frames) / 2 / files.len().max(1);
        let mut taken = vec![];
        for mut take in files {
            let whole = take.finish();
            let TakeFile { track, file, .. } = take;
            if frames == 0 {
                self.status = match self.rec_led {
                    true => format!("Nothing was recorded: it was stopped before it began. {WAIT_FOR_IT}"),
                    false => "Nothing was recorded: it was stopped before it began".into(),
                };
                let _ = std::fs::remove_file(&file);
            } else if self.set.track(track).is_none() {
                self.status = format!("Its track is gone. The recording is in {}", file.display());
            } else {
                match pool::load(&file, self.rate) {
                    Ok(audio) => taken.push(Taken { track, file, audio: Arc::new(audio), cut: !whole }),
                    Err(e) => self.status = format!("Couldn't read the recording back: {e}"),
                }
            }
        }
        taken
    }

    /// All of it into the song, as one edit.
    fn lay_recorded(&mut self, played: &[PlayedOn], sounds: &[Taken]) -> Recorded {
        let mut done = Recorded { fresh: std::mem::take(&mut self.fresh), ..Default::default() };
        let (from, rate) = (self.rec_audio_from, self.rate);
        let folder = self.path.as_ref().and_then(|p| p.parent()).map(Path::to_path_buf);
        let shared = self.player.as_ref().map(|p| p.shared.clone());
        let cut_short = played.iter().map(|p| self.last_cut_short(p.takes.as_ref().map_or(0, Vec::len)));
        let cut_short: Vec<bool> = cut_short.collect();
        self.edit(|s| {
            for (p, cut_short) in played.iter().zip(cut_short) {
                done.lay_notes(s, p, cut_short);
            }
            for p in played {
                edit::add_moves(s, p.track, &p.moves);
            }
            for taken in sounds {
                let source = s.track(taken.track).map(|t| t.from).unwrap_or_default();
                let late = shared.as_ref().map_or(0.0, |x| x.late(source));
                done.lay_sound(s, taken, folder.as_deref(), (from, late, rate));
            }
        });
        done
    }

    /// Say how it went: what became of it, or what's to be done if nothing did.
    fn say_recorded(&mut self, laid: Option<String>, done: &Recorded, sounds: &[Taken], nothing_played: bool) {
        // Stopped as soon as it began, by somebody who took the count for the recording.
        let long = sounds.iter().map(|t| t.audio.frames as f64 / self.rate).reduce(f64::max);
        if let Some(long) = long.filter(|l| self.rec_led && *l < 1.0) {
            self.status = format!("Nothing but {long:.1} seconds was recorded. {WAIT_FOR_IT}");
            return;
        }
        // A Mac that hasn't let Prismo hear hands it silence, and says nothing.
        if !sounds.is_empty() && sounds.iter().all(|t| t.is_silent()) {
            self.status = format!("Couldn't hear anything. {}", mic_help());
            return;
        }
        if sounds.iter().any(|t| t.cut) {
            self.status =
                "Couldn't record all of it: the disk may be full. What was recorded before that is here".into();
            return;
        }
        if nothing_played && self.view != View::Clips {
            self.status = if self.piano {
                "Nothing was played. Press Record, then play with the letters: A is the first note"
            } else {
                "Nothing was played. Press Record, then play your keyboard, or press Keys to play with the letters"
            }
            .into();
            return;
        }
        if let Some(how) = sounds.iter().find_map(|t| loud_or_quiet(&t.audio)) {
            self.status = format!("{how}. To try again, press Undo ({}) first", tips::keys("Cmd+Z"));
        } else if let Some(words) = laid.or(done.added.clone()) {
            self.status = words;
        } else if !done.made.is_empty() {
            self.status = self.about_takes(done);
        }
    }

    fn about_takes(&self, done: &Recorded) -> String {
        let clips = || done.made.iter().filter_map(|c| self.set.clip(*c));
        let takes = clips().map(|(_, c)| c.takes.len()).max().unwrap_or(0);
        let part = clips().any(|(_, c)| c.takes.last().is_some_and(|t| t.name.ends_with("(part)")));
        let undo = tips::keys("Cmd+Z");
        if done.kept > 0 {
            return "This one plays now. Double-click the clip to go back to the one before".into();
        }
        if done.gone > 0 {
            return format!("Recorded in place of what was there. Undo ({undo}) brings that back");
        }
        if takes > 1 && part {
            return format!(
                "Recorded {takes} takes. The last whole one plays: double-click the clip to choose another"
            );
        }
        if takes > 1 {
            return format!("Recorded {takes} takes, and the last one plays. Double-click the clip to choose another");
        }
        // Where it can't be seen, that's said.
        let there = match clips().next().filter(|_| self.view != View::Arrange) {
            Some((track, _)) => format!("Recorded onto {}, in Arrange", track.name),
            None => "Recorded".into(),
        };
        format!("{there}. Press Play to hear it, or Undo ({undo}) to try again")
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

    /// How many clicks there are till it records, while it's only counting.
    pub fn clicks_to_go(&self) -> Option<u32> {
        let from = self.rec_from.filter(|_| self.recording && self.rec_led && self.rec_rounds == 0)?;
        let left = from - self.playhead;
        (left > 1e-6).then(|| self.clicks_in(left))
    }

    /// Whether singing or playing from here is along with the song, so that there's a count to come in on:
    /// something's heard in the bar before or the one after. (Recording only inside the loop, there's what's
    /// before that; and with it playing already, or a clip going round, it's from there and then.)
    pub(super) fn comes_in(&self, from: f64) -> bool {
        let by_hand = |t: &Track| t.kind == Kind::Instrument || t.kind == Kind::Audio && t.from.of_card();
        let sung = self.set.tracks.iter().any(|t| t.arm && by_hand(t));
        let going = self.playing || self.looping.is_some();
        if !sung || going || self.set.punch || self.view == View::Clips {
            return false;
        }
        let bar = time::bar_of(&self.set, from.max(0.0)).2;
        let plays = |c: &Clip| {
            !c.mute
                && (!c.notes.is_empty() || c.audio.is_some())
                && c.start < from + bar - 1e-6
                && c.start + c.length > from - bar + 1e-6
        };
        self.set.tracks.iter().any(|t| !self.set.muted(t.id) && t.clips.iter().any(plays))
    }

    /// Whether it's a sound that's recorded, and not keys.
    pub(super) fn sings(&self) -> bool {
        self.set.tracks.iter().any(|t| t.arm && t.kind == Kind::Audio)
    }

    /// How many clicks there are in so many beats, here.
    pub(super) fn clicks_in(&self, beats: f64) -> u32 {
        let from = self.rec_from.unwrap_or(self.playhead);
        (beats / time::click_step(&self.set, from.max(0.0)) - 1e-6).ceil().max(0.0) as u32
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
    /// have been another try. (Going round and round, it's for adding to.)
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
