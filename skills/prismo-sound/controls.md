# The synth's controls

<!-- Written by `make skills`, from what's in Prismo. -->

`p.f1_cutoff`, or `track:set("f1_cutoff", 800)`. Choices are set by name, in small letters or capitals: `p.f1_type = "Ladder"`.

Some come in numbers, and only the first is here: `lfo1_` to `lfo10_`, `mod1_` to `mod64_`, `fx1_` to `fx12_`, `macro1` to `macro8`. B and C have what A has.

## Oscillator A

- `a_level`: (0 to 1), 0.8
- `a_octave`: (-4 to 4), 0
- `a_semi`: (-12 to 12 st), 0
- `a_fine`: (-100 to 100 ct), 0
- `a_position`: (0 to 1), 0
- `a_warp`: (-1 to 1), 0
- `a_unison`: (1 to 16), 1
- `a_detune`: (0 to 200 ct), 15
- `a_width`: (0 to 2), 0.8
- `a_pan`: (-1 to 1), 0
- `a_phase`: (0 to 1), 0
- `a_random`: (0 to 1), 1
- `a_warp_mode`: Off, Bend, Sync, PWM, Asym, Mirror, Flip, Quantize, Phase dist, Self FM, FM, AM, Ring, Fold, Drive, Low-pass, High-pass, Even/odd, Deep FM
- `a_warp2`: (-1 to 1), 0
- `a_warp2_mode`: the same choices as `a_warp_mode`
- `a_warp_src`: A, B, C, Sub, Noise, F1, F2
- `a_blend`: (0 to 1), 0.5
- `a_type`: Wavetable, Sample, Granular, Spectral
- `a_route`: F1, F2, Filters, Direct, None
- `a_start`: (0 to 1), 0
- `a_loop`: Off, On, Bounce
- `a_loop_start`: (0 to 1), 0
- `a_loop_end`: (0 to 1), 1
- `a_keytrack`: Off, On
- `a_key_lo`: (0 to 127 note), 0
- `a_key_hi`: (0 to 127 note), 127
- `a_smp_random`: (0 to 1), 0
- `a_scan`: (-2 to 2 x), 0
- `a_balance`: (0 to 1), 0.5
- `a_stack`: Detune, Octaves, Fifths, Major, Minor, SUS4, MAJ7, MIN7, Power
- `a_spread`: (0.5 to 3 x), 1
- `a_bus1`: (0 to 1), 0
- `a_bus2`: (0 to 1), 0
- `a_morph`: (0 to 1), 0

## Sub

- `sub_level`: (0 to 1), 0
- `sub_octave`: -2, -1, 0, +1, +2
- `sub_shape`: Sine, Triangle, Saw, Square
- `sub_route`: the same choices as `a_route`
- `sub_balance`: (0 to 1), 0.5
- `sub_follow`: Osc A, Key
- `sub_bus1`: (0 to 1), 0
- `sub_bus2`: (0 to 1), 0

## Noise

- `noise_level`: (0 to 1), 0
- `noise_color`: (-1 to 1), 0
- `noise_type`: White, Sample
- `noise_pitch`: the same choices as `a_keytrack`
- `noise_route`: the same choices as `a_route`
- `noise_phase`: (0 to 1), 0
- `noise_random`: (0 to 1), 1
- `noise_balance`: (0 to 1), 0.5
- `noise_bus1`: (0 to 1), 0
- `noise_bus2`: (0 to 1), 0

## Filter 1

- `f1_type`: Off, Low 12, Low 24, High 12, High 24, Band, Notch, Comb, Low 6, Low 18, Band 24, Peak, Allpass, Formant, Ladder, Comb-, Diffuse, Ring
- `f1_cutoff`: (20 to 20000 Hz), 2000
- `f1_reso`: (0 to 1), 0.2
- `f1_drive`: (0 to 1), 0
- `f1_key`: (0 to 1), 0
- `f1_mix`: (0 to 1), 1
- `f1_var`: (0 to 1), 0.5
- `f1_spread`: (0 to 1), 0
- `f1_bus1`: (0 to 1), 0
- `f1_bus2`: (0 to 1), 0
- `f1_out`: (0 to 4), 1

## Filter 2

- `f2_type`: the same choices as `f1_type`
- `f2_cutoff`: (20 to 20000 Hz), 2000
- `f2_reso`: (0 to 1), 0.2
- `f2_drive`: (0 to 1), 0
- `f2_key`: (0 to 1), 0
- `f2_mix`: (0 to 1), 1
- `f2_var`: (0 to 1), 0.5
- `f2_spread`: (0 to 1), 0
- `f2_bus1`: (0 to 1), 0
- `f2_bus2`: (0 to 1), 0
- `f2_out`: (0 to 4), 1

## Global

