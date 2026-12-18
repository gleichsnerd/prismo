/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* fx/fx.c -- an effect slot: its memory, clearing it, and running its effect with MIX and the wet cuts */
#include "fx/fx.h"

void pe_fx_bq_set(fx_bq *b, int kind, float hz, float q, float db, float sr) { /* RBJ: 0 peak, 1 low shelf, 2 high shelf */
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
void pe_fx_clear(pfx *f) {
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
int pe_fx_init(pfx *f, float sr) {
    f->sr = sr;
    f->memn = (int)(sr * 4.2f) + 16; /* the longest: two seconds each side of the delay */
    f->mem = (float *)calloc((size_t)f->memn, sizeof(float));
    f->type = -1;
    return f->mem ? 0 : -1;
}
void pe_fx_conv_free(fx_conv *c) {
    if (!c) return;
    free(c->h);
    free(c->fdl);
    free(c->th);
    free(c->tfdl);
    free(c->twork);
    free(c);
}
void pe_fx_free(pfx *f) {
    free(f->mem);
    pe_fx_conv_free(f->cv);
    f->mem = NULL, f->cv = NULL;
}
/* The slot's effect on n frames of io (stereo, in place): dry blended with wet by mix. */
void pe_fx_run(pfx *f, int type, float *io, float *wet, int n, const float *k, float mix, float bpm, float wlo, float whi) {
    if (type != f->type) {
        pe_fx_clear(f);
        f->type = type;
    }
    if (type <= FX_OFF || type >= FX_TYPES || mix <= 0.f) return;
    memcpy(wet, io, sizeof(float) * 2 * (size_t)n);
    switch (type) {
    case FX_REVERB: pe_fx_reverb(f, wet, n, k); break;
    case FX_HALL: pe_fx_hall(f, wet, n, k); break;
    case FX_DELAY: pe_fx_delay(f, wet, n, k, bpm, wlo, whi); break;
    case FX_CHORUS:
        pe_fx_mod_delay(f, wet, n, 2, 1.f + 29.f * k[2], 8.f * k[1], fx_log(k[0], 0.05f, 5.f), k[3] * 0.9f,
                     fx_log(k[4], 500.f, 20000.f), k[5] * 2.f, 0.25f);
        break;
    case FX_FLANGER:
        pe_fx_mod_delay(f, wet, n, 1, 0.1f + 9.9f * k[3], 5.f * k[1], fx_log(k[0], 0.02f, 5.f), (k[2] - 0.5f) * 1.9f,
                     20000.f, 1.f, k[4] * 0.5f);
        break;
    case FX_PHASER: pe_fx_phaser(f, wet, n, k); break;
    case FX_COMP: pe_fx_comp(f, wet, n, k); break;
    case FX_MULTIBAND: pe_fx_multiband(f, wet, n, k, wlo, whi); break;
    case FX_EQ: pe_fx_eq(f, wet, n, k); break;
    case FX_DIST: pe_fx_dist(f, wet, n, k); break;
    case FX_FILTER: pe_fx_filter(f, wet, n, k); break;
    case FX_DIMENSION:
        pe_fx_dimension(f, wet, n, k);
        break;
    case FX_SHIFT: pe_fx_shift(f, wet, n, k); break;
    case FX_UTILITY: pe_fx_utility(f, wet, n, k); break;
    case FX_CONVOLVE:
        if (f->cv) pe_fx_convolve(f, wet, n, k);
        else pe_fx_reverb(f, wet, n, k);
        break;
    default: break;
    }
    /* WET LO and HI CUT: the wet alone, 24 dB an octave (a delay takes them inside its loop instead,
     * a multiband as where its bands join) */
    if (type != FX_DELAY && type != FX_MULTIBAND && (wlo > 20.5f || whi < 19900.f)) {
        float glo = dsp_svf_g(wlo, f->sr), ghi = dsp_svf_g(whi, f->sr), kq = 1.41421356f, band, high;
        for (int i = 0; i < n; i++)
            for (int c = 0; c < 2; c++) {
                float x = wet[2 * i + c];
                if (wlo > 20.5f)
                    for (int st = 0; st < 2; st++) dsp_svf_run(&f->wcut[c][st], x, glo, kq, &band, &high), x = high;
                if (whi < 19900.f)
                    for (int st = 2; st < 4; st++) x = dsp_svf_run(&f->wcut[c][st], x, ghi, kq, &band, &high);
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
            pe_fx_clear(f);
            return;
        }
        if (fabsf(w) > pk) pk = fabsf(w);
        io[i] = io[i] * dg + w * wg;
    }
    SHOW(f->pk, pk);
}
