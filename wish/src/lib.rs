// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Wish: a language for building Prismo sounds, live-coding music with them and driving the
//! Prismo DAW. Embedded Lua 5.4 with three modules (`patch`, `seq`, `host`) and patterns.
//!
//! A [`Runtime`] runs scripts on whatever thread owns it (never the audio thread). The host
//! tells it what the set looks like ([`Runtime::set_tracks`], the parameter table, the factory
//! patches) and asks it, a window at a time, for what its loops play ([`Runtime::tick`]):
//! notes and parameter moves at beats, which the host schedules to the frame. What scripts ask
//! of the app comes back as [`Call`]s, for the host to carry out on its own thread.
//!
//! What goes wrong comes back as a [`Trouble`]: the line, what's the matter and what to try.

pub mod code;
mod inside;
pub mod numbers;
mod places;
pub mod reference;
mod routing;
mod song;
pub mod suggest;
mod trouble;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::rc::Rc;
use std::time::{Duration, Instant};

use mlua::{AnyUserData, Error, Function, HookTriggers, Lua, LuaOptions, StdLib, Table, Value, VmState};

pub use inside::{ClipInfo, EffectInfo, Inside, Kept, Knob, LookIn, NoteInfo};
pub use places::Place;
use places::{Source, Written};
pub use routing::{Control, Line, MotionInfo, Point, SendInfo};
pub use song::{Meter, SongInfo, Tempo, Tuning, put_meter, put_tempo, same_beat};
pub use trouble::Trouble;
use trouble::{line_now, listed, near};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// What a loop plays.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Note {
        track: String,
        beat: f64,
        key: u8,
        velocity: f32,
        length: f64,
        /// Where it's written, if that's asked for with [`Runtime::follow`].
        from: Option<Place>,
    },
    Param {
        track: String,
        id: String,
        value: f32,
        beat: f64,
    },
}

impl Event {
    pub fn beat(&self) -> f64 {
        match self {
            Event::Note { beat, .. } | Event::Param { beat, .. } => *beat,
        }
    }
}

/// What a script asks of the app.
#[derive(Clone, Debug, PartialEq)]
pub enum Call {
    /// From a beat on. The song begins with the one at 0.
    Tempo(Tempo),
    /// The change of tempo at a beat.
    RemoveTempo(f64),
    /// How late the off-beat sixteenths are, from 0 to 1.
    Swing(f32),
    /// None: twelve equal steps.
    Tuning(Option<Tuning>),
    Volume(String, f32),
    Pan(String, f32),
    /// milliseconds later (or earlier, below 0)
    Shift(String, f32),
    Mute(String, bool),
    Solo(String, bool),
    Instrument(String, String),
    /// a track's patch: its factory base, then values by id
    Patch(String, Option<String>, Vec<(String, f32)>),
    Param(String, String, f32),
    /// a clip: track, start, length, notes, name, and the number it goes by till the app has one for it
    Clip(String, f64, f64, Vec<NoteInfo>, String, i64),
    ClipName(i64, String),
    ClipStart(i64, f64),
    ClipMute(i64, bool),
    ClipNotes(i64, Vec<NoteInfo>),
    RemoveClip(i64),
    Add(String, String),
    /// a track's new name
    Rename(String, String),
    RemoveTrack(String),
    /// a device on a track's chain, by kind ("limiter", "reverb", "eq4" …), and the number it goes by
    Device(String, String, i64),
    /// one of its knobs, in the knob's own units, or which of its choices from 0
    Knob(i64, String, f32),
    EffectOn(i64, bool),
    EffectPart(i64, Option<u8>),
    /// the track it listens to
    ListensTo(i64, Option<String>),
    RemoveEffect(i64),
    /// a time signature, from a bar on
    Meter(Meter),
    /// the group a track's in, or none
    Group(String, Option<String>),
    /// how much of a track goes to a shared effect, in dB, and whether that's before its own volume
    Send(String, String, f32, bool),
    Unsend(String, String),
    /// a control's line along the song, in place of any it had; with no points, it has none
    Automate(String, Line),
    /// something that moves controls: its track, kind and the number it goes by
    Motion(String, String, i64),
    MotionKnob(i64, String, f32),
    MotionName(i64, String),
    MotionOn(i64, bool),
    MotionFollows(i64, Option<String>),
    MotionSteps(i64, Vec<f32>),
    MotionShape(i64, String),
    /// have it move a control so far each way, or not at all (0)
    Move(i64, Control, f32),
    RemoveMotion(i64),
    Command(String),
    Marker(String, f64),
    RemoveMarker(String),
    /// all that's in the song, out of it
    Clear,
    Play,
    Stop,
}

/// What a script says as it goes.
#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    /// What it printed, and what the app has to say about it.
    Words(String),
    Trouble(Trouble),
}

impl fmt::Display for Said {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Said::Words(w) => f.write_str(w),
            Said::Trouble(t) => t.fmt(f),
        }
    }
}

/// How long a script may run before it's taken to be going round for ever.
const RUN: Duration = Duration::from_secs(3);
/// And a loop's turn, or what a controller's knob does.
const TURN: Duration = Duration::from_secs(1);
/// The most a script may hold in memory.
const ROOM: usize = 512 << 20;
/// The most notes and moves that are asked for at once.
const MOST: usize = 200_000;

/// A track as scripts see it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrackInfo {
    pub id: u64,
    pub name: String,
    pub kind: String,
    pub instrument: String,
    pub volume: f32,
    pub pan: f32,
    pub shift: f32,
    pub mute: bool,
    pub solo: bool,
    /// The ids of its sound's parameters. None: whatever's set is taken as right.
    pub params: Option<std::sync::Arc<[String]>>,
}

