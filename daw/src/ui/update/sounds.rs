// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The sound a track plays: choosing one, shaping it in the Studio, and keeping one's own.

use super::super::*;
use super::elsewhere;

impl App {
    pub(super) fn sounds_message(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::PresetSave(owner) => self.save_preset(owner),
            Message::PresetLoad(owner, name) => self.load_preset(owner, name),
            Message::PutBack(id) => return self.put_sound_back(id),
            Message::SetInstrument(id, label) => self.set_instrument(id, label),
            Message::NextSound => return self.use_next_sound(),
            Message::StudioPage(p) => self.studio_page(p),
            Message::StudioPad(n) => self.studio_pad(n),
            Message::StudioTurn(t) => self.studio_turn(t),
            Message::StudioSet(v) | Message::StudioMover(_, v) => self.studio_set(v),
            Message::StudioCorner(i, n) => self.blend_corner(i, n),
            Message::StudioBlend(x, y) => self.blend_drag(x, y),
            Message::StudioTune(t) => self.set_tune(t),
            Message::StudioToy(t) => self.studio_toy(t),
            Message::StudioMood(m) => self.studio_mood(m),
            Message::StudioDot(step, row, on) => self.studio_dot(step, row, on),
            Message::StudioKeep => self.keep_player(),
            Message::StudioTape(d) => self.tape_do(d),
            Message::StudioWave(waves::WaveDo::Pick) => return self.pick_wave_file(),
            Message::StudioWave(waves::WaveDo::PickSample) => {
                self.studio.wants = crate::studio::recorded::From::Table;
                return self.pick_wave_sample();
            }
            Message::StudioWave(waves::WaveDo::Sample(p)) => return self.read_wave_sample(p),
            Message::StudioWave(waves::WaveDo::From(from)) => return self.wave_from(from),
            Message::StudioWave(w) => self.studio_wave(w),
            Message::StudioWaveOf(o, w) => {
                self.studio.osc = o;
                return self.update(Message::StudioWave(w));
            }
            Message::StudioMoves(i) => self.studio.moves = i,
            Message::StudioGo(page, o, i) => {
                self.studio_page(page);
                match page {
                    crate::studio::Page::Wave => self.studio.osc = o,
                    crate::studio::Page::Light => self.studio.filter = o,
                    crate::studio::Page::Effects => self.studio.effect = o,
                    _ => {}
                }
                self.studio.moves = i;
            }
            Message::StudioShape(d) => self.studio_shape(d),
            Message::StudioFilter(d) => self.studio_filter(d),
            Message::StudioEffect(d) => self.studio_effect(d),
            Message::StudioChop(on) => self.studio_chop(on),
            Message::StudioPiece(i) => self.studio_piece(i),
            Message::StudioSample(down) => self.sample(down),
            Message::KeepSound(None) => self.keeping = None,
            Message::KeepSound(Some(id)) => return self.start_keeping(id),
            Message::KeepName(n) => self.name_kept_sound(n),
            Message::KeepSoundAs => return self.keep_sound(),
            Message::ForgetSound(name) => self.forget_sound(name),
            Message::Surprise(id) => self.surprise_sound(id),
            Message::KeysFromClip(id) => self.play_clip_on_keys(id),
            Message::KeysPick => return self.pick_recording_for_keys(),
            Message::ZonesPick => return self.pick_zones(),
            Message::ZonesFromFiles(files, new) => return self.read_zones(files, new),
            Message::ZonesFromRead(v, new) => self.add_zones(v, new),
            Message::Zone(z) => self.zone(z),
            Message::StudioKey(k) => self.hold_studio_key(k),
            Message::KeysFromFile(p) => return self.read_recording_for_keys(p),
            Message::KeysFromRead(name, a) => match a {
                Ok(a) => self.make_keys(&name, &a.data),
                Err(e) => self.status = format!("Couldn't read {name}: {e}"),
            },
            Message::SampleNote(id, k) => self.set_sample_note(id, k),
            Message::SampleHold(id) => self.set_sample_hold(id),
            Message::Drone(id, d) => return self.drone(id, d),
            Message::Font(f) => return self.font(f),
            Message::InstParam(track, id, v) => self.set_instrument_param(track, id, v),
            Message::DrumFrom(track, key, from) => self.take_drum_from_kit(track, key, from),
            Message::PadSound(key) => self.give_pad_own_sound(key),
            other => elsewhere(&other),
        }
        Task::none()
    }

    fn start_keeping(&mut self, id: u64) -> Task<Message> {
        let Some(t) = self.set.track(id) else { return Task::none() };
        // One of theirs changed is most often to be kept again.
        let name = t.mine.clone().or_else(|| match &t.instrument {
            Instrument::Sampler { instrument, sample: Some(_), .. } => Some(instrument.clone()),
            _ => None,
        });
        self.keeping = Some((id, name.unwrap_or_default()));
        self.track = Some(id);
        // The Studio has a place for it itself.
        if self.view != View::Studio {
            self.tab = Tab::Devices;
            self.panel = true;
        }
        self.palette = None;
        iced::widget::operation::focus("keep-sound")
    }

    fn pick_wave_file(&mut self) -> Task<Message> {
        let rate = self.rate;
        Task::perform(
            async move {
                let f = rfd::AsyncFileDialog::new()
                    .add_filter("Audio", &["wav", "aif", "aiff", "flac", "mp3", "ogg"])
                    .pick_file()
                    .await?;
                let p = f.path().to_path_buf();
                let read = tokio::task::spawn_blocking(move || waves::read(&p, rate)).await;
                Some(read.unwrap_or_else(|e| Err(e.to_string())))
            },
            |t| t.map_or(Message::Noop, |t| Message::StudioWave(waves::WaveDo::Read(t))),
        )
    }

    pub(in crate::ui) fn pick_wave_sample(&mut self) -> Task<Message> {
        Task::perform(
            rfd::AsyncFileDialog::new().add_filter("Audio", &["wav", "aif", "aiff", "flac", "mp3", "ogg"]).pick_file(),
            |f| f.map_or(Message::Noop, |f| Message::StudioWave(waves::WaveDo::Sample(f.path().to_path_buf()))),
        )
    }

    fn read_wave_sample(&mut self, p: PathBuf) -> Task<Message> {
        let (rate, name) = (self.rate, drone::called(&p.to_string_lossy()));
        self.heard = None;
        self.send(Command::Preview(None));
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || pool::load(&p, rate).map(Arc::new))
                    .await
                    .unwrap_or_else(|e| Err(e.to_string()))
            },
            move |a| Message::StudioWave(waves::WaveDo::SampleRead(name.clone(), a)),
        )
    }

    fn save_preset(&mut self, owner: u64) {
        let Some(p) = self.plugins.get(&owner) else { return };
        let Some(state) = p.save() else {
            self.status = "It has no state to keep".into();
            return;
        };
        let dir = presets_dir(&p.info.id);
        let _ = std::fs::create_dir_all(&dir);
        let n = std::fs::read_dir(&dir).map(|r| r.count()).unwrap_or(0) + 1;
        let name = format!("{} {n}", p.info.name);
        match std::fs::write(dir.join(format!("{name}.state")), state) {
            Ok(()) => self.status = format!("Kept as the preset \"{name}\""),
            Err(e) => self.status = format!("Couldn't keep it: {e}"),
        }
    }

    fn load_preset(&mut self, owner: u64, name: String) {
        let Some(p) = self.plugins.get(&owner) else { return };
        let file = presets_dir(&p.info.id).join(format!("{name}.state"));
        match std::fs::read(&file) {
            Ok(b) if p.load_state(&b) => {
                self.status = format!("{name} loaded");
                self.dirty = true;
                self.capture_states();
            }
            _ => self.status = format!("Couldn't load {name}"),
        }
    }

    fn put_sound_back(&mut self, id: u64) -> Task<Message> {
        let Some(label) = self.set.track(id).and_then(studio::as_it_came) else { return Task::none() };
        let task = self.act(Message::SetInstrument(id, label));
        self.status = "That's how it came. Undo has what you made of it".into();
        task
    }

    fn set_instrument(&mut self, id: u64, label: String) {
        let whole = self.font_label(id, &label);
        if let Some(inst) = instrument_from(whole.as_ref().unwrap_or(&label)) {
            // As it's called in the track's own list.
            let label = if matches!(inst, Instrument::Font { .. }) { inst.label() } else { label };
            // What's done next, an effect say, is meant for this track.
            self.track = Some(id);
            let mine = label.strip_prefix(crate::mine::MINE);
            let name = renamed_with(&self.set, id, &inst, mine);
            self.edit(|s| {
                if let Some(t) = s.track_mut(id) {
                    t.instrument = inst;
                    t.mine = mine.map(Into::into);
                    if let Some(name) = name {
                        t.name = name;
                    }
                }
                if let Some(name) = label.strip_prefix(crate::mine::MINE) {
                    put_knobs(s, id, name);
                }
            });
            self.keeping = None;
            self.picked_sound = Some((id, label, self.edits));
            if let Some((_, _, now)) = self.next_sound() {
                self.status = format!("{now}. To try another, press Next sound");
            }
            self.try_sound(id);
        }
    }

    fn use_next_sound(&mut self) -> Task<Message> {
        let asked = self.track.and_then(|t| self.set.track(t)).map(|t| (t.id, t.sound()));
        let next = self.next_sound().or_else(|| asked.and_then(|(id, l)| self.after_sound(id, &l)));
        match next {
            Some((id, label, _)) => return self.update(Message::SetInstrument(id, label)),
            None => self.status = "Choose a track with a synth, piano or drums on it first".into(),
        }

        Task::none()
    }

    fn name_kept_sound(&mut self, n: String) {
        if let Some(k) = &mut self.keeping {
            k.1 = n;
        }
    }

    fn keep_sound(&mut self) -> Task<Message> {
        let Some((id, name)) = self.keeping.clone() else { return Task::none() };
        let name = name.trim().to_string();
        let Some(t) = self.set.track(id) else { return Task::none() };
        if name.is_empty() {
            self.status = "Give it a name first".into();
            return iced::widget::operation::focus("keep-sound");
        }
        match crate::mine::keep(&name, &t.instrument, &t.mods) {
            Ok(()) => {
                self.keeping = None;
                self.choices = choices();
                self.status = format!("Saved {name}. It's under Mine wherever you pick a sound");
                self.edit(|s| {
                    if let Some(t) = s.track_mut(id) {
                        t.mine = Some(name);
                    }
                });
            }
            Err(e) => self.status = format!("Couldn't save it: {e}"),
        }

        Task::none()
    }

    fn forget_sound(&mut self, name: String) {
        let label = format!("{}{name}", crate::mine::MINE);
        if self.heard.as_ref().is_some_and(|h| h.what == Hear::Sound(label.clone())) {
            let _ = self.update(Message::Hear(None));
        }
        // Asked twice: there's no undoing it.
        if self.forgetting.as_ref() != Some(&name) {
            self.status = format!("Press Delete again to delete {name} for good. Songs that use it keep it");
            self.forgetting = Some(name);
            return;
        }
        self.forgetting = None;
        self.status = match crate::mine::forget(&name) {
            Ok(()) => format!("Deleted {name}"),
            Err(e) => format!("Couldn't delete it: {e}"),
        };
        self.choices = choices();
    }

    fn surprise_sound(&mut self, id: u64) {
        let Some(t) = self.set.track(id) else { return };
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(1);
        let new = crate::mine::surprise(&t.instrument, seed);
        self.edit(|s| {
            if let Some(t) = s.track_mut(id) {
                t.instrument = new;
            }
        });
        self.status = format!("Not this one? Press again, or go back with Undo ({})", tips::keys("Cmd+Z"));
        self.try_sound(id);
    }

    fn play_clip_on_keys(&mut self, id: u64) {
        if self.set.clip(id).is_none_or(|(_, c)| c.audio.is_none()) {
            return;
        }
        match self.played_by(id) {
            Some((name, cut)) => self.make_keys(&name, &cut),
            None => self.status = "That recording isn't loaded".into(),
        }
    }

    /// What a clip plays of its recording, if that's here, and what the clip's called.
    pub(in crate::ui) fn played_by(&self, id: u64) -> Option<(String, Vec<f32>)> {
        let (_, c) = self.set.clip(id)?;
        let part = c.audio.as_ref()?;
        let a = self.pool.sounds.get(&part.sound)?;
        let ends = crate::stretch::sound_at(&self.set, c, part, c.length);
        let from = ((part.offset.min(ends).max(0.0) * self.rate) as usize).min(a.frames);
        let to = ((part.offset.max(ends) * self.rate) as usize).min(a.frames);
        let mut cut = a.data[from * 2..to * 2].to_vec();
        if part.reverse {
            cut = cut.chunks_exact(2).rev().flatten().copied().collect();
        }
        Some((c.name.clone(), cut))
    }

    fn pick_recording_for_keys(&mut self) -> Task<Message> {
        Task::perform(
            rfd::AsyncFileDialog::new().add_filter("Audio", &["wav", "aif", "aiff", "flac", "mp3", "ogg"]).pick_files(),
            |f| match f.unwrap_or_default().as_slice() {
                [] => Message::Noop,
                [f] => Message::KeysFromFile(f.path().to_path_buf()),
                f => Message::ZonesFromFiles(f.iter().map(|f| f.path().to_path_buf()).collect(), true),
            },
        )
    }

    fn pick_zones(&mut self) -> Task<Message> {
        Task::perform(
            rfd::AsyncFileDialog::new().add_filter("Audio", &["wav", "aif", "aiff", "flac", "mp3", "ogg"]).pick_files(),
            |f| match f.unwrap_or_default().as_slice() {
                [] => Message::Noop,
                f => Message::ZonesFromFiles(f.iter().map(|f| f.path().to_path_buf()).collect(), false),
            },
        )
    }

    fn read_zones(&mut self, files: Vec<PathBuf>, new: bool) -> Task<Message> {
        let rate = self.rate;
        self.status = "Listening for each one's note…".into();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    let name = |p: &Path| p.file_stem().map_or("Sound".into(), |n| n.to_string_lossy().into_owned());
                    files.iter().map(|p| (name(p), pool::load(p, rate).map(Arc::new))).collect()
                })
                .await
                .unwrap_or_default()
            },
            move |v| Message::ZonesFromRead(v, new),
        )
    }

    fn hold_studio_key(&mut self, k: u8) {
        if let Some(id) = self.track {
            self.sound_note(id, k);
        }
    }

    fn read_recording_for_keys(&mut self, p: PathBuf) -> Task<Message> {
        let rate = self.rate;
        let name = p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "Sound".into());
        self.heard = None;
        self.send(Command::Preview(None));
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || pool::load(&p, rate).map(Arc::new))
                    .await
                    .unwrap_or_else(|e| Err(e.to_string()))
            },
            move |a| Message::KeysFromRead(name.clone(), a),
        )
    }

    fn set_sample_note(&mut self, id: u64, k: u8) {
        self.edit(|s| {
            if let Some(Instrument::Sampler { sample: Some(r), .. }) = s.track_mut(id).map(|t| &mut t.instrument) {
                // How far it is from a note is still so.
                r.note = k as f32 + (r.note - r.note.round());
            }
        });
        self.try_sound(id);
    }

    fn set_sample_hold(&mut self, id: u64) {
        self.edit(|s| {
            if let Some(Instrument::Sampler { sample: Some(r), .. }) = s.track_mut(id).map(|t| &mut t.instrument) {
                r.hold = !r.hold;
            }
        });
        self.try_sound(id);
    }

    fn set_instrument_param(&mut self, track: u64, id: String, v: f32) {
        let Some(t) = self.set.track(track) else { return };
        // An effect that's been chosen starts out heard, and what moves something moves it.
        for (id, v) in goes_with(&t.instrument, &id, v) {
            let _ = self.update(Message::InstParam(track, id, v));
        }
        let Some(t) = self.set.track(track) else { return };
        // Turned, it's to be heard: what it needs to be is seen to first, in the same step.
        let def = crate::params::index_of(&t.instrument, &id)
            .map_or(0.0, |i| crate::params::instrument(&t.instrument)[i].def);
        if let Some((with, on, why)) = crate::params::needs(&t.instrument, &id)
            && t.instrument.at(&id, def) != v
        {
            let _ = self.update(Message::InstParam(track, with.into(), on));
            self.status = why.into();
        } else if let Some(why) = crate::params::quiet(&t.instrument, &id)
            && t.instrument.at(&id, def) != v
        {
            self.status = why.into();
        }
        let Some(t) = self.set.track(track) else { return };
        let index = crate::params::index_of(&t.instrument, &id);
        // The engine hears it now; the set takes it as one edit per gesture.
        if let (Some(i), Some(p)) = (index, &mut self.player) {
            p.send(Command::Value { track, index: i, value: v });
        }
        if self.gesture.is_none() {
            self.gesture = Some(self.set.clone());
        }
        if let Some(t) = self.set.track_mut(track) {
            t.instrument.set_value(&id, v);
        }
        // Keep sync from remaking the engine: it already has the value.
        if let Some(s) = self.sent.get_mut(&track) {
            s.set_value(&id, v);
        }
        self.dirty = true;
        self.write_auto(track, Target::Instrument { id }, v);
    }

    fn take_drum_from_kit(&mut self, track: u64, key: u8, from: Option<String>) {
        use crate::drums;
        let Some(t) = self.set.track(track) else { return };
        let (from, own) = (from.as_deref(), drums::kit_name(&t.instrument).map(str::to_string));
        let (Some(pre), Some(name)) = (drums::prefix(key), drums::name(key)) else { return };
        let layer = self.drum_layer(track, key);
        // One that's settings takes on others; a recording can't be, so it's played beside the kit.
        let beside = from != own.as_deref() && (drums::recorded(from) || drums::recorded(own.as_deref()));
        let new = if from == own.as_deref() { vec![] } else { drums::as_in(&t.instrument, key, from) };
        self.edit(|s| {
            if beside {
                let hears =
                    crate::model::Hears { low: key, high: key, instead: true, ..crate::model::Hears::all_of(track) };
                let id = layer.or_else(|| s.add_layer(track, name, drums::kit(from), hears));
                if let Some(l) = id.and_then(|l| s.track_mut(l)) {
                    (l.instrument, l.hears, l.mine) = (drums::kit(from), Some(hears), None);
                    l.name = name.into();
                }
                return;
            }
            s.tracks.retain(|x| Some(x.id) != layer);
            if let Some(t) = s.track_mut(track) {
                t.instrument.values_mut().retain(|v| !v.0.starts_with(&pre));
                new.iter().for_each(|(id, v)| t.instrument.set_value(id, *v));
            }
        });
        self.after_history();
        self.sound_note(track, key);
        self.status = match from {
            _ if from == own.as_deref() => format!("{name} is the kit's own again"),
            Some(k) => format!("{name} is from the kit {k} now. The other drums are as they were"),
            None => format!("{name} is from the plain kit now. The other drums are as they were"),
        };
    }

    fn give_pad_own_sound(&mut self, key: u8) {
        let Some(t) = self.open_clip().map(|(t, _)| t.id).or(self.track) else { return };
        if let Some(l) = self.set.layers(t).find(|l| l.hears.is_some_and(|h| h.instead && h.low == key)) {
            // It has one already: go to that.
            self.track = Some(l.id);
        } else {
            let pad = crate::instrument::kit_pads().iter().find(|p| p.0 == key).map(|p| p.1.clone());
            let name = pad.unwrap_or_else(|| roll::key_name(key));
            let transpose = 60 - key as i8;
            let hears =
                crate::model::Hears { low: key, high: key, transpose, instead: true, ..crate::model::Hears::all_of(t) };
            let mut made = None;
            self.edit(|s| made = s.add_layer(t, &name, Instrument::prism(Some("Pluck")), hears));
            self.track = made.or(self.track);
        }
        self.status = "This plays instead of that drum now. Pick any sound for it, or a recording from Browse".into();
        self.panel = true;
        self.tab = Tab::Devices;
    }
}
