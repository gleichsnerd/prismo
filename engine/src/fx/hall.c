/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* fx/hall.c -- HALL: a diffuse, drifting hall */
#include "fx/fx.h"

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
