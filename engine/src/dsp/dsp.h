/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* dsp/dsp.h -- small helpers used all over the engine: a clamp, a fade that lands on zero,
 * noise, band-limited saw and pulse, a state-variable filter, a soft clipper, note to Hz, and
 * the note values tempo-synced controls step through. */
#ifndef PRISMO_DSP_H
#define PRISMO_DSP_H

#include <math.h>
#include <stdint.h>

#ifndef M_PI
#define M_PI 3.14159265358979323846
#endif
#define TINY 1e-18f /* keeps feedback paths out of slow denormal territory */
/* x * k for a value dying away, landing on zero instead of drifting into denormals (the engine
 * flushes them while it renders, but not every host does: a browser's WebAssembly can't) */
static inline float dsp_fade(float x, float k) {
    x *= k;
    return (x > 1e-15f || x < -1e-15f) ? x : 0.f;
}

static inline float clampf(float v, float lo, float hi) {
    return v < lo ? lo : (v > hi ? hi : v);
}

/* xorshift32 noise, -1..1 */
static inline float dsp_noise(uint32_t *s) {
    uint32_t x = *s;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    *s = x;
    return (float)(int32_t)x * (1.f / 2147483648.f);
}

/* band-limited step correction for a phase t in 0..1 advancing dt per sample */
static inline float dsp_blep(float t, float dt) {
    if (t < dt) {
        t /= dt;
        return t + t - t * t - 1.f;
    }
    if (t > 1.f - dt) {
        t = (t - 1.f) / dt;
        return t * t + t + t + 1.f;
    }
    return 0.f;
}
static inline float dsp_saw(float ph, float dt) { return 2.f * ph - 1.f - dsp_blep(ph, dt); }
static inline float dsp_pulse(float ph, float dt, float width) {
    float b = ph + 1.f - width;
    b -= floorf(b);
    return (ph < width ? 1.f : -1.f) + dsp_blep(ph, dt) - dsp_blep(b, dt);
}

/* a state-variable filter (topology-preserving), 12 dB/octave */
typedef struct dsp_svf {
    float ic1, ic2;
} dsp_svf;
/* g from cutoff, k from resonance 0..1 (1 rings) */
static inline float dsp_svf_g(float hz, float sr) {
    float f = hz / sr;
    if (f > 0.49f) f = 0.49f;
    return tanf(3.14159265f * f);
}
static inline float dsp_svf_k(float res) { return 2.f - 1.98f * (res < 0.f ? 0.f : (res > 1.f ? 1.f : res)); }
/* returns low-pass; *band and *high may be NULL */
static inline float dsp_svf_run(dsp_svf *f, float x, float g, float k, float *band, float *high) {
    float a1 = 1.f / (1.f + g * (g + k)), a2 = g * a1, a3 = g * a2;
    float v3 = x - f->ic2, v1 = a1 * f->ic1 + a2 * v3, v2 = f->ic2 + a2 * f->ic1 + a3 * v3;
    f->ic1 = 2.f * v1 - f->ic1 + 1e-18f;
    f->ic2 = 2.f * v2 - f->ic2 + 1e-18f;
    if (band) *band = v1;
    if (high) *high = x - k * v1 - v2;
    return v2;
}

static inline float dsp_soft(float x) { /* cheap tanh: exact enough for saturation, never past +-1 */
    if (x > 3.f) return 1.f;
    if (x < -3.f) return -1.f;
    float x2 = x * x;
    return x * (27.f + x2) / (27.f + 9.f * x2);
}

static inline float dsp_note_hz(float note) { return 440.f * powf(2.f, (note - 69.f) / 12.f); }

/* Note values for anything that follows the tempo, as a stepped
 * parameter's step names (put DIVISIONS in its unit) and their length
 * in beats. Step 0 is OFF: free, not synced. T = triplet, D = dotted. */
#define DIVISIONS "OFF|1/32|1/16T|1/16|1/8T|1/16D|1/8|1/4T|1/8D|1/4|1/2T|1/4D|1/2|1 BAR|2 BAR|4 BAR"
#define DIVISION_COUNT 16
static const float division_beats[DIVISION_COUNT] = {
    0.f, 0.125f, 1.f / 6.f, 0.25f, 1.f / 3.f, 0.375f, 0.5f, 2.f / 3.f,
    0.75f, 1.f, 4.f / 3.f, 1.5f, 2.f, 4.f, 8.f, 16.f};

#endif
