// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! How a set plays, worked out on the UI thread so the audio thread only follows it: the order
//! tracks are processed in (sources, then groups from the deepest, then returns, then the
//! master), where each one's sound goes, which are heard under solo, and what each automation
//! lane moves. It also says which tracks can play at the same time (see [`crate::cores`]).

use crate::cores::Graph;
use crate::model::{Kind, MASTER, Set, Source, Target};

/// What an automation lane moves, resolved to indices.
#[derive(Clone, Debug, PartialEq)]
pub enum Moves {
    Volume,
    Pan,
    /// A send, by its index in the track's sends.
    Send(usize),
    /// A device's parameter: the device's index in the chain, the parameter's.
    Device(usize, usize),
    /// An instrument parameter, by its index in the instrument's list.
    Instrument(usize),
    /// A knob of the track's own, by its place among the modulators.
    Knob(usize),
}

/// A control that some of a track's clips move: which, its range, and where it is otherwise.
#[derive(Clone, Debug, PartialEq)]
pub struct Carry {
    pub target: Target,
    pub moves: Moves,
    pub lo: f32,
    pub hi: f32,
    pub base: f32,
    /// The track has a line of its own for it.
    pub lane: bool,
}

/// A control's range, for moving it by a fraction of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Range {
    pub min: f32,
    pub max: f32,
    pub log: bool,
    pub stepped: bool,
}

impl Range {
    pub fn lin(min: f32, max: f32) -> Range {
        Range { min, max, log: false, stepped: false }
    }
    fn of(p: &crate::params::ParamSpec) -> Range {
        Range {
            min: p.min,
            max: p.max,
            log: p.log,
            stepped: p.stepped() && p.max - p.min + 1.5 > p.choices.len() as f32,
        }
    }
    /// How far along the control's way a value is (0 .. 1).
    pub fn place(&self, v: f32) -> f32 {
        if self.max <= self.min {
            return 0.0;
        }
        let v = v.clamp(self.min, self.max);
        if self.log && self.min > 0.0 {
            (v / self.min).ln() / (self.max / self.min).ln()
        } else {
            (v - self.min) / (self.max - self.min)
        }
    }
    /// `v` moved by `by` (a fraction of the range), along the way the control moves.
    pub fn moved(&self, v: f32, by: f32) -> f32 {
        if self.max <= self.min {
            return v;
        }
        let x = (self.place(v) + by).clamp(0.0, 1.0);
        let out = if self.log && self.min > 0.0 {
            self.min * (self.max / self.min).powf(x)
        } else {
            self.min + (self.max - self.min) * x
        };
        if self.stepped { out.round() } else { out }
    }
}

/// One thing a modulator moves.
#[derive(Clone, Debug, PartialEq)]
pub struct ModRoute {
    /// The modulator's index in the track's list.
    pub m: usize,
    pub moves: Moves,
    pub depth: f32,
    pub range: Range,
    /// The control's value when nothing else moves it.
    pub base: f32,
}

/// The sends a track has that are heard.
pub const MAX_SENDS: usize = 16;

#[derive(Clone, Debug)]
pub struct Slot {
    pub id: u64,
    pub kind: Kind,
    /// The slot this one plays into (None: the master's own output).
    pub out: Option<usize>,
    /// Sends: the return's slot, and whether pre-fader.
    pub sends: Vec<(usize, bool)>,
    /// Each device's sidechain source slot, by device index.
    pub keys: Vec<Option<usize>>,
    /// The slot its instrument speaks with (a vocoder's).
    pub voice: Option<usize>,
    /// Automation: lane index and what it moves.
    pub lanes: Vec<(usize, Moves)>,
    /// What its clips move while they play.
    pub carries: Vec<Carry>,
    /// Modulation routes
    pub mods: Vec<ModRoute>,
    /// Heard (mute and solo worked out).
    pub audible: bool,
}

impl Slot {
    /// How many things move a control of its instrument.
    pub fn movers(&self, index: usize) -> usize {
        let lanes = self.lanes.iter().map(|(_, m)| m);
        let all = lanes.chain(self.carries.iter().map(|c| &c.moves)).chain(self.mods.iter().map(|r| &r.moves));
        all.filter(|m| **m == Moves::Instrument(index)).count()
    }
}

