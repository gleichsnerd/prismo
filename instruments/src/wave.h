/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* wave.h -- pieces for waveguide instruments: what a real pipe, reed,
 * lip or string does, as delay lines and small filters. Header-only, for
 * the wind engines (shawm, pipes, brass, carnyx) and your own.
 *
 *   pi_wline      a fractional delay line (the bore)
 *   pi_reed       a reed's opening against the pressure across it
 *   pi_lip        lips as a tuned two-pole resonance (brass)
 *   pi_onepole    a one-pole lowpass (the bore's losses)
 *   pi_dcblock    removes the steady push of the breath
 *   pi_drift      a player's unsteadiness: slow random wander plus a
 *                 vibrato that grows in after the attack
 */
#ifndef PI_WAVE_H
#define PI_WAVE_H

#include "dsp.h"

#include <string.h>

#define PI_WLINE 4096 /* longest bore: about 12 Hz at 48 kHz */

typedef struct {
    float b[PI_WLINE];
    int w;
} pi_wline;

static inline void pi_wline_clear(pi_wline *l) { memset(l, 0, sizeof(*l)); }
/* what went in `d` samples ago (fractional, at least 1) */
static inline float pi_wline_out(const pi_wline *l, float d) {
    d = clampf(d, 1.f, (float)PI_WLINE - 3.f);
    float rp = (float)l->w - d;
    if (rp < 0.f) rp += PI_WLINE;
    int i0 = (int)rp;
    float fr = rp - (float)i0;
    return l->b[i0 & (PI_WLINE - 1)] * (1.f - fr) + l->b[(i0 + 1) & (PI_WLINE - 1)] * fr;
}
static inline void pi_wline_in(pi_wline *l, float x) {
    l->b[l->w] = x;
    l->w = (l->w + 1) & (PI_WLINE - 1);
}

/* a reed's reflection: open (1) at rest, shutting as the pressure across it
 * grows. `offset` and `slope` are the reed's stiffness (STK's reed table). */
static inline float pi_reed(float diff, float offset, float slope) {
    return clampf(offset + slope * diff, -1.f, 1.f);
}

typedef struct {
    float y;
} pi_onepole;
static inline float pi_onepole_run(pi_onepole *f, float x, float k) { /* k 0..1: higher is brighter */
    f->y += (x - f->y) * k;
    return f->y + TINY;
}

typedef struct {
    float x1, y1;
} pi_dcblock;
static inline float pi_dcblock_run(pi_dcblock *d, float x) {
    float y = x - d->x1 + 0.995f * d->y1;
    d->x1 = x;
    d->y1 = y + TINY;
    return y;
}

/* lips: a resonance at `hz` the pressure drives (STK Brass's lip filter) */
typedef struct {
    float x1, x2, y1, y2;
} pi_lip;
static inline float pi_lip_run(pi_lip *l, float x, float hz, float r, float sr) {
    float a1 = -2.f * r * cosf(2.f * (float)M_PI * hz / sr), a2 = r * r;
    float g = 0.5f - 0.5f * a2; /* unity-ish gain at the peak */
    float y = g * (x - l->x2) - a1 * l->y1 - a2 * l->y2;
    l->x2 = l->x1;
    l->x1 = x;
    l->y2 = l->y1;
    l->y1 = y + TINY;
    return y;
}

/* a player: slow random wander in pitch and pressure, and a vibrato that
 * grows in over the first half second of a note. Step once per sample. */
typedef struct {
    float wander, target, ph, age;
    int count;
    uint32_t rng;
} pi_drift;
static inline void pi_drift_start(pi_drift *d, uint32_t seed) {
    d->age = 0.f;
    if (!d->rng) d->rng = seed | 1u;
}
/* returns a pitch offset in semitones; `amount` 0..1 scales the wander,
 * `vib` the vibrato depth (semitones) at `rate` Hz */
static inline float pi_drift_step(pi_drift *d, float sr, float amount, float vib, float rate) {
    if (--d->count <= 0) {
        d->target = pi_noise(&d->rng);
        d->count = (int)(sr * (0.18f + 0.2f * (0.5f + 0.5f * pi_noise(&d->rng))));
    }
    d->wander += (d->target - d->wander) * (4.f / sr);
    d->ph += rate / sr;
    d->ph -= floorf(d->ph);
    d->age += 1.f / sr;
    float grow = d->age < 0.25f ? 0.f : fminf(1.f, (d->age - 0.25f) * 2.f);
    return amount * 0.06f * d->wander + vib * grow * sinf(2.f * (float)M_PI * d->ph);
}

#endif
