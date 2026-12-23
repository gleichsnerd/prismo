// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The sounds that come with Prismo beyond the engine's own six: synth sounds and drum kits,
//! each only what it changes from the engine's defaults. All made here from scratch.
//!
//! A line is `id=value` and spaces, and three things in short: `m=2>17*.4` is the next free
//! modulation (source 2 moves target 17 by .4), `fx=1:.3:.5,.4` the next free effect (type 1,
//! mix .3, then its knobs from A), and in a kit `all.tune=-3` is every pad's.

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::model::Instrument;

/// What kind of sound it is, in the order they're listed.
pub const GROUPS: [&str; 8] = ["Bass", "Keys", "Pad", "Lead", "Pluck", "Effect", "Drums", "Synth"];

/// A synth sound: its group, its name, and what it changes.
pub const SYNTH: &[(&str, &str, &str)] = &[
    // ---- bass
    (
        "Bass",
        "Deep sub",
        "a_octave=-1 a_position=.06 sub_level=.35 f1_type=1 f1_cutoff=900 env_attack=4 env_sustain=.9 env_release=120 play_mode=1 glide=30 fx=9:.35:.25,0,0,1,.5,.667 out_gain=1.4",
    ),
    (
        "Bass",
        "Round bass",
        "a_octave=-1 a_position=.36 a_unison=1 sub_level=.45 f1_type=2 f1_cutoff=260 f1_reso=.18 f1_key=.4 env2_attack=1 env2_decay=260 env2_sustain=.15 m=2>17*.32 m=8>17*.12 env_attack=2 env_decay=700 env_sustain=.6 env_release=130 out_gain=6.8",
    ),
    (
        "Bass",
        "Rubber bass",
        "a_octave=-1 a_position=.72 f1_type=2 f1_cutoff=190 f1_reso=.52 f1_drive=.3 env2_attack=1 env2_decay=170 env2_sustain=0 m=2>17*.45 m=8>17*.15 env_attack=1 env_decay=420 env_sustain=.35 env_release=110 play_mode=2 glide=55 out_gain=8.5",
    ),
    (
        "Bass",
        "Acid bass",
        "a_octave=-1 a_position=.5 f1_type=14 f1_cutoff=280 f1_reso=.78 f1_drive=.55 env2_attack=.5 env2_decay=210 env2_sustain=.05 m=2>17*.5 m=8>17*.2 env_attack=1 env_decay=600 env_sustain=.5 env_release=80 play_mode=2 glide=45 fx=9:.4:.3,.111,0,.9,.5,.667 out_gain=8.3",
    ),
    (
        "Bass",
        "Picked bass",
        "a_octave=-1 a_position=.46 b_level=.25 b_octave=0 b_position=.9 f1_type=2 f1_cutoff=420 f1_reso=.15 f1_key=.5 env2_attack=.5 env2_decay=130 env2_sustain=0 m=2>17*.42 m=2>8*-.1 m=8>17*.2 env_attack=.5 env_decay=900 env_sustain=.12 env_release=140 out_gain=11.8",
    ),
    (
        "Bass",
        "Fuzzy bass",
        "a_octave=-1 a_position=.7 a_unison=2 a_detune=9 a_width=.3 sub_level=.5 f1_type=2 f1_cutoff=1100 f1_reso=.2 f1_drive=.6 env2_decay=300 m=2>17*.2 env_attack=1 env_sustain=.75 env_release=110 fx=9:.65:.6,.25,0,.72,.5,.55 out_gain=2.9",
    ),
    (
        "Bass",
        "Organ bass",
        "a_octave=-1 a_position=0 b_level=.55 b_octave=0 b_position=0 c_level=.2 c_octave=1 c_position=0 f1_type=1 f1_cutoff=3000 env_attack=2 env_sustain=.95 env_release=70 fx=9:.3:.3,0,0,.8,.5,.667 out_gain=-0.9",
    ),
    // ---- keys
    (
        "Keys",
        "Electric keys",
        "a_position=0 a_warp_mode=10 a_warp_src=1 b_level=0 b_octave=2 b_position=0 a_warp=.06 env2_attack=.5 env2_decay=700 env2_sustain=.08 m=2>5*.12 m=8>5*.14 f1_type=1 f1_cutoff=5000 env_attack=1 env_decay=1900 env_sustain=.25 env_release=280 lfo1_rate=4.6 m=4>30*.25 fx=3:.35:.3,.35,.5,0,.8,.5 fx=1:.14:.4,.35,.5,.05,1,.5 out_gain=-1.7",
    ),
    (
        "Keys",
        "Warm keys",
        "a_position=.38 a_unison=2 a_detune=7 b_level=.35 b_octave=-1 b_position=.2 f1_type=2 f1_cutoff=520 f1_key=.6 f1_reso=.12 env2_attack=1 env2_decay=700 env2_sustain=.2 m=2>17*.28 m=8>17*.18 env_attack=2 env_decay=1500 env_sustain=.4 env_release=320 fx=11:.4:.4,.4 fx=1:.16:.45,.4,.5,.06,1,.5 out_gain=-3.7",
    ),
    (
        "Keys",
        "Soft organ",
        "a_position=0 b_level=.55 b_octave=1 b_position=0 c_level=.35 c_octave=0 c_semi=7 c_position=0 sub_level=.35 sub_octave=1 env_attack=6 env_sustain=1 env_release=90 fx=3:.45:.82,.3,.3,0,.8,.6 fx=1:.15:.45,.4,.5,.05,1,.5 out_gain=-7.8",
    ),
    (
        "Keys",
        "Church organ",
        "a_position=.22 a_unison=3 a_detune=4 a_stack=1 b_level=.5 b_octave=1 b_position=.3 c_level=.3 c_octave=2 c_position=.1 sub_level=.35 f1_type=1 f1_cutoff=5200 env_attack=28 env_sustain=1 env_release=260 fx=15:.4:.75,.62,.45,.1,1,.4,.1 out_gain=-8.3",
    ),
    (
        "Keys",
        "Funky keys",
        "a_position=.94 f1_type=5 f1_cutoff=900 f1_reso=.3 f1_key=.7 env2_attack=.5 env2_decay=160 env2_sustain=.1 m=2>17*.3 m=8>17*.25 env_attack=.5 env_decay=650 env_sustain=.1 env_release=70 fx=5:.4:.35,.5,.45,.5,.133,.5 out_gain=19.4",
    ),
    (
        "Keys",
        "Toy piano",
        "a_position=.04 b_level=.4 b_octave=2 b_semi=4 b_position=0 noise_level=.12 env2_attack=.5 env2_decay=60 env2_sustain=0 m=2>16*.2 env3_attack=.5 env3_decay=260 m=3>8*.35 env_attack=.5 env_decay=950 env_sustain=0 env_release=420 noise_color=.3 f1_type=1 f1_cutoff=7000 fx=1:.18:.3,.3,.4,.03,1,.5 out_gain=1.6",
    ),
    (
        "Keys",
        "Harpsichord",
        "a_position=.96 b_level=.5 b_octave=1 b_position=.5 f1_type=3 f1_cutoff=320 f1_reso=.1 f2_type=1 f2_cutoff=6500 env_attack=.5 env_decay=1300 env_sustain=0 env_release=110 fx=1:.14:.4,.35,.4,.05,1,.5 out_gain=4.9",
    ),
    // ---- pads
    (
        "Pad",
        "Warm pad",
        "a_position=.48 a_unison=5 a_detune=16 a_width=1.2 b_level=.4 b_octave=-1 b_position=.3 f1_type=1 f1_cutoff=850 f1_reso=.12 f1_key=.3 lfo1_rate=.12 m=4>17*.08 env_attack=750 env_decay=1500 env_sustain=.85 env_release=1400 fx=11:.4:.35,.5 fx=1:.3:.6,.55,.5,.08,1,.5 out_gain=-10.7",
    ),
    (
        "Pad",
        "String section",
        "a_position=.5 a_unison=7 a_detune=19 a_width=1.4 b_level=.45 b_octave=1 b_position=.5 b_unison=4 b_detune=14 f1_type=1 f1_cutoff=3400 f1_key=.3 f2_type=3 f2_cutoff=160 lfo1_rate=5.2 lfo1_rise=700 m=4>31*.003 env_attack=260 env_sustain=.9 env_release=650 fx=15:.32:.6,.5,.5,.08,1,.5,.1 out_gain=-4.3",
    ),
    (
        "Pad",
        "Voices",
        "a_position=.5 a_unison=4 a_detune=15 a_width=1.2 f1_type=13 f1_cutoff=950 f1_reso=.5 f1_var=.35 lfo1_rate=.18 m=4>42*.3 lfo2_rate=4.8 lfo2_rise=900 m=5>31*.003 env_attack=320 env_sustain=.9 env_release=800 fx=15:.35:.7,.55,.5,.08,1,.5,.15 out_gain=-11.2",
    ),
    (
        "Pad",
        "Slow sweep",
        "a_position=.52 a_unison=5 a_detune=20 a_width=1.3 b_level=.35 b_octave=0 b_fine=8 b_position=.8 f1_type=2 f1_cutoff=900 f1_reso=.45 lfo1_rate=.09 lfo1_mode=0 m=4>17*.3 env_attack=500 env_sustain=.9 env_release=1600 fx=5:.35:.2,.5,.55,.5,.2,.6 fx=1:.28:.6,.55,.5,.08,1,.5 out_gain=-6.3",
    ),
    (
        "Pad",
        "Morning air",
        "a_position=.05 a_unison=3 a_detune=10 b_level=.3 b_octave=1 b_position=.12 noise_level=.12 noise_color=.4 noise_route=1 f1_type=1 f1_cutoff=4500 f2_type=5 f2_cutoff=3800 f2_reso=.4 route=1 lfo1_rate=.15 m=4>16*.08 env_attack=900 env_sustain=.9 env_release=2000 fx=15:.45:.8,.6,.35,.1,1,.5,.3 out_gain=-3.3",
    ),
    (
        "Pad",
        "Dark drone",
        "a_octave=-1 a_position=.55 a_unison=4 a_detune=26 a_width=1 b_level=.5 b_octave=-1 b_semi=7 b_position=.4 sub_level=.35 f1_type=2 f1_cutoff=340 f1_reso=.3 f1_drive=.35 lfo1_rate=.07 lfo1_mode=0 m=4>17*.16 env_attack=1200 env_sustain=1 env_release=2200 fx=15:.35:.85,.7,.65,.1,1,.5,.3 out_gain=-3.3",
    ),
    (
        "Pad",
        "Starlight",
        "a_position=0 b_level=.4 b_octave=2 b_position=0 c_level=.28 c_octave=1 c_semi=7 c_position=.05 lfo1_rate=.33 m=4>8*.25 lfo2_rate=.21 m=5>32*.2 env_attack=350 env_sustain=.8 env_release=2400 fx=2:.3:.5,.5,.45,.6,.5,.533 fx=15:.5:.9,.66,.3,.1,1,.4,.4 out_gain=-11.5",
    ),
    // ---- leads
    (
        "Lead",
        "Smooth lead",
        "a_position=.3 f1_type=1 f1_cutoff=2600 f1_key=.5 lfo1_rate=5.4 lfo1_rise=500 m=4>31*.005 env_attack=12 env_sustain=.85 env_release=180 play_mode=2 glide=70 fx=2:.2:.5,.5,.3,.55,.5,.6 fx=1:.15:.5,.4,.5,.08,1,.5 out_gain=3.7",
    ),
    (
        "Lead",
        "Retro game",
        "a_position=.75 lfo1_rate=6 lfo1_rise=300 m=4>31*.005 f1_type=0 env_attack=.5 env_decay=250 env_sustain=.6 env_release=50 out_gain=0.9",
    ),
    (
        "Lead",
        "Bright lead",
        "a_position=.5 a_unison=3 a_detune=12 b_level=.45 b_octave=1 b_position=.5 f1_type=2 f1_cutoff=3800 f1_reso=.25 f1_key=.5 env2_attack=4 env2_decay=350 env2_sustain=.4 m=2>17*.2 env_attack=3 env_sustain=.8 env_release=160 fx=2:.22:.5,.5,.35,.6,.5,.533 fx=1:.15:.5,.4,.5,.06,1,.5 out_gain=-1.3",
    ),
    (
        "Lead",
        "Whistle",
        "a_position=0 a_octave=1 noise_level=.05 noise_color=.3 lfo1_rate=5 lfo1_rise=250 m=4>31*.006 env_attack=35 env_sustain=.9 env_release=140 play_mode=2 glide=60 fx=1:.28:.6,.45,.4,.08,1,.5 out_gain=0.2",
    ),
    (
        "Lead",
        "Screamer",
        "a_position=.5 a_warp_mode=2 a_warp=.25 env2_attack=2 env2_decay=700 env2_sustain=.35 m=2>5*.4 f1_type=2 f1_cutoff=5000 f1_reso=.2 f1_drive=.4 lfo1_rate=5.8 lfo1_rise=600 m=4>31*.006 env_attack=2 env_sustain=.85 env_release=140 play_mode=2 glide=40 fx=9:.5:.45,.111,.1,.85,.5,.6 fx=2:.22:.5,.5,.35,.55,.5,.533 out_gain=3.4",
    ),
    (
        "Lead",
        "Soft flute",
        "a_position=.13 noise_level=.1 noise_color=.1 noise_pitch=0 env2_attack=1 env2_decay=90 env2_sustain=.15 m=2>16*.12 f1_type=1 f1_cutoff=2600 f1_key=.6 lfo1_rate=4.7 lfo1_rise=700 m=4>31*.003 m=4>29*.06 env_attack=55 env_sustain=.9 env_release=170 fx=1:.25:.55,.45,.45,.08,1,.5 out_gain=-2.9",
    ),
    (
        "Lead",
        "Brass stabs",
        "a_position=.5 a_unison=4 a_detune=11 b_level=.5 b_octave=-1 b_position=.5 b_unison=2 b_detune=9 f1_type=2 f1_cutoff=480 f1_reso=.15 f1_key=.5 env2_attack=45 env2_decay=350 env2_sustain=.45 m=2>17*.4 m=8>17*.2 env_attack=14 env_sustain=.85 env_release=150 fx=1:.16:.5,.4,.5,.05,1,.5 out_gain=-2.9",
    ),
    // ---- plucks
    (
        "Pluck",
        "Marimba",
        "a_position=.02 b_level=.0 b_octave=2 b_position=0 env3_attack=.5 env3_decay=70 m=3>8*.45 env_attack=.5 env_decay=520 env_sustain=0 env_release=260 fx=1:.14:.4,.35,.5,.04,1,.5 out_gain=6.1",
    ),
    (
        "Pluck",
        "Music box",
        "a_octave=1 a_position=0 b_octave=3 b_level=.0 b_position=0 env3_attack=.5 env3_decay=180 m=3>8*.35 env_attack=.5 env_decay=1500 env_sustain=0 env_release=900 fx=15:.35:.6,.5,.35,.05,1,.5,0 out_gain=0.5",
    ),
    (
        "Pluck",
        "Thumb piano",
        "a_position=.2 b_level=.0 b_octave=1 b_semi=5 b_position=0 noise_color=-.2 env3_attack=.5 env3_decay=45 m=3>8*.5 m=3>16*.18 f1_type=1 f1_cutoff=2400 f1_key=.5 env_attack=.5 env_decay=680 env_sustain=0 env_release=300 fx=1:.18:.4,.4,.5,.04,1,.5 out_gain=5",
    ),
    (
        "Pluck",
        "Harp",
        "a_position=.33 b_level=.25 b_octave=1 b_position=.25 f1_type=2 f1_cutoff=900 f1_key=.7 env2_attack=.5 env2_decay=350 env2_sustain=0 m=2>17*.35 m=8>17*.15 env_attack=1 env_decay=1900 env_sustain=0 env_release=900 fx=15:.28:.6,.5,.4,.06,1,.5,0 out_gain=1.7",
    ),
    (
        "Pluck",
        "Muted guitar",
        "a_position=.5 b_level=.3 b_octave=0 b_fine=6 b_position=.95 f1_type=2 f1_cutoff=420 f1_reso=.2 f1_key=.6 env2_attack=.5 env2_decay=70 env2_sustain=0 m=2>17*.42 m=8>17*.2 env_attack=.5 env_decay=230 env_sustain=0 env_release=90 fx=11:.3:.5,.4 fx=1:.1:.35,.3,.5,.04,1,.5 out_gain=1.4",
    ),
    (
        "Pluck",
        "Echo pluck",
        "a_position=.55 a_unison=3 a_detune=11 f1_type=2 f1_cutoff=500 f1_reso=.35 f1_key=.5 env2_attack=.5 env2_decay=170 env2_sustain=0 m=2>17*.5 env_attack=.5 env_decay=320 env_sustain=0 env_release=200 fx=2:.42:.5,.5,.5,.6,.5,.533 fx=1:.16:.5,.45,.5,.05,1,.5 out_gain=4.8",
    ),
    // ---- effects
    (
        "Effect",
        "Rising noise",
        "a_level=0 noise_level=.7 f1_type=5 f1_cutoff=260 f1_reso=.35 rise_time=4000 m=30>17*.65 m=30>29*.3 env_attack=600 env_sustain=1 env_release=500 fx=1:.3:.6,.5,.4,.05,1,.5 out_gain=10.5",
    ),
    (
        "Effect",
        "Laser zap",
        "a_position=.5 env2_attack=.5 env2_decay=190 env2_sustain=0 m=2>31*.75 f1_type=1 f1_cutoff=9000 env_attack=.5 env_decay=260 env_sustain=0 env_release=120 fx=2:.3:.5,.5,.4,.6,.5,.4 out_gain=6.2",
    ),
    (
        "Effect",
        "Wind",
        "a_level=0 noise_level=.7 noise_color=-.3 f1_type=5 f1_cutoff=650 f1_reso=.6 lfo1_shape=6 lfo1_rate=.45 lfo1_mode=0 m=4>17*.3 lfo2_shape=6 lfo2_rate=.3 lfo2_mode=0 m=5>30*.5 env_attack=900 env_sustain=1 env_release=1500 fx=15:.3:.8,.6,.5,.05,1,.5,.2 out_gain=9.8",
    ),
];

