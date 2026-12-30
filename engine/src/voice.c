/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* voice.c -- a voice: starting a note, and rendering it (oscillators, sub, noise, filters, amp) */
#include "osc/osc.h"
#include "filter.h"

/* ---- notes ------------------------------------------------------------------------------------ */
void pe_voice_start(engine *m, int i, int fresh) {
    pvoice *v = &m->v[i];
    m->newest = i;
    v->rnd = urand(&m->rng);
    v->rnd2 = urand(&m->rng);
    if (fresh || m->poly.v[i].stage == ENV_ATTACK) v->alt = (float)(m->alt ^= 1); /* 1 on the first note, 0 on the next */
    for (int e = 0; e < NENV; e++) v->e[e].stage = E_ATTACK, v->e[e].x = 0.f, v->e[e].from = fresh ? 0.f : v->e[e].level;
    poly_voice *pv = &m->poly.v[i];
    v->key = pv->note;
    if (pv->stage == ENV_ATTACK && v->has_note_mod) { /* a new note: the host's offsets were the last one's */
        memset(v->note_mod, 0, sizeof v->note_mod);
        v->has_note_mod = 0;
    }
    if (pv->stage == ENV_ATTACK) /* a fresh attack, not a legato move */
        v->amp.stage = E_ATTACK, v->amp.x = 0.f, v->amp.from = fresh ? 0.f : v->amp.level, v->amp_out = v->amp.from;
    for (int w = 0; w < NOSC; w++) {
        const float *q = m->p + P_A + w * OSC_N;
        /* a multisample is read by the key the oscillator sounds, OCTAVE and SEMI moved: an octave
         * down is the lower strings, not these slowed to half speed */
        const int at = pv->note + (int)lroundf(12.f * q[OSC_OCTAVE] + q[OSC_SEMI]);
        v->zone[w] = m->smp[w].nz > 0 ? pe_pick_zone(&m->smp[w], m->smp[w].nz > 1 ? at : pv->note, pv->vel) : -1;
        const int type = (int)(q[OSC_TYPE] + 0.5f);
        if (type == T_GRAIN && pv->stage == ENV_ATTACK) { /* grains start afresh, the first at once */
            for (int g = 0; g < GR_MAX; g++) v->gr[w][g].len = 0.f;
            v->gr_due[w] = -1e9f; /* (pe_grain_block fills in the grains already under way) */
        }
        if (type == T_SAMPLE && v->zone[w] >= 0) { /* a sample starts over, even legato */
            const pzone *z = &m->smp[w].z[v->zone[w]];
            for (int u = 0; u < UNI; u++) {
                /* START RANDOM moves each note's start on by up to that share; copies past the
                 * first also wander a little (RANDOM: how much), so they don't phase */
                float st = clampf(q[OSC_START] + q[OSC_SMP_RANDOM] * urand(&m->rng) * (1.f - q[OSC_START]) +
                                      (u > 0 ? q[OSC_RANDOM] * 0.02f * urand(&m->rng) : 0.f), 0.f, 1.f);
                v->ph[w][u] = st * (z->len - 2);
                v->dir[w][u] = 1, v->done[w][u] = 0;
            }
        } else if (fresh) {
            for (int u = 0; u < UNI; u++) {
                float r = q[OSC_RANDOM] * urand(&m->rng), p = q[OSC_PHASE] + r;
                v->ph[w][u] = p - floorf(p);
                v->ph32[w][u] = (uint32_t)((double)v->ph[w][u] * 4294967295.0);
            }
        }
    }
    float nr = m->p[P_NOISE + NZ_RANDOM] * urand(&m->rng);
    v->nz_pos = m->nz_frames > 0 ? fmodf(m->p[P_NOISE + NZ_PHASE] + nr, 1.f) * (m->nz_frames - 1) : 0.0;
    v->age = 0.f;
    v->rise = v->fall = 0.f;
    v->amp_was = -1.f; /* (nothing to go on from yet) */
    for (int w = 0; w < NOSC; w++) v->scan[w] = 0.0;
    for (int l = 0; l < NLFO; l++) {
        const float *lq = m->p + P_LFO + LP_N * l;
        if (fresh || (int)(lq[LP_MODE] + 0.5f) == 2) v->lfo_ph[l] = lq[LP_PHASE];
        v->lfo_prev[l] = v->lfo_held[l];
        v->lfo_held[l] = urand(&m->rng) * 2.f - 1.f;
    }
    if (!fresh) return; /* a retriggered voice carries on from where it is: no click */
    v->sub_ph = 0.f;
    memset(v->sv, 0, sizeof(v->sv));
    memset(v->st, 0, sizeof(v->st));
    memset(v->wst, 0, sizeof(v->wst));
    memset(v->prev, 0, sizeof(v->prev));
    memset(v->fout, 0, sizeof(v->fout));
    memset(v->heard, 0, sizeof(v->heard));
    memset(v->lfo_x, 0, sizeof(v->lfo_x));
    memset(v->lfo_sm, 0, sizeof(v->lfo_sm));
    v->noise_lp[0] = v->noise_lp[1] = 0.f;
    for (int w = 0; w < 2; w++) memset(v->comb[w], 0, sizeof(float) * 2 * COMB_MAX);
}
/* One voice's next `frames` into io (added to). Touches only that voice's own state, the
 * engine's controls (read) and the readouts if it is the newest: voices can run side by side. */
