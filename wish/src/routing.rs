// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Where a track's sound goes and what moves its controls, as scripts see them: its group, what it sends to shared
//! effects, its lines of automation and its motion. And the song's time signatures. Like what's in `inside`, it's the
//! app's until a script changes it, and then it's what the script left.

use std::cell::RefCell;
use std::rc::Rc;

use mlua::{Lua, Table, Value};

use crate::{Call, Knob, Runtime, State};

/// Something that can be moved by a line or by motion, on the track it's said of.
#[derive(Clone, Debug, PartialEq)]
pub enum Control {
    Volume,
    Pan,
    /// How much goes to this shared effect.
    Send(String),
    /// One of its sound's, by id.
    Sound(String),
    /// An effect's knob.
    Effect(i64, String),
    /// A knob of one's own: motion that's turned by hand.
    Motion(i64),
}

/// A place a line goes through, in the control's own units (or which of its choices it is, from 0).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub beat: f64,
    pub value: f32,
    /// How the way to the next one bends, from -1 to 1.
    pub bend: f32,
}

/// What a control does along the song.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub control: Control,
    pub points: Vec<Point>,
    pub on: bool,
}

/// Something sent to a shared effect.
#[derive(Clone, Debug, PartialEq)]
pub struct SendInfo {
    pub to: String,
    pub level: f32,
    /// It's as much whatever the track's own volume.
    pub pre: bool,
}

/// What moves controls over and over, or as notes play.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MotionInfo {
    pub id: i64,
    pub kind: String,
    pub name: String,
    pub on: bool,
    /// Its settings that are numbers or choices.
    pub knobs: Vec<Knob>,
    /// The track it goes by, if that isn't its own (a follower's).
    pub follows: Option<String>,
    /// Where each step is (those of steps).
    pub steps: Vec<f32>,
    /// A sum of x (a shape's).
    pub shape: String,
    /// What it moves, and how far each way.
    pub moves: Vec<(Control, f32)>,
}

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

impl State {
    fn same(&self, a: &Control, b: &Control) -> bool {
        match (a, b) {
            (Control::Effect(a, x), Control::Effect(b, y)) => self.real(*a) == self.real(*b) && x == y,
            (Control::Motion(a), Control::Motion(b)) => self.real(*a) == self.real(*b),
            _ => a == b,
        }
    }

    fn motion(&mut self, id: i64) -> Option<(String, &mut MotionInfo)> {
        let id = self.real(id);
        let track = self.home(id, |i| i.motions.iter().any(|m| m.id == id))?;
        let m = self.inside(&track).motions.iter_mut().find(|m| m.id == id)?;
        Some((track, m))
    }

    /// Whatever moved these has nothing to move any more.
    pub(crate) fn let_go(&mut self, track: &str, gone: impl Fn(&Control) -> bool) {
        let i = self.inside(track);
        i.lines.retain(|l| !gone(&l.control));
        i.motions.iter_mut().for_each(|m| m.moves.retain(|(c, _)| !gone(c)));
    }

    /// Every track, looked in: for what says something of them all.
    fn every_track(&mut self) -> Vec<String> {
        let all: Vec<String> =
            self.tracks.iter().map(|t| t.name.clone()).chain(self.added.iter().map(|a| a.0.clone())).collect();
        all.iter().for_each(|t| {
            self.inside(t);
        });
        all
    }

    /// A track's called something else, by those that go to it or by it too.
    pub(crate) fn renamed(&mut self, from: &str, to: &str) {
        let swap = |n: &mut String| {
            if n == from {
                *n = to.to_string();
            }
        };
        for t in self.every_track() {
            let i = self.inside(&t);
            i.group.iter_mut().for_each(swap);
            i.sends.iter_mut().for_each(|s| swap(&mut s.to));
            i.effects.iter_mut().filter_map(|e| e.listens_to.as_mut()).for_each(swap);
            i.motions.iter_mut().filter_map(|m| m.follows.as_mut()).for_each(swap);
            let moved = i.lines.iter_mut().map(|l| &mut l.control);
            for c in moved.chain(i.motions.iter_mut().flat_map(|m| m.moves.iter_mut().map(|x| &mut x.0))) {
                if let Control::Send(n) = c {
                    swap(n);
                }
            }
        }
    }

    /// A track's gone: nothing goes to it, and what was in it is in what that was in.
    pub(crate) fn without(&mut self, name: &str) {
        let of = self.inside(name).group.clone();
        for t in self.every_track() {
            let i = self.inside(&t);
            if i.group.as_deref() == Some(name) {
                i.group.clone_from(&of);
            }
            i.sends.retain(|s| s.to != name);
            i.effects.iter_mut().filter(|e| e.listens_to.as_deref() == Some(name)).for_each(|e| e.listens_to = None);
            i.motions.iter_mut().filter(|m| m.follows.as_deref() == Some(name)).for_each(|m| m.follows = None);
            self.let_go(&t, |c| matches!(c, Control::Send(n) if n == name));
        }
    }

