/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* fx/chorus.c -- CHORUS and FLANGER: modulated short delays */
#include "fx/fx.h"

/* chorus, flanger and dimension: copies read from a short buffer at moving times */
void pe_fx_mod_delay(pfx *f, float *x, int n, int voices, float base_ms, float depth_ms, float hz, float fb,
                         float tone_hz, float width, float stereo_phase) {
    const float sr = f->sr;
    const int max = (int)(0.06f * sr) + 4;
    float *buf = f->mem;
    /* TONE: a two-pole low-pass with a little lift at its corner (12 dB an octave above it:
     * 7, 20 and 32 dB down at 1.3, 2.4 and 4.8 kHz with it at 1 kHz); right up it is out of the way. The lift is why FEEDBACK is held under 0.73 with it in */
    const int toned = tone_hz < 19900.f;
    const float tg = dsp_svf_g(fminf(tone_hz, 0.45f * sr), sr), tk = 0.83f;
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
            out[c] = toned ? dsp_svf_run(&f->svf[c], acc, tg, tk, NULL, NULL) : acc;
        }
        for (int c = 0; c < 2; c++) buf[(size_t)c * max + f->w] = x[2 * s + c] + out[c] * fb;
        float mid = 0.5f * (out[0] + out[1]), side = 0.5f * (out[0] - out[1]) * width;
        x[2 * s] = mid + side, x[2 * s + 1] = mid - side;
        if (++f->w >= max) f->w = 0;
        f->ph[0] += hz / sr;
        if (f->ph[0] >= 1.f) f->ph[0] -= 1.f;
    }
}
