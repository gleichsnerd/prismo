// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The player: what it's told to do, and each block of the song in turn.

use super::*;

pub struct Player {
    pub(super) rate: f64,
    pub(super) set: Arc<Set>,
    pub(super) plan: Arc<Plan>,
    pub(super) pool: Arc<Pool>,
    pub(super) strips: Vec<Strip>,
    pub(super) spare: Vec<Strip>,
    pub(super) bufs: Vec<Vec<f32>>,
    /// Each track's sound before its fader: what a sidechain hears.
    pub(super) pre: Vec<Vec<f32>>,
    pub(super) input: Vec<f32>,
    /// The playhead: a beat, and frames played since it (so it never drifts).
    pub(super) anchor: f64,
    pub(super) since: u64,
    pub(super) playing: bool,
    /// Recording from this beat (count-in before it).
    pub(super) record: Option<f64>,
    /// Whether there's a click till that.
    pub(super) counts: bool,
    /// The click goes on past the count, for this take.
    pub(super) click: bool,
    /// Where to jump at the next bar line.
    pub(super) launch: Option<f64>,
    /// Times round the loop while recording.
    pub(super) pass: u32,
    /// Times round the loop (for notes' chance).
    pub(super) rounds: u32,
    /// A sound being previewed, and how far in (frames).
    pub(super) preview: Option<(Arc<crate::pool::Audio>, usize)>,
    /// What only whoever's playing hears, if it goes somewhere of its own: sounds tried out,
    /// the click, and tracks picked to be listened to.
    pub(super) cue: Option<Producer<f32>>,
    pub(super) cue_buf: Vec<f32>,
    /// The Studio's tune, how far in it is (beats), and the notes of it still sounding.
    pub(super) tune: Option<crate::studio::Looped>,
    pub(super) tune_at: f64,
    pub(super) tune_held: Vec<(u8, f64)>,
    /// The Studio's tape and the machine it's on, and a sample being taken.
    pub(super) tape: Option<Box<crate::tape::Tape>>,
    pub(super) deck: crate::tape::Deck,
    pub(super) take: Option<Arc<crate::tape::Layer>>,
    pub(super) catch: Option<Box<Catching>>,
    /// MPE input, and the note each channel is playing.
    pub(super) mpe: bool,
    pub(super) mpe_key: [Option<u8>; 16],
    /// The set's slowest path, in frames.
    pub(super) latency: usize,
    /// Where the song was, for sound that's still on its way out.
    pub(super) past: Past,
    /// The click, as late as the song is.
    pub(super) click_line: Vec<f32>,
    pub(super) click_at: usize,
    pub(super) rec_started: bool,
    pub(super) click_left: u32,
    pub(super) click_phase: f32,
    pub(super) click_accent: bool,
    pub(super) watch: u64,
    pub(super) focus: u64,
    pub(super) pedal: bool,
    /// Keys let go of that the pedal holds, a bit each.
    pub(super) kept: u128,
    pub(super) loudness: devices::Loudness,
    pub(super) commands: Consumer<Command>,
    pub(super) trash: Producer<Garbage>,
    pub(super) notes_out: Producer<RecNote>,
    pub(super) heard_out: Producer<Heard>,
    pub(super) turned_out: Producer<Turned>,
    /// Add to the song's beat for beats played.
    pub(super) lead: f64,
    /// Frames since it was made.
    pub(super) clock: u64,
    pub(super) audio_out: Producer<f32>,
    pub(super) tap: Producer<f32>,
    pub(super) input_in: Option<Consumer<f32>>,
    /// How many inputs that has, and with the network's; and this block of them all.
    pub(super) card: usize,
    pub(super) inputs: usize,
    pub(super) raw: Vec<f32>,
    pub(super) recorded: Recorded,
    pub(super) midi_in: Option<Consumer<[u8; 4]>>,
    pub(super) bluetooth_in: Option<Consumer<[u8; 4]>>,
    /// Which keyboard what's being played now comes from (0: none in particular).
    pub(super) who: u8,
    /// Gear that keeps the song's time.
    pub(super) beats: Vec<crate::gear::Beat>,
    /// Whoever it's keeping time with, and how much faster than the song's own tempo they are.
    pub(super) follow: Option<Box<crate::together::Follow>>,
    /// What's heard over the network, and what's shared (each a track's, or 0: the whole song).
    pub(super) nets: [Option<Box<Sound>>; NETS],
    pub(super) sinks: Vec<(u64, Box<Sink>)>,
    /// When what's played now is heard, if it's in time with others.
    pub(super) heard_at: Option<std::time::Instant>,
    pub(super) ratio: f64,
    pub(super) script_in: Option<Consumer<crate::script::Played>>,
    /// Script events waiting for their beat.
    pub(super) pending: Vec<crate::script::Played>,
    pub(super) shared: Arc<Shared>,
    /// The other cores' threads, if it has any.
    pub(super) cores: Option<Cores>,
    /// Use every core whatever the load (rendering offline, there's no time to keep to).
    pub(super) flat_out: bool,
    /// How much of the block's time the tracks take, added up (falling slowly).
    pub(super) work: f32,
    /// The tracks to begin with, heaviest first.
    pub(super) first: Vec<usize>,
}

