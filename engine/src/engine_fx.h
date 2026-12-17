/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* engine_fx.h -- Prism's effects rack: twelve slots after the voices, in order,
 * each any of fifteen effects with a MIX and up to eight knobs (A-H, 0..1),
 * whose meaning depends on the effect:
 *
 *   REVERB     A size, B decay (0.3-20 s), C damping, D pre-delay (0-250 ms), E width, F low cut
 *   DELAY      A time L (1-2000 ms), B time R, C feedback, D tone, E mode (stereo / ping-pong /
 *              mono), F tempo sync (off, then the note values: R follows L as B sets)
 *   CHORUS     A rate, B depth, C delay, D feedback, E tone, F width
 *   FLANGER    A rate, B depth, C feedback (-..+), D delay, E stereo phase
 *   PHASER     A rate, B depth, C feedback, D centre, E stages (2-12), F stereo phase
 *   COMP       A threshold (0 to -60 dB), B ratio (1-20; all the way: a limiter), C attack,
 *              D release, E makeup (0-30 dB), F knee
 *   MULTIBAND  three bands (below 120 Hz, to 2.5 kHz, above) squeezed down from above
 *              and lifted from below (the "OTT" sound): A depth (0 nothing, 0.75 4:1, 1 a
 *              limiter), B threshold (0 to -48 dB), C low, D mid, E high (each band's
 *              level after, +-24 dB), F upward
 *   EQ         two bands: A/B/C freq, gain (-24..24 dB), Q of the first, D/E/F of the
 *              second; a Q at 0 makes the first a low shelf and the second a high shelf
 *   DISTORTION A drive (0-36 dB), B mode (tube, soft, hard, diode, fold, sine fold,
 *              asym, crush, bits), C low cut before, D tone after, E bias, F output, G a
 *              resonant 12 dB low-pass (0 off, else 20 Hz-20 kHz), H before (under 0.5) or after
 *   FILTER     A type (low, band, high, notch), B cutoff, C reso, D drive
 *   DIMENSION  the middle kept, two short delays' swing added to one side and taken from the
 *              other: A size, B rate, C depth, E width
 *   FREQ SHIFT A shift (+-2 kHz about the middle), B feedback, C stereo (R shifts the other way)
 *   UTILITY    A gain (+-24 dB), B width (0-2), C pan, D low end mono (off-500 Hz), E flip
 *   CONVOLVE   an impulse response (load_sample [7194, slot, channels, rate, samples...]):
 *              A length, C low cut, D high cut, E width; with none loaded it is REVERB
 *   HALL       A size, B decay (0.3-20 s), C damping, D pre-delay (0-250 ms), E width, F low
 *              damping, G bloom (0-0.7 s): a diffuse, drifting hall (see fx_hall)
 *
 * WET LO CUT and WET HI CUT band the wet alone (24 dB an octave each).
 *
 * MIX: for the time effects (REVERB to FREQ SHIFT, CONVOLVE) the dry sound stays whole up to half
 * way and the wet comes up to full by then; for the others it's a crossfade.
 *
 * Each slot owns its memory from the start (a few seconds of audio), so
 * changing an effect allocates nothing on the audio thread; a slot clears
 * when its effect changes. */
#ifndef PRISMO_FX_H
#define PRISMO_FX_H

#include <math.h>
#include <stdatomic.h>
#include <stdlib.h>
#include <string.h>

/* what the views read while the audio thread writes it: whole floats, no ordering wanted */
#define SHOW(x, v) atomic_store_explicit(&(x), (v), memory_order_relaxed)
#define SEEN(x) atomic_load_explicit(&(x), memory_order_relaxed)

#define FX_SLOTS 12
_Static_assert(FX_SLOTS == PRISMO_FX_SLOTS, "engine_protocol.h names the rack's size");
#define FX_KNOBS 8
#define FX_NAMES "OFF|REVERB|DELAY|CHORUS|FLANGER|PHASER|COMP|MULTIBAND|EQ|DISTORTION|FILTER|DIMENSION|FREQ SHIFT|UTILITY|CONVOLVE|HALL"
enum { FX_OFF, FX_REVERB, FX_DELAY, FX_CHORUS, FX_FLANGER, FX_PHASER, FX_COMP, FX_MULTIBAND, FX_EQ, FX_DIST,
       FX_FILTER, FX_DIMENSION, FX_SHIFT, FX_UTILITY, FX_CONVOLVE, FX_HALL, FX_TYPES };
#define FX_RV_LINES 8
#define CV_B 256 /* convolution block: also its latency */
#define CV_N (2 * CV_B)
/* A long impulse is taken in two stages: its first 2 x CV_T samples in the small blocks, at once;
 * the rest in blocks of CV_T, each worked out a sixteenth at a time over the CV_T samples before
 * it is due (the tail lies 2 x CV_T back, so there is that long to do it). Twelve seconds then
 * cost a sixth of what four did in small blocks alone (measured: 0.21 s against 1.25 s for six
 * seconds of sound). */
#define CV_T 4096
#define CV_TN (2 * CV_T)
#define CV_TH (CV_T + 1)             /* the half of a real signal's spectrum that is kept */
#define CV_STEPS (CV_T / CV_B)

#define FX_CV_WORK (2 * CV_TN + 4 * CV_TH + 2 * CV_T + 2 * CV_TN)
typedef struct { float b0, b1, b2, a1, a2, z1[2], z2[2]; } fx_bq;
typedef struct {
    int parts, ch;         /* partitions of CV_B; IR channels */
    float *h;              /* ch x parts x (re, im) CV_N */
    float *fdl;            /* 2 x parts x (re, im) CV_N: the input's spectra, newest first */
    int head;              /* where the newest is */
    float in[2][CV_N];     /* the last two input blocks */
    float out[2][CV_B];    /* the block being played */
    int fill;
    float re[CV_N], im[CV_N], accr[CV_N], acci[CV_N];
    int tparts, tuse;      /* the tail: partitions of CV_T past the first 2 x CV_T samples, and how many this job takes */
    float *th;             /* ch x tparts x (re, im) CV_TH */
    float *tfdl;           /* 2 x tparts x (re, im) CV_TH: the input's long spectra, newest first */
    float *twork;          /* tin 2 x CV_TN, tacc 2 x (re, im) CV_TH, tout 2 x CV_T, scratch (re, im) CV_TN */
    int thead, tstep, tjob; /* newest long spectrum; small blocks into this long one; a job under way */
} fx_conv;
typedef struct {
    int type;              /* what the memory holds: a different one starts clean */
    float *mem;
    int memn, w;
    float sr;
    float ph[4];
    float st[80];          /* small states: one-poles, allpasses, followers */
    float dsm[2];          /* smoothed delay times, samples */
    pk_svf svf[12];
    pk_svf mbap[2];        /* MULTIBAND: the top band's phase turn at the low join */
    pk_svf wcut[2][4];     /* WET LO and HI CUT, two stages each, per channel */
    fx_bq bq[4];
    fx_conv *cv;           /* CONVOLVE's impulse response, from load_sample */
    _Atomic float pk;      /* the loudest wet sample of the last call (read by the views) */
} pfx;

