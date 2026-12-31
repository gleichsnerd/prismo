// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! A block of the song, a step at a time.

use super::*;

impl Player {
    pub fn process(&mut self, out: &mut [f32]) {
        let started = std::time::Instant::now();
        while let Ok(c) = self.commands.pop() {
            self.command(c);
        }
        // The MIDI input: notes and bends for armed tracks.
        while let Some(m) = self.next_midi() {
            self.who = m[3];
            let ch = (m[0] & 0x0f) as usize;
            // MPE: channel 1 is the whole zone's; each other channel is one note.
            let note = if self.mpe && ch > 0 { self.mpe_key[ch] } else { None };
            let c = match m[0] & 0xf0 {
                0x90 if m[2] > 0 => {
                    if self.mpe {
                        self.mpe_key[ch] = Some(m[1] & 0x7f);
                    }
                    Command::Live { key: m[1] & 0x7f, velocity: m[2] as f32 / 127.0, on: true }
                }
                0x80 | 0x90 => Command::Live { key: m[1] & 0x7f, velocity: 0.0, on: false },
                0xe0 => {
                    let v = (((m[2] as i32) << 7 | m[1] as i32) - 8192) as f32 / 8192.0;
                    match note {
                        Some(k) => Command::Expression(k, Expression::Bend, v * 48.0),
                        None => Command::Moved(Ctl::Bend, v),
                    }
                }
                0xd0 => match note {
                    Some(k) => Command::Expression(k, Expression::Pressure, m[1] as f32 / 127.0),
                    None => Command::Moved(Ctl::Pressure, m[1] as f32 / 127.0),
                },
                0xb0 if m[1] == 74 => match note {
                    Some(k) => Command::Expression(k, Expression::Slide, m[2] as f32 / 127.0),
                    None => Command::Moved(Ctl::Cc(74), m[2] as f32 / 127.0),
                },
                0xa0 => Command::Expression(m[1] & 0x7f, Expression::Pressure, m[2] as f32 / 127.0),
                0xb0 if m[1] == 64 => Command::Pedal(m[2] >= 64),
                // From 120 on they're orders, like all notes off; and a knob tied to a control
                // moves that.
                0xb0 if m[1] < 120 && !self.set.mappings.iter().any(|x| x.cc == m[1] && x.channel == ch as u8 + 1) => {
                    Command::Moved(Ctl::Cc(m[1]), m[2] as f32 / 127.0)
                }
                _ => continue,
            };
            self.command(c);
        }
        self.who = 0;
        out.fill(0.0);
        let frames = out.len() / 2;
        let mut done = 0;
        // From when a beat's played to when what's sung to it is here: out to the speakers, in
        // from the microphone, and the wait since.
        let waiting = self.input_in.as_ref().map_or(0, |i| i.slots() / self.card).saturating_sub(frames);
        let card = (crate::gear::SPEAKERS.load(Ordering::Relaxed) + MICROPHONE.load(Ordering::Relaxed)) as f64 / 1e6;
        store(&self.shared.late[0], (card + (self.latency + waiting) as f64 / self.rate).min(1.0) as f32);
        while done < frames {
            let n = (frames - done).min(MAX_BLOCK);
            let n = self.block(&mut out[done * 2..(done + n) * 2]);
            done += n;
        }
        self.shared.beat.store(self.beat().to_bits(), Ordering::Relaxed);
        self.shared.playing.store(self.playing, Ordering::Relaxed);
        let run = self.run();
        self.shared.run.store(run.to_bits(), Ordering::Relaxed);
        for (s, g) in self.strips.iter().zip(&self.shared.grid) {
            let (on, at) = match s.on {
                On::Song => (0, 0.0),
                On::Nothing => (NOTHING, 0.0),
                On::Clip { clip, since } => (clip, run - since),
            };
            g[0].store(on, Ordering::Relaxed);
            g[1].store(s.next.map_or(0, |n| n.on.unwrap_or(NOTHING)), Ordering::Relaxed);
            g[2].store(at.to_bits(), Ordering::Relaxed);
        }
        self.shared.recording.store(self.recording_now(), Ordering::Relaxed);
        store(&self.shared.lufs[0], self.loudness.momentary);
        store(&self.shared.lufs[1], self.loudness.short);
        store(&self.shared.lufs[2], self.loudness.integrated);
        let took = started.elapsed().as_secs_f64() / (frames.max(1) as f64 / self.rate);
        store(&self.shared.load, took as f32);
    }

