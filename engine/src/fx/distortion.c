/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* fx/distortion.c -- DISTORTION: nine shapers with filters around them */
#include "fx/fx.h"

static inline float fx_shape(int mode, float v, float bias) {
    v += bias;
    switch (mode) {
    case 0: return dsp_soft(v) - dsp_soft(bias);                            /* tube */
    case 1: return v / (1.f + fabsf(v)) - bias / (1.f + fabsf(bias));    /* soft */
    case 2: return fmaxf(-1.f, fminf(1.f, v)) - fmaxf(-1.f, fminf(1.f, bias)); /* hard */
    case 3: return (v > 0.f ? 1.f - expf(-v) : -0.4f * (1.f - expf(v))); /* diode */
    case 4: {                                                            /* linear fold */
        float t = fmodf(fabsf(v + 1.f), 4.f);
        return (t < 2.f ? t - 1.f : 3.f - t);
    }
    case 5: return sinf(v * 1.5707963f);                                 /* sine fold */
    case 6: return v > 0.f ? dsp_soft(v) : 0.5f * dsp_soft(2.f * v);      /* asym: the low side clips at half */
    case 7: return v;                                                    /* crush: by rate, below */
    default: return v;                                                   /* bits: below */
    }
}
#define DIST_LP_K 0.65f   /* the SVF's damping: about 4 dB up at the corner */
void pe_fx_dist(pfx *f, float *x, int n, const float *k) {
    const float sr = f->sr;
    float drive = fx_db(36.f * k[0]);
    int mode = (int)(k[1] * 8.f + 0.5f);
    float lc = k[2] < 0.01f ? 0.f : fx_onepole_a(fx_log(k[2], 20.f, 2000.f), sr);
    float tone = k[3] > 0.99f ? 1.f : fx_onepole_a(fx_log(k[3], 500.f, 20000.f), sr);
    float bias = (k[4] - 0.5f) * 0.8f, outg = fx_db((k[5] - 0.667f) * 36.f) / sqrtf(drive);
    int hold = mode == 7 ? 1 + (int)(k[0] * 40.f) : 1;
    /* G, H: a tone filter, a low-pass of 12 dB an octave with a small lift (4 dB) at its
     * corner, before the shaper or after it */
    const int lp = k[6] > 0.f, post = k[7] >= 0.5f;
    const float lg = lp ? dsp_svf_g(fx_log(k[6], 20.f, 20000.f), sr) : 0.f;
    float steps = powf(2.f, 2.f + (1.f - k[0]) * 12.f);
    for (int s = 0; s < n; s++)
        for (int c = 0; c < 2; c++) {
            float v = x[2 * s + c], band, high;
            if (lc > 0.f) {
                f->st[c] += (v - f->st[c]) * lc;
                v -= f->st[c];
            }
            if (lp && !post) v = dsp_svf_run(&f->svf[c], v, lg, DIST_LP_K, &band, &high);
            float y;
            if (mode == 7) { /* crush: hold every `hold` samples */
                if (((int)f->st[10]) % hold == 0) f->st[4 + c] = v;
                y = f->st[4 + c] * sqrtf(drive);
            } else if (mode == 8) {
                y = roundf(v * steps) / steps * sqrtf(drive);
            } else {
                y = fx_shape(mode, v * drive, bias);
            }
            f->st[2 + c] += (y - f->st[2 + c]) * tone;
            y = f->st[2 + c];
            if (lp && post) y = dsp_svf_run(&f->svf[c], y, lg, DIST_LP_K, &band, &high);
            x[2 * s + c] = y * outg;
            if (c == 1) f->st[10] += 1.f;
        }
    if (f->st[10] > 1e6f) f->st[10] = 0.f;
}
