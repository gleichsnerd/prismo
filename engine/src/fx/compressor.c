/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* fx/compressor.c -- COMP: a compressor (a limiter at full ratio) */
#include "fx/fx.h"

void pe_fx_comp(pfx *f, float *x, int n, const float *k) {
    const float sr = f->sr;
    float th = -60.f * k[0], ratio = k[1] > 0.99f ? 1000.f : 1.f + 19.f * k[1];
    float at = expf(-1.f / (fx_log(k[2], 0.05f, 100.f) * 0.001f * sr)), rl = expf(-1.f / (fx_log(k[3], 5.f, 2000.f) * 0.001f * sr));
    float makeup = fx_db(30.f * k[4]), knee = 12.f * k[5];
    for (int s = 0; s < n; s++) {
        float lv = fmaxf(fabsf(x[2 * s]), fabsf(x[2 * s + 1]));
        float e = f->st[0];
        e = lv > e ? at * e + (1.f - at) * lv : rl * e + (1.f - rl) * lv;
        f->st[0] = e;
        float db = 20.f * log10f(e + 1e-9f), over = db - th, red = 0.f;
        if (knee > 0.f && over > -knee * 0.5f && over < knee * 0.5f) {
            float t = over + knee * 0.5f;
            red = (1.f / ratio - 1.f) * t * t / (2.f * knee);
        } else if (over > 0.f) {
            red = over * (1.f / ratio - 1.f);
        }
        float g = fx_db(red) * makeup;
        x[2 * s] *= g, x[2 * s + 1] *= g;
    }
}