/// Drum kits, besides the plain one: made of the same drums, tuned and treated.
pub const KITS: &[(&str, &str)] = &[
    (
        "Deep",
        "all.tune=-3 kick.tune=-5 kick.level=2 kick.tone=.35 snare.tune=-4 snare.decay=.5 all.cutoff=9000 all.filter=1 closedhat.level=-3 openhat.level=-3 kick.filter=0 volume=-0.8",
    ),
    (
        "Tight",
        "all.decay=.16 kick.decay=.2 kick.snap=.75 snare.tune=2 snare.snap=.8 closedhat.decay=.05 openhat.decay=.14 all.tone=.6 crash.decay=.7 ride.decay=.4 volume=0.5",
    ),
    (
        "Crunchy",
        "all.drive=11 kick.drive=15 snare.drive=16 all.level=-4 all.tone=.65 closedhat.drive=6 openhat.drive=6 kick.snap=.7 volume=-3.3",
    ),
    (
        "Dusty",
        "all.filter=1 all.cutoff=3800 all.tune=-2 all.drive=6 all.decay=.35 all.level=-1 kick.cutoff=2200 closedhat.cutoff=5200 openhat.cutoff=5200 snare.cutoff=4200 swing=.5 volume=-0.3",
    ),
    (
        "Bright",
        "all.tune=3 all.tone=.75 all.snap=.7 kick.tune=1 snare.tune=4 all.filter=2 all.cutoff=120 kick.filter=0 lowtom.filter=0 closedhat.level=-2 openhat.level=-2 volume=-0.3",
    ),
];

