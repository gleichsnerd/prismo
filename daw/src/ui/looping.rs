// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! A clip going round and round while it's worked on, with the rest of the song or by itself. It
//! follows the clip that's open, however long that gets. The song's own loop, and who's heard, are put
//! by meanwhile: they come back after, and are what's saved and what Undo goes back to.

use iced::Task;

use super::{App, Message, View, tips};
use crate::audio::Command;
use crate::edit;
use crate::model::Set;
use crate::time;

/// What goes round, and what's to be put back when it's done.
pub struct Looping {
    clip: u64,
    /// The song's own loop.
    was: (f64, f64, bool),
    /// Only this much of the clip, in beats from where it starts.
    part: Option<(f64, f64)>,
    /// That was round the whole song (so it's to be, however long the song is by then).
    whole: bool,
    /// Only its track's heard: and who was solo before.
    alone: Option<Vec<(u64, bool)>>,
}

impl Looping {
    /// The song as it is without this.
    fn put_back(&self, s: &mut Set) {
        let end = if self.whole { s.length().max(self.was.1) } else { self.was.1 };
        (s.loop_start, s.loop_end, s.looping) = (self.was.0, end, self.was.2);
        if let Some(was) = &self.alone {
            // A track that's been made since was never solo.
            s.tracks.iter_mut().for_each(|t| t.solo = was.contains(&(t.id, true)));
        }
    }
}

impl App {
    /// The clip going round, if one is, and whether it's all that's heard.
    pub fn clip_loops(&self) -> Option<(u64, bool)> {
        self.looping.as_ref().map(|l| (l.clip, l.alone.is_some()))
    }

    /// Which part of a clip goes round, if it's not all of it: where that is in what it holds.
    pub(super) fn goes_round(&self, c: &crate::model::Clip) -> Option<(f64, f64)> {
        let (a, b) = self.looping.as_ref().filter(|l| l.clip == c.id)?.part?;
        let skip = c.looped.map_or(0.0, |l| l.from);
        Some((a + skip, b + skip))
    }

    /// The song as it's to be kept: not as it is while a clip goes round.
    pub(super) fn to_keep(&self, mut s: Set) -> Set {
        if let Some(l) = &self.looping {
            l.put_back(&mut s);
        }
        for t in &mut s.tracks {
            t.clips.retain(|c| !c.live);
        }
        s
    }

    /// The song as it'd be saved now.
    pub fn kept(&self) -> Set {
        self.to_keep(self.set.clone())
    }

    /// Whether a clip has a place in the song to go round. (In the grid, clips do anyway.)
    pub(super) fn can_loop(&self, clip: u64) -> bool {
        self.set.tracks.iter().any(|t| t.clips.iter().any(|c| c.id == clip))
    }

    /// What's picked in the open clip, if that's not all of it, for only that to go round: the bars
    /// some notes are in, or a stretch marked in a recording. In beats from where the clip starts.
    /// One note's always picked when it's been put in, and means nothing.
    pub(super) fn part_to_loop(&self) -> Option<(u64, (f64, f64))> {
        let (_, c) = self.open_clip().filter(|(_, c)| self.can_loop(c.id))?;
        let (a, b) = if c.audio.is_some() {
            self.marked_in(c).map(|(a, b)| (a - c.start, b - c.start))?
        } else if self.notes.len() > 1 {
            // In a clip that repeats, where they're first heard.
            let skip = c.looped.map_or(0.0, |l| l.from);
            let picked = || self.notes.iter().filter_map(|i| c.notes.get(*i));
            let first = picked().map(|n| n.start - skip).reduce(f64::min)?;
            let last = picked().map(|n| n.start + n.length - skip).reduce(f64::max)?;
            let (_, from, _) = time::bar_of(&self.set, c.start + first + 1e-6);
            let (_, to, long) = time::bar_of(&self.set, c.start + last - 1e-6);
            (from - c.start, to + long - c.start)
        } else {
            return None;
        };
        let once = c.looped.map_or(c.length, |l| l.end - l.from).min(c.length);
        let (a, b) = (a.max(0.0), b.min(once));
        (b - a >= 0.25 && b - a < once - 1e-6).then_some((c.id, (a, b)))
    }