/* the same read through a four-point Hermite curve: no dulling of the highs on every pass */
static inline float fx_cubic_read(const float *buf, int n, int w, float d) {
    float r = (float)w - d;
    while (r < 0.f) r += (float)n;
    int i1 = (int)r;
    float t = r - (float)i1;
    int i0 = i1 - 1, i2 = i1 + 1, i3 = i1 + 2;
    if (i0 < 0) i0 += n;
    if (i1 >= n) i1 -= n;
    if (i2 >= n) i2 -= n;
    if (i3 >= n) i3 -= n;
    if (i2 >= n) i2 -= n;
    float y0 = buf[i0], y1 = buf[i1], y2 = buf[i2], y3 = buf[i3];
    float c1 = 0.5f * (y2 - y0), c2 = y0 - 2.5f * y1 + 2.f * y2 - 0.5f * y3, c3 = 0.5f * (y3 - y0) + 1.5f * (y1 - y2);
    return ((c3 * t + c2) * t + c1) * t + y1;
}
static inline float fx_lerp_read(const float *buf, int n, int w, float d) { /* d samples behind w */
    float r = (float)w - d;
    while (r < 0.f) r += (float)n;
    int i0 = (int)r;
    float fr = r - (float)i0;
    int i1 = i0 + 1;
    if (i1 >= n) i1 -= n;
    if (i0 >= n) i0 -= n;
    return buf[i0] + (buf[i1] - buf[i0]) * fr;
}
static inline float fx_db(float db) { return powf(10.f, db / 20.f); }
static inline float fx_onepole_a(float hz, float sr) { return 1.f - expf(-6.2831853f * hz / sr); }
static inline float fx_log(float x, float lo, float hi) { return lo * powf(hi / lo, x < 0.f ? 0.f : (x > 1.f ? 1.f : x)); }

static void fx_bq_set(fx_bq *b, int kind, float hz, float q, float db, float sr) { /* RBJ: 0 peak, 1 low shelf, 2 high shelf */
    float A = powf(10.f, db / 40.f), w = 6.2831853f * fminf(hz, sr * 0.49f) / sr, c = cosf(w), s = sinf(w);
    float al = s / (2.f * fmaxf(q, 0.05f)), b0, b1, b2, a0, a1, a2;
    if (kind == 0) {
        b0 = 1 + al * A, b1 = -2 * c, b2 = 1 - al * A, a0 = 1 + al / A, a1 = -2 * c, a2 = 1 - al / A;
    } else {
        float sq = 2.f * sqrtf(A) * (s / 2.f) * sqrtf(2.f);
        if (kind == 1) {
            b0 = A * ((A + 1) - (A - 1) * c + sq), b1 = 2 * A * ((A - 1) - (A + 1) * c), b2 = A * ((A + 1) - (A - 1) * c - sq);
            a0 = (A + 1) + (A - 1) * c + sq, a1 = -2 * ((A - 1) + (A + 1) * c), a2 = (A + 1) + (A - 1) * c - sq;
        } else {
            b0 = A * ((A + 1) + (A - 1) * c + sq), b1 = -2 * A * ((A - 1) + (A + 1) * c), b2 = A * ((A + 1) + (A - 1) * c - sq);
            a0 = (A + 1) - (A - 1) * c + sq, a1 = 2 * ((A - 1) - (A + 1) * c), a2 = (A + 1) - (A - 1) * c - sq;
        }
    }
    b->b0 = b0 / a0, b->b1 = b1 / a0, b->b2 = b2 / a0, b->a1 = a1 / a0, b->a2 = a2 / a0;
}
static inline float fx_bq_run(fx_bq *b, int ch, float x) { /* transposed direct form II */
    float y = b->b0 * x + b->z1[ch];
    b->z1[ch] = b->b1 * x - b->a1 * y + b->z2[ch];
    b->z2[ch] = b->b2 * x - b->a2 * y;
    return y;
}

static void fx_clear(pfx *f) {
    if (f->mem) memset(f->mem, 0, sizeof(float) * (size_t)f->memn);
    f->w = 0;
    memset(f->ph, 0, sizeof(f->ph));
    memset(f->st, 0, sizeof(f->st));
    f->dsm[0] = f->dsm[1] = 0.f;
    memset(f->svf, 0, sizeof(f->svf));
    memset(f->mbap, 0, sizeof(f->mbap));
    memset(f->wcut, 0, sizeof(f->wcut));
    for (int i = 0; i < 4; i++) memset(f->bq[i].z1, 0, sizeof(f->bq[i].z1)), memset(f->bq[i].z2, 0, sizeof(f->bq[i].z2));
    if (f->cv) {
        memset(f->cv->fdl, 0, sizeof(float) * 2 * (size_t)f->cv->parts * 2 * CV_N);
        memset(f->cv->in, 0, sizeof(f->cv->in));
        memset(f->cv->out, 0, sizeof(f->cv->out));
        f->cv->fill = 0;
        if (f->cv->tparts) {
            memset(f->cv->tfdl, 0, sizeof(float) * 2 * (size_t)f->cv->tparts * 2 * CV_TH);
            memset(f->cv->twork, 0, sizeof(float) * FX_CV_WORK);
            f->cv->thead = f->cv->tstep = f->cv->tjob = 0;
        }
    }
    SHOW(f->pk, 0.f);
}
static int fx_init(pfx *f, float sr) {
    f->sr = sr;
    f->memn = (int)(sr * 4.2f) + 16; /* the longest: two seconds each side of the delay */
    f->mem = (float *)calloc((size_t)f->memn, sizeof(float));
    f->type = -1;
    return f->mem ? 0 : -1;
}
static void fx_conv_free(fx_conv *c) {
    if (!c) return;
    free(c->h);
    free(c->fdl);
    free(c->th);
    free(c->tfdl);
    free(c->twork);
    free(c);
}
static void fx_free(pfx *f) {
    free(f->mem);
    fx_conv_free(f->cv);
    f->mem = NULL, f->cv = NULL;
}

/* An impulse response, made ready for CONVOLVE: at most max_s seconds of it. */
static fx_conv *fx_conv_make(const float *ir, int frames, int ch, float rate, float sr, float max_s) {
    if (ch < 1 || ch > 2 || frames < 2) return NULL;
    int n = (int)((float)frames * sr / rate); /* resampled to our rate */
    int lim = (int)(max_s * sr);
    if (n > lim) n = lim;
    if (n < 1) return NULL;
    fx_conv *c = (fx_conv *)calloc(1, sizeof(fx_conv));
    if (!c) return NULL;
    c->ch = ch;
    const int head = n < 2 * CV_T ? n : 2 * CV_T; /* what the small blocks take */
    c->parts = (head + CV_B - 1) / CV_B;
    c->tparts = n > head ? (n - head + CV_T - 1) / CV_T : 0;
    c->h = (float *)calloc((size_t)ch * c->parts * 2 * CV_N, sizeof(float));
    c->fdl = (float *)calloc((size_t)2 * c->parts * 2 * CV_N, sizeof(float));
    if (c->tparts) {
        c->th = (float *)calloc((size_t)ch * c->tparts * 2 * CV_TH, sizeof(float));
        c->tfdl = (float *)calloc((size_t)2 * c->tparts * 2 * CV_TH, sizeof(float));
        c->twork = (float *)calloc(FX_CV_WORK, sizeof(float));
    }
    if (!c->h || !c->fdl || (c->tparts && (!c->th || !c->tfdl || !c->twork))) {
        fx_conv_free(c);
        return NULL;
    }
    double energy = 0.0;
    for (int k = 0; k < ch; k++)
        for (int i = 0; i < n; i++) {
            float x = (float)i * rate / sr;
            int i0 = (int)x;
            float fr = x - (float)i0, a = ir[(size_t)i0 * ch + k], b = i0 + 1 < frames ? ir[(size_t)(i0 + 1) * ch + k] : 0.f;
            float v = a + (b - a) * fr;
            energy += (double)v * v;
        }
    float norm = energy > 0.0 ? (float)(1.0 / sqrt(energy / ch)) * 0.5f : 1.f; /* about as loud as it went in */
    for (int k = 0; k < ch; k++)
        for (int p = 0; p < c->parts; p++) {
            float *re = c->h + ((size_t)k * c->parts + p) * 2 * CV_N, *im = re + CV_N;
            for (int i = 0; i < CV_B; i++) {
                int at = p * CV_B + i;
                if (at >= n) break;
                float x = (float)at * rate / sr;
                int i0 = (int)x;
                float fr = x - (float)i0, a = ir[(size_t)i0 * ch + k], b = i0 + 1 < frames ? ir[(size_t)(i0 + 1) * ch + k] : 0.f;
                re[i] = (a + (b - a) * fr) * norm;
            }
            wt_fft(re, im, CV_N, 0);
        }
    if (c->tparts) { /* the tail's partitions, each CV_T of the impulse in a frame twice as long */
        float *re = c->twork + 2 * CV_TN + 4 * CV_TH + 2 * CV_T, *im = re + CV_TN;
        for (int k = 0; k < ch; k++)
            for (int p = 0; p < c->tparts; p++) {
                memset(re, 0, sizeof(float) * 2 * CV_TN);
                for (int i = 0; i < CV_T; i++) {
                    int at = head + p * CV_T + i;
                    if (at >= n) break;
                    float x = (float)at * rate / sr;
                    int i0 = (int)x;
                    float fr = x - (float)i0, a = ir[(size_t)i0 * ch + k], b = i0 + 1 < frames ? ir[(size_t)(i0 + 1) * ch + k] : 0.f;
                    re[i] = (a + (b - a) * fr) * norm;
                }
                wt_fft(re, im, CV_TN, 0);
                float *hr = c->th + ((size_t)k * c->tparts + p) * 2 * CV_TH;
                memcpy(hr, re, sizeof(float) * CV_TH);
                memcpy(hr + CV_TH, im, sizeof(float) * CV_TH);
            }
        memset(re, 0, sizeof(float) * 2 * CV_TN);
    }
    return c;
}
/* The tail's share of one small block: take the block in, add what is due, and do a sixteenth of
 * the long block under way. `length` (0-1 of the whole impulse) cuts the tail short too. */
