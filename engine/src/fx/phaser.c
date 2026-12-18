/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* fx/phaser.c -- PHASER: swept allpass stages */
#include "fx/fx.h"

void pe_fx_phaser(pfx *f, float *x, int n, const float *k) {
    const float sr = f->sr;
    float hz = fx_log(k[0], 0.02f, 10.f), depth = k[1], fb = k[2] * 0.9f, centre = fx_log(k[3], 100.f, 8000.f);
    int stages = 2 + 2 * (int)(k[4] * 15.f + 0.5f); /* 2 to 32 first-order allpasses: a notch for every two */
    for (int s = 0; s < n; s++) {
        for (int c = 0; c < 2; c++) {
            float ph = f->ph[0] + (c ? k[5] * 0.5f : 0.f);
            float fc = centre * powf(2.f, depth * 2.f * sinf(6.2831853f * ph));
            float t = tanf(3.14159265f * fminf(fc, sr * 0.45f) / sr), a = (t - 1.f) / (t + 1.f);
            float y = x[2 * s + c] + f->st[64 + c] * fb;
            for (int i = 0; i < stages; i++) { /* first-order allpasses */
                float *z = &f->st[c * 32 + i];
                float o = a * y + *z;
                *z = y - a * o;
                y = o;
            }
            f->st[64 + c] = y;
            x[2 * s + c] = y;
        }
        f->ph[0] += hz / sr;
        if (f->ph[0] >= 1.f) f->ph[0] -= 1.f;
    }
}
