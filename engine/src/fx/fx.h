/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* fx/fx.h -- the effects rack: twelve slots after the voices, in order,
 * each any of fifteen effects with a MIX and up to eight knobs (A-H, 0..1),
 * whose meaning depends on the effect:
 *
 *   REVERB     A size, B decay (0.3-20 s), C damping, D pre-delay (0-250 ms), E width, F low cut
 *   DELAY      A time L (1-2000 ms), B time R, C feedback, D tone, E mode (stereo / ping-pong /
 *              mono), F tempo sync (off, then the note values: R follows L as B sets)
 *   CHORUS     A rate, B depth, C delay, D feedback, E tone, F width
 *   FLANGER    A rate, B depth, C feedback (-..+), D delay, E stereo phase
 *   PHASER     A rate, B depth, C feedback, D centre, E stages (2-12), F stereo phase
 *   COMP       A threshold (0 to -60 dB), B ratio (1-20; all the way: a limiter), C attack,
 *              D release, E makeup (0-30 dB), F knee
 *   MULTIBAND  three bands (below 120 Hz, to 2.5 kHz, above) squeezed down from above
 *              and lifted from below (the "OTT" sound): A depth (0 nothing, 0.75 4:1, 1 a
 *              limiter), B threshold (0 to -48 dB), C low, D mid, E high (each band's
 *              level after, +-24 dB), F upward
 *   EQ         two bands: A/B/C freq, gain (-24..24 dB), Q of the first, D/E/F of the
 *              second; a Q at 0 makes the first a low shelf and the second a high shelf
 *   DISTORTION A drive (0-36 dB), B mode (tube, soft, hard, diode, fold, sine fold,
 *              asym, crush, bits), C low cut before, D tone after, E bias, F output, G a
 *              resonant 12 dB low-pass (0 off, else 20 Hz-20 kHz), H before (under 0.5) or after
 *   FILTER     A type (low, band, high, notch), B cutoff, C reso, D drive
 *   DIMENSION  the middle kept, two short delays' swing added to one side and taken from the
 *              other: A size, B rate, C depth, E width
 *   FREQ SHIFT A shift (+-2 kHz about the middle), B feedback, C stereo (R shifts the other way)
 *   UTILITY    A gain (+-24 dB), B width (0-2), C pan, D low end mono (off-500 Hz), E flip
 *   CONVOLVE   an impulse response (load_sample [7194, slot, channels, rate, samples...]):
 *              A length, C low cut, D high cut, E width; with none loaded it is REVERB
 *   HALL       A size, B decay (0.3-20 s), C damping, D pre-delay (0-250 ms), E width, F low
 *              damping, G bloom (0-0.7 s): a diffuse, drifting hall (see pe_fx_hall)
 *
 * WET LO CUT and WET HI CUT band the wet alone (24 dB an octave each).
 *
 * MIX: for the time effects (REVERB to FREQ SHIFT, CONVOLVE) the dry sound stays whole up to half
 * way and the wet comes up to full by then; for the others it's a crossfade.
 *
 * Each slot owns its memory from the start (a few seconds of audio), so
 * changing an effect allocates nothing on the audio thread; a slot clears
 * when its effect changes. */
#ifndef PRISMO_FX_H
#define PRISMO_FX_H

#include <math.h>
#include <stdatomic.h>
#include <stdlib.h>
#include <string.h>

#include "engine_protocol.h"
#include "pocketry.h"
#include "pk_dsp.h"

/* what the views read while the audio thread writes it: whole floats, no ordering wanted */
#define SHOW(x, v) atomic_store_explicit(&(x), (v), memory_order_relaxed)
#define SEEN(x) atomic_load_explicit(&(x), memory_order_relaxed)

