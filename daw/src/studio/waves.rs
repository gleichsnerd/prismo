// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The waves a sound's made of: up to three at once, each with a table, dials and movement of its
//! own. They're the engine's oscillators A, B and C (`o`: 0, 1, 2). A is always there to work on;
//! the others are when they can be heard.

use super::{Dial, Values, at, one, osc, plain, recorded, spec};
use crate::model::Instrument;

pub const NAMES: [&str; 3] = ["A", "B", "C"];

/// The dial for how loud a wave is beside the others: it comes after what moves it.
pub const LOUD: usize = 8;
/// Its fourth dial, where a recording's own have taken all four.
pub const LAST: usize = 9;

/// How far it's gone from its own table to a second one: after an effect's dials, so no number's two things.
pub const MORPH: usize = 16;

/// The engine's destinations for how loud each is.
const LEVEL: [f32; 3] = [1.0, 8.0, 32.0];
/// As quiet as a dial turns it while it's still there to turn up again: too little to hear.
const LEAST: f32 = 0.001;
/// How far up and down the Pitch dial goes, in semitones.
const FAR: f32 = 24.0;

/// The modulations that turn a wave up from nothing.
fn swells(inst: &Instrument, o: usize) -> impl Iterator<Item = usize> + '_ {
    (1..=64).filter(move |n| {
        at(inst, &format!("mod{n}_dest")) == LEVEL[o]
            && at(inst, &format!("mod{n}_source")) != 0.0
            && at(inst, &format!("mod{n}_amount")) > 0.0
    })
}

/// Whether a wave's part of the sound.
pub fn there(inst: &Instrument, o: usize) -> bool {
    o == 0 || at(inst, &osc(o, "level")) > 0.0 || swells(inst, o).next().is_some()
}

/// Whether another wave's bent by this one, which then matters even while it's silent.
fn bends(inst: &Instrument, o: usize) -> bool {
    (0..3).filter(|x| *x != o).any(|x| {
        let by = |mode: &str| matches!(at(inst, &osc(x, mode)) as i32, 10 | 11 | 12 | 18);
        at(inst, &osc(x, "warp_src")) as usize == o && (by("warp_mode") || by("warp2_mode"))
    })
}

/// Another wave to add, and what adds it: one that nothing's using, if there is one.
pub fn add(inst: &Instrument) -> Option<(usize, Values)> {
    let free = || (1..3).filter(|o| !there(inst, *o));
    let o = free().find(|o| !bends(inst, *o)).or(free().next())?;
    let mut v = one(osc(o, "level"), 0.5);
    if at(inst, &osc(o, "position")) == 0.0 && !bends(inst, o) {
        // Somewhere else along its waves, or it'd only be more of the first.
        v.push((osc(o, "position"), 0.5));
    }
    Some((o, v))
}

/// What takes a wave out again. The rest of it's kept, for if it's wanted back.
pub fn take_out(inst: &Instrument, o: usize) -> Values {
    let mut v = one(osc(o, "level"), 0.0);
    v.extend(swells(inst, o).map(|n| (format!("mod{n}_amount"), 0.0)));
    v
}

/// How loud one is, once there are several.
pub fn loud(inst: &Instrument, o: usize) -> Option<Dial> {
    let several = o > 0 || (1..3).any(|o| there(inst, o));
    let about = "How loud this wave is beside the others";
    several.then(|| plain(inst, &osc(o, "level"), "Loudness", about))
}

pub fn set_loud(inst: &Instrument, o: usize, x: f32) -> Values {
    let least = if at(inst, &osc(o, "level")) > 0.0 { LEAST } else { 0.0 };
    one(osc(o, "level"), x.clamp(least, 1.0))
}

fn pitch(inst: &Instrument, o: usize) -> f32 {
    at(inst, &osc(o, "octave")) * 12.0 + at(inst, &osc(o, "semi"))
}

