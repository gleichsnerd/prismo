/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* osc/spectral.c -- SPECTRAL: a sample's spectrum at its harmonics, made into a wavetable */
#include "osc/osc.h"

/* ---- loading ---------------------------------------------------------------------------------- */
/* SPECTRAL: SP_FRAMES moments spread along a sound, each one's spectrum read at the harmonics
 * of its root note and made into one cycle (fixed, scattered phases), then into a table that
 * plays at any pitch: POSITION scans through the sound, its pitch left behind. A sound held in
 * memory only (a streamed one plays nothing in this mode). */
float *pe_spectral_table(const float *x, int len, float rate, float root, int *count) {
    enum { FN = 4096 };
    if (!x || len < 64) return NULL;
    float *raw = (float *)malloc(sizeof(float) * (2 + (size_t)SP_FRAMES * WT_N));
    float *re = (float *)malloc(sizeof(float) * FN), *im = (float *)malloc(sizeof(float) * FN);
    float *cr = (float *)malloc(sizeof(float) * WT_N), *ci = (float *)malloc(sizeof(float) * WT_N);
    float *mip = NULL;
    if (raw && re && im && cr && ci) {
        raw[0] = MAGIC_A, raw[1] = (float)WT_N;
        const float f0 = 440.f * powf(2.f, (root - 69.f) / 12.f);
        uint32_t seed = 0x2545f491u;
        float phase[WT_N / 2];
        for (int h = 0; h < WT_N / 2; h++) phase[h] = 6.2831853f * urand(&seed);
        float peak = 1e-9f;
        for (int f = 0; f < SP_FRAMES; f++) {
            int at = len > FN ? (int)((double)(len - FN) * f / (SP_FRAMES - 1)) : 0;
            for (int i = 0; i < FN; i++) {
                float wv = 0.5f - 0.5f * cosf(6.2831853f * (float)i / (float)FN);
                re[i] = (at + i < len ? x[at + i] : 0.f) * wv, im[i] = 0.f;
            }
            wt_fft(re, im, FN, 0);
            for (int i = 0; i < WT_N; i++) cr[i] = ci[i] = 0.f;
            for (int h = 1; h < WT_N / 2; h++) {
                float hz = f0 * (float)h;
                if (hz >= rate * 0.5f) break;
                float bin = hz * (float)FN / rate;
                int b = (int)bin;
                if (b + 1 >= FN / 2) break;
                float t = bin - (float)b;
                float m0 = sqrtf(re[b] * re[b] + im[b] * im[b]), m1 = sqrtf(re[b + 1] * re[b + 1] + im[b + 1] * im[b + 1]);
                float a = m0 + (m1 - m0) * t;
                cr[h] = a * cosf(phase[h]), ci[h] = a * sinf(phase[h]);
                cr[WT_N - h] = cr[h], ci[WT_N - h] = -ci[h];
            }
            wt_fft(cr, ci, WT_N, 1);
            float *fr = raw + 2 + (size_t)f * WT_N;
            for (int i = 0; i < WT_N; i++) {
                fr[i] = cr[i];
                if (fabsf(cr[i]) > peak) peak = fabsf(cr[i]);
            }
        }
        for (int i = 0; i < SP_FRAMES * WT_N; i++) raw[2 + i] /= peak;
        mip = wt_load_table(raw, 2 + SP_FRAMES * WT_N, count);
    }
    free(raw), free(re), free(im), free(cr), free(ci);
    return mip;
}
