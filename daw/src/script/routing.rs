// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! A script's groups, sends, lines of automation, motion and time signatures: told to it, made into changes of the
//! set, and written as Wish.

use serde_json::{Value, json};
use wish::{Call, Control, Inside, Knob, Line, Meter, MotionInfo, SendInfo};

use super::{Made, num, quoted, written_points};
use crate::model::{Kind, Lane, MeterChange, Modulator, Point, Route, Send, Set, Source, Target, Track, Wave};
use crate::params::ParamSpec;

/// The kinds of motion, as scripts call them.
const KINDS: [&str; 6] = ["lfo", "envelope", "follower", "steps", "shape", "knob"];

fn kind_of(s: &Source) -> &'static str {
    match s {
        Source::Lfo { .. } => "lfo",
        Source::Envelope { .. } => "envelope",
        Source::Follower { .. } => "follower",
        Source::Steps { .. } => "steps",
        Source::Wish { .. } => "shape",
        Source::Knob { .. } => "knob",
    }
}

fn new_motion(kind: &str, id: u64) -> Option<Modulator> {
    Some(match kind {
        "lfo" => Modulator::lfo(id),
        "envelope" => Modulator::envelope(id),
        "follower" => Modulator::follower(id),
        "steps" => Modulator::steps(id),
        "shape" => Modulator::wish(id),
        "knob" => Modulator::knob(id),
        _ => return None,
    })
}

/// A modulator's settings that are numbers: what each is called, and how far it goes. The same as its page has.
fn settings(s: &mut Source) -> Vec<(&'static str, f32, f32, &mut f32)> {
    const LEAST: f32 = 0.001;
    match s {
        Source::Lfo { beats, phase, .. } => vec![("beats", 0.0625, 64.0, beats), ("phase", 0.0, 1.0, phase)],
        Source::Steps { beats, .. } | Source::Wish { beats, .. } => vec![("beats", 0.0625, 64.0, beats)],
        Source::Envelope { attack, decay, sustain, release } => vec![
            ("attack", LEAST, 10.0, attack),
            ("decay", LEAST, 10.0, decay),
            ("sustain", 0.0, 1.0, sustain),
            ("release", LEAST, 10.0, release),
        ],
        Source::Follower { attack, release, gain, .. } => {
            vec![("attack", LEAST, 10.0, attack), ("release", LEAST, 10.0, release), ("gain", -24.0, 24.0, gain)]
        }
        Source::Knob { value } => vec![("value", 0.0, 1.0, value)],
    }
}

fn motion_info(set: &Set, t: &Track, m: &Modulator) -> MotionInfo {
    let mut source = m.source.clone();
    let knob = |(name, min, max, v): (&str, f32, f32, &mut f32)| Knob {
        name: name.into(),
        min,
        max,
        value: *v,
        ..Knob::default()
    };
    let mut knobs: Vec<Knob> = settings(&mut source).into_iter().map(knob).collect();
    if let Source::Lfo { wave, .. } = &m.source {
        let value = Wave::ALL.iter().position(|w| w == wave).unwrap_or(0) as f32;
        let choices: Vec<String> = Wave::ALL.iter().map(|w| w.name().into()).collect();
        knobs.push(Knob { name: "wave".into(), max: choices.len() as f32 - 1.0, choices, value, ..Knob::default() });
    }
    MotionInfo {
        id: m.id as i64,
        kind: kind_of(&m.source).into(),
        name: m.name.clone(),
        on: m.on,
        knobs,
        follows: match m.source {
            Source::Follower { track: Some(f), .. } => set.track(f).map(|f| f.name.clone()),
            _ => None,
        },
        steps: if let Source::Steps { values, .. } = &m.source { values.clone() } else { vec![] },
        shape: if let Source::Wish { text, .. } = &m.source { text.clone() } else { String::new() },
        moves: m.routes.iter().filter_map(|r| Some((control_of(set, t, &r.target)?, r.depth))).collect(),
    }
}

/// Each kind of motion, as it's added.
pub(super) fn kinds() -> Vec<MotionInfo> {
    let (set, new) = (Set::default(), |k: &&str| new_motion(k, 0));
    KINDS.iter().filter_map(new).map(|m| motion_info(&set, &set.master, &m)).collect()
}

