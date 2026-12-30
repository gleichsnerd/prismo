/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* modulation.h -- envelopes, LFOs and the matrix's routes. Part of internal.h. */
#ifndef PRISMO_MODULATION_H
#define PRISMO_MODULATION_H

static inline int unipolar(int s) {
    return (s >= S_ENV1 && s <= S_ENV3) || s == S_ENV4 || s == S_VEL || (s >= S_MACRO1 && s <= S_MACRO4) ||
           (s >= S_MACRO5 && s <= S_MACRO8) || s == S_PRESSURE || s == S_SLIDE || s == S_RISE || s == S_FALL ||
           s == S_WHEEL || s == S_ALT || s == S_ONE;
}
static inline int lfo_src(int l) { return l < 4 ? S_LFO1 + l : S_LFO5 + (l - 4); }
static inline int lfo_fast(const engine *m, int l) { /* FAST, and not in time with the song */
    return m->p[P_LATE + LT_FAST + l] >= 0.5f && m->p[P_LFO + LP_N * l + LP_SYNC] < 0.5f;
}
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
           (d >= D_FX_WLO && d < D_MORPH0);
}

/* modulation.c */
float pe_env_step(env *e, int gate, const float *q, float sr, int n);
float pe_lfo_hz(engine *m, int l, float mod);
float pe_lfo_free(engine *m, int l, float cycles);
float pe_lfo_value(const engine *m, int l, float ph, float held, float prev, const float *x);
void pe_lfo_advance(engine *m, uint32_t *rng, int l, float *ph, float *held, float *prev, float *x,
                    float cycles, int once);
int pe_draw_lfo(engine *m, int lfo, const float *points, int n);

#endif
