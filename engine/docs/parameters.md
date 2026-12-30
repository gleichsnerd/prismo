# Prismo Engine parameters

Generated from the engine by `make docs` (Prismo Engine 1.3.0, 856 parameters).
Set them by id: `prismo_set_by_id(p, "f1_cutoff", 800)` in C, `synth["f1_cutoff"] = 800` in Python.
Stepped parameters list their choices; set those by name with `prismo_set_choice` / `synth.choose`.

Numbered families (LFO 1-10, MOD 1-64, FX 1-12) are listed once, for their first member.

## Oscillator A

| id | label | range | default | unit / choices |
|---|---|---|---|---|
| `a_level` | A LEVEL | 0 – 1 | 0.8 |  |
| `a_octave` | A OCTAVE | -4 – 4 | 0 |  |
| `a_semi` | A SEMI | -12 – 12 | 0 | st |
| `a_fine` | A FINE | -100 – 100 | 0 | ct |
| `a_position` | A POSITION | 0 – 1 | 0 |  |
| `a_warp` | A WARP | -1 – 1 | 0 |  |
| `a_unison` | A UNISON | 1 – 16 | 1 |  |
| `a_detune` | A DETUNE | 0 – 200 | 15 | ct |
| `a_width` | A WIDTH | 0 – 2 | 0.8 |  |
| `a_pan` | A PAN | -1 – 1 | 0 |  |
| `a_phase` | A PHASE | 0 – 1 | 0 |  |
| `a_random` | A RANDOM | 0 – 1 | 1 |  |
| `a_warp_mode` | A WARP MODE | 0-18 | 1 | 19 choices: OFF, BEND, SYNC, PWM, ASYM, MIRROR … (see below) |
| `a_warp2` | A WARP 2 | -1 – 1 | 0 |  |
| `a_warp2_mode` | A WARP 2 MODE | 0-18 | 0 | 19 choices: OFF, BEND, SYNC, PWM, ASYM, MIRROR … (see below) |
| `a_warp_src` | A WARP SOURCE | 0-6 | 1 | A, B, C, SUB, NOISE, F1, F2 |
| `a_blend` | A BLEND | 0 – 1 | 0.5 |  |
| `a_type` | A TYPE | 0-3 | 0 | WAVETABLE, SAMPLE, GRANULAR, SPECTRAL |
| `a_route` | A ROUTE | 0-4 | 2 | F1, F2, FILTERS, DIRECT, NONE |
| `a_start` | A START | 0 – 1 | 0 |  |
| `a_loop` | A LOOP | 0-2 | 0 | OFF, ON, BOUNCE |
| `a_loop_start` | A LOOP START | 0 – 1 | 0 |  |
| `a_loop_end` | A LOOP END | 0 – 1 | 1 |  |
| `a_keytrack` | A KEYTRACK | 0-1 | 1 | OFF, ON |
| `a_key_lo` | A KEY LOW | 0 – 127 | 0 | note |
| `a_key_hi` | A KEY HIGH | 0 – 127 | 127 | note |
| `a_smp_random` | A START RANDOM | 0 – 1 | 0 |  |
| `a_scan` | A SCAN | -2 – 2 | 0 | x |
| `a_balance` | A BALANCE | 0 – 1 | 0.5 |  |
| `a_stack` | A STACK | 0-8 | 0 | DETUNE, OCTAVES, FIFTHS, MAJOR, MINOR, SUS4, MAJ7, MIN7, POWER |
| `a_spread` | A SPREAD | 0.5 – 3 | 1 | x |
| `a_bus1` | A > BUS 1 | 0 – 1 | 0 |  |
| `a_bus2` | A > BUS 2 | 0 – 1 | 0 |  |
| `a_morph` | A MORPH | 0 – 1 | 0 |  |

## Oscillator B