/// A stretch of the song that's played at once, and the frames its beats land on: the first at or after
/// each, counted from the anchor.
#[derive(Clone, Copy)]
pub(super) struct Block {
    /// The beats it's from and to.
    pub(super) b0: f64,
    pub(super) b1: f64,
    pub(super) per_frame: f64,
    pub(super) n: usize,
    /// The beat that's counted from, and how many frames it's been since.
    pub(super) anchor: f64,
    pub(super) f0: i64,
}

impl Block {
    pub(super) fn frame(&self, beat: f64) -> i64 {
        ((beat - self.anchor) / self.per_frame - 1e-7).ceil() as i64
    }

    pub(super) fn end(&self) -> i64 {
        self.f0 + self.n as i64
    }

    pub(super) fn has(&self, beat: f64) -> bool {
        (self.f0..self.end()).contains(&self.frame(beat))
    }

    /// How far into the block, for a beat that's in it.
    pub(super) fn offset(&self, beat: f64) -> u32 {
        (self.frame(beat) - self.f0).clamp(0, self.n as i64 - 1) as u32
    }
}

/// What comes after a block.
pub(super) struct Then {
    /// The beat it was cut short at.
    pub(super) boundary: Option<f64>,
    /// It goes back round the loop.
    pub(super) wrap: bool,
    /// The speed's changing all the while, so the next is counted afresh.
    pub(super) sliding: bool,
}

/// A chance from 0 to 1: the same for a note each time round the clip, and a new one the next time round
/// the song.
pub(super) fn roll(clip: u64, note: usize, song_round: u32, clip_round: u32) -> f32 {
    let mix = clip ^ (note as u64) << 20 ^ (song_round as u64) << 40 ^ (clip_round as u64) << 52;
    let mut h = mix.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    h ^= h >> 31;
    (h >> 40) as f32 / (1u64 << 24) as f32
}

impl Player {
    /// What there is of it in this block, to the frame.
    pub(super) fn caught(&mut self, c: &mut Catching, set: &Set, plan: &Plan, run: f64, per_frame: f64, n: usize) {
        let to = f64::from_bits(c.to.load(Ordering::Relaxed));
        let from = set.track(c.track).map(|t| t.from).unwrap_or_default();
        let slot = if let From::Track(t) | From::Out(t, _) = from { plan.slot_of(t) } else { None };
        let slot = slot.filter(|s| *s < MAX_SLOTS);
        let sound = slot.and_then(|s| match from {
            From::Out(_, k) => self.strips.get(s)?.out(k as usize),
            _ => Some(&self.bufs[s][..]),
        });
        // It comes later than it's meant.
        let late = self.shared.late(from) * self.rate;
        let frame = |b: f64| (((b - run) / per_frame + late - 1e-6).ceil().max(0.0) as usize).min(n);
        let w = self.inputs;
        for i in frame(c.from)..frame(to) {
            if c.out.slots() < 2 {
                break;
            }
            let (l, r) = match sound {
                Some(s) => (s[2 * i], s[2 * i + 1]),
                None => heard(&self.raw[i * w..(i + 1) * w], from),
            };
            let _ = c.out.push(l);
            let _ = c.out.push(r);
        }
    }