#define FX_SLOTS 12
_Static_assert(FX_SLOTS == PRISMO_FX_SLOTS, "engine_protocol.h names the rack's size");
#define FX_KNOBS 8
#define FX_NAMES "OFF|REVERB|DELAY|CHORUS|FLANGER|PHASER|COMP|MULTIBAND|EQ|DISTORTION|FILTER|DIMENSION|FREQ SHIFT|UTILITY|CONVOLVE|HALL"
enum { FX_OFF, FX_REVERB, FX_DELAY, FX_CHORUS, FX_FLANGER, FX_PHASER, FX_COMP, FX_MULTIBAND, FX_EQ, FX_DIST,
       FX_FILTER, FX_DIMENSION, FX_SHIFT, FX_UTILITY, FX_CONVOLVE, FX_HALL, FX_TYPES };
#define FX_RV_LINES 8
#define CV_B 256 /* convolution block: also its latency */
#define CV_N (2 * CV_B)
/* A long impulse is taken in two stages: its first 2 x CV_T samples in the small blocks, at once;
 * the rest in blocks of CV_T, each worked out a sixteenth at a time over the CV_T samples before
 * it is due (the tail lies 2 x CV_T back, so there is that long to do it). Twelve seconds then
 * cost a sixth of what four did in small blocks alone (measured: 0.21 s against 1.25 s for six
 * seconds of sound). */
#define CV_T 4096
#define CV_TN (2 * CV_T)
#define CV_TH (CV_T + 1)             /* the half of a real signal's spectrum that is kept */
#define CV_STEPS (CV_T / CV_B)

#define FX_CV_WORK (2 * CV_TN + 4 * CV_TH + 2 * CV_T + 2 * CV_TN)
typedef struct { float b0, b1, b2, a1, a2, z1[2], z2[2]; } fx_bq;
typedef struct {
    int parts, ch;         /* partitions of CV_B; IR channels */
    float *h;              /* ch x parts x (re, im) CV_N */
    float *fdl;            /* 2 x parts x (re, im) CV_N: the input's spectra, newest first */
    int head;              /* where the newest is */
    float in[2][CV_N];     /* the last two input blocks */
    float out[2][CV_B];    /* the block being played */
    int fill;
    float re[CV_N], im[CV_N], accr[CV_N], acci[CV_N];
    int tparts, tuse;      /* the tail: partitions of CV_T past the first 2 x CV_T samples, and how many this job takes */
    float *th;             /* ch x tparts x (re, im) CV_TH */
    float *tfdl;           /* 2 x tparts x (re, im) CV_TH: the input's long spectra, newest first */
    float *twork;          /* tin 2 x CV_TN, tacc 2 x (re, im) CV_TH, tout 2 x CV_T, scratch (re, im) CV_TN */
    int thead, tstep, tjob; /* newest long spectrum; small blocks into this long one; a job under way */
} fx_conv;
typedef struct {
    int type;              /* what the memory holds: a different one starts clean */
    float *mem;
    int memn, w;
    float sr;
    float ph[4];
    float st[80];          /* small states: one-poles, allpasses, followers */
    float dsm[2];          /* smoothed delay times, samples */
    pk_svf svf[12];
    pk_svf mbap[2];        /* MULTIBAND: the top band's phase turn at the low join */
    pk_svf wcut[2][4];     /* WET LO and HI CUT, two stages each, per channel */
    fx_bq bq[4];
    fx_conv *cv;           /* CONVOLVE's impulse response, from load_sample */
    _Atomic float pk;      /* the loudest wet sample of the last call (read by the views) */
} pfx;