| id | label | range | default | unit / choices |
|---|---|---|---|---|
| `b_level` | B LEVEL | 0 – 1 | 0 |  |
| `b_octave` | B OCTAVE | -4 – 4 | 0 |  |
| `b_semi` | B SEMI | -12 – 12 | 0 | st |
| `b_fine` | B FINE | -100 – 100 | 0 | ct |
| `b_position` | B POSITION | 0 – 1 | 0 |  |
| `b_warp` | B WARP | -1 – 1 | 0 |  |
| `b_unison` | B UNISON | 1 – 16 | 1 |  |
| `b_detune` | B DETUNE | 0 – 200 | 15 | ct |
| `b_width` | B WIDTH | 0 – 2 | 0.8 |  |
| `b_pan` | B PAN | -1 – 1 | 0 |  |
| `b_phase` | B PHASE | 0 – 1 | 0 |  |
| `b_random` | B RANDOM | 0 – 1 | 1 |  |
| `b_warp_mode` | B WARP MODE | 0-18 | 1 | 19 choices: OFF, BEND, SYNC, PWM, ASYM, MIRROR … (see below) |
| `b_warp2` | B WARP 2 | -1 – 1 | 0 |  |
| `b_warp2_mode` | B WARP 2 MODE | 0-18 | 0 | 19 choices: OFF, BEND, SYNC, PWM, ASYM, MIRROR … (see below) |
| `b_warp_src` | B WARP SOURCE | 0-6 | 0 | A, B, C, SUB, NOISE, F1, F2 |
| `b_blend` | B BLEND | 0 – 1 | 0.5 |  |
| `b_type` | B TYPE | 0-3 | 0 | WAVETABLE, SAMPLE, GRANULAR, SPECTRAL |
| `b_route` | B ROUTE | 0-4 | 2 | F1, F2, FILTERS, DIRECT, NONE |
| `b_start` | B START | 0 – 1 | 0 |  |
| `b_loop` | B LOOP | 0-2 | 0 | OFF, ON, BOUNCE |
| `b_loop_start` | B LOOP START | 0 – 1 | 0 |  |
| `b_loop_end` | B LOOP END | 0 – 1 | 1 |  |
| `b_keytrack` | B KEYTRACK | 0-1 | 1 | OFF, ON |
| `b_key_lo` | B KEY LOW | 0 – 127 | 0 | note |
| `b_key_hi` | B KEY HIGH | 0 – 127 | 127 | note |
| `b_smp_random` | B START RANDOM | 0 – 1 | 0 |  |
| `b_scan` | B SCAN | -2 – 2 | 0 | x |
| `b_balance` | B BALANCE | 0 – 1 | 0.5 |  |
| `b_stack` | B STACK | 0-8 | 0 | DETUNE, OCTAVES, FIFTHS, MAJOR, MINOR, SUS4, MAJ7, MIN7, POWER |
| `b_spread` | B SPREAD | 0.5 – 3 | 1 | x |
| `b_bus1` | B > BUS 1 | 0 – 1 | 0 |  |
| `b_bus2` | B > BUS 2 | 0 – 1 | 0 |  |
| `b_morph` | B MORPH | 0 – 1 | 0 |  |

## Oscillator C

