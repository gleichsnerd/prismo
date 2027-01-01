// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! What's the whole song's, as scripts see it: how fast it goes, its time signatures, its swing and what it's tuned to.
//! It's the app's until a script changes it, and then it's what the script left.

use std::cell::RefCell;
use std::rc::Rc;

use mlua::{Lua, Table, Value};

use crate::routing::plain;
use crate::{Call, Runtime, State};

/// A time signature, from a bar on. Bars are counted from 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Meter {
    pub bar: u32,
    pub num: u32,
    pub den: u32,
}

/// Put a time signature among the others. One that's as it was before it isn't a change, so that takes one out.
pub fn put_meter(all: &mut Vec<Meter>, new: Meter) {
    all.retain(|m| m.bar != new.bar);
    let before = all.iter().rfind(|m| m.bar < new.bar).map(|m| (m.num, m.den));
    if before != Some((new.num, new.den)) {
        let at = all.partition_point(|m| m.bar < new.bar);
        all.insert(at, new);
    }
}

/// How fast the song goes, from a beat on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tempo {
    pub beat: f64,
    pub bpm: f64,
    /// It gets there little by little, from the one before.
    pub smooth: bool,
}

/// Put a tempo among the others, in place of any that's there.
pub fn put_tempo(all: &mut Vec<Tempo>, new: Tempo) {
    all.retain(|t| !same_beat(t.beat, new.beat));
    all.insert(all.partition_point(|t| t.beat < new.beat), new);
}

/// Whether two places in the song are one.
pub fn same_beat(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

/// What the keys are tuned to.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tuning {
    pub name: String,
    /// Each step above the first, in cents, the last of them where it begins again.
    pub cents: Vec<f64>,
    /// The key it's built up from (0: C).
    pub root: u8,
}

/// All of that.
#[derive(Clone, Debug, PartialEq)]
pub struct SongInfo {
    /// The one it begins with, and each change.
    pub tempos: Vec<Tempo>,
    /// The same of its time signatures.
    pub meters: Vec<Meter>,
    /// How late the off-beat sixteenths are, from 0 to 1.
    pub swing: f32,
    /// None: twelve equal steps.
    pub tuning: Option<Tuning>,
}

impl Default for SongInfo {
    fn default() -> Self {
        SongInfo {
            tempos: vec![Tempo { beat: 0.0, bpm: 120.0, smooth: false }],
            meters: vec![Meter { bar: 1, num: 4, den: 4 }],
            swing: 0.0,
            tuning: None,
        }
    }
}

impl SongInfo {
    pub(crate) fn follow(&mut self, c: &Call) {
        match c {
            Call::Tempo(t) => put_tempo(&mut self.tempos, *t),
            Call::RemoveTempo(beat) => self.tempos.retain(|t| !same_beat(t.beat, *beat)),
            Call::Meter(m) => put_meter(&mut self.meters, *m),
            Call::Swing(v) => self.swing = *v,
            Call::Tuning(t) => self.tuning.clone_from(t),
            _ => {}
        }
    }
}

impl Runtime {
    pub fn set_song(&mut self, song: SongInfo) {
        self.state.borrow_mut().song = song;
    }
}

fn tuning_table(lua: &Lua, t: &Tuning) -> mlua::Result<Table> {
    let o = lua.create_table()?;
    o.set("name", t.name.as_str())?;
    o.set("cents", t.cents.as_slice())?;
    o.set("root", t.root)?;
    Ok(o)
}

/// The tuning a script made, from the prelude's table: none, if there isn't one.
pub(crate) fn tuning_of(v: &Value) -> Result<Option<Tuning>, String> {
    let Value::Table(t) = v else { return Ok(None) };
    let read = || Ok(Tuning { name: t.get("name")?, cents: t.get("cents")?, root: t.get("root")? });
    read().map(Some).map_err(|e: mlua::Error| e.to_string())
}

pub(crate) fn bind(lua: &Lua, state: &Rc<RefCell<State>>) -> mlua::Result<()> {
    let g = lua.globals();
    let s = state.clone();
    g.set(
        "__meters",
        lua.create_function(move |lua, ()| {
            let one = |m: &Meter| {
                let t = lua.create_table()?;
                t.set("bar", m.bar)?;
                t.set("num", m.num)?;
                t.set("den", m.den)?;
                Ok(t)
            };
            s.borrow().song.meters.iter().map(one).collect::<mlua::Result<Vec<_>>>()
        })?,
    )?;
    let s = state.clone();
    g.set(
        "__tempos",
        lua.create_function(move |lua, ()| {
            let one = |x: &Tempo| {
                let t = lua.create_table()?;
                t.set("beat", x.beat)?;
                t.set("bpm", x.bpm)?;
                t.set("smooth", x.smooth)?;
                Ok(t)
            };
            s.borrow().song.tempos.iter().map(one).collect::<mlua::Result<Vec<_>>>()
        })?,
    )?;
    let s = state.clone();
    g.set("__swing", lua.create_function(move |_, ()| Ok(plain(s.borrow().song.swing)))?)?;
    let s = state.clone();
    g.set(
        "__tuning",
        lua.create_function(move |lua, ()| s.borrow().song.tuning.as_ref().map(|t| tuning_table(lua, t)).transpose())?,
    )?;
    // Those that come with the app.
    let s = state.clone();
    g.set(
        "__tunings",
        lua.create_function(move |lua, ()| {
            s.borrow().names.tunings.iter().map(|t| tuning_table(lua, t)).collect::<mlua::Result<Vec<_>>>()
        })?,
    )?;
    Ok(())
}