/* the same read through a four-point Hermite curve: no dulling of the highs on every pass */
static inline float fx_cubic_read(const float *buf, int n, int w, float d) {
    float r = (float)w - d;
    while (r < 0.f) r += (float)n;
    int i1 = (int)r;
    float t = r - (float)i1;
    int i0 = i1 - 1, i2 = i1 + 1, i3 = i1 + 2;
    if (i0 < 0) i0 += n;
    if (i1 >= n) i1 -= n;
    if (i2 >= n) i2 -= n;
    if (i3 >= n) i3 -= n;
    if (i2 >= n) i2 -= n;
    float y0 = buf[i0], y1 = buf[i1], y2 = buf[i2], y3 = buf[i3];
    float c1 = 0.5f * (y2 - y0), c2 = y0 - 2.5f * y1 + 2.f * y2 - 0.5f * y3, c3 = 0.5f * (y3 - y0) + 1.5f * (y1 - y2);
    return ((c3 * t + c2) * t + c1) * t + y1;
}
static inline float fx_lerp_read(const float *buf, int n, int w, float d) { /* d samples behind w */
    float r = (float)w - d;
    while (r < 0.f) r += (float)n;
    int i0 = (int)r;
    float fr = r - (float)i0;
    int i1 = i0 + 1;
    if (i1 >= n) i1 -= n;
    if (i0 >= n) i0 -= n;
    return buf[i0] + (buf[i1] - buf[i0]) * fr;
}
static inline float fx_db(float db) { return powf(10.f, db / 20.f); }
static inline float fx_onepole_a(float hz, float sr) { return 1.f - expf(-6.2831853f * hz / sr); }
static inline float fx_log(float x, float lo, float hi) { return lo * powf(hi / lo, x < 0.f ? 0.f : (x > 1.f ? 1.f : x)); }
static inline float fx_bq_run(fx_bq *b, int ch, float x) { /* transposed direct form II */
    float y = b->b0 * x + b->z1[ch];
    b->z1[ch] = b->b1 * x - b->a1 * y + b->z2[ch];
    b->z2[ch] = b->b2 * x - b->a2 * y;
    return y;
}
/* ---- the effects, each on n stereo frames in place (wet), with knobs k[0..5] ---------------- */
#define RV_BLOOM 12
static const float RV_BLOOM_AT[RV_BLOOM] = {0.06f, 0.13f, 0.21f, 0.29f, 0.36f, 0.45f, 0.53f, 0.61f, 0.70f, 0.77f, 0.86f, 0.95f};

/* fx/fx.c */
void pe_fx_bq_set(fx_bq *b, int kind, float hz, float q, float db, float sr);
void pe_fx_clear(pfx *f);
int pe_fx_init(pfx *f, float sr);
void pe_fx_conv_free(fx_conv *c);
void pe_fx_free(pfx *f);
void pe_fx_run(pfx *f, int type, float *io, float *wet, int n, const float *k, float mix, float bpm,
               float wlo, float whi);
/* fx/chorus.c */
void pe_fx_mod_delay(pfx *f, float *x, int n, int voices, float base_ms, float depth_ms, float hz,
                     float fb, float tone_hz, float width, float stereo_phase);
/* fx/compressor.c */
void pe_fx_comp(pfx *f, float *x, int n, const float *k);
/* fx/convolve.c */
fx_conv *pe_fx_conv_make(const float *ir, int frames, int ch, float rate, float sr, float max_s);
void pe_fx_convolve(pfx *f, float *x, int n, const float *k);
/* fx/delay.c */
void pe_fx_delay(pfx *f, float *x, int n, const float *k, float bpm, float wlo, float whi);
/* fx/dimension.c */
void pe_fx_dimension(pfx *f, float *x, int n, const float *k);
/* fx/distortion.c */
void pe_fx_dist(pfx *f, float *x, int n, const float *k);
/* fx/eq.c */
void pe_fx_eq(pfx *f, float *x, int n, const float *k);
/* fx/filter.c */
void pe_fx_filter(pfx *f, float *x, int n, const float *k);
/* fx/freq_shift.c */
void pe_fx_shift(pfx *f, float *x, int n, const float *k);
/* fx/hall.c */
void pe_fx_hall(pfx *f, float *x, int n, const float *k);
/* fx/multiband.c */
void pe_fx_multiband(pfx *f, float *x, int n, const float *k, float wlo, float whi);
/* fx/phaser.c */
void pe_fx_phaser(pfx *f, float *x, int n, const float *k);
/* fx/reverb.c */
void pe_fx_reverb(pfx *f, float *x, int n, const float *k);
/* fx/utility.c */
void pe_fx_utility(pfx *f, float *x, int n, const float *k);

#endif