    /// Start a clip going round, or stop.
    pub(super) fn loop_clip(&mut self) -> Task<Message> {
        if self.looping.is_some() {
            self.end_loop();
            self.status = "Your song's own loop is back".into();
            return Task::none();
        }
        // In the grid, a clip that's started goes round by itself.
        let chosen = self.open.or(self.selected.first().copied());
        if self.view == View::Clips {
            match chosen.filter(|c| self.set.slot(*c).is_some()) {
                Some(c) => self.grid_or_stop(c),
                None => self.status = "Choose a clip first, to have it go round".into(),
            }
            return Task::none();
        }
        let Some(clip) = chosen.filter(|c| self.can_loop(*c)) else {
            self.status = match self.view {
                View::Arrange => "Choose a clip first, to have it go round",
                _ => "Choose a clip in Arrange first",
            }
            .into();
            return Task::none();
        };
        let mut task = Task::none();
        if self.open != Some(clip) {
            task = self.update(Message::OpenClip(clip));
        }
        let part = self.part_to_loop().filter(|p| p.0 == clip).map(|p| p.1);
        self.begin_round(clip, part);
        task
    }

    /// Have only some of the open clip go round, from one beat of what it holds to another: it's
    /// started if it wasn't going, and moved there if it was.
    pub(super) fn loop_part(&mut self, from: f64, to: f64) {
        let Some((_, c)) = self.open_clip().filter(|(_, c)| self.can_loop(c.id)) else { return };
        let (clip, skip) = (c.id, c.looped.map_or(0.0, |l| l.from));
        let once = c.looped.map_or(c.length, |l| l.end - l.from).min(c.length);
        let (a, b) = ((from - skip).max(0.0), (to - skip).min(once));
        if b - a < 0.25 {
            return;
        }
        let part = (b - a < once - 1e-6).then_some((a, b));
        match &mut self.looping {
            Some(l) if l.clip == clip => {
                l.part = part;
                self.keep_looping();
                self.say_it_loops();
            }
            _ => self.begin_round(clip, part),
        }
    }

    fn begin_round(&mut self, clip: u64, part: Option<(f64, f64)>) {
        self.step_done();
        let s = &self.set;
        self.looping = Some(Looping {
            clip,
            part,
            was: (s.loop_start, s.loop_end, s.looping),
            whole: s.loop_start < 1e-6 && s.loop_end >= s.length() - 1e-6,
            alone: None,
        });
        self.keep_looping();
        if !self.playing {
            let _ = self.update(Message::Seek(self.set.loop_start));
            let _ = self.update(Message::TogglePlay);
        }
        self.say_it_loops();
    }

    fn say_it_loops(&mut self) {
        if self.playing {
            self.status =
                self.loops_unheard().unwrap_or_else(|| match self.looping.as_ref().is_some_and(|l| l.part.is_some()) {
                    true => "Only that part goes round while you change it. Space stops and starts it".into(),
                    false => "It goes round while you change it. Space stops and starts it".into(),
                });
        }
    }

    /// Why the clip that goes round can't be heard, and what to do about it.
    fn loops_unheard(&self) -> Option<String> {
        let (t, c) = self.set.clip(self.looping.as_ref()?.clip)?;
        if c.mute {
            return Some("It goes round, but it's muted. Press its \u{2026} and choose Unmute to hear it".into());
        }
        self.unheard(t).map(|why| format!("It goes round, but you won't hear it: {}", why))
    }

    /// Hear only the track of the clip that goes round, or the rest with it again.
    pub(super) fn loop_alone(&mut self) {
        let Some(l) = &mut self.looping else { return };
        match l.alone.take() {
            Some(was) => {
                self.set.tracks.iter_mut().for_each(|t| t.solo = was.contains(&(t.id, true)));
                self.sync();
                self.status = "The rest plays along again".into();
            }
            None => {
                l.alone = Some(self.set.tracks.iter().map(|t| (t.id, t.solo)).collect());
                self.keep_looping();
                if let Some(why) = self.loops_unheard() {
                    self.status = why;
                }
            }
        }
    }