| id | label | range | default | unit / choices |
|---|---|---|---|---|
| `c_level` | C LEVEL | 0 – 1 | 0 |  |
| `c_octave` | C OCTAVE | -4 – 4 | 0 |  |
| `c_semi` | C SEMI | -12 – 12 | 0 | st |
| `c_fine` | C FINE | -100 – 100 | 0 | ct |
| `c_position` | C POSITION | 0 – 1 | 0 |  |
| `c_warp` | C WARP | -1 – 1 | 0 |  |
| `c_unison` | C UNISON | 1 – 16 | 1 |  |
| `c_detune` | C DETUNE | 0 – 200 | 15 | ct |
| `c_width` | C WIDTH | 0 – 2 | 0.8 |  |
| `c_pan` | C PAN | -1 – 1 | 0 |  |
| `c_phase` | C PHASE | 0 – 1 | 0 |  |
| `c_random` | C RANDOM | 0 – 1 | 1 |  |
| `c_warp_mode` | C WARP MODE | 0-18 | 1 | 19 choices: OFF, BEND, SYNC, PWM, ASYM, MIRROR … (see below) |
| `c_warp2` | C WARP 2 | -1 – 1 | 0 |  |
| `c_warp2_mode` | C WARP 2 MODE | 0-18 | 0 | 19 choices: OFF, BEND, SYNC, PWM, ASYM, MIRROR … (see below) |
| `c_warp_src` | C WARP SOURCE | 0-6 | 0 | A, B, C, SUB, NOISE, F1, F2 |
| `c_blend` | C BLEND | 0 – 1 | 0.5 |  |
| `c_type` | C TYPE | 0-3 | 0 | WAVETABLE, SAMPLE, GRANULAR, SPECTRAL |
| `c_route` | C ROUTE | 0-4 | 2 | F1, F2, FILTERS, DIRECT, NONE |
| `c_start` | C START | 0 – 1 | 0 |  |
| `c_loop` | C LOOP | 0-2 | 0 | OFF, ON, BOUNCE |
| `c_loop_start` | C LOOP START | 0 – 1 | 0 |  |
| `c_loop_end` | C LOOP END | 0 – 1 | 1 |  |
| `c_keytrack` | C KEYTRACK | 0-1 | 1 | OFF, ON |
| `c_key_lo` | C KEY LOW | 0 – 127 | 0 | note |
| `c_key_hi` | C KEY HIGH | 0 – 127 | 127 | note |
| `c_smp_random` | C START RANDOM | 0 – 1 | 0 |  |
| `c_scan` | C SCAN | -2 – 2 | 0 | x |
| `c_balance` | C BALANCE | 0 – 1 | 0.5 |  |
| `c_stack` | C STACK | 0-8 | 0 | DETUNE, OCTAVES, FIFTHS, MAJOR, MINOR, SUS4, MAJ7, MIN7, POWER |
| `c_spread` | C SPREAD | 0.5 – 3 | 1 | x |
| `c_bus1` | C > BUS 1 | 0 – 1 | 0 |  |
| `c_bus2` | C > BUS 2 | 0 – 1 | 0 |  |
| `c_morph` | C MORPH | 0 – 1 | 0 |  |

## Sub

| id | label | range | default | unit / choices |
|---|---|---|---|---|
| `sub_level` | SUB LEVEL | 0 – 1 | 0 |  |
| `sub_octave` | SUB OCTAVE | 0-4 | 1 | -2, -1, 0, +1, +2 |
| `sub_shape` | SUB SHAPE | 0-3 | 0 | SINE, TRIANGLE, SAW, SQUARE |
| `sub_route` | SUB ROUTE | 0-4 | 2 | F1, F2, FILTERS, DIRECT, NONE |
| `sub_balance` | SUB BALANCE | 0 – 1 | 0.5 |  |
| `sub_follow` | SUB FOLLOW | 0-1 | 0 | OSC A, KEY |
| `sub_bus1` | SUB > BUS 1 | 0 – 1 | 0 |  |
| `sub_bus2` | SUB > BUS 2 | 0 – 1 | 0 |  |

## Noise

| id | label | range | default | unit / choices |
|---|---|---|---|---|
| `noise_level` | NOISE LEVEL | 0 – 1 | 0 |  |
| `noise_color` | NOISE COLOR | -1 – 1 | 0 |  |
| `noise_type` | NOISE TYPE | 0-1 | 0 | WHITE, SAMPLE |
| `noise_pitch` | NOISE PITCH | 0-1 | 0 | OFF, ON |
| `noise_route` | NOISE ROUTE | 0-4 | 2 | F1, F2, FILTERS, DIRECT, NONE |
| `noise_phase` | NOISE PHASE | 0 – 1 | 0 |  |
| `noise_random` | NOISE RANDOM | 0 – 1 | 1 |  |
| `noise_balance` | NOISE BALANCE | 0 – 1 | 0.5 |  |
| `noise_bus1` | NOISE > BUS 1 | 0 – 1 | 0 |  |
| `noise_bus2` | NOISE > BUS 2 | 0 – 1 | 0 |  |

## Filter 1

| id | label | range | default | unit / choices |
|---|---|---|---|---|
| `f1_type` | F1 TYPE | 0-17 | 2 | 18 choices: OFF, LOW 12, LOW 24, HIGH 12, HIGH 24, BAND … (see below) |
| `f1_cutoff` | F1 CUTOFF | 20 – 20000 (log) | 2000 | Hz |
| `f1_reso` | F1 RESO | 0 – 1 | 0.2 |  |
| `f1_drive` | F1 DRIVE | 0 – 1 | 0 |  |
| `f1_key` | F1 KEY | 0 – 1 | 0 |  |
| `f1_mix` | F1 MIX | 0 – 1 | 1 |  |
| `f1_var` | F1 VAR | 0 – 1 | 0.5 |  |
| `f1_spread` | F1 SPREAD | 0 – 1 | 0 |  |
| `f1_bus1` | F1 > BUS 1 | 0 – 1 | 0 |  |
| `f1_bus2` | F1 > BUS 2 | 0 – 1 | 0 |  |
| `f1_out` | F1 > MAIN | 0 – 4 | 1 |  |