    /// Every track's block, on as many cores as are worth waking.
    pub(in crate::audio) fn tracks(&mut self, set: &Set, plan: &Plan, pool: &Pool, b0: f64, per_frame: f64, n: usize) {
        let slots = plan.slots.len().min(self.strips.len()).min(MAX_SLOTS + 1);
        let job = Job {
            set,
            plan,
            pool,
            b0,
            per_frame,
            n,
            bpm: time::tempo_at(set, b0) as f32,
            past: &self.past,
            now: where_at(set, b0, self.playing.then_some(per_frame), self.rate),
            clock: self.clock,
            rate: self.rate,
            lead: self.lead,
            playing: self.playing,
            retaking: self.playing && self.recording_now(),
            counting: self.counting_in(),
            watch: self.watch,
            input: &self.raw[..n * self.inputs],
            inputs: self.inputs,
            shared: &self.shared,
            strips: self.strips.as_mut_ptr(),
            bufs: self.bufs.as_mut_ptr(),
            pre: self.pre.as_mut_ptr(),
            slots,
        };
        // About an eighth of the block's time is worth a core; less than that isn't worth waking one.
        let most = self.cores.as_ref().map(|c| c.helpers()).unwrap_or(0);
        let helpers = if self.flat_out { most } else { ((self.work * 8.0) as usize).min(most) };
        match &mut self.cores {
            Some(cores) if helpers > 0 && plan.first.len() > 1 && slots == plan.slots.len() => {
                self.first.clear();
                self.first.extend_from_slice(&plan.first);
                let strips = &self.strips;
                // The longest first, so the block doesn't end waiting on one.
                self.first.sort_unstable_by(|a, b| strips[*b].cost.total_cmp(&strips[*a].cost));
                let job = Job { strips: job.strips, ..job };
                cores.run(&plan.graph, &self.first, helpers, &|si| job.play(si));
            }
            _ => {
                for &si in &plan.order {
                    job.play(si);
                }
            }
        }
        let spent: f32 = self.strips.iter().take(slots).map(|s| s.cost).sum();
        self.work = (self.work * 0.98).max(spent * self.rate as f32 / n as f32);
        for s in self.strips.iter_mut().filter(|s| !s.heard.is_empty()) {
            for x in s.heard.drain(..) {
                let _ = self.tap.push(x);
            }
        }
    }

    /// One block of at most MAX_BLOCK frames, cut short at the loop end, a tempo change or
    /// where recording starts. Returns its length.
    pub(in crate::audio) fn block(&mut self, out: &mut [f32]) -> usize {
        self.heard_at = None;
        let Some(mut f) = self.follow.take() else { return self.play_block(out) };
        let b0 = self.beat();
        let (_, start, long) = time::bar_of(&self.set, b0.max(0.0));
        let set = &self.set;
        let round = (set.looping && set.loop_end > set.loop_start && b0 < set.loop_end)
            .then_some((set.loop_start, set.loop_end));
        // When what's played now is heard.
        let late = crate::gear::SPEAKERS.load(Ordering::Relaxed) as f64 / 1e6 + self.latency as f64 / self.rate;
        let t = f.wall.now(self.rate) + std::time::Duration::from_secs_f64(late);
        self.heard_at = Some(t);
        let p = f.pace(
            self.playing,
            crate::together::Here { beat: b0, bar: (start, long), bpm: time::tempo_at(set, b0), round },
            t,
            self.rate,
        );
        self.ratio = p.ratio;
        if let Some(b) = p.jump {
            self.release_all();
            self.rebase(b);
        }
        let n = if p.wait > 0 {
            // Its turn's nearly come: till then it's as if it hadn't been started.
            let n = (out.len() / 2).min(p.wait);
            self.playing = false;
            let n = self.play_block(&mut out[..n * 2]);
            self.playing = true;
            n
        } else {
            self.play_block(out)
        };
        for (id, s) in &mut self.sinks {
            let slot = if *id == 0 { Some(self.plan.master()) } else { self.plan.slot_of(*id) };
            if let Some(b) = slot.and_then(|s| self.bufs.get(s)) {
                s.send(&b[..n * 2], t, self.rate);
            }
        }
        f.wall.frames += n as u64;
        self.follow = Some(f);
        n
    }