    pub(super) fn throw(&mut self, g: Garbage) {
        // A full trash ring means the UI hasn't collected in a long while: drop it here
        // rather than block (it frees, but only in that rare case).
        let _ = self.trash.push(g);
    }

    /// Play on this many cores (the calling thread's is one). Makes threads: not for the audio
    /// thread. `flat_out`: always use them all, rather than as many as the load asks for.
    /// Send what isn't part of the song somewhere of its own (stereo, at the player's rate).
    pub fn listen_apart(&mut self, to: Producer<f32>) {
        self.cue = Some(to);
    }

    pub fn use_cores(&mut self, cores: usize, flat_out: bool) {
        self.cores = (cores > 1).then(|| Cores::new(cores - 1, MAX_SLOTS + 1));
        self.flat_out = flat_out;
    }

    /// Going at somebody else's pace, not just the song's.
    pub(super) fn follow_now(&self) -> bool {
        self.playing && self.ratio != 1.0
    }

    /// The playhead, in beats.
    pub fn beat(&self) -> f64 {
        self.anchor + self.since as f64 * time::tempo_at(&self.set, self.anchor) / 60.0 / self.rate
    }

    /// Delay compensation: every source held back so that its sound, through its own chain and
    /// the groups it plays into, reaches the master as late as the slowest path's; and those that
    /// are to be played later or earlier than they're written, by as much more or less. (Returns
    /// are left as they are.)
    pub(super) fn compensate(&mut self, set: &Set, plan: &Plan) {
        // How late each one's instrument makes it, and its effects.
        let made = |s: &Strip| s.inst.as_ref().map_or(0, |i| i.latency());
        let mut own: Vec<(usize, usize)> = self
            .strips
            .iter_mut()
            .map(|s| {
                let devices = set.track(s.id).map_or(&[][..], |t| &t.devices[..]);
                (made(s), late(&mut s.devs, devices))
            })
            .collect();
        // An output of a plugin's as late as that makes it.
        for (i, t) in set.tracks.iter().enumerate().take(own.len()) {
            if t.kind == Kind::Audio
                && let Some(k) = set.behind(t).and_then(|id| self.strips.iter().position(|s| s.id == id))
            {
                own[i].0 += made(&self.strips[k]);
            }
        }
        // From its effects' beginning to the end.
        let path = |si: usize| -> usize {
            let mut l = own.get(si).map_or(0, |o| o.1);
            let mut at = plan.slots.get(si).and_then(|s| s.out);
            let mut d = 0;
            while let Some(g) = at {
                l += own.get(g).map_or(0, |o| o.1);
                at = plan.slots.get(g).and_then(|s| s.out);
                d += 1;
                if d > plan.slots.len() {
                    break;
                }
            }
            l
        };
        let shift = |si: usize| -> i64 {
            let ms = plan.slots.get(si).map_or(0.0, |s| set.shift_of(s.id));
            (ms as f64 / 1000.0 * self.rate).round() as i64
        };
        let source = |i: usize| matches!(plan.slots[i].kind, Kind::Instrument | Kind::Audio);
        // One that's early has all the others wait for it.
        let most = (0..plan.slots.len()).filter(|&i| source(i)).map(|i| (own[i].0 + path(i)) as i64 - shift(i)).max();
        let all = (path(plan.master()) as i64).max(most.unwrap_or(0));
        let playing = self.clock > 0;
        for (i, s) in self.strips.iter_mut().enumerate().take(plan.slots.len()) {
            let behind = (all + shift(i) - path(i) as i64).max(0) as usize;
            s.hold(if source(i) { behind.saturating_sub(own[i].0) } else { 0 }, playing);
            s.behind = if source(i) { own[i].0 + s.delay } else { behind };
            // Whoever records it has it where it's heard to be, early or late.
            if let Some((id, held)) = self.shared.held.get(i) {
                let late = all - (path(i) - own[i].1) as i64;
                id.store(s.id, Ordering::Relaxed);
                store(held, (late as f64 / self.rate) as f32);
            }
        }
        for (id, _) in self.shared.held.iter().skip(plan.slots.len()) {
            id.store(u64::MAX, Ordering::Relaxed);
        }
        let all = all as usize;
        self.latency = all;
        for (i, s) in self.strips.iter_mut().enumerate() {
            if let Some(Engine::Gear(g)) = s.inst.as_mut().map(|i| &mut i.engine) {
                g.behind((all as i64 + shift(i)).max(0) as usize);
            }
        }
        self.beats.iter_mut().for_each(|b| b.behind(all));
    }