## Filter 2

| id | label | range | default | unit / choices |
|---|---|---|---|---|
| `f2_type` | F2 TYPE | 0-17 | 0 | 18 choices: OFF, LOW 12, LOW 24, HIGH 12, HIGH 24, BAND … (see below) |
| `f2_cutoff` | F2 CUTOFF | 20 – 20000 (log) | 2000 | Hz |
| `f2_reso` | F2 RESO | 0 – 1 | 0.2 |  |
| `f2_drive` | F2 DRIVE | 0 – 1 | 0 |  |
| `f2_key` | F2 KEY | 0 – 1 | 0 |  |
| `f2_mix` | F2 MIX | 0 – 1 | 1 |  |
| `f2_var` | F2 VAR | 0 – 1 | 0.5 |  |
| `f2_spread` | F2 SPREAD | 0 – 1 | 0 |  |
| `f2_bus1` | F2 > BUS 1 | 0 – 1 | 0 |  |
| `f2_bus2` | F2 > BUS 2 | 0 – 1 | 0 |  |
| `f2_out` | F2 > MAIN | 0 – 4 | 1 |  |

## Envelopes 2-4

| id | label | range | default | unit / choices |
|---|---|---|---|---|
| `env2_attack` | ENV 2 ATTACK | 0.5 – 10000 (log) | 5 | ms |
| `env2_decay` | ENV 2 DECAY | 5 – 20000 (log) | 600 | ms |
| `env2_sustain` | ENV 2 SUSTAIN | 0 – 1 | 0.3 |  |
| `env2_release` | ENV 2 RELEASE | 5 – 20000 (log) | 400 | ms |
| `env2_hold` | ENV 2 HOLD | 0 – 5000 | 0 | ms |
| `env2_curve_a` | ENV 2 ATTACK CURVE | -1 – 1 | 0 |  |
| `env2_curve_d` | ENV 2 DECAY CURVE | -1 – 1 | 0 |  |
| `env2_curve_r` | ENV 2 RELEASE CURVE | -1 – 1 | 0 |  |
| `env3_attack` | ENV 3 ATTACK | 0.5 – 10000 (log) | 5 | ms |
| `env3_decay` | ENV 3 DECAY | 5 – 20000 (log) | 1500 | ms |
| `env3_sustain` | ENV 3 SUSTAIN | 0 – 1 | 0 |  |
| `env3_release` | ENV 3 RELEASE | 5 – 20000 (log) | 400 | ms |
| `env3_hold` | ENV 3 HOLD | 0 – 5000 | 0 | ms |
| `env3_curve_a` | ENV 3 ATTACK CURVE | -1 – 1 | 0 |  |
| `env3_curve_d` | ENV 3 DECAY CURVE | -1 – 1 | 0 |  |
| `env3_curve_r` | ENV 3 RELEASE CURVE | -1 – 1 | 0 |  |
| `env4_attack` | ENV 4 ATTACK | 0.5 – 10000 (log) | 5 | ms |
| `env4_decay` | ENV 4 DECAY | 5 – 20000 (log) | 800 | ms |
| `env4_sustain` | ENV 4 SUSTAIN | 0 – 1 | 0 |  |
| `env4_release` | ENV 4 RELEASE | 5 – 20000 (log) | 400 | ms |
| `env4_hold` | ENV 4 HOLD | 0 – 5000 | 0 | ms |
| `env4_curve_a` | ENV 4 ATTACK CURVE | -1 – 1 | 0 |  |
| `env4_curve_d` | ENV 4 DECAY CURVE | -1 – 1 | 0 |  |
| `env4_curve_r` | ENV 4 RELEASE CURVE | -1 – 1 | 0 |  |

## LFOs