impl TrackInfo {
    /// "instrument" if it plays notes, as those that don't say do.
    fn kind(&self) -> &str {
        if self.kind.is_empty() { "instrument" } else { &self.kind }
    }
}

/// What the app has, by name, for a script's mistakes to be told from its wishes.
#[derive(Clone, Default)]
pub struct Names {
    /// Whether an instrument's name is one.
    pub instrument: Option<fn(&str) -> bool>,
    /// The instruments there are to suggest, asked for once there's one that isn't.
    pub instruments: Option<fn() -> Vec<String>>,
    /// The devices there are, and whether one that isn't among them is one too.
    pub device: Option<fn(&str) -> bool>,
    pub devices: Vec<String>,
    /// What a device is called, and its knobs as they are when it's added.
    pub effect_name: Option<fn(&str) -> Option<String>>,
    pub knobs: Option<fn(&str) -> Vec<Knob>>,
    /// Each kind of motion there is, as it's added.
    pub motions: Vec<MotionInfo>,
    /// The tunings there are, each built up from C.
    pub tunings: Vec<Tuning>,
}

/// A parameter scripts can set on a patch.
#[derive(Clone, Debug, PartialEq)]
pub struct ParamInfo {
    pub id: String,
    pub min: f32,
    pub max: f32,
    pub def: f32,
    pub choices: Vec<String>,
}

#[derive(Default)]
struct State {
    events: Vec<Event>,
    calls: Vec<Call>,
    log: Vec<Said>,
    /// What's been said since the script was run, so that a loop doesn't say it every time round.
    told: HashSet<Trouble>,
    tracks: Vec<TrackInfo>,
    /// Tracks the script has asked for that aren't there yet: name and kind.
    added: Vec<(String, String)>,
    /// It's asked for a command, which may do anything to the tracks.
    unsure: bool,
    names: Names,
    params: Vec<ParamInfo>,
    factory: HashMap<String, Vec<(String, f32)>>,
    seed: u32,
    /// Whether each note's to say where it's written, and then the script it's in: the one that was run last, or
    /// the one whose loop is playing.
    follow: bool,
    source: Option<Rc<Source>>,
    /// How often each thing's been played in this turn.
    turns: HashMap<(usize, String), usize>,
    /// What's in the tracks that have been looked in.
    seen: inside::Seen,
    song: SongInfo,
}

impl State {
    /// What kind of track has this name: one that plays notes, if several have it.
    fn kind(&self, name: &str) -> Option<String> {
        let mut called = self.tracks.iter().filter(|t| t.name == name).map(TrackInfo::kind);
        let first = called.next();
        let kind = if called.any(|k| k == "instrument") { Some("instrument") } else { first };
        let kind = kind.or(self.added.iter().find(|a| a.0 == name).map(|a| a.1.as_str()));
        kind.or(self.unsure.then_some("instrument")).map(str::to_string)
    }

    fn track_names(&self, that_play: bool) -> Vec<String> {
        let there = self.tracks.iter().map(|t| (&t.name, t.kind()));
        let all = there.chain(self.added.iter().map(|(n, k)| (n, k.as_str())));
        all.filter(|(_, k)| *k != "master" && (!that_play || *k == "instrument")).map(|(n, _)| n.clone()).collect()
    }

    fn tell(&mut self, t: Trouble) {
        if self.told.insert(t.clone()) {
            self.log.push(Said::Trouble(t));
        }
    }

    /// Where what's being played is in the script.
    fn written(&mut self, lua: &Lua, call: u8, written: Value, step: Option<usize>) -> Option<Place> {
        let source = self.source.clone()?;
        let what = match (&written, step) {
            (Value::String(s), Some(at)) => Written::Step(s.to_string_lossy(), at),
            (Value::String(s), None) => Written::Name(s.to_string_lossy()),
            (Value::Integer(_) | Value::Number(_), _) => Written::Number(n(&written).ok()?),
            // Nothing that's written anywhere: it's the call that's shown.
            _ => Written::Number(f64::NAN),
        };
        let call = ["play", "steps", "euclid"].get(call as usize)?;
        source.place(line_now(lua)?, call, &what, &mut self.turns)
    }

    fn play(&mut self, e: Event) -> mlua::Result<()> {
        if self.events.len() >= MOST {
            let hint = "Is something being played over and over?";
            let t = Trouble::new("That's more notes and moves than can be played at once", Some(hint.into()));
            return Err(Error::external(t));
        }
        self.events.push(e);
        Ok(())
    }
}

/// What the prelude gives for each note: its track, beat, key, how hard and how long, then which of `t:play`, `t:steps`
/// and `t:euclid` played it, what was written there, and where in that if it was steps.
type NoteArgs = (String, f64, i64, f32, f64, u8, Value, Option<usize>);

pub struct Runtime {
    lua: Lua,
    state: Rc<RefCell<State>>,
    /// When what's running has gone on too long.
    until: Rc<Cell<Option<Instant>>>,
}

