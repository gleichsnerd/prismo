/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* fx/delay.c -- DELAY: stereo, ping-pong or mono, tempo-synced or free */
#include "fx/fx.h"

/* DELAY. The slot's WET LO and HI CUT are, for a delay, a band inside the loop: one gentle
 * band-pass (6 dB an octave either side, whole between the two) that every repeat goes through
 * again, so echoes thin as they go rather than being cut once (as tape and analog delays do). */
void pe_fx_delay(pfx *f, float *x, int n, const float *k, float bpm, float wlo, float whi) {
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
