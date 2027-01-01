// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! What the player's told to do: a new song, a change to one, and notes played by hand.

use super::*;

impl Player {
    pub(in crate::audio) fn take_song(
        &mut self,
        set: Arc<Set>,
        plan: Arc<Plan>,
        engines: Engines,
        values: Vec<(u64, usize, f32)>,
    ) {
        let here = self.beat();
        self.keep_strips(&set, &plan, engines);
        for (track, index, value) in values {
            if let Some(s) = self.strips.iter_mut().find(|s| s.id == track)
                && let Some(i) = &mut s.inst
            {
                i.set_param(index, value, false);
            }
        }
        self.compensate(&set, &plan);
        let tempo_changed = set.tempo != self.set.tempo || set.tempo_changes != self.set.tempo_changes;
        let bpm = time::tempo_at(&set, here) as f32;
        let tuning = set.tuning.as_ref().map_or([0.0; 128], |t| t.table());
        for s in &mut self.strips {
            if let Some(i) = &mut s.inst {
                i.set_tempo(bpm);
                i.tune(&tuning);
            }
        }
        let old = std::mem::replace(&mut self.set, set);
        self.throw(Garbage::Set(old));
        let old = std::mem::replace(&mut self.plan, plan);
        self.throw(Garbage::Plan(old));
        if tempo_changed {
            self.rebase(here);
        }
    }

    /// Each track keeps its strip, by its id, in the plan's order. `engines`: those made anew, which take
    /// over from the ones running.
    pub(in crate::audio) fn keep_strips(&mut self, set: &Set, plan: &Plan, (mut instruments, mut devices): Engines) {
        std::mem::swap(&mut self.strips, &mut self.spare);
        for slot in &plan.slots {
            let mut strip = match self.spare.iter().position(|s| s.id == slot.id) {
                Some(i) => self.spare.swap_remove(i),
                None => Strip::new(slot.id, self.rate),
            };
            if let Some(i) = instruments.iter().position(|(id, _)| *id == slot.id) {
                let (_, inst) = instruments.swap_remove(i);
                if let Some(old) = strip.inst.replace(inst) {
                    let _ = self.trash.push(Garbage::Instrument(old));
                }
                strip.held.clear();
                strip.auto.clear();
            }
            // What a line last said is forgotten if something else moves the control now, or stopped: it's said again.
            let was = self.plan.slots.iter().find(|s| s.id == slot.id);
            strip.auto.retain(|(i, _)| was.is_some_and(|w| w.movers(*i) == slot.movers(*i)));
            // The chain, in the set's order: devices it had, then new ones.
            let want: &[crate::model::Device] = set.track(slot.id).map(|t| t.devices.as_slice()).unwrap_or(&[]);
            let mut old = std::mem::replace(&mut strip.devs, Vec::with_capacity(MAX_DEVICES));
            for d in want.iter().take(MAX_DEVICES) {
                // One made anew (a plugin loaded again) takes over from the one running.
                if let Some(i) = devices.iter().position(|(id, _)| *id == d.id) {
                    strip.devs.push(devices.swap_remove(i));
                } else if let Some(i) = old.iter().position(|(id, _)| *id == d.id) {
                    strip.devs.push(old.swap_remove(i));
                }
            }
            let _ = self.trash.push(Garbage::Devices(std::mem::take(&mut old)));
            self.strips.push(strip);
        }
        while let Some(mut s) = self.spare.pop() {
            if let Some(i) = s.inst.take() {
                let _ = self.trash.push(Garbage::Instrument(i));
            }
            let _ = self.trash.push(Garbage::Devices(std::mem::take(&mut s.devs)));
        }
        for (_, i) in instruments {
            self.throw(Garbage::Instrument(i));
        }
        for (_, d) in devices {
            self.throw(Garbage::Device(d));
        }
    }

