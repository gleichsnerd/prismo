/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* process.c -- the whole: modulation routes, the voices into the mix, the buses and the effects rack */
#include "internal.h"

/* ---- the whole: voices into the mix, then the rack ---------------------------------------------- */
/* The main rack into three bands that add back up to it exactly: low below SPLIT LOW, high
 * above SPLIT HIGH (each a 12 dB state-variable filter), mid what's left between. */
/* 24 dB an octave: Linkwitz-Riley (two Butterworths in a row each side), whose low and high add up flat
 * (an allpass). The low band goes through the upper crossover's allpass too, so all three line up. */
static inline void lr4(dsp_svf *s, float x, float g, float *lo, float *hi) {
    const float k = 1.41421356f;
    float h1, h2;
    *lo = dsp_svf_run(&s[1], dsp_svf_run(&s[0], x, g, k, NULL, NULL), g, k, NULL, NULL);
    dsp_svf_run(&s[2], x, g, k, NULL, &h1);
    dsp_svf_run(&s[3], h1, g, k, NULL, &h2);
    *hi = h2;
}
static void split_bands24(engine *m, int n, float lo_hz, float hi_hz) {
    float g1 = dsp_svf_g(fminf(lo_hz, m->sr * 0.45f), m->sr), g2 = dsp_svf_g(fminf(hi_hz, m->sr * 0.45f), m->sr);
    for (int c = 0; c < 2; c++) {
        dsp_svf *sv = m->split_sv[c];
        for (int i = 0; i < n; i++) {
            float x = m->mixbuf[2 * i + c], lo, rest, mid, hi, a, b;
            lr4(sv, x, g1, &lo, &rest);
            lr4(sv + 4, rest, g2, &mid, &hi);
            lr4(sv + 8, lo, g2, &a, &b);
            m->band[0][2 * i + c] = a + b;
            m->band[1][2 * i + c] = mid;
            m->band[2][2 * i + c] = hi;
        }
    }
}
static void split_bands(engine *m, int n) {
    const float *bq = m->p + P_BUS;
    float lo_hz = bq[BS_SPLIT_LO], hi_hz = fmaxf(bq[BS_SPLIT_HI], lo_hz * 1.25f);
    if (bq[BS_SLOPE] >= 0.5f) {
        split_bands24(m, n, lo_hz, hi_hz);
        return;
    }
    float g1 = tanf((float)M_PI * fminf(lo_hz, m->sr * 0.45f) / m->sr), g2 = tanf((float)M_PI * fminf(hi_hz, m->sr * 0.45f) / m->sr);
    const float k = 1.41421356f; /* Butterworth */
    float a1 = 1.f / (1.f + g1 * (g1 + k)), b1 = 1.f / (1.f + g2 * (g2 + k));
    for (int c = 0; c < 2; c++) {
        float *st = m->split_st[c];
        for (int i = 0; i < n; i++) {
            float x = m->mixbuf[2 * i + c];
            float hp = (x - (g1 + k) * st[0] - st[1]) * a1;
            float bp = g1 * hp + st[0];
            float lp = g1 * bp + st[1];
            st[0] = g1 * hp + bp, st[1] = g1 * bp + lp;
            float rest = x - lp;
            float hp2 = (rest - (g2 + k) * st[2] - st[3]) * b1;
            float bp2 = g2 * hp2 + st[2];
            float lp2 = g2 * bp2 + st[3];
            st[2] = g2 * hp2 + bp2, st[3] = g2 * bp2 + lp2;
            m->band[0][2 * i + c] = lp;
            m->band[2][2 * i + c] = hp2;
            m->band[1][2 * i + c] = rest - hp2;
        }
    }
}
static void merge_bands(engine *m, int n) {
    for (int i = 0; i < 2 * n; i++) m->mixbuf[i] = m->band[0][i] + m->band[1][i] + m->band[2][i];
}
/* mid and side, each on both channels (so stereo effects see them whole), and back */
static void split_ms(engine *m, int n) {
    for (int i = 0; i < n; i++) {
        float l = m->mixbuf[2 * i], r = m->mixbuf[2 * i + 1], mid = 0.5f * (l + r), side = 0.5f * (l - r);
        m->band[0][2 * i] = m->band[0][2 * i + 1] = mid;
        m->band[1][2 * i] = m->band[1][2 * i + 1] = side;
    }
}
static void merge_ms(engine *m, int n) {
    for (int i = 0; i < n; i++) {
        float mid = 0.5f * (m->band[0][2 * i] + m->band[0][2 * i + 1]);
        float side = 0.5f * (m->band[1][2 * i] + m->band[1][2 * i + 1]);
        m->mixbuf[2 * i] = mid + side, m->mixbuf[2 * i + 1] = mid - side;
    }
}
void pe_process(engine *m, float *io, int frames) {
    for (int vi = 0; vi < POLY_VOICES; vi++) { /* a streamed block is good for one call only */
        pvoice *v = &m->v[vi];
        for (int w = 0; w < NOSC; w++)
            for (int u = 0; u < UNI; u++) pe_reader_begin(&v->rd[w][u]), pe_reader_begin(&v->rs[w][u]);
        pe_reader_begin(&v->nz_rd);
        pe_reader_begin(&v->nz_srd);
    }
    route_t routes[NMOD];
    int nr = 0;
    for (int r = 0; r < NMOD; r++) {
        const float *q = m->p + P_MOD + MP_N * r;
        int s = (int)(q[MP_SRC] + 0.5f), d = (int)(q[MP_DST] + 0.5f), a = (int)(q[MP_AUX] + 0.5f);
        if (s > S_OFF && s < S_COUNT && d > D_OFF && d < D_COUNT && q[MP_AMT] != 0.f)
            routes[nr++] = (route_t){s, d, a > S_OFF && a < S_COUNT ? a : S_OFF, (int)(q[MP_BIP] + 0.5f), q[MP_AMT], q[MP_CURVE]};
    }
    /* something that moves as fast as sound does has the voices worked out in smaller steps */
    m->quick = 0;
    for (int r = 0; r < nr; r++)
        for (int k = 0; k < 2; k++) {
            const int s = k ? routes[r].aux : routes[r].src;
            m->quick |= s >= S_AUDIO;
            for (int l = 0; l < NLFO; l++) m->quick |= s == lfo_src(l) && lfo_fast(m, l);
        }
    /* the FREE LFOs move once for everyone */
    float free_now[NLFO];
    m->lfo_seed = m->lfo_rng;
    for (int l = 0; l < NLFO; l++) {
        const float *lq = m->p + P_LFO + LP_N * l;
        m->lfo_was[l] = m->lfo_ph[l], m->lfo_held_was[l] = m->lfo_held[l], m->lfo_prev_was[l] = m->lfo_prev[l];
        float ph = m->lfo_ph[l] + lq[LP_PHASE];
        free_now[l] = pe_lfo_value(m, l, ph - floorf(ph), m->lfo_held[l], m->lfo_prev[l], m->lfo_x[l]);
        pe_lfo_advance(m, &m->lfo_rng, l, &m->lfo_ph[l], &m->lfo_held[l], &m->lfo_prev[l], m->lfo_x[l], pe_lfo_hz(m, l, 0.f) * (float)frames / m->sr, 0);
    }
    int busy = 0, any_fx = 0;
    m->bus_used = 0;
    for (int s = 0; s < FX_SLOTS; s++) {
        int pl = (int)(m->p[P_FX + FP_N * s + FP_PLACE] + 0.5f);
        m->bus_used |= (pl == PL_BUS1 || pl == PL_BUS2) && m->p[P_FX + FP_N * s + FP_TYPE] >= 0.5f;
    }
    for (int vi = 0; vi < POLY_VOICES && !busy; vi++) busy = !poly_voice_idle(&m->poly.v[vi]);
    for (int s = 0; s < FX_SLOTS; s++) any_fx |= m->p[P_FX + FP_N * s + FP_TYPE] >= 0.5f;
    if (!busy && (!any_fx || m->hush >= (int)m->sr)) { /* nothing sounding, the tails rung out */
        SHOW(m->show[1], 0.f);
        return;
    }
    /* the rack follows the newest note's sources (and the shared ones when nothing plays) */
    float fsrc[S_COUNT] = {0};
    if (busy) memcpy(fsrc, m->v[m->newest].src, sizeof(fsrc));
    for (int k = 0; k < NMAC; k++) fsrc[macro_src(k)] = m->p[P_MACRO + k];
    for (int l = 0; l < NLFO; l++)
        if ((int)(m->p[P_LFO + LP_N * l + LP_MODE] + 0.5f) == 0) fsrc[lfo_src(l)] = free_now[l];
    fsrc[S_PRESSURE] = fmaxf(fsrc[S_PRESSURE], m->press);
    fsrc[S_BEND] = clampf(m->poly.bend / 12.f, -1.f, 1.f);
    fsrc[S_WHEEL] = m->p[P_BUS + BS_WHEEL];
    fsrc[S_ONE] = 1.f;
    float fxmod[D_COUNT] = {0};
    for (int r = 0; r < nr; r++)
        if (dest_is_fx(routes[r].dst)) fxmod[routes[r].dst] += route_value(&routes[r], fsrc);
    float loud = 0.f, fxpk = 0.f;
    const float bpm = m->bpm > 0.f ? m->bpm : 120.f;
    for (int at = 0; at < frames; at += CHUNK) {
        int n = frames - at < CHUNK ? frames - at : CHUNK;
        memset(m->mixbuf, 0, sizeof(float) * 2 * (size_t)n);
        m->src_sends = 0;
        for (int i = 0; i < 14; i++) m->src_sends |= m->p[P_BUS + BS_SRC + i] > 0.f;
        if (m->src_sends) memset(m->sendbuf, 0, sizeof(m->sendbuf));
        m->at0 = at;
        if (busy) pe_play_voices(m, m->mixbuf, n, routes, nr, free_now, &loud);
        /* RACK DRIVE: the rack hears the voices louder and gives back as much less, so its
         * compressors, drives and thresholds meet a hotter signal at the same loudness */
        const float *bq = m->p + P_BUS;
        const float drive = bq[BS_DRIVE] > 0.f ? powf(10.f, bq[BS_DRIVE] / 20.f) : 1.f;
        if (drive != 1.f)
            for (int i = 0; i < 2 * n; i++) m->mixbuf[i] *= drive;
        /* the sends take the voices before the main rack */
        float send[2] = {clampf(bq[BS_SEND1] + fxmod[D_BUS], 0.f, 1.f), clampf(bq[BS_SEND2] + fxmod[D_BUS + 1], 0.f, 1.f)};
        for (int b = 0; b < 2; b++) {
            if (send[b] > 0.f)
                for (int i = 0; i < 2 * n; i++) m->busbuf[b][i] = m->mixbuf[i] * send[b];
            else if (m->bus_used || m->src_sends)
                memset(m->busbuf[b], 0, sizeof(float) * 2 * (size_t)n);
            if (m->src_sends) /* and what the sources send it themselves */
                for (int i = 0; i < 2 * n; i++) m->busbuf[b][i] += m->sendbuf[b * 2 * CHUNK + i] * drive;
        }
        /* MAIN: what of the voices goes on to the main rack itself (the rest only through the buses) */
        if (bq[BS_MAIN] < 1.f) {
            const float g = clampf(bq[BS_MAIN], 0.f, 1.f);
            for (int i = 0; i < 2 * n; i++) m->mixbuf[i] *= g;
        }
        int split = 0; /* the main rack just now: whole (0), in three bands (1), or mid and side (2) */
        /* BUS RETURN: the buses come back AFTER the main rack (beside it), or INTO it, ahead of
         * its first slot, so the main rack works on them too. The buses run first either way. */
        const int into = bq[BS_RETURN] >= 0.5f;
        for (int pass = 0; pass < 2; pass++) {
        if (pass == 1 && into)
            for (int b = 0; b < 2; b++)
                if (send[b] > 0.f || m->bus_used || m->src_sends)
                    for (int i = 0; i < 2 * n; i++) m->mixbuf[i] += m->busbuf[b][i];
        for (int s = 0; s < FX_SLOTS; s++) {
            const float *q = m->p + P_FX + FP_N * s;
            int type = (int)(q[FP_TYPE] + 0.5f), place = (int)(q[FP_PLACE] + 0.5f);
            if (type == FX_OFF && m->fx[s].type == FX_OFF) continue;
            if ((place == PL_BUS1 || place == PL_BUS2) != (pass == 0)) continue;
            float *buf = m->mixbuf;
            if (place == PL_BUS1 || place == PL_BUS2) {
                buf = m->busbuf[place - PL_BUS1];
            } else if (place >= PL_LOW && place <= PL_HIGH) {
                if (split == 2) merge_ms(m, n), split = 0;
                if (!split) split_bands(m, n), split = 1;
                buf = m->band[place - PL_LOW];
            } else if (place == PL_M || place == PL_S) {
                if (split == 1) merge_bands(m, n), split = 0;
                if (!split) split_ms(m, n), split = 2;
                buf = m->band[place - PL_M];
            } else if (split) {
                if (split == 1) merge_bands(m, n); else merge_ms(m, n);
                split = 0;
            }
            float k[FX_KNOBS];
            for (int i = 0; i < FX_KNOBS; i++) k[i] = q[FP_K + i];
            for (int i = 0; i < FX_KNOBS && i < 6; i++) k[i] = clampf(k[i] + fxmod[d_fx_knob(s, i)], 0.f, 1.f);
            float mix = clampf(q[FP_MIX] + fxmod[d_fx_mix(s)], 0.f, 1.f);
            pe_fx_run(&m->fx[s], type, buf, m->wet, n, k, mix, bpm, modded(m, P_FX + FP_N * s + FP_WLO, fxmod[D_FX_WLO + s]),
                   modded(m, P_FX + FP_N * s + FP_WHI, fxmod[D_FX_WHI + s]));
            if (type != FX_OFF) { /* the slot's own output: LEVEL, then LO and HI CUT (12 dB) */
                const int b = P_FX + FP_N * s;
                const float lvl = modded(m, b + FP_OUT, fxmod[D_FX_OUT + s]);
                float gain = lvl <= -23.99f ? 0.f : powf(10.f, lvl / 20.f); /* all the way down: silent */
                float lo = modded(m, b + FP_LO, fxmod[D_FX_LO + s]), hi = modded(m, b + FP_HI, fxmod[D_FX_HI + s]);
                int do_lo = lo > 20.5f, do_hi = hi < 19900.f;
                if (gain != 1.f || do_lo || do_hi) {
                    float glo = dsp_svf_g(lo, m->sr), ghi = dsp_svf_g(hi, m->sr), kq = 1.41421356f, band, high;
                    for (int i = 0; i < n; i++)
                        for (int c = 0; c < 2; c++) {
                            float x = buf[2 * i + c] * gain;
                            if (do_lo) dsp_svf_run(&m->cut[s][c][0], x, glo, kq, &band, &high), x = high;
                            if (do_hi) x = dsp_svf_run(&m->cut[s][c][1], x, ghi, kq, &band, &high);
                            buf[2 * i + c] = x;
                        }
                }
            }
            if (type != FX_OFF && SEEN(m->fx[s].pk) > fxpk) fxpk = SEEN(m->fx[s].pk);
        }
        }
        if (split == 1) merge_bands(m, n);
        else if (split == 2) merge_ms(m, n);
        for (int b = 0; b < 2 && !into; b++) /* the returns: each bus that was filled this block */
            if (send[b] > 0.f || m->bus_used || m->src_sends)
                for (int i = 0; i < 2 * n; i++) m->mixbuf[i] += m->busbuf[b][i];
        float pk = 0.f;
        const float give = (bq[BS_GAIN] != 0.f ? powf(10.f, bq[BS_GAIN] / 20.f) : 1.f) / drive;
        if (give != 1.f)
            for (int i = 0; i < 2 * n; i++) m->mixbuf[i] *= give;
        for (int i = 0; i < 2 * n; i++) {
            io[2 * at + i] += m->mixbuf[i];
            if (fabsf(m->mixbuf[i]) > pk) pk = fabsf(m->mixbuf[i]);
        }
        if (pk > fxpk) fxpk = pk;
    }
    m->hush = busy || fxpk > 1e-5f ? 0 : m->hush + frames;
    SHOW(m->show[1], fminf(1.f, loud * 3.f));
}