    /// How much can be played at once: up to `n` frames, but cut short where the loop ends, or where
    /// anything changes that's counted from exactly.
    pub(in crate::audio) fn next_block(&mut self, set: &Set, mut n: usize) -> (Block, Then) {
        let b0 = self.beat();
        // Where the tempo's sliding, in steps too short to hear, each counted from its own start.
        let sliding = self.playing && time::sliding(set, b0);
        let per_frame = if sliding {
            if self.since > 0 {
                self.jump(b0, b0);
            }
            n = n.min(64);
            (time::beat_at(set, time::seconds(set, b0) + n as f64 / self.rate) - b0) / n as f64
        } else {
            // Somebody who's followed is never quite as fast.
            if self.follow_now() && self.since > 0 {
                self.jump(b0, b0);
            }
            time::tempo_at(set, b0) / 60.0 / self.rate * self.ratio
        };
        let sliding = sliding || self.follow_now();
        let block = Block { b0, b1: b0, per_frame, n, anchor: self.anchor, f0: self.since as i64 };
        let mut boundary: Option<f64> = None;
        let mut cut = |b: f64| {
            let left = (block.frame(b) - block.f0).max(1) as usize;
            if left <= n {
                n = left;
                boundary = Some(b);
            }
        };
        let looping = self.playing && set.looping && set.loop_end > set.loop_start && b0 < set.loop_end && !set.punch;
        if self.playing {
            if looping {
                cut(set.loop_end);
            }
            if let Some(t) = time::next_change(set, b0) {
                cut(t);
            }
            if let Some(r) = self.record
                && b0 < r
            {
                cut(r);
            }
            for i in 0..self.strips.len() {
                if let Some(at) = self.due(i, set) {
                    cut(at);
                }
            }
            if self.launch.is_some() {
                let (_, start, len) = time::bar_of(set, b0.max(0.0));
                cut(start + len);
            }
        }
        let wrap = looping && boundary.is_some_and(|b| (b - set.loop_end).abs() < 1e-6);
        let b1 = b0 + n as f64 * per_frame;
        (Block { b0, b1, per_frame, n, anchor: self.anchor, f0: self.since as i64 }, Then { boundary, wrap, sliding })
    }

    pub(in crate::audio) fn play_block(&mut self, out: &mut [f32]) -> usize {
        let set = self.set.clone();
        let plan = self.plan.clone();
        let pool = self.pool.clone();
        if self.playing {
            self.turns(&set);
        }
        let (block, then) = self.next_block(&set, out.len() / 2);
        let Block { b0, per_frame, n, .. } = block;
        // Not while it waits for somebody else's bar.
        let rec = self.playing && self.recording_now();

        for b in &mut self.beats {
            b.block(self.playing, b0, per_frame, n);
        }

        self.read_input(n);
        for i in 0..self.strips.len() {
            self.schedule(i, &set, block);
        }
        self.play_script(block);
        self.play_tune(per_frame, n);
        for strip in &mut self.strips {
            strip.end_in(block);
            strip.events.sort_by_key(|e| (e.frame, e.on));
        }
        self.note_effects(&set, block);
        let was = Was { beat: b0, lead: self.lead, pass: self.pass };
        self.past.block(self.clock, was, if self.playing { per_frame } else { 0.0 });
        self.tracks(&set, &plan, &pool, b0, per_frame, n);
        if rec && self.recorded.n > 0 {
            self.send_recording(&set, &plan, block);
        }
        if let Some(mut c) = self.catch.take() {
            if self.playing {
                self.caught(&mut c, &set, &plan, b0 + self.lead, per_frame, n);
            }
            self.catch = Some(c);
        }
        let m = plan.master();
        if m <= MAX_SLOTS {
            out[..n * 2].copy_from_slice(&self.bufs[m][..n * 2]);
        }
        self.play_tape(&plan, out, n);
        self.loudness.feed(&out[..n * 2]);
        if self.cue.is_some() {
            self.mix_cue(&set, &plan, n);
        }
        self.play_preview(out, n);
        self.play_click(&set, out, block);
        if let Some(c) = &mut self.cue {
            for f in self.cue_buf[..n * 2].chunks_exact(2) {
                if c.slots() >= 2 {
                    let _ = c.push(f[0]);
                    let _ = c.push(f[1]);
                }
            }
        }

        if self.playing {
            self.go_on(&set, block, then);
        }
        self.clock += n as u64;
        n
    }