/// What something that's moved is to a script: nothing, if it isn't there any more.
fn control_of(set: &Set, t: &Track, target: &Target) -> Option<Control> {
    Some(match target {
        Target::Volume => Control::Volume,
        Target::Pan => Control::Pan,
        Target::Send { to } => Control::Send(set.track(*to)?.name.clone()),
        Target::Instrument { id } => Control::Sound(id.clone()),
        Target::Device { device, param } => {
            let kind = &t.devices.iter().find(|d| d.id == *device)?.kind;
            Control::Effect(*device as i64, crate::devices::spec(kind)?.knob_names().get(*param)?.clone()?)
        }
        Target::Knob { knob } => Control::Motion(t.mods.iter().find(|m| m.id == *knob)?.id as i64),
    })
}

/// And what a script's is here.
fn target_of(set: &Set, t: &Track, c: &Control, real: impl Fn(i64) -> u64) -> Option<Target> {
    Some(match c {
        Control::Volume => Target::Volume,
        Control::Pan => Target::Pan,
        Control::Send(to) => {
            let to = t.sends.iter().map(|s| s.to).find(|s| set.track(*s).is_some_and(|r| r.name == *to))?;
            Target::Send { to }
        }
        Control::Sound(id) => {
            (t.kind == Kind::Instrument).then(|| crate::params::index_of(&t.instrument, id)).flatten()?;
            Target::Instrument { id: id.clone() }
        }
        Control::Effect(id, knob) => {
            let d = t.devices.iter().find(|d| d.id == real(*id))?;
            let names = crate::devices::spec(&d.kind)?.knob_names();
            Target::Device { device: d.id, param: names.iter().position(|n| n.as_ref() == Some(knob))? }
        }
        Control::Motion(id) => {
            let m = t.mods.iter().find(|m| m.id == real(*id))?;
            m.turned()?;
            Target::Knob { knob: m.id }
        }
    })
}

/// The knob of an effect that something is, if it is one: it's said in the knob's own units.
fn knob_of<'a>(t: &Track, target: &Target) -> Option<&'a ParamSpec> {
    let Target::Device { device, param } = target else { return None };
    crate::devices::spec(&t.devices.iter().find(|d| d.id == *device)?.kind)?.params.get(*param)
}

/// What a script sees of all this in a track. (Its effects and clips are for whoever asks to put in.)
pub(super) fn inside(set: &Set, t: &Track) -> Inside {
    let send = |s: &Send| Some(SendInfo { to: set.track(s.to)?.name.clone(), level: s.level, pre: s.pre });
    let line = |l: &Lane| {
        let knob = knob_of(t, &l.target);
        let point =
            |p: &Point| wish::Point { beat: p.beat, value: knob.map_or(p.value, |k| k.said(p.value)), bend: p.bend };
        let control = control_of(set, t, &l.target)?;
        (!l.points.is_empty()).then(|| Line { control, points: l.points.iter().map(point).collect(), on: l.on })
    };
    Inside {
        group: t.output.and_then(|g| set.track(g)).map(|g| g.name.clone()),
        sends: t.sends.iter().filter_map(send).collect(),
        lines: t.automation.iter().filter_map(line).collect(),
        motions: t.mods.iter().map(|m| motion_info(set, t, m)).collect(),
        ..Inside::default()
    }
}

/// The song's time signatures as scripts have them: the one it begins with is always there.
pub(crate) fn meters(set: &Set) -> Vec<Meter> {
    let (num, den) = crate::time::meter_at_bar(set, 0);
    let mut all = vec![Meter { bar: 1, num, den }];
    let mut later: Vec<&MeterChange> = set.meters.iter().filter(|m| m.bar > 0).collect();
    later.sort_by_key(|m| m.bar);
    all.extend(later.iter().map(|m| Meter { bar: m.bar + 1, num: m.num, den: m.den }));
    all
}

fn set_meter(set: &mut Set, new: Meter) {
    let mut all = meters(set);
    wish::put_meter(&mut all, new);
    let first = all[0];
    // Those the song's own number of beats can say are said by that, as the Song page does.
    let plain = first.den == 4 && first.num <= 16;
    if plain {
        set.beats_per_bar = first.num;
    }
    let rest = all.iter().skip(plain as usize);
    set.meters = rest.map(|m| MeterChange { bar: m.bar - 1, num: m.num, den: m.den }).collect();
}

