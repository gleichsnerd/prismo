// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! A clip going round and round while it's worked on, with the rest of the song or by itself. It
//! follows the clip that's open, however long that gets. The song's own loop, and who's heard, are put
//! by meanwhile: they come back after, and are what's saved and what Undo goes back to.

use iced::Task;

use super::{App, Message, tips};
use crate::audio::Command;
use crate::edit;
use crate::model::Set;

/// What goes round, and what's to be put back when it's done.
pub struct Looping {
    clip: u64,
    /// the song's own loop
    was: (f64, f64, bool),
    /// that was round the whole song (so it's to be, however long the song is by then)
    whole: bool,
    /// only its track's heard: and who was solo before
    alone: Option<Vec<(u64, bool)>>,
}

impl Looping {
    /// The song as it is without this.
    fn put_back(&self, s: &mut Set) {
        let end = if self.whole { s.length().max(self.was.1) } else { self.was.1 };
        (s.loop_start, s.loop_end, s.looping) = (self.was.0, end, self.was.2);
        if let Some(was) = &self.alone {
            // (a track that's been made since was never solo)
            s.tracks.iter_mut().for_each(|t| t.solo = was.contains(&(t.id, true)));
        }
    }
}

impl App {
    /// The clip going round, if one is, and whether it's all that's heard.
    pub fn clip_loops(&self) -> Option<(u64, bool)> {
        self.looping.as_ref().map(|l| (l.clip, l.alone.is_some()))
    }

    /// The song as it's to be kept: not as it is while a clip goes round.
    pub(super) fn to_keep(&self, mut s: Set) -> Set {
        if let Some(l) = &self.looping {
            l.put_back(&mut s);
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

    /// Start a clip going round, or stop.
    pub(super) fn loop_clip(&mut self) -> Task<Message> {
        if self.looping.is_some() {
            self.end_loop();
            self.status = "Your song's own loop is back".into();
            return Task::none();
        }
        let Some(clip) = self.open.or(self.selected.first().copied()).filter(|c| self.can_loop(*c)) else {
            self.status = "Choose a clip in Arrange first".into();
            return Task::none();
        };
        let mut task = Task::none();
        if self.open != Some(clip) {
            task = self.update(Message::OpenClip(clip));
        }
        self.step_done();
        let s = &self.set;
        self.looping = Some(Looping {
            clip,
            was: (s.loop_start, s.loop_end, s.looping),
            whole: s.loop_start < 1e-6 && s.loop_end >= s.length() - 1e-6,
            alone: None,
        });
        self.keep_looping();
        if !self.playing {
            let _ = self.update(Message::Seek(self.set.loop_start));
            let _ = self.update(Message::TogglePlay);
        }
        if self.playing {
            self.status = self
                .loops_unheard()
                .unwrap_or_else(|| "It goes round while you change it. Space stops and starts it".into());
        }
        task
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
        if (c.start - 1e-6..c.start + c.length - 1e-6).contains(&beat) {
            return from + (beat - from).max(0.0) % (to - from);
        }
        self.end_loop();
        self.status = format!("From here: the clip's stopped looping. {} loops it again", tips::keys("Shift+Space"));
        beat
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
        // (while it's recorded into, it's that one, whatever's looked at meanwhile)
        let which = if self.recording { Some(l.clip) } else { self.open };
        let Some(open) = which.filter(|c| self.can_loop(*c)) else {
            return self.end_loop();
        };
        let (another, alone) = (open != l.clip, l.alone.is_some());
        let Some((t, c)) = self.set.clip(open) else { return };
        // (once round what repeats is enough)
        let once = c.looped.map_or(c.length, |l| l.end - l.from).min(c.length).max(0.25);
        let (track, from, to) = (t.id, c.start, c.start + once);
        if let Some(l) = &mut self.looping {
            l.clip = open;
        }
        // (this is asked all the time, so nothing's done unless something's changed)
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
        // it's to be heard from its start, if where it's playing is somewhere else (a count-in comes
        // before it)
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
            // (alone, somebody else's solo is no matter)
            assert_eq!(app.status.contains(says), !says.starts_with("Only"), "{}", app.status);
        }
        let mut app = App::new(Set::demo(), None, false);
        app.set.tracks[0].mute = true;
        app.set.tracks[0].solo = true;
        assert_eq!(app.hushed().as_deref(), Some("Only Pad is on, and it's muted"));
        app.set.tracks[0].mute = false;
        assert_eq!(app.hushed().as_deref(), Some("Only Pad is heard"));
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
