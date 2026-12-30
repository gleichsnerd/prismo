// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! What moves the wave by itself, along the table and back: something going round and round, each
//! note's own shape, how hard it's played, or the wheel. The Wave dial is where it starts, and
//! How far is where it goes from there. In the engine it's an ordinary modulation of an
//! oscillator's POSITION (`o`: 0 for A, 1 for B, 2 for C), with an LFO or an envelope nothing else is using, so Motion and Pluck go on as they were.

use std::f32::consts::TAU;

use super::{Dial, Values, at, free_route, one, osc, percent, plain, recorded, spec};
use crate::model::Instrument;

/// The first of the Wave page's dials that's one of these: they come after its four.
pub const FIRST: usize = 4;

/// The engine's destinations for A's, B's and C's POSITION.
const POSITION: [f32; 3] = [4.0, 11.0, 35.0];
const VELOCITY: i32 = 8;
const WHEEL: i32 = 32;
/// The engine's sources, by the LFO's or envelope's own number. The first LFO is Motion's, and
/// the second envelope Pluck's, so they're the last to be asked for.
const LFOS: [(usize, i32); 10] =
    [(2, 5), (3, 6), (4, 7), (5, 16), (6, 17), (7, 18), (8, 19), (9, 20), (10, 21), (1, 4)];
const ENVELOPES: [(usize, i32); 3] = [(3, 3), (4, 15), (2, 2)];
/// Goes round with its source kept to one side, so it's between the dial and How far.
const ONE_WAY: f32 = 2.0;
/// As little as it moves while it's still there to turn up again: too little to hear.
const LEAST: f32 = 0.001;

/// Shapes it can go round in: the name, the engine's number, and where in it the wave's at the dial.
const SHAPES: [(&str, f32, f32); 5] =
    [("Swing", 0.0, 0.75), ("Rise", 2.0, 0.0), ("Fall", 3.0, 0.0), ("Switch", 4.0, 0.5), ("Jump about", 5.0, 0.0)];

/// Beats in each of the engine's note lengths.
const BEATS: [f64; 16] =
    [0.0, 0.125, 1.0 / 6.0, 0.25, 1.0 / 3.0, 0.375, 0.5, 2.0 / 3.0, 0.75, 1.0, 4.0 / 3.0, 1.5, 2.0, 4.0, 8.0, 16.0];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mover {
    Nothing,
    /// An LFO, by its number.
    Round(usize),
    /// An envelope, by its number (1: the one that's how loud it is).
    Note(usize),
    Harder,
    Wheel,
    /// Something chosen among all its controls that has no word here.
    Else,
}

/// A word to press: its name, what it does, whether it's so now, and what it sets.
pub type Word = (&'static str, &'static str, bool, Values);

/// The modulations that move the wave.
fn routes(inst: &Instrument, o: usize) -> impl Iterator<Item = usize> + '_ {
    (1..=64).filter(move |n| {
        at(inst, &format!("mod{n}_dest")) == POSITION[o]
            && at(inst, &format!("mod{n}_source")) != 0.0
            && at(inst, &format!("mod{n}_amount")) != 0.0
    })
}

fn mover_of(source: i32) -> Mover {
    if let Some(l) = LFOS.iter().find(|l| l.1 == source) {
        return Mover::Round(l.0);
    }
    if let Some(e) = ENVELOPES.iter().find(|e| e.1 == source) {
        return Mover::Note(e.0);
    }
    match source {
        1 => Mover::Note(1),
        VELOCITY => Mover::Harder,
        WHEEL => Mover::Wheel,
        _ => Mover::Else,
    }
}

/// What moves the wave now (the first, if several do).
pub fn mover(inst: &Instrument, o: usize) -> Mover {
    routes(inst, o).next().map_or(Mover::Nothing, |n| mover_of(at(inst, &format!("mod{n}_source")) as i32))
}

