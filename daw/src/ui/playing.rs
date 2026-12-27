// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Playing: whether there's anything to play, where it starts from, and when it's over.

use super::*;

/// A tempo that's been written, if it's one.
pub(super) fn a_tempo(said: &str) -> Option<f64> {
    let t = said.trim().replace(',', ".").parse::<f64>().ok()?;
    (20.0..=400.0).contains(&t).then_some(t)
}

impl App {
    /// Whether nobody's tapping a tempo.
    pub fn taps_empty(&self) -> bool {
        self.taps.is_empty()
    }

    /// The track a beat or a tune would go on: the chosen one if it suits, or the first that's
    /// for just that. None makes one. (There's always one chosen, so it's not to be made much of: a
    /// tune's to be heard along with what that plays, not after it.)
    /// Whether the first steps are being gone through, and haven't got past making it longer.
    pub(super) fn guided(&self) -> bool {
        self.steps.as_ref().is_some_and(|s| s.now().is_some_and(|n| n <= 5))
    }

    /// Stop waiting to record.
    pub(super) fn call_off(&mut self) {
        self.launcher.soon = None;
        if std::mem::take(&mut self.record_soon) && self.status == OPENING {
            self.status.clear();
        }
    }

    /// The device (or track) the panel shows an analyzer for.
    pub(super) fn watched(&self) -> u64 {
        let Some(t) = self.track.and_then(|t| self.set.track(t)) else { return u64::MAX };
        if self.view == View::Studio {
            return t.id;
        }
        if !(self.panel && self.tab == Tab::Devices) {
            return u64::MAX;
        }
        t.devices
            .iter()
            .find(|d| crate::devices::spec(&d.kind).is_some_and(|s| s.analyzer || s.sidechain || s.kind == "limiter"))
            .map(|d| d.id)
            .unwrap_or(u64::MAX)
    }

    /// Where to play from instead, when there's nothing more to hear from where the playhead is: silence
    /// would look like a fault.
    pub(super) fn nothing_after(&self) -> Option<f64> {
        // (the grid, code and a film go on by themselves)
        if self.view == View::Clips || self.grid_going() || !self.loops.is_empty() || self.set.film.is_some() {
            return None;
        }
        let clips = self.set.tracks.iter().flat_map(|t| &t.clips).filter(|c| !c.mute);
        let end = clips.map(|c| c.start + c.length).reduce(f64::max)?;
        // (in the loop, it comes round again)
        let round = self.set.looping && self.playhead < self.set.loop_end - 1e-6;
        let start = if self.set.looping && self.set.loop_start < end { self.set.loop_start } else { 0.0 };
        (self.playhead >= end - 1e-6 && !round).then_some(start)
    }

    /// What was lit for the last take goes to the track that's chosen now. (What's been lit by hand stays.)
    pub(super) fn relight(&mut self) {
        let Some(was) = self.lit else { return };
        let Some(now) = self.track.filter(|t| *t != was) else { return };
        let only = self.set.tracks.iter().all(|t| !t.arm || t.id == was);
        if only && self.set.track(now).is_some_and(|t| matches!(t.kind, Kind::Instrument | Kind::Audio)) {
            self.lit = None;
            self.quietly(|s| s.tracks.iter_mut().filter(|t| t.id == was).for_each(|t| t.arm = false));
        }
    }

    /// Whether the song's played to its end, and has died away: then it stops, and is ready to start again
    /// from here. (Not under a click, nor with others, nor someone playing along: that may be for more.)
    pub(super) fn over(&self) -> Option<f64> {
        let kept = self.recording || self.record_soon || self.set.metronome || self.lead.is_some();
        // (someone playing along, on a keyboard or with the letters, is given time to breathe)
        let along = self.touched.is_some_and(|t| t.elapsed() < Duration::from_secs(15));
        // (a light that recording left on isn't one that was put on for more)
        let ready = self.set.tracks.iter().any(|t| t.arm && Some(t.id) != self.lit);
        if !self.playing || kept || along || ready {
            return None;
        }
        let from = self.nothing_after()?;
        let clips = self.set.tracks.iter().flat_map(|t| &t.clips).filter(|c| !c.mute);
        let end = clips.map(|c| c.start + c.length).fold(0.0, f64::max);
        let master = self.plan.slots.len().saturating_sub(1);
        let quiet = self.meters.get(master).is_none_or(|m| m.0.max(m.1) < 1e-3);
        let (_, _, bar) = time::bar_of(&self.set, end);
        (quiet && self.playhead > end + bar).then_some(from)
    }

    /// Whether notes recorded from here would have nothing to keep time to: no click, and nothing
    /// that plays in the next few bars. (Not for a microphone, which would hear it.)
    pub fn needs_click(&self, from: f64) -> bool {
        if self.set.metronome || self.no_click || self.view == View::Clips || self.lead.is_some() {
            return false;
        }
        let armed = |k: Kind| self.set.tracks.iter().any(|t| t.arm && t.kind == k);
        let to = if self.set.looping && self.set.loop_end > from { self.set.loop_end } else { from + 16.0 };
        let plays = |c: &Clip| {
            !c.mute && (!c.notes.is_empty() || c.audio.is_some()) && c.start < to && c.start + c.length > from + 1e-6
        };
        let heard = self.set.tracks.iter().any(|t| !self.set.muted(t.id) && t.clips.iter().any(plays));
        armed(Kind::Instrument) && !armed(Kind::Audio) && !heard && self.loops.is_empty() && self.set.film.is_none()
    }

