// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! A recording in place of a wave's table: played as it is, as a cloud of tiny pieces of it, or
//! with its tone held still at one moment. They're the engine's SAMPLE, GRANULAR and SPECTRAL
//! oscillators, whose controls are a table's put to other uses: what's Twist for a table is how
//! long each grain is for a cloud.

use super::{Dial, Values, at, one, osc, percent, plain, spec};
use crate::model::Instrument;

/// What a wave's made from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum From {
    Table,
    /// A recording, as it is.
    Whole,
    /// Tiny pieces of one, overlapping.
    Grains,
    /// The tone of one at a moment, as a wave.
    Tone,
}

impl From {
    /// The ones that need a recording: what each is called, and what it does.
    pub const RECORDED: [(From, &'static str, &'static str); 3] = [
        (From::Whole, "Recording: whole", "A recording, played higher and lower by the keys"),
        (From::Grains, "Recording: cloud", "Tiny pieces of a recording, overlapping: it can hang in one place"),
        (
            From::Tone,
            "Recording: tone",
            "What a recording sounds like at one moment, held. The Place dial goes through it",
        ),
    ];
    fn number(self) -> f32 {
        self as u8 as f32
    }
    pub fn recorded(self) -> bool {
        self != From::Table
    }
}

pub fn from(inst: &Instrument, o: usize) -> From {
    if !matches!(inst, Instrument::Prism { .. }) {
        return From::Table;
    }
    match at(inst, &osc(o, "type")).round() as i32 {
        1 => From::Whole,
        2 => From::Grains,
        3 => From::Tone,
        _ => From::Table,
    }
}

/// Whether it's to play a recording that it hasn't been given.
pub fn waiting(inst: &Instrument, o: usize) -> bool {
    from(inst, o).recorded() && inst.sample(o).is_none()
}

/// What has a wave made from something else. The controls that mean something else then are put
/// where they're of use to begin with.
pub fn make(inst: &Instrument, o: usize, new: From) -> Values {
    let was = from(inst, o);
    if was == new {
        return vec![];
    }
    let mut v = one(osc(o, "type"), new.number());
    let mut set = |all: &[(&str, f32)]| v.extend(all.iter().map(|(k, x)| (osc(o, k), *x)));
    if new == From::Grains {
        set(&[("position", 0.3), ("warp", 0.3), ("warp2", 0.35), ("blend", 0.12), ("phase", 1.0), ("scan", 0.0)]);
    } else if was == From::Grains {
        set(&[("warp", 0.0), ("warp2", 0.0), ("blend", 0.5), ("phase", 0.0), ("scan", 0.0)]);
    }
    if new == From::Whole {
        set(&[("start", 0.0), ("loop", 0.0), ("loop_start", 0.0), ("loop_end", 1.0), ("warp", 0.0)]);
    }
    v
}