impl Runtime {
    pub fn new() -> Runtime {
        // Only what can't reach files or programs. (Of `os`, the prelude keeps the clock and the date.)
        let libs = StdLib::COROUTINE | StdLib::TABLE | StdLib::STRING | StdLib::UTF8 | StdLib::MATH | StdLib::OS;
        let lua = Lua::new_with(libs, LuaOptions::default()).expect("Lua starts");
        let state = Rc::new(RefCell::new(State { seed: 0x2545F491, ..State::default() }));
        let until = Rc::new(Cell::new(None));
        Self::bind(&lua, &state).expect("Wish's primitives bind");
        inside::bind(&lua, &state).expect("Wish's primitives bind");
        routing::bind(&lua, &state).expect("Wish's primitives bind");
        song::bind(&lua, &state).expect("Wish's primitives bind");
        Self::bind_trouble(&lua, &state, &until).expect("Wish's primitives bind");
        lua.load(include_str!("prelude.lua")).set_name("=prelude").exec().expect("Wish's prelude loads");
        // What never ends is stopped.
        let end = until.clone();
        lua.set_global_hook(HookTriggers::new().every_nth_instruction(10_000), move |lua, _| {
            if end.get().is_some_and(|t: Instant| Instant::now() > t) {
                let hint = "Does it go round for ever? A while needs something in it that changes, or a break";
                let t = Trouble::new("This was stopped, as it went on too long", Some(hint.into()));
                return Err(Error::external(Trouble { endless: true, ..t }.placed(lua)));
            }
            Ok(VmState::Continue)
        })
        .expect("Wish can watch how long it runs");
        let _ = lua.set_memory_limit(ROOM);
        Runtime { lua, state, until }
    }

    /// Do something of the script's, for no longer than it may take.
    fn within<T>(&self, time: Duration, source: &str, f: impl FnOnce(&Lua) -> mlua::Result<T>) -> Result<T, Trouble> {
        self.until.set(Some(Instant::now() + time));
        let r = f(&self.lua).map_err(|e| Trouble::from_lua(&e, source));
        self.until.set(None);
        if r.as_ref().is_err_and(|t| t.endless) {
            let _ = self.lua.gc_collect();
        }
        r
    }

    /// The primitives that say what's gone wrong, and those that find out.
    fn bind_trouble(lua: &Lua, state: &Rc<RefCell<State>>, until: &Rc<Cell<Option<Instant>>>) -> mlua::Result<()> {
        let g = lua.globals();
        // What it says, and what to try.
        type Words = (String, Option<String>);
        g.set(
            "__fail",
            lua.create_function(|lua, (what, hint): Words| -> mlua::Result<()> {
                Err(Error::external(Trouble::new(what, hint).placed(lua)))
            })?,
        )?;
        let s = state.clone();
        g.set(
            "__warn",
            lua.create_function(move |lua, (what, hint): Words| {
                let line = line_now(lua);
                s.borrow_mut().tell(Trouble { line, ..Trouble::new(what, hint) });
                Ok(())
            })?,
        )?;
        // An error on its way out of a loop, while where it was can still be told.
        g.set(
            "__caught",
            lua.create_function(|lua, e: Value| {
                let t = match &e {
                    Value::Error(e) => Trouble::from_lua(e, ""),
                    e => Trouble::from_words(&show(e)),
                };
                Ok(Value::Error(Box::new(Error::external(t.placed(lua)))))
            })?,
        )?;
        // And said: in which loop, and whether that goes on as it was. True if it never ended.
        let s = state.clone();
        g.set(
            "__tell",
            lua.create_function(move |_, (e, within, as_before): (Value, Option<String>, Option<bool>)| {
                let mut t = match &e {
                    Value::Error(e) => Trouble::from_lua(e, ""),
                    e => Trouble::from_words(&show(e)),
                };
                let more = match as_before {
                    Some(true) => Some("Until it's put right, it plays as it did before"),
                    _ if t.endless && within.is_some() => Some("The loop's been stopped"),
                    _ => None,
                };
                if let Some(more) = more {
                    t.hint = Some(t.hint.map_or(more.to_string(), |h| {
                        if h.ends_with('?') { format!("{h} {more}") } else { format!("{h}. {more}") }
                    }));
                }
                t.within = within;
                let endless = t.endless;
                s.borrow_mut().tell(t);
                Ok(endless)
            })?,
        )?;
        let (end, s) = (until.clone(), state.clone());
        g.set(
            "__begin",
            lua.create_function(move |_, from: Option<AnyUserData>| {
                end.set(Some(Instant::now() + TURN));
                let mut s = s.borrow_mut();
                s.turns.clear();
                s.source = from.and_then(|f| f.borrow::<Rc<Source>>().ok().map(|f| f.clone()));
                Ok(())
            })?,
        )?;
        // The script that's running, for its loops to keep.
        let s = state.clone();
        g.set(
            "__source",
            lua.create_function(move |lua, ()| {
                s.borrow().source.clone().map(|f| lua.create_any_userdata(f)).transpose()
            })?,
        )?;
        let end = until.clone();
        g.set("__late", lua.create_function(move |_, ()| Ok(end.get().is_some_and(|t| Instant::now() > t)))?)?;
        // How much has been played, and back to there.
        let s = state.clone();
        g.set("__mark", lua.create_function(move |_, ()| Ok(s.borrow().events.len()))?)?;
        let s = state.clone();
        g.set(
            "__rewind",
            lua.create_function(move |_, n: usize| {
                s.borrow_mut().events.truncate(n);
                Ok(())
            })?,
        )?;
        g.set(
            "__near",
            lua.create_function(|_, (word, names): (String, Vec<String>)| {
                Ok(near(&word, names.iter().map(String::as_str)).map(str::to_string))
            })?,
        )?;
        g.set("__words", lua.create_function(|_, v: Value| Ok(show(&v)))?)?;
        g.set("__listed", lua.create_function(|_, names: Vec<String>| Ok(listed(&names)))?)?;
        let s = state.clone();
        g.set("__kind", lua.create_function(move |_, name: String| Ok(s.borrow().kind(&name)))?)?;
        let s = state.clone();
        g.set("__track_names", lua.create_function(move |_, play: bool| Ok(s.borrow().track_names(play)))?)?;
        let s = state.clone();
        g.set(
            "__factory_names",
            lua.create_function(move |_, ()| {
                let mut v: Vec<String> = s.borrow().factory.keys().cloned().collect();
                v.sort();
                Ok(v)
            })?,
        )?;
        // These say nothing of a name that's right, and the nearest to one that isn't ("" if
        // there's none).
        let s = state.clone();
        g.set(
            "__control",
            lua.create_function(move |_, (track, id): (String, String)| {
                let s = s.borrow();
                let known = s.tracks.iter().find(|t| t.name == track).and_then(|t| t.params.as_ref());
                Ok(known
                    .filter(|p| !p.contains(&id))
                    .map(|p| near(&id, p.iter().map(String::as_str)).unwrap_or_default().to_string()))
            })?,
        )?;
        let wrong = |is: Option<fn(&str) -> bool>, all: &[String], name: &str| {
            let ok = all.iter().any(|n| n == name) || is.is_none_or(|f| f(name));
            (!ok).then(|| near(name, all.iter().map(String::as_str)).unwrap_or_default().to_string())
        };
        let s = state.clone();
        g.set(
            "__instrument",
            lua.create_function(move |_, name: String| {
                let n = &s.borrow().names;
                if n.instrument.is_none_or(|is| is(&name)) {
                    return Ok(None);
                }
                Ok(wrong(n.instrument, &n.instruments.map(|all| all()).unwrap_or_default(), &name))
            })?,
        )?;
        let s = state.clone();
        g.set(
            "__device",
            lua.create_function(move |_, name: String| {
                let n = &s.borrow().names;
                Ok(wrong(n.device, &n.devices, &name))
            })?,
        )?;
        let s = state.clone();
        g.set("__device_names", lua.create_function(move |_, ()| Ok(s.borrow().names.devices.clone()))?)?;
        Ok(())
    }