fn short(name: &str) -> String {
    name.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_lowercase()
}

/// A line's parameters, spelled out.
fn read(line: &str, kit: bool) -> Vec<(String, f32)> {
    let mut out: Vec<(String, f32)> = Vec::new();
    let (mut mods, mut fx) = (0, 0);
    let num = |s: &str| s.parse::<f32>().unwrap_or_else(|_| panic!("a sound's value: {s}"));
    let put = |out: &mut Vec<(String, f32)>, id: String, v: f32| match out.iter_mut().find(|x| x.0 == id) {
        Some(x) => x.1 = v,
        None => out.push((id, v)),
    };
    for word in line.split_whitespace() {
        let (id, v) = word.split_once('=').expect("id=value");
        match id {
            "m" => {
                mods += 1;
                let (from, rest) = v.split_once('>').expect("from>to");
                let (to, by) = rest.split_once('*').expect("to*by");
                for (what, v) in [("source", from), ("dest", to), ("amount", by)] {
                    put(&mut out, format!("mod{mods}_{what}"), num(v));
                }
            }
            "fx" => {
                fx += 1;
                let mut parts = v.split(':');
                put(&mut out, format!("fx{fx}_type"), num(parts.next().unwrap()));
                put(&mut out, format!("fx{fx}_mix"), num(parts.next().unwrap()));
                for (k, v) in parts.next().unwrap_or("").split(',').filter(|v| !v.is_empty()).enumerate() {
                    put(&mut out, format!("fx{fx}_{}", (b'a' + k as u8) as char), num(v));
                }
            }
            _ if kit && id.contains('.') => {
                let (pad, what) = id.split_once('.').unwrap();
                let pads = crate::instrument::kit_pads();
                for (i, (_, name)) in pads.iter().enumerate() {
                    if pad == "all" || short(name) == pad {
                        put(&mut out, format!("pad{}.{what}", i + 1), num(v));
                    }
                }
            }
            _ => put(&mut out, id.to_string(), num(v)),
        }
    }
    out
}