/// Whether there's only one wave, so nowhere to go; or a recording that's played as it is.
pub fn only_one(inst: &Instrument, o: usize) -> bool {
    let from = recorded::from(inst, o);
    from == recorded::From::Whole || from == recorded::From::Table && inst.table(o).is_some_and(|t| t.waves.len() == 1)
}

/// The first of these that nothing in the sound listens to. None: they're all taken, and it's the
/// last of them to be shared, as it is.
fn unused(inst: &Instrument, all: &[(usize, i32)]) -> Option<(usize, i32)> {
    let busy = |s: i32| {
        (1..=64).any(|n| {
            let is = |what: &str| at(inst, &format!("mod{n}_{what}")) as i32;
            is("dest") != 0 && at(inst, &format!("mod{n}_amount")) != 0.0 && (is("source") == s || is("aux") == s)
        })
    };
    all.iter().find(|x| !busy(x.1)).copied()
}

/// Have this move it instead of whatever did, as far as that went.
fn move_with(inst: &Instrument, o: usize, what: Mover) -> Values {
    let was: Vec<usize> = routes(inst, o).collect();
    // Towards wherever there's more room, if it wasn't going anywhere.
    let far = was.first().map(|n| at(inst, &format!("mod{n}_amount"))).filter(|a| a.abs() > LEAST);
    let far = far.unwrap_or(if at(inst, &osc(o, "position")) > 0.5 { -0.5 } else { 0.5 });
    let mut v: Values = vec![];
    for n in &was {
        v.push((format!("mod{n}_source"), 0.0));
        v.push((format!("mod{n}_amount"), 0.0));
    }
    let mut bare = inst.clone();
    v.iter().for_each(|(id, x)| bare.set_value(id, *x));
    let source = match what {
        Mover::Round(_) => {
            let Some((l, source)) = unused(&bare, &LFOS) else { return share(&bare, o, v, LFOS[9].1, far) };
            let settings = [("rate", 0.5), ("sync", 0.0), ("mode", 1.0), ("rise", 0.0), ("smooth", 0.0)];
            v.extend(settings.map(|(k, x)| (format!("lfo{l}_{k}"), x)));
            v.extend(shape(l, 0));
            source
        }
        Mover::Note(_) => {
            let Some((e, source)) = unused(&bare, &ENVELOPES) else { return share(&bare, o, v, ENVELOPES[2].1, far) };
            let settings = [("attack", 5.0), ("hold", 0.0), ("decay", 900.0), ("sustain", 0.0), ("release", 400.0)];
            v.extend(settings.map(|(k, x)| (format!("env{e}_{k}"), x)));
            v.extend(["curve_a", "curve_d", "curve_r"].map(|k| (format!("env{e}_{k}"), 0.0)));
            source
        }
        Mover::Harder => VELOCITY,
        Mover::Wheel => WHEEL,
        Mover::Nothing | Mover::Else => return v,
    };
    share(&bare, o, v, source, far)
}

/// `v`, and this source moving it as well.
fn share(bare: &Instrument, o: usize, mut v: Values, source: i32, far: f32) -> Values {
    let Some(n) = free_route(bare) else { return vec![] };
    let route = [
        ("source", source as f32),
        ("dest", POSITION[o]),
        ("amount", far),
        ("aux", 0.0),
        ("curve", 0.0),
        ("bipolar", ONE_WAY),
    ];
    v.extend(route.map(|(k, x)| (format!("mod{n}_{k}"), x)));
    v
}

fn shape(lfo: usize, i: usize) -> Values {
    vec![(format!("lfo{lfo}_shape"), SHAPES[i].1), (format!("lfo{lfo}_phase"), SHAPES[i].2)]
}