| id | label | range | default | unit / choices |
|---|---|---|---|---|
| `lfo1_rate` | LFO 1 RATE | 0.02 – 40 (log) | 2 | Hz |
| `lfo1_sync` | LFO 1 SYNC | 0-15 | 0 | 16 choices: OFF, 1/32, 1/16T, 1/16, 1/8T, 1/16D … (see below) |
| `lfo1_shape` | LFO 1 SHAPE | 0-9 | 0 | SINE, TRIANGLE, SAW UP, SAW DOWN, SQUARE, RANDOM, SMOOTH, DRAWN, LORENZ, ROSSLER |
| `lfo1_mode` | LFO 1 MODE | 0-2 | 1 | FREE, NOTE, ONCE |
| `lfo1_phase` | LFO 1 PHASE | 0 – 1 | 0 |  |
| `lfo1_rise` | LFO 1 RISE | 0 – 10000 | 0 | ms |
| `lfo1_smooth` | LFO 1 SMOOTH | 0 – 1 | 0 |  |
| `lfo1_fast` | LFO 1 FAST | 0-1 | 0 | OFF, ON |

## Macros

| id | label | range | default | unit / choices |
|---|---|---|---|---|
| `macro1` | MACRO 1 | 0 – 1 | 0 |  |

## Modulation matrix

| id | label | range | default | unit / choices |
|---|---|---|---|---|
| `mod1_source` | MOD 1 SOURCE | 0-41 | 0 | 42 choices: OFF, ENV 1, ENV 2, ENV 3, LFO 1, LFO 2 … (see below) |
| `mod1_dest` | MOD 1 DEST | 0-269 | 0 | 270 choices: OFF, A LEVEL, A PITCH, A FINE, A POSITION, A WARP … (see below) |
| `mod1_amount` | MOD 1 AMOUNT | -1 – 1 | 0 |  |
| `mod1_aux` | MOD 1 AUX | 0-41 | 0 | 42 choices: OFF, ENV 1, ENV 2, ENV 3, LFO 1, LFO 2 … (see below) |
| `mod1_curve` | MOD 1 CURVE | -2 – 2 | 0 |  |
| `mod1_bipolar` | MOD 1 BIPOLAR | 0-2 | 0 | OFF, ON, UNI |

## Effects rack

| id | label | range | default | unit / choices |
|---|---|---|---|---|
| `fx1_type` | FX 1 TYPE | 0-15 | 0 | 16 choices: OFF, REVERB, DELAY, CHORUS, FLANGER, PHASER … (see below) |
| `fx1_mix` | FX 1 MIX | 0 – 1 | 0.3 |  |
| `fx1_a` | FX 1 A | 0 – 1 | 0.5 |  |
| `fx1_b` | FX 1 B | 0 – 1 | 0.5 |  |
| `fx1_c` | FX 1 C | 0 – 1 | 0.5 |  |
| `fx1_d` | FX 1 D | 0 – 1 | 0.5 |  |
| `fx1_e` | FX 1 E | 0 – 1 | 0.5 |  |
| `fx1_f` | FX 1 F | 0 – 1 | 0.5 |  |
| `fx1_g` | FX 1 G | 0 – 1 | 0 |  |
| `fx1_h` | FX 1 H | 0 – 1 | 0 |  |
| `fx1_place` | FX 1 PLACE | 0-7 | 0 | MAIN, BUS 1, BUS 2, LOW, MID, HIGH, M, S |
| `fx1_out` | FX 1 LEVEL | -24 – 24 | 0 | dB |
| `fx1_lo` | FX 1 LO CUT | 20 – 20000 (log) | 20 | Hz |
| `fx1_hi` | FX 1 HI CUT | 20 – 20000 (log) | 20000 | Hz |
| `fx1_wlo` | FX 1 WET LO CUT | 20 – 20000 (log) | 20 | Hz |
| `fx1_whi` | FX 1 WET HI CUT | 20 – 20000 (log) | 20000 | Hz |

## Effect buses

| id | label | range | default | unit / choices |
|---|---|---|---|---|
| `bus1_send` | BUS 1 SEND | 0 – 1 | 0 |  |
| `bus2_send` | BUS 2 SEND | 0 – 1 | 0 |  |
| `bus_return` | BUS RETURN | 0-1 | 0 | AFTER, INTO |

## Amp envelope

