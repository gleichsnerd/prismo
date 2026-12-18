/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* fx/eq.c -- EQ: two bands, peaks or shelves */
#include "fx/fx.h"

void pe_fx_eq(pfx *f, float *x, int n, const float *k) {
    float f1 = fx_log(k[0], 20.f, 20000.f), f2 = fx_log(k[3], 20.f, 20000.f);
    pe_fx_bq_set(&f->bq[0], k[2] < 0.02f ? 1 : 0, f1, fx_log(k[2], 0.1f, 10.f), (k[1] - 0.5f) * 48.f, f->sr);
    pe_fx_bq_set(&f->bq[1], k[5] < 0.02f ? 2 : 0, f2, fx_log(k[5], 0.1f, 10.f), (k[4] - 0.5f) * 48.f, f->sr);
    for (int s = 0; s < n; s++)
        for (int c = 0; c < 2; c++) x[2 * s + c] = fx_bq_run(&f->bq[1], c, fx_bq_run(&f->bq[0], c, x[2 * s + c]));
}