/// A word to press: its name, whether it's so now, and what it sets.
type Way = (&'static str, bool, Values);

/// How a recording goes: once or round and round; and whether a cloud stays where it is.
pub fn ways(inst: &Instrument, o: usize) -> Vec<Way> {
    let of = |what: &str, all: [(&'static str, f32); 3]| {
        let now = at(inst, &osc(o, what));
        all.into_iter().map(|(name, v)| (name, (now - v).abs() < 0.01, one(osc(o, what), v))).collect()
    };
    match from(inst, o) {
        From::Whole => of("loop", [("Once", 0.0), ("Round", 1.0), ("To and fro", 2.0)]),
        From::Grains => of("scan", [("Stays there", 0.0), ("Creeps on", 0.2), ("Goes on as it was", 1.0)]),
        _ => vec![],
    }
}

fn share(inst: &Instrument, id: &str, name: &'static str, about: &'static str) -> Dial {
    Dial { says: format!("{:.0}%", at(inst, id) * 100.0), ..plain(inst, id, name, about) }
}

/// The first three of a recording's dials, or all four of a cloud's. None: it's as a table is.
pub(super) fn dials(inst: &Instrument, o: usize) -> Option<Vec<Dial>> {
    let id = |what: &str| osc(o, what);
    match from(inst, o) {
        From::Table | From::Tone => None,
        From::Whole if at(inst, &id("loop")) > 0.5 => Some(vec![
            share(inst, &id("start"), "Start", "Where in the recording a note starts"),
            share(inst, &id("loop_start"), "Back to", "Where it goes round from"),
            share(inst, &id("loop_end"), "Up to", "Where it turns round"),
        ]),
        From::Whole => Some(vec![
            share(inst, &id("start"), "Start", "Where in the recording a note starts"),
            plain(inst, &id("smp_random"), "Wander", "Each note starts somewhere further on, never the same place"),
            super::waves::thick(inst, o),
        ]),
        From::Grains => {
            let ms = 10.0 * 50f32.powf((at(inst, &id("warp")) + 1.0) / 2.0);
            let many = 2.0 * 100f32.powf((at(inst, &id("warp2")) + 1.0) / 2.0);
            let half = |what: &str| (at(inst, &id(what)) + 1.0) / 2.0;
            Some(vec![
                share(inst, &id("position"), "Place", "Where in the recording the pieces come from"),
                Dial {
                    name: "Grain",
                    at: half("warp"),
                    says: format!("{ms:.0} ms"),
                    about: "How long each piece is: short is grit, long is mist",
                },
                Dial {
                    name: "Crowd",
                    at: half("warp2"),
                    says: format!("{many:.0} a second"),
                    about: "How many pieces there are",
                },
                Dial {
                    says: percent(at(inst, &id("blend"))),
                    ..plain(inst, &id("blend"), "Scatter", "How far from its place each piece may come")
                },
            ])
        }
    }
}

/// What turning one of them sets. None: it's as a table's is.
pub(super) fn turn(inst: &Instrument, o: usize, i: usize, x: f32) -> Option<Values> {
    let set = |what: &str, x: f32| {
        let id = osc(o, what);
        Some(spec(inst, &id).map_or(vec![], |p| one(id.as_str(), p.from_norm(x))))
    };
    let round = at(inst, &osc(o, "loop")) > 0.5;
    match (from(inst, o), i) {
        (From::Whole, 0) => set("start", x),
        (From::Whole, 1) if round => set("loop_start", x),
        (From::Whole, 2) if round => set("loop_end", x),
        (From::Whole, 1) => set("smp_random", x),
        (From::Grains, 0) => set("position", x),
        (From::Grains, 1) => set("warp", x),
        (From::Grains, 2) => set("warp2", x),
        (From::Grains, _) => set("blend", x),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Page, blend, dials, instrument_with, mover, turn, waves};
    use super::*;
    use crate::model::Given;

    fn loud(i: &Instrument) -> f32 {
        let a = crate::preview::raw(i.clone(), 24000.0);
        (a.iter().map(|x| x * x).sum::<f32>() / a.len() as f32).sqrt()
    }

    fn apart(a: &Instrument, b: &Instrument) -> f32 {
        let (a, b) = (crate::preview::raw(a.clone(), 24000.0), crate::preview::raw(b.clone(), 24000.0));
        a.iter().zip(&b).map(|(x, y)| (x - y).abs()).sum::<f32>() / a.len() as f32
    }

    /// Half a second that gets brighter, at the A below middle C.
    fn recording(name: &str) -> Given {
        let dir = std::env::temp_dir().join(format!("prismo-recorded-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("{name}.wav"));
        let sound: Vec<f32> = (0..24000)
            .flat_map(|i| {
                let (t, turn) = (i as f32 / 48000.0, std::f32::consts::TAU * 220.0 * i as f32 / 48000.0);
                let x = (1..9).map(|h| (turn * h as f32).sin() / h as f32 * (t * 2.0).powi(h - 1)).sum::<f32>();
                [x * 0.4, x * 0.4]
            })
            .collect();
        crate::pool::write_wav(&path, &sound, 48000).unwrap();
        Given { n: 1, path: path.to_string_lossy().into_owned(), note: 57.0 }
    }

    fn with(new: From, name: &str) -> Instrument {
        let i = Instrument::prism(None);
        let mut i = instrument_with(&i, make(&i, 0, new));
        i.set_sample(0, Some(recording(name)));
        i
    }

    #[test]
    fn a_recording_is_heard_each_way() {
        for (new, name, _) in From::RECORDED {
            let mut i = with(new, "heard");
            assert!(from(&i, 0) == new && !waiting(&i, 0) && loud(&i) > 0.005, "{name}: {}", loud(&i));
            i.set_sample(0, None);
            assert!(waiting(&i, 0) && loud(&i) < 1e-5, "{name}: there's nothing to play");
            // A file that's gone is silence, not a crash.
            i.set_sample(0, Some(Given { n: 1, path: "/nowhere.wav".into(), note: 60.0 }));
            assert!(loud(&i) < 1e-5);
        }
    }

    #[test]
    fn every_dial_is_heard() {
        for (new, name, _) in From::RECORDED {
            let first = with(new, "dials");
            let more = ways(&first, 0).into_iter().filter(|w| !w.1).map(|w| instrument_with(&first, w.2));
            for i in std::iter::once(first.clone()).chain(more) {
                for d in 0..4 {
                    let to = if dials(&i, Page::Wave, 0)[d].at > 0.5 { 0.25 } else { 0.75 };
                    let t = instrument_with(&i, turn(&i, Page::Wave, 0, d, to));
                    let now = &dials(&t, Page::Wave, 0)[d];
                    assert!((now.at - to).abs() < 0.03 && apart(&i, &t) > 1e-5, "{name}: {}", now.name);
                }
            }
        }
    }

    #[test]
    fn its_place_moves_by_itself() {
        for new in [From::Grains, From::Tone] {
            let i = with(new, "moves");
            let v = mover::movers(&i, mover::wave(&i, 0)).into_iter().find(|w| w.0 == "Each note").unwrap().3;
            assert!(!mover::only_one(&i, 0) && apart(&i, &instrument_with(&i, v)) > 1e-4, "{new:?}");
        }
        // One that's played as it is has no place to move.
        assert!(mover::only_one(&with(From::Whole, "moves"), 0));
    }

    #[test]
    fn a_table_again_its_as_it_was() {
        let plain = Instrument::prism(None);
        let mut i = with(From::Grains, "back");
        i = instrument_with(&i, make(&i, 0, From::Table));
        i.set_value("a_position", 0.0);
        assert!(apart(&i, &plain) < 1e-6);
    }

    #[test]
    fn its_kept_with_the_sound() {
        let mut i = with(From::Tone, "kept");
        i.set_sample(2, Some(recording("kept too")));
        assert_eq!(i.files().len(), 2);
        let kept: Instrument = serde_json::from_str(&serde_json::to_string(&i).unwrap()).unwrap();
        let mut written = crate::ui::instrument_from(&crate::ui::written(&i)).unwrap();
        *written.values_mut() = i.values().to_vec();
        assert!(kept == i && written == i);
        assert!(!serde_json::to_string(&Instrument::prism(None)).unwrap().contains("samples"));
        let other = Instrument::prism(None);
        let corner = blend(&[i.clone(), other.clone(), other.clone(), other], (0.0, 0.0));
        assert!(corner.samples() == i.samples() && from(&corner, 0) == From::Tone);
        assert!(waves::there(&i, 0));
    }
}
