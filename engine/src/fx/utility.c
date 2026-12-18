/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* fx/utility.c -- UTILITY: gain, width, pan, mono bass, flip */
#include "fx/fx.h"

void pe_fx_utility(pfx *f, float *x, int n, const float *k) {
    float g = fx_db((k[0] - 0.5f) * 48.f), w = k[1] * 2.f, pan = (k[2] - 0.5f) * 2.f;
    float lp = k[3] < 0.01f ? 0.f : fx_onepole_a(fx_log(k[3], 20.f, 500.f), f->sr);
    float pl = pan > 0.f ? 1.f - pan : 1.f, pr = pan < 0.f ? 1.f + pan : 1.f;
    for (int s = 0; s < n; s++) {
        float l = x[2 * s] * g, r = x[2 * s + 1] * g;
        float mid = 0.5f * (l + r), side = 0.5f * (l - r);
        if (lp > 0.f) { /* the lows of the side away: mono bass */
            f->st[0] += (side - f->st[0]) * lp;
            side -= f->st[0];
        }
        side *= w;
        l = (mid + side) * pl, r = (mid - side) * pr;
        if (k[4] > 0.5f) l = -l;
        x[2 * s] = l, x[2 * s + 1] = r;
    }
}
