// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Effects, on sound and on notes, and plugins.

use super::super::*;
use super::elsewhere;

impl App {
    pub(super) fn effects_message(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Sandbox(on) => self.set_sandbox(on),
            Message::LineUpBox(id) => self.measure_box_delay(id),
            Message::UseFx(of, name) => return self.use_fx(of, &name),
            Message::KeepFx(None) => self.keeping_fx = None,
            Message::KeepFx(Some(of)) => {
                self.keeping_fx = Some((of, String::new()));
                return iced::widget::operation::focus("keep-fx");
            }
            Message::KeepFxName(n) => self.name_kept_effect(n),
            Message::KeepFxAs => return self.keep_effect(),
            Message::ForgetFx => self.forget_effect(),
            Message::AddDevice(track, label) => return self.add_device(track, label),
            Message::AddTo(split, part, kind) => self.add_device_to_part(split, part, kind),
            Message::ShowPart(split, part) => {
                self.shown_part.insert(split, part);
            }
            Message::RemoveDevice(id) => self.remove_device(id),
            Message::DeviceOn(id) => self.toggle_device(id),
            Message::Compare(id) => self.compare(id),
            Message::CompareCopy(id) => self.copy_to_other(id),
            Message::CompareKeep(id) => self.keep_heard(id),
            Message::MoveDevice(id, by) => self.move_device(id, by),
            Message::DeviceParam(id, p, v) => self.set_device_param(id, p, v),
            Message::Sidechain(id, label) => self.set_sidechain(id, label),
            Message::Room(id, d) => return self.room(id, d),
            Message::SpeaksWith(track, with) => self.speak_with(track, with),
            Message::AddNoteFx(track, does) => self.add_note_fx(track, does),
            Message::NoteFx(track, new) => self.set_note_fx(track, new),
            Message::RemoveNoteFx(track, id) => self.remove_note_fx(track, id),
            Message::ScanPlugins => return self.scan_plugins(),
            Message::PluginsFound(list) => self.show_found_plugins(list),
            Message::AddPlugin(i, as_instrument) => return self.add_plugin(i, as_instrument),
            Message::PluginWindow(owner) => return self.open_plugin_window(owner),
            Message::PluginWindowOpened(owner, id) => {
                self.windows.insert(id, owner);
                return iced::window::run(id, move |w| raw_handle(w)).map(move |h| Message::PluginParent(owner, id, h));
            }
            Message::PluginParent(owner, id, handle) => return self.embed_plugin_window(owner, id, handle),
            other => elsewhere(&other),
        }
        Task::none()
    }

    fn set_sandbox(&mut self, on: bool) {
        crate::sandbox::set_enabled(on);
        let _ = std::fs::create_dir_all(data_dir());
        let _ = std::fs::write(data_dir().join("sandbox"), if on { "on" } else { "off" });
        // The plugins load again, the new way, with their states.
        self.capture_states();
        for owner in self.plugins.keys().copied().collect::<Vec<_>>() {
            self.plugin_gone(owner);
        }
        self.sent.retain(|_, i| !matches!(i, Instrument::Plugin { .. }));
        let plugin_devices: Vec<u64> = self
            .set
            .all_tracks()
            .flat_map(|t| t.devices.iter())
            .filter(|d| d.kind.starts_with("clap:"))
            .map(|d| d.id)
            .collect();
        self.sent_devices.retain(|d| !plugin_devices.contains(d));
        self.sync();
        self.status = if on {
            "Plugins run in a process of their own: one that crashes starts again".into()
        } else {
            "Plugins run inside Prismo".into()
        };
    }

    fn measure_box_delay(&mut self, id: u64) {
        match crate::effects::trip(id) {
            Some(t) => {
                t.ask();
                self.status = "Listening for the click…".into();
            }
            None => self.status = "There's no sound yet. Choose where to play in Setup".into(),
        }
    }

    fn name_kept_effect(&mut self, n: String) {
        if let Some(k) = &mut self.keeping_fx {
            k.1 = n;
        }
    }

    fn keep_effect(&mut self) -> Task<Message> {
        let Some((of, name)) = self.keeping_fx.clone() else { return Task::none() };
        if name.trim().is_empty() {
            self.status = "Give it a name first".into();
            return iced::widget::operation::focus("keep-fx");
        }
        self.capture_states();
        let (kind, devices) = match of {
            FxOf::One(id) => {
                let Some((_, d)) = self.set.device(id) else { return Task::none() };
                (Some(d.kind.clone()), vec![d.clone()])
            }
            FxOf::All(t) => (None, self.set.track(t).map(|t| t.devices.clone()).unwrap_or_default()),
        };
        self.status = match crate::presets::keep(kind.as_deref(), &name, &devices) {
            Ok(()) => {
                self.keeping_fx = None;
                format!("Saved {}. It's in the same list from now on", name.trim())
            }
            Err(e) => format!("Couldn't save it: {e}"),
        };

        Task::none()
    }

    fn forget_effect(&mut self) {
        let Some((of, name)) = self.keeping_fx.take() else { return };
        let kind = match of {
            FxOf::One(id) => self.set.device(id).map(|(_, d)| d.kind.clone()),
            FxOf::All(_) => None,
        };
        self.status = match crate::presets::forget(kind.as_deref(), &name) {
            Ok(()) => format!("Deleted {name}. Songs that use it keep it"),
            Err(e) => format!("Couldn't delete it: {e}"),
        };
    }

    fn add_device(&mut self, track: u64, label: String) -> Task<Message> {
        let kind = crate::devices::all().iter().find(|d| d.name == label || d.kind == label).map(|d| d.kind);
        // A plugin isn't one of ours, but says what it is itself.
        let kind = kind.or_else(|| crate::devices::spec(&label).map(|d| d.kind));
        if let Some(kind) = kind {
            self.edit(|s| {
                s.add_device(track, kind);
            });
            self.tab = Tab::Devices;
            self.panel = true;
            self.track = Some(track);
            if let Some(spec) = crate::devices::spec(kind) {
                let to = self.set.track(track).map_or("the track", |t| t.name.as_str());
                let more = if spec.params.iter().any(|p| p.label == "Mix") {
                    "Turn Mix for more of it, or less"
                } else {
                    "Press its On to hear the track without it"
                };
                self.status = format!("{} is on {to} now. {more}", spec.name);
            }
            return self.show_newest(track);
        }

        Task::none()
    }

    fn add_device_to_part(&mut self, split: u64, part: u8, kind: String) {
        self.edit(|s| {
            s.add_device_to(split, part, &kind);
        });
        self.shown_part.insert(split, part);
    }

    fn remove_device(&mut self, id: u64) {
        let mut gone = vec![];
        self.edit(|s| {
            for t in s.tracks.iter_mut().chain(std::iter::once(&mut s.master)) {
                gone.extend(edit::remove_effect(&mut t.devices, id));
                t.automation.retain(|l| !matches!(l.target, Target::Device { device, .. } if gone.contains(&device)));
            }
        });
        self.status = if gone.len() > 1 {
            "Removed it and the effects in it. Undo brings them back".into()
        } else {
            "Removed the effect. Undo brings it back".into()
        };
        for l in self.shown.values_mut() {
            l.retain(|t| !matches!(t, Target::Device { device, .. } if gone.contains(device)));
        }
    }

    fn toggle_device(&mut self, id: u64) {
        self.edit(|s| {
            if let Some(d) = s.device_mut(id) {
                d.on = !d.on;
            }
        });
    }

    /// Go to an effect's other settings. Going there and straight back leaves nothing to undo, or the
    /// history would be full of it.
    fn compare(&mut self, id: u64) {
        self.capture_compared(id);
        let Some((track, d)) = self.set.device(id) else { return };
        let (track, on, new) = (track.id, d.on, d.other.is_none());
        let swap = |s: &mut Set| {
            if let Some(d) = s.device_mut(id) {
                d.swap();
            }
        };
        self.step_done();
        let back = !new
            && self.compared.take() == Some((id, self.edits))
            && self.history.names().next().is_some_and(|n| *n == self.doing);
        if back {
            self.quietly(swap);
            self.history.forget_last();
            self.dirty = true;
            self.edits += 1;
        } else {
            self.edit(swap);
            self.compared = (!new).then_some((id, self.edits));
        }
        if new {
            // It may have been asked for by name, with something else on show.
            (self.track, self.tab, self.panel) = (Some(track), Tab::Devices, true);
        }
        let Some((_, d)) = self.set.device(id) else { return };
        let (heard, _) = d.letters();
        self.status = if !on {
            format!("This is {heard}, but the effect's off. Turn it on to hear it")
        } else if new {
            "This is B, and starts the same as A. Change it, then press A or B to go back and forth".into()
        } else if self.is_same(d) {
            format!("This is {heard}. A and B are the same so far: change one of them")
        } else {
            format!("This is {heard}")
        };
    }

    fn copy_to_other(&mut self, id: u64) {
        self.capture_compared(id);
        self.edit(|s| {
            if let Some(d) = s.device_mut(id)
                && let Some(o) = &mut d.other
            {
                o.params.clone_from(&d.params);
                o.state.clone_from(&d.state);
                o.room.clone_from(&d.room);
            }
        });
        if let Some((heard, other)) = self.set.device(id).map(|(_, d)| d.letters()) {
            self.status = format!("{other} is the same as {heard} now. Undo brings back what it was");
        }
    }

    fn keep_heard(&mut self, id: u64) {
        self.capture_compared(id);
        let Some((heard, other)) = self.set.device(id).map(|(_, d)| d.letters()) else { return };
        self.edit(|s| {
            if let Some(d) = s.device_mut(id) {
                d.other = None;
            }
        });
        self.status = format!("Kept {heard}. Undo brings {other} back");
    }

    /// A plugin keeps its settings to itself: have them in the song before they're put by.
    fn capture_compared(&mut self, id: u64) {
        let Some(p) = self.plugins.get(&id) else { return };
        // What's been turned in its own window, too. What a line or an LFO moves rests where it did.
        if self.player.is_some()
            && let Some((t, _)) = self.set.device(id)
        {
            let moved = panel::effects::moving(t, id);
            let is: Vec<(usize, f32)> =
                p.params.iter().enumerate().filter_map(|(i, q)| Some((i, p.value(q.id)?))).collect();
            if let Some(d) = self.set.device_mut(id) {
                for (i, v) in is.into_iter().filter(|(i, _)| !moved.contains(i)) {
                    if let Some(x) = d.params.get_mut(i) {
                        *x = v;
                    }
                }
            }
        }
        self.capture_states();
    }

    /// The same for every one being compared, before Undo or Redo puts another song in this one's place.
    pub(super) fn capture_all_compared(&mut self) {
        let devices = self.set.all_tracks().flat_map(|t| &t.devices);
        let ids: Vec<u64> = devices.filter(|d| d.other.is_some()).map(|d| d.id).collect();
        ids.into_iter().for_each(|id| self.capture_compared(id));
    }

    fn move_device(&mut self, id: u64, by: i32) {
        self.edit(|s| {
            for t in s.tracks.iter_mut().chain(std::iter::once(&mut s.master)) {
                edit::move_effect(&mut t.devices, id, by);
            }
        });
    }

    fn set_device_param(&mut self, id: u64, p: usize, v: f32) {
        let Some((_, d)) = self.set.device(id) else { return };
        let turned = d.params.get(p).is_some_and(|x| *x != v);
        // A delay that's in time with the song has a time of its own once that's turned.
        let own = turned && d.kind == "delay" && p == 1 && crate::devices::instead(d, p).is_some();
        if own {
            self.status = "The delay's time is its own now. “In time” puts it back with the song".into();
        } else if turned && let Some(why) = crate::devices::idle(d, p) {
            self.status = why;
        }
        self.gesture(|s| {
            if let Some(d) = s.device_mut(id)
                && p < d.params.len()
            {
                d.params[p] = v;
                if own {
                    (d.params[2], d.params[6]) = (v, 0.0);
                }
            }
        });
        if let Some((t, _)) = self.set.device(id) {
            let tid = t.id;
            self.write_auto(tid, Target::Device { device: id, param: p }, v);
        }
    }

    fn set_sidechain(&mut self, id: u64, label: String) {
        let to = self.set.tracks.iter().find(|t| t.name == label).map(|t| t.id);
        self.edit(|s| {
            if let Some(d) = s.device_mut(id) {
                d.sidechain = to;
            }
        });
    }

    fn speak_with(&mut self, track: u64, with: Option<u64>) {
        self.edit(|s| {
            if let Some(v) = s.track_mut(track).and_then(|t| t.instrument.voice_mut()) {
                *v = with.filter(|w| *w != track);
            }
        });
        if let Some(t) = with.and_then(|w| self.set.track(w)) {
            self.status = format!("Play some notes while {} plays. Mute it to hear only what they make of it", t.name);
        }
    }

    fn add_note_fx(&mut self, track: u64, does: crate::notefx::Does) {
        if self.set.track(track).is_some_and(|t| t.note_fx.len() >= crate::notefx::MOST) {
            self.status = "That's as many note effects as a track has room for".into();
            return;
        }
        self.status = format!("{}: {}", does.name(), does.words());
        self.edit(|s| {
            let id = s.new_id();
            if let Some(t) = s.track_mut(track) {
                t.note_fx.push(crate::notefx::NoteFx { id, on: true, does });
            }
        });
    }

    fn set_note_fx(&mut self, track: u64, new: crate::notefx::NoteFx) {
        self.gesture(|s| {
            if let Some(f) = s.track_mut(track).and_then(|t| t.note_fx.iter_mut().find(|f| f.id == new.id)) {
                *f = new;
            }
        });
    }

    fn remove_note_fx(&mut self, track: u64, id: u64) {
        self.edit(|s| {
            if let Some(t) = s.track_mut(track) {
                t.note_fx.retain(|f| f.id != id);
            }
        });
    }

    fn scan_plugins(&mut self) -> Task<Message> {
        self.status = "Looking for plugins…".into();
        Task::perform(
            async { tokio::task::spawn_blocking(scan_safely).await.unwrap_or_default() },
            Message::PluginsFound,
        )
    }

    fn show_found_plugins(&mut self, list: Vec<crate::clap_host::Info>) {
        self.looked = true;
        self.status = match list.len() {
            0 => "No plugins found. Prismo looks in the folders listed in Setup".into(),
            1 => "Found one plugin".into(),
            n => format!("Found {n} plugins"),
        };
        self.found = list;
    }

    fn add_plugin(&mut self, i: usize, as_instrument: bool) -> Task<Message> {
        let Some(info) = self.found.get(i).cloned() else { return Task::none() };
        let path = info.path.to_string_lossy().into_owned();
        if info.instrument || as_instrument {
            let inst =
                Instrument::Plugin { path, id: info.id.clone(), name: info.name.clone(), state: None, values: vec![] };
            // On the chosen track, it's what that plays now.
            let on = self.track.and_then(|t| self.set.track(t)).filter(|t| t.kind == Kind::Instrument);
            let Some(on) = on.filter(|_| !as_instrument).map(|t| t.id) else {
                let added = self.update(Message::AddTrack(Kind::Instrument, inst));
                let shown = self.track.map_or_else(Task::none, |t| self.show_plugin(t));
                return Task::batch([added, shown]);
            };
            self.edit(|s| {
                if let Some(t) = s.track_mut(on) {
                    (t.instrument, t.mine) = (inst, None);
                }
            });
            self.keeping = None;
            self.try_sound(on);
            return self.show_plugin(on);
        }
        let Some(t) = self.track else {
            self.status = "Select a track to put it on".into();
            return Task::none();
        };
        let kind = crate::devices::plugin_kind_of(&path, &info.id);
        let added = self.update(Message::AddDevice(t, kind));
        let new = self.set.track(t).and_then(|t| t.devices.last()).map(|d| d.id);
        Task::batch([added, new.map_or_else(Task::none, |d| self.show_plugin(d))])
    }

    /// The window of a plugin that's just been added, which is where whoever knows it looks for it.
    fn show_plugin(&mut self, owner: u64) -> Task<Message> {
        if self.plugins.get(&owner).is_some_and(|p| p.gui().is_some()) {
            return self.open_plugin_window(owner);
        }
        Task::none()
    }

    fn embed_plugin_window(&mut self, owner: u64, id: iced::window::Id, handle: Option<usize>) -> Task<Message> {
        let Some(p) = self.plugins.get(&owner) else { return iced::window::close(id) };
        match p.open_gui(handle) {
            Ok((w, h)) if w > 0 && h > 0 => {
                return iced::window::resize(id, iced::Size::new(w as f32, h as f32));
            }
            Ok(_) => {}
            Err(e) => {
                self.status = format!("{}: {e}", p.info.name);
                self.windows.remove(&id);
                return iced::window::close(id);
            }
        }

        Task::none()
    }
}
