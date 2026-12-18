/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* osc/warp.h -- the warps: a phase bent before the read, or the sample shaped after.
 * Part of osc/osc.h. */
#ifndef PRISMO_OSC_WARP_H
#define PRISMO_OSC_WARP_H

/* a phase warp, then the next */
static inline double warp_phase(int mode, float a, double p, float *mask) {
    float aa = fabsf(a);
    switch (mode) {
    case W_BEND: return a == 0.f ? p : pow(p, pow(4.0, -a));
    case W_SYNC: {
        double q = p * (1.0 + 15.0 * aa);
        return q - floor(q);
    }
    case W_PWM: {
        double d = 1.0 - 0.98 * aa;
        if (p < d) return p / d;
        *mask = 0.f;
        return 0.0;
    }
    case W_ASYM: {
        double k = 0.5 + 0.49 * a;
        return p < k ? 0.5 * p / k : 0.5 + 0.5 * (p - k) / (1.0 - k);
    }
    case W_MIRROR: {
        double mir = p < 0.5 ? p : 1.0 - p;
        return p + (mir - p) * aa;
    }
    case W_FLIP:
        if (p > 1.0 - 0.5 * aa) *mask = -*mask;
        return p;
    case W_PD: {
        double q = p - aa * 0.9 * sin(2.0 * M_PI * p) / (2.0 * M_PI);
        return q - floor(q);
    }
    default: return p;
    }
}
static inline float warp_out(int mode, float a, float s, float src, float *lp, float lpa) {
    float aa = fabsf(a);
    switch (mode) {
    case W_QUANT: { /* steps: 2^(1 + 11 (1 - |a|)), rounded by truncation from the half */
        float steps = (float)(2 << (int)((1.f - aa) * 11.f));
        float x = s * steps;
        return (float)(int)(x + (x >= 0.f ? 0.5f : -0.5f)) / steps;
    }
    case W_AM: return s * (1.f - aa + aa * (0.5f + 0.5f * src));
    case W_RING: return s * (1.f - aa) + s * src * aa;
    case W_FOLD: { /* a triangle fold of period 4: 1 - 4 |frac((x + 1) / 4) - 1/2| */
        float u = (s * (1.f + 7.f * aa) + 1.f) * 0.25f + 64.f;
        u -= (float)(int)u;
        return 1.f - 4.f * fabsf(u - 0.5f);
    }
    case W_DRIVE: return dsp_soft(s * (1.f + 15.f * aa)) / (1.f + aa);
    case W_LP: /* four poles, 24 dB an octave */
        lp[0] += (s - lp[0]) * lpa, lp[2] += (lp[0] - lp[2]) * lpa, lp[3] += (lp[2] - lp[3]) * lpa;
        return lp[4] += (lp[3] - lp[4]) * lpa;
    case W_HP: *lp += (s - *lp) * lpa; return s - *lp;
    default: return s;
    }
}

#endif