| id | label | range | default | unit / choices |
|---|---|---|---|---|
| `amp_hold` | HOLD | 0 – 5000 | 0 | ms |
| `amp_curve_a` | CURVE A | -1 – 1 | 0 |  |
| `amp_curve_d` | CURVE D | -1 – 1 | 0 |  |
| `amp_curve_r` | CURVE R | -1 – 1 | 0 |  |
| `env_attack` | ATTACK | 0.5 – 5000 (log) | 2 | ms |
| `env_decay` | DECAY | 5 – 10000 (log) | 400 | ms |
| `env_sustain` | SUSTAIN | 0 – 1 | 0.8 |  |
| `env_release` | RELEASE | 5 – 10000 (log) | 300 | ms |

## Voice

| id | label | range | default | unit / choices |
|---|---|---|---|---|
| `route` | ROUTE | 0-1 | 0 | SERIAL, PARALLEL |
| `split_low` | SPLIT LOW | 40 – 2000 (log) | 200 | Hz |
| `split_high` | SPLIT HIGH | 500 – 16000 (log) | 3000 | Hz |
| `rack_drive` | RACK DRIVE | 0 – 36 | 0 | dB |
| `mod_wheel` | MOD WHEEL | 0 – 1 | 0 |  |
| `split_slope` | SPLIT SLOPE | 0-1 | 0 | 12 dB, 24 dB |
| `out_gain` | OUTPUT | -12 – 24 | 0 | dB |
| `main_send` | MAIN | 0 – 1 | 1 |  |
| `drift` | DRIFT | 0 – 30 | 0 | ct |
| `rise_time` | RISE TIME | 10 – 120000 (log) | 4000 | ms |
| `rise_sync` | RISE SYNC | 0-8 | 0 | OFF, 1 BEAT, 2 BEATS, 1 BAR, 2 BARS, 4 BARS, 8 BARS, 16 BARS, 32 BARS |
| `fall_time` | FALL TIME | 10 – 30000 (log) | 500 | ms |
| `level` | LEVEL | 0 – 1 | 0.7 |  |
| `glide` | GLIDE | 0 – 2000 | 0 | ms |
| `play_mode` | PLAY MODE | 0-2 | 0 | POLY, MONO, LEGATO |

## Long choice lists

### Oscillator A: WARP MODE

0: OFF, 1: BEND, 2: SYNC, 3: PWM, 4: ASYM, 5: MIRROR, 6: FLIP, 7: QUANTIZE, 8: PHASE DIST, 9: SELF FM, 10: FM, 11: AM, 12: RING, 13: FOLD, 14: DRIVE, 15: LOW-PASS, 16: HIGH-PASS, 17: EVEN/ODD, 18: DEEP FM

### Filter 1: TYPE

0: OFF, 1: LOW 12, 2: LOW 24, 3: HIGH 12, 4: HIGH 24, 5: BAND, 6: NOTCH, 7: COMB, 8: LOW 6, 9: LOW 18, 10: BAND 24, 11: PEAK, 12: ALLPASS, 13: FORMANT, 14: LADDER, 15: COMB-, 16: DIFFUSE, 17: RING

### LFOs: SYNC

0: OFF, 1: 1/32, 2: 1/16T, 3: 1/16, 4: 1/8T, 5: 1/16D, 6: 1/8, 7: 1/4T, 8: 1/8D, 9: 1/4, 10: 1/2T, 11: 1/4D, 12: 1/2, 13: 1 BAR, 14: 2 BAR, 15: 4 BAR

### Modulation matrix: SOURCE

0: OFF, 1: ENV 1, 2: ENV 2, 3: ENV 3, 4: LFO 1, 5: LFO 2, 6: LFO 3, 7: LFO 4, 8: VELOCITY, 9: KEY, 10: MACRO 1, 11: MACRO 2, 12: MACRO 3, 13: MACRO 4, 14: NOTE RANDOM, 15: ENV 4, 16: LFO 5, 17: LFO 6, 18: LFO 7, 19: LFO 8, 20: LFO 9, 21: LFO 10, 22: MACRO 5, 23: MACRO 6, 24: MACRO 7, 25: MACRO 8, 26: PRESSURE, 27: PITCH BEND, 28: NOTE RANDOM 2, 29: SLIDE, 30: RISE, 31: FALL, 32: MOD WHEEL, 33: ALTERNATE, 34: ONE, 35: OSC A, 36: OSC B, 37: OSC C, 38: SUB, 39: NOISE, 40: FILTER 1, 41: FILTER 2