/// One thing a bus adds in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pull {
    /// A slot's output
    Out(usize),
    /// A slot's send, by its index in that slot's sends.
    Send(usize, usize),
}

#[derive(Clone, Debug, Default)]
pub struct Plan {
    /// One per track in the set's order, then the master.
    pub slots: Vec<Slot>,
    /// Slot indices in processing order (the master last).
    pub order: Vec<usize>,
    /// What each slot adds up, in the order it does (so a sum never depends on who's first).
    pub pulls: Vec<Vec<Pull>>,
    /// Which slots must play before which: ones that share no sound can go at once.
    pub graph: Graph,
    /// The slots that wait for nothing.
    pub first: Vec<usize>,
}

impl Plan {
    pub fn master(&self) -> usize {
        self.slots.len() - 1
    }
    pub fn slot_of(&self, id: u64) -> Option<usize> {
        self.slots.iter().position(|s| s.id == id)
    }
}

/// A control's range and where it rests, for moving it by a share of the range.
pub fn range_of(t: &crate::model::Track, target: &Target) -> Option<(Moves, Range, f32)> {
    Some(match target {
        Target::Volume => (Moves::Volume, Range::lin(-60.0, 6.0), t.volume),
        Target::Pan => (Moves::Pan, Range::lin(-1.0, 1.0), t.pan),
        Target::Send { to } => {
            let k = t.sends.iter().position(|s| s.to == *to)?;
            (Moves::Send(k), Range::lin(-60.0, 6.0), t.sends[k].level)
        }
        Target::Device { device, param } => {
            let di = t.devices.iter().position(|d| d.id == *device)?;
            let d = &t.devices[di];
            let spec = crate::devices::spec(&d.kind)?.params.get(*param)?;
            (Moves::Device(di, *param), Range::of(spec), d.params.get(*param).copied().unwrap_or(spec.def))
        }
        Target::Instrument { id } => {
            let i = crate::params::index_of(&t.instrument, id)?;
            let spec = crate::params::instrument(&t.instrument).get(i)?;
            (Moves::Instrument(i), Range::of(spec), t.instrument.at(id, spec.def))
        }
        Target::Knob { knob } => {
            let i = t.mods.iter().position(|m| m.id == *knob)?;
            (Moves::Knob(i), Range::lin(0.0, 1.0), t.mods[i].turned()?)
        }
    })
}

