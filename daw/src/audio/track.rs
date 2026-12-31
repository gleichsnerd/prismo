// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! One track's block: its notes or recordings, its effects and its fader, on whichever thread gets it.

use super::*;

/// Playing one track's block, on whichever thread gets it.
///
/// The plan's graph decides who runs when, and that's what makes this sound: a track writes only
/// its own strip, `bufs` and `pre`, and reads another's only when the graph has an edge between
/// them (it pulls from it, or listens to it), so never while that other one is playing.
#[derive(Clone, Copy)]
pub(super) struct Job<'a> {
    pub(super) set: &'a Set,
    pub(super) plan: &'a Plan,
    pub(super) pool: &'a Pool,
    pub(super) b0: f64,
    pub(super) per_frame: f64,
    pub(super) n: usize,
    pub(super) bpm: f32,
    pub(super) now: crate::wire::Now,
    pub(super) past: &'a Past,
    pub(super) clock: u64,
    pub(super) rate: f64,
    pub(super) lead: f64,
    pub(super) playing: bool,
    /// What's played or sung now is being recorded onto the timeline.
    pub(super) retaking: bool,
    /// Counting in: the song's silent till it records.
    pub(super) counting: bool,
    pub(super) watch: u64,
    pub(super) input: &'a [f32],
    pub(super) inputs: usize,
    pub(super) shared: &'a Shared,
    pub(super) strips: *mut Strip,
    pub(super) bufs: *mut Vec<f32>,
    pub(super) pre: *mut Vec<f32>,
    /// How many of each of those there are.
    pub(super) slots: usize,
}

unsafe impl Sync for Job<'_> {}

/// A track's faders.
pub(super) struct Levels {
    pub(super) volume: f32,
    pub(super) pan: f32,
    pub(super) sends: [f32; MAX_SENDS],
}

impl Levels {
    /// The one that something moves, if it's one of these.
    fn of(&mut self, moves: &Moves) -> Option<&mut f32> {
        match moves {
            Moves::Volume => Some(&mut self.volume),
            Moves::Pan => Some(&mut self.pan),
            Moves::Send(k) => self.sends.get_mut(*k),
            _ => None,
        }
    }
}

/// Where the song is at a beat, as plugins are told. (`per_frame`: how fast it's going, if it is.)
pub(super) fn where_at(set: &Set, beat: f64, per_frame: Option<f64>, rate: f64) -> crate::wire::Now {
    let (bars, bar, _) = time::bar_of(set, beat.max(0.0));
    let (num, den) = time::meter_at_bar(set, bars);
    crate::wire::Now {
        // As it really goes, with somebody else's beat to keep to.
        tempo: per_frame.map_or_else(|| time::tempo_at(set, beat), |p| p * 60.0 * rate),
        beat,
        per_frame: per_frame.unwrap_or(0.0),
        bar,
        bars: bars as i32,
        num: num as u16,
        den: den as u16,
        playing: per_frame.is_some() as u32,
    }
}