    // ---- the steps of a block

    /// What the sound card and the network have sent.
    pub(in crate::audio) fn read_input(&mut self, n: usize) {
        let w = self.inputs;
        let raw = &mut self.raw[..n * w];
        raw.fill(0.0);
        if let Some(inp) = &mut self.input_in {
            for f in raw.chunks_exact_mut(w) {
                if inp.slots() < self.card {
                    break;
                }
                for x in &mut f[..self.card] {
                    *x = inp.pop().unwrap_or(0.0);
                }
            }
        }
        if let Some(t) = self.heard_at {
            for (i, s) in self.nets.iter_mut().enumerate() {
                if let Some(s) = s {
                    s.read(raw, w, self.card + i * 2, t);
                    store(&self.shared.late[1 + i], s.reader.late as f32);
                }
            }
        }
        for (f, all) in self.input[..n * 2].chunks_exact_mut(2).zip(raw.chunks_exact(w)) {
            (f[0], f[1]) = heard(all, From::Main);
        }
    }

    /// What's written in the clips a track's playing, for one block.
    pub(in crate::audio) fn schedule(&mut self, i: usize, set: &Set, block: Block) {
        let counting = self.counting_in();
        let strip = &mut self.strips[i];
        let track = set.tracks.get(i).filter(|t| t.kind == Kind::Instrument);
        let Block { b0, b1, per_frame, .. } = block;
        strip.events.clear();
        strip.moves.clear();
        strip.touches.clear();
        let Some(track) = track.filter(|_| self.playing) else {
            strip.rest();
            return;
        };
        // Endings first, so a note that ends where the next starts retriggers.
        strip.held.retain(|h| {
            if block.frame(h.end) < block.end() {
                if strip.events.len() < strip.events.capacity() {
                    strip.events.push(Event { frame: block.offset(h.end), on: false, key: h.key, velocity: 0.0 });
                }
                false
            } else {
                true
            }
        });
        // The song waits for the count, but what's going round in the grid goes on.
        let silent = counting && strip.on == On::Song;
        for (clip, start, length) in playing(set, track, strip.on, self.lead).filter(|_| !silent) {
            if start >= b1 + per_frame || start + length <= b0 - per_frame {
                continue;
            }
            if b0.max(start) < start + length {
                strip.move_with(clip, b0.max(start) - start);
            }
            let clip_end = start + length;
            // A little further on: a note can come early, by its flam.
            let (lo, hi) = (b0 - start - per_frame, b1 - start + 0.26);
            let feel = clip.groove.as_deref().and_then(|g| crate::groove::find(set, g));
            for (pass, ni, note) in clip
                .passes_for(length, lo.max(0.0), hi)
                .flat_map(|p| clip.notes.iter().enumerate().map(move |(i, n)| (p, i, n)))
            {
                if note.start < pass.from - 1e-9 || note.start >= pass.to - 1e-9 {
                    continue;
                }
                let to_song = start + pass.at - pass.from;
                let clip_end = clip_end.min(to_song + pass.to);
                let (at, hard) = match feel {
                    Some(g) => g.at(note.start),
                    None => (time::swung(set.swing, note.start), 1.0),
                };
                // Never so early that it's before the clip, or this time round it.
                let s = to_song + at.max(pass.from);
                let velocity = (note.velocity * hard).clamp(0.01, 1.0);
                strip.touch_with(note, s, block);
                let grace = s - 0.04;
                let starts = s >= block.anchor - 1e-7 && block.has(s);
                let flams = note.flam && grace >= block.anchor - 1e-7 && block.has(grace);
                if (starts || flams) && strip.events.len() + 1 < strip.events.capacity() {
                    if note.chance < 1.0 && roll(clip.id, ni, self.rounds, pass.round) >= note.chance {
                        continue;
                    }
                    if flams {
                        strip.events.push(Event {
                            frame: block.offset(grace),
                            on: true,
                            key: note.key,
                            velocity: velocity * 0.5,
                        });
                    }
                    if !starts {
                        continue;
                    }
                    let end = (s + note.length.max(1e-6)).min(clip_end);
                    strip.events.push(Event { frame: block.offset(s), on: true, key: note.key, velocity });
                    if strip.held.len() < strip.held.capacity() {
                        strip.held.push(Held { key: note.key, start: s, end });
                    }
                }
            }
        }
        strip.settle();
        strip.end_early(block);
    }