    fn bind(lua: &Lua, state: &Rc<RefCell<State>>) -> mlua::Result<()> {
        let g = lua.globals();
        let s = state.clone();
        g.set(
            "__note",
            lua.create_function(move |lua, args: NoteArgs| {
                let (track, beat, key, vel, len, call, written, step) = args;
                let mut s = s.borrow_mut();
                let from = s.follow.then(|| s.written(lua, call, written, step)).flatten();
                s.play(Event::Note {
                    track,
                    beat,
                    key: key.clamp(0, 127) as u8,
                    velocity: vel.clamp(0.0, 1.0),
                    length: len.max(1.0 / 128.0),
                    from,
                })
            })?,
        )?;
        let s = state.clone();
        g.set(
            "__param",
            lua.create_function(move |_, (track, id, value, beat): (String, String, f32, f64)| {
                s.borrow_mut().play(Event::Param { track, id, value, beat })
            })?,
        )?;
        let s = state.clone();
        g.set(
            "__log",
            lua.create_function(move |_, msg: String| {
                s.borrow_mut().log.push(Said::Words(msg));
                Ok(())
            })?,
        )?;
        let s = state.clone();
        g.set(
            "__rand",
            lua.create_function(move |_, ()| {
                let mut st = s.borrow_mut();
                let x = &mut st.seed;
                *x ^= *x << 13;
                *x ^= *x >> 17;
                *x ^= *x << 5;
                Ok(*x as f64 / u32::MAX as f64)
            })?,
        )?;
        let s = state.clone();
        g.set(
            "__params",
            lua.create_function(move |lua, ()| {
                let t = lua.create_table()?;
                for p in &s.borrow().params {
                    let e = lua.create_table()?;
                    e.set("min", p.min)?;
                    e.set("max", p.max)?;
                    e.set("def", p.def)?;
                    if !p.choices.is_empty() {
                        e.set("choices", p.choices.clone())?;
                    }
                    t.set(p.id.clone(), e)?;
                }
                Ok(t)
            })?,
        )?;
        let s = state.clone();
        g.set(
            "__factory",
            lua.create_function(move |lua, name: String| {
                let st = s.borrow();
                match st.factory.iter().find(|(k, _)| k.eq_ignore_ascii_case(&name)) {
                    Some((k, values)) => {
                        let t = lua.create_table()?;
                        for (k, v) in values {
                            t.set(k.clone(), *v)?;
                        }
                        Ok((Value::Table(t), Some(k.clone())))
                    }
                    None => Ok((Value::Nil, None)),
                }
            })?,
        )?;
        let s = state.clone();
        g.set(
            "__tracks",
            lua.create_function(move |lua, ()| {
                let t = lua.create_table()?;
                for (i, x) in s.borrow().tracks.iter().enumerate() {
                    let e = lua.create_table()?;
                    e.set("name", x.name.clone())?;
                    e.set("kind", x.kind.clone())?;
                    e.set("instrument", x.instrument.clone())?;
                    e.set("volume", x.volume)?;
                    e.set("pan", x.pan)?;
                    e.set("shift", x.shift)?;
                    e.set("mute", x.mute)?;
                    e.set("solo", x.solo)?;
                    t.set(i + 1, e)?;
                }
                Ok(t)
            })?,
        )?;
        let s = state.clone();
        g.set(
            "__call",
            lua.create_function(move |_, args: mlua::Variadic<Value>| {
                let c = to_call(&args).map_err(mlua::Error::runtime)?;
                let mut s = s.borrow_mut();
                match &c {
                    Call::Command(_) => s.unsure = true,
                    Call::Add(name, what) if s.kind(name).is_none() || s.unsure => {
                        let kind = match what.as_str() {
                            "Audio" | "Group" | "Return" => what.to_lowercase(),
                            _ => "instrument".into(),
                        };
                        s.added.push((name.clone(), kind));
                    }
                    c => s.follow(c),
                }
                s.calls.push(c);
                Ok(())
            })?,
        )?;
        Ok(())
    }

