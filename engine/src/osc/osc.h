/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* osc/osc.h -- an oscillator as a voice plays it: worked out once a block (osc_now), then
 * rendered. */
#ifndef PRISMO_OSC_H
#define PRISMO_OSC_H

#include "internal.h"

/* ---- oscillators -------------------------------------------------------------------------------- */
typedef struct { /* one oscillator, worked out for a voice's next CR samples */
    int kind, n;              /* kind: 0 off, 1 table, 2 sample */
    float amp, l_amp[UNI], r_amp[UNI];
    double inc[UNI];
    const float *ta, *tb;
    const float *mixed;       /* both at once, when that's been worked out (pmixed) */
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

#include "osc/warp.h"
#include "osc/read.h"

/* osc/setup.c */
int pe_pick_zone(const psample *s, int note, float vel);
void pe_osc_setup(engine *m, pvoice *v, int w, float note, const float *mod, int n, osc_now *o);
/* osc/granular.c */
void pe_grain_block(engine *m, pvoice *v, int w, const osc_now *o, int n, float *L, float *R, float *mono);
/* osc/render.c */
void pe_osc_block(engine *m, pvoice *v, int w, const osc_now *o, int n, const float *src, float *L,
                  float *R, float *mono);
/* osc/spectral.c */
float *pe_spectral_table(const float *x, int len, float rate, float root, int *count);

#endif
