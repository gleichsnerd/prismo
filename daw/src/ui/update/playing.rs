// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Playing and stopping, where from and round what, and how fast.

use super::super::*;
use super::elsewhere;

impl App {
    pub(super) fn playing_message(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::TogglePlay => {
                if self.recording {
                    return self.update(Message::Stop);
                }
                if !self.playing && self.output.is_none() {
                    // silence would look like a fault of the song's
                    self.tab = Tab::Setup;
                    self.panel = true;
                    self.status = "No sound. Choose where to play above".into();
                    return Task::none();
                }
                if let Some(row) = self.row_to_play() {
                    self.grid_scene(row);
                    let name = self.set.scenes.get(row).map(|s| s.name.clone()).unwrap_or_default();
                    self.status = if self.view == View::Clips {
                        format!("Playing {name}. The arrows start another row, or a clip by itself")
                    } else {
                        format!("Playing {name}, from Clips: there's nothing on the timeline yet")
                    };
                    return Task::none();
                }
                if !self.playing
                    && let Some(from) = self.nothing_after()
                {
                    let _ = self.update(Message::Seek(from));
                    self.status = "From the start: there was nothing left to play".into();
                }
                if !self.playing && self.nothing_at_all() {
                    self.status = if self.set.tracks.is_empty() {
                        "There's nothing to play yet. Add a track to begin".into()
                    } else if self.panel && self.tab == Tab::Script {
                        "There's nothing to play yet. Press Run first, and the code plays".into()
                    } else if self.set.tracks.iter().any(|t| !t.clips.is_empty() || !t.slots.is_empty()) {
                        "There's nothing to play yet: the clips are empty. Open one and click to add notes".into()
                    } else {
                        "There's nothing to play yet. Add a clip to a track, or press Start with… on one".into()
                    };
                }
                if !self.playing
                    && let Some(why) = self.nothing_here()
                {
                    self.status = why.into();
                }
                self.playing = !self.playing;
                if !self.playing {
                    // (what it said was playing isn't)
                    self.status = "Paused".into();
                }
                self.asked = self.playing.then(std::time::Instant::now);
                // (what was played before this isn't playing along with it)
                self.touched = None;
                self.send(if self.playing { Command::Play } else { Command::Stop });
            }
            Message::Stop => {
                self.call_off();
                self.latched.clear();
                let mut took = None;
                if self.recording {
                    let began = self.rec_from;
                    self.finish_recording();
                    // back to where it starts, or if it was played over something, where that was
                    // begun (a layer's heard as it goes round)
                    let new = self.played.iter().flat_map(|p| &p.0).filter_map(|c| self.set.clip(*c));
                    took = match (self.fresh_laid, self.fresh.is_empty()) {
                        (true, _) => None,
                        (_, true) => new.map(|(_, c)| c.start).reduce(f64::min),
                        _ => began,
                    };
                }
                if !self.playing {
                    self.playhead = if self.set.looping { self.set.loop_start } else { 0.0 };
                    self.follow_playhead();
                    self.send(Command::Seek(self.playhead));
                }
                self.playing = false;
                self.asked = None;
                self.recording = false;
                self.clicking = false;
                self.send(Command::Stop);
                if self.view != View::Clips
                    && let Some(b) = took
                {
                    // (Play is for hearing what's just been recorded)
                    self.playhead = b;
                    self.follow_playhead();
                    self.send(Command::Seek(b));
                }
                if let Some(b) = self.launcher.began.take() {
                    let _ = self.update(Message::Seek(b));
                    self.scroll = (b - 4.0).max(0.0);
                }
            }
            Message::LoopClip => return self.loop_clip(),
            Message::LoopAlone => self.loop_alone(),
            Message::LoopBeats(a, b) => self.loop_part(a, b),
            Message::ToStart if self.looping.is_some() => {
                self.playhead = self.set.loop_start;
                self.send(Command::Seek(self.playhead));
            }
            Message::ToStart => {
                self.playhead = 0.0;
                self.scroll = 0.0;
                self.send(Command::Seek(0.0));
            }
            Message::ToggleLoop => {
                self.edit(|s| s.looping = !s.looping);
                self.status = if self.set.looping {
                    "Repeating the part under the bar on the ruler. Drag on the ruler to choose another".into()
                } else {
                    "Not repeating: it plays on to the end".into()
                };
            }
            Message::ToggleMetronome if self.clicking => {
                // (and it isn't to come back by itself)
                (self.clicking, self.no_click) = (false, true);
                self.send(Command::Click(false));
                self.status = "The click is off".into();
            }
            Message::ToggleMetronome => {
                self.edit(|s| s.metronome = !s.metronome);
                self.status = format!("The click is {}", if self.set.metronome { "on" } else { "off" });
            }
            Message::CountIn(n) => self.edit(|s| s.count_in = n),
            Message::TempoInput(t) => self.tempo = t,
            Message::Draft(k, t) => self.draft = Some((k, t)),
            Message::Drafted(m) => {
                self.draft = None;
                return self.update(*m);
            }
            Message::DraftDrop => {
                self.draft = None;
                self.tempo = format!("{:.1}", self.set.tempo);
            }
            Message::TempoSubmit => {
                match a_tempo(&self.tempo) {
                    // (looked at and left, a tempo keeps what's too fine to show)
                    _ if self.tempo == format!("{:.1}", self.set.tempo) => {}
                    Some(t) if t != self.set.tempo => self.edit(|s| s.tempo = t),
                    Some(_) => {}
                    None => self.status = NO_TEMPO.into(),
                }
                self.tempo = format!("{:.1}", self.set.tempo);
            }
            Message::Nudge(d) => {
                let was = self.set.tempo;
                let t = (was + d).clamp(20.0, 400.0);
                let soon = |(at, left): (std::time::Instant, f64)| at.elapsed().as_secs_f64() < 1.5 && left == was;
                let same = self.history.names().next().is_some_and(|n| *n == self.doing);
                if same && self.nudged.is_some_and(soon) {
                    self.quietly(|s| s.tempo = t);
                    self.dirty = true;
                    self.edits += 1;
                } else {
                    self.edit(|s| s.tempo = t);
                }
                self.nudged = Some((std::time::Instant::now(), t));
                self.tempo = format!("{:.1}", self.set.tempo);
                self.status = format!("{} beats a minute. You can type the number, too", self.set.tempo);
            }
            Message::Tick => {
                if let Some(from) = self.over() {
                    let _ = self.act(Message::Stop);
                    let _ = self.act(Message::Seek(from));
                    self.status = "That's the end of the song".into();
                }
                // done tapping: the tempo's one step to undo
                if self.taps.last().is_some_and(|t| t.elapsed().as_secs_f64() > 2.0) {
                    self.taps.clear();
                    let _ = self.act(Message::Released);
                }
                let now = std::time::Instant::now();
                for (track, key, _) in self.taste.extract_if(.., |t| now >= t.2).collect::<Vec<_>>() {
                    self.send(Command::NoteOff { track, key });
                }
                if self.record_soon
                    && let Some(o) = &self.output
                    && matches!(o.input(), audio::InputState::Open(_) | audio::InputState::Failed(_))
                {
                    let square = self.launcher.soon.take();
                    self.call_off();
                    // (unless what it was for has been let go of)
                    if let Some((t, row, ready)) = square {
                        self.take_into(t, row, ready);
                    } else if self.set.tracks.iter().any(|t| t.arm && t.kind == Kind::Audio) {
                        let _ = self.update(Message::Record);
                    }
                }
                if self.view == View::Studio {
                    self.studio_tick();
                }
                return self.tick();
            }
            Message::Seek(b) => {
                self.playhead = b;
                self.follow_playhead();
                if self.step.is_some() {
                    if let Some((_, c)) = self.open_clip() {
                        self.step = Some(c.content_at((b - c.start).clamp(0.0, c.length)));
                    }
                }
                self.send(Command::Seek(b));
            }
            Message::SetLoop(a, b) => self.edit(|s| {
                s.loop_start = a;
                s.loop_end = b;
                s.looping = true;
            }),
            Message::Snap(g) => self.edit(|s| s.snap = g),
            Message::Swing(v) => self.gesture(|s| s.swing = v),
            Message::TestSound => {
                let Some(name) = self.output.as_ref().map(|o| o.output_name.clone()) else {
                    (self.tab, self.panel) = (Tab::Setup, true);
                    self.status =
                        "There's nothing to play it through yet. Plug something in, and press Look again".into();
                    return Task::none();
                };
                self.heard = None;
                self.send(Command::Preview(Some(Arc::new(pool::Audio::new(test_sound(self.rate as f32))))));
                self.status = format!(
                    "Three notes are playing through {name}. Can't hear them? Turn the computer up, or pick another under Play through"
                );
            }
            Message::Cue(id) => self.edit(|s| {
                if let Some(t) = s.track_mut(id) {
                    t.cue = !t.cue;
                }
            }),
            Message::TogglePiano => self.set_piano(!self.piano),
            Message::Piano(p) => return self.piano_press(p),
            Message::PianoOff => {
                self.let_go();
                crate::reader::front(false);
            }
            Message::Tap => {
                let now = std::time::Instant::now();
                // a pause starts it over
                if self.taps.last().is_some_and(|t| now.duration_since(*t).as_secs_f64() > 2.0) {
                    self.taps.clear();
                }
                self.taps.push(now);
                if self.taps.len() > 16 {
                    self.taps.remove(0);
                }
                let at: Vec<f64> = self.taps.iter().map(|t| t.duration_since(self.taps[0]).as_secs_f64()).collect();
                match crate::tempo::of_taps(&at).filter(|_| at.len() >= 3) {
                    Some(bpm) => {
                        self.gesture(|s| s.tempo = bpm);
                        self.tempo = format!("{bpm:.1}");
                        self.status = format!("{bpm} beats a minute. Keep tapping to get it closer");
                    }
                    None => self.status = "Tap along with the music: four or more, on the beat".into(),
                }
            }
            other => elsewhere(&other),
        }
        Task::none()
    }
}