    /// A place in the song has been chosen to play from: where that really is. Somewhere in the clip,
    /// it's that moment of what goes round; anywhere else, the clip's been left, and stops going round.
    pub(super) fn looped_from(&mut self, beat: f64) -> f64 {
        let Some(l) = self.looping.as_ref().filter(|_| !self.recording) else { return beat };
        let (from, to) = (self.set.loop_start, self.set.loop_end);
        let Some((_, c)) = self.set.clip(l.clip) else { return beat };
        let within = if l.part.is_some() { (from, to) } else { (c.start, c.start + c.length) };
        if (within.0 - 1e-6..within.1 - 1e-6).contains(&beat) {
            return from + (beat - from).max(0.0) % (to - from);
        }
        self.end_loop();
        self.status = format!("From here: the clip's stopped looping. {} loops it again", tips::keys("Shift+Space"));
        beat
    }

    /// The song's just been put back as it was, or on again: so its own loop, and who was solo, are that one's.
    pub(super) fn loop_was(&mut self) {
        let s = &self.set;
        if let Some(l) = &mut self.looping {
            l.was = (s.loop_start, s.loop_end, s.looping);
            l.whole = s.loop_start < 1e-6 && s.loop_end >= s.length() - 1e-6;
            if let Some(was) = &mut l.alone {
                *was = s.tracks.iter().map(|t| (t.id, t.solo)).collect();
            }
        }
    }

    /// The song's own loop, and who's heard, as they were.
    pub(super) fn end_loop(&mut self) {
        if let Some(l) = self.looping.take() {
            l.put_back(&mut self.set);
            self.sync();
        }
    }

