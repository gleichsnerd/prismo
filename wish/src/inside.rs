// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! What's in a track, as scripts see it: its effects with their knobs, and its clips with their notes (`routing` has
//! the rest). The app's
//! asked for a track's only once a script looks in it. What a script changes is changed here at once, so that it
//! reads back what it set, and comes to the app as [`Call`]s.
//!
//! Each effect and clip has a number to go by: the app's own, or one below 0 for what a script's made and the app
//! hasn't yet. The app says which became which ([`Runtime::made`]).

use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;
use std::sync::Arc;

use mlua::{Lua, Table, UserData, Value};

use crate::routing::{Control, Line, MotionInfo, SendInfo, plain};
use crate::{Call, Runtime, State, TrackInfo, near};

/// An effect's knob, in the units it's read in. One with choices is at one of them, counted from 0.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Knob {
    pub name: String,
    pub unit: String,
    pub min: f32,
    pub max: f32,
    pub choices: Vec<String>,
    pub value: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct EffectInfo {
    pub id: i64,
    pub kind: String,
    pub name: String,
    pub on: bool,
    /// Which part of the split before it it treats, from 1.
    pub part: Option<u8>,
    /// The track it listens to, if not its own.
    pub listens_to: Option<String>,
    pub knobs: Vec<Knob>,
}

/// Something of a note's that scripts carry along and can't look into.
#[derive(Clone)]
pub struct Kept(pub Arc<dyn Any + Send + Sync>);

impl UserData for Kept {}

impl PartialEq for Kept {
    fn eq(&self, other: &Kept) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl fmt::Debug for Kept {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("Kept")
    }
}

