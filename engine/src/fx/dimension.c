/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* fx/dimension.c -- DIMENSION: two short delays swung between the sides */
#include "fx/fx.h"

/* DIMENSION: the sound kept whole in the middle, with the difference of two short delays swinging
 * against each other (half a cycle apart) added to one side and taken from the other, so it
 * widens without hollowing out and sums back to the dry in mono. A size (3-30 ms), B rate, C
 * depth, E width (the side's share). */
void pe_fx_dimension(pfx *f, float *x, int n, const float *k) {
    const float sr = f->sr;
    const int max = (int)(0.06f * sr) + 4;
    float *buf = f->mem;
    float base = 3.f + 27.f * k[0], depth = 0.2f + 3.f * k[2], hz = fx_log(k[1], 0.05f, 2.f), w = k[4];
    float lp = fx_onepole_a(6000.f, sr);
    for (int s = 0; s < n; s++) {
        float m = 0.5f * (x[2 * s] + x[2 * s + 1]);
        buf[f->w] = m;
        float d[2];
        for (int c = 0; c < 2; c++) {
            float ph = f->ph[0] + (c ? 0.5f : 0.f);
            float at = (base + depth * 0.5f * (1.f + sinf(6.2831853f * ph))) * sr / 1000.f;
            d[c] = fx_lerp_read(buf, max, f->w, fmaxf(1.f, fminf(at, (float)max - 2.f)));
        }
        f->st[0] += (d[0] - d[1] - f->st[0]) * lp; /* the swing, a little darkened */
        float side = f->st[0] * w;
        x[2 * s] += side, x[2 * s + 1] -= side;
        if (++f->w >= max) f->w = 0;
        f->ph[0] += hz / sr;
        if (f->ph[0] >= 1.f) f->ph[0] -= 1.f;
    }
}