type Values = HashMap<String, f32>;

fn all() -> &'static HashMap<(bool, String), (Vec<(String, f32)>, Values)> {
    static ALL: OnceLock<HashMap<(bool, String), (Vec<(String, f32)>, Values)>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut all = HashMap::new();
        let mut add = |kit: bool, name: &str, v: Vec<(String, f32)>| {
            let map = v.iter().cloned().collect();
            all.insert((kit, name.to_string()), (v, map));
        };
        for (_, name, line) in SYNTH {
            add(false, name, read(line, false));
        }
        for (name, line) in KITS {
            add(true, name, read(line, true));
        }
        for (name, json) in crate::instrument::PRISM_PATCHES {
            let v = serde_json::from_str::<serde_json::Value>(json).unwrap_or_default();
            let values = v.get("values").and_then(|v| v.as_object()).cloned().unwrap_or_default();
            add(false, name, values.iter().filter_map(|(k, v)| Some((k.clone(), v.as_f64()? as f32))).collect());
        }
        all
    })
}

fn of(inst: &Instrument) -> Option<&'static (Vec<(String, f32)>, Values)> {
    match inst {
        Instrument::Prism { patch: Some(p), .. } => all().get(&(false, p.clone())),
        Instrument::Kit { name: Some(n), .. } => all().get(&(true, n.clone())),
        _ => None,
    }
}

