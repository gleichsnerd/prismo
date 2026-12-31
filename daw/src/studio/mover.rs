// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! What moves a dial by itself: something going round and round, each note's own shape, how hard
//! it's played, or the wheel. The dial is where it starts, and How far is where it goes from there.
//! In the engine it's an ordinary modulation of what the dial turns, with an LFO or an envelope
//! nothing else is using, so Motion and Pluck go on as they were, and every dial can move at once.

use std::f32::consts::TAU;

use super::{
    CUTOFF, Dial, Page, Values, at, dials as page_dials, effect, effects, filtering, free_route, one, osc, percent,
    plain, recorded, shapes, spec, waves,
};
use crate::model::Instrument;

/// The first of a page's dials that's one of these: they come after its four.
pub const FIRST: usize = 4;

/// The engine's destinations for A's, B's and C's POSITION.
const POSITION: [f32; 3] = [4.0, 11.0, 35.0];
const VELOCITY: i32 = 8;
const KEY: i32 = 9;
const CHANCE: i32 = 14;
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

/// What there is to listen to in the sound, and the engine's source for it.
const SOUNDS: [(&str, i32); 7] =
    [("Wave A", 35), ("Wave B", 36), ("Wave C", 37), ("Deep", 38), ("Noise", 39), ("Filter 1", 40), ("Filter 2", 41)];

/// The slowest and the fastest one can go round, in Hz: past the engine's own 40 it's FAST, which
/// is 25 times as fast.
const SLOWEST: f32 = 0.02;
const FASTEST: f32 = 1000.0;
const FAST: f32 = 25.0;
/// Quicker than this it's a tone and not a motion: nothing to watch.
pub const A_BLUR: f32 = 20.0;

/// Beats in each of the engine's note lengths.
const BEATS: [f64; 16] =
    [0.0, 0.125, 1.0 / 6.0, 0.25, 1.0 / 3.0, 0.375, 0.5, 2.0 / 3.0, 0.75, 1.0, 4.0 / 3.0, 1.5, 2.0, 4.0, 8.0, 16.0];

/// A dial that can be moved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct To {
    /// The dial's name.
    pub name: &'static str,
    /// The engine's number for what it turns.
    dest: f32,
    /// Where the dial is, 0 .. 1.
    from: f32,
    /// How far along the dial an amount of 1 goes.
    dial: f32,
    /// The most How far can be, and what it is to begin with.
    most: f32,
    first: f32,
    /// It's settled as a note begins: only what's known by then can move it.
    settled: bool,
}

impl To {
    /// What it turns, whatever page it's on.
    pub fn turns(&self) -> i32 {
        self.dest as i32
    }
}

/// How a wave's dials go: their destinations for A, B and C.
const WARP: [f32; 3] = [5.0, 12.0, 36.0];
const WARP2: [f32; 3] = [39.0, 40.0, 41.0];
const DETUNE: [f32; 3] = [6.0, 13.0, 37.0];
const PITCH: [f32; 3] = [2.0, 9.0, 33.0];
const LEVEL: [f32; 3] = [1.0, 8.0, 32.0];
const START: [f32; 3] = [62.0, 63.0, 64.0];
const MORPH: [f32; 3] = [267.0, 268.0, 269.0];
const SUB: f32 = 15.0;
const AMP: f32 = 103.0;
/// Semitones an amount of 1 moves a pitch.
const SEMITONES: f32 = 48.0;

