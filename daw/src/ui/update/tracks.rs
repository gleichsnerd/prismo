// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Tracks: adding, naming, moving and grouping them, how loud each is and where it goes.

use super::super::*;
use super::elsewhere;

impl App {
    pub(super) fn tracks_message(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Keyboard(id, name) => {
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
            Message::OpenTrack(id) => {
                self.carry = None;
                self.track = Some(id);
                self.tab = Tab::Devices;
                self.panel = true;
                if std::mem::take(&mut self.name_twice) {
                    return self.update(Message::Rename(Some(id)));
                }
            }
            Message::Rename(id) => {
                self.renaming = None;
                let _ = self.act(Message::Released);
                if let Some(id) = id {
                    // (where there's a place to write it)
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
            }
            Message::DuplicateTrack(id) => {
                let mut made = None;
                self.edit(|s| made = edit::duplicate_track(s, id));
                self.track = made.or(self.track);
                let called =
                    |t: Option<u64>| t.and_then(|t| self.set.track(t)).map(|t| t.name.clone()).unwrap_or_default();
                if made.is_some() {
                    self.status = format!(
                        "{} is a copy of {}. Undo ({}) takes it away",
                        called(made),
                        called(Some(id)),
                        tips::keys("Cmd+Z")
                    );
                }
            }
            Message::Louder(id, by) => {
                let Some(t) = self.set.track(id) else { return Task::none() };
                let (name, was) = (t.name.clone(), t.volume);
                let to = (was + by).clamp(-60.0, 6.0);
                let how = if by > 0.0 { "louder" } else { "quieter" };
                if to == was {
                    self.status = format!("{name} can't go any {how} than this");
                    return Task::none();
                }
                self.edit(|s| {
                    if let Some(t) = s.track_mut(id) {
                        t.volume = to;
                    }
                });
                self.status =
                    format!("{name} went from {was:.0} to {to:.0} dB. Do it again to go {how} still, or Undo");
            }
            Message::LessOf(id, p, to) => {
                let Some((_, d)) = self.set.device(id) else { return Task::none() };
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
            Message::Freeze(id) => {
                // the track's sound (through its chain and fader) as an audio clip on a new track;
                // the original muted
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
                // (on a track of its own, whichever's chosen, and on the timeline, whichever page this is)
                self.drop = Some((None, 0.0));
                let view = std::mem::replace(&mut self.view, View::Arrange);
                let task = self.own_audio(vec![(file, Ok(Arc::new(Audio::new(audio))))]);
                self.view = view;
                let done = self.update(Message::FreezeDone(id, name));
                return Task::batch([task, done]);
            }
            Message::FreezeDone(id, name) => {
                let new = self.track;
                let was = self.set.track(id).map(|t| t.name.clone()).unwrap_or_default();
                // (one step to undo, with the adding of it)
                let s = &mut self.set;
                {
                    let mut sound = None;
                    if let Some(n) = new.and_then(|n| s.track_mut(n)) {
                        n.name = name.clone();
                        if let Some(c) = n.clips.first_mut() {
                            c.start = 0.0;
                            // (its file's called something safer for a file)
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
                    // beside it; or its group, whose effects it has in it already
                    // (a layer's is beside what it plays along with, not in among its other layers)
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
            Message::AddTrack(kind, inst) => {
                let base = match kind {
                    Kind::Audio => "Audio".into(),
                    Kind::Group => "Group".into(),
                    // (it comes with one on it)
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
                    // a new group takes the selected track in
                    if kind == Kind::Group
                        && let Some(sel) = selected
                        && let Some(k) = s.track(sel).map(|t| t.kind)
                        && matches!(k, Kind::Instrument | Kind::Audio | Kind::Group)
                    {
                        // (in the place that had, whatever that was in)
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
            Message::RemoveTrack(id) => {
                let name = self.set.track(id).map(|t| t.name.clone()).unwrap_or_default();
                self.status = format!("Deleted {name}. Undo ({}) brings it back", tips::keys("Cmd+Z"));
                let of = self.set.track(id).and_then(|t| t.output);
                if self.set.children(id).next().is_some() {
                    self.status = format!(
                        "Deleted {name}, but not the tracks in it. Undo ({}) brings it back",
                        tips::keys("Cmd+Z")
                    );
                }
                // (with nothing to play along with, its layers would be silent)
                let layers: Vec<u64> = self.set.layers(id).map(|t| t.id).collect();
                if !layers.is_empty() {
                    let its =
                        if layers.len() == 1 { "its layer".into() } else { format!("its {} layers", layers.len()) };
                    self.status = format!("Deleted {name} and {its}. Undo ({}) brings them back", tips::keys("Cmd+Z"));
                }
                self.edit(|s| {
                    s.tracks.retain(|t| t.id != id && !layers.contains(&t.id));
                    for t in &mut s.tracks {
                        if t.output == Some(id) {
                            t.output = of;
                        }
                        t.sends.retain(|x| x.to != id);
                        for d in &mut t.devices {
                            if d.sidechain == Some(id) {
                                d.sidechain = None;
                            }
                        }
                    }
                });
                self.after_history();
            }
            Message::SelectTrack(id) => {
                self.track = Some(id);
                self.in_hand = Some((id, self.edits));
                // (clips on others are let go of: with this one lit, Delete would take away something
                // that isn't what's being looked at)
                let set = &self.set;
                self.selected.retain(|c| set.clip(*c).is_some_and(|(t, _)| t.id == id));
            }
            Message::NamePress(id) => {
                let now = Instant::now();
                let twice = self.named.take().is_some_and(|(t, at)| t == id && widgets::soon(at, now));
                if twice {
                    return self.update(Message::Rename(Some(id)));
                }
                self.named = Some((id, now));
                return self.update(Message::TrackHold(id));
            }
            Message::NameBack => {
                (self.renaming, self.launcher.naming) = (None, None);
                if self.gesture_name.starts_with("Rename")
                    && let Some(was) = self.gesture.take()
                {
                    self.set = was;
                    self.after_history();
                }
            }
            Message::RenameTrack(id, name) => self.gesture(|s| {
                if let Some(t) = s.track_mut(id) {
                    t.name = name;
                }
            }),
            Message::Mute(id) => {
                self.edit(|s| {
                    if let Some(t) = s.track_mut(id) {
                        t.mute = !t.mute;
                    }
                });
                if let Some(t) = self.set.track(id) {
                    self.status = format!("{} is {}", t.name, if t.mute { "muted" } else { "heard again" });
                }
            }
            Message::Solo(id) => {
                self.edit(|s| {
                    if let Some(t) = s.track_mut(id) {
                        t.solo = !t.solo;
                    }
                });
                // (who's heard is said for as long as it's so, by `hushed`)
                self.status = match self.set.track(id) {
                    Some(t) if !t.solo && self.hushed().is_none() => "Every track is heard again".into(),
                    _ => String::new(),
                };
            }
            Message::TurnDown => {
                let Some(by) = self.too_loud() else { return Task::none() };
                self.edit(|s| s.master.volume = (s.master.volume - by).max(-60.0));
                self.over = None;
                self.status =
                    format!("Master is {by} dB lower, so it fits. If it's too quiet now, turn your speakers up");
            }
            Message::HearAll => {
                let plays = |t: &&crate::model::Track| matches!(t.kind, Kind::Instrument | Kind::Audio);
                let all = self.set.tracks.iter().filter(plays).all(|t| self.set.muted(t.id));
                let down = |v: f32| v <= -59.5;
                let low =
                    self.set.tracks.iter().filter(plays).all(|t| self.set.muted(t.id) || self.set.turned_down(t.id));
                self.edit(|s| {
                    s.master.mute = false;
                    if down(s.master.volume) {
                        s.master.volume = 0.0;
                    }
                    for t in &mut s.tracks {
                        t.solo = false;
                        // (one or two muted were meant to be)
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
            Message::Side(id, side) => {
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
            Message::Crossfade(v) => self.gesture(|s| s.crossfade = if v.abs() < 0.04 { 0.0 } else { v }),
            Message::Arm(id) => {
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
            Message::Volume(id, v) => {
                self.gesture(|s| {
                    if let Some(t) = s.track_mut(id) {
                        t.volume = v;
                    }
                });
                self.write_auto(id, Target::Volume, v);
            }
            Message::Pan(id, v) => {
                let v = if v.abs() < 0.04 { 0.0 } else { v };
                self.gesture(|s| {
                    if let Some(t) = s.track_mut(id) {
                        t.pan = v;
                    }
                });
                self.write_auto(id, Target::Pan, v);
            }
            Message::Released => self.step_done(),
            Message::Output(id, label) => {
                let to = self.set.tracks.iter().find(|t| t.kind == Kind::Group && t.name == label).map(|t| t.id);
                if let Some(s) = self.set.source(id) {
                    self.status = format!("It's a layer of {}, and goes where that goes", s.name);
                    return Task::none();
                }
                self.edit(|s| {
                    edit::put_in_group(s, id, to);
                });
            }
            Message::Fold(id) => {
                self.edit(|s| {
                    if let Some(t) = s.track_mut(id) {
                        t.folded = !t.folded;
                    }
                });
                self.selected.retain(|c| self.set.clip(*c).is_none_or(|(t, _)| !self.set.hidden(t.id)));
            }
            Message::TrackColor(id, c) => self.edit(|s| {
                if let Some(t) = s.track_mut(id) {
                    t.color = c;
                }
            }),
            Message::TrackHold(id) => {
                let now = std::time::Instant::now();
                let twice = self.view == View::Mixer
                    && self.strip_held.take().is_some_and(|(t, at)| t == id && widgets::soon(at, now));
                (self.name_twice, self.strip_held) = (twice, (!twice).then_some((id, now)));
                if self.set.track(id).is_some_and(|t| t.kind != Kind::Master) {
                    self.carry = Some((id, false));
                }
                return self.update(Message::SelectTrack(id));
            }
            Message::TrackOver(over) => {
                let Some((id, _)) = self.carry.filter(|c| c.0 != over) else { return Task::none() };
                if !edit::move_track(&mut self.set.clone(), id, over) {
                    if let Some(s) = self.set.source(id).filter(|s| s.id != over) {
                        self.status =
                            format!("It's a layer of {}, and stays under it. Move that, and this goes too", s.name);
                    }
                    return Task::none();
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
            Message::PickUp(h) => {
                self.holding = Some(h);
            }
            Message::PutDown(h) => {
                // (it wasn't dragged anywhere)
                self.holding = None;
                // twice, quickly, and it's to be used: as its first button would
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
                return match h {
                    Hear::Plugin { name, .. } => {
                        self.status = format!("To hear {name}, put it on a track and play");
                        Task::none()
                    }
                    Hear::Sound(s) if s.starts_with(crate::model::GEAR) => {
                        self.status = "To hear your own gear, put it on a track and play".into();
                        Task::none()
                    }
                    h => self.update(Message::Hear(Some(h))),
                };
            }
            Message::DropIn(track, row) => {
                // (a sound is for the whole track, so it's in no row)
                self.launcher.into = self.holding.as_ref().filter(|h| !h.whole()).map(|_| row);
                return self.update(Message::DropOn(track, self.playhead.max(0.0)));
            }
            Message::DropOn(track, beat) => {
                let Some(h) = self.holding.take() else { return Task::none() };
                self.track = track.filter(|t| self.set.track(*t).is_some_and(|t| h.suits(t)));
                if h.effect() && self.track.is_none() {
                    self.status = format!("{} is an effect. Let go of it over a track", h.name());
                    return Task::none();
                }
                self.drop = (!h.whole()).then_some((self.track, beat));
                return self.update(match h {
                    Hear::Plugin { at, plays, .. } => Message::AddPlugin(at, plays && self.track.is_none()),
                    Hear::Sound(s) => Message::UseInstrument(s, false),
                    Hear::Pattern(i) => Message::UsePattern(i),
                    Hear::File(p) => Message::AddSample(p),
                });
            }
            Message::ButtonUp if self.carry.is_some() || self.holding.is_some() => {
                return self.update(Message::TrackDrop);
            }
            Message::ButtonUp => {}
            Message::TrackDrop => {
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
            Message::MoveTrack(id, by) => {
                // the one above it, or below all that's in it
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
            Message::AddSend(id, label) => {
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
                    self.status =
                        format!("{name} goes through {label} too now. How much is set under its name in the Mixer");
                }
            }
            Message::SendLevel(id, k, v) => {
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
            Message::SendPre(id, k) => self.edit(|s| {
                if let Some(x) = s.track_mut(id).and_then(|t| t.sends.get_mut(k)) {
                    x.pre = !x.pre;
                }
            }),
            Message::RemoveSend(id, k) => self.edit(|s| {
                if let Some(t) = s.track_mut(id)
                    && k < t.sends.len()
                {
                    t.sends.remove(k);
                }
            }),
            Message::Together(id) => {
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
            Message::AddLayer(of) => {
                // (a layer's button adds beside it, not onto it)
                let of = self.set.source(of).map_or(of, |s| s.id);
                let Some(t) = self.set.track(of) else { return Task::none() };
                if t.kind != Kind::Instrument {
                    self.status =
                        "A layer plays the same notes as another track, so it goes on a synth, drum or piano".into();
                    return Task::none();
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
            Message::SplitOut(of, k) => {
                let Some(p) = self.plugins.get(&of) else { return Task::none() };
                let outs: Vec<(u8, String)> =
                    p.offers.outs.iter().enumerate().map(|(i, n)| (i as u8, n.clone())).collect();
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
            Message::PlayMade(of) => {
                let Some(t) = self.set.track(of) else { return Task::none() };
                let name = format!("{} notes", t.name);
                let hears = crate::model::Hears { made: true, ..crate::model::Hears::all_of(of) };
                let mut made = None;
                self.edit(|s| made = s.add_layer(of, &name, Instrument::prism(Some("Pluck")), hears));
                self.track = made.or(self.track);
                self.status = "It plays the notes that plugin makes. Pick its sound here".into();
                self.panel = true;
                self.tab = Tab::Devices;
            }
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
}
