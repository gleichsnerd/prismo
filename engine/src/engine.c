/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* engine.c -- the Prismo synth engine (public API: include/prismo_engine.h, src/prismo_engine.c)
 *
 * Three oscillators (A, B, C), each a wavetable or a sample (one sample,
 * or a multisample: zones across the keys, played from memory or streamed
 * from disk), with unison up to 16, two warps and its own route into the
 * filters; a sub and a noise source (white, or a sample of its own); two
 * filters of sixteen kinds; four envelopes (ENV 1 is the amp); ten LFOs
 * (drawn shapes and two chaotic ones among them); eight macros; a matrix of
 * sixty-four routes, each scaled by an AUX source and bent by a curve; and,
 * after the voices, a rack of twelve effects (engine_fx.h). The kind of patch
 * a big software synth makes: on a desktop as it is, on a handheld within
 * the limits its device profile sets (load_sample 7195, below).
 *
 *   A, B, C: LEVEL (0 = off), OCTAVE, SEMI, FINE, POSITION, WARP (-1..1) with
 *     WARP MODE, WARP 2 with WARP 2 MODE (OFF, BEND, SYNC, PWM, ASYM,
 *     MIRROR, FLIP, QUANTIZE, PHASE DIST, SELF FM, FM, AM, RING, FOLD,
 *     DRIVE, LOW-PASS, HIGH-PASS, EVEN/ODD, DEEP FM: FM eight times as
 *     far, to four cycles), WARP SOURCE (what FM, AM and RING take:
 *     A, B, C, SUB or NOISE), UNISON (1-16), DETUNE, BLEND (the outer
 *     copies' share), WIDTH, PAN, PHASE and RANDOM (where each note starts;
 *     for a sample, how far its start may wander), TYPE (WAVETABLE or
 *     SAMPLE), ROUTE (F1, F2, FILTERS: both as ROUTE has them, DIRECT),
 *     and for a sample START, LOOP (OFF, ON, BOUNCE), LOOP START, LOOP END
 *     and KEYTRACK.
 *   SUB: LEVEL, OCTAVE (-2 to +2 from A's pitch, or the key's), SHAPE, ROUTE,
 *     FOLLOW (OSC A: its octave and semitone move the sub too; KEY: the note).
 *   NOISE: LEVEL, COLOR, TYPE (WHITE, SAMPLE), PITCH (the sample follows the
 *     key), ROUTE, PHASE, RANDOM.
 *   F1, F2: TYPE (OFF, LOW 12/24, HIGH 12/24, BAND, NOTCH, COMB, LOW 6,
 *     LOW 18, BAND 24, PEAK, ALLPASS, FORMANT, LADDER, COMB-, DIFFUSE, RING),
 *     CUTOFF, RESO, DRIVE, KEY, MIX, VAR (what each kind does with it: PEAK
 *     its gain, FORMANT the vowel, ALLPASS its stages, COMB its damping,
 *     LADDER its bass), SPREAD (left and right cutoffs apart). ROUTE:
 *     SERIAL or PARALLEL.
 *   ENV 2-4: ATTACK, HOLD, DECAY, SUSTAIN, RELEASE and a CURVE for attack,
 *     decay and release (0 = the old shapes: linear up, exponential down).
 *   LFO 1-10: RATE, SYNC, SHAPE (SINE, TRIANGLE, SAW UP, SAW DOWN, SQUARE,
 *     RANDOM, SMOOTH, DRAWN, LORENZ, ROSSLER), MODE (FREE: one for all;
 *     NOTE: each note's own; ONCE: one cycle a note, then held), PHASE,
 *     RISE (a fade in, ms) and SMOOTH.
 *   MACRO 1-8.
 *   MOD 1-64: SOURCE, DEST, AMOUNT, AUX (a second source the route is
 *     multiplied by), CURVE (bends the source), BIPOLAR (a 0..1 source made
 *     -1..1). An amount of 1 moves a control across its whole range
 *     (logarithmically where it is LOG); pitch, 48 semitones; FINE, 100
 *     cents; AMP and PAN, their whole swing; an effect's knob, its range.
 *     Routes to the effects follow the newest note's sources.
 *   FX 1-12: TYPE, MIX, A-F (engine_fx.h says what each does).
 *   then LEVEL, the amp envelope, GLIDE and PLAY MODE.
 *
 * load_sample: a table for A ([0] = 7178), B (7179) or C (7190), as the
 * wavetable engine takes them (each starts with the built-in one);
 * 7191: a sample for an oscillator [7191, osc, zones, zones x (root, lo,
 * hi, vlo, vhi, start, frames, rate), then the audio, or PK_STREAM_MARK
 * and a stream]; 7200: that sample's side, (left - right) / 2 over the same
 * frames, for one recorded in stereo [7200, osc, audio | MARK, stream] (the
 * sample itself is the middle; a new 7191 drops it); 7192: the noise's sample [7192, rate, audio | MARK,
 * stream]; 7193: a drawn LFO [7193, lfo (0-9), points...]; 7194: an impulse
 * response for an effect slot [7194, slot, channels, rate, samples...];
 * 7195: this device's limits [7195, most unison voices, longest impulse
 * response in seconds, worker threads to play voices on beside the audio
 * thread (0: none)]; 7197, 7198, 7199: a table for A, B or C made ready
 * off to the side: the oscillator plays its old one until 7196 [7196]
 * swaps in every table that is ready (readout 25: how many are still being
 * made). Without threads (the web) it's made at once, as 7178.
 *
 * TYPE: WAVETABLE; SAMPLE; GRANULAR (grains of the sample: POSITION where, WARP the size,
 * WARP 2 the density, BLEND the spray, DETUNE and WIDTH the spread, PHASE how far under way the
 * grains are when a note starts: 0 fading in from nothing, 1 whole at once); SPECTRAL (a table made of
 * the sample's spectrum at the harmonics of its root, scanned by POSITION; readouts 26-28 its
 * frames, 0 when the sample is streamed).
 *
 * readouts: 0, 4, 6: A's, B's and C's POSITION as heard; 1 the loudest
 * voice's level; 2, 3, 5: their frame counts; 7, 8, 9: their sample zones;
 * 10 + n: LFO n+1's value (the newest voice's); 20 + n: ENV n's level
 * (n = 1..4); 30 + s: effect slot s's loudest; 100 + 64 f + i: point i of
 * 64 along A's frame f, 20100 + 64 f + i: B's, 40100 + 64 f + i: C's.
 */
#include <math.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#include "pocketry.h"
#include "pk_dsp.h"
#include "pk_poly.h"
#include "pk_table.h"
#include "engine_protocol.h"
#include "engine_fx.h"
#include "pk_threads.h"
#include "pk_simd.h"
#include <stdatomic.h>

#define NOSC PRISMO_OSCS
#define UNI 16
#define NLFO PRISMO_LFOS
#define NENV 3 /* ENV 2-4 */
#define NMAC 8
#define NMOD 64
#define CR 32         /* samples between modulation updates */
#define COMB_MAX 4096 /* the comb's longest delay: below 12 Hz at 48 kHz */
#define LFO_TAB 256
#define LUT_N 256    /* a phase warp, as a curve this many steps long */
#define MAX_ZONES PRISMO_MAX_ZONES
#define CHUNK 512     /* the rack runs on this many frames at a time */
#define MAX_WORKERS 7 /* threads beside the audio thread that may take voices */
#define SHARE_FROM 40 /* voices x (copies + 2) from which the workers are woken */

#define WARPS "OFF|BEND|SYNC|PWM|ASYM|MIRROR|FLIP|QUANTIZE|PHASE DIST|SELF FM|FM|AM|RING|FOLD|DRIVE|LOW-PASS|HIGH-PASS|EVEN/ODD|DEEP FM"
enum { W_OFF, W_BEND, W_SYNC, W_PWM, W_ASYM, W_MIRROR, W_FLIP, W_QUANT, W_PD, W_SELFFM, W_FM, W_AM, W_RING, W_FOLD,
       W_DRIVE, W_LP, W_HP, W_EVENODD, W_DEEPFM, W_COUNT };
#define ROUTES "F1|F2|FILTERS|DIRECT|NONE" /* NONE: heard only through what it sends the buses */
/* UNISON's copies on DETUNE alone, or stacked on these intervals (round again an octave up) */
#define STACKS "DETUNE|OCTAVES|FIFTHS|MAJOR|MINOR|SUS4|MAJ7|MIN7|POWER"
enum { STACK_COUNT = 9 };
static const signed char STACK_IV[STACK_COUNT][6] = {
    {0}, {0, 12, -12, 24, -24, 36}, {0, 7, 12, 19, 24, 31}, {0, 4, 7, 12, 16, 19}, {0, 3, 7, 12, 15, 19},
    {0, 5, 7, 12, 17, 19}, {0, 4, 7, 11, 12, 16}, {0, 3, 7, 10, 12, 15}, {0, 7, 12, -12, 19, 24}};
static const int STACK_N[STACK_COUNT] = {1, 6, 6, 6, 6, 6, 6, 6, 6};
static inline float stack_iv(int mode, int u) {
    if (mode <= 0 || mode >= STACK_COUNT) return 0.f;
    return (float)STACK_IV[mode][u % STACK_N[mode]] + 36.f * (float)(u / STACK_N[mode]);
}
enum { R_F1, R_F2, R_BOTH, R_DIRECT, R_NONE };

#define OSC_PARAMS(p, P, on, src)                                                            \
    {p "_level", P " LEVEL", "", 0.f, 1.f, on, 0},                                             \
    {p "_octave", P " OCTAVE", "", -4.f, 4.f, 0.f, PK_PARAM_STEPPED},                         \
    {p "_semi", P " SEMI", "st", -12.f, 12.f, 0.f, PK_PARAM_STEPPED},                         \
    {p "_fine", P " FINE", "ct", -100.f, 100.f, 0.f, 0},                                       \
    {p "_position", P " POSITION", "", 0.f, 1.f, 0.f, 0},                                      \
    {p "_warp", P " WARP", "", -1.f, 1.f, 0.f, 0},                                             \
    {p "_unison", P " UNISON", "", 1.f, 16.f, 1.f, PK_PARAM_STEPPED},                          \
    {p "_detune", P " DETUNE", "ct", 0.f, 200.f, 15.f, 0},                                     \
    {p "_width", P " WIDTH", "", 0.f, 2.f, 0.8f, 0},                                           \
    {p "_pan", P " PAN", "", -1.f, 1.f, 0.f, 0},                                               \
    {p "_phase", P " PHASE", "", 0.f, 1.f, 0.f, 0},                                            \
    {p "_random", P " RANDOM", "", 0.f, 1.f, 1.f, 0},                                          \
    {p "_warp_mode", P " WARP MODE", WARPS, 0.f, W_COUNT - 1.f, W_BEND, PK_PARAM_STEPPED},     \
    {p "_warp2", P " WARP 2", "", -1.f, 1.f, 0.f, 0},                                          \
    {p "_warp2_mode", P " WARP 2 MODE", WARPS, 0.f, W_COUNT - 1.f, W_OFF, PK_PARAM_STEPPED},   \
    {p "_warp_src", P " WARP SOURCE", "A|B|C|SUB|NOISE|F1|F2", 0.f, 6.f, src, PK_PARAM_STEPPED},     \
    {p "_blend", P " BLEND", "", 0.f, 1.f, 0.5f, 0},                                           \
    {p "_type", P " TYPE", "WAVETABLE|SAMPLE|GRANULAR|SPECTRAL", 0.f, 3.f, 0.f, PK_PARAM_STEPPED}, \
    {p "_route", P " ROUTE", ROUTES, 0.f, 4.f, R_BOTH, PK_PARAM_STEPPED},                     \
    {p "_start", P " START", "", 0.f, 1.f, 0.f, 0},                                            \
    {p "_loop", P " LOOP", "OFF|ON|BOUNCE", 0.f, 2.f, 0.f, PK_PARAM_STEPPED},                 \
    {p "_loop_start", P " LOOP START", "", 0.f, 1.f, 0.f, 0},                                  \
    {p "_loop_end", P " LOOP END", "", 0.f, 1.f, 1.f, 0},                                      \
    {p "_keytrack", P " KEYTRACK", "OFF|ON", 0.f, 1.f, 1.f, PK_PARAM_STEPPED},                \
    {p "_key_lo", P " KEY LOW", "note", 0.f, 127.f, 0.f, PK_PARAM_STEPPED},                   \
    {p "_key_hi", P " KEY HIGH", "note", 0.f, 127.f, 127.f, PK_PARAM_STEPPED},                \
    {p "_smp_random", P " START RANDOM", "", 0.f, 1.f, 0.f, 0},                               \
    {p "_scan", P " SCAN", "x", -2.f, 2.f, 0.f, 0},                                           \
    {p "_balance", P " BALANCE", "", 0.f, 1.f, 0.5f, 0},                                       \
    {p "_stack", P " STACK", STACKS, 0.f, STACK_COUNT - 1.f, 0.f, PK_PARAM_STEPPED},          \
    {p "_spread", P " SPREAD", "x", 0.5f, 3.f, 1.f, 0} /* how UNISON's copies sit across DETUNE: 1 evenly, up from 1 crowding the middle */
#define FILTER_TYPES "OFF|LOW 12|LOW 24|HIGH 12|HIGH 24|BAND|NOTCH|COMB|LOW 6|LOW 18|BAND 24|PEAK|ALLPASS|FORMANT|LADDER|COMB-|DIFFUSE|RING"
enum { FT_OFF, FT_LP12, FT_LP24, FT_HP12, FT_HP24, FT_BAND, FT_NOTCH, FT_COMB, FT_LP6, FT_LP18, FT_BAND24, FT_PEAK,
       FT_ALLPASS, FT_FORMANT, FT_LADDER, FT_COMBN, FT_DIFFUSE, FT_RING, FT_COUNT };
#define FILTER_PARAMS(p, P, on)                                                            \
    {p "_type", P " TYPE", FILTER_TYPES, 0.f, FT_COUNT - 1.f, on, PK_PARAM_STEPPED},        \
    {p "_cutoff", P " CUTOFF", "Hz", 20.f, 20000.f, 2000.f, PK_PARAM_LOG},                  \
    {p "_reso", P " RESO", "", 0.f, 1.f, 0.2f, 0},                                          \
    {p "_drive", P " DRIVE", "", 0.f, 1.f, 0.f, 0},                                         \
    {p "_key", P " KEY", "", 0.f, 1.f, 0.f, 0},                                             \
    {p "_mix", P " MIX", "", 0.f, 1.f, 1.f, 0},                                             \
    {p "_var", P " VAR", "", 0.f, 1.f, 0.5f, 0},                                            \
    {p "_spread", P " SPREAD", "", 0.f, 1.f, 0.f, 0}
#define ENV_PARAMS(p, P, a, d, s, r)                                                       \
    {p "_attack", P " ATTACK", "ms", 0.5f, 10000.f, a, PK_PARAM_LOG},                      \
    {p "_decay", P " DECAY", "ms", 5.f, 20000.f, d, PK_PARAM_LOG},                         \
    {p "_sustain", P " SUSTAIN", "", 0.f, 1.f, s, 0},                                      \
    {p "_release", P " RELEASE", "ms", 5.f, 20000.f, r, PK_PARAM_LOG},                     \
    {p "_hold", P " HOLD", "ms", 0.f, 5000.f, 0.f, 0},                                     \
    {p "_curve_a", P " ATTACK CURVE", "", -1.f, 1.f, 0.f, 0},                              \
    {p "_curve_d", P " DECAY CURVE", "", -1.f, 1.f, 0.f, 0},                               \
    {p "_curve_r", P " RELEASE CURVE", "", -1.f, 1.f, 0.f, 0}
#define LFO_SHAPES "SINE|TRIANGLE|SAW UP|SAW DOWN|SQUARE|RANDOM|SMOOTH|DRAWN|LORENZ|ROSSLER"
enum { LS_SINE, LS_TRI, LS_UP, LS_DOWN, LS_SQUARE, LS_RANDOM, LS_SMOOTH, LS_DRAWN, LS_LORENZ, LS_ROSSLER };
#define LFO_PARAMS(p, P, rate)                                                             \
    {p "_rate", P " RATE", "Hz", 0.02f, 40.f, rate, PK_PARAM_LOG},                         \
    {p "_sync", P " SYNC", PK_DIVISIONS, 0.f, 15.f, 0.f, PK_PARAM_STEPPED},                \
    {p "_shape", P " SHAPE", LFO_SHAPES, 0.f, 9.f, 0.f, PK_PARAM_STEPPED},                 \
    {p "_mode", P " MODE", "FREE|NOTE|ONCE", 0.f, 2.f, 1.f, PK_PARAM_STEPPED},             \
    {p "_phase", P " PHASE", "", 0.f, 1.f, 0.f, 0},                                        \
    {p "_rise", P " RISE", "ms", 0.f, 10000.f, 0.f, 0},                                    \
    {p "_smooth", P " SMOOTH", "", 0.f, 1.f, 0.f, 0}
#define SOURCES                                                                                                     \
    "OFF|ENV 1|ENV 2|ENV 3|LFO 1|LFO 2|LFO 3|LFO 4|VELOCITY|KEY|MACRO 1|MACRO 2|MACRO 3|MACRO 4|NOTE RANDOM|ENV 4|" \
    "LFO 5|LFO 6|LFO 7|LFO 8|LFO 9|LFO 10|MACRO 5|MACRO 6|MACRO 7|MACRO 8|PRESSURE|PITCH BEND|NOTE RANDOM 2|SLIDE|" \
    "RISE|FALL|MOD WHEEL|ALTERNATE|ONE"
enum { S_OFF, S_ENV1, S_ENV2, S_ENV3, S_LFO1, S_LFO2, S_LFO3, S_LFO4, S_VEL, S_KEY, S_MACRO1, S_MACRO2, S_MACRO3,
       S_MACRO4, S_RANDOM, S_ENV4, S_LFO5, S_LFO6, S_LFO7, S_LFO8, S_LFO9, S_LFO10, S_MACRO5, S_MACRO6, S_MACRO7,
       S_MACRO8, S_PRESSURE, S_BEND, S_RANDOM2, S_SLIDE, S_RISE, S_FALL, S_WHEEL, S_ALT, S_ONE, S_COUNT }; /* 64 at most: a mask */
/* ONE: always 1, a steady push (a controller parked somewhere, as a route's amount) */
#define DESTS                                                                                                    \
    "OFF|A LEVEL|A PITCH|A FINE|A POSITION|A WARP|A DETUNE|A PAN|B LEVEL|B PITCH|B FINE|B POSITION|B WARP|"      \
    "B DETUNE|B PAN|SUB LEVEL|NOISE LEVEL|F1 CUTOFF|F1 RESO|F1 DRIVE|F1 MIX|F2 CUTOFF|F2 RESO|F2 DRIVE|F2 MIX|"   \
    "LFO 1 RATE|LFO 2 RATE|LFO 3 RATE|LFO 4 RATE|AMP|PAN|PITCH|C LEVEL|C PITCH|C FINE|C POSITION|C WARP|"         \
    "C DETUNE|C PAN|A WARP 2|B WARP 2|C WARP 2|F1 VAR|F2 VAR|LFO 5 RATE|LFO 6 RATE|LFO 7 RATE|LFO 8 RATE|"        \
    "LFO 9 RATE|LFO 10 RATE|ENV 2 ATTACK|ENV 2 DECAY|ENV 2 SUSTAIN|ENV 2 RELEASE|ENV 3 ATTACK|ENV 3 DECAY|"       \
    "ENV 3 SUSTAIN|ENV 3 RELEASE|ENV 4 ATTACK|ENV 4 DECAY|ENV 4 SUSTAIN|ENV 4 RELEASE|A START|B START|C START|"   \
    "FX 1 MIX|FX 2 MIX|FX 3 MIX|FX 4 MIX|FX 5 MIX|FX 6 MIX|FX 7 MIX|FX 8 MIX|FX 1 A|FX 2 A|FX 3 A|FX 4 A|"        \
    "FX 5 A|FX 6 A|FX 7 A|FX 8 A|FX 1 B|FX 2 B|FX 3 B|FX 4 B|FX 5 B|FX 6 B|FX 7 B|FX 8 B|"                        \
    "FX 9 MIX|FX 10 MIX|FX 11 MIX|FX 12 MIX|FX 9 A|FX 10 A|FX 11 A|FX 12 A|FX 9 B|FX 10 B|FX 11 B|FX 12 B|"      \
    "BUS 1 SEND|BUS 2 SEND|AMP ATTACK|AMP DECAY|AMP SUSTAIN|AMP RELEASE|"                                        \
    "FX 1 C|FX 2 C|FX 3 C|FX 4 C|FX 5 C|FX 6 C|FX 7 C|FX 8 C|FX 9 C|FX 10 C|FX 11 C|FX 12 C|FX 1 D|FX 2 D|FX 3 D|FX 4 D|FX 5 D|FX 6 D|FX 7 D|FX 8 D|FX 9 D|FX 10 D|FX 11 D|FX 12 D|FX 1 E|FX 2 E|FX 3 E|FX 4 E|FX 5 E|FX 6 E|FX 7 E|FX 8 E|FX 9 E|FX 10 E|FX 11 E|FX 12 E|FX 1 F|FX 2 F|FX 3 F|FX 4 F|FX 5 F|FX 6 F|FX 7 F|FX 8 F|FX 9 F|FX 10 F|FX 11 F|FX 12 F|"   \
    "F1 LEVEL|F2 LEVEL|NOISE COLOR|NOISE PAN|SUB PAN|SUB PITCH|A WIDTH|B WIDTH|C WIDTH|A SCAN|B SCAN|C SCAN|"   \
    "LFO 1 SMOOTH|LFO 2 SMOOTH|LFO 3 SMOOTH|LFO 4 SMOOTH|LFO 5 SMOOTH|LFO 6 SMOOTH|LFO 7 SMOOTH|LFO 8 SMOOTH|LFO 9 SMOOTH|LFO 10 SMOOTH|LFO 1 PHASE|LFO 2 PHASE|LFO 3 PHASE|LFO 4 PHASE|LFO 5 PHASE|LFO 6 PHASE|LFO 7 PHASE|LFO 8 PHASE|LFO 9 PHASE|LFO 10 PHASE|"   \
    "FX 1 LEVEL|FX 2 LEVEL|FX 3 LEVEL|FX 4 LEVEL|FX 5 LEVEL|FX 6 LEVEL|FX 7 LEVEL|FX 8 LEVEL|FX 9 LEVEL|FX 10 LEVEL|FX 11 LEVEL|FX 12 LEVEL|FX 1 LO CUT|FX 2 LO CUT|FX 3 LO CUT|FX 4 LO CUT|FX 5 LO CUT|FX 6 LO CUT|FX 7 LO CUT|FX 8 LO CUT|FX 9 LO CUT|FX 10 LO CUT|FX 11 LO CUT|FX 12 LO CUT|FX 1 HI CUT|FX 2 HI CUT|FX 3 HI CUT|FX 4 HI CUT|FX 5 HI CUT|FX 6 HI CUT|FX 7 HI CUT|FX 8 HI CUT|FX 9 HI CUT|FX 10 HI CUT|FX 11 HI CUT|FX 12 HI CUT|"   \
    "AMP CURVE A|AMP CURVE D|AMP CURVE R|ENV 2 CURVE A|ENV 2 CURVE D|ENV 2 CURVE R|ENV 3 CURVE A|ENV 3 CURVE D|ENV 3 CURVE R|ENV 4 CURVE A|ENV 4 CURVE D|ENV 4 CURVE R|A PHASE|B PHASE|C PHASE|A BALANCE|B BALANCE|C BALANCE|SUB BALANCE|NOISE BALANCE|"   \
    "FX 1 WET LO|FX 2 WET LO|FX 3 WET LO|FX 4 WET LO|FX 5 WET LO|FX 6 WET LO|FX 7 WET LO|FX 8 WET LO|FX 9 WET LO|FX 10 WET LO|FX 11 WET LO|FX 12 WET LO|FX 1 WET HI|FX 2 WET HI|FX 3 WET HI|FX 4 WET HI|FX 5 WET HI|FX 6 WET HI|FX 7 WET HI|FX 8 WET HI|FX 9 WET HI|FX 10 WET HI|FX 11 WET HI|FX 12 WET HI"
