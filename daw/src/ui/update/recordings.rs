// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! A clip that's a recording: its loudness, fades, speed and pitch, and what can be made of it.

use super::super::*;
use super::elsewhere;

impl App {
    pub(super) fn recordings_message(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::SliceEvery(step) => self.slice_every_beats(step),
            Message::SliceTransients => self.slice_at_hits(),
            Message::MarkPart(part) => self.part = self.open.zip(part),
            Message::CutMarked(close) => self.cut_marked(close),
            Message::HearNotes(id, what) => return self.hear_notes_in(id, what),
            Message::NotesHeard(id, what, heard) => return self.add_heard_notes(id, what, heard),
            Message::ClipGain(g) => self.audio_part(|p| p.gain = g, true),
            Message::ClipFadeIn(v) => self.audio_part(|p| p.fade_in = v, true),
            Message::ClipFadeOut(v) => self.audio_part(|p| p.fade_out = v, true),
            Message::ClipReverse => self.reverse_clip(),
            Message::ClipTranspose(t) => self.audio_part(|p| p.transpose = t, true),
            Message::ClipWarp => self.toggle_warp(),
            Message::WarpBpm(t) => self.set_warp_tempo(t),
            Message::ClipStretch(how) => self.audio_part(|p| p.stretch = how, false),
            Message::PinIn(at) => self.add_pin(at),
            Message::PinTo(i, beat) => self.audio_part(|p| edit::move_pin(p, i, beat), false),
            Message::PinOut(i) => self.remove_pin(i),
            Message::FindBeats => return self.find_beats(),
            Message::BeatsFound(id, found) => self.pin_found_beats(id, found),
            Message::FollowClip => self.follow_clip_tempo(),
            Message::Normalize => self.normalize_clip(),
            Message::ToAudio(id) => self.turn_to_audio(id),
            Message::SplitChosen => return self.split_chosen(),
            Message::SplitParts(id) => return self.split_parts(id),
            Message::PartsStop => self.stop_splitting(),
            Message::PartsMade(id, made) => return self.add_split_parts(id, made),
            Message::FindRecording => return self.open_a_recording(),
            Message::VariantsMade(list) => self.keep_variants(list),
            other => elsewhere(&other),
        }
        Task::none()
    }

    fn slice_every_beats(&mut self, step: f64) {
        let Some((_, c)) = self.open_clip() else { return };
        let (id, start, end) = (c.id, c.start, c.start + c.length);
        let cuts: Vec<f64> = (1..).map(|k| start + k as f64 * step).take_while(|b| *b < end - 1e-6).collect();
        let mut n = 0;
        self.edit(|s| {
            for c in edit::alongside(s, id) {
                n = edit::slice(s, c, &cuts).len();
            }
        });
        self.status = format!("Cut into {n} clips");
    }

    fn slice_at_hits(&mut self) {
        let Some((_, c)) = self.open_clip() else { return };
        let Some(part) = c.audio.clone() else { return };
        let Some(sound) = self.pool.sounds.get(&part.sound).cloned() else { return };
        let (id, start, length) = (c.id, c.start, c.length);
        // The stretch of the sound the clip plays.
        let to_beat = |t: f64| start + crate::stretch::content_of(&self.set, c, &part, t);
        let ends = crate::stretch::sound_at(&self.set, c, &part, c.extent());
        let from = part.offset.min(ends).max(0.0);
        let a = (from * self.rate) as usize;
        let b = (part.offset.max(ends) * self.rate) as usize;
        let lo = (a * 2).min(sound.data.len());
        let hi = (b * 2).min(sound.data.len());
        let cuts: Vec<f64> = edit::onsets(&sound.data[lo..hi], self.rate)
            .into_iter()
            .map(|t| to_beat(from + t))
            .filter(|b| *b > start + 1e-3 && *b < start + length - 1e-3)
            .collect();
        let mut n = 0;
        self.edit(|s| {
            for c in edit::alongside(s, id) {
                n = edit::slice(s, c, &cuts).len();
            }
        });
        self.status = format!("Cut into {n} clips where its sounds start");
    }

    fn cut_marked(&mut self, close: bool) {
        let Some((id, (a, b))) = self.part.take().filter(|p| self.open == Some(p.0)) else {
            return;
        };
        let mut next = None;
        self.edit(|s| {
            // What's edited with it, too: the one that's open last.
            for c in edit::alongside(s, id).into_iter().rev() {
                next = edit::cut_out(s, c, a, b, close);
            }
        });
        self.open = next;
        self.selected = next.into_iter().collect();
        self.after_history();
        if next.is_none() {
            // That was all of it.
            self.status = format!("Deleted the clip. Undo ({}) brings it back", tips::keys("Cmd+Z"));
            return;
        }
        self.status = format!(
            "Took it out{}. Undo ({}) puts it back",
            if close { " and closed the gap" } else { ", and the rest stays in time" },
            tips::keys("Cmd+Z")
        );
        // A moment before it, so that Play lets how it sounds now be heard.
        if !self.playing {
            let from = time::beat_at(&self.set, (self.set.seconds(a) - 2.0).max(0.0));
            let _ = self.update(Message::Seek(from));
        }
    }

    fn hear_notes_in(&mut self, id: u64, what: crate::hear::What) -> Task<Message> {
        let Some((_, c)) = self.set.clip(id) else { return Task::none() };
        let Some(part) = &c.audio else { return Task::none() };
        let Some(a) = self.pool.sounds.get(&part.sound).cloned() else {
            self.status = "That recording isn't loaded".into();
            return Task::none();
        };
        // The part of it the clip plays, a little over.
        let to = crate::stretch::sound_at(&self.set, c, part, c.extent());
        let (from, to) = (part.offset.min(to).max(0.0), part.offset.max(to) + 0.05);
        let rate = self.rate;
        self.status = "Listening…".into();
        Task::perform(
            async move {
                let heard = tokio::task::spawn_blocking(move || {
                    let at = |t: f64| ((t * rate) as usize).min(a.frames) * 2;
                    let mut v = crate::hear::notes(&a.data[at(from)..at(to)], rate, what);
                    v.iter_mut().for_each(|h| h.at += from);
                    v
                });
                heard.await.unwrap_or_default()
            },
            move |v| Message::NotesHeard(id, what, v),
        )
    }

    fn add_heard_notes(&mut self, id: u64, what: crate::hear::What, heard: Vec<crate::hear::Heard>) -> Task<Message> {
        let mut made = None;
        self.edit(|s| made = edit::heard_track(s, id, what, &heard));
        match made {
            Some((track, clip)) => {
                self.track = Some(track);
                self.status = format!("Heard {} notes. They're on a track of their own", heard.len());
                return self.update(Message::OpenClip(clip));
            }
            None => self.status = "Couldn't make out any notes in it".into(),
        }

        Task::none()
    }

    fn reverse_clip(&mut self) {
        if let Some(c) = self.open {
            self.edit(|s| edit::turn(s, c));
        }
    }

    fn toggle_warp(&mut self) {
        let tempo = self.set.tempo;
        let Some((_, c)) = self.open_clip() else { return };
        let Some(p) = &c.audio else { return };
        let warp = if p.warp.is_some() { None } else { Some(tempo) };
        self.audio_part(|p| p.warp = warp, false);
        self.warp_said();
    }

    fn set_warp_tempo(&mut self, t: String) {
        match a_tempo(&t) {
            Some(b) => {
                self.warp_text = format!("{b:.1}");
                self.audio_part(|p| p.warp = Some(b), false);
            }
            None => self.status = NO_TEMPO.into(),
        }
    }

    fn add_pin(&mut self, at: f64) {
        let Some((_, c)) = self.open_clip() else { return };
        let tempo = time::tempo_at(&self.set, c.start);
        self.audio_part(|p| edit::pin(p, at, tempo), false);
        self.warp_said();
        self.status = "Pinned. Drag it to the beat it belongs on".into();
    }

    fn remove_pin(&mut self, i: usize) {
        self.audio_part(
            |p| {
                if i < p.pins.len() {
                    p.pins.remove(i);
                }
                if p.pins.len() < 2 {
                    p.pins.clear();
                }
            },
            false,
        );
    }

    fn find_beats(&mut self) -> Task<Message> {
        let Some((_, c)) = self.open_clip() else { return Task::none() };
        let (id, bar) = (c.id, time::bar_of(&self.set, c.start).2.round() as usize);
        let sound = c.audio.as_ref().and_then(|p| self.pool.sounds.get(&p.sound)).cloned();
        let Some(sound) = sound else { return Task::none() };
        self.status = "Listening for its beats…".into();
        let rate = self.rate;
        Task::perform(
            async move {
                let found = tokio::task::spawn_blocking(move || crate::tempo::follow(&sound.data, rate, bar));
                found.await.unwrap_or_default()
            },
            move |b| Message::BeatsFound(id, b),
        )
    }

    fn pin_found_beats(&mut self, id: u64, found: Option<crate::tempo::Beats>) {
        let mut done = false;
        if let Some(b) = &found {
            self.edit(|s| done = edit::pin_beats(s, id, b));
        }
        self.warp_said();
        self.status = if done {
            "Found its beats, and put them on the song's. Drag a pin if one's off".into()
        } else {
            "Couldn't hear a steady beat in it. Double-click its wave to pin moments yourself".into()
        };
    }

    fn follow_clip_tempo(&mut self) {
        let Some(id) = self.open else { return };
        let mut done = false;
        self.edit(|s| done = edit::follow_clip(s, id));
        if done {
            self.tempo = format!("{:.1}", self.set.tempo);
            self.status = "The song's tempo follows the recording now".into();
        }
    }

    fn normalize_clip(&mut self) {
        let Some((_, c)) = self.open_clip() else { return };
        let Some(p) = &c.audio else { return };
        let Some(a) = self.pool.sounds.get(&p.sound) else { return };
        let peak = a.data.iter().fold(0f32, |m, x| m.max(x.abs()));
        if peak > 1e-6 {
            let g = -20.0 * peak.log10() - 0.3;
            self.audio_part(|p| p.gain = g, false);
        }
    }

    fn split_chosen(&mut self) -> Task<Message> {
        let sound = |id: &u64| self.set.clip(*id).is_some_and(|(_, c)| c.audio.is_some());
        match self.selected.iter().chain(&self.open).copied().find(sound) {
            Some(id) => return self.update(Message::SplitParts(id)),
            None => self.status = "Choose a clip of a recording first".into(),
        }

        Task::none()
    }

    fn split_parts(&mut self, id: u64) -> Task<Message> {
        let part = self.set.clip(id).and_then(|(_, c)| Some((c.name.clone(), c.audio.as_ref()?.sound)));
        let Some((name, sound)) = part.filter(|_| self.apart.is_none()) else { return Task::none() };
        let Some(a) = self.pool.sounds.get(&sound).cloned() else {
            self.status = "That recording isn't loaded".into();
            return Task::none();
        };
        let far = Arc::new(std::sync::atomic::AtomicU32::new(0));
        self.apart = Some(far.clone());
        self.status = "Taking it apart…".into();
        let (dir, rate) = (self.recordings_dir(), self.rate);
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    use std::sync::atomic::Ordering::Relaxed;
                    // A word to stop is never written over.
                    let on = |x: f32| far.fetch_max((x * 1000.0) as u32, Relaxed) <= 1000;
                    let parts = crate::parts::split(&a.data, rate, on).ok_or("Stopped")?;
                    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                    let mut out = vec![];
                    for (x, part) in parts.into_iter().zip(crate::parts::NAMES) {
                        let path = crate::mine::free_path(&dir, &format!("{name} {}", part.to_lowercase()));
                        pool::write_wav24(&path, &x, rate as u32)?;
                        out.push((path, Arc::new(Audio::new(x))));
                    }
                    Ok(out)
                })
                .await
                .unwrap_or_else(|e| Err(e.to_string()))
            },
            move |r| Message::PartsMade(id, r),
        )
    }

    fn stop_splitting(&mut self) {
        if let Some(a) = &self.apart {
            a.store(u32::MAX, std::sync::atomic::Ordering::Relaxed);
        }
    }

    fn add_split_parts(&mut self, id: u64, made: Result<Vec<(PathBuf, Arc<Audio>)>, String>) -> Task<Message> {
        self.apart = None;
        match made {
            Ok(files) => self.lay_parts(id, files),
            Err(e) if e == "Stopped" => self.status = e,
            Err(e) => self.status = format!("Couldn't take it apart: {e}"),
        }
        self.make_variants()
    }

    fn open_a_recording(&mut self) -> Task<Message> {
        let of = |t: &crate::model::Track| t.clips.iter().find(|c| c.audio.is_some()).map(|c| c.id);
        let mine = self.track.and_then(|t| self.set.track(t)).and_then(of);
        match mine.or_else(|| self.set.tracks.iter().find_map(of)) {
            Some(c) => {
                let task = self.update(Message::OpenClip(c));
                self.status = "This is the recording: its fades, speed, pitch and more are below".into();
                return task;
            }
            None => {
                self.status = "There are no recordings in this song yet. Record one, or drop a sound file here".into()
            }
        }

        Task::none()
    }

    fn keep_variants(&mut self, list: Vec<(Variant, Arc<Audio>)>) {
        for (v, a) in list {
            self.making.remove(&v);
            self.pool.variants.insert(v, a);
        }
        self.send_pool();
    }
}