- `route`: Serial, Parallel
- `macro1`: (0 to 1), 0
- `bus1_send`: (0 to 1), 0
- `bus2_send`: (0 to 1), 0
- `split_low`: (40 to 2000 Hz), 200
- `split_high`: (500 to 16000 Hz), 3000
- `rack_drive`: (0 to 36 dB), 0
- `bus_return`: After, Into
- `split_slope`: 12 dB, 24 dB
- `out_gain`: (-12 to 24 dB), 0
- `main_send`: (0 to 1), 1
- `drift`: (0 to 30 ct), 0
- `amp_hold`: (0 to 5000 ms), 0
- `amp_curve_a`: (-1 to 1), 0
- `amp_curve_d`: (-1 to 1), 0
- `amp_curve_r`: (-1 to 1), 0
- `rise_time`: (10 to 120000 ms), 4000
- `rise_sync`: Off, 1 beat, 2 beats, 1 bar, 2 bars, 4 bars, 8 bars, 16 bars, 32 bars
- `fall_time`: (10 to 30000 ms), 500
- `level`: (0 to 1), 0.7
- `glide`: (0 to 2000 ms), 0
- `play_mode`: Poly, Mono, Legato

## Envelope 2

- `env2_attack`: (0.5 to 10000 ms), 5
- `env2_decay`: (5 to 20000 ms), 600
- `env2_sustain`: (0 to 1), 0.3
- `env2_release`: (5 to 20000 ms), 400
- `env2_hold`: (0 to 5000 ms), 0
- `env2_curve_a`: (-1 to 1), 0
- `env2_curve_d`: (-1 to 1), 0
- `env2_curve_r`: (-1 to 1), 0

## Envelope 3

- `env3_attack`: (0.5 to 10000 ms), 5
- `env3_decay`: (5 to 20000 ms), 1500
- `env3_sustain`: (0 to 1), 0
- `env3_release`: (5 to 20000 ms), 400
- `env3_hold`: (0 to 5000 ms), 0
- `env3_curve_a`: (-1 to 1), 0
- `env3_curve_d`: (-1 to 1), 0
- `env3_curve_r`: (-1 to 1), 0

## Envelope 4

- `env4_attack`: (0.5 to 10000 ms), 5
- `env4_decay`: (5 to 20000 ms), 800
- `env4_sustain`: (0 to 1), 0
- `env4_release`: (5 to 20000 ms), 400
- `env4_hold`: (0 to 5000 ms), 0
- `env4_curve_a`: (-1 to 1), 0
- `env4_curve_d`: (-1 to 1), 0
- `env4_curve_r`: (-1 to 1), 0

## LFO 1

- `lfo1_rate`: (0.02 to 40 Hz), 2
- `lfo1_sync`: Off, 1/32, 1/16T, 1/16, 1/8T, 1/16D, 1/8, 1/4T, 1/8D, 1/4, 1/2T, 1/4D, 1/2, 1 bar, 2 bar, 4 bar
- `lfo1_shape`: Sine, Triangle, Saw up, Saw down, Square, Random, Smooth, Drawn, Lorenz, Rossler
- `lfo1_mode`: Free, Note, Once
- `lfo1_phase`: (0 to 1), 0
- `lfo1_rise`: (0 to 10000 ms), 0
- `lfo1_smooth`: (0 to 1), 0
- `lfo1_fast`: the same choices as `a_keytrack`

## Modulation