    /// What the set's tracks are now.
    pub fn set_tracks(&mut self, tracks: Vec<TrackInfo>) {
        let mut s = self.state.borrow_mut();
        s.added.retain(|a| !tracks.iter().any(|t| t.name == a.0));
        s.tracks = tracks;
        s.look_again();
    }

    /// The instruments and devices the app has.
    pub fn set_names(&mut self, names: Names) {
        self.state.borrow_mut().names = names;
    }

    /// The parameters patches have (Prism's) and the factory patches by name.
    pub fn set_patches(&mut self, params: Vec<ParamInfo>, factory: HashMap<String, Vec<(String, f32)>>) {
        let mut s = self.state.borrow_mut();
        s.params = params;
        s.factory = factory;
    }

    /// Run a script: its loops join (or replace, by name) the running ones. A script that fails
    /// changes nothing it hadn't done before the error.
    pub fn run(&mut self, source: &str, name: &str) -> Result<(), Trouble> {
        self.asked();
        {
            let mut s = self.state.borrow_mut();
            s.source = s.follow.then(|| Rc::new(Source::new(source)));
        }
        self.within(RUN, source, |lua| lua.load(source).set_name(format!("={name}")).exec())
    }

    /// Have each note say where in its script it's written, from the next one that's run.
    pub fn follow(&mut self) {
        self.state.borrow_mut().follow = true;
    }

    /// Remember how the loops and controllers are, for [`Runtime::put_back`].
    pub fn hold(&mut self) {
        self.each_module("__hold");
    }

    /// Have the loops and controllers as they were at [`Runtime::hold`], and forget what's been asked of the app
    /// since. (The app has yet to say what its tracks are.)
    pub fn put_back(&mut self) {
        self.each_module("__put_back");
        let mut s = self.state.borrow_mut();
        s.calls.clear();
        s.added.clear();
        s.unsure = false;
        s.forget_made();
    }

    fn each_module(&self, what: &str) {
        for module in ["seq", "midi"] {
            if let Ok(f) = self.lua.globals().get::<Table>(module).and_then(|m| m.get::<Function>(what)) {
                let _ = f.call::<()>(());
            }
        }
    }

    /// Whether some code can be read, without running it.
    pub fn check(&self, source: &str, name: &str) -> Result<(), Trouble> {
        self.within(RUN, source, |lua| lua.load(source).set_name(format!("={name}")).into_function().map(|_| ()))
    }

    /// Something's newly asked for: what was said before may be said again.
    fn asked(&mut self) {
        let mut s = self.state.borrow_mut();
        s.told.clear();
        s.unsure = false;
    }

    /// A shape from an expression of `x` (0 .. 1): `n` values, each clamped to -1 .. 1 (a
    /// modulator's table).
    pub fn table(&mut self, expr: &str, n: usize) -> Result<Vec<f32>, Trouble> {
        if expr.trim().is_empty() {
            return Err(Trouble::new(
                "There's no shape here yet",
                Some("For example: math.sin(x * 2 * math.pi)".into()),
            ));
        }
        // By itself first, so that what's said of it is about what was written and no more.
        self.check(&format!("return {expr}"), "shape")?;
        self.within(TURN, expr, |lua| {
            let f: Function =
                lua.load(format!("return function(x) return ({expr}\n) end")).set_name("=shape").eval()?;
            (0..n)
                .map(|i| {
                    let v: Value = f.call(i as f64 / n as f64)?;
                    let v = match v {
                        Value::Integer(i) => i as f64,
                        Value::Number(v) => v,
                        v => {
                            let what = format!("A shape has to come to a number, and this comes to {}", show(&v));
                            return Err(Error::external(Trouble::new(what, None)));
                        }
                    };
                    Ok(if v.is_finite() { v.clamp(-1.0, 1.0) as f32 } else { 0.0 })
                })
                .collect()
        })
    }

    /// Evaluate an expression or statement (the REPL): its value, printed.
    pub fn eval(&mut self, line: &str) -> Result<String, Trouble> {
        self.asked();
        self.state.borrow_mut().source = None;
        // Something with a value, if it can be read as that.
        let value = format!("return {line}");
        let source = if self.check(&value, "repl").is_ok() { &value } else { line };
        let values = self.within(RUN, line, |lua| lua.load(source).set_name("=repl").eval::<mlua::MultiValue>())?;
        Ok(values.iter().map(show).collect::<Vec<_>>().join("  "))
    }

    /// The events every loop plays for periods starting in [from, to), in beat order.
    pub fn tick(&mut self, from: f64, to: f64) -> Vec<Event> {
        let f: Result<Function, _> = self.lua.globals().get::<Table>("seq").and_then(|s| s.get("__tick"));
        if let Ok(f) = f
            && let Err(e) = self.within(TURN, "", |_| f.call::<()>((from, to)))
        {
            self.state.borrow_mut().tell(e);
        }
        let mut ev = std::mem::take(&mut self.state.borrow_mut().events);
        ev.sort_by(|a, b| a.beat().total_cmp(&b.beat()));
        ev
    }

    /// After the playhead jumps: loops restart from the next grid line.
    pub fn seek(&mut self, beat: f64) {
        if let Ok(f) = self.lua.globals().get::<Table>("seq").and_then(|s| s.get::<Function>("__seek")) {
            let _ = f.call::<()>(beat);
        }
    }

    /// Stop every loop.
    pub fn stop(&mut self) {
        let _ = self.lua.load("seq.stop()").exec();
    }

    /// The loops running, by name.
    pub fn loops(&self) -> Vec<String> {
        self.lua.load("return seq.loops()").eval::<Vec<String>>().unwrap_or_default()
    }

