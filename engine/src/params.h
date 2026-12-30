/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* params.h -- the controls: their names, their layout in engine.p[], the matrix's sources and
 * destinations. Part of internal.h. */
#ifndef PRISMO_PARAMS_H
#define PRISMO_PARAMS_H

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
    {p "_octave", P " OCTAVE", "", -4.f, 4.f, 0.f, PRISMO_PARAM_STEPPED},                         \
    {p "_semi", P " SEMI", "st", -12.f, 12.f, 0.f, PRISMO_PARAM_STEPPED},                         \
    {p "_fine", P " FINE", "ct", -100.f, 100.f, 0.f, 0},                                       \
    {p "_position", P " POSITION", "", 0.f, 1.f, 0.f, 0},                                      \
    {p "_warp", P " WARP", "", -1.f, 1.f, 0.f, 0},                                             \
    {p "_unison", P " UNISON", "", 1.f, 16.f, 1.f, PRISMO_PARAM_STEPPED},                          \
    {p "_detune", P " DETUNE", "ct", 0.f, 200.f, 15.f, 0},                                     \
    {p "_width", P " WIDTH", "", 0.f, 2.f, 0.8f, 0},                                           \
    {p "_pan", P " PAN", "", -1.f, 1.f, 0.f, 0},                                               \
    {p "_phase", P " PHASE", "", 0.f, 1.f, 0.f, 0},                                            \
    {p "_random", P " RANDOM", "", 0.f, 1.f, 1.f, 0},                                          \
    {p "_warp_mode", P " WARP MODE", WARPS, 0.f, W_COUNT - 1.f, W_BEND, PRISMO_PARAM_STEPPED},     \
    {p "_warp2", P " WARP 2", "", -1.f, 1.f, 0.f, 0},                                          \
    {p "_warp2_mode", P " WARP 2 MODE", WARPS, 0.f, W_COUNT - 1.f, W_OFF, PRISMO_PARAM_STEPPED},   \
    {p "_warp_src", P " WARP SOURCE", "A|B|C|SUB|NOISE|F1|F2", 0.f, 6.f, src, PRISMO_PARAM_STEPPED},     \
    {p "_blend", P " BLEND", "", 0.f, 1.f, 0.5f, 0},                                           \
    {p "_type", P " TYPE", "WAVETABLE|SAMPLE|GRANULAR|SPECTRAL", 0.f, 3.f, 0.f, PRISMO_PARAM_STEPPED}, \
    {p "_route", P " ROUTE", ROUTES, 0.f, 4.f, R_BOTH, PRISMO_PARAM_STEPPED},                     \
    {p "_start", P " START", "", 0.f, 1.f, 0.f, 0},                                            \
    {p "_loop", P " LOOP", "OFF|ON|BOUNCE", 0.f, 2.f, 0.f, PRISMO_PARAM_STEPPED},                 \
    {p "_loop_start", P " LOOP START", "", 0.f, 1.f, 0.f, 0},                                  \
    {p "_loop_end", P " LOOP END", "", 0.f, 1.f, 1.f, 0},                                      \
    {p "_keytrack", P " KEYTRACK", "OFF|ON", 0.f, 1.f, 1.f, PRISMO_PARAM_STEPPED},                \
    {p "_key_lo", P " KEY LOW", "note", 0.f, 127.f, 0.f, PRISMO_PARAM_STEPPED},                   \
    {p "_key_hi", P " KEY HIGH", "note", 0.f, 127.f, 127.f, PRISMO_PARAM_STEPPED},                \
    {p "_smp_random", P " START RANDOM", "", 0.f, 1.f, 0.f, 0},                               \
    {p "_scan", P " SCAN", "x", -2.f, 2.f, 0.f, 0},                                           \
    {p "_balance", P " BALANCE", "", 0.f, 1.f, 0.5f, 0},                                       \
    {p "_stack", P " STACK", STACKS, 0.f, STACK_COUNT - 1.f, 0.f, PRISMO_PARAM_STEPPED},          \
    {p "_spread", P " SPREAD", "x", 0.5f, 3.f, 1.f, 0} /* how UNISON's copies sit across DETUNE: 1 evenly, up from 1 crowding the middle */