/// Do one of these calls. What couldn't be done is the error.
pub(super) fn apply(set: &mut Set, c: &Call, made: &mut Made) -> Result<(), String> {
    let named = |set: &Set, n: &str| set.all_tracks().find(|t| t.name == n).map(|t| t.id);
    let track = |set: &Set, n: &str| named(set, n).ok_or_else(|| format!("There's no track called {n}"));
    let real = |id: i64| super::real(id, made);
    match c {
        Call::Meter(m) => set_meter(set, *m),
        Call::Group(n, to) => {
            let id = track(set, n)?;
            let to = to.as_ref().map(|g| track(set, g)).transpose()?;
            if set.track(id).is_some_and(|t| t.output == to) {
                return Ok(());
            }
            if let Some(of) = set.source(id) {
                return Err(format!("{n} is a layer of {}, so it's in whatever group that is", of.name));
            }
            let fits = id != set.master.id && to.is_none_or(|g| set.track(g).is_some_and(|g| g.kind == Kind::Group));
            if !fits || !crate::edit::put_in_group(set, id, to) {
                return Err(format!("{n} can't be in that group"));
            }
        }
        Call::Send(n, to, level, pre) => {
            let (id, returned) = (track(set, n)?, track(set, to)?);
            let takes = set.track(returned).is_some_and(|t| t.kind == Kind::Return);
            let Some(t) = set.track_mut(id).filter(|t| takes && !matches!(t.kind, Kind::Return | Kind::Master)) else {
                return Err(format!("{n} can't send to {to}"));
            };
            let new = Send { to: returned, level: level.clamp(-60.0, 6.0), pre: *pre };
            match t.sends.iter().position(|s| s.to == returned) {
                Some(i) => t.sends[i] = new,
                None if t.sends.len() >= crate::plan::MAX_SENDS => {
                    return Err(format!("{n} sends to as many shared effects as a track can ({})", t.sends.len()));
                }
                None => t.sends.push(new),
            }
        }
        Call::Unsend(n, to) => {
            let (id, to) = (track(set, n)?, track(set, to)?);
            if let Some(t) = set.track_mut(id) {
                t.sends.retain(|s| s.to != to);
                let_go(t, |g| *g == Target::Send { to });
            }
        }
        Call::Automate(n, line) => {
            let id = track(set, n)?;
            let t = set.track(id).ok_or("That track isn't there")?;
            let target = target_of(set, t, &line.control, real).ok_or_else(|| missing(n, &line.control))?;
            let (_, range, _) = crate::plan::range_of(t, &target).ok_or_else(|| missing(n, &line.control))?;
            let knob = knob_of(t, &target);
            let value = |v: f32| knob.map_or(v.clamp(range.min, range.max), |k| k.meant(v));
            let point = |p: &wish::Point| Point { beat: p.beat.max(0.0), value: value(p.value), bend: p.bend };
            let mut lane = Lane { points: line.points.iter().map(point).collect(), on: line.on, target };
            lane.sort();
            if let Some(t) = set.track_mut(id) {
                t.automation.retain(|l| l.target != lane.target);
                if !lane.points.is_empty() {
                    t.automation.push(lane);
                }
            }
        }
        Call::Motion(n, kind, here) => {
            let (id, new) = (track(set, n)?, set.new_id());
            let mut m = new_motion(kind, new).ok_or_else(|| format!("There's no motion called {kind}"))?;
            work_out(&mut m.source)?;
            let t = set.track_mut(id).ok_or("That track isn't there")?;
            if t.mods.len() >= crate::audio::MAX_MODS {
                return Err(format!("{n} has all the motion a track can ({})", t.mods.len()));
            }
            let alike = t.mods.iter().filter(|x| kind_of(&x.source) == kind).count();
            m.name = format!("{} {}", m.name, alike + 1);
            t.mods.push(m);
            made.insert(*here, new);
        }
        Call::MotionKnob(id, ..)
        | Call::MotionName(id, _)
        | Call::MotionOn(id, _)
        | Call::MotionFollows(id, _)
        | Call::MotionSteps(id, _)
        | Call::MotionShape(id, _)
        | Call::Move(id, ..)
        | Call::RemoveMotion(id) => {
            let id = real(*id);
            let gone = "Some motion that was to be changed isn't in the song any more";
            let on = set.all_tracks().find(|t| t.mods.iter().any(|m| m.id == id)).map(|t| t.id).ok_or(gone)?;
            if let Call::RemoveMotion(_) = c {
                let t = set.track_mut(on).ok_or(gone)?;
                t.mods.retain(|m| m.id != id);
                let_go(t, |g| *g == Target::Knob { knob: id });
                return Ok(());
            }
            let follows = match c {
                Call::MotionFollows(_, Some(n)) => Some(track(set, n)?).filter(|f| *f != on),
                _ => None,
            };
            let target = match c {
                Call::Move(_, control, _) => {
                    let t = set.track(on).ok_or(gone)?;
                    let target = target_of(set, t, control, real).filter(|g| !matches!(g, Target::Knob { .. }));
                    Some(target.ok_or_else(|| missing(&t.name, control))?)
                }
                _ => None,
            };
            let m = set.track_mut(on).and_then(|t| t.mods.iter_mut().find(|m| m.id == id)).ok_or(gone)?;
            change(m, c, follows, target)?;
        }
        _ => {}
    }
    Ok(())
}