/// What can move it.
pub fn movers(inst: &Instrument, o: usize) -> Vec<Word> {
    let now = mover(inst, o);
    let word = |name, about, what: Mover| {
        let on = std::mem::discriminant(&now) == std::mem::discriminant(&what);
        (name, about, on, if on { vec![] } else { move_with(inst, o, what) })
    };
    let mut v = vec![
        word("Nothing", "The wave stays where the Wave dial is", Mover::Nothing),
        word("Back and forth", "It goes along the waves and back, over and over", Mover::Round(0)),
        word("Each note", "Every note goes along the waves in its own time, and settles", Mover::Note(0)),
        word("Playing harder", "The harder you play, the further along the waves it is", Mover::Harder),
        word("Mod wheel", "Your keyboard's wheel goes along the waves", Mover::Wheel),
    ];
    if now == Mover::Else {
        v.push(("Something else", "Chosen under Modulation, among all its controls", true, vec![]));
    }
    v
}

/// How it goes round, if that's what it does: its shape, and whether it's in time with the song.
pub fn ways(inst: &Instrument, o: usize) -> Vec<Word> {
    let Mover::Round(l) = mover(inst, o) else { return vec![] };
    let now = at(inst, &format!("lfo{l}_shape"));
    let about = "How it goes along the waves and back";
    let mut v: Vec<Word> = SHAPES.iter().enumerate().map(|(i, s)| (s.0, about, now == s.1, shape(l, i))).collect();
    let sync = format!("lfo{l}_sync");
    let timed = at(inst, &sync) > 0.5;
    // Twice a bar's a good place to begin.
    v.push(("In time", "Goes round in time with the song", timed, one(sync, if timed { 0.0 } else { 12.0 })));
    v
}

/// The dials for what moves it: none if nothing does.
pub fn dials(inst: &Instrument, o: usize) -> Vec<Dial> {
    let Some(n) = routes(inst, o).next() else { return vec![] };
    let far = at(inst, &format!("mod{n}_amount"));
    let mut v = vec![Dial {
        name: "How far",
        at: (far + 1.0) / 2.0,
        says: if far.abs() < 0.005 { "Nowhere".into() } else { format!("{:+.0}%", far * 100.0) },
        about: "How far along the waves it goes from the Wave dial. Left of the middle, it goes back towards the first",
    }];
    match mover(inst, o) {
        Mover::Round(l) => {
            let sync = at(inst, &format!("lfo{l}_sync"));
            let mut speed = plain(inst, &format!("lfo{l}_rate"), "Speed", "How fast it goes along and back");
            if let Some(p) = spec(inst, &format!("lfo{l}_sync")).filter(|_| sync > 0.5) {
                speed.at = (15.0 - sync) / 14.0;
                speed.says = format!("{} note", p.show(sync)).replace("BAR note", "bar").replace("bar note", "bar");
            }
            let mut rise = plain(inst, &format!("lfo{l}_rise"), "Creep in", "How long each note waits before it moves");
            rise.at = rise.at.sqrt();
            v.extend([speed, rise, plain(inst, &format!("lfo{l}_smooth"), "Soften", "Rounds its corners off")]);
        }
        Mover::Note(e) if e > 1 => {
            let d = |k: &str, name, about| plain(inst, &format!("env{e}_{k}"), name, about);
            let mut stay = d("sustain", "Stay", "How much of the way it stays while the key's held");
            stay.says = percent(at(inst, &format!("env{e}_sustain")));
            v.extend([
                d("attack", "Get there", "How long each note takes to go that far"),
                d("decay", "Come back", "How long it takes to come back"),
                stay,
            ]);
        }
        _ => {}
    }
    v
}

/// What turning dial `i` of them to `x` (0 .. 1) sets.
pub fn turn(inst: &Instrument, o: usize, i: usize, x: f32) -> Values {
    let x = x.clamp(0.0, 1.0);
    let set = |id: String, x: f32| spec(inst, &id).map_or(vec![], |p| one(id.as_str(), p.from_norm(x)));
    match (i, mover(inst, o)) {
        (_, Mover::Nothing) => vec![],
        (0, _) => {
            let Some(n) = routes(inst, o).next() else { return vec![] };
            let far = x * 2.0 - 1.0;
            // The middle is easy to find, and it's still there to turn up again.
            one(format!("mod{n}_amount"), if far.abs() < 0.03 { LEAST } else { far })
        }
        (1, Mover::Round(l)) if at(inst, &format!("lfo{l}_sync")) > 0.5 => {
            one(format!("lfo{l}_sync"), 15.0 - (x * 14.0).round())
        }
        (1, Mover::Round(l)) => set(format!("lfo{l}_rate"), x),
        (2, Mover::Round(l)) => set(format!("lfo{l}_rise"), x * x),
        (3, Mover::Round(l)) => set(format!("lfo{l}_smooth"), x),
        (1..=3, Mover::Note(e)) if e > 1 => set(format!("env{e}_{}", ["attack", "decay", "sustain"][i - 1]), x),
        _ => vec![],
    }
}