    /// What scripts play: due ones in, late ones (more than a sixteenth) dropped.
    pub(in crate::audio) fn play_script(&mut self, block: Block) {
        let b0 = block.b0;
        if let Some(rx) = &mut self.script_in {
            while self.pending.len() < self.pending.capacity() {
                match rx.pop() {
                    Ok(e) => self.pending.push(e),
                    Err(_) => break,
                }
            }
        }
        if !self.playing {
            self.pending.clear();
        }
        let counting = self.counting_in();
        let set = &self.set;
        let round = (set.looping && set.loop_end > set.loop_start && !set.punch && b0 < set.loop_end)
            .then_some((set.loop_start, set.loop_end));
        // One for the next time round the loop comes before the playhead, but it's sooner that way than it's
        // late.
        let next_round = |b: f64| round.is_some_and(|(from, to)| b >= from && (b - from) + (to - b0) < b0 - b);
        let mut k = 0;
        while k < self.pending.len() {
            let e = self.pending[k];
            let b = e.beat();
            if block.frame(b) >= block.end() || next_round(b) {
                k += 1;
                continue;
            }
            self.pending.swap_remove(k);
            if b < b0 - 0.25 || counting && matches!(e, crate::script::Played::Note { .. }) {
                continue;
            }
            match e {
                crate::script::Played::Note { track, key, velocity, length, .. } => {
                    if let Some(strip) = self.strips.iter_mut().find(|s| s.id == track) {
                        let at = b.max(b0);
                        if strip.events.len() < strip.events.capacity() {
                            strip.events.push(Event { frame: block.offset(at), on: true, key, velocity });
                        }
                        if strip.held.len() < strip.held.capacity() {
                            strip.held.push(Held { key, start: at, end: at + length.max(1e-3) });
                        }
                    }
                }
                crate::script::Played::Param { track, index, value, .. } => {
                    if let Some(strip) = self.strips.iter_mut().find(|s| s.id == track)
                        && let Some(i) = &mut strip.inst
                    {
                        i.set_param(index, value, false);
                    }
                }
            }
        }
    }

    /// Each track's notes go through its effects; then its layers hear what came of it.
    pub(in crate::audio) fn note_effects(&mut self, set: &Set, block: Block) {
        let Block { b0, per_frame, n, .. } = block;
        let at = At { beat: b0, per_frame, n: n as u32, clock: self.clock };
        for layers in [false, true] {
            for i in 0..self.strips.len() {
                let Some(t) = set.track(self.strips[i].id) else { continue };
                if t.hears.is_some() != layers {
                    continue;
                }
                let from = set.source(t.id).and_then(|s| self.strips.iter().position(|x| x.id == s.id));
                // What another's plugins make isn't made yet: that joins as it plays.
                let made = t.hears.is_some_and(|h| h.made) && from.is_some();
                if let (Some(h), Some(k), false) = (t.hears, from, made) {
                    self.hear_layer(i, k, h);
                }
                let s = &mut self.strips[i];
                let other = std::mem::replace(&mut s.hears, t.hears) != t.hears;
                if (s.chain.changed(&t.note_fx) || other)
                    && let Some(i) = &mut s.inst
                {
                    i.all_notes_off();
                }
                if !made && (!t.note_fx.is_empty() || !s.inbox.is_empty()) {
                    s.inbox.extend_from_slice(&s.events);
                    let out = s.chain.run(&t.note_fx, &s.inbox, at, self.playing);
                    s.events.clear();
                    s.events.extend(out.iter().take(1024));
                    s.inbox.clear();
                }
            }
        }
        // Keys a layer plays instead.
        for s in &mut self.strips {
            s.leaves = set
                .layers(s.id)
                .filter_map(|l| l.hears.filter(|h| h.instead && !h.made))
                .fold(0, |m, h| (h.low..=h.high.min(127)).fold(m, |m, k| m | 1 << k));
        }
    }