static void fx_conv_tail(fx_conv *c, const float *inl, const float *inr, float *outl, float *outr, float length) {
    float *tin = c->twork, *tacc = tin + 2 * CV_TN, *tout = tacc + 4 * CV_TH, *sre = tout + 2 * CV_T, *sim = sre + CV_TN;
    const int j = c->tstep;
    for (int ch = 0; ch < 2; ch++) {
        memcpy(tin + (size_t)ch * CV_TN + CV_T + j * CV_B, ch ? inr : inl, sizeof(float) * CV_B);
        float *out = ch ? outr : outl;
        const float *due = tout + (size_t)ch * CV_T + j * CV_B;
        for (int i = 0; i < CV_B; i++) out[i] += due[i];
    }
    if (c->tjob) { /* this step's share of the partitions, into the sum */
        const int a = c->tuse * j / CV_STEPS, b = c->tuse * (j + 1) / CV_STEPS;
        for (int ch = 0; ch < 2; ch++) {
            float *ar = tacc + (size_t)ch * 2 * CV_TH, *ai = ar + CV_TH;
            const int hk = c->ch == 2 ? ch : 0;
            for (int p = a; p < b; p++) {
                const float *xr = c->tfdl + ((size_t)ch * c->tparts + (c->thead + p) % c->tparts) * 2 * CV_TH, *xi = xr + CV_TH;
                const float *hr = c->th + ((size_t)hk * c->tparts + p) * 2 * CV_TH, *hi = hr + CV_TH;
                for (int i = 0; i < CV_TH; i++) {
                    ar[i] += xr[i] * hr[i] - xi[i] * hi[i];
                    ai[i] += xr[i] * hi[i] + xi[i] * hr[i];
                }
            }
        }
    }
    if (++c->tstep < CV_STEPS) return;
    c->tstep = 0;
    for (int ch = 0; ch < 2; ch++) { /* the long block is whole: what was summed comes due, and the next begins */
        float *ar = tacc + (size_t)ch * 2 * CV_TH, *ai = ar + CV_TH, *out = tout + (size_t)ch * CV_T;
        if (c->tjob) {
            for (int i = 0; i < CV_TH; i++) sre[i] = ar[i], sim[i] = ai[i];
            for (int i = 1; i < CV_T; i++) sre[CV_TN - i] = ar[i], sim[CV_TN - i] = -ai[i]; /* a real signal's other half */
            wt_fft(sre, sim, CV_TN, 1);
            for (int i = 0; i < CV_T; i++) out[i] = sre[CV_T + i] / (float)CV_TN;
        } else {
            memset(out, 0, sizeof(float) * CV_T);
        }
        memset(ar, 0, sizeof(float) * 2 * CV_TH);
    }
    c->thead = (c->thead + c->tparts - 1) % c->tparts;
    for (int ch = 0; ch < 2; ch++) {
        float *buf = tin + (size_t)ch * CV_TN;
        memcpy(sre, buf, sizeof(float) * CV_TN);
        memset(sim, 0, sizeof(float) * CV_TN);
        wt_fft(sre, sim, CV_TN, 0);
        float *xr = c->tfdl + ((size_t)ch * c->tparts + c->thead) * 2 * CV_TH;
        memcpy(xr, sre, sizeof(float) * CV_TH);
        memcpy(xr + CV_TH, sim, sizeof(float) * CV_TH);
        memmove(buf, buf + CV_T, sizeof(float) * CV_T);
    }
    int use = (int)ceilf(length * (float)(c->parts * CV_B + c->tparts * CV_T) - (float)(c->parts * CV_B)) / CV_T + 1;
    c->tuse = length >= 0.999f ? c->tparts : use < 0 ? 0 : use > c->tparts ? c->tparts : use;
    c->tjob = c->tuse > 0;
}
/* One block of CV_B through the convolution: in[ch] the new block, out[ch] the result. */
static void fx_conv_block(fx_conv *c, const float *inl, const float *inr, float *outl, float *outr, float length) {
    int use = (int)ceilf(length * (float)(c->parts * CV_B + c->tparts * CV_T) / (float)CV_B); /* of the whole impulse */
    if (use < 1) use = 1;
    if (use > c->parts) use = c->parts;
    c->head = (c->head + c->parts - 1) % c->parts;
    for (int ch = 0; ch < 2; ch++) {
        float *buf = c->in[ch];
        memmove(buf, buf + CV_B, sizeof(float) * CV_B);
        memcpy(buf + CV_B, ch ? inr : inl, sizeof(float) * CV_B);
        float *re = c->fdl + ((size_t)ch * c->parts + c->head) * 2 * CV_N, *im = re + CV_N;
        memcpy(re, buf, sizeof(float) * CV_N);
        memset(im, 0, sizeof(float) * CV_N);
        wt_fft(re, im, CV_N, 0);
    }
    for (int ch = 0; ch < 2; ch++) {
        memset(c->accr, 0, sizeof(c->accr));
        memset(c->acci, 0, sizeof(c->acci));
        int hk = c->ch == 2 ? ch : 0;
        for (int p = 0; p < use; p++) {
            const float *xr = c->fdl + ((size_t)ch * c->parts + (c->head + p) % c->parts) * 2 * CV_N, *xi = xr + CV_N;
            const float *hr = c->h + ((size_t)hk * c->parts + p) * 2 * CV_N, *hi = hr + CV_N;
            for (int i = 0; i < CV_N; i++) {
                c->accr[i] += xr[i] * hr[i] - xi[i] * hi[i];
                c->acci[i] += xr[i] * hi[i] + xi[i] * hr[i];
            }
        }
        wt_fft(c->accr, c->acci, CV_N, 1);
        float *out = ch ? outr : outl;
        for (int i = 0; i < CV_B; i++) out[i] = c->accr[CV_B + i] / (float)CV_N; /* overlap-save: the second half */
    }
    if (c->tparts) fx_conv_tail(c, inl, inr, outl, outr, length);
}

