/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* dsp/wavetable.c -- making wavetables: the FFT, the octave levels, the built-in table, loading */
#include "dsp/wavetable.h"

#include <math.h>
#include <stdlib.h>

#ifndef M_PI
#define M_PI 3.14159265358979323846
#endif

void pe_fft(float *re, float *im, int n, int inverse) {
    for (int i = 1, j = 0; i < n; i++) {
        int bit = n >> 1;
        for (; j & bit; bit >>= 1) j ^= bit;
        j ^= bit;
        if (i < j) {
            float t = re[i]; re[i] = re[j]; re[j] = t;
            t = im[i]; im[i] = im[j]; im[j] = t;
        }
    }
    for (int len = 2; len <= n; len <<= 1) {
        double a = 2.0 * M_PI / len * (inverse ? 1.0 : -1.0);
        float wr = (float)cos(a), wi = (float)sin(a);
        for (int i = 0; i < n; i += len) {
            float cr = 1.f, ci = 0.f;
            for (int k = 0; k < len / 2; k++) {
                int u = i + k, v = i + k + len / 2;
                float xr = re[v] * cr - im[v] * ci, xi = re[v] * ci + im[v] * cr;
                re[v] = re[u] - xr; im[v] = im[u] - xi;
                re[u] += xr; im[u] += xi;
                float t = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = t;
            }
        }
    }
}
/* one frame (WT_N samples) into every level of its block, each keeping only the harmonics it can hold */
void pe_wt_levels(float *block, const float *frame, float *re, float *im) {
    for (int i = 0; i < WT_N; i++) re[i] = frame[i], im[i] = 0.f;
    pe_fft(re, im, WT_N, 0);
    re[0] = im[0] = 0.f; /* no offset */
    float *tr = re + WT_N, *ti = im + WT_N;
    for (int l = 0; l < WT_LEVELS; l++) {
        int n = WT_N >> l, keep = n / 2 - 1;  /* harmonics this length can carry, below its Nyquist */
        for (int i = 0; i < n; i++) tr[i] = ti[i] = 0.f;
        for (int h = 1; h <= keep; h++) {
            float g = (float)n / WT_N;          /* the inverse transform of a shorter table: scale to match */
            tr[h] = re[h] * g; ti[h] = im[h] * g;
            tr[n - h] = re[WT_N - h] * g; ti[n - h] = im[WT_N - h] * g;
        }
        pe_fft(tr, ti, n, 1);
        float *dst = block + wt_offset(l);
        for (int i = 0; i < n; i++) dst[i] = tr[i] / (float)n;
    }
}
/* the built-in table: harmonics made by hand, sine to triangle to saw to square to a narrowing pulse,
 * each frame made by an inverse FFT and then given its octave levels */
int pe_wt_builtin(float *mip) { /* fills 64 frames; returns how many, or -1 */
    float *frame = (float *)malloc(sizeof(float) * WT_N);
    float *re = (float *)malloc(sizeof(float) * 2 * WT_N), *im = (float *)malloc(sizeof(float) * 2 * WT_N);
    if (!frame || !re || !im) {
        free(frame); free(re); free(im);
        return -1;
    }
    const int frames = 64;
    for (int f = 0; f < frames; f++) {
        float u = (float)f / (frames - 1) * 4.f; /* 0 sine, 1 triangle, 2 saw, 3 square, 4 narrow pulse */
        float duty = 0.5f - 0.42f * fmaxf(0.f, u - 3.f);
        for (int i = 0; i < WT_N; i++) re[i] = im[i] = 0.f;
        for (int h = 1; h < WT_N / 2; h++) {
            float tri = (h % 2) ? 8.f / (float)(M_PI * M_PI) / (float)(h * h) * ((h / 2) % 2 ? -1.f : 1.f) : 0.f;
            float saw = 2.f / (float)(M_PI * h) * (h % 2 ? 1.f : -1.f);
            float sq = (h % 2) ? 4.f / (float)(M_PI * h) : 0.f;
            float sine = 0.f, cosine = 0.f; /* amplitudes of sin(h x) and cos(h x) */
            if (u <= 1.f) sine = (h == 1 ? 1.f - u : 0.f) + u * tri;
            else if (u <= 2.f) sine = (2.f - u) * tri + (u - 1.f) * saw;
            else if (u <= 3.f) sine = (3.f - u) * saw + (u - 2.f) * sq;
            else cosine = 2.f / (float)(M_PI * h) * sinf((float)M_PI * h * duty) * 1.6f;
            re[h] = re[WT_N - h] = cosine * WT_N / 2.f;
            im[h] = -sine * WT_N / 2.f;
            im[WT_N - h] = sine * WT_N / 2.f;
        }
        pe_fft(re, im, WT_N, 1);
        for (int i = 0; i < WT_N; i++) frame[i] = re[i] / (float)WT_N;
        pe_wt_levels(mip + (size_t)f * 2 * WT_N, frame, re, im);
    }
    free(frame); free(re); free(im);
    return frames;
}
float *pe_wt_load(const float *data, int flen, int count, int *made) {
    if (flen < 64 || flen > 4096 || (flen & (flen - 1))) return NULL;
    int n = count;
    if (n < 1) return NULL;
    if (n > WT_MAX_FRAMES) n = WT_MAX_FRAMES;
    float *mip = (float *)calloc((size_t)n * 2 * WT_N, sizeof(float));
    float *frame = (float *)malloc(sizeof(float) * WT_N);
    float *re = (float *)malloc(sizeof(float) * 2 * WT_N), *im = (float *)malloc(sizeof(float) * 2 * WT_N);
    if (!mip || !frame || !re || !im) {
        free(mip); free(frame); free(re); free(im);
        return NULL;
    }
    for (int f = 0; f < n; f++) {
        const float *src = data + (size_t)f * flen;
        for (int i = 0; i < WT_N; i++) { /* to WT_N samples, by linear steps (a power-of-two ratio) */
            double x = (double)i * flen / WT_N;
            int i0 = (int)x;
            float fr = (float)(x - i0);
            frame[i] = src[i0] + (src[(i0 + 1) % flen] - src[i0]) * fr;
        }
        pe_wt_levels(mip + (size_t)f * 2 * WT_N, frame, re, im);
    }
    free(frame); free(re); free(im);
    *made = n;
    return mip;
}