    /// Make a call's change here as well, if it's one of these.
    pub(crate) fn follow_routing(&mut self, c: &Call) {
        match c {
            Call::Meter(m) => put_meter(&mut self.meters, *m),
            Call::Group(track, group) => self.inside(track).group.clone_from(group),
            Call::Send(track, to, level, pre) => {
                let (i, new) = (self.inside(track), SendInfo { to: to.clone(), level: *level, pre: *pre });
                match i.sends.iter_mut().find(|s| s.to == *to) {
                    Some(s) => *s = new,
                    None => i.sends.push(new),
                }
            }
            Call::Unsend(track, to) => {
                self.inside(track).sends.retain(|s| s.to != *to);
                self.let_go(track, |c| matches!(c, Control::Send(n) if n == to));
            }
            Call::Automate(track, line) => {
                let at = self.line(track, &line.control);
                let lines = &mut self.inside(track).lines;
                at.into_iter().for_each(|i| drop(lines.remove(i)));
                if !line.points.is_empty() {
                    lines.push(line.clone());
                }
            }
            Call::Motion(track, kind, id) => {
                let new = self.names.motions.iter().find(|m| m.kind == *kind).cloned().unwrap_or_default();
                let i = self.inside(track);
                let n = i.motions.iter().filter(|m| m.kind == *kind).count() + 1;
                let name = format!("{} {n}", new.name);
                i.motions.push(MotionInfo { id: *id, kind: kind.clone(), name, on: true, ..new });
            }
            Call::MotionKnob(id, name, v) => {
                let knob = self.motion(*id).and_then(|(_, m)| m.knobs.iter_mut().find(|k| k.name == *name));
                knob.into_iter().for_each(|k| k.value = *v);
            }
            Call::MotionName(id, name) => self.motion(*id).into_iter().for_each(|(_, m)| m.name.clone_from(name)),
            Call::MotionOn(id, on) => self.motion(*id).into_iter().for_each(|(_, m)| m.on = *on),
            Call::MotionFollows(id, t) => self.motion(*id).into_iter().for_each(|(_, m)| m.follows.clone_from(t)),
            Call::MotionSteps(id, steps) => self.motion(*id).into_iter().for_each(|(_, m)| m.steps.clone_from(steps)),
            Call::MotionShape(id, sum) => self.motion(*id).into_iter().for_each(|(_, m)| m.shape.clone_from(sum)),
            Call::Move(id, control, far) => {
                let Some(moves) = self.motion(*id).map(|(_, m)| m.moves.clone()) else { return };
                let at = moves.iter().position(|(c, _)| self.same(c, control));
                let Some((_, m)) = self.motion(*id) else { return };
                match at {
                    Some(i) if *far == 0.0 => drop(m.moves.remove(i)),
                    Some(i) => m.moves[i].1 = *far,
                    None if *far == 0.0 => {}
                    None => m.moves.push((control.clone(), *far)),
                }
            }
            Call::RemoveMotion(id) => {
                let real = self.real(*id);
                if let Some(track) = self.motion(*id).map(|m| m.0) {
                    self.inside(&track).motions.retain(|m| m.id != real);
                    self.let_go(&track, |c| *c == Control::Motion(real));
                }
            }
            _ => {}
        }
    }

    /// Which of a track's lines is this control's.
    fn line(&mut self, track: &str, control: &Control) -> Option<usize> {
        let all: Vec<Control> = self.inside(track).lines.iter().map(|l| l.control.clone()).collect();
        all.iter().position(|c| self.same(c, control))
    }
}

impl Runtime {
    /// The song's time signatures: the one it begins with, and each change.
    pub fn set_meters(&mut self, meters: Vec<Meter>) {
        self.state.borrow_mut().meters = meters;
    }
}

/// As it was written, and not as near as a smaller number comes to it.
pub(crate) fn plain(v: f32) -> f64 {
    v.to_string().parse().unwrap_or(v as f64)
}

pub(crate) fn control_of(t: &Table) -> mlua::Result<Control> {
    let name = || t.get::<String>("name");
    let of = || t.get::<i64>("of");
    Ok(match t.get::<String>("what")?.as_str() {
        "volume" => Control::Volume,
        "pan" => Control::Pan,
        "send" => Control::Send(name()?),
        "effect" => Control::Effect(of()?, name()?),
        "motion" => Control::Motion(of()?),
        _ => Control::Sound(name()?),
    })
}

