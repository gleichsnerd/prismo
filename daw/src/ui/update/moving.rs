// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Controls that move by themselves: lines drawn along the song, motion, and knobs of one's own.

use super::super::*;
use super::elsewhere;

const FULL: &str = "This track has all the moving parts it can. Remove one under Motion first";

impl App {
    pub(super) fn moving_message(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::AddMod(track, env) => {
                return self.update(Message::AddModOf(track, if env { "Envelope" } else { "LFO" }.into()));
            }
            Message::AddModOf(track, kind) => return self.add_modulator(track, kind),
            Message::ModSelect(m) => self.mod_sel = Some(m),
            Message::LaneShape(track, target, i) => self.apply_lane_shape(track, target, i),
            Message::Learn => self.toggle_learning(),
            Message::RemoveMapping(i) => self.remove_mapping(i),
            Message::ModFollow(track, m, name) => self.set_mod_source(track, m, name),
            Message::ModStep(track, m, i, v) => self.set_mod_step(track, m, i, v),
            Message::ModStepCount(track, m, by) => self.set_mod_step_count(track, m, by),
            Message::ModExpr(track, m, text) => self.set_mod_expression(track, m, text),

            Message::ModSet(track, modulator, field, value) => self.set_mod_field(track, modulator, field, value),
            Message::ModWave(track, m, w) => self.set_mod_wave(track, m, w),
            Message::ModName(track, m, name) => self.rename_modulator(track, m, name),
            Message::KnobRoute(track, knob, target) => return self.route_knob(track, knob, target),
            Message::ModRoute(track, target) => return self.route_modulator(track, target),
            Message::ModDepth(track, m, i, v) => self.set_mod_depth(track, m, i, v),
            Message::ModUnroute(track, m, i) => self.unroute_modulator(track, m, i),
            Message::ModOn(track, m) => self.toggle_modulator(track, m),
            Message::ModRemove(track, m) => self.remove_modulator(track, m),
            Message::ShowLane(id, label) => return self.show_lane(id, label),
            Message::HideLane(id, target) => self.hide_lane(id, target),
            Message::LaneOn(id, target) => self.toggle_lane(id, target),
            Message::ClearLane(id, target) => self.clear_lane(id, target),
            Message::AutoWrite => {
                let next = if self.auto_mode == AutoMode::Read { AutoMode::Touch } else { AutoMode::Read };
                return self.update(Message::AutoSet(next));
            }
            Message::AutoSet(to) => self.set_automation_mode(to),
            Message::AddPoint { track, target, beat, value } => self.add_point(track, target, beat, value),
            Message::MovePoint { track, target, index, beat, value } => {
                self.move_point(track, target, index, beat, value)
            }
            Message::BendPoint { track, target, index, bend } => self.bend_point(track, target, index, bend),
            Message::RemovePoint { track, target, index } => self.remove_point(track, target, index),
            Message::Automate(track, target) => return self.show_automation_for(track, target),
            other => elsewhere(&other),
        }
        Task::none()
    }

    fn add_modulator(&mut self, track: u64, kind: String) -> Task<Message> {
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
        self.status = FULL.into();

        Task::none()
    }

    fn apply_lane_shape(&mut self, track: u64, target: Target, i: usize) {
        let Some(&(_, wave, beats)) = arrange::SHAPES.get(i) else { return };
        let Some((_, range, base)) = self.set.track(track).and_then(|t| plan::range_of(t, &target)) else {
            return;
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
            // A saw rises; just after its wrap it starts low again.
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
            // Steps hold: a point at the end of each step too.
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

    fn toggle_learning(&mut self) {
        self.learn_armed = !self.learn_armed;
        self.learn = None;
        self.status = if self.learn_armed {
            "Turn a knob here on the screen, then the one on your controller that's to turn it".into()
        } else {
            "Nothing's being tied together any more".into()
        };
    }

    fn remove_mapping(&mut self, i: usize) {
        self.edit(|s| {
            if i < s.mappings.len() {
                s.mappings.remove(i);
            }
        });
    }

    fn set_mod_source(&mut self, track: u64, m: u64, name: String) {
        let src = self.set.tracks.iter().find(|t| t.name == name && t.id != track).map(|t| t.id);
        self.edit(|s| {
            if let Some(x) = s.track_mut(track).and_then(|t| t.mods.iter_mut().find(|x| x.id == m))
                && let Source::Follower { track, .. } = &mut x.source
            {
                *track = src;
            }
        });
    }

    fn set_mod_step(&mut self, track: u64, m: u64, i: usize, v: f32) {
        self.gesture(|s| {
            if let Some(x) = s.track_mut(track).and_then(|t| t.mods.iter_mut().find(|x| x.id == m))
                && let Source::Steps { values, .. } = &mut x.source
                && let Some(st) = values.get_mut(i)
            {
                *st = v;
            }
        });
    }

    fn set_mod_step_count(&mut self, track: u64, m: u64, by: i32) {
        self.edit(|s| {
            if let Some(x) = s.track_mut(track).and_then(|t| t.mods.iter_mut().find(|x| x.id == m))
                && let Source::Steps { values, .. } = &mut x.source
            {
                let n = (values.len() as i32 + by).clamp(1, 32) as usize;
                values.resize(n, 0.0);
            }
        });
    }

    fn set_mod_expression(&mut self, track: u64, m: u64, text: String) {
        let table = wish::Runtime::new().table(&text, 256);
        if let Err(e) = &table {
            self.status = e.to_string();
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

    fn set_mod_wave(&mut self, track: u64, m: u64, w: crate::model::Wave) {
        self.edit(|s| {
            if let Some(x) = s.track_mut(track).and_then(|t| t.mods.iter_mut().find(|x| x.id == m))
                && let Source::Lfo { wave, .. } = &mut x.source
            {
                *wave = w;
            }
        });
    }

    fn rename_modulator(&mut self, track: u64, m: u64, name: String) {
        self.gesture(|s| {
            if let Some(x) = s.track_mut(track).and_then(|t| t.mods.iter_mut().find(|x| x.id == m)) {
                x.name = name;
            }
        });
    }

    fn route_knob(&mut self, track: u64, knob: Option<u64>, target: Target) -> Task<Message> {
        let Some(t) = self.set.track(track) else { return Task::none() };
        // Whichever way there's more room to turn it.
        let (_, range, now) = match plan::range_of(t, &target) {
            Some(x) => x,
            None => return Task::none(),
        };
        let up = range.place(now) <= 0.5;
        let known = knob.is_some();
        if !known && t.mods.len() >= crate::audio::MAX_MODS {
            self.status = FULL.into();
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

        Task::none()
    }

    fn route_modulator(&mut self, track: u64, target: Target) -> Task<Message> {
        // A knob of one's own moves nothing by itself: it's chosen another way.
        let moves = |m: &Modulator| m.turned().is_none();
        let full = |t: &crate::model::Track| t.mods.len() >= crate::audio::MAX_MODS && !t.mods.iter().any(moves);
        if self.set.track(track).is_some_and(full) {
            self.status = FULL.into();
            return Task::none();
        }
        let what = target.clone();
        let sel = self.mod_sel;
        let mut chosen = 0;
        self.edit(|s| {
            let fresh = s.next_id;
            let Some(t) = s.track_mut(track) else { return };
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
            self.status = format!("{what} moves by itself now. How fast and how far are under Motion, on the right");
            return self.show_motion();
        }

        Task::none()
    }

    fn set_mod_depth(&mut self, track: u64, m: u64, i: usize, v: f32) {
        self.gesture(|s| {
            if let Some(r) =
                s.track_mut(track).and_then(|t| t.mods.iter_mut().find(|x| x.id == m)).and_then(|x| x.routes.get_mut(i))
            {
                r.depth = v;
            }
        });
    }

    /// `field`: which of its settings, as the page numbers them.
    fn set_mod_field(&mut self, track: u64, modulator: u64, field: usize, value: f32) {
        const KNOB: usize = 7;
        self.gesture(|s| {
            let Some(m) = s.track_mut(track).and_then(|t| t.mods.iter_mut().find(|x| x.id == modulator)) else {
                return;
            };
            match (&mut m.source, field) {
                (source, KNOB) => *source = Source::Knob { value },
                (Source::Lfo { beats, .. } | Source::Steps { beats, .. } | Source::Wish { beats, .. }, 0) => {
                    *beats = value
                }
                (Source::Lfo { phase, .. }, 1) => *phase = value,
                (Source::Envelope { attack, .. } | Source::Follower { attack, .. }, 2) => *attack = value,
                (Source::Envelope { decay, .. }, 3) => *decay = value,
                (Source::Envelope { sustain, .. }, 4) => *sustain = value,
                (Source::Envelope { release, .. } | Source::Follower { release, .. }, 5) => *release = value,
                (Source::Follower { gain, .. }, 6) => *gain = value,
                _ => {}
            }
        });
        if field == KNOB {
            self.write_auto(track, Target::Knob { knob: modulator }, value);
        }
    }

    fn unroute_modulator(&mut self, track: u64, m: u64, i: usize) {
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

    fn toggle_modulator(&mut self, track: u64, m: u64) {
        let ids = self.mod_inst_ids(track, m, None);
        self.edit(|s| {
            if let Some(x) = s.track_mut(track).and_then(|t| t.mods.iter_mut().find(|x| x.id == m)) {
                x.on = !x.on;
            }
        });
        self.settle(track, ids);
    }

    fn remove_modulator(&mut self, track: u64, m: u64) {
        let ids = self.mod_inst_ids(track, m, None);
        self.edit(|s| {
            if let Some(t) = s.track_mut(track) {
                t.mods.retain(|x| x.id != m);
                t.automation.retain(|l| l.target != Target::Knob { knob: m });
            }
        });
        self.settle(track, ids);
    }

    fn show_lane(&mut self, id: u64, label: String) -> Task<Message> {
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
            // Under the last track, it may be out of sight.
            if self.track == Some(id) {
                return self.show_track();
            }
        }

        Task::none()
    }

    fn hide_lane(&mut self, id: u64, target: Target) {
        if let Some(l) = self.shown.get_mut(&id) {
            l.retain(|t| *t != target);
        }
    }

    fn toggle_lane(&mut self, id: u64, target: Target) {
        self.edit(|s| {
            if let Some(t) = s.track_mut(id) {
                let l = t.lane_mut(&target);
                l.on = !l.on;
            }
        });
    }

    fn clear_lane(&mut self, id: u64, target: Target) {
        self.edit(|s| {
            if let Some(t) = s.track_mut(id) {
                t.automation.retain(|l| l.target != target);
            }
        });
    }

    fn set_automation_mode(&mut self, to: AutoMode) {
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

    fn add_point(&mut self, track: u64, target: Target, beat: f64, value: f32) {
        self.edit(|s| {
            if let Some(t) = s.track_mut(track) {
                let l = t.lane_mut(&target);
                l.points.push(Point { beat, value, bend: 0.0 });
                l.sort();
            }
        });
    }

    fn move_point(&mut self, track: u64, target: Target, index: usize, beat: f64, value: f32) {
        self.edit(|s| {
            if let Some(t) = s.track_mut(track) {
                let l = t.lane_mut(&target);
                if let Some(p) = l.points.get_mut(index) {
                    *p = Point { beat, value, ..*p };
                }
                l.sort();
            }
        });
    }

    fn bend_point(&mut self, track: u64, target: Target, index: usize, bend: f32) {
        self.edit(|s| {
            if let Some(p) = s.track_mut(track).and_then(|t| t.lane_mut(&target).points.get_mut(index)) {
                p.bend = bend;
            }
        });
    }

    fn remove_point(&mut self, track: u64, target: Target, index: usize) {
        self.edit(|s| {
            if let Some(t) = s.track_mut(track) {
                let l = t.lane_mut(&target);
                if index < l.points.len() {
                    l.points.remove(index);
                }
            }
        });
    }

    fn show_automation_for(&mut self, track: u64, target: Target) -> Task<Message> {
        let list = self.shown.entry(track).or_default();
        if !list.contains(&target) {
            list.push(target.clone());
        }
        let _ = self.update(Message::SetView(View::Arrange));
        self.track = Some(track);
        let name = timeline::target_name(&self.set, track, &target);
        self.status = format!("Click in the row under the track to draw a line: {name} follows it as the song plays");
        // Under a track that's at the bottom, it'd be out of sight.
        if let Some(y) = self.row_out_of_sight(|r| r.track == track && r.lane.as_ref() == Some(&target)) {
            self.lanes_y = y;
            return iced::widget::operation::scroll_to("lanes", iced::widget::scrollable::AbsoluteOffset { x: 0.0, y });
        }

        Task::none()
    }
}
