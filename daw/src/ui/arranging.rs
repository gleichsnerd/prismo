// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The timeline: where things go, and keeping them in sight.

use super::*;

/// Where in a bar something began.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Began {
    Bar,
    Beat,
    Anywhere,
}

/// The box a part of the song's named in.
pub(super) fn part_box(i: usize) -> iced::widget::Id {
    iced::widget::Id::from(format!("part-{i}"))
}

impl App {
    /// Have an opened song in sight, where it starts: it may be far along the timeline, or only
    /// in the grid. Play starts there, too.
    pub(super) fn show_start(&mut self) {
        self.scroll = 0.0;
        self.track = self.track.or(self.set.tracks.first().map(|t| t.id));
        let _ = self.update(Message::Seek(0.0));
        let first = self.set.tracks.iter().flat_map(|t| &t.clips).map(|c| c.start).reduce(f64::min);
        let Some(first) = first else {
            let grid = self.set.tracks.iter().any(|t| !t.slots.is_empty());
            let _ = self.update(Message::SetView(if grid { View::Clips } else { View::Arrange }));
            return;
        };
        let _ = self.update(Message::SetView(View::Arrange));
        let wide = ((self.size.0 - arrange::HEADER) / self.zoom) as f64;
        if first > wide * 0.8 {
            let bar = self.set.beats_per_bar.max(1) as f64;
            let _ = self.update(Message::Seek((first / bar).floor() * bar));
            self.scroll = (self.playhead - bar).max(0.0);
        }
    }

    pub(super) fn rows(&self) -> Vec<timeline::Row> {
        timeline::rows(&self.set, &self.shown)
    }

    /// Write an automation point where the playhead is, if writing automation while playing.
    pub(super) fn write_auto(&mut self, track: u64, target: Target, value: f32) {
        if self.learn_armed {
            let name = timeline::target_name(&self.set, track, &target);
            self.status = format!("{name}: now move the knob on your controller that's to turn it");
            self.learn = Some((track, target.clone()));
        }
        if !(self.auto_mode != AutoMode::Read && self.playing) {
            // It'd go back to its line as soon as the song played, and nobody'd know why.
            let drawn = |t: &crate::model::Track| {
                t.automation.iter().any(|l| l.target == target && l.on && !l.points.is_empty())
            };
            if self.set.track(track).is_some_and(drawn) {
                let name = timeline::target_name(&self.set, track, &target);
                let place = if self.view == View::Arrange { "" } else { " in Arrange" };
                self.status = format!(
                    "{name} follows its line when the song plays. To set it by hand, press On beside the line{place}"
                );
                let list = self.shown.entry(track).or_default();
                if !list.contains(&target) {
                    list.push(target);
                }
            }
            return;
        }
        if self.auto_mode == AutoMode::Latch {
            match self.latched.iter_mut().find(|(t, g, _)| *t == track && *g == target) {
                Some(l) => l.2 = value,
                None => self.latched.push((track, target.clone(), value)),
            }
        }
        self.put_point(track, target, value);
    }

    /// Every line there is that something follows.
    pub(super) fn drawn_lanes(&self) -> Vec<(u64, crate::model::Lane)> {
        let lanes = |t: &crate::model::Track| t.automation.iter().map(|l| (t.id, l.clone())).collect::<Vec<_>>();
        self.set.all_tracks().flat_map(lanes).filter(|(_, l)| !l.points.is_empty()).collect()
    }

    /// Open up the lines that weren't there before, or were different, so that what's been written can be seen.
    pub(super) fn show_drawn(&mut self, before: &[(u64, crate::model::Lane)]) {
        for (track, lane) in self.drawn_lanes() {
            if before.iter().any(|(t, l)| *t == track && l.target == lane.target && l.points == lane.points) {
                continue;
            }
            let list = self.shown.entry(track).or_default();
            if !list.contains(&lane.target) {
                list.push(lane.target);
            }
        }
    }

    pub(super) fn put_point(&mut self, track: u64, target: Target, value: f32) {
        let at = self.playhead;
        if let Some(t) = self.set.track_mut(track) {
            let lane = t.lane_mut(&target);
            // Keep the lane thin: one point per sixteenth while writing.
            lane.points.retain(|p| (p.beat - at).abs() >= 0.125);
            lane.points.push(Point { beat: at, value, bend: 0.0 });
            lane.sort();
        }
        let list = self.shown.entry(track).or_default();
        if !list.contains(&target) {
            list.push(target);
        }
    }

