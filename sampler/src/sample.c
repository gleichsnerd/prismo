/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* sample.c -- samples: held in memory with band-limited copies at 1/2, 1/4, 1/8 and 1/16 of
 * their rate (so a sample pitched up octaves doesn't alias), or read block by block from the
 * host's streams. */
#include "internal.h"

#include <stdlib.h>
#include <string.h>

/* ---- the decimation filter ----------------------------------------------------------------
 * A Kaiser-windowed sinc low pass, cut at 0.225 of the source rate: flat to about 0.2 and
 * 90 dB down by 0.25, the new Nyquist. Built for each sample added (it's cheap), so two
 * samplers on two threads share nothing. */
#define TAPS 127

static double bessel_i0(double x) {
    double sum = 1, term = 1;
    for (int k = 1; k < 40; k++) {
        term *= (x / (2.0 * k)) * (x / (2.0 * k));
        sum += term;
        if (term < 1e-12 * sum) break;
    }
    return sum;
}

static void taps_build(float *taps) {
    const double fc = 0.225, beta = 9.0, mid = (TAPS - 1) / 2.0;
    double sum = 0;
    for (int i = 0; i < TAPS; i++) {
        double n = i - mid;
        double sinc = n == 0 ? 2 * fc : sin(2 * M_PI * fc * n) / (M_PI * n);
        double w = bessel_i0(beta * sqrt(1 - (n / mid) * (n / mid))) / bessel_i0(beta);
        taps[i] = (float)(sinc * w);
        sum += sinc * w;
    }
    for (int i = 0; i < TAPS; i++) taps[i] = (float)(taps[i] / sum);
}

/* half the rate of `in` (n frames) into a new array of (n + 1) / 2 frames. The filter is
 * symmetric, so each pair of taps either side of the middle shares one multiply. It's done a tap
 * at a time over a run of outputs, not an output at a time over the taps: the even frames and the
 * odd ones each lie side by side, so a compiler can do several at once and the sums come out the
 * same. */
#define RUN 256

static void add_pair(float *restrict out, const float *restrict a, const float *restrict b, float t) {
    for (int i = 0; i < RUN; i++) out[i] += t * (a[i] + b[i]);
}

static float *decimate(const float *taps, const float *in, int n, int *out_n) {
    const int m = (n + 1) / 2, mid = (TAPS - 1) / 2, runs = (m + RUN - 1) / RUN;
    /* even and odd frames, with silence before and after for the filter to reach into */
    const size_t pad = TAPS, half = (size_t)runs * RUN + 2 * pad;
    float *out = (float *)malloc(sizeof(float) * (size_t)runs * RUN);
    float *both = (float *)calloc(half * 2, sizeof(float));
    if (!out || !both) {
        free(out);
        free(both);
        return NULL;
    }
    float *part[2] = {both + pad, both + half + pad};
    for (int i = 0; i < n; i++) part[i & 1][i >> 1] = in[i];
    for (int r = 0; r < runs; r++) {
        float *o = out + (size_t)r * RUN;
        const float *c = part[0] + (size_t)r * RUN;
        for (int i = 0; i < RUN; i++) o[i] = taps[mid] * c[i];
        for (int k = 0; k < mid; k++) {
            /* frames 2 * i - d and 2 * i + d */
            const int d = mid - k, odd = d & 1;
            const float *p = part[odd] + (size_t)r * RUN;
            add_pair(o, p - (d + odd) / 2, p + (d - odd) / 2, taps[k]);
        }
    }
    free(both);
    *out_n = m;
    return out;
}

static sample *sample_slot(prismo_sampler *s) {
    if (s->sample_count >= PRISMO_SAMPLER_MAX_SAMPLES) return NULL;
    sample *grown = (sample *)realloc(s->samples, sizeof(sample) * (size_t)(s->sample_count + 1));
    if (!grown) return NULL;
    s->samples = grown;
    sample *sm = &s->samples[s->sample_count];
    memset(sm, 0, sizeof *sm);
    return sm;
}

static void sample_release(sample *sm) {
    if (sm->shared) {
        memset(sm, 0, sizeof *sm);
        return;
    }
    for (int lv = 0; lv < MIPS; lv++)
        for (int c = 0; c < 2; c++) free(sm->level[lv][c]);
    memset(sm, 0, sizeof *sm);
}

int sample_add_memory(prismo_sampler *s, const float *audio, int frames, int channels, float rate) {
    if (!audio || frames <= 0 || (channels != 1 && channels != 2) || !(rate >= 0.f)) return -1;
    sample *sm = sample_slot(s);
    if (!sm) return -1;
    sm->frames = frames;
    sm->channels = channels;
    sm->rate = rate > 0.f ? rate : s->rate;
    for (int c = 0; c < channels; c++) {
        float *d = (float *)malloc(sizeof(float) * (size_t)frames);
        if (!d) goto fail;
        for (int i = 0; i < frames; i++) {
            float x = audio[(size_t)i * channels + c];
            d[i] = x == x ? clampf(x, -64.f, 64.f) : 0.f; /* no NaN or infinity gets in */
        }
        sm->level[0][c] = d;
    }
    sm->level_frames[0] = frames;
    sm->levels = 1;
    float taps[TAPS];
    taps_build(taps);
    while (sm->levels < MIPS && sm->level_frames[sm->levels - 1] >= 64) {
        int lv = sm->levels, n = 0;
        for (int c = 0; c < channels; c++) {
            sm->level[lv][c] = decimate(taps, sm->level[lv - 1][c], sm->level_frames[lv - 1], &n);
            if (!sm->level[lv][c]) goto fail;
        }
        sm->level_frames[lv] = n;
        sm->levels++;
    }
    return s->sample_count++;
fail:
    sample_release(sm);
    return -1;
}

int sample_share(prismo_sampler *s, const prismo_sampler *from) {
    const int first = s->sample_count;
    if (s == from) return -1;
    for (int i = 0; i < from->sample_count; i++) {
        if (from->samples[i].streamed) return -1;
    }
    if (first + from->sample_count > PRISMO_SAMPLER_MAX_SAMPLES) return -1;
    for (int i = 0; i < from->sample_count; i++) {
        sample *sm = sample_slot(s);
        if (!sm) {
            s->sample_count = first;
            return -1;
        }
        *sm = from->samples[i];
        sm->shared = 1;
        s->sample_count++;
    }
    return first;
}

int sample_add_stream(prismo_sampler *s, int left, int right, float rate) {
    if (!s->have_streams || left < 0 || !(rate >= 0.f)) return -1;
    int frames = s->streams.frames(s->streams.user, left);
    if (frames <= 0) return -1;
    if (right >= 0) {
        int fr = s->streams.frames(s->streams.user, right);
        if (fr <= 0) return -1;
        if (fr < frames) frames = fr;
    }
    sample *sm = sample_slot(s);
    if (!sm) return -1;
    sm->frames = frames;
    sm->channels = right >= 0 ? 2 : 1;
    sm->rate = rate > 0.f ? rate : s->rate;
    sm->streamed = 1;
    sm->stream[0] = left;
    sm->stream[1] = right;
    sm->levels = 1;
    sm->level_frames[0] = frames;
    return s->sample_count++;
}

void sample_free_all(prismo_sampler *s) {
    for (int i = 0; i < s->sample_count; i++) sample_release(&s->samples[i]);
    free(s->samples);
    s->samples = NULL;
    s->sample_count = 0;
}

void reader_drop(reader *rd) {
    rd->block[0] = rd->block[1] = -1;
    rd->data[0] = rd->data[1] = NULL;
}

int sample_level_for(const sample *sm, double ratio) {
    /* The copy whose rate, played at `ratio`, stays below about 1.19x its own: whatever folds
     * back lands in the top fifth of the band, where the copy's filter has already taken it out. */
    int lv = 0;
    while (lv + 1 < sm->levels && ratio > 1.19 * (double)(1 << lv)) lv++;
    return lv;
}

static inline float fetch_stream(prismo_sampler *s, const sample *sm, reader *rd, int c, int j) {
    if (j < 0 || j >= sm->frames) return 0.f;
    int bf = s->streams.block_frames;
    int b = j / bf;
    if (rd->block[c] != b) {
        rd->block[c] = b;
        rd->data[c] = s->streams.block(s->streams.user, sm->stream[c], b);
        if (!rd->data[c]) s->starved++;
    }
    return rd->data[c] ? rd->data[c][j - b * bf] : 0.f;
}

void sample_read(prismo_sampler *s, const sample *sm, reader *rd, double pos, int lv, int hq, float *l, float *r) {
    double p = lv ? pos / (double)(1 << lv) : pos;
    double fi = floor(p);
    int i = (int)fi;
    float t = (float)(p - fi);
    float out[2] = {0.f, 0.f};
    for (int c = 0; c < sm->channels; c++) {
        float x[4];
        if (sm->streamed) {
            for (int k = hq ? 0 : 1; k < (hq ? 4 : 3); k++) x[k] = fetch_stream(s, sm, rd, c, i - 1 + k);
        } else {
            const float *d = sm->level[lv][c];
            int n = sm->level_frames[lv];
            if (i >= 1 && i + 2 < n) {
                x[0] = d[i - 1], x[1] = d[i], x[2] = d[i + 1], x[3] = d[i + 2];
            } else {
                for (int k = 0; k < 4; k++) {
                    int j = i - 1 + k;
                    x[k] = j >= 0 && j < n ? d[j] : 0.f;
                }
            }
        }
        out[c] = hq ? hermite(x[0], x[1], x[2], x[3], t) : x[1] + (x[2] - x[1]) * t;
    }
    *l = out[0];
    *r = sm->channels == 2 ? out[1] : out[0];
}
