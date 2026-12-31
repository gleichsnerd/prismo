// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Recording into a square: what it waits for, what's caught on the way, and the clip it makes.

use super::*;

impl App {
    /// Whether something's being recorded into a square.
    pub fn taking_square(&self) -> bool {
        self.launcher.taking.is_some()
    }

    /// Clips are being started: it's no longer about an empty square that was chosen before.
    pub(super) fn leave_square(&mut self) {
        if self.empty_square().is_some() {
            self.launcher.at = None;
        }
    }

    /// The red button, with no clips yet to be started and stopped: it's for playing the first one in.
    /// Pressed again, that's its end, and it goes round. Whether that's what it was for.
    pub(in crate::ui) fn record_in_square(&mut self) -> bool {
        // Wherever that's looked at from.
        if let Some(t) = self.launcher.taking {
            self.take_into(t.track, t.row, false);
            return true;
        }
        if self.view != View::Clips {
            return false;
        }
        // Or for one that's been made and is open, with nothing in it yet.
        let blank = self
            .open_clip()
            .filter(|(_, c)| self.panel && self.tab == Tab::Editor && c.notes.is_empty() && c.audio.is_none())
            .map(|(t, c)| (t.id, c.id))
            .and_then(|(t, c)| {
                Some((t, (0..self.set.scenes.len()).find(|r| there(&self.set, t, *r).is_some_and(|x| x.id == c))?))
            });
        // Or the square itself, if it's empty and it's what's chosen.
        let blank = blank.or(self.empty_square());
        let bare = columns(&self.set).iter().all(|t| t.slots.is_empty());
        // It may count as going, silent, after a recording that was let go of.
        if blank.is_none() && !bare {
            return false;
        }
        if let Some((t, _)) = blank {
            self.track = Some(t);
        }
        let takes = |t: &&crate::model::Track| matches!(t.kind, Kind::Instrument | Kind::Audio);
        let Some((id, kind)) = self.track.and_then(|t| self.set.track(t)).filter(takes).map(|t| (t.id, t.kind)) else {
            self.status = "Click the name of the track you want to record on, then press Record".into();
            return true;
        };
        if kind == Kind::Instrument && !self.piano_on() && self.wires.open().next().is_none() {
            self.set_piano(true);
        }
        // With nothing to keep time to, there are clicks.
        if kind == Kind::Instrument
            && (!self.playing || bare && self.set.tracks.iter().all(|t| t.clips.is_empty()))
            && !self.set.metronome
            && !self.no_click
            && self.lead.is_none()
        {
            self.clicking = true;
            self.send(Command::Click(true));
        }
        self.take_into(id, blank.map_or(0, |b| b.1), true);
        if !self.taking_square() {
            self.quiet_click();
        }
        true
    }

    /// What's being recorded into a square is let go of, and nothing's put there.
    pub(in crate::ui) fn drop_take(&mut self) {
        if self.launcher.taking.take().is_some() {
            self.quiet_click();
            self.launcher.caught = None;
            self.send(Command::Catch(None));
        }
    }

    /// While it's recorded into a square: what would spoil that waits, or it's let go of first.
    pub(in crate::ui) fn mind_the_take(&mut self, m: &Message) -> bool {
        let Some(t) = self.launcher.taking else { return false };
        match m {
            Message::Undo => {
                self.drop_take();
                self.status = "That recording's gone. Press the red button to try again".into();
                return true;
            }
            Message::Redo => return true,
            Message::Nudge(_)
            | Message::Tap
            | Message::TempoSubmit
            | Message::AddTempo
            | Message::TempoAt(..)
            | Message::TempoSmooth(_)
            | Message::RemoveTempo(_) => {
                let _ = self.not_yet("change the speed");
                return true;
            }
            Message::BeatsPerBar(_) | Message::AddMeter | Message::MeterAt(..) | Message::RemoveMeter(_) => {
                let _ = self.not_yet("change the beats in a bar");
                return true;
            }
            Message::New | Message::Opened(Some(_)) | Message::Template(_) | Message::ImportedProject(Some(Ok(_))) => {
                self.drop_take()
            }
            Message::RemoveTrack(id) if *id == t.track => self.drop_take(),
            _ => {}
        }
        false
    }