/// An LFO's turns a second, at this tempo.
pub fn speed(inst: &Instrument, lfo: usize, tempo: f64) -> f32 {
    match at(inst, &format!("lfo{lfo}_sync")).round() as usize {
        0 => at(inst, &format!("lfo{lfo}_rate")),
        n => (tempo / 60.0 / BEATS[n.min(15)]) as f32,
    }
}

// ---- where it is, for the picture

/// The newest note: how long since it began, and how long it was held.
type Newest = Option<(f32, f32)>;

/// An LFO, -1 .. 1, this many times round. A likeness of its random ones.
fn going_round(shape: i32, turns: f32) -> f32 {
    let t = turns.rem_euclid(1.0);
    let any = |k: f32| ((k * 12.9898 + 4.1).sin() * 43758.547).rem_euclid(1.0) * 2.0 - 1.0;
    match shape {
        1 => 1.0 - 4.0 * (t - 0.5).abs(),
        2 => 2.0 * t - 1.0,
        3 => 1.0 - 2.0 * t,
        4 if t < 0.5 => 1.0,
        4 => -1.0,
        5 => any(turns.floor()),
        6 => {
            let (a, b) = (any(turns.floor() - 1.0), any(turns.floor()));
            a + (b - a) * t * t * (3.0 - 2.0 * t)
        }
        _ => (TAU * t).sin(),
    }
}

/// An envelope, 0 .. 1.
fn risen(inst: &Instrument, e: usize, (age, held): (f32, f32)) -> f32 {
    let get = |k: &str| at(inst, &if e == 1 { format!("env_{k}") } else { format!("env{e}_{k}") });
    let hold = at(inst, &if e == 1 { "amp_hold".to_string() } else { format!("env{e}_hold") }) / 1000.0;
    let (a, d, s, r) = (get("attack") / 1000.0, get("decay") / 1000.0, get("sustain"), get("release") / 1000.0);
    let fall = |t: f32| (-6.9 * t).exp();
    let down = |t: f32| match t {
        t if t < a => t / a,
        t if t < a + hold => 1.0,
        t => s + (1.0 - s) * fall((t - a - hold) / d.max(1e-3)),
    };
    if age <= held { down(age) } else { down(held) * fall((age - held) / r.max(1e-3)) }
}

/// A source's value, and whether it goes both ways.
fn source(inst: &Instrument, from: i32, tempo: f64, note: Newest, time: f32) -> (f32, bool) {
    match mover_of(from) {
        Mover::Round(l) => {
            let get = |k: &str| at(inst, &format!("lfo{l}_{k}"));
            let own = note.filter(|_| get("mode") > 0.5);
            let mut turns = own.map_or(time, |n| n.0) * speed(inst, l, tempo);
            if get("mode") > 1.5 && own.is_some() {
                turns = turns.min(0.9999);
            }
            let rise = get("rise") / 1000.0;
            let much = note.filter(|_| rise > 0.0).map_or(1.0, |n| (n.0 / rise).min(1.0));
            (going_round(get("shape") as i32, turns + get("phase")) * much, true)
        }
        Mover::Note(e) => (note.map_or(0.0, |n| risen(inst, e, n)), false),
        // As it's played here, near enough.
        Mover::Harder => (if note.is_some() { 0.8 } else { 0.0 }, false),
        Mover::Wheel => (at(inst, "mod_wheel"), false),
        _ => match from {
            10..=13 => (at(inst, &format!("macro{}", from - 9)), false),
            22..=25 => (at(inst, &format!("macro{}", from - 17)), false),
            _ => (0.0, true),
        },
    }
}

