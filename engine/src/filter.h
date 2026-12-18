/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* filter.h -- the voice filters (F1, F2): set up once a block, run a sample at a time. */
#ifndef PRISMO_FILTER_H
#define PRISMO_FILTER_H

#include "internal.h"

/* ---- filters -------------------------------------------------------------------------------- */
typedef struct {
    int type;
    float g[2], k, drive, mix, gain, ig, var, a1[2]; /* per channel: g (svf), a1 (one-poles); ig 1/sqrt(gain) */
    float inc[2];     /* RING: the carrier, cycles a sample */
    int delay[2];
    float fb, damp;
    float fg[3], fk;  /* FORMANT: three bands */
} filt_now;

/* filter.c */
void pe_filt_setup(engine *m, int which, float note, const float *mod, filt_now *f);

static inline float filt_run(const filt_now *f, pvoice *v, int which, int ch, float x) {
    if (!f->type) return x;
    float in = f->drive > 0.f && f->type != FT_LADDER ? dsp_soft(x * f->gain) * f->ig : x;
    float y, band, high;
    dsp_svf *s = v->sv[which][ch];
    float *st = v->st[which][ch];
    switch (f->type) {
    case FT_COMB:
    case FT_COMBN: {
        float *buf = v->comb[which] + ch * COMB_MAX;
        int r = v->comb_at[which] - f->delay[ch];
        if (r < 0) r += COMB_MAX;
        st[0] += (buf[r] - st[0]) * f->damp; /* damping in the loop: VAR */
        y = in + f->fb * st[0];
        buf[v->comb_at[which]] = dsp_soft(y);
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
    case FT_LP18: y = dsp_svf_run(s, in, f->g[ch], f->k, NULL, NULL); y = st[0] += (y - st[0]) * f->a1[ch]; break;
    case FT_BAND24: dsp_svf_run(s, in, f->g[ch], f->k, &band, NULL); dsp_svf_run(s + 1, band, f->g[ch], f->k, &y, NULL); break;
    case FT_PEAK: {
        dsp_svf_run(s, in, f->g[ch], f->k, &band, NULL);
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
            dsp_svf_run(s + b, in, f->fg[b], f->fk, &band, NULL);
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
        float u = dsp_soft((in * f->gain - k4 * st[3]) / (1.f + 0.6f * f->drive)) * (1.f + f->var * k4 * 0.5f);
        for (int i = 0; i < 4; i++) {
            st[i] += (u - st[i]) * a;
            u = dsp_soft(st[i]);
        }
        y = st[3] * (1.f + k4 * 0.25f) * f->ig;
        break;
    }
    default: {
        float low = dsp_svf_run(s, in, f->g[ch], f->k, &band, &high);
        switch (f->type) {
        case FT_LP12: y = low; break;
        case FT_LP24: y = dsp_svf_run(s + 1, low, f->g[ch], f->k, NULL, NULL); break;
        case FT_HP12: y = high; break;
        case FT_HP24: {
            float b2, h2;
            dsp_svf_run(s + 1, high, f->g[ch], f->k, &b2, &h2);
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

#endif