/* destinations keep their numbers (presets store them): ones added later go on the end */
enum { D_OFF, D_SUB = 15, D_NOISE = 16, D_F1_CUT = 17, D_F2_CUT = 21, D_AMP = 29, D_PAN = 30, D_PITCH = 31,
       D_F1_VAR = 42, D_ENV = 50, D_FX_MIX = 65, D_FX_A = 73, D_FX_B = 81, D_FX9_MIX = 89, D_FX9_A = 93,
       D_FX9_B = 97, D_BUS = 101, D_AMPENV = 103, D_FX_C = 107 /* C-F, 12 slots each */, D_F_LEVEL = 155,
       D_NZ_COLOR = 157, D_NZ_PAN = 158, D_SUB_PAN = 159, D_SUB_PITCH = 160, D_WIDTH0 = 161, D_SCAN0 = 164,
       D_LFO_SMOOTH0 = 167, D_LFO_PHASE0 = 177, D_FX_OUT = 187, D_FX_LO = 199, D_FX_HI = 211,
       D_AMP_CURVE = 223, D_ENV_CURVE = 226, D_OPHASE0 = 235, D_BALANCE0 = 238, D_FX_WLO = 243, D_FX_WHI = 255, D_COUNT = 267 };
static inline int d_fx_mix(int s) { return s < 8 ? D_FX_MIX + s : D_FX9_MIX + s - 8; }
static inline int d_fx_a(int s) { return s < 8 ? D_FX_A + s : D_FX9_A + s - 8; }
static inline int d_fx_b(int s) { return s < 8 ? D_FX_B + s : D_FX9_B + s - 8; }
static inline int d_fx_knob(int s, int k) { return k == 0 ? d_fx_a(s) : k == 1 ? d_fx_b(s) : D_FX_C + 12 * (k - 2) + s; }
static const int D_LEVEL[NOSC] = {1, 8, 32}, D_OPITCH[NOSC] = {2, 9, 33}, D_FINE[NOSC] = {3, 10, 34},
                 D_POS[NOSC] = {4, 11, 35}, D_WARP[NOSC] = {5, 12, 36}, D_DETUNE[NOSC] = {6, 13, 37},
                 D_OPAN[NOSC] = {7, 14, 38}, D_WARP2[NOSC] = {39, 40, 41}, D_START[NOSC] = {62, 63, 64};