pub fn plan(set: &Set) -> Plan {
    let n = set.tracks.len();
    let index =
        |id: u64| -> Option<usize> { if id == MASTER { Some(n) } else { set.tracks.iter().position(|t| t.id == id) } };
    let any_solo = set.tracks.iter().any(|t| t.solo);
    // A track is soloed if it, a group above it, or a track inside it is.
    let soloed = |id: u64| -> bool {
        let t = set.track(id).unwrap();
        if t.solo {
            return true;
        }
        let mut at = t.output;
        let mut d = 0;
        while let Some(g) = at {
            match set.track(g) {
                Some(gt) if gt.solo => return true,
                Some(gt) => at = gt.output,
                None => break,
            }
            d += 1;
            if d > 64 {
                break;
            }
        }
        // A sound is heard with its layers, and a layer with what it's a layer of.
        if set.source(id).is_some_and(|s| s.solo) || set.layers(id).any(|l| l.solo) {
            return true;
        }
        fn inside_soloed(set: &Set, id: u64, d: usize) -> bool {
            d < 64 && set.children(id).any(|c| c.solo || inside_soloed(set, c.id, d + 1))
        }
        inside_soloed(set, id, 0)
    };
    let mut slots: Vec<Slot> = set
        .all_tracks()
        .map(|t| {
            let out = if t.kind == Kind::Master {
                None
            } else {
                match t.output.and_then(index) {
                    Some(g) if g < n && set.tracks[g].kind == Kind::Group && g != index(t.id).unwrap() => Some(g),
                    _ => Some(n),
                }
            };
            let sends = t
                .sends
                .iter()
                .filter_map(|s| {
                    let i = index(s.to)?;
                    (i < n && set.tracks[i].kind == Kind::Return && t.kind != Kind::Return).then_some((i, s.pre))
                })
                .collect();
            let keys = t.devices.iter().map(|d| d.sidechain.and_then(index)).collect();
            let voice = t.instrument.voice().filter(|_| t.kind == Kind::Instrument).and_then(index);
            let moves = |target: &Target| {
                Some(match target {
                    Target::Volume => Moves::Volume,
                    Target::Pan => Moves::Pan,
                    Target::Send { to } => Moves::Send(t.sends.iter().position(|s| s.to == *to)?),
                    Target::Device { device, param } => {
                        Moves::Device(t.devices.iter().position(|d| d.id == *device)?, *param)
                    }
                    Target::Instrument { id } => Moves::Instrument(crate::params::index_of(&t.instrument, id)?),
                    Target::Knob { knob } => Moves::Knob(t.mods.iter().position(|m| m.id == *knob)?),
                })
            };
            let lanes = t
                .automation
                .iter()
                .enumerate()
                .filter(|(_, l)| l.on && !l.points.is_empty())
                .filter_map(|(i, l)| Some((i, moves(&l.target)?)))
                .collect();
            let mut carries: Vec<Carry> = vec![];
            for x in t.clips.iter().chain(t.slots.iter().map(|s| &s.clip)).flat_map(|c| &c.carries) {
                if x.points.is_empty() || carries.iter().any(|c| c.target == x.target) {
                    continue;
                }
                let Some(m) = moves(&x.target) else { continue };
                let (lo, hi, _) = crate::ui::timeline::range(set, t.id, &x.target);
                let base = match &x.target {
                    Target::Instrument { id } => {
                        let i = crate::params::index_of(&t.instrument, id).unwrap_or(0);
                        crate::params::instrument(&t.instrument).get(i).map_or(0.0, |p| t.instrument.at(id, p.def))
                    }
                    _ => 0.0,
                };
                let lane = t.automation.iter().any(|l| l.on && !l.points.is_empty() && l.target == x.target);
                carries.push(Carry { target: x.target.clone(), moves: m, lo, hi, base, lane });
            }
            let mods = t
                .mods
                .iter()
                .enumerate()
                .filter(|(_, m)| m.on)
                .flat_map(|(mi, m)| m.routes.iter().map(move |r| (mi, r)))
                .filter_map(|(mi, r)| {
                    let (moves, range, base) = match &r.target {
                        Target::Volume => (Moves::Volume, Range::lin(-60.0, 6.0), t.volume),
                        Target::Pan => (Moves::Pan, Range::lin(-1.0, 1.0), t.pan),
                        Target::Send { to } => {
                            let k = t.sends.iter().position(|s| s.to == *to)?;
                            (Moves::Send(k), Range::lin(-60.0, 6.0), t.sends[k].level)
                        }
                        Target::Device { device, param } => {
                            let di = t.devices.iter().position(|d| d.id == *device)?;
                            let d = &t.devices[di];
                            let spec = crate::devices::spec(&d.kind)?.params.get(*param)?;
                            (
                                Moves::Device(di, *param),
                                Range::of(spec),
                                d.params.get(*param).copied().unwrap_or(spec.def),
                            )
                        }
                        Target::Instrument { id } => {
                            let i = crate::params::index_of(&t.instrument, id)?;
                            let spec = crate::params::instrument(&t.instrument).get(i)?;
                            (Moves::Instrument(i), Range::of(spec), t.instrument.at(id, spec.def))
                        }
                        // Nothing turns a knob of one's own but a hand, or what's drawn.
                        Target::Knob { .. } => return None,
                    };
                    Some(ModRoute { m: mi, moves, depth: r.depth, range, base })
                })
                .collect();
            let audible = match t.kind {
                Kind::Master | Kind::Return => !t.mute,
                // One that only takes the notes a plugin makes can well be with that one muted.
                _ if set.source(t.id).is_some_and(|s| s.mute) && !t.hears.is_some_and(|h| h.made) => false,
                _ => !t.mute && (!any_solo || soloed(t.id)),
            };
            Slot { id: t.id, kind: t.kind, out, sends, keys, voice, lanes, carries, mods, audible }
        })
        .collect();
    // A group routed into itself or round in a circle plays into the master instead.
    for i in 0..n {
        let mut seen = vec![false; n + 1];
        let mut at = slots[i].out;
        while let Some(g) = at {
            if g == n {
                break;
            }
            if seen[g] || g == i {
                slots[i].out = Some(n);
                break;
            }
            seen[g] = true;
            at = slots[g].out;
        }
    }
    let depth = |i: usize| -> usize {
        let mut d = 0;
        let mut at = slots[i].out;
        while let Some(g) = at {
            if g == n {
                break;
            }
            d += 1;
            at = slots[g].out;
            if d > n {
                break;
            }
        }
        d
    };
    let mut order: Vec<usize> = (0..n).filter(|&i| matches!(slots[i].kind, Kind::Instrument | Kind::Audio)).collect();
    // What comes out of another track, after it: an output of a plugin that's played by another.
    let after = |i: usize| {
        let mut at = &set.tracks[i];
        let mut k = 0;
        while let Some(x) = set.behind(at).and_then(|id| set.track(id))
            && k < 4
        {
            at = x;
            k += 1;
        }
        k
    };
    // And what speaks with another's sound after the rest, to have it as it's made.
    order.sort_by_key(|&i| (after(i), slots[i].voice.is_some()));
    let mut groups: Vec<usize> = (0..n).filter(|&i| slots[i].kind == Kind::Group).collect();
    groups.sort_by_key(|&i| std::cmp::Reverse(depth(i)));
    order.extend(groups);
    order.extend((0..n).filter(|&i| slots[i].kind == Kind::Return));
    order.push(n);
    let pulls = pulls(&slots, &order);
    let graph = graph(set, &slots, &order, &pulls);
    let first = order.iter().copied().filter(|&i| graph.needs[i] == 0).collect();
    Plan { slots, order, pulls, graph, first }
}

