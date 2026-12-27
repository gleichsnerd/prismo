// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Controls that move by themselves: lines drawn along the song, motion, and knobs of one's own.

use super::super::*;
use super::elsewhere;

impl App {
    pub(super) fn moving_message(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::AddMod(track, env) => {
                return self.update(Message::AddModOf(track, if env { "Envelope" } else { "LFO" }.into()));
            }
            Message::AddModOf(track, kind) => {
                let mut made = 0;
                self.edit(|s| {
                    let id = s.new_id();
                    if let Some(t) = s.track_mut(track) {
                        let mut m = match kind.as_str() {
                            "Envelope" => Modulator::envelope(id),
                            "Follower" => Modulator::follower(id),
                            "Steps" => Modulator::steps(id),
                            "Knob" => Modulator::knob(id),
                            "Wish" => {
                                let mut m = Modulator::wish(id);
                                if let Source::Wish { text, table, .. } = &mut m.source {
                                    *table = wish::Runtime::new().table(text, 256).unwrap_or_default();
                                }
                                m
                            }
                            _ => Modulator::lfo(id),
                        };
                        let n = t
                            .mods
                            .iter()
                            .filter(|x| std::mem::discriminant(&x.source) == std::mem::discriminant(&m.source))
                            .count();
                        m.name = format!("{} {}", m.name, n + 1);
                        if t.mods.len() < crate::audio::MAX_MODS {
                            t.mods.push(m);
                            made = id;
                        }
                    }
                });
                if made != 0 {
                    self.mod_sel = Some(made);
                    return self.show_motion();
                }
            }
            Message::ModSelect(m) => self.mod_sel = Some(m),
            Message::LaneShape(track, target, i) => {
                let Some(&(_, wave, beats)) = arrange::SHAPES.get(i) else { return Task::none() };
                let Some((_, range, base)) = self.set.track(track).and_then(|t| plan::range_of(t, &target)) else {
                    return Task::none();
                };
                let (a, b) = if self.set.loop_end > self.set.loop_start {
                    (self.set.loop_start, self.set.loop_end)
                } else {
                    (0.0, self.set.length().max(4.0))
                };
                let cycle = if beats > 0.0 { beats } else { b - a };
                let per = match wave {
                    crate::model::Wave::Square => 2,
                    crate::model::Wave::Random => 1,
                    crate::model::Wave::Saw => 8,
                    _ => 16,
                };
                let mut pts = Vec::new();
                let n = ((b - a) / cycle * per as f64).ceil() as usize;
                for k in 0..=n {
                    let at = (a + k as f64 * cycle / per as f64).min(b);
                    let phase = (at - a) / cycle;
                    // a saw rises; just after its wrap it starts low again
                    let v = match wave {
                        crate::model::Wave::Square => {
                            if (phase.fract() * 2.0).floor() == 0.0 {
                                1.0
                            } else {
                                -1.0
                            }
                        }
                        crate::model::Wave::Saw if beats == 0.0 => (phase * 2.0 - 1.0) as f32,
                        w => w.at(phase),
                    };
                    let value = range.moved(base, v * 0.25);
                    // steps hold: a point at the end of each step too
                    if matches!(wave, crate::model::Wave::Square | crate::model::Wave::Random)
                        && let Some(last) = pts.last().copied()
                    {
                        let last: Point = last;
                        pts.push(Point { beat: (at - 1e-4).max(last.beat), value: last.value, bend: 0.0 });
                    }
                    pts.push(Point { beat: at, value, bend: 0.0 });
                }
                self.edit(|s| {
                    if let Some(t) = s.track_mut(track) {
                        let lane = t.lane_mut(&target);
                        lane.points.retain(|p| p.beat < a || p.beat > b);
                        lane.points.extend(pts);
                        lane.sort();
                        lane.on = true;
                    }
                });
            }
            Message::Learn => {
                self.learn_armed = !self.learn_armed;
                self.learn = None;
                self.status = if self.learn_armed {
                    "Turn a knob here on the screen, then the one on your controller that's to turn it".into()
                } else {
                    "Nothing's being tied together any more".into()
                };
            }
            Message::RemoveMapping(i) => self.edit(|s| {
                if i < s.mappings.len() {
                    s.mappings.remove(i);
                }
            }),
            Message::ModFollow(track, m, name) => {
                let src = self.set.tracks.iter().find(|t| t.name == name && t.id != track).map(|t| t.id);
                self.edit(|s| {
                    if let Some(x) = s.track_mut(track).and_then(|t| t.mods.iter_mut().find(|x| x.id == m))
                        && let Source::Follower { track, .. } = &mut x.source
                    {
                        *track = src;
                    }
                });
            }
            Message::ModStep(track, m, i, v) => self.gesture(|s| {
                if let Some(x) = s.track_mut(track).and_then(|t| t.mods.iter_mut().find(|x| x.id == m))
                    && let Source::Steps { values, .. } = &mut x.source
                    && let Some(st) = values.get_mut(i)
                {
                    *st = v;
                }
            }),
            Message::ModStepCount(track, m, by) => self.edit(|s| {
                if let Some(x) = s.track_mut(track).and_then(|t| t.mods.iter_mut().find(|x| x.id == m))
                    && let Source::Steps { values, .. } = &mut x.source
                {
                    let n = (values.len() as i32 + by).clamp(1, 32) as usize;
                    values.resize(n, 0.0);
                }
            }),
            Message::ModExpr(track, m, text) => {
                let table = wish::Runtime::new().table(&text, 256);
                if let Err(e) = &table {
                    self.status = format!("Wish: {e}");
                }
                self.gesture(|s| {
                    if let Some(x) = s.track_mut(track).and_then(|t| t.mods.iter_mut().find(|x| x.id == m))
                        && let Source::Wish { text: t, table: tb, .. } = &mut x.source
                    {
                        *t = text;
                        if let Ok(v) = table {
                            *tb = v;
                        }
                    }
                });
            }
            Message::ModSet(track, m, 7, v) => {
                self.gesture(|s| {
                    if let Some(x) = s.track_mut(track).and_then(|t| t.mods.iter_mut().find(|x| x.id == m)) {
                        x.source = Source::Knob { value: v };
                    }
                });
                self.write_auto(track, Target::Knob { knob: m }, v);
            }
            Message::ModSet(track, m, field, v) => self.gesture(|s| {
                if let Some(x) = s.track_mut(track).and_then(|t| t.mods.iter_mut().find(|x| x.id == m)) {
                    match (&mut x.source, field) {
                        (Source::Lfo { beats, .. }, 0) => *beats = v,
                        (Source::Lfo { phase, .. }, 1) => *phase = v,
                        (Source::Envelope { attack, .. }, 2) => *attack = v,
                        (Source::Envelope { decay, .. }, 3) => *decay = v,
                        (Source::Envelope { sustain, .. }, 4) => *sustain = v,
                        (Source::Envelope { release, .. }, 5) => *release = v,
                        (Source::Steps { beats, .. } | Source::Wish { beats, .. }, 0) => *beats = v,
                        (Source::Follower { attack, .. }, 2) => *attack = v,
                        (Source::Follower { release, .. }, 5) => *release = v,
                        (Source::Follower { gain, .. }, 6) => *gain = v,
                        _ => {}
                    }
                }
            }),
            Message::ModWave(track, m, w) => self.edit(|s| {
                if let Some(x) = s.track_mut(track).and_then(|t| t.mods.iter_mut().find(|x| x.id == m))
                    && let Source::Lfo { wave, .. } = &mut x.source
                {
                    *wave = w;
                }
            }),
            Message::ModName(track, m, name) => self.gesture(|s| {
                if let Some(x) = s.track_mut(track).and_then(|t| t.mods.iter_mut().find(|x| x.id == m)) {
                    x.name = name;
                }
            }),
            Message::KnobRoute(track, knob, target) => {
                let Some(t) = self.set.track(track) else { return Task::none() };
                // whichever way there's more room to turn it
                let (_, range, now) = match plan::range_of(t, &target) {
                    Some(x) => x,
                    None => return Task::none(),
                };
                let up = range.place(now) <= 0.5;
                let known = knob.is_some();
                if !known && t.mods.len() >= crate::audio::MAX_MODS {
                    self.status = "This track has all the moving parts it can. Remove one under Motion first".into();
                    return Task::none();
                }
                let mut chosen = (0, String::new());
                self.edit(|s| {
                    let new = s.new_id();
                    let Some(t) = s.track_mut(track) else { return };
                    let id = knob.unwrap_or_else(|| {
                        let n = t.mods.iter().filter(|m| m.turned().is_some()).count() + 1;
                        t.mods.push(Modulator { name: format!("Knob {n}"), ..Modulator::knob(new) });
                        new
                    });
                    let Some(m) = t.mods.iter_mut().find(|m| m.id == id) else { return };
                    if !m.routes.iter().any(|r| r.target == target) {
                        m.routes.push(Route { target: target.clone(), depth: if up { 0.5 } else { -0.5 } });
                    }
                    chosen = (id, m.name.clone());
                });
                self.mod_sel = Some(chosen.0);
                self.tab = Tab::Devices;
                self.panel = true;
                let what = timeline::target_name(&self.set, track, &target);
                self.status = if known {
                    format!("{} turns {what} too", chosen.1)
                } else {
                    format!("{} turns {what}. Press the \u{2026} on another knob to add it, too", chosen.1)
                };
            }
            Message::ModRoute(track, target) => {
                let what = target.clone();
                let sel = self.mod_sel;
                let mut chosen = 0;
                self.edit(|s| {
                    let fresh = s.next_id;
                    let Some(t) = s.track_mut(track) else { return };
                    // (a knob of one's own moves nothing by itself: it's chosen another way)
                    let moves = |m: &Modulator| m.turned().is_none();
                    let sel = sel.and_then(|m| t.mods.iter().position(|x| x.id == m && moves(x)));
                    let i = match sel.or_else(|| t.mods.iter().position(moves)) {
                        Some(i) => i,
                        None => {
                            let mut m = Modulator::lfo(fresh);
                            m.name = "Motion 1".into();
                            t.mods.push(m);
                            t.mods.len() - 1
                        }
                    };
                    let m = &mut t.mods[i];
                    chosen = m.id;
                    if !m.routes.iter().any(|r| r.target == target) {
                        m.routes.push(Route { target, depth: 0.25 });
                    }
                    if m.id == fresh {
                        s.next_id += 1;
                    }
                });
                if chosen != 0 {
                    self.mod_sel = Some(chosen);
                    self.tab = Tab::Devices;
                    self.panel = true;
                    self.track = Some(track);
                    let what = timeline::target_name(&self.set, track, &what);
                    self.status =
                        format!("{what} moves by itself now. How fast and how far are under Motion, on the right");
                    return self.show_motion();
                }
            }
            Message::ModDepth(track, m, i, v) => self.gesture(|s| {
                if let Some(r) = s
                    .track_mut(track)
                    .and_then(|t| t.mods.iter_mut().find(|x| x.id == m))
                    .and_then(|x| x.routes.get_mut(i))
                {
                    r.depth = v;
                }
            }),
            Message::ModUnroute(track, m, i) => {
                let ids = self.mod_inst_ids(track, m, Some(i));
                self.edit(|s| {
                    if let Some(x) = s.track_mut(track).and_then(|t| t.mods.iter_mut().find(|x| x.id == m))
                        && i < x.routes.len()
                    {
                        x.routes.remove(i);
                    }
                });
                self.settle(track, ids);
            }
            Message::ModOn(track, m) => {
                let ids = self.mod_inst_ids(track, m, None);
                self.edit(|s| {
                    if let Some(x) = s.track_mut(track).and_then(|t| t.mods.iter_mut().find(|x| x.id == m)) {
                        x.on = !x.on;
                    }
                });
                self.settle(track, ids);
            }
            Message::ModRemove(track, m) => {
                let ids = self.mod_inst_ids(track, m, None);
                self.edit(|s| {
                    if let Some(t) = s.track_mut(track) {
                        t.mods.retain(|x| x.id != m);
                        t.automation.retain(|l| l.target != Target::Knob { knob: m });
                    }
                });
                self.settle(track, ids);
            }
            Message::ShowLane(id, label) => {
                let Some(t) = self.set.track(id) else { return Task::none() };
                let target = arrange::lane_targets(&self.set, t).into_iter().find(|(n, _)| *n == label).map(|(_, t)| t);
                if let Some(target) = target {
                    let list = self.shown.entry(id).or_default();
                    if !list.contains(&target) {
                        list.push(target);
                    }
                    if let Some(t) = self.set.track(id) {
                        self.status = format!(
                            "Click the {} line under {} to add a point, then drag it up or down",
                            label.to_lowercase(),
                            t.name
                        );
                    }
                    // (under the last track, it may be out of sight)
                    if self.track == Some(id) {
                        return self.show_track();
                    }
                }
            }
            Message::HideLane(id, target) => {
                if let Some(l) = self.shown.get_mut(&id) {
                    l.retain(|t| *t != target);
                }
            }
            Message::LaneOn(id, target) => self.edit(|s| {
                if let Some(t) = s.track_mut(id) {
                    let l = t.lane_mut(&target);
                    l.on = !l.on;
                }
            }),
            Message::ClearLane(id, target) => self.edit(|s| {
                if let Some(t) = s.track_mut(id) {
                    t.automation.retain(|l| l.target != target);
                }
            }),
            Message::AutoWrite => {
                let next = if self.auto_mode == AutoMode::Read { AutoMode::Touch } else { AutoMode::Read };
                return self.update(Message::AutoSet(next));
            }
            Message::AutoSet(to) => {
                self.auto_mode = to;
                self.latched.clear();
                self.status = match self.auto_mode {
                    AutoMode::Read => "Knob moves aren't recorded. What's already in the song still plays",
                    AutoMode::Touch => "Knob moves are recorded while you hold one",
                    AutoMode::Latch => "Knob moves are recorded from when you touch one until you stop",
                    AutoMode::Write => "All of this track's knobs are recorded as the song plays, moved or not",
                }
                .into();
            }
            Message::AddPoint { track, target, beat, value } => self.edit(|s| {
                if let Some(t) = s.track_mut(track) {
                    let l = t.lane_mut(&target);
                    l.points.push(Point { beat, value, bend: 0.0 });
                    l.sort();
                }
            }),
            Message::MovePoint { track, target, index, beat, value } => self.edit(|s| {
                if let Some(t) = s.track_mut(track) {
                    let l = t.lane_mut(&target);
                    if let Some(p) = l.points.get_mut(index) {
                        *p = Point { beat, value, ..*p };
                    }
                    l.sort();
                }
            }),
            Message::BendPoint { track, target, index, bend } => self.edit(|s| {
                if let Some(p) = s.track_mut(track).and_then(|t| t.lane_mut(&target).points.get_mut(index)) {
                    p.bend = bend;
                }
            }),
            Message::RemovePoint { track, target, index } => self.edit(|s| {
                if let Some(t) = s.track_mut(track) {
                    let l = t.lane_mut(&target);
                    if index < l.points.len() {
                        l.points.remove(index);
                    }
                }
            }),
            Message::Automate(track, target) => {
                let list = self.shown.entry(track).or_default();
                if !list.contains(&target) {
                    list.push(target.clone());
                }
                let _ = self.update(Message::SetView(View::Arrange));
                self.track = Some(track);
                let name = timeline::target_name(&self.set, track, &target);
                self.status =
                    format!("Click in the row under the track to draw a line: {name} follows it as the song plays");
                // under a track that's at the bottom, it'd be out of sight
                if let Some(y) = self.row_out_of_sight(|r| r.track == track && r.lane.as_ref() == Some(&target)) {
                    self.lanes_y = y;
                    return iced::widget::operation::scroll_to(
                        "lanes",
                        iced::widget::scrollable::AbsoluteOffset { x: 0.0, y },
                    );
                }
            }
            other => elsewhere(&other),
        }
        Task::none()
    }
}
