/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* fx/hall.c -- HALL: a diffuse, drifting hall */
#include "fx/fx.h"
#include "dsp/simd.h"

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
#if PE_SIMD
/* The same hall, a run of samples at a time: every delay in it is far longer than a run, so nothing in
 * a run waits on anything else in it. Lines are read, faded, mixed and written four samples (or four
 * lines) at once, and the drift is a straight line across a run rather than a sine a sample: it turns
 * at a few Hz, so over 32 samples the two are the same to a thousandth of a sample. */
#define HL_RUN 32
static inline int hl_back(int w, int d, int n) { /* where d samples ago is, in a ring of n */
    int r = (w - d) % n;
    return r < 0 ? r + n : r;
}
static inline void hl_take(const float *ring, int n, int at, float *out, int count) { /* count samples on from at */
    const int first = count < n - at ? count : n - at;
    memcpy(out, ring + at, sizeof(float) * (size_t)first);
    if (first < count) memcpy(out + first, ring, sizeof(float) * (size_t)(count - first));
}
static inline void hl_put(float *ring, int n, int at, const float *in, int count) {
    const int first = count < n - at ? count : n - at;
    memcpy(ring + at, in, sizeof(float) * (size_t)first);
    if (first < count) memcpy(ring, in + first, sizeof(float) * (size_t)(count - first));
}
/* a line's next run, its delay going from d0 to d1 (as fx_cubic_read, one sample after another) */
static inline void hl_drift(const float *ring, int n, int w, float d0, float d1, float *out, int count) {
    float got[2 * HL_RUN];
    const float far = d0 > d1 ? d0 : d1;
    const int back = (int)far + 3;                       /* got[0] is this long before w */
    const float step = (d1 - d0) / (float)count, base = (float)back - d0;
    /* a delay that shrinks reads faster than it's played: a small hall's by up to a fifth, so 50 at most */
    const int need = (int)(base + (float)(count - 1) * (1.f - step)) + 4;
    hl_take(ring, n, hl_back(w, back, n), got, need < back ? need : back);
    const v4f half = v4f_splat(.5f), two = v4f_splat(2.f), c25 = v4f_splat(2.5f), c15 = v4f_splat(1.5f);
    v4f p = v4f_splat(base) + (v4f){0.f, 1.f, 2.f, 3.f} * v4f_splat(1.f - step);
    const v4f on = v4f_splat(4.f * (1.f - step));
    for (int i = 0; i < count; i += 4, p += on) {
        const v4u at = v4f_to_u(p);
        const v4f t = p - v4u_to_f(at);
        const uint32_t a = at[0], b = at[1], c = at[2], d = at[3];
        v4f y0, y1, y2, y3;
        if (d - a == 3 && b - a == 1 && c - a == 2) {
            y0 = v4f_load(got + a - 1), y1 = v4f_load(got + a), y2 = v4f_load(got + a + 1), y3 = v4f_load(got + a + 2);
        } else {
            y0 = (v4f){got[a - 1], got[b - 1], got[c - 1], got[d - 1]}, y1 = (v4f){got[a], got[b], got[c], got[d]};
            y2 = (v4f){got[a + 1], got[b + 1], got[c + 1], got[d + 1]}, y3 = (v4f){got[a + 2], got[b + 2], got[c + 2], got[d + 2]};
        }
        const v4f c1 = half * (y2 - y0), c2 = y0 - c25 * y1 + two * y2 - half * y3, c3 = half * (y3 - y0) + c15 * (y1 - y2);
        v4f_store(out + i, ((c3 * t + c2) * t + c1) * t + y1);
    }
}
static inline void hl_turn(v4f *a, v4f *b, v4f *c, v4f *d) { /* four rows of four into four columns */
    const v4f p = __builtin_shufflevector(*a, *b, 0, 4, 2, 6), q = __builtin_shufflevector(*a, *b, 1, 5, 3, 7);
    const v4f r = __builtin_shufflevector(*c, *d, 0, 4, 2, 6), s = __builtin_shufflevector(*c, *d, 1, 5, 3, 7);
    *a = __builtin_shufflevector(p, r, 0, 1, 4, 5), *b = __builtin_shufflevector(q, s, 0, 1, 4, 5);
    *c = __builtin_shufflevector(p, r, 2, 3, 6, 7), *d = __builtin_shufflevector(q, s, 2, 3, 6, 7);
}
void pe_fx_hall(pfx *f, float *x, int n, const float *k) {
    const float sr = f->sr;
    const int line_max = (int)(71.3f * 1.9f * sr / 1000.f) + 16, pre_max = (int)(1.0f * sr);
    float *pre = f->mem, *lines = f->mem + 2 * pre_max, *ap = lines + (size_t)FX_RV_LINES * line_max;
    const float size = 0.95f + 0.9f * k[0], rt = fx_log(k[1], 0.3f, 20.f);
    const float rt_hi = 1.f / (1.f / rt + HL_DAMP * k[2]);
    const float lc = fx_onepole_a(20.f, sr), lo = fx_onepole_a(fx_log(k[5], 10.f, 20000.f), sr);
    const float shelf = fx_onepole_a(HL_SHELF_HZ, sr), bloom = 0.7f * k[6] * sr;
    const int pd = (int)(k[3] * 0.25f * sr);
    float bw = 0.f;
    if (bloom > 1.f) bw = sqrtf(fminf(13.8f / rt * (bloom / sr) / (float)RV_BLOOM, 1.f));
    float g[FX_RV_LINES], hr[FX_RV_LINES], lr[FX_RV_LINES], len[FX_RV_LINES];
    for (int i = 0; i < FX_RV_LINES; i++) {
        len[i] = HL_MS[i] * size * sr / 1000.f;
        const float each = -3.f * 3.3219281f * len[i] / sr; /* powers of two: 10^(-3 len / (rt sr)) */
        const float glo = exp2f(each / rt), ghi = exp2f(each / rt_hi), glw = exp2f(each / (rt * HL_LOW_RT));
        g[i] = glo, hr[i] = ghi / glo, lr[i] = glw / glo;
    }
    const float wid = k[4], small = fmaxf(0.f, 1.f - 5.f * k[0]);
    const float mdep = HL_MOD_D * (1.f + HL_MOD_SMALL * small) * sr / 48000.f, mhz = HL_MOD_HZ * (1.f + (HL_MOD_SMALL_HZ - 1.f) * small);
    const v4f vshelf = v4f_splat(shelf), vlo = v4f_splat(lo), apg = v4f_splat(HL_AP_G);
    float drift[FX_RV_LINES];
    for (int i = 0; i < FX_RV_LINES; i++) drift[i] = sinf((f->st[20 + i] + 0.13f * i) * 6.2831853f) * mdep;
    for (int s0 = 0, run; s0 < n; s0 += run, x += 2 * run) {
        run = n - s0 < HL_RUN ? n - s0 : HL_RUN;
        const int four = (run + 3) & ~3; /* worked out in fours; what's past the run is thrown away */
        const int w = f->w, wp = w % pre_max, wl = w % line_max;
        float in[2][HL_RUN] = {{0}}, il[HL_RUN], ir[HL_RUN];
        float *const feed[2] = {il, ir};
        for (int i = 0; i < run; i++) in[0][i] = x[2 * i], in[1][i] = x[2 * i + 1];
        for (int c = 0; c < 2; c++) {
            float v[HL_RUN];
            hl_put(pre + c * pre_max, pre_max, wp, in[c], run);
            hl_take(pre + c * pre_max, pre_max, hl_back(w, pd, pre_max), v, run);
            for (int i = run; i < four; i++) v[i] = 0.f;
            for (int j = 0; j < 4; j++) { /* the allpasses: each is longer than a run, too */
                float *b = ap + (size_t)(c * 4 + j) * HL_AP_N, d[HL_RUN], in_[HL_RUN];
                hl_take(b, HL_AP_N, (w - (int)(HL_AP_MS[c][j] * sr / 1000.f)) & (HL_AP_N - 1), d, four);
                for (int i = 0; i < four; i += 4) {
                    const v4f vv = v4f_load(v + i), y = v4f_load(d + i) - apg * vv;
                    v4f_store(in_ + i, vv + apg * y), v4f_store(v + i, y);
                }
                hl_put(b, HL_AP_N, w & (HL_AP_N - 1), in_, run);
            }
            memcpy(in[c], v, sizeof v); /* smeared, from here on */
            memcpy(feed[c], v, sizeof v);
            if (bw > 0.f)
                for (int j = 0; j < RV_BLOOM; j++) {
                    float t[HL_RUN] = {0};
                    hl_take(pre + c * pre_max, pre_max, hl_back(w, pd + (int)(bloom * RV_BLOOM_AT[j]), pre_max), t, run);
                    for (int i = 0; i < four; i += 4) v4f_add_to(feed[c] + i, v4f_load(t + i) * v4f_splat(bw));
                }
        }
        float o[FX_RV_LINES][HL_RUN];
        for (int i = 0; i < FX_RV_LINES; i++) {
            float ph = f->st[20 + i] + mhz * (1.f + 0.23f * i) * (float)run / sr;
            if (ph >= 1.f) ph -= 1.f;
            f->st[20 + i] = ph;
            const float to = sinf((ph + 0.13f * i) * 6.2831853f) * mdep, each = (to - drift[i]) / (float)run;
            hl_drift(lines + (size_t)i * line_max, line_max, wl, len[i] + drift[i] + each, len[i] + drift[i] + each * (float)(four + 1), o[i], four);
            drift[i] = to;
        }
        for (int h = 0; h < FX_RV_LINES; h += 4) { /* four lines side by side, down the run */
            v4f a = v4f_load(f->st + h), b = v4f_load(f->st + 10 + h), ka = a, kb = b;
            const v4f vg = v4f_load(g + h), vh = v4f_load(hr + h) * vg, vl = v4f_load(lr + h) * vg;
            for (int i = 0; i < four; i += 4) {
                v4f r[4] = {v4f_load(o[h] + i), v4f_load(o[h + 1] + i), v4f_load(o[h + 2] + i), v4f_load(o[h + 3] + i)};
                hl_turn(&r[0], &r[1], &r[2], &r[3]);
                for (int j = 0; j < 4; j++) {
                    a += (r[j] - a) * vshelf, b += (r[j] - b) * vlo;
                    r[j] = vh * (r[j] - a) + vg * (a - b) + vl * b;
                    if (i + j < run) ka = a, kb = b;
                }
                hl_turn(&r[0], &r[1], &r[2], &r[3]);
                for (int j = 0; j < 4; j++) v4f_store(o[h + j] + i, r[j]);
            }
            v4f_store(f->st + h, ka), v4f_store(f->st + 10 + h, kb);
        }
        float outl[HL_RUN], outr[HL_RUN];
        const v4f eighth = v4f_splat(0.35355339f), half = v4f_splat(.5f);
        for (int i = 0; i < four; i += 4) {
            v4f v[FX_RV_LINES];
            for (int l = 0; l < FX_RV_LINES; l++) v[l] = v4f_load(o[l] + i);
            for (int h = 1; h < FX_RV_LINES; h <<= 1)
                for (int l = 0; l < FX_RV_LINES; l += 2 * h)
                    for (int j = l; j < l + h; j++) {
                        const v4f p = v[j], q = v[j + h];
                        v[j] = p + q, v[j + h] = p - q;
                    }
            v4f_store(outl + i, v[0] + v[2] + v[4] + v[6]), v4f_store(outr + i, v[1] + v[3] + v[5] + v[7]);
            const v4f fl = v4f_load(il + i) * half, fr = v4f_load(ir + i) * half;
            for (int l = 0; l < FX_RV_LINES; l++) v4f_store(o[l] + i, v[l] * eighth + (l & 1 ? fr : fl));
        }
        for (int l = 0; l < FX_RV_LINES; l++) hl_put(lines + (size_t)l * line_max, line_max, wl, o[l], run);
        float a = f->st[8], b = f->st[9];
        for (int i = 0; i < run; i++) {
            const float em = 0.5f * (in[0][i] + in[1][i]), es = 0.5f * (in[0][i] - in[1][i]) * HL_EARLY_SIDE;
            float l = outl[i] * HL_TAIL + (em + es) * HL_EARLY, r = outr[i] * HL_TAIL + (em - es) * HL_EARLY;
            const float mid = 0.5f * (l + r), side = (l - r) * wid;
            l = mid + side, r = mid - side;
            a += (l - a) * lc, b += (r - b) * lc;
            x[2 * i] = l - a, x[2 * i + 1] = r - b;
        }
        f->st[8] = a, f->st[9] = b;
        f->w = w + run >= (1 << 30) ? 0 : w + run;
    }
}
#else
void pe_fx_hall(pfx *f, float *x, int n, const float *k) {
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
#endif