    /// Frames the whole set's sound comes out late by (its slowest path).
    pub fn latency(&self) -> usize {
        self.latency
    }

    /// Count from `beat`: the song goes there from where it is.
    pub(super) fn rebase(&mut self, beat: f64) {
        self.jump(self.beat(), beat);
    }

    /// The same, from exactly `from` (a block's end).
    pub(super) fn jump(&mut self, from: f64, to: f64) {
        self.lead += from - to;
        self.anchor = to;
        self.since = 0;
        for n in self.strips.iter_mut().filter_map(|s| s.next.as_mut()) {
            // What was waiting for a bar the song didn't get to starts at the one it went to.
            if n.at >= from - 1e-6 && from != to {
                n.at = to + (n.at - from).max(0.0);
            }
        }
    }

    /// Beats played, whatever the song's done meanwhile.
    pub(super) fn run(&self) -> f64 {
        self.beat() + self.lead
    }

    /// The next time (in the song's beats) that this wait is over.
    pub(super) fn after(&self, w: Wait) -> f64 {
        let b = self.beat();
        let up = |step: f64| ((b / step - 1e-6).ceil() * step).max(b);
        match w {
            Wait::Now => b,
            Wait::Beats(x) => up(x.max(1.0 / 16.0)),
            Wait::Bar | Wait::Bars(_) => {
                let n = if let Wait::Bars(n) = w { n.max(1) } else { 1 };
                let (k, start, len) = time::bar_of(&self.set, b.max(0.0));
                if (b - start).abs() < 1e-6 && k % n == 0 {
                    return b;
                }
                start + len * (n - k % n) as f64
            }
        }
    }

    pub(super) fn grid(&mut self, g: Grid) {
        let set = self.set.clone();
        match g {
            Grid::Start { track, clip, now, stutter } => {
                let Some((_, slot)) = set.slot(clip) else { return };
                let at =
                    if now || !self.playing { self.beat() } else { self.after(slot.launch.wait.unwrap_or(set.wait)) };
                if let Some(s) = self.strips.iter_mut().find(|s| s.id == track) {
                    s.next = Some(Next { on: Some(clip), at, carry_on: slot.launch.carry_on, stutter });
                }
            }
            Grid::Stop { track, now } => {
                let at = if now || !self.playing { self.beat() } else { self.after(set.wait) };
                let turn = Next { on: None, at, carry_on: false, stutter: false };
                if let Some(s) = self.strips.iter_mut().find(|s| s.id == track) {
                    s.next = Some(turn);
                }
            }
            Grid::Join { track, clip, since } => {
                if let Some(i) = self.strips.iter().position(|s| s.id == track) {
                    self.strips[i].next = None;
                    self.turn(i, On::Clip { clip, since });
                }
            }
            Grid::Quiet | Grid::Song => {
                let on = if matches!(g, Grid::Song) { On::Song } else { On::Nothing };
                for i in 0..self.strips.len() {
                    self.strips[i].next = None;
                    self.turn(i, on);
                }
            }
        }
    }

