// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Tracks: adding, naming, moving and grouping them, how loud each is and where it goes.

use super::super::*;
use super::elsewhere;
use crate::model::MOST_SHIFT;

impl App {
    pub(super) fn tracks_message(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Keyboard(id, name) => self.set_keyboard(id, name),
            Message::OpenTrack(id) => return self.open_track(id),
            Message::Rename(id) => return self.start_renaming(id),
            Message::DuplicateTrack(id) => self.duplicate_track(id),
            Message::ComeInLater(id) => self.come_in_later(id),
            Message::EndEarlier(id) => self.end_earlier(id),
            Message::Louder(id, by) => self.change_loudness(id, by),
            Message::LessOf(id, p, to) => self.turn_down_effect(id, p, to),
            Message::Freeze(id) => return self.freeze_track(id),
            Message::FreezeDone(id, name) => self.add_frozen_track(id, name),
            Message::AddTrack(kind, inst) => self.add_track(kind, inst),
            Message::RemoveTrack(id) => self.remove_track(id),
            Message::SelectTrack(id) => self.select_track(id),
            Message::NamePress(id) => return self.press_track_name(id),
            Message::NameBack => self.restore_name(),
            Message::RenameTrack(id, name) => self.rename_track(id, name),
            Message::Mute(id) => self.toggle_mute(id),
            Message::Solo(id) => self.toggle_solo(id),
            Message::TurnDown => self.turn_down_peaks(),
            Message::HearAll => self.clear_mutes_and_solos(),
            Message::Side(id, side) => self.set_crossfade_side(id, side),
            Message::Crossfade(v) => self.gesture(|s| s.crossfade = if v.abs() < 0.04 { 0.0 } else { v }),
            Message::Arm(id) => self.toggle_arm(id),
            Message::Volume(id, v) => self.set_volume(id, v),
            Message::Pan(id, v) => self.set_pan(id, v),
            Message::Shift(id, ms) => self.set_shift(id, ms),
            Message::ShowShift(id) => self.show_shift(id),
            Message::Released => self.step_done(),
            Message::Output(id, label) => self.set_output(id, label),
            Message::Fold(id) => self.toggle_fold(id),
            Message::TrackColor(id, c) => self.set_track_color(id, c),
            Message::TrackHold(id) => return self.hold_track(id),
            Message::TrackOver(over) => self.drag_track_over(over),
            Message::PickUp(h) => self.holding = Some(h),
            Message::PutDown(h) => return self.let_go_of_held(h),
            Message::DropIn(track, row) => return self.drop_into_square(track, row),
            Message::DropOn(track, beat) => return self.drop_on_track(track, beat),
            Message::ButtonUp if self.carry.is_some() || self.holding.is_some() => {
                return self.update(Message::TrackDrop);
            }
            Message::ButtonUp => {}
            Message::TrackDrop => self.drop_track(),
            Message::MoveTrack(id, by) => self.move_track(id, by),
            Message::AddSend(id, label) => self.add_send(id, label),
            Message::SendLevel(id, k, v) => self.set_send_level(id, k, v),
            Message::SendPre(id, k) => self.toggle_send_pre(id, k),
            Message::RemoveSend(id, k) => self.remove_send(id, k),
            Message::Together(id) => self.toggle_edit_together(id),
            Message::AddLayer(of) => self.add_track_layer(of),
            Message::SplitOut(of, k) => self.add_plugin_outputs(of, k),
            Message::PlayMade(of) => self.play_plugin_notes(of),
            Message::Hears(track, None) => {
                self.edit(|s| edit::free_layer(s, track));
                let name = self.set.track(track).map(|t| t.name.clone()).unwrap_or_default();
                self.status = format!("{name} is a track of its own now. It needs notes of its own to play");
            }
            Message::Hears(track, h) => self.gesture(|s| {
                if let Some(t) = s.track_mut(track) {
                    t.hears = h;
                }
            }),
            other => elsewhere(&other),
        }
        Task::none()
    }

    fn set_keyboard(&mut self, id: u64, name: Option<String>) {
        self.status = match &name {
            Some(n) => format!("{n} plays this track now, and only this one"),
            None => "It's played by any keyboard, when it's the chosen track".into(),
        };
        self.edit(|s| {
            if let Some(t) = s.track_mut(id) {
                t.keyboard = name;
            }
        });
    }

    fn open_track(&mut self, id: u64) -> Task<Message> {
        self.carry = None;
        self.track = Some(id);
        self.tab = Tab::Devices;
        self.panel = true;
        if std::mem::take(&mut self.name_twice) {
            return self.update(Message::Rename(Some(id)));
        }

        Task::none()
    }

    fn start_renaming(&mut self, id: Option<u64>) -> Task<Message> {
        self.renaming = None;
        let _ = self.act(Message::Released);
        if let Some(id) = id {
            // Where there's a place to write it.
            let mut there = Task::none();
            if !matches!(self.view, View::Arrange | View::Mixer) {
                self.track = Some(id);
                there = self.update(Message::SetView(View::Arrange));
            }
            self.track = Some(id);
            self.renaming = Some(id);
            return Task::batch([
                there,
                iced::widget::operation::focus("rename"),
                iced::widget::operation::select_all("rename"),
            ]);
        }

        Task::none()
    }

    fn come_in_later(&mut self, id: u64) {
        let Some(name) = self.set.track(id).map(|t| t.name.clone()) else { return };
        let Some((bar, beat)) = self.next_entrance(id) else {
            self.status =
                format!("There's no more than a bar of {name}, so it can't come in later. Drag it along instead");
            return;
        };
        self.silence(id, 0.0, beat);
        self.status = format!("{name}: silent until bar {bar} now. Choose it again to make that a bar later");
    }

    fn end_earlier(&mut self, id: u64) {
        let Some(name) = self.set.track(id).map(|t| t.name.clone()) else { return };
        let Some((bar, beat)) = self.next_exit(id) else {
            self.status = format!("There's no more than a bar of {name}, so it can't end sooner");
            return;
        };
        self.silence(id, beat, self.set.length());
        self.status = format!("{name}: silent from bar {bar} now. Choose it again to make that a bar sooner");
    }

    /// Leave a track with nothing to play between two beats.
    fn silence(&mut self, id: u64, from: f64, to: f64) {
        let Some(track) = self.set.track(id) else { return };
        let over = |c: &&Clip| c.start < to - 1e-6 && c.start + c.length > from + 1e-6;
        let clips: Vec<u64> = track.clips.iter().filter(over).map(|c| c.id).collect();
        let was_open = self.open.is_some_and(|o| clips.contains(&o));
        let mut left = vec![];
        self.edit(|s| left = clips.iter().flat_map(|c| edit::empty(s, *c, from, to)).collect());
        // What's left of the clip that was open is the one that's open now.
        if was_open {
            self.open = left.first().copied();
        }
        self.selected = left;
        self.after_history();
    }

    fn duplicate_track(&mut self, id: u64) {
        let mut made = None;
        self.edit(|s| made = edit::duplicate_track(s, id));
        self.track = made.or(self.track);
        let called = |t: Option<u64>| t.and_then(|t| self.set.track(t)).map(|t| t.name.clone()).unwrap_or_default();
        if made.is_some() {
            self.status = format!(
                "{} is a copy of {}. Undo ({}) takes it away",
                called(made),
                called(Some(id)),
                tips::keys("Cmd+Z")
            );
        }
    }

    fn change_loudness(&mut self, id: u64, by: f32) {
        let Some(t) = self.set.track(id) else { return };
        let (name, was) = (t.name.clone(), t.volume);
        let to = (was + by).clamp(-60.0, 6.0);
        let how = if by > 0.0 { "louder" } else { "quieter" };
        if to == was {
            self.status = format!("{name} can't go any {how} than this");
            return;
        }
        self.edit(|s| {
            if let Some(t) = s.track_mut(id) {
                t.volume = to;
            }
        });
        self.status = format!("{name} went from {was:.0} to {to:.0} dB. Do it again to go {how} still, or Undo");
    }

    fn turn_down_effect(&mut self, id: u64, p: usize, to: f32) {
        let Some((_, d)) = self.set.device(id) else { return };
        let name = crate::devices::spec(&d.kind).map_or("The effect", |s| s.name);
        let was = d.params.get(p).copied().unwrap_or_default();
        let _ = self.update(Message::DeviceParam(id, p, to));
        self.step_done();
        self.status = format!(
            "Less {name}: Mix is {:.0}% now, and was {:.0}%. Do it again for less still, or Undo",
            to * 100.0,
            was * 100.0
        );
    }

    fn freeze_track(&mut self, id: u64) -> Task<Message> {
        // The track's sound (through its chain and fader) as an audio clip on a new track;
        // the original muted.
        let Some(t) = self.set.track(id).filter(|t| matches!(t.kind, Kind::Instrument | Kind::Audio)) else {
            return Task::none();
        };
        if t.clips.is_empty() {
            self.status = format!("{} has nothing on the timeline to freeze", t.name);
            return Task::none();
        }
        let name = format!("{} (frozen)", t.name);
        let mut solo = self.set.clone();
        for x in &mut solo.tracks {
            x.solo = x.id == id;
            x.sends.clear();
            // The new track's early or late in its place.
            x.shift = 0.0;
        }
        solo.master.devices.clear();
        solo.master.volume = 0.0;
        let mut audio = audio::bounce(&solo, &self.pool, self.rate, crate::export::RINGS);
        crate::export::end(&mut [&mut audio], self.rate, crate::export::RINGS);
        let dir = match &self.path {
            Some(p) => p.parent().map(|d| d.join("Frozen")).unwrap_or_else(|| data_dir().join("frozen")),
            None => data_dir().join("frozen"),
        };
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join(format!("{}-{}.wav", sanitize(&name), self.set.next_id));
        if let Err(e) = pool::write_wav(&file, &audio, self.rate as u32) {
            self.status = format!("Couldn't freeze it: {e}");
            return Task::none();
        }
        // On a track of its own, whichever's chosen, and on the timeline, whichever page this is.
        self.drop = Some((None, 0.0));
        let view = std::mem::replace(&mut self.view, View::Arrange);
        let task = self.own_audio(vec![(file, Ok(Arc::new(Audio::new(audio))))]);
        self.view = view;
        let done = self.update(Message::FreezeDone(id, name));
        Task::batch([task, done])
    }

    fn add_frozen_track(&mut self, id: u64, name: String) {
        let new = self.track;
        let was = self.set.track(id).map(|t| t.name.clone()).unwrap_or_default();
        let shift = self.set.shift_of(id).clamp(-MOST_SHIFT, MOST_SHIFT);
        // One step to undo, with the adding of it.
        let s = &mut self.set;
        {
            let mut sound = None;
            if let Some(n) = new.and_then(|n| s.track_mut(n)) {
                n.name = name.clone();
                n.shift = shift;
                if let Some(c) = n.clips.first_mut() {
                    c.start = 0.0;
                    // Its file's called something safer for a file.
                    c.name = name.clone();
                    sound = c.audio.as_ref().map(|a| a.sound);
                }
            }
            if let Some(x) = s.sounds.iter_mut().find(|x| Some(x.id) == sound) {
                x.name = name;
            }
            if let Some(t) = s.track_mut(id) {
                t.mute = true;
            }
            // Beside it, or beside its group, whose effects it has in it already. A layer's goes beside what it
            // plays along with, not in among its other layers.
            let of = s.source(id).map_or(id, |t| t.id);
            let top = s.up_from(of).last().map(|t| t.id);
            if let (Some(new), Some(top)) = (new, top) {
                edit::move_past(s, new, top);
            }
        }
        self.sync();
        self.status = format!(
            "{was} is a recording now, and the track itself is muted. To change it, delete this one and unmute that"
        );
    }

    fn add_track(&mut self, kind: Kind, inst: Instrument) {
        let base = match kind {
            Kind::Audio => "Audio".into(),
            Kind::Group => "Group".into(),
            // It comes with one on it.
            Kind::Return => "Reverb".into(),
            _ => called_after(&inst),
        };
        let name = free_name(&self.set, &base, None);
        let mut made = 0;
        let selected = self.track;
        self.edit(|s| {
            made = match kind {
                Kind::Instrument => s.add_player(&name, inst),
                _ => s.add_track_of(&name, kind, inst),
            };
            // A new group takes the selected track in.
            if kind == Kind::Group
                && let Some(sel) = selected
                && let Some(k) = s.track(sel).map(|t| t.kind)
                && matches!(k, Kind::Instrument | Kind::Audio | Kind::Group)
            {
                // In the place that had, whatever that was in.
                edit::move_track(s, made, sel);
                edit::put_in_group(s, sel, Some(made));
            }
            if kind == Kind::Return {
                s.add_device(made, "reverb");
                if let Some(d) = s.track_mut(made).and_then(|t| t.devices.last_mut()) {
                    d.params[0] = 1.0;
                }
            }
        });
        self.track = Some(made);
        if !matches!(self.view, View::Arrange | View::Mixer | View::Clips) {
            self.status = format!("{name} is a new track. It's in Arrange, with the others");
        }
    }

    fn remove_track(&mut self, id: u64) {
        let name = self.set.track(id).map(|t| t.name.clone()).unwrap_or_default();
        self.status = format!("Deleted {name}. Undo ({}) brings it back", tips::keys("Cmd+Z"));
        let of = self.set.track(id).and_then(|t| t.output);
        if self.set.children(id).next().is_some() {
            self.status =
                format!("Deleted {name}, but not the tracks in it. Undo ({}) brings it back", tips::keys("Cmd+Z"));
        }
        // With nothing to play along with, its layers would be silent.
        let layers: Vec<u64> = self.set.layers(id).map(|t| t.id).collect();
        if !layers.is_empty() {
            let its = if layers.len() == 1 { "its layer".into() } else { format!("its {} layers", layers.len()) };
            self.status = format!("Deleted {name} and {its}. Undo ({}) brings them back", tips::keys("Cmd+Z"));
        }
        self.edit(|s| {
            s.tracks.retain(|t| t.id != id && !layers.contains(&t.id));
            for t in &mut s.tracks {
                if t.output == Some(id) {
                    t.output = of;
                }
                t.sends.retain(|x| x.to != id);
                if let Some(v) = t.instrument.voice_mut().filter(|v| **v == Some(id)) {
                    *v = None;
                }
                for d in &mut t.devices {
                    if d.sidechain == Some(id) {
                        d.sidechain = None;
                    }
                }
            }
        });
        self.after_history();
    }

    fn select_track(&mut self, id: u64) {
        self.track = Some(id);
        self.in_hand = Some((id, self.edits));
        // Clips on others are let go of: with this one lit, Delete would take away something
        // that isn't what's being looked at.
        let set = &self.set;
        self.selected.retain(|c| set.clip(*c).is_some_and(|(t, _)| t.id == id));
    }

    fn press_track_name(&mut self, id: u64) -> Task<Message> {
        let now = Instant::now();
        let twice = self.named.take().is_some_and(|(t, at)| t == id && widgets::soon(at, now));
        if twice {
            return self.update(Message::Rename(Some(id)));
        }
        self.named = Some((id, now));
        self.update(Message::TrackHold(id))
    }

    fn restore_name(&mut self) {
        (self.renaming, self.launcher.naming) = (None, None);
        if self.gesture_name.starts_with("Rename")
            && let Some(was) = self.gesture.take()
        {
            self.set = was;
            self.after_history();
        }
    }

    fn rename_track(&mut self, id: u64, name: String) {
        self.gesture(|s| {
            if let Some(t) = s.track_mut(id) {
                t.name = name;
            }
        });
    }

    fn toggle_mute(&mut self, id: u64) {
        self.edit(|s| {
            if let Some(t) = s.track_mut(id) {
                t.mute = !t.mute;
            }
        });
        if let Some(t) = self.set.track(id) {
            self.status = format!("{} is {}", t.name, if t.mute { "muted" } else { "heard again" });
        }
    }

    fn toggle_solo(&mut self, id: u64) {
        self.edit(|s| {
            if let Some(t) = s.track_mut(id) {
                t.solo = !t.solo;
            }
        });
        // Who's heard is said for as long as it's so, by `hushed`
        self.status = match self.set.track(id) {
            Some(t) if !t.solo && self.hushed().is_none() => "Every track is heard again".into(),
            _ => String::new(),
        };
    }

    fn turn_down_peaks(&mut self) {
        let Some(by) = self.too_loud() else { return };
        self.edit(|s| s.master.volume = (s.master.volume - by).max(-60.0));
        self.over = None;
        self.status = format!("Master is {by} dB lower, so it fits. If it's too quiet now, turn your speakers up");
    }

    fn clear_mutes_and_solos(&mut self) {
        let plays = |t: &&crate::model::Track| matches!(t.kind, Kind::Instrument | Kind::Audio);
        let all = self.set.tracks.iter().filter(plays).all(|t| self.set.muted(t.id));
        let down = |v: f32| v <= -59.5;
        let low = self.set.tracks.iter().filter(plays).all(|t| self.set.muted(t.id) || self.set.turned_down(t.id));
        self.edit(|s| {
            s.master.mute = false;
            if down(s.master.volume) {
                s.master.volume = 0.0;
            }
            for t in &mut s.tracks {
                t.solo = false;
                // One or two muted were meant to be.
                t.mute &= !all;
                if low && down(t.volume) {
                    t.volume = 0.0;
                }
            }
        });
        self.status = if self.set.tracks.iter().any(|t| t.mute) {
            "Heard again, but for the tracks that are muted themselves".into()
        } else {
            "Every track is heard again".into()
        };
    }

    fn set_crossfade_side(&mut self, id: u64, side: i8) {
        self.edit(|s| {
            if let Some(t) = s.track_mut(id) {
                t.side = side;
            }
            if s.tracks.iter().all(|t| t.side == 0) {
                s.crossfade = 0.0;
            }
        });
        if side != 0 {
            self.status = "The crossfader's in Clips and in the Mixer, at the top".into();
        }
    }

    fn toggle_arm(&mut self, id: u64) {
        self.lit = None;
        self.edit(|s| {
            if let Some(t) = s.track_mut(id) {
                t.arm = !t.arm;
            }
        });
        if let Some(t) = self.set.track(id) {
            self.status = if t.arm {
                format!("{} will record. Press the red button to begin", t.name)
            } else {
                format!("{} won't record", t.name)
            };
        }
    }

    fn set_volume(&mut self, id: u64, v: f32) {
        self.gesture(|s| {
            if let Some(t) = s.track_mut(id) {
                t.volume = v;
            }
        });
        self.write_auto(id, Target::Volume, v);
    }

    fn set_pan(&mut self, id: u64, v: f32) {
        let v = if v.abs() < 0.04 { 0.0 } else { v };
        self.gesture(|s| {
            if let Some(t) = s.track_mut(id) {
                t.pan = v;
            }
        });
        self.write_auto(id, Target::Pan, v);
    }

    fn set_shift(&mut self, id: u64, ms: f32) {
        let ms = ms.clamp(-MOST_SHIFT, MOST_SHIFT);
        self.gesture(|s| {
            if let Some(t) = s.track_mut(id).filter(|t| t.can_shift()) {
                t.shift = ms;
            }
        });
        let Some(t) = self.set.track(id) else { return };
        self.status = match ms {
            0.0 => format!("{} plays just as it's written", t.name),
            _ if ms > 0.0 => format!("{} plays {ms:.0} ms later than it's written", t.name),
            // The others wait for it, and so does whatever's played by hand.
            _ => format!("{} plays {:.0} ms early. What you play by hand is heard that much later", t.name, -ms),
        };
    }

    fn show_shift(&mut self, id: u64) {
        self.track = Some(id);
        self.view = View::Mixer;
        let name = self.set.track(id).map(|t| t.name.clone()).unwrap_or_default();
        self.status = format!("Drag Timing on {name}'s strip: left for earlier, right for later");
    }

    fn set_output(&mut self, id: u64, label: String) {
        let to = self.set.tracks.iter().find(|t| t.kind == Kind::Group && t.name == label).map(|t| t.id);
        if let Some(s) = self.set.source(id) {
            self.status = format!("It's a layer of {}, and goes where that goes", s.name);
            return;
        }
        self.edit(|s| {
            edit::put_in_group(s, id, to);
        });
    }

    fn toggle_fold(&mut self, id: u64) {
        self.edit(|s| {
            if let Some(t) = s.track_mut(id) {
                t.folded = !t.folded;
            }
        });
        self.selected.retain(|c| self.set.clip(*c).is_none_or(|(t, _)| !self.set.hidden(t.id)));
    }

    fn set_track_color(&mut self, id: u64, c: u8) {
        self.edit(|s| {
            if let Some(t) = s.track_mut(id) {
                t.color = c;
            }
        });
    }

    fn hold_track(&mut self, id: u64) -> Task<Message> {
        let now = std::time::Instant::now();
        let twice =
            self.view == View::Mixer && self.strip_held.take().is_some_and(|(t, at)| t == id && widgets::soon(at, now));
        (self.name_twice, self.strip_held) = (twice, (!twice).then_some((id, now)));
        if self.set.track(id).is_some_and(|t| t.kind != Kind::Master) {
            self.carry = Some((id, false));
        }
        self.update(Message::SelectTrack(id))
    }

    fn drag_track_over(&mut self, over: u64) {
        let Some((id, _)) = self.carry.filter(|c| c.0 != over) else { return };
        if !edit::move_track(&mut self.set.clone(), id, over) {
            if let Some(s) = self.set.source(id).filter(|s| s.id != over) {
                self.status = format!("It's a layer of {}, and stays under it. Move that, and this goes too", s.name);
            }
            return;
        }
        self.carry = Some((id, true));
        self.gesture(|s| {
            edit::move_track(s, id, over);
        });
        self.status = match self.set.track(id).and_then(|t| t.output).and_then(|g| self.set.track(g)) {
            Some(g) => format!("In {}", g.name),
            None => String::new(),
        };
    }

    fn let_go_of_held(&mut self, h: Hear) -> Task<Message> {
        // It wasn't dragged anywhere.
        self.holding = None;
        // Twice, quickly, and it's to be used: as its first button would.
        let now = std::time::Instant::now();
        let twice = self.put.take().is_some_and(|(w, at)| w == h && widgets::soon(at, now));
        if twice {
            let _ = self.update(Message::Hear(None));
            return self.update(match h {
                Hear::Sound(s) => Message::UseInstrument(s, true),
                Hear::Pattern(i) => Message::UsePattern(i),
                Hear::File(p) => Message::AddSample(p),
                Hear::Plugin { at, plays, .. } => Message::AddPlugin(at, plays),
            });
        }
        self.put = Some((h.clone(), now));
        match h {
            Hear::Plugin { name, .. } => {
                self.status = format!("To hear {name}, put it on a track and play");
                Task::none()
            }
            Hear::Sound(s) if s.starts_with(crate::model::GEAR) => {
                self.status = "To hear your own gear, put it on a track and play".into();
                Task::none()
            }
            h => self.update(Message::Hear(Some(h))),
        }
    }

    fn drop_into_square(&mut self, track: Option<u64>, row: usize) -> Task<Message> {
        // A sound is for the whole track, so it's in no row.
        self.launcher.into = self.holding.as_ref().filter(|h| !h.whole()).map(|_| row);
        self.update(Message::DropOn(track, self.playhead.max(0.0)))
    }

    fn drop_on_track(&mut self, track: Option<u64>, beat: f64) -> Task<Message> {
        let Some(h) = self.holding.take() else { return Task::none() };
        self.track = track.filter(|t| self.set.track(*t).is_some_and(|t| h.suits(t)));
        if h.effect() && self.track.is_none() {
            self.status = format!("{} is an effect. Let go of it over a track", h.name());
            return Task::none();
        }
        self.drop = (!h.whole()).then_some((self.track, beat));
        self.update(match h {
            Hear::Plugin { at, plays, .. } => Message::AddPlugin(at, plays && self.track.is_none()),
            Hear::Sound(s) => Message::UseInstrument(s, false),
            Hear::Pattern(i) => Message::UsePattern(i),
            Hear::File(p) => Message::AddSample(p),
        })
    }

    fn drop_track(&mut self) {
        if self.holding.take().is_some() {
            self.status = if matches!(self.view, View::Arrange | View::Clips) {
                "To put it in the song, drag it up onto a track, or press its button"
            } else {
                "To put it in the song, press its button. In Arrange and Clips, you can drag it there"
            }
            .into();
        }
        if self.carry.take().is_some_and(|c| c.1) {
            self.step_done();
            let to = self.track.and_then(|t| self.set.track(t)?.output).and_then(|g| self.set.track(g));
            let to = to.map_or(String::new(), |g| format!(" into {}", g.name));
            self.status = format!("Moved{to}. Undo ({}) puts it back", tips::keys("Cmd+Z"));
        }
    }

    fn move_track(&mut self, id: u64, by: i32) {
        // The one above it, or below all that's in it.
        let own = edit::family(&self.set, id);
        let others: Vec<u64> = self.order().into_iter().filter(|t| *t == id || !own.contains(t)).collect();
        let i = others.iter().position(|t| *t == id).map_or(-1, |i| i as i32 + by);
        let over = usize::try_from(i).ok().and_then(|i| others.get(i)).copied();
        let over = over.or((by > 0).then_some(self.set.master.id));
        if let Some(over) = over.filter(|o| edit::move_track(&mut self.set.clone(), id, *o)) {
            self.edit(|s| {
                edit::move_track(s, id, over);
            });
        } else {
            self.status = if by < 0 { "It's at the top already" } else { "It's at the bottom already" }.into();
        }
    }

    fn add_send(&mut self, id: u64, label: String) {
        let to = self.set.tracks.iter().find(|t| t.kind == Kind::Return && t.name == label).map(|t| t.id);
        if let Some(to) = to {
            self.edit(|s| {
                if let Some(t) = s.track_mut(id)
                    && !t.sends.iter().any(|x| x.to == to)
                {
                    t.sends.push(Send { to, level: -12.0, pre: false });
                }
            });
            let name = self.set.track(id).map_or("It", |t| t.name.as_str());
            self.status = format!("{name} goes through {label} too now. How much is set under its name in the Mixer");
        }
    }

    fn set_send_level(&mut self, id: u64, k: usize, v: f32) {
        let mut to = None;
        self.gesture(|s| {
            if let Some(x) = s.track_mut(id).and_then(|t| t.sends.get_mut(k)) {
                x.level = v;
                to = Some(x.to);
            }
        });
        if let Some(to) = to {
            self.write_auto(id, Target::Send { to }, v);
        }
    }

    fn toggle_send_pre(&mut self, id: u64, k: usize) {
        self.edit(|s| {
            if let Some(x) = s.track_mut(id).and_then(|t| t.sends.get_mut(k)) {
                x.pre = !x.pre;
            }
        });
    }

    fn remove_send(&mut self, id: u64, k: usize) {
        self.edit(|s| {
            if let Some(t) = s.track_mut(id)
                && k < t.sends.len()
            {
                t.sends.remove(k);
            }
        });
    }

    fn toggle_edit_together(&mut self, id: u64) {
        let mut on = false;
        self.edit(|s| {
            if let Some(t) = s.track_mut(id) {
                t.together = !t.together;
                on = t.together;
            }
        });
        self.status = if on {
            "Move, trim or cut one of its clips, and the ones alongside go with it".into()
        } else {
            "Its tracks are edited one by one again".into()
        };
    }

    fn add_track_layer(&mut self, of: u64) {
        // A layer's button adds beside it, not onto it.
        let of = self.set.source(of).map_or(of, |s| s.id);
        let Some(t) = self.set.track(of) else { return };
        if t.kind != Kind::Instrument {
            self.status = "A layer plays the same notes as another track, so it goes on a synth, drum or piano".into();
            return;
        }
        let name = format!("{} layer {}", t.name, self.set.layers(of).count() + 1);
        let mut made = None;
        let hears = crate::model::Hears::all_of(of);
        self.edit(|s| made = s.add_layer(of, &name, Instrument::prism(Some("Pluck")), hears));
        self.track = made.or(self.track);
        self.status = "It plays whatever the track above plays. Pick its sound here".into();
        self.panel = true;
        self.tab = Tab::Devices;
    }

    fn add_plugin_outputs(&mut self, of: u64, k: Option<u8>) {
        let Some(p) = self.plugins.get(&of) else { return };
        let outs: Vec<(u8, String)> = p.offers.outs.iter().enumerate().map(|(i, n)| (i as u8, n.clone())).collect();
        let mut made = vec![];
        self.edit(|s| {
            for (i, name) in outs.iter().filter(|(i, _)| k.is_none_or(|k| k == *i)) {
                made.extend(s.add_out(of, *i, name).map(|id| (id, name.clone())));
            }
        });
        self.status = match &made[..] {
            [] => "Those have tracks already".into(),
            [(_, name)] => format!("{name} has a track. In the plugin, send a sound to that output"),
            _ => "Each output has a track. In the plugin, choose which sounds go to which".into(),
        };
        if let [(id, _)] = made[..] {
            self.track = Some(id);
        }
    }

    fn play_plugin_notes(&mut self, of: u64) {
        let Some(t) = self.set.track(of) else { return };
        let name = format!("{} notes", t.name);
        let hears = crate::model::Hears { made: true, ..crate::model::Hears::all_of(of) };
        let mut made = None;
        self.edit(|s| made = s.add_layer(of, &name, Instrument::prism(Some("Pluck")), hears));
        self.track = made.or(self.track);
        self.status = "It plays the notes that plugin makes. Pick its sound here".into();
        self.panel = true;
        self.tab = Tab::Devices;
    }
}
