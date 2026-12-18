/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* fx/freq_shift.c -- FREQ SHIFT: a Hilbert-pair frequency shifter */
#include "fx/fx.h"

/* the Hilbert pair: two chains of allpasses, 90 degrees apart over the audio band (Niemitalo's) */
static const float HB_A[4] = {0.6923878f, 0.9360654322959f, 0.9882295226860f, 0.9987488452737f};
static const float HB_B[4] = {0.4021921162426f, 0.8561710882420f, 0.9722909545651f, 0.9952884791278f};
static inline float fx_hb(float a, float x, float *s) { /* y = a^2 (x + y[-2]) - x[-2]; s: x1 x2 y1 y2 */
    float y = a * a * (x + s[3]) - s[1];
    s[1] = s[0], s[0] = x, s[3] = s[2], s[2] = y;
    return y;
}
void pe_fx_shift(pfx *f, float *x, int n, const float *k) {
    const float sr = f->sr;
    float a = (k[0] - 0.5f) * 2.f, hz = (a < 0.f ? -1.f : 1.f) * 2000.f * a * a, fb = k[1] * 0.9f;
    for (int s = 0; s < n; s++)
        for (int c = 0; c < 2; c++) {
            float *st = f->mem + c * 40; /* 8 sections x 4, the one-sample delay, the feedback */
            float shift = c ? hz * (1.f - 2.f * k[2]) : hz;
            float in = x[2 * s + c] + st[34] * fb, re = in, im = in;
            for (int i = 0; i < 4; i++) {
                re = fx_hb(HB_A[i], re, st + 4 * i);
                im = fx_hb(HB_B[i], im, st + 16 + 4 * i);
            }
            float d = st[33];
            st[33] = re;
            float ph = f->ph[c];
            float y = d * cosf(6.2831853f * ph) - im * sinf(6.2831853f * ph);
            st[34] = y;
            x[2 * s + c] = y;
            ph += shift / sr;
            f->ph[c] = ph - floorf(ph);
        }
}