/// Dial `i` of a page, as something to move. None: nothing in the synth can.
pub fn to(inst: &Instrument, page: Page, part: usize, i: usize) -> Option<To> {
    if !matches!(inst, Instrument::Prism { .. }) {
        return None;
    }
    let dial = match (page, i) {
        (Page::Wave, waves::LOUD | waves::LAST | waves::MORPH) => {
            waves::beside(inst, part).into_iter().find(|d| d.0 == i)?.1
        }
        (Page::Effects, _) => effects::dials(inst, part).into_iter().find(|d| d.0 == i)?.1,
        (Page::Wave | Page::Light | Page::Shape | Page::Space, 0..4) => page_dials(inst, page, part)[i].clone(),
        _ => return None,
    };
    let to = |dest: f32| To { name: dial.name, dest, from: dial.at, dial: 1.0, most: 1.0, first: 0.5, settled: false };
    let o = part.min(2);
    Some(match (page, i) {
        (Page::Wave, waves::LOUD) => to(LEVEL[o]),
        (Page::Wave, waves::MORPH) => to(MORPH[o]),
        (Page::Wave, _) => match (dial.name, recorded::from(inst, o)) {
            ("Wave" | "Place", _) => to(POSITION[o]),
            ("Start", _) => To { settled: true, ..to(START[o]) },
            // (A twist that's off is one that isn't there to move.)
            ("Twist", _) if at(inst, &osc(o, "warp_mode")) > 0.0 => to(WARP[o]),
            ("Grain", _) => to(WARP[o]),
            ("Crowd", _) => to(WARP2[o]),
            // How far out of tune they are, which is some of what the dial does.
            ("Thick", _) if at(inst, &osc(o, "unison")) > 1.5 => {
                To { dial: 200.0 / 36.0, most: 36.0 / 200.0, first: 18.0 / 200.0, ..to(DETUNE[o]) }
            }
            ("Pitch", _) => To { most: 24.0 / SEMITONES, first: 2.0 / SEMITONES, ..to(PITCH[o]) },
            ("Deep", _) => to(SUB),
            _ => return None,
        },
        (Page::Light, 0..3) if filtering(inst, part) => to(CUTOFF[part.min(1)] + i as f32),
        (Page::Effects, _) => to(effects::dest(inst, part, i)?),
        (Page::Shape, _) => To { settled: true, ..to(AMP + i as f32) },
        (Page::Space, _) => {
            let n = effect(inst, [super::DELAY, super::REVERB, 0, super::CHORUS][i]).filter(|_| i != 2)?;
            to(if n <= 8 { 64.0 + n as f32 } else { 80.0 + n as f32 })
        }
        _ => return None,
    })
}