impl Job<'_> {
    /// The same block for sound that's this late: what it goes through is where it was then.
    fn late(&self, by: usize) -> Self {
        let Some(was) = self.past.at(self.clock.saturating_sub(by as u64)).filter(|_| by > 0) else { return *self };
        Job {
            b0: was.beat,
            lead: was.lead,
            bpm: time::tempo_at(self.set, was.beat) as f32,
            now: where_at(self.set, was.beat, self.playing.then_some(self.per_frame), self.rate),
            ..*self
        }
    }

    /// Another slot's block, before its fader or after.
    pub(super) fn other(&self, of: *mut Vec<f32>, k: usize) -> &[f32] {
        assert!(k < self.slots);
        unsafe { &(&*of.add(k))[..self.n * 2] }
    }

    /// Where the clip a track's playing puts one of its controls, 0 to 1 (None: it doesn't).
    pub(super) fn carried(&self, track: &Track, on: On, target: &crate::model::Target) -> Option<f32> {
        let at = |c: &Clip, into: f64| {
            let x = c.carries.iter().find(|x| x.target == *target)?;
            crate::model::along(&x.points, c.content_at(into))
        };
        match on {
            On::Song => {
                let now = |c: &&Clip| !c.mute && c.start <= self.b0 && self.b0 < c.start + c.length;
                track.clips.iter().rev().filter(now).find_map(|c| at(c, self.b0 - c.start))
            }
            On::Clip { clip, since } => {
                let s = track.slots.iter().find(|s| s.clip.id == clip)?;
                at(&s.clip, (self.b0 + self.lead - since).max(0.0))
            }
            On::Nothing => None,
        }
    }

    pub(super) fn play(&self, si: usize) {
        if si >= self.slots {
            return;
        }
        let started = std::time::Instant::now();
        let strip = unsafe { &mut *self.strips.add(si) };
        let buf = unsafe { &mut (&mut *self.bufs.add(si))[..self.n * 2] };
        let pre = unsafe { &mut (&mut *self.pre.add(si))[..self.n * 2] };
        buf.fill(0.0);
        self.track(si, strip, buf, pre);
        strip.cost = (strip.cost * 0.98).max(started.elapsed().as_secs_f32());
    }

    pub(super) fn track(&self, si: usize, strip: &mut Strip, buf: &mut [f32], pre: &mut [f32]) {
        let plan = self.plan;
        let slot = &plan.slots[si];
        let Some(track) = self.set.track(slot.id) else { return };
        // What's done to the sound is done when it's heard, and that can be later than it's played.
        let then = self.late(strip.behind);
        strip.begin(self.now, then.now);
        let behind = self.set.behind(track).and_then(|id| plan.slot_of(id)).filter(|k| *k < self.slots && *k != si);
        // The graph has it play before this one.
        let behind = behind.map(|k| unsafe { &*self.strips.add(k) });
        if let (Some(from), Some(h)) = (behind, track.hears) {
            self.hear_plugin(strip, track, from, h);
        }
        match slot.kind {
            Kind::Instrument => {
                // A vocoder's given what it speaks with, and puts its own sound in its place.
                if let Some(k) = slot.voice.filter(|k| *k != si && *k < self.slots) {
                    buf.copy_from_slice(self.other(self.pre, k));
                }
                self.play_notes(strip, track, buf);
            }
            Kind::Audio => {
                if self.playing && !(self.counting && strip.on == On::Song) {
                    self.play_recordings(strip, track, buf);
                }
                self.monitor(strip, track, behind, buf);
            }
            // A bus: what plays into it, and what's sent.
            _ => {
                self.gather(si, buf);
            }
        }

        // A source is moved as it's played, and then waits; a bus is given what's waited already.
        let source = matches!(slot.kind, Kind::Instrument | Kind::Audio);
        let modv = if source {
            self.modulate(si, strip, track, buf);
            self.move_instrument(slot, strip, track);
            strip.wait(buf);
            let mut modv = strip.modulated(self.clock);
            // One that follows another track hears that as late already.
            for (mi, m) in track.mods.iter().enumerate().take(MAX_MODS) {
                if matches!(m.source, Source::Follower { track: Some(id), .. } if id != track.id) {
                    modv[mi] = strip.modv[mi];
                }
            }
            modv
        } else {
            then.modulate(si, strip, track, buf);
            strip.modv
        };
        let levels = then.levels(slot, strip.on, track, &modv);
        then.run_effects(si, strip, track, &modv, buf);
        pre.copy_from_slice(buf);
        if slot.id == self.watch {
            strip.heard.extend(buf.chunks_exact(2).map(|f| 0.5 * (f[0] + f[1])));
        }

        self.fade(slot, strip, track, &levels, buf);
        let peak = |side: usize| buf.iter().skip(side).step_by(2).fold(0f32, |p, x| p.max(x.abs()));
        self.shared.meter(si, peak(0), peak(1));
    }

    /// The notes another track's plugin makes, played along with this one's own.
    pub(super) fn hear_plugin(&self, strip: &mut Strip, track: &Track, from: &Strip, h: Hears) {
        let (b0, per_frame, n) = (self.b0, self.per_frame, self.n);
        strip.inbox.extend_from_slice(&strip.events);
        for e in from.made().filter(|e| e.key >= h.low && e.key <= h.high) {
            let key = e.key as i32 + h.transpose as i32;
            let hard = !e.on || (e.velocity >= h.soft - 1e-3 && e.velocity <= h.hard + 1e-3);
            if hard && (0..=127).contains(&key) && strip.inbox.len() < strip.inbox.capacity() {
                strip.inbox.push(Event { frame: e.frame.min(n as u32 - 1), key: key as u8, ..*e });
            }
        }
        strip.inbox.sort_unstable_by_key(|e| (e.frame, e.on));
        let at = At { beat: b0, per_frame, n: n as u32, clock: self.clock };
        let out = strip.chain.run(&track.note_fx, &strip.inbox, at, self.playing);
        strip.events.clear();
        strip.events.extend(out.iter().take(1024));
        strip.inbox.clear();
    }

    pub(super) fn play_notes(&self, strip: &mut Strip, track: &Track, buf: &mut [f32]) {
        let n = self.n;
        let Some(inst) = &mut strip.inst else { return };
        for (ctl, v) in &strip.moves {
            inst.control(*ctl, *v);
        }
        for (key, what, v) in &strip.touches {
            inst.expression(*key, *what, *v);
        }
        let mut at = 0usize;
        for e in &strip.events {
            let f = e.frame as usize;
            if f > at {
                inst.render_add(&mut buf[at * 2..f * 2], f - at);
                at = f;
            }
            if !e.on {
                inst.note_off(e.key);
                continue;
            }
            if strip.leaves >> (e.key & 0x7f) & 1 == 1 {
                continue;
            }
            inst.note_on(e.key, e.velocity);
            // It starts where its bend does.
            for (_, what, v) in strip.touches.iter().filter(|t| t.0 == e.key) {
                inst.expression(e.key, *what, *v);
            }
        }
        if n > at {
            inst.render_add(&mut buf[at * 2..n * 2], n - at);
        }
        if let (Engine::Gear(g), crate::model::Instrument::Gear { hear: Some(from), .. }) =
            (&mut inst.engine, &track.instrument)
        {
            let sound = || self.input.chunks_exact(self.inputs).map(|all| heard(all, *from));
            g.back(sound());
            for (b, (l, r)) in buf.chunks_exact_mut(2).zip(sound()) {
                b[0] += l;
                b[1] += r;
            }
        }
    }

    pub(super) fn play_recordings(&self, strip: &mut Strip, track: &Track, buf: &mut [f32]) {
        let (set, pool) = (self.set, self.pool);
        let (b0, per_frame, n) = (self.b0, self.per_frame, self.n);
        let at = Span { b0, per_frame, n, rate: self.rate };
        if let Some((was, run, left)) = strip.tail.take() {
            // What it was playing, on its way out.
            let now = b0 + self.lead;
            play_audio(set, playing(set, track, was, self.lead), pool, at, buf);
            for (i, f) in buf.chunks_exact_mut(2).enumerate() {
                let g = (left as f32 - i as f32).max(0.0) / 256.0;
                f[0] *= g;
                f[1] *= g;
            }
            if left as usize > n && now - run < 1.0 {
                strip.tail = Some((was, run, left - n as u32));
            }
        }
        // What's being sung again isn't sung against the last try at it; something that's
        // been brought in to sing to is heard.
        let again = self.retaking && track.arm && strip.on == On::Song;
        let last_try = |c: &Clip| c.audio.as_ref().and_then(|a| set.sound(a.sound)).is_some_and(|s| s.recorded_here());
        let clips = playing(set, track, strip.on, self.lead).filter(|c| !again || !last_try(c.0));
        play_audio(set, clips, pool, at, buf);
    }

    /// What's coming into an audio track, to be heard as it's recorded.
    pub(super) fn monitor(&self, strip: &Strip, track: &Track, behind: Option<&Strip>, buf: &mut [f32]) {
        let set = self.set;
        let b0 = self.b0;
        if let From::Out(_, k) = track.from {
            // An output of another track's plugin: heard, but for where it's been
            // recorded here.
            let mut clips = playing(set, track, strip.on, self.lead);
            let own = self.playing && clips.any(|(_, start, long)| start <= b0 && b0 < start + long);
            if (track.arm || !own)
                && let Some(out) = behind.and_then(|s| s.out(k as usize))
            {
                for (b, x) in buf.iter_mut().zip(out) {
                    *b += x;
                }
            }
        } else if track.arm {
            for (b, all) in buf.chunks_exact_mut(2).zip(self.input.chunks_exact(self.inputs)) {
                let (l, r) = heard(all, track.from);
                b[0] += l;
                b[1] += r;
            }
        }
    }

    /// What plays into a bus, and what's sent to it.
    pub(super) fn gather(&self, si: usize, buf: &mut [f32]) {
        let plan = self.plan;
        let n = self.n;
        for p in &plan.pulls[si] {
            match *p {
                Pull::Out(k) => {
                    for (a, x) in buf.iter_mut().zip(self.other(self.bufs, k)) {
                        *a += x;
                    }
                }
                Pull::Send(k, send) => {
                    let ((from, to), before) =
                        unsafe { ((*self.strips.add(k)).ramps[send], plan.slots[k].sends[send].1) };
                    let src = self.other(if before { self.pre } else { self.bufs }, k);
                    for (i, (a, x)) in buf.iter_mut().zip(src).enumerate() {
                        *a += x * (from + (to - from) * ((i / 2 + 1) as f32 / n as f32));
                    }
                }
            }
        }
    }

    /// Where each of the track's modulators is, at the block's start.
    pub(super) fn modulate(&self, si: usize, strip: &mut Strip, track: &Track, buf: &[f32]) {
        let slot = &self.plan.slots[si];
        let plan = self.plan;
        let (b0, n) = (self.b0, self.n);
        let dt = n as f32 / self.rate as f32;
        for (mi, m) in track.mods.iter().enumerate().take(MAX_MODS) {
            strip.modv[mi] = match m.source {
                Source::Lfo { .. } | Source::Steps { .. } | Source::Wish { .. } => m.lfo_at(b0).unwrap_or(0.0),
                Source::Follower { track: from, attack, release, gain } => {
                    // This track's own sound so far, or another's (the last block of it).
                    let src: &[f32] = match from.and_then(|id| plan.slot_of(id)) {
                        Some(k) if k != si && k < self.slots => self.other(self.pre, k),
                        _ => buf,
                    };
                    let peak = src.iter().fold(0f32, |a, x| a.max(x.abs())) * db(gain);
                    let env = &mut strip.envs[mi];
                    let t = if peak > env.level { attack } else { release };
                    let k = (-dt / t.max(1e-4)).exp();
                    env.level = peak.min(1.0) + (env.level - peak.min(1.0)) * k;
                    env.level
                }
                Source::Envelope { attack, decay, sustain, release } => {
                    let env = &mut strip.envs[mi];
                    for e in &strip.events {
                        env.note(e.on);
                    }
                    env.step((attack, decay, sustain, release), dt)
                }
                // As it's turned, or as what's drawn for it says.
                Source::Knob { value } => {
                    let drawn = slot.lanes.iter().find(|(_, x)| *x == Moves::Knob(mi));
                    let drawn = drawn.and_then(|(li, _)| track.automation.get(*li)?.at(b0));
                    let clip = slot.carries.iter().find(|c| c.moves == Moves::Knob(mi));
                    let clip = clip.and_then(|c| self.carried(track, strip.on, &c.target));
                    let to = clip.or(drawn).unwrap_or(value);
                    // Smoothly: a turned knob comes in steps.
                    let env = &mut strip.envs[mi];
                    env.level =
                        if env.held > 0 { env.level + (to - env.level) * (1.0 - (-dt / 0.012).exp()) } else { to };
                    env.held = 1;
                    env.level
                }
            };
        }
    }

    /// The instrument's own controls: as what's drawn says, then what the clip says, then moved by the
    /// modulators.
    pub(super) fn move_instrument(&self, slot: &Slot, strip: &mut Strip, track: &Track) {
        let Strip { inst: Some(inst), auto, modv, on, .. } = strip else { return };
        for (li, moves) in &slot.lanes {
            let Moves::Instrument(index) = moves else { continue };
            let Some(v) = track.automation.get(*li).and_then(|l| l.at(self.b0)) else { continue };
            match auto.iter_mut().find(|(i, _)| i == index) {
                Some((_, last)) if *last == v => continue,
                Some((_, last)) => *last = v,
                None => {
                    if auto.len() < auto.capacity() {
                        auto.push((*index, v));
                    }
                }
            }
            inst.set_param(*index, v, false);
        }
        for c in &slot.carries {
            let Moves::Instrument(index) = &c.moves else { continue };
            // With none playing it goes back to where it's set.
            let v = self.carried(track, *on, &c.target).map(|v| c.lo + (c.hi - c.lo) * v);
            let Some(v) = v.or((!c.lane).then_some(c.base)) else { continue };
            let known = auto.iter().position(|(i, _)| i == index);
            if known.map_or(v != c.base, |i| auto[i].1 != v) {
                match known {
                    Some(i) => auto[i].1 = v,
                    None if auto.len() < auto.capacity() => auto.push((*index, v)),
                    None => {}
                }
                inst.set_param(*index, v, false);
            }
        }
        for r in &slot.mods {
            let Moves::Instrument(index) = r.moves else { continue };
            let by = r.depth * modv.get(r.m).copied().unwrap_or(0.0);
            let base = auto.iter().find(|(i, _)| *i == index).map_or(r.base, |(_, v)| *v);
            inst.set_param(index, r.range.moved(base, by), false);
        }
    }

    /// The faders as they are at the block's start: as they're set, then as what's drawn says, then what the
    /// clip says, then moved by the modulators.
    pub(super) fn levels(&self, slot: &Slot, on: On, track: &Track, modv: &[f32]) -> Levels {
        let mut at = Levels { volume: track.volume, pan: track.pan, sends: [0.0; MAX_SENDS] };
        for (level, send) in at.sends.iter_mut().zip(&track.sends) {
            *level = send.level;
        }
        for (li, moves) in &slot.lanes {
            let Some(v) = track.automation.get(*li).and_then(|l| l.at(self.b0)) else { continue };
            if let Some(level) = at.of(moves) {
                *level = v;
            }
        }
        // What the clip that's playing moves, over that.
        for c in &slot.carries {
            if let Some(level) = at.of(&c.moves)
                && let Some(v) = self.carried(track, on, &c.target)
            {
                *level = c.lo + (c.hi - c.lo) * v;
            }
        }
        for r in &slot.mods {
            if let Some(level) = at.of(&r.moves) {
                *level = r.range.moved(*level, r.depth * modv.get(r.m).copied().unwrap_or(0.0));
            }
        }
        at
    }

    pub(super) fn run_effects(&self, si: usize, strip: &mut Strip, track: &Track, modv: &[f32], buf: &mut [f32]) {
        let slot = &self.plan.slots[si];
        let (b0, bpm) = (self.b0, self.bpm);
        let at = crate::effects::At { bpm, beat: self.playing.then_some(b0), step: bpm as f64 / 60.0 / self.rate };
        let mut open: Option<Side> = None;
        for i in 0..strip.devs.len() {
            let id = strip.devs[i].0;
            let Some(di) = track.devices.iter().position(|d| d.id == id) else { continue };
            let d = &track.devices[di];
            // Back to one sound, at the first that's for all of it.
            if d.part.is_none()
                && let Some(s) = open.take()
            {
                s.close(&mut strip.devs, &mut strip.sides, buf);
            }
            let side = match (&open, d.part) {
                (_, None) => None,
                (Some(s), Some(k)) if s.on && (k as usize) < s.parts => Some(k as usize),
                _ => continue,
            };
            // What it works on: all of the sound, or its part.
            let buf: &mut [f32] = match side {
                Some(k) => &mut strip.sides[k][..self.n * 2],
                None => &mut *buf,
            };
            let dev = &mut strip.devs[i].1;
            if id == self.watch {
                strip.heard.extend(buf.chunks_exact(2).map(|f| 0.5 * (f[0] + f[1])));
            }
            if !d.on {
                if d.kind == "split" {
                    open = Some(Side { at: i, on: false, parts: 0, params: [0.0; 7] });
                }
                continue;
            }
            let np = d.params.len().min(strip.params.len());
            let params = &mut strip.params[..np];
            params.copy_from_slice(&d.params[..np]);
            self.set_device(slot, track, strip.on, modv, di, params);
            let key = match slot.keys.get(di).copied().flatten() {
                Some(k) if k != si && k < self.slots => Some(self.other(self.pre, k)),
                _ => None,
            };
            if let Some(s) = dev.split() {
                if np >= 7 {
                    s.part(buf, params);
                    // Lent to the strip while what's in the parts runs.
                    std::mem::swap(&mut s.sides, &mut strip.sides);
                    let parts = crate::effects::parts(params).len();
                    open = Some(Side { at: i, on: true, parts, params: std::array::from_fn(|k| params[k]) });
                }
                continue;
            }
            if let Some(o) = dev.outside() {
                if np >= 6 {
                    let from = crate::effects::Outside::from(params);
                    o.process(buf, params, self.input.chunks_exact(self.inputs).map(|all| heard(all, from)));
                }
                continue;
            }
            dev.process(buf, params, key, at);
            if id == self.watch {
                store(&self.shared.reduction, dev.reduction());
            }
        }
        if let Some(s) = open {
            s.close(&mut strip.devs, &mut strip.sides, buf);
        }
    }

    /// An effect's settings: over how they're set, what's drawn, what the clip says, and the modulators.
    pub(super) fn set_device(&self, slot: &Slot, track: &Track, on: On, modv: &[f32], di: usize, params: &mut [f32]) {
        let (b0, np) = (self.b0, params.len());
        for (li, moves) in &slot.lanes {
            if let Moves::Device(k, p) = moves
                && *k == di
                && *p < np
                && let Some(v) = track.automation.get(*li).and_then(|l| l.at(b0))
            {
                params[*p] = v;
            }
        }
        for c in &slot.carries {
            if let Moves::Device(k, p) = c.moves
                && k == di
                && p < np
                && let Some(v) = self.carried(track, on, &c.target)
            {
                params[p] = c.lo + (c.hi - c.lo) * v;
            }
        }
        for r in &slot.mods {
            if let Moves::Device(k, p) = r.moves
                && k == di
                && p < np
            {
                params[p] = r.range.moved(params[p], r.depth * modv.get(r.m).copied().unwrap_or(0.0));
            }
        }
    }

    pub(super) fn fade(&self, slot: &Slot, strip: &mut Strip, track: &Track, levels: &Levels, buf: &mut [f32]) {
        let (set, n) = (self.set, self.n);
        // The sends' gains: the returns add this in themselves. One before the fader goes quiet
        // here with the track; one after it is quiet already.
        for (k, (_, before)) in slot.sends.iter().enumerate().take(MAX_SENDS) {
            let g = if *before && !slot.audible { 0.0 } else { db(levels.sends[k]) };
            strip.ramps[k] = (if strip.sends[k].is_nan() { g } else { strip.sends[k] }, g);
            strip.sends[k] = g;
        }
        // The fader
        let target = if slot.audible {
            pan_gains(db(levels.volume) * track.crossed(set.crossfade), levels.pan)
        } else {
            [0.0; 2]
        };
        for c in 0..2 {
            let to = target[c];
            let from = if strip.gain[c].is_nan() { to } else { strip.gain[c] };
            for i in 0..n {
                let k = from + (to - from) * (i + 1) as f32 / n as f32;
                buf[i * 2 + c] *= k;
            }
            strip.gain[c] = to;
        }
    }
}