    pub(in crate::audio) fn command(&mut self, c: Command) {
        match c {
            Command::Song { set, plan, instruments, devices, values } => {
                self.take_song(set, plan, (instruments, devices), values);
            }
            Command::Pool(p) => {
                let old = std::mem::replace(&mut self.pool, p);
                self.throw(Garbage::Pool(old));
            }
            Command::Value { track, index, value } => {
                if let Some(s) = self.strips.iter_mut().find(|s| s.id == track)
                    && let Some(i) = &mut s.inst
                {
                    i.set_param(index, value, false);
                }
            }
            Command::Play => {
                self.playing = true;
                // Expect the worst until it's been measured.
                self.work = 1.0;
                self.click_left = 0;
                self.click_line.fill(0.0);
            }
            Command::Stop => {
                self.playing = false;
                self.record = None;
                self.click = false;
                self.rec_started = false;
                self.release_all();
                // The song has the tracks back.
                for s in &mut self.strips {
                    (s.on, s.next, s.tail) = (On::Song, None, None);
                }
            }
            Command::Seek(b) => {
                if let Some(f) = &mut self.follow {
                    f.waiting = true;
                }
                self.rebase(b.max(0.0));
                self.release_all();
                self.launch = None;
                // Scripts are asked again from there.
                self.pending.clear();
                while self.script_in.as_mut().is_some_and(|rx| rx.pop().is_ok()) {}
            }
            Command::Launch(b) => {
                if self.playing {
                    self.launch = Some(b.max(0.0));
                } else {
                    self.rebase(b.max(0.0));
                    self.playing = true;
                }
            }
            Command::Record { from, count_in, tracks } => {
                self.recorded = tracks;
                self.rebase(from - count_in.max(0.0));
                self.release_all();
                self.record = Some(from);
                self.rec_started = false;
                self.pass = 0;
                self.playing = true;
                self.loudness.reset();
                // Where the grid's tracks are as it begins.
                for s in self.strips.iter().filter(|s| s.on != On::Song) {
                    let into = if let On::Clip { since, .. } = s.on { from + self.lead - since } else { 0.0 };
                    let _ = self.turned_out.push(Turned { beat: from, track: s.id, on: s.on, into });
                }
            }
            Command::Click(on) => self.click = on,
            Command::NoteOn { track, key, velocity } => {
                let fx = through(&self.set, track);
                if let Some(s) = self.strips.iter_mut().find(|s| s.id == track) {
                    s.key(fx, key, velocity, true);
                }
            }
            Command::NoteOff { track, key } => {
                let fx = through(&self.set, track);
                if let Some(s) = self.strips.iter_mut().find(|s| s.id == track) {
                    s.key(fx, key, 0.0, false);
                }
            }
            Command::Live { key, velocity, on } => {
                let bit = 1u128 << (key & 0x7f);
                if on {
                    if self.kept & bit != 0 {
                        // Struck again while the pedal holds it: a new note.
                        self.kept &= !bit;
                        self.live_note(key, 0.0, false);
                    }
                    self.live_note(key, velocity, true);
                } else if self.pedal {
                    self.kept |= bit;
                } else {
                    self.live_note(key, 0.0, false);
                }
            }
            Command::Pedal(down) => {
                self.pedal = down;
                let set = self.set.clone();
                let live = Live { any: any_armed(&set), focus: self.focus, who: self.who };
                let along = self.strips.iter_mut().filter(|s| along_live(&set, live, s.id));
                along.filter_map(|s| s.inst.as_mut()).for_each(|i| i.pedal(down));
                if !down {
                    let kept = std::mem::take(&mut self.kept);
                    for key in (0..128u8).filter(|k| kept >> k & 1 == 1) {
                        self.live_note(key, 0.0, false);
                    }
                }
            }
            Command::Focus(id) => {
                if id != self.focus {
                    // A bend stays with the track it was made on.
                    let set = self.set.clone();
                    if !any_armed(&set)
                        && let Some(i) =
                            self.strips.iter_mut().find(|s| s.id == self.focus).and_then(|s| s.inst.as_mut())
                    {
                        i.control(Ctl::Bend, 0.0);
                        i.control(Ctl::WHEEL, i.rest(Ctl::WHEEL));
                    }
                    self.focus = id;
                }
            }
            Command::Preview(a) => {
                if let Some((old, _)) = self.preview.take() {
                    self.throw(Garbage::Sound(old));
                }
                self.preview = a.map(|a| (a, 0));
            }
            Command::Tune(t) => {
                if !t.zip(self.tune).is_some_and(|(t, was)| t.goes_on(&was)) {
                    // Another tune, or another track's: from its start.
                    self.end_tune();
                    self.tune_at = 0.0;
                }
                self.tune = t;
            }
            Command::Tape(t) => {
                if t.is_none() {
                    self.deck = crate::tape::Deck::new(self.rate);
                }
                if let Some(old) = std::mem::replace(&mut self.tape, t) {
                    self.throw(Garbage::Tape(old));
                }
            }
            Command::Take(l) => {
                if let Some(old) = std::mem::replace(&mut self.take, l) {
                    self.throw(Garbage::Take(old));
                }
            }
            Command::Catch(c) => {
                if let Some(old) = std::mem::replace(&mut self.catch, c) {
                    self.throw(Garbage::Catch(old));
                }
            }
            Command::Grid(g) => self.grid(g),
            Command::Mpe(on) => {
                self.mpe = on;
                self.mpe_key = [None; 16];
            }
            Command::Expression(key, what, v) => {
                let set = self.set.clone();
                let any = any_armed(&set);
                let live = Live { any, focus: self.focus, who: self.who };
                for s in &mut self.strips {
                    if along_live(&set, live, s.id)
                        && let Some(i) = &mut s.inst
                    {
                        i.expression(key, what, v);
                    }
                }
                self.keep(any, key, v, false, Played::Touch(what));
            }
            Command::Moved(ctl, v) => {
                let set = self.set.clone();
                let any = any_armed(&set);
                let live = Live { any, focus: self.focus, who: self.who };
                for s in &mut self.strips {
                    if along_live(&set, live, s.id)
                        && let Some(i) = &mut s.inst
                    {
                        i.control(ctl, v);
                    }
                }
                self.keep(any, 0, v, false, Played::Moved(ctl));
            }
            Command::Watch(id) => self.watch = id,
            Command::Beats(b) => {
                let old = std::mem::replace(&mut self.beats, b);
                self.throw(Garbage::Beats(old));
                self.beats.iter_mut().for_each(|b| b.behind(self.latency));
            }
            Command::Follow(f) => {
                if let Some(old) = std::mem::replace(&mut self.follow, f) {
                    self.throw(Garbage::Follow(old));
                }
                self.ratio = 1.0;
            }
            Command::Hear(i, s) => {
                if let Some(at) = self.nets.get_mut(i as usize)
                    && let Some(old) = std::mem::replace(at, s)
                {
                    self.throw(Garbage::Source(old));
                }
            }
            Command::Share(id, s) => {
                if let Some(i) = self.sinks.iter().position(|x| x.0 == id) {
                    let old = self.sinks.swap_remove(i);
                    self.throw(Garbage::Sink(old.1));
                }
                match s {
                    Some(s) if self.sinks.len() < self.sinks.capacity() => self.sinks.push((id, s)),
                    Some(s) => self.throw(Garbage::Sink(s)),
                    None => {}
                }
            }
            Command::Script(c) => self.script_in = Some(c),
            Command::Midi(c) => self.midi_in = c,
            Command::Bluetooth(c) => self.bluetooth_in = c,
        }
    }