fn change(m: &mut Modulator, c: &Call, follows: Option<u64>, target: Option<Target>) -> Result<(), String> {
    match (c, &mut m.source) {
        (Call::MotionKnob(_, name, v), Source::Lfo { wave, .. }) if name == "wave" => {
            *wave = Wave::ALL.get(*v as usize).copied().unwrap_or_default();
        }
        (Call::MotionKnob(_, name, v), source) => {
            let knob = settings(source).into_iter().find(|k| k.0 == name);
            let (_, min, max, now) = knob.ok_or_else(|| format!("{} has no {name}", m.name))?;
            *now = v.clamp(min, max);
        }
        (Call::MotionName(_, name), _) => m.name.clone_from(name),
        (Call::MotionOn(_, on), _) => m.on = *on,
        (Call::MotionFollows(..), Source::Follower { track, .. }) => *track = follows,
        (Call::MotionSteps(_, steps), Source::Steps { values, .. }) => values.clone_from(steps),
        (Call::MotionShape(_, sum), Source::Wish { text, .. }) => {
            text.clone_from(sum);
            work_out(&mut m.source)?;
        }
        (Call::Move(_, _, far), _) => {
            let Some(target) = target else { return Ok(()) };
            match m.routes.iter().position(|r| r.target == target) {
                Some(i) if *far == 0.0 => drop(m.routes.remove(i)),
                Some(i) => m.routes[i].depth = far.clamp(-1.0, 1.0),
                None if *far == 0.0 => {}
                None => m.routes.push(Route { target, depth: far.clamp(-1.0, 1.0) }),
            }
        }
        _ => return Err(format!("{} isn't of a kind that has that", m.name)),
    }
    Ok(())
}

/// A shape's sum, worked out all the way round.
fn work_out(s: &mut Source) -> Result<(), String> {
    if let Source::Wish { text, table, .. } = s {
        *table = wish::Runtime::new().table(text, 256).map_err(|t| t.to_string())?;
    }
    Ok(())
}

/// What moved these has nothing to move any more.
fn let_go(t: &mut Track, gone: impl Fn(&Target) -> bool) {
    t.automation.retain(|l| !gone(&l.target));
    t.mods.iter_mut().for_each(|m| m.routes.retain(|r| !gone(&r.target)));
}

fn missing(track: &str, c: &Control) -> String {
    match c {
        Control::Send(to) => format!("{track} doesn't send to {to}"),
        Control::Sound(id) => format!("{track}'s sound has no control called {id}"),
        Control::Effect(_, knob) => format!("{track} has no effect with that {knob}"),
        Control::Motion(_) => format!("{track} has no such knob"),
        _ => format!("{track} doesn't have that"),
    }
}

// ---- told to agents ----------------------------------------------------------------------------

/// A control by the name a script has for it, with its effect's or its motion's.
pub(crate) fn name_of(set: &Set, t: &Track, target: &Target) -> String {
    match control_of(set, t, target) {
        Some(Control::Volume) => "volume".into(),
        Some(Control::Pan) => "pan".into(),
        Some(Control::Send(to)) => format!("send to {to}"),
        Some(Control::Sound(id)) => id,
        Some(Control::Effect(id, knob)) => {
            let d = t.devices.iter().find(|d| d.id as i64 == id);
            let spec = d.and_then(|d| crate::devices::spec(&d.kind));
            format!("{} {knob}", spec.map_or("effect", |s| s.name))
        }
        Some(Control::Motion(id)) => {
            t.mods.iter().find(|m| m.id as i64 == id).map_or("knob".into(), |m| m.name.clone())
        }
        None => "something that's gone".into(),
    }
}

