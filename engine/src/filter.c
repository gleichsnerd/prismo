/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* filter.c -- the voice filters' coefficients, worked out once a block */
#include "filter.h"

static const float VOWELS[5][3] = {{800, 1150, 2900}, {400, 1600, 2700}, {350, 2300, 3000}, {450, 800, 2830},
                                   {325, 700, 2530}}; /* A E I O U */
void pe_filt_setup(prism *m, int which, float note, const float *mod, filt_now *f) {
    const int base = which ? prism_F2 : prism_F1;
    const int dc = which ? D_F2_CUT : D_F1_CUT;
    f->type = (int)(m->p[base + FL_TYPE] + 0.5f);
    if (!f->type) return;
    float cut = modded(m, base + FL_CUT, mod[dc]);
    cut *= powf(2.f, (note - 60.f) / 12.f * m->p[base + FL_KEY]);
    float res = modded(m, base + FL_RES, mod[dc + 1]);
    f->drive = modded(m, base + FL_DRV, mod[dc + 2]);
    f->mix = modded(m, base + FL_MIX, mod[dc + 3]);
    f->var = modded(m, base + FL_VAR, mod[D_F1_VAR + which]);
    f->gain = 1.f + f->drive * 7.f;
    f->ig = 1.f / sqrtf(f->gain);
    float spread = m->p[base + FL_SPREAD];
    for (int c = 0; c < 2; c++) {
        float cc = clampf(cut * powf(2.f, (c ? 1.f : -1.f) * spread), 20.f, m->sr * 0.45f);
        f->g[c] = pk_svf_g(cc, m->sr);
        f->a1[c] = 1.f - expf(-6.2831853f * cc / m->sr);
        f->inc[c] = cc / m->sr;
        int d = (int)(m->sr / cc + 0.5f);
        f->delay[c] = d < 1 ? 1 : (d >= COMB_MAX / 4 - 1 && f->type == FT_DIFFUSE ? COMB_MAX / 4 - 2 : (d >= COMB_MAX ? COMB_MAX - 1 : d));
    }
    f->fb = 0.97f * res * (f->type == FT_COMBN ? -1.f : 1.f);
    f->damp = 1.f - 0.9f * f->var;
    f->k = pk_svf_k(f->type == FT_LP24 || f->type == FT_HP24 || f->type == FT_BAND24 ? res * 0.92f : res);
    if (f->type == FT_FORMANT) {
        float vx = f->var * 4.f;
        int v0 = (int)vx;
        if (v0 > 3) v0 = 3;
        float t = vx - (float)v0, shift = clampf(cut / 1000.f, 0.25f, 4.f);
        for (int b = 0; b < 3; b++) {
            float hz = (VOWELS[v0][b] + (VOWELS[v0 + 1][b] - VOWELS[v0][b]) * t) * shift;
            f->fg[b] = pk_svf_g(clampf(hz, 20.f, m->sr * 0.45f), m->sr);
        }
        f->fk = pk_svf_k(0.6f + 0.38f * res);
    }
}
