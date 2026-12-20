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

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use mlua::{Function, Lua, Table, Value};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// What a loop plays.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Note { track: String, beat: f64, key: u8, velocity: f32, length: f64 },
    Param { track: String, id: String, value: f32, beat: f64 },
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
    Tempo(f64),
    Volume(String, f32),
    Pan(String, f32),
    Mute(String, bool),
    Solo(String, bool),
    Instrument(String, String),
    /// a track's patch: its factory base, then values by id
    Patch(String, Option<String>, Vec<(String, f32)>),
    Param(String, String, f32),
    /// a clip: track, start, length, notes (key, start, length, velocity), name
    Clip(String, f64, f64, Vec<(u8, f64, f64, f32)>, String),
    Add(String, String),
    /// a device on a track's chain, by kind ("limiter", "reverb", "eq4" …)
    Device(String, String),
    Command(String),
    Marker(String, f64),
    Play,
    Stop,
}

/// A track as scripts see it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrackInfo {
    pub name: String,
    pub kind: String,
    pub instrument: String,
    pub volume: f32,
    pub pan: f32,
    pub mute: bool,
    pub solo: bool,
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
    log: Vec<String>,
    tracks: Vec<TrackInfo>,
    params: Vec<ParamInfo>,
    factory: HashMap<String, Vec<(String, f32)>>,
    seed: u32,
}

pub struct Runtime {
    lua: Lua,
    state: Rc<RefCell<State>>,
}

fn err(e: mlua::Error) -> String {
    // the first line says what went wrong; drop Lua's traceback
    let s = e.to_string();
    s.lines().next().unwrap_or("").trim().to_string()
}

impl Runtime {
    pub fn new() -> Runtime {
        let lua = Lua::new();
        let state = Rc::new(RefCell::new(State { seed: 0x2545F491, ..State::default() }));
        Self::bind(&lua, &state).expect("Wish's primitives bind");
        lua.load(include_str!("prelude.lua")).set_name("=prelude").exec().expect("Wish's prelude loads");
        Runtime { lua, state }
    }

    fn bind(lua: &Lua, state: &Rc<RefCell<State>>) -> mlua::Result<()> {
        let g = lua.globals();
        let s = state.clone();
        g.set(
            "__note",
            lua.create_function(move |_, (track, beat, key, vel, len): (String, f64, i64, f32, f64)| {
                s.borrow_mut().events.push(Event::Note {
                    track,
                    beat,
                    key: key.clamp(0, 127) as u8,
                    velocity: vel.clamp(0.0, 1.0),
                    length: len.max(1.0 / 128.0),
                });
                Ok(())
            })?,
        )?;
        let s = state.clone();
        g.set(
            "__param",
            lua.create_function(move |_, (track, id, value, beat): (String, String, f32, f64)| {
                s.borrow_mut().events.push(Event::Param { track, id, value, beat });
                Ok(())
            })?,
        )?;
        let s = state.clone();
        g.set(
            "__log",
            lua.create_function(move |_, msg: String| {
                s.borrow_mut().log.push(msg);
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
                    Some((_, values)) => {
                        let t = lua.create_table()?;
                        for (k, v) in values {
                            t.set(k.clone(), *v)?;
                        }
                        Ok(Value::Table(t))
                    }
                    None => Ok(Value::Nil),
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
                s.borrow_mut().calls.push(c);
                Ok(())
            })?,
        )?;
        Ok(())
    }

    /// What the set's tracks are now.
    pub fn set_tracks(&mut self, tracks: Vec<TrackInfo>) {
        self.state.borrow_mut().tracks = tracks;
    }

    /// The parameters patches have (Prism's) and the factory patches by name.
    pub fn set_patches(&mut self, params: Vec<ParamInfo>, factory: HashMap<String, Vec<(String, f32)>>) {
        let mut s = self.state.borrow_mut();
        s.params = params;
        s.factory = factory;
    }

    /// Run a script: its loops join (or replace, by name) the running ones. A script that fails
    /// changes nothing it hadn't done before the error.
    pub fn run(&mut self, source: &str, name: &str) -> Result<(), String> {
        self.lua.load(source).set_name(format!("={name}")).exec().map_err(err)
    }

    /// A shape from an expression of `x` (0 .. 1): `n` values, each clamped to -1 .. 1 (a
    /// modulator's table).
    pub fn table(&mut self, expr: &str, n: usize) -> Result<Vec<f32>, String> {
        let f: mlua::Function = self
            .lua
            .load(format!("return function(x) return ({expr}) end"))
            .set_name("=shape")
            .eval()
            .map_err(err)?;
        (0..n)
            .map(|i| {
                let v: f64 = f.call(i as f64 / n as f64).map_err(err)?;
                Ok(if v.is_finite() { v.clamp(-1.0, 1.0) as f32 } else { 0.0 })
            })
            .collect()
    }

