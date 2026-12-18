/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* fx/reverb.c -- REVERB: a feedback delay network */
#include "fx/fx.h"

static const float RV_MS[FX_RV_LINES] = {29.7f, 37.1f, 41.1f, 43.7f, 53.3f, 59.9f, 67.7f, 73.1f};
void pe_fx_reverb(pfx *f, float *x, int n, const float *k) {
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
