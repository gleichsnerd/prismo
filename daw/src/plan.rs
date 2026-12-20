// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! How a set plays, worked out on the UI thread so the audio thread only follows it: the order
//! tracks are processed in (sources, then groups from the deepest, then returns, then the
//! master), where each one's sound goes, which are heard under solo, and what each automation
//! lane moves.

use crate::model::{Kind, MASTER, Set, Target};

/// What an automation lane moves, resolved to indices.
#[derive(Clone, Debug, PartialEq)]
pub enum Moves {
    Volume,
    Pan,
    /// a send, by its index in the track's sends
    Send(usize),
    /// a device's parameter: the device's index in the chain, the parameter's
    Device(usize, usize),
    /// an instrument parameter, by its index in the instrument's list
    Instrument(usize),
}

#[derive(Clone, Debug)]
pub struct Slot {
    pub id: u64,
    pub kind: Kind,
    /// the slot this one plays into (None: the master's own output)
    pub out: Option<usize>,
    /// sends: the return's slot, and whether pre-fader
    pub sends: Vec<(usize, bool)>,
    /// each device's sidechain source slot, by device index
    pub keys: Vec<Option<usize>>,
    /// automation: lane index and what it moves
    pub lanes: Vec<(usize, Moves)>,
    /// heard (mute and solo worked out)
    pub audible: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Plan {
    /// one per track in the set's order, then the master
    pub slots: Vec<Slot>,
    /// slot indices in processing order (the master last)
    pub order: Vec<usize>,
}

impl Plan {
    pub fn master(&self) -> usize {
        self.slots.len() - 1
    }
    pub fn slot_of(&self, id: u64) -> Option<usize> {
        self.slots.iter().position(|s| s.id == id)
    }
}

pub fn plan(set: &Set) -> Plan {
    let n = set.tracks.len();
    let index =
        |id: u64| -> Option<usize> { if id == MASTER { Some(n) } else { set.tracks.iter().position(|t| t.id == id) } };
    let any_solo = set.tracks.iter().any(|t| t.solo);
    // a track is soloed if it, a group above it, or a track inside it is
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
            let lanes = t
                .automation
                .iter()
                .enumerate()
                .filter(|(_, l)| l.on && !l.points.is_empty())
                .filter_map(|(i, l)| {
                    let m = match &l.target {
                        Target::Volume => Moves::Volume,
                        Target::Pan => Moves::Pan,
                        Target::Send { to } => Moves::Send(t.sends.iter().position(|s| s.to == *to)?),
                        Target::Device { device, param } => {
                            Moves::Device(t.devices.iter().position(|d| d.id == *device)?, *param)
                        }
                        Target::Instrument { id } => Moves::Instrument(crate::params::index_of(&t.instrument, id)?),
                    };
                    Some((i, m))
                })
                .collect();
            let audible = match t.kind {
                Kind::Master | Kind::Return => !t.mute,
                _ => !t.mute && (!any_solo || soloed(t.id)),
            };
            Slot { id: t.id, kind: t.kind, out, sends, keys, lanes, audible }
        })
        .collect();
    // a group routed into itself or round in a circle plays into the master instead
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
    let mut groups: Vec<usize> = (0..n).filter(|&i| slots[i].kind == Kind::Group).collect();
    groups.sort_by_key(|&i| std::cmp::Reverse(depth(i)));
    order.extend(groups);
    order.extend((0..n).filter(|&i| slots[i].kind == Kind::Return));
    order.push(n);
    Plan { slots, order }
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
        // a circle plays into the master
        s.track_mut(g).unwrap().output = Some(inner);
        let p = plan(&s);
        assert!(
            p.slots[p.slot_of(g).unwrap()].out == Some(p.master())
                || p.slots[p.slot_of(inner).unwrap()].out == Some(p.master())
        );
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