    /// Evaluate an expression or statement (the REPL): its value, printed.
    pub fn eval(&mut self, line: &str) -> Result<String, String> {
        let as_expr = self.lua.load(format!("return {line}")).set_name("=repl").eval::<mlua::MultiValue>();
        let values = match as_expr {
            Ok(v) => v,
            Err(_) => self.lua.load(line).set_name("=repl").eval::<mlua::MultiValue>().map_err(err)?,
        };
        Ok(values.iter().map(show).collect::<Vec<_>>().join("  "))
    }

    /// The events every loop plays for periods starting in [from, to), in beat order.
    pub fn tick(&mut self, from: f64, to: f64) -> Vec<Event> {
        let f: Result<Function, _> = self.lua.globals().get::<Table>("seq").and_then(|s| s.get("__tick"));
        if let Ok(f) = f
            && let Err(e) = f.call::<()>((from, to))
        {
            self.state.borrow_mut().log.push(err(e));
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

    /// Events a script made outside loops (its top level) and the calls it made.
    /// A MIDI message from a controller, for the script's `midi` handlers.
    pub fn midi(&mut self, m: [u8; 3]) {
        let f: Result<Function, _> = self.lua.globals().get::<Table>("midi").and_then(|s| s.get("__dispatch"));
        if let Ok(f) = f
            && let Err(e) = f.call::<()>((m[0], m[1], m[2]))
        {
            self.state.borrow_mut().log.push(err(e));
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

    pub fn take_calls(&mut self) -> Vec<Call> {
        std::mem::take(&mut self.state.borrow_mut().calls)
    }

    pub fn take_log(&mut self) -> Vec<String> {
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
            let items: Vec<String> = t.clone().sequence_values::<Value>().filter_map(|x| x.ok()).map(|x| show(&x)).take(32).collect();
            if items.is_empty() { "{…}".into() } else { format!("{{{}}}", items.join(", ")) }
        }
        other => format!("{other:?}"),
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
fn b(v: &Value) -> bool {
    !matches!(v, Value::Nil | Value::Boolean(false))
}

fn to_call(a: &[Value]) -> Result<Call, String> {
    let get = |i: usize| a.get(i).cloned().unwrap_or(Value::Nil);
    Ok(match s(&get(0))?.as_str() {
        "tempo" => Call::Tempo(n(&get(1))?),
        "volume" => Call::Volume(s(&get(1))?, n(&get(2))? as f32),
        "pan" => Call::Pan(s(&get(1))?, n(&get(2))? as f32),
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
            let mut notes = Vec::new();
            if let Value::Table(t) = get(4) {
                for row in t.sequence_values::<Table>().flatten() {
                    let k: f64 = row.get(1).unwrap_or(60.0);
                    notes.push((k.clamp(0.0, 127.0) as u8, row.get(2).unwrap_or(0.0), row.get(3).unwrap_or(0.25), row.get::<f64>(4).unwrap_or(0.8) as f32));
                }
            }
            let name = match get(5) {
                Value::Nil => String::new(),
                v => s(&v)?,
            };
            Call::Clip(s(&get(1))?, n(&get(2))?, n(&get(3))?, notes, name)
        }
        "add" => Call::Add(s(&get(1))?, s(&get(2))?),
        "device" => Call::Device(s(&get(1))?, s(&get(2))?),
        "command" => Call::Command(s(&get(1))?),
        "marker" => Call::Marker(s(&get(1))?, n(&get(2))?),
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
        assert!(w.take_log().iter().any(|l| l.contains("oops")));
        assert!(w.run("this is not lua", "d").is_err());
        seq_stop(&mut w);
        assert!(w.tick(4.0, 8.0).is_empty());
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
                ParamInfo { id: "f1_type".into(), min: 0.0, max: 2.0, def: 0.0, choices: vec!["LOW".into(), "BAND".into(), "LADDER".into()] },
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
            vec![("a_unison".into(), 7.0), ("f1_cutoff".into(), 20000.0), ("f1_type".into(), 2.0), ("fx2_type".into(), 3.0)]
        )));
        assert!(calls.contains(&Call::Volume("Bass".into(), -3.0)));
        assert!(calls.contains(&Call::Tempo(128.0)));
        let clip = calls.iter().find_map(|c| if let Call::Clip(_, s, l, n, _) = c { Some((*s, *l, n.clone())) } else { None }).unwrap();
        assert_eq!(clip.2.len(), 3);
        assert_eq!(clip.2[1].1, 2.0);
        assert_eq!(w.take_log(), ["done  2"]);
        // a mutation stays in range and moves something
        w.run("local p = patch.new():mutate(0.5); assert(p.f1_cutoff >= 20 and p.f1_cutoff <= 20000)", "m").unwrap();
        assert!(w.run("patch.load('nope')", "e").unwrap_err().contains("no patch"));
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