#define FILTER_TYPES "OFF|LOW 12|LOW 24|HIGH 12|HIGH 24|BAND|NOTCH|COMB|LOW 6|LOW 18|BAND 24|PEAK|ALLPASS|FORMANT|LADDER|COMB-|DIFFUSE|RING"
enum { FT_OFF, FT_LP12, FT_LP24, FT_HP12, FT_HP24, FT_BAND, FT_NOTCH, FT_COMB, FT_LP6, FT_LP18, FT_BAND24, FT_PEAK,
       FT_ALLPASS, FT_FORMANT, FT_LADDER, FT_COMBN, FT_DIFFUSE, FT_RING, FT_COUNT };
#define FILTER_PARAMS(p, P, on)                                                            \
    {p "_type", P " TYPE", FILTER_TYPES, 0.f, FT_COUNT - 1.f, on, PRISMO_PARAM_STEPPED},        \
    {p "_cutoff", P " CUTOFF", "Hz", 20.f, 20000.f, 2000.f, PRISMO_PARAM_LOG},                  \
    {p "_reso", P " RESO", "", 0.f, 1.f, 0.2f, 0},                                          \
    {p "_drive", P " DRIVE", "", 0.f, 1.f, 0.f, 0},                                         \
    {p "_key", P " KEY", "", 0.f, 1.f, 0.f, 0},                                             \
    {p "_mix", P " MIX", "", 0.f, 1.f, 1.f, 0},                                             \
    {p "_var", P " VAR", "", 0.f, 1.f, 0.5f, 0},                                            \
    {p "_spread", P " SPREAD", "", 0.f, 1.f, 0.f, 0}
#define ENV_PARAMS(p, P, a, d, s, r)                                                       \
    {p "_attack", P " ATTACK", "ms", 0.5f, 10000.f, a, PRISMO_PARAM_LOG},                      \
    {p "_decay", P " DECAY", "ms", 5.f, 20000.f, d, PRISMO_PARAM_LOG},                         \
    {p "_sustain", P " SUSTAIN", "", 0.f, 1.f, s, 0},                                      \
    {p "_release", P " RELEASE", "ms", 5.f, 20000.f, r, PRISMO_PARAM_LOG},                     \
    {p "_hold", P " HOLD", "ms", 0.f, 5000.f, 0.f, 0},                                     \
    {p "_curve_a", P " ATTACK CURVE", "", -1.f, 1.f, 0.f, 0},                              \
    {p "_curve_d", P " DECAY CURVE", "", -1.f, 1.f, 0.f, 0},                               \
    {p "_curve_r", P " RELEASE CURVE", "", -1.f, 1.f, 0.f, 0}
#define LFO_SHAPES "SINE|TRIANGLE|SAW UP|SAW DOWN|SQUARE|RANDOM|SMOOTH|DRAWN|LORENZ|ROSSLER"
enum { LS_SINE, LS_TRI, LS_UP, LS_DOWN, LS_SQUARE, LS_RANDOM, LS_SMOOTH, LS_DRAWN, LS_LORENZ, LS_ROSSLER };
#define LFO_PARAMS(p, P, rate)                                                             \
    {p "_rate", P " RATE", "Hz", 0.02f, 40.f, rate, PRISMO_PARAM_LOG},                         \
    {p "_sync", P " SYNC", DIVISIONS, 0.f, 15.f, 0.f, PRISMO_PARAM_STEPPED},                \
    {p "_shape", P " SHAPE", LFO_SHAPES, 0.f, 9.f, 0.f, PRISMO_PARAM_STEPPED},                 \
    {p "_mode", P " MODE", "FREE|NOTE|ONCE", 0.f, 2.f, 1.f, PRISMO_PARAM_STEPPED},             \
    {p "_phase", P " PHASE", "", 0.f, 1.f, 0.f, 0},                                        \
    {p "_rise", P " RISE", "ms", 0.f, 10000.f, 0.f, 0},                                    \
    {p "_smooth", P " SMOOTH", "", 0.f, 1.f, 0.f, 0}
#define SOURCES                                                                                                     \
    "OFF|ENV 1|ENV 2|ENV 3|LFO 1|LFO 2|LFO 3|LFO 4|VELOCITY|KEY|MACRO 1|MACRO 2|MACRO 3|MACRO 4|NOTE RANDOM|ENV 4|" \
    "LFO 5|LFO 6|LFO 7|LFO 8|LFO 9|LFO 10|MACRO 5|MACRO 6|MACRO 7|MACRO 8|PRESSURE|PITCH BEND|NOTE RANDOM 2|SLIDE|" \
    "RISE|FALL|MOD WHEEL|ALTERNATE|ONE|OSC A|OSC B|OSC C|SUB|NOISE|FILTER 1|FILTER 2"