/// What a track has of all this, leaving out what it hasn't.
pub(crate) fn told(set: &Set, t: &Track) -> Vec<(&'static str, Value)> {
    let all = inside(set, t);
    let mut out = vec![];
    if let Some(g) = &all.group {
        out.push(("group", json!(g)));
    }
    let sends = all.sends.iter().map(|s| json!({"to": s.to, "level": short(s.level), "pre": s.pre}));
    let lines = t.automation.iter().filter(|l| !l.points.is_empty()).map(|l| {
        let (from, to) = (l.points[0].beat, l.points[l.points.len() - 1].beat);
        json!({"control": name_of(set, t, &l.target), "points": l.points.len(), "from": from, "to": to, "on": l.on})
    });
    let motion = t.mods.iter().map(|m| {
        let one = |r: &Route| json!({"control": name_of(set, t, &r.target), "depth": short(r.depth)});
        let moves: Vec<Value> = m.routes.iter().map(one).collect();
        json!({"name": m.name, "kind": kind_of(&m.source), "on": m.on, "moves": moves})
    });
    for (what, all) in
        [("sends", sends.collect::<Vec<_>>()), ("automation", lines.collect()), ("motion", motion.collect())]
    {
        if !all.is_empty() {
            out.push((what, all.into()));
        }
    }
    out
}

pub(crate) fn meters_told(set: &Set) -> Value {
    meters(set).iter().map(|m| json!({"bar": m.bar, "signature": format!("{}/{}", m.num, m.den)})).collect()
}

fn short(v: f32) -> f64 {
    (v as f64 * 1000.0).round() / 1000.0
}

/// What's different in a track's group, sends, lines and motion, a line for each thing.
pub(crate) fn between(was: &Track, is: &Track, before: &Set, now: &Set) -> Vec<String> {
    let mut all = vec![];
    let (a, b) = (inside(before, was), inside(now, is));
    if was.output != is.output {
        all.push(match (&b.group, &a.group) {
            (Some(g), _) => format!("in the group {g}"),
            (None, g) => format!("not in {} any more", g.as_deref().unwrap_or("a group")),
        });
    }
    for s in &is.sends {
        let name = now.track(s.to).map_or("?", |t| t.name.as_str());
        let pre = if s.pre { ", whatever its own volume" } else { "" };
        match was.sends.iter().find(|x| x.to == s.to) {
            None => all.push(format!("sends {} dB to {name}{pre}", num(s.level as f64))),
            Some(x) if x != s => {
                all.push(format!("sends {} dB to {name}{pre}, from {} dB", num(s.level as f64), num(x.level as f64)));
            }
            Some(_) => {}
        }
    }
    for s in was.sends.iter().filter(|s| is.sends.iter().all(|x| x.to != s.to)) {
        all.push(format!("sends nothing to {} any more", before.track(s.to).map_or("?", |t| t.name.as_str())));
    }
    let drawn = |t: &Track| t.automation.iter().filter(|l| !l.points.is_empty()).cloned().collect::<Vec<Lane>>();
    let (lines, had) = (drawn(is), drawn(was));
    for l in &lines {
        let name = name_of(now, is, &l.target);
        let n = l.points.len();
        let points = if n == 1 { "1 point".to_string() } else { format!("{n} points") };
        let off = if l.on { "" } else { ", switched off" };
        match had.iter().find(|x| x.target == l.target) {
            None => all.push(format!("{name} follows a line of {points}{off}")),
            Some(x) if x != l => all.push(format!("the line {name} follows changed ({points} now{off})")),
            Some(_) => {}
        }
    }
    for l in had.iter().filter(|l| lines.iter().all(|x| x.target != l.target)) {
        all.push(format!("{} doesn't follow a line any more", name_of(before, was, &l.target)));
    }
    for m in &is.mods {
        let moves: Vec<String> = m.routes.iter().map(|r| name_of(now, is, &r.target)).collect();
        let moves = if moves.is_empty() { "nothing yet".into() } else { moves.join(", ") };
        match was.mods.iter().find(|x| x.id == m.id) {
            None => all.push(format!("added motion, {} ({}), that moves {moves}", m.name, kind_of(&m.source))),
            Some(x) if x != m => {
                let off = if m.on { "" } else { ", and is switched off" };
                all.push(format!("the motion {} changed: it moves {moves}{off}", m.name));
            }
            Some(_) => {}
        }
    }
    for m in was.mods.iter().filter(|m| is.mods.iter().all(|x| x.id != m.id)) {
        all.push(format!("removed the motion {}", m.name));
    }
    all
}