/// What each slot adds up. (One that plays into a slot before it in the order isn't heard
/// there: that slot has been and gone.)
fn pulls(slots: &[Slot], order: &[usize]) -> Vec<Vec<Pull>> {
    let mut out: Vec<Vec<Pull>> = vec![vec![]; slots.len()];
    let mut gone = vec![false; slots.len()];
    for &i in order {
        gone[i] = true;
        let sends = || slots[i].sends.iter().enumerate().take(MAX_SENDS);
        for pre in [true, false] {
            for (k, (to, _)) in sends().filter(|(_, s)| s.1 == pre) {
                if !gone[*to] {
                    out[*to].push(Pull::Send(i, k));
                }
            }
        }
        if let Some(o) = slots[i].out
            && !gone[o]
        {
            out[o].push(Pull::Out(i));
        }
    }
    out
}

/// Which slots wait for which: a bus for what plays into it; and wherever one slot listens to
/// another (a sidechain, a vocoder, a follower), whichever is later in the order for the earlier. A
/// listener that comes first hears the other's last block, so the other mustn't start this one
/// until it has.
fn graph(set: &Set, slots: &[Slot], order: &[usize], pulls: &[Vec<Pull>]) -> Graph {
    let n = slots.len();
    let mut place = vec![0; n];
    for (at, &i) in order.iter().enumerate() {
        place[i] = at;
    }
    let mut g = Graph { needs: vec![0; n], feeds: vec![vec![]; n] };
    let mut edge = |a: usize, b: usize| {
        if a == b || a >= n || b >= n {
            return;
        }
        let (a, b) = if place[a] < place[b] { (a, b) } else { (b, a) };
        if !g.feeds[a].contains(&b) {
            g.feeds[a].push(b);
            g.needs[b] += 1;
        }
    };
    for (i, t) in set.all_tracks().enumerate().take(n) {
        for p in &pulls[i] {
            let (Pull::Out(from) | Pull::Send(from, _)) = *p;
            edge(from, i);
        }
        if let Some(k) = set.behind(t).and_then(|id| slots.iter().position(|s| s.id == id)) {
            edge(k, i);
        }
        for k in slots[i].keys.iter().chain([&slots[i].voice]).flatten() {
            edge(i, *k);
        }
        for m in &t.mods {
            if let Source::Follower { track: Some(id), .. } = m.source
                && let Some(k) = slots.iter().position(|s| s.id == id)
            {
                edge(i, k);
            }
        }
    }
    g
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Instrument, Send};

    #[test]
    fn order_and_routing() {
        let mut s = Set::default();
        let g = s.add_track_of("Drums bus", Kind::Group, Instrument::kit());
        let inner = s.add_track_of("Inner bus", Kind::Group, Instrument::kit());
        let kick = s.add_track("Kick", Instrument::kit());
        let r = s.add_track_of("Verb", Kind::Return, Instrument::kit());
        let lead = s.add_track("Lead", Instrument::prism(None));
        s.track_mut(kick).unwrap().output = Some(inner);
        s.track_mut(inner).unwrap().output = Some(g);
        s.track_mut(lead).unwrap().sends.push(Send { to: r, level: -6.0, pre: false });
        let p = plan(&s);
        let names: Vec<&str> =
            p.order.iter().map(|&i| if i == s.tracks.len() { "Master" } else { s.tracks[i].name.as_str() }).collect();
        assert_eq!(names, ["Kick", "Lead", "Inner bus", "Drums bus", "Verb", "Master"]);
        assert_eq!(p.slots[p.slot_of(kick).unwrap()].out, p.slot_of(inner));
        assert_eq!(p.slots[p.slot_of(lead).unwrap()].sends, vec![(p.slot_of(r).unwrap(), false)]);
        // A circle plays into the master.
        s.track_mut(g).unwrap().output = Some(inner);
        let p = plan(&s);
        assert!(
            p.slots[p.slot_of(g).unwrap()].out == Some(p.master())
                || p.slots[p.slot_of(inner).unwrap()].out == Some(p.master())
        );
    }

    #[test]
    fn what_waits_for_what() {
        let mut s = Set::default();
        let bus = s.add_track_of("Bus", Kind::Group, Instrument::kit());
        let verb = s.add_track_of("Verb", Kind::Return, Instrument::kit());
        let a = s.add_track("A", Instrument::kit());
        let b = s.add_track("B", Instrument::kit());
        let c = s.add_track("C", Instrument::kit());
        s.track_mut(a).unwrap().output = Some(bus);
        s.track_mut(b).unwrap().sends.push(Send { to: verb, level: -6.0, pre: true });
        // A ducks under C, which comes after it: C waits, so that A hears its last block whole.
        s.add_device(a, "compressor");
        s.track_mut(a).unwrap().devices[0].sidechain = Some(c);
        let p = plan(&s);
        let at = |id| p.slot_of(id).unwrap();
        let (bus, verb, a, b, c, m) = (at(bus), at(verb), at(a), at(b), at(c), p.master());
        assert_eq!(p.first, [a, b]);
        assert_eq!(p.graph.needs[c], 1);
        assert!(p.graph.feeds[a].contains(&c) && p.graph.feeds[a].contains(&bus));
        assert_eq!(p.pulls[bus], [Pull::Out(a)]);
        assert_eq!(p.pulls[verb], [Pull::Send(b, 0)]);
        assert_eq!(p.pulls[m], [Pull::Out(b), Pull::Out(c), Pull::Out(bus), Pull::Out(verb)]);
        assert_eq!(p.graph.needs[m], 4);
        // Every edge goes forward in the order, so a block always ends.
        let place = |i| p.order.iter().position(|&x| x == i).unwrap();
        for (i, f) in p.graph.feeds.iter().enumerate() {
            assert!(f.iter().all(|&j| place(i) < place(j)));
        }
    }

    #[test]
    fn solo_reaches_up_and_down() {
        let mut s = Set::default();
        let g = s.add_track_of("Bus", Kind::Group, Instrument::kit());
        let a = s.add_track("A", Instrument::kit());
        let b = s.add_track("B", Instrument::kit());
        let r = s.add_track_of("Verb", Kind::Return, Instrument::kit());
        s.track_mut(a).unwrap().output = Some(g);
        s.track_mut(a).unwrap().solo = true;
        let p = plan(&s);
        let heard = |id| p.slots[p.slot_of(id).unwrap()].audible;
        assert!(heard(a) && heard(g) && !heard(b) && heard(r));
        s.track_mut(a).unwrap().solo = false;
        s.track_mut(g).unwrap().solo = true;
        let p = plan(&s);
        let heard = |id| p.slots[p.slot_of(id).unwrap()].audible;
        assert!(heard(a) && heard(g) && !heard(b));
    }
}
