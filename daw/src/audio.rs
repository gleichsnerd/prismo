// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Playing a set. [`Player`] is the audio side: it holds a frozen copy of the set and the
//! [`Plan`] worked out from it, each track's running instrument and devices, and the sound
//! pool. Each block it schedules notes to the exact frame, plays audio clips, runs every
//! track's chain in the plan's order (sources, groups, returns, the master), applies
//! automation, and meters it all. Tracks that share no sound play at the same time, on as many
//! cores as it's given ([`crate::cores`]); the result is the same, to the bit, on one.
//!
//! The UI talks to it over a lock-free ring ([`Command`]) and reads the playhead and meters from
//! [`Shared`]; what it lets go of goes back over a second ring to be freed on the UI thread.
//! Recording comes back over two more: notes from the MIDI input, and audio from the sound
//! card's input. The same player renders offline, for bouncing, stems and the tests.

use crate::network::{NETS, Sink, Source as Sound};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use rtrb::{Consumer, Producer, RingBuffer};

use crate::cores::Cores;
use crate::devices;
use crate::instrument::{Engine, Expression, MAX_BLOCK, Running};
use crate::model::{Ctl, Go, Kind, Set, Source, Wait, along};
use crate::plan::{MAX_SENDS, Moves, Plan, Pull};
use crate::pool::Pool;
use crate::stretch::{self, Lie};
use crate::time;

/// The most tracks a set can have (the player's meters and buffers are made this big up front).
pub const MAX_SLOTS: usize = 256;
const MAX_DEVICES: usize = 32;
/// Modulators a track can have running.
pub const MAX_MODS: usize = 16;
/// The most delay compensation a strip gives, in frames.
const MAX_DELAY: usize = 16384;

/// How late a chain makes a sound: its effects one after another, and of a split's parts the
/// latest (the others are held to be as late). One that's off is passed by, and takes no time.
fn late(devs: &mut [(u64, devices::Running)], of: &[crate::model::Device]) -> usize {
    let mut all = 0;
    let mut i = 0;
    let d = |id: u64| of.iter().find(|d| d.id == id);
    while i < devs.len() {
        let from = i;
        let on = d(devs[from].0).is_some_and(|d| d.on);
        if on {
            all += devs[from].1.latency();
        }
        i += 1;
        if devs[from].1.split().is_some() {
            let mut by = [0; crate::effects::PARTS];
            while i < devs.len()
                && let Some(x) = d(devs[i].0)
                && let Some(k) = x.part
            {
                if let Some(b) = by.get_mut(k as usize)
                    && on
                    && x.on
                {
                    *b += devs[i].1.latency();
                }
                i += 1;
            }
            all += devs[from].1.split().map_or(0, |s| s.late(by));
        }
    }
    all
}

/// A split the chain's inside of.
struct Side {
    /// Which of the strip's devices it is.
    at: usize,
    /// One that's off is passed by, with all that's in it.
    on: bool,
    parts: usize,
    params: [f32; 7],
}

impl Side {
    fn close(self, devs: &mut [(u64, devices::Running)], sides: &mut Sides, buf: &mut [f32]) {
        if self.on
            && let Some(s) = devs[self.at].1.split()
        {
            std::mem::swap(&mut s.sides, sides);
            s.join(buf, &self.params);
        }
    }
}

type Sides = [Vec<f32>; crate::effects::PARTS];

/// An envelope modulator's state.
#[derive(Clone, Copy, Default)]
struct Env {
    level: f32,
    /// 0 resting, 1 rising, 2 falling to sustain, 3 released.
    stage: u8,
    held: i32,
}

impl Env {
    fn note(&mut self, on: bool) {
        if on {
            self.held += 1;
            self.stage = 1;
        } else {
            self.held = (self.held - 1).max(0);
            if self.held == 0 && self.stage != 0 {
                self.stage = 3;
            }
        }
    }
    fn step(&mut self, (a, d, s, r): (f32, f32, f32, f32), dt: f32) -> f32 {
        let s = s.clamp(0.0, 1.0);
        match self.stage {
            1 => {
                self.level += dt / a.max(1e-4);
                if self.level >= 1.0 {
                    self.level = 1.0;
                    self.stage = 2;
                }
            }
            2 => {
                self.level -= dt / d.max(1e-4) * (1.0 - s);
                if self.level <= s {
                    self.level = s;
                    if s <= 0.0 {
                        self.stage = 0;
                    }
                }
            }
            3 => {
                self.level -= dt / r.max(1e-4);
                if self.level <= 0.0 {
                    self.level = 0.0;
                    self.stage = 0;
                }
            }
            _ => {}
        }
        self.level
    }
}

/// What the UI asks of the player.
pub enum Command {
    /// Play this set from now on. New engines for tracks whose instrument changed and for
    /// devices it hasn't got yet (by id); instrument values to set (track, index, value).
    Song {
        set: Arc<Set>,
        plan: Arc<Plan>,
        instruments: Vec<(u64, Running)>,
        devices: Vec<(u64, devices::Running)>,
        values: Vec<(u64, usize, f32)>,
    },
    /// The sounds clips play.
    Pool(Arc<Pool>),
    /// One instrument parameter, now (a knob being turned).
    Value {
        track: u64,
        index: usize,
        value: f32,
    },
    Play,
    Stop,
    /// Move the playhead (beats).
    Seek(f64),
    /// Jump to a beat when the playhead reaches the next bar (launching a section).
    Launch(f64),
    /// The clip grid: start a clip, stop a track.
    Grid(Grid),
    /// MIDI input as MPE: each note on its own channel, with its own bend, pressure, slide.
    Mpe(bool),
    /// Hear a sound (the browser's preview) over everything; None stops it.
    Preview(Option<Arc<crate::pool::Audio>>),
    /// A tune over and over on a track, while the song's stopped (the Studio's); None ends it.
    Tune(Option<crate::studio::Looped>),
    /// What the Studio's tape is to do; None puts it away.
    Tape(Option<Box<crate::tape::Tape>>),
    /// The microphone onto this until it's full; None stops.
    Take(Option<Arc<crate::tape::Layer>>),
    /// A track's input from one beat played until another, for a square of the grid; None stops.
    Catch(Option<Box<Catching>>),
    /// One note's expression, for the armed tracks.
    Expression(u8, crate::instrument::Expression, f32),
    /// Play from `from - count_in` and record from `from`
    Record {
        from: f64,
        count_in: f64,
        /// With a click till then (or it's only the song, to come in on).
        clicks: bool,
        /// The audio tracks to record.
        tracks: Recorded,
    },
    /// The click for as long as this take goes on, whatever the song has it as.
    Click(bool),
    /// Sound a note on a track now (the piano roll's keys), and let it go.
    NoteOn {
        track: u64,
        key: u8,
        velocity: f32,
    },
    NoteOff {
        track: u64,
        key: u8,
    },
    /// A note from the MIDI input: armed instrument tracks play it (and record it), or the
    /// chosen one if none is armed.
    Live {
        key: u8,
        velocity: f32,
        on: bool,
    },
    /// The sustain pedal, from the MIDI input.
    Pedal(bool),
    /// The track the user has chosen: it plays from the MIDI input when none is armed.
    Focus(u64),
    /// The pitch wheel, pressure or another controller, from the MIDI input.
    Moved(Ctl, f32),
    /// The device whose input the window looks at (a tuner, a spectrum), or a track's output.
    Watch(u64),
    /// A MIDI input's raw messages, straight from its port (None: disconnect).
    Midi(Option<Consumer<[u8; 4]>>),
    /// The same, from a keyboard over Bluetooth (beside the wired one).
    Bluetooth(Option<Consumer<[u8; 4]>>),
    /// Gear to keep time for.
    Beats(Vec<crate::gear::Beat>),
    /// Somebody to keep time with.
    Follow(Option<Box<crate::together::Follow>>),
    /// Somebody's sound from the network, by its place in the set's list (None: no more).
    Hear(u8, Option<Box<Sound>>),
    /// A track's sound, or the whole song's (0), to the network (None: no more).
    Share(u64, Option<Box<Sink>>),
    /// What Wish's loops play, from the script thread.
    Script(Consumer<crate::script::Played>),
}

/// How many inputs of a sound card are heard at most, and how many tracks record at once.
pub const INPUTS: usize = 16;
/// How long a sound takes from the microphone to being given to Prismo, in microseconds.
pub static MICROPHONE: AtomicU32 = AtomicU32::new(0);
pub const RECORDED: usize = 24;

/// The audio tracks being recorded, in the order their sound comes back.
#[derive(Clone, Copy, Debug, Default)]
pub struct Recorded {
    ids: [u64; RECORDED],
    n: usize,
}

impl Recorded {
    pub fn of(set: &Set) -> Recorded {
        let mut r = Recorded::default();
        for t in set.tracks.iter().filter(|t| t.arm && t.kind == Kind::Audio).take(RECORDED) {
            r.ids[r.n] = t.id;
            r.n += 1;
        }
        r
    }
    pub fn ids(&self) -> &[u64] {
        &self.ids[..self.n]
    }
}

/// A frame of what a track records from the sound card, out of all its inputs.
fn heard(f: &[f32], from: crate::model::From) -> (f32, f32) {
    use crate::model::From;
    // The card's, then the network's.
    let card = f.len() - NETS * 2;
    let at = |i: u16| f[..card].get(i as usize).copied().unwrap_or(0.0);
    match from {
        From::Net(i) if (i as usize) < NETS => (f[card + i as usize * 2], f[card + i as usize * 2 + 1]),
        From::Net(_) => (0.0, 0.0),
        From::Main => (at(0), at(1)),
        From::One(i) => (at(i), at(i)),
        From::Pair(i) => (at(i), at(i + 1)),
        From::Track(_) | From::Out(..) => (0.0, 0.0),
    }
}

/// A track that plays nothing, where a clip's id is looked for.
pub const NOTHING: u64 = u64::MAX;

/// Something pressed in the clip grid.
#[derive(Clone, Copy, Debug)]
pub enum Grid {
    /// Start a clip on its track, when it's told to (`now`: at once). `held` ones start over at
    /// each wait until they're let go of.
    Start { track: u64, clip: u64, now: bool, stutter: bool },
    /// A clip that has in truth been playing since `since` (beats played): it goes on.
    Join { track: u64, clip: u64, since: f64 },
    /// A track stops, at the next wait.
    Stop { track: u64, now: bool },
    /// Every track is quiet until something on it is started.
    Quiet,
    /// Every track plays the song again.
    Song,
}

/// What a track plays.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum On {
    /// Its clips on the timeline.
    #[default]
    Song,
    Nothing,
    /// A clip from the grid, since `since` (beats played).
    Clip {
        clip: u64,
        since: f64,
    },
}

/// A track turning to something else while recording, for the timeline: at which beat, and how
/// far into the clip it was.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turned {
    pub beat: f64,
    pub track: u64,
    pub on: On,
    pub into: f64,
}

/// Something played on a keyboard, whether or not it's being recorded.
#[derive(Clone, Copy, Debug)]
pub struct Heard {
    /// Its beat: beats played, or if the song's stopped, seconds.
    pub note: RecNote,
    pub playing: bool,
}

#[derive(Clone, Copy, Debug)]
struct Next {
    on: Option<u64>,
    /// In the song's beats.
    at: f64,
    carry_on: bool,
    stutter: bool,
}

/// What was recorded from the MIDI input: a note's start or end, or a move beside the notes.
#[derive(Clone, Copy, Debug)]
pub struct RecNote {
    pub beat: f64,
    /// Which time round the loop it was played (0: the first).
    pub pass: u32,
    pub key: u8,
    /// How hard; for a move, where to.
    pub velocity: f32,
    pub on: bool,
    pub what: Played,
    /// The keyboard it came from.
    pub who: u8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Played {
    #[default]
    Note,
    /// A controller, for the track.
    Moved(Ctl),
    /// One key's own bend, pressure or slide.
    Touch(Expression),
}

/// What the player shows the UI.
pub struct Shared {
    beat: AtomicU64,
    playing: AtomicBool,
    recording: AtomicBool,
    /// Where audio recording began (beats).
    rec_from: AtomicU64,
    /// Each slot's peak, left and right (f32 bits), since the UI last took them.
    meters: Vec<[AtomicU32; 2]>,
    lufs: [AtomicU32; 3],
    /// The watched device's gain reduction.
    reduction: AtomicU32,
    /// How much of the block's time the last block took (0..1).
    load: AtomicU32,
    /// Beats played since it was started, whatever the song's done meanwhile.
    run: AtomicU64,
    /// Each slot's clip from the grid (0: the song, or NOTHING), the one it's to turn to (0: none,
    /// or NOTHING), and how many beats into its clip it is.
    grid: Vec<[AtomicU64; 3]>,
    /// How late what's recorded comes, in seconds: by the sound card, then each from the network.
    late: [AtomicU32; 1 + NETS],
}

impl Default for Shared {
    fn default() -> Self {
        Shared {
            beat: AtomicU64::new(0),
            playing: AtomicBool::new(false),
            recording: AtomicBool::new(false),
            rec_from: AtomicU64::new(0),
            meters: (0..MAX_SLOTS + 1).map(|_| [AtomicU32::new(0), AtomicU32::new(0)]).collect(),
            lufs: std::array::from_fn(|_| AtomicU32::new((-70f32).to_bits())),
            reduction: AtomicU32::new(0),
            load: AtomicU32::new(0),
            run: AtomicU64::new(0),
            grid: (0..MAX_SLOTS + 1).map(|_| std::array::from_fn(|_| AtomicU64::new(0))).collect(),
            late: std::array::from_fn(|_| AtomicU32::new(0)),
        }
    }
}

fn store(a: &AtomicU32, v: f32) {
    a.store(v.to_bits(), Ordering::Relaxed)
}
fn load(a: &AtomicU32) -> f32 {
    f32::from_bits(a.load(Ordering::Relaxed))
}

impl Shared {
    pub fn beat(&self) -> f64 {
        f64::from_bits(self.beat.load(Ordering::Relaxed))
    }
    /// Beats played since the start, whatever the song's done meanwhile.
    pub fn run(&self) -> f64 {
        f64::from_bits(self.run.load(Ordering::Relaxed))
    }
    /// What slot `i` plays from the grid (0: the song, NOTHING, or a clip), what it's about to
    /// (0: no change), and how far into its clip it is.
    pub fn grid(&self, i: usize) -> (u64, u64, f64) {
        let Some(g) = self.grid.get(i) else { return (0, 0, 0.0) };
        let [a, b, c] = std::array::from_fn(|k| g[k].load(Ordering::Relaxed));
        (a, b, f64::from_bits(c))
    }
    pub fn playing(&self) -> bool {
        self.playing.load(Ordering::Relaxed)
    }
    pub fn recording(&self) -> bool {
        self.recording.load(Ordering::Relaxed)
    }
    /// How long after it's meant a sound to be recorded is here, in seconds.
    pub fn late(&self, from: crate::model::From) -> f64 {
        use crate::model::From;
        let i = match from {
            From::Main | From::One(_) | From::Pair(_) => 0,
            From::Net(i) => 1 + i as usize,
            // Played here: it's never late.
            From::Track(_) | From::Out(..) => return 0.0,
        };
        self.late.get(i).map_or(0.0, |l| load(l) as f64)
    }
    pub fn rec_from(&self) -> f64 {
        f64::from_bits(self.rec_from.load(Ordering::Relaxed))
    }
    /// A slot's peak since last asked (and reset).
    pub fn take_meter(&self, slot: usize) -> (f32, f32) {
        match self.meters.get(slot) {
            Some(m) => {
                (f32::from_bits(m[0].swap(0, Ordering::Relaxed)), f32::from_bits(m[1].swap(0, Ordering::Relaxed)))
            }
            None => (0.0, 0.0),
        }
    }
    /// The master's loudness: momentary, short-term, integrated (LUFS).
    pub fn lufs(&self) -> (f32, f32, f32) {
        (load(&self.lufs[0]), load(&self.lufs[1]), load(&self.lufs[2]))
    }
    pub fn reduction(&self) -> f32 {
        load(&self.reduction)
    }
    pub fn load(&self) -> f32 {
        load(&self.load)
    }
    fn meter(&self, slot: usize, l: f32, r: f32) {
        if let Some(m) = self.meters.get(slot) {
            for (a, v) in m.iter().zip([l, r]) {
                let old = f32::from_bits(a.load(Ordering::Relaxed));
                if v > old {
                    a.store(v.to_bits(), Ordering::Relaxed);
                }
            }
        }
    }
}

use crate::notefx::{At, Chain, Key as Event};

#[derive(Clone, Copy)]
struct Held {
    key: u8,
    start: f64,
    end: f64,
}

/// Do a track's notes go through anything (its note effects, or on to its layers)?
fn through(set: &Set, id: u64) -> bool {
    set.track(id).is_some_and(|t| t.note_fx.iter().any(|f| f.on))
        || set.tracks.iter().any(|t| t.hears.is_some_and(|h| h.track == id && !h.made))
}

/// Is any instrument track armed?
fn any_armed(set: &Set) -> bool {
    set.tracks.iter().any(|t| t.arm && t.kind == Kind::Instrument)
}

/// Whether a track is one that a keyboard plays, by the keyboard: one that's been given to a
/// track plays that and no other, and such a track is played by nothing else on a wire.
pub fn takes_from(set: &Set, t: &crate::model::Track, who: u8) -> bool {
    let its = |t: &crate::model::Track| t.keyboard.as_deref().map(crate::bluetooth::number);
    match its(t) {
        Some(n) => who == 0 || n == who,
        None => who == 0 || !set.tracks.iter().any(|x| its(x) == Some(who)),
    }
}

/// Who's playing, and what they'd play: whether any track's armed, and the one that's chosen.
#[derive(Clone, Copy)]
struct Live {
    any: bool,
    focus: u64,
    who: u8,
}

/// Does this track play what comes from the MIDI input: the one that keyboard was given to; or
/// else the armed ones, or else the chosen one.
fn plays_live(set: &Set, l: Live, id: u64) -> bool {
    set.track(id).is_some_and(|t| {
        t.kind == Kind::Instrument
            && takes_from(set, t, l.who)
            && if t.keyboard.is_some() && l.who != 0 {
                true
            } else if l.any {
                t.arm
            } else {
                id == l.focus
            }
    })
}

/// Does it, or is it a layer of one that does?
fn along_live(set: &Set, l: Live, id: u64) -> bool {
    let made = set.track(id).and_then(|t| t.hears).is_some_and(|h| h.made);
    plays_live(set, l, id) || !made && set.source(id).is_some_and(|s| plays_live(set, l, s.id))
}

/// A track's state on the audio thread.
struct Strip {
    id: u64,
    inst: Option<Running>,
    devs: Vec<(u64, devices::Running)>,
    events: Vec<Event>,
    held: Vec<Held>,
    /// What it plays: the song, or a clip from the grid; and what it will.
    on: On,
    next: Option<Next>,
    /// What it played before, fading out over these frames.
    tail: Option<(On, f64, u32)>,
    /// What its clips move this block, and what they last moved and to where.
    moves: Vec<(Ctl, f32)>,
    moved: Vec<(Ctl, f32)>,
    /// Single notes' bend, pressure and slide this block.
    touches: Vec<(u8, Expression, f32)>,
    /// Its note effects, and keys played by hand on their way into them.
    chain: Chain,
    inbox: Vec<Event>,
    /// Whose notes it plays along with, as of the last block.
    hears: Option<crate::model::Hears>,
    /// Keys it leaves to its layers, a bit each.
    leaves: u128,
    /// Keys down on it from the MIDI input, a bit each.
    live: u128,
    /// The fader's gains now (left, right), smoothed per block.
    gain: [f32; 2],
    sends: [f32; MAX_SENDS],
    /// Each send's gain at this block's start and end: the return adds it in with these.
    ramps: [(f32, f32); MAX_SENDS],
    /// The parts of a split it's in the middle of.
    sides: Sides,
    /// Device parameters, as automation and modulators have them this block.
    params: Vec<f32>,
    /// What the watched device heard this block, for the UI.
    heard: Vec<f32>,
    /// Seconds a block of this track takes (falling slowly, so a busy one is remembered).
    cost: f32,
    /// Instrument values automation last set, so it sets only changes.
    auto: Vec<(usize, f32)>,
    /// Envelope modulators, by the modulator's index.
    envs: [Env; MAX_MODS],
    /// Each modulator's value this block.
    modv: [f32; MAX_MODS],
    /// Delay compensation: frames this strip's sound is held back, and the line holding it.
    delay: usize,
    line: Vec<f32>,
    line_at: usize,
}

impl Strip {
    fn new(id: u64) -> Strip {
        Strip {
            id,
            inst: None,
            devs: Vec::with_capacity(MAX_DEVICES),
            events: Vec::with_capacity(1024),
            held: Vec::with_capacity(512),
            on: On::Song,
            next: None,
            tail: None,
            moves: Vec::with_capacity(32),
            moved: Vec::with_capacity(32),
            touches: Vec::with_capacity(256),
            chain: Chain::default(),
            hears: None,
            leaves: 0,
            inbox: Vec::with_capacity(1024 + 256),
            live: 0,
            // Not anywhere yet: a fader doesn't come up from nothing when a song begins.
            gain: [f32::NAN; 2],
            sends: [f32::NAN; MAX_SENDS],
            ramps: [(0.0, 0.0); MAX_SENDS],
            sides: std::array::from_fn(|_| vec![]),
            params: vec![0.0; 256],
            heard: Vec::with_capacity(MAX_BLOCK * 2),
            cost: 0.0,
            auto: Vec::with_capacity(64),
            envs: [Env::default(); MAX_MODS],
            modv: [0.0; MAX_MODS],
            delay: 0,
            line: vec![0.0; MAX_DELAY * 2],
            line_at: 0,
        }
    }

    /// What its plugins have besides their sound: its instrument's, then its effects'.
    fn wires(&mut self) -> impl Iterator<Item = &mut crate::clap_host::Processor> {
        let inst = self.inst.as_mut().and_then(|i| i.plugin.as_deref_mut());
        inst.into_iter().chain(self.devs.iter_mut().filter_map(|(_, d)| match d {
            devices::Running::Plugin(p) => Some(&mut **p),
            _ => None,
        }))
    }

    /// The notes its plugins made this block.
    fn made(&self) -> impl Iterator<Item = &Event> {
        let inst = self.inst.as_ref().and_then(|i| i.plugin.as_deref());
        let devs = self.devs.iter().filter_map(|(_, d)| match d {
            devices::Running::Plugin(p) => Some(&**p),
            _ => None,
        });
        inst.into_iter().chain(devs).flat_map(|p| p.wired().notes.iter())
    }

    /// One of its instrument's other outputs, this block.
    fn out(&self, k: usize) -> Option<&[f32]> {
        self.inst.as_ref()?.plugin.as_ref()?.wired().outs.get(k).map(|o| &o[..])
    }

    /// A key by hand, or let go of outside a block: through its note effects, if it has any.
    fn key(&mut self, fx: bool, key: u8, velocity: f32, on: bool) {
        if fx {
            if self.inbox.len() < 256 {
                self.inbox.push(Event { frame: 0, on, key, velocity });
            }
        } else if let Some(i) = &mut self.inst {
            if on { i.note_on(key, velocity) } else { i.note_off(key) }
        }
    }

    /// Keep only the moves that change something, and put back what no clip moves any more.
    fn settle(&mut self) {
        let mut i = 0;
        while i < self.moved.len() {
            let (ctl, v) = self.moved[i];
            if self.moves.iter().any(|m| m.0 == ctl) {
                i += 1;
                continue;
            }
            self.moved.swap_remove(i);
            if v != ctl.rest() {
                self.moves.push((ctl, ctl.rest()));
            }
        }
        let moved = &mut self.moved;
        self.moves.retain(|(ctl, v)| match moved.iter_mut().find(|m| m.0 == *ctl) {
            Some(m) => std::mem::replace(&mut m.1, *v) != *v,
            None => {
                if *v != ctl.rest() && moved.len() < moved.capacity() {
                    moved.push((*ctl, *v));
                }
                true
            }
        });
    }