// ---- written as Wish ---------------------------------------------------------------------------

/// The song's time signatures, if it's not in 4/4 all through.
pub(super) fn meters_written(set: &Set) -> String {
    let all = meters(set);
    let plain = |m: &&Meter| !(m.bar == 1 && (m.num, m.den) == (4, 4));
    let one = |m: &Meter| match m.bar {
        1 => format!("host.time_signature(\"{}/{}\")\n", m.num, m.den),
        bar => format!("host.time_signature(\"{}/{}\", {bar})\n", m.num, m.den),
    };
    all.iter().filter(plain).map(one).collect()
}

/// What a track sends, draws and moves, once every track's there. `track` is how it's written, and `motion` a name
/// for its motion that no track has.
pub(super) fn written(set: &Set, t: &Track, track: &str, motion: &str) -> String {
    let all = inside(set, t);
    let mut out = String::new();
    for s in &all.sends {
        let pre = if s.pre { ", {pre = true}" } else { "" };
        out += &format!("{track}:send({}, {}{pre})\n", quoted(&s.to), num(s.level as f64));
    }
    // An effect by its place in the row, and its knob or the track's own control by name.
    let of = |c: &Control| match c {
        Control::Volume => (None, "volume".to_string()),
        Control::Pan => (None, "pan".into()),
        Control::Send(to) => (None, format!("send to {to}")),
        Control::Sound(id) => (None, id.clone()),
        Control::Effect(id, knob) => {
            let i = t.devices.iter().position(|d| d.id as i64 == *id).unwrap_or(0);
            (Some(format!("{track}:devices()[{}]", i + 1)), knob.clone())
        }
        Control::Motion(_) => (None, String::new()),
    };
    for l in all.lines.iter().filter(|l| !matches!(l.control, Control::Motion(_))) {
        let (effect, name) = of(&l.control);
        let on = effect.as_deref().unwrap_or(track);
        let knob = target_of(set, t, &l.control, |id| id as u64).and_then(|g| knob_of(t, &g));
        let points = written_points(l, knob.map_or(&[], |k| &k.choices));
        out += &format!("{on}:automate({}, {points})\n", quoted(&name));
    }
    for (i, (m, new)) in all.motions.iter().zip(&t.mods).enumerate() {
        // What it'd be, just added.
        let was = new_motion(&m.kind, 0).map(|n| motion_info(set, t, &n)).unwrap_or_default();
        out += &format!("{motion} = {track}:motion({})\n", quoted(&m.kind));
        let mut line = |name: &str, v: String| out += &format!("{motion}.{name} = {v}\n");
        let alike = all.motions[..i].iter().filter(|x| x.kind == m.kind).count();
        if m.name != format!("{} {}", was.name, alike + 1) {
            line("name", quoted(&m.name));
        }
        for (k, w) in m.knobs.iter().zip(&was.knobs).filter(|(k, w)| k.value != w.value) {
            line(&w.name, k.choices.get(k.value as usize).map_or(k.value.to_string(), |c| quoted(c)));
        }
        if let Some(f) = &m.follows {
            line("follows", quoted(f));
        }
        if m.steps != was.steps {
            line("steps", format!("{{{}}}", m.steps.iter().map(f32::to_string).collect::<Vec<_>>().join(", ")));
        }
        if m.shape != was.shape {
            line("shape", quoted(&m.shape));
        }
        if !m.on {
            line("on", "false".into());
        }
        for (c, far) in &m.moves {
            let (effect, name) = of(c);
            let what = effect.map_or(String::new(), |e| e + ", ") + &quoted(&name);
            out += &format!("{motion}:move({what}, {far})\n");
        }
        if let Some(l) = all.lines.iter().find(|l| l.control == Control::Motion(new.id as i64)) {
            out += &format!("{motion}:automate({})\n", written_points(l, &[]));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::{bake, describe};
    use super::*;

    fn run(s: &mut Set, src: &str) {
        let log = bake(s, src, 0.0, 0.0).unwrap_or_else(|t| panic!("{t}\n{src}"));
        assert!(log.is_empty(), "{log:?}\n{src}");
    }

    fn by_name<'a>(s: &'a Set, name: &str) -> &'a Track {
        s.all_tracks().find(|t| t.name == name).unwrap_or_else(|| panic!("there's no {name}"))
    }

    /// Some of everything there is here, one of them switched off, and names with quotes in them.
    const SOME_OF_ALL: &str = r#"
        host.time_signature("7/8") host.time_signature("3/4", 3) host.time_signature("4/4", 9)
        local bass, drums, master = host.track("Bass"), host.track("Drums"), host.track("Master")
        local room = host.add('The "Room"', "Return")
        local verb, echo = room:device("reverb"), room:device("delay")
        local all, low = host.add("All", "Group"), host.add("Low", "Group")
        low.group = "All" bass.group = "Low" drums.group = "All"
        bass:send('The "Room"', -12.5) drums:send('The "Room"', -6, {pre = true})
        bass:automate("volume", {{0, -40, 0.5}, {8, -3}}):automate('send to The "Room"', {{0, -60}, {4, 0}})
        bass:automate("f1_cutoff", {on = false, {2, 300}, {4, 4000, -0.25}})
        verb:automate("mix", {{0, 0.1}, {16, 0.9}}) echo:automate("mode", {{0, "Ping-pong"}, {8, "Mono"}})
        master:automate("volume", {{0, 0}, {32, -12}})
        bass:motion("lfo", {beats = 0.5, wave = "square", phase = 0.25, name = "Wobble"}):move("f1_cutoff", 0.3)
        bass:motion("lfo"):move("pan", -1).on = false
        drums:motion("envelope", {attack = 0.01, decay = 0.5, sustain = 0, release = 0.3}):move("volume", -0.2)
        room:motion("follower", {follows = "Drums", gain = -6}):move(verb, "mix", -0.5)
        low:motion("steps", {steps = {1, 0, -0.5}, beats = 1}):move("pan", 0.5)
        low:motion("shape", {shape = "math.sin(x * 2 * math.pi) * 0.5"}):move("volume", 0.1)
        all:motion("knob", {value = 0.75, name = "Big"}):move("volume", -0.5):automate({{0, 0}, {16, 1, 0.2}})
    "#;

    /// What's done is what was asked for, in the units it was asked in.
    #[test]
    fn its_all_put_in() {
        let mut s = Set::demo();
        run(&mut s, SOME_OF_ALL);
        assert_eq!((crate::time::meter_at_bar(&s, 0), crate::time::meter_at_bar(&s, 5)), ((7, 8), (3, 4)));
        assert_eq!(crate::time::meter_at_bar(&s, 8), (4, 4));
        let (bass, room, low) = (by_name(&s, "Bass"), by_name(&s, "The \"Room\""), by_name(&s, "Low"));
        assert!(bass.output == Some(low.id) && low.output == Some(by_name(&s, "All").id));
        assert_eq!(bass.sends, [Send { to: room.id, level: -12.5, pre: false }]);
        let mix = knob_of(room, &room.automation[0].target).unwrap();
        assert!((mix.said(room.automation[0].points[1].value) - 0.9).abs() < 1e-4);
        assert_eq!(bass.automation.iter().filter(|l| l.on).count(), 2);
        assert_eq!(
            bass.mods.iter().map(|m| (m.name.as_str(), m.on)).collect::<Vec<_>>(),
            [("Wobble", true), ("Motion 2", false)]
        );
        let Source::Wish { table, .. } = &low.mods[1].source else { panic!() };
        assert!(table.iter().any(|v| *v > 0.4) && table.iter().any(|v| *v < -0.4));
    }

    /// What the Code view writes makes the same song again.
    #[test]
    fn its_written_as_it_is() {
        let mut s = Set::demo();
        run(&mut s, SOME_OF_ALL);
        let written = |s: &Set| describe(s).into_iter().map(|(_, b)| b + "\n").collect::<String>();
        let src = written(&s);
        assert!(!src.contains("This isn't all"), "{src}");
        assert!(src.contains("{{0, \"Ping-pong\"}, {8, \"Mono\"}}"), "{src}");
        let mut back = Set { name: s.name.clone(), ..Set::default() };
        run(&mut back, &src);
        assert_eq!(meters(&back), meters(&s));
        for t in s.all_tracks() {
            let (mut a, mut b) = (inside(&s, t), inside(&back, by_name(&back, &t.name)));
            assert_eq!((&a.group, &a.sends, a.lines.len()), (&b.group, &b.sends, b.lines.len()), "{}\n{src}", t.name);
            // The ids aren't the same, which is all that's different: by their places, they are.
            for (x, y) in a.lines.iter_mut().zip(&mut b.lines) {
                assert_eq!((x.on, x.points.len()), (y.on, y.points.len()));
                for (p, q) in x.points.iter().zip(&y.points) {
                    assert!(p.beat == q.beat && p.bend == q.bend && (p.value - q.value).abs() < 1e-2, "{p:?} {q:?}");
                }
            }
            for (x, y) in a.motions.iter_mut().zip(&mut b.motions) {
                (x.id, y.id) = (0, 0);
                let far = |m: &MotionInfo| m.moves.iter().map(|(_, d)| *d).collect::<Vec<_>>();
                assert_eq!(far(x), far(y));
                (x.moves, y.moves) = (vec![], vec![]);
            }
            assert_eq!(a.motions, b.motions, "{src}");
        }
        assert_eq!(written(&back), src);
    }

    /// How loud each half of a song is.
    fn halves(s: &Set) -> (f32, f32) {
        let pool = crate::pool::Pool { rate: 48000.0, ..Default::default() };
        let out = crate::audio::bounce(s, &pool, 48000.0, 0.0);
        let loud = |x: &[f32]| (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt();
        (loud(&out[..out.len() / 2]), loud(&out[out.len() / 2..]))
    }

    /// One held note for two bars, and whatever else a script asks for.
    fn held(src: &str) -> (f32, f32) {
        let mut s = Set::default();
        run(&mut s, &format!("local a = host.add('A', 'Organ · Organ') a:clip(0, 8, 'c3')\n{src}"));
        halves(&s)
    }

    #[test]
    fn its_heard() {
        let (a, b) = held("");
        assert!(a > 0.01 && (a / b - 1.0).abs() < 0.3, "{a} {b}");
        for src in [
            "a:automate('volume', {{0, -60}, {3.9, -60}, {4, 0}})",
            "host.add('G', 'Group'):automate('volume', {{0, -60}, {3.9, -60}, {4, 0}}) a.group = 'G'",
            "a:motion('knob'):move('volume', -1):automate({{0, 1}, {3.9, 1}, {4, 0}})",
            "a:motion('steps', {steps = {-1, 0}, beats = 4}):move('volume', 1)",
            "a.volume = -60 host.add('R', 'Return') a:send('R', 0, {pre = true})
             a:automate('send to R', {{0, -60}, {3.9, -60}, {4, 0}})",
        ] {
            let (a, b) = held(src);
            assert!(b > 0.01 && a < b / 4.0, "{a} {b}: {src}");
        }
    }

    /// What's taken out leaves nothing behind it.
    #[test]
    fn whats_let_go_is_gone() {
        let mut s = Set::demo();
        let was = s.clone();
        run(
            &mut s,
            r#"local bass = host.track("Bass")
            host.add("Room", "Return")
            bass:send("Room", -6):automate("send to Room", {{0, -6}}):automate("volume", {{0, -6}})
            local m = bass:motion("lfo"):move("send to Room", 1):move("pan", 1)
            local k = bass:motion("knob"):automate({{0, 1}})
            host.time_signature("3/4", 5)"#,
        );
        assert!(by_name(&s, "Bass").automation.len() == 3 && by_name(&s, "Bass").mods[0].routes.len() == 2);
        run(
            &mut s,
            r#"local bass = host.track("Bass")
            bass:unsend("Room"):automate("volume", {})
            assert(#bass:motions()[1]:moved() == 1)
            bass:motions()[2]:remove()
            bass:motions()[1]:remove()
            host.track("Room"):remove()
            host.time_signature("4/4", 5)"#,
        );
        assert_eq!((&s.tracks, &s.meters), (&was.tracks, &was.meters));
    }

    /// There's only so much of each that a track can have, and that's said.
    #[test]
    fn too_much_is_said() {
        let mut s = Set::demo();
        let log = bake(&mut s, "for i = 1, 20 do host.track('Bass'):motion('lfo') end", 0.0, 0.0).unwrap();
        assert!(log.len() == 4 && log[0].to_string().contains("all the motion a track can"), "{log:?}");
        let src = "for i = 1, 17 do host.add('R' .. i, 'Return') host.track('Bass'):send('R' .. i, 0) end";
        let log = bake(&mut s, src, 0.0, 0.0).unwrap();
        assert!(log.len() == 1 && log[0].to_string().contains("as many shared effects"), "{log:?}");
    }
}
