/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* fx/limiter.c -- a limiter for the end of a mix (prismo_limiter_*): it hears each peak
 * PRISMO_LIMITER_MS before it plays, has the gain down by then, and lets it up again after */
#include "fx/fx.h"

struct prismo_limiter {
    float sr;
    int n, w;      /* frames it looks ahead; the oldest of them, played next */
    float *delay;  /* n stereo frames */
    float *need;   /* the gain each of them needs */
    float least;   /* the smallest of those */
    float env;
    _Atomic float gr;
};

static float lm_coef(float ms, float sr) { return expf(-1.f / (fmaxf(ms, 0.01f) * 0.001f * sr)); }

prismo_limiter *prismo_limiter_new(float sample_rate) {
    if (!(sample_rate > 0.f)) return NULL;
    prismo_limiter *l = (prismo_limiter *)calloc(1, sizeof *l);
    if (!l) return NULL;
    l->sr = sample_rate;
    l->n = (int)(PRISMO_LIMITER_MS * 0.001f * sample_rate);
    if (l->n < 1) l->n = 1;
    l->delay = (float *)malloc(sizeof(float) * 2 * (size_t)l->n);
    l->need = (float *)malloc(sizeof(float) * (size_t)l->n);
    if (!l->delay || !l->need) {
        prismo_limiter_free(l);
        return NULL;
    }
    prismo_limiter_reset(l);
    return l;
}

void prismo_limiter_free(prismo_limiter *l) {
    if (!l) return;
    free(l->delay);
    free(l->need);
    free(l);
}

void prismo_limiter_reset(prismo_limiter *l) {
    memset(l->delay, 0, sizeof(float) * 2 * (size_t)l->n);
    for (int i = 0; i < l->n; i++) l->need[i] = 1.f;
    l->w = 0;
    l->least = l->env = 1.f;
    SHOW(l->gr, 0.f);
}

int prismo_limiter_latency(const prismo_limiter *l) { return l->n; }
float prismo_limiter_reduction(const prismo_limiter *l) { return SEEN(l->gr); }

void prismo_limiter_process(prismo_limiter *l, float *io, int frames, float gain_db, float ceiling_db, float release_ms) {
    /* a control that isn't a number, or is past any use, would stay in the delay line */
    gain_db = isnan(gain_db) ? 0.f : fminf(fmaxf(gain_db, -120.f), 120.f);
    ceiling_db = isnan(ceiling_db) ? 0.f : fminf(fmaxf(ceiling_db, -120.f), 24.f);
    const float gain = fx_db(gain_db), ceil = fx_db(ceiling_db);
    const float down = lm_coef(PRISMO_LIMITER_MS * 0.5f, l->sr), up = lm_coef(release_ms, l->sr);
    float most = 1.f;
    for (int i = 0; i < frames; i++) {
        const float in[2] = {io[2 * i] * gain, io[2 * i + 1] * gain};
        const float peak = fmaxf(fabsf(in[0]), fabsf(in[1])), need = peak > ceil ? ceil / peak : 1.f;
        const float gone = l->need[l->w];
        l->need[l->w] = need;
        if (need <= l->least) l->least = need;
        else if (gone <= l->least) { /* the smallest has played: find the next */
            l->least = 1.f;
            for (int k = 0; k < l->n; k++) l->least = fminf(l->least, l->need[k]);
        }
        const float c = l->least < l->env ? down : up;
        l->env = l->least + (l->env - l->least) * c;
        for (int k = 0; k < 2; k++) {
            float *at = &l->delay[2 * l->w + k];
            io[2 * i + k] = fmaxf(-ceil, fminf(ceil, *at * l->env));
            *at = in[k];
        }
        if (++l->w == l->n) l->w = 0;
        most = fminf(most, l->env);
    }
    SHOW(l->gr, -20.f * log10f(fmaxf(most, 1e-9f)));
}
