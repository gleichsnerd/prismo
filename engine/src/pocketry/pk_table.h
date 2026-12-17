/* pk_table.h -- wavetables kept at every octave: a frame of WT_N samples and
 * shorter copies holding only the harmonics each octave can carry, so high
 * notes don't alias. Shared by the wavetable and prism engines.
 *
 * A table in memory: frame f's block at mip + f*2*WT_N, level L at
 * wt_offset(L) inside it. wt_load_table makes one from the load_sample
 * layout: [0] magic, [1] frame length (a power of two, 64..4096), then
 * the frames one after another (at most WT_MAX_FRAMES). */
#ifndef PK_TABLE_H
#define PK_TABLE_H
#include "pk_dsp.h"
#include <stdlib.h>
#include <math.h>

#define WT_N 2048        /* samples a frame at the top level */
#define WT_LEVELS 10     /* 2048, 1024 ... 4 */
#define WT_MAX_FRAMES 256

static int wt_offset(int level) { /* where a level starts inside a frame's block: 0, 2048, 3072 ... */
    int off = 0;
    for (int l = 0; l < level; l++) off += WT_N >> l;
    return off;
}

/* ---- a small FFT, for making the octave levels of a loaded table ----------- */
static void wt_fft(float *re, float *im, int n, int inverse) {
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
static void wt_levels(float *block, const float *frame, float *re, float *im) {
    for (int i = 0; i < WT_N; i++) re[i] = frame[i], im[i] = 0.f;
    wt_fft(re, im, WT_N, 0);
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
        wt_fft(tr, ti, n, 1);
        float *dst = block + wt_offset(l);
        for (int i = 0; i < n; i++) dst[i] = tr[i] / (float)n;
    }
}
/* the built-in table: harmonics made by hand, sine to triangle to saw to square to a narrowing pulse,
 * each frame made by an inverse FFT and then given its octave levels */
static int wt_builtin(float *mip) { /* fills 64 frames; returns how many, or -1 */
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
        wt_fft(re, im, WT_N, 1);
        for (int i = 0; i < WT_N; i++) frame[i] = re[i] / (float)WT_N;
        wt_levels(mip + (size_t)f * 2 * WT_N, frame, re, im);
    }
    free(frame); free(re); free(im);
    return frames;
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
/* A table from the load_sample layout; NULL if it isn't one. `*count` gets its frames. */
static float *wt_load_table(const float *data, int frames, int *count) {
    if (frames < 2) return NULL;
    int flen = (int)data[1];
    if (flen < 64 || flen > 4096 || (flen & (flen - 1))) return NULL;
    int n = (frames - 2) / flen;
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
        const float *src = data + 2 + (size_t)f * flen;
        for (int i = 0; i < WT_N; i++) { /* to WT_N samples, by linear steps (a power-of-two ratio) */
            double x = (double)i * flen / WT_N;
            int i0 = (int)x;
            float fr = (float)(x - i0);
            frame[i] = src[i0] + (src[(i0 + 1) % flen] - src[i0]) * fr;
        }
        wt_levels(mip + (size_t)f * 2 * WT_N, frame, re, im);
    }
    free(frame); free(re); free(im);
    *count = n;
    return mip;
}
#endif