enum { S_OFF, S_ENV1, S_ENV2, S_ENV3, S_LFO1, S_LFO2, S_LFO3, S_LFO4, S_VEL, S_KEY, S_MACRO1, S_MACRO2, S_MACRO3,
       S_MACRO4, S_RANDOM, S_ENV4, S_LFO5, S_LFO6, S_LFO7, S_LFO8, S_LFO9, S_LFO10, S_MACRO5, S_MACRO6, S_MACRO7,
       S_MACRO8, S_PRESSURE, S_BEND, S_RANDOM2, S_SLIDE, S_RISE, S_FALL, S_WHEEL, S_ALT, S_ONE,
       S_AUDIO, /* what the voice itself is playing: A, B, C, SUB, NOISE, FILTER 1, FILTER 2 */
       S_COUNT = S_AUDIO + 7 }; /* 64 at most: a mask */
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
    "FX 1 WET LO|FX 2 WET LO|FX 3 WET LO|FX 4 WET LO|FX 5 WET LO|FX 6 WET LO|FX 7 WET LO|FX 8 WET LO|FX 9 WET LO|FX 10 WET LO|FX 11 WET LO|FX 12 WET LO|FX 1 WET HI|FX 2 WET HI|FX 3 WET HI|FX 4 WET HI|FX 5 WET HI|FX 6 WET HI|FX 7 WET HI|FX 8 WET HI|FX 9 WET HI|FX 10 WET HI|FX 11 WET HI|FX 12 WET HI|"  \
    "A MORPH|B MORPH|C MORPH"
/* destinations keep their numbers (presets store them): ones added later go on the end */
enum { D_OFF, D_SUB = 15, D_NOISE = 16, D_F1_CUT = 17, D_F2_CUT = 21, D_AMP = 29, D_PAN = 30, D_PITCH = 31,
       D_F1_VAR = 42, D_ENV = 50, D_FX_MIX = 65, D_FX_A = 73, D_FX_B = 81, D_FX9_MIX = 89, D_FX9_A = 93,
       D_FX9_B = 97, D_BUS = 101, D_AMPENV = 103, D_FX_C = 107 /* C-F, 12 slots each */, D_F_LEVEL = 155,
       D_NZ_COLOR = 157, D_NZ_PAN = 158, D_SUB_PAN = 159, D_SUB_PITCH = 160, D_WIDTH0 = 161, D_SCAN0 = 164,
       D_LFO_SMOOTH0 = 167, D_LFO_PHASE0 = 177, D_FX_OUT = 187, D_FX_LO = 199, D_FX_HI = 211,
       D_AMP_CURVE = 223, D_ENV_CURVE = 226, D_OPHASE0 = 235, D_BALANCE0 = 238, D_FX_WLO = 243, D_FX_WHI = 255, D_MORPH0 = 267,
       D_COUNT = 270 };
static inline int d_fx_mix(int s) { return s < 8 ? D_FX_MIX + s : D_FX9_MIX + s - 8; }
static inline int d_fx_a(int s) { return s < 8 ? D_FX_A + s : D_FX9_A + s - 8; }
static inline int d_fx_b(int s) { return s < 8 ? D_FX_B + s : D_FX9_B + s - 8; }
static inline int d_fx_knob(int s, int k) { return k == 0 ? d_fx_a(s) : k == 1 ? d_fx_b(s) : D_FX_C + 12 * (k - 2) + s; }
static const int D_LEVEL[NOSC] = {1, 8, 32}, D_OPITCH[NOSC] = {2, 9, 33}, D_FINE[NOSC] = {3, 10, 34},
                 D_POS[NOSC] = {4, 11, 35}, D_WARP[NOSC] = {5, 12, 36}, D_DETUNE[NOSC] = {6, 13, 37},
                 D_OPAN[NOSC] = {7, 14, 38}, D_WARP2[NOSC] = {39, 40, 41}, D_START[NOSC] = {62, 63, 64};