### Modulation matrix: DEST

0: OFF, 1: A LEVEL, 2: A PITCH, 3: A FINE, 4: A POSITION, 5: A WARP, 6: A DETUNE, 7: A PAN, 8: B LEVEL, 9: B PITCH, 10: B FINE, 11: B POSITION, 12: B WARP, 13: B DETUNE, 14: B PAN, 15: SUB LEVEL, 16: NOISE LEVEL, 17: F1 CUTOFF, 18: F1 RESO, 19: F1 DRIVE, 20: F1 MIX, 21: F2 CUTOFF, 22: F2 RESO, 23: F2 DRIVE, 24: F2 MIX, 25: LFO 1 RATE, 26: LFO 2 RATE, 27: LFO 3 RATE, 28: LFO 4 RATE, 29: AMP, 30: PAN, 31: PITCH, 32: C LEVEL, 33: C PITCH, 34: C FINE, 35: C POSITION, 36: C WARP, 37: C DETUNE, 38: C PAN, 39: A WARP 2, 40: B WARP 2, 41: C WARP 2, 42: F1 VAR, 43: F2 VAR, 44: LFO 5 RATE, 45: LFO 6 RATE, 46: LFO 7 RATE, 47: LFO 8 RATE, 48: LFO 9 RATE, 49: LFO 10 RATE, 50: ENV 2 ATTACK, 51: ENV 2 DECAY, 52: ENV 2 SUSTAIN, 53: ENV 2 RELEASE, 54: ENV 3 ATTACK, 55: ENV 3 DECAY, 56: ENV 3 SUSTAIN, 57: ENV 3 RELEASE, 58: ENV 4 ATTACK, 59: ENV 4 DECAY, 60: ENV 4 SUSTAIN, 61: ENV 4 RELEASE, 62: A START, 63: B START, 64: C START, 65: FX 1 MIX, 66: FX 2 MIX, 67: FX 3 MIX, 68: FX 4 MIX, 69: FX 5 MIX, 70: FX 6 MIX, 71: FX 7 MIX, 72: FX 8 MIX, 73: FX 1 A, 74: FX 2 A, 75: FX 3 A, 76: FX 4 A, 77: FX 5 A, 78: FX 6 A, 79: FX 7 A, 80: FX 8 A, 81: FX 1 B, 82: FX 2 B, 83: FX 3 B, 84: FX 4 B, 85: FX 5 B, 86: FX 6 B, 87: FX 7 B, 88: FX 8 B, 89: FX 9 MIX, 90: FX 10 MIX, 91: FX 11 MIX, 92: FX 12 MIX, 93: FX 9 A, 94: FX 10 A, 95: FX 11 A, 96: FX 12 A, 97: FX 9 B, 98: FX 10 B, 99: FX 11 B, 100: FX 12 B, 101: BUS 1 SEND, 102: BUS 2 SEND, 103: AMP ATTACK, 104: AMP DECAY, 105: AMP SUSTAIN, 106: AMP RELEASE, 107: FX 1 C, 108: FX 2 C, 109: FX 3 C, 110: FX 4 C, 111: FX 5 C, 112: FX 6 C, 113: FX 7 C, 114: FX 8 C, 115: FX 9 C, 116: FX 10 C, 117: FX 11 C, 118: FX 12 C, 119: FX 1 D, 120: FX 2 D, 121: FX 3 D, 122: FX 4 D, 123: FX 5 D, 124: FX 6 D, 125: FX 7 D, 126: FX 8 D, 127: FX 9 D, 128: FX 10 D, 129: FX 11 D, 130: FX 12 D, 131: FX 1 E, 132: FX 2 E, 133: FX 3 E, 134: FX 4 E, 135: FX 5 E, 136: FX 6 E, 137: FX 7 E, 138: FX 8 E, 139: FX 9 E, 140: FX 10 E, 141: FX 11 E, 142: FX 12 E, 143: FX 1 F, 144: FX 2 F, 145: FX 3 F, 146: FX 4 F, 147: FX 5 F, 148: FX 6 F, 149: FX 7 F, 150: FX 8 F, 151: FX 9 F, 152: FX 10 F, 153: FX 11 F, 154: FX 12 F, 155: F1 LEVEL, 156: F2 LEVEL, 157: NOISE COLOR, 158: NOISE PAN, 159: SUB PAN, 160: SUB PITCH, 161: A WIDTH, 162: B WIDTH, 163: C WIDTH, 164: A SCAN, 165: B SCAN, 166: C SCAN, 167: LFO 1 SMOOTH, 168: LFO 2 SMOOTH, 169: LFO 3 SMOOTH, 170: LFO 4 SMOOTH, 171: LFO 5 SMOOTH, 172: LFO 6 SMOOTH, 173: LFO 7 SMOOTH, 174: LFO 8 SMOOTH, 175: LFO 9 SMOOTH, 176: LFO 10 SMOOTH, 177: LFO 1 PHASE, 178: LFO 2 PHASE, 179: LFO 3 PHASE, 180: LFO 4 PHASE, 181: LFO 5 PHASE, 182: LFO 6 PHASE, 183: LFO 7 PHASE, 184: LFO 8 PHASE, 185: LFO 9 PHASE, 186: LFO 10 PHASE, 187: FX 1 LEVEL, 188: FX 2 LEVEL, 189: FX 3 LEVEL, 190: FX 4 LEVEL, 191: FX 5 LEVEL, 192: FX 6 LEVEL, 193: FX 7 LEVEL, 194: FX 8 LEVEL, 195: FX 9 LEVEL, 196: FX 10 LEVEL, 197: FX 11 LEVEL, 198: FX 12 LEVEL, 199: FX 1 LO CUT, 200: FX 2 LO CUT, 201: FX 3 LO CUT, 202: FX 4 LO CUT, 203: FX 5 LO CUT, 204: FX 6 LO CUT, 205: FX 7 LO CUT, 206: FX 8 LO CUT, 207: FX 9 LO CUT, 208: FX 10 LO CUT, 209: FX 11 LO CUT, 210: FX 12 LO CUT, 211: FX 1 HI CUT, 212: FX 2 HI CUT, 213: FX 3 HI CUT, 214: FX 4 HI CUT, 215: FX 5 HI CUT, 216: FX 6 HI CUT, 217: FX 7 HI CUT, 218: FX 8 HI CUT, 219: FX 9 HI CUT, 220: FX 10 HI CUT, 221: FX 11 HI CUT, 222: FX 12 HI CUT, 223: AMP CURVE A, 224: AMP CURVE D, 225: AMP CURVE R, 226: ENV 2 CURVE A, 227: ENV 2 CURVE D, 228: ENV 2 CURVE R, 229: ENV 3 CURVE A, 230: ENV 3 CURVE D, 231: ENV 3 CURVE R, 232: ENV 4 CURVE A, 233: ENV 4 CURVE D, 234: ENV 4 CURVE R, 235: A PHASE, 236: B PHASE, 237: C PHASE, 238: A BALANCE, 239: B BALANCE, 240: C BALANCE, 241: SUB BALANCE, 242: NOISE BALANCE, 243: FX 1 WET LO, 244: FX 2 WET LO, 245: FX 3 WET LO, 246: FX 4 WET LO, 247: FX 5 WET LO, 248: FX 6 WET LO, 249: FX 7 WET LO, 250: FX 8 WET LO, 251: FX 9 WET LO, 252: FX 10 WET LO, 253: FX 11 WET LO, 254: FX 12 WET LO, 255: FX 1 WET HI, 256: FX 2 WET HI, 257: FX 3 WET HI, 258: FX 4 WET HI, 259: FX 5 WET HI, 260: FX 6 WET HI, 261: FX 7 WET HI, 262: FX 8 WET HI, 263: FX 9 WET HI, 264: FX 10 WET HI, 265: FX 11 WET HI, 266: FX 12 WET HI, 267: A MORPH, 268: B MORPH, 269: C MORPH

### Effects rack: TYPE

0: OFF, 1: REVERB, 2: DELAY, 3: CHORUS, 4: FLANGER, 5: PHASER, 6: COMP, 7: MULTIBAND, 8: EQ, 9: DISTORTION, 10: FILTER, 11: DIMENSION, 12: FREQ SHIFT, 13: UTILITY, 14: CONVOLVE, 15: HALL