pub(super) fn thick(inst: &Instrument, o: usize) -> Dial {
    let (voices, detune) = (at(inst, &osc(o, "unison")).round(), at(inst, &osc(o, "detune")));
    Dial {
        name: "Thick",
        at: if voices < 2.0 { 0.0 } else { ((detune - 4.0) / 36.0).clamp(0.02, 1.0) },
        says: if voices < 2.0 { "One voice".into() } else { format!("{voices:.0} voices") },
        about: "More copies of it, further out of tune",
    }
}

/// The first wave's last dial is the note under it, the others' is how high they are.
fn last(inst: &Instrument, o: usize) -> Dial {
    if o == 0 {
        plain(inst, "sub_level", "Deep", "Adds the note an octave down")
    } else {
        let p = pitch(inst, o);
        Dial {
            name: "Pitch",
            at: ((p / FAR + 1.0) / 2.0).clamp(0.0, 1.0),
            says: match p as i32 {
                0 => "The same".into(),
                12 => "An octave up".into(),
                -12 => "An octave down".into(),
                n => format!("{n:+}"),
            },
            about: "How far above or below the first wave it is, in semitones",
        }
    }
}

/// Whether it has a second table to go to. (A recording has nothing to morph.)
pub fn morphs(inst: &Instrument, o: usize) -> bool {
    inst.morph(o).is_some() && recorded::from(inst, o) == recorded::From::Table
}

/// The dials that come after its four, each with its number.
pub fn beside(inst: &Instrument, o: usize) -> Vec<(usize, Dial)> {
    let full = recorded::from(inst, o) == recorded::From::Grains;
    let morph = morphs(inst, o).then(|| {
        let about = "From its own waves to the ones it morphs to";
        (MORPH, plain(inst, &osc(o, "morph"), "Morph", about))
    });
    full.then(|| (LAST, last(inst, o))).into_iter().chain(morph).chain(loud(inst, o).map(|d| (LOUD, d))).collect()
}

/// Its four dials.
/// What a recording's own dials leave no room for goes after them (`beside`).
pub(super) fn dials(inst: &Instrument, o: usize) -> [Dial; 4] {
    if let Some(mut d) = recorded::dials(inst, o) {
        d.push(last(inst, o));
        d.truncate(4);
        if let Ok(d) = d.try_into() {
            return d;
        }
    }
    let position = osc(o, "position");
    let mut wave = plain(inst, &position, "Wave", "From one wave to the next");
    // The first of them isn't "off".
    wave.says = match inst.table(o) {
        Some(t) if t.waves.len() == 1 => "Only one".into(),
        _ => format!("{:.0}%", at(inst, &position) * 100.0),
    };
    let mut twist = plain(inst, &osc(o, "warp"), "Twist", "Bends the wave out of shape");
    let v = at(inst, &osc(o, "warp"));
    twist.says = if v.abs() < 0.005 { "Straight".into() } else { format!("{:+.0}%", v * 100.0) };
    if recorded::from(inst, o).recorded() {
        (wave.name, wave.about) = ("Place", "Where in the recording its tone's taken from");
    }
    [wave, twist, thick(inst, o), last(inst, o)]
}

pub(super) fn turn(inst: &Instrument, o: usize, i: usize, x: f32) -> Values {
    if let Some(v) = recorded::turn(inst, o, i, x) {
        return v;
    }
    let set = |id: &str, x: f32| spec(inst, id).map_or(vec![], |p| one(id, p.from_norm(x)));
    match i {
        0 => set(&osc(o, "position"), x),
        1 => {
            // The middle is easy to find.
            let x = if (x - 0.5).abs() < 0.02 { 0.5 } else { x };
            let mut v = set(&osc(o, "warp"), x);
            if at(inst, &osc(o, "warp_mode")) == 0.0 {
                // A way to twist it, or it'd make no difference.
                v.push((osc(o, "warp_mode"), 1.0));
            }
            v
        }
        2 if x < 0.02 => one(osc(o, "unison"), 1.0),
        2 => vec![(osc(o, "unison"), 2.0 + (x * 5.0).round()), (osc(o, "detune"), 4.0 + x * 36.0)],
        _ => turn_last(inst, o, x),
    }
}

