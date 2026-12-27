// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Recording, and what's just been recorded or played.

use super::super::*;
use super::elsewhere;

impl App {
    pub(super) fn recording_message(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Record => return self.toggle_recording(),
            Message::TogglePunch => return self.update(Message::PunchSet(!self.set.punch)),
            Message::PunchSet(on) => self.edit(|s| s.punch = on),
            Message::RecordFrom(track, from) if self.net.offered(from).is_some() => self.record_net(track, from),
            Message::RecordFrom(track, from) => self.edit(|s| {
                if let Some(t) = s.track_mut(track) {
                    t.from = from;
                }
            }),
            Message::UseTake(i) => self.use_take(i),
            Message::OnlyNew => self.keep_only_new(),
            Message::InTime => self.tidy_played(),
            Message::CompTake(i) => return self.comp_take(i),
            Message::Loop(id, ask) => self.ask_looper(id, ask),
            Message::LoopKeep(id) => self.loop_to_song(id),
            Message::Once(m) => return self.run_when_free(m),
            Message::KeepPlayed => self.keep_played(),
            other => elsewhere(&other),
        }
        Task::none()
    }

    fn toggle_recording(&mut self) -> Task<Message> {
        if self.recording {
            return self.update(Message::Stop);
        }
        if self.record_soon {
            // Pressed again while it waits: never mind, then.
            self.call_off();
            return Task::none();
        }
        if self.output.is_none() {
            self.tab = Tab::Setup;
            self.panel = true;
            self.status = "No sound. Choose where to play above".into();
            return Task::none();
        }
        self.status.clear();
        self.relight();
        if !self.somewhere_to_record() || self.record_in_square() {
            return Task::none();
        }
        self.letters_to_play();
        self.arm_for_piano();
        self.launcher.turned.clear();
        if self.view == View::Clips && self.set.looping && !self.set.punch {
            // What's played goes on for as long as it does.
            self.quietly(|s| s.looping = false);
        }
        // In the grid, what's launched is worth recording by itself.
        if !self.set.tracks.iter().any(|t| t.arm) && self.view != View::Clips {
            self.beside_the_backing();
            // Arm the selected track, as most DAWs do.
            if let Some(id) = self.track
                && self.set.track(id).is_some_and(|t| matches!(t.kind, Kind::Instrument | Kind::Audio))
            {
                self.quietly(|s| s.track_mut(id).unwrap().arm = true);
                self.lit = Some(id);
            } else {
                self.status = "Click the track you want to record on, then press Record".into();
                return Task::none();
            }
        }
        if self.set.tracks.iter().any(|t| t.arm && t.kind == Kind::Audio && t.from.of_card())
            && let Some(o) = &mut self.output
        {
            // A take of silence helps nobody.
            o.listen();
            match o.input() {
                audio::InputState::Open(_) => {}
                audio::InputState::Failed(e) => {
                    self.status = format!("Can't record audio: {e}");
                    return Task::none();
                }
                _ => {
                    self.record_soon = true;
                    self.status = OPENING.into();
                    return Task::none();
                }
            }
        }
        // The loop a new project comes with would cut a first take short.
        let new = Set::default();
        if !self.set.punch
            && self.set.looping
            && (self.set.loop_start, self.set.loop_end) == (new.loop_start, new.loop_end)
            && self.set.all_tracks().all(|t| t.clips.is_empty())
        {
            self.quietly(|s| s.looping = false);
        }
        let from = if self.set.punch { self.set.loop_start.min(self.playhead) } else { self.playhead };
        // With nothing to keep time to, there's a bar's count, and a click.
        let click = self.needs_click(from);
        let bars = if click { self.set.count_in.max(1) } else { self.set.count_in };
        let count = bars as f64 * time::bar_of(&self.set, from.max(0.0)).2;
        // To sing, there's some of the song to come in on, if there's any.
        let lead = if count == 0.0 { self.run_up(from) } else { 0.0 };
        self.rec_notes.clear();
        self.rec_files.clear();
        self.rec_frames = 0;
        self.rec_rounds = 0;
        self.layers = Default::default();
        let tracks = audio::Recorded::of(&self.set);
        if !tracks.ids().is_empty() {
            let dir = self.recordings_dir();
            let _ = std::fs::create_dir_all(&dir);
            let stamp =
                std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            let spec = hound::WavSpec {
                channels: 2,
                sample_rate: self.rate as u32,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            };
            for (i, id) in tracks.ids().iter().enumerate() {
                let name = self.set.track(*id).map(|t| t.name.clone()).unwrap_or_default();
                let more = if i == 0 { String::new() } else { format!("-{}", i + 1) };
                let file = dir.join(format!("{}-{}-{stamp}{more}.wav", sanitize(&self.set.name), sanitize(&name)));
                match hound::WavWriter::create(&file, spec) {
                    Ok(w) => {
                        self.rec_files.push(TakeFile { track: *id, file, w: Some(w), wave: vec![], coming: (0.0, 0) })
                    }
                    Err(e) => {
                        self.rec_files.clear();
                        self.status = format!("Can't record to disk: {e}");
                        return Task::none();
                    }
                }
            }
        }
        self.rec_from = Some(from);
        self.recording = true;
        self.playing = true;
        self.send(Command::Record { from, count_in: count + lead, clicks: lead == 0.0, tracks });
        self.clicking = click;
        if click {
            self.send(Command::Click(true));
        }
        self.status = match click {
            true => format!("{} {THEN_PLAY}", count.round()),
            false if lead > 0.0 => RUN_UP.into(),
            false => self.recording_line(),
        };

        Task::none()
    }

    fn use_take(&mut self, i: usize) {
        if let Some(c) = self.open {
            self.edit(|s| {
                for c in edit::alongside(s, c) {
                    edit::use_take(s, c, i);
                }
            });
            let name = self.set.clip(c).and_then(|(_, c)| c.takes.get(i)).map(|t| t.name.clone());
            let hear = if self.playing { "" } else { ". Press Play to hear it" };
            self.status = name.map_or(String::new(), |n| format!("{n} plays now{hear}"));
        }
    }

    fn keep_only_new(&mut self) {
        let over = self.played_over();
        self.edit(|s| over.iter().for_each(|(c, new)| edit::instead(s, *c, new)));
        self.status = "Only what you just played now. The clip has what was there as another take".into();
    }

    fn tidy_played(&mut self) {
        let loose: Vec<_> = self.loose().into_iter().filter_map(|c| Some((c, self.tidied(c)?))).collect();
        // Which were just played is known still, where they are now.
        let mut fresh = vec![];
        for (c, new) in &loose {
            let Some((_, was)) = self.set.clip(*c) else { continue };
            let mut left: Vec<&Note> = self.fresh.iter().filter(|f| f.0 == *c).map(|f| &f.1).collect();
            for (a, b) in was.notes.iter().zip(new) {
                if let Some(k) = left.iter().position(|n| *n == a) {
                    left.swap_remove(k);
                    fresh.push((*c, b.clone()));
                }
            }
        }
        self.edit(|s| {
            for (c, new) in loose {
                let Some(c) = s.clip_mut(c) else { continue };
                // The take it is, as well, or none would seem to be playing.
                let was = std::mem::replace(&mut c.notes, new);
                let now = &c.notes;
                c.takes.iter_mut().filter(|t| t.notes == was).for_each(|t| t.notes = now.clone());
            }
        });
        if fresh.is_empty() {
            self.played = None;
        }
        self.fresh = fresh;
        self.status = format!("It's on the beat now. Undo ({}) puts it back as you played it", tips::keys("Cmd+Z"));
    }

    fn comp_take(&mut self, i: usize) -> Task<Message> {
        if let Some(c) = self.open {
            let (a, b) = match self.set.clip(c) {
                Some((_, c)) => self.part_of(c),
                None => return Task::none(),
            };
            let mut part = None;
            let mut parts = vec![];
            self.edit(|s| {
                for c in edit::alongside(s, c).into_iter().rev() {
                    part = edit::comp(s, c, i, a, b);
                    parts.extend(part);
                }
            });
            match part {
                Some(p) => {
                    // What's chosen is what's open: Delete is for that.
                    self.open = Some(p);
                    self.selected = parts;
                    self.part = None;
                    let to = self.set.clip(p).map_or(b, |(_, c)| c.start + c.length);
                    let from = self.set.clip(p).map_or(a, |(_, c)| c.start);
                    self.status = format!("Take {} plays in {}", i + 1, panel::stretch(&self.set, from, to));
                }
                None => self.status = "Drag across the part of the clip to change first".into(),
            }
        }

        Task::none()
    }

    fn ask_looper(&mut self, id: u64, ask: crate::effects::Ask) {
        match crate::effects::looper(id) {
            Some(f) => {
                if ask == crate::effects::Ask::Record {
                    self.status = "It begins on the next beat, with what's played on this track".into();
                }
                f.ask(ask);
            }
            None => self.status = "No sound, so there's nothing to record. Choose where to play in Setup".into(),
        }
    }

    fn run_when_free(&mut self, m: Box<Message>) -> Task<Message> {
        let task = self.update(*m);
        self.step_done();
        task
    }
}