/// Where along the waves it is just now, if anything moves it. `notes` are (key, age, held);
/// `time` is what goes on when there are none.
pub fn heard(inst: &Instrument, o: usize, tempo: f64, notes: &[(u8, f32, f32)], time: f32) -> Option<f32> {
    let newest = notes.iter().min_by(|a, b| a.1.total_cmp(&b.1)).map(|n| (n.1, n.2));
    let mut by = None;
    for n in routes(inst, o) {
        let get = |k: &str| at(inst, &format!("mod{n}_{k}"));
        let value = |from: i32| source(inst, from, tempo, newest, time);
        let (mut v, both) = value(get("source") as i32);
        match get("bipolar") as i32 {
            1 if !both => v = 2.0 * v - 1.0,
            2 if both => v = 0.5 * (v + 1.0),
            _ => {}
        }
        if get("curve") != 0.0 {
            v = v.signum() * v.abs().powf(4f32.powf(-get("curve")));
        }
        if get("aux") > 0.0 {
            v *= value(get("aux") as i32).0;
        }
        *by.get_or_insert(0.0) += v * get("amount");
    }
    by.map(|b: f32| (at(inst, &osc(o, "position")) + b).clamp(0.0, 1.0))
}

/// How far each way it goes, as places along the waves.
pub fn reach(inst: &Instrument, o: usize) -> Option<(f32, f32)> {
    let n = routes(inst, o).next()?;
    let get = |k: &str| at(inst, &format!("mod{n}_{k}"));
    let (from, far) = (at(inst, &osc(o, "position")), get("amount"));
    let swings = matches!(mover(inst, o), Mover::Round(_)) && get("bipolar") as i32 != 2 || get("bipolar") as i32 == 1;
    let other = if swings { from - far } else { from };
    let to = from + far;
    Some((other.min(to).clamp(0.0, 1.0), other.max(to).clamp(0.0, 1.0)))
}

#[cfg(test)]
mod tests {
    use super::super::{Page, instrument_with, moves, moving};
    use super::*;

    fn pressed(i: &Instrument, name: &str) -> Instrument {
        let all = movers(i, 0).into_iter().chain(ways(i, 0));
        let (.., v) = all.into_iter().find(|w| w.0 == name).unwrap_or_else(|| panic!("no {name}"));
        instrument_with(i, v)
    }

