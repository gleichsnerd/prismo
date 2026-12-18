/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* dsp/wavetable.h -- wavetables kept at every octave: a frame of WT_N samples and shorter copies
 * holding only the harmonics each octave can carry, so high notes don't alias.
 *
 * A table in memory: frame f's block at mip + f*2*WT_N, level L at wt_offset(L) inside it. */
#ifndef PRISMO_DSP_WAVETABLE_H
#define PRISMO_DSP_WAVETABLE_H

#include <stddef.h>

#define WT_N 2048        /* samples a frame at the top level */
#define WT_LEVELS 10     /* 2048, 1024 ... 4 */
#define WT_MAX_FRAMES 256

static inline int wt_offset(int level) { /* where a level starts inside a frame's block: 0, 2048, 3072 ... */
    int off = 0;
    for (int l = 0; l < level; l++) off += WT_N >> l;
    return off;
}

static inline float wt_read(const float *t, int n, double ph) {
    double x = ph * n;
    int i0 = (int)x;
    float fr = (float)(x - i0);
    float a = t[i0 & (n - 1)], b = t[(i0 + 1) & (n - 1)];
    return a + (b - a) * fr;
}
/* The level to read for a pitch: the longest whose harmonics all sit below Nyquist. */
static inline int wt_level(float hz, float sr) {
    int level = 0;
    while (level < WT_LEVELS - 1 && (float)(WT_N >> level) * hz > sr) level++;
    return level;
}

/* a small FFT, in place (n a power of two) */
void pe_fft(float *re, float *im, int n, int inverse);
/* one frame (WT_N samples) into every level of its block; re and im: 2 * WT_N floats of scratch */
void pe_wt_levels(float *block, const float *frame, float *re, float *im);
/* the built-in table (sine, triangle, saw, square, narrowing pulse) into mip: 64 frames; how many, or -1 */
int pe_wt_builtin(float *mip);
/* A table from `count` frames of `flen` samples each (a power of two, 64..4096), one after another;
 * NULL if they aren't one. `*made` gets its frames (at most WT_MAX_FRAMES). */
float *pe_wt_load(const float *data, int flen, int count, int *made);

#endif