    /// A key from the MIDI input, down or up. Up goes to wherever down went, whatever has been
    /// armed or chosen since.
    pub(in crate::audio) fn live_note(&mut self, key: u8, velocity: f32, on: bool) {
        let set = self.set.clone();
        let any = any_armed(&set);
        let live = Live { any, focus: self.focus, who: self.who };
        let bit = 1u128 << (key & 0x7f);
        for s in &mut self.strips {
            let to = if on { plays_live(&set, live, s.id) } else { s.live & bit != 0 };
            if !to {
                continue;
            }
            if on {
                s.live |= bit
            } else {
                s.live &= !bit
            }
            s.key(through(&set, s.id), key, velocity, on);
        }
        self.keep(any, key, velocity, on, Played::Note);
    }

    /// What's played on a keyboard goes to the window: into the recording if there is one, and
    /// anyway, in case it was good.
    pub(in crate::audio) fn keep(&mut self, any: bool, key: u8, velocity: f32, on: bool, what: Played) {
        // It was played to what was heard, and that's as late as the song is.
        let now = Was { beat: self.beat(), lead: self.lead, pass: self.pass };
        let heard = self.past.at(self.clock.saturating_sub(self.latency as u64));
        let was = heard.filter(|_| self.playing && self.latency > 0).unwrap_or(now);
        let mut note = RecNote { beat: was.beat, pass: was.pass, key, velocity, on, what, who: self.who };
        if any && self.recording_now() {
            // (What was heard just before it began is meant for where it did.)
            let from = self.record.filter(|_| was.pass == 0 && was.lead == now.lead).unwrap_or(f64::MIN);
            let _ = self.notes_out.push(RecNote { beat: note.beat.max(from), ..note });
        } else if any && let Some(from) = self.record.filter(|f| (0.0..0.3).contains(&(f - note.beat))) {
            // The first note's often a little early: it's meant for the beat it was early for.
            if !self.set.punch || from >= self.set.loop_start {
                let _ = self.notes_out.push(RecNote { beat: from, ..note });
            }
        }
        note.beat = if self.playing { was.beat + was.lead } else { self.clock as f64 / self.rate };
        let _ = self.heard_out.push(Heard { note, playing: self.playing });
    }