    fn lit(i: &Instrument) -> Vec<&'static str> {
        movers(i, 0).into_iter().filter(|w| w.2).map(|w| w.0).collect()
    }

    /// How unlike two sounds are.
    fn apart(a: &Instrument, b: &Instrument) -> f32 {
        let (a, b) = (crate::preview::raw(a.clone(), 24000.0), crate::preview::raw(b.clone(), 24000.0));
        a.iter().zip(&b).map(|(x, y)| (x - y).abs()).sum::<f32>() / a.len() as f32
    }

    #[test]
    fn each_can_be_chosen_and_nothing_puts_it_back() {
        let plain = Instrument::prism(None);
        assert_eq!((lit(&plain), dials(&plain, 0).len()), (vec!["Nothing"], 0));
        let mut i = plain.clone();
        for (name, n) in [("Back and forth", 4), ("Each note", 4), ("Playing harder", 1), ("Mod wheel", 1)] {
            i = pressed(&i, name);
            assert_eq!((lit(&i), dials(&i, 0).len()), (vec![name], n));
            assert_eq!(routes(&i, 0).count(), 1, "one at a time");
        }
        let still = pressed(&i, "Nothing");
        assert_eq!(lit(&still), ["Nothing"]);
        assert!(apart(&plain, &still) < 1e-6);
    }

    #[test]
    fn it_is_heard() {
        let plain = Instrument::prism(None);
        for name in ["Back and forth", "Each note", "Playing harder"] {
            assert!(apart(&plain, &pressed(&plain, name)) > 1e-3, "{name}");
        }
        let mut wheel = pressed(&plain, "Mod wheel");
        assert!(apart(&plain, &wheel) < 1e-6);
        wheel.set_value("mod_wheel", 1.0);
        assert!(apart(&plain, &wheel) > 1e-3);
    }

    #[test]
    fn its_dials_go_where_they_are_turned_and_are_heard() {
        for name in ["Back and forth", "Each note"] {
            let i = pressed(&Instrument::prism(None), name);
            for d in 0..4 {
                for x in [0.0, 0.3, 0.5, 0.9] {
                    let t = instrument_with(&i, super::super::turn(&i, Page::Wave, 0, FIRST + d, x));
                    assert!((dials(&t, 0)[d].at - x).abs() < 0.03, "{name} {d}: {x} is {}", dials(&t, 0)[d].at);
                    assert_eq!(lit(&t), [name], "still there to turn");
                }
                let t = instrument_with(&i, turn(&i, 0, d, 0.93));
                assert!(apart(&i, &t) > 1e-5, "{name} {d} makes no difference");
            }
        }
        let timed = pressed(&pressed(&Instrument::prism(None), "Back and forth"), "In time");
        for x in [0.0, 0.5, 1.0] {
            let t = instrument_with(&timed, turn(&timed, 0, 1, x));
            assert!((dials(&t, 0)[1].at - x).abs() < 0.04 && at(&t, "lfo2_sync") > 0.5);
        }
        assert_eq!(dials(&instrument_with(&timed, turn(&timed, 0, 1, 0.0)), 0)[1].says.to_lowercase(), "4 bar");
    }

    /// The wave and the brightness can move at once, each at its own speed.
    #[test]
    fn motion_and_pluck_are_left_alone() {
        let mut i = Instrument::prism(None);
        i = instrument_with(&i, super::super::turn(&i, Page::Motion, 0, 1, 0.7));
        i = instrument_with(&i, super::super::turn(&i, Page::Light, 0, 3, 0.4));
        let (rate, decay) = (at(&i, "lfo1_rate"), at(&i, "env2_decay"));
        for name in ["Back and forth", "Each note"] {
            i = pressed(&i, name);
            i = instrument_with(&i, turn(&i, 0, 1, 0.9));
            assert_eq!((moves(&i), at(&i, "lfo1_rate"), at(&i, "env2_decay")), (0, rate, decay));
            assert!((moving(&i) - 0.7).abs() < 0.01);
        }
        // What Motion does to the wave is seen here too, and can be turned.
        let i = instrument_with(&Instrument::prism(None), super::super::move_this(&Instrument::prism(None), 3));
        assert_eq!(mover(&i, 0), Mover::Round(1));
    }

    #[test]
    fn the_picture_goes_between_the_dial_and_how_far() {
        for from in [0.0, 0.2, 0.9] {
            let mut plain = Instrument::prism(None);
            plain.set_value("a_position", from);
            assert_eq!(heard(&plain, 0, 120.0, &[], 1.0), None);
            for name in ["Back and forth", "Each note"] {
                let i = pressed(&plain, name);
                let (lo, hi) = reach(&i, 0).unwrap();
                assert!((hi - lo - 0.5).abs() < 0.01, "there's room for all of it: {lo} {hi}");
                let seen: Vec<f32> = (0..400)
                    .map(|k| k as f32 * 0.01)
                    .map(|t| heard(&i, 0, 120.0, &[(60, t, 9.0)], 0.0).unwrap())
                    .collect();
                assert!((seen[0] - from).abs() < 0.01, "a note begins at the dial: {}", seen[0]);
                let (a, b) = seen.iter().fold((1f32, 0f32), |m, x| (m.0.min(*x), m.1.max(*x)));
                assert!((a - lo).abs() < 0.02 && (b - hi).abs() < 0.02, "{name}: {a} {b} is {lo} {hi}");
            }
        }
    }
}