- `mod1_source`: Off, Env 1, Env 2, Env 3, LFO 1, LFO 2, LFO 3, LFO 4, Velocity, Key, Macro 1, Macro 2, Macro 3, Macro 4, Note random, Env 4, LFO 5, LFO 6, LFO 7, LFO 8, LFO 9, LFO 10, Macro 5, Macro 6, Macro 7, Macro 8, Pressure, Pitch bend, Note random 2, Slide, Rise, Fall, Mod wheel, Alternate, One, Osc A, Osc B, Osc C, Sub, Noise, Filter 1, Filter 2
- `mod1_dest`: Off, A level, A pitch, A fine, A position, A warp, A detune, A pan, B level, B pitch, B fine, B position, B warp, B detune, B pan, Sub level, Noise level, F1 cutoff, F1 Resonance, F1 drive, F1 mix, F2 cutoff, F2 Resonance, F2 drive, F2 mix, LFO 1 rate, LFO 2 rate, LFO 3 rate, LFO 4 rate, Amp, Pan, Pitch, C level, C pitch, C fine, C position, C warp, C detune, C pan, A warp 2, B warp 2, C warp 2, F1 Variation, F2 Variation, LFO 5 rate, LFO 6 rate, LFO 7 rate, LFO 8 rate, LFO 9 rate, LFO 10 rate, Env 2 attack, Env 2 decay, Env 2 sustain, Env 2 release, Env 3 attack, Env 3 decay, Env 3 sustain, Env 3 release, Env 4 attack, Env 4 decay, Env 4 sustain, Env 4 release, A start, B start, C start, FX 1 mix, FX 2 mix, FX 3 mix, FX 4 mix, FX 5 mix, FX 6 mix, FX 7 mix, FX 8 mix, FX 1 A, FX 2 A, FX 3 A, FX 4 A, FX 5 A, FX 6 A, FX 7 A, FX 8 A, FX 1 B, FX 2 B, FX 3 B, FX 4 B, FX 5 B, FX 6 B, FX 7 B, FX 8 B, FX 9 mix, FX 10 mix, FX 11 mix, FX 12 mix, FX 9 A, FX 10 A, FX 11 A, FX 12 A, FX 9 B, FX 10 B, FX 11 B, FX 12 B, Bus 1 send, Bus 2 send, Amp attack, Amp decay, Amp sustain, Amp release, FX 1 C, FX 2 C, FX 3 C, FX 4 C, FX 5 C, FX 6 C, FX 7 C, FX 8 C, FX 9 C, FX 10 C, FX 11 C, FX 12 C, FX 1 d, FX 2 d, FX 3 d, FX 4 d, FX 5 d, FX 6 d, FX 7 d, FX 8 d, FX 9 d, FX 10 d, FX 11 d, FX 12 d, FX 1 e, FX 2 e, FX 3 e, FX 4 e, FX 5 e, FX 6 e, FX 7 e, FX 8 e, FX 9 e, FX 10 e, FX 11 e, FX 12 e, FX 1 f, FX 2 f, FX 3 f, FX 4 f, FX 5 f, FX 6 f, FX 7 f, FX 8 f, FX 9 f, FX 10 f, FX 11 f, FX 12 f, F1 level, F2 level, Noise color, Noise pan, Sub pan, Sub pitch, A width, B width, C width, A scan, B scan, C scan, LFO 1 smooth, LFO 2 smooth, LFO 3 smooth, LFO 4 smooth, LFO 5 smooth, LFO 6 smooth, LFO 7 smooth, LFO 8 smooth, LFO 9 smooth, LFO 10 smooth, LFO 1 phase, LFO 2 phase, LFO 3 phase, LFO 4 phase, LFO 5 phase, LFO 6 phase, LFO 7 phase, LFO 8 phase, LFO 9 phase, LFO 10 phase, FX 1 level, FX 2 level, FX 3 level, FX 4 level, FX 5 level, FX 6 level, FX 7 level, FX 8 level, FX 9 level, FX 10 level, FX 11 level, FX 12 level, FX 1 Low cut, FX 2 Low cut, FX 3 Low cut, FX 4 Low cut, FX 5 Low cut, FX 6 Low cut, FX 7 Low cut, FX 8 Low cut, FX 9 Low cut, FX 10 Low cut, FX 11 Low cut, FX 12 Low cut, FX 1 High cut, FX 2 High cut, FX 3 High cut, FX 4 High cut, FX 5 High cut, FX 6 High cut, FX 7 High cut, FX 8 High cut, FX 9 High cut, FX 10 High cut, FX 11 High cut, FX 12 High cut, Amp curve A, Amp curve d, Amp curve r, Env 2 curve A, Env 2 curve d, Env 2 curve r, Env 3 curve A, Env 3 curve d, Env 3 curve r, Env 4 curve A, Env 4 curve d, Env 4 curve r, A phase, B phase, C phase, A balance, B balance, C balance, Sub balance, Noise balance, FX 1 wet Low, FX 2 wet Low, FX 3 wet Low, FX 4 wet Low, FX 5 wet Low, FX 6 wet Low, FX 7 wet Low, FX 8 wet Low, FX 9 wet Low, FX 10 wet Low, FX 11 wet Low, FX 12 wet Low, FX 1 wet High, FX 2 wet High, FX 3 wet High, FX 4 wet High, FX 5 wet High, FX 6 wet High, FX 7 wet High, FX 8 wet High, FX 9 wet High, FX 10 wet High, FX 11 wet High, FX 12 wet High, A morph, B morph, C morph
- `mod1_amount`: (-1 to 1), 0
- `mod1_aux`: the same choices as `mod1_source`
- `mod1_curve`: (-2 to 2), 0
- `mod1_bipolar`: Off, On, Uni
- `mod_wheel`: (0 to 1), 0

## Effect 1

- `fx1_type`: Off, Reverb, Delay, Chorus, Flanger, Phaser, Comp, Multiband, EQ, Distortion, Filter, Dimension, Freq shift, Utility, Convolve, Hall
- `fx1_mix`: (0 to 1), 0.3
- `fx1_a`: (0 to 1), 0.5
- `fx1_b`: (0 to 1), 0.5
- `fx1_c`: (0 to 1), 0.5
- `fx1_d`: (0 to 1), 0.5
- `fx1_e`: (0 to 1), 0.5
- `fx1_f`: (0 to 1), 0.5
- `fx1_g`: (0 to 1), 0
- `fx1_h`: (0 to 1), 0
- `fx1_place`: Main, Bus 1, Bus 2, Low, Mid, High, M, S
- `fx1_out`: (-24 to 24 dB), 0
- `fx1_lo`: (20 to 20000 Hz), 20
- `fx1_hi`: (20 to 20000 Hz), 20000
- `fx1_wlo`: (20 to 20000 Hz), 20
- `fx1_whi`: (20 to 20000 Hz), 20000

## Volume envelope

- `env_attack`: (0.5 to 5000 ms), 2
- `env_decay`: (5 to 10000 ms), 400
- `env_sustain`: (0 to 1), 0.8
- `env_release`: (5 to 10000 ms), 300
