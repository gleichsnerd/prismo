/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* fx/convolve.c -- CONVOLVE: partitioned convolution with a loaded impulse response */
#include "fx/fx.h"
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wunused-function"
#include "pk_table.h" /* wt_fft */
#pragma GCC diagnostic pop

/* An impulse response, made ready for CONVOLVE: at most max_s seconds of it. */
fx_conv *pe_fx_conv_make(const float *ir, int frames, int ch, float rate, float sr, float max_s) {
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
        pe_fx_conv_free(c);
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
void pe_fx_convolve(pfx *f, float *x, int n, const float *k) {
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