/* ---- the effects, each on n stereo frames in place (wet), with knobs k[0..5] ---------------- */
static const float RV_MS[FX_RV_LINES] = {29.7f, 37.1f, 41.1f, 43.7f, 53.3f, 59.9f, 67.7f, 73.1f};
#define RV_BLOOM 12
static const float RV_BLOOM_AT[RV_BLOOM] = {0.06f, 0.13f, 0.21f, 0.29f, 0.36f, 0.45f, 0.53f, 0.61f, 0.70f, 0.77f, 0.86f, 0.95f};
static void fx_reverb(pfx *f, float *x, int n, const float *k) {
    const float sr = f->sr;
    const int line_max = (int)(73.1f * 2.6f * sr / 1000.f) + 4, pre_max = (int)(1.0f * sr);
    float *pre = f->mem; /* 2 x pre_max, then the lines */
    float *lines = f->mem + 2 * pre_max;
    float size = 0.3f + 2.2f * k[0], rt = fx_log(k[1], 0.3f, 20.f);
    float damp = fx_onepole_a(fx_log(1.f - k[2], 800.f, 20000.f), sr), lc = fx_onepole_a(fx_log(k[5], 10.f, 1000.f), sr);
    int pd = (int)(k[3] * 0.25f * sr);
    /* BLOOM (G): the sound keeps going in for up to 0.7 s, as much as the room loses meanwhile, so
     * the tail holds its first level that long before it falls (a bare hall holds 0.2 to 0.4
     * s). Spread over taps a little uneven so they don't ring as one echo */
    const float bloom = 0.7f * k[6] * sr;
    float bw = 0.f;
    if (bloom > 1.f) bw = sqrtf(fminf(13.8f / rt * (bloom / sr) / (float)RV_BLOOM, 1.f));
    float g[FX_RV_LINES], len[FX_RV_LINES];
    for (int i = 0; i < FX_RV_LINES; i++) {
        len[i] = RV_MS[i] * size * sr / 1000.f;
        g[i] = powf(10.f, -3.f * len[i] / (rt * sr));
    }
    float wid = k[4];
    for (int s = 0; s < n; s++) {
        float in[2] = {x[2 * s], x[2 * s + 1]};
        int w = f->w;
        pre[w % pre_max] = in[0];
        pre[pre_max + w % pre_max] = in[1];
        int r = (w - pd) % pre_max;
        if (r < 0) r += pre_max;
        float il = pre[r], ir = pre[pre_max + r];
        if (bw > 0.f)
            for (int j = 0; j < RV_BLOOM; j++) {
                int rb = (w - pd - (int)(bloom * RV_BLOOM_AT[j])) % pre_max;
                if (rb < 0) rb += pre_max;
                il += pre[rb] * bw, ir += pre[pre_max + rb] * bw;
            }
        float o[FX_RV_LINES];
        for (int i = 0; i < FX_RV_LINES; i++) {
            float mod = (i & 1 ? sinf(f->ph[0] * 6.2831853f) : cosf(f->ph[0] * 6.2831853f)) * 6.f * (i < 4);
            o[i] = fx_lerp_read(lines + (size_t)i * line_max, line_max, w % line_max, len[i] + mod) * g[i];
            f->st[i] += (o[i] - f->st[i]) * damp; /* high damping */
            o[i] = f->st[i];
        }
        /* Hadamard: every line feeds every other */
        for (int h = 1; h < FX_RV_LINES; h <<= 1)
            for (int i = 0; i < FX_RV_LINES; i += 2 * h)
                for (int j = i; j < i + h; j++) {
                    float a = o[j], b = o[j + h];
                    o[j] = a + b, o[j + h] = a - b;
                }
        float outl = 0.f, outr = 0.f;
        for (int i = 0; i < FX_RV_LINES; i++) {
            float v = o[i] * 0.35355339f + (i & 1 ? ir : il) * 0.5f;
            lines[(size_t)i * line_max + w % line_max] = v;
            if (i & 1) outr += o[i];
            else outl += o[i];
        }
        outl *= 0.35f, outr *= 0.35f;
        float mid = 0.5f * (outl + outr), side = 0.5f * (outl - outr) * wid * 2.f;
        outl = mid + side, outr = mid - side;
        f->st[8] += (outl - f->st[8]) * lc;
        f->st[9] += (outr - f->st[9]) * lc;
        x[2 * s] = outl - f->st[8];
        x[2 * s + 1] = outr - f->st[9];
        f->w = w + 1 >= (1 << 30) ? 0 : w + 1;
        f->ph[0] += 0.7f / sr;
        if (f->ph[0] >= 1.f) f->ph[0] -= 1.f;
    }
}
/* HALL: a big room, built to start with the sound and hold before it falls.
 *  - The sound is smeared through four short allpasses (flat, only spread in time) and heard
 *    at once: the room begins with the note, not one line's length after it.
 *  - The smear also feeds an eight-line network (Hadamard mixed), through BLOOM's taps if set.
 *  - Each line's highs (above 800 Hz) fade at a pace of their own, DAMP adding to it however
 *    long the room rings, and its lows (under LO-DAMP) die in a third of the decay; no fixed
 *    low-pass every pass, so long tails stay open.
 *  - Every line drifts on a slow wobble of its own (a spin), read through a cubic so
 *    the drift doesn't dull it: the tail turns to a wash rather than ringing on fixed notes.
 * Knobs: A size (onset 30-60 ms, line lengths), B decay (0.3-20 s), C damp, D pre-delay
 * (0-250 ms), E width (half as is), F lo-damp (10 Hz-20 kHz), G bloom (0-0.7 s).
 * Measured against a reference hall's impulse response: its wet starts at about
 * the source's level, holds for a few hundred ms, thins under its Freq and darkens with FreqB. */