pub(super) fn turn_last(inst: &Instrument, o: usize, x: f32) -> Values {
    if o == 0 {
        return spec(inst, "sub_level").map_or(vec![], |p| one("sub_level", p.from_norm(x)));
    }
    let p = ((x * 2.0 - 1.0) * FAR).round();
    let octave = (p / 12.0).trunc();
    vec![(osc(o, "octave"), octave), (osc(o, "semi"), p - octave * 12.0)]
}

#[cfg(test)]
mod tests {
    use super::super::{Page, blend, dials, instrument_with, mover, turn};
    use super::*;
    use crate::waveform::made;

    fn apart(a: &Instrument, b: &Instrument) -> f32 {
        let (a, b) = (crate::preview::raw(a.clone(), 24000.0), crate::preview::raw(b.clone(), 24000.0));
        a.iter().zip(&b).map(|(x, y)| (x - y).abs()).sum::<f32>() / a.len() as f32
    }

    /// Three waves, each with a table of its own.
    fn three() -> Instrument {
        let mut i = Instrument::prism(None);
        for (k, name) in ["Voices", "Bells", "Growl"].iter().enumerate() {
            if k > 0 {
                let (o, v) = add(&i).unwrap();
                assert_eq!(o, k);
                i = instrument_with(&i, v);
            }
            i.set_table(k, made(name));
        }
        i
    }

    #[test]
    fn waves_are_added_and_taken_out() {
        let plain = Instrument::prism(None);
        assert!(there(&plain, 0) && !there(&plain, 1) && loud(&plain, 0).is_none());
        let i = three();
        assert!((0..3).all(|o| there(&i, o) && loud(&i, o).is_some()) && add(&i).is_none());
        let less = instrument_with(&i, take_out(&i, 1));
        assert!(!there(&less, 1) && there(&less, 2) && apart(&i, &less) > 1e-3);
        let (o, v) = add(&less).unwrap();
        assert!(o == 1 && apart(&i, &instrument_with(&less, v)) < 1e-6, "it's as it was");
        // Turned all the way down, it's still there to turn up.
        assert!(there(&instrument_with(&i, set_loud(&i, 1, 0.0)), 1));
    }

    /// A bell's second oscillator bends its first: it isn't the one to put a new wave in.
    #[test]
    fn one_that_bends_another_is_left_alone() {
        let mut i = Instrument::prism(None);
        i.set_value("a_warp_mode", 10.0);
        i.set_value("a_warp_src", 1.0);
        assert_eq!(add(&i).unwrap().0, 2);
    }

    #[test]
    fn one_table_morphs_to_another() {
        let mut i = Instrument::prism(None);
        i.set_table(0, made("Voices"));
        assert!(beside(&i, 0).is_empty());
        let plain = i.clone();
        i.set_morph(0, made("Bells"));
        assert!(apart(&plain, &i) < 1e-6, "none of it yet");
        assert_eq!(beside(&i, 0)[0].1.name, "Morph");
        let all = instrument_with(&i, turn(&i, Page::Wave, 0, MORPH, 1.0));
        let mut bells = plain.clone();
        bells.set_table(0, made("Bells"));
        assert!(apart(&all, &bells) < apart(&plain, &bells) / 20.0, "all the way there");
        let half = instrument_with(&i, turn(&i, Page::Wave, 0, MORPH, 0.5));
        assert!(apart(&half, &all) > 1e-3 && apart(&half, &plain) > 1e-3);
        // It moves by itself like any other, and it's kept.
        let to = mover::to(&half, Page::Wave, 0, MORPH).unwrap();
        let press = |i: &Instrument, w: &str| mover::movers(i, to).into_iter().find(|x| x.0 == w).unwrap().3;
        assert!(apart(&half, &instrument_with(&half, press(&half, "Each note"))) > 1e-4);
        let written = serde_json::to_string(&half).unwrap();
        let kept: Instrument = serde_json::from_str(&written).unwrap();
        assert!(kept.morph(0).is_some() && serde_json::to_string(&kept).unwrap() == written);
        assert!(!half.same_base(&plain));
    }