void pe_voice_render(engine *m, int vi, float *io, float *sx, int frames, const route_t *routes, int nr,
                         const float *free_now, float *loud) {
    POLY_ENV(m, ampenv);
    const float level = POLY_LEVEL(m) * 0.35f;
    const int serial = m->p[P_ROUTE] < 0.5f;
    const float bend = m->poly.bend / 12.f;
    /* the sources some route reads: an envelope or LFO no route reads isn't worked out (the
     * newest voice works all of them out, for the views) */
    uint64_t used = 0;
    for (int r = 0; r < nr; r++) used |= 1ull << routes[r].src | 1ull << routes[r].aux;
    const uint64_t shown = vi == m->newest ? ~0ull : used;
    const int step = m->quick ? CR_FAST : CR;
    {
        poly_voice *pv = &m->poly.v[vi];
        pvoice *v = &m->v[vi];
        const float note = poly_note(&m->poly, vi, POLY_GLIDE(m), frames);
        for (int at = 0; at < frames; at += step) {
            const int n = frames - at < step ? frames - at : step;
            /* what's only shown keeps its slow pace while the rest goes fast */
            const int slow = at % CR == 0, slow_n = frames - at < CR ? frames - at : CR;
            float *src = v->src;
            memset(src, 0, sizeof(float) * S_COUNT);
            src[S_ENV1] = pv->env;
            src[S_VEL] = pv->vel;
            src[S_KEY] = ((float)pv->note - 60.f) / 60.f;
            for (int k = 0; k < NMAC; k++) src[macro_src(k)] = m->p[P_MACRO + k];
            src[S_RANDOM] = v->rnd * 2.f - 1.f;
            src[S_RANDOM2] = v->rnd2 * 2.f - 1.f;
            src[S_PRESSURE] = fmaxf(m->press, v->press);
            src[S_SLIDE] = fmaxf(m->slide, v->slide);
            src[S_WHEEL] = m->p[P_BUS + BS_WHEEL];
            src[S_ALT] = v->alt;
            src[S_ONE] = 1.f;
            { /* RISE over RISE TIME (or bars of the song's tempo), FALL over FALL TIME once let go */
                const float *aq = m->p + P_AMPENV;
                static const float beats[9] = {0.f, 1.f, 2.f, 4.f, 8.f, 16.f, 32.f, 64.f, 128.f};
                int sync = (int)(aq[AE_RSYNC] + 0.5f);
                float bpm = m->bpm > 0.f ? m->bpm : 120.f;
                float secs = sync > 0 && sync < 9 ? beats[sync] * 60.f / bpm : aq[AE_RISE] / 1000.f;
                v->rise = fminf(1.f, v->rise + (float)n / (m->sr * fmaxf(secs, 0.001f)));
                if (!pv->gate) v->fall = fminf(1.f, v->fall + (float)n / (m->sr * fmaxf(aq[AE_FALL] / 1000.f, 0.001f)));
                src[S_RISE] = v->rise, src[S_FALL] = v->fall;
            }
            for (int k = 0; k < 7; k++) src[S_AUDIO + k] = v->heard[k];
            src[S_BEND] = clampf(bend, -1.f, 1.f);
            float mod[D_COUNT] = {0};
            /* three passes: what the plain sources move (envelope times among it), then the
             * envelopes, then the LFOs (whose rates the envelopes may move), each time summing again */
            for (int pass = 0; pass < 3; pass++) {
                if (pass == 1) { /* envelopes, with what moves their times */
                    for (int e = 0; e < NENV; e++) {
                        const int s = e == 0 ? S_ENV2 : e == 1 ? S_ENV3 : S_ENV4, live = (int)(used >> s & 1u);
                        if (!live && !(slow && (shown >> s & 1u))) continue;
                        float q[EP_N];
                        const int b = P_ENV + EP_N * e;
                        for (int k = 0; k < EP_N; k++) q[k] = m->p[b + k];
                        q[EP_A] = modded(m, b + EP_A, mod[D_ENV + 4 * e]);
                        q[EP_D] = modded(m, b + EP_D, mod[D_ENV + 4 * e + 1]);
                        q[EP_S] = modded(m, b + EP_S, mod[D_ENV + 4 * e + 2]);
                        q[EP_R] = modded(m, b + EP_R, mod[D_ENV + 4 * e + 3]);
                        for (int k = 0; k < 3; k++) q[EP_CA + k] = modded(m, b + EP_CA + k, mod[D_ENV_CURVE + 3 * e + k]);
                        float lv = pe_env_step(&v->e[e], pv->gate, q, m->sr, live ? n : slow_n);
                        src[s] = lv;
                    }
                }
                if (pass == 2) { /* LFOs, with what moves their rates */
                    for (int l = 0; l < NLFO; l++) {
                        const int live = (int)(used >> lfo_src(l) & 1u), ln = live ? n : slow_n;
                        if (!live && !(slow && (shown >> lfo_src(l) & 1u))) continue;
                        const float *lq = m->p + P_LFO + LP_N * l;
                        int mode = (int)(lq[LP_MODE] + 0.5f);
                        float val;
                        if (mode == 0) {
                            val = live && lfo_fast(m, l) ? pe_lfo_free(m, l, pe_lfo_hz(m, l, 0.f) * (float)(m->at0 + at) / m->sr) : free_now[l];
                        } else {
                            float hz = pe_lfo_hz(m, l, mod[d_lfo(l)]);
                            float ph = v->lfo_ph[l] >= 1.f ? 0.9999f : v->lfo_ph[l];
                            if (mod[D_LFO_PHASE0 + l] != 0.f) ph += mod[D_LFO_PHASE0 + l], ph -= floorf(ph);
                            val = pe_lfo_value(m, l, ph, v->lfo_held[l],
                                            v->lfo_prev[l], v->lfo_x[l]);
                            pe_lfo_advance(m, &v->rng, l, &v->lfo_ph[l], &v->lfo_held[l], &v->lfo_prev[l], v->lfo_x[l],
                                        hz * (float)ln / m->sr, mode == 2);
                        }
                        if (lq[LP_RISE] > 0.f) val *= clampf(v->age * 1000.f / lq[LP_RISE], 0.f, 1.f);
                        const float smooth = modded(m, P_LFO + LP_N * l + LP_SMOOTH, mod[D_LFO_SMOOTH0 + l]);
                        if (smooth > 0.f) {
                            float a = 1.f - expf(-(float)ln / (m->sr * 0.25f * smooth * smooth + 1e-6f));
                            v->lfo_sm[l] += (val - v->lfo_sm[l]) * a;
                            val = v->lfo_sm[l];
                        }
                        src[lfo_src(l)] = val;
                    }
                }
                if (v->has_note_mod) memcpy(mod, v->note_mod, sizeof(mod)); /* the host's, per note */
                else memset(mod, 0, sizeof(mod));
                for (int r = 0; r < nr; r++) {
                    int d = routes[r].dst;
                    if (dest_is_fx(d)) continue;
                    mod[d] += route_value(&routes[r], src);
                }
            }
            if (vi == m->newest && slow) {
                for (int l = 0; l < NLFO; l++) SHOW(m->show_lfo[l], src[lfo_src(l)]);
                SHOW(m->show_env[0], src[S_ENV1]), SHOW(m->show_env[1], src[S_ENV2]);
                SHOW(m->show_env[2], src[S_ENV3]), SHOW(m->show_env[3], src[S_ENV4]);
            }
            /* the oscillators, as the routes leave them (age is still 0 on the note's first step:
             * START and PHASE routes act then) */
            osc_now o[NOSC];
            for (int w = 0; w < NOSC; w++) pe_osc_setup(m, v, w, note, mod, n, &o[w]);
            v->age += (float)n / m->sr;
            filt_now f1, f2;
            pe_filt_setup(m, 0, note, mod, &f1);
            pe_filt_setup(m, 1, note, mod, &f2);
            const float *sq = m->p + P_SUB, *nq = m->p + P_NOISE;
            const float sub = modded(m, P_SUB + SB_LEVEL, mod[D_SUB]);
            const int sub_shape = (int)(sq[SB_SHAPE] + 0.5f), sub_route = (int)(sq[SB_ROUTE] + 0.5f);
            const float sub_inc = dsp_note_hz(note + 48.f * (mod[D_PITCH] + mod[D_SUB_PITCH]) + 12.f * (roundf(sq[SB_OCTAVE]) - 2.f) +
                                             (sq[SB_FOLLOW] < 0.5f ? 12.f * roundf(m->p[P_A + OSC_OCTAVE]) + roundf(m->p[P_A + OSC_SEMI]) : 0.f)) / m->sr;
            const float noise = modded(m, P_NOISE + NZ_LEVEL, mod[D_NOISE]);
            const float color = modded(m, P_NOISE + NZ_COLOR, mod[D_NZ_COLOR]);
            /* the sub and noise sit in the middle; routes may pan them (a balance: the far side dips) */
            const float sp = clampf(mod[D_SUB_PAN], -1.f, 1.f), np = clampf(mod[D_NZ_PAN], -1.f, 1.f);
            const float sub_g[2] = {sub * fminf(1.f, 1.f - sp), sub * fminf(1.f, 1.f + sp)};
            const float nz_g[2] = {noise * fminf(1.f, 1.f - np), noise * fminf(1.f, 1.f + np)};
            /* the filters' output levels, as routes move them */
            const float flev[2] = {clampf(1.f + mod[D_F_LEVEL], 0.f, 2.f), clampf(1.f + mod[D_F_LEVEL + 1], 0.f, 2.f)};
            const float nlp = color < 0.f ? 0.02f + 0.98f * (1.f + color) : 1.f;
            const int nz_route = (int)(nq[NZ_ROUTE] + 0.5f), nz_smp = nq[NZ_TYPE] >= 0.5f && m->nz_frames > 1;
            const double nz_inc = nz_smp ? (double)m->nz_rate / m->sr * (nq[NZ_PITCH] >= 0.5f ? pow(2.0, (note - 60.f) / 12.0) : 1.0) : 0.0;
            /* each source's share of FILTERS between F1 and F2 when they run side by side (0.5: even) */
            float bal[NOSC + 2];
            for (int w = 0; w < NOSC; w++) bal[w] = modded(m, P_A + w * OSC_N + OSC_BALANCE, mod[D_BALANCE0 + w]);
            bal[NOSC] = modded(m, P_SUB + SB_BALANCE, mod[D_BALANCE0 + 3]);
            bal[NOSC + 1] = modded(m, P_NOISE + NZ_BALANCE, mod[D_BALANCE0 + 4]);
            int oroute[NOSC];
            for (int w = 0; w < NOSC; w++) oroute[w] = (int)(m->p[P_A + w * OSC_N + OSC_ROUTE] + 0.5f);
            /* AMP at audio speed goes in a line from where it was: in steps it would buzz */
            const float amp_mod = clampf(1.f + mod[D_AMP], 0.f, 2.f), amp_from = m->quick && v->amp_was >= 0.f ? v->amp_was : amp_mod;
            const float amp_step = (amp_mod - amp_from) / (float)n;
            v->amp_was = amp_mod;
            /* the amp envelope with a hold or curves: worked out per block, like the others, and
             * ramped across it; it keeps the voice's stage, which says when the voice is free */
            const float *aq = m->p + P_AMPENV;
            /* routes to its times or sustain: it's worked out per block too, so they can move it */
            int amp_moved = 0;
            for (int k = 0; k < 4; k++) amp_moved |= mod[D_AMPENV + k] != 0.f;
            for (int k = 0; k < 3; k++) amp_moved |= mod[D_AMP_CURVE + k] != 0.f;
            const int curved = amp_moved || aq[AE_HOLD] > 0.f || aq[AE_CA] != 0.f || aq[AE_CD] != 0.f || aq[AE_CR] != 0.f;
            float amp0 = v->amp_out, amp1 = 0.f;
            if (curved) {
                float q[EP_N] = {modded(m, P_COUNT - 6, mod[D_AMPENV]), modded(m, P_COUNT - 5, mod[D_AMPENV + 1]),
                                 modded(m, P_COUNT - 4, mod[D_AMPENV + 2]), modded(m, P_COUNT - 3, mod[D_AMPENV + 3]),
                                 aq[AE_HOLD], modded(m, P_AMPENV + AE_CA, mod[D_AMP_CURVE]),
                                 modded(m, P_AMPENV + AE_CD, mod[D_AMP_CURVE + 1]),
                                 modded(m, P_AMPENV + AE_CR, mod[D_AMP_CURVE + 2])};
                if (pv->stage == ENV_IDLE) v->amp.stage = E_IDLE;
                amp1 = pe_env_step(&v->amp, pv->gate, q, m->sr, n);
                v->amp_out = amp1;
                pv->env = amp1;
                pv->stage = v->amp.stage == E_IDLE ? ENV_IDLE
                            : v->amp.stage == E_RELEASE ? ENV_RELEASE
                            : v->amp.stage == E_ATTACK ? ENV_ATTACK : ENV_DECAY;
            }
            /* the block: sub and noise first (anything may take them), then the oscillators, each
             * after the one it takes FM, AM or RING from where they don't take from each other */
            float om[5][CR], ol[NOSC][CR], orr[NOSC][CR], nz[2][CR];
            /* a warp may take the sub or noise as its source while they're silent in the mix */
            int src_sub = m->quick && mod[D_SUB] != 0.f, src_nz = 0; /* (nor may the sub lose its place) */
            for (int w = 0; w < NOSC; w++)
                if (o[w].n && o[w].needs_src) src_sub |= o[w].src == 3, src_nz |= o[w].src == 4;
            if (sub > 0.f || src_sub) {
                for (int i = 0; i < n; i++) {
                    float ph = v->sub_ph, sv;
                    switch (sub_shape) {
                    case 1: sv = ph < 0.5f ? 4.f * ph - 1.f : 3.f - 4.f * ph; break;
                    case 2: sv = dsp_saw(ph, sub_inc); break;
                    case 3: sv = dsp_pulse(ph, sub_inc, 0.5f); break;
                    default: sv = sinf(2.f * (float)M_PI * ph); break;
                    }
                    om[3][i] = sv;
                    v->sub_ph += sub_inc;
                    if (v->sub_ph >= 1.f) v->sub_ph -= 1.f;
                }
            } else {
                memset(om[3], 0, sizeof(float) * (size_t)n);
            }
            if ((noise > 0.f || src_nz) && nz_smp) {
                for (int i = 0; i < n; i++) {
                    long k = (long)v->nz_pos;
                    float t = (float)(v->nz_pos - (double)k), a, b;
                    if (m->nz_audio) {
                        a = m->nz_audio[k], b = m->nz_audio[k + 1 < m->nz_frames ? k + 1 : 0];
                    } else {
                        v->nz_rd.stream = m->nz_stream;
                        a = pe_reader_at(&v->nz_rd, &m->streams, k);
                        b = pe_reader_at(&v->nz_rd, &m->streams, k + 1 < m->nz_frames ? k + 1 : 0);
                    }
                    float x = a + (b - a) * t, d = 0.f;
                    long k1 = k + 1 < m->nz_frames ? k + 1 : 0;
                    if (m->nz_side) {
                        d = m->nz_side[k] + (m->nz_side[k1] - m->nz_side[k]) * t;
                    } else if (m->nz_side_stream >= 0) {
                        v->nz_srd.stream = m->nz_side_stream;
                        float sa = pe_reader_at(&v->nz_srd, &m->streams, k);
                        d = sa + (pe_reader_at(&v->nz_srd, &m->streams, k1) - sa) * t;
                    }
                    v->nz_pos += nz_inc;
                    if (v->nz_pos >= m->nz_frames - 1) v->nz_pos -= m->nz_frames - 1;
                    om[4][i] = x, nz[0][i] = x + d, nz[1][i] = x - d;
                }
            } else if (noise > 0.f || src_nz) {
                for (int i = 0; i < n; i++) {
                    for (int c = 0; c < 2; c++) {
                        float wn = dsp_noise(&v->rng);
                        v->noise_lp[c] += (wn - v->noise_lp[c]) * nlp;
                        nz[c][i] = (color > 0.f ? wn + (wn - v->noise_lp[c]) * color : v->noise_lp[c]) * 0.5f;
                    }
                    om[4][i] = nz[0][i] + nz[1][i];
                }
            } else {
                memset(om[4], 0, sizeof(float) * (size_t)n);
            }
            int order[NOSC] = {0, 1, 2}, done_[NOSC] = {0, 0, 0};
            for (int pass = 0; pass < 2; pass++)
                for (int k = 0; k + 1 < NOSC; k++) {
                    int a = order[k], b = order[k + 1];
                    int a_needs_b = o[a].n && o[a].needs_src && o[a].src == b;
                    int b_needs_a = o[b].n && o[b].needs_src && o[b].src == a;
                    if (a_needs_b && !b_needs_a) order[k] = b, order[k + 1] = a;
                }
            for (int k = 0; k < NOSC; k++) {
                int w = order[k];
                memset(ol[w], 0, sizeof(float) * (size_t)n);
                memset(orr[w], 0, sizeof(float) * (size_t)n);
                if (!o[w].n) {
                    memset(om[w], 0, sizeof(float) * (size_t)n);
                    done_[w] = 1;
                    continue;
                }
                int sidx = o[w].src;
                const float *srcbuf = sidx >= 5 ? v->fout[sidx - 5] : sidx >= NOSC || done_[sidx] ? om[sidx] : v->prev[sidx];
                pe_osc_block(m, v, w, &o[w], n, srcbuf, ol[w], orr[w], om[w]);
                done_[w] = 1;
            }
            for (int w = 0; w < NOSC; w++) memcpy(v->prev[w], om[w], sizeof(float) * (size_t)n);
            if (used >> S_AUDIO)
                for (int k = 0; k < 5; k++) { /* as loud as it is itself, not as it's turned up */
                    float sum = 0.f;
                    for (int i = 0; i < n; i++) sum += om[k][i];
                    v->heard[k] = clampf(sum / ((float)n * (k < NOSC && o[k].n ? o[k].amp : 1.f)), -1.f, 1.f);
                }
#if PE_SIMD
            /* the usual voice: one or two of the plain filters, one after the other, nothing sent anywhere on
             * the way. Left and right go through together, and what the filters are is settled once a block. */
            if (!m->src_sends && (serial || !f1.type || !f2.type) && pe_filt_plain(&f1) && pe_filt_plain(&f2)) {
                float in[4][2 * CR] = {{0}}; /* F1, F2, FILTERS, DIRECT; left and right in turn */
                int fed[4] = {0};
                for (int w = 0; w < NOSC; w++)
                    if (o[w].n && oroute[w] < 4) pe_feed(in[oroute[w]], ol[w], orr[w], 1.f, 1.f, n), fed[oroute[w]] = 1;
                if (sub > 0.f && sub_route < 4) pe_feed(in[sub_route], om[3], om[3], sub_g[0], sub_g[1], n), fed[sub_route] = 1;
                if (noise > 0.f && nz_route < 4) pe_feed(in[nz_route], nz[0], nz[1], nz_g[0], nz_g[1], n), fed[nz_route] = 1;
                if (fed[R_F1])
                    for (int j = 0; j < 2 * n; j++) in[R_BOTH][j] += in[R_F1][j];
                float *y1 = in[R_BOTH], *y2 = in[R_F2];
                pe_filt_block(&f1, v, 0, y1, flev[0], n);
                for (int j = 0; j < n; j++) v->fout[0][j] = 0.5f * (y1[2 * j] + y1[2 * j + 1]);
                const float g1 = m->p[P_BUS + BS_FOUT], g2 = m->p[P_BUS + BS_FOUT + 1];
                float *out = in[R_DIRECT];
                if (f2.type) {
                    for (int j = 0; j < 2 * n; j++) y2[j] += y1[j];
                    pe_filt_block(&f2, v, 1, y2, flev[1], n);
                    for (int j = 0; j < 2 * n; j++) out[j] += y2[j] * g2;
                } else { /* (with no second filter the first is what goes on) */
                    for (int j = 0; j < 2 * n; j++) out[j] += y1[j] * g1 + flev[1] * y2[j] * g2, y2[j] = flev[1] * (y2[j] + y1[j]);
                }
                for (int j = 0; j < n; j++) v->fout[1][j] = 0.5f * (y2[2 * j] + y2[2 * j + 1]);
                for (int j = 0; j < n; j++) {
                    const float e = (curved ? amp0 + (amp1 - amp0) * (float)(j + 1) / (float)n : poly_voice_adsr(pv, &ampenv)) *
                                    pv->vel * level * (amp_from + amp_step * (float)(j + 1));
                    io[2 * (at + j)] += out[2 * j] * e;
                    io[2 * (at + j) + 1] += out[2 * j + 1] * e;
                    if (e > *loud) *loud = e;
                }
            } else
#endif
            for (int j = 0; j < n; j++) {
                const int i = at + j;
                float bus[5][2] = {{0}}; /* F1, F2, FILTERS, DIRECT, and NONE (which goes nowhere) */
                float side[2][2] = {{0}}; /* FILTERS side by side: what each filter takes, by BALANCE */
#define FEED(r, b, l, rr)                                                                    \
    do {                                                                                        \
        bus[r][0] += (l), bus[r][1] += (rr);                                                    \
        if ((r) == R_BOTH) {                                                                    \
            const float g0 = sqrtf(1.f - (b)), g1 = sqrtf(b); /* equal power */     \
            side[0][0] += g0 * (l), side[0][1] += g0 * (rr);                                    \
            side[1][0] += g1 * (l), side[1][1] += g1 * (rr);                                    \
        }                                                                                       \
    } while (0)
                for (int w = 0; w < NOSC; w++)
                    if (o[w].n) FEED(oroute[w], bal[w], ol[w][j], orr[w][j]);
                if (sub > 0.f) FEED(sub_route, bal[NOSC], om[3][j] * sub_g[0], om[3][j] * sub_g[1]);
                if (noise > 0.f) FEED(nz_route, bal[NOSC + 1], nz[0][j] * nz_g[0], nz[1][j] * nz_g[1]);
#undef FEED
                float y[2], fy[2][2];
                const float fmain[2] = {m->p[P_BUS + BS_FOUT], m->p[P_BUS + BS_FOUT + 1]};
                for (int c = 0; c < 2; c++) {
                    float both = bus[R_BOTH][c], x;
                    float y1, y2;
                    if (!serial && f1.type && f2.type) {
                        y1 = flev[0] * filt_run(&f1, v, 0, c, side[0][c] + bus[R_F1][c]);
                        y2 = flev[1] * filt_run(&f2, v, 1, c, side[1][c] + bus[R_F2][c]);
                        x = y1 * fmain[0] + y2 * fmain[1];
                    } else {
                        y1 = flev[0] * filt_run(&f1, v, 0, c, both + bus[R_F1][c]);
                        y2 = flev[1] * filt_run(&f2, v, 1, c, y1 + bus[R_F2][c]);
                        /* (with no second filter the first is what goes on) */
                        x = f2.type ? y2 * fmain[1] : y1 * fmain[0] + flev[1] * bus[R_F2][c] * fmain[1];
                    }
                    if (c == 0) v->fout[0][j] = 0.5f * y1, v->fout[1][j] = 0.5f * y2;
                    else v->fout[0][j] += 0.5f * y1, v->fout[1][j] += 0.5f * y2;
                    y[c] = x + bus[R_DIRECT][c];
                    fy[0][c] = y1, fy[1][c] = y2;
                }
                for (int w = 0; w < 2; w++) {
                    int t = w ? f2.type : f1.type;
                    if (t == FT_COMB || t == FT_COMBN || t == FT_DIFFUSE) v->comb_at[w] = (v->comb_at[w] + 1) % COMB_MAX;
                }
                float e = (curved ? amp0 + (amp1 - amp0) * (float)(j + 1) / (float)n : poly_voice_adsr(pv, &ampenv)) *
                          pv->vel * level * (amp_from + amp_step * (float)(j + 1));
                io[2 * i] += y[0] * e;
                io[2 * i + 1] += y[1] * e;
                if (m->src_sends) { /* the sources' own sends: each as the voice plays it, at the voice's level */
                    const float *sq = m->p + P_BUS + BS_SRC;
                    for (int b = 0; b < 2; b++) {
                        float l = 0.f, r = 0.f;
                        for (int w = 0; w < NOSC; w++)
                            if (o[w].n && sq[2 * w + b] > 0.f) l += sq[2 * w + b] * ol[w][j], r += sq[2 * w + b] * orr[w][j];
                        if (sub > 0.f && sq[6 + b] > 0.f) l += sq[6 + b] * om[3][j] * sub_g[0], r += sq[6 + b] * om[3][j] * sub_g[1];
                        if (noise > 0.f && sq[8 + b] > 0.f) l += sq[8 + b] * nz[0][j] * nz_g[0], r += sq[8 + b] * nz[1][j] * nz_g[1];
                        if (sq[10 + b] > 0.f) l += sq[10 + b] * fy[0][0], r += sq[10 + b] * fy[0][1];
                        if (sq[12 + b] > 0.f) l += sq[12 + b] * fy[1][0], r += sq[12 + b] * fy[1][1];
                        sx[(size_t)b * 2 * CHUNK + 2 * i] += l * e, sx[(size_t)b * 2 * CHUNK + 2 * i + 1] += r * e;
                    }
                }
                if (e > *loud) *loud = e;
            }
            if (used >> (S_AUDIO + 5))
                for (int k = 0; k < 2; k++) {
                    float sum = 0.f;
                    for (int i = 0; i < n; i++) sum += v->fout[k][i];
                    v->heard[5 + k] = clampf(sum / (float)n, -1.f, 1.f);
                }
            if (vi == m->newest) {
                static const int SHOW_POS[NOSC] = {0, 4, 6};
                for (int w = 0; w < NOSC; w++)
                    SHOW(m->show[SHOW_POS[w]], o[w].kind == 1 && m->frames[w] > 1
                                                   ? clampf(modded(m, P_A + w * OSC_N + OSC_POS, mod[D_POS[w]]), 0.f, 1.f)
                                                   : 0.f);
            }
        }
    }
}
