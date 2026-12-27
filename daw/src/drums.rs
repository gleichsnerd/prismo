//! One drum of a kit, as another kit has it.

use crate::instrument::kit_pads;
use crate::model::Instrument;
use crate::sounds::KITS;

/// Every kit's name, the plain one first (which has none).
pub fn kits() -> impl Iterator<Item = Option<&'static str>> {
    std::iter::once(None).chain(KITS.iter().map(|k| Some(k.0)))
}

/// Whether a kit's recordings, and not made of settings.
pub fn recorded(kit: Option<&str>) -> bool {
    kit.is_some_and(|k| crate::real::kit(k).is_some())
}

pub fn kit(name: Option<&str>) -> Instrument {
    name.map_or_else(Instrument::kit, Instrument::drums)
}

/// What a drum's called.
pub fn name(key: u8) -> Option<&'static str> {
    kit_pads().iter().find(|p| p.0 == key).map(|p| p.1.as_str())
}

/// How the settings of the drum on a key begin.
pub fn prefix(key: u8) -> Option<String> {
    kit_pads().iter().position(|p| p.0 == key).map(|i| format!("pad{}.", i + 1))
}

/// The settings that make a kit's drum the one another kit has, just as loud as it is there.
pub fn as_in(now: &Instrument, key: u8, other: Option<&str>) -> Vec<(String, f32)> {
    let (Some(pre), from) = (prefix(key), kit(other)) else { return vec![] };
    let all = crate::params::kit();
    let volume = |i: &Instrument| all.iter().find(|p| p.id == "volume").map_or(0.0, |p| i.at("volume", p.def));
    // (each kit's as loud as the rest: what that takes goes with the drum)
    let louder = volume(&from) - volume(&kit(kit_name(now)));
    all.iter()
        .filter(|p| p.id.starts_with(&pre))
        .map(|p| {
            let v = from.at(&p.id, p.def) + if p.id.ends_with(".level") { louder } else { 0.0 };
            (p.id.clone(), v.clamp(p.min, p.max))
        })
        .collect()
}

pub fn kit_name(i: &Instrument) -> Option<&str> {
    if let Instrument::Kit { name, .. } = i { name.as_deref() } else { None }
}

/// Which kit's a drum is, if it's as one has it: its own first.
pub fn whose(now: &Instrument, key: u8) -> Option<Option<&'static str>> {
    let all = crate::params::kit();
    let def = |id: &str| all.iter().find(|p| p.id == id).map_or(0.0, |p| p.def);
    let own = kit_name(now);
    let order = kits().filter(|k| *k == own).chain(kits().filter(|k| *k != own && !recorded(*k) && !recorded(own)));
    order.into_iter().find(|k| as_in(now, key, *k).iter().all(|(id, v)| (now.at(id, def(id)) - v).abs() < 1e-4))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Note, Set};

    /// (A beat in: a kit's volume takes a moment to settle at the very start.)
    fn hit(inst: Instrument, key: u8) -> Vec<f32> {
        let mut s = Set { looping: false, ..Set::default() };
        let t = s.add_track("T", inst);
        let c = s.add_clip(t, 0.0, 3.0).unwrap();
        s.clip_mut(c).unwrap().notes = vec![Note { key, start: 1.0, length: 0.5, velocity: 0.8, ..Default::default() }];
        crate::audio::bounce(&s, &Default::default(), 48000.0, 0.2)
    }

    /// A drum from another kit sounds as it does there, and the others are left as they were.
    #[test]
    fn a_drum_from_another_kit() {
        for (a, b) in [(None, Some("Deep")), (Some("Tight"), Some("Boomy")), (Some("Dusty"), None)] {
            let mut mixed = kit(a);
            for (id, v) in as_in(&mixed, 36, b) {
                mixed.set_value(&id, v);
            }
            let (want, got, was) = (hit(kit(b), 36), hit(mixed.clone(), 36), hit(kit(a), 36));
            let apart = |x: &[f32], y: &[f32]| x.iter().zip(y).map(|(a, b)| (a - b).abs()).fold(0f32, f32::max);
            assert!(apart(&want, &got) < 0.001, "{a:?} {b:?}: {}", apart(&want, &got));
            assert!(apart(&was, &got) > 0.05, "{a:?} {b:?}");
            assert!(apart(&hit(kit(a), 38), &hit(mixed.clone(), 38)) < 1e-3);
            assert_eq!(whose(&mixed, 36), Some(b));
            assert_eq!(whose(&mixed, 38), Some(a));
        }
        assert_eq!(name(36), Some("Kick"));
    }
}