/// What an instrument's named sound sets, before anything's been turned.
pub fn values(inst: &Instrument) -> &'static [(String, f32)] {
    of(inst).map(|v| v.0.as_slice()).unwrap_or(&[])
}

/// Where one of its controls is before it's been turned, if its sound says.
pub fn resting(inst: &Instrument, id: &str) -> Option<f32> {
    if let Instrument::Sampler { instrument, .. } = inst {
        return crate::instrument::factory_value(instrument, id);
    }
    of(inst)?.1.get(id).copied()
}

/// What kind of sound a patch is.
pub fn group(patch: Option<&str>) -> &'static str {
    match patch {
        Some("Reese" | "Wobble") => "Bass",
        Some("Glass pad") => "Pad",
        Some("Wide saws") => "Lead",
        Some("Pluck") => "Pluck",
        Some("Comb bell") => "Keys",
        Some(p) => SYNTH.iter().find(|s| s.1 == p).map_or("Synth", |s| s.0),
        None => "Synth",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sound_sets_real_controls() {
        let check = |i: &Instrument, name: &str| {
            assert!(!values(i).is_empty(), "{name}");
            for (id, v) in values(i) {
                let p = crate::params::instrument(i).iter().find(|p| p.id == *id);
                let p = p.unwrap_or_else(|| panic!("{name}: there's no {id}"));
                assert!((p.min..=p.max).contains(v), "{name}: {id} {v} isn't in {}..{}", p.min, p.max);
            }
        };
        let mut seen = std::collections::HashSet::new();
        for (g, n, _) in SYNTH {
            assert!(GROUPS.contains(g) && seen.insert(n), "{n}");
            check(&Instrument::prism(Some(n)), n);
        }
        for (n, line) in KITS {
            check(&Instrument::drums(n), n);
            // every pad it names is one
            for w in line.split_whitespace().filter_map(|w| w.split_once('.')).map(|w| w.0) {
                assert!(
                    w == "all"
                        || !w.chars().all(|c| c.is_alphabetic())
                        || crate::instrument::kit_pads().iter().any(|p| short(&p.1) == w),
                    "{n}: no pad {w}"
                );
            }
        }
    }

    #[test]
    fn a_sounds_own_values_are_where_it_starts() {
        let mut g = Instrument::prism(Some("Glass pad"));
        assert_eq!(g.at("f1_cutoff", 2000.0), 3000.0);
        g.set_value("f1_cutoff", 500.0);
        assert_eq!(g.at("f1_cutoff", 2000.0), 500.0);
        assert_eq!(Instrument::prism(None).at("f1_cutoff", 2000.0), 2000.0);
    }
}