static inline int d_lfo(int l) { return l < 4 ? 25 + l : 44 + (l - 4); }
#define MOD_PARAMS(n)                                                                         \
    {"mod" #n "_source", "MOD " #n " SOURCE", SOURCES, 0.f, S_COUNT - 1.f, 0.f, PRISMO_PARAM_STEPPED}, \
    {"mod" #n "_dest", "MOD " #n " DEST", DESTS, 0.f, D_COUNT - 1.f, 0.f, PRISMO_PARAM_STEPPED},       \
    {"mod" #n "_amount", "MOD " #n " AMOUNT", "", -1.f, 1.f, 0.f, 0},                             \
    {"mod" #n "_aux", "MOD " #n " AUX", SOURCES, 0.f, S_COUNT - 1.f, 0.f, PRISMO_PARAM_STEPPED},       \
    {"mod" #n "_curve", "MOD " #n " CURVE", "", -2.f, 2.f, 0.f, 0},                              \
    {"mod" #n "_bipolar", "MOD " #n " BIPOLAR", "OFF|ON|UNI", 0.f, 2.f, 0.f, PRISMO_PARAM_STEPPED}
#define FX_PARAMS(n)                                                                          \
    {"fx" #n "_type", "FX " #n " TYPE", FX_NAMES, 0.f, FX_TYPES - 1.f, 0.f, PRISMO_PARAM_STEPPED},    \
    {"fx" #n "_mix", "FX " #n " MIX", "", 0.f, 1.f, 0.3f, 0},                                     \
    {"fx" #n "_a", "FX " #n " A", "", 0.f, 1.f, 0.5f, 0},                                         \
    {"fx" #n "_b", "FX " #n " B", "", 0.f, 1.f, 0.5f, 0},                                         \
    {"fx" #n "_c", "FX " #n " C", "", 0.f, 1.f, 0.5f, 0},                                         \
    {"fx" #n "_d", "FX " #n " D", "", 0.f, 1.f, 0.5f, 0},                                         \
    {"fx" #n "_e", "FX " #n " E", "", 0.f, 1.f, 0.5f, 0},                                         \
    {"fx" #n "_f", "FX " #n " F", "", 0.f, 1.f, 0.5f, 0},                                         \
    {"fx" #n "_g", "FX " #n " G", "", 0.f, 1.f, 0.f, 0},                                          \
    {"fx" #n "_h", "FX " #n " H", "", 0.f, 1.f, 0.f, 0},                                          \
    {"fx" #n "_place", "FX " #n " PLACE", PLACES, 0.f, 7.f, 0.f, PRISMO_PARAM_STEPPED},              \
    {"fx" #n "_out", "FX " #n " LEVEL", "dB", -24.f, 24.f, 0.f, 0},                                \
    {"fx" #n "_lo", "FX " #n " LO CUT", "Hz", 20.f, 20000.f, 20.f, PRISMO_PARAM_LOG},                  \
    {"fx" #n "_hi", "FX " #n " HI CUT", "Hz", 20.f, 20000.f, 20000.f, PRISMO_PARAM_LOG},                \
    {"fx" #n "_wlo", "FX " #n " WET LO CUT", "Hz", 20.f, 20000.f, 20.f, PRISMO_PARAM_LOG},             \
    {"fx" #n "_whi", "FX " #n " WET HI CUT", "Hz", 20.f, 20000.f, 20000.f, PRISMO_PARAM_LOG}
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
enum { LT_FAST, LT_MORPH = LT_FAST + NLFO, LT_N = LT_MORPH + NOSC }; /* each LFO's FAST, each oscillator's MORPH */
enum { AE_HOLD, AE_CA, AE_CD, AE_CR, AE_RISE, AE_RSYNC, AE_FALL, AE_N };
enum { P_A = 0, P_SUB = NOSC * OSC_N, P_NOISE = P_SUB + 6, P_F1 = P_NOISE + 8,
       P_F2 = P_F1 + FL_N, P_ROUTE = P_F2 + FL_N, P_ENV = P_ROUTE + 1,
       P_LFO = P_ENV + NENV * EP_N, P_MACRO = P_LFO + NLFO * LP_N, P_MOD = P_MACRO + NMAC,
       P_FX = P_MOD + NMOD * MP_N, P_BUS = P_FX + FX_SLOTS * FP_N, P_AMPENV = P_BUS + BS_N,
       P_LATE = P_AMPENV + AE_N, P_LEVEL = P_LATE + LT_N,
       P_COUNT = P_LEVEL + POLY_COUNT };
enum { SB_LEVEL, SB_OCTAVE, SB_SHAPE, SB_ROUTE, SB_BALANCE, SB_FOLLOW };
enum { NZ_LEVEL, NZ_COLOR, NZ_TYPE, NZ_PITCH, NZ_ROUTE, NZ_PHASE, NZ_RANDOM, NZ_BALANCE };

#endif
