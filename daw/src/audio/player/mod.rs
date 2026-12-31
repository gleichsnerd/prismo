// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The player: what it's told to do, and each block of the song in turn.

mod beside;
mod block;
mod grid;
mod told;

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
}