static const float HL_MS[FX_RV_LINES] = {31.3f, 36.7f, 41.9f, 46.1f, 52.7f, 58.3f, 64.9f, 71.3f};
static const float HL_AP_MS[2][4] = {{4.71f, 3.59f, 12.73f, 9.31f}, {5.03f, 3.37f, 11.89f, 9.77f}};
#define HL_AP_N 1024
#ifndef HL_MOD_N
#define HL_MOD_N 8      /* lines that drift */
#define HL_MOD_D 32.f   /* by this many samples at 48 kHz (0.7 ms) */
#define HL_MOD_HZ 0.5f  /* the slowest line's wobble; the others up to 1.3 Hz */
#endif
#ifndef HL_MOD_SMALL
#define HL_MOD_SMALL 4.f  /* a small room drifts this much further at Size 0 (a small hall is a wash) */
#define HL_MOD_SMALL_HZ 8.f /* and this much faster; fading out by SIZE 20 */
#endif
#define HL_DAMP 0.64f   /* DAMP at full: the highs lose 60 dB this much sooner per second (measured) */
#define HL_AP_G 0.7f
#define HL_TAIL 0.35f
#define HL_EARLY 0.6f
#define HL_DIRECT 0.0f  /* the sound itself, undiffused (held chords say none) */
#define HL_SHELF_HZ 800.f
#define HL_EARLY_SIDE 0.3f
#define HL_LOW_RT 0.3f   /* below LO-DAMP the room dies in this much of its decay (a hall is thin under its low cut) */
static void fx_hall(pfx *f, float *x, int n, const float *k) {
    const float sr = f->sr;
    const int line_max = (int)(71.3f * 1.9f * sr / 1000.f) + 16, pre_max = (int)(1.0f * sr);
    float *pre = f->mem;                                   /* 2 x pre_max */
    float *lines = f->mem + 2 * pre_max;                   /* 8 x line_max */
    float *ap = lines + (size_t)FX_RV_LINES * line_max;    /* 2 x 4 x HL_AP_N */
    const float size = 0.95f + 0.9f * k[0], rt = fx_log(k[1], 0.3f, 20.f);
    const float rt_hi = 1.f / (1.f / rt + HL_DAMP * k[2]); /* the highs fade at a pace of their own, however long the room */
    const float lc = fx_onepole_a(20.f, sr), lo = fx_onepole_a(fx_log(k[5], 10.f, 20000.f), sr);
    const int pd = (int)(k[3] * 0.25f * sr);
    const float bloom = 0.7f * k[6] * sr;
    float bw = 0.f;
    if (bloom > 1.f) bw = sqrtf(fminf(13.8f / rt * (bloom / sr) / (float)RV_BLOOM, 1.f));
    float g[FX_RV_LINES], hr[FX_RV_LINES], lr[FX_RV_LINES], len[FX_RV_LINES];
    const float shelf = fx_onepole_a(HL_SHELF_HZ, sr);
    for (int i = 0; i < FX_RV_LINES; i++) {
        len[i] = HL_MS[i] * size * sr / 1000.f;
        float glo = powf(10.f, -3.f * len[i] / (rt * sr)), ghi = powf(10.f, -3.f * len[i] / (rt_hi * sr));
        float glw = powf(10.f, -3.f * len[i] / (rt * HL_LOW_RT * sr));
        g[i] = glo, hr[i] = ghi / glo, lr[i] = glw / glo; /* shelves: hr of it above 800 Hz, lr below LO-DAMP */
    }
    int apd[2][4], li[FX_RV_LINES];
    for (int i = 0; i < FX_RV_LINES; i++) li[i] = (int)(len[i] + 0.5f);
    for (int c = 0; c < 2; c++)
        for (int j = 0; j < 4; j++) apd[c][j] = (int)(HL_AP_MS[c][j] * sr / 1000.f);
    const float wid = k[4], small = fmaxf(0.f, 1.f - 5.f * k[0]);
    const float mdep = HL_MOD_D * (1.f + HL_MOD_SMALL * small) * sr / 48000.f, mhz = HL_MOD_HZ * (1.f + (HL_MOD_SMALL_HZ - 1.f) * small);
    for (int s = 0; s < n; s++) {
        int w = f->w;
        pre[w % pre_max] = x[2 * s];
        pre[pre_max + w % pre_max] = x[2 * s + 1];
        float dif[2], dir[2];
        for (int c = 0; c < 2; c++) {
            int r = (w - pd) % pre_max;
            if (r < 0) r += pre_max;
            float v = pre[c * pre_max + r];
            dir[c] = v;
            for (int j = 0; j < 4; j++) { /* allpass: flat, only smeared */
                float *b = ap + (size_t)(c * 4 + j) * HL_AP_N;
                float d = b[(w - apd[c][j]) & (HL_AP_N - 1)];
                float y = d - HL_AP_G * v;
                b[w & (HL_AP_N - 1)] = v + HL_AP_G * y;
                v = y;
            }
            dif[c] = v;
        }
        float il = dif[0], ir = dif[1];
        if (bw > 0.f)
            for (int j = 0; j < RV_BLOOM; j++) {
                int rb = (w - pd - (int)(bloom * RV_BLOOM_AT[j])) % pre_max;
                if (rb < 0) rb += pre_max;
                il += pre[rb] * bw, ir += pre[pre_max + rb] * bw;
            }
        float o[FX_RV_LINES];
        for (int i = 0; i < FX_RV_LINES; i++) {
            float v; /* only two lines drift: a fractional read dulls the highs a little every pass */
            if (i < HL_MOD_N) { /* each line drifts on a slow wobble of its own (a spin) */
                float *ph = &f->st[20 + i];
                *ph += mhz * (1.f + 0.23f * i) / sr;
                if (*ph >= 1.f) *ph -= 1.f;
                v = fx_cubic_read(lines + (size_t)i * line_max, line_max, w % line_max, len[i] + sinf((*ph + 0.13f * i) * 6.2831853f) * mdep);
            }
            else {
                int r = (w - li[i]) % line_max;
                if (r < 0) r += line_max;
                v = lines[(size_t)i * line_max + r];
            }
            f->st[i] += (v - f->st[i]) * shelf;
            f->st[10 + i] += (v - f->st[10 + i]) * lo;
            o[i] = (hr[i] * (v - f->st[i]) + (f->st[i] - f->st[10 + i]) + lr[i] * f->st[10 + i]) * g[i];
        }
        for (int h = 1; h < FX_RV_LINES; h <<= 1)
            for (int i = 0; i < FX_RV_LINES; i += 2 * h)
                for (int j = i; j < i + h; j++) {
                    float p = o[j], q = o[j + h];
                    o[j] = p + q, o[j + h] = p - q;
                }
        float outl = 0.f, outr = 0.f;
        for (int i = 0; i < FX_RV_LINES; i++) {
            lines[(size_t)i * line_max + w % line_max] = o[i] * 0.35355339f + (i & 1 ? ir : il) * 0.5f;
            if (i & 1) outr += o[i];
            else outl += o[i];
        }
        float em = 0.5f * (dif[0] + dif[1]), es = 0.5f * (dif[0] - dif[1]) * HL_EARLY_SIDE; /* the start mostly in the middle */
        outl = outl * HL_TAIL + dir[0] * HL_DIRECT + (em + es) * HL_EARLY, outr = outr * HL_TAIL + dir[1] * HL_DIRECT + (em - es) * HL_EARLY;
        float mid = 0.5f * (outl + outr), side = 0.5f * (outl - outr) * wid * 2.f;
        outl = mid + side, outr = mid - side;
        f->st[8] += (outl - f->st[8]) * lc;
        f->st[9] += (outr - f->st[9]) * lc;
        x[2 * s] = outl - f->st[8];
        x[2 * s + 1] = outr - f->st[9];
        f->w = w + 1 >= (1 << 30) ? 0 : w + 1;
        f->ph[0] += HL_MOD_HZ / sr;
        if (f->ph[0] >= 1.f) f->ph[0] -= 1.f;
    }
}
/* DELAY. The slot's WET LO and HI CUT are, for a delay, a band inside the loop: one gentle
 * band-pass (6 dB an octave either side, whole between the two) that every repeat goes through
 * again, so echoes thin as they go rather than being cut once (as tape and analog delays do). */