    pub(crate) fn has_copied(&self) -> bool {
        !self.clipboard.is_empty()
    }

    /// Where something ready-made goes: at the playhead; but while a loop goes round, where that happens to be
    /// means nothing, and it's for the loop, from its start.
    pub(super) fn put_at(&self) -> f64 {
        let (a, b) = (self.set.loop_start, self.set.loop_end);
        let round = self.playing && self.set.looping && (a..b).contains(&self.playhead);
        if round { a } else { self.playhead.max(0.0) }
    }

    /// How many beats the bar has that something would be put in now.
    pub fn bar_here(&self) -> f64 {
        time::bar_of(&self.set, self.put_at() + 1e-6).2
    }

    pub fn pattern_home(&self, part: crate::patterns::Part) -> Option<u64> {
        use crate::patterns::Part;
        let bar = time::bar_of(&self.set, self.put_at()).1;
        let busy = |t: &crate::model::Track| t.clips.iter().any(|c| c.start + c.length > bar + 1e-6);
        let suits = |t: &&crate::model::Track, chosen: bool| {
            let label = t.instrument.label();
            let (kit, bass) = (matches!(t.instrument, Instrument::Kit { .. }), label.starts_with("Bass"));
            t.kind == Kind::Instrument
                && match part {
                    Part::Drums => kit,
                    Part::Bass => bass,
                    // A tune over the chords wants a track of its own, unless one's been chosen.
                    Part::Chords | Part::Melody => {
                        let other = if part == Part::Chords { Part::Melody } else { Part::Chords };
                        let taken = t.name.starts_with(other.name());
                        !kit && !bass && !taken && (chosen && !busy(t) || t.name.starts_with(part.name()))
                    }
                }
        };
        let chosen = self.track.and_then(|t| self.set.track(t)).filter(|t| suits(t, true));
        // One with nothing on it yet is waiting for something, before there's need of another.
        let empty = |t: &&crate::model::Track| {
            let (kit, bass) =
                (matches!(t.instrument, Instrument::Kit { .. }), t.instrument.label().starts_with("Bass"));
            matches!(part, Part::Chords | Part::Melody)
                && t.kind == Kind::Instrument
                && !kit
                && !bass
                && Part::ALL.iter().all(|p| *p == part || !t.name.starts_with(p.name()))
                && t.clips.is_empty()
                && t.slots.is_empty()
                && t.hears.is_none()
        };
        let named = || self.set.tracks.iter().find(|t| suits(t, false));
        chosen.or_else(named).or_else(|| self.set.tracks.iter().find(empty)).map(|t| t.id)
    }

    /// Say what's been copied, and what to do with it.
    pub(super) fn copied(&mut self, n: usize, what: &str, cut: bool) {
        // Notes go in the clip that's open, wherever the playhead is.
        let outside = |c: &Clip| !(0.0..c.length).contains(&(self.playhead - c.start));
        let back = cut && what == "note" && self.open_clip().is_some_and(|(_, c)| outside(c));
        let to = if back { "back" } else { "at the playhead" };
        let (what, them) = if n == 1 { (format!("the {what}"), "it") } else { (format!("{n} {what}s"), "them") };
        self.status =
            format!("{} {what}. {} puts {them} {to}", if cut { "Cut" } else { "Copied" }, tips::keys("Cmd+V"));
    }

    /// Has a part of the song ready to be named.
    pub(super) fn name_part(&mut self, i: usize) -> Task<Message> {
        (self.tab, self.panel) = (Tab::Song, true);
        let called = self.set.markers.get(i).map(|m| m.name.as_str()).unwrap_or_default();
        self.status = format!("{called} starts here. Type what to call it, such as Verse");
        Task::batch([iced::widget::operation::focus(part_box(i)), iced::widget::operation::select_all(part_box(i))])
    }

    /// How far along (or down) a screen that's just been gone to has to be, for the track that's chosen
    /// to be in sight: what's in the panel below is about that one.
    pub fn chosen_at(&self) -> Option<f32> {
        let id = self.track?;
        let (left, wide, room) = match self.view {
            View::Mixer => {
                let i = self.set.tracks.iter().position(|t| t.id == id)?;
                let each = mixer::STRIP + 2.0;
                (i as f32 * each, mixer::STRIP, self.size.0 - each - 22.0)
            }
            View::Clips => {
                let i = clips::columns(&self.set).iter().position(|t| t.id == id)?;
                (clips::SCENES + i as f32 * clips::COL, clips::COL, self.size.0)
            }
            View::Arrange => return Some(self.track_out_of_sight().unwrap_or(self.lanes_y)),
            _ => return None,
        };
        Some((left + wide - room).max(0.0))
    }