    /// Whether there's nothing in the song that could be heard, but the click.
    pub(super) fn nothing_at_all(&self) -> bool {
        let bare = |c: &Clip| c.notes.is_empty() && c.audio.is_none();
        let clips = self.set.tracks.iter().all(|t| t.clips.iter().chain(t.slots.iter().map(|s| &s.clip)).all(bare));
        clips && self.loops.is_empty() && self.set.film.is_none() && !self.set.metronome
    }

    /// Why what's about to play would be silent, in a song that isn't.
    pub(super) fn nothing_here(&self) -> Option<&'static str> {
        if self.view == View::Clips || self.grid_going() || !self.loops.is_empty() || self.set.film.is_some() {
            return None;
        }
        let full = |c: &&Clip| !c.notes.is_empty() || c.audio.is_some();
        let clips = || self.set.tracks.iter().flat_map(|t| &t.clips).filter(full);
        clips().next()?;
        if clips().all(|c| c.mute) {
            return Some("Every clip is muted. To hear one, click it, press its \u{2026} and choose Unmute");
        }
        let (from, to) = (self.set.loop_start, self.set.loop_end);
        let inside = |c: &Clip| !c.mute && c.start < to - 1e-6 && c.start + c.length > from + 1e-6;
        // (from before it, there's something to hear on the way)
        let heard = |c: &Clip| inside(c) || !c.mute && c.start < to && c.start + c.length > self.playhead;
        (self.set.looping && self.playhead < to && to > from && !clips().any(heard))
            .then_some("The part that goes round is empty. Press the loop button, next to the red one, to play it all")
    }

    /// Whether something's being turned, and isn't a step yet.
    pub fn turning(&self) -> bool {
        self.gesture.is_some()
    }

    /// What's keeping the song, or most of it, from being heard.
    /// How loud the song's just got, coming out of Master (1 is as loud as there is).
    pub fn peaked(&mut self, peak: f32) {
        let now = std::time::Instant::now();
        // (since it was turned, or for a while, it's been all right)
        let volume = self.set.master.volume;
        if self.over.is_some_and(|o| o.volume != volume || (now - o.last).as_secs_f32() > 12.0) {
            self.over = None;
        }
        if peak > 1.0 {
            let o = self.over.get_or_insert(Over { peak, times: 0, last: now, volume });
            (o.peak, o.times, o.last) = (o.peak.max(peak), o.times + 1, now);
        }
    }

    /// How much Master has to come down for the song to fit (dB), if it's been too loud. Once or
    /// twice isn't heard.
    pub fn too_loud(&self) -> Option<f32> {
        let o = self.over.filter(|o| o.times >= 3 && o.volume == self.set.master.volume)?;
        Some((20.0 * o.peak.log10() * 2.0).ceil() / 2.0 + 0.5)
    }

    pub fn hushed(&self) -> Option<String> {
        let plays = |t: &&crate::model::Track| matches!(t.kind, Kind::Instrument | Kind::Audio);
        let solos: Vec<&str> = self.set.tracks.iter().filter(|t| t.solo).map(|t| t.name.as_str()).collect();
        if self.set.master.mute {
            return Some("Everything is muted".into());
        }
        if self.set.tracks.iter().filter(plays).count() > 0
            && self.set.tracks.iter().filter(plays).all(|t| self.set.muted(t.id))
        {
            return Some("Every track is muted".into());
        }
        const DOWN: f32 = -59.5;
        if self.set.master.volume <= DOWN {
            return Some("Master is turned all the way down".into());
        }
        let mut up = self.set.tracks.iter().filter(plays).filter(|t| !self.set.muted(t.id)).peekable();
        if up.peek().is_some() && up.all(|t| self.set.turned_down(t.id)) {
            return Some("Every track is turned all the way down".into());
        }
        // (one that's alone hushes nobody)
        if solos.is_empty() || self.set.tracks.iter().filter(plays).all(|t| t.solo) {
            return None;
        }
        // (nor is one that's alone heard, if it's muted as well)
        if self.set.tracks.iter().filter(|t| t.solo).all(|t| self.set.muted(t.id)) {
            return Some(match solos[..] {
                [a] => format!("Only {a} is on, and it's muted"),
                _ => "Only muted tracks are on".into(),
            });
        }
        Some(match solos[..] {
            [a] => format!("Only {a} is heard"),
            [a, b] => format!("Only {a} and {b} are heard"),
            _ => format!("Only {} tracks are heard", solos.len()),
        })
    }

    pub fn tempo_text(&self) -> &str {
        &self.tempo
    }
}