    /// A track plays something else from here.
    pub(super) fn turn(&mut self, i: usize, on: On) {
        let (beat, run, playing, recording) = (self.beat(), self.run(), self.playing, self.recording_now());
        let s = &mut self.strips[i];
        if s.on == on {
            return;
        }
        // Its keys come up at once; a recording fades, so it doesn't click.
        let fx = through(&self.set, s.id);
        while let Some(h) = s.held.pop() {
            s.key(fx, h.key, 0.0, false);
        }
        s.tail = playing.then_some((s.on, run, 256));
        s.on = on;
        if recording {
            let into = if let On::Clip { since, .. } = on { run - since } else { 0.0 };
            let _ = self.turned_out.push(Turned { beat, track: s.id, on, into });
        }
    }

    /// When (in the song's beats) a track next turns to something else, by itself or because it
    /// was told to.
    pub(super) fn due(&self, i: usize, set: &Set) -> Option<f64> {
        let s = &self.strips[i];
        let own = match s.on {
            On::Clip { clip, since } => match set.slot(clip) {
                Some((_, slot)) => {
                    let start = since - self.lead;
                    let ends = slot.clip.looped.is_none().then_some(start + slot.clip.length);
                    let then = slot.launch.then.map(|t| start + t.after.max(0.25));
                    match (ends, then) {
                        (Some(a), Some(b)) => Some(a.min(b)),
                        (a, b) => a.or(b),
                    }
                }
                // It's been deleted
                None => Some(self.beat()),
            },
            _ => None,
        };
        match (own, s.next.map(|n| n.at)) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// Turn the tracks whose time has come.
    pub(super) fn turns(&mut self, set: &Set) {
        let (b, run) = (self.beat(), self.run());
        for i in 0..self.strips.len() {
            if self.due(i, set).is_none_or(|at| at > b + 1e-6) {
                continue;
            }
            let was = self.strips[i].on;
            if let Some(n) = self.strips[i].next.filter(|n| n.at <= b + 1e-6) {
                let on = match (n.on, was) {
                    (None, _) => On::Nothing,
                    (Some(clip), On::Clip { since, .. }) if n.carry_on => On::Clip { clip, since },
                    (Some(clip), _) => On::Clip { clip, since: run },
                };
                self.turn(i, on);
                self.strips[i].next = n.stutter.then(|| {
                    let w = n.on.and_then(|c| set.slot(c)).and_then(|(_, s)| s.launch.wait).unwrap_or(set.wait);
                    let step = match w {
                        Wait::Now => 0.25,
                        Wait::Beats(x) => x,
                        Wait::Bar => time::bar_of(set, b.max(0.0)).2,
                        Wait::Bars(k) => time::bar_of(set, b.max(0.0)).2 * k as f64,
                    };
                    Next { at: n.at + step.max(1.0 / 16.0), ..n }
                });
                continue;
            }
            // By itself: what follows it, or it's over.
            let On::Clip { clip, since } = was else { continue };
            let found = set.slot(clip);
            let go = found.and_then(|(_, s)| s.launch.then).filter(|t| run >= since + t.after.max(0.25) - 1e-6);
            let on = match (found, go) {
                (Some((t, slot)), Some(then)) => {
                    let mut h = (clip ^ (run * 1024.0) as u64 ^ self.clock).wrapping_mul(0x9E37_79B9_7F4A_7C15);
                    h ^= h >> 29;
                    let roll = (h >> 40) as f32 / (1u64 << 24) as f32;
                    if roll >= then.chance {
                        On::Clip { clip, since: run }
                    } else {
                        follow(set, t, slot, then.go, run, h)
                    }
                }
                _ => On::Nothing,
            };
            self.turn(i, on);
        }
    }

    pub(super) fn take_song(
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
    pub(super) fn keep_strips(&mut self, set: &Set, plan: &Plan, (mut instruments, mut devices): Engines) {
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

    pub(super) fn command(&mut self, c: Command) {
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
            Command::Record { from, count_in, clicks, tracks } => {
                self.counts = clicks;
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
    pub(super) fn live_note(&mut self, key: u8, velocity: f32, on: bool) {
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
    pub(super) fn keep(&mut self, any: bool, key: u8, velocity: f32, on: bool, what: Played) {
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
    pub(super) fn next_midi(&mut self) -> Option<[u8; 4]> {
        [&mut self.midi_in, &mut self.bluetooth_in].into_iter().flatten().find_map(|c| c.pop().ok())
    }

    pub(super) fn recording_now(&self) -> bool {
        let Some(from) = self.record else { return false };
        let b = self.beat();
        if b < from {
            return false;
        }
        !self.set.punch || (b >= self.set.loop_start && b < self.set.loop_end)
    }

    pub(super) fn release_all(&mut self) {
        self.release(None);
    }

    /// Let go of what's held; or, going round (from .. to), only what the song holds: the grid's
    /// clips play on, so their notes end where they were going to.
    pub(super) fn release(&mut self, round: Option<(f64, f64)>) {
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
    pub(super) fn tracks(&mut self, set: &Set, plan: &Plan, pool: &Pool, b0: f64, per_frame: f64, n: usize) {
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

    /// Let go of what the Studio's tune holds.
    pub(super) fn end_tune(&mut self) {
        let Some(t) = self.tune else { return };
        let fx = through(&self.set, t.track);
        if let Some(s) = self.strips.iter_mut().find(|s| s.id == t.track) {
            for (key, _) in self.tune_held.drain(..) {
                s.key(fx, key, 0.0, false);
            }
        }
        self.tune_held.clear();
    }

    /// This block's part of the Studio's tune. The song playing is enough to hear by, so it
    /// rests while that does.
    pub(super) fn play_tune(&mut self, per_frame: f64, n: usize) {
        let Some(t) = self.tune else { return };
        if self.playing {
            if !self.tune_held.is_empty() {
                self.end_tune();
            }
            self.tune_at = 0.0;
            return;
        }
        let Some(strip) = self.strips.iter_mut().find(|s| s.id == t.track) else { return };
        let (from, to) = (self.tune_at, self.tune_at + n as f64 * per_frame);
        let frame = |b: f64| (((b - from) / per_frame) as u32).min(n as u32 - 1);
        self.tune_held.retain(|(key, end)| {
            let over = *end < to;
            if over && strip.events.len() < strip.events.capacity() {
                strip.events.push(Event { frame: frame(*end), on: false, key: *key, velocity: 0.0 });
            }
            !over
        });
        let held = &mut self.tune_held;
        t.each(from, to, |key, start, length, velocity| {
            if strip.events.len() + 1 < strip.events.capacity() && held.len() < held.capacity() {
                // The same note again lets go of itself first.
                if let Some(i) = held.iter().position(|h| h.0 == key) {
                    held.swap_remove(i);
                    strip.events.push(Event { frame: frame(start), on: false, key, velocity: 0.0 });
                }
                strip.events.push(Event { frame: frame(start), on: true, key, velocity });
                held.push((key, start + length));
            }
        });
        self.tune_at = to;
    }

    /// One block of at most MAX_BLOCK frames, cut short at the loop end, a tempo change or
    /// where recording starts. Returns its length.
    pub(super) fn block(&mut self, out: &mut [f32]) -> usize {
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
    pub(super) fn next_block(&mut self, set: &Set, mut n: usize) -> (Block, Then) {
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

    pub(super) fn play_block(&mut self, out: &mut [f32]) -> usize {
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
    pub(super) fn read_input(&mut self, n: usize) {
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
    pub(super) fn schedule(&mut self, i: usize, set: &Set, block: Block) {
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
        for (clip, start, length) in playing(set, track, strip.on, self.lead) {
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
    pub(super) fn play_script(&mut self, block: Block) {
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
            if b < b0 - 0.25 {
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
    pub(super) fn note_effects(&mut self, set: &Set, block: Block) {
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
    pub(super) fn hear_layer(&mut self, i: usize, k: usize, h: Hears) {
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
    pub(super) fn send_recording(&mut self, set: &Set, plan: &Plan, block: Block) {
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

    pub(super) fn play_tape(&mut self, plan: &Plan, out: &mut [f32], n: usize) {
        if let Some(l) = &self.take {
            l.take(&self.input[..n * 2]);
        }
        if let Some(t) = &self.tape {
            let from: &[f32] = match plan.slot_of(t.track) {
                _ if t.mic => &self.input[..n * 2],
                Some(i) if i < MAX_SLOTS => &self.bufs[i][..n * 2],
                _ => &[],
            };
            self.deck.play(t, from, &mut out[..n * 2]);
        }
    }

    /// What's in the headphones: the tracks chosen for them, before their faders.
    pub(super) fn mix_cue(&mut self, set: &Set, plan: &Plan, n: usize) {
        self.cue_buf[..n * 2].fill(0.0);
        for (si, slot) in plan.slots.iter().enumerate().take(MAX_SLOTS) {
            if set.track(slot.id).is_some_and(|t| t.cue) {
                for (c, x) in self.cue_buf[..n * 2].iter_mut().zip(&self.pre[si]) {
                    *c += x;
                }
            }
        }
    }

    /// What's being tried in Browse, over the top. It isn't metered.
    pub(super) fn play_preview(&mut self, out: &mut [f32], n: usize) {
        let mut done = false;
        if let Some((a, at)) = &mut self.preview {
            let k = n.min(a.frames.saturating_sub(*at));
            let to = if self.cue.is_some() { &mut self.cue_buf[..] } else { &mut out[..] };
            for i in 0..k {
                to[2 * i] += a.data[2 * (*at + i)] * 0.7;
                to[2 * i + 1] += a.data[2 * (*at + i) + 1] * 0.7;
            }
            *at += k;
            done = *at >= a.frames;
        }
        if done && let Some((a, _)) = self.preview.take() {
            self.throw(Garbage::Sound(a));
        }
    }

    /// Always during a count-in.
    pub(super) fn play_click(&mut self, set: &Set, out: &mut [f32], block: Block) {
        let Block { b0, per_frame, n, .. } = block;
        let counting = self.counts && self.record.is_some_and(|r| b0 < r);
        if !self.playing {
            return;
        }
        let clicks = set.metronome || self.click || counting;
        let late = self.latency.min(self.click_line.len() - 1);
        let step = time::click_step(set, b0.max(0.0));
        let mut next = ((b0 - 1e-9) / step).ceil() * step;
        for i in 0..n {
            let b = b0 + i as f64 * per_frame;
            if clicks && b + 1e-9 >= next {
                let accent = if next < 0.0 {
                    next.rem_euclid(set.beats_per_bar.max(1) as f64).abs() < 1e-6
                } else {
                    (time::bar_of(set, next).1 - next).abs() < 1e-6
                };
                self.click_left = (0.03 * self.rate) as u32;
                self.click_phase = 0.0;
                self.click_accent = accent;
                next += time::click_step(set, next.max(0.0) + 1e-6);
            }
            let mut v = 0.0;
            if clicks && self.click_left > 0 {
                let hz = if self.click_accent { 1760.0 } else { 1320.0 };
                self.click_phase += hz / self.rate as f32;
                let env = self.click_left as f32 / (0.03 * self.rate) as f32;
                v = 0.25 * env * env * (self.click_phase * std::f32::consts::TAU).sin();
                self.click_left -= 1;
            }
            // With the song, which may be late.
            let (w, len) = (self.click_at, self.click_line.len());
            self.click_line[w] = v;
            let v = self.click_line[(w + len - late) % len];
            self.click_at = (w + 1) % len;
            let to = if self.cue.is_some() { &mut self.cue_buf[..] } else { &mut out[..] };
            to[i * 2] += v;
            to[i * 2 + 1] += v;
        }
    }

    /// On to the next block, wherever that is.
    pub(super) fn go_on(&mut self, set: &Set, block: Block, then: Then) {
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
