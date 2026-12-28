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
pub const GROUPS: [&str; 14] = [
    "Bass", "Keys", "Pad", "Lead", "Pluck", "Effect", "Drums", "Synth", "Strings", "Wind", "Organ", "Struck",
    "Animals", "Drone",
];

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
    (
        "Bass",
        "Square bass",
        "a_octave=-1 a_position=.75 f1_type=2 f1_cutoff=700 f1_reso=.1 f1_key=.4 env_attack=1 env_decay=600 env_sustain=.7 env_release=90 out_gain=4.6",
    ),
    (
        "Bass",
        "Plucked upright",
        "a_octave=-1 a_position=.22 noise_level=.0 noise_color=-.3 env2_attack=.5 env2_decay=45 env2_sustain=0 m=2>16*.12 m=2>31*.02 f1_type=1 f1_cutoff=850 f1_key=.4 env_attack=1 env_decay=1100 env_sustain=.08 env_release=160 fx=1:.08:.3,.25,.6,.03,.6,.6 out_gain=9.8",
    ),
    (
        "Bass",
        "Metal bass",
        "a_octave=-1 a_position=.1 a_warp_mode=10 a_warp=.15 a_warp_src=1 b_level=0 b_octave=0 b_semi=7 b_position=0 env2_attack=.5 env2_decay=320 env2_sustain=.2 m=2>5*.4 m=8>5*.15 sub_level=.45 f1_type=2 f1_cutoff=3200 env_attack=1 env_sustain=.7 env_release=100 fx=9:.35:.35,.375,0,.75,.5,.6 out_gain=5.1",
    ),
    (
        "Bass",
        "Hollow bass",
        "a_octave=-1 a_position=.74 a_warp_mode=17 a_warp=.4 b_level=.35 b_octave=-1 b_position=0 f1_type=6 f1_cutoff=520 f1_reso=.5 f2_type=2 f2_cutoff=1500 env_attack=2 env_sustain=.8 env_release=110 out_gain=5.5",
    ),
    (
        "Bass",
        "Dirty wobble",
        "a_octave=-1 a_position=.6 a_unison=3 a_detune=12 a_width=.5 sub_level=.55 f1_type=2 f1_cutoff=320 f1_reso=.5 f1_drive=.6 lfo1_sync=8 lfo1_shape=1 m=4>17*.42 lfo2_sync=9 m=5>4*.15 env_attack=2 env_sustain=.9 env_release=90 fx=9:.6:.5,.5,0,.7,.5,.55 out_gain=5",
    ),
    (
        "Bass",
        "Talking bass",
        "a_octave=-1 a_position=.55 a_unison=2 a_detune=8 sub_level=.5 f1_type=13 f1_cutoff=700 f1_reso=.6 f1_var=.2 lfo1_sync=9 m=4>42*.5 f1_drive=.4 env_attack=3 env_sustain=.9 env_release=100 fx=9:.4:.35,.125,0,.8,.5,.6 out_gain=3.7",
    ),
    (
        "Bass",
        "Stacked bass",
        "a_octave=-1 a_position=.5 a_unison=3 a_detune=6 a_stack=1 a_width=.6 sub_level=.35 f1_type=2 f1_cutoff=900 f1_reso=.2 env2_attack=1 env2_decay=280 env2_sustain=.3 m=2>17*.3 env_attack=1 env_sustain=.8 env_release=110 out_gain=5",
    ),
    (
        "Bass",
        "Gliding sub",
        "a_octave=-1 a_position=.12 sub_level=.3 f1_type=1 f1_cutoff=700 env_attack=6 env_decay=2400 env_sustain=.4 env_release=350 play_mode=2 glide=190 fx=9:.5:.45,.125,0,.6,.5,.6 out_gain=4.6",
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
    (
        "Keys",
        "Glass keys",
        "a_position=0 a_warp_mode=10 a_warp=.08 a_warp_src=1 b_level=0 b_octave=1 b_semi=7 b_position=0 env2_attack=.5 env2_decay=1300 env2_sustain=.1 m=2>5*.16 m=8>5*.1 c_level=.18 c_octave=2 c_position=0 env_attack=1 env_decay=2400 env_sustain=.15 env_release=700 fx=11:.45:.5,.4 fx=15:.25:.6,.5,.4,.06,1,.5,.1 out_gain=-6.1",
    ),
    (
        "Keys",
        "Dusty piano",
        "a_position=.3 b_level=.3 b_octave=1 b_position=.1 b_fine=5 noise_level=.03 noise_color=-.5 f1_type=2 f1_cutoff=700 f1_key=.6 env2_attack=.5 env2_decay=420 env2_sustain=.1 m=2>17*.25 m=8>17*.2 lfo1_rate=.8 lfo1_shape=6 m=4>31*.004 env_attack=1 env_decay=1500 env_sustain=.12 env_release=260 fx=9:.3:.2,.125,.2,.6,.5,.667 fx=1:.15:.4,.35,.6,.05,1,.5 out_gain=3.1",
    ),
    (
        "Keys",
        "Dance piano",
        "a_position=.42 b_level=.45 b_octave=1 b_position=.4 c_level=.2 c_octave=2 c_position=.2 f1_type=1 f1_cutoff=3600 f1_key=.4 env2_attack=.5 env2_decay=260 env2_sustain=.2 m=2>17*.18 m=8>17*.15 env_attack=.5 env_decay=1100 env_sustain=.2 env_release=180 fx=3:.25:.4,.2,.4,0,.9,.5 fx=1:.14:.4,.35,.4,.04,1,.5 out_gain=2.7",
    ),
    (
        "Keys",
        "Tremolo keys",
        "a_position=.08 b_level=.25 b_octave=1 b_position=0 f1_type=1 f1_cutoff=2200 f1_key=.4 lfo1_rate=5.2 m=4>29*.4 env_attack=1 env_decay=2200 env_sustain=.35 env_release=320 fx=9:.25:.25,0,0,.8,.5,.667 fx=1:.18:.45,.4,.5,.06,1,.5 out_gain=-2",
    ),
    (
        "Keys",
        "Accordion",
        "a_position=.6 a_unison=2 a_detune=14 a_width=.6 b_level=.45 b_octave=1 b_position=.7 f1_type=1 f1_cutoff=3200 f1_key=.2 lfo1_rate=5.6 lfo1_rise=500 m=4>29*.05 env_attack=45 env_sustain=.95 env_release=90 fx=1:.12:.35,.3,.5,.04,1,.5 out_gain=-4.3",
    ),
    (
        "Keys",
        "Vibraphone",
        "a_position=0 b_level=.0 b_octave=2 b_position=0 env3_attack=.5 env3_decay=220 m=3>8*.35 lfo1_rate=4.2 m=4>29*.3 env_attack=1 env_decay=2600 env_sustain=0 env_release=900 fx=1:.22:.5,.45,.4,.05,1,.5 out_gain=-1.9",
    ),
    (
        "Keys",
        "Tubular bells",
        "a_position=0 a_warp_mode=10 a_warp=.2 a_warp_src=1 b_level=0 b_octave=1 b_semi=6 b_fine=-20 b_position=0 env2_attack=.5 env2_decay=2600 env2_sustain=0 m=2>5*.25 c_level=.22 c_octave=2 c_semi=3 c_position=0 env_attack=1 env_decay=4200 env_sustain=0 env_release=2600 fx=15:.4:.85,.65,.4,.08,1,.4,.1 out_gain=-2.6",
    ),
    (
        "Keys",
        "Game console",
        "a_position=.9 b_level=.35 b_octave=1 b_position=.75 f1_type=0 env_attack=.5 env_decay=300 env_sustain=.25 env_release=60 lfo1_rate=7 lfo1_rise=250 m=4>31*.003 fx=9:.35:.1,1,0,1,.5,.667 out_gain=1.5",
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
    (
        "Pad",
        "Solar wind",
        "a_position=.4 a_unison=6 a_detune=24 a_width=1.6 noise_level=.1 noise_color=.2 f1_type=5 f1_cutoff=1100 f1_reso=.25 lfo1_rate=.06 lfo1_mode=0 m=4>17*.35 lfo2_rate=.11 lfo2_mode=0 m=5>30*.5 env_attack=1400 env_sustain=.95 env_release=2600 fx=4:.35:.15,.5,.65,.4,.6 fx=15:.4:.85,.65,.45,.1,1,.5,.3 out_gain=5.7",
    ),
    (
        "Pad",
        "Velvet",
        "a_position=.25 a_unison=4 a_detune=10 a_width=1.1 b_level=.4 b_octave=-1 b_position=.25 b_unison=2 b_detune=8 f1_type=1 f1_cutoff=1500 f1_key=.3 lfo1_rate=.2 m=4>4*.06 env_attack=420 env_sustain=.9 env_release=1100 fx=3:.45:.3,.45,.5,0,.7,.6 fx=1:.25:.55,.5,.55,.07,1,.5 out_gain=-7.2",
    ),
    (
        "Pad",
        "Glacier",
        "a_position=.02 b_level=.35 b_octave=1 b_position=.02 b_fine=7 c_level=.25 c_octave=2 c_semi=2 c_position=0 lfo1_rate=.17 lfo1_mode=0 m=4>8*.25 lfo2_rate=.13 lfo2_mode=0 m=5>32*.2 env_attack=1300 env_sustain=.9 env_release=3200 fx=15:.55:.95,.72,.25,.12,1,.35,.6 out_gain=-12",
    ),
    (
        "Pad",
        "Film strings",
        "a_position=.5 a_unison=8 a_detune=24 a_width=1.6 b_level=.55 b_octave=-1 b_position=.5 b_unison=5 b_detune=17 c_level=.3 c_octave=1 c_position=.5 c_unison=4 c_detune=20 f1_type=1 f1_cutoff=2100 f1_key=.25 m=32>17*.4 lfo1_rate=4.9 lfo1_rise=900 m=4>31*.003 env_attack=620 env_sustain=.95 env_release=1100 fx=15:.4:.8,.6,.5,.09,1,.5,.2 out_gain=-8",
    ),
    (
        "Pad",
        "Underwater",
        "a_position=.35 a_unison=4 a_detune=14 a_width=1.3 f1_type=2 f1_cutoff=420 f1_reso=.4 lfo1_rate=.35 lfo1_shape=6 lfo1_mode=0 m=4>17*.22 lfo2_rate=.6 m=5>31*.004 env_attack=500 env_sustain=.9 env_release=1500 fx=5:.5:.3,.7,.55,.35,.4,.7 fx=1:.35:.7,.6,.7,.08,1,.5 out_gain=-8.3",
    ),
    (
        "Pad",
        "Pulsing pad",
        "a_position=.5 a_unison=5 a_detune=15 a_width=1.3 b_level=.35 b_octave=1 b_position=.4 f1_type=2 f1_cutoff=1300 f1_reso=.25 lfo1_sync=6 lfo1_shape=3 lfo1_smooth=.25 m=4>29*.75 env_attack=120 env_sustain=.9 env_release=700 fx=2:.3:.5,.5,.45,.55,.5,.533 fx=1:.25:.6,.5,.5,.06,1,.5 out_gain=-4.7",
    ),
    (
        "Pad",
        "Old tape",
        "a_position=.45 a_unison=3 a_detune=12 b_level=.4 b_octave=-1 b_position=.4 noise_level=.03 noise_color=-.4 f1_type=1 f1_cutoff=1200 lfo1_rate=.55 lfo1_shape=6 lfo1_mode=0 m=4>31*.008 lfo2_rate=5.5 m=5>31*.001 env_attack=160 env_sustain=.85 env_release=800 fx=9:.4:.3,.125,.3,.5,.5,.667 fx=3:.3:.25,.4,.5,0,.5,.5 fx=1:.2:.5,.45,.6,.06,1,.5 out_gain=-4.4",
    ),
    (
        "Pad",
        "Brass swell",
        "a_position=.5 a_unison=5 a_detune=13 a_width=1.1 b_level=.5 b_octave=-1 b_position=.5 b_unison=3 b_detune=10 f1_type=2 f1_cutoff=350 f1_reso=.12 f1_key=.4 env2_attack=1100 env2_decay=1500 env2_sustain=.75 m=2>17*.45 env_attack=350 env_sustain=.95 env_release=700 fx=15:.3:.65,.55,.5,.08,1,.5,.1 out_gain=-5.9",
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
    (
        "Lead",
        "Hyper lead",
        "a_position=.5 a_unison=9 a_detune=26 a_width=1.4 b_level=.5 b_octave=1 b_position=.5 b_unison=5 b_detune=20 f1_type=3 f1_cutoff=160 f1_reso=.1 f2_type=1 f2_cutoff=9000 env_attack=2 env_sustain=.85 env_release=200 fx=2:.18:.5,.5,.3,.6,.5,.533 fx=1:.2:.55,.45,.45,.06,1,.5 out_gain=-2.1",
    ),
    (
        "Lead",
        "Saw solo",
        "a_position=.5 b_level=.5 b_octave=0 b_fine=7 b_position=.5 f1_type=14 f1_cutoff=2400 f1_reso=.3 f1_key=.5 f1_drive=.3 env2_attack=5 env2_decay=500 env2_sustain=.5 m=2>17*.2 lfo1_rate=5.5 lfo1_rise=550 m=4>31*.006 env_attack=4 env_sustain=.85 env_release=140 play_mode=2 glide=60 fx=2:.2:.5,.5,.35,.55,.5,.6 fx=1:.12:.5,.4,.5,.06,1,.5 out_gain=6",
    ),
    (
        "Lead",
        "Theremin",
        "a_position=.04 lfo1_rate=5.8 lfo1_rise=350 m=4>31*.011 m=4>29*.08 env_attack=90 env_sustain=.95 env_release=220 play_mode=2 glide=240 fx=1:.3:.6,.5,.45,.08,1,.5 out_gain=0.2",
    ),
    (
        "Lead",
        "Harmonica",
        "a_position=.82 noise_level=.05 noise_color=.2 f1_type=5 f1_cutoff=1500 f1_reso=.15 f1_key=.5 lfo1_rate=5.3 lfo1_rise=450 m=4>29*.18 m=4>31*.003 env_attack=40 env_sustain=.9 env_release=100 fx=9:.3:.25,0,0,.85,.5,.667 fx=1:.16:.45,.4,.5,.05,1,.5 out_gain=6.1",
    ),
    (
        "Lead",
        "Violin",
        "a_position=.52 b_level=.2 b_octave=1 b_position=.5 f1_type=11 f1_cutoff=1900 f1_reso=.35 f2_type=1 f2_cutoff=4200 f2_key=.3 noise_level=.02 noise_color=.4 lfo1_rate=5.7 lfo1_rise=450 m=4>31*.006 env_attack=95 env_sustain=.92 env_release=170 play_mode=2 glide=45 fx=15:.25:.55,.45,.45,.06,1,.5,.05 out_gain=0.9",
    ),
    (
        "Lead",
        "Broken robot",
        "a_position=.75 a_warp_mode=7 a_warp=.45 lfo1_sync=3 lfo1_shape=5 m=4>5*.4 f1_type=6 f1_cutoff=1400 f1_reso=.5 lfo2_sync=6 lfo2_shape=4 m=5>17*.3 env_attack=.5 env_sustain=.8 env_release=70 fx=9:.5:.3,.875,0,.85,.5,.6 fx=12:.25:.55,.2,.5 out_gain=-1",
    ),
    (
        "Lead",
        "Clarinet",
        "a_position=.74 b_level=.0 noise_level=.04 noise_color=0 f1_type=2 f1_cutoff=1500 f1_reso=.05 f1_key=.6 lfo1_rate=4.8 lfo1_rise=800 m=4>31*.002 env_attack=48 env_sustain=.92 env_release=120 fx=1:.2:.5,.42,.45,.07,1,.5 out_gain=-4.6",
    ),
    (
        "Lead",
        "Vocal lead",
        "a_position=.5 a_unison=2 a_detune=8 f1_type=13 f1_cutoff=1000 f1_reso=.55 f1_var=.1 env2_attack=130 env2_decay=500 env2_sustain=.4 m=2>42*.5 lfo1_rate=5.4 lfo1_rise=400 m=4>31*.005 env_attack=20 env_sustain=.88 env_release=160 play_mode=2 glide=80 fx=2:.18:.5,.5,.3,.5,.5,.6 fx=1:.2:.5,.45,.5,.06,1,.5 out_gain=-4.4",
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
    (
        "Pluck",
        "Glass drops",
        "a_octave=1 a_position=0 a_warp_mode=10 a_warp=.0 a_warp_src=1 b_level=0 b_octave=2 b_semi=2 b_position=0 env2_attack=.5 env2_decay=90 env2_sustain=0 m=2>5*.35 env_attack=.5 env_decay=700 env_sustain=0 env_release=600 fx=2:.3:.5,.5,.45,.7,.5,.4 fx=15:.4:.75,.6,.3,.06,1,.4,.1 out_gain=0.3",
    ),
    (
        "Pluck",
        "Steel drum",
        "a_position=.05 a_warp_mode=10 a_warp=.1 a_warp_src=1 b_level=0 b_octave=1 b_position=0 c_level=.3 c_octave=1 c_semi=0 c_fine=9 c_position=.05 env2_attack=.5 env2_decay=160 env2_sustain=.15 m=2>5*.3 m=2>31*.006 env_attack=.5 env_decay=900 env_sustain=0 env_release=450 fx=1:.2:.5,.42,.4,.04,1,.5 out_gain=2.6",
    ),
    (
        "Pluck",
        "Koto",
        "a_position=.65 b_level=.2 b_octave=1 b_position=.5 f1_type=2 f1_cutoff=1300 f1_key=.6 f1_reso=.25 env2_attack=.5 env2_decay=120 env2_sustain=.1 m=2>17*.3 m=8>17*.15 env3_attack=.5 env3_decay=60 m=3>31*.012 env_attack=.5 env_decay=1200 env_sustain=0 env_release=350 fx=1:.18:.45,.4,.5,.05,1,.5 out_gain=0.5",
    ),
    (
        "Pluck",
        "Wooden block",
        "a_position=.18 b_level=.0 b_octave=2 b_semi=5 b_position=0 env3_attack=.5 env3_decay=25 m=3>8*.6 m=3>31*.03 f1_type=1 f1_cutoff=3000 f1_key=.4 env_attack=.5 env_decay=130 env_sustain=0 env_release=110 fx=1:.2:.35,.35,.5,.03,1,.5 out_gain=8.5",
    ),
    (
        "Pluck",
        "Trance pluck",
        "a_position=.5 a_unison=7 a_detune=20 a_width=1.4 b_level=.4 b_octave=1 b_position=.5 b_unison=3 b_detune=14 f1_type=2 f1_cutoff=600 f1_reso=.2 f1_key=.4 env2_attack=.5 env2_decay=230 env2_sustain=.05 m=2>17*.55 env_attack=.5 env_decay=420 env_sustain=.05 env_release=280 fx=2:.32:.5,.5,.45,.65,.5,.533 fx=1:.24:.6,.5,.45,.05,1,.5 out_gain=6.4",
    ),
    (
        "Pluck",
        "Bubble",
        "a_position=.03 env2_attack=.5 env2_decay=55 env2_sustain=0 m=2>31*-.22 f1_type=1 f1_cutoff=4000 env_attack=2 env_decay=170 env_sustain=0 env_release=120 fx=2:.28:.5,.5,.4,.6,.5,.4 fx=1:.2:.45,.4,.4,.04,1,.5 out_gain=8.3",
    ),
    (
        "Pluck",
        "Nylon guitar",
        "a_position=.28 b_level=.2 b_octave=1 b_position=.35 noise_level=.0 env3_attack=.5 env3_decay=30 m=3>16*.12 f1_type=2 f1_cutoff=850 f1_key=.6 f1_reso=.08 env2_attack=.5 env2_decay=260 env2_sustain=.05 m=2>17*.28 m=8>17*.2 env_attack=1 env_decay=1300 env_sustain=0 env_release=260 fx=1:.14:.4,.36,.5,.04,1,.5 out_gain=4.1",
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
    (
        "Effect",
        "Falling star",
        "a_position=.02 b_level=.3 b_octave=1 b_position=0 env2_attack=.5 env2_decay=1400 env2_sustain=0 m=2>31*.5 lfo1_rate=11 m=4>29*.4 env_attack=1 env_decay=1500 env_sustain=0 env_release=700 fx=2:.35:.5,.5,.5,.7,.5,.4 fx=15:.4:.85,.65,.3,.05,1,.5,.1 out_gain=-8.2",
    ),
    (
        "Effect",
        "Deep impact",
        "a_octave=-2 a_position=.05 noise_level=.0 noise_color=-.6 env2_attack=.5 env2_decay=130 env2_sustain=0 m=2>31*.4 env3_attack=.5 env3_decay=260 m=3>16*.6 f1_type=1 f1_cutoff=1500 env_attack=.5 env_decay=1500 env_sustain=0 env_release=900 fx=9:.5:.5,.125,0,.6,.5,.6 fx=15:.3:.9,.65,.6,.03,1,.6,.1 out_gain=-3.7",
    ),
    (
        "Effect",
        "Alarm",
        "a_position=.72 lfo1_rate=2.2 lfo1_shape=4 m=4>31*.06 f1_type=5 f1_cutoff=1400 f1_reso=.2 env_attack=2 env_sustain=1 env_release=60 fx=9:.3:.3,.25,0,.8,.5,.6 out_gain=-1.4",
    ),
    (
        "Effect",
        "Radio static",
        "a_level=.12 a_position=.95 a_warp_mode=7 a_warp=.6 noise_level=.5 noise_color=.2 lfo1_rate=9 lfo1_shape=5 lfo1_mode=0 m=4>16*.35 lfo2_rate=1.3 lfo2_shape=5 lfo2_mode=0 m=5>2*.2 f1_type=5 f1_cutoff=1900 f1_reso=.35 env_attack=20 env_sustain=1 env_release=120 fx=9:.5:.5,1,.3,.8,.5,.6 out_gain=10.1",
    ),
    (
        "Effect",
        "Helicopter",
        "a_level=.25 a_octave=-2 a_position=.8 noise_level=.6 noise_color=-.4 f1_type=1 f1_cutoff=900 lfo1_rate=11 lfo1_shape=3 lfo1_mode=0 m=4>29*.85 m=4>17*.2 env_attack=500 env_sustain=1 env_release=900 fx=1:.2:.6,.5,.6,.05,1,.5 out_gain=0.2",
    ),
];

/// Drum kits, besides the plain one: made of the same drums, tuned and treated.
pub const KITS: &[(&str, &str)] = &[
    // Recordings: real.rs
    ("Real drums", "all.decay=10 all.tune=0 all.vel_amp=.6 volume=6.5"),
    ("Real hand drums", "all.decay=10 all.tune=0 all.vel_amp=.6 volume=6.5"),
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
    (
        "Boomy",
        "kick.tune=-4 kick.decay=1.6 kick.level=3 boom.level=2 boom.tune=-2 snare.tune=-2 snare.snap=.35 snare.tone=.4 closedhat.decay=.06 closedhat.tone=.4 openhat.tone=.4 volume=-2.4",
    ),
    (
        "Robot",
        "all.filter=3 all.cutoff=1400 all.resonance=.45 all.drive=9 all.tune=5 kick.filter=1 kick.cutoff=1200 kick.tune=0 kick.drive=6 closedhat.cutoff=6500 openhat.cutoff=5200 snare.cutoff=1900 all.decay=.25 volume=-1.1",
    ),
    (
        "Quiet room",
        "all.filter=1 all.cutoff=2400 all.decay=.2 all.tune=1 all.snap=.15 all.tone=.2 all.vel_amp=1 kick.cutoff=900 kick.decay=.3 kick.tune=-1 closedhat.cutoff=5000 openhat.cutoff=5000 closedhat.level=-4 openhat.level=-5 crash.decay=.8 volume=3",
    ),
    (
        "Tiny",
        "all.tune=9 all.decay=.09 kick.tune=6 kick.decay=.12 all.filter=2 all.cutoff=300 kick.cutoff=70 all.snap=.8 snare.tune=8 volume=2.6",
    ),
    (
        "Heavy",
        "kick.drive=12 kick.tune=-2 kick.snap=.85 kick.tone=.7 snare.drive=12 snare.tune=-3 snare.tone=.7 snare.decay=.6 lowtom.drive=8 lowtom.tune=-4 midtom.drive=8 midtom.tune=-4 hightom.drive=8 hightom.tune=-4 closedhat.level=-2 crash.level=1 volume=-6.6",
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
/// A sound's settings, in order and by name.
type Sound = (Vec<(String, f32)>, Values);

/// The same for the DAW's own synths.
/// How much each is turned up or down (dB) so that, played one after another, none is a shock
/// beside the rest: measured, as the test `sounds_are_as_loud_as_each_other` does.
const LEVEL: &[(&str, f32)] = &[
    ("Deep sub", 3.0),
    ("Double bass", -4.5),
    ("Electric bass", -5.5),
    ("Gliding sub", 2.0),
    ("Growl machine", -2.0),
    ("Reese", 6.0),
    ("Hollow bass", 2.5),
    ("Metal bass", 3.0),
    ("Picked bass", -2.5),
    ("Round bass", 2.0),
    ("Solid bass", 2.5),
    ("Talking bass", 1.5),
    ("Wobble", 6.0),
    ("Angry machine", -4.0),
    ("Giant gong", -2.0),
    ("Comb bell", 6.0),
    ("Church bell", -2.5),
    ("Church organ", -2.0),
    ("Crystal keys", -6.0),
    ("Dance piano", 1.5),
    ("Dusty piano", 2.0),
    ("Electric keys", 2.0),
    ("Game console", 1.0),
    ("Glockenspiel", 3.0),
    ("Hammered dulcimer", 5.0),
    ("Metal organ", -6.5),
    ("Soft organ", -2.0),
    ("Suitcase piano", -1.5),
    ("Tubular bells", -2.5),
    ("Upright strings", 1.5),
    ("Vibraphone", 3.5),
    ("Bright lead", -2.5),
    ("Harmonica", -2.0),
    ("Hyper lead", -2.0),
    ("Vocal lead", -3.5),
    ("Wide saws", -1.5),
    ("Wire lead", -4.5),
    ("Bowed metal", -6.0),
    ("Bowed strings", 5.0),
    ("Dark drone", -2.0),
    ("Frozen lake", -4.5),
    ("Glass choir", -7.5),
    ("Glass pad", -2.0),
    ("Singing bowls", -4.0),
    ("Slow sweep", -1.5),
    ("Banjo", 1.0),
    ("Clay pots", 2.0),
    ("Harp", 2.5),
    ("Nylon guitar", 2.0),
    ("Pluck", 4.0),
    ("Steel drum", 2.0),
    ("Thumb piano", 1.0),
];

/// The same for a sound by its name.
fn level(name: &str) -> f32 {
    LEVEL.iter().find(|l| l.0 == name).map_or(0.0, |l| l.1)
}

/// The control that sets how loud an instrument is after everything else (dB).
fn loudness_of(inst: &Instrument) -> Option<(&'static str, &str)> {
    match inst {
        Instrument::Prism { patch: Some(p), .. } => Some(("out_gain", p)),
        Instrument::Own { sound: Some(s), .. } => Some(("volume", s)),
        _ => None,
    }
}

/// Keeps an instrument from before they were levelled as loud as it was.
pub fn as_loud_as_before(inst: &mut Instrument) {
    let Some((id, name)) = loudness_of(inst) else { return };
    let by = level(name);
    if by != 0.0 && inst.value(id).is_none() {
        let was = resting(inst, id).unwrap_or(0.0) - by;
        inst.set_value(id, was);
    }
}

/// A sound's settings, with its level.
fn levelled(id: &str, name: &str, mut v: Vec<(String, f32)>) -> Vec<(String, f32)> {
    let by = level(name);
    if by != 0.0 {
        match v.iter_mut().find(|x| x.0 == id) {
            Some(x) => x.1 += by,
            None => v.push((id.into(), by)),
        }
    }
    v
}

fn own() -> &'static HashMap<String, Sound> {
    static OWN: OnceLock<HashMap<String, Sound>> = OnceLock::new();
    OWN.get_or_init(|| {
        let all = crate::model::Synth::ALL.into_iter().flat_map(|s| s.sounds());
        all.map(|(_, name, line)| {
            let v: Vec<(String, f32)> = line
                .split_whitespace()
                .filter_map(|w| w.split_once('='))
                .filter_map(|(id, v)| Some((id.to_string(), v.parse().ok()?)))
                .collect();
            let v = levelled("volume", name, v);
            (name.to_string(), (v.clone(), v.into_iter().collect()))
        })
        .collect()
    })
}

fn all() -> &'static HashMap<(bool, String), Sound> {
    static ALL: OnceLock<HashMap<(bool, String), Sound>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut all = HashMap::new();
        let mut add = |kit: bool, name: &str, v: Vec<(String, f32)>| {
            let v = if kit { v } else { levelled("out_gain", name, v) };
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

fn of(inst: &Instrument) -> Option<&'static Sound> {
    match inst {
        Instrument::Prism { patch: Some(p), .. } => all().get(&(false, p.clone())),
        Instrument::Kit { name: Some(n), .. } => all().get(&(true, n.clone())),
        Instrument::Own { sound: Some(n), .. } => own().get(n),
        Instrument::Model { model, sound: Some(n), .. } => crate::models::sound(model, n),
        _ => None,
    }
}

/// What an instrument's named sound sets, before anything's been turned.
pub fn values(inst: &Instrument) -> &'static [(String, f32)] {
    of(inst).map(|v| v.0.as_slice()).unwrap_or(&[])
}

/// Where one of its controls is before it's been turned, if its sound says.
pub fn resting(inst: &Instrument, id: &str) -> Option<f32> {
    if let Instrument::Sampler { instrument, sample, .. } = inst {
        if sample.is_some() {
            return None;
        }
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
    fn every_level_is_for_a_sound() {
        for (name, _) in LEVEL {
            let known = SYNTH.iter().any(|s| s.1 == *name)
                || crate::instrument::PRISM_PATCHES.iter().any(|p| p.0 == *name)
                || Instrument::own(name).is_some();
            assert!(known, "{name}");
        }
    }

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
        for synth in crate::model::Synth::ALL {
            for (g, n, line) in synth.sounds() {
                assert!(GROUPS.contains(g) && seen.insert(n), "{n}");
                let i = Instrument::own(n).unwrap();
                check(&i, n);
                // Every word of it's understood; and there's its level, if it doesn't set its own.
                let more = (level(n) != 0.0 && !line.contains("volume=")) as usize;
                assert_eq!(values(&i).len(), line.split_whitespace().count() + more, "{n}");
            }
        }
        for (n, line) in KITS {
            check(&Instrument::drums(n), n);
            // Every pad it names is one.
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