    /// The next thing played, on the wired input or the one over Bluetooth.
    pub(in crate::audio) fn next_midi(&mut self) -> Option<[u8; 4]> {
        [&mut self.midi_in, &mut self.bluetooth_in].into_iter().flatten().find_map(|c| c.pop().ok())
    }

    /// Whether it's only counting to where it'll record from: there's the click, and nothing of the song.
    pub(in crate::audio) fn counting_in(&self) -> bool {
        self.playing && self.record.is_some_and(|r| self.beat() < r - 1e-9)
    }

    pub(in crate::audio) fn recording_now(&self) -> bool {
        let Some(from) = self.record else { return false };
        let b = self.beat();
        if b < from {
            return false;
        }
        !self.set.punch || (b >= self.set.loop_start && b < self.set.loop_end)
    }

    pub(in crate::audio) fn release_all(&mut self) {
        self.release(None);
    }

    /// Let go of what's held; or, going round (from .. to), only what the song holds: the grid's
    /// clips play on, so their notes end where they were going to.
    pub(in crate::audio) fn release(&mut self, round: Option<(f64, f64)>) {
        for s in &mut self.strips {
            if let (Some((from, to)), On::Clip { .. }) = (round, s.on) {
                for h in &mut s.held {
                    h.start += to - from;
                    h.end += to - from;
                }
                continue;
            }
            if round.is_some() && through(&self.set, s.id) {
                // Going round, only the song's keys come up: what's held by hand plays on.
                while let Some(h) = s.held.pop() {
                    s.key(true, h.key, 0.0, false);
                }
                continue;
            }
            s.chain.clear();
            s.inbox.clear();
            if let Some(i) = &mut s.inst {
                for h in &s.held {
                    i.note_off(h.key);
                }
                i.all_notes_off();
            }
            s.held.clear();
            s.live = 0;
        }
        self.kept = 0;
    }

    /// Render `out.len() / 2` frames, stereo interleaved, replacing what's there.
    /// Take in what's been sent, without playing (offline rendering sets up with it).
    pub fn take_commands(&mut self) {
        while let Ok(c) = self.commands.pop() {
            self.command(c);
        }
    }
}
