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

mod bounce;
mod card;
mod clips;
mod past;
mod player;
mod strip;
#[cfg(test)]
mod tests;
mod track;

pub use self::bounce::{Engines, bounce, bounce_on, engines, fit, stems, wav};
pub use self::card::{AudioSetup, InputState, NEXT, Output, Resampler, channels, inputs, open, open_with, outputs};
use self::clips::*;
pub use self::clips::{fill_variants, wanted_variants};
use self::past::{Past, Was};
pub use self::player::Player;
use self::player::*;
use self::strip::*;
use self::track::{Job, where_at};

use crate::network::{NETS, Sink, Source as Sound};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use rtrb::{Consumer, Producer, RingBuffer};

use crate::cores::Cores;
use crate::devices;
use crate::instrument::{Engine, Expression, MAX_BLOCK, Running};
use crate::model::{Clip, Ctl, From, Go, Hears, Kind, Note, Set, Source, Track, Wait, along};
use crate::plan::{MAX_SENDS, Moves, Plan, Pull, Slot};
use crate::pool::Pool;
use crate::stretch::{self, Lie};
use crate::time;

/// The most tracks a set can have (the player's meters and buffers are made this big up front).
pub const MAX_SLOTS: usize = 256;
const MAX_DEVICES: usize = 32;
/// Modulators a track can have running.
pub const MAX_MODS: usize = 16;
/// The most a strip's sound is held back, in frames: for what other tracks' effects take, and for
/// one being played as late as can be while another's as early.
fn most_delay(rate: f64) -> usize {
    16384 + (4.0 * crate::model::MOST_SHIFT as f64 / 1000.0 * rate).ceil() as usize
}

type Sides = [Vec<f32>; crate::effects::PARTS];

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
fn heard(f: &[f32], from: From) -> (f32, f32) {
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
    /// Each slot's track, and how late it plays, in seconds.
    held: Vec<(AtomicU64, AtomicU32)>,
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
            held: (0..MAX_SLOTS + 1).map(|_| (AtomicU64::new(0), AtomicU32::new(0))).collect(),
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
    pub fn late(&self, from: From) -> f64 {
        let i = match from {
            From::Main | From::One(_) | From::Pair(_) => 0,
            From::Net(i) => 1 + i as usize,
            // Played here: as late as it's held back to be with the rest.
            From::Track(id) => {
                let of = self.held.iter().find(|(t, _)| t.load(Ordering::Relaxed) == id);
                return of.map_or(0.0, |(_, l)| load(l) as f64);
            }
            // Taken before that.
            From::Out(..) => return 0.0,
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
pub fn takes_from(set: &Set, t: &Track, who: u8) -> bool {
    let its = |t: &Track| t.keyboard.as_deref().map(crate::bluetooth::number);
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
        past: Past::new(),
        click_line: vec![0.0; most_delay(rate)],
        click_at: 0,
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
