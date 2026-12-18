/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* osc/granular.c -- GRANULAR: windowed grains of a sample */
#include "osc/osc.h"

/* GRANULAR: grains of the zone, each through a raised-cosine window, started every g_every
 * samples near g_pos (wandering up to g_spray), pitched by the note and spread in pitch and pan */
void pe_grain_block(engine *m, pvoice *v, int w, const osc_now *o, int n, float *L, float *R, float *mono) {
    const psample *sm = &m->smp[w];
    const float la = o->l_amp[0], ra = o->r_amp[0];
    const int wide = sm->side || sm->side_stream >= 0; /* a stereo recording: each grain keeps its side */
    for (int i = 0; i < n; i++) {
        if (v->gr_due[w] < -0.5e9f) {
            /* a note's first sample: grains as they would stand had they been coming all along (each
             * part-way through its window and that far on into the sample), as far as PHASE says: at
             * 1 the sound is whole at once, at 0 they all start from nothing and take a grain's
             * length to fade in (150 ms on a pluck) */
            v->gr_due[w] = 0.f;
            const float every = fmaxf(o->g_every, 8.f);
            int k = 1;
            for (int g = 1; g < GR_MAX && (float)k * every < o->g_len * o->g_under; g++, k++) {
                struct grain *gr = &v->gr[w][g];
                gr->age = (float)k * every * (0.9f + 0.2f * urand(&v->rng));
                if (gr->age >= o->g_len - 1.f) break;
                gr->len = o->g_len;
                gr->inc = o->g_ratio * pow(2.0, o->g_detune * (2.0 * urand(&v->rng) - 1.0) / 1200.0);
                double at = o->g_pos + o->g_spray * (2.0 * urand(&v->rng) - 1.0) + gr->age * gr->inc;
                gr->pos = at < o->ls ? o->ls : (at > o->le - 2 ? o->le - 2 : at);
                float a = (clampf(o->g_width * (2.f * urand(&v->rng) - 1.f), -1.f, 1.f) + 1.f) * 0.25f * (float)M_PI;
                gr->pl = cosf(a) * 1.4142f, gr->pr = sinf(a) * 1.4142f;
            }
        }
        if ((v->gr_due[w] -= 1.f) <= 0.f) { /* a new grain, in the first free place */
            v->gr_due[w] += o->g_every * (0.75f + 0.5f * urand(&v->rng));
            for (int g = 0; g < GR_MAX; g++) {
                struct grain *gr = &v->gr[w][g];
                if (gr->len > 0.f) continue;
                double at = o->g_pos + o->g_spray * (2.0 * urand(&v->rng) - 1.0);
                gr->pos = at < o->ls ? o->ls : (at > o->le - 2 ? o->le - 2 : at);
                gr->inc = o->g_ratio * pow(2.0, o->g_detune * (2.0 * urand(&v->rng) - 1.0) / 1200.0);
                gr->age = 0.f, gr->len = o->g_len;
                float a = (clampf(o->g_width * (2.f * urand(&v->rng) - 1.f), -1.f, 1.f) + 1.f) * 0.25f * (float)M_PI;
                gr->pl = cosf(a) * 1.4142f, gr->pr = sinf(a) * 1.4142f;
                break;
            }
        }
        float sl = 0.f, sr = 0.f;
        for (int g = 0; g < GR_MAX; g++) {
            struct grain *gr = &v->gr[w][g];
            if (gr->len <= 0.f) continue;
            float x = gr->age / gr->len;
            float h = x * (1.f - x), sn = 16.f * h / (5.f - 4.f * h); /* sin(pi x), Bhaskara's */
            float win = sn * sn;
            float s = smp_read(m, sm, &v->rd[w][g], o->z, gr->pos) * win;
            sl += s * gr->pl, sr += s * gr->pr;
            if (wide) {
                float d = side_read(m, sm, &v->rs[w][g], o->z, gr->pos) * win;
                sl += d, sr -= d;
            }
            gr->pos += gr->inc;
            if ((gr->age += 1.f) >= gr->len || gr->pos >= o->z->len - 2) gr->len = 0.f;
        }
        L[i] += sl * la * 0.5f, R[i] += sr * ra * 0.5f, mono[i] += (sl + sr) * 0.25f * (la + ra) * 0.5f;
    }
}
