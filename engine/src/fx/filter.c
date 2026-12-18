/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* fx/filter.c -- FILTER: a resonant state-variable filter */
#include "fx/fx.h"

void pe_fx_filter(pfx *f, float *x, int n, const float *k) {
    int type = (int)(k[0] * 3.f + 0.5f);
    float fc = fx_log(k[1], 20.f, 20000.f);
    float g = dsp_svf_g(fc, f->sr), kk = dsp_svf_k(k[2] * 0.95f), drive = 1.f + 7.f * k[3];
    /* SLOPE (E): below a quarter, a gentle 6 dB an octave for LOW and HIGH (one pole each side) */
    const int gentle = k[4] < 0.25f && (type == 0 || type == 2);
    const float a = 1.f - expf(-6.2831853f * fc / f->sr);
    for (int s = 0; s < n; s++)
        for (int c = 0; c < 2; c++) {
            float in = k[3] > 0.f ? dsp_soft(x[2 * s + c] * drive) / sqrtf(drive) : x[2 * s + c], band, high;
            if (gentle) {
                f->st[c] += a * (in - f->st[c]);
                x[2 * s + c] = type == 0 ? f->st[c] : in - f->st[c];
                continue;
            }
            float low = dsp_svf_run(&f->svf[c], in, g, kk, &band, &high);
            x[2 * s + c] = type == 0 ? low : type == 1 ? band : type == 2 ? high : low + high;
        }
}