    #[test]
    fn each_is_heard_with_its_own_table_and_dials() {
        let i = three();
        for o in 0..3 {
            let mut other = i.clone();
            other.set_table(o, made("Organ"));
            assert!(apart(&i, &other) > 1e-4, "{o}'s table");
            for d in 0..4 {
                let to = if dials(&i, Page::Wave, o)[d].at > 0.5 { 0.2 } else { 0.8 };
                let t = instrument_with(&i, turn(&i, Page::Wave, o, d, to));
                assert!((dials(&t, Page::Wave, o)[d].at - to).abs() < 0.03 && apart(&i, &t) > 1e-5, "{o} {d}");
                for x in (0..3).filter(|x| *x != o) {
                    assert_eq!(dials(&t, Page::Wave, x), dials(&i, Page::Wave, x), "the others stay as they are");
                }
            }
        }
        let up = instrument_with(&i, turn(&i, Page::Wave, 1, 3, 0.75));
        assert_eq!((dials(&up, Page::Wave, 1)[3].says.as_str(), at(&up, "b_octave")), ("An octave up", 1.0));
    }

    #[test]
    fn each_moves_by_itself() {
        let mut i = three();
        for (o, name) in ["Each note", "Back and forth", "Each note"].iter().enumerate() {
            let v = mover::movers(&i, mover::wave(&i, o)).into_iter().find(|w| w.0 == *name).unwrap().3;
            i = instrument_with(&i, v);
        }
        let all = [0, 1, 2].map(|o| mover::mover(&i, mover::wave(&i, o)));
        assert_eq!(all, [mover::Mover::Note(3), mover::Mover::Round(2), mover::Mover::Note(4)]);
        let faster = instrument_with(&i, turn(&i, Page::Wave, 1, mover::FIRST + 1, 0.9));
        assert_eq!(mover::dials(&faster, mover::wave(&faster, 0)), mover::dials(&i, mover::wave(&i, 0)));
        // With every envelope taken, one's shared, and goes on as it was.
        i = instrument_with(&i, turn(&i, Page::Light, 0, 3, 0.5));
        let was = at(&i, "env2_decay");
        let v = mover::movers(&i, mover::wave(&i, 1)).into_iter().find(|w| w.0 == "Each note").unwrap().3;
        i = instrument_with(&i, v);
        assert_eq!((mover::mover(&i, mover::wave(&i, 1)), at(&i, "env2_decay")), (mover::Mover::Note(2), was));
    }

    #[test]
    fn they_are_kept() {
        let i = three();
        let kept: Instrument = serde_json::from_str(&serde_json::to_string(&i).unwrap()).unwrap();
        // (As near as it's written: 16 bits a point.)
        let text = |i: &Instrument, o: usize| i.table(o).map(|t| t.to_text());
        assert_eq!(kept.values(), i.values());
        let written = crate::ui::instrument_from(&crate::ui::written(&i)).unwrap();
        // One that's missing before one that's there.
        let mut gap = Instrument::prism(None);
        gap.set_table(2, made("Glass"));
        let back = crate::ui::instrument_from(&crate::ui::written(&gap)).unwrap();
        for o in 0..3 {
            assert!(text(&kept, o) == text(&i, o) && text(&written, o) == text(&i, o), "{o}");
            assert!(text(&back, o) == text(&gap, o), "{o}");
            let corner = blend(&[i.clone(), gap.clone(), gap.clone(), gap.clone()], (0.0, 0.0));
            assert!(corner.table(o) == i.table(o), "{o}");
        }
        // A sound with one or none is written as it always was, and those from before still open.
        let mut one = Instrument::prism(None);
        assert!(!serde_json::to_string(&one).unwrap().contains("others"));
        one.set_table(0, made("Glass"));
        assert!(!serde_json::to_string(&one).unwrap().contains("others"));
        assert_eq!(crate::ui::written(&one).split(" · ").nth(1), text(&one, 0).as_deref());
    }
}