static void fx_delay(pfx *f, float *x, int n, const float *k, float bpm, float wlo, float whi) {
    const float sr = f->sr;
    const int max = (int)(2.05f * sr);
    float *buf = f->mem; /* 2 x max */
    float tl = fx_log(k[0], 1.f, 2000.f), tr = fx_log(k[1], 1.f, 2000.f);
    int sync = (int)(k[5] * (PK_DIVISION_COUNT - 1) + 0.5f);
    if (sync > 0) {
        tl = fminf(2000.f, 60000.f / (bpm > 0.f ? bpm : 120.f) * pk_division_beats[sync]);
        tr = tl * (0.5f + k[1]);
    }
    /* TONE right up is open: the one-pole at 20 kHz still took 4 dB off 10 kHz every repeat */
    float fb = fminf(k[2] * 1.1f, 0.98f), tone = k[3] > 0.995f ? 1.f : fx_onepole_a(fx_log(k[3], 200.f, 20000.f), sr), lc = fx_onepole_a(60.f, sr);
    int mode = k[4] < 0.33f ? 0 : (k[4] < 0.66f ? 1 : 2);
    float want[2] = {fminf(tl, 2000.f) * sr / 1000.f, fminf(tr, 2000.f) * sr / 1000.f};
    if (mode == 2) want[1] = want[0];
    if (f->dsm[0] == 0.f) f->dsm[0] = want[0], f->dsm[1] = want[1];
    /* sides of different lengths fade together: the longer one loses more a repeat (a side half as
     * long again loses 12 dB a repeat to the other's 8) */
    float least = fmaxf(fminf(want[0], want[1]), 1.f);
    float fbs[2] = {powf(fb, want[0] / least), powf(fb, want[1] / least)};
    wlo = fmaxf(20.f, fminf(wlo, 20000.f)), whi = fmaxf(wlo, fminf(whi, 20000.f));
    const int banded = wlo > 20.5f || whi < 19900.f;
    const float bg = pk_svf_g(sqrtf(wlo * whi), sr), bk = sqrtf(whi / wlo); /* centre, and 1 / Q */
    for (int s = 0; s < n; s++) {
        f->dsm[0] += (want[0] - f->dsm[0]) * 0.0005f;
        f->dsm[1] += (want[1] - f->dsm[1]) * 0.0005f;
        float d[2];
        for (int c = 0; c < 2; c++) {
            /* settled, it reads whole samples: between two, the straight line took up to 6 dB off
             * the top every repeat. Only a moving time reads between */
            float at = fabsf(want[c] - f->dsm[c]) < 0.02f ? roundf(f->dsm[c]) : f->dsm[c];
            d[c] = fx_lerp_read(buf + (size_t)c * max, max, f->w, at);
            if (mode == 1 && c == 1) continue; /* ping-pong's right is the left's echo again, untouched */
            f->st[c] += (d[c] - f->st[c]) * tone;
            f->st[2 + c] += (f->st[c] - f->st[2 + c]) * lc;
            d[c] = f->st[c] - f->st[2 + c];
            if (banded) {
                float band, high;
                pk_svf_run(&f->wcut[c][0], d[c], bg, bk, &band, &high);
                d[c] = band * bk;
            }
        }
        float in[2] = {x[2 * s], x[2 * s + 1]};
        if (mode == 1) {
            /* ping-pong: one loop round both sides. In to the left; the right repeats the left as
             * loud, and FEEDBACK, TONE and the band are taken once a round trip (so left and
             * right echoes come in equal pairs) */
            buf[f->w] = 0.5f * (in[0] + in[1]) + d[1] * fb;
            buf[max + f->w] = d[0];
        } else if (mode == 2) {
            float m = 0.5f * (in[0] + in[1]);
            buf[f->w] = buf[max + f->w] = m + 0.5f * (d[0] + d[1]) * fb;
        } else {
            buf[f->w] = in[0] + d[0] * fbs[0];
            buf[max + f->w] = in[1] + d[1] * fbs[1];
        }
        x[2 * s] = d[0], x[2 * s + 1] = d[1];
        if (++f->w >= max) f->w = 0;
    }
}
/* chorus, flanger and dimension: copies read from a short buffer at moving times */
static void fx_mod_delay(pfx *f, float *x, int n, int voices, float base_ms, float depth_ms, float hz, float fb,
                         float tone_hz, float width, float stereo_phase) {
    const float sr = f->sr;
    const int max = (int)(0.06f * sr) + 4;
    float *buf = f->mem;
    /* TONE: a two-pole low-pass with a little lift at its corner (12 dB an octave above it:
     * 7, 20 and 32 dB down at 1.3, 2.4 and 4.8 kHz with it at 1 kHz); right up it is out of the way. The lift is why FEEDBACK is held under 0.73 with it in */
    const int toned = tone_hz < 19900.f;
    const float tg = pk_svf_g(fminf(tone_hz, 0.45f * sr), sr), tk = 0.83f;
    if (toned) fb = fmaxf(-0.73f, fminf(fb, 0.73f));
    for (int s = 0; s < n; s++) {
        float out[2] = {0.f, 0.f};
        for (int c = 0; c < 2; c++) {
            float acc = 0.f;
            for (int v = 0; v < voices; v++) {
                float ph = f->ph[0] + (float)v / (float)voices + (c ? stereo_phase : 0.f);
                float d = (base_ms + depth_ms * 0.5f * (1.f + sinf(6.2831853f * ph))) * sr / 1000.f;
                acc += fx_lerp_read(buf + (size_t)c * max, max, f->w, fmaxf(1.f, fminf(d, (float)max - 2.f)));
            }
            acc /= (float)voices;
            out[c] = toned ? pk_svf_run(&f->svf[c], acc, tg, tk, NULL, NULL) : acc;
        }
        for (int c = 0; c < 2; c++) buf[(size_t)c * max + f->w] = x[2 * s + c] + out[c] * fb;
        float mid = 0.5f * (out[0] + out[1]), side = 0.5f * (out[0] - out[1]) * width;
        x[2 * s] = mid + side, x[2 * s + 1] = mid - side;
        if (++f->w >= max) f->w = 0;
        f->ph[0] += hz / sr;
        if (f->ph[0] >= 1.f) f->ph[0] -= 1.f;
    }
}
/* DIMENSION: the sound kept whole in the middle, with the difference of two short delays swinging
 * against each other (half a cycle apart) added to one side and taken from the other, so it
 * widens without hollowing out and sums back to the dry in mono. A size (3-30 ms), B rate, C
 * depth, E width (the side's share). */