/// A wave's place along its table.
pub fn wave(inst: &Instrument, o: usize) -> To {
    let from = at(inst, &osc(o, "position"));
    To { name: "Wave", dest: POSITION[o.min(2)], from, dial: 1.0, most: 1.0, first: 0.5, settled: false }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mover {
    Nothing,
    /// An LFO, by its number.
    Round(usize),
    /// An envelope, by its number (1: the one that's how loud it is).
    Note(usize),
    Harder,
    Wheel,
    /// How high up the keys it is.
    Higher,
    /// Somewhere else for each note.
    Chance,
    /// What the sound's own waves are doing, by the engine's number for which.
    Sound(i32),
    /// Something chosen among all its controls that has no word here.
    Else,
}

/// A word to press: its name, what it does, whether it's so now, and what it sets.
pub type Word = (&'static str, &'static str, bool, Values);

/// The modulations that move it. (Light's Pluck has a dial of its own.)
fn routes(inst: &Instrument, to: To) -> impl Iterator<Item = usize> + '_ {
    (1..=64).filter(move |n| {
        at(inst, &format!("mod{n}_dest")) == to.dest
            && (!CUTOFF.contains(&to.dest) || at(inst, &format!("mod{n}_source")) != super::ENV2)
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
        KEY => Mover::Higher,
        CHANCE => Mover::Chance,
        s if SOUNDS.iter().any(|x| x.1 == s) => Mover::Sound(s),
        _ => Mover::Else,
    }
}

/// What moves it now (the first, if several do).
pub fn mover(inst: &Instrument, to: To) -> Mover {
    routes(inst, to).next().map_or(Mover::Nothing, |n| mover_of(at(inst, &format!("mod{n}_source")) as i32))
}

/// The LFO that moves it, if one does.
pub fn lfo(inst: &Instrument, to: To) -> Option<usize> {
    if let Mover::Round(l) = mover(inst, to) { Some(l) } else { None }
}

/// Whether there's only one wave, so nowhere to go; or a recording that's played as it is.
pub fn only_one(inst: &Instrument, o: usize) -> bool {
    let from = recorded::from(inst, o);
    if waves::morphs(inst, o) {
        return false;
    }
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

/// Which wave it's a dial of.
fn whose(to: To) -> Option<usize> {
    [POSITION, WARP, WARP2, DETUNE, PITCH, LEVEL, MORPH].iter().find_map(|all| all.iter().position(|d| *d == to.dest))
}

/// Whether it can be moved as fast as sound: a note's own part of the sound can, and the effects,
/// which are everyone's, can't.
fn quick(to: To) -> bool {
    !to.settled && effects::place_of(to.dest as i32).is_none()
}

/// What of the sound can be listened to.
fn sounds(inst: &Instrument) -> impl Iterator<Item = (&'static str, i32)> + '_ {
    let there = |i: usize| match i {
        0..3 => waves::there(inst, i),
        3 => at(inst, "sub_level") > 0.0,
        4 => at(inst, "noise_level") > 0.0,
        _ => filtering(inst, i - 5),
    };
    SOUNDS.into_iter().enumerate().filter(move |(i, _)| there(*i)).map(|x| x.1)
}

/// Have this move it instead of whatever did, as far as that went.
fn move_with(inst: &Instrument, to: To, what: Mover) -> Values {
    let was: Vec<usize> = routes(inst, to).collect();
    // Towards wherever there's more room, if it wasn't going anywhere.
    let far = was.first().map(|n| at(inst, &format!("mod{n}_amount"))).filter(|a| a.abs() > LEAST);
    let far =
        far.unwrap_or(if to.from > 0.5 && to.dest != PITCH[1] && to.dest != PITCH[2] { -to.first } else { to.first });
    // A little of a tone goes a long way.
    let far = if matches!(what, Mover::Sound(_)) && was.is_empty() { far.abs() / 2.0 } else { far };
    let mut v: Values = vec![];
    for n in &was {
        v.push((format!("mod{n}_source"), 0.0));
        v.push((format!("mod{n}_amount"), 0.0));
    }
    let mut bare = inst.clone();
    v.iter().for_each(|(id, x)| bare.set_value(id, *x));
    let source = match what {
        Mover::Round(_) => {
            let Some((l, source)) = unused(&bare, &LFOS) else { return share(&bare, to, v, LFOS[9].1, far) };
            let settings = [("rate", 0.5), ("fast", 0.0), ("sync", 0.0), ("mode", 1.0), ("rise", 0.0), ("smooth", 0.0)];
            v.extend(settings.map(|(k, x)| (format!("lfo{l}_{k}"), x)));
            v.extend(shape(l, 0));
            source
        }
        Mover::Note(_) => {
            // (The brightness has Pluck's already.)
            let own = if CUTOFF.contains(&to.dest) { &ENVELOPES[..2] } else { &ENVELOPES[..] };
            let Some((e, source)) = unused(&bare, own) else {
                return share(&bare, to, v, own[own.len() - 1].1, far);
            };
            let settings = [("attack", 5.0), ("hold", 0.0), ("decay", 900.0), ("sustain", 0.0), ("release", 400.0)];
            v.extend(settings.map(|(k, x)| (format!("env{e}_{k}"), x)));
            v.extend(["curve_a", "curve_d", "curve_r"].map(|k| (format!("env{e}_{k}"), 0.0)));
            source
        }
        Mover::Harder => VELOCITY,
        Mover::Wheel => WHEEL,
        Mover::Higher => KEY,
        Mover::Chance => CHANCE,
        Mover::Sound(_) => {
            // Another wave if there is one, or its own.
            let own = whose(to);
            let other = (0..3).find(|o| Some(*o) != own && waves::there(inst, *o));
            SOUNDS[other.or(own).unwrap_or(0)].1
        }
        Mover::Nothing | Mover::Else => return v,
    };
    share(&bare, to, v, source, far)
}

/// `v`, and this source moving it as well.
fn share(bare: &Instrument, to: To, mut v: Values, source: i32, far: f32) -> Values {
    let Some(n) = free_route(bare) else { return vec![] };
    let route = [
        ("source", source as f32),
        ("dest", to.dest),
        ("amount", far),
        ("aux", 0.0),
        ("curve", 0.0),
        // The keys go either side of middle C, and chance either side of the dial.
        ("bipolar", if source == KEY || source == CHANCE || source >= SOUNDS[0].1 { 0.0 } else { ONE_WAY }),
    ];
    v.extend(route.map(|(k, x)| (format!("mod{n}_{k}"), x)));
    v
}

fn shape(lfo: usize, i: usize) -> Values {
    vec![(format!("lfo{lfo}_shape"), SHAPES[i].1), (format!("lfo{lfo}_phase"), SHAPES[i].2)]
}

/// What can move it.
pub fn movers(inst: &Instrument, to: To) -> Vec<Word> {
    let now = mover(inst, to);
    let word = |name, about, what: Mover| {
        let on = std::mem::discriminant(&now) == std::mem::discriminant(&what);
        (name, about, on, if on { vec![] } else { move_with(inst, to, what) })
    };
    let mut v = vec![word("Nothing", "It stays where its dial is", Mover::Nothing)];
    if !to.settled {
        v.push(word("Back and forth", "It goes from the dial and back, over and over", Mover::Round(0)));
        v.push(word("Each note", "Every note takes it there in its own time, and lets it settle", Mover::Note(0)));
    }
    v.push(word("Playing harder", "The harder you play, the further from the dial it is", Mover::Harder));
    v.push(word("Mod wheel", "Your keyboard's wheel moves it", Mover::Wheel));
    if to.settled {
        v.push(word("Higher keys", "Further one way for high notes, and the other for low ones", Mover::Higher));
        v.push(word("Chance", "Somewhere a little different for every note", Mover::Chance));
    }
    if quick(to) {
        let about = "The sound's own waves move it, as fast as they go: growls, bells and metal";
        v.push(word("Sound", about, Mover::Sound(0)));
    }
    if now == Mover::Else {
        v.push(("Something else", "Chosen under Modulation, among all its controls", true, vec![]));
    }
    v
}

/// How it goes round, if that's what it does: its shape, and whether it's in time with the song.
/// Or which of the sound it listens to.
pub fn ways(inst: &Instrument, to: To) -> Vec<Word> {
    if let (Mover::Sound(now), Some(n)) = (mover(inst, to), routes(inst, to).next()) {
        let about = "What it listens to, before it's turned up or down";
        return sounds(inst).map(|(w, s)| (w, about, s == now, one(format!("mod{n}_source"), s as f32))).collect();
    }
    let Mover::Round(l) = mover(inst, to) else { return vec![] };
    let now = at(inst, &format!("lfo{l}_shape"));
    let about = "How it goes there and back";
    let mut v: Vec<Word> = SHAPES.iter().enumerate().map(|(i, s)| (s.0, about, now == s.1, shape(l, i))).collect();
    let sync = format!("lfo{l}_sync");
    let timed = at(inst, &sync) > 0.5;
    // Twice a bar's a good place to begin.
    v.push(("In time", "Goes round in time with the song", timed, one(sync, if timed { 0.0 } else { 12.0 })));
    v
}

/// The dials for what moves it: none if nothing does.
pub fn dials(inst: &Instrument, to: To) -> Vec<Dial> {
    let Some(n) = routes(inst, to).next() else { return vec![] };
    let far = at(inst, &format!("mod{n}_amount"));
    let says = match far {
        f if f.abs() < 0.005 * to.most => "Nowhere".into(),
        f if PITCH.contains(&to.dest) => format!("{:+.1} semitones", f * SEMITONES),
        f => format!("{:+.0}%", f * to.dial * 100.0),
    };
    let about = "How far it goes from where the dial is. Left of the middle, it goes the other way";
    let at_far = ((far / to.most + 1.0) / 2.0).clamp(0.0, 1.0);
    let mut v = vec![Dial { from: 0.5, ..Dial::new("How far", at_far, says, about) }];
    match mover(inst, to) {
        Mover::Round(l) => {
            let sync = at(inst, &format!("lfo{l}_sync"));
            let mut speed = speed_dial(inst, l, quick(to));
            if let Some(p) = spec(inst, &format!("lfo{l}_sync")).filter(|_| sync > 0.5) {
                speed.at = (15.0 - sync) / 14.0;
                speed.places = 15;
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
pub fn turn(inst: &Instrument, to: To, i: usize, x: f32) -> Values {
    let x = x.clamp(0.0, 1.0);
    let set = |id: String, x: f32| spec(inst, &id).map_or(vec![], |p| one(id.as_str(), p.from_norm(x)));
    match (i, mover(inst, to)) {
        (_, Mover::Nothing) => vec![],
        (0, _) => {
            let Some(n) = routes(inst, to).next() else { return vec![] };
            let far = (x * 2.0 - 1.0) * to.most;
            // The middle is easy to find, and it's still there to turn up again.
            one(format!("mod{n}_amount"), if far.abs() < 0.03 * to.most { LEAST } else { far })
        }
        (1, Mover::Round(l)) if at(inst, &format!("lfo{l}_sync")) > 0.5 => {
            one(format!("lfo{l}_sync"), 15.0 - (x * 14.0).round())
        }
        (1, Mover::Round(l)) => set_speed(inst, l, x, quick(to)),
        (2, Mover::Round(l)) => set(format!("lfo{l}_rise"), x * x),
        (3, Mover::Round(l)) => set(format!("lfo{l}_smooth"), x),
        (1..=3, Mover::Note(e)) if e > 1 => set(format!("env{e}_{}", ["attack", "decay", "sustain"][i - 1]), x),
        _ => vec![],
    }
}

/// An LFO's own turns a second, in time with nothing.
fn rate(inst: &Instrument, lfo: usize) -> f32 {
    at(inst, &format!("lfo{lfo}_rate")) * if at(inst, &format!("lfo{lfo}_fast")) > 0.5 { FAST } else { 1.0 }
}

/// The dial for how fast one goes: on up to a tone, if what it moves can go that fast.
pub(super) fn speed_dial(inst: &Instrument, lfo: usize, quick: bool) -> Dial {
    let about = if quick {
        "How fast it goes there and back: at the top, fast enough to be a tone"
    } else {
        "How fast it goes there and back"
    };
    let mut d = plain(inst, &format!("lfo{lfo}_rate"), "Speed", about);
    if quick {
        let hz = rate(inst, lfo);
        d.at = ((hz / SLOWEST).ln() / (FASTEST / SLOWEST).ln()).clamp(0.0, 1.0);
        if hz > 100.0 {
            d.says = format!("{hz:.0} Hz");
        } else if let Some(p) = spec(inst, &format!("lfo{lfo}_rate")) {
            d.says = p.show(hz);
        }
    }
    d
}

pub(super) fn set_speed(inst: &Instrument, lfo: usize, x: f32, quick: bool) -> Values {
    let (rate, fast) = (format!("lfo{lfo}_rate"), format!("lfo{lfo}_fast"));
    let Some(p) = spec(inst, &rate) else { return vec![] };
    let hz = if quick { SLOWEST * (FASTEST / SLOWEST).powf(x) } else { p.from_norm(x) };
    if hz > p.max { vec![(rate, hz / FAST), (fast, 1.0)] } else { vec![(rate, hz), (fast, 0.0)] }
}

/// An LFO's turns a second, at this tempo.
pub fn speed(inst: &Instrument, lfo: usize, tempo: f64) -> f32 {
    match at(inst, &format!("lfo{lfo}_sync")).round() as usize {
        0 => rate(inst, lfo),
        n => (tempo / 60.0 / BEATS[n.min(15)]) as f32,
    }
}

// ---- where it is, for the picture

/// The newest note: how long since it began, and how long it was held.
type Newest = Option<(f32, f32)>;

/// An LFO, -1 .. 1, this many times round. A likeness of its random ones.
pub fn going_round(inst: &Instrument, lfo: usize, turns: f32) -> f32 {
    let t = turns.rem_euclid(1.0);
    let any = |k: f32| ((k * 12.9898 + 4.1).sin() * 43758.547).rem_euclid(1.0) * 2.0 - 1.0;
    match at(inst, &format!("lfo{lfo}_shape")) as i32 {
        7 => shapes::value(inst, lfo, t),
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
            (going_round(inst, l, turns + get("phase")) * much, true)
        }
        Mover::Note(e) => (note.map_or(0.0, |n| risen(inst, e, n)), false),
        // As it's played here, near enough.
        Mover::Harder => (if note.is_some() { 0.8 } else { 0.0 }, false),
        Mover::Wheel => (at(inst, "mod_wheel"), false),
        // Middle C, and a note like any other.
        Mover::Higher | Mover::Chance => (0.0, true),
        _ => match from {
            10..=13 => (at(inst, &format!("macro{}", from - 9)), false),
            22..=25 => (at(inst, &format!("macro{}", from - 17)), false),
            _ => (0.0, true),
        },
    }
}

/// Where along its dial it is just now, if anything moves it. `notes` are (key, age, held);
/// `time` is what goes on when there are none.
pub fn heard(inst: &Instrument, to: To, tempo: f64, notes: &[(u8, f32, f32)], time: f32) -> Option<f32> {
    if match mover(inst, to) {
        Mover::Round(l) => speed(inst, l, tempo) > A_BLUR,
        Mover::Sound(_) => true,
        _ => false,
    } {
        return None;
    }
    let newest = notes.iter().min_by(|a, b| a.1.total_cmp(&b.1)).map(|n| (n.1, n.2));
    let mut by = None;
    for n in routes(inst, to) {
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
    by.map(|b: f32| (to.from + b * to.dial).clamp(0.0, 1.0))
}

/// How far each way it goes, as places along its dial.
pub fn reach(inst: &Instrument, to: To) -> Option<(f32, f32)> {
    let n = routes(inst, to).next()?;
    let get = |k: &str| at(inst, &format!("mod{n}_{k}"));
    let (from, far) = (to.from, get("amount") * to.dial);
    let both = matches!(mover(inst, to), Mover::Round(_) | Mover::Higher | Mover::Chance | Mover::Sound(_));
    let swings = both && get("bipolar") as i32 != 2 || get("bipolar") as i32 == 1;
    let other = if swings { from - far } else { from };
    let to = from + far;
    Some((other.min(to).clamp(0.0, 1.0), other.max(to).clamp(0.0, 1.0)))
}

#[cfg(test)]
mod tests {
    use super::super::{Page, instrument_with, moves, moving};
    use super::*;

    fn pressed(i: &Instrument, name: &str) -> Instrument {
        let all = movers(i, wave(&i, 0)).into_iter().chain(ways(i, wave(&i, 0)));
        let (.., v) = all.into_iter().find(|w| w.0 == name).unwrap_or_else(|| panic!("no {name}"));
        instrument_with(i, v)
    }

    fn lit(i: &Instrument) -> Vec<&'static str> {
        movers(i, wave(&i, 0)).into_iter().filter(|w| w.2).map(|w| w.0).collect()
    }

    /// How unlike two sounds are.
    fn apart(a: &Instrument, b: &Instrument) -> f32 {
        let (a, b) = (crate::preview::raw(a.clone(), 24000.0), crate::preview::raw(b.clone(), 24000.0));
        a.iter().zip(&b).map(|(x, y)| (x - y).abs()).sum::<f32>() / a.len() as f32
    }

    #[test]
    fn each_can_be_chosen_and_nothing_puts_it_back() {
        let plain = Instrument::prism(None);
        assert_eq!((lit(&plain), dials(&plain, wave(&plain, 0)).len()), (vec!["Nothing"], 0));
        let mut i = plain.clone();
        for (name, n) in [("Back and forth", 4), ("Each note", 4), ("Playing harder", 1), ("Mod wheel", 1)] {
            i = pressed(&i, name);
            assert_eq!((lit(&i), dials(&i, wave(&i, 0)).len()), (vec![name], n));
            assert_eq!(routes(&i, wave(&i, 0)).count(), 1, "one at a time");
        }
        let still = pressed(&i, "Nothing");
        assert_eq!(lit(&still), ["Nothing"]);
        assert!(apart(&plain, &still) < 1e-6);
    }

    /// As fast as sound: an LFO past where it's heard as a motion, or another of the sound's waves.
    #[test]
    fn it_goes_as_fast_as_sound() {
        let i = pressed(&Instrument::prism(None), "Back and forth");
        let to = wave(&i, 0);
        let l = lfo(&i, to).unwrap();
        for (x, hz) in [(0.0, 0.02), (0.5, 4.47), (0.7, 38.9), (0.72, 48.3), (1.0, 1000.0)] {
            let t = instrument_with(&i, turn(&i, to, 1, x));
            assert!((speed(&t, l, 120.0) / hz - 1.0).abs() < 0.01, "{x} {}", speed(&t, l, 120.0));
            assert!((dials(&t, to)[1].at - x).abs() < 0.001);
            assert_eq!(heard(&t, to, 120.0, &[], 0.3).is_none(), hz > A_BLUR);
        }
        let quick = instrument_with(&i, turn(&i, to, 1, 1.0));
        assert_eq!(dials(&quick, to)[1].says, "1000 Hz");
        assert!(apart(&instrument_with(&i, turn(&i, to, 1, 0.7)), &quick) > 1e-3);
        // An effect's dials keep to what they can follow.
        let (_, v) = effects::add(&i, "distortion").unwrap();
        let i = instrument_with(&i, v);
        let drive = super::to(&i, Page::Effects, 1, 1).unwrap();
        assert!(movers(&i, drive).iter().all(|w| w.0 != "Sound"));
        let i = instrument_with(&i, move_with(&i, drive, Mover::Round(0)));
        let i = instrument_with(&i, turn(&i, drive, 1, 1.0));
        assert_eq!(speed(&i, lfo(&i, drive).unwrap(), 120.0), 40.0);
    }

    #[test]
    fn the_sounds_own_waves_move_it() {
        let plain = Instrument::prism(None);
        let i = pressed(&plain, "Sound");
        assert_eq!(
            (lit(&i), mover(&i, wave(&i, 0))),
            (vec!["Sound"], Mover::Sound(35)),
            "itself, with nothing else there"
        );
        assert!(apart(&plain, &i) > 1e-3);
        let (_, v) = waves::add(&plain).unwrap();
        let two = instrument_with(&plain, v);
        let i = pressed(&two, "Sound");
        assert_eq!(mover(&i, wave(&i, 0)), Mover::Sound(36));
        let names = |i: &Instrument| ways(i, wave(i, 0)).into_iter().map(|w| w.0).collect::<Vec<_>>();
        assert_eq!(names(&i), ["Wave A", "Wave B", "Filter 1"]);
        let j = pressed(&i, "Filter 1");
        assert!(mover(&j, wave(&j, 0)) == Mover::Sound(40) && apart(&i, &j) > 1e-3);
        let (lo, hi) = reach(&i, wave(&i, 0)).unwrap();
        assert!(lo <= at(&i, "a_position") && hi > lo);
    }

    /// The engine's numbers are the ones here.
    #[test]
    fn the_engine_calls_them_that_too() {
        let p = crate::params::prism();
        let list = |id: &str| p.iter().find(|p| p.id == id).unwrap().choices.clone();
        let (from, dests) = (list("mod1_source"), list("mod1_dest"));
        let named = |s: &str| s.to_uppercase();
        let real = ["OSC A", "OSC B", "OSC C", "SUB", "NOISE", "FILTER 1", "FILTER 2"];
        for (s, name) in SOUNDS.iter().zip(real) {
            assert_eq!(named(&from[s.1 as usize]), name);
        }
        for (o, d) in MORPH.iter().enumerate() {
            assert_eq!(named(&dests[*d as usize]), format!("{} MORPH", waves::NAMES[o]));
        }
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
                    assert!(
                        (dials(&t, wave(&t, 0))[d].at - x).abs() < 0.03,
                        "{name} {d}: {x} is {}",
                        dials(&t, wave(&t, 0))[d].at
                    );
                    assert_eq!(lit(&t), [name], "still there to turn");
                }
                let t = instrument_with(&i, turn(&i, wave(&i, 0), d, 0.93));
                assert!(apart(&i, &t) > 1e-5, "{name} {d} makes no difference");
            }
        }
        let timed = pressed(&pressed(&Instrument::prism(None), "Back and forth"), "In time");
        for x in [0.0, 0.5, 1.0] {
            let t = instrument_with(&timed, turn(&timed, wave(&timed, 0), 1, x));
            assert!((dials(&t, wave(&t, 0))[1].at - x).abs() < 0.04 && at(&t, "lfo2_sync") > 0.5);
        }
        assert_eq!(
            {
                let t = instrument_with(&timed, turn(&timed, wave(&timed, 0), 1, 0.0));
                dials(&t, wave(&t, 0))
            }[1]
            .says
            .to_lowercase(),
            "4 bar"
        );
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
            i = instrument_with(&i, turn(&i, wave(&i, 0), 1, 0.9));
            assert_eq!((moves(&i), at(&i, "lfo1_rate"), at(&i, "env2_decay")), (0, rate, decay));
            assert!((moving(&i) - 0.7).abs() < 0.01);
        }
        // What Motion does to the wave is seen here too, and can be turned.
        let i = instrument_with(&Instrument::prism(None), super::super::move_this(&Instrument::prism(None), 3));
        assert_eq!(mover(&i, wave(&i, 0)), Mover::Round(1));
    }

    #[test]
    fn the_picture_goes_between_the_dial_and_how_far() {
        for from in [0.0, 0.2, 0.9] {
            let mut plain = Instrument::prism(None);
            plain.set_value("a_position", from);
            assert_eq!(heard(&plain, wave(&plain, 0), 120.0, &[], 1.0), None);
            for name in ["Back and forth", "Each note"] {
                let i = pressed(&plain, name);
                let (lo, hi) = reach(&i, wave(&i, 0)).unwrap();
                assert!((hi - lo - 0.5).abs() < 0.01, "there's room for all of it: {lo} {hi}");
                let seen: Vec<f32> = (0..400)
                    .map(|k| k as f32 * 0.01)
                    .map(|t| heard(&i, wave(&i, 0), 120.0, &[(60, t, 9.0)], 0.0).unwrap())
                    .collect();
                assert!((seen[0] - from).abs() < 0.01, "a note begins at the dial: {}", seen[0]);
                let (a, b) = seen.iter().fold((1f32, 0f32), |m, x| (m.0.min(*x), m.1.max(*x)));
                assert!((a - lo).abs() < 0.02 && (b - hi).abs() < 0.02, "{name}: {a} {b} is {lo} {hi}");
            }
        }
    }

    /// Every dial there is to move, moved each way there is, is heard, and all of them at once.
    #[test]
    fn any_dial_moves() {
        let plain = Instrument::prism(None);
        let mut full = plain.clone();
        for (id, v) in [("b_level", 0.6), ("a_unison", 3.0), ("a_warp_mode", 9.0), ("sub_level", 0.3), ("a_warp", 0.2)]
        {
            full.set_value(id, v);
        }
        for (page, i) in [(Page::Light, 0), (Page::Space, 0), (Page::Space, 1), (Page::Space, 3)] {
            full = instrument_with(&full, super::super::turn(&full, page, 0, i, 0.4));
        }
        let places = [(Page::Wave, 0), (Page::Wave, 1), (Page::Light, 0), (Page::Shape, 0), (Page::Space, 0)];
        let all: Vec<_> = places
            .iter()
            .flat_map(|(page, o)| (0..=waves::LOUD).map(move |i| (*page, *o, i)))
            .filter(|(p, o, i)| to(&full, *p, *o, *i).is_some())
            .collect();
        assert_eq!(all.len(), 5 + 4 + 3 + 4 + 3, "{all:?}");
        let mut every = full.clone();
        for (page, o, i) in &all {
            let there = |x: &Instrument| to(x, *page, *o, *i).unwrap();
            let names: Vec<_> = movers(&full, there(&full)).into_iter().map(|w| w.0).collect();
            for name in names.into_iter().filter(|n| !matches!(*n, "Nothing" | "Mod wheel")) {
                let press = |x: &Instrument| {
                    instrument_with(x, movers(x, there(x)).into_iter().find(|w| w.0 == name).unwrap().3)
                };
                let mut t = press(&full);
                if name == "Higher keys" {
                    // Heard away from middle C.
                    t = instrument_with(&t, turn(&t, there(&t), 0, 1.0));
                }
                assert!(apart(&full, &t) > 1e-6, "{page:?} {o} {i} {name}");
                assert!(reach(&t, there(&t)).is_some());
                let d = &dials(&t, there(&t))[0];
                let u = instrument_with(&t, turn(&t, there(&t), 0, 0.2));
                assert!((dials(&u, there(&u))[0].at - 0.2).abs() < 0.01, "{} {}", d.name, d.at);
                if matches!(name, "Back and forth" | "Playing harder") {
                    every = press(&every);
                }
            }
        }
        for (page, o, i) in &all {
            assert_ne!(mover(&every, to(&every, *page, *o, *i).unwrap()), Mover::Nothing, "{page:?} {o} {i}");
        }
    }
}