    /// A MIDI message from a controller, for the script's `midi` handlers.
    pub fn midi(&mut self, m: [u8; 3]) {
        let f: Result<Function, _> = self.lua.globals().get::<Table>("midi").and_then(|s| s.get("__dispatch"));
        if let Ok(f) = f
            && let Err(e) = self.within(TURN, "", |_| f.call::<()>((m[0], m[1], m[2])))
        {
            self.state.borrow_mut().tell(e);
        }
    }

    /// Whether the script listens to a controller.
    pub fn wants_midi(&self) -> bool {
        self.lua
            .globals()
            .get::<Table>("midi")
            .map(|m| ["__cc", "__notes", "__any"].iter().any(|k| m.get::<Table>(*k).is_ok_and(|t| t.raw_len() > 0)))
            .unwrap_or(false)
    }

    /// The calls the script's made of the app.
    pub fn take_calls(&mut self) -> Vec<Call> {
        std::mem::take(&mut self.state.borrow_mut().calls)
    }

    /// What it's said: what it printed, and what's gone wrong.
    pub fn take_log(&mut self) -> Vec<Said> {
        std::mem::take(&mut self.state.borrow_mut().log)
    }
}

impl Default for Runtime {
    fn default() -> Self {
        Self::new()
    }
}

fn show(v: &Value) -> String {
    match v {
        Value::Nil => "nil".into(),
        Value::Boolean(b) => b.to_string(),
        Value::Integer(i) => i.to_string(),
        Value::Number(n) => format!("{n}"),
        Value::String(s) => s.to_string_lossy(),
        Value::Table(t) => {
            let items: Vec<String> =
                t.clone().sequence_values::<Value>().filter_map(|x| x.ok()).map(|x| show(&x)).take(32).collect();
            if items.is_empty() { "{…}".into() } else { format!("{{{}}}", items.join(", ")) }
        }
        Value::Function(_) => "a function".into(),
        Value::Error(e) => Trouble::from_lua(e, "").to_string(),
        other => other.type_name().into(),
    }
}

fn s(v: &Value) -> Result<String, String> {
    match v {
        Value::String(x) => Ok(x.to_string_lossy()),
        Value::Integer(i) => Ok(i.to_string()),
        Value::Number(n) => Ok(n.to_string()),
        _ => Err("expected a name".into()),
    }
}
fn n(v: &Value) -> Result<f64, String> {
    match v {
        Value::Integer(i) => Ok(*i as f64),
        Value::Number(x) => Ok(*x),
        _ => Err("expected a number".into()),
    }
}
fn id(v: &Value) -> Result<i64, String> {
    Ok(n(v)? as i64)
}
fn b(v: &Value) -> bool {
    !matches!(v, Value::Nil | Value::Boolean(false))
}

fn control(v: &Value) -> Result<Control, String> {
    let Value::Table(t) = v else { return Err("expected a control".into()) };
    routing::control_of(t).map_err(|e| e.to_string())
}

