/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* dsp.h -- the few helpers the sampler needs: clamps, decibels, interpolation and a
 * zero-delay-feedback state-variable filter. */
#ifndef PRISMO_SAMPLER_DSP_H
#define PRISMO_SAMPLER_DSP_H

#include <math.h>

#ifndef M_PI
#define M_PI 3.14159265358979323846
#endif

static inline float clampf(float v, float lo, float hi) { return v < lo ? lo : (v > hi ? hi : v); }
static inline int clampi(int v, int lo, int hi) { return v < lo ? lo : (v > hi ? hi : v); }
static inline float db_to_gain(float db) { return db <= -96.f ? 0.f : powf(10.f, db * 0.05f); }

/* 4-point, 3rd-order Hermite through x0..x1 at t (0..1), with neighbours xm1 and x2 */
static inline float hermite(float xm1, float x0, float x1, float x2, float t) {
    float c1 = 0.5f * (x1 - xm1);
    float c2 = xm1 - 2.5f * x0 + 2.f * x1 - 0.5f * x2;
    float c3 = 0.5f * (x2 - xm1) + 1.5f * (x0 - x1);
    return ((c3 * t + c2) * t + c1) * t + x0;
}

/* Trapezoidal state-variable filter (Zavalishin / Simper). g = tan(pi fc / fs), k = 1/Q. */
typedef struct svf_coef { float a1, a2, a3, k; } svf_coef;
static inline svf_coef svf_make(float hz, float rate, float res) {
    svf_coef c;
    float f = clampf(hz, 10.f, rate * 0.49f);
    float g = tanf((float)M_PI * f / rate);
    c.k = 2.f - 1.96f * clampf(res, 0.f, 1.f);
    c.a1 = 1.f / (1.f + g * (g + c.k));
    c.a2 = g * c.a1;
    c.a3 = g * c.a2;
    return c;
}
/* one step; returns low, writes band and high */
static inline float svf_run(const svf_coef *c, float *ic1, float *ic2, float x, float *band, float *high) {
    float v3 = x - *ic2;
    float v1 = c->a1 * *ic1 + c->a2 * v3;
    float v2 = *ic2 + c->a2 * *ic1 + c->a3 * v3;
    *ic1 = 2.f * v1 - *ic1;
    *ic2 = 2.f * v2 - *ic2;
    *band = v1;
    *high = x - c->k * v1 - v2;
    return v2;
}

#endif
