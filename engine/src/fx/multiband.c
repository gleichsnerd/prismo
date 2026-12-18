/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* fx/multiband.c -- MULTIBAND: three-band downward and upward compression */
#include "fx/fx.h"

/* Three bands that sum back to the sound when their gains agree: fourth-order splits (two Butterworth
 * stages each way, which stay in phase with each other across the join), the top band passed through
 * the low split's phase turn so all three line up. Taking a band away from the whole instead left a
 * bump an octave wide at each join whenever the gains differed (+6 dB at 1.4-2.8 kHz). */
#define MB_F1 120.f
#define MB_F2 2500.f
#define MB_OVER 8.f   /* dB over THRESH the upward lift starts from */
#define MB_LIFT 12.f
static const float MB_SOONER[3] = {7.f, 0.f, 5.5f}; /* dB the low and top bands clamp ahead of the middle */
void pe_fx_multiband(pfx *f, float *x, int n, const float *k, float wlo, float whi) {
    const float sr = f->sr;
    /* the slot's WET LO and HI CUT move the joins (left at their ends: 120 Hz and 2.5 kHz) */
    float f1 = wlo > 20.5f ? fminf(wlo, 8000.f) : MB_F1, f2 = whi < 19900.f ? fmaxf(whi, 40.f) : MB_F2;
    if (f2 < f1 * 1.5f) f2 = f1 * 1.5f;
    float g1 = dsp_svf_g(f1, sr), g2 = dsp_svf_g(fminf(f2, 0.45f * sr), sr), kk = 1.41421356f;
    /* BELOW band by band: F the middle's (and all three's, G and H left at 0), G the low's, H the high's */
    const float depth = k[0], thr = -48.f * k[1], time = 1.f, up = k[5];
    const float ups[3] = {k[6] > 0.f ? k[6] - 1.f / 256.f : up, up, k[7] > 0.f ? k[7] - 1.f / 256.f : up};
    float gains[3] = {fx_db((k[2] - 0.5f) * 48.f), fx_db((k[3] - 0.5f) * 48.f), fx_db((k[4] - 0.5f) * 48.f)};
    /* it clamps within a few ms (a 30 ms attack lets 15 dB of a hit by) */
    float at = expf(-1.f / (0.003f * time * sr)), rl = expf(-1.f / (0.09f * time * sr)); /* 90 ms */
    for (int s = 0; s < n; s++) {
        float band[3][2];
        for (int c = 0; c < 2; c++) {
            float in = x[2 * s + c], bp, hp, h1, h2;
            float under = dsp_svf_run(&f->svf[2 + c], dsp_svf_run(&f->svf[c], in, g2, kk, NULL, &h1), g2, kk, NULL, NULL);
            dsp_svf_run(&f->svf[4 + c], h1, g2, kk, NULL, &h2);                     /* above the top join */
            float lo = dsp_svf_run(&f->svf[8 + c], dsp_svf_run(&f->svf[6 + c], under, g1, kk, NULL, &h1), g1, kk, NULL, NULL);
            dsp_svf_run(&f->svf[10 + c], h1, g1, kk, NULL, &hp);                    /* between the joins */
            float mid = hp;
            float lp = dsp_svf_run(&f->mbap[c], h2, g1, kk, &bp, &hp);              /* the low join's turn */
            band[0][c] = lo, band[1][c] = mid, band[2][c] = lp - kk * bp + hp;
        }
        float out[2] = {0.f, 0.f};
        for (int b = 0; b < 3; b++) {
            /* how loud the band is: both sides' size together, followed up within 3 ms and down
             * over 90. That one reader squeezes a low saw (whose top band is a spike every cycle) and
             * noise alike; a faster one takes 10 dB too much off the saw, one that averages
             * first 5 dB too little off the noise */
            float lv = sqrtf(band[b][0] * band[b][0] + band[b][1] * band[b][1]), e = f->st[b];
            e = lv > e ? at * e + (1.f - at) * lv : rl * e + (1.f - rl) * lv;
            f->st[b] = e;
            float raw = 20.f * log10f(e + 1e-9f), db = raw + MB_SOONER[b], red = 0.f;
            if (db > thr) red = -(db - thr) * depth;                                       /* down, above it */
            /* up: from 8 dB over it, each band by its own BELOW, 12 dB at most (a quiet
             * sound is lifted toward one level in every band) */
            else if (raw > -75.f) red = fminf(fmaxf(thr + MB_OVER - raw, 0.f), 40.f) * ups[b] * 1.25f;
            if (red > MB_LIFT) red = MB_LIFT;
            float g = fx_db(red) * gains[b];
            out[0] += band[b][0] * g, out[1] += band[b][1] * g;
        }
        x[2 * s] = out[0], x[2 * s + 1] = out[1];
    }
}