    fn quiet_click(&mut self) {
        if std::mem::take(&mut self.clicking) {
            self.send(Command::Click(false));
        }
    }

    /// Record what's played into a square, from the next bar; pressed again, until the next one. From
    /// a stop there can be a bar to get ready in.
    pub(in crate::ui) fn take_into(&mut self, track: u64, row: usize, ready: bool) {
        let ready = ready && !self.playing;
        let audio = self.set.track(track).filter(|t| t.kind == Kind::Audio).map(|t| t.from);
        if audio.is_some_and(|f| f.of_card())
            && let Some(o) = &mut self.output
        {
            // A take of silence helps nobody.
            o.listen();
            match o.input() {
                crate::audio::InputState::Open(_) => {}
                crate::audio::InputState::Failed(e) => {
                    self.status = format!("Can't record: {e}");
                    return;
                }
                _ => {
                    // It begins by itself, once it's there.
                    self.launcher.soon = Some((track, row, ready));
                    self.record_soon = true;
                    self.status = crate::ui::OPENING.into();
                    return;
                }
            }
        }
        if !self.playing {
            if !self.grid_from_stopped() {
                return;
            }
            self.grid_play();
        }
        let run = self.player.as_ref().map_or(0.0, |p| p.shared.run());
        let bar = time::bar_of(&self.set, self.playhead.max(0.0)).2;
        let next = |b: f64| (b / bar - 1e-6).ceil() * bar;
        match &mut self.launcher.taking {
            Some(t) if t.track == track && t.row == row => {
                let to = next(run).max(t.from + bar);
                t.to = Some(to);
                if let Some(c) = &self.launcher.caught {
                    c.to.store(to.to_bits(), std::sync::atomic::Ordering::Relaxed);
                }
                self.status = "Until the next bar, then it repeats".into();
            }
            _ => {
                if self.on_grid(track).0 != 0 {
                    self.send(Command::Grid(Press::Stop { track, now: false }));
                }
                // Pressed a hair late for a bar, it's that bar that was meant.
                let from = if run % bar < 0.15 { run - run % bar } else { next(run) } + if ready { bar } else { 0.0 };
                self.launcher.taking = Some(Taking { track, row, from, to: None, clip: None });
                self.launcher.caught = None;
                if audio.is_some() {
                    let (out, rx) = rtrb::RingBuffer::new(self.rate as usize * 2 * 20); // however long the window stalls
                    let to = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(f64::INFINITY.to_bits()));
                    let c = crate::audio::Catching { track, from, to: to.clone(), out };
                    self.send(Command::Catch(Some(Box::new(c))));
                    self.launcher.caught = Some(Caught { to, from: rx, sound: vec![], id: None });
                }
                self.status =
                    "Play from the next bar. Press the red button or the square to end it, and it repeats".into();
            }
        }
    }

    /// What's been heard between two beats played, as a clip.
    fn heard_between(&self, from: f64, to: f64, name: &str) -> Clip {
        let ev: Vec<_> = self
            .launcher
            .heard
            .iter()
            .filter(|h| h.playing && h.note.beat >= from - 0.12 && h.note.beat < to)
            .map(|h| h.note)
            .collect();
        let mut c = blank(name, to - from);
        c.notes = edit::pair_notes(&ev, to)
            .into_iter()
            .map(|(at, mut n)| {
                n.start = (at - from).max(0.0);
                n.length = n.length.min(to - from - n.start).max(1.0 / 64.0);
                n
            })
            .collect();
        c.moved = edit::recorded_moves(&ev);
        for m in &mut c.moved {
            m.points.iter_mut().for_each(|p| p.beat = (p.beat - from).max(0.0));
        }
        c
    }

    /// Now and then: what was heard, and a recording into a square that's come to its end.
    pub(in crate::ui) fn grid_tick(&mut self) {
        let Some(p) = &mut self.player else { return };
        while let Ok(h) = p.heard.pop() {
            self.launcher.heard.push_back(h);
            if self.launcher.heard.len() > 20_000 {
                self.launcher.heard.pop_front();
            }
        }
        while let Ok(t) = p.turned.pop() {
            self.launcher.turned.push(t);
        }
        if let Some(c) = &mut self.launcher.caught {
            while let Ok(x) = c.from.pop() {
                c.sound.push(x);
            }
        }
        let run = p.shared.run();
        let Some(t) = self.launcher.taking else { return };
        // What comes in late is still to come when its time's up.
        let from = self.set.track(t.track).map(|t| t.from).unwrap_or_default();
        let late = p.shared.late(from) * self.set.tempo / 60.0;
        if !self.playing {
            // Stopped: what there is of it is kept, in whole bars.
            self.launcher.taking = None;
            self.quiet_click();
            let bar = time::bar_of(&self.set, 0.0).2;
            let end = t.from + ((run - t.from) / bar).ceil().max(1.0) * bar;
            if run > t.from {
                self.finish_take(t, end);
                self.keep_caught(t.from, end);
            }
            self.launcher.caught = None;
            self.send(Command::Catch(None));
            return;
        }
        let Some(to) = t.to else { return };
        // Ready a little early, so that it goes round without missing its first beat; then once
        // more with what was played in the meantime.
        if t.clip.is_none() && run > to - 0.5 {
            let clip = self.finish_take(t, to);
            self.quiet_click();
            self.send(Command::Grid(Press::Start { track: t.track, clip, now: false, stutter: false }));
            self.launcher.taking = Some(Taking { clip: Some(clip), ..t });
        } else if let Some(id) = t.clip
            && run > to + 0.05 + late
        {
            if self.launcher.caught.is_some() {
                self.keep_caught(t.from, to);
                self.launcher.caught = None;
                self.launcher.taking = None;
                self.send(Command::Catch(None));
                return;
            }
            let c = self.heard_between(t.from, to, "");
            if let Some(x) = self.set.clip_mut(id) {
                (x.notes, x.moved) = (c.notes, c.moved);
            }
            self.sync();
            self.launcher.taking = None;
        }
    }

    fn finish_take(&mut self, t: Taking, to: f64) -> u64 {
        let name = self.set.track(t.track).map(|t| t.name.clone()).unwrap_or_default();
        if self.launcher.caught.is_some() {
            return self.caught_so_far(t, to, &name);
        }
        let c = self.heard_between(t.from, to, &name);
        self.grid_put(t.track, t.row, c)
    }

    /// How many samples (two a frame) there are between two beats played.
    fn samples_between(&self, from: f64, to: f64) -> usize {
        ((to - from) * 60.0 / self.set.tempo * self.rate).round() as usize * 2
    }

    /// A clip of the sound caught so far, silent where it isn't yet: it starts over in time, and
    /// the rest is there before it's reached.
    fn caught_so_far(&mut self, t: Taking, to: f64, name: &str) -> u64 {
        let long = self.samples_between(t.from, to);
        let id = self.set.new_id();
        let Some(c) = &mut self.launcher.caught else { return 0 };
        c.id = Some(id);
        let mut sound = c.sound.clone();
        sound.resize(long, 0.0);
        self.pool.sounds.insert(id, std::sync::Arc::new(crate::pool::Audio::new(sound)));
        self.send_pool();
        let part = crate::model::AudioPart { sound: id, warp: Some(self.set.tempo), ..Default::default() };
        let mut clip = blank(name, to - t.from);
        clip.audio = Some(part);
        let made = self.grid_put(t.track, t.row, clip);
        // Its file's named now, and written when it's whole.
        let stamp = std::time::SystemTime::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_secs());
        let file = format!("{}-{stamp}-{id}.wav", crate::ui::sanitize(name));
        let path = self.recordings_dir().join(file);
        let path = match self.path.as_ref().and_then(|p| p.parent()) {
            Some(b) => path.strip_prefix(b).map(|p| p.to_path_buf()).unwrap_or(path),
            None => path,
        };
        let path = path.to_string_lossy().into_owned();
        self.set.sounds.push(crate::model::Sound { id, name: format!("{name} take"), path });
        self.sync();
        made
    }

    /// It's all here: the whole of it into the clip, and into a file.
    fn keep_caught(&mut self, from: f64, to: f64) {
        let long = self.samples_between(from, to);
        let Some(Caught { id: Some(id), sound, .. }) = &mut self.launcher.caught else { return };
        sound.resize(long, 0.0);
        let (id, sound) = (*id, std::sync::Arc::new(crate::pool::Audio::new(std::mem::take(sound))));
        self.pool.sounds.insert(id, sound.clone());
        self.send_pool();
        // A path that isn't beside the project is whole already.
        let base = self.path.as_ref().and_then(|p| p.parent()).map(|p| p.to_path_buf()).unwrap_or_default();
        if let Some(s) = self.set.sound(id) {
            let _ = std::fs::create_dir_all(self.recordings_dir());
            if let Err(e) = crate::pool::write_wav(&base.join(&s.path), &sound.data, self.rate as u32) {
                self.status = format!("Couldn't save the recording: {e}");
            }
        }
    }

    /// Make a clip of what was last played, recording or not.
    pub(in crate::ui) fn keep_played(&mut self) {
        let nothing = "Nothing's been played on a keyboard yet. Play something, then press this to keep it";
        let Some(last) = self.launcher.heard.back().copied() else {
            self.status = nothing.into();
            return;
        };
        let armed = self.set.tracks.iter().find(|t| t.arm && t.kind == Kind::Instrument).map(|t| t.id);
        let Some(track) = armed.or_else(|| self.playable().map(|t| t.id)) else {
            self.status = "Choose a synth or drum track to put it on".into();
            return;
        };
        // Heard while the song was stopped, it's in seconds.
        let per = if last.playing { 1.0 } else { self.set.tempo / 60.0 };
        // Back to the last long silence (a key that came up went down before it, however long ago).
        let mut down = 0u128;
        let mut from = last.note.beat * per;
        for h in self.launcher.heard.iter().rev() {
            let b = h.note.beat * per;
            if h.playing != last.playing
                || b > from + 1e-6
                || (from - b > 8.0 && down == 0)
                || last.note.beat * per - b > 64.0
            {
                break;
            }
            if h.note.what == crate::audio::Played::Note {
                let bit = 1u128 << (h.note.key & 0x7f);
                down = if h.note.on { down & !bit } else { down | bit };
            }
            from = b;
        }
        let bar = time::bar_of(&self.set, 0.0).2;
        let to = last.note.beat * per;
        if last.playing {
            from = ((from + 0.12) / bar).floor() * bar;
        }
        let to = from + ((to - from) / bar - 0.05).ceil().max(1.0) * bar;
        if !last.playing {
            for h in &mut self.launcher.heard {
                if !h.playing {
                    h.note.beat *= per;
                    h.playing = true;
                }
            }
        }
        let name = self.set.track(track).map(|t| t.name.clone()).unwrap_or_default();
        let c = self.heard_between(from, to, &name);
        self.launcher.heard.clear();
        if c.notes.is_empty() {
            self.status = nothing.into();
            return;
        }
        let n = c.notes.len();
        if self.view == View::Clips {
            let row = (0..).find(|r| there(&self.set, track, *r).is_none()).unwrap_or(0);
            self.grid_put(track, row, c);
        } else {
            // Where it was played, if that's free; or after what's there.
            let run = self.player.as_ref().map_or(0.0, |p| p.shared.run());
            let long = c.length;
            let mut at =
                if last.playing { from - (run - self.playhead) } else { time::bar_of(&self.set, self.playhead).1 };
            let mut made = 0;
            self.edit(|s| {
                made = s.new_id();
                if let Some(t) = s.track_mut(track) {
                    let taken = t.clips.iter().any(|x| x.start < at + long - 1e-6 && x.start + x.length > at + 1e-6);
                    if at < 0.0 || taken {
                        at = t.clips.iter().map(|x| x.start + x.length).fold(0.0, f64::max);
                    }
                    t.clips.push(Clip { id: made, start: at, ..c });
                }
            });
            let _ = self.update(Message::OpenClip(made));
        }
        self.status = format!("Kept what you played: {n} note{}", if n == 1 { "" } else { "s" });
    }
}