    /// Track `i` plays what track `k` does, if it's within what it listens for.
    pub(in crate::audio) fn hear_layer(&mut self, i: usize, k: usize, h: Hears) {
        let there = std::mem::take(&mut self.strips[k].events);
        let moves = std::mem::take(&mut self.strips[k].moves);
        let s = &mut self.strips[i];
        for e in there.iter().filter(|e| e.key >= h.low && e.key <= h.high) {
            // A key coming up is always heard: it does no harm.
            let key = e.key as i32 + h.transpose as i32;
            let hard = !e.on || (e.velocity >= h.soft - 1e-3 && e.velocity <= h.hard + 1e-3);
            if hard && (0..=127).contains(&key) && s.events.len() < s.events.capacity() {
                s.events.push(Event { key: key as u8, ..*e });
            }
        }
        s.events.sort_by_key(|e| (e.frame, e.on));
        for m in &moves {
            if s.moves.len() < s.moves.capacity() && !s.moves.iter().any(|x| x.0 == m.0) {
                s.moves.push(*m);
            }
        }
        self.strips[k].events = there;
        self.strips[k].moves = moves;
    }

    /// What's being recorded, a frame of each track in turn.
    pub(in crate::audio) fn send_recording(&mut self, set: &Set, plan: &Plan, block: Block) {
        let w = self.inputs;
        let Block { b0, n, .. } = block;
        if !self.rec_started {
            self.rec_started = true;
            self.shared.rec_from.store(b0.to_bits(), Ordering::Relaxed);
        }
        let from = self.recorded.ids.map(|id| {
            let from = set.track(id).map(|t| t.from).unwrap_or_default();
            let slot = if let From::Track(t) | From::Out(t, _) = from { plan.slot_of(t) } else { None };
            let slot = slot.filter(|s| *s < MAX_SLOTS);
            let sound = slot.and_then(|s| match from {
                From::Out(_, k) => self.strips.get(s)?.out(k as usize),
                _ => Some(&self.bufs[s][..]),
            });
            (from, sound)
        });
        let k = self.recorded.n;
        for (i, all) in self.raw[..n * w].chunks_exact(w).enumerate() {
            // All of them or none: a frame short would swap tracks from there on.
            if self.audio_out.slots() < 2 * k {
                break;
            }
            for (from, sound) in &from[..k] {
                let (l, r) = match sound {
                    Some(s) => (s[2 * i], s[2 * i + 1]),
                    None => heard(all, *from),
                };
                let _ = self.audio_out.push(l);
                let _ = self.audio_out.push(r);
            }
        }
    }

    /// On to the next block, wherever that is.
    pub(in crate::audio) fn go_on(&mut self, set: &Set, block: Block, then: Then) {
        let Then { boundary, wrap, sliding } = then;
        let Block { b0, n, .. } = block;
        let (_, bar_start, bar_len) = time::bar_of(set, b0.max(0.0));
        if let Some(to) = self.launch
            && boundary.is_some_and(|b| (b - (bar_start + bar_len)).abs() < 1e-6)
        {
            // A launched section starts on the bar.
            self.launch = None;
            let from = bar_start + bar_len;
            self.release(Some((from, to)));
            self.pending.clear();
            self.jump(from, to);
        } else if wrap {
            self.rounds = self.rounds.wrapping_add(1);
            if self.recording_now() {
                self.pass += 1;
                // Begun part-way round, it's all of it from now on.
                self.record = self.record.map(|r| r.min(set.loop_start));
            }
            self.release(Some((set.loop_end, set.loop_start)));
            self.pending.retain(|e| e.beat() < set.loop_end);
            self.jump(set.loop_end, set.loop_start);
        } else if let Some(b) = boundary {
            // A tempo change or the record point: count from it exactly.
            self.jump(b, b);
        } else if sliding {
            self.jump(block.b1, block.b1);
        } else {
            self.since += n as u64;
        }
    }
}