/// A note in a clip, in beats from the clip's start.
#[derive(Clone, Debug, PartialEq)]
pub struct NoteInfo {
    pub key: u8,
    pub start: f64,
    pub length: f64,
    pub velocity: f32,
    /// How likely it plays, from 0 to 1.
    pub chance: f32,
    /// It has a grace hit just before it.
    pub flam: bool,
    /// How it was bent, pressed and slid.
    pub touch: Option<Kept>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClipInfo {
    pub id: i64,
    pub name: String,
    pub start: f64,
    pub length: f64,
    pub mute: bool,
    /// It's a recording, and has no notes.
    pub recording: bool,
    pub notes: Vec<NoteInfo>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Inside {
    pub effects: Vec<EffectInfo>,
    pub clips: Vec<ClipInfo>,
    /// The group it's in.
    pub group: Option<String>,
    pub sends: Vec<SendInfo>,
    /// Its lines of automation.
    pub lines: Vec<Line>,
    pub motions: Vec<MotionInfo>,
}

impl Inside {
    /// Take out an effect, and all that's in it if it's a split.
    fn remove_effect(&mut self, id: i64) {
        let Some(i) = self.effects.iter().position(|e| e.id == id) else { return };
        let parts = self.effects[i + 1..].iter().take_while(|e| e.part.is_some()).count();
        self.effects.drain(i..=i + if self.effects[i].kind == "split" { parts } else { 0 });
    }
}

/// How the app's asked what's in a track, by the track's id.
pub type LookIn = Rc<dyn Fn(u64) -> Inside>;

/// What scripts have looked at, by the track's name, as they've left it.
#[derive(Default)]
pub(crate) struct Seen {
    look: Option<LookIn>,
    tracks: HashMap<String, Inside>,
    /// What's been made in each track that the app hasn't said it has.
    waiting: HashMap<String, Inside>,
    /// The track that each effect and clip was last in.
    homes: HashMap<i64, String>,
    /// What the app calls those that were made here.
    real: HashMap<i64, i64>,
    made: i64,
}

impl State {
    pub(crate) fn inside(&mut self, track: &str) -> &mut Inside {
        if !self.seen.tracks.contains_key(track) {
            let id = self.tracks.iter().find(|t| t.name == track).map(|t| t.id);
            let mut all = match (&self.seen.look, id) {
                (Some(look), Some(id)) => look(id),
                _ => Inside::default(),
            };
            if let Some(more) = self.seen.waiting.remove(track) {
                all.effects.extend(more.effects);
                all.clips.extend(more.clips);
                all.motions.extend(more.motions);
            }
            let ids = all.effects.iter().map(|e| e.id).chain(all.clips.iter().map(|c| c.id));
            let ids = ids.chain(all.motions.iter().map(|m| m.id));
            ids.for_each(|id| {
                self.seen.homes.insert(id, track.to_string());
            });
            self.seen.tracks.insert(track.to_string(), all);
        }
        self.seen.tracks.get_mut(track).expect("it was just put there")
    }

    pub(crate) fn real(&self, id: i64) -> i64 {
        self.seen.real.get(&id).copied().unwrap_or(id)
    }

    /// The track that something's in, if it still is.
    pub(crate) fn home(&mut self, id: i64, has: impl Fn(&Inside) -> bool) -> Option<String> {
        if let Some(t) = self.seen.homes.get(&id).cloned()
            && has(self.inside(&t))
        {
            return Some(t);
        }
        // It may have been given to another, or its track another name.
        let all: Vec<String> = self.tracks.iter().map(|t| t.name.clone()).collect();
        all.into_iter().find(|t| has(self.inside(t)))
    }

    fn effect(&mut self, id: i64) -> Option<(String, &mut EffectInfo)> {
        let id = self.real(id);
        let track = self.home(id, |i| i.effects.iter().any(|e| e.id == id))?;
        let e = self.inside(&track).effects.iter_mut().find(|e| e.id == id)?;
        Some((track, e))
    }

    fn clip(&mut self, id: i64) -> Option<(String, &mut ClipInfo)> {
        let id = self.real(id);
        let track = self.home(id, |i| i.clips.iter().any(|c| c.id == id))?;
        let c = self.inside(&track).clips.iter_mut().find(|c| c.id == id)?;
        Some((track, c))
    }

    /// The app's told of its tracks: what's in them is to be looked at again.
    pub(crate) fn look_again(&mut self) {
        for (track, i) in std::mem::take(&mut self.seen.tracks) {
            let effects: Vec<_> = i.effects.into_iter().filter(|e| e.id < 0).collect();
            let clips: Vec<_> = i.clips.into_iter().filter(|c| c.id < 0).collect();
            let motions: Vec<_> = i.motions.into_iter().filter(|m| m.id < 0).collect();
            if !effects.is_empty() || !clips.is_empty() || !motions.is_empty() {
                let w = self.seen.waiting.entry(track).or_default();
                w.effects.extend(effects);
                w.clips.extend(clips);
                w.motions.extend(motions);
            }
        }
    }

    /// What's been made here isn't to be, and what's been changed is as it was.
    pub(crate) fn forget_made(&mut self) {
        self.seen.tracks.clear();
        self.seen.waiting.clear();
    }

    /// What the app's said of a track, if it has: the first of that name, as it's the one that's read and changed.
    fn told(&mut self, name: &str) -> impl Iterator<Item = &mut TrackInfo> {
        self.tracks.iter_mut().filter(move |t| t.name == name).take(1)
    }

    fn new_id(&mut self, track: &str) -> i64 {
        self.seen.made -= 1;
        self.seen.homes.insert(self.seen.made, track.to_string());
        self.seen.made
    }

    /// Make a call's change here as well.
    pub(crate) fn follow(&mut self, c: &Call) {
        match c {
            Call::Device(track, kind, id) => {
                let knobs = self.names.knobs.map(|f| f(kind)).unwrap_or_default();
                let name = self.names.effect_name.and_then(|f| f(kind)).unwrap_or_else(|| kind.clone());
                let e = EffectInfo { id: *id, kind: kind.clone(), name, on: true, knobs, ..Default::default() };
                self.inside(track).effects.push(e);
            }
            Call::Knob(id, name, v) => {
                if let Some((_, e)) = self.effect(*id)
                    && let Some(k) = e.knobs.iter_mut().find(|k| k.name == *name)
                {
                    k.value = *v;
                }
            }
            Call::EffectOn(id, on) => {
                self.effect(*id).into_iter().for_each(|(_, e)| e.on = *on);
            }
            Call::EffectPart(id, part) => {
                self.effect(*id).into_iter().for_each(|(_, e)| e.part = *part);
            }
            Call::ListensTo(id, track) => {
                self.effect(*id).into_iter().for_each(|(_, e)| e.listens_to = track.clone());
            }
            Call::RemoveEffect(id) => {
                let real = self.real(*id);
                if let Some(track) = self.effect(*id).map(|e| e.0) {
                    self.inside(&track).remove_effect(real);
                    let left: Vec<i64> = self.inside(&track).effects.iter().map(|e| e.id).collect();
                    let real = self.seen.real.clone();
                    self.let_go(&track, |c| {
                        let Control::Effect(e, _) = c else { return false };
                        !left.contains(real.get(e).unwrap_or(e))
                    });
                }
            }
            Call::Clip(track, start, length, notes, name, id) => {
                let i = self.inside(track);
                let name = if name.is_empty() { format!("{track} {}", i.clips.len() + 1) } else { name.clone() };
                let (start, length, notes) = (*start, *length, notes.clone());
                i.clips.push(ClipInfo { id: *id, name, start, length, notes, ..Default::default() });
            }
            Call::ClipName(id, name) => {
                self.clip(*id).into_iter().for_each(|(_, c)| c.name = name.clone());
            }
            Call::ClipStart(id, start) => {
                self.clip(*id).into_iter().for_each(|(_, c)| c.start = *start);
            }
            Call::ClipMute(id, mute) => {
                self.clip(*id).into_iter().for_each(|(_, c)| c.mute = *mute);
            }
            Call::ClipNotes(id, notes) => {
                self.clip(*id).into_iter().for_each(|(_, c)| c.notes = notes.clone());
            }
            Call::RemoveClip(id) => {
                let real = self.real(*id);
                if let Some(track) = self.clip(*id).map(|c| c.0) {
                    self.inside(&track).clips.retain(|c| c.id != real);
                }
            }
            Call::Rename(from, to) => {
                self.renamed(from, to);
                let all = self.inside(from).clone();
                self.seen.tracks.remove(from);
                self.seen.homes.values_mut().filter(|t| *t == from).for_each(|t| *t = to.clone());
                self.seen.tracks.insert(to.clone(), all);
                if let Some(t) = self.tracks.iter_mut().find(|t| t.name == *from) {
                    t.name = to.clone();
                } else if let Some(t) = self.added.iter_mut().find(|t| t.0 == *from) {
                    t.0 = to.clone();
                }
            }
            Call::RemoveTrack(name) => {
                self.without(name);
                self.seen.tracks.remove(name);
                self.seen.waiting.remove(name);
                match self.tracks.iter().position(|t| t.name == *name) {
                    Some(i) => {
                        self.tracks.remove(i);
                    }
                    None => self.added.retain(|t| t.0 != *name),
                }
            }
            Call::Clear => {
                self.tracks.retain(|t| t.kind() == "master");
                for t in &mut self.tracks {
                    (t.volume, t.pan, t.mute, t.solo) = (0.0, 0.0, false, false);
                }
                self.added.clear();
                self.seen.waiting.clear();
                // (With something said to be in it, the app isn't asked what was.)
                self.seen.tracks = self.tracks.iter().map(|t| (t.name.clone(), Inside::default())).collect();
                self.song = crate::SongInfo::default();
            }
            Call::Volume(t, v) => self.told(t).for_each(|t| t.volume = *v),
            Call::Pan(t, v) => self.told(t).for_each(|t| t.pan = *v),
            Call::Shift(t, v) => self.told(t).for_each(|t| t.shift = *v),
            Call::Mute(t, v) => self.told(t).for_each(|t| t.mute = *v),
            Call::Solo(t, v) => self.told(t).for_each(|t| t.solo = *v),
            Call::Tempo(_) | Call::RemoveTempo(_) | Call::Meter(_) | Call::Swing(_) | Call::Tuning(_) => {
                self.song.follow(c);
            }
            c => self.follow_routing(c),
        }
    }
}

impl Runtime {
    /// How to find out what's in a track.
    pub fn set_look_in(&mut self, look: LookIn) {
        let mut s = self.state.borrow_mut();
        s.look_again();
        s.seen.look = Some(look);
    }

    /// What became of the effects and clips scripts have made: the number each had here, and the app's for it, or
    /// 0 if there's none.
    pub fn made(&mut self, ids: &[(i64, u64)]) {
        let mut s = self.state.borrow_mut();
        let seen = &mut s.seen;
        for (here, there) in ids {
            let there = *there as i64;
            seen.real.insert(*here, there);
            if let Some(t) = seen.homes.remove(here) {
                seen.homes.insert(there, t);
            }
            for i in seen.tracks.values_mut().chain(seen.waiting.values_mut()) {
                i.effects.iter_mut().filter(|e| e.id == *here).for_each(|e| e.id = there);
                i.clips.iter_mut().filter(|c| c.id == *here).for_each(|c| c.id = there);
                i.motions.iter_mut().filter(|m| m.id == *here).for_each(|m| m.id = there);
                i.effects.retain(|e| e.id != 0);
                i.clips.retain(|c| c.id != 0);
                i.motions.retain(|m| m.id != 0);
            }
        }
        // Those the app has are for it to tell of.
        for i in seen.waiting.values_mut() {
            i.effects.retain(|e| e.id < 0);
            i.clips.retain(|c| c.id < 0);
            i.motions.retain(|m| m.id < 0);
        }
    }
}

fn note_table(lua: &Lua, n: &NoteInfo) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    t.set("key", n.key)?;
    t.set("start", n.start)?;
    t.set("len", n.length)?;
    // As it was written, and not as near as a smaller number comes to it.
    t.set("vel", plain(n.velocity))?;
    if n.chance < 1.0 {
        t.set("chance", plain(n.chance))?;
    }
    if n.flam {
        t.set("flam", true)?;
    }
    if let Some(touch) = &n.touch {
        t.set("touch", lua.create_userdata(touch.clone())?)?;
    }
    Ok(t)
}

/// Notes from a script, as the prelude's made them ready.
pub(crate) fn notes_of(v: &Value) -> Vec<NoteInfo> {
    let Value::Table(t) = v else { return vec![] };
    let note = |t: Table| NoteInfo {
        key: t.get::<f64>("key").unwrap_or(60.0).clamp(0.0, 127.0) as u8,
        start: t.get("start").unwrap_or(0.0),
        length: t.get("len").unwrap_or(0.25),
        velocity: t.get("vel").unwrap_or(0.8),
        chance: t.get("chance").unwrap_or(1.0),
        flam: t.get("flam").unwrap_or(false),
        touch: match t.get("touch") {
            Ok(Value::UserData(u)) => u.borrow::<Kept>().ok().map(|k| k.clone()),
            _ => None,
        },
    };
    t.clone().sequence_values::<Table>().flatten().map(note).collect()
}

pub(crate) fn knob_table(lua: &Lua, k: &Knob) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    t.set("min", k.min)?;
    t.set("max", k.max)?;
    t.set("unit", k.unit.clone())?;
    t.set("value", plain(k.value))?;
    if !k.choices.is_empty() {
        t.set("choices", k.choices.clone())?;
    }
    Ok(t)
}