static inline int d_lfo(int l) { return l < 4 ? 25 + l : 44 + (l - 4); }
#define MOD_PARAMS(n)                                                                         \
    {"mod" #n "_source", "MOD " #n " SOURCE", SOURCES, 0.f, S_COUNT - 1.f, 0.f, PK_PARAM_STEPPED}, \
    {"mod" #n "_dest", "MOD " #n " DEST", DESTS, 0.f, D_COUNT - 1.f, 0.f, PK_PARAM_STEPPED},       \
    {"mod" #n "_amount", "MOD " #n " AMOUNT", "", -1.f, 1.f, 0.f, 0},                             \
    {"mod" #n "_aux", "MOD " #n " AUX", SOURCES, 0.f, S_COUNT - 1.f, 0.f, PK_PARAM_STEPPED},       \
    {"mod" #n "_curve", "MOD " #n " CURVE", "", -2.f, 2.f, 0.f, 0},                              \
    {"mod" #n "_bipolar", "MOD " #n " BIPOLAR", "OFF|ON|UNI", 0.f, 2.f, 0.f, PK_PARAM_STEPPED}
#define FX_PARAMS(n)                                                                          \
    {"fx" #n "_type", "FX " #n " TYPE", FX_NAMES, 0.f, FX_TYPES - 1.f, 0.f, PK_PARAM_STEPPED},    \
    {"fx" #n "_mix", "FX " #n " MIX", "", 0.f, 1.f, 0.3f, 0},                                     \
    {"fx" #n "_a", "FX " #n " A", "", 0.f, 1.f, 0.5f, 0},                                         \
    {"fx" #n "_b", "FX " #n " B", "", 0.f, 1.f, 0.5f, 0},                                         \
    {"fx" #n "_c", "FX " #n " C", "", 0.f, 1.f, 0.5f, 0},                                         \
    {"fx" #n "_d", "FX " #n " D", "", 0.f, 1.f, 0.5f, 0},                                         \
    {"fx" #n "_e", "FX " #n " E", "", 0.f, 1.f, 0.5f, 0},                                         \
    {"fx" #n "_f", "FX " #n " F", "", 0.f, 1.f, 0.5f, 0},                                         \
    {"fx" #n "_g", "FX " #n " G", "", 0.f, 1.f, 0.f, 0},                                          \
    {"fx" #n "_h", "FX " #n " H", "", 0.f, 1.f, 0.f, 0},                                          \
    {"fx" #n "_place", "FX " #n " PLACE", PLACES, 0.f, 7.f, 0.f, PK_PARAM_STEPPED},              \
    {"fx" #n "_out", "FX " #n " LEVEL", "dB", -24.f, 24.f, 0.f, 0},                                \
    {"fx" #n "_lo", "FX " #n " LO CUT", "Hz", 20.f, 20000.f, 20.f, PK_PARAM_LOG},                  \
    {"fx" #n "_hi", "FX " #n " HI CUT", "Hz", 20.f, 20000.f, 20000.f, PK_PARAM_LOG},                \
    {"fx" #n "_wlo", "FX " #n " WET LO CUT", "Hz", 20.f, 20000.f, 20.f, PK_PARAM_LOG},             \
    {"fx" #n "_whi", "FX " #n " WET HI CUT", "Hz", 20.f, 20000.f, 20000.f, PK_PARAM_LOG}
/* where an effect slot runs: the main rack, a send bus, or one band of the main rack split in three */
#define PLACES "MAIN|BUS 1|BUS 2|LOW|MID|HIGH|M|S"
enum { PL_MAIN, PL_BUS1, PL_BUS2, PL_LOW, PL_MID, PL_HIGH, PL_M, PL_S }; /* M, S: the main rack as mid and side */

enum { T_TABLE, T_SAMPLE, T_GRAIN, T_SPECTRAL }; /* OSC TYPE */
#define GR_MAX UNI /* grains at once, per oscillator per voice (each with one of the copies' readers) */
#define SP_FRAMES 64 /* a SPECTRAL table's frames, spread along the sample */
enum { OSC_LEVEL, OSC_OCTAVE, OSC_SEMI, OSC_FINE, OSC_POS, OSC_WARP, OSC_UNISON, OSC_DETUNE, OSC_WIDTH, OSC_PAN,
       OSC_PHASE, OSC_RANDOM, OSC_WARP_MODE, OSC_WARP2, OSC_WARP2_MODE, OSC_WARP_SRC, OSC_BLEND, OSC_TYPE, OSC_ROUTE,
       OSC_START, OSC_LOOP, OSC_LOOP_START, OSC_LOOP_END, OSC_KEYTRACK, OSC_KEY_LO, OSC_KEY_HI, OSC_SMP_RANDOM, OSC_SCAN, OSC_BALANCE, OSC_STACK, OSC_SPREAD, OSC_N };
enum { FL_TYPE, FL_CUT, FL_RES, FL_DRV, FL_KEY, FL_MIX, FL_VAR, FL_SPREAD, FL_N };
enum { EP_A, EP_D, EP_S, EP_R, EP_H, EP_CA, EP_CD, EP_CR, EP_N };
enum { LP_RATE, LP_SYNC, LP_SHAPE, LP_MODE, LP_PHASE, LP_RISE, LP_SMOOTH, LP_N };
enum { MP_SRC, MP_DST, MP_AMT, MP_AUX, MP_CURVE, MP_BIP, MP_N };
enum { FP_TYPE, FP_MIX, FP_K, FP_PLACE = FP_K + FX_KNOBS, FP_OUT, FP_LO, FP_HI, FP_WLO, FP_WHI, FP_N };
enum { BS_SEND1, BS_SEND2, BS_SPLIT_LO, BS_SPLIT_HI, BS_DRIVE, BS_RETURN, BS_WHEEL, BS_SLOPE, BS_GAIN, BS_MAIN, BS_DRIFT,
       BS_SRC, /* each source's own send to bus 1 and 2: A, B, C, SUB, NOISE, FILTER 1, FILTER 2 */
       BS_FOUT = BS_SRC + 14, /* how much of each filter goes on to the main */
       BS_N = BS_FOUT + 2 };
enum { AE_HOLD, AE_CA, AE_CD, AE_CR, AE_RISE, AE_RSYNC, AE_FALL, AE_N };
enum { prism_A = 0, prism_SUB = NOSC * OSC_N, prism_NOISE = prism_SUB + 6, prism_F1 = prism_NOISE + 8,
       prism_F2 = prism_F1 + FL_N, prism_ROUTE = prism_F2 + FL_N, prism_ENV = prism_ROUTE + 1,
       prism_LFO = prism_ENV + NENV * EP_N, prism_MACRO = prism_LFO + NLFO * LP_N, prism_MOD = prism_MACRO + NMAC,
       prism_FX = prism_MOD + NMOD * MP_N, prism_BUS = prism_FX + FX_SLOTS * FP_N, prism_AMPENV = prism_BUS + BS_N,
       prism_LEVEL = prism_AMPENV + AE_N,
       prism_COUNT = prism_LEVEL + PK_POLY_COUNT };
enum { SB_LEVEL, SB_OCTAVE, SB_SHAPE, SB_ROUTE, SB_BALANCE, SB_FOLLOW };
enum { NZ_LEVEL, NZ_COLOR, NZ_TYPE, NZ_PITCH, NZ_ROUTE, NZ_PHASE, NZ_RANDOM, NZ_BALANCE };

static const pk_param_info prism_params[prism_COUNT] = {
    OSC_PARAMS("a", "A", 0.8f, 1.f),
    OSC_PARAMS("b", "B", 0.f, 0.f), /* B and C start silent */
    OSC_PARAMS("c", "C", 0.f, 0.f),
    {"sub_level", "SUB LEVEL", "", 0.f, 1.f, 0.f, 0},
    {"sub_octave", "SUB OCTAVE", "-2|-1|0|+1|+2", 0.f, 4.f, 1.f, PK_PARAM_STEPPED},
    {"sub_shape", "SUB SHAPE", "SINE|TRIANGLE|SAW|SQUARE", 0.f, 3.f, 0.f, PK_PARAM_STEPPED},
    {"sub_route", "SUB ROUTE", ROUTES, 0.f, 4.f, R_BOTH, PK_PARAM_STEPPED},
    {"sub_balance", "SUB BALANCE", "", 0.f, 1.f, 0.5f, 0},
    {"sub_follow", "SUB FOLLOW", "OSC A|KEY", 0.f, 1.f, 0.f, PK_PARAM_STEPPED},
    {"noise_level", "NOISE LEVEL", "", 0.f, 1.f, 0.f, 0},
    {"noise_color", "NOISE COLOR", "", -1.f, 1.f, 0.f, 0},
    {"noise_type", "NOISE TYPE", "WHITE|SAMPLE", 0.f, 1.f, 0.f, PK_PARAM_STEPPED},
    {"noise_pitch", "NOISE PITCH", "OFF|ON", 0.f, 1.f, 0.f, PK_PARAM_STEPPED},
    {"noise_route", "NOISE ROUTE", ROUTES, 0.f, 4.f, R_BOTH, PK_PARAM_STEPPED},
    {"noise_phase", "NOISE PHASE", "", 0.f, 1.f, 0.f, 0},
    {"noise_random", "NOISE RANDOM", "", 0.f, 1.f, 1.f, 0},
    {"noise_balance", "NOISE BALANCE", "", 0.f, 1.f, 0.5f, 0},
    FILTER_PARAMS("f1", "F1", 2.f),
    FILTER_PARAMS("f2", "F2", 0.f),
    {"route", "ROUTE", "SERIAL|PARALLEL", 0.f, 1.f, 0.f, PK_PARAM_STEPPED},
    ENV_PARAMS("env2", "ENV 2", 5.f, 600.f, 0.3f, 400.f),
    ENV_PARAMS("env3", "ENV 3", 5.f, 1500.f, 0.f, 400.f),
    ENV_PARAMS("env4", "ENV 4", 5.f, 800.f, 0.f, 400.f),
    LFO_PARAMS("lfo1", "LFO 1", 2.f), LFO_PARAMS("lfo2", "LFO 2", 0.5f), LFO_PARAMS("lfo3", "LFO 3", 5.f),
    LFO_PARAMS("lfo4", "LFO 4", 0.1f), LFO_PARAMS("lfo5", "LFO 5", 1.f), LFO_PARAMS("lfo6", "LFO 6", 3.f),
    LFO_PARAMS("lfo7", "LFO 7", 0.25f), LFO_PARAMS("lfo8", "LFO 8", 7.f), LFO_PARAMS("lfo9", "LFO 9", 0.7f),
    LFO_PARAMS("lfo10", "LFO 10", 4.f),
    {"macro1", "MACRO 1", "", 0.f, 1.f, 0.f, 0}, {"macro2", "MACRO 2", "", 0.f, 1.f, 0.f, 0},
    {"macro3", "MACRO 3", "", 0.f, 1.f, 0.f, 0}, {"macro4", "MACRO 4", "", 0.f, 1.f, 0.f, 0},
    {"macro5", "MACRO 5", "", 0.f, 1.f, 0.f, 0}, {"macro6", "MACRO 6", "", 0.f, 1.f, 0.f, 0},
    {"macro7", "MACRO 7", "", 0.f, 1.f, 0.f, 0}, {"macro8", "MACRO 8", "", 0.f, 1.f, 0.f, 0},
    MOD_PARAMS(1), MOD_PARAMS(2), MOD_PARAMS(3), MOD_PARAMS(4), MOD_PARAMS(5), MOD_PARAMS(6), MOD_PARAMS(7),
    MOD_PARAMS(8), MOD_PARAMS(9), MOD_PARAMS(10), MOD_PARAMS(11), MOD_PARAMS(12), MOD_PARAMS(13), MOD_PARAMS(14),
    MOD_PARAMS(15), MOD_PARAMS(16), MOD_PARAMS(17), MOD_PARAMS(18), MOD_PARAMS(19), MOD_PARAMS(20), MOD_PARAMS(21),
    MOD_PARAMS(22), MOD_PARAMS(23), MOD_PARAMS(24), MOD_PARAMS(25), MOD_PARAMS(26), MOD_PARAMS(27), MOD_PARAMS(28),
    MOD_PARAMS(29), MOD_PARAMS(30), MOD_PARAMS(31), MOD_PARAMS(32), MOD_PARAMS(33), MOD_PARAMS(34), MOD_PARAMS(35),
    MOD_PARAMS(36), MOD_PARAMS(37), MOD_PARAMS(38), MOD_PARAMS(39), MOD_PARAMS(40), MOD_PARAMS(41), MOD_PARAMS(42),
    MOD_PARAMS(43), MOD_PARAMS(44), MOD_PARAMS(45), MOD_PARAMS(46), MOD_PARAMS(47), MOD_PARAMS(48), MOD_PARAMS(49),
    MOD_PARAMS(50), MOD_PARAMS(51), MOD_PARAMS(52), MOD_PARAMS(53), MOD_PARAMS(54), MOD_PARAMS(55), MOD_PARAMS(56),
    MOD_PARAMS(57), MOD_PARAMS(58), MOD_PARAMS(59), MOD_PARAMS(60), MOD_PARAMS(61), MOD_PARAMS(62), MOD_PARAMS(63),
    MOD_PARAMS(64),
    FX_PARAMS(1), FX_PARAMS(2), FX_PARAMS(3), FX_PARAMS(4), FX_PARAMS(5), FX_PARAMS(6), FX_PARAMS(7), FX_PARAMS(8),
    FX_PARAMS(9), FX_PARAMS(10), FX_PARAMS(11), FX_PARAMS(12),
    {"bus1_send", "BUS 1 SEND", "", 0.f, 1.f, 0.f, 0},
    {"bus2_send", "BUS 2 SEND", "", 0.f, 1.f, 0.f, 0},
    {"split_low", "SPLIT LOW", "Hz", 40.f, 2000.f, 200.f, PK_PARAM_LOG},
    {"split_high", "SPLIT HIGH", "Hz", 500.f, 16000.f, 3000.f, PK_PARAM_LOG},
    {"rack_drive", "RACK DRIVE", "dB", 0.f, 36.f, 0.f, 0},
    {"bus_return", "BUS RETURN", "AFTER|INTO", 0.f, 1.f, 0.f, PK_PARAM_STEPPED},
    {"mod_wheel", "MOD WHEEL", "", 0.f, 1.f, 0.f, 0}, /* where the wheel sits: the MOD WHEEL source */
    {"split_slope", "SPLIT SLOPE", "12 dB|24 dB", 0.f, 1.f, 0.f, PK_PARAM_STEPPED},
    {"out_gain", "OUTPUT", "dB", -12.f, 24.f, 0.f, 0}, /* after the rack: makeup past LEVEL at full */
    {"main_send", "MAIN", "", 0.f, 1.f, 1.f, 0}, /* how much of the voices goes straight to the main rack */
    {"drift", "DRIFT", "ct", 0.f, 30.f, 0.f, 0}, /* how far each unison copy wanders in pitch on its own */
    /* a source's own send to a bus, beside BUS 1 and 2 SEND (which send everything): the source as
     * the voice plays it, before the filters; a filter's is what comes out of it */
    {"a_bus1", "A > BUS 1", "", 0.f, 1.f, 0.f, 0},
    {"a_bus2", "A > BUS 2", "", 0.f, 1.f, 0.f, 0},
    {"b_bus1", "B > BUS 1", "", 0.f, 1.f, 0.f, 0},
    {"b_bus2", "B > BUS 2", "", 0.f, 1.f, 0.f, 0},
    {"c_bus1", "C > BUS 1", "", 0.f, 1.f, 0.f, 0},
    {"c_bus2", "C > BUS 2", "", 0.f, 1.f, 0.f, 0},
    {"sub_bus1", "SUB > BUS 1", "", 0.f, 1.f, 0.f, 0},
    {"sub_bus2", "SUB > BUS 2", "", 0.f, 1.f, 0.f, 0},
    {"noise_bus1", "NOISE > BUS 1", "", 0.f, 1.f, 0.f, 0},
    {"noise_bus2", "NOISE > BUS 2", "", 0.f, 1.f, 0.f, 0},
    {"f1_bus1", "F1 > BUS 1", "", 0.f, 1.f, 0.f, 0},
    {"f1_bus2", "F1 > BUS 2", "", 0.f, 1.f, 0.f, 0},
    {"f2_bus1", "F2 > BUS 1", "", 0.f, 1.f, 0.f, 0},
    {"f2_bus2", "F2 > BUS 2", "", 0.f, 1.f, 0.f, 0},
    {"f1_out", "F1 > MAIN", "", 0.f, 4.f, 1.f, 0}, /* at nothing a filter is heard only through its sends; past 1 louder */
    {"f2_out", "F2 > MAIN", "", 0.f, 4.f, 1.f, 0},
    {"amp_hold", "HOLD", "ms", 0.f, 5000.f, 0.f, 0},
    {"amp_curve_a", "CURVE A", "", -1.f, 1.f, 0.f, 0},
    {"amp_curve_d", "CURVE D", "", -1.f, 1.f, 0.f, 0},
    {"amp_curve_r", "CURVE R", "", -1.f, 1.f, 0.f, 0},
    {"rise_time", "RISE TIME", "ms", 10.f, 120000.f, 4000.f, PK_PARAM_LOG},
    {"rise_sync", "RISE SYNC", "OFF|1 BEAT|2 BEATS|1 BAR|2 BARS|4 BARS|8 BARS|16 BARS|32 BARS", 0.f, 8.f, 0.f, PK_PARAM_STEPPED},
    {"fall_time", "FALL TIME", "ms", 10.f, 30000.f, 500.f, PK_PARAM_LOG},
    PK_POLY_PARAMS(2.f, 400.f, 0.8f, 300.f),
};

/* ---- state ----------------------------------------------------------------------------------- */
typedef struct {
    float root, lo, hi, vlo, vhi, sr;
    int start, len;
} pzone;
typedef struct { /* a sample oscillator's sound: zones over one buffer or stream */
    float *audio, *side; /* side: (left - right) / 2, when it was recorded in stereo */
    int stream, side_stream, frames, nz;
    pzone z[MAX_ZONES];
} psample;
typedef struct {
    float level, from, x;
    int stage;
} env;
enum { E_ATTACK, E_HOLD, E_DECAY, E_SUSTAIN, E_RELEASE, E_IDLE };
typedef struct {
    double ph[NOSC][UNI];     /* a sample's position (frames into the zone) */
    float drift[NOSC][UNI], drift_to[NOSC][UNI]; /* DRIFT: where each copy's pitch sits (-1..1) and is heading */
    float drift_left[NOSC][UNI];                 /* seconds until it picks somewhere new */
    uint32_t ph32[NOSC][UNI]; /* a table's phase: the whole cycle is 2^32 */
    float lut[NOSC][2][LUT_N + 1], lut_amt[NOSC][2]; /* each warp's shape, made when its amount moves */
    int lut_mode[NOSC][2];
    float prev[NOSC][CR];     /* each oscillator's last block: FM from one not worked out yet */
    float fout[2][CR];        /* each filter's last block (mono): a warp from F1 or F2 runs a block behind */
    uint32_t rng;
    signed char dir[NOSC][UNI];
    unsigned char done[NOSC][UNI];
    pk_reader rd[NOSC][UNI], rs[NOSC][UNI]; /* rs: the side's */
    int zone[NOSC];
    float wst[NOSC][UNI][5];  /* per copy: the warp filter's state [0, 2..4], its last sample [1] (SELF FM) */
    float sub_ph;
    double nz_pos;
    pk_reader nz_rd, nz_srd;
    float noise_lp[2];
    pk_svf sv[2][2][4];       /* filter, channel, stage */
    float st[2][2][8];
    float *comb[2];
    int comb_at[2], key;
    env e[NENV];
    float lfo_ph[NLFO], lfo_held[NLFO], lfo_prev[NLFO], lfo_sm[NLFO], lfo_x[NLFO][3];
    float age;                /* seconds since the note began: the LFOs' RISE */
    float rnd, rnd2, press, slide, alt;
    env amp;        /* the amp envelope, when it has a hold or curves (else pk_voice_adsr runs it) */
    float amp_out;  /* its level at the end of the last block, ramped from */
    float src[S_COUNT];       /* its sources as last worked out: the rack follows the newest's */
    struct grain {            /* GRANULAR: a grain plays a stretch of the sample through a window */
        double pos, inc;
        float age, len, pl, pr; /* samples in, how long, its pan's two gains */
    } gr[NOSC][GR_MAX];
    float gr_due[NOSC];       /* samples until the next grain */
    double scan[NOSC];        /* GRANULAR, SPECTRAL: seconds of the sample SCAN has moved through */
    float rise, fall;         /* RISE: 0-1 from the note's start; FALL: 0-1 from its release */
} pvoice;
typedef struct {
    int src, dst, aux, bip;
    float amt, curve;
} route_t;
struct prism;
typedef struct { /* a thread that takes voices when there are some to take */
    struct prism *m;
    int id;
    pk_thread th;
    float buf[2 * CHUNK], loud;
    float sbuf[4 * CHUNK]; /* what its voices' sources send the buses themselves: bus 1 L R, then bus 2 */
    unsigned buf_gen; /* the round its buffer holds */
} pworker;
typedef struct prism {
    const pk_ctx *ctx;
    float sr, p[prism_COUNT];
    pk_poly poly;
    float *mip[NOSC];
    int frames[NOSC];
    float *spec[NOSC];        /* SPECTRAL: the sample's spectrum along it, as a table of its own */
    int spec_frames[NOSC];
    float spec_secs[NOSC];    /* how long the sample its frames came from is */
    psample smp[NOSC];
    float *nz_audio, *nz_side; /* the noise's sample mixed down, and what that lost (a stereo one) */
    int nz_stream, nz_frames, nz_side_stream;
    float nz_rate;
    float lfo_tab[NLFO][LFO_TAB];
    pvoice v[PK_POLY_VOICES];
    float *combs;
    float lfo_ph[NLFO], lfo_held[NLFO], lfo_prev[NLFO], lfo_x[NLFO][3]; /* the FREE ones */
    float press, slide;
    uint32_t rng, lfo_rng; /* lfo_rng: the FREE LFOs' own, so they never move the notes' random starts */
    int newest, max_uni, alt; /* ALTERNATE: flips with each note */
    float max_ir;
    pfx fx[FX_SLOTS];
    pk_svf cut[FX_SLOTS][2][2]; /* each slot's LO CUT and HI CUT, per channel */
    float mixbuf[2 * CHUNK], wet[2 * CHUNK];
    float sendbuf[4 * CHUNK]; /* the sources' own sends this block (bus 1 L R, bus 2 L R), when src_sends */
    int src_sends;
    float busbuf[2][2 * CHUNK], band[3][2 * CHUNK]; /* the send buses; the main rack split low, mid, high */
    float split_st[2][4];                             /* per channel: the two crossovers' states */
    pk_svf split_sv[2][12];                           /* the same at 24 dB: Linkwitz-Riley, four filters each */
    int bus_used;                                     /* a slot sits on a bus: its tail rings on */
    int hush;
    _Atomic float show[7], show_lfo[NLFO], show_env[4]; /* for the views: written here, read on theirs */
    /* voices over cores (load_sample 7195's fourth number): each round the audio thread posts
     * the voices to play; whoever is free takes the next by ticket (round << 8 | index), the
     * audio thread too, so it only ever waits for a voice already being played */
    int nworkers, quit;
    pworker wk[MAX_WORKERS];
    pk_mutex mu;
    pk_cond go;
    unsigned gen;
    atomic_uint ticket, finished;
    int job_list[PK_POLY_VOICES], job_n, job_frames, job_nr;
    const route_t *job_routes;
    const float *job_free;
    struct tbuild { /* a table made ready on its own thread, while the old one plays */
        pk_thread th;
        int started;
        float *data, *result;
        int frames, count;
        atomic_int state; /* 0 nothing, 1 being made, 2 ready, 3 failed */
    } bld[NOSC];
} prism;

static float urand(uint32_t *s) {
    *s = *s * 1664525u + 1013904223u;
    return (float)(*s >> 8) / 16777216.f;
}

/* A control's value moved by `mod` (a sum of amounts times sources), kept in its range. */
static float modded(const prism *m, int param, float mod) {
    const pk_param_info *in = &prism_params[param];
    float v = m->p[param];
    if (mod == 0.f) return v;
    if (in->flags & PK_PARAM_LOG) v *= powf(in->max / in->min, mod);
    else v += mod * (in->max - in->min);
    return clampf(v, in->min, in->max);
}

/* ---- envelopes and LFOs ------------------------------------------------------------------------ */
/* Stage curves, c in -1..1. A rise is straight at c = 0 and bends as (1 - e^-kx) / (1 - e^-k), k up to
 * +-66 at the ends (fast first above 0, slow first below). A fall is the old exponential at c = 0
 * (k = 6.9), steeper up to k = 27.6 at +1, and below 0 eases through straight (c about -0.33)
 * to slow first, k = -66 at -1. */
static inline float bend(float x, float k) { return fabsf(k) < 1e-4f ? x : (1.f - expf(-k * x)) / (1.f - expf(-k)); }
static inline float curve_up(float x, float c) {
    return c == 0.f ? x : bend(x, (c < 0.f ? -1.f : 1.f) * (powf(67.f, fabsf(c)) - 1.f));
}
static inline float curve_down(float x, float c) { /* 0 -> 1 over the stage */
    if (c >= 0.f) return bend(x, 6.9078f * powf(4.f, c));
    float g = 2.0677f + c * 6.2724f; /* log(1 + 6.9078) down to -log(1 + 66) */
    return bend(x, (g < 0.f ? -1.f : 1.f) * (expf(fabsf(g)) - 1.f));
}
static float env_step(env *e, int gate, const float *q, float sr, int n) {
    float ms = (float)n / sr * 1000.f;
    if (!gate && e->stage < E_RELEASE) e->stage = E_RELEASE, e->from = e->level, e->x = 0.f;
    switch (e->stage) {
    case E_ATTACK:
        e->x += ms / fmaxf(q[EP_A], 0.5f);
        if (e->x >= 1.f) e->level = 1.f, e->stage = E_HOLD, e->x = 0.f;
        else e->level = e->from + (1.f - e->from) * curve_up(e->x, q[EP_CA]);
        break;
    case E_HOLD:
        e->x += q[EP_H] > 0.f ? ms / q[EP_H] : 1.f;
        if (e->x >= 1.f) e->stage = E_DECAY, e->x = 0.f;
        break;
    case E_DECAY:
        e->x += ms / fmaxf(q[EP_D], 1.f);
        if (e->x >= 1.f) e->level = q[EP_S], e->stage = E_SUSTAIN;
        else e->level = 1.f - (1.f - q[EP_S]) * curve_down(e->x, q[EP_CD]);
        break;
    case E_SUSTAIN: e->level = q[EP_S]; break;
    case E_RELEASE:
        e->x += ms / fmaxf(q[EP_R], 1.f);
        if (e->x >= 1.f) e->level = 0.f, e->stage = E_IDLE;
        else e->level = pk_fade(e->from * (1.f - curve_down(e->x, q[EP_CR])), 1.f);
        break;
    default: e->level = 0.f; break;
    }
    return e->level;
}
static float lfo_hz(prism *m, int l, float mod) {
    const float *q = m->p + prism_LFO + LP_N * l;
    int sync = (int)(q[LP_SYNC] + 0.5f);
    float hz;
    if (sync > 0 && sync < PK_DIVISION_COUNT) {
        float bpm = m->ctx && m->ctx->bpm > 0.f ? m->ctx->bpm : 120.f;
        hz = bpm / 60.f / pk_division_beats[sync];
    } else {
        hz = q[LP_RATE];
    }
    return hz * powf(2000.f, mod); /* the whole range, 0.02..40 Hz, is about 2000x */
}
/* An LFO's value at phase ph; held/prev are its random steps, x its chaos. */
static float lfo_value(const prism *m, int l, float ph, float held, float prev, const float *x) {
    int shape = (int)(m->p[prism_LFO + LP_N * l + LP_SHAPE] + 0.5f);
    switch (shape) {
    case LS_TRI: return ph < 0.5f ? 4.f * ph - 1.f : 3.f - 4.f * ph;
    case LS_UP: return 2.f * ph - 1.f;
    case LS_DOWN: return 1.f - 2.f * ph;
    case LS_SQUARE: return ph < 0.5f ? 1.f : -1.f;
    case LS_RANDOM: return held;
    case LS_SMOOTH: {
        float t = ph * ph * (3.f - 2.f * ph);
        return prev + (held - prev) * t;
    }
    case LS_DRAWN: {
        float f = ph * (LFO_TAB - 1);
        int i = (int)f;
        if (i >= LFO_TAB - 1) return m->lfo_tab[l][LFO_TAB - 1];
        return m->lfo_tab[l][i] + (m->lfo_tab[l][i + 1] - m->lfo_tab[l][i]) * (f - (float)i);
    }
    case LS_LORENZ: return clampf(x[0] / 20.f, -1.f, 1.f);
    case LS_ROSSLER: return clampf(x[0] / 12.f, -1.f, 1.f);
    default: return sinf(2.f * (float)M_PI * ph);
    }
}
/* Move an LFO on by `cycles` of its own: phase, random steps and chaos (ONCE: stop at the end). */
static void lfo_advance(prism *m, uint32_t *rng, int l, float *ph, float *held, float *prev, float *x, float cycles, int once) {
    int shape = (int)(m->p[prism_LFO + LP_N * l + LP_SHAPE] + 0.5f);
    if (shape == LS_LORENZ || shape == LS_ROSSLER) {
        if (x[0] == 0.f && x[1] == 0.f && x[2] == 0.f) x[0] = 0.1f + urand(rng), x[1] = 0.f, x[2] = 0.f;
        float t = cycles * (shape == LS_LORENZ ? 1.5f : 6.f);
        int steps = (int)ceilf(t / 0.004f);
        if (steps > 64) steps = 64;
        float dt = steps > 0 ? t / (float)steps : 0.f;
        for (int i = 0; i < steps; i++) {
            float dx, dy, dz;
            if (shape == LS_LORENZ) {
                dx = 10.f * (x[1] - x[0]), dy = x[0] * (28.f - x[2]) - x[1], dz = x[0] * x[1] - 2.6667f * x[2];
            } else {
                dx = -x[1] - x[2], dy = x[0] + 0.2f * x[1], dz = 0.2f + x[2] * (x[0] - 5.7f);
            }
            x[0] += dx * dt, x[1] += dy * dt, x[2] += dz * dt;
        }
    }
    *ph += cycles;
    if (*ph >= 1.f) {
        if (once) {
            *ph = 1.f;
            return;
        }
        *ph -= floorf(*ph);
        *prev = *held;
        *held = urand(rng) * 2.f - 1.f;
    }
}

/* ---- oscillators -------------------------------------------------------------------------------- */
typedef struct { /* one oscillator, worked out for a voice's next CR samples */
    int kind, n;              /* kind: 0 off, 1 table, 2 sample */
    float amp, l_amp[UNI], r_amp[UNI];
    double inc[UNI];
    const float *ta, *tb;
    int len;
    float ff;
    int wm[2], src;
    float wa[2], lp_a;
    /* a sample */
    const pzone *z;
    double ls, le;
    int loop;
    /* a table, in fixed point: the read is a shift, a mask and a lerp */
    uint32_t inc32[UNI];
    int lenlog, plain;         /* plain: no warp touches the phase or the sample */
    const float *lut[2];       /* a warp's curve, when it's one of those (BEND, ASYM, MIRROR, PHASE DIST) */
    float sync[2], pwm[2], flip[2], fm, self_fm;
    float eo;                  /* EVEN/ODD: + keeps the even harmonics, - the odd */
    int needs_src, outwarp;
    /* GRANULAR */
    double g_pos, g_spray, g_ratio; /* where grains start (frames into the zone), how far they wander, pitch */
    float g_len, g_every, g_detune, g_width; /* grain length and spacing in samples, cents of spread, pan */
    float g_under;            /* PHASE: how far under way the grains are when a note starts (0-1) */
} osc_now;

static inline double warp_phase(int mode, float a, double p, float *mask);
static inline int lut_warp(int w) { return w == W_BEND || w == W_ASYM || w == W_MIRROR || w == W_PD; }
static inline int out_warp(int w) {
    return w >= W_QUANT && w != W_PD && w != W_SELFFM && w != W_FM && w != W_OFF && w != W_EVENODD && w != W_DEEPFM;
}
static inline int phase_warp(int w) {
    return w == W_BEND || w == W_SYNC || w == W_PWM || w == W_ASYM || w == W_MIRROR || w == W_FLIP || w == W_PD || w == W_SELFFM;
}
static int pick_zone(const psample *s, int note, float vel) {
    /* the zone holding the key and velocity; else, of those holding the key, the one nearest in
     * velocity (a velocity between two layers takes the nearer, not the first); else the nearest
     * root, nearest in velocity among equals */
    int best = -1, in_key = -1;
    float dist = 1e9f, vdist = 1e9f, kvd = 1e9f;
    for (int k = 0; k < s->nz; k++) {
        const pzone *z = &s->z[k];
        const float vd = vel < z->vlo ? z->vlo - vel : (vel > z->vhi ? vel - z->vhi : 0.f);
        if (note >= (int)z->lo && note <= (int)z->hi) {
            if (vd == 0.f) return k; /* velocities 0..1 */
            if (vd < kvd) kvd = vd, in_key = k;
        }
        float d = fabsf((float)note - z->root);
        if (d < dist || (d == dist && vd < vdist)) dist = d, vdist = vd, best = k;
    }
    return in_key >= 0 ? in_key : best;
}
/* where copy u of n sits across DETUNE, -1..1: evenly, or bent toward the middle by SPREAD
 * (about 2 gives an exponential spread, about 1.4 a supersaw-like one) */
static inline float uni_spread(int u, int n, float shape) {
    if (n < 2) return 0.f;
    float s = (float)u / (n - 1) * 2.f - 1.f;
    if (shape == 1.f || shape <= 0.f) return s;
    return (s < 0.f ? -1.f : 1.f) * powf(fabsf(s), shape);
}
static void osc_setup(prism *m, pvoice *v, int w, float note, const float *mod, int n, osc_now *o) {
    const int base = prism_A + w * OSC_N;
    const float *q = m->p + base;
    o->amp = modded(m, base + OSC_LEVEL, mod[D_LEVEL[w]]);
    o->n = 0, o->kind = 0;
    if (o->amp <= 0.0001f) return;
    if ((float)v->key < q[OSC_KEY_LO] || (float)v->key > q[OSC_KEY_HI]) return; /* outside its keys */
    const int type = (int)(q[OSC_TYPE] + 0.5f);
    int sample = type == T_SAMPLE || type == T_GRAIN;
    for (int k = 0; k < 2; k++) {
        o->wm[k] = (int)(q[k ? OSC_WARP2_MODE : OSC_WARP_MODE] + 0.5f);
        o->wa[k] = modded(m, base + (k ? OSC_WARP2 : OSC_WARP), mod[k ? D_WARP2[w] : D_WARP[w]]);
        if (sample && phase_warp(o->wm[k])) o->wm[k] = W_OFF; /* these bend a cycle: tables only */
    }
    o->src = (int)(q[OSC_WARP_SRC] + 0.5f);
    float lpa = 0.f;
    for (int k = 0; k < 2; k++)
        if (o->wm[k] == W_LP || o->wm[k] == W_HP) {
            float a = fabsf(o->wa[k]);
            /* LOW-PASS opens as it turns up (48 Hz to past 20 kHz); HIGH-PASS closes */
            float hz = o->wm[k] == W_LP ? fminf(48.5f * powf(2.f, 9.6f * a), 0.45f * m->sr) : 20.f * powf(1000.f, a);
            lpa = 1.f - expf(-6.2831853f * hz / m->sr);
        }
    o->lp_a = lpa;
    /* a table with KEYTRACK off plays as if every key were middle C (routes move it from there) */
    float pitch = (type != T_SAMPLE && type != T_GRAIN && q[OSC_KEYTRACK] < 0.5f ? 60.f : note) + 12.f * roundf(q[OSC_OCTAVE]) + roundf(q[OSC_SEMI]) + (q[OSC_FINE] + 100.f * mod[D_FINE[w]]) / 100.f +
                  48.f * (mod[D_OPITCH[w]] + mod[D_PITCH]);
    int uni = (int)(q[OSC_UNISON] + 0.5f);
    if (uni < 1) uni = 1;
    if (uni > m->max_uni) uni = m->max_uni;
    float det = modded(m, base + OSC_DETUNE, mod[D_DETUNE[w]]);
    float width = modded(m, base + OSC_WIDTH, mod[D_WIDTH0 + w]), blend = q[OSC_BLEND];
    const int stack = (int)(q[OSC_STACK] + 0.5f);
    float pan = clampf(modded(m, base + OSC_PAN, mod[D_OPAN[w]]) + mod[D_PAN], -1.f, 1.f);
    float wt[UNI], sum = 0.f;
    for (int u = 0; u < uni; u++) {
        int centre = uni == 1 || (uni & 1 ? u == uni / 2 : (u == uni / 2 || u == uni / 2 - 1));
        wt[u] = centre || stack ? 1.f : 2.f * blend; /* a STACK's notes all sound alike */
        sum += wt[u] * wt[u];
    }
    float norm = sum > 0.f ? 1.f / sqrtf(sum) : 0.f;
    float hz = pk_note_hz(pitch);
    if (sample) {
        const psample *s = &m->smp[w];
        if (s->nz <= 0 || v->zone[w] < 0 || v->zone[w] >= s->nz) return;
        o->z = &s->z[v->zone[w]];
        float key = q[OSC_KEYTRACK] >= 0.5f ? pitch - o->z->root : pitch - note;
        double ratio = pow(2.0, key / 12.0) * o->z->sr / m->sr;
        float a = clampf(q[OSC_LOOP_START], 0.f, 1.f), b = clampf(q[OSC_LOOP_END], 0.f, 1.f);
        if (b < a) {
            float t = a;
            a = b, b = t;
        }
        o->ls = a * (o->z->len - 1), o->le = b * (o->z->len - 1);
        if (o->le - o->ls < 16.0) o->le = o->ls + 16.0;
        o->loop = (int)(q[OSC_LOOP] + 0.5f);
        if (type == T_GRAIN) { /* POSITION where, WARP size, WARP 2 density, BLEND spray, DETUNE and WIDTH spread */
            const double span = o->le - o->ls;
            /* SCAN moves the grains on through the sample (1: as fast as it was recorded), round the loop */
            double at = clampf(modded(m, base + OSC_POS, mod[D_POS[w]]), 0.f, 1.f);
            if (v->scan[w] != 0.0) at += v->scan[w] * o->z->sr / (span > 1.0 ? span : 1.0), at -= floor(at);
            o->g_pos = o->ls + at * span;
            v->scan[w] += (double)modded(m, base + OSC_SCAN, mod[D_SCAN0 + w]) * n / m->sr;
            o->g_spray = clampf(q[OSC_BLEND], 0.f, 1.f) * 0.25 * span;
            o->g_ratio = ratio;
            float size = 0.5f * (clampf(o->wa[0], -1.f, 1.f) + 1.f), dens = 0.5f * (clampf(o->wa[1], -1.f, 1.f) + 1.f);
            o->g_len = fmaxf(16.f, 0.010f * powf(50.f, size) * m->sr);        /* 10-500 ms */
            o->g_every = fmaxf(8.f, m->sr / (2.f * powf(100.f, dens)));      /* 2-200 grains a second */
            o->g_detune = det * (uni > 1 ? 1.f : 0.f), o->g_width = width;
            o->g_under = clampf(q[OSC_PHASE], 0.f, 1.f);
            o->wm[0] = o->wm[1] = W_OFF; /* the warps are the grains' controls here */
            o->kind = 3;
            o->n = 1;
            float a = (pan + 1.f) * 0.25f * (float)M_PI;
            o->l_amp[0] = cosf(a) * 1.4142f * o->amp, o->r_amp[0] = sinf(a) * 1.4142f * o->amp;
            o->fm = o->self_fm = 0.f, o->needs_src = o->outwarp = 0;
            return;
        }
        for (int u = 0; u < uni; u++) {
            float spread = uni_spread(u, uni, q[OSC_SPREAD]);
            o->inc[u] = ratio * pow(2.0, spread * det / 1200.0 + stack_iv(stack, u) / 12.0);
            if (v->age == 0.f && mod[D_START[w]] != 0.f) /* the note's first step: START moved by its routes */
                v->ph[w][u] = fmin(fmax(v->ph[w][u] + mod[D_START[w]] * (o->z->len - 2), 0.0), o->z->len - 2.0);
        }
        o->kind = 2;
    } else {
        const float *mipw = type == T_SPECTRAL ? m->spec[w] : m->mip[w];
        if (!mipw) return;
        const int frames = type == T_SPECTRAL ? m->spec_frames[w] : m->frames[w];
        float at = modded(m, base + OSC_POS, mod[D_POS[w]]);
        if (type == T_SPECTRAL && m->spec_secs[w] > 0.f) { /* SCAN: on through the frames, round again at the end */
            if (v->scan[w] != 0.0) at += (float)(v->scan[w] / m->spec_secs[w]), at -= floorf(at);
            v->scan[w] += (double)modded(m, base + OSC_SCAN, mod[D_SCAN0 + w]) * n / m->sr;
        }
        float pos = at * (float)(frames - 1);
        int f0 = (int)pos;
        if (f0 > frames - 2) f0 = frames - 2 < 0 ? 0 : frames - 2;
        int f1 = frames > 1 ? f0 + 1 : f0;
        o->ff = frames > 1 ? clampf(pos - (float)f0, 0.f, 1.f) : 0.f;
        float top = hz * powf(2.f, det / 1200.f), up = 0.f;
        for (int u = 0; u < uni; u++) up = fmaxf(up, stack_iv(stack, u));
        top *= powf(2.f, up / 12.f); /* the highest copy of a STACK picks how smooth a table it reads */
        for (int k = 0; k < 2; k++)
            if (o->wm[k] == W_SYNC) top *= 1.f + 15.f * fabsf(o->wa[k]);
        int level = wt_level(top, m->sr);
        o->len = WT_N >> level;
        o->ta = mipw + (size_t)f0 * 2 * WT_N + wt_offset(level);
        o->tb = mipw + (size_t)f1 * 2 * WT_N + wt_offset(level);
        const float drift = m->p[prism_BUS + BS_DRIFT];
        for (int u = 0; u < uni; u++) {
            float spread = uni_spread(u, uni, q[OSC_SPREAD]), wander = 0.f;
            if (drift > 0.f) { /* each copy glides toward a point of its own choosing, then picks another */
                if ((v->drift_left[w][u] -= (float)n / m->sr) <= 0.f) {
                    v->drift_to[w][u] = urand(&v->rng) * 2.f - 1.f;
                    v->drift_left[w][u] = 0.08f + 0.25f * urand(&v->rng);
                }
                v->drift[w][u] += (v->drift_to[w][u] - v->drift[w][u]) * (1.f - expf(-(float)n / (0.06f * m->sr)));
                wander = drift * v->drift[w][u];
            }
            o->inc[u] = hz * powf(2.f, (spread * det + wander) / 1200.f + stack_iv(stack, u) / 12.f) / m->sr;
            o->inc32[u] = (uint32_t)(o->inc[u] * 4294967296.0);
        }
        o->lenlog = 11 - level;
        o->kind = 1;
        if (v->age == 0.f && mod[D_OPHASE0 + w] != 0.f) /* the note's first step: PHASE moved by its routes */
            for (int u = 0; u < UNI; u++) {
                float ph = v->ph[w][u] + mod[D_OPHASE0 + w];
                v->ph[w][u] = ph - floorf(ph);
                v->ph32[w][u] = (uint32_t)((double)v->ph[w][u] * 4294967295.0);
            }
    }
    o->fm = o->self_fm = 0.f;
    o->needs_src = o->outwarp = 0;
    o->eo = 0.f;
    for (int k = 0; k < 2; k++) {
        int md = o->wm[k];
        float a = o->wa[k], aa = fabsf(a);
        o->lut[k] = NULL, o->sync[k] = o->pwm[k] = o->flip[k] = 0.f;
        if (md == W_FM) o->fm += a * 0.5f, o->needs_src = 1;
        if (md == W_DEEPFM) o->fm += a * 4.f, o->needs_src = 1; /* the same, eight times as far: up to four cycles */
        else if (md == W_SELFFM) o->self_fm += a * 0.5f;
        else if (md == W_AM || md == W_RING) o->needs_src = 1;
        if (md == W_EVENODD && o->kind == 1) o->eo = clampf(o->eo + a, -1.f, 1.f);
        if (md == W_SYNC) o->sync[k] = 1.f + 15.f * aa;
        if (md == W_PWM) o->pwm[k] = 1.f - 0.98f * aa;
        if (md == W_FLIP) o->flip[k] = 1.f - 0.5f * aa;
        if (lut_warp(md) && o->kind == 1 && a != 0.f) {
            if (v->lut_mode[w][k] != md || v->lut_amt[w][k] != a) { /* moved: draw its curve again */
                float dummy = 1.f;
                for (int i = 0; i <= LUT_N; i++) v->lut[w][k][i] = (float)warp_phase(md, a, (double)i / LUT_N, &dummy);
                v->lut_mode[w][k] = md, v->lut_amt[w][k] = a;
            }
            o->lut[k] = v->lut[w][k];
        }
        if (out_warp(md) && a != 0.f) o->outwarp = 1;
    }
    o->plain = o->fm == 0.f && o->self_fm == 0.f && o->eo == 0.f && !o->outwarp && !o->lut[0] && !o->lut[1] && o->sync[0] == 0.f &&
               o->sync[1] == 0.f && o->pwm[0] == 0.f && o->pwm[1] == 0.f && o->flip[0] == 0.f && o->flip[1] == 0.f;
    for (int u = 0; u < uni; u++) {
        /* copies spread evenly from left to right; WIDTH past 1 moves them out to the sides,
         * every other one left and right, all the way at 2 */
        float spread = uni > 1 ? (float)u / (uni - 1) * 2.f - 1.f : 0.f;
        if (uni > 1 && width > 1.f) spread += (width - 1.f) * ((u & 1 ? 1.f : -1.f) - spread);
        float p = clampf(pan + spread * fminf(width, 1.f), -1.f, 1.f);
        float a = (p + 1.f) * 0.25f * (float)M_PI; /* equal power */
        o->l_amp[u] = cosf(a) * 1.4142f * norm * wt[u] * o->amp;
        o->r_amp[u] = sinf(a) * 1.4142f * norm * wt[u] * o->amp;
    }
    o->n = uni;
}
/* a phase warp, then the next */
static inline double warp_phase(int mode, float a, double p, float *mask) {
    float aa = fabsf(a);
    switch (mode) {
    case W_BEND: return a == 0.f ? p : pow(p, pow(4.0, -a));
    case W_SYNC: {
        double q = p * (1.0 + 15.0 * aa);
        return q - floor(q);
    }
    case W_PWM: {
        double d = 1.0 - 0.98 * aa;
        if (p < d) return p / d;
        *mask = 0.f;
        return 0.0;
    }
    case W_ASYM: {
        double k = 0.5 + 0.49 * a;
        return p < k ? 0.5 * p / k : 0.5 + 0.5 * (p - k) / (1.0 - k);
    }
    case W_MIRROR: {
        double mir = p < 0.5 ? p : 1.0 - p;
        return p + (mir - p) * aa;
    }
    case W_FLIP:
        if (p > 1.0 - 0.5 * aa) *mask = -*mask;
        return p;
    case W_PD: {
        double q = p - aa * 0.9 * sin(2.0 * M_PI * p) / (2.0 * M_PI);
        return q - floor(q);
    }
    default: return p;
    }
}
static inline float warp_out(int mode, float a, float s, float src, float *lp, float lpa) {
    float aa = fabsf(a);
    switch (mode) {
    case W_QUANT: { /* steps: 2^(1 + 11 (1 - |a|)), rounded by truncation from the half */
        float steps = (float)(2 << (int)((1.f - aa) * 11.f));
        float x = s * steps;
        return (float)(int)(x + (x >= 0.f ? 0.5f : -0.5f)) / steps;
    }
    case W_AM: return s * (1.f - aa + aa * (0.5f + 0.5f * src));
    case W_RING: return s * (1.f - aa) + s * src * aa;
    case W_FOLD: { /* a triangle fold of period 4: 1 - 4 |frac((x + 1) / 4) - 1/2| */
        float u = (s * (1.f + 7.f * aa) + 1.f) * 0.25f + 64.f;
        u -= (float)(int)u;
        return 1.f - 4.f * fabsf(u - 0.5f);
    }
    case W_DRIVE: return pk_soft(s * (1.f + 15.f * aa)) / (1.f + aa);
    case W_LP: /* four poles, 24 dB an octave */
        lp[0] += (s - lp[0]) * lpa, lp[2] += (lp[0] - lp[2]) * lpa, lp[3] += (lp[2] - lp[3]) * lpa;
        return lp[4] += (lp[3] - lp[4]) * lpa;
    case W_HP: *lp += (s - *lp) * lpa; return s - *lp;
    default: return s;
    }
}
static inline float smp_at(const prism *m, const psample *s, pk_reader *r, long i) {
    if (i < 0 || i >= s->frames) return 0.f;
    if (s->audio) return s->audio[i];
    r->stream = s->stream;
    return pk_reader_at(r, m->ctx, i);
}
/* the side at f, between two frames (it carries no pitch of its own to keep clean) */
static inline float side_read(const prism *m, const psample *s, pk_reader *r, const pzone *z, double f) {
    long i = (long)floor(f);
    float t = (float)(f - (double)i);
    long a = z->start + i, b = i + 1 < z->len ? a + 1 : a;
    if (a < 0 || b >= s->frames) return 0.f;
    if (s->side) return s->side[a] + (s->side[b] - s->side[a]) * t;
    r->stream = s->side_stream;
    float x0 = pk_reader_at(r, m->ctx, a);
    return x0 + (pk_reader_at(r, m->ctx, b) - x0) * t;
}
static inline float smp_read(const prism *m, const psample *s, pk_reader *r, const pzone *z, double f) {
    long i = (long)floor(f);
    float t = (float)(f - (double)i);
    long b = z->start;
    float xm = i - 1 >= 0 ? smp_at(m, s, r, b + i - 1) : 0.f, x0 = smp_at(m, s, r, b + i);
    float x1 = i + 1 < z->len ? smp_at(m, s, r, b + i + 1) : 0.f, x2 = i + 2 < z->len ? smp_at(m, s, r, b + i + 2) : 0.f;
    float c1 = 0.5f * (x1 - xm), c2 = xm - 2.5f * x0 + 2.f * x1 - 0.5f * x2, c3 = 0.5f * (x2 - xm) + 1.5f * (x0 - x1);
    return ((c3 * t + c2) * t + c1) * t + x0;
}
/* GRANULAR: grains of the zone, each through a raised-cosine window, started every g_every
 * samples near g_pos (wandering up to g_spray), pitched by the note and spread in pitch and pan */
static void grain_block(prism *m, pvoice *v, int w, const osc_now *o, int n, float *L, float *R, float *mono) {
    const psample *sm = &m->smp[w];
    const float la = o->l_amp[0], ra = o->r_amp[0];
    const int wide = sm->side || sm->side_stream >= 0; /* a stereo recording: each grain keeps its side */
    for (int i = 0; i < n; i++) {
        if (v->gr_due[w] < -0.5e9f) {
            /* a note's first sample: grains as they would stand had they been coming all along (each
             * part-way through its window and that far on into the sample), as far as PHASE says: at
             * 1 the sound is whole at once, at 0 they all start from nothing and take a grain's
             * length to fade in (150 ms on a pluck) */
            v->gr_due[w] = 0.f;
            const float every = fmaxf(o->g_every, 8.f);
            int k = 1;
            for (int g = 1; g < GR_MAX && (float)k * every < o->g_len * o->g_under; g++, k++) {
                struct grain *gr = &v->gr[w][g];
                gr->age = (float)k * every * (0.9f + 0.2f * urand(&v->rng));
                if (gr->age >= o->g_len - 1.f) break;
                gr->len = o->g_len;
                gr->inc = o->g_ratio * pow(2.0, o->g_detune * (2.0 * urand(&v->rng) - 1.0) / 1200.0);
                double at = o->g_pos + o->g_spray * (2.0 * urand(&v->rng) - 1.0) + gr->age * gr->inc;
                gr->pos = at < o->ls ? o->ls : (at > o->le - 2 ? o->le - 2 : at);
                float a = (clampf(o->g_width * (2.f * urand(&v->rng) - 1.f), -1.f, 1.f) + 1.f) * 0.25f * (float)M_PI;
                gr->pl = cosf(a) * 1.4142f, gr->pr = sinf(a) * 1.4142f;
            }
        }
        if ((v->gr_due[w] -= 1.f) <= 0.f) { /* a new grain, in the first free place */
            v->gr_due[w] += o->g_every * (0.75f + 0.5f * urand(&v->rng));
            for (int g = 0; g < GR_MAX; g++) {
                struct grain *gr = &v->gr[w][g];
                if (gr->len > 0.f) continue;
                double at = o->g_pos + o->g_spray * (2.0 * urand(&v->rng) - 1.0);
                gr->pos = at < o->ls ? o->ls : (at > o->le - 2 ? o->le - 2 : at);
                gr->inc = o->g_ratio * pow(2.0, o->g_detune * (2.0 * urand(&v->rng) - 1.0) / 1200.0);
                gr->age = 0.f, gr->len = o->g_len;
                float a = (clampf(o->g_width * (2.f * urand(&v->rng) - 1.f), -1.f, 1.f) + 1.f) * 0.25f * (float)M_PI;
                gr->pl = cosf(a) * 1.4142f, gr->pr = sinf(a) * 1.4142f;
                break;
            }
        }
        float sl = 0.f, sr = 0.f;
        for (int g = 0; g < GR_MAX; g++) {
            struct grain *gr = &v->gr[w][g];
            if (gr->len <= 0.f) continue;
            float x = gr->age / gr->len;
            float h = x * (1.f - x), sn = 16.f * h / (5.f - 4.f * h); /* sin(pi x), Bhaskara's */
            float win = sn * sn;
            float s = smp_read(m, sm, &v->rd[w][g], o->z, gr->pos) * win;
            sl += s * gr->pl, sr += s * gr->pr;
            if (wide) {
                float d = side_read(m, sm, &v->rs[w][g], o->z, gr->pos) * win;
                sl += d, sr -= d;
            }
            gr->pos += gr->inc;
            if ((gr->age += 1.f) >= gr->len || gr->pos >= o->z->len - 2) gr->len = 0.f;
        }
        L[i] += sl * la * 0.5f, R[i] += sr * ra * 0.5f, mono[i] += (sl + sr) * 0.25f * (la + ra) * 0.5f;
    }
}

/* One oscillator's next n samples, every copy summed into L and R (added to), and its own mono
 * sum (for others' FM, AM and RING) into mono. src: the block of what FM, AM and RING take. */
static void osc_block(prism *m, pvoice *v, int w, const osc_now *o, int n, const float *src, float *L, float *R,
                      float *mono) {
    const float scale = 1.f / 16777216.f; /* 2^-24: the top 24 bits of a phase as 0..1 */
    for (int i = 0; i < n; i++) mono[i] = 0.f;
    for (int u = 0; u < o->n; u++) {
        float *ws = v->wst[w][u];
        const float la = o->l_amp[u], ra = o->r_amp[u], ma = 0.5f * (la + ra);
        if (o->kind == 1) {
            const float *ta = o->ta, *tb = o->tb, ff = o->ff;
            const int lg = o->lenlog, sh = 32 - lg;
            const uint32_t msk = (1u << lg) - 1u, inc = o->inc32[u];
            uint32_t ph = v->ph32[w][u];
            if (o->plain) { /* the common case: straight reads */
                int i = 0;
#if PK_SIMD
                { /* four samples at once: four phases a step apart, the reads lane by lane */
                    const pk_v4u step = pk_v4u_splat(inc * 4u), m4 = pk_v4u_splat(msk), one = pk_v4u_splat(1u);
                    const pk_v4f vff = pk_v4f_splat(ff), vla = pk_v4f_splat(la), vra = pk_v4f_splat(ra),
                                 vma = pk_v4f_splat(ma), vsc = pk_v4f_splat(scale);
                    pk_v4u p4 = pk_v4u_splat(ph) + (pk_v4u){0u, inc, 2u * inc, 3u * inc};
                    for (; i + 4 <= n; i += 4) {
                        pk_v4u i0 = p4 >> sh, i1 = (i0 + one) & m4;
                        pk_v4f fr = pk_v4u_to_f((p4 << lg) >> 8) * vsc;
                        pk_v4f a0 = pk_v4f_gather(ta, i0), a1 = pk_v4f_gather(ta, i1);
                        pk_v4f b0 = pk_v4f_gather(tb, i0), b1 = pk_v4f_gather(tb, i1);
                        pk_v4f a = a0 + (a1 - a0) * fr, b = b0 + (b1 - b0) * fr;
                        pk_v4f s = a + (b - a) * vff;
                        pk_v4f_add_to(L + i, s * vla);
                        pk_v4f_add_to(R + i, s * vra);
                        pk_v4f_add_to(mono + i, s * vma);
                        p4 += step;
                    }
                    ph += inc * (uint32_t)i;
                }
#endif
                for (; i < n; i++) {
                    uint32_t i0 = ph >> sh, i1 = (i0 + 1u) & msk;
                    float fr = (float)((ph << lg) >> 8) * scale;
                    float a = ta[i0] + (ta[i1] - ta[i0]) * fr, b = tb[i0] + (tb[i1] - tb[i0]) * fr;
                    float s = a + (b - a) * ff;
                    L[i] += s * la, R[i] += s * ra, mono[i] += s * ma;
                    ph += inc;
                }
            } else {
                const float len = (float)(1 << lg);
                int i = 0;
#if PK_SIMD
                /* four at once unless a sample needs the one before it: SELF FM, or a LOW/HIGH-PASS out */
                const int stateful = o->self_fm != 0.f || o->eo != 0.f || (o->outwarp && (o->wm[0] == W_LP || o->wm[0] == W_HP ||
                                                                          o->wm[1] == W_LP || o->wm[1] == W_HP));
                if (!stateful) {
                    const pk_v4u step = pk_v4u_splat(inc * 4u), m4 = pk_v4u_splat(msk), one = pk_v4u_splat(1u);
                    const pk_v4f vff = pk_v4f_splat(ff), vla = pk_v4f_splat(la), vra = pk_v4f_splat(ra),
                                 vma = pk_v4f_splat(ma), vsc = pk_v4f_splat(scale), vlen = pk_v4f_splat(len),
                                 zero = pk_v4f_splat(0.f), vone = pk_v4f_splat(1.f);
                    const pk_v4u lut_top = pk_v4u_splat(LUT_N - 1);
                    pk_v4u p4 = pk_v4u_splat(ph) + (pk_v4u){0u, inc, 2u * inc, 3u * inc};
                    for (; i + 4 <= n; i += 4) {
                        pk_v4u qq = p4;
                        if (o->fm != 0.f) { /* the phase moved by src, as a share of a cycle wrapped to 0..1 */
                            pk_v4f f = pk_v4f_splat(o->fm) * pk_v4f_load(src + i) + pk_v4f_splat(64.f);
                            f -= pk_v4u_to_f(pk_v4f_to_u(f));
                            qq += pk_v4f_to_u(f * pk_v4f_splat(4294967040.f));
                        }
                        pk_v4f q = pk_v4u_to_f(qq >> 8) * vsc, mask = vone;
                        for (int k = 0; k < 2; k++) {
                            if (o->lut[k]) {
                                pk_v4f x = q * pk_v4f_splat((float)LUT_N);
                                pk_v4u j = pk_v4f_to_u(x);
                                j = (pk_v4u)pk_v4f_select((pk_v4i)(j > lut_top), (pk_v4f)lut_top, (pk_v4f)j);
                                pk_v4f l0 = pk_v4f_gather(o->lut[k], j), l1 = pk_v4f_gather(o->lut[k], j + one);
                                q = l0 + (l1 - l0) * (x - pk_v4u_to_f(j));
                            } else if (o->sync[k] != 0.f) {
                                q *= pk_v4f_splat(o->sync[k]);
                                q -= pk_v4u_to_f(pk_v4f_to_u(q));
                            } else if (o->pwm[k] != 0.f) {
                                pk_v4i in = q < pk_v4f_splat(o->pwm[k]);
                                q = pk_v4f_select(in, q / pk_v4f_splat(o->pwm[k]), zero);
                                mask = pk_v4f_select(in, mask, zero);
                            } else if (o->flip[k] != 0.f) {
                                mask = pk_v4f_select(q > pk_v4f_splat(o->flip[k]), -mask, mask);
                            }
                        }
                        pk_v4f x = q * vlen;
                        pk_v4u ix = pk_v4f_to_u(x), i0 = ix & m4, i1 = (i0 + one) & m4;
                        pk_v4f fr = x - pk_v4u_to_f(ix);
                        pk_v4f a0 = pk_v4f_gather(ta, i0), a1 = pk_v4f_gather(ta, i1);
                        pk_v4f b0 = pk_v4f_gather(tb, i0), b1 = pk_v4f_gather(tb, i1);
                        pk_v4f a = a0 + (a1 - a0) * fr, b = b0 + (b1 - b0) * fr;
                        pk_v4f s = (a + (b - a) * vff) * mask;
                        if (o->outwarp) {
                            float t[4];
                            pk_v4f_store(t, s);
                            for (int k = 0; k < 4; k++) {
                                t[k] = warp_out(o->wm[0], o->wa[0], t[k], src[i + k], &ws[0], o->lp_a);
                                t[k] = warp_out(o->wm[1], o->wa[1], t[k], src[i + k], &ws[0], o->lp_a);
                            }
                            s = pk_v4f_load(t);
                        }
                        ws[1] = s[3];
                        pk_v4f_add_to(L + i, s * vla);
                        pk_v4f_add_to(R + i, s * vra);
                        pk_v4f_add_to(mono + i, s * vma);
                        p4 += step;
                    }
                    ph += inc * (uint32_t)i;
                }
#endif
                for (; i < n; i++) {
                    uint32_t qq = ph; /* FM in fixed point: the wrap comes free */
                    if (o->fm != 0.f) qq += (uint32_t)(int64_t)(o->fm * src[i] * 4294967296.f);
                    if (o->self_fm != 0.f) qq += (uint32_t)(int64_t)(o->self_fm * ws[1] * 4294967296.f);
                    float q = (float)(qq >> 8) * scale, mask = 1.f;
                    for (int k = 0; k < 2; k++) {
                        if (o->lut[k]) {
                            float x = q * LUT_N;
                            int j = (int)x;
                            if (j >= LUT_N) j = LUT_N - 1;
                            q = o->lut[k][j] + (o->lut[k][j + 1] - o->lut[k][j]) * (x - (float)j);
                        } else if (o->sync[k] != 0.f) {
                            q *= o->sync[k];
                            q -= (float)(int)q;
                        } else if (o->pwm[k] != 0.f) {
                            if (q < o->pwm[k]) q /= o->pwm[k];
                            else mask = 0.f, q = 0.f;
                        } else if (o->flip[k] != 0.f && q > o->flip[k]) {
                            mask = -mask;
                        }
                    }
                    float s = 0.f;
                    if (mask != 0.f) {
                        float x = q * len;
                        uint32_t ix = (uint32_t)x, i0 = ix & msk, i1 = (i0 + 1u) & msk;
                        float fr = x - (float)ix;
                        float a = ta[i0] + (ta[i1] - ta[i0]) * fr, b = tb[i0] + (tb[i1] - tb[i0]) * fr;
                        s = (a + (b - a) * ff) * mask;
                        if (o->eo != 0.f) { /* the cycle half a turn on: added, the odd harmonics cancel */
                            float x2 = x + 0.5f * len;
                            uint32_t j = (uint32_t)x2, j0 = j & msk, j1 = (j0 + 1u) & msk;
                            float f2 = x2 - (float)j;
                            float a2 = ta[j0] + (ta[j1] - ta[j0]) * f2, b2 = tb[j0] + (tb[j1] - tb[j0]) * f2;
                            s = (s + o->eo * (a2 + (b2 - a2) * ff) * mask) / (1.f + fabsf(o->eo));
                        }
                    }
                    if (o->outwarp) {
                        s = warp_out(o->wm[0], o->wa[0], s, src[i], &ws[0], o->lp_a);
                        s = warp_out(o->wm[1], o->wa[1], s, src[i], &ws[0], o->lp_a);
                    }
                    ws[1] = s;
                    L[i] += s * la, R[i] += s * ra, mono[i] += s * ma;
                    ph += inc;
                }
            }
            v->ph32[w][u] = ph;
        } else if (o->kind == 3) {
            if (u > 0) break;
            grain_block(m, v, w, o, n, L, R, mono);
        } else {
            if (v->done[w][u]) continue;
            const psample *sm = &m->smp[w];
            const int wide = sm->side || sm->side_stream >= 0;
            double p = v->ph[w][u];
            for (int i = 0; i < n; i++) {
                float s = smp_read(m, sm, &v->rd[w][u], o->z, p);
                if (wide) { /* a stereo recording: its side goes out left and against it right, as it was */
                    float d = side_read(m, sm, &v->rs[w][u], o->z, p) * ma;
                    L[i] += d, R[i] -= d;
                }
                double inc = o->inc[u];
                if (o->fm != 0.f) inc *= 1.0 + 2.0 * o->fm * src[i];
                p += v->dir[w][u] >= 0 ? inc : -inc;
                if (o->loop == 1 && p >= o->le) {
                    p -= o->le - o->ls;
                } else if (o->loop == 2) {
                    if (p >= o->le) p = o->le - (p - o->le), v->dir[w][u] = -1;
                    else if (p <= o->ls && v->dir[w][u] < 0) p = o->ls + (o->ls - p), v->dir[w][u] = 1;
                } else if (p >= o->z->len - 1) {
                    v->done[w][u] = 1;
                    break;
                }
                if (o->outwarp) {
                    s = warp_out(o->wm[0], o->wa[0], s, src[i], &ws[0], o->lp_a);
                    s = warp_out(o->wm[1], o->wa[1], s, src[i], &ws[0], o->lp_a);
                }
                L[i] += s * la, R[i] += s * ra, mono[i] += s * ma;
            }
            v->ph[w][u] = p;
        }
    }
    if (o->amp > 0.f)
        for (int i = 0; i < n; i++) mono[i] /= o->amp;
}

/* ---- filters -------------------------------------------------------------------------------- */
typedef struct {
    int type;
    float g[2], k, drive, mix, gain, ig, var, a1[2]; /* per channel: g (svf), a1 (one-poles); ig 1/sqrt(gain) */
    float inc[2];     /* RING: the carrier, cycles a sample */
    int delay[2];
    float fb, damp;
    float fg[3], fk;  /* FORMANT: three bands */
} filt_now;
static const float VOWELS[5][3] = {{800, 1150, 2900}, {400, 1600, 2700}, {350, 2300, 3000}, {450, 800, 2830},
                                   {325, 700, 2530}}; /* A E I O U */
static void filt_setup(prism *m, int which, float note, const float *mod, filt_now *f) {
    const int base = which ? prism_F2 : prism_F1;
    const int dc = which ? D_F2_CUT : D_F1_CUT;
    f->type = (int)(m->p[base + FL_TYPE] + 0.5f);
    if (!f->type) return;
    float cut = modded(m, base + FL_CUT, mod[dc]);
    cut *= powf(2.f, (note - 60.f) / 12.f * m->p[base + FL_KEY]);
    float res = modded(m, base + FL_RES, mod[dc + 1]);
    f->drive = modded(m, base + FL_DRV, mod[dc + 2]);
    f->mix = modded(m, base + FL_MIX, mod[dc + 3]);
    f->var = modded(m, base + FL_VAR, mod[D_F1_VAR + which]);
    f->gain = 1.f + f->drive * 7.f;
    f->ig = 1.f / sqrtf(f->gain);
    float spread = m->p[base + FL_SPREAD];
    for (int c = 0; c < 2; c++) {
        float cc = clampf(cut * powf(2.f, (c ? 1.f : -1.f) * spread), 20.f, m->sr * 0.45f);
        f->g[c] = pk_svf_g(cc, m->sr);
        f->a1[c] = 1.f - expf(-6.2831853f * cc / m->sr);
        f->inc[c] = cc / m->sr;
        int d = (int)(m->sr / cc + 0.5f);
        f->delay[c] = d < 1 ? 1 : (d >= COMB_MAX / 4 - 1 && f->type == FT_DIFFUSE ? COMB_MAX / 4 - 2 : (d >= COMB_MAX ? COMB_MAX - 1 : d));
    }
    f->fb = 0.97f * res * (f->type == FT_COMBN ? -1.f : 1.f);
    f->damp = 1.f - 0.9f * f->var;
    f->k = pk_svf_k(f->type == FT_LP24 || f->type == FT_HP24 || f->type == FT_BAND24 ? res * 0.92f : res);
    if (f->type == FT_FORMANT) {
        float vx = f->var * 4.f;
        int v0 = (int)vx;
        if (v0 > 3) v0 = 3;
        float t = vx - (float)v0, shift = clampf(cut / 1000.f, 0.25f, 4.f);
        for (int b = 0; b < 3; b++) {
            float hz = (VOWELS[v0][b] + (VOWELS[v0 + 1][b] - VOWELS[v0][b]) * t) * shift;
            f->fg[b] = pk_svf_g(clampf(hz, 20.f, m->sr * 0.45f), m->sr);
        }
        f->fk = pk_svf_k(0.6f + 0.38f * res);
    }
}
static inline float filt_run(const filt_now *f, pvoice *v, int which, int ch, float x) {
    if (!f->type) return x;
    float in = f->drive > 0.f && f->type != FT_LADDER ? pk_soft(x * f->gain) * f->ig : x;
    float y, band, high;
    pk_svf *s = v->sv[which][ch];
    float *st = v->st[which][ch];
    switch (f->type) {
    case FT_COMB:
    case FT_COMBN: {
        float *buf = v->comb[which] + ch * COMB_MAX;
        int r = v->comb_at[which] - f->delay[ch];
        if (r < 0) r += COMB_MAX;
        st[0] += (buf[r] - st[0]) * f->damp; /* damping in the loop: VAR */
        y = in + f->fb * st[0];
        buf[v->comb_at[which]] = pk_soft(y);
        break;
    }
    case FT_DIFFUSE: { /* four allpasses in a row, lengths from the cutoff, gains from RESO */
        float *buf = v->comb[which] + ch * COMB_MAX;
        static const float R[4] = {1.f, 1.37f, 1.73f, 2.11f};
        y = in;
        float g = 0.5f + 0.45f * (f->fb > 0.f ? f->fb : -f->fb);
        for (int i = 0; i < 4; i++) {
            float *b = buf + i * (COMB_MAX / 4);
            int d = (int)((float)f->delay[ch] * R[i] * 0.5f);
            if (d < 1) d = 1;
            if (d > COMB_MAX / 4 - 1) d = COMB_MAX / 4 - 1;
            int r = (v->comb_at[which] % (COMB_MAX / 4)) - d;
            if (r < 0) r += COMB_MAX / 4;
            float dl = b[r], o = -g * y + dl;
            b[v->comb_at[which] % (COMB_MAX / 4)] = y + g * o;
            y = o;
        }
        break;
    }
    case FT_LP6: y = st[0] += (in - st[0]) * f->a1[ch]; break;
    case FT_LP18: y = pk_svf_run(s, in, f->g[ch], f->k, NULL, NULL); y = st[0] += (y - st[0]) * f->a1[ch]; break;
    case FT_BAND24: pk_svf_run(s, in, f->g[ch], f->k, &band, NULL); pk_svf_run(s + 1, band, f->g[ch], f->k, &y, NULL); break;
    case FT_PEAK: {
        pk_svf_run(s, in, f->g[ch], f->k, &band, NULL);
        y = in + band * (powf(4.f, (f->var - 0.5f) * 2.f) - 1.f) * 2.f;
        break;
    }
    case FT_ALLPASS: {
        int stages = 2 + 2 * (int)(f->var * 3.f + 0.5f);
        float t = f->g[ch], a = (t - 1.f) / (t + 1.f);
        y = in + st[7] * f->fb * 0.7f;
        for (int i = 0; i < stages && i < 6; i++) {
            float o = a * y + st[i];
            st[i] = y - a * o;
            y = o;
        }
        st[7] = y;
        break;
    }
    case FT_FORMANT: {
        y = 0.f;
        for (int b = 0; b < 3; b++) {
            pk_svf_run(s + b, in, f->fg[b], f->fk, &band, NULL);
            y += band * (b == 0 ? 1.f : b == 1 ? 0.7f : 0.4f);
        }
        y *= 1.5f;
        break;
    }
    case FT_RING: { /* the input times a sine at the cutoff (keyed like any cutoff); VAR leaves some dry under it */
        st[6] += f->inc[ch];
        if (st[6] >= 1.f) st[6] -= 1.f;
        y = in * (sinf(6.2831853f * st[6]) * (1.f - 0.5f * f->var) + 0.5f * f->var);
        break;
    }
    case FT_LADDER: { /* four one-poles with the output fed back, each saturating */
        float k4 = 4.f * (f->fb > 0.f ? f->fb : -f->fb) / 0.97f, a = f->a1[ch];
        float u = pk_soft((in * f->gain - k4 * st[3]) / (1.f + 0.6f * f->drive)) * (1.f + f->var * k4 * 0.5f);
        for (int i = 0; i < 4; i++) {
            st[i] += (u - st[i]) * a;
            u = pk_soft(st[i]);
        }
        y = st[3] * (1.f + k4 * 0.25f) * f->ig;
        break;
    }
    default: {
        float low = pk_svf_run(s, in, f->g[ch], f->k, &band, &high);
        switch (f->type) {
        case FT_LP12: y = low; break;
        case FT_LP24: y = pk_svf_run(s + 1, low, f->g[ch], f->k, NULL, NULL); break;
        case FT_HP12: y = high; break;
        case FT_HP24: {
            float b2, h2;
            pk_svf_run(s + 1, high, f->g[ch], f->k, &b2, &h2);
            y = h2;
            break;
        }
        case FT_BAND: y = band; break;
        default: y = low + high; break;
        }
    }
    }
    return x + (y - x) * f->mix;
}

/* ---- notes ------------------------------------------------------------------------------------ */
static void prism_start(prism *m, int i, int fresh) {
    pvoice *v = &m->v[i];
    m->newest = i;
    v->rnd = urand(&m->rng);
    v->rnd2 = urand(&m->rng);
    if (fresh || m->poly.v[i].stage == PK_ENV_ATTACK) v->alt = (float)(m->alt ^= 1); /* 1 on the first note, 0 on the next */
    for (int e = 0; e < NENV; e++) v->e[e].stage = E_ATTACK, v->e[e].x = 0.f, v->e[e].from = fresh ? 0.f : v->e[e].level;
    pk_voice *pv = &m->poly.v[i];
    v->key = pv->note;
    if (pv->stage == PK_ENV_ATTACK) /* a fresh attack, not a legato move */
        v->amp.stage = E_ATTACK, v->amp.x = 0.f, v->amp.from = fresh ? 0.f : v->amp.level, v->amp_out = v->amp.from;
    for (int w = 0; w < NOSC; w++) {
        const float *q = m->p + prism_A + w * OSC_N;
        /* a multisample is read by the key the oscillator sounds, OCTAVE and SEMI moved: an octave
         * down is the lower strings, not these slowed to half speed */
        const int at = pv->note + (int)lroundf(12.f * q[OSC_OCTAVE] + q[OSC_SEMI]);
        v->zone[w] = m->smp[w].nz > 0 ? pick_zone(&m->smp[w], m->smp[w].nz > 1 ? at : pv->note, pv->vel) : -1;
        const int type = (int)(q[OSC_TYPE] + 0.5f);
        if (type == T_GRAIN && pv->stage == PK_ENV_ATTACK) { /* grains start afresh, the first at once */
            for (int g = 0; g < GR_MAX; g++) v->gr[w][g].len = 0.f;
            v->gr_due[w] = -1e9f; /* (grain_block fills in the grains already under way) */
        }
        if (type == T_SAMPLE && v->zone[w] >= 0) { /* a sample starts over, even legato */
            const pzone *z = &m->smp[w].z[v->zone[w]];
            for (int u = 0; u < UNI; u++) {
                /* START RANDOM moves each note's start on by up to that share; copies past the
                 * first also wander a little (RANDOM: how much), so they don't phase */
                float st = clampf(q[OSC_START] + q[OSC_SMP_RANDOM] * urand(&m->rng) * (1.f - q[OSC_START]) +
                                      (u > 0 ? q[OSC_RANDOM] * 0.02f * urand(&m->rng) : 0.f), 0.f, 1.f);
                v->ph[w][u] = st * (z->len - 2);
                v->dir[w][u] = 1, v->done[w][u] = 0;
            }
        } else if (fresh) {
            for (int u = 0; u < UNI; u++) {
                float r = q[OSC_RANDOM] * urand(&m->rng), p = q[OSC_PHASE] + r;
                v->ph[w][u] = p - floorf(p);
                v->ph32[w][u] = (uint32_t)((double)v->ph[w][u] * 4294967295.0);
            }
        }
    }
    float nr = m->p[prism_NOISE + NZ_RANDOM] * urand(&m->rng);
    v->nz_pos = m->nz_frames > 0 ? fmodf(m->p[prism_NOISE + NZ_PHASE] + nr, 1.f) * (m->nz_frames - 1) : 0.0;
    v->age = 0.f;
    v->rise = v->fall = 0.f;
    for (int w = 0; w < NOSC; w++) v->scan[w] = 0.0;
    for (int l = 0; l < NLFO; l++) {
        const float *lq = m->p + prism_LFO + LP_N * l;
        if (fresh || (int)(lq[LP_MODE] + 0.5f) == 2) v->lfo_ph[l] = lq[LP_PHASE];
        v->lfo_prev[l] = v->lfo_held[l];
        v->lfo_held[l] = urand(&m->rng) * 2.f - 1.f;
    }
    if (!fresh) return; /* a retriggered voice carries on from where it is: no click */
    v->sub_ph = 0.f;
    memset(v->sv, 0, sizeof(v->sv));
    memset(v->st, 0, sizeof(v->st));
    memset(v->wst, 0, sizeof(v->wst));
    memset(v->prev, 0, sizeof(v->prev));
    memset(v->fout, 0, sizeof(v->fout));
    memset(v->lfo_x, 0, sizeof(v->lfo_x));
    memset(v->lfo_sm, 0, sizeof(v->lfo_sm));
    v->noise_lp[0] = v->noise_lp[1] = 0.f;
    for (int w = 0; w < 2; w++) memset(v->comb[w], 0, sizeof(float) * 2 * COMB_MAX);
}

static inline int unipolar(int s) {
    return (s >= S_ENV1 && s <= S_ENV3) || s == S_ENV4 || s == S_VEL || (s >= S_MACRO1 && s <= S_MACRO4) ||
           (s >= S_MACRO5 && s <= S_MACRO8) || s == S_PRESSURE || s == S_SLIDE || s == S_RISE || s == S_FALL ||
           s == S_WHEEL || s == S_ALT || s == S_ONE;
}
static inline int lfo_src(int l) { return l < 4 ? S_LFO1 + l : S_LFO5 + (l - 4); }
static inline int macro_src(int k) { return k < 4 ? S_MACRO1 + k : S_MACRO5 + (k - 4); }

static inline float route_value(const route_t *r, const float *src) {
    float s = src[r->src];
    /* BIPOLAR: OFF takes the source as it is, ON stretches a 0..1 source to -1..1, UNI squeezes a
     * swinging one (an LFO, a random) to 0..1, so it moves its destination one way only */
    if (r->bip == 1 && unipolar(r->src)) s = 2.f * s - 1.f;
    else if (r->bip == 2 && !unipolar(r->src)) s = 0.5f * (s + 1.f);
    if (r->curve != 0.f) s = (s < 0.f ? -1.f : 1.f) * powf(fabsf(s), powf(4.f, -r->curve));
    float v = s * r->amt;
    if (r->aux > S_OFF) v *= src[r->aux];
    return v;
}
static inline int dest_is_fx(int d) { /* the rack's, sends included */
    return (d >= D_FX_MIX && d < D_AMPENV) || (d >= D_FX_C && d < D_F_LEVEL) || (d >= D_FX_OUT && d < D_AMP_CURVE) ||
           (d >= D_FX_WLO && d < D_COUNT);
}

/* ---- the whole: voices into the mix, then the rack ---------------------------------------------- */
/* One voice's next `frames` into io (added to). Touches only that voice's own state, the
 * module's controls (read) and the readouts if it is the newest: voices can run side by side. */
/* The main rack into three bands that add back up to it exactly: low below SPLIT LOW, high
 * above SPLIT HIGH (each a 12 dB state-variable filter), mid what's left between. */
/* 24 dB an octave: Linkwitz-Riley (two Butterworths in a row each side), whose low and high add up flat
 * (an allpass). The low band goes through the upper crossover's allpass too, so all three line up. */
static inline void lr4(pk_svf *s, float x, float g, float *lo, float *hi) {
    const float k = 1.41421356f;
    float h1, h2;
    *lo = pk_svf_run(&s[1], pk_svf_run(&s[0], x, g, k, NULL, NULL), g, k, NULL, NULL);
    pk_svf_run(&s[2], x, g, k, NULL, &h1);
    pk_svf_run(&s[3], h1, g, k, NULL, &h2);
    *hi = h2;
}
static void split_bands24(prism *m, int n, float lo_hz, float hi_hz) {
    float g1 = pk_svf_g(fminf(lo_hz, m->sr * 0.45f), m->sr), g2 = pk_svf_g(fminf(hi_hz, m->sr * 0.45f), m->sr);
    for (int c = 0; c < 2; c++) {
        pk_svf *sv = m->split_sv[c];
        for (int i = 0; i < n; i++) {
            float x = m->mixbuf[2 * i + c], lo, rest, mid, hi, a, b;
            lr4(sv, x, g1, &lo, &rest);
            lr4(sv + 4, rest, g2, &mid, &hi);
            lr4(sv + 8, lo, g2, &a, &b);
            m->band[0][2 * i + c] = a + b;
            m->band[1][2 * i + c] = mid;
            m->band[2][2 * i + c] = hi;
        }
    }
}
static void split_bands(prism *m, int n) {
    const float *bq = m->p + prism_BUS;
    float lo_hz = bq[BS_SPLIT_LO], hi_hz = fmaxf(bq[BS_SPLIT_HI], lo_hz * 1.25f);
    if (bq[BS_SLOPE] >= 0.5f) {
        split_bands24(m, n, lo_hz, hi_hz);
        return;
    }
    float g1 = tanf((float)M_PI * fminf(lo_hz, m->sr * 0.45f) / m->sr), g2 = tanf((float)M_PI * fminf(hi_hz, m->sr * 0.45f) / m->sr);
    const float k = 1.41421356f; /* Butterworth */
    float a1 = 1.f / (1.f + g1 * (g1 + k)), b1 = 1.f / (1.f + g2 * (g2 + k));
    for (int c = 0; c < 2; c++) {
        float *st = m->split_st[c];
        for (int i = 0; i < n; i++) {
            float x = m->mixbuf[2 * i + c];
            float hp = (x - (g1 + k) * st[0] - st[1]) * a1;
            float bp = g1 * hp + st[0];
            float lp = g1 * bp + st[1];
            st[0] = g1 * hp + bp, st[1] = g1 * bp + lp;
            float rest = x - lp;
            float hp2 = (rest - (g2 + k) * st[2] - st[3]) * b1;
            float bp2 = g2 * hp2 + st[2];
            float lp2 = g2 * bp2 + st[3];
            st[2] = g2 * hp2 + bp2, st[3] = g2 * bp2 + lp2;
            m->band[0][2 * i + c] = lp;
            m->band[2][2 * i + c] = hp2;
            m->band[1][2 * i + c] = rest - hp2;
        }
    }
}
static void merge_bands(prism *m, int n) {
    for (int i = 0; i < 2 * n; i++) m->mixbuf[i] = m->band[0][i] + m->band[1][i] + m->band[2][i];
}
/* mid and side, each on both channels (so stereo effects see them whole), and back */
static void split_ms(prism *m, int n) {
    for (int i = 0; i < n; i++) {
        float l = m->mixbuf[2 * i], r = m->mixbuf[2 * i + 1], mid = 0.5f * (l + r), side = 0.5f * (l - r);
        m->band[0][2 * i] = m->band[0][2 * i + 1] = mid;
        m->band[1][2 * i] = m->band[1][2 * i + 1] = side;
    }
}
static void merge_ms(prism *m, int n) {
    for (int i = 0; i < n; i++) {
        float mid = 0.5f * (m->band[0][2 * i] + m->band[0][2 * i + 1]);
        float side = 0.5f * (m->band[1][2 * i] + m->band[1][2 * i + 1]);
        m->mixbuf[2 * i] = mid + side, m->mixbuf[2 * i + 1] = mid - side;
    }
}

static void render_voice(prism *m, int vi, float *io, float *sx, int frames, const route_t *routes, int nr,
                         const float *free_now, float *loud) {
    PK_POLY_ENV(prism, m, ampenv);
    const float level = PK_POLY_LEVEL(prism, m) * 0.35f;
    const int serial = m->p[prism_ROUTE] < 0.5f;
    const float bend = m->poly.bend / 12.f;
    /* the sources some route reads: an envelope or LFO no route reads isn't worked out (the
     * newest voice works all of them out, for the views) */
    uint64_t used = 0;
    for (int r = 0; r < nr; r++) used |= 1ull << routes[r].src | 1ull << routes[r].aux;
    if (vi == m->newest) used = ~0ull;
    {
        pk_voice *pv = &m->poly.v[vi];
        pvoice *v = &m->v[vi];
        const float note = pk_poly_note(&m->poly, vi, PK_POLY_GLIDE(prism, m), frames);
        for (int at = 0; at < frames; at += CR) {
            const int n = frames - at < CR ? frames - at : CR;
            float *src = v->src;
            memset(src, 0, sizeof(float) * S_COUNT);
            src[S_ENV1] = pv->env;
            src[S_VEL] = pv->vel;
            src[S_KEY] = ((float)pv->note - 60.f) / 60.f;
            for (int k = 0; k < NMAC; k++) src[macro_src(k)] = m->p[prism_MACRO + k];
            src[S_RANDOM] = v->rnd * 2.f - 1.f;
            src[S_RANDOM2] = v->rnd2 * 2.f - 1.f;
            src[S_PRESSURE] = fmaxf(m->press, v->press);
            src[S_SLIDE] = fmaxf(m->slide, v->slide);
            src[S_WHEEL] = m->p[prism_BUS + BS_WHEEL];
            src[S_ALT] = v->alt;
            src[S_ONE] = 1.f;
            { /* RISE over RISE TIME (or bars of the song's tempo), FALL over FALL TIME once let go */
                const float *aq = m->p + prism_AMPENV;
                static const float beats[9] = {0.f, 1.f, 2.f, 4.f, 8.f, 16.f, 32.f, 64.f, 128.f};
                int sync = (int)(aq[AE_RSYNC] + 0.5f);
                float bpm = m->ctx && m->ctx->bpm > 0.f ? m->ctx->bpm : 120.f;
                float secs = sync > 0 && sync < 9 ? beats[sync] * 60.f / bpm : aq[AE_RISE] / 1000.f;
                v->rise = fminf(1.f, v->rise + (float)n / (m->sr * fmaxf(secs, 0.001f)));
                if (!pv->gate) v->fall = fminf(1.f, v->fall + (float)n / (m->sr * fmaxf(aq[AE_FALL] / 1000.f, 0.001f)));
                src[S_RISE] = v->rise, src[S_FALL] = v->fall;
            }
            src[S_BEND] = clampf(bend, -1.f, 1.f);
            float mod[D_COUNT] = {0};
            /* three passes: what the plain sources move (envelope times among it), then the
             * envelopes, then the LFOs (whose rates the envelopes may move), each time summing again */
            for (int pass = 0; pass < 3; pass++) {
                if (pass == 1) { /* envelopes, with what moves their times */
                    for (int e = 0; e < NENV; e++) {
                        if (!(used >> (e == 0 ? S_ENV2 : e == 1 ? S_ENV3 : S_ENV4) & 1u)) continue;
                        float q[EP_N];
                        const int b = prism_ENV + EP_N * e;
                        for (int k = 0; k < EP_N; k++) q[k] = m->p[b + k];
                        q[EP_A] = modded(m, b + EP_A, mod[D_ENV + 4 * e]);
                        q[EP_D] = modded(m, b + EP_D, mod[D_ENV + 4 * e + 1]);
                        q[EP_S] = modded(m, b + EP_S, mod[D_ENV + 4 * e + 2]);
                        q[EP_R] = modded(m, b + EP_R, mod[D_ENV + 4 * e + 3]);
                        for (int k = 0; k < 3; k++) q[EP_CA + k] = modded(m, b + EP_CA + k, mod[D_ENV_CURVE + 3 * e + k]);
                        float lv = env_step(&v->e[e], pv->gate, q, m->sr, n);
                        src[e == 0 ? S_ENV2 : e == 1 ? S_ENV3 : S_ENV4] = lv;
                    }
                }
                if (pass == 2) { /* LFOs, with what moves their rates */
                    for (int l = 0; l < NLFO; l++) {
                        if (!(used >> lfo_src(l) & 1u)) continue;
                        const float *lq = m->p + prism_LFO + LP_N * l;
                        int mode = (int)(lq[LP_MODE] + 0.5f);
                        float val;
                        if (mode == 0) {
                            val = free_now[l];
                        } else {
                            float hz = lfo_hz(m, l, mod[d_lfo(l)]);
                            float ph = v->lfo_ph[l] >= 1.f ? 0.9999f : v->lfo_ph[l];
                            if (mod[D_LFO_PHASE0 + l] != 0.f) ph += mod[D_LFO_PHASE0 + l], ph -= floorf(ph);
                            val = lfo_value(m, l, ph, v->lfo_held[l],
                                            v->lfo_prev[l], v->lfo_x[l]);
                            lfo_advance(m, &v->rng, l, &v->lfo_ph[l], &v->lfo_held[l], &v->lfo_prev[l], v->lfo_x[l],
                                        hz * (float)n / m->sr, mode == 2);
                        }
                        if (lq[LP_RISE] > 0.f) val *= clampf(v->age * 1000.f / lq[LP_RISE], 0.f, 1.f);
                        const float smooth = modded(m, prism_LFO + LP_N * l + LP_SMOOTH, mod[D_LFO_SMOOTH0 + l]);
                        if (smooth > 0.f) {
                            float a = 1.f - expf(-(float)n / (m->sr * 0.25f * smooth * smooth + 1e-6f));
                            v->lfo_sm[l] += (val - v->lfo_sm[l]) * a;
                            val = v->lfo_sm[l];
                        }
                        src[lfo_src(l)] = val;
                    }
                }
                memset(mod, 0, sizeof(mod));
                for (int r = 0; r < nr; r++) {
                    int d = routes[r].dst;
                    if (dest_is_fx(d)) continue;
                    mod[d] += route_value(&routes[r], src);
                }
            }
            if (vi == m->newest) {
                for (int l = 0; l < NLFO; l++) SHOW(m->show_lfo[l], src[lfo_src(l)]);
                SHOW(m->show_env[0], src[S_ENV1]), SHOW(m->show_env[1], src[S_ENV2]);
                SHOW(m->show_env[2], src[S_ENV3]), SHOW(m->show_env[3], src[S_ENV4]);
            }
            /* the oscillators, as the routes leave them (age is still 0 on the note's first step:
             * START and PHASE routes act then) */
            osc_now o[NOSC];
            for (int w = 0; w < NOSC; w++) osc_setup(m, v, w, note, mod, n, &o[w]);
            v->age += (float)n / m->sr;
            filt_now f1, f2;
            filt_setup(m, 0, note, mod, &f1);
            filt_setup(m, 1, note, mod, &f2);
            const float *sq = m->p + prism_SUB, *nq = m->p + prism_NOISE;
            const float sub = modded(m, prism_SUB + SB_LEVEL, mod[D_SUB]);
            const int sub_shape = (int)(sq[SB_SHAPE] + 0.5f), sub_route = (int)(sq[SB_ROUTE] + 0.5f);
            const float sub_inc = pk_note_hz(note + 48.f * (mod[D_PITCH] + mod[D_SUB_PITCH]) + 12.f * (roundf(sq[SB_OCTAVE]) - 2.f) +
                                             (sq[SB_FOLLOW] < 0.5f ? 12.f * roundf(m->p[prism_A + OSC_OCTAVE]) + roundf(m->p[prism_A + OSC_SEMI]) : 0.f)) / m->sr;
            const float noise = modded(m, prism_NOISE + NZ_LEVEL, mod[D_NOISE]);
            const float color = modded(m, prism_NOISE + NZ_COLOR, mod[D_NZ_COLOR]);
            /* the sub and noise sit in the middle; routes may pan them (a balance: the far side dips) */
            const float sp = clampf(mod[D_SUB_PAN], -1.f, 1.f), np = clampf(mod[D_NZ_PAN], -1.f, 1.f);
            const float sub_g[2] = {sub * fminf(1.f, 1.f - sp), sub * fminf(1.f, 1.f + sp)};
            const float nz_g[2] = {noise * fminf(1.f, 1.f - np), noise * fminf(1.f, 1.f + np)};
            /* the filters' output levels, as routes move them */
            const float flev[2] = {clampf(1.f + mod[D_F_LEVEL], 0.f, 2.f), clampf(1.f + mod[D_F_LEVEL + 1], 0.f, 2.f)};
            const float nlp = color < 0.f ? 0.02f + 0.98f * (1.f + color) : 1.f;
            const int nz_route = (int)(nq[NZ_ROUTE] + 0.5f), nz_smp = nq[NZ_TYPE] >= 0.5f && m->nz_frames > 1;
            const double nz_inc = nz_smp ? (double)m->nz_rate / m->sr * (nq[NZ_PITCH] >= 0.5f ? pow(2.0, (note - 60.f) / 12.0) : 1.0) : 0.0;
            /* each source's share of FILTERS between F1 and F2 when they run side by side (0.5: even) */
            float bal[NOSC + 2];
            for (int w = 0; w < NOSC; w++) bal[w] = modded(m, prism_A + w * OSC_N + OSC_BALANCE, mod[D_BALANCE0 + w]);
            bal[NOSC] = modded(m, prism_SUB + SB_BALANCE, mod[D_BALANCE0 + 3]);
            bal[NOSC + 1] = modded(m, prism_NOISE + NZ_BALANCE, mod[D_BALANCE0 + 4]);
            int oroute[NOSC];
            for (int w = 0; w < NOSC; w++) oroute[w] = (int)(m->p[prism_A + w * OSC_N + OSC_ROUTE] + 0.5f);
            const float amp_mod = clampf(1.f + mod[D_AMP], 0.f, 2.f);
            /* the amp envelope with a hold or curves: worked out per block, like the others, and
             * ramped across it; it keeps the voice's stage, which says when the voice is free */
            const float *aq = m->p + prism_AMPENV;
            /* routes to its times or sustain: it's worked out per block too, so they can move it */
            int amp_moved = 0;
            for (int k = 0; k < 4; k++) amp_moved |= mod[D_AMPENV + k] != 0.f;
            for (int k = 0; k < 3; k++) amp_moved |= mod[D_AMP_CURVE + k] != 0.f;
            const int curved = amp_moved || aq[AE_HOLD] > 0.f || aq[AE_CA] != 0.f || aq[AE_CD] != 0.f || aq[AE_CR] != 0.f;
            float amp0 = v->amp_out, amp1 = 0.f;
            if (curved) {
                float q[EP_N] = {modded(m, prism_COUNT - 6, mod[D_AMPENV]), modded(m, prism_COUNT - 5, mod[D_AMPENV + 1]),
                                 modded(m, prism_COUNT - 4, mod[D_AMPENV + 2]), modded(m, prism_COUNT - 3, mod[D_AMPENV + 3]),
                                 aq[AE_HOLD], modded(m, prism_AMPENV + AE_CA, mod[D_AMP_CURVE]),
                                 modded(m, prism_AMPENV + AE_CD, mod[D_AMP_CURVE + 1]),
                                 modded(m, prism_AMPENV + AE_CR, mod[D_AMP_CURVE + 2])};
                if (pv->stage == PK_ENV_IDLE) v->amp.stage = E_IDLE;
                amp1 = env_step(&v->amp, pv->gate, q, m->sr, n);
                v->amp_out = amp1;
                pv->env = amp1;
                pv->stage = v->amp.stage == E_IDLE ? PK_ENV_IDLE
                            : v->amp.stage == E_RELEASE ? PK_ENV_RELEASE
                            : v->amp.stage == E_ATTACK ? PK_ENV_ATTACK : PK_ENV_DECAY;
            }
            /* the block: sub and noise first (anything may take them), then the oscillators, each
             * after the one it takes FM, AM or RING from where they don't take from each other */
            float om[5][CR], ol[NOSC][CR], orr[NOSC][CR], nz[2][CR];
            /* a warp may take the sub or noise as its source while they're silent in the mix */
            int src_sub = 0, src_nz = 0;
            for (int w = 0; w < NOSC; w++)
                if (o[w].n && o[w].needs_src) src_sub |= o[w].src == 3, src_nz |= o[w].src == 4;
            if (sub > 0.f || src_sub) {
                for (int i = 0; i < n; i++) {
                    float ph = v->sub_ph, sv;
                    switch (sub_shape) {
                    case 1: sv = ph < 0.5f ? 4.f * ph - 1.f : 3.f - 4.f * ph; break;
                    case 2: sv = pk_saw(ph, sub_inc); break;
                    case 3: sv = pk_pulse(ph, sub_inc, 0.5f); break;
                    default: sv = sinf(2.f * (float)M_PI * ph); break;
                    }
                    om[3][i] = sv;
                    v->sub_ph += sub_inc;
                    if (v->sub_ph >= 1.f) v->sub_ph -= 1.f;
                }
            } else {
                memset(om[3], 0, sizeof(float) * (size_t)n);
            }
            if ((noise > 0.f || src_nz) && nz_smp) {
                for (int i = 0; i < n; i++) {
                    long k = (long)v->nz_pos;
                    float t = (float)(v->nz_pos - (double)k), a, b;
                    if (m->nz_audio) {
                        a = m->nz_audio[k], b = m->nz_audio[k + 1 < m->nz_frames ? k + 1 : 0];
                    } else {
                        v->nz_rd.stream = m->nz_stream;
                        a = pk_reader_at(&v->nz_rd, m->ctx, k);
                        b = pk_reader_at(&v->nz_rd, m->ctx, k + 1 < m->nz_frames ? k + 1 : 0);
                    }
                    float x = a + (b - a) * t, d = 0.f;
                    long k1 = k + 1 < m->nz_frames ? k + 1 : 0;
                    if (m->nz_side) {
                        d = m->nz_side[k] + (m->nz_side[k1] - m->nz_side[k]) * t;
                    } else if (m->nz_side_stream >= 0) {
                        v->nz_srd.stream = m->nz_side_stream;
                        float sa = pk_reader_at(&v->nz_srd, m->ctx, k);
                        d = sa + (pk_reader_at(&v->nz_srd, m->ctx, k1) - sa) * t;
                    }
                    v->nz_pos += nz_inc;
                    if (v->nz_pos >= m->nz_frames - 1) v->nz_pos -= m->nz_frames - 1;
                    om[4][i] = x, nz[0][i] = x + d, nz[1][i] = x - d;
                }
            } else if (noise > 0.f || src_nz) {
                for (int i = 0; i < n; i++) {
                    for (int c = 0; c < 2; c++) {
                        float wn = pk_noise(&v->rng);
                        v->noise_lp[c] += (wn - v->noise_lp[c]) * nlp;
                        nz[c][i] = (color > 0.f ? wn + (wn - v->noise_lp[c]) * color : v->noise_lp[c]) * 0.5f;
                    }
                    om[4][i] = nz[0][i] + nz[1][i];
                }
            } else {
                memset(om[4], 0, sizeof(float) * (size_t)n);
            }
            int order[NOSC] = {0, 1, 2}, done_[NOSC] = {0, 0, 0};
            for (int pass = 0; pass < 2; pass++)
                for (int k = 0; k + 1 < NOSC; k++) {
                    int a = order[k], b = order[k + 1];
                    int a_needs_b = o[a].n && o[a].needs_src && o[a].src == b;
                    int b_needs_a = o[b].n && o[b].needs_src && o[b].src == a;
                    if (a_needs_b && !b_needs_a) order[k] = b, order[k + 1] = a;
                }
            for (int k = 0; k < NOSC; k++) {
                int w = order[k];
                memset(ol[w], 0, sizeof(float) * (size_t)n);
                memset(orr[w], 0, sizeof(float) * (size_t)n);
                if (!o[w].n) {
                    memset(om[w], 0, sizeof(float) * (size_t)n);
                    done_[w] = 1;
                    continue;
                }
                int sidx = o[w].src;
                const float *srcbuf = sidx >= 5 ? v->fout[sidx - 5] : sidx >= NOSC || done_[sidx] ? om[sidx] : v->prev[sidx];
                osc_block(m, v, w, &o[w], n, srcbuf, ol[w], orr[w], om[w]);
                done_[w] = 1;
            }
            for (int w = 0; w < NOSC; w++) memcpy(v->prev[w], om[w], sizeof(float) * (size_t)n);
            for (int j = 0; j < n; j++) {
                const int i = at + j;
                float bus[5][2] = {{0}}; /* F1, F2, FILTERS, DIRECT, and NONE (which goes nowhere) */
                float side[2][2] = {{0}}; /* FILTERS side by side: what each filter takes, by BALANCE */
#define PK_FEED(r, b, l, rr)                                                                    \
    do {                                                                                        \
        bus[r][0] += (l), bus[r][1] += (rr);                                                    \
        if ((r) == R_BOTH) {                                                                    \
            const float g0 = sqrtf(1.f - (b)), g1 = sqrtf(b); /* equal power */     \
            side[0][0] += g0 * (l), side[0][1] += g0 * (rr);                                    \
            side[1][0] += g1 * (l), side[1][1] += g1 * (rr);                                    \
        }                                                                                       \
    } while (0)
                for (int w = 0; w < NOSC; w++)
                    if (o[w].n) PK_FEED(oroute[w], bal[w], ol[w][j], orr[w][j]);
                if (sub > 0.f) PK_FEED(sub_route, bal[NOSC], om[3][j] * sub_g[0], om[3][j] * sub_g[1]);
                if (noise > 0.f) PK_FEED(nz_route, bal[NOSC + 1], nz[0][j] * nz_g[0], nz[1][j] * nz_g[1]);
#undef PK_FEED
                float y[2], fy[2][2];
                const float fmain[2] = {m->p[prism_BUS + BS_FOUT], m->p[prism_BUS + BS_FOUT + 1]};
                for (int c = 0; c < 2; c++) {
                    float both = bus[R_BOTH][c], x;
                    float y1, y2;
                    if (!serial && f1.type && f2.type) {
                        y1 = flev[0] * filt_run(&f1, v, 0, c, side[0][c] + bus[R_F1][c]);
                        y2 = flev[1] * filt_run(&f2, v, 1, c, side[1][c] + bus[R_F2][c]);
                        x = y1 * fmain[0] + y2 * fmain[1];
                    } else {
                        y1 = flev[0] * filt_run(&f1, v, 0, c, both + bus[R_F1][c]);
                        y2 = flev[1] * filt_run(&f2, v, 1, c, y1 + bus[R_F2][c]);
                        /* (with no second filter the first is what goes on) */
                        x = f2.type ? y2 * fmain[1] : y1 * fmain[0] + flev[1] * bus[R_F2][c] * fmain[1];
                    }
                    if (c == 0) v->fout[0][j] = 0.5f * y1, v->fout[1][j] = 0.5f * y2;
                    else v->fout[0][j] += 0.5f * y1, v->fout[1][j] += 0.5f * y2;
                    y[c] = x + bus[R_DIRECT][c];
                    fy[0][c] = y1, fy[1][c] = y2;
                }
                for (int w = 0; w < 2; w++) {
                    int t = w ? f2.type : f1.type;
                    if (t == FT_COMB || t == FT_COMBN || t == FT_DIFFUSE) v->comb_at[w] = (v->comb_at[w] + 1) % COMB_MAX;
                }
                float e = (curved ? amp0 + (amp1 - amp0) * (float)(j + 1) / (float)n : pk_voice_adsr(pv, &ampenv)) *
                          pv->vel * level * amp_mod;
                io[2 * i] += y[0] * e;
                io[2 * i + 1] += y[1] * e;
                if (m->src_sends) { /* the sources' own sends: each as the voice plays it, at the voice's level */
                    const float *sq = m->p + prism_BUS + BS_SRC;
                    for (int b = 0; b < 2; b++) {
                        float l = 0.f, r = 0.f;
                        for (int w = 0; w < NOSC; w++)
                            if (o[w].n && sq[2 * w + b] > 0.f) l += sq[2 * w + b] * ol[w][j], r += sq[2 * w + b] * orr[w][j];
                        if (sub > 0.f && sq[6 + b] > 0.f) l += sq[6 + b] * om[3][j] * sub_g[0], r += sq[6 + b] * om[3][j] * sub_g[1];
                        if (noise > 0.f && sq[8 + b] > 0.f) l += sq[8 + b] * nz[0][j] * nz_g[0], r += sq[8 + b] * nz[1][j] * nz_g[1];
                        if (sq[10 + b] > 0.f) l += sq[10 + b] * fy[0][0], r += sq[10 + b] * fy[0][1];
                        if (sq[12 + b] > 0.f) l += sq[12 + b] * fy[1][0], r += sq[12 + b] * fy[1][1];
                        sx[(size_t)b * 2 * CHUNK + 2 * i] += l * e, sx[(size_t)b * 2 * CHUNK + 2 * i + 1] += r * e;
                    }
                }
                if (e > *loud) *loud = e;
            }
            if (vi == m->newest) {
                static const int SHOW_POS[NOSC] = {0, 4, 6};
                for (int w = 0; w < NOSC; w++)
                    SHOW(m->show[SHOW_POS[w]], o[w].kind == 1 && m->frames[w] > 1
                                                   ? clampf(modded(m, prism_A + w * OSC_N + OSC_POS, mod[D_POS[w]]), 0.f, 1.f)
                                                   : 0.f);
            }
        }
    }
}

/* Take voices of round `gen` while there are any; each into buf (cleared first if it held an older round). */
static int take_voices(prism *m, unsigned gen, float *buf, float *sbuf, unsigned *buf_gen, float *loud) {
    int took = 0;
    for (;;) {
        unsigned t = atomic_load_explicit(&m->ticket, memory_order_acquire);
        /* the ticket holds the round, how many voices it has and the next to take: a worker late
         * from an earlier round sees its own round's count, never the next round's */
        if ((t >> 16) != (gen & 0xffffu) || (t & 0xffu) >= ((t >> 8) & 0xffu)) return took;
        if (!atomic_compare_exchange_weak_explicit(&m->ticket, &t, t + 1u, memory_order_acq_rel, memory_order_relaxed))
            continue;
        if (*buf_gen != gen) {
            memset(buf, 0, sizeof(float) * 2 * (size_t)m->job_frames);
            if (m->src_sends) memset(sbuf, 0, sizeof(float) * 4 * CHUNK);
            *buf_gen = gen;
        }
        render_voice(m, m->job_list[t & 0xffu], buf, sbuf, m->job_frames, m->job_routes, m->job_nr, m->job_free, loud);
        atomic_fetch_add_explicit(&m->finished, 1u, memory_order_acq_rel);
        took++;
    }
}
static void *worker_main(void *arg) {
    pworker *w = (pworker *)arg;
    prism *m = w->m;
    pk_thread_rt();
    unsigned seen = 0;
    for (;;) {
        pk_lock(&m->mu);
        while (!m->quit && m->gen == seen) pk_cond_wait(&m->go, &m->mu);
        if (m->quit) {
            pk_unlock(&m->mu);
            return NULL;
        }
        seen = m->gen;
        pk_unlock(&m->mu);
        take_voices(m, seen, w->buf, w->sbuf, &w->buf_gen, &w->loud);
    }
}
static void workers_stop(prism *m) {
    if (!m->nworkers) return;
    pk_lock(&m->mu);
    m->quit = 1;
    pk_cond_wake_all(&m->go);
    pk_unlock(&m->mu);
    for (int i = 0; i < m->nworkers; i++) pk_thread_join(m->wk[i].th);
    m->nworkers = 0;
    m->quit = 0;
}
static void workers_start(prism *m, int n) {
    workers_stop(m);
    if (n > MAX_WORKERS) n = MAX_WORKERS;
    for (int i = 0; i < n; i++) {
        pworker *w = &m->wk[i];
        w->m = m, w->id = i, w->buf_gen = 0;
        if (pk_thread_start(&w->th, worker_main, w) != 0) break;
        m->nworkers = i + 1;
    }
}
/* Every playing voice into io: on the workers too when there are some and more than one voice. */
static void play_voices(prism *m, float *io, int frames, const route_t *routes, int nr, const float *free_now, float *loud) {
    int list[PK_POLY_VOICES], nv = 0;
    for (int vi = 0; vi < PK_POLY_VOICES; vi++)
        if (!pk_voice_idle(&m->poly.v[vi])) list[nv++] = vi;
    /* waking a worker costs more than a light voice: share only when there's work worth it
     * (the copies the voices play, a sample's read counting double) */
    int copies = 0;
    for (int w = 0; w < NOSC; w++) {
        const float *q = m->p + prism_A + w * OSC_N;
        if (q[OSC_LEVEL] > 0.f) copies += ((int)(q[OSC_UNISON] + 0.5f) < m->max_uni ? (int)(q[OSC_UNISON] + 0.5f) : m->max_uni) *
                                         ((int)(q[OSC_TYPE] + 0.5f) == T_SAMPLE ? 2 : 1) +
                                         ((int)(q[OSC_TYPE] + 0.5f) == T_GRAIN ? 8 : 0);
    }
    if (m->nworkers == 0 || nv < 2 || nv * (copies + 2) < SHARE_FROM) {
        for (int k = 0; k < nv; k++) render_voice(m, list[k], io, m->sendbuf, frames, routes, nr, free_now, loud);
        return;
    }
    memcpy(m->job_list, list, sizeof(list));
    m->job_n = nv, m->job_frames = frames, m->job_routes = routes, m->job_nr = nr, m->job_free = free_now;
    pk_lock(&m->mu);
    unsigned gen = (m->gen + 1u) & 0xffffu;
    if (gen == 0) gen = 1;
    atomic_store_explicit(&m->finished, 0u, memory_order_relaxed);
    atomic_store_explicit(&m->ticket, gen << 16 | (unsigned)nv << 8, memory_order_release);
    m->gen = gen;
    pk_cond_wake_all(&m->go);
    pk_unlock(&m->mu);
    unsigned mine = gen; /* io is the audio thread's own, already cleared: it's this round's */
    take_voices(m, gen, io, m->sendbuf, &mine, loud);
    while ((int)atomic_load_explicit(&m->finished, memory_order_acquire) < nv) { /* only voices under way */
    }
    for (int i = 0; i < m->nworkers; i++) {
        pworker *w = &m->wk[i];
        if (w->buf_gen != gen) continue;
        for (int j = 0; j < 2 * frames; j++) io[j] += w->buf[j];
        if (m->src_sends)
            for (int b = 0; b < 2; b++)
                for (int j = 0; j < 2 * frames; j++) m->sendbuf[b * 2 * CHUNK + j] += w->sbuf[b * 2 * CHUNK + j];
        if (w->loud > *loud) *loud = w->loud;
        w->loud = 0.f;
    }
}

static void prism_process(void *self, float *io, int frames) {
    prism *m = (prism *)self;
    for (int vi = 0; vi < PK_POLY_VOICES; vi++) { /* a streamed block is good for one call only */
        pvoice *v = &m->v[vi];
        for (int w = 0; w < NOSC; w++)
            for (int u = 0; u < UNI; u++) pk_reader_begin(&v->rd[w][u]), pk_reader_begin(&v->rs[w][u]);
        pk_reader_begin(&v->nz_rd);
        pk_reader_begin(&v->nz_srd);
    }
    route_t routes[NMOD];
    int nr = 0;
    for (int r = 0; r < NMOD; r++) {
        const float *q = m->p + prism_MOD + MP_N * r;
        int s = (int)(q[MP_SRC] + 0.5f), d = (int)(q[MP_DST] + 0.5f), a = (int)(q[MP_AUX] + 0.5f);
        if (s > S_OFF && s < S_COUNT && d > D_OFF && d < D_COUNT && q[MP_AMT] != 0.f)
            routes[nr++] = (route_t){s, d, a > S_OFF && a < S_COUNT ? a : S_OFF, (int)(q[MP_BIP] + 0.5f), q[MP_AMT], q[MP_CURVE]};
    }
    /* the FREE LFOs move once for everyone */
    float free_now[NLFO];
    for (int l = 0; l < NLFO; l++) {
        const float *lq = m->p + prism_LFO + LP_N * l;
        float ph = m->lfo_ph[l] + lq[LP_PHASE];
        free_now[l] = lfo_value(m, l, ph - floorf(ph), m->lfo_held[l], m->lfo_prev[l], m->lfo_x[l]);
        lfo_advance(m, &m->lfo_rng, l, &m->lfo_ph[l], &m->lfo_held[l], &m->lfo_prev[l], m->lfo_x[l], lfo_hz(m, l, 0.f) * (float)frames / m->sr, 0);
    }
    int busy = 0, any_fx = 0;
    m->bus_used = 0;
    for (int s = 0; s < FX_SLOTS; s++) {
        int pl = (int)(m->p[prism_FX + FP_N * s + FP_PLACE] + 0.5f);
        m->bus_used |= (pl == PL_BUS1 || pl == PL_BUS2) && m->p[prism_FX + FP_N * s + FP_TYPE] >= 0.5f;
    }
    for (int vi = 0; vi < PK_POLY_VOICES && !busy; vi++) busy = !pk_voice_idle(&m->poly.v[vi]);
    for (int s = 0; s < FX_SLOTS; s++) any_fx |= m->p[prism_FX + FP_N * s + FP_TYPE] >= 0.5f;
    if (!busy && (!any_fx || m->hush >= (int)m->sr)) { /* nothing sounding, the tails rung out */
        SHOW(m->show[1], 0.f);
        return;
    }
    /* the rack follows the newest note's sources (and the shared ones when nothing plays) */
    float fsrc[S_COUNT] = {0};
    if (busy) memcpy(fsrc, m->v[m->newest].src, sizeof(fsrc));
    for (int k = 0; k < NMAC; k++) fsrc[macro_src(k)] = m->p[prism_MACRO + k];
    for (int l = 0; l < NLFO; l++)
        if ((int)(m->p[prism_LFO + LP_N * l + LP_MODE] + 0.5f) == 0) fsrc[lfo_src(l)] = free_now[l];
    fsrc[S_PRESSURE] = fmaxf(fsrc[S_PRESSURE], m->press);
    fsrc[S_BEND] = clampf(m->poly.bend / 12.f, -1.f, 1.f);
    fsrc[S_WHEEL] = m->p[prism_BUS + BS_WHEEL];
    fsrc[S_ONE] = 1.f;
    float fxmod[D_COUNT] = {0};
    for (int r = 0; r < nr; r++)
        if (dest_is_fx(routes[r].dst)) fxmod[routes[r].dst] += route_value(&routes[r], fsrc);
    float loud = 0.f, fxpk = 0.f;
    const float bpm = m->ctx && m->ctx->bpm > 0.f ? m->ctx->bpm : 120.f;
    for (int at = 0; at < frames; at += CHUNK) {
        int n = frames - at < CHUNK ? frames - at : CHUNK;
        memset(m->mixbuf, 0, sizeof(float) * 2 * (size_t)n);
        m->src_sends = 0;
        for (int i = 0; i < 14; i++) m->src_sends |= m->p[prism_BUS + BS_SRC + i] > 0.f;
        if (m->src_sends) memset(m->sendbuf, 0, sizeof(m->sendbuf));
        if (busy) play_voices(m, m->mixbuf, n, routes, nr, free_now, &loud);
        /* RACK DRIVE: the rack hears the voices louder and gives back as much less, so its
         * compressors, drives and thresholds meet a hotter signal at the same loudness */
        const float *bq = m->p + prism_BUS;
        const float drive = bq[BS_DRIVE] > 0.f ? powf(10.f, bq[BS_DRIVE] / 20.f) : 1.f;
        if (drive != 1.f)
            for (int i = 0; i < 2 * n; i++) m->mixbuf[i] *= drive;
        /* the sends take the voices before the main rack */
        float send[2] = {clampf(bq[BS_SEND1] + fxmod[D_BUS], 0.f, 1.f), clampf(bq[BS_SEND2] + fxmod[D_BUS + 1], 0.f, 1.f)};
        for (int b = 0; b < 2; b++) {
            if (send[b] > 0.f)
                for (int i = 0; i < 2 * n; i++) m->busbuf[b][i] = m->mixbuf[i] * send[b];
            else if (m->bus_used || m->src_sends)
                memset(m->busbuf[b], 0, sizeof(float) * 2 * (size_t)n);
            if (m->src_sends) /* and what the sources send it themselves */
                for (int i = 0; i < 2 * n; i++) m->busbuf[b][i] += m->sendbuf[b * 2 * CHUNK + i] * drive;
        }
        /* MAIN: what of the voices goes on to the main rack itself (the rest only through the buses) */
        if (bq[BS_MAIN] < 1.f) {
            const float g = clampf(bq[BS_MAIN], 0.f, 1.f);
            for (int i = 0; i < 2 * n; i++) m->mixbuf[i] *= g;
        }
        int split = 0; /* the main rack just now: whole (0), in three bands (1), or mid and side (2) */
        /* BUS RETURN: the buses come back AFTER the main rack (beside it), or INTO it, ahead of
         * its first slot, so the main rack works on them too. The buses run first either way. */
        const int into = bq[BS_RETURN] >= 0.5f;
        for (int pass = 0; pass < 2; pass++) {
        if (pass == 1 && into)
            for (int b = 0; b < 2; b++)
                if (send[b] > 0.f || m->bus_used || m->src_sends)
                    for (int i = 0; i < 2 * n; i++) m->mixbuf[i] += m->busbuf[b][i];
        for (int s = 0; s < FX_SLOTS; s++) {
            const float *q = m->p + prism_FX + FP_N * s;
            int type = (int)(q[FP_TYPE] + 0.5f), place = (int)(q[FP_PLACE] + 0.5f);
            if (type == FX_OFF && m->fx[s].type == FX_OFF) continue;
            if ((place == PL_BUS1 || place == PL_BUS2) != (pass == 0)) continue;
            float *buf = m->mixbuf;
            if (place == PL_BUS1 || place == PL_BUS2) {
                buf = m->busbuf[place - PL_BUS1];
            } else if (place >= PL_LOW && place <= PL_HIGH) {
                if (split == 2) merge_ms(m, n), split = 0;
                if (!split) split_bands(m, n), split = 1;
                buf = m->band[place - PL_LOW];
            } else if (place == PL_M || place == PL_S) {
                if (split == 1) merge_bands(m, n), split = 0;
                if (!split) split_ms(m, n), split = 2;
                buf = m->band[place - PL_M];
            } else if (split) {
                if (split == 1) merge_bands(m, n); else merge_ms(m, n);
                split = 0;
            }
            float k[FX_KNOBS];
            for (int i = 0; i < FX_KNOBS; i++) k[i] = q[FP_K + i];
            for (int i = 0; i < FX_KNOBS && i < 6; i++) k[i] = clampf(k[i] + fxmod[d_fx_knob(s, i)], 0.f, 1.f);
            float mix = clampf(q[FP_MIX] + fxmod[d_fx_mix(s)], 0.f, 1.f);
            fx_run(&m->fx[s], type, buf, m->wet, n, k, mix, bpm, modded(m, prism_FX + FP_N * s + FP_WLO, fxmod[D_FX_WLO + s]),
                   modded(m, prism_FX + FP_N * s + FP_WHI, fxmod[D_FX_WHI + s]));
            if (type != FX_OFF) { /* the slot's own output: LEVEL, then LO and HI CUT (12 dB) */
                const int b = prism_FX + FP_N * s;
                const float lvl = modded(m, b + FP_OUT, fxmod[D_FX_OUT + s]);
                float gain = lvl <= -23.99f ? 0.f : powf(10.f, lvl / 20.f); /* all the way down: silent */
                float lo = modded(m, b + FP_LO, fxmod[D_FX_LO + s]), hi = modded(m, b + FP_HI, fxmod[D_FX_HI + s]);
                int do_lo = lo > 20.5f, do_hi = hi < 19900.f;
                if (gain != 1.f || do_lo || do_hi) {
                    float glo = pk_svf_g(lo, m->sr), ghi = pk_svf_g(hi, m->sr), kq = 1.41421356f, band, high;
                    for (int i = 0; i < n; i++)
                        for (int c = 0; c < 2; c++) {
                            float x = buf[2 * i + c] * gain;
                            if (do_lo) pk_svf_run(&m->cut[s][c][0], x, glo, kq, &band, &high), x = high;
                            if (do_hi) x = pk_svf_run(&m->cut[s][c][1], x, ghi, kq, &band, &high);
                            buf[2 * i + c] = x;
                        }
                }
            }
            if (type != FX_OFF && SEEN(m->fx[s].pk) > fxpk) fxpk = SEEN(m->fx[s].pk);
        }
        }
        if (split == 1) merge_bands(m, n);
        else if (split == 2) merge_ms(m, n);
        for (int b = 0; b < 2 && !into; b++) /* the returns: each bus that was filled this block */
            if (send[b] > 0.f || m->bus_used || m->src_sends)
                for (int i = 0; i < 2 * n; i++) m->mixbuf[i] += m->busbuf[b][i];
        float pk = 0.f;
        const float give = (bq[BS_GAIN] != 0.f ? powf(10.f, bq[BS_GAIN] / 20.f) : 1.f) / drive;
        if (give != 1.f)
            for (int i = 0; i < 2 * n; i++) m->mixbuf[i] *= give;
        for (int i = 0; i < 2 * n; i++) {
            io[2 * at + i] += m->mixbuf[i];
            if (fabsf(m->mixbuf[i]) > pk) pk = fabsf(m->mixbuf[i]);
        }
        if (pk > fxpk) fxpk = pk;
    }
    m->hush = busy || fxpk > 1e-5f ? 0 : m->hush + frames;
    SHOW(m->show[1], fminf(1.f, loud * 3.f));
}

/* The built-in table, made once and shared by every oscillator of every Prism until one is
 * given its own: a megabyte and an FFT pass saved each time (a fifth of a second on a handheld). */
static float *g_builtin;
static int g_builtin_frames = -1;
static atomic_flag g_builtin_lock = ATOMIC_FLAG_INIT;
static const float *builtin_table(int *frames) {
    while (atomic_flag_test_and_set_explicit(&g_builtin_lock, memory_order_acquire)) {
    }
    if (!g_builtin) {
        float *t = (float *)calloc((size_t)64 * 2 * WT_N, sizeof(float));
        if (t && (g_builtin_frames = wt_builtin(t)) >= 0) g_builtin = t;
        else free(t);
    }
    atomic_flag_clear_explicit(&g_builtin_lock, memory_order_release);
    *frames = g_builtin_frames;
    return g_builtin;
}
static void free_table(float *t) {
    if (t != g_builtin) free(t);
}

/* ---- loading ---------------------------------------------------------------------------------- */
/* SPECTRAL: SP_FRAMES moments spread along a sound, each one's spectrum read at the harmonics
 * of its root note and made into one cycle (fixed, scattered phases), then into a table that
 * plays at any pitch: POSITION scans through the sound, its pitch left behind. A sound held in
 * memory only (a streamed one plays nothing in this mode). */
static float *spectral_table(const float *x, int len, float rate, float root, int *count) {
    enum { FN = 4096 };
    if (!x || len < 64) return NULL;
    float *raw = (float *)malloc(sizeof(float) * (2 + (size_t)SP_FRAMES * WT_N));
    float *re = (float *)malloc(sizeof(float) * FN), *im = (float *)malloc(sizeof(float) * FN);
    float *cr = (float *)malloc(sizeof(float) * WT_N), *ci = (float *)malloc(sizeof(float) * WT_N);
    float *mip = NULL;
    if (raw && re && im && cr && ci) {
        raw[0] = MAGIC_A, raw[1] = (float)WT_N;
        const float f0 = 440.f * powf(2.f, (root - 69.f) / 12.f);
        uint32_t seed = 0x2545f491u;
        float phase[WT_N / 2];
        for (int h = 0; h < WT_N / 2; h++) phase[h] = 6.2831853f * urand(&seed);
        float peak = 1e-9f;
        for (int f = 0; f < SP_FRAMES; f++) {
            int at = len > FN ? (int)((double)(len - FN) * f / (SP_FRAMES - 1)) : 0;
            for (int i = 0; i < FN; i++) {
                float wv = 0.5f - 0.5f * cosf(6.2831853f * (float)i / (float)FN);
                re[i] = (at + i < len ? x[at + i] : 0.f) * wv, im[i] = 0.f;
            }
            wt_fft(re, im, FN, 0);
            for (int i = 0; i < WT_N; i++) cr[i] = ci[i] = 0.f;
            for (int h = 1; h < WT_N / 2; h++) {
                float hz = f0 * (float)h;
                if (hz >= rate * 0.5f) break;
                float bin = hz * (float)FN / rate;
                int b = (int)bin;
                if (b + 1 >= FN / 2) break;
                float t = bin - (float)b;
                float m0 = sqrtf(re[b] * re[b] + im[b] * im[b]), m1 = sqrtf(re[b + 1] * re[b + 1] + im[b + 1] * im[b + 1]);
                float a = m0 + (m1 - m0) * t;
                cr[h] = a * cosf(phase[h]), ci[h] = a * sinf(phase[h]);
                cr[WT_N - h] = cr[h], ci[WT_N - h] = -ci[h];
            }
            wt_fft(cr, ci, WT_N, 1);
            float *fr = raw + 2 + (size_t)f * WT_N;
            for (int i = 0; i < WT_N; i++) {
                fr[i] = cr[i];
                if (fabsf(cr[i]) > peak) peak = fabsf(cr[i]);
            }
        }
        for (int i = 0; i < SP_FRAMES * WT_N; i++) raw[2 + i] /= peak;
        mip = wt_load_table(raw, 2 + SP_FRAMES * WT_N, count);
    }
    free(raw), free(re), free(im), free(cr), free(ci);
    return mip;
}
static int load_zones(prism *m, const float *data, int frames) {
    int w = (int)data[1], n = (int)data[2];
    if (w < 0 || w >= NOSC || n < 0 || n > MAX_ZONES) return -1;
    int head = 3 + n * 8;
    if (frames < head) return -1;
    int audio_frames = frames - head, stream = -1;
    if (audio_frames == 2 && data[head] == PK_STREAM_MARK) { /* the audio is a stream of the host's */
        stream = (int)data[head + 1];
        audio_frames = m->ctx->host && stream >= 0 ? m->ctx->host->frames(m->ctx->host->self, stream) : 0;
        if (audio_frames < 2) return -1;
    }
    pzone z[MAX_ZONES];
    for (int k = 0; k < n; k++) {
        const float *r = data + 3 + k * 8;
        z[k] = (pzone){r[0], r[1], r[2], r[3], r[4], r[7] > 0.f ? r[7] : m->sr, (int)r[5], (int)r[6]};
        if (z[k].start < 0 || z[k].len < 2 || z[k].start + z[k].len > audio_frames) return -1;
    }
    float *copy = NULL;
    if (stream < 0 && n > 0) {
        copy = (float *)malloc(sizeof(float) * (size_t)audio_frames);
        if (!copy) return -1;
        memcpy(copy, data + head, sizeof(float) * (size_t)audio_frames);
    }
    psample *s = &m->smp[w];
    free(s->audio), free(s->side);
    s->audio = copy, s->side = NULL;
    s->stream = stream, s->side_stream = -1;
    s->frames = audio_frames;
    s->nz = n;
    memcpy(s->z, z, sizeof(pzone) * (size_t)n);
    for (int i = 0; i < PK_POLY_VOICES; i++) m->v[i].zone[w] = -1; /* nothing plays from the old zones */
    pk_poly_reset(&m->poly);
    free_table(m->spec[w]), m->spec[w] = NULL, m->spec_frames[w] = 0;
    if (copy && n > 0) m->spec[w] = spectral_table(copy + z[0].start, z[0].len, z[0].sr, z[0].root, &m->spec_frames[w]);
    m->spec_secs[w] = copy && n > 0 && z[0].sr > 0.f ? (float)z[0].len / z[0].sr : 0.f;
    return 0;
}
static void *table_builder(void *arg) {
    struct tbuild *b = (struct tbuild *)arg;
    int count = 0;
    b->result = wt_load_table(b->data, b->frames, &count);
    b->count = count;
    free(b->data);
    b->data = NULL;
    atomic_store_explicit(&b->state, b->result ? 2 : 3, memory_order_release);
    return NULL;
}
static void table_settle(struct tbuild *b) { /* the thread done with; what it made still kept */
    if (b->started) pk_thread_join(b->th), b->started = 0;
}
static void table_drop(struct tbuild *b) {
    table_settle(b);
    free(b->data), b->data = NULL;
    free_table(b->result), b->result = NULL;
    atomic_store(&b->state, 0);
}
static int prism_load(void *self, const float *data, int frames, float sr) {
    prism *m = (prism *)self;
    if (frames < 2) return -1;
    float magic = data[0];
    if (magic >= MAGIC_LATER_A && magic <= MAGIC_LATER_A + 2.f) {
        int w = (int)(magic - MAGIC_LATER_A);
        struct tbuild *b = &m->bld[w];
        table_drop(b); /* one still being made for this oscillator: superseded */
        b->data = (float *)malloc(sizeof(float) * (size_t)frames);
        if (!b->data) return -1;
        memcpy(b->data, data, sizeof(float) * (size_t)frames);
        b->frames = frames;
        atomic_store(&b->state, 1);
        if (pk_thread_start(&b->th, table_builder, b) == 0) {
            b->started = 1;
            return 0;
        }
        table_builder(b); /* no threads: made now, swapped in now */
        if (atomic_load(&b->state) != 2) return table_drop(b), -1;
        free_table(m->mip[w]);
        m->mip[w] = b->result, m->frames[w] = b->count, b->result = NULL;
        atomic_store(&b->state, 0);
        return 0;
    }
    if (magic == MAGIC_COMMIT) {
        int bad = 0;
        for (int w = 0; w < NOSC; w++) {
            struct tbuild *b = &m->bld[w];
            int st = atomic_load_explicit(&b->state, memory_order_acquire);
            if (st == 2) {
                table_settle(b);
                free_table(m->mip[w]);
                m->mip[w] = b->result, m->frames[w] = b->count, b->result = NULL;
                atomic_store(&b->state, 0);
            } else if (st == 3) {
                table_drop(b), bad = 1;
            }
        }
        return bad ? -1 : 0;
    }
    if (magic == MAGIC_A || magic == MAGIC_B || magic == MAGIC_C) {
        int w = magic == MAGIC_A ? 0 : magic == MAGIC_B ? 1 : 2, count = 0;
        float *mip = wt_load_table(data, frames, &count);
        if (!mip) return -1;
        free_table(m->mip[w]);
        m->mip[w] = mip;
        m->frames[w] = count;
        return 0;
    }
    if (magic == MAGIC_SAMPLE) return frames >= 3 ? load_zones(m, data, frames) : -1;
    if (magic == MAGIC_SIDE) { /* the side of the sample an oscillator has: the same frames, or it's refused */
        int w = frames >= 2 ? (int)data[1] : -1;
        if (w < 0 || w >= NOSC || m->smp[w].nz <= 0) return -1;
        psample *s = &m->smp[w];
        float *copy = NULL;
        int stream = -1;
        if (frames == 4 && data[2] == PK_STREAM_MARK) {
            stream = (int)data[3];
            if (!m->ctx->host || stream < 0 || m->ctx->host->frames(m->ctx->host->self, stream) != s->frames) return -1;
        } else if (frames - 2 == s->frames) {
            copy = (float *)malloc(sizeof(float) * (size_t)s->frames);
            if (!copy) return -1;
            memcpy(copy, data + 2, sizeof(float) * (size_t)s->frames);
        } else if (frames != 2) {
            return -1;
        }
        float *old = s->side;
        s->side = copy, s->side_stream = stream;
        free(old);
        return 0;
    }
    if (magic == MAGIC_NOISE) {
        int n = frames - 2, stream = -1;
        float rate = data[1] > 0.f ? data[1] : sr;
        if (n == 2 && data[2] == PK_STREAM_MARK) {
            stream = (int)data[3];
            n = m->ctx->host && stream >= 0 ? m->ctx->host->frames(m->ctx->host->self, stream) : 0;
        }
        float *copy = NULL;
        if (n >= 2 && stream < 0) {
            copy = (float *)malloc(sizeof(float) * (size_t)n);
            if (!copy) return -1;
            memcpy(copy, data + 2, sizeof(float) * (size_t)n);
        }
        free(m->nz_audio), free(m->nz_side);
        m->nz_audio = copy, m->nz_side = NULL, m->nz_side_stream = -1;
        m->nz_stream = stream;
        m->nz_frames = n >= 2 ? n : 0;
        m->nz_rate = rate;
        pk_poly_reset(&m->poly);
        return 0;
    }
    if (magic == MAGIC_NOISE_SIDE) { /* the same frames as the noise's sample, or it's refused */
        float *copy = NULL;
        int stream = -1;
        if (frames == 4 && data[2] == PK_STREAM_MARK) {
            stream = (int)data[3];
            if (!m->ctx->host || stream < 0 || m->ctx->host->frames(m->ctx->host->self, stream) != m->nz_frames) return -1;
        } else if (m->nz_frames >= 2 && frames - 2 == m->nz_frames) {
            copy = (float *)malloc(sizeof(float) * (size_t)m->nz_frames);
            if (!copy) return -1;
            memcpy(copy, data + 2, sizeof(float) * (size_t)m->nz_frames);
        } else if (frames != 2) {
            return -1;
        }
        free(m->nz_side);
        m->nz_side = copy, m->nz_side_stream = stream;
        return 0;
    }
    if (magic == MAGIC_LFO) {
        int l = (int)data[1], n = frames - 2;
        if (l < 0 || l >= NLFO || n < 1) return -1;
        for (int i = 0; i < LFO_TAB; i++) {
            float x = n > 1 ? (float)i / (LFO_TAB - 1) * (float)(n - 1) : 0.f;
            int i0 = (int)x, i1 = i0 + 1 < n ? i0 + 1 : i0;
            m->lfo_tab[l][i] = clampf(data[2 + i0] + (data[2 + i1] - data[2 + i0]) * (x - (float)i0), -1.f, 1.f);
        }
        return 0;
    }
    if (magic == MAGIC_IR) {
        if (frames < 4) return -1;
        int slot = (int)data[1], ch = (int)data[2];
        if (slot < 0 || slot >= FX_SLOTS) return -1;
        fx_conv *c = NULL;
        if (ch > 0) {
            c = fx_conv_make(data + 4, (frames - 4) / ch, ch, data[3] > 0.f ? data[3] : sr, m->sr, m->max_ir);
            if (!c) return -1;
        }
        fx_conv_free(m->fx[slot].cv);
        m->fx[slot].cv = c;
        m->fx[slot].type = -1; /* starts clean */
        return 0;
    }
    if (magic == MAGIC_LIMITS) {
        int u = (int)data[1];
        m->max_uni = u < 1 ? 1 : (u > UNI ? UNI : u);
        if (frames >= 3 && data[2] > 0.f) m->max_ir = data[2];
        if (frames >= 4 && (int)data[3] != m->nworkers) workers_start(m, (int)data[3] < 0 ? 0 : (int)data[3]);
        return 0;
    }
    return -1;
}
static float prism_readout(void *self, int what) {
    prism *m = (prism *)self;
    if (what == 0 || what == 1 || what == 4 || what == 6) return SEEN(m->show[what]);
    if (what == 2 || what == 3) return (float)m->frames[what - 2];
    if (what >= 26 && what <= 28) return (float)m->spec_frames[what - 26];
    if (what == 25) {
        int k = 0;
        for (int w = 0; w < NOSC; w++) k += atomic_load_explicit(&m->bld[w].state, memory_order_acquire) == 1;
        return (float)k;
    }
    if (what == 5) return (float)m->frames[2];
    if (what >= 7 && what <= 9) return (float)m->smp[what - 7].nz;
    if (what >= 10 && what < 10 + NLFO) return SEEN(m->show_lfo[what - 10]);
    if (what >= 21 && what <= 24) return SEEN(m->show_env[what - 21]);
    if (what >= 30 && what < 30 + FX_SLOTS) return SEEN(m->fx[what - 30].pk);
    if (what >= 100 && what < 100 + 3 * 20000) { /* 64 points of each frame: A from 100, B from 20100, C from 40100 */
        int w = (what - 100) / 20000, k = (what - 100) % 20000, f = k / 64, i = k % 64;
        if (m->mip[w] && f < m->frames[w]) return m->mip[w][(size_t)f * 2 * WT_N + i * (WT_N / 64)];
    }
    return 0.f;
}
static void prism_destroy(void *self) {
    prism *m = (prism *)self;
    if (!m) return;
    workers_stop(m);
    for (int w = 0; w < NOSC; w++) table_drop(&m->bld[w]), free_table(m->spec[w]);
    pk_cond_free(&m->go);
    pk_mutex_free(&m->mu);
    for (int w = 0; w < NOSC; w++) free_table(m->mip[w]), free(m->smp[w].audio), free(m->smp[w].side);
    free(m->nz_audio), free(m->nz_side);
    free(m->combs);
    for (int s = 0; s < FX_SLOTS; s++) fx_free(&m->fx[s]);
    free(m);
}
static void *prism_create(const pk_ctx *ctx) {
    prism *m = (prism *)calloc(1, sizeof(prism));
    if (!m) return NULL;
    m->ctx = ctx;
    m->sr = ctx->sample_rate;
    pk_mutex_init(&m->mu);
    pk_cond_init(&m->go);
    for (int i = 0; i < prism_COUNT; i++) m->p[i] = prism_params[i].def;
    m->rng = 0x9e3779b9u;
    m->lfo_rng = 0x6a09e667u;
    m->max_uni = UNI;
    m->max_ir = 12.f; /* (long ones are taken in two stages: see CV_T) */
    m->nz_stream = -1, m->nz_side_stream = -1;
    m->combs = (float *)calloc((size_t)PK_POLY_VOICES * 2 * 2 * COMB_MAX, sizeof(float));
    int ok = m->combs != NULL;
    int bf = -1;
    const float *bt = builtin_table(&bf);
    for (int w = 0; w < NOSC; w++) {
        m->mip[w] = (float *)bt; /* never written: a table of its own replaces it */
        m->frames[w] = bt ? bf : -1;
        ok &= m->frames[w] >= 0;
        m->smp[w].stream = m->smp[w].side_stream = -1;
    }
    for (int s = 0; s < FX_SLOTS; s++) ok &= fx_init(&m->fx[s], m->sr) == 0;
    if (!ok) {
        prism_destroy(m);
        return NULL;
    }
    for (int l = 0; l < NLFO; l++) /* a drawn LFO starts as a triangle */
        for (int i = 0; i < LFO_TAB; i++) {
            float ph = (float)i / (LFO_TAB - 1);
            m->lfo_tab[l][i] = ph < 0.5f ? 4.f * ph - 1.f : 3.f - 4.f * ph;
        }
    for (int i = 0; i < PK_POLY_VOICES; i++) {
        for (int w = 0; w < 2; w++) m->v[i].comb[w] = m->combs + ((size_t)i * 2 + w) * 2 * COMB_MAX;
        for (int w = 0; w < NOSC; w++) m->v[i].zone[w] = -1;
        for (int e = 0; e < NENV; e++) m->v[i].e[e].stage = E_IDLE;
        m->v[i].rng = 0x2545F491u * (uint32_t)(i + 1);
        for (int w = 0; w < NOSC; w++) m->v[i].lut_mode[w][0] = m->v[i].lut_mode[w][1] = -1;
    }
    pk_poly_init(&m->poly, m->sr);
    return m;
}
static void prism_reset(void *self) {
    prism *m = (prism *)self;
    pk_poly_reset(&m->poly);
    for (int i = 0; i < PK_POLY_VOICES; i++) {
        pvoice *v = &m->v[i];
        memset(v->sv, 0, sizeof(v->sv));
        memset(v->st, 0, sizeof(v->st));
        for (int w = 0; w < 2; w++) memset(v->comb[w], 0, sizeof(float) * 2 * COMB_MAX);
        for (int e = 0; e < NENV; e++) v->e[e].stage = E_IDLE, v->e[e].level = 0.f;
    }
    for (int s = 0; s < FX_SLOTS; s++) fx_clear(&m->fx[s]);
    memset(m->cut, 0, sizeof(m->cut));
    m->hush = 0;
    memset(m->show, 0, sizeof(m->show));
}
static void prism_set_param(void *self, int i, float v) {
    if (i >= 0 && i < prism_COUNT) ((prism *)self)->p[i] = v;
}
static void prism_event(void *self, const pk_event *ev) {
    prism *m = (prism *)self;
    if (ev->type == PK_EV_PRESSURE || ev->type == PK_EV_SLIDE) {
        int press = ev->type == PK_EV_PRESSURE;
        if (ev->note < 0) {
            if (press) m->press = ev->value;
            else m->slide = ev->value;
            return;
        }
        for (int i = 0; i < PK_POLY_VOICES; i++)
            if (m->poly.v[i].note == ev->note && m->poly.v[i].gate) {
                if (press) m->v[i].press = ev->value;
                else m->v[i].slide = ev->value;
            }
        return;
    }
    int fresh = 0;
    int i = pk_poly_event_mode(&m->poly, ev, PK_POLY_GLIDE(prism, m), (int)(m->p[prism_COUNT - 1] + 0.5f), &fresh);
    if (i >= 0) {
        m->v[i].press = m->v[i].slide = 0.f;
        prism_start(m, i, fresh);
    }
    if (ev->type == PK_EV_NOTE_ON) m->hush = 0;
}
static const pk_module_desc prism_desc = {PK_ABI_VERSION, "prism", "Prism", PK_SOURCE, prism_COUNT, prism_params,
                                          prism_create, prism_destroy, prism_reset, prism_set_param, prism_process,
                                          prism_load, prism_readout, prism_event};
const pk_module_desc *pk_module_entry(int index) { return index == 0 ? &prism_desc : NULL; }