    pub(super) fn show_chosen(&self) -> Task<Message> {
        use iced::widget::{operation::scroll_to, scrollable::AbsoluteOffset};
        match (self.view, self.chosen_at()) {
            (View::Mixer, Some(x)) => scroll_to("strips", AbsoluteOffset { x, y: 0.0 }),
            (View::Clips, Some(x)) => scroll_to("squares", AbsoluteOffset { x, y: 0.0 }),
            (View::Arrange, Some(y)) => scroll_to("lanes", AbsoluteOffset { x: 0.0, y }),
            _ => Task::none(),
        }
    }

    /// Scrolls the tracks so the chosen one's in sight.
    pub(super) fn show_track(&self) -> Task<Message> {
        self.track_out_of_sight().map_or(Task::none(), |y| {
            iced::widget::operation::scroll_to("lanes", iced::widget::scrollable::AbsoluteOffset { x: 0.0, y })
        })
    }

    /// Where the tracks are to be scrolled to for the chosen one to be seen, if it can't be.
    pub(super) fn track_out_of_sight(&self) -> Option<f32> {
        let rows = self.rows();
        let mut of = rows.iter().filter(|r| Some(r.track) == self.track);
        let first = of.next()?;
        // With the lines under it, if there's room for them all.
        let tall = self.lanes_h().max(first.h);
        let end = of.map(|r| r.y + r.h).filter(|end| end - first.y <= tall).fold(first.y + first.h, f32::max);
        if first.y < self.lanes_y { Some(first.y) } else { (end > self.lanes_y + tall).then_some(end - tall) }
    }

    /// And for any row.
    pub(super) fn row_out_of_sight(&self, which: impl Fn(&timeline::Row) -> bool) -> Option<f32> {
        let rows = self.rows();
        let r = rows.iter().find(|r| which(r))?;
        let tall = self.lanes_h().max(r.h);
        if r.y < self.lanes_y { Some(r.y) } else { (r.y + r.h > self.lanes_y + tall).then_some(r.y + r.h - tall) }
    }

    /// How much of the window the tracks have, down.
    pub(super) fn lanes_h(&self) -> f32 {
        let above = 46.0 + timeline::RULER + if self.steps.is_some() { guide::STRIP_H } else { 0.0 };
        let below = 30.0 + if self.panel { self.panel_h() } else { 0.0 };
        self.size.1 - above - below
    }

    /// The playhead, meters, recordings and analyzers, every frame.
    /// A control's value as set (not as automation plays it).
    pub(super) fn static_value(&self, track: u64, target: &Target) -> Option<f32> {
        let t = self.set.track(track)?;
        match target {
            Target::Volume => Some(t.volume),
            Target::Pan => Some(t.pan),
            Target::Send { to } => t.sends.iter().find(|s| s.to == *to).map(|s| s.level),
            Target::Device { device, param } => t.devices.iter().find(|d| d.id == *device)?.params.get(*param).copied(),
            Target::Instrument { id } => {
                let i = crate::params::index_of(&t.instrument, id)?;
                Some(t.instrument.at(id, crate::params::instrument(&t.instrument)[i].def))
            }
            Target::Knob { knob } => t.mods.iter().find(|m| m.id == *knob)?.turned(),
        }
    }

    /// Scrolls the timeline to the playhead, if it's been put out of sight.
    pub(super) fn follow_playhead(&mut self) {
        let wide = ((self.size.0 - arrange::HEADER) / self.zoom) as f64;
        if self.playhead < self.scroll || self.playhead > self.scroll + wide {
            self.scroll = (self.playhead - wide * 0.1).max(0.0);
        }
    }