pub(crate) fn bind(lua: &Lua, state: &Rc<RefCell<State>>) -> mlua::Result<()> {
    let g = lua.globals();
    let s = state.clone();
    g.set("__new_id", lua.create_function(move |_, track: String| Ok(s.borrow_mut().new_id(&track)))?)?;
    let s = state.clone();
    g.set(
        "__effects",
        lua.create_function(move |_, track: String| {
            Ok(s.borrow_mut().inside(&track).effects.iter().map(|e| e.id).collect::<Vec<_>>())
        })?,
    )?;
    let s = state.clone();
    g.set(
        "__effect",
        lua.create_function(move |lua, id: i64| {
            let mut s = s.borrow_mut();
            let Some((track, e)) = s.effect(id) else { return Ok(None) };
            let t = lua.create_table()?;
            t.set("track", track)?;
            t.set("kind", e.kind.clone())?;
            t.set("name", e.name.clone())?;
            t.set("on", e.on)?;
            t.set("part", e.part)?;
            t.set("listens_to", e.listens_to.clone())?;
            Ok(Some(t))
        })?,
    )?;
    let s = state.clone();
    g.set(
        "__knobs",
        lua.create_function(move |_, id: i64| {
            let mut s = s.borrow_mut();
            Ok(s.effect(id).map(|(_, e)| e.knobs.iter().map(|k| k.name.clone()).collect::<Vec<_>>()))
        })?,
    )?;
    // One of its knobs: or nothing, and the nearest there is.
    let s = state.clone();
    g.set(
        "__knob",
        lua.create_function(move |lua, (id, name): (i64, String)| {
            let mut s = s.borrow_mut();
            let Some((_, e)) = s.effect(id) else { return Ok((None, None)) };
            let Some(k) = e.knobs.iter().find(|k| k.name == name) else {
                return Ok((None, near(&name, e.knobs.iter().map(|k| k.name.as_str())).map(str::to_string)));
            };
            Ok((Some(knob_table(lua, k)?), None))
        })?,
    )?;
    let s = state.clone();
    g.set(
        "__clips",
        lua.create_function(move |_, track: String| {
            Ok(s.borrow_mut().inside(&track).clips.iter().map(|c| c.id).collect::<Vec<_>>())
        })?,
    )?;
    let s = state.clone();
    g.set(
        "__clip",
        lua.create_function(move |lua, id: i64| {
            let mut s = s.borrow_mut();
            let Some((track, c)) = s.clip(id) else { return Ok(None) };
            let t = lua.create_table()?;
            t.set("track", track)?;
            t.set("name", c.name.clone())?;
            t.set("start", c.start)?;
            t.set("length", c.length)?;
            t.set("mute", c.mute)?;
            t.set("kind", if c.recording { "recording" } else { "notes" })?;
            Ok(Some(t))
        })?,
    )?;
    let s = state.clone();
    g.set(
        "__notes",
        lua.create_function(move |lua, id: i64| {
            let mut s = s.borrow_mut();
            let notes = s.clip(id).map(|(_, c)| c.notes.as_slice()).unwrap_or_default();
            notes.iter().map(|n| note_table(lua, n)).collect::<mlua::Result<Vec<_>>>()
        })?,
    )?;
    Ok(())
}