    /// What goes round is the clip that's open, as long as it is now.
    pub(super) fn keep_looping(&mut self) {
        let Some(l) = &self.looping else { return };
        // While it's recorded into, it's that one, whatever's looked at meanwhile.
        let which = if self.recording { Some(l.clip) } else { self.open };
        let Some(open) = which.filter(|c| self.can_loop(*c)) else {
            return self.end_loop();
        };
        let (another, alone) = (open != l.clip, l.alone.is_some());
        let Some((t, c)) = self.set.clip(open) else { return };
        // Once round what repeats is enough.
        let once = c.looped.map_or(c.length, |l| l.end - l.from).min(c.length).max(0.25);
        // Only a part of it, if that's what was asked for, and it's there still.
        let part = l.part.filter(|p| !another && p.0 < c.length - 0.25);
        let (a, b) = part.map_or((0.0, once), |(a, b)| (a, b.min(c.length)));
        let (track, from, to) = (t.id, c.start + a, c.start + b);
        if let Some(l) = &mut self.looping {
            (l.clip, l.part) = (open, part);
        }
        if another && self.status.is_empty() {
            let name = self.set.clip(open).map(|(_, c)| c.name.clone()).unwrap_or_default();
            self.status = format!("{name} goes round now");
        }
        // This is asked all the time, so nothing's done unless something's changed.
        let around = (self.set.loop_start, self.set.loop_end, self.set.looping) == (from, to, true);
        let heard = if alone { edit::family(&self.set, track) } else { vec![] };
        let right = !alone || self.set.tracks.iter().all(|t| t.solo == heard.contains(&t.id));
        if !around || !right {
            (self.set.loop_start, self.set.loop_end, self.set.looping) = (from, to, true);
            if alone {
                self.set.tracks.iter_mut().for_each(|t| t.solo = heard.contains(&t.id));
            }
            self.sync();
        }
        // It's to be heard from its start, if where it's playing is somewhere else (a count-in comes
        // before it).
        let away = another || self.playhead < from - 0.01 || self.playhead > to + 0.5;
        if self.playing && away && !self.recording {
            self.playhead = from;
            self.send(Command::Seek(from));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Undo takes the song's own loop back too, while a clip goes round.
    #[test]
    fn undo_has_the_songs_loop() {
        let mut app = App::new(Set::demo(), None, false);
        let (track, clip) = (app.set.tracks[0].id, app.set.tracks[0].clips[0].id);
        (app.set.loop_start, app.set.loop_end) = (0.0, app.set.length());
        let before = app.kept();
        let _ = app.update(Message::OpenClip(clip));
        let _ = app.update(Message::LoopClip);
        let _ = app.update(Message::CreateClip { track, start: before.length() + 8.0 });
        let _ = app.update(Message::OpenClip(clip));
        assert!(app.clip_loops().is_some() && app.kept().loop_end > before.loop_end);
        let _ = app.update(Message::Undo);
        assert!(app.clip_loops().is_some());
        assert_eq!(app.kept().loop_end, before.loop_end);
        // And what's done after leaves it alone.
        let _ = app.update(Message::Split);
        assert_eq!(app.kept().loop_end, before.loop_end);
    }

    /// A clip that goes round in silence says why, with the rest and alone.
    #[test]
    fn silence_is_explained() {
        for (hush, says) in [
            ((|s: &mut Set| s.tracks[0].mute = true) as fn(&mut Set), "Pad is muted"),
            (|s| s.tracks[0].clips[0].mute = true, "it's muted. Press its"),
            (|s| s.tracks[0].volume = -60.0, "Pad is turned all the way down"),
            (|s| s.tracks[1].solo = true, "Only Bass is heard"),
        ] {
            let mut app = App::new(Set::demo(), None, false);
            hush(&mut app.set);
            app.playing = true;
            let _ = app.update(Message::OpenClip(app.set.tracks[0].clips[0].id));
            let _ = app.update(Message::LoopClip);
            assert!(app.status.contains(says), "{}", app.status);
            app.status.clear();
            let _ = app.update(Message::LoopAlone);
            // Alone, somebody else's solo is no matter.
            assert_eq!(app.status.contains(says), !says.starts_with("Only"), "{}", app.status);
        }
        let mut app = App::new(Set::demo(), None, false);
        app.set.tracks[0].mute = true;
        app.set.tracks[0].solo = true;
        assert_eq!(app.hushed().as_deref(), Some("Only Pad is on, and it's muted"));
        app.set.tracks[0].mute = false;
        assert_eq!(app.hushed().as_deref(), Some("Only Pad is heard"));
    }

    /// With some notes picked, only the bars they're in go round; and of a recording, what's marked.
    #[test]
    fn only_a_part_can_go_round() {
        let mut app = App::new(Set::demo(), None, false);
        let c = app.set.tracks[1].clips[0].clone();
        app.playing = true;
        let around = |a: &App| (a.set.loop_start - c.start, a.set.loop_end - c.start);
        let _ = app.update(Message::OpenClip(c.id));
        // The second bar, and some of the third.
        let at = |from: f64, to: f64| {
            let its = |n: &crate::model::Note| n.start >= from && n.start < to;
            c.notes.iter().enumerate().filter(|(_, n)| its(n)).map(|(i, _)| i).collect::<Vec<_>>()
        };
        app.notes = at(4.0, 10.0);
        assert!(app.notes.len() > 1);
        assert_eq!(app.part_to_loop(), Some((c.id, (4.0, 12.0))));
        let _ = app.update(Message::LoopClip);
        assert_eq!(around(&app), (4.0, 12.0), "{}", app.status);
        assert_eq!(app.playhead, c.start + 4.0);
        // It's that part still, whatever's picked while it goes round.
        app.notes = at(0.0, 4.0);
        let _ = app.update(Message::Tick);
        assert_eq!(around(&app), (4.0, 12.0));
        // Played from the rest of the clip, it's left.
        let _ = app.update(Message::Seek(c.start + 13.0));
        assert_eq!((app.clip_loops(), app.playhead), (None, c.start + 13.0));
        // One note, or all of them, is all of it.
        for picked in [vec![0], (0..c.notes.len()).collect()] {
            app.notes = picked;
            assert_eq!(app.part_to_loop(), None);
            let _ = app.update(Message::LoopClip);
            assert_eq!(around(&app), (0.0, c.length));
            let _ = app.update(Message::LoopClip);
        }
        // Another clip's all of that.
        app.notes = at(4.0, 8.0);
        let _ = app.update(Message::LoopClip);
        let other = app.set.tracks[0].clips[0].clone();
        let _ = app.update(Message::OpenClip(other.id));
        assert_eq!((app.set.loop_start, app.set.loop_end), (other.start, other.start + other.length));
        let _ = app.update(Message::LoopClip);
        // What's marked in a recording, just as it's marked.
        let _ = app.update(Message::AddTrack(crate::model::Kind::Audio, crate::model::Instrument::kit()));
        let sung = edit::lay_recording(&mut app.set, app.track.unwrap(), 7001, 40.0, 8.0, 0.0).unwrap();
        let _ = app.update(Message::OpenClip(sung));
        let _ = app.update(Message::MarkPart(Some((42.0, 45.5))));
        let _ = app.update(Message::LoopClip);
        assert_eq!((app.set.loop_start, app.set.loop_end), (42.0, 45.5));
    }

    /// Played while only a part goes round, it's put where it was played, there.
    #[test]
    fn layers_go_in_the_part() {
        use crate::audio::{Played, RecNote};
        let mut app = App::new(Set::demo(), None, false);
        let (t, c) = (app.set.tracks[2].id, app.set.tracks[2].clips[0].clone());
        let _ = app.update(Message::OpenClip(c.id));
        app.playing = true;
        let _ = app.update(Message::LoopBeats(4.0, 8.0));
        assert_eq!((app.set.loop_start, app.set.loop_end), (c.start + 4.0, c.start + 8.0));
        // Moved along, and to all of it, and back.
        let _ = app.update(Message::LoopBeats(8.0, 12.0));
        assert_eq!((app.set.loop_start, app.set.loop_end), (c.start + 8.0, c.start + 12.0));
        let _ = app.update(Message::LoopBeats(0.0, c.length));
        assert_eq!((app.set.loop_end, app.goes_round(&c)), (c.start + c.length, None));
        let _ = app.update(Message::LoopBeats(4.0, 8.0));
        app.set.track_mut(t).unwrap().arm = true;
        (app.recording, app.rec_from, app.playhead) = (true, Some(c.start + 4.0), c.start + 6.0);
        for (pass, at) in [(0, 5.0), (1, 6.5)] {
            for (beat, on) in [(at, true), (at + 0.25, false)] {
                let beat = c.start + beat;
                app.rec_notes.push(RecNote { beat, pass, key: 51, velocity: 0.8, on, what: Played::Note, who: 0 });
            }
        }
        let _ = app.update(Message::Tick);
        // It stays there till it's stopped.
        let _ = app.update(Message::LoopBeats(0.0, 4.0));
        assert_eq!(app.set.loop_start, c.start + 4.0);
        let _ = app.update(Message::Stop);
        let new =
            |a: &App| a.set.clip(c.id).unwrap().1.notes[c.notes.len()..].iter().map(|n| n.start).collect::<Vec<_>>();
        assert_eq!(new(&app), [5.0, 6.5], "{}", app.status);
        assert!(app.status.starts_with("Added 2 layers"), "{}", app.status);
    }

    /// Chosen in the grid, the same keys start a clip there and say so; with none chosen, that's said.
    #[test]
    fn in_the_grid_it_is_started() {
        let mut app = App::new(Set::demo(), None, false);
        let keys = |app: &mut App| drop(app.update(Message::Key("Shift+Space".into())));
        let _ = app.update(Message::SetView(View::Clips));
        keys(&mut app);
        assert_eq!(app.status, "Choose a clip first, to have it go round");
        let _ = app.update(Message::GridFromSong);
        let c = app.set.tracks[1].slots[0].clip.id;
        let _ = app.update(Message::OpenClip(c));
        app.playing = true;
        keys(&mut app);
        assert!(app.status.starts_with("It starts in time with the rest"), "{}", app.status);
        assert_eq!(app.clip_loops(), None, "and the song's own loop is as it was");
    }

    /// A track made while only one's heard isn't left solo, whether it's saved then or later.
    #[test]
    fn a_track_made_meanwhile_isnt_left_solo() {
        for stop in [Message::LoopAlone, Message::LoopClip] {
            let mut app = App::new(Set::demo(), None, false);
            let (t, c) = (app.set.tracks[0].id, app.set.tracks[0].clips[0].id);
            let _ = app.update(Message::OpenClip(c));
            let _ = app.update(Message::LoopClip);
            let _ = app.update(Message::LoopAlone);
            let _ = app.update(Message::DuplicateTrack(t));
            let copy = app.set.tracks.iter().find(|x| x.id != t && x.name.starts_with("Pad")).unwrap().clips[0].id;
            let _ = app.update(Message::OpenClip(copy));
            assert_eq!(app.set.tracks.iter().filter(|t| t.solo).count(), 1);
            assert!(app.kept().tracks.iter().all(|t| !t.solo));
            let _ = app.update(stop);
            assert!(app.set.tracks.iter().all(|t| !t.solo));
        }
    }
}