    /// Two clips in one place look like one, and both play: it's said, if that's what's come of it.
    /// A clip's end has been moved from where it was: if there's now a part with nothing in it, say how
    /// to fill it.
    pub(super) fn was_stretched(&mut self, clip: u64, was: f64) {
        let before = self.stretched.take().filter(|x| x.0 == clip && (x.2 - was).abs() < 1e-6);
        let once = before.map_or(was, |x| x.1);
        let Some((_, c)) = self.set.clip(clip) else { return };
        // A recording may have more of itself to show, if it had been made shorter.
        let ends = c.audio.as_ref().filter(|p| !p.reverse).and_then(|p| {
            let sound = self.pool.sounds.get(&p.sound)?;
            Some(crate::stretch::content_of(&self.set, c, p, sound.frames as f64 / self.pool.rate.max(1.0)))
        });
        let once = ends.map_or(once, |e| once.max((e - 0.05).ceil()));
        let bare = ends.is_some()
            || !c.notes.is_empty() && c.audio.is_none() && !c.notes.iter().any(|n| n.start > once - 1e-6);
        if c.looped.is_none() && bare && c.length > once + 1e-6 {
            self.stretched = Some((clip, once, c.length));
            self.status =
                format!("The new part's empty. Repeat ({}) fills it with more of the same", tips::keys("Shift+L"));
        }
    }

    /// Go no further along the timeline than it takes to see the chosen clips, with some of what's
    /// around them. (While it plays, it's the playhead that's followed.)
    pub(super) fn see_chosen(&mut self) {
        let all = self.selected.iter().filter_map(|c| self.set.clip(*c)).map(|(_, c)| (c.start, c.start + c.length));
        let Some((from, to)) = all.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1))) else { return };
        if self.playing || self.view != View::Arrange {
            return;
        }
        let wide = ((self.size.0 - arrange::HEADER) / self.zoom) as f64;
        if from < self.scroll || to > self.scroll + wide * 0.95 {
            // One that's longer than there's room for is seen from its start.
            self.scroll = (to - wide * 0.8).min(from - wide * 0.05).max(0.0);
        }
    }

    /// Where what's copied is to be pasted: at the playhead, but as much in step with the song as it was.
    /// What began a bar begins one again, and what was on the beat's on one.
    pub(super) fn in_step(&self, onto: &[u64]) -> f64 {
        let at = self.playhead;
        let clips = || onto.iter().filter_map(|t| self.set.track(*t)).flat_map(|t| &t.clips);
        let (from, long) = match self.copied_from {
            Began::Anywhere => return at,
            Began::Beat => ((at + 1e-5).floor(), 1.0),
            Began::Bar => {
                let (_, from, long) = crate::time::bar_of(&self.set, at + 1e-5);
                (from, long)
            }
        };
        // Where another leaves off, it carries on from that.
        if at - from < 1e-4 || clips().any(|c| (c.start + c.length - at).abs() < 1e-4) {
            return at;
        }
        // One that's still going at the start of the bar would be under it.
        let under = |b: f64| clips().any(|c| c.start < b + 1e-6 && c.start + c.length > b + 1e-6);
        if under(from) && !under(at) { from + long } else { from }
    }

    /// The bar a track would come in at, if it came in later: the playhead's, where that's part-way through
    /// it, or else a bar after it comes in now. `None` if there'd be nothing left of it.
    pub fn next_entrance(&self, track: u64) -> Option<(u32, f64)> {
        let (begins, ends) = self.set.track(track)?.span()?;
        let (_, first, long) = crate::time::bar_of(&self.set, begins + 1e-5);
        self.bar_inside(begins, ends, first + long)
    }

    /// The same for where it would end, if it ended sooner: a bar before it does now.
    pub fn next_exit(&self, track: u64) -> Option<(u32, f64)> {
        let (begins, ends) = self.set.track(track)?.span()?;
        let (_, last, _) = crate::time::bar_of(&self.set, ends - 1e-5);
        self.bar_inside(begins, ends, last)
    }

    /// The bar the playhead's in, if that begins between these beats, or else the one at `usual`.
    fn bar_inside(&self, begins: f64, ends: f64, usual: f64) -> Option<(u32, f64)> {
        let inside = |b: f64| b > begins + 1e-5 && b < ends - 1e-5;
        let (_, here, _) = crate::time::bar_of(&self.set, self.playhead.max(0.0) + 1e-5);
        let beat = if inside(here) { here } else { usual };
        inside(beat).then(|| (crate::time::bar_of(&self.set, beat + 1e-5).0 + 1, beat))
    }

    pub(super) fn say_if_stacked(&mut self) {
        let on_another = self.selected.iter().any(|id| {
            self.set.clip(*id).is_some_and(|(t, c)| {
                let over = |x: &Clip| x.start < c.start + c.length - 1e-6 && c.start < x.start + x.length - 1e-6;
                t.clips.iter().any(|x| !self.selected.contains(&x.id) && over(x))
            })
        });
        if on_another {
            self.status =
                format!("It's on top of another clip, and both play. Undo ({}) puts it back", tips::keys("Cmd+Z"));
        }
    }
}
