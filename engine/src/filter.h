/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* filter.h -- the voice filters (F1, F2): set up once a block, run a sample at a time. */
#ifndef PRISMO_FILTER_H
#define PRISMO_FILTER_H

#include "internal.h"
#include "dsp/simd.h"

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

#if PE_SIMD
/* A block at a time, for the filters most sounds use: off, 12 and 24 dB low, high and band passes, and
 * notch, with or without drive. The same arithmetic as filt_run, left and right side by side. */
static inline int pe_filt_plain(const filt_now *f) {
    return !f->type || f->type == FT_LP12 || f->type == FT_LP24 || f->type == FT_HP12 || f->type == FT_HP24 || f->type == FT_BAND ||
           f->type == FT_NOTCH || f->type == FT_FORMANT;
}
static inline void pe_feed(float *to, const float *l, const float *r, float gl, float gr, int n) {
    for (int i = 0; i < n; i++) to[2 * i] += l[i] * gl, to[2 * i + 1] += r[i] * gr;
}
/* x: n frames, left and right in turn, in place; `out`: a gain on what comes out */
static inline void pe_filt_block(const filt_now *f, pvoice *v, int which, float *x, float out, int n) {
    if (!f->type) {
        if (out != 1.f)
            for (int i = 0; i < 2 * n; i++) x[i] *= out;
        return;
    }
    dsp_svf *l = v->sv[which][0], *r = v->sv[which][1];
    if (f->type == FT_FORMANT) { /* three bands: lanes one and two are the first two, left; three and four, right */
        const v4f one = v4f_splat(1.f), k = v4f_splat(f->fk), two = v4f_splat(2.f), tiny = v4f_splat(1e-18f);
        const v4f g = {f->fg[0], f->fg[1], f->fg[0], f->fg[1]}, h = {f->fg[2], f->fg[2], 0.f, 0.f};
        const v4f a1 = one / (one + g * (g + k)), a2 = g * a1, a3 = g * a2, b1 = one / (one + h * (h + k)), b2 = h * b1, b3 = h * b2;
        v4f p1 = {l[0].ic1, l[1].ic1, r[0].ic1, r[1].ic1}, p2 = {l[0].ic2, l[1].ic2, r[0].ic2, r[1].ic2};
        v4f q1 = {l[2].ic1, r[2].ic1, 0.f, 0.f}, q2 = {l[2].ic2, r[2].ic2, 0.f, 0.f};
        const int drive = f->drive > 0.f;
        for (int i = 0; i < n; i++) {
            const float wl = x[2 * i], wr = x[2 * i + 1];
            const float il = drive ? dsp_soft(wl * f->gain) * f->ig : wl, ir = drive ? dsp_soft(wr * f->gain) * f->ig : wr;
            v4f v3 = (v4f){il, il, ir, ir} - p2;
            const v4f u1 = a1 * p1 + a2 * v3, u2 = p2 + a2 * p1 + a3 * v3;
            p1 = two * u1 - p1 + tiny, p2 = two * u2 - p2 + tiny;
            v3 = (v4f){il, ir, 0.f, 0.f} - q2;
            const v4f w1 = b1 * q1 + b2 * v3, w2 = q2 + b2 * q1 + b3 * v3;
            q1 = two * w1 - q1 + tiny, q2 = two * w2 - q2 + tiny;
            const float yl = (u1[0] + u1[1] * 0.7f + w1[0] * 0.4f) * 1.5f, yr = (u1[2] + u1[3] * 0.7f + w1[1] * 0.4f) * 1.5f;
            x[2 * i] = (wl + (yl - wl) * f->mix) * out, x[2 * i + 1] = (wr + (yr - wr) * f->mix) * out;
        }
        l[0].ic1 = p1[0], l[1].ic1 = p1[1], r[0].ic1 = p1[2], r[1].ic1 = p1[3];
        l[0].ic2 = p2[0], l[1].ic2 = p2[1], r[0].ic2 = p2[2], r[1].ic2 = p2[3];
        l[2].ic1 = q1[0], r[2].ic1 = q1[1], l[2].ic2 = q2[0], r[2].ic2 = q2[1];
        return;
    }
    const int type = f->type, twice = type == FT_LP24 || type == FT_HP24, drive = f->drive > 0.f;
    const v4f one = v4f_splat(1.f), k = v4f_splat(f->k), g = {f->g[0], f->g[1], 0.f, 0.f};
    const v4f a1 = one / (one + g * (g + k)), a2 = g * a1, a3 = g * a2, two = v4f_splat(2.f), tiny = v4f_splat(1e-18f);
    const v4f mix = v4f_splat(f->mix * out), dry = v4f_splat((1.f - f->mix) * out);
    v4f p1 = {l[0].ic1, r[0].ic1, 0.f, 0.f}, p2 = {l[0].ic2, r[0].ic2, 0.f, 0.f};
    v4f q1 = {l[1].ic1, r[1].ic1, 0.f, 0.f}, q2 = {l[1].ic2, r[1].ic2, 0.f, 0.f};
    for (int i = 0; i < n; i++) {
        const v4f was = {x[2 * i], x[2 * i + 1], 0.f, 0.f};
        v4f in = was, y;
        if (drive) in = (v4f){dsp_soft(was[0] * f->gain) * f->ig, dsp_soft(was[1] * f->gain) * f->ig, 0.f, 0.f};
        v4f v3 = in - p2, v1 = a1 * p1 + a2 * v3, v2 = p2 + a2 * p1 + a3 * v3;
        p1 = two * v1 - p1 + tiny, p2 = two * v2 - p2 + tiny;
        const v4f high = in - k * v1 - v2;
        y = type == FT_LP12 || type == FT_LP24 ? v2 : type == FT_HP12 || type == FT_HP24 ? high : type == FT_BAND ? v1 : v2 + high;
        if (twice) {
            v3 = y - q2, v1 = a1 * q1 + a2 * v3, v2 = q2 + a2 * q1 + a3 * v3;
            q1 = two * v1 - q1 + tiny, q2 = two * v2 - q2 + tiny;
            y = type == FT_LP24 ? v2 : y - k * v1 - v2;
        }
        y = was * dry + y * mix;
        x[2 * i] = y[0], x[2 * i + 1] = y[1];
    }
    l[0].ic1 = p1[0], r[0].ic1 = p1[1], l[0].ic2 = p2[0], r[0].ic2 = p2[1];
    if (twice) l[1].ic1 = q1[0], r[1].ic1 = q1[1], l[1].ic2 = q2[0], r[1].ic2 = q2[1];
}
#endif

#endif