static void fx_dimension(pfx *f, float *x, int n, const float *k) {
    const float sr = f->sr;
    const int max = (int)(0.06f * sr) + 4;
    float *buf = f->mem;
    float base = 3.f + 27.f * k[0], depth = 0.2f + 3.f * k[2], hz = fx_log(k[1], 0.05f, 2.f), w = k[4];
    float lp = fx_onepole_a(6000.f, sr);
    for (int s = 0; s < n; s++) {
        float m = 0.5f * (x[2 * s] + x[2 * s + 1]);
        buf[f->w] = m;
        float d[2];
        for (int c = 0; c < 2; c++) {
            float ph = f->ph[0] + (c ? 0.5f : 0.f);
            float at = (base + depth * 0.5f * (1.f + sinf(6.2831853f * ph))) * sr / 1000.f;
            d[c] = fx_lerp_read(buf, max, f->w, fmaxf(1.f, fminf(at, (float)max - 2.f)));
        }
        f->st[0] += (d[0] - d[1] - f->st[0]) * lp; /* the swing, a little darkened */
        float side = f->st[0] * w;
        x[2 * s] += side, x[2 * s + 1] -= side;
        if (++f->w >= max) f->w = 0;
        f->ph[0] += hz / sr;
        if (f->ph[0] >= 1.f) f->ph[0] -= 1.f;
    }
}
static void fx_phaser(pfx *f, float *x, int n, const float *k) {
    const float sr = f->sr;
    float hz = fx_log(k[0], 0.02f, 10.f), depth = k[1], fb = k[2] * 0.9f, centre = fx_log(k[3], 100.f, 8000.f);
    int stages = 2 + 2 * (int)(k[4] * 15.f + 0.5f); /* 2 to 32 first-order allpasses: a notch for every two */
    for (int s = 0; s < n; s++) {
        for (int c = 0; c < 2; c++) {
            float ph = f->ph[0] + (c ? k[5] * 0.5f : 0.f);
            float fc = centre * powf(2.f, depth * 2.f * sinf(6.2831853f * ph));
            float t = tanf(3.14159265f * fminf(fc, sr * 0.45f) / sr), a = (t - 1.f) / (t + 1.f);
            float y = x[2 * s + c] + f->st[64 + c] * fb;
            for (int i = 0; i < stages; i++) { /* first-order allpasses */
                float *z = &f->st[c * 32 + i];
                float o = a * y + *z;
                *z = y - a * o;
                y = o;
            }
            f->st[64 + c] = y;
            x[2 * s + c] = y;
        }
        f->ph[0] += hz / sr;
        if (f->ph[0] >= 1.f) f->ph[0] -= 1.f;
    }
}
static void fx_comp(pfx *f, float *x, int n, const float *k) {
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
/* Three bands that sum back to the sound when their gains agree: fourth-order splits (two Butterworth
 * stages each way, which stay in phase with each other across the join), the top band passed through
 * the low split's phase turn so all three line up. Taking a band away from the whole instead left a
 * bump an octave wide at each join whenever the gains differed (+6 dB at 1.4-2.8 kHz). */
#define MB_F1 120.f
#define MB_F2 2500.f
#define MB_OVER 8.f   /* dB over THRESH the upward lift starts from */
#define MB_LIFT 12.f
static const float MB_SOONER[3] = {7.f, 0.f, 5.5f}; /* dB the low and top bands clamp ahead of the middle */
static void fx_multiband(pfx *f, float *x, int n, const float *k, float wlo, float whi) {
    const float sr = f->sr;
    /* the slot's WET LO and HI CUT move the joins (left at their ends: 120 Hz and 2.5 kHz) */
    float f1 = wlo > 20.5f ? fminf(wlo, 8000.f) : MB_F1, f2 = whi < 19900.f ? fmaxf(whi, 40.f) : MB_F2;
    if (f2 < f1 * 1.5f) f2 = f1 * 1.5f;
    float g1 = pk_svf_g(f1, sr), g2 = pk_svf_g(fminf(f2, 0.45f * sr), sr), kk = 1.41421356f;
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
            float under = pk_svf_run(&f->svf[2 + c], pk_svf_run(&f->svf[c], in, g2, kk, NULL, &h1), g2, kk, NULL, NULL);
            pk_svf_run(&f->svf[4 + c], h1, g2, kk, NULL, &h2);                     /* above the top join */
            float lo = pk_svf_run(&f->svf[8 + c], pk_svf_run(&f->svf[6 + c], under, g1, kk, NULL, &h1), g1, kk, NULL, NULL);
            pk_svf_run(&f->svf[10 + c], h1, g1, kk, NULL, &hp);                    /* between the joins */
            float mid = hp;
            float lp = pk_svf_run(&f->mbap[c], h2, g1, kk, &bp, &hp);              /* the low join's turn */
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
static void fx_eq(pfx *f, float *x, int n, const float *k) {
    float f1 = fx_log(k[0], 20.f, 20000.f), f2 = fx_log(k[3], 20.f, 20000.f);
    fx_bq_set(&f->bq[0], k[2] < 0.02f ? 1 : 0, f1, fx_log(k[2], 0.1f, 10.f), (k[1] - 0.5f) * 48.f, f->sr);
    fx_bq_set(&f->bq[1], k[5] < 0.02f ? 2 : 0, f2, fx_log(k[5], 0.1f, 10.f), (k[4] - 0.5f) * 48.f, f->sr);
    for (int s = 0; s < n; s++)
        for (int c = 0; c < 2; c++) x[2 * s + c] = fx_bq_run(&f->bq[1], c, fx_bq_run(&f->bq[0], c, x[2 * s + c]));
}
static inline float fx_shape(int mode, float v, float bias) {
    v += bias;
    switch (mode) {
    case 0: return pk_soft(v) - pk_soft(bias);                            /* tube */
    case 1: return v / (1.f + fabsf(v)) - bias / (1.f + fabsf(bias));    /* soft */
    case 2: return fmaxf(-1.f, fminf(1.f, v)) - fmaxf(-1.f, fminf(1.f, bias)); /* hard */
    case 3: return (v > 0.f ? 1.f - expf(-v) : -0.4f * (1.f - expf(v))); /* diode */
    case 4: {                                                            /* linear fold */
        float t = fmodf(fabsf(v + 1.f), 4.f);
        return (t < 2.f ? t - 1.f : 3.f - t);
    }
    case 5: return sinf(v * 1.5707963f);                                 /* sine fold */
    case 6: return v > 0.f ? pk_soft(v) : 0.5f * pk_soft(2.f * v);      /* asym: the low side clips at half */
    case 7: return v;                                                    /* crush: by rate, below */
    default: return v;                                                   /* bits: below */
    }
}
#define DIST_LP_K 0.65f   /* the SVF's damping: about 4 dB up at the corner */
static void fx_dist(pfx *f, float *x, int n, const float *k) {
    const float sr = f->sr;
    float drive = fx_db(36.f * k[0]);
    int mode = (int)(k[1] * 8.f + 0.5f);
    float lc = k[2] < 0.01f ? 0.f : fx_onepole_a(fx_log(k[2], 20.f, 2000.f), sr);
    float tone = k[3] > 0.99f ? 1.f : fx_onepole_a(fx_log(k[3], 500.f, 20000.f), sr);
    float bias = (k[4] - 0.5f) * 0.8f, outg = fx_db((k[5] - 0.667f) * 36.f) / sqrtf(drive);
    int hold = mode == 7 ? 1 + (int)(k[0] * 40.f) : 1;
    /* G, H: a tone filter, a low-pass of 12 dB an octave with a small lift (4 dB) at its
     * corner, before the shaper or after it */
    const int lp = k[6] > 0.f, post = k[7] >= 0.5f;
    const float lg = lp ? pk_svf_g(fx_log(k[6], 20.f, 20000.f), sr) : 0.f;
    float steps = powf(2.f, 2.f + (1.f - k[0]) * 12.f);
    for (int s = 0; s < n; s++)
        for (int c = 0; c < 2; c++) {
            float v = x[2 * s + c], band, high;
            if (lc > 0.f) {
                f->st[c] += (v - f->st[c]) * lc;
                v -= f->st[c];
            }
            if (lp && !post) v = pk_svf_run(&f->svf[c], v, lg, DIST_LP_K, &band, &high);
            float y;
            if (mode == 7) { /* crush: hold every `hold` samples */
                if (((int)f->st[10]) % hold == 0) f->st[4 + c] = v;
                y = f->st[4 + c] * sqrtf(drive);
            } else if (mode == 8) {
                y = roundf(v * steps) / steps * sqrtf(drive);
            } else {
                y = fx_shape(mode, v * drive, bias);
            }
            f->st[2 + c] += (y - f->st[2 + c]) * tone;
            y = f->st[2 + c];
            if (lp && post) y = pk_svf_run(&f->svf[c], y, lg, DIST_LP_K, &band, &high);
            x[2 * s + c] = y * outg;
            if (c == 1) f->st[10] += 1.f;
        }
    if (f->st[10] > 1e6f) f->st[10] = 0.f;
}
static void fx_filter(pfx *f, float *x, int n, const float *k) {
    int type = (int)(k[0] * 3.f + 0.5f);
    float fc = fx_log(k[1], 20.f, 20000.f);
    float g = pk_svf_g(fc, f->sr), kk = pk_svf_k(k[2] * 0.95f), drive = 1.f + 7.f * k[3];
    /* SLOPE (E): below a quarter, a gentle 6 dB an octave for LOW and HIGH (one pole each side) */
    const int gentle = k[4] < 0.25f && (type == 0 || type == 2);
    const float a = 1.f - expf(-6.2831853f * fc / f->sr);
    for (int s = 0; s < n; s++)
        for (int c = 0; c < 2; c++) {
            float in = k[3] > 0.f ? pk_soft(x[2 * s + c] * drive) / sqrtf(drive) : x[2 * s + c], band, high;
            if (gentle) {
                f->st[c] += a * (in - f->st[c]);
                x[2 * s + c] = type == 0 ? f->st[c] : in - f->st[c];
                continue;
            }
            float low = pk_svf_run(&f->svf[c], in, g, kk, &band, &high);
            x[2 * s + c] = type == 0 ? low : type == 1 ? band : type == 2 ? high : low + high;
        }
}
/* the Hilbert pair: two chains of allpasses, 90 degrees apart over the audio band (Niemitalo's) */
static const float HB_A[4] = {0.6923878f, 0.9360654322959f, 0.9882295226860f, 0.9987488452737f};
static const float HB_B[4] = {0.4021921162426f, 0.8561710882420f, 0.9722909545651f, 0.9952884791278f};
static inline float fx_hb(float a, float x, float *s) { /* y = a^2 (x + y[-2]) - x[-2]; s: x1 x2 y1 y2 */
    float y = a * a * (x + s[3]) - s[1];
    s[1] = s[0], s[0] = x, s[3] = s[2], s[2] = y;
    return y;
}
static void fx_shift(pfx *f, float *x, int n, const float *k) {
    const float sr = f->sr;
    float a = (k[0] - 0.5f) * 2.f, hz = (a < 0.f ? -1.f : 1.f) * 2000.f * a * a, fb = k[1] * 0.9f;
    for (int s = 0; s < n; s++)
        for (int c = 0; c < 2; c++) {
            float *st = f->mem + c * 40; /* 8 sections x 4, the one-sample delay, the feedback */
            float shift = c ? hz * (1.f - 2.f * k[2]) : hz;
            float in = x[2 * s + c] + st[34] * fb, re = in, im = in;
            for (int i = 0; i < 4; i++) {
                re = fx_hb(HB_A[i], re, st + 4 * i);
                im = fx_hb(HB_B[i], im, st + 16 + 4 * i);
            }
            float d = st[33];
            st[33] = re;
            float ph = f->ph[c];
            float y = d * cosf(6.2831853f * ph) - im * sinf(6.2831853f * ph);
            st[34] = y;
            x[2 * s + c] = y;
            ph += shift / sr;
            f->ph[c] = ph - floorf(ph);
        }
}
static void fx_utility(pfx *f, float *x, int n, const float *k) {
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
static void fx_convolve(pfx *f, float *x, int n, const float *k) {
    fx_conv *c = f->cv;
    float lc = fx_onepole_a(fx_log(k[2], 10.f, 2000.f), f->sr), hc = fx_onepole_a(fx_log(k[3], 500.f, 20000.f), f->sr);
    for (int s = 0; s < n; s++) {
        float *inbuf = f->mem; /* 2 x CV_B gathered, then played back from c->out */
        inbuf[c->fill] = x[2 * s];
        inbuf[CV_B + c->fill] = x[2 * s + 1];
        float l = c->out[0][c->fill], r = c->out[1][c->fill];
        if (++c->fill == CV_B) {
            fx_conv_block(c, inbuf, inbuf + CV_B, c->out[0], c->out[1], k[0] < 0.01f ? 0.01f : k[0]);
            c->fill = 0;
        }
        f->st[0] += (l - f->st[0]) * hc, f->st[1] += (r - f->st[1]) * hc;
        l = f->st[0], r = f->st[1];
        f->st[2] += (l - f->st[2]) * lc, f->st[3] += (r - f->st[3]) * lc;
        l -= f->st[2], r -= f->st[3];
        float mid = 0.5f * (l + r), side = 0.5f * (l - r) * k[4] * 2.f;
        x[2 * s] = mid + side, x[2 * s + 1] = mid - side;
    }
}

/* The slot's effect on n frames of io (stereo, in place): dry blended with wet by mix. */
static void fx_run(pfx *f, int type, float *io, float *wet, int n, const float *k, float mix, float bpm, float wlo, float whi) {
    if (type != f->type) {
        fx_clear(f);
        f->type = type;
    }
    if (type <= FX_OFF || type >= FX_TYPES || mix <= 0.f) return;
    memcpy(wet, io, sizeof(float) * 2 * (size_t)n);
    switch (type) {
    case FX_REVERB: fx_reverb(f, wet, n, k); break;
    case FX_HALL: fx_hall(f, wet, n, k); break;
    case FX_DELAY: fx_delay(f, wet, n, k, bpm, wlo, whi); break;
    case FX_CHORUS:
        fx_mod_delay(f, wet, n, 2, 1.f + 29.f * k[2], 8.f * k[1], fx_log(k[0], 0.05f, 5.f), k[3] * 0.9f,
                     fx_log(k[4], 500.f, 20000.f), k[5] * 2.f, 0.25f);
        break;
    case FX_FLANGER:
        fx_mod_delay(f, wet, n, 1, 0.1f + 9.9f * k[3], 5.f * k[1], fx_log(k[0], 0.02f, 5.f), (k[2] - 0.5f) * 1.9f,
                     20000.f, 1.f, k[4] * 0.5f);
        break;
    case FX_PHASER: fx_phaser(f, wet, n, k); break;
    case FX_COMP: fx_comp(f, wet, n, k); break;
    case FX_MULTIBAND: fx_multiband(f, wet, n, k, wlo, whi); break;
    case FX_EQ: fx_eq(f, wet, n, k); break;
    case FX_DIST: fx_dist(f, wet, n, k); break;
    case FX_FILTER: fx_filter(f, wet, n, k); break;
    case FX_DIMENSION:
        fx_dimension(f, wet, n, k);
        break;
    case FX_SHIFT: fx_shift(f, wet, n, k); break;
    case FX_UTILITY: fx_utility(f, wet, n, k); break;
    case FX_CONVOLVE:
        if (f->cv) fx_convolve(f, wet, n, k);
        else fx_reverb(f, wet, n, k);
        break;
    default: break;
    }
    /* WET LO and HI CUT: the wet alone, 24 dB an octave (a delay takes them inside its loop instead,
     * a multiband as where its bands join) */
    if (type != FX_DELAY && type != FX_MULTIBAND && (wlo > 20.5f || whi < 19900.f)) {
        float glo = pk_svf_g(wlo, f->sr), ghi = pk_svf_g(whi, f->sr), kq = 1.41421356f, band, high;
        for (int i = 0; i < n; i++)
            for (int c = 0; c < 2; c++) {
                float x = wet[2 * i + c];
                if (wlo > 20.5f)
                    for (int st = 0; st < 2; st++) pk_svf_run(&f->wcut[c][st], x, glo, kq, &band, &high), x = high;
                if (whi < 19900.f)
                    for (int st = 2; st < 4; st++) x = pk_svf_run(&f->wcut[c][st], x, ghi, kq, &band, &high);
                wet[2 * i + c] = x;
            }
    }
    /* time effects keep the dry sound whole up to half MIX, then fade it (the wet rises to full by
     * then): an echo or a room around the sound, not instead of it; the rest crossfade */
    int space = type == FX_REVERB || type == FX_HALL || type == FX_DELAY || type == FX_CHORUS || type == FX_FLANGER ||
                type == FX_PHASER || type == FX_DIMENSION || type == FX_SHIFT || type == FX_CONVOLVE;
    float dg = space ? fminf(1.f, 2.f * (1.f - mix)) : 1.f - mix, wg = space ? fminf(1.f, 2.f * mix) : mix;
    float pk = 0.f;
    for (int i = 0; i < 2 * n; i++) {
        float w = wet[i];
        if (!(w == w) || w > 1e6f || w < -1e6f) { /* blown up: start over rather than scream */
            fx_clear(f);
            return;
        }
        if (fabsf(w) > pk) pk = fabsf(w);
        io[i] = io[i] * dg + w * wg;
    }
    SHOW(f->pk, pk);
}

#endif