fn control_table(lua: &Lua, c: &Control) -> mlua::Result<Table> {
    let (what, name, of) = match c {
        Control::Volume => ("volume", None, None),
        Control::Pan => ("pan", None, None),
        Control::Send(to) => ("send", Some(to), None),
        Control::Sound(id) => ("sound", Some(id), None),
        Control::Effect(id, knob) => ("effect", Some(knob), Some(*id)),
        Control::Motion(id) => ("motion", None, Some(*id)),
    };
    let t = lua.create_table()?;
    t.set("what", what)?;
    t.set("name", name.cloned())?;
    t.set("of", of)?;
    Ok(t)
}

/// A line's points from a script, as the prelude's made them ready.
pub(crate) fn points_of(v: &Value) -> Vec<Point> {
    let Value::Table(t) = v else { return vec![] };
    let point = |t: Table| Point {
        beat: t.get("beat").unwrap_or(0.0),
        value: t.get("value").unwrap_or(0.0),
        bend: t.get("bend").unwrap_or(0.0),
    };
    t.clone().sequence_values::<Table>().flatten().map(point).collect()
}

pub(crate) fn bind(lua: &Lua, state: &Rc<RefCell<State>>) -> mlua::Result<()> {
    let g = lua.globals();
    let s = state.clone();
    g.set("__group", lua.create_function(move |_, t: String| Ok(s.borrow_mut().inside(&t).group.clone()))?)?;
    let s = state.clone();
    g.set(
        "__sends",
        lua.create_function(move |lua, track: String| {
            let mut s = s.borrow_mut();
            let one = |x: &SendInfo| {
                let t = lua.create_table()?;
                t.set("to", x.to.clone())?;
                t.set("level", plain(x.level))?;
                t.set("pre", x.pre)?;
                Ok(t)
            };
            s.inside(&track).sends.iter().map(one).collect::<mlua::Result<Vec<_>>>()
        })?,
    )?;
    let s = state.clone();
    g.set(
        "__lines",
        lua.create_function(move |lua, track: String| {
            let mut s = s.borrow_mut();
            s.inside(&track).lines.iter().map(|l| control_table(lua, &l.control)).collect::<mlua::Result<Vec<_>>>()
        })?,
    )?;
    // A control's line: its points, and whether it's followed. Nothing, if it has none.
    let s = state.clone();
    g.set(
        "__line",
        lua.create_function(move |lua, (track, control): (String, Table)| {
            let mut s = s.borrow_mut();
            let Some(i) = s.line(&track, &control_of(&control)?) else { return Ok(None) };
            let line = &s.inside(&track).lines[i];
            let all = lua.create_table()?;
            for p in &line.points {
                let t = lua.create_table()?;
                t.set("beat", p.beat)?;
                t.set("value", plain(p.value))?;
                if p.bend != 0.0 {
                    t.set("bend", plain(p.bend))?;
                }
                all.push(t)?;
            }
            all.set("on", line.on)?;
            Ok(Some(all))
        })?,
    )?;
    let s = state.clone();
    g.set(
        "__motion_kinds",
        lua.create_function(move |_, ()| {
            Ok(s.borrow().names.motions.iter().map(|m| m.kind.clone()).collect::<Vec<_>>())
        })?,
    )?;
    let s = state.clone();
    g.set(
        "__motions",
        lua.create_function(move |_, track: String| {
            Ok(s.borrow_mut().inside(&track).motions.iter().map(|m| m.id).collect::<Vec<_>>())
        })?,
    )?;
    let s = state.clone();
    g.set(
        "__motion",
        lua.create_function(move |lua, id: i64| {
            let mut s = s.borrow_mut();
            let Some((track, m)) = s.motion(id) else { return Ok(None) };
            let t = lua.create_table()?;
            t.set("track", track)?;
            t.set("kind", m.kind.clone())?;
            t.set("name", m.name.clone())?;
            t.set("on", m.on)?;
            t.set("follows", m.follows.clone())?;
            t.set("steps", m.steps.iter().map(|v| plain(*v)).collect::<Vec<_>>())?;
            t.set("shape", m.shape.clone())?;
            t.set("knobs", m.knobs.iter().map(|k| k.name.clone()).collect::<Vec<_>>())?;
            let moves = lua.create_table()?;
            for (c, far) in &m.moves {
                let one = control_table(lua, c)?;
                one.set("far", plain(*far))?;
                moves.push(one)?;
            }
            t.set("moves", moves)?;
            Ok(Some(t))
        })?,
    )?;
    let s = state.clone();
    g.set(
        "__motion_knob",
        lua.create_function(move |lua, (id, name): (i64, String)| {
            let mut s = s.borrow_mut();
            let knob = s.motion(id).and_then(|(_, m)| m.knobs.iter().find(|k| k.name == name));
            knob.map(|k| crate::inside::knob_table(lua, k)).transpose()
        })?,
    )?;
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
            s.borrow().meters.iter().map(one).collect::<mlua::Result<Vec<_>>>()
        })?,
    )?;
    Ok(())
}