fn to_call(a: &[Value]) -> Result<Call, String> {
    let get = |i: usize| a.get(i).cloned().unwrap_or(Value::Nil);
    Ok(match s(&get(0))?.as_str() {
        "tempo" => Call::Tempo(Tempo { bpm: n(&get(1))?, beat: n(&get(2))?, smooth: b(&get(3)) }),
        "remove_tempo" => Call::RemoveTempo(n(&get(1))?),
        "swing" => Call::Swing(n(&get(1))? as f32),
        "tuning" => Call::Tuning(song::tuning_of(&get(1))?),
        "volume" => Call::Volume(s(&get(1))?, n(&get(2))? as f32),
        "pan" => Call::Pan(s(&get(1))?, n(&get(2))? as f32),
        "shift" => Call::Shift(s(&get(1))?, n(&get(2))? as f32),
        "mute" => Call::Mute(s(&get(1))?, b(&get(2))),
        "solo" => Call::Solo(s(&get(1))?, b(&get(2))),
        "instrument" => Call::Instrument(s(&get(1))?, s(&get(2))?),
        "param" => Call::Param(s(&get(1))?, s(&get(2))?, n(&get(3))? as f32),
        "patch" => {
            let base = match get(2) {
                Value::Nil => None,
                v => Some(s(&v)?),
            };
            let mut values = Vec::new();
            if let Value::Table(t) = get(3) {
                for (k, v) in t.pairs::<String, f64>().flatten() {
                    values.push((k, v as f32));
                }
            }
            values.sort_by(|a, b| a.0.cmp(&b.0));
            Call::Patch(s(&get(1))?, base, values)
        }
        "clip" => {
            let name = match get(5) {
                Value::Nil => String::new(),
                v => s(&v)?,
            };
            Call::Clip(s(&get(1))?, n(&get(2))?, n(&get(3))?, inside::notes_of(&get(4)), name, id(&get(6))?)
        }
        "add" => Call::Add(s(&get(1))?, s(&get(2))?),
        "clip_name" => Call::ClipName(id(&get(1))?, s(&get(2))?),
        "clip_start" => Call::ClipStart(id(&get(1))?, n(&get(2))?),
        "clip_mute" => Call::ClipMute(id(&get(1))?, b(&get(2))),
        "clip_notes" => Call::ClipNotes(id(&get(1))?, inside::notes_of(&get(2))),
        "remove_clip" => Call::RemoveClip(id(&get(1))?),
        "rename" => Call::Rename(s(&get(1))?, s(&get(2))?),
        "remove_track" => Call::RemoveTrack(s(&get(1))?),
        "device" => Call::Device(s(&get(1))?, s(&get(2))?, id(&get(3))?),
        "knob" => Call::Knob(id(&get(1))?, s(&get(2))?, n(&get(3))? as f32),
        "effect_on" => Call::EffectOn(id(&get(1))?, b(&get(2))),
        "effect_part" => Call::EffectPart(id(&get(1))?, n(&get(2)).ok().map(|p| p as u8)),
        "listens_to" => Call::ListensTo(id(&get(1))?, s(&get(2)).ok()),
        "remove_effect" => Call::RemoveEffect(id(&get(1))?),
        "meter" => Call::Meter(Meter { bar: n(&get(1))? as u32, num: n(&get(2))? as u32, den: n(&get(3))? as u32 }),
        "group" => Call::Group(s(&get(1))?, s(&get(2)).ok()),
        "send" => Call::Send(s(&get(1))?, s(&get(2))?, n(&get(3))? as f32, b(&get(4))),
        "unsend" => Call::Unsend(s(&get(1))?, s(&get(2))?),
        "automate" => {
            let line = Line { control: control(&get(2))?, points: routing::points_of(&get(3)), on: b(&get(4)) };
            Call::Automate(s(&get(1))?, line)
        }
        "motion" => Call::Motion(s(&get(1))?, s(&get(2))?, id(&get(3))?),
        "motion_knob" => Call::MotionKnob(id(&get(1))?, s(&get(2))?, n(&get(3))? as f32),
        "motion_name" => Call::MotionName(id(&get(1))?, s(&get(2))?),
        "motion_on" => Call::MotionOn(id(&get(1))?, b(&get(2))),
        "motion_follows" => Call::MotionFollows(id(&get(1))?, s(&get(2)).ok()),
        "motion_steps" => {
            let Value::Table(t) = get(2) else { return Err("expected a list".into()) };
            Call::MotionSteps(id(&get(1))?, t.sequence_values::<f32>().flatten().collect())
        }
        "motion_shape" => Call::MotionShape(id(&get(1))?, s(&get(2))?),
        "move" => Call::Move(id(&get(1))?, control(&get(2))?, n(&get(3))? as f32),
        "remove_motion" => Call::RemoveMotion(id(&get(1))?),
        "command" => Call::Command(s(&get(1))?),
        "marker" => Call::Marker(s(&get(1))?, n(&get(2))?),
        "remove_marker" => Call::RemoveMarker(s(&get(1))?),
        "clear" => Call::Clear,
        "play" => Call::Play,
        "stop" => Call::Stop,
        other => return Err(format!("the host has no {other}")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notes(ev: &[Event]) -> Vec<(f64, u8)> {
        ev.iter()
            .filter_map(|e| match e {
                Event::Note { beat, key, .. } => Some((*beat, *key)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn loops_play_on_the_clock() {
        let mut w = Runtime::new();
        w.run(
            r#"
            seq.loop("bass", {every = 4}, function(t)
              t:play("Bass", "a1", {len = 0.5})
              t:wait(1.5):play("Bass", 45 + 12)
            end)
            "#,
            "song",
        )
        .unwrap();
        let ev = w.tick(0.0, 8.0);
        assert_eq!(notes(&ev), [(0.0, 45), (1.5, 57), (4.0, 45), (5.5, 57)]);
        // the next window carries on without repeating
        assert_eq!(notes(&w.tick(8.0, 9.0)), [(8.0, 45), (9.5, 57)]);
        assert_eq!(w.loops(), ["bass"]);
    }

    #[test]
    fn redefining_takes_over_and_errors_keep_the_last_good() {
        let mut w = Runtime::new();
        w.run(r#"seq.loop("x", {every = 1}, function(t) t:play("A", 60) end)"#, "a").unwrap();
        w.tick(0.0, 2.0);
        w.run(r#"seq.loop("x", {every = 1}, function(t) t:play("A", 62) end)"#, "b").unwrap();
        assert_eq!(notes(&w.tick(2.0, 3.0)), [(2.0, 62)]);
        w.run(r#"seq.loop("x", {every = 1}, function(t) error("oops") end)"#, "c").unwrap();
        assert_eq!(notes(&w.tick(3.0, 4.0)), [(3.0, 62)], "still the last good one");
        assert!(w.take_log().iter().any(|l| l.to_string().contains("oops")));
        assert!(w.run("this is not lua", "d").is_err());
        seq_stop(&mut w);
        assert!(w.tick(4.0, 8.0).is_empty());
    }

    #[test]
    fn a_loop_thats_changed_stays_on_the_grid() {
        let mut w = Runtime::new();
        w.run(r#"seq.loop("x", {every = 1}, function(t) t:play("A", 60) end)"#, "a").unwrap();
        assert_eq!(w.tick(0.0, 3.0).len(), 3);
        w.run(r#"seq.loop("x", {every = 4}, function(t) t:play("A", 62) end)"#, "b").unwrap();
        assert_eq!(notes(&w.tick(3.0, 9.0)), [(4.0, 62), (8.0, 62)]);
        w.run(r#"seq.loop("x", {every = 4, offset = 2}, function(t) t:play("A", 62) end)"#, "c").unwrap();
        assert_eq!(notes(&w.tick(9.0, 20.0)), [(14.0, 62), (18.0, 62)]);
    }

    #[test]
    fn a_loop_can_stop_itself() {
        let mut w = Runtime::new();
        w.run(r#"seq.loop("x", {every = 1}, function(t) t:play("A", 60); seq.stop("x") end)"#, "a").unwrap();
        assert_eq!(notes(&w.tick(0.0, 4.0)), [(0.0, 60)]);
    }

    #[test]
    fn between_two_sounds() {
        let mut w = Runtime::new();
        let cutoff = ParamInfo { id: "cut".into(), min: 0.0, max: 100.0, def: 50.0, choices: vec![] };
        w.set_patches(vec![cutoff], HashMap::from([("Low".to_string(), vec![("cut".to_string(), 10.0)])]));
        // Put back to where it starts, it isn't where the sound it's made from had it.
        w.run(r#"p = patch.load("Low"); p.cut = 50; q = patch.new()"#, "a").unwrap();
        assert_eq!(w.eval("patch.morph(p, q, 0.5):values().cut").unwrap(), "50");
        assert_eq!(
            w.eval(r#"patch.morph(q, patch.load("Low"), -9):values().cut"#).unwrap(),
            "100",
            "no further than it goes"
        );
    }

    fn seq_stop(w: &mut Runtime) {
        w.stop();
    }

    #[test]
    fn patterns() {
        let mut w = Runtime::new();
        w.run(r#"seq.loop("e", {every = 1}, function(t) if t:every(2) then t:play("A", 1) end end)"#, "e").unwrap();
        assert_eq!(notes(&w.tick(0.0, 4.0)).len(), 2, "every other time");
        w.stop();
        w.run(
            r#"
            seq.loop("drums", {every = 4}, function(t)
              t:euclid("Kit", 36, 3, 8)
              t:steps("Kit", "~ c2 ~ [c2 c2]")
            end)
            "#,
            "p",
        )
        .unwrap();
        let n = notes(&w.tick(0.0, 4.0));
        assert_eq!(n.iter().filter(|x| x.1 == 36).count(), 3);
        let snares: Vec<f64> = n.iter().filter(|x| x.1 == 48).map(|x| x.0).collect();
        assert_eq!(snares, [1.0, 3.0, 3.5]);
        assert_eq!(w.eval("key('c3')").unwrap(), "60");
        assert_eq!(w.eval("#pattern.euclid(5, 8)").unwrap(), "8");
    }

    #[test]
    fn patches_and_the_host() {
        let mut w = Runtime::new();
        w.set_patches(
            vec![
                ParamInfo { id: "f1_cutoff".into(), min: 20.0, max: 20000.0, def: 1000.0, choices: vec![] },
                ParamInfo {
                    id: "f1_type".into(),
                    min: 0.0,
                    max: 2.0,
                    def: 0.0,
                    choices: vec!["LOW".into(), "BAND".into(), "LADDER".into()],
                },
                ParamInfo { id: "a_unison".into(), min: 1.0, max: 16.0, def: 1.0, choices: vec![] },
                ParamInfo { id: "fx2_type".into(), min: 0.0, max: 15.0, def: 0.0, choices: vec![] },
            ],
            HashMap::from([("Reese".to_string(), vec![("f1_cutoff".to_string(), 400.0)])]),
        );
        w.set_tracks(vec![TrackInfo { name: "Bass".into(), volume: -7.0, ..TrackInfo::default() }]);
        w.run(
            r#"
            local p = patch.load("Reese")
            assert(p.f1_cutoff == 400)
            p.f1_type = "ladder"
            p.a.unison = 7
            p.fx[2].type = 3
            p.f1_cutoff = 99999  -- clamped
            local t = host.track("Bass")
            assert(t.volume == -7)
            t.patch = p
            t.volume = -3
            t:clip(0, 4, "a1 ~ c2 e2")
            host.add("Lead", "Prism · Pluck")
            host.marker("Drop", 16)
            seq.tempo(128)
            print("done", 1 + 1)
            "#,
            "host",
        )
        .unwrap();
        let calls = w.take_calls();
        assert!(calls.contains(&Call::Patch(
            "Bass".into(),
            Some("Reese".into()),
            vec![
                ("a_unison".into(), 7.0),
                ("f1_cutoff".into(), 20000.0),
                ("f1_type".into(), 2.0),
                ("fx2_type".into(), 3.0)
            ]
        )));
        assert!(calls.contains(&Call::Volume("Bass".into(), -3.0)));
        assert!(calls.contains(&Call::Tempo(Tempo { beat: 0.0, bpm: 128.0, smooth: false })));
        let clip = calls
            .iter()
            .find_map(|c| if let Call::Clip(_, s, l, n, ..) = c { Some((*s, *l, n.clone())) } else { None })
            .unwrap();
        assert_eq!(clip.2.len(), 3);
        assert_eq!(clip.2[1].start, 2.0);
        assert_eq!(w.take_log(), [Said::Words("done  2".into())]);
        // a mutation stays in range and moves something
        w.run("local p = patch.new():mutate(0.5); assert(p.f1_cutoff >= 20 and p.f1_cutoff <= 20000)", "m").unwrap();
        assert!(w.run("patch.load('nope')", "e").unwrap_err().what.contains("no patch"));
    }

    #[test]
    fn shapes_from_expressions() {
        let mut w = Runtime::new();
        let t = w.table("x * 2 - 1", 4).unwrap();
        assert_eq!(t, vec![-1.0, -0.5, 0.0, 0.5]);
        assert!(w.table("x +", 4).is_err());
    }

    #[test]
    fn controller_scripts() {
        let mut w = Runtime::new();
        w.set_tracks(vec![TrackInfo { name: "Bass".into(), ..Default::default() }]);
        assert!(!w.wants_midi());
        w.run(r#"midi.cc(21, function(v) host.track("Bass").volume = -40 + v * 40 end)"#, "c").unwrap();
        assert!(w.wants_midi());
        w.midi([0xb0, 21, 127]);
        w.midi([0xb0, 22, 0]);
        let calls = w.take_calls();
        assert_eq!(calls.len(), 1, "{calls:?}");
        assert!(format!("{:?}", calls[0]).contains("Bass"), "{calls:?}");
    }
}