    /// Nothing plays: what clips moved goes back to rest.
    fn rest(&mut self) {
        for (ctl, _) in self.moved.drain(..) {
            if let Some(i) = &mut self.inst {
                i.control(ctl, ctl.rest());
            }
        }
    }
}

/// What the player hands back to be freed off the audio thread.
pub enum Garbage {
    Instrument(Running),
    Device(devices::Running),
    Set(Arc<Set>),
    Plan(Arc<Plan>),
    Pool(Arc<Pool>),
    Devices(Vec<(u64, devices::Running)>),
    Sound(Arc<crate::pool::Audio>),
    Tape(Box<crate::tape::Tape>),
    Take(Arc<crate::tape::Layer>),
    Catch(Box<Catching>),
    Beats(Vec<crate::gear::Beat>),
    Follow(Box<crate::together::Follow>),
    Source(Box<Sound>),
    Sink(Box<Sink>),
}

pub struct Player {
    rate: f64,
    set: Arc<Set>,
    plan: Arc<Plan>,
    pool: Arc<Pool>,
    strips: Vec<Strip>,
    spare: Vec<Strip>,
    bufs: Vec<Vec<f32>>,
    /// Each track's sound before its fader: what a sidechain hears.
    pre: Vec<Vec<f32>>,
    input: Vec<f32>,
    /// The playhead: a beat, and frames played since it (so it never drifts).
    anchor: f64,
    since: u64,
    playing: bool,
    /// Recording from this beat (count-in before it).
    record: Option<f64>,
    /// Whether there's a click till that.
    counts: bool,
    /// The click goes on past the count, for this take.
    click: bool,
    /// Where to jump at the next bar line.
    launch: Option<f64>,
    /// Times round the loop while recording.
    pass: u32,
    /// Times round the loop (for notes' chance).
    rounds: u32,
    /// A sound being previewed, and how far in (frames).
    preview: Option<(Arc<crate::pool::Audio>, usize)>,
    /// What only whoever's playing hears, if it goes somewhere of its own: sounds tried out,
    /// the click, and tracks picked to be listened to.
    cue: Option<Producer<f32>>,
    cue_buf: Vec<f32>,
    /// The Studio's tune, how far in it is (beats), and the notes of it still sounding.
    tune: Option<crate::studio::Looped>,
    tune_at: f64,
    tune_held: Vec<(u8, f64)>,
    /// The Studio's tape and the machine it's on, and a sample being taken.
    tape: Option<Box<crate::tape::Tape>>,
    deck: crate::tape::Deck,
    take: Option<Arc<crate::tape::Layer>>,
    catch: Option<Box<Catching>>,
    /// MPE input, and the note each channel is playing.
    mpe: bool,
    mpe_key: [Option<u8>; 16],
    /// The set's slowest path, in frames.
    latency: usize,
    rec_started: bool,
    click_left: u32,
    click_phase: f32,
    click_accent: bool,
    watch: u64,
    focus: u64,
    pedal: bool,
    /// Keys let go of that the pedal holds, a bit each.
    kept: u128,
    loudness: devices::Loudness,
    commands: Consumer<Command>,
    trash: Producer<Garbage>,
    notes_out: Producer<RecNote>,
    heard_out: Producer<Heard>,
    turned_out: Producer<Turned>,
    /// Add to the song's beat for beats played.
    lead: f64,
    /// Frames since it was made.
    clock: u64,
    audio_out: Producer<f32>,
    tap: Producer<f32>,
    input_in: Option<Consumer<f32>>,
    /// How many inputs that has, and with the network's; and this block of them all.
    card: usize,
    inputs: usize,
    raw: Vec<f32>,
    recorded: Recorded,
    midi_in: Option<Consumer<[u8; 4]>>,
    bluetooth_in: Option<Consumer<[u8; 4]>>,
    /// Which keyboard what's being played now comes from (0: none in particular).
    who: u8,
    /// Gear that keeps the song's time.
    beats: Vec<crate::gear::Beat>,
    /// Whoever it's keeping time with, and how much faster than the song's own tempo they are.
    follow: Option<Box<crate::together::Follow>>,
    /// What's heard over the network, and what's shared (each a track's, or 0: the whole song).
    nets: [Option<Box<Sound>>; NETS],
    sinks: Vec<(u64, Box<Sink>)>,
    /// When what's played now is heard, if it's in time with others.
    heard_at: Option<std::time::Instant>,
    ratio: f64,
    script_in: Option<Consumer<crate::script::Played>>,
    /// Script events waiting for their beat.
    pending: Vec<crate::script::Played>,
    shared: Arc<Shared>,
    /// The other cores' threads, if it has any.
    cores: Option<Cores>,
    /// Use every core whatever the load (rendering offline, there's no time to keep to).
    flat_out: bool,
    /// How much of the block's time the tracks take, added up (falling slowly).
    work: f32,
    /// The tracks to begin with, heaviest first.
    first: Vec<usize>,
}

/// The UI's end of a player.
pub struct Handle {
    pub commands: Producer<Command>,
    pub trash: Consumer<Garbage>,
    /// Notes recorded from the MIDI input.
    pub notes: Consumer<RecNote>,
    pub heard: Consumer<Heard>,
    pub turned: Consumer<Turned>,
    /// Audio recorded from the input (stereo interleaved).
    pub audio: Consumer<f32>,
    /// What the watched device hears (mono).
    pub tap: Consumer<f32>,
    pub shared: Arc<Shared>,
    pub rate: f64,
}

impl Handle {
    /// Send a command; false if the ring is full (the player isn't keeping up).
    pub fn send(&mut self, c: Command) -> bool {
        self.commands.push(c).is_ok()
    }
    /// Drop whatever the player has let go of.
    pub fn collect(&mut self) {
        while self.trash.pop().is_ok() {}
    }
}

/// A player and its handle, at `rate`. `input`: the sound card's inputs, interleaved, and how
/// many there are (at least two).
pub fn player_with_input(rate: f64, input: Option<(Consumer<f32>, usize)>) -> (Player, Handle) {
    let (cp, cc) = RingBuffer::new(1024);
    let (tp, tc) = RingBuffer::new(4096);
    let (np, nc) = RingBuffer::new(16384);
    let (hp, hc) = RingBuffer::new(16384);
    let (gp, gc) = RingBuffer::new(1024);
    let (ap, ac) = RingBuffer::new((rate as usize) * 2 * 64); // seconds the window can be held up while recording
    let (wp, wc) = RingBuffer::new(16384);
    let shared = Arc::new(Shared::default());
    let blank = Arc::new(Set::default());
    let plan = Arc::new(crate::plan::plan(&blank));
    let p = Player {
        rate,
        set: blank,
        plan,
        pool: Arc::new(Pool { rate, ..Pool::default() }),
        strips: Vec::with_capacity(MAX_SLOTS + 1),
        spare: Vec::with_capacity(MAX_SLOTS + 1),
        bufs: (0..MAX_SLOTS + 1).map(|_| vec![0.0; MAX_BLOCK * 2]).collect(),
        pre: (0..MAX_SLOTS + 1).map(|_| vec![0.0; MAX_BLOCK * 2]).collect(),
        input: vec![0.0; MAX_BLOCK * 2],
        anchor: 0.0,
        since: 0,
        playing: false,
        record: None,
        counts: true,
        launch: None,
        click: false,
        pass: 0,
        rounds: 0,
        preview: None,
        cue: None,
        cue_buf: vec![0.0; MAX_BLOCK * 2],
        tune: None,
        tune_at: 0.0,
        tune_held: Vec::with_capacity(64),
        tape: None,
        deck: crate::tape::Deck::new(rate),
        take: None,
        catch: None,
        mpe: false,
        mpe_key: [None; 16],
        latency: 0,
        rec_started: false,
        click_left: 0,
        click_phase: 0.0,
        click_accent: false,
        watch: u64::MAX,
        focus: u64::MAX,
        pedal: false,
        kept: 0,
        loudness: devices::Loudness::new(rate as f32),
        commands: cc,
        trash: tp,
        notes_out: np,
        heard_out: hp,
        turned_out: gp,
        lead: 0.0,
        clock: 0,
        audio_out: ap,
        tap: wp,
        card: input.as_ref().map_or(2, |i| i.1.max(2)),
        inputs: input.as_ref().map_or(2, |i| i.1.max(2)) + NETS * 2,
        raw: vec![0.0; MAX_BLOCK * (input.as_ref().map_or(2, |i| i.1.max(2)) + NETS * 2)],
        recorded: Recorded::default(),
        input_in: input.map(|i| i.0),
        midi_in: None,
        who: 0,
        bluetooth_in: None,
        beats: Vec::new(),
        follow: None,
        nets: std::array::from_fn(|_| None),
        sinks: Vec::with_capacity(MAX_SLOTS + 1),
        heard_at: None,
        ratio: 1.0,
        script_in: None,
        pending: Vec::with_capacity(8192),
        shared: shared.clone(),
        cores: None,
        flat_out: false,
        work: 1.0,
        first: Vec::with_capacity(MAX_SLOTS + 1),
    };
    (p, Handle { commands: cp, trash: tc, notes: nc, heard: hc, turned: gc, audio: ac, tap: wc, shared, rate })
}

pub fn player(rate: f64) -> (Player, Handle) {
    player_with_input(rate, None)
}

fn db(x: f32) -> f32 {
    if x <= -60.0 { 0.0 } else { 10f32.powf(x / 20.0) }
}

fn pan_gains(g: f32, pan: f32) -> [f32; 2] {
    let a = (pan.clamp(-1.0, 1.0) + 1.0) * std::f32::consts::FRAC_PI_4;
    [g * a.cos() * std::f32::consts::SQRT_2, g * a.sin() * std::f32::consts::SQRT_2]
}

/// A track's input being recorded into a square of the grid.
pub struct Catching {
    pub track: u64,
    /// Beats played: from which, and until which (it's told that once it's known).
    pub from: f64,
    pub to: Arc<AtomicU64>,
    /// Stereo frames
    pub out: Producer<f32>,
}

impl Player {
    /// What there is of it in this block, to the frame.
    fn caught(&mut self, c: &mut Catching, set: &Set, plan: &Plan, run: f64, per_frame: f64, n: usize) {
        use crate::model::From;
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

    fn throw(&mut self, g: Garbage) {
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
    fn follow_now(&self) -> bool {
        self.playing && self.ratio != 1.0
    }

    /// The playhead, in beats.
    pub fn beat(&self) -> f64 {
        self.anchor + self.since as f64 * time::tempo_at(&self.set, self.anchor) / 60.0 / self.rate
    }

    /// Delay compensation: every source held back so that its sound, through its own chain and
    /// the groups it plays into, reaches the master as late as the slowest path's. (Returns are
    /// left as they are.)
    fn compensate(&mut self, set: &Set, plan: &Plan) {
        let mut own: Vec<usize> = self
            .strips
            .iter_mut()
            .map(|s| {
                let devices = set.track(s.id).map_or(&[][..], |t| &t.devices[..]);
                s.inst.as_ref().map(|i| i.latency()).unwrap_or(0) + late(&mut s.devs, devices)
            })
            .collect();
        // An output of a plugin's as late as that makes it.
        for (i, t) in set.tracks.iter().enumerate().take(own.len()) {
            if t.kind == Kind::Audio
                && let Some(k) = set.behind(t).and_then(|id| self.strips.iter().position(|s| s.id == id))
            {
                own[i] += self.strips[k].inst.as_ref().map_or(0, |i| i.latency());
            }
        }
        let path = |si: usize| -> usize {
            let mut l = own.get(si).copied().unwrap_or(0);
            let mut at = plan.slots.get(si).and_then(|s| s.out);
            let mut d = 0;
            while let Some(g) = at {
                l += own.get(g).copied().unwrap_or(0);
                at = plan.slots.get(g).and_then(|s| s.out);
                d += 1;
                if d > plan.slots.len() {
                    break;
                }
            }
            l
        };
        let sources: Vec<usize> =
            (0..plan.slots.len()).filter(|&i| matches!(plan.slots[i].kind, Kind::Instrument | Kind::Audio)).collect();
        let most = sources.iter().map(|&i| path(i)).max().unwrap_or(0);
        for (i, s) in self.strips.iter_mut().enumerate() {
            let want = if sources.contains(&i) { (most - path(i)).min(MAX_DELAY - 1) } else { 0 };
            if want != s.delay {
                s.delay = want;
                s.line.fill(0.0);
                s.line_at = 0;
            }
        }
        self.latency = path(plan.master()).max(most);
        let all = self.latency;
        for s in &mut self.strips {
            if let Some(Engine::Gear(g)) = s.inst.as_mut().map(|i| &mut i.engine) {
                g.behind(all);
            }
        }
        self.beats.iter_mut().for_each(|b| b.behind(all));
    }

    /// Frames the whole set's sound comes out late by (its slowest path).
    pub fn latency(&self) -> usize {
        self.latency
    }

    /// Count from `beat`: the song goes there from where it is.
    fn rebase(&mut self, beat: f64) {
        self.jump(self.beat(), beat);
    }

    /// The same, from exactly `from` (a block's end).
    fn jump(&mut self, from: f64, to: f64) {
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
    fn run(&self) -> f64 {
        self.beat() + self.lead
    }

    /// The next time (in the song's beats) that this wait is over.
    fn after(&self, w: Wait) -> f64 {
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

    fn grid(&mut self, g: Grid) {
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
    fn turn(&mut self, i: usize, on: On) {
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
    fn due(&self, i: usize, set: &Set) -> Option<f64> {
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
    fn turns(&mut self, set: &Set) {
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

    fn command(&mut self, c: Command) {
        match c {
            Command::Song { set, plan, mut instruments, mut devices, values } => {
                let here = self.beat();
                // Keep each track's strip (by id), in the plan's order.
                std::mem::swap(&mut self.strips, &mut self.spare);
                for slot in &plan.slots {
                    let mut strip = match self.spare.iter().position(|s| s.id == slot.id) {
                        Some(i) => self.spare.swap_remove(i),
                        None => Strip::new(slot.id),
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
                        i.control(Ctl::WHEEL, 0.0);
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
    fn live_note(&mut self, key: u8, velocity: f32, on: bool) {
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
    fn keep(&mut self, any: bool, key: u8, velocity: f32, on: bool, what: Played) {
        let mut note = RecNote { beat: self.beat(), pass: self.pass, key, velocity, on, what, who: self.who };
        if any && self.recording_now() {
            let _ = self.notes_out.push(note);
        } else if any && let Some(from) = self.record.filter(|f| (0.0..0.3).contains(&(f - note.beat))) {
            // The first note's often a little early: it's meant for the beat it was early for.
            if !self.set.punch || from >= self.set.loop_start {
                let _ = self.notes_out.push(RecNote { beat: from, ..note });
            }
        }
        note.beat = if self.playing { self.run() } else { self.clock as f64 / self.rate };
        let _ = self.heard_out.push(Heard { note, playing: self.playing });
    }

    /// The next thing played, on the wired input or the one over Bluetooth.
    fn next_midi(&mut self) -> Option<[u8; 4]> {
        [&mut self.midi_in, &mut self.bluetooth_in].into_iter().flatten().find_map(|c| c.pop().ok())
    }

    fn recording_now(&self) -> bool {
        let Some(from) = self.record else { return false };
        let b = self.beat();
        if b < from {
            return false;
        }
        !self.set.punch || (b >= self.set.loop_start && b < self.set.loop_end)
    }

    fn release_all(&mut self) {
        self.release(None);
    }

    /// Let go of what's held; or, going round (from .. to), only what the song holds: the grid's
    /// clips play on, so their notes end where they were going to.
    fn release(&mut self, round: Option<(f64, f64)>) {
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
    fn tracks(&mut self, set: &Set, plan: &Plan, pool: &Pool, b0: f64, per_frame: f64, n: usize) {
        let slots = plan.slots.len().min(self.strips.len()).min(MAX_SLOTS + 1);
        let job = Job {
            set,
            plan,
            pool,
            b0,
            per_frame,
            n,
            bpm: time::tempo_at(set, b0) as f32,
            now: {
                let (bars, bar, _) = time::bar_of(set, b0.max(0.0));
                let (num, den) = time::meter_at_bar(set, bars);
                crate::wire::Now {
                    // As it really goes, with somebody else's beat to keep to.
                    tempo: if self.playing { per_frame * 60.0 * self.rate } else { time::tempo_at(set, b0) },
                    beat: b0,
                    per_frame: if self.playing { per_frame } else { 0.0 },
                    bar,
                    bars: bars as i32,
                    num: num as u16,
                    den: den as u16,
                    playing: self.playing as u32,
                }
            },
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
    fn end_tune(&mut self) {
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
    fn play_tune(&mut self, per_frame: f64, n: usize) {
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
    fn block(&mut self, out: &mut [f32]) -> usize {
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

    fn play_block(&mut self, out: &mut [f32]) -> usize {
        let mut n = out.len() / 2;
        let set = self.set.clone();
        let plan = self.plan.clone();
        let pool = self.pool.clone();
        if self.playing {
            self.turns(&set);
        }
        let b0 = self.beat();
        // Where the tempo's sliding, in steps too short to hear, each counted from its own start.
        let sliding = self.playing && time::sliding(&set, b0);
        let per_frame = if sliding {
            if self.since > 0 {
                self.jump(b0, b0);
            }
            n = n.min(64);
            (time::beat_at(&set, time::seconds(&set, b0) + n as f64 / self.rate) - b0) / n as f64
        } else {
            // Somebody who's followed is never quite as fast.
            if self.follow_now() && self.since > 0 {
                self.jump(b0, b0);
            }
            time::tempo_at(&set, b0) / 60.0 / self.rate * self.ratio
        };
        let sliding = sliding || self.follow_now();
        // Events land on the first frame at or after their beat, counted from the anchor.
        let (anchor, f0) = (self.anchor, self.since as i64);
        let abs = |b: f64| ((b - anchor) / per_frame - 1e-7).ceil() as i64;
        let mut boundary: Option<f64> = None;
        let cut = |b: f64, n: &mut usize, boundary: &mut Option<f64>| {
            let left = (abs(b) - f0).max(1) as usize;
            if left <= *n {
                *n = left;
                *boundary = Some(b);
            }
        };
        let looping = self.playing && set.looping && set.loop_end > set.loop_start && b0 < set.loop_end && !set.punch;
        if self.playing {
            if looping {
                cut(set.loop_end, &mut n, &mut boundary);
            }
            if let Some(t) = time::next_change(&set, b0) {
                cut(t, &mut n, &mut boundary);
            }
            if let Some(r) = self.record
                && b0 < r
            {
                cut(r, &mut n, &mut boundary);
            }
            for i in 0..self.strips.len() {
                if let Some(at) = self.due(i, &set) {
                    cut(at, &mut n, &mut boundary);
                }
            }
            if self.launch.is_some() {
                let (_, start, len) = time::bar_of(&set, b0.max(0.0));
                cut(start + len, &mut n, &mut boundary);
            }
        }
        let wrap = looping && boundary.is_some_and(|b| (b - set.loop_end).abs() < 1e-6);
        let b1 = b0 + n as f64 * per_frame;
        let f1 = f0 + n as i64;
        let inside = |b: f64| {
            let f = abs(b);
            f >= f0 && f < f1
        };
        let frame_of = |b: f64| (abs(b) - f0).clamp(0, n as i64 - 1) as u32;
        // Not while it waits for somebody else's bar.
        let rec = self.playing && self.recording_now();

        for b in &mut self.beats {
            b.block(self.playing, b0, per_frame, n);
        }

        // The input, for monitoring and recording.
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
            (f[0], f[1]) = heard(all, crate::model::From::Main);
        }

        // Schedule notes
        for (si, strip) in self.strips.iter_mut().enumerate() {
            strip.events.clear();
            strip.moves.clear();
            strip.touches.clear();
            if !self.playing || si >= set.tracks.len() || set.tracks[si].kind != Kind::Instrument {
                strip.rest();
                continue;
            }
            let track = &set.tracks[si];
            // Endings first, so a note that ends where the next starts retriggers.
            strip.held.retain(|h| {
                if abs(h.end) < f1 {
                    if strip.events.len() < strip.events.capacity() {
                        strip.events.push(Event { frame: frame_of(h.end), on: false, key: h.key, velocity: 0.0 });
                    }
                    false
                } else {
                    true
                }
            });
            for (clip, start, length) in playing(&set, track, strip.on, self.lead) {
                if start >= b1 + per_frame || start + length <= b0 - per_frame {
                    continue;
                }
                let clip_end = start + length;
                let here = b0.max(start);
                if here < clip_end {
                    for m in &clip.moved {
                        if let Some(v) = along(&m.points, clip.content_at(here - start))
                            && strip.moves.len() < strip.moves.capacity()
                        {
                            strip.moves.push((m.ctl, v));
                        }
                    }
                }
                // A little further on: a note can come early, by its flam.
                let (lo, hi) = (b0 - start - per_frame, b1 - start + 0.26);
                let feel = clip.groove.as_deref().and_then(|g| crate::groove::find(&set, g));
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
                    if let Some(t) = &note.touch
                        && s < b1
                        && s + note.length > b0
                    {
                        for what in Expression::ALL {
                            if let Some(v) = along(t.of(what), (b0 - s).max(0.0))
                                && strip.touches.len() < strip.touches.capacity()
                            {
                                strip.touches.push((note.key, what, v));
                            }
                        }
                    }
                    let grace = s - 0.04;
                    let starts = s >= anchor - 1e-7 && inside(s);
                    let flams = note.flam && grace >= anchor - 1e-7 && inside(grace);
                    if (starts || flams) && strip.events.len() + 1 < strip.events.capacity() {
                        if note.chance < 1.0 {
                            // The same roll for a note each time round, a new one next time.
                            let mut h =
                                (clip.id ^ (ni as u64) << 20 ^ (self.rounds as u64) << 40 ^ (pass.round as u64) << 52)
                                    .wrapping_mul(0x9E37_79B9_7F4A_7C15);
                            h ^= h >> 31;
                            if (h >> 40) as f32 / (1u64 << 24) as f32 >= note.chance {
                                continue;
                            }
                        }
                        if flams {
                            strip.events.push(Event {
                                frame: frame_of(grace),
                                on: true,
                                key: note.key,
                                velocity: velocity * 0.5,
                            });
                        }
                        if !starts {
                            continue;
                        }
                        let end = (s + note.length.max(1e-6)).min(clip_end);
                        strip.events.push(Event { frame: frame_of(s), on: true, key: note.key, velocity });
                        if strip.held.len() < strip.held.capacity() {
                            strip.held.push(Held { key: note.key, start: s, end });
                        }
                    }
                }
            }
            strip.settle();
            // A note shorter than the block ends in it too (one that would end on the frame it
            // starts ends a block later, at its first frame).
            let mut i = 0;
            while i < strip.held.len() {
                let h = strip.held[i];
                let after_start = h.start < b0 || frame_of(h.end) > frame_of(h.start);
                if abs(h.end) < f1 && after_start && strip.events.len() < strip.events.capacity() {
                    strip.events.push(Event { frame: frame_of(h.end), on: false, key: h.key, velocity: 0.0 });
                    strip.held.swap_remove(i);
                } else {
                    i += 1;
                }
            }
        }

        // What scripts play: due ones in, late ones (more than a sixteenth) dropped.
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
        let mut k = 0;
        while k < self.pending.len() {
            let e = self.pending[k];
            let b = e.beat();
            if abs(b) >= f1 {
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
                            strip.events.push(Event { frame: frame_of(at), on: true, key, velocity });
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
        self.play_tune(per_frame, n);
        for strip in &mut self.strips {
            // A script note that ends inside this block too.
            let mut i = 0;
            while i < strip.held.len() {
                let h = strip.held[i];
                if abs(h.end) < f1
                    && frame_of(h.end) > frame_of(h.start)
                    && h.start >= b0
                    && strip.events.len() < strip.events.capacity()
                {
                    let already = strip.events.iter().any(|e| !e.on && e.key == h.key && e.frame == frame_of(h.end));
                    if !already {
                        strip.events.push(Event { frame: frame_of(h.end), on: false, key: h.key, velocity: 0.0 });
                    }
                    strip.held.swap_remove(i);
                } else {
                    i += 1;
                }
            }
            strip.events.sort_by_key(|e| (e.frame, e.on));
        }
        // Through each track's note effects; then its layers hear what came of it.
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

        self.tracks(&set, &plan, &pool, b0, per_frame, n);
        // What's being recorded, a frame of each track in turn.
        if rec && self.recorded.n > 0 {
            if !self.rec_started {
                self.rec_started = true;
                self.shared.rec_from.store(b0.to_bits(), Ordering::Relaxed);
            }
            let from = self.recorded.ids.map(|id| {
                use crate::model::From;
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
        self.loudness.feed(&out[..n * 2]);
        let apart = self.cue.is_some();
        if apart {
            self.cue_buf[..n * 2].fill(0.0);
            for (si, slot) in plan.slots.iter().enumerate().take(MAX_SLOTS) {
                if set.track(slot.id).is_some_and(|t| t.cue) {
                    for (c, x) in self.cue_buf[..n * 2].iter_mut().zip(&self.pre[si]) {
                        *c += x;
                    }
                }
            }
        }
        // The browser's preview, over the top (not metered).
        let mut done = false;
        if let Some((a, at)) = &mut self.preview {
            let k = n.min(a.frames.saturating_sub(*at));
            let to = if apart { &mut self.cue_buf[..] } else { &mut out[..] };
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

        // The click (always during a count-in).
        let counting = self.counts && self.record.is_some_and(|r| b0 < r);
        if self.playing && (set.metronome || self.click || counting) {
            let step = time::click_step(&set, b0.max(0.0));
            let mut next = ((b0 - 1e-9) / step).ceil() * step;
            for i in 0..n {
                let b = b0 + i as f64 * per_frame;
                if b + 1e-9 >= next {
                    let accent = if next < 0.0 {
                        next.rem_euclid(set.beats_per_bar.max(1) as f64).abs() < 1e-6
                    } else {
                        (time::bar_of(&set, next).1 - next).abs() < 1e-6
                    };
                    self.click_left = (0.03 * self.rate) as u32;
                    self.click_phase = 0.0;
                    self.click_accent = accent;
                    next += time::click_step(&set, next.max(0.0) + 1e-6);
                }
                if self.click_left > 0 {
                    let hz = if self.click_accent { 1760.0 } else { 1320.0 };
                    self.click_phase += hz / self.rate as f32;
                    let env = self.click_left as f32 / (0.03 * self.rate) as f32;
                    let v = 0.25 * env * env * (self.click_phase * std::f32::consts::TAU).sin();
                    let to = if apart { &mut self.cue_buf[..] } else { &mut out[..] };
                    to[i * 2] += v;
                    to[i * 2 + 1] += v;
                    self.click_left -= 1;
                }
            }
        }
        if let Some(c) = &mut self.cue {
            for f in self.cue_buf[..n * 2].chunks_exact(2) {
                if c.slots() >= 2 {
                    let _ = c.push(f[0]);
                    let _ = c.push(f[1]);
                }
            }
        }

        if self.playing {
            let (_, bar_start, bar_len) = time::bar_of(&set, b0.max(0.0));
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
                self.jump(b1, b1);
            } else {
                self.since += n as u64;
            }
        }
        self.clock += n as u64;
        n
    }
}

/// Playing one track's block, on whichever thread gets it.
///
/// The plan's graph decides who runs when, and that's what makes this sound: a track writes only
/// its own strip, `bufs` and `pre`, and reads another's only when the graph has an edge between
/// them (it pulls from it, or listens to it), so never while that other one is playing.
struct Job<'a> {
    set: &'a Set,
    plan: &'a Plan,
    pool: &'a Pool,
    b0: f64,
    per_frame: f64,
    n: usize,
    bpm: f32,
    now: crate::wire::Now,
    clock: u64,
    rate: f64,
    lead: f64,
    playing: bool,
    /// What's played or sung now is being recorded onto the timeline.
    retaking: bool,
    watch: u64,
    input: &'a [f32],
    inputs: usize,
    shared: &'a Shared,
    strips: *mut Strip,
    bufs: *mut Vec<f32>,
    pre: *mut Vec<f32>,
    /// How many of each of those there are.
    slots: usize,
}

unsafe impl Sync for Job<'_> {}

impl Job<'_> {
    /// Another slot's block, before its fader or after.
    fn other(&self, of: *mut Vec<f32>, k: usize) -> &[f32] {
        assert!(k < self.slots);
        unsafe { &(&*of.add(k))[..self.n * 2] }
    }

    /// Where the clip a track's playing puts one of its controls, 0 to 1 (None: it doesn't).
    fn carried(&self, track: &crate::model::Track, on: On, target: &crate::model::Target) -> Option<f32> {
        let at = |c: &crate::model::Clip, into: f64| {
            let x = c.carries.iter().find(|x| x.target == *target)?;
            crate::model::along(&x.points, c.content_at(into))
        };
        match on {
            On::Song => {
                let now = |c: &&crate::model::Clip| !c.mute && c.start <= self.b0 && self.b0 < c.start + c.length;
                track.clips.iter().rev().filter(now).find_map(|c| at(c, self.b0 - c.start))
            }
            On::Clip { clip, since } => {
                let s = track.slots.iter().find(|s| s.clip.id == clip)?;
                at(&s.clip, (self.b0 + self.lead - since).max(0.0))
            }
            On::Nothing => None,
        }
    }

    fn play(&self, si: usize) {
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

    fn track(&self, si: usize, strip: &mut Strip, buf: &mut [f32], pre: &mut [f32]) {
        let (set, plan, pool) = (self.set, self.plan, self.pool);
        let (b0, per_frame, n, bpm) = (self.b0, self.per_frame, self.n, self.bpm);
        let slot = &plan.slots[si];
        let Some(track) = set.track(slot.id) else { return };
        strip.wires().for_each(|p| p.begin(self.now));
        let behind = set.behind(track).and_then(|id| plan.slot_of(id)).filter(|k| *k < self.slots && *k != si);
        // The graph has it play before this one.
        let behind = behind.map(|k| unsafe { &*self.strips.add(k) });
        if let (Some(from), Some(h)) = (behind, track.hears) {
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
        {
            match slot.kind {
                Kind::Instrument => {
                    if let Some(inst) = &mut strip.inst {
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
                }
                Kind::Audio => {
                    if self.playing {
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
                        let last_try = |c: &crate::model::Clip| {
                            c.audio.as_ref().and_then(|a| set.sound(a.sound)).is_some_and(|s| s.recorded_here())
                        };
                        let clips = playing(set, track, strip.on, self.lead).filter(|c| !again || !last_try(c.0));
                        play_audio(set, clips, pool, at, buf);
                    }
                    if let crate::model::From::Out(_, k) = track.from {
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
                // A bus: what plays into it, and what's sent.
                _ => {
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
            }
        }

        // Automation at the block's start.
        let (mut volume, mut pan) = (track.volume, track.pan);
        let mut send_levels = [0f32; MAX_SENDS];
        for (k, s) in track.sends.iter().take(MAX_SENDS).enumerate() {
            send_levels[k] = s.level;
        }
        // Modulators at the block's start.
        let dt = n as f32 / self.rate as f32;
        for (mi, m) in track.mods.iter().enumerate().take(MAX_MODS) {
            strip.modv[mi] = match m.source {
                Source::Lfo { .. } | Source::Steps { .. } | Source::Wish { .. } => m.lfo_at(b0).unwrap_or(0.0),
                Source::Follower { track: from, attack, release, gain } => {
                    // This track's own sound so far, or another's (the last block of it).
                    let src: &[f32] = match from.and_then(|id| plan.slot_of(id)) {
                        Some(k) if k != si && k < self.slots => self.other(self.pre, k),
                        _ => &*buf,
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
        for (li, moves) in &slot.lanes {
            let Some(v) = track.automation.get(*li).and_then(|l| l.at(b0)) else { continue };
            match moves {
                Moves::Volume => volume = v,
                Moves::Pan => pan = v,
                Moves::Send(k) if *k < MAX_SENDS => send_levels[*k] = v,
                Moves::Instrument(index) => {
                    if let Some(inst) = &mut strip.inst {
                        match strip.auto.iter_mut().find(|(i, _)| i == index) {
                            Some((_, last)) if *last == v => {}
                            Some((_, last)) => {
                                *last = v;
                                inst.set_param(*index, v, false);
                            }
                            None => {
                                if strip.auto.len() < strip.auto.capacity() {
                                    strip.auto.push((*index, v));
                                }
                                inst.set_param(*index, v, false);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        // What the clip that's playing moves, over that.
        for c in &slot.carries {
            let v = self.carried(track, strip.on, &c.target).map(|v| c.lo + (c.hi - c.lo) * v);
            match (&c.moves, v) {
                (Moves::Volume, Some(v)) => volume = v,
                (Moves::Pan, Some(v)) => pan = v,
                (Moves::Send(k), Some(v)) if *k < MAX_SENDS => send_levels[*k] = v,
                (Moves::Instrument(index), v) => {
                    // With none playing it goes back to where it's set.
                    let Some(v) = v.or((!c.lane).then_some(c.base)) else { continue };
                    let known = strip.auto.iter().position(|(i, _)| i == index);
                    if known.map_or(v != c.base, |i| strip.auto[i].1 != v)
                        && let Some(inst) = &mut strip.inst
                    {
                        match known {
                            Some(i) => strip.auto[i].1 = v,
                            None if strip.auto.len() < strip.auto.capacity() => strip.auto.push((*index, v)),
                            None => {}
                        }
                        inst.set_param(*index, v, false);
                    }
                }
                _ => {}
            }
        }
        for r in &slot.mods {
            let by = r.depth * strip.modv.get(r.m).copied().unwrap_or(0.0);
            match r.moves {
                Moves::Volume => volume = r.range.moved(volume, by),
                Moves::Pan => pan = r.range.moved(pan, by),
                Moves::Send(k) if k < MAX_SENDS => send_levels[k] = r.range.moved(send_levels[k], by),
                Moves::Instrument(index) => {
                    let base = strip.auto.iter().find(|(i, _)| *i == index).map(|(_, v)| *v).unwrap_or(r.base);
                    if let Some(inst) = &mut strip.inst {
                        inst.set_param(index, r.range.moved(base, by), false);
                    }
                }
                _ => {}
            }
        }

        // The chain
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
                    && let Some(v) = self.carried(track, strip.on, &c.target)
                {
                    params[p] = c.lo + (c.hi - c.lo) * v;
                }
            }
            for r in &slot.mods {
                if let Moves::Device(k, p) = r.moves
                    && k == di
                    && p < np
                {
                    params[p] = r.range.moved(params[p], r.depth * strip.modv.get(r.m).copied().unwrap_or(0.0));
                }
            }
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
        if strip.delay > 0 {
            let len = strip.line.len() / 2;
            for f in buf.chunks_exact_mut(2) {
                let w = strip.line_at;
                let r = (w + len - strip.delay) % len;
                strip.line[w * 2] = f[0];
                strip.line[w * 2 + 1] = f[1];
                f[0] = strip.line[r * 2];
                f[1] = strip.line[r * 2 + 1];
                strip.line_at = (w + 1) % len;
            }
        }
        pre.copy_from_slice(buf);
        if slot.id == self.watch {
            strip.heard.extend(buf.chunks_exact(2).map(|f| 0.5 * (f[0] + f[1])));
        }

        // The sends' gains: the returns add this in themselves. One before the fader goes quiet
        // here with the track; one after it is quiet already.
        for (k, (_, before)) in slot.sends.iter().enumerate().take(MAX_SENDS) {
            let g = if *before && !slot.audible { 0.0 } else { db(send_levels[k]) };
            strip.ramps[k] = (if strip.sends[k].is_nan() { g } else { strip.sends[k] }, g);
            strip.sends[k] = g;
        }
        // The fader
        let target = if slot.audible { pan_gains(db(volume) * track.crossed(set.crossfade), pan) } else { [0.0; 2] };
        for c in 0..2 {
            let to = target[c];
            let from = if strip.gain[c].is_nan() { to } else { strip.gain[c] };
            for i in 0..n {
                let k = from + (to - from) * (i + 1) as f32 / n as f32;
                buf[i * 2 + c] *= k;
            }
            strip.gain[c] = to;
        }
        let (mut pl, mut pr) = (0f32, 0f32);
        for f in buf.chunks_exact(2) {
            pl = pl.max(f[0].abs());
            pr = pr.max(f[1].abs());
        }
        self.shared.meter(si, pl, pr);
    }
}

/// The clip after this one in the grid, as `go` says: the scenes' order, on the same track.
fn follow(set: &Set, t: &crate::model::Track, now: &crate::model::Slot, go: Go, run: f64, roll: u64) -> On {
    // By where their scenes are: a handful, so counting is quick enough.
    let at = |scene| set.scene_at(scene).unwrap_or(usize::MAX);
    let here = at(now.scene);
    let others = t.slots.iter().map(|s| (at(s.scene), s.clip.id));
    let first = || others.clone().min();
    let last = || others.clone().max();
    let to = match go {
        Go::Again => Some((here, now.clip.id)),
        Go::Stop => None,
        Go::First => first(),
        Go::Next => others.clone().filter(|o| o.0 > here).min().or_else(first),
        Go::Previous => others.clone().filter(|o| o.0 < here).max().or_else(last),
        Go::Random => {
            let n = t.slots.len().saturating_sub(1).max(1);
            others.clone().filter(|o| o.1 != now.clip.id).nth((roll >> 8) as usize % n).or(Some((here, now.clip.id)))
        }
    };
    to.map_or(On::Nothing, |(_, clip)| On::Clip { clip, since: run })
}

/// What a track plays from: its clips on the timeline or one from the grid, each with where it
/// starts (in the song's beats) and how long it lasts.
fn playing<'a>(
    set: &'a Set,
    track: &'a crate::model::Track,
    on: On,
    lead: f64,
) -> impl Iterator<Item = (&'a crate::model::Clip, f64, f64)> + Clone + use<'a> {
    let song = if on == On::Song { &track.clips[..] } else { &[] };
    let one = match on {
        On::Clip { clip, since } => set.slot(clip).map(|(_, s)| {
            let c = &s.clip;
            (c, since - lead, if c.looped.is_some() { f64::INFINITY } else { c.length })
        }),
        _ => None,
    };
    song.iter().filter(|c| !c.mute).map(|c| (c, c.start, c.length)).chain(one)
}

/// Seconds from `a` (which may be before the song's start) to `b0`, at `secs0`.
fn time_between(set: &Set, a: f64, b0: f64, secs0: f64) -> f64 {
    if a >= 0.0 { secs0 - time::seconds(set, a) } else { (b0 - a) * 60.0 / time::tempo_at(set, b0) }
}

/// A block's place in the song.
#[derive(Clone, Copy)]
struct Span {
    b0: f64,
    per_frame: f64,
    n: usize,
    rate: f64,
}

/// Whether one clip carries straight on from another: a recording cut in two, and left so.
fn carries_on(set: &Set, a: (&crate::model::Clip, f64, f64), b: (&crate::model::Clip, f64, f64)) -> bool {
    let (Some(p), Some(q)) = (&a.0.audio, &b.0.audio) else { return false };
    let alike = p.sound == q.sound
        && (p.gain, p.reverse, p.warp, p.transpose) == (q.gain, q.reverse, q.warp, q.transpose)
        && p.stretch == q.stretch
        && p.pins == q.pins;
    alike
        && match (&a.0.looped, &b.0.looped) {
            (None, None) => (stretch::sound_at(set, a.0, p, a.2) - q.offset).abs() < 1e-5,
            (Some(l), Some(m)) => {
                (l.start, l.end, p.offset) == (m.start, m.end, q.offset)
                    && ((a.0.content_at(a.2) - m.from).abs() < 1e-6 || (l.end - m.from).abs() < 1e-6)
            }
            _ => false,
        }
}

/// How long the ends of a cut recording are softened over, in frames; and how long one take gives
/// way to another.
const SEAM: f64 = 96.0;
const TAKE_SEAM: f64 = 480.0;

/// Mix a track's audio clips for one block into `buf`.
#[allow(clippy::too_many_arguments)]
fn play_audio<'a>(
    set: &Set,
    clips: impl Iterator<Item = (&'a crate::model::Clip, f64, f64)> + Clone,
    pool: &Pool,
    at: Span,
    buf: &mut [f32],
) {
    let Span { b0, per_frame, n, rate } = at;
    let b1 = b0 + n as f64 * per_frame;
    let secs0 = time::seconds(set, b0);
    for (clip, start, length) in clips.clone() {
        let Some(part) = &clip.audio else { continue };
        if start >= b1 || start + length + TAKE_SEAM * per_frame <= b0 {
            continue;
        }
        let Some(sound) = pool.sounds.get(&part.sound) else { continue };
        // Its edges. Where it's been cut it begins and ends without a click, unless the clip beside
        // it carries straight on. From one take to another, the first sounds on for a moment under
        // the second.
        let end = start + length;
        let takes = |c: &crate::model::Clip| c.takes.len() > 1 && c.looped.is_none();
        let seam = per_frame * SEAM;
        let (mut soft_in, mut soft_out, mut tail) = (seam, seam, 0.0);
        if (start - b0).abs() < (n as f64 + TAKE_SEAM) * per_frame {
            let from = if part.reverse { sound.frames as f64 / rate - part.offset } else { part.offset };
            let before = clips.clone().find(|o| o.0.audio.is_some() && (o.1 + o.2 - start).abs() < 1e-6);
            match before {
                Some(o) if carries_on(set, o, (clip, start, length)) => soft_in = 0.0,
                Some(o) if takes(o.0) && takes(clip) => soft_in = per_frame * TAKE_SEAM,
                // A sound from its very beginning starts as it was made to.
                _ if from < 1e-4 => soft_in = 0.0,
                _ => {}
            }
        }
        if (end - b0).abs() < (n as f64 + TAKE_SEAM) * per_frame {
            let after = clips.clone().find(|o| o.0.audio.is_some() && (o.1 - end).abs() < 1e-6);
            match after {
                Some(o) if carries_on(set, (clip, start, length), o) => soft_out = 0.0,
                Some(o) if takes(o.0) && takes(clip) => tail = per_frame * TAKE_SEAM,
                _ => {}
            }
        }
        if end + tail <= b0 {
            continue;
        }
        let quarter = |x: f64| (x.clamp(0.0, 1.0) as f32 * std::f32::consts::FRAC_PI_2).sin();
        let of = |bpm: f64, beats: f64| beats * 60.0 / bpm;
        for pass in clip.passes_for(length + tail, (b0 - start).max(0.0), b1 - start) {
            // Where in which audio, and how fast through it.
            let into = pass.from + b0 - (start + pass.at);
            let (audio, pos0, step): (&crate::pool::Audio, f64, f64) = if part.warp.is_some() {
                // Counted in the sound's own beats, so it's in time whatever the tempo does.
                let own = |b: f64| {
                    let first = stretch::beat_of(part, part.offset);
                    if part.reverse { first - b } else { first + b }
                };
                let way = |f: &dyn Fn(f64) -> f64| {
                    let (a, b) = (f(into) * rate, f(into + n as f64 * per_frame) * rate);
                    (if part.reverse { a - 1.0 } else { a }, (b - a) / n as f64)
                };
                let lie = stretch::lie(set, start, length, clip, part);
                let made = |lie| pool.variants.get(&stretch::key(part, lie));
                let copy = if stretch::plain(part, lie) {
                    None
                } else {
                    match (made(lie), lie) {
                        (Some(a), _) => Some((a, lie)),
                        // A square is made at the song's first tempo.
                        (None, Lie::At(_)) => made(Lie::At(set.tempo)).map(|a| (a, Lie::At(set.tempo))),
                        _ => None,
                    }
                };
                match copy {
                    Some((a, Lie::At(bpm))) => {
                        let first = stretch::beat_of(part, 0.0);
                        let (p, s) = way(&|b| (own(b) - first) * 60.0 / bpm);
                        (a.as_ref(), p, s)
                    }
                    Some((a, Lie::Along(_, from))) => {
                        let lead = stretch::lead(part, time::tempo_at(set, from));
                        (a.as_ref(), (lead + time_between(set, from, b0, secs0)) * rate, 1.0)
                    }
                    // As a tape would, till it's made: in time, but the pitch moves.
                    None => {
                        let (p, s) = way(&|b| stretch::secs_of(part, own(b)));
                        (sound.as_ref(), p, s)
                    }
                }
            } else {
                let speed = 2f64.powf(part.transpose as f64 / 12.0);
                let elapsed =
                    time_between(set, start + pass.at, b0, secs0) + of(time::tempo_at(set, start + pass.at), pass.from);
                if part.reverse {
                    (sound.as_ref(), (part.offset - elapsed * speed) * rate - 1.0, -speed)
                } else {
                    (sound.as_ref(), (part.offset + elapsed * speed) * rate, speed)
                }
            };
            let g = db(part.gain);
            // Where clips on the track overlap, they crossfade (equal power) over the overlap.
            let (mut xin, mut xout) = (0.0f64, 0.0f64);
            for (o, o_start, o_length) in clips.clone() {
                if o.id == clip.id || o.audio.is_none() {
                    continue;
                }
                let o_end = o_start + o_length;
                if o_start < start && o_end > start {
                    xin = xin.max(o_end.min(end) - start);
                }
                if o_start > start && o_start < end {
                    xout = xout.max(end - o_start);
                }
            }
            // Each time round begins and ends without a click.
            let (p0, p1) = (start + pass.at, start + pass.at + pass.to - pass.from);
            for i in 0..n {
                let b = b0 + i as f64 * per_frame;
                if b < p0 || b >= p1.min(end + tail) {
                    continue;
                }
                let mut fade = 1.0f32;
                if pass.at > 0.0 {
                    fade *= ((b - p0) / seam).min(1.0) as f32;
                }
                if p1 < end - 1e-6 {
                    fade *= ((p1 - b) / seam).min(1.0) as f32;
                }
                if part.fade_in > 0.0 && b - start < part.fade_in {
                    fade *= ((b - start) / part.fade_in) as f32;
                }
                if part.fade_out > 0.0 && end - b < part.fade_out {
                    fade *= ((end - b) / part.fade_out) as f32;
                }
                if xin > 0.0 && b - start < xin {
                    fade *= (((b - start) / xin) as f32 * std::f32::consts::FRAC_PI_2).sin();
                }
                if xout > 0.0 && end - b < xout {
                    fade *= (((end - b) / xout) as f32 * std::f32::consts::FRAC_PI_2).sin();
                }
                if soft_in > 0.0 && part.fade_in <= 0.0 && xin <= 0.0 && b - start < soft_in {
                    fade *= quarter((b - start) / soft_in);
                }
                if tail > 0.0 {
                    if b >= end {
                        fade *= quarter(1.0 - (b - end) / tail);
                    }
                } else if soft_out > 0.0 && part.fade_out <= 0.0 && xout <= 0.0 && end - b < soft_out {
                    fade *= quarter((end - b) / soft_out);
                }
                let (l, r) = audio.at(pos0 + i as f64 * step);
                buf[2 * i] += l * g * fade;
                buf[2 * i + 1] += r * g * fade;
            }
        }
    }
}

/// The stretched copies a set's warped clips want that the pool hasn't got.
pub fn wanted_variants(set: &Set, pool: &Pool) -> Vec<stretch::Job> {
    let mut v: Vec<stretch::Job> = Vec::new();
    for t in &set.tracks {
        let placed = t.clips.iter().map(|c| (c, stretch::lie as fn(_, _, _, _, _) -> _));
        let squares = t.slots.iter().map(|s| (&s.clip, at_first as fn(_, _, _, _, _) -> _));
        for (c, lie) in placed.chain(squares) {
            let Some(p) = &c.audio else { continue };
            let Some(sound) = pool.sounds.get(&p.sound) else { continue };
            let lie: Lie = lie(set, c.start, c.length, c, p);
            if stretch::plain(p, lie) {
                continue;
            }
            let key = stretch::key(p, lie);
            if !pool.variants.contains_key(&key) && !v.iter().any(|j| j.key == key) {
                v.push(stretch::job(p, lie, sound.frames as f64 / pool.rate.max(1.0)));
            }
        }
    }
    v
}

/// How a square lies: at the song's first tempo, wherever it's started.
fn at_first<'a>(set: &'a Set, _: f64, _: f64, _: &crate::model::Clip, _: &crate::model::AudioPart) -> Lie<'a> {
    Lie::At(set.tempo)
}

/// Make the variants a set wants, now.
pub fn fill_variants(set: &Set, pool: &mut Pool) {
    for j in wanted_variants(set, pool) {
        if let Some(src) = pool.sounds.get(&j.key.sound).cloned() {
            pool.variants.insert(j.key, Arc::new(crate::pool::make_variant(&src, &j, pool.rate)));
        }
    }
}

/// Instruments by their track, and effects by their own id.
pub type Engines = (Vec<(u64, Running)>, Vec<(u64, devices::Running)>);

/// The engines a set needs: an instrument per instrument track, a device per device.
pub fn engines(set: &Set, rate: f64) -> Engines {
    let mut inst = Vec::new();
    let mut devs = Vec::new();
    for t in set.all_tracks() {
        // Gear can't be hurried: a song's written out without it.
        if t.kind == Kind::Instrument
            && !matches!(t.instrument, crate::model::Instrument::Gear { .. })
            && let Some(r) = Running::new(&t.instrument, rate as f32)
        {
            inst.push((t.id, r));
        }
        for d in &t.devices {
            // A box outside can't be hurried: without it.
            if d.kind == "outside" {
                continue;
            }
            if let Some((r, _)) = devices::Running::for_device(d, rate as f32) {
                devs.push((d.id, r));
            }
        }
    }
    (inst, devs)
}

/// Render a set offline: from beat 0 to its end at `rate` (stereo interleaved), plus a tail.
/// Loops are ignored: a bounce plays the arrangement through once.
pub fn bounce(set: &Set, pool: &Pool, rate: f64, tail_seconds: f64) -> Vec<f32> {
    bounce_on(crate::cores::available(), set, pool, rate, tail_seconds)
}

/// The same, on this many cores. However many, the sound is the same.
pub fn bounce_on(cores: usize, set: &Set, pool: &Pool, rate: f64, tail_seconds: f64) -> Vec<f32> {
    let (mut p, mut h) = player(rate);
    p.use_cores(cores, true);
    let mut s = set.clone();
    s.looping = false;
    s.metronome = false;
    s.punch = false;
    let mut pool = pool.clone();
    pool.rate = rate;
    fill_variants(&s, &mut pool);
    let (instruments, devices) = engines(&s, rate);
    let length = s.seconds(s.length());
    let plan = Arc::new(crate::plan::plan(&s));
    h.send(Command::Pool(Arc::new(pool)));
    h.send(Command::Song { set: Arc::new(s), plan, instruments, devices, values: vec![] });
    p.take_commands();
    // The set comes out late by its slowest path: render that much more, and cut it off the front.
    let late = p.latency();
    h.send(Command::Play);
    let frames = ((length + tail_seconds) * rate).ceil() as usize + late;
    let mut out = vec![0f32; frames * 2];
    let stop_at = (length * rate).ceil() as usize;
    let mut done = 0;
    while done < frames {
        let n = (frames - done).min(1024);
        if done < stop_at && done + n >= stop_at {
            // Stop right at the end: everything still held lets go into the tail.
            let k = stop_at - done;
            p.process(&mut out[done * 2..(done + k) * 2]);
            h.send(Command::Stop);
            done += k;
            h.collect();
            continue;
        }
        p.process(&mut out[done * 2..(done + n) * 2]);
        h.collect();
        done += n;
    }
    drop(p);
    out.drain(..late * 2);
    out
}

/// Each track's own bounce (its sound alone, through its chain, fader and groups, with the
/// master's chain left out), by track id: stems.
pub fn stems(set: &Set, pool: &Pool, rate: f64, tail_seconds: f64) -> Vec<(u64, Vec<f32>)> {
    set.tracks
        .iter()
        // One that's muted would be a file of nothing.
        .filter(|t| matches!(t.kind, Kind::Instrument | Kind::Audio) && !t.mute)
        .map(|t| {
            let mut s = set.clone();
            s.master.mute = false;
            for x in &mut s.tracks {
                x.solo = x.id == t.id;
            }
            s.master.devices.clear();
            s.master.automation.clear();
            s.master.volume = 0.0;
            (t.id, bounce(&s, pool, rate, tail_seconds))
        })
        .collect()
}

/// Turn them all down alike if any's louder than a file can hold, so they still add up to the song.
/// By how much, in dB.
pub fn fit(stems: &mut [(u64, Vec<f32>)]) -> Option<f32> {
    let peak = stems.iter().flat_map(|s| &s.1).fold(0f32, |m, x| m.max(x.abs()));
    if peak <= 1.0 {
        return None;
    }
    let by = 0.98 / peak;
    stems.iter_mut().flat_map(|s| &mut s.1).for_each(|x| *x *= by);
    Some(-20.0 * by.log10())
}

/// 32-bit float WAV bytes for stereo interleaved audio.
pub fn wav(audio: &[f32], rate: u32) -> Vec<u8> {
    let data = (audio.len() * 4) as u32;
    let mut w = Vec::with_capacity(44 + data as usize);
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + data).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    w.extend_from_slice(&16u32.to_le_bytes());
    w.extend_from_slice(&3u16.to_le_bytes()); // IEEE float
    w.extend_from_slice(&2u16.to_le_bytes());
    w.extend_from_slice(&rate.to_le_bytes());
    w.extend_from_slice(&(rate * 8).to_le_bytes());
    w.extend_from_slice(&8u16.to_le_bytes());
    w.extend_from_slice(&32u16.to_le_bytes());
    w.extend_from_slice(b"data");
    w.extend_from_slice(&data.to_le_bytes());
    for x in audio {
        w.extend_from_slice(&x.to_le_bytes());
    }
    w
}

/// The sound card. Holds the streams; dropping it stops the audio.
pub struct Output {
    _stream: cpal::Stream,
    _cue: Option<cpal::Stream>,
    /// Whether there's somewhere to listen privately.
    pub cue: bool,
    input: Listening,
    pub output_name: String,
}

/// The sound card's input. It's opened when it's first wanted, not at the start: a system may
/// ask leave to use the microphone, and nobody should be asked who only wants to play. The
/// asking can hold up whoever opens it, so that's a thread of its own, which keeps the stream.
struct Listening {
    rate: f64,
    buffer: cpal::BufferSize,
    /// Which one (None: the system's choice).
    device: Option<String>,
    /// Where the input goes, until it's opened.
    to: Option<Producer<f32>>,
    /// Its name once it's open, or why it isn't.
    got: Arc<OnceLock<Result<String, String>>>,
    /// Dropped, it ends the thread, and the stream with it.
    hold: Option<std::sync::mpsc::Sender<()>>,
}

/// How the input is doing.
#[derive(Clone, Debug, PartialEq)]
pub enum InputState {
    /// Nothing has wanted it yet.
    Closed,
    /// On its way (perhaps waiting for leave).
    Opening,
    Open(String),
    Failed(String),
}

impl Output {
    /// Open the input, if it isn't open or opening. Returns at once.
    pub fn listen(&mut self) {
        let l = &mut self.input;
        let Some(to) = l.to.take() else { return };
        let (hold, held) = std::sync::mpsc::channel::<()>();
        let (rate, buffer, got, device) = (l.rate, l.buffer, l.got.clone(), l.device.clone());
        let made = std::thread::Builder::new().name("prismo input".into()).spawn(move || {
            match open_input(device.as_deref(), rate, buffer, to) {
                Ok((_stream, name)) => {
                    let _ = got.set(Ok(name));
                    // Until the output lets go.
                    let _ = held.recv();
                }
                Err(e) => {
                    let _ = got.set(Err(e));
                }
            }
        });
        if let Err(e) = made {
            let _ = l.got.set(Err(e.to_string()));
        }
        l.hold = Some(hold);
    }

    pub fn input(&self) -> InputState {
        match self.input.got.get() {
            Some(Ok(name)) => InputState::Open(name.clone()),
            Some(Err(e)) => InputState::Failed(e.clone()),
            None if self.input.hold.is_some() => InputState::Opening,
            None => InputState::Closed,
        }
    }
}

/// All of a frame or none: a part of one would mix up the inputs from there on.
fn push_frame(to: &mut Producer<f32>, f: &[f32; INPUTS]) {
    if to.slots() >= INPUTS {
        for x in f {
            let _ = to.push(*x);
        }
    }
}

/// Sound at one rate brought to another as it comes in: a microphone and speakers seldom agree.
pub struct Resampler {
    /// How far through what comes in each frame out goes.
    step: f64,
    at: f64,
    /// The last frames in, the newest last.
    last: [[f32; INPUTS]; TAPS],
    /// A windowed sinc, at so many places between two frames.
    table: Vec<[f32; TAPS]>,
}

const TAPS: usize = 32;
const PLACES: usize = 256;

impl Resampler {
    pub fn new(from: f64, to: f64) -> Resampler {
        // Going down, what the lower rate can't hold is taken out.
        let cut = (to / from).min(1.0) * 0.94;
        let half = TAPS as f64 / 2.0;
        let table = (0..=PLACES)
            .map(|p| {
                let mut row: [f64; TAPS] = std::array::from_fn(|i| {
                    let x = i as f64 - (half - 1.0) - p as f64 / PLACES as f64;
                    let sinc = if x.abs() < 1e-9 {
                        1.0
                    } else {
                        let y = std::f64::consts::PI * x * cut;
                        y.sin() / y
                    };
                    let w = (std::f64::consts::PI * x / half).cos() * 0.5 + 0.5;
                    if x.abs() >= half { 0.0 } else { sinc * w }
                });
                let sum: f64 = row.iter().sum();
                row.iter_mut().for_each(|v| *v /= sum);
                row.map(|v| v as f32)
            })
            .collect();
        Resampler { step: from / to, at: 0.0, last: [[0.0; INPUTS]; TAPS], table }
    }

    /// Take a frame in; give the frames out (none, one, or several).
    pub fn push(&mut self, f: &[f32; INPUTS], channels: usize, mut out: impl FnMut(&[f32; INPUTS])) {
        self.last.rotate_left(1);
        self.last[TAPS - 1] = *f;
        while self.at < 1.0 {
            let row = &self.table[(self.at * PLACES as f64).round() as usize];
            let mut o = [0f32; INPUTS];
            for (frame, k) in self.last.iter().zip(row) {
                for (o, x) in o.iter_mut().zip(frame).take(channels) {
                    *o += x * k;
                }
            }
            out(&o);
            self.at += self.step;
        }
        self.at -= 1.0;
    }
}

/// Open an input (the default, unless it's named), all its channels into `to`, at `rate`.
fn open_input(
    device: Option<&str>,
    rate: f64,
    buffer: cpal::BufferSize,
    mut to: Producer<f32>,
) -> Result<(cpal::Stream, String), String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let host = cpal::default_host();
    let named = |d: &cpal::Device| d.description().ok().map(|x| x.to_string());
    let d = device
        .and_then(|n| host.input_devices().ok()?.find(|d| named(d).as_deref() == Some(n)))
        .or_else(|| host.default_input_device())
        .ok_or("there's no audio input")?;
    let mut cfg = d.default_input_config().map_err(|e| e.to_string())?;
    if cfg.sample_rate() as f64 != rate {
        // At the output's rate, if it can.
        let want = rate as cpal::SampleRate;
        let ch = cfg.channels();
        if let Some(c) = d.supported_input_configs().ok().and_then(|mut all| {
            all.find(|c| {
                c.sample_format() == cpal::SampleFormat::F32
                    && c.channels() == ch
                    && (c.min_sample_rate()..=c.max_sample_rate()).contains(&want)
            })
        }) {
            cfg = c.with_sample_rate(want);
        }
    }
    let ch = (cfg.channels() as usize).max(1);
    let own = cfg.sample_rate() as f64;
    let mut convert = (own != rate).then(|| Resampler::new(own, rate));
    let mut cfg: cpal::StreamConfig = cfg.into();
    if convert.is_none() {
        cfg.buffer_size = buffer;
    }
    let name = named(&d).unwrap_or_else(|| "Input".into());
    let s = d
        .build_input_stream(
            cfg,
            move |data: &[f32], info: &cpal::InputCallbackInfo| {
                let t = info.timestamp();
                let ago = t.callback.duration_since(t.capture).as_micros().min(500_000) as u32;
                MICROPHONE.store(ago, Ordering::Relaxed);
                for f in data.chunks_exact(ch) {
                    let mut all = [0f32; INPUTS];
                    for (a, x) in all.iter_mut().zip(f) {
                        *a = *x;
                    }
                    if ch == 1 {
                        // One microphone is in the middle.
                        all[1] = all[0];
                    }
                    match &mut convert {
                        Some(c) => c.push(&all, ch.max(2), |o| push_frame(&mut to, o)),
                        None => push_frame(&mut to, &all),
                    }
                }
            },
            |e| eprintln!("prismo: input: {e}"),
            None,
        )
        .map_err(|e| e.to_string())?;
    s.play().map_err(|e| e.to_string())?;
    Ok((s, name))
}

/// The inputs there are: each one's name and how many channels it has. The first is the
/// system's own choice.
pub fn inputs() -> Vec<(String, u16)> {
    use cpal::traits::{DeviceTrait, HostTrait};
    let host = cpal::default_host();
    let about = |d: &cpal::Device| {
        let n = d.default_input_config().ok()?.channels();
        Some((d.description().ok()?.to_string(), n))
    };
    let first = host.default_input_device().as_ref().and_then(about);
    let rest = host.input_devices().map(|ds| ds.filter_map(|d| about(&d)).collect::<Vec<_>>()).unwrap_or_default();
    first.iter().cloned().chain(rest.into_iter().filter(|r| Some(r) != first.as_ref())).collect()
}

/// Open the default output and play through it (the input waits for [`Output::listen`]).
/// Which output, at what rate, with what buffer (None: the system's choice).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AudioSetup {
    pub device: Option<String>,
    /// What to record from.
    #[serde(default)]
    pub input: Option<String>,
    /// Where to listen privately: a sound card of its own, or `NEXT` for the same one's next two.
    #[serde(default)]
    pub cue: Option<String>,
    pub rate: Option<u32>,
    pub buffer: Option<u32>,
    /// Cores to play on (None: all of them).
    #[serde(default)]
    pub cores: Option<usize>,
}

/// The outputs there are, by name.
pub fn outputs() -> Vec<String> {
    use cpal::traits::{DeviceTrait, HostTrait};
    cpal::default_host()
        .output_devices()
        .map(|ds| ds.filter_map(|d| d.description().ok().map(|x| x.to_string())).collect())
        .unwrap_or_default()
}

/// To listen privately through the main sound card's third and fourth outputs.
pub const NEXT: &str = "Outputs 3 and 4";

/// How many outputs a sound card has (None: the system's choice).
pub fn channels(device: Option<&str>) -> u16 {
    use cpal::traits::{DeviceTrait, HostTrait};
    let host = cpal::default_host();
    let named = |d: &cpal::Device| d.description().ok().map(|x| x.to_string());
    device
        .and_then(|n| host.output_devices().ok()?.find(|d| named(d).as_deref() == Some(n)))
        .or_else(|| host.default_output_device())
        .and_then(|d| d.default_output_config().ok())
        .map_or(2, |c| c.channels())
}

/// Sound from one card's clock played by another's: what's waiting is kept to a few hundredths
/// of a second, however the two drift apart.
struct Catch {
    from: Consumer<f32>,
    turn: Resampler,
    ready: std::collections::VecDeque<(f32, f32)>,
    /// Frames that should be waiting.
    hold: usize,
    going: bool,
}

impl Catch {
    fn new(from: Consumer<f32>, rate: f64, own: f64) -> Catch {
        Catch {
            from,
            turn: Resampler::new(rate, own),
            ready: std::collections::VecDeque::with_capacity(4096),
            hold: (rate * 0.03) as usize,
            going: false,
        }
    }
    fn next(&mut self) -> (f32, f32) {
        let waiting = self.from.slots() / 2;
        if waiting > self.hold * 4 {
            for _ in 0..(waiting - self.hold) * 2 {
                let _ = self.from.pop();
            }
        }
        // Once it's run dry, it waits till there's enough again.
        self.going = waiting > if self.going { 0 } else { self.hold };
        while self.going && self.ready.is_empty() {
            let (Ok(l), Ok(r)) = (self.from.pop(), self.from.pop()) else { break };
            let mut f = [0.0; INPUTS];
            (f[0], f[1]) = (l, r);
            let ready = &mut self.ready;
            self.turn.push(&f, 2, |o| ready.push_back((o[0], o[1])));
        }
        self.ready.pop_front().unwrap_or((0.0, 0.0))
    }
}

/// Open another sound card to listen privately through.
fn open_cue(name: &str, rate: f64, from: Consumer<f32>) -> Result<cpal::Stream, String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let host = cpal::default_host();
    let named = |d: &cpal::Device| d.description().ok().map(|x| x.to_string());
    let mut all = host.output_devices().map_err(|e| e.to_string())?;
    let d = all.find(|d| named(d).as_deref() == Some(name)).ok_or("it isn't there")?;
    let cfg: cpal::StreamConfig = d.default_output_config().map_err(|e| e.to_string())?.into();
    let ch = (cfg.channels as usize).max(1);
    let mut catch = Catch::new(from, rate, cfg.sample_rate as f64);
    let s = d
        .build_output_stream(
            cfg,
            move |data: &mut [f32], _: &cpal::OutputCallbackInfo| {
                for f in data.chunks_mut(ch) {
                    let (l, r) = catch.next();
                    f.fill(0.0);
                    match f {
                        [one] => *one = 0.5 * (l + r),
                        [a, b, ..] => (*a, *b) = (l, r),
                        [] => {}
                    }
                }
            },
            |e| eprintln!("prismo: headphones: {e}"),
            None,
        )
        .map_err(|e| e.to_string())?;
    s.play().map_err(|e| e.to_string())?;
    Ok(s)
}

pub fn open() -> Result<(Output, Handle), String> {
    open_with(&AudioSetup::default())
}

pub fn open_with(setup: &AudioSetup) -> Result<(Output, Handle), String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let host = cpal::default_host();
    let device = match &setup.device {
        Some(name) => host
            .output_devices()
            .map_err(|e| e.to_string())?
            .find(|d| d.description().ok().map(|x| x.to_string()).as_deref() == Some(name.as_str()))
            .or_else(|| host.default_output_device()),
        None => host.default_output_device(),
    }
    .ok_or("no audio output device")?;
    let default = device.default_output_config().map_err(|e| e.to_string())?;
    let mut config: cpal::StreamConfig = default.into();
    if let Some(r) = setup.rate {
        let ok = device
            .supported_output_configs()
            .map(|mut cs| cs.any(|c| c.min_sample_rate() <= r && c.max_sample_rate() >= r))
            .unwrap_or(false);
        if ok {
            config.sample_rate = r as _;
        }
    }
    if let Some(b) = setup.buffer {
        config.buffer_size = cpal::BufferSize::Fixed(b);
    }
    let channels = config.channels as usize;
    let rate = config.sample_rate as f64;
    let output_name = device.description().map(|d| d.to_string()).unwrap_or_else(|_| "Output".into());
    // The ring the input will fill, once it's wanted.
    let (to, from) = RingBuffer::<f32>::new(rate as usize * INPUTS);
    let input = Listening {
        rate,
        buffer: config.buffer_size,
        device: setup.input.clone(),
        to: Some(to),
        got: Arc::new(OnceLock::new()),
        hold: None,
    };
    let (mut p, h) = player_with_input(rate, Some((from, INPUTS)));
    let all = crate::cores::available();
    p.use_cores(setup.cores.unwrap_or(all).clamp(1, all), false);
    // Somewhere to listen privately: this card's next two outputs, or another card.
    let mut apart = None;
    let mut elsewhere = None;
    if let Some(name) = &setup.cue {
        let (to, from) = RingBuffer::<f32>::new((rate as usize / 4) * 2);
        if name == NEXT {
            if channels >= 4 {
                apart = Some(from);
                p.listen_apart(to);
            }
        } else if *name != output_name
            && let Ok(s) = open_cue(name, rate, from)
        {
            elsewhere = Some(s);
            p.listen_apart(to);
        }
    }
    let cue = apart.is_some() || elsewhere.is_some();
    let mut scratch = vec![0f32; 8192 * 2];
    let stream = device
        .build_output_stream(
            config,
            move |data: &mut [f32], info: &cpal::OutputCallbackInfo| {
                let frames = data.len() / channels;
                let t = info.timestamp();
                let ahead = t.playback.duration_since(t.callback).as_micros().min(500_000) as u32;
                crate::gear::SPEAKERS.store(ahead, Ordering::Relaxed);
                let mut done = 0;
                while done < frames {
                    let n = (frames - done).min(scratch.len() / 2);
                    p.process(&mut scratch[..n * 2]);
                    for i in 0..n {
                        let frame = &mut data[(done + i) * channels..(done + i + 1) * channels];
                        for (c, x) in frame.iter_mut().enumerate() {
                            *x = if c < 2 { scratch[i * 2 + c] } else { 0.0 };
                        }
                        if let Some(from) = &mut apart {
                            frame[2] = from.pop().unwrap_or(0.0);
                            frame[3] = from.pop().unwrap_or(0.0);
                        }
                        if channels == 1 {
                            frame[0] = 0.5 * (scratch[i * 2] + scratch[i * 2 + 1]);
                        }
                    }
                    done += n;
                }
                crate::effects::go_out(data, channels);
            },
            |e| eprintln!("prismo: audio: {e}"),
            None,
        )
        .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    Ok((Output { _stream: stream, _cue: elsewhere, cue, input, output_name }, h))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sound on the first beat is as loud as the same sound later on, through a group and all.
    #[test]
    fn the_first_hit_is_whole() {
        let mut s = Set::default();
        let group = s.add_track_of("Group", crate::model::Kind::Group, crate::model::Instrument::kit());
        let t = s.add_track("Drums", crate::model::Instrument::kit());
        s.track_mut(t).unwrap().output = Some(group);
        let c = s.add_clip(t, 0.0, 8.0).unwrap();
        let kick =
            |start: f64| crate::model::Note { key: 36, start, length: 0.25, velocity: 1.0, ..Default::default() };
        s.clip_mut(c).unwrap().notes = vec![kick(0.0), kick(4.0)];
        let x = bounce(&s, &Default::default(), 48000.0, 0.0);
        let at = (s.seconds(4.0) * 48000.0).round() as usize * 2;
        let peak = |from: usize| x[from..from + 480].iter().fold(0f32, |m, v| m.max(v.abs()));
        assert!((peak(0) / peak(at) - 1.0).abs() < 0.05, "{} {}", peak(0), peak(at));
    }
    use crate::model::{AudioPart, Instrument, Note, Point, Send, Target, TempoChange};

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
    }

    /// The frame the first sound starts at (left channel above `floor`).
    fn onset(x: &[f32], floor: f32) -> Option<usize> {
        x.chunks(2).position(|f| f[0].abs() > floor)
    }

    fn one_note_set(inst: Instrument, at: f64) -> Set {
        let mut s = Set { tempo: 120.0, ..Set::default() };
        let t = s.add_track("T", inst);
        let c = s.add_clip(t, 0.0, 4.0).unwrap();
        s.clip_mut(c).unwrap().notes.push(Note {
            key: 60,
            start: at,
            length: 0.5,
            velocity: 1.0,
            ..Default::default()
        });
        s
    }

    fn kick_at(at: f64) -> Set {
        let mut s = one_note_set(Instrument::kit(), at);
        s.tracks[0].clips[0].notes[0].key = 36;
        s
    }

    fn none() -> Pool {
        Pool { rate: 48000.0, ..Pool::default() }
    }

    fn start(s: &Set) -> (Player, Handle) {
        let (p, mut h) = player(48000.0);
        let (instruments, devices) = engines(s, 48000.0);
        let plan = Arc::new(crate::plan::plan(s));
        h.send(Command::Song { set: Arc::new(s.clone()), plan, instruments, devices, values: vec![] });
        (p, h)
    }

    #[test]
    fn notes_land_on_their_frame() {
        // A kit hit (instant attack) at beat 1.0 at 120 BPM, 48 kHz: frame 24000 exactly.
        let out = bounce(&kick_at(1.0), &none(), 48000.0, 0.5);
        let at = onset(&out, 1e-4).expect("the kick sounds");
        assert!((24000..24000 + 4).contains(&at), "kick at frame {at}");
        assert!(rms(&out[..24000 * 2]) == 0.0, "silence before it");
    }

    #[test]
    fn a_clip_moves_the_tracks_controls_while_it_plays() {
        use crate::model::Carried;
        let mut s = Set { looping: false, ..Set::default() };
        let t = s.add_track("Synth", Instrument::prism(None));
        let c = s.add_clip(t, 0.0, 4.0).unwrap();
        s.clip_mut(c).unwrap().notes = vec![Note { key: 60, length: 4.0, ..Default::default() }];
        let twice = crate::edit::move_clips(&mut s, &[c], 4.0, 0, &[t], true)[0];
        // The second is silenced half way through, and only it.
        let p = |beat, value| Point { beat, value, bend: 0.0 };
        s.clip_mut(twice).unwrap().carries =
            vec![Carried { target: Target::Volume, rest: 1.0, points: vec![p(0.0, 0.9), p(1.99, 0.9), p(2.0, 0.0)] }];
        let out = bounce(&s, &none(), 48000.0, 0.0);
        let loud = |a: f64, b: f64| rms(&out[2 * (a * 24000.0) as usize..2 * (b * 24000.0) as usize]);
        assert!(loud(2.5, 3.5) > 0.01 && loud(4.5, 5.5) > 0.01, "{} {}", loud(2.5, 3.5), loud(4.5, 5.5));
        assert!(loud(6.2, 7.8) < 1e-3, "{}", loud(6.2, 7.8));
        // An instrument's control goes back when the clip's done.
        let brightness = Target::Instrument { id: "f1_cutoff".into() };
        s.clip_mut(twice).unwrap().carries.clear();
        s.clip_mut(c).unwrap().carries = vec![Carried { target: brightness, rest: 1.0, points: vec![p(0.0, 0.0)] }];
        let (mut pl, mut h) = start(&s);
        h.send(Command::Play);
        let run = |pl: &mut Player, beats: f64| {
            let mut out = vec![0f32; (beats * 24000.0) as usize * 2];
            out.chunks_mut(1024).for_each(|b| pl.process(b));
        };
        run(&mut pl, 1.0);
        let low = pl.strips[0].auto[0].1;
        run(&mut pl, 4.0);
        assert!(pl.strips[0].auto[0].1 > low, "{low} and then {}", pl.strips[0].auto[0].1);
    }

    #[test]
    fn keys_are_heard_where_theyre_tuned() {
        use crate::tuning::Tuning;
        for inst in [Instrument::prism(Some("Glass keys")), Instrument::sampler("Keys")] {
            let mut s = one_note_set(inst, 0.0);
            s.looping = false;
            let n = &mut s.tracks[0].clips[0].notes[0];
            (n.key, n.length) = (69, 2.0);
            let hz = |s: &Set| {
                let out = bounce(s, &none(), 48000.0, 0.0);
                let mono: Vec<f32> = out[2 * 12000..2 * 18000].chunks(2).map(|f| 0.5 * (f[0] + f[1])).collect();
                crate::ui::yin(&mono, 48000.0).unwrap()
            };
            let usual = hz(&s);
            // A, nine keys up from C, is four and a half semitones up in quarter tones.
            s.tuning = Tuning::built_in("Quarter tones: 24 steps");
            let by = 12.0 * (hz(&s) / usual).log2();
            assert!((by + 4.5).abs() < 0.05, "{by}");
            s.tuning = None;
            assert!((hz(&s) / usual - 1.0).abs() < 1e-3);
        }
    }

    #[test]
    fn a_keyboard_can_be_given_to_a_track() {
        use crate::bluetooth::number;
        let mut s = Set::default();
        let a = s.add_track("A", Instrument::prism(None));
        let b = s.add_track("B", Instrument::prism(None));
        s.track_mut(b).unwrap().keyboard = Some("Pads".into());
        let (mut tx, rx) = rtrb::RingBuffer::<[u8; 4]>::new(64);
        let (mut p, mut h) = start(&s);
        h.send(Command::Midi(Some(rx)));
        h.send(Command::Focus(a));
        let mut out = vec![0f32; 512];
        let mut held = |p: &mut Player, who: u8, key: u8| {
            tx.push([0x90, key, 100, who]).unwrap();
            p.process(&mut out);
            let on: Vec<u64> = p.strips.iter().filter(|s| s.live & (1 << key) != 0).map(|s| s.id).collect();
            tx.push([0x80, key, 0, who]).unwrap();
            p.process(&mut out);
            assert!(p.strips.iter().all(|s| s.live == 0));
            on
        };
        // Its own keyboard plays it though another's chosen; any other plays the chosen one.
        assert_eq!(held(&mut p, number("Pads"), 60), [b]);
        assert_eq!(held(&mut p, number("Big keys"), 61), [a]);
        h.send(Command::Focus(b));
        assert_eq!(held(&mut p, number("Big keys"), 62), [] as [u64; 0]);
        // The computer's own keys go wherever's chosen.
        assert_eq!(held(&mut p, 0, 63), [b]);
    }

    #[test]
    fn a_clip_plays_with_its_feel() {
        let mut s = kick_at(0.25);
        s.looping = false;
        let at = |s: &Set| onset(&bounce(s, &none(), 48000.0, 0.0), 1e-3).unwrap() as f64 / 24000.0;
        assert!((at(&s) - 0.25).abs() < 0.01);
        s.tracks[0].clips[0].groove = Some("Shuffle".into());
        assert!((at(&s) - 0.333).abs() < 0.01, "{}", at(&s));
        // It's instead of the song's swing, not as well.
        s.swing = 1.0;
        assert!((at(&s) - 0.333).abs() < 0.01, "{}", at(&s));
        // One that isn't there any more is no feel at all.
        (s.swing, s.tracks[0].clips[0].groove) = (0.0, Some("Lost".into()));
        assert!((at(&s) - 0.25).abs() < 0.01);
    }

    #[test]
    fn a_sliding_tempo_carries_notes_with_it() {
        let mut s = kick_at(8.0);
        (s.tempo, s.looping) = (60.0, false);
        s.tracks[0].clips[0].length = 16.0;
        s.tempo_changes = vec![TempoChange { beat: 12.0, bpm: 180.0, smooth: true }];
        let out = bounce(&s, &none(), 48000.0, 0.5);
        let want = time::seconds(&s, 8.0) * 48000.0;
        let at = onset(&out, 1e-3).unwrap() as f64;
        assert!((at - want).abs() < 40.0, "{at}, not {want}");
    }

    #[test]
    fn tempo_changes_move_notes() {
        // 120 BPM for two beats (1 s), then 60: beat 3 is at 2 s.
        let mut s = kick_at(3.0);
        s.tempo_changes = vec![TempoChange { beat: 2.0, bpm: 60.0, smooth: false }];
        let out = bounce(&s, &none(), 48000.0, 0.5);
        let at = onset(&out, 1e-4).unwrap();
        assert!((96000..96000 + 4).contains(&at), "kick at frame {at}");
    }

    #[test]
    fn swing_pushes_off_beats() {
        let mut s = kick_at(0.25);
        s.swing = 1.0;
        let out = bounce(&s, &none(), 48000.0, 0.5);
        let at = onset(&out, 1e-4).unwrap();
        let want = ((0.25 + 0.25 / 3.0) * 24000.0) as usize;
        assert!((want..want + 4).contains(&at), "kick at frame {at}, wanted {want}");
    }

    #[test]
    fn every_instrument_sounds() {
        for inst in [
            Instrument::prism(Some("Pluck")),
            Instrument::prism(None),
            Instrument::kit(),
            Instrument::sampler("Keys"),
            Instrument::sampler("Choir"),
        ] {
            let label = inst.label();
            let mut s = one_note_set(inst, 0.0);
            if matches!(s.tracks[0].instrument, Instrument::Kit { .. }) {
                s.tracks[0].clips[0].notes[0].key = 38;
            }
            let out = bounce(&s, &none(), 48000.0, 0.5);
            let r = rms(&out);
            assert!(r > 1e-3 && r < 1.0, "{label}: rms {r}");
            assert!(out.iter().all(|x| x.is_finite()), "{label}: finite");
        }
    }

    #[test]
    fn mute_solo_and_volume() {
        let mut s = Set::demo();
        let all = rms(&bounce(&s, &none(), 48000.0, 0.0));
        for t in &mut s.tracks {
            t.mute = true;
        }
        assert_eq!(rms(&bounce(&s, &none(), 48000.0, 0.0)), 0.0);
        for t in &mut s.tracks {
            t.mute = false;
        }
        s.tracks[2].solo = true;
        let drums = rms(&bounce(&s, &none(), 48000.0, 0.0));
        assert!(drums > 0.0 && drums < all * 1.5);
        s.tracks[2].volume -= 6.0;
        let quieter = rms(&bounce(&s, &none(), 48000.0, 0.0));
        assert!((quieter / drums - 0.501).abs() < 0.01, "-6 dB halves it: {}", quieter / drums);
    }

    #[test]
    fn pan_moves_it() {
        let mut s = kick_at(0.0);
        s.tracks[0].clips[0].notes[0].key = 38;
        s.tracks[0].pan = 1.0;
        let out = bounce(&s, &none(), 48000.0, 0.2);
        let l: Vec<f32> = out.chunks(2).map(|f| f[0]).collect();
        let r: Vec<f32> = out.chunks(2).map(|f| f[1]).collect();
        assert!(rms(&l) < rms(&r) * 0.01, "hard right");
    }

    #[test]
    fn groups_returns_and_sends() {
        let mut s = kick_at(0.0);
        let kick = s.tracks[0].id;
        let bus = s.add_track_of("Bus", Kind::Group, Instrument::kit());
        let ret = s.add_track_of("Verb", Kind::Return, Instrument::kit());
        s.add_device(ret, "reverb");
        let dry = rms(&bounce(&s, &none(), 48000.0, 1.0));
        // Through the bus: the bus's fader moves it.
        s.track_mut(kick).unwrap().output = Some(bus);
        s.track_mut(bus).unwrap().volume = -6.0;
        let bussed = rms(&bounce(&s, &none(), 48000.0, 1.0));
        assert!((bussed / dry - 0.501).abs() < 0.01, "{}", bussed / dry);
        // A send into the reverb return adds a tail after the kick has gone.
        s.track_mut(bus).unwrap().volume = 0.0;
        let out = bounce(&s, &none(), 48000.0, 2.0);
        let tail = rms(&out[2 * 48000 * 2..]);
        s.track_mut(kick).unwrap().sends.push(Send { to: ret, level: 0.0, pre: false });
        let wet = bounce(&s, &none(), 48000.0, 2.0);
        assert!(rms(&wet[2 * 48000 * 2..]) > tail * 3.0 + 1e-4, "the return rings on");
    }

    #[test]
    fn devices_and_automation() {
        let mut s = kick_at(0.0);
        let t = s.tracks[0].id;
        let base = rms(&bounce(&s, &none(), 48000.0, 0.5));
        let u = s.add_device(t, "utility").unwrap();
        // Utility's gain knob at 0: -24 dB.
        s.track_mut(t).unwrap().devices[0].params[1] = 0.0;
        let quiet = rms(&bounce(&s, &none(), 48000.0, 0.5));
        assert!(quiet < base * 0.1, "{quiet} vs {base}");
        // Automation turns it back up.
        let lane = s.track_mut(t).unwrap().lane_mut(&Target::Device { device: u, param: 1 });
        lane.points = vec![Point { beat: 0.0, value: 0.5, bend: 0.0 }];
        let back = rms(&bounce(&s, &none(), 48000.0, 0.5));
        assert!((back / base - 1.0).abs() < 0.05, "{back} vs {base}");
        // Volume automation to silence.
        let lane = s.track_mut(t).unwrap().lane_mut(&Target::Volume);
        lane.points = vec![Point { beat: 0.0, value: -70.0, bend: 0.0 }];
        assert!(rms(&bounce(&s, &none(), 48000.0, 0.5)) < 1e-6);
        // A lane switched off leaves it alone.
        s.track_mut(t).unwrap().lane_mut(&Target::Volume).on = false;
        assert!(rms(&bounce(&s, &none(), 48000.0, 0.5)) > 0.0);
    }

    #[test]
    fn modulators_move_controls() {
        use crate::model::{Modulator, Route, Source, Wave};
        let mut s = Set { looping: false, ..Set::default() };
        let pad = s.add_track("Pad", Instrument::prism(Some("Glass pad")));
        let c = s.add_clip(pad, 0.0, 8.0).unwrap();
        s.clip_mut(c).unwrap().notes.push(Note {
            key: 57,
            start: 0.0,
            length: 8.0,
            velocity: 1.0,
            ..Default::default()
        });
        // A square LFO a beat long on the volume: loud the first half of each beat, silent the second.
        let mut m = Modulator::lfo(900);
        m.source = Source::Lfo { wave: Wave::Square, beats: 1.0, phase: 0.0 };
        m.routes.push(Route { target: Target::Volume, depth: 1.0 });
        s.track_mut(pad).unwrap().mods.push(m);
        let out = bounce(&s, &none(), 48000.0, 0.0);
        // 120 bpm: a beat is 24000 frames; look at beat 2.
        let half = |from: usize| rms(&out[(48000 + from) * 2..(48000 + from + 9000) * 2]);
        let (up, down) = (half(1500), half(13500));
        assert!(down < up * 0.05, "{up} then {down}");

        // An envelope on a utility's gain opens it only while notes sound.
        let mut s = kick_at(0.0);
        let t = s.tracks[0].id;
        let u = s.add_device(t, "utility").unwrap();
        s.track_mut(t).unwrap().devices[0].params[1] = 0.0;
        let quiet = rms(&bounce(&s, &none(), 48000.0, 0.5));
        let mut e = Modulator::envelope(901);
        e.source = Source::Envelope { attack: 0.001, decay: 1.0, sustain: 1.0, release: 0.1 };
        e.routes.push(Route { target: Target::Device { device: u, param: 1 }, depth: 0.5 });
        s.track_mut(t).unwrap().mods.push(e);
        let open = rms(&bounce(&s, &none(), 48000.0, 0.5));
        assert!(open > quiet * 4.0, "{open} vs {quiet}");
    }

    #[test]
    fn follows_a_beat_from_outside() {
        use crate::together::{Clock, Follow, Lead};
        use std::time::{Duration, Instant};
        let mut s = Set { looping: false, tempo: 120.0, ..Set::default() };
        let t = s.add_track("Kick", Instrument::kit());
        let c = s.add_clip(t, 0.0, 16.0).unwrap();
        for b in 0..16 {
            let note = Note { key: 36, start: b as f64, length: 0.25, velocity: 1.0, ..Default::default() };
            s.clip_mut(c).unwrap().notes.push(note);
        }
        let (mut p, mut h) = start(&s);
        let clock = Arc::new(std::sync::Mutex::new(Clock::default()));
        let told = Arc::new(crate::together::Told::default());
        h.send(Command::Follow(Some(Box::new(Follow::new(Lead::Clock(clock.clone()), told.clone())))));
        h.send(Command::Play);
        // A drum machine at 126, starting at beat 4; a sound card asking for sound as it's needed.
        let each = Duration::from_secs_f64(60.0 / 126.0 / 24.0);
        let began = Instant::now();
        clock.lock().unwrap().hear(&[0xf2, 16, 0], began);
        clock.lock().unwrap().hear(&[0xfb], began);
        let mut ticks = 0u32;
        let mut frames = 0u64;
        while began.elapsed() < Duration::from_millis(2500) {
            while began + each * ticks <= Instant::now() {
                clock.lock().unwrap().hear(&[0xf8], began + each * ticks);
                ticks += 1;
            }
            let due = began + Duration::from_secs_f64(frames as f64 / 48000.0);
            if Instant::now() >= due {
                p.process(&mut [0f32; 1024]);
                frames += 512;
            }
            std::thread::sleep(Duration::from_micros(500));
        }
        let late = crate::gear::SPEAKERS.load(Ordering::Relaxed) as f64 / 1e6;
        let theirs = 4.0 + (began.elapsed().as_secs_f64() + late) * 126.0 / 60.0;
        let ours = h.shared.beat();
        assert!((ours - theirs).abs() < 0.12, "{ours} when they're at {theirs}");
        let bpm = f64::from_bits(told.bpm.load(Ordering::Relaxed));
        assert!((bpm - 126.0).abs() < 1.5, "{bpm}");
    }

    #[test]
    fn comes_in_on_the_others_bar() {
        let _turn = crate::together::ALONE.lock().unwrap_or_else(|e| e.into_inner());
        use crate::together::{Follow, Lead, Link};
        use std::time::{Duration, Instant};
        let (Some(ours), Some(theirs)) = (Link::join(100.0), Link::join(100.0)) else { return };
        let began = Instant::now();
        while ours.others() == 0 && began.elapsed() < Duration::from_secs(4) {
            std::thread::sleep(Duration::from_millis(50));
        }
        if ours.others() == 0 {
            return; // no network here
        }
        let s = Set { looping: false, tempo: 100.0, ..Set::default() };
        let (mut p, mut h) = start(&s);
        let f = Follow::new(Lead::Link(Arc::new(ours)), Default::default());
        h.send(Command::Follow(Some(Box::new(f))));
        h.send(Command::Play);
        let (began, mut frames) = (Instant::now(), 0u64);
        let mut last = 0.0;
        while began.elapsed() < Duration::from_millis(3800) {
            if Instant::now() >= began + Duration::from_secs_f64(frames as f64 / 48000.0) {
                p.process(&mut [0f32; 512]);
                frames += 256;
                last = h.shared.beat();
            }
            std::thread::sleep(Duration::from_micros(300));
        }
        assert!(last > 0.5, "it came in");
        let late = crate::gear::SPEAKERS.load(Ordering::Relaxed) as f64 / 1e6;
        let (_, phase) = theirs.at(Instant::now() + Duration::from_secs_f64(late), 4.0);
        let off = (last - phase + 2.0).rem_euclid(4.0) - 2.0;
        assert!(off.abs() < 0.06, "{last} when they're {phase} into the bar");
    }

    #[test]
    fn one_records_the_other_over_the_network() {
        let _turn = crate::together::ALONE.lock().unwrap_or_else(|e| e.into_inner());
        use crate::together::{Follow, Lead, Link};
        use std::time::{Duration, Instant};
        let (Some(a), Some(b)) = (Link::join(120.0), Link::join(120.0)) else { return };
        let (a, b) = (Arc::new(a), Arc::new(b));
        crate::network::on(&a, true);
        crate::network::on(&b, true);
        // One plays a hit on each beat, and shares it.
        let mut s = Set { looping: true, loop_start: 0.0, loop_end: 4.0, tempo: 120.0, ..Set::default() };
        let t = s.add_track("Kick", Instrument::kit());
        let c = s.add_clip(t, 0.0, 4.0).unwrap();
        let hit = |b: i32| Note { key: 37, start: b as f64, length: 0.25, velocity: 1.0, ..Default::default() };
        s.clip_mut(c).unwrap().notes = (0..4).map(hit).collect();
        let (mut p, mut h) = start(&s);
        h.send(Command::Follow(Some(Box::new(Follow::new(Lead::Link(a.clone()), Default::default())))));
        h.send(Command::Share(t, Some(Box::new(Sink::new(&a, "Kick").unwrap()))));
        h.send(Command::Play);
        // The other has an empty track that records it.
        let mut s = Set { looping: false, tempo: 120.0, ..Set::default() };
        let t = s.add_track_of("Theirs", Kind::Audio, Instrument::kit());
        (s.track_mut(t).unwrap().arm, s.track_mut(t).unwrap().from) = (true, crate::model::From::Net(0));
        let (mut q, mut g) = start(&s);
        g.send(Command::Follow(Some(Box::new(Follow::new(Lead::Link(b.clone()), Default::default())))));
        let (began, mut frames) = (Instant::now(), 0u64);
        let mut state = 0;
        let mut got: Vec<f32> = vec![];
        while began.elapsed() < Duration::from_millis(9500) {
            if Instant::now() < began + Duration::from_secs_f64(frames as f64 / 48000.0) {
                std::thread::sleep(Duration::from_micros(300));
                continue;
            }
            p.process(&mut [0f32; 512]);
            q.process(&mut [0f32; 512]);
            frames += 256;
            if state == 0
                && frames.is_multiple_of(4800 * 4)
                && let Some(c) = crate::network::channels(&b).first()
            {
                g.send(Command::Hear(0, Some(Box::new(Sound::new(&b, c, 48000.0).unwrap()))));
                state = 1;
            }
            if state == 1 && began.elapsed() > Duration::from_millis(3270) {
                g.send(Command::Record { from: 0.0, count_in: 0.0, clicks: true, tracks: Recorded::of(&s) });
                state = 2;
            }
            got.extend(std::iter::from_fn(|| g.audio.pop().ok()));
        }
        if state == 0 {
            return; // no network here
        }
        // Put back by as much as it says it's late, the hits are on the beats.
        let (from, late) = (g.shared.rec_from(), g.shared.late(crate::model::From::Net(0)));
        let loud: Vec<f32> = got.chunks(2).map(|f| f[0].abs()).collect();
        let top = loud.iter().cloned().fold(0.0, f32::max);
        assert!(top > 0.05, "{top}: it was heard");
        let hits: Vec<f64> = (2000..loud.len())
            .filter(|i| loud[*i] > top * 0.3 && loud[i - 2000..*i].iter().all(|x| *x < top * 0.3))
            .map(|i| from + (i as f64 / 48000.0 - late) * 2.0)
            .collect();
        assert!(hits.len() >= 5, "{hits:?}");
        for b in &hits[1..] {
            assert!((b - b.round()).abs() < 0.01, "{hits:?}, {late} late");
        }
    }

    #[test]
    fn gear_plays_and_comes_back() {
        let rx = crate::gear::pretend("player test");
        let mut s = Set { looping: false, ..Set::default() };
        let inst = Instrument::Gear {
            port: "player test".into(),
            channel: 3,
            program: None,
            hear: Some(crate::model::From::Main),
            ms: 10.0,
            values: vec![("cc74".into(), 90.0)],
        };
        let t = s.add_track("Synth", inst.clone());
        let c = s.add_clip(t, 0.0, 4.0).unwrap();
        s.clip_mut(c).unwrap().notes.push(Note { key: 64, length: 0.25, velocity: 0.5, ..Default::default() });
        // A click beside it, to be held back to match.
        let k = s.add_track("Kick", Instrument::kit());
        let c = s.add_clip(k, 0.0, 4.0).unwrap();
        s.clip_mut(c).unwrap().notes.push(Note { key: 36, length: 0.25, velocity: 1.0, ..Default::default() });
        let alone = onset(&bounce(&s, &none(), 48000.0, 0.0), 0.01).unwrap();
        // A loud input all the time stands for its sound.
        let (mut tx, inp) = RingBuffer::new(96000);
        while tx.push(0.25).is_ok() {}
        let (mut p, mut h) = player_with_input(48000.0, Some((inp, 2)));
        let (mut instruments, devices) = engines(&s, 48000.0);
        assert_eq!(instruments.len(), 1, "gear isn't written out");
        instruments.push((t, Running::new(&inst, 48000.0).unwrap()));
        let plan = Arc::new(crate::plan::plan(&s));
        h.send(Command::Song { set: Arc::new(s.clone()), plan, instruments, devices, values: vec![] });
        h.send(Command::Beats(vec![crate::gear::Beat::new("player test", 48000.0)]));
        h.send(Command::Play);
        let mut out = vec![0f32; 2 * 24000];
        p.process(&mut out);
        assert_eq!(p.latency(), 480);
        // Its sound's there from the start, and the kick comes ten milliseconds late to meet it.
        // By then its fader has come up.
        let level = out[700];
        assert!(level > 0.1, "{level}");
        let kick = 350 + out[700..].chunks(2).position(|f| (f[0] - level).abs() > 0.02).unwrap();
        assert!(kick.abs_diff(alone + 480) < 60, "{kick} {alone}");
        std::thread::sleep(std::time::Duration::from_millis(700));
        let got: Vec<Vec<u8>> = rx.try_iter().map(|m| m.1).collect();
        for m in [vec![0xb3, 74, 90], vec![0x93, 64, 64], vec![0x83, 64, 0], vec![0xfa]] {
            assert!(got.contains(&m), "{m:x?} in {got:x?}");
        }
        assert!(got.iter().filter(|m| m[0] == 0xf8).count() >= 23);
    }

    #[test]
    fn a_modular_is_played() {
        let _turn = crate::effects::LISTENING.lock().unwrap_or_else(|e| e.into_inner());
        let mut s = Set { looping: false, ..Set::default() };
        let inst = Instrument::gear(crate::volts::PORTS[1]);
        let t = s.add_track("Modular", inst.clone());
        let c = s.add_clip(t, 0.0, 4.0).unwrap();
        for (key, start) in [(72, 0.0), (48, 0.5)] {
            let n = Note { key, start, length: 0.25, velocity: 1.0, ..Default::default() };
            s.clip_mut(c).unwrap().notes.push(n);
        }
        let k = s.add_track("Kick", Instrument::kit());
        let c = s.add_clip(k, 0.0, 4.0).unwrap();
        s.clip_mut(c).unwrap().notes.push(Note {
            key: 36,
            start: 0.5,
            length: 0.25,
            velocity: 1.0,
            ..Default::default()
        });
        assert_eq!(engines(&s, 48000.0).0.len(), 1, "it isn't written out");
        // As the sound card asks for it, eight outputs at a time.
        let play = |s: &Set| {
            let (mut p, mut h) = player(48000.0);
            let (mut instruments, devices) = engines(s, 48000.0);
            instruments.push((t, Running::new(&inst, 48000.0).unwrap()));
            let plan = Arc::new(crate::plan::plan(s));
            h.send(Command::Song { set: Arc::new(s.clone()), plan, instruments, devices, values: vec![] });
            h.send(Command::Play);
            let mut card = Vec::new();
            for _ in 0..100 {
                let mut two = [0f32; 512];
                p.process(&mut two);
                let mut all = [0f32; 256 * 8];
                for (a, b) in all.chunks_mut(8).zip(two.chunks(2)) {
                    a[..2].copy_from_slice(b);
                }
                crate::effects::go_out(&mut all, 8);
                card.extend(all.chunks(8).map(|f| <[f32; 8]>::try_from(f).unwrap()));
            }
            card
        };
        let beat = (48000.0 * 60.0 / s.tempo) as usize;
        let card = play(&s);
        let near = |a: f32, b: f32| assert!((a - b).abs() < 1e-3, "{a} {b}");
        // An octave up is a volt, and it's held: then let go of: then an octave down.
        let volts = |at: usize| (card[at][4] * 10.0, card[at][5] * 10.0);
        near(volts(beat / 8).0, 1.0);
        near(volts(beat / 8).1, 5.0);
        near(volts(beat * 3 / 8).1, 0.0);
        near(volts(beat * 5 / 8).0, -1.0);
        near(volts(beat * 5 / 8).1, 5.0);
        // With the kick that's beside it, and nowhere it shouldn't be.
        let kick = (beat / 4..).find(|i| card[*i][0].abs() > 0.001).unwrap();
        let gate = (beat * 3 / 8..).find(|i| card[*i][5] > 0.1).unwrap();
        assert!(kick.abs_diff(gate) < 100, "{kick} {gate}");
        assert!(card.iter().all(|f| [2, 3, 6, 7].iter().all(|i| f[*i] == 0.0)));
        assert!(card[..beat / 4].iter().all(|f| f[0].abs() < 1e-4), "a voltage isn't a sound: it's not in the mix");
    }

    /// A track with the tests' plugin of many parts, playing these keys through.
    fn parts_set(keys: &[u8]) -> Option<(Set, u64)> {
        let path = crate::test_plugins::parts()?.to_string_lossy().into_owned();
        let inst =
            Instrument::Plugin { path, id: "test.parts".into(), name: "Parts".into(), state: None, values: vec![] };
        let mut s = one_note_set(inst, 0.0);
        let id = s.tracks[0].id;
        let c = &mut s.tracks[0].clips[0];
        c.notes = keys.iter().map(|k| Note { key: *k, length: 4.0, velocity: 1.0, ..Default::default() }).collect();
        Some((s, id))
    }

    #[test]
    fn a_plugins_other_outputs() {
        let Some((mut s, id)) = parts_set(&[61, 62, 63]) else { return };
        let level = |s: &Set| {
            let (mut p, mut h) = start(s);
            h.send(Command::Play);
            let mut out = vec![0f32; 2 * 4800];
            p.process(&mut out);
            out[2 * 4000]
        };
        assert!(level(&s).abs() < 1e-6, "none of those keys is on the main output");
        // Its own track, above it even, and with the player on every core.
        let snare = s.add_out(id, 0, "Snare").unwrap();
        assert!(s.add_out(id, 0, "Snare").is_none(), "one's enough");
        assert_eq!(s.tracks[1].id, snare);
        let one = level(&s);
        assert!(one > 0.1, "{one}");
        s.tracks.swap(0, 1);
        assert!((level(&s) - one).abs() < 1e-6);
        s.track_mut(id).unwrap().mute = true;
        assert!((level(&s) - one).abs() < 1e-6, "the plugin's own track muted");
        let room = s.add_out(id, 2, "Room").unwrap();
        s.add_out(id, 1, "Mono");
        assert!((level(&s) - 3.0 * one).abs() < 1e-5, "{} {one}", level(&s));
        s.track_mut(room).unwrap().solo = true;
        assert!((level(&s) - one).abs() < 1e-6);
        // On many cores
        s.track_mut(room).unwrap().solo = false;
        let pool = none();
        assert_eq!(bounce_on(3, &s, &pool, 48000.0, 0.0), bounce_on(1, &s, &pool, 48000.0, 0.0));
    }

    #[test]
    fn a_plugins_own_notes() {
        let Some((mut s, id)) = parts_set(&[60]) else { return };
        s.track_mut(id).unwrap().mute = true;
        let heard = |s: &Set| rms(&bounce(s, &none(), 48000.0, 0.0)[..48000]);
        assert!(heard(&s) < 1e-6);
        let hears = crate::model::Hears { made: true, low: 72, high: 72, ..crate::model::Hears::all_of(id) };
        let l = s.add_layer(id, "Made", Instrument::prism(None), hears).unwrap();
        let there = heard(&s);
        assert!(there > 1e-3, "the note an octave up is played: {there}");
        // Not the one that's played there; and through note effects of its own.
        s.track_mut(l).unwrap().hears = Some(crate::model::Hears { low: 60, high: 60, ..hears });
        assert!(heard(&s) < 1e-6);
        s.track_mut(l).unwrap().hears = Some(hears);
        s.track_mut(l).unwrap().note_fx =
            vec![crate::notefx::NoteFx { id: 99, on: true, does: crate::notefx::Does::Chord { notes: vec![0, 7] } }];
        assert!(heard(&s) > 1e-3);
    }

    #[test]
    fn plugins_know_the_time() {
        let Some((mut s, _)) = parts_set(&[127]) else { return };
        s.tempo = 90.0;
        let out = bounce(&s, &none(), 48000.0, 0.0);
        // A second in is a beat and a half.
        let (tempo, beat) = (out[96000], out[96001]);
        assert!((beat / tempo - 1.5 / 90.0).abs() < 2e-4, "{tempo} {beat}");
    }

    #[test]
    fn a_square_catches_its_bars() {
        let mut s = one_note_set(Instrument::prism(None), 0.0);
        s.tracks[0].clips[0].notes[0].length = 4.0;
        let synth = s.tracks[0].id;
        let t = s.add_track_of("Voice", Kind::Audio, Instrument::kit());
        s.track_mut(t).unwrap().from = crate::model::From::Track(synth);
        let (mut p, mut h) = start(&s);
        let (out, mut rx) = rtrb::RingBuffer::new(1 << 17);
        let to = Arc::new(AtomicU64::new(f64::INFINITY.to_bits()));
        h.send(Command::Catch(Some(Box::new(Catching { track: t, from: 1.0, to: to.clone(), out }))));
        h.send(Command::Play);
        let mut all = vec![0f32; 2 * 30000];
        p.process(&mut all);
        to.store(2.0f64.to_bits(), Ordering::Relaxed);
        let mut rest = vec![0f32; 2 * 48000];
        p.process(&mut rest);
        all.extend(rest);
        let mut got = vec![];
        while let Ok(x) = rx.pop() {
            got.push(x);
        }
        // From the second beat to the third, to the frame (what's heard is only that track).
        assert_eq!(got.len(), 2 * 24000);
        let heard = &all[2 * 24000..2 * 48000];
        let by = rms(heard) / rms(&got);
        assert!(got.iter().zip(heard).all(|(a, b)| (a * by - b).abs() < 1e-4), "{by}");
    }

    #[test]
    fn crossfading() {
        let mut s = one_note_set(Instrument::prism(None), 0.0);
        let level = |s: &Set| rms(&bounce(s, &none(), 48000.0, 0.0)[..48000]);
        let whole = level(&s);
        for (side, at, want) in [(-1, 0.0, 1.0), (-1, 1.0, 0.0), (1, 1.0, 1.0), (1, -0.5, 0.5), (0, 1.0, 1.0)] {
            (s.tracks[0].side, s.crossfade) = (side, at);
            assert!((level(&s) / whole - want).abs() < 0.01, "{side} {at}: {} of {whole}", level(&s));
        }
    }

    #[test]
    fn effects_side_by_side() {
        let mut s = Set { looping: false, ..Set::default() };
        let t = s.add_track("Pad", Instrument::prism(Some("Glass pad")));
        let c = s.add_clip(t, 0.0, 8.0).unwrap();
        for key in [45, 57, 64, 81] {
            s.clip_mut(c).unwrap().notes.push(Note { key, length: 7.0, velocity: 0.5, ..Default::default() });
        }
        let plain = bounce(&s, &none(), 48000.0, 0.5);
        let off = |a: &[f32], b: &[f32]| rms(&a.iter().zip(b).map(|(x, y)| x - y).collect::<Vec<_>>()) / rms(b);
        let split = s.add_device(t, "split").unwrap();
        fn dev(s: &mut Set, id: u64) -> &mut crate::model::Device {
            s.device_mut(id).unwrap()
        }
        // Copies of it add up to it.
        for into in 0..3 {
            dev(&mut s, split).params[0] = into as f32;
            let out = bounce(&s, &none(), 48000.0, 0.5);
            assert!(off(&out, &plain) < 1e-4, "{into}: {}", off(&out, &plain));
        }
        // By pitch it's as loud, all the way up.
        for into in 3..5 {
            dev(&mut s, split).params[0] = into as f32;
            let out = bounce(&s, &none(), 48000.0, 0.5);
            let (a, b) = (rms(&out[48000..]), rms(&plain[48000..]));
            assert!((a / b - 1.0).abs() < 0.03, "{into}: {a} {b}");
        }
        // An effect that makes one part late holds the other back to match.
        dev(&mut s, split).params[0] = 0.0;
        let lim = s.add_device_to(split, 1, "limiter").unwrap();
        dev(&mut s, lim).params[1] = 0.0;
        let after = s.add_device(t, "utility").unwrap();
        dev(&mut s, after).on = false;
        let out = bounce(&s, &none(), 48000.0, 0.5);
        assert!(off(&out, &plain) < 2e-3, "{}", off(&out, &plain));
        // What's in one part is that part's alone.
        let g = s.add_device_to(split, 1, "utility").unwrap();
        dev(&mut s, g).params[1] = 1.0; // 24 dB up
        assert_eq!(s.track(t).unwrap().devices.iter().map(|d| d.id).collect::<Vec<_>>(), [split, lim, g, after]);
        dev(&mut s, split).params[2] = -60.0;
        let out = bounce(&s, &none(), 48000.0, 0.5);
        assert!((rms(&out) / rms(&plain) - 0.5).abs() < 0.01, "only the first copy's heard");
        dev(&mut s, split).params[2] = 0.0;
        dev(&mut s, split).params[1] = -60.0;
        let out = bounce(&s, &none(), 48000.0, 0.5);
        assert!(rms(&out) > rms(&plain) * 3.0);
        // Off, it's passed by with all that's in it.
        dev(&mut s, split).on = false;
        let out = bounce(&s, &none(), 48000.0, 0.5);
        assert!(off(&out, &plain) < 1e-4, "{}", off(&out, &plain));
    }

    #[test]
    fn one_knob_turns_several() {
        use crate::model::{Modulator, Route, Source};
        let mut s = Set { looping: false, ..Set::default() };
        let pad = s.add_track("Pad", Instrument::prism(Some("Glass pad")));
        let c = s.add_clip(pad, 0.0, 8.0).unwrap();
        s.clip_mut(c).unwrap().notes.push(Note { key: 57, length: 8.0, velocity: 1.0, ..Default::default() });
        // It turns the volume down and the pan to the left.
        let mut k = Modulator::knob(900);
        k.routes.push(Route { target: Target::Volume, depth: -0.3 });
        k.routes.push(Route { target: Target::Pan, depth: -0.5 });
        s.track_mut(pad).unwrap().mods.push(k);
        let sides = |s: &Set, from: usize| {
            let out = bounce(s, &none(), 48000.0, 0.0);
            let part = &out[from * 2..(from + 24000) * 2];
            let side = |c: usize| rms(&part.chunks(2).map(|f| f[c]).collect::<Vec<_>>());
            (side(0), side(1))
        };
        let (l, r) = sides(&s, 96000);
        s.track_mut(pad).unwrap().mods[0].source = Source::Knob { value: 1.0 };
        let (l1, r1) = sides(&s, 96000);
        assert!(l1 < l * 0.6 && r1 < r * 0.01, "{l} {r} then {l1} {r1}");
        // And changes can be drawn for it, over where it's turned to.
        s.track_mut(pad).unwrap().automation.push(crate::model::Lane {
            target: Target::Knob { knob: 900 },
            points: vec![Point { beat: 0.0, value: 0.0, bend: 0.0 }],
            on: true,
        });
        let (l2, r2) = sides(&s, 96000);
        assert!((l2 / l - 1.0).abs() < 0.02 && (r2 / r - 1.0).abs() < 0.02, "{l2} {r2}");
    }

    #[test]
    fn sidechain_ducks() {
        let mut s = Set::default();
        let pad = s.add_track("Pad", Instrument::prism(Some("Glass pad")));
        let c = s.add_clip(pad, 0.0, 8.0).unwrap();
        s.clip_mut(c).unwrap().notes.push(Note {
            key: 57,
            start: 0.0,
            length: 8.0,
            velocity: 1.0,
            ..Default::default()
        });
        let kick = s.add_track("Kick", Instrument::kit());
        let c = s.add_clip(kick, 0.0, 8.0).unwrap();
        for b in 0..8 {
            s.clip_mut(c).unwrap().notes.push(Note {
                key: 36,
                start: b as f64,
                length: 0.25,
                velocity: 1.0,
                ..Default::default()
            });
        }
        s.track_mut(kick).unwrap().mute = true;
        let plain = rms(&bounce(&s, &none(), 48000.0, 0.0));
        s.add_device(pad, "compressor").unwrap();
        s.track_mut(pad).unwrap().devices[0].sidechain = Some(kick);
        let ducked = rms(&bounce(&s, &none(), 48000.0, 0.0));
        assert!(ducked < plain * 0.8, "{ducked} vs {plain}");
    }

    #[test]
    fn a_cut_recording_sounds_the_same() {
        let v: Vec<f32> = (0..48000 * 8)
            .flat_map(|i| {
                let t = i as f32 / 48000.0;
                let x = 0.3 * ((200.0 + 20.0 * t) * t * std::f32::consts::TAU).sin();
                [x, x]
            })
            .collect();
        for (name, reverse, warp, transpose, looped) in [
            ("plain", false, None, 0.0, false),
            ("up 3", false, None, 3.0, false),
            ("back", true, None, 0.0, false),
            ("back up 3", true, None, 3.0, false),
            ("warp", false, Some(100.0), 0.0, false),
            ("warp back", true, Some(100.0), 0.0, false),
            ("loop", false, None, 0.0, true),
            ("loop back", true, None, 0.0, true),
            ("loop warp", false, Some(100.0), 0.0, true),
        ] {
            let mut pool = none();
            pool.rate = 48000.0;
            pool.sounds.insert(1, Arc::new(crate::pool::Audio::new(v.clone())));
            let mut s = Set { tempo: 120.0, looping: false, ..Set::default() };
            let t = s.add_track_of("Audio", Kind::Audio, Instrument::kit());
            let a = s.add_clip(t, 0.0, 8.0).unwrap();
            let c = s.clip_mut(a).unwrap();
            c.audio = Some(AudioPart { sound: 1, offset: 0.5, reverse, warp, transpose, ..Default::default() });
            if looped {
                c.looped = Some(crate::model::Looped { start: 0.0, end: 3.0, from: 0.0 });
            }
            fill_variants(&s, &mut pool);
            let whole = bounce(&s, &pool, 48000.0, 0.0);
            crate::edit::split(&mut s, a, 3.37);
            fill_variants(&s, &mut pool);
            let cut = bounce(&s, &pool, 48000.0, 0.0);
            let worst = whole.iter().zip(&cut).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
            assert!(worst < 1e-5, "{name}: {worst}");
        }
    }

    /// What's sung to a song stays with it when the song's made faster or slower, and till then it's
    /// the very sound that was recorded.
    #[test]
    fn whats_sung_keeps_up_with_the_song() {
        // A hit on every beat at 120, as it was heard.
        let mut v = vec![0f32; 48000 * 2 * 8];
        for beat in 0..16 {
            for i in 0..2400 {
                let x = (i as f32 * 0.09).sin() * (1.0 - i as f32 / 2400.0);
                let at = (beat * 24000 + i) * 2;
                (v[at], v[at + 1]) = (x, x);
            }
        }
        let mut pool = none();
        pool.rate = 48000.0;
        pool.sounds.insert(1, Arc::new(crate::pool::Audio::new(v.clone())));
        let mut s = Set { tempo: 120.0, looping: false, ..Set::default() };
        let t = s.add_track_of("Voice", Kind::Audio, Instrument::kit());
        crate::edit::lay_recording(&mut s, t, 1, 0.0, 8.0, 0.0).unwrap();
        let out = bounce(&s, &pool, 48000.0, 0.0);
        let top = v.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        let gain = out.iter().fold(0.0f32, |m, x| m.max(x.abs())) / top;
        let off = out.iter().zip(&v).map(|(a, b)| (a - b * gain).abs()).fold(0.0, f32::max);
        assert!(off < 1e-4, "{off}");
        for bpm in [100.0, 132.0] {
            s.tempo = bpm;
            fill_variants(&s, &mut pool);
            let out = bounce(&s, &pool, 48000.0, 0.0);
            let loud = |beat: f64| {
                let i = (beat * 60.0 / bpm * 48000.0) as usize * 2;
                out[i..i + 4000].iter().fold(0.0f32, |m, x| m.max(x.abs()))
            };
            for beat in 1..15 {
                let (on, between) = (loud(beat as f64), loud(beat as f64 + 0.5));
                assert!(on > 0.2 && between < on * 0.25, "{bpm}, beat {beat}: {on} {between}");
            }
        }
    }

    /// The biggest step from one frame to the next, over what a low, steady note has.
    fn clicks(out: &[f32]) -> f32 {
        out.chunks_exact(2)
            .map(|f| f[0])
            .collect::<Vec<_>>()
            .windows(3)
            .map(|w| (w[2] - 2.0 * w[1] + w[0]).abs())
            .fold(0.0, f32::max)
    }

    /// A word taken out of a recording leaves no click, whether or not the gap's closed.
    #[test]
    fn whats_cut_out_leaves_no_click() {
        let v: Vec<f32> = (0..48000 * 8)
            .flat_map(|i| {
                let x = 0.5 * (i as f32 * 110.0 * std::f32::consts::TAU / 48000.0).cos();
                [x, x]
            })
            .collect();
        let mut pool = none();
        pool.rate = 48000.0;
        pool.sounds.insert(1, Arc::new(crate::pool::Audio::new(v)));
        let mut s = Set { tempo: 120.0, looping: false, ..Set::default() };
        let t = s.add_track_of("Voice", Kind::Audio, Instrument::kit());
        let c = crate::edit::lay_recording(&mut s, t, 1, 0.0, 8.0, 0.0).unwrap();
        // Its own beginning and end are as they were recorded.
        let inside = |out: &[f32], to: f64| clicks(&out[48000..(to * 96000.0) as usize]);
        let was = inside(&bounce(&s, &pool, 48000.0, 0.0), 7.5);
        for close in [false, true] {
            // At moments that are nowhere near each other in the wave.
            let mut s = s.clone();
            crate::edit::cut_out(&mut s, c, 5.0071, 6.3137, close).unwrap();
            let now = inside(&bounce(&s, &pool, 48000.0, 0.0), 6.5);
            assert!(now < was * 3.0 + 2e-3, "closed: {close}, {now} when it was {was}");
        }
    }

    #[test]
    fn cut_edges_and_joined_takes_dont_click() {
        let tone = |hz: f32| -> Vec<f32> {
            (0..48000 * 8)
                .flat_map(|i| {
                    let x = 0.5 * (i as f32 * hz * std::f32::consts::TAU / 48000.0).cos();
                    [x, x]
                })
                .collect()
        };
        let mut pool = none();
        pool.sounds.insert(1, Arc::new(crate::pool::Audio::new(tone(110.0))));
        let mut s = Set { tempo: 120.0, looping: false, ..Set::default() };
        let t = s.add_track_of("Audio", Kind::Audio, Instrument::kit());
        let take = |offset| AudioPart { sound: 1, offset, ..Default::default() };
        let a = s.add_clip(t, 1.0, 4.0).unwrap();
        s.clip_mut(a).unwrap().audio = Some(take(1.0));
        // On its own, cut out of the middle of a note.
        let alone = clicks(&bounce(&s, &pool, 48000.0, 0.5));
        assert!(alone < 0.02, "{alone}");
        // From one take to another and back.
        let c = s.clip_mut(a).unwrap();
        c.takes = [1.0, 3.0021]
            .iter()
            .map(|o| crate::model::Take { name: "Take".into(), notes: vec![], audio: Some(take(*o)) })
            .collect();
        crate::edit::comp(&mut s, a, 1, 2.0, 3.0).unwrap();
        let out = bounce(&s, &pool, 48000.0, 0.5);
        let joined = clicks(&out);
        assert!(joined < 0.02, "{joined}");
        // And it never drops away in between.
        for beat in [2.0, 3.0] {
            let at = (beat * 24000.0) as usize;
            let loud = |k: usize| out[2 * k..2 * (k + 440)].iter().fold(0f32, |m, x| m.max(x.abs()));
            assert!(loud(at - 200) > 0.3, "{}", loud(at - 200));
        }
    }

    /// Adding an effect, or trying its ready-made settings or a whole set, doesn't make a track
    /// jump out: on a voice and on a chord, it's not much louder than it was. (The ones that are
    /// for making things louder do.)
    #[test]
    fn effects_dont_jump_out() {
        // Something like a voice: a buzz at a singing pitch through three formants, in words.
        let sr = 48000.0f32;
        let (mut turn, mut at) = (0.0f32, [[0f32; 2]; 3]);
        let voice: Vec<f32> = (0..48000 * 4)
            .flat_map(|i| {
                let s = i as f32 / sr;
                turn = (turn + 180.0 * 2f32.powf((s * 0.7).sin() / 3.0) / sr).fract();
                let x = (1.0 - 2.0 * turn) * 0.2;
                let mut y = 0.0;
                for (a, (hz, q, g)) in at.iter_mut().zip([(600.0, 8.0, 1.0), (1200.0, 10.0, 0.5), (2700.0, 12.0, 0.3)])
                {
                    let w = 2.0 * (std::f32::consts::PI * hz / sr).sin();
                    a[1] += w * (x - a[0] - a[1] / q);
                    a[0] += w * a[1];
                    y += a[1] * g / q * 2.0;
                }
                let y = y * ((s * 2.2 * std::f32::consts::TAU).sin() * 0.5 + 0.5);
                [y, y]
            })
            .collect();
        let mut pool = none();
        pool.rate = 48000.0;
        pool.sounds.insert(1, Arc::new(crate::pool::Audio::new(voice)));
        let mut sung = Set { tempo: 120.0, looping: false, ..Set::default() };
        let t = sung.add_track_of("Voice", Kind::Audio, Instrument::kit());
        let c = sung.add_clip(t, 0.0, 8.0).unwrap();
        sung.clip_mut(c).unwrap().audio = Some(AudioPart { sound: 1, ..Default::default() });
        let mut pad = Set::demo();
        pad.looping = false;
        pad.tracks.truncate(1);
        pad.tracks[0].devices.clear();
        pad.tracks[0].sends.clear();
        let loud = |s: &Set, ds: &[crate::model::Device]| {
            let mut s = s.clone();
            s.tracks[0].devices = ds.iter().map(|d| crate::model::Device { id: s.new_id(), ..d.clone() }).collect();
            crate::export::loudness(&bounce(&s, &pool, 48000.0, 0.0), 48000)
        };
        let mut all: Vec<(String, Vec<crate::model::Device>)> = vec![];
        for (n, ..) in crate::presets::CHAINS.iter().filter(|c| c.0 != "Finished song") {
            all.push((n.to_string(), crate::presets::get(None, n).unwrap()));
        }
        for d in crate::devices::all().iter().filter(|d| !["split", "outside", "looper", "limiter"].contains(&d.kind)) {
            let mut s = Set::default();
            let id = s.add_track_of("x", Kind::Audio, Instrument::kit());
            s.add_device(id, d.kind);
            all.push((d.name.to_string(), s.track(id).unwrap().devices.clone()));
            for n in crate::presets::ready(d.kind) {
                all.push((format!("{} / {n}", d.name), crate::presets::get(Some(d.kind), n).unwrap()));
            }
        }
        let dry = [loud(&sung, &[]), loud(&pad, &[])];
        let mut bad = vec![];
        for (name, ds) in all {
            let more = [loud(&sung, &ds) - dry[0], loud(&pad, &ds) - dry[1]];
            if more[0] + more[1] > 8.0 || more[0].max(more[1]) > 6.0 {
                bad.push(format!("{name}: {more:+.1?} dB"));
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    /// A track that plays one sound: a chord, or a line if it's a bass.
    fn plays(inst: Instrument) -> Set {
        let bass = inst.label().starts_with("Bass");
        let mut s = Set { tempo: 120.0, looping: false, ..Set::default() };
        let t = s.add_track("x", inst);
        s.track_mut(t).unwrap().volume = 0.0;
        let c = s.add_clip(t, 0.0, 8.0).unwrap();
        let note = |start: f64, length: f64, key: u8| crate::model::Note {
            key,
            start,
            length,
            velocity: 0.8,
            ..Default::default()
        };
        let bar = |b: f64| match bass {
            true => [36, 36, 43, 34].iter().enumerate().map(|(k, n)| note(b + k as f64 * 0.5, 0.45, *n)).collect(),
            false => [60, 64, 67].iter().map(|n| note(b, 1.8, *n)).collect::<Vec<_>>(),
        };
        s.clip_mut(c).unwrap().notes = (0..4).flat_map(|b| bar(b as f64 * 2.0)).collect();
        s
    }

    fn how_loud(s: &Set) -> f32 {
        crate::export::loudness(&bounce(s, &none(), 48000.0, 0.0), 48000)
    }

    /// Trying one sound after another isn't a shock. (Effects are as quiet as they like, and what's
    /// struck is short: those only mustn't be too loud.)
    #[test]
    fn sounds_are_as_loud_as_each_other() {
        let synth = crate::sounds::SYNTH.iter().map(|s| Instrument::prism(Some(s.1)));
        let more = crate::instrument::PRISM_PATCHES.iter().map(|p| Instrument::prism(Some(p.0)));
        let own = crate::model::Synth::ALL.into_iter().flat_map(|y| y.sounds());
        let own = own.filter_map(|s| Instrument::own(s.1));
        let mut bad = vec![];
        for i in synth.chain(more).chain(own) {
            let (label, loud) = (i.label(), how_loud(&plays(i)));
            let (least, most) = match label.split(" · ").next().unwrap() {
                // Their outputs are about as low as they go.
                _ if label.ends_with("Glacier") || label.ends_with("Starlight") => (-21.5, -12.5),
                "Effect" => (-40.0, -13.5),
                "Pluck" => (-22.5, -14.0),
                "Bass" => (-22.5, -16.0),
                _ => (-21.5, -14.0),
            };
            if !(least..=most).contains(&loud) {
                bad.push(format!("{label}: {loud:.1}"));
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    /// A song from before the sounds were levelled is as loud as it was.
    #[test]
    fn older_songs_keep_their_loudness() {
        for (name, moved) in [("Glass choir", -7.5), ("Reese", 6.0), ("Wobble", 6.0)] {
            let s = plays(Instrument::prism(Some(name)));
            let now = how_loud(&s);
            let old = s.to_json().replacen("\"version\": 3", "\"version\": 2", 1);
            let old = Set::from_json(&old).unwrap();
            assert!((now - how_loud(&old) - moved).abs() < 0.2, "{name}");
            assert_eq!(Set::from_json(&old.to_json()).unwrap(), old, "only once");
        }
    }

    #[test]
    fn overlapping_clips_crossfade() {
        let mut pool = none();
        pool.sounds.insert(1, Arc::new(crate::pool::Audio::new(vec![0.0; 2 * 96000])));
        pool.sounds.insert(2, Arc::new(crate::pool::Audio::new(vec![0.5; 2 * 96000])));
        let mut s = Set { tempo: 120.0, looping: false, ..Set::default() };
        let t = s.add_track_of("Audio", Kind::Audio, Instrument::kit());
        let part = |sound| AudioPart {
            sound,
            offset: 0.0,
            gain: 0.0,
            fade_in: 0.0,
            fade_out: 0.0,
            reverse: false,
            warp: None,
            transpose: 0.0,
            ..Default::default()
        };
        let a = s.add_clip(t, 0.0, 4.0).unwrap();
        s.clip_mut(a).unwrap().audio = Some(part(1));
        let b = s.add_clip(t, 2.0, 4.0).unwrap();
        s.clip_mut(b).unwrap().audio = Some(part(2));
        let out = bounce(&s, &pool, 48000.0, 0.0);
        // B comes in from nothing at beat 2 and is all there by beat 4, where A ends.
        let at = |beat: f64| out[2 * (beat * 24000.0) as usize];
        assert!(at(2.0) < 0.01, "{}", at(2.0));
        assert!(at(3.0) > 0.3 && at(3.0) < 0.4, "{}", at(3.0));
        assert!((at(4.5) - 0.5).abs() < 0.01, "{}", at(4.5));
    }

    #[test]
    fn audio_clips_play() {
        let mut pool = none();
        // A second of a 440 Hz tone.
        let tone: Vec<f32> = (0..48000)
            .flat_map(|i| {
                let v = 0.5 * (i as f32 * 440.0 * std::f32::consts::TAU / 48000.0).sin();
                [v, v]
            })
            .collect();
        pool.sounds.insert(7, Arc::new(crate::pool::Audio::new(tone)));
        let mut s = Set { tempo: 120.0, ..Set::default() };
        let t = s.add_track_of("Audio", Kind::Audio, Instrument::kit());
        let c = s.add_clip(t, 1.0, 2.0).unwrap();
        s.clip_mut(c).unwrap().audio = Some(AudioPart {
            sound: 7,
            offset: 0.0,
            gain: 0.0,
            fade_in: 0.0,
            fade_out: 0.0,
            reverse: false,
            warp: None,
            transpose: 0.0,
            ..Default::default()
        });
        let out = bounce(&s, &pool, 48000.0, 0.0);
        let at = onset(&out, 1e-3).unwrap();
        assert!((24000..24030).contains(&at), "starts at its beat: {at}");
        assert!((rms(&out[2 * 24000..2 * 72000]) - 0.3535).abs() < 0.01);
        // Warped from 60 BPM at 120: half as long, same pitch.
        s.clip_mut(c).unwrap().audio.as_mut().unwrap().warp = Some(60.0);
        s.clip_mut(c).unwrap().length = 4.0;
        let out = bounce(&s, &pool, 48000.0, 0.0);
        let sounding = out.chunks(2).filter(|f| f[0].abs() > 1e-3).count();
        assert!((sounding as i64 - 24000).abs() < 2000, "half a second: {sounding}");
    }

    #[test]
    fn loops_back() {
        let s = Set { looping: true, loop_start: 0.0, loop_end: 2.0, ..kick_at(0.0) };
        let (mut p, mut h) = start(&s);
        h.send(Command::Play);
        let mut out = vec![0f32; 48000 * 2 * 3 / 2]; // 1.5 s = 3 beats
        p.process(&mut out);
        let b = h.shared.beat();
        assert!((b - 1.0).abs() < 1e-6, "wrapped to beat {b}");
        assert!(h.shared.playing());
    }

    #[test]
    fn records_midi_after_a_count_in() {
        let mut s = Set { tempo: 120.0, looping: false, ..Set::default() };
        let t = s.add_track("Keys", Instrument::sampler("Keys"));
        s.track_mut(t).unwrap().arm = true;
        let (mut p, mut h) = start(&s);
        h.send(Command::Record { from: 4.0, count_in: 4.0, clicks: true, tracks: Recorded::of(&s) });
        let mut out = vec![0f32; 2 * 512];
        p.process(&mut out);
        assert!(h.shared.beat() < 4.0 && h.shared.playing() && !h.shared.recording());
        h.send(Command::Live { key: 60, velocity: 0.9, on: true });
        p.process(&mut out);
        assert!(h.notes.pop().is_err(), "nothing recorded in the count-in");
        let mut big = vec![0f32; 2 * 48000 * 2];
        p.process(&mut big);
        assert!(h.shared.recording());
        h.send(Command::Live { key: 62, velocity: 0.9, on: true });
        p.process(&mut out);
        let n = h.notes.pop().unwrap();
        assert_eq!(n.key, 62);
        assert!(n.beat >= 4.0);
        assert!(rms(&big) > 0.0, "the click counts in and the note plays");
    }

    /// The first note's often played a hair before the count's done. It's kept, on the beat.
    #[test]
    fn an_early_first_note_is_kept() {
        let mut s = Set { tempo: 120.0, looping: false, ..Set::default() };
        let t = s.add_track("Keys", Instrument::sampler("Keys"));
        s.track_mut(t).unwrap().arm = true;
        let (mut p, mut h) = start(&s);
        h.send(Command::Record { from: 4.0, count_in: 4.0, clicks: true, tracks: Recorded::of(&s) });
        // To a tenth of a beat before it.
        let mut out = vec![0f32; 2 * (24000.0 * 3.9) as usize];
        p.process(&mut out);
        h.send(Command::Live { key: 60, velocity: 0.9, on: true });
        p.process(&mut out[..2 * 9600]);
        h.send(Command::Live { key: 60, velocity: 0.0, on: false });
        p.process(&mut out[..2 * 512]);
        let (on, off) = (h.notes.pop().unwrap(), h.notes.pop().unwrap());
        assert!(on.on && on.beat == 4.0 && !off.on && off.beat > 4.2, "{on:?} {off:?}");
    }

    /// With nothing to play along to there's a click, for that take only.
    #[test]
    fn a_take_can_have_a_click() {
        let mut s = Set { tempo: 120.0, looping: false, ..Set::default() };
        s.add_track("Keys", Instrument::sampler("Keys"));
        let (mut p, mut h) = start(&s);
        let mut beat = vec![0f32; 2 * 24000];
        let mut hear = |p: &mut Player| {
            p.process(&mut beat);
            rms(&beat)
        };
        h.send(Command::Record { from: 0.0, count_in: 0.0, clicks: true, tracks: Recorded::of(&s) });
        assert_eq!(hear(&mut p), 0.0);
        h.send(Command::Click(true));
        assert!(hear(&mut p) > 0.001);
        h.send(Command::Stop);
        h.send(Command::Play);
        hear(&mut p);
        assert_eq!(hear(&mut p), 0.0, "not after it");
    }

    #[test]
    fn steps_and_followers() {
        use crate::model::{Modulator, Route, Source};
        // A pad held 8 beats; steps on its volume: up, down.
        let pad_set = |m: Modulator| {
            let mut s = Set { looping: false, ..Set::default() };
            let pad = s.add_track("Pad", Instrument::prism(Some("Glass pad")));
            let c = s.add_clip(pad, 0.0, 8.0).unwrap();
            s.clip_mut(c).unwrap().notes.push(Note {
                key: 57,
                start: 0.0,
                length: 8.0,
                velocity: 1.0,
                ..Default::default()
            });
            s.track_mut(pad).unwrap().mods.push(m);
            s
        };
        let mut m = Modulator::steps(900);
        m.source = Source::Steps { beats: 1.0, values: vec![1.0, -1.0] };
        m.routes.push(Route { target: Target::Volume, depth: 1.0 });
        let out = bounce(&pad_set(m), &none(), 48000.0, 0.0);
        let win = |b: f64| rms(&out[((b * 24000.0) as usize + 2000) * 2..((b * 24000.0) as usize + 20000) * 2]);
        assert!(win(3.0) < win(2.0) * 0.05, "{} then {}", win(2.0), win(3.0));

        // A follower on a muted kick turns the pad's utility up only when the kick hits.
        let mut s = pad_set(Modulator::lfo(901));
        s.tracks[0].mods.clear();
        let pad = s.tracks[0].id;
        let kick = s.add_track("Kick", Instrument::kit());
        let c = s.add_clip(kick, 0.0, 8.0).unwrap();
        s.clip_mut(c).unwrap().notes.push(Note {
            key: 36,
            start: 4.0,
            length: 0.25,
            velocity: 1.0,
            ..Default::default()
        });
        s.track_mut(kick).unwrap().mute = true;
        let u = s.add_device(pad, "utility").unwrap();
        s.track_mut(pad).unwrap().devices[0].params[1] = 0.0;
        let mut f = Modulator::follower(902);
        f.source = Source::Follower { track: Some(kick), attack: 0.001, release: 0.05, gain: 12.0 };
        f.routes.push(Route { target: Target::Device { device: u, param: 1 }, depth: 0.5 });
        s.track_mut(pad).unwrap().mods.push(f);
        let out = bounce(&s, &none(), 48000.0, 0.0);
        let at = |b: f64| rms(&out[((b * 24000.0) as usize + 200) * 2..((b * 24000.0) as usize + 3000) * 2]);
        assert!(at(4.0) > at(2.0) * 4.0, "{} when it hits, {} before", at(4.0), at(2.0));
    }

    #[test]
    fn chance_and_flams() {
        let mut s = kick_at(1.0);
        s.looping = false;
        let onset = |s: &Set| bounce(s, &none(), 48000.0, 0.0).chunks(2).position(|f| f[0].abs() > 1e-3);
        let plain = onset(&s).unwrap();
        s.tracks[0].clips[0].notes[0].flam = true;
        let flam = onset(&s).unwrap();
        assert!(plain - flam > 600 && plain - flam < 1200, "a grace hit first: {plain} {flam}");
        s.tracks[0].clips[0].notes[0].flam = false;
        s.tracks[0].clips[0].notes[0].chance = 0.0;
        assert_eq!(onset(&s), None, "never");
    }

    /// A set with every way one track can depend on another.
    fn tangled(tracks: usize) -> Set {
        use crate::model::{Modulator, Route};
        let mut s = Set { tempo: 128.0, looping: false, ..Set::default() };
        let outer = s.add_track_of("Outer", Kind::Group, Instrument::kit());
        let inner = s.add_track_of("Inner", Kind::Group, Instrument::kit());
        let verb = s.add_track_of("Verb", Kind::Return, Instrument::kit());
        let echo = s.add_track_of("Echo", Kind::Return, Instrument::kit());
        s.track_mut(inner).unwrap().output = Some(outer);
        s.add_device(verb, "reverb");
        s.add_device(echo, "delay");
        s.add_device(outer, "compressor");
        let mut ids = vec![];
        for i in 0..tracks {
            let inst = match i % 3 {
                0 => Instrument::prism(Some(["Wide saws", "Reese", "Glass pad"][i / 3 % 3])),
                1 => Instrument::kit(),
                _ => Instrument::sampler("Keys"),
            };
            let t = s.add_track(&format!("T{i}"), inst);
            ids.push(t);
            let c = s.add_clip(t, 0.0, 8.0).unwrap();
            for k in 0..16 {
                s.clip_mut(c).unwrap().notes.push(Note {
                    key: if i % 3 == 1 { 36 + (k % 8) as u8 } else { 40 + ((i * 5 + k * 3) % 36) as u8 },
                    start: k as f64 * 0.5 + (i % 4) as f64 * 0.07,
                    length: 0.7,
                    velocity: 0.8,
                    ..Default::default()
                });
            }
            let t = s.track_mut(t).unwrap();
            t.volume = -12.0;
            t.output = [None, Some(inner), Some(outer)][i % 3];
            t.sends.push(Send { to: verb, level: -9.0, pre: i % 2 == 0 });
            t.sends.push(Send { to: echo, level: -12.0, pre: i % 2 == 1 });
        }
        for i in 0..tracks {
            // Ducked by the next track, and moved by the one before: listening both ways.
            let (next, before) = (ids[(i + 1) % tracks], ids[(i + tracks - 1) % tracks]);
            s.add_device(ids[i], "compressor");
            let t = s.track_mut(ids[i]).unwrap();
            if i % 2 == 0 {
                t.devices[0].sidechain = Some(next);
            }
            if i % 4 == 1 {
                t.mods.push(Modulator {
                    source: Source::Follower { track: Some(before), attack: 0.01, release: 0.1, gain: 0.0 },
                    routes: vec![Route { target: Target::Pan, depth: 0.5 }],
                    ..Modulator::follower(900 + i as u64)
                });
            }
        }
        s
    }

    /// A full ring drops whole frames, so left stays left and a take can be finished.
    #[test]
    fn frames_are_never_split() {
        let (mut to, mut from) = rtrb::RingBuffer::<f32>::new(2 * INPUTS + 1);
        for i in 0..4 {
            push_frame(&mut to, &[i as f32; INPUTS]);
        }
        let got: Vec<f32> = std::iter::from_fn(|| from.pop().ok()).collect();
        assert_eq!(got, [[0.0; INPUTS], [1.0; INPUTS]].concat());
    }

    #[test]
    fn many_cores_sound_the_same() {
        let s = tangled(12);
        let one = bounce_on(1, &s, &none(), 48000.0, 1.0);
        assert!(rms(&one) > 0.01);
        for cores in [2, 4, 7] {
            let many = bounce_on(cores, &s, &none(), 48000.0, 1.0);
            let same = one.len() == many.len() && one.iter().zip(&many).all(|(a, b)| a.to_bits() == b.to_bits());
            assert!(same, "{cores} cores");
        }
    }

    #[test]
    fn cores_and_changes_while_playing() {
        // Tracks come and go, and the playhead jumps, with helpers at work.
        let s = tangled(6);
        let run = |cores: usize| {
            let (mut p, mut h) = start(&s);
            p.use_cores(cores, false);
            h.send(Command::Watch(s.tracks[5].id));
            h.send(Command::Play);
            let mut all = vec![];
            let mut heard = 0;
            for i in 0..300 {
                if i % 50 == 25 {
                    let mut x = s.clone();
                    x.tracks.remove(5 + i / 50 % 3);
                    let plan = Arc::new(crate::plan::plan(&x));
                    h.send(Command::Song {
                        set: Arc::new(x),
                        plan,
                        instruments: vec![],
                        devices: vec![],
                        values: vec![],
                    });
                    h.send(Command::Seek(i as f64 / 100.0));
                }
                let mut out = vec![0f32; [128, 512, 77][i % 3] * 2];
                p.process(&mut out);
                all.extend(out);
                while h.tap.pop().is_ok() {
                    heard += 1;
                }
                h.collect();
            }
            (all, heard)
        };
        let (a, b) = (run(1), run(4));
        assert!(rms(&a.0) > 0.005 && a.1 > 0);
        assert!(a == b);
    }

    /// How much faster more cores are: `cargo test --release cores_bench -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn cores_bench() {
        for (name, s) in [
            ("tangled", tangled(24)),
            ("side by side", {
                let mut s = tangled(24);
                for t in &mut s.tracks {
                    t.mods.clear();
                    t.devices.iter_mut().for_each(|d| d.sidechain = None);
                }
                s
            }),
        ] {
            let mut first = 0.0;
            for cores in (0..).map(|k| 1 << k).take_while(|c| *c <= crate::cores::available()) {
                // Only the playing: making the instruments is another matter.
                let (mut p, mut h) = start(&s);
                p.use_cores(cores, true);
                p.take_commands();
                h.send(Command::Play);
                let mut out = vec![0f32; 512];
                let blocks = 48000 * 4 / 256;
                let from = std::time::Instant::now();
                for _ in 0..blocks {
                    p.process(&mut out);
                }
                let took = from.elapsed().as_secs_f64();
                if cores == 1 {
                    first = took;
                }
                let long = blocks as f64 * 256.0 / 48000.0;
                println!("{name}: {cores} cores: {:.0}% of real time, {:.2}x", took / long * 100.0, first / took);
            }
        }
    }

    #[test]
    fn latency_is_compensated() {
        // Two kicks on one beat, one through a limiter (it looks ahead): they still land together.
        let mut s = Set { looping: false, ..Set::default() };
        for name in ["A", "B"] {
            let t = s.add_track(name, Instrument::kit());
            let c = s.add_clip(t, 0.0, 4.0).unwrap();
            s.clip_mut(c).unwrap().notes.push(Note {
                key: 36,
                start: 1.0,
                length: 0.25,
                velocity: 1.0,
                ..Default::default()
            });
        }
        let b = s.tracks[1].id;
        s.add_device(b, "limiter");
        s.track_mut(b).unwrap().devices[0].params[1] = 0.0; // ceiling 0 dB: it only delays
        let onset = |s: &Set| {
            let out = bounce(s, &none(), 48000.0, 0.0);
            out.chunks(2).position(|f| f[0].abs() > 1e-3).unwrap()
        };
        let solo = |s: &Set, i: usize| {
            let mut x = s.clone();
            x.tracks[i].solo = true;
            x
        };
        let (a, bb) = (onset(&solo(&s, 0)), onset(&solo(&s, 1)));
        assert!(a.abs_diff(bb) <= 1, "{a} vs {bb}");
        assert!(a.abs_diff(24000) <= 2, "on the beat, the delay cut off the front: {a}");
    }

    #[test]
    fn the_chosen_track_plays_and_the_pedal_holds() {
        let mut s = Set { looping: false, ..Set::default() };
        let a = s.add_track("A", Instrument::prism(None));
        let b = s.add_track("B", Instrument::prism(None));
        for t in &mut s.tracks {
            t.arm = false;
        }
        let (mut p, mut h) = start(&s);
        let (mut tx, rx) = rtrb::RingBuffer::<[u8; 4]>::new(64);
        h.send(Command::Midi(Some(rx)));
        let mut out = vec![0f32; 2 * 512];
        let mut step = |p: &mut Player| {
            p.process(&mut out);
            [a, b].map(|id| p.strips.iter().find(|s| s.id == id).unwrap().live)
        };
        let c = 1u128 << 60;
        tx.push([0x90, 60, 100, 0]).unwrap();
        assert_eq!(step(&mut p), [0, 0], "nothing is armed or chosen");
        h.send(Command::Focus(b));
        tx.push([0x90, 60, 100, 0]).unwrap();
        assert_eq!(step(&mut p), [0, c]);
        // Another is chosen with the key down: it still ends where it began.
        h.send(Command::Focus(a));
        step(&mut p);
        tx.push([0x80, 60, 0, 0]).unwrap();
        assert_eq!(step(&mut p), [0, 0]);
        // The pedal holds what's let go of, until it's up.
        for m in [[0xb0, 64, 127], [0x90, 60, 100], [0x80, 60, 0]] {
            let [a, b, c] = m;
            tx.push([a, b, c, 0]).unwrap();
        }
        assert_eq!(step(&mut p), [c, 0]);
        tx.push([0xb0, 64, 0, 0]).unwrap();
        assert_eq!(step(&mut p), [0, 0]);
    }

    /// A set with two scenes of one-bar clips on one track, and a lower note on its timeline.
    fn grid_set() -> (Set, u64, [u64; 2]) {
        use crate::model::{Looped, Note};
        let mut s = Set { looping: true, loop_start: 0.0, loop_end: 16.0, tempo: 120.0, ..Set::default() };
        let t = s.add_track("Lead", Instrument::prism(None));
        let c = s.add_clip(t, 0.0, 16.0).unwrap();
        s.clip_mut(c).unwrap().notes = vec![Note { key: 40, length: 16.0, ..Default::default() }];
        let ids = [60u8, 72].map(|key| {
            let scene = s.add_scene();
            let id = s.add_clip(t, 0.0, 4.0).unwrap();
            let mut clip = s.track_mut(t).unwrap().clips.pop().unwrap();
            clip.looped = Some(Looped { start: 0.0, end: 4.0, from: 0.0 });
            clip.notes = vec![Note { key, length: 1.0, ..Default::default() }];
            s.put_in_slot(t, scene, clip);
            id
        });
        (s, t, ids)
    }

    /// Play until this beat of the time played, and say what's held.
    fn play_to(p: &mut Player, run: f64) -> Vec<u8> {
        let mut out = [0f32; 128];
        while p.run() < run {
            p.process(&mut out);
        }
        p.strips[0].held.iter().map(|h| h.key).collect()
    }

    #[test]
    fn the_grid_starts_on_the_bar_and_plays_through_the_loop() {
        let (s, track, [a, b]) = grid_set();
        let (mut p, mut h) = start(&s);
        h.send(Command::Play);
        assert_eq!(play_to(&mut p, 1.0), [40]);
        h.send(Command::Grid(Grid::Start { track, clip: a, now: false, stutter: false }));
        assert_eq!(play_to(&mut p, 3.9), [40], "not till the bar");
        assert_eq!(play_to(&mut p, 4.1), [60]);
        assert_eq!(play_to(&mut p, 5.5), [0u8; 0]);
        assert_eq!(play_to(&mut p, 8.1), [60], "round again");
        assert_eq!(h.shared.grid(0).0, a);
        // The song goes round at 16; the clip doesn't notice.
        for bar in 3..7 {
            assert_eq!(play_to(&mut p, bar as f64 * 4.0 + 0.1), [60]);
            assert_eq!(play_to(&mut p, bar as f64 * 4.0 + 1.5), [0u8; 0]);
        }
        assert!(p.beat() < 16.0);
        // The other one, carrying on or not, then nothing, then the song.
        h.send(Command::Grid(Grid::Start { track, clip: b, now: false, stutter: false }));
        assert_eq!(play_to(&mut p, 28.1), [72]);
        h.send(Command::Grid(Grid::Stop { track, now: false }));
        assert_eq!(play_to(&mut p, 32.1), [0u8; 0]);
        assert_eq!(h.shared.grid(0).0, NOTHING);
        h.send(Command::Grid(Grid::Song));
        assert_eq!(play_to(&mut p, 33.0), [0u8; 0], "the song's note began long ago");
        h.send(Command::Stop);
        p.process(&mut [0f32; 128]);
        assert_eq!(h.shared.grid(0).0, 0);
    }

    #[test]
    fn grid_clips_follow_on() {
        use crate::model::Then;
        let (mut s, track, [a, b]) = grid_set();
        s.slot_mut(a).unwrap().launch.then = Some(Then { after: 4.0, go: Go::Next, chance: 1.0 });
        let last = s.slot_mut(b).unwrap();
        last.clip.looped = None;
        let (mut p, mut h) = start(&s);
        h.send(Command::Grid(Grid::Quiet));
        h.send(Command::Grid(Grid::Start { track, clip: a, now: true, stutter: false }));
        h.send(Command::Play);
        assert_eq!(play_to(&mut p, 0.1), [60], "at once, from stopped");
        assert_eq!(play_to(&mut p, 4.1), [72]);
        assert_eq!(play_to(&mut p, 8.1), [0u8; 0], "one that doesn't repeat ends");
        assert_eq!(h.shared.grid(0).0, NOTHING);
        // What was played is said, for the timeline.
        h.send(Command::Record { from: 0.0, count_in: 0.0, clicks: true, tracks: Recorded::of(&s) });
        p.process(&mut [0f32; 128]);
        h.send(Command::Grid(Grid::Start { track, clip: b, now: false, stutter: false }));
        let run = p.run();
        play_to(&mut p, run + 10.0);
        let t: Vec<_> = std::iter::from_fn(|| h.turned.pop().ok())
            .filter(|t| t.track == track)
            .map(|t| (t.beat, t.on == On::Nothing))
            .collect();
        assert_eq!(t, [(0.0, true), (4.0, false), (8.0, true)]);
    }

    #[test]
    fn note_effects_play_clips_and_keys() {
        use crate::model::Note;
        use crate::notefx::{Does, NoteFx, Order};
        let mut s = Set { looping: true, loop_start: 0.0, loop_end: 4.0, tempo: 120.0, ..Set::default() };
        let t = s.add_track("Lead", Instrument::prism(None));
        let c = s.add_clip(t, 0.0, 4.0).unwrap();
        s.clip_mut(c).unwrap().notes = vec![Note { key: 60, length: 1.0, ..Default::default() }];
        let does = Does::Arp { order: Order::Up, rate: 0.5, gate: 0.5, octaves: 2 };
        s.track_mut(t).unwrap().note_fx = vec![NoteFx { id: 99, on: true, does }];
        let (mut p, mut h) = start(&s);
        h.send(Command::Play);
        let mut seen = vec![];
        let mut out = [0f32; 128];
        let mut upto = |p: &mut Player, run: f64| {
            while p.run() < run {
                let b = p.run();
                p.process(&mut out);
                seen.extend(p.strips[0].events.iter().filter(|e| e.on).map(|e| ((b * 100.0).round() / 100.0, e.key)));
            }
            std::mem::take(&mut seen)
        };
        assert_eq!(upto(&mut p, 3.9), [(0.0, 60), (0.5, 72)]);
        // Held by hand through the end of the loop, it goes on past it.
        h.send(Command::Focus(t));
        h.send(Command::Live { key: 48, velocity: 0.8, on: true });
        let keys: Vec<u8> = upto(&mut p, 6.4).iter().map(|k| k.1).collect();
        assert_eq!(keys, [48, 60, 48, 60, 48], "up its two octaves, over and over");
        h.send(Command::Live { key: 48, velocity: 0.0, on: false });
        assert!(upto(&mut p, 7.9).is_empty() && !p.strips[0].chain.busy());
    }

    #[test]
    fn layers_play_along() {
        use crate::model::{Hears, Note};
        let mut s = Set { looping: false, ..Set::default() };
        let t = s.add_track("Drums", Instrument::kit());
        let c = s.add_clip(t, 0.0, 4.0).unwrap();
        s.clip_mut(c).unwrap().notes = vec![
            Note { key: 36, length: 0.5, ..Default::default() },
            Note { key: 38, length: 0.5, velocity: 0.3, ..Default::default() },
        ];
        // One plays the kick's key instead of it, an octave up; one, whatever's hit softly.
        let low = Hears { low: 36, high: 36, transpose: 12, instead: true, ..Hears::all_of(t) };
        let a = s.add_layer(t, "A", Instrument::prism(None), low).unwrap();
        let soft = Hears { hard: 0.5, ..Hears::all_of(t) };
        let b = s.add_layer(t, "B", Instrument::prism(None), soft).unwrap();
        assert_eq!(s.tracks.iter().map(|t| t.id).collect::<Vec<_>>(), [t, a, b], "under what they're layers of");
        let (mut p, mut h) = start(&s);
        h.send(Command::Play);
        let mut out = [0f32; 128];
        p.process(&mut out);
        let ons = |p: &Player, i: usize| p.strips[i].events.iter().filter(|e| e.on).map(|e| e.key).collect::<Vec<_>>();
        assert_eq!((ons(&p, 1), ons(&p, 2)), (vec![48], vec![38]));
        assert_eq!(p.strips[0].leaves, 1 << 36);
        for _ in 0..1000 {
            p.process(&mut out);
        }
        // By hand on the drums, they hear it too.
        h.send(Command::Focus(t));
        h.send(Command::Live { key: 36, velocity: 0.9, on: true });
        p.process(&mut out);
        assert_eq!((ons(&p, 1), ons(&p, 2)), (vec![48], vec![]));
        // Heard with it when it's soloed, and it with them.
        s.track_mut(t).unwrap().solo = true;
        s.add_track("Other", Instrument::prism(None));
        let plan = crate::plan::plan(&s);
        assert_eq!(plan.slots.iter().take(4).map(|x| x.audible).collect::<Vec<_>>(), [true, true, true, false]);
    }

    #[test]
    fn repeating_clips() {
        use crate::model::{Looped, Moved, Note, Point};
        let mut s = Set { looping: false, tempo: 120.0, ..Set::default() };
        let t = s.add_track("Lead", Instrument::sampler("Keys"));
        let id = s.add_clip(t, 1.0, 8.0).unwrap();
        let c = s.clip_mut(id).unwrap();
        c.notes = [(0.0, 60), (1.0, 64), (1.9, 67), (2.5, 72)]
            .map(|(start, key)| Note { key, start, length: 0.5, ..Default::default() })
            .to_vec();
        c.moved = vec![Moved {
            ctl: Ctl::Bend,
            points: vec![Point { beat: 0.0, value: 0.0, bend: 0.0 }, Point { beat: 2.0, value: 1.0, bend: 0.0 }],
        }];
        // Sets off at 0.5, then round 0 .. 2: the last note is outside it.
        c.looped = Some(Looped { start: 0.0, end: 2.0, from: 0.5 });
        let p: Vec<_> = c.passes(0.0, 8.0).map(|p| (p.at, p.from, p.to)).collect();
        assert_eq!(p, [(0.0, 0.5, 2.0), (1.5, 0.0, 2.0), (3.5, 0.0, 2.0), (5.5, 0.0, 2.0), (7.5, 0.0, 0.5)]);
        assert_eq!((c.content_at(0.0), c.content_at(1.5), c.content_at(4.0)), (0.5, 0.0, 0.5));
        assert_eq!(c.passes(3.6, 3.7).count(), 1);
        let whole = bounce(&s, &none(), 48000.0, 0.0);
        assert!(whole.iter().any(|x| x.abs() > 0.01));
        // Written out as notes it's the same, and so it is cut in two, and with its start pulled in.
        let same = |s: &Set, from: usize| {
            let o = bounce(s, &none(), 48000.0, 0.0);
            let d = whole.iter().zip(&o).skip(from).map(|(a, b)| (a - b).abs()).fold(0f32, f32::max);
            assert!(d < 0.02, "{d}");
        };
        let mut w = s.clone();
        crate::edit::set_looping(&mut w, id, false);
        assert_eq!(w.clip(id).unwrap().1.notes.len(), 2 + 3 + 3 + 3 + 1);
        same(&w, 0);
        let mut w = s.clone();
        crate::edit::split(&mut w, id, 5.0).unwrap();
        assert_eq!(w.tracks[0].clips.len(), 2);
        same(&w, 0);
        let mut w = s.clone();
        crate::edit::trim(&mut w, id, 4.0, 5.0);
        assert_eq!(w.clip(id).unwrap().1.looped.unwrap().from, 1.5);
        crate::edit::trim(&mut w, id, 1.0, 8.0);
        assert_eq!(w.clip(id).unwrap().1.looped.unwrap().from, 0.5);
        same(&w, 0);
    }

    #[test]
    fn headphones_hear_what_the_room_doesnt() {
        let mut s = Set { looping: false, metronome: true, ..Set::default() };
        let t = s.add_track("Synth", Instrument::prism(None));
        let c = s.add_clip(t, 0.0, 4.0).unwrap();
        s.clip_mut(c).unwrap().notes = vec![Note { key: 60, length: 4.0, ..Default::default() }];
        // Its fader's down, and it's picked to be listened to.
        (s.track_mut(t).unwrap().volume, s.track_mut(t).unwrap().cue) = (-60.0, true);
        let play = |s: &Set| {
            let (mut p, mut h) = player(48000.0);
            let (to, mut from) = RingBuffer::new(96000 * 2);
            p.listen_apart(to);
            let (instruments, devices) = engines(s, 48000.0);
            let plan = Arc::new(crate::plan::plan(s));
            h.send(Command::Song { set: Arc::new(s.clone()), plan, instruments, devices, values: vec![] });
            h.send(Command::Play);
            let mut out = vec![0f32; 96000];
            out.chunks_mut(1024).for_each(|b| p.process(b));
            (rms(&out), rms(&std::iter::from_fn(|| from.pop().ok()).collect::<Vec<_>>()))
        };
        let (room, own) = play(&s);
        assert!(room < 1e-3 && own > 0.01, "{room} {own}");
        // The click alone is still only for whoever's playing.
        s.track_mut(t).unwrap().cue = false;
        let (room, own) = play(&s);
        assert!(room < 1e-3 && own > 0.003, "{room} {own}");
    }

    #[test]
    fn two_clocks_are_kept_together() {
        // One card a little fast, the other at another rate: neither runs dry nor falls behind.
        let (mut to, from) = RingBuffer::<f32>::new(24000);
        let mut c = Catch::new(from, 48000.0, 44100.0);
        let (mut gaps, mut heard) = (0, 0);
        for k in 0..6000 {
            for i in 0..481 {
                let v = ((k * 481 + i) as f32 * 0.05).sin() * 0.5 + 0.6;
                if to.slots() >= 2 {
                    to.push(v).unwrap();
                    to.push(v).unwrap();
                }
            }
            for _ in 0..441 {
                let (l, _) = c.next();
                if k > 20 {
                    heard += 1;
                    gaps += (l < 0.05) as usize;
                }
            }
            assert!(c.from.slots() / 2 <= c.hold * 4 + 481);
        }
        assert!(gaps * 1000 < heard, "{gaps} of {heard}");
    }

    #[test]
    fn tracks_record_inputs_of_their_own() {
        use crate::model::From;
        let mut s = Set { looping: false, ..Set::default() };
        let synth = s.add_track("Synth", Instrument::prism(None));
        let c = s.add_clip(synth, 0.0, 4.0).unwrap();
        s.clip_mut(c).unwrap().notes = vec![Note { key: 60, length: 4.0, ..Default::default() }];
        for from in [From::Main, From::One(2), From::Pair(2), From::Track(synth)] {
            let t = s.add_track_of("In", Kind::Audio, Instrument::kit());
            let t = s.track_mut(t).unwrap();
            (t.arm, t.from) = (true, from);
        }
        let (mut to, rx) = RingBuffer::new(4 * 8192);
        let (mut p, mut h) = player_with_input(48000.0, Some((rx, 4)));
        let (instruments, devices) = engines(&s, 48000.0);
        let plan = Arc::new(crate::plan::plan(&s));
        h.send(Command::Song { set: Arc::new(s.clone()), plan, instruments, devices, values: vec![] });
        for _ in 0..4096 {
            for x in [0.1, 0.2, 0.3, 0.4] {
                to.push(x).unwrap();
            }
        }
        h.send(Command::Record { from: 0.0, count_in: 0.0, clicks: true, tracks: Recorded::of(&s) });
        let mut out = vec![0f32; 2 * 4096];
        p.process(&mut out);
        let got: Vec<f32> = std::iter::from_fn(|| h.audio.pop().ok()).collect();
        assert_eq!(got.len(), 4096 * 8, "four stereo tracks");
        for f in got.chunks_exact(8) {
            assert_eq!(f[..6], [0.1, 0.2, 0.3, 0.3, 0.3, 0.4]);
        }
        let synth: Vec<f32> = got.chunks_exact(8).flat_map(|f| [f[6], f[7]]).collect();
        assert!(rms(&synth) > 0.005, "and what a track played");
        // It isn't heard twice for being recorded: what comes out has it once.
        let own = &p.bufs[0];
        assert!(own.iter().any(|x| *x != 0.0));
    }

    #[test]
    fn rates_that_differ_are_brought_together() {
        for (from, to) in [(44100.0, 48000.0), (48000.0, 44100.0), (16000.0, 48000.0), (96000.0, 48000.0)] {
            let mut r = Resampler::new(from, to);
            let mut out = vec![];
            for i in 0..from as usize {
                let mut f = [0f32; INPUTS];
                f[0] = (i as f64 / from * 1000.0 * std::f64::consts::TAU).sin() as f32;
                r.push(&f, 2, |o| out.push(o[0]));
            }
            assert!((out.len() as f64 - to).abs() < 3.0, "a second in is a second out: {}", out.len());
            // The same tone, at the same level, and nothing else.
            let x = &out[2000..out.len() - 2000];
            let (mut a, mut b) = (0f64, 0f64);
            for (i, v) in x.iter().enumerate() {
                let t = i as f64 / to * 1000.0 * std::f64::consts::TAU;
                a += *v as f64 * t.sin();
                b += *v as f64 * t.cos();
            }
            let (a, b) = (2.0 * a / x.len() as f64, 2.0 * b / x.len() as f64);
            assert!(((a * a + b * b).sqrt() - 1.0).abs() < 0.01, "{from} to {to}");
            let left = x.iter().enumerate().map(|(i, v)| {
                let t = i as f64 / to * 1000.0 * std::f64::consts::TAU;
                (*v as f64 - a * t.sin() - b * t.cos()).powi(2)
            });
            let left = (left.sum::<f64>() / x.len() as f64).sqrt();
            assert!(left < 0.01, "{from} to {to}: {left}");
        }
    }

    #[test]
    fn a_recording_repeats() {
        use crate::model::{AudioPart, Looped, Sound};
        let mut s = Set { looping: false, tempo: 120.0, ..Set::default() };
        let t = s.add_track("Tape", Instrument::kit());
        s.track_mut(t).unwrap().kind = Kind::Audio;
        s.sounds.push(Sound { id: 1, name: "Click".into(), path: String::new() });
        let id = s.add_clip(t, 0.0, 4.0).unwrap();
        let c = s.clip_mut(id).unwrap();
        c.audio = Some(AudioPart {
            sound: 1,
            offset: 0.0,
            gain: 0.0,
            fade_in: 0.0,
            fade_out: 0.0,
            reverse: false,
            warp: None,
            transpose: 0.0,
            ..Default::default()
        });
        c.looped = Some(Looped { start: 0.0, end: 1.0, from: 0.0 });
        // A second of silence with a click a quarter of a second in (half a beat).
        let mut x = vec![0f32; 2 * 48000];
        for f in &mut x[2 * 12000..2 * 12100] {
            *f = 0.5;
        }
        let mut pool = Pool { rate: 48000.0, ..Default::default() };
        pool.sounds.insert(1, Arc::new(crate::pool::Audio::new(x)));
        let out = bounce(&s, &pool, 48000.0, 0.0);
        for beat in 0..4 {
            let at = beat * 24000 + 12050;
            assert!(out[2 * at].abs() > 0.1, "a click in beat {beat}");
            assert!(out[2 * (at - 6000)].abs() < 1e-3);
        }
    }

    #[test]
    fn clips_move_the_wheel_and_notes_bend() {
        use crate::model::{Moved, Note, Point, Touch};
        let crossings = |f: &dyn Fn(&mut crate::model::Clip)| {
            let mut s = Set { looping: false, tempo: 120.0, ..Set::default() };
            let t = s.add_track("Lead", Instrument::sampler("Keys"));
            let c = s.add_clip(t, 0.0, 4.0).unwrap();
            let c = s.clip_mut(c).unwrap();
            c.notes = vec![Note { key: 57, length: 4.0, ..Default::default() }];
            f(c);
            let out = bounce(&s, &none(), 48000.0, 0.0);
            out.chunks(2)
                .skip(9600)
                .take(24000)
                .collect::<Vec<_>>()
                .windows(2)
                .filter(|w| w[0][0] < 0.0 && w[1][0] >= 0.0)
                .count()
        };
        let plain = crossings(&|_| {});
        let up = crossings(&|c| {
            c.moved = vec![Moved { ctl: Ctl::Bend, points: vec![Point { beat: 0.0, value: 1.0, bend: 0.0 }] }]
        });
        let r = up as f32 / plain as f32;
        assert!((r - 1.122).abs() < 0.03, "two semitones up: {r}");
        // It's let go of after the clip.
        let mut s = Set { looping: false, ..Set::default() };
        let t = s.add_track("Lead", Instrument::prism(None));
        let id = s.add_clip(t, 0.0, 1.0).unwrap();
        let c = s.clip_mut(id).unwrap();
        c.moved = vec![Moved { ctl: Ctl::WHEEL, points: vec![Point { beat: 0.0, value: 0.6, bend: 0.0 }] }];
        let touch = Touch { bend: vec![Point { beat: 0.0, value: 3.0, bend: 0.0 }], ..Default::default() };
        c.notes = vec![Note { touch: Some(Arc::new(touch)), length: 1.0, ..Default::default() }];
        let (mut p, mut h) = start(&s);
        h.send(Command::Play);
        let mut out = vec![0f32; 2 * 512];
        p.process(&mut out);
        assert_eq!(p.strips[0].moved, [(Ctl::WHEEL, 0.6)]);
        assert_eq!(p.strips[0].touches, [(60, Expression::Bend, 3.0)]);
        for _ in 0..60 {
            p.process(&mut out);
        }
        assert!(p.strips[0].moved.is_empty() && p.strips[0].touches.is_empty());
    }

    #[test]
    fn wired_and_bluetooth_play_together() {
        let mut s = Set { looping: false, ..Set::default() };
        let t = s.add_track("Lead", Instrument::prism(None));
        s.track_mut(t).unwrap().arm = true;
        let (mut p, mut h) = start(&s);
        let (mut wired, a) = rtrb::RingBuffer::<[u8; 4]>::new(64);
        let (mut air, b) = rtrb::RingBuffer::<[u8; 4]>::new(64);
        h.send(Command::Midi(Some(a)));
        h.send(Command::Bluetooth(Some(b)));
        let loud = |p: &mut Player| {
            let mut out = vec![0f32; 2 * 9600];
            p.process(&mut out);
            out.iter().fold(0f32, |m, x| m.max(x.abs()))
        };
        assert!(loud(&mut p) < 1e-6);
        air.push([0x90, 60, 100, 0]).unwrap();
        assert!(loud(&mut p) > 1e-3, "heard over Bluetooth, with a wired one there too");
        wired.push([0x90, 64, 100, 0]).unwrap();
        // The wired one going away leaves the other be.
        h.send(Command::Midi(None));
        assert!(loud(&mut p) > 1e-3);
    }

    #[test]
    fn mpe_bends_one_note() {
        let crossings = |bend: bool| {
            let mut s = Set { looping: false, ..Set::default() };
            let t = s.add_track("Lead", Instrument::prism(None));
            s.track_mut(t).unwrap().arm = true;
            let (mut p, mut h) = start(&s);
            let (mut tx, rx) = rtrb::RingBuffer::<[u8; 4]>::new(64);
            h.send(Command::Mpe(true));
            h.send(Command::Midi(Some(rx)));
            // Channel 2: a note, and (maybe) bent up an octave (48 semitones is the full range).
            tx.push([0x91, 57, 100, 0]).unwrap();
            if bend {
                let v = 8192 + 8192 / 4; // +12 semitones
                tx.push([0xe1, (v & 0x7f) as u8, (v >> 7) as u8, 0]).unwrap();
            }
            let mut out = vec![0f32; 2 * 24000];
            p.process(&mut out);
            out.chunks(2).skip(4800).collect::<Vec<_>>().windows(2).filter(|w| w[0][0] < 0.0 && w[1][0] >= 0.0).count()
        };
        let (plain, bent) = (crossings(false), crossings(true));
        assert!(plain > 10 && (bent as f32 / plain as f32) > 1.7, "{plain} then {bent}");
    }

    #[test]
    fn loop_recording_counts_the_times_round() {
        let mut s = Set { tempo: 120.0, looping: true, loop_start: 0.0, loop_end: 4.0, ..Set::default() };
        let t = s.add_track("Keys", Instrument::sampler("Keys"));
        s.track_mut(t).unwrap().arm = true;
        let (mut p, mut h) = start(&s);
        h.send(Command::Record { from: 0.0, count_in: 0.0, clicks: true, tracks: Recorded::of(&s) });
        let mut out = vec![0f32; 2 * 512];
        p.process(&mut out);
        h.send(Command::Live { key: 60, velocity: 0.9, on: true });
        p.process(&mut out);
        // Round the loop (4 beats at 120 is 2 s).
        let mut big = vec![0f32; 2 * 48000 * 2];
        p.process(&mut big);
        h.send(Command::Live { key: 62, velocity: 0.9, on: true });
        p.process(&mut out);
        let a = h.notes.pop().unwrap();
        let b = h.notes.pop().unwrap();
        assert_eq!((a.key, a.pass, b.key, b.pass), (60, 0, 62, 1));
    }

    /// Begun in the middle of a loop, the next time round is recorded from the loop's start: what's
    /// played there, and what's sung, with nothing missing in between.
    #[test]
    fn begun_part_way_round_the_rest_is_recorded_too() {
        let mut s = Set { tempo: 120.0, looping: true, loop_start: 0.0, loop_end: 4.0, ..Set::default() };
        let t = s.add_track("Keys", Instrument::sampler("Keys"));
        s.track_mut(t).unwrap().arm = true;
        let v = s.add_track_of("Voice", Kind::Audio, Instrument::kit());
        s.track_mut(v).unwrap().arm = true;
        let (mut p, mut h) = start(&s);
        h.send(Command::Record { from: 3.0, count_in: 0.0, clicks: true, tracks: Recorded::of(&s) });
        // A beat, to the end of the loop, and one more.
        let mut frames = 0;
        let mut out = vec![0f32; 2 * 480];
        for _ in 0..100 {
            p.process(&mut out);
            while h.audio.pop().is_ok() {
                frames += 1;
            }
        }
        h.send(Command::Live { key: 62, velocity: 0.9, on: true });
        p.process(&mut out);
        let n = h.notes.pop().expect("played before where it began, the second time round");
        assert_eq!((n.key, n.pass), (62, 1));
        assert!((n.beat - 1.0).abs() < 0.05, "{}", n.beat);
        assert_eq!(frames / 2, 48000, "all of it, one after another");
    }

    /// A note put in a clip while it's being recorded over is heard the next time round, on its
    /// beat, and not again in the round it was played in.
    #[test]
    fn a_layer_is_heard_the_next_time_round() {
        let mut s = Set { tempo: 120.0, looping: true, loop_start: 0.0, loop_end: 4.0, ..Set::default() };
        let t = s.add_track("Drums", Instrument::kit());
        s.track_mut(t).unwrap().arm = true;
        let c = s.add_clip(t, 0.0, 4.0).unwrap();
        let (mut p, mut h) = start(&s);
        h.send(Command::Record { from: 0.0, count_in: 0.0, clicks: true, tracks: Recorded::of(&s) });
        // To beat 2 (a second), and then there's a note on beat 1.
        let mut out = vec![0f32; 2 * 480];
        for _ in 0..100 {
            p.process(&mut out);
        }
        crate::edit::overdub(&mut s, t, &[(1.0, crate::model::Note { key: 36, length: 0.25, ..Default::default() })]);
        assert_eq!(s.clip(c).unwrap().1.notes.len(), 1);
        let plan = Arc::new(crate::plan::plan(&s));
        h.send(Command::Song { set: Arc::new(s.clone()), plan, instruments: vec![], devices: vec![], values: vec![] });
        let mut heard = None;
        for i in 0..200 {
            p.process(&mut out);
            if heard.is_none() && out.iter().any(|x| x.abs() > 1e-3) {
                heard = Some(2.0 + i as f64 * 0.02);
            }
        }
        let at = heard.expect("heard");
        assert!((at - 5.0).abs() < 0.05, "{at}: a beat into the next time round");
    }

    /// Sung again, the last try isn't heard under it, and is after; but what was brought in to sing
    /// to is.
    #[test]
    fn the_last_try_is_quiet_while_its_sung_again() {
        for (name, path, quiet) in [("Voice take", "x/Song-Voice-1766700001.wav", true), ("band", "x/band.wav", false)]
        {
            let mut pool = none();
            let tone: Vec<f32> = (0..48000 * 8).map(|i| 0.5 * (i as f32 * 0.03).sin()).collect();
            pool.sounds.insert(7, Arc::new(crate::pool::Audio::new(tone)));
            let mut s = Set { tempo: 120.0, looping: false, ..Set::default() };
            let t = s.add_track_of("Voice", Kind::Audio, Instrument::kit());
            s.sounds.push(crate::model::Sound { id: 7, name: name.into(), path: path.into() });
            crate::edit::lay_recording(&mut s, t, 7, 0.0, 4.0, 0.0);
            let (mut p, mut h) = start(&s);
            h.send(Command::Pool(Arc::new(pool)));
            let loud = |p: &mut Player| {
                let mut out = vec![0f32; 2 * 480];
                (0..20).fold(0f32, |m, _| {
                    p.process(&mut out);
                    out.iter().fold(m, |m, x| m.max(x.abs()))
                })
            };
            h.send(Command::Play);
            assert!(loud(&mut p) > 0.1, "{name}: heard as it is");
            // It's only what's being recorded that's quiet.
            s.track_mut(t).unwrap().arm = true;
            let plan = Arc::new(crate::plan::plan(&s));
            h.send(Command::Song {
                set: Arc::new(s.clone()),
                plan,
                instruments: vec![],
                devices: vec![],
                values: vec![],
            });
            assert!(loud(&mut p) > 0.1, "{name}: its light on is only that");
            h.send(Command::Record { from: 0.0, count_in: 0.0, clicks: true, tracks: Recorded::of(&s) });
            loud(&mut p);
            assert_eq!(loud(&mut p) < 1e-3, quiet, "{name}");
            h.send(Command::Stop);
            h.send(Command::Seek(0.0));
            h.send(Command::Play);
            assert!(loud(&mut p) > 0.1, "{name}: and again after");
        }
    }

    /// A bar of the song to come in on, before it records: with no click, if it's not to have one.
    #[test]
    fn a_run_up_can_be_without_a_click() {
        for clicks in [true, false] {
            let mut s = Set { tempo: 120.0, looping: false, ..Set::default() };
            let t = s.add_track_of("Voice", Kind::Audio, Instrument::kit());
            s.track_mut(t).unwrap().arm = true;
            let (mut p, mut h) = start(&s);
            h.send(Command::Record { from: 8.0, count_in: 4.0, clicks, tracks: Recorded::of(&s) });
            let mut out = vec![0f32; 2 * 480];
            let mut loudest = 0f32;
            // Two seconds of it, and then another.
            for _ in 0..200 {
                p.process(&mut out);
                loudest = out.iter().fold(loudest, |m, x| m.max(x.abs()));
            }
            assert_eq!(loudest > 0.05, clicks);
            for _ in 0..100 {
                p.process(&mut out);
            }
            let frames = std::iter::from_fn(|| h.audio.pop().ok()).count() / 2;
            assert!((frames as i64 - 48000).abs() < 600, "from where it's to be, and no sooner: {frames}");
        }
    }

    #[test]
    fn loudness_reads_the_master() {
        let (mut p, mut h) = start(&Set::demo());
        h.send(Command::Play);
        let mut out = vec![0f32; 2 * 48000 * 4];
        p.process(&mut out);
        let (m, st, i) = h.shared.lufs();
        assert!(m > -40.0 && m < 0.0 && st > -40.0 && i > -40.0, "{m} {st} {i}");
        let (l, r) = h.shared.take_meter(0);
        assert!(l > 0.0 && r > 0.0);
        assert_eq!(h.shared.take_meter(0), (0.0, 0.0), "taken");
    }

    #[test]
    fn stems_add_up() {
        let s = Set::demo();
        let mix = bounce(&s, &none(), 48000.0, 0.5);
        let stems = stems(&s, &none(), 48000.0, 0.5);
        assert_eq!(stems.len(), 4);
        let mut sum = vec![0f32; mix.len()];
        for (_, a) in &stems {
            for (x, y) in sum.iter_mut().zip(a) {
                *x += y;
            }
        }
        let diff: Vec<f32> = sum.iter().zip(&mix).map(|(a, b)| a - b).collect();
        assert!(rms(&diff) < rms(&mix) * 0.01, "stems sum to the mix");
    }

    #[test]
    fn the_studios_tune_plays_till_the_song_does() {
        use crate::studio::{Looped, Tune};
        let mut s = Set::default();
        let t = s.add_track("Bass", Instrument::prism(Some("Reese")));
        let (mut p, mut h) = start(&s);
        let heard = |p: &mut Player, beats: f64| {
            let mut out = vec![0f32; (beats * 24000.0) as usize * 2];
            out.chunks_mut(1024).for_each(|b| p.process(b));
            rms(&out)
        };
        assert!(heard(&mut p, 1.0) < 1e-5);
        for tune in [Tune::Notes, Tune::Chords, Tune::Long] {
            h.send(Command::Tune(Some(Looped { track: t, tune, low: true, player: Default::default() })));
            // Several times round, never piling notes up.
            for _ in 0..3 {
                let x = heard(&mut p, 4.0);
                assert!(x > 0.005, "{tune:?}: {x}");
                assert!(p.tune_held.len() <= 4);
            }
        }
        h.send(Command::Tune(None));
        heard(&mut p, 2.0);
        assert!(heard(&mut p, 1.0) < 1e-4, "it ends");
        // The song playing is instead of it.
        h.send(Command::Tune(Some(Looped { track: t, tune: Tune::Long, low: true, player: Default::default() })));
        heard(&mut p, 1.0);
        h.send(Command::Play);
        heard(&mut p, 2.0);
        assert!(heard(&mut p, 1.0) < 1e-4);
    }

    #[test]
    fn the_tape_records_a_track_and_a_take_the_microphone() {
        use crate::studio::{Looped, Tune};
        use crate::tape::{Layer, Tape};
        let mut s = Set::default();
        let t = s.add_track("Bass", Instrument::prism(Some("Reese")));
        let (mut tx, rx) = RingBuffer::new(48000 * 4);
        let (mut p, mut h) = player_with_input(48000.0, Some((rx, 2)));
        let (instruments, devices) = engines(&s, 48000.0);
        let plan = Arc::new(crate::plan::plan(&s));
        h.send(Command::Song { set: Arc::new(s.clone()), plan, instruments, devices, values: vec![] });
        let run = |p: &mut Player, frames: usize| {
            let mut out = vec![0f32; frames * 2];
            out.chunks_mut(1024).for_each(|b| p.process(b));
            rms(&out)
        };
        // The tune onto the tape, a bar of it.
        let mut tape = Tape::new(48000 * 2);
        tape.track = t;
        tape.layers[0] = Some(Layer::new(tape.frames));
        tape.onto = Some(0);
        h.send(Command::Tape(Some(Box::new(tape.clone()))));
        run(&mut p, 4800);
        assert_eq!(tape.layers[0].as_ref().unwrap().filled(), 0, "it waits");
        h.send(Command::Tune(Some(Looped { track: t, tune: Tune::Notes, low: true, player: Default::default() })));
        run(&mut p, 48000 * 2 + 1024);
        assert_eq!(tape.layers[0].as_ref().unwrap().filled(), tape.frames);
        // And it plays on without the tune.
        h.send(Command::Tune(None));
        tape.onto = None;
        h.send(Command::Tape(Some(Box::new(tape.clone()))));
        run(&mut p, 48000 * 3);
        assert!(run(&mut p, 48000 * 2) > 0.005);
        h.send(Command::Tape(None));
        run(&mut p, 4800);
        assert!(run(&mut p, 48000) < 1e-4, "put away");
        // The microphone
        let l = Layer::new(48000);
        h.send(Command::Take(Some(l.clone())));
        for i in 0..24000 {
            let x = (i as f32 * 0.03).sin() * 0.3;
            let _ = (tx.push(x), tx.push(x));
        }
        run(&mut p, 24000);
        h.send(Command::Take(None));
        run(&mut p, 24000);
        assert!((20000..=24576).contains(&l.filled()), "{}", l.filled());
        assert!(rms(&l.sound()) > 0.1);
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn audio_units_play_in_a_set() {
        // The stand-in AudioToolbox's units, as an instrument and as a device.
        crate::au_host::sys::install();
        let inst = Instrument::Plugin {
            path: crate::au_host::PATH.into(),
            id: "aumu:Psin:Prsm".into(),
            name: "Test sine".into(),
            state: None,
            values: vec![],
        };
        let mut s = one_note_set(inst, 0.0);
        let loud = rms(&bounce(&s, &none(), 48000.0, 0.2));
        assert!(loud > 0.01, "the unit plays: {loud}");
        let t = s.tracks[0].id;
        let kind = crate::devices::plugin_kind_of(crate::au_host::PATH, "aufx:Gain:Prsm");
        let d = s.add_device(t, &kind).unwrap();
        s.track_mut(t).unwrap().devices[0].params[0] = 0.25;
        let quiet = rms(&bounce(&s, &none(), 48000.0, 0.2));
        assert!((quiet / loud - 0.25).abs() < 0.02, "{quiet} vs {loud}");
        let _ = d;
    }

    #[test]
    fn plugin_instruments_play() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../plugin/build/prismo.clap");
        if !path.exists() {
            eprintln!("skipped: build plugin/ first");
            return;
        }
        let list = crate::clap_host::list(&path).unwrap();
        let synth = list.iter().find(|i| i.id.ends_with("prism") || i.name == "Prismo").unwrap_or(&list[0]);
        let inst = Instrument::Plugin {
            path: path.to_string_lossy().into_owned(),
            id: synth.id.clone(),
            name: synth.name.clone(),
            state: None,
            values: vec![],
        };
        let mut s = one_note_set(inst, 0.0);
        s.tracks[0].clips[0].notes[0].key = 38;
        let out = bounce(&s, &none(), 48000.0, 0.5);
        let r = rms(&out);
        assert!(r > 1e-3 && r < 1.0, "the plugin plays: {r}");
        assert!(!crate::params::instrument(&s.tracks[0].instrument).is_empty());
        // As a device in a chain (an instrument plugin ignores its input but runs).
        let t = s.tracks[0].id;
        s.tracks[0].instrument = Instrument::kit();
        let kind = crate::devices::plugin_kind_of(&path.to_string_lossy(), &synth.id);
        assert!(s.add_device(t, &kind).is_some());
        let out = bounce(&s, &none(), 48000.0, 0.2);
        assert!(out.iter().all(|x| x.is_finite()));
    }

    #[test]
    fn sections_launch_on_the_bar() {
        let s = Set { looping: false, ..kick_at(0.0) };
        let (mut p, mut h) = start(&s);
        h.send(Command::Play);
        let mut out = vec![0f32; 2 * 12000]; // a quarter second: half a beat
        p.process(&mut out);
        h.send(Command::Launch(16.0));
        p.process(&mut out);
        assert!(h.shared.beat() < 4.0, "not yet: {}", h.shared.beat());
        let mut more = vec![0f32; 2 * 96000]; // two seconds: past the bar line at beat 4
        p.process(&mut more);
        let b = h.shared.beat();
        assert!((16.0..20.0).contains(&b), "jumped on the bar: {b}");
    }

    #[test]
    fn writes_a_wav() {
        let w = wav(&[0.0, 0.5, -0.5, 1.0], 48000);
        assert_eq!(&w[..4], b"RIFF");
        assert_eq!(w.len(), 44 + 16);
        assert_eq!(f32::from_le_bytes(w[48..52].try_into().unwrap()), 0.5);
    }
}
