/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* osc/setup.c -- an oscillator worked out for a voice's next block: pitch, unison, warps, zone */
#include "osc/osc.h"

int pe_pick_zone(const psample *s, int note, float vel) {
    /* the zone holding the key and velocity; else, of those holding the key, the one nearest in
     * velocity (a velocity between two layers takes the nearer, not the first); else the nearest
     * root, nearest in velocity among equals */
    int best = -1, in_key = -1;
    float dist = 1e9f, vdist = 1e9f, kvd = 1e9f;
    for (int k = 0; k < s->nz; k++) {
        const pzone *z = &s->z[k];
        const float vd = vel < z->vlo ? z->vlo - vel : (vel > z->vhi ? vel - z->vhi : 0.f);
        if (note >= (int)z->lo && note <= (int)z->hi) {
            if (vd == 0.f) return k; /* velocities 0..1 */
            if (vd < kvd) kvd = vd, in_key = k;
        }
        float d = fabsf((float)note - z->root);
        if (d < dist || (d == dist && vd < vdist)) dist = d, vdist = vd, best = k;
    }
    return in_key >= 0 ? in_key : best;
}
/* where copy u of n sits across DETUNE, -1..1: evenly, or bent toward the middle by SPREAD
 * (about 2 gives an exponential spread, about 1.4 a supersaw-like one) */
static inline float uni_spread(int u, int n, float shape) {
    if (n < 2) return 0.f;
    float s = (float)u / (n - 1) * 2.f - 1.f;
    if (shape == 1.f || shape <= 0.f) return s;
    return (s < 0.f ? -1.f : 1.f) * powf(fabsf(s), shape);
}
/* The table a block reads, between its two frames, if it was the same one last time it was asked for (so a
 * POSITION on the move never has it made); NULL: read both. Not while voices are played on other threads. */
static const float *mixed_table(engine *m, int w, int level, const osc_now *o) {
    pmixed *x = &m->mixed[w];
    if (m->nworkers || level < 0 || level >= MIX_LEVELS || o->ff == 0.f) return NULL;
    float *t = x->t + wt_offset(level) + 2 * level;
    if (x->made[level].a == o->ta && x->made[level].b == o->tb && x->made[level].f == o->ff) return t;
    if (x->asked[level].a != o->ta || x->asked[level].b != o->tb || x->asked[level].f != o->ff) {
        x->asked[level].a = o->ta, x->asked[level].b = o->tb, x->asked[level].f = o->ff;
        return NULL;
    }
    for (int i = 0; i < o->len; i++) t[i] = o->ta[i] + (o->tb[i] - o->ta[i]) * o->ff;
    t[o->len] = t[0];
    x->made[level].a = o->ta, x->made[level].b = o->tb, x->made[level].f = o->ff;
    return t;
}
/* MORPH: the two tables' waves at this POSITION, mixed into one of the voice's own, which is kept
 * while nothing moves. (Their harmonics line up: every table is made the same way.) */
static void morphed(engine *m, pvoice *v, int w, float at, float morph, int level, osc_now *o) {
    const float pos = at * (float)(m->frames2[w] - 1);
    int g0 = (int)pos;
    if (g0 > m->frames2[w] - 2) g0 = m->frames2[w] - 2 < 0 ? 0 : m->frames2[w] - 2;
    const int g1 = m->frames2[w] > 1 ? g0 + 1 : g0;
    const float gg = m->frames2[w] > 1 ? clampf(pos - (float)g0, 0.f, 1.f) : 0.f;
    const float *ua = m->mip2[w] + (size_t)g0 * 2 * WT_N + wt_offset(level), *ub = m->mip2[w] + (size_t)g1 * 2 * WT_N + wt_offset(level);
    float *t = m->between + ((size_t)(v - m->v) * NOSC + (size_t)w) * (WT_N + 1);
    if (v->mo[w].ta != o->ta || v->mo[w].tb != o->tb || v->mo[w].ua != ua || v->mo[w].ub != ub || v->mo[w].ff != o->ff ||
        v->mo[w].gg != gg || v->mo[w].morph != morph) {
        const float a = (1.f - morph) * (1.f - o->ff), b = (1.f - morph) * o->ff, c = morph * (1.f - gg), d = morph * gg;
        const float *ta = o->ta, *tb = o->tb;
        for (int i = 0; i < o->len; i++) t[i] = a * ta[i] + b * tb[i] + c * ua[i] + d * ub[i];
        t[o->len] = t[0];
        v->mo[w].ta = ta, v->mo[w].tb = tb, v->mo[w].ua = ua, v->mo[w].ub = ub;
        v->mo[w].ff = o->ff, v->mo[w].gg = gg, v->mo[w].morph = morph;
    }
    o->ta = o->tb = o->mixed = t;
    o->ff = 0.f;
}
void pe_osc_setup(engine *m, pvoice *v, int w, float note, const float *mod, int n, osc_now *o) {
    const int base = P_A + w * OSC_N;
    const float *q = m->p + base;
    o->amp = modded(m, base + OSC_LEVEL, mod[D_LEVEL[w]]);
    o->n = 0, o->kind = 0;
    /* silent, it's not worked out; but one that's only silent for part of each cycle goes on round, or its pitch would drop */
    if (o->amp <= 0.0001f && !(m->quick && mod[D_LEVEL[w]] != 0.f)) return;
    if ((float)v->key < q[OSC_KEY_LO] || (float)v->key > q[OSC_KEY_HI]) return; /* outside its keys */
    const int type = (int)(q[OSC_TYPE] + 0.5f);
    int sample = type == T_SAMPLE || type == T_GRAIN;
    for (int k = 0; k < 2; k++) {
        o->wm[k] = (int)(q[k ? OSC_WARP2_MODE : OSC_WARP_MODE] + 0.5f);
        o->wa[k] = modded(m, base + (k ? OSC_WARP2 : OSC_WARP), mod[k ? D_WARP2[w] : D_WARP[w]]);
        if (sample && phase_warp(o->wm[k])) o->wm[k] = W_OFF; /* these bend a cycle: tables only */
    }
    o->src = (int)(q[OSC_WARP_SRC] + 0.5f);
    float lpa = 0.f;
    for (int k = 0; k < 2; k++)
        if (o->wm[k] == W_LP || o->wm[k] == W_HP) {
            float a = fabsf(o->wa[k]);
            /* LOW-PASS opens as it turns up (48 Hz to past 20 kHz); HIGH-PASS closes */
            float hz = o->wm[k] == W_LP ? fminf(48.5f * powf(2.f, 9.6f * a), 0.45f * m->sr) : 20.f * powf(1000.f, a);
            lpa = 1.f - expf(-6.2831853f * hz / m->sr);
        }
    o->lp_a = lpa;
    /* a table with KEYTRACK off plays as if every key were middle C (routes move it from there) */
    float pitch = (type != T_SAMPLE && type != T_GRAIN && q[OSC_KEYTRACK] < 0.5f ? 60.f : note) + 12.f * roundf(q[OSC_OCTAVE]) + roundf(q[OSC_SEMI]) + (q[OSC_FINE] + 100.f * mod[D_FINE[w]]) / 100.f +
                  48.f * (mod[D_OPITCH[w]] + mod[D_PITCH]);
    int uni = (int)(q[OSC_UNISON] + 0.5f);
    if (uni < 1) uni = 1;
    if (uni > m->max_uni) uni = m->max_uni;
    float det = modded(m, base + OSC_DETUNE, mod[D_DETUNE[w]]);
    float width = modded(m, base + OSC_WIDTH, mod[D_WIDTH0 + w]), blend = q[OSC_BLEND];
    const int stack = (int)(q[OSC_STACK] + 0.5f);
    float pan = clampf(modded(m, base + OSC_PAN, mod[D_OPAN[w]]) + mod[D_PAN], -1.f, 1.f);
    float wt[UNI], sum = 0.f;
    for (int u = 0; u < uni; u++) {
        int centre = uni == 1 || (uni & 1 ? u == uni / 2 : (u == uni / 2 || u == uni / 2 - 1));
        wt[u] = centre || stack ? 1.f : 2.f * blend; /* a STACK's notes all sound alike */
        sum += wt[u] * wt[u];
    }
    float norm = sum > 0.f ? 1.f / sqrtf(sum) : 0.f;
    float hz = dsp_note_hz(pitch);
    if (sample) {
        const psample *s = &m->smp[w];
        if (s->nz <= 0 || v->zone[w] < 0 || v->zone[w] >= s->nz) return;
        o->z = &s->z[v->zone[w]];
        float key = q[OSC_KEYTRACK] >= 0.5f ? pitch - o->z->root : pitch - note;
        double ratio = pow(2.0, key / 12.0) * o->z->sr / m->sr;
        float a = clampf(q[OSC_LOOP_START], 0.f, 1.f), b = clampf(q[OSC_LOOP_END], 0.f, 1.f);
        if (b < a) {
            float t = a;
            a = b, b = t;
        }
        o->ls = a * (o->z->len - 1), o->le = b * (o->z->len - 1);
        if (o->le - o->ls < 16.0) o->le = o->ls + 16.0;
        o->loop = (int)(q[OSC_LOOP] + 0.5f);
        if (type == T_GRAIN) { /* POSITION where, WARP size, WARP 2 density, BLEND spray, DETUNE and WIDTH spread */
            const double span = o->le - o->ls;
            /* SCAN moves the grains on through the sample (1: as fast as it was recorded), round the loop */
            double at = clampf(modded(m, base + OSC_POS, mod[D_POS[w]]), 0.f, 1.f);
            if (v->scan[w] != 0.0) at += v->scan[w] * o->z->sr / (span > 1.0 ? span : 1.0), at -= floor(at);
            o->g_pos = o->ls + at * span;
            v->scan[w] += (double)modded(m, base + OSC_SCAN, mod[D_SCAN0 + w]) * n / m->sr;
            o->g_spray = clampf(q[OSC_BLEND], 0.f, 1.f) * 0.25 * span;
            o->g_ratio = ratio;
            float size = 0.5f * (clampf(o->wa[0], -1.f, 1.f) + 1.f), dens = 0.5f * (clampf(o->wa[1], -1.f, 1.f) + 1.f);
            o->g_len = fmaxf(16.f, 0.010f * powf(50.f, size) * m->sr);        /* 10-500 ms */
            o->g_every = fmaxf(8.f, m->sr / (2.f * powf(100.f, dens)));      /* 2-200 grains a second */
            o->g_detune = det * (uni > 1 ? 1.f : 0.f), o->g_width = width;
            o->g_under = clampf(q[OSC_PHASE], 0.f, 1.f);
            o->wm[0] = o->wm[1] = W_OFF; /* the warps are the grains' controls here */
            o->kind = 3;
            o->n = 1;
            float a = (pan + 1.f) * 0.25f * (float)M_PI;
            o->l_amp[0] = cosf(a) * 1.4142f * o->amp, o->r_amp[0] = sinf(a) * 1.4142f * o->amp;
            o->fm = o->self_fm = 0.f, o->needs_src = o->outwarp = 0;
            return;
        }
        for (int u = 0; u < uni; u++) {
            float spread = uni_spread(u, uni, q[OSC_SPREAD]);
            o->inc[u] = ratio * pow(2.0, spread * det / 1200.0 + stack_iv(stack, u) / 12.0);
            if (v->age == 0.f && mod[D_START[w]] != 0.f) /* the note's first step: START moved by its routes */
                v->ph[w][u] = fmin(fmax(v->ph[w][u] + mod[D_START[w]] * (o->z->len - 2), 0.0), o->z->len - 2.0);
        }
        o->kind = 2;
    } else {
        const float *mipw = type == T_SPECTRAL ? m->spec[w] : m->mip[w];
        if (!mipw) return;
        const int frames = type == T_SPECTRAL ? m->spec_frames[w] : m->frames[w];
        float at = modded(m, base + OSC_POS, mod[D_POS[w]]);
        if (type == T_SPECTRAL && m->spec_secs[w] > 0.f) { /* SCAN: on through the frames, round again at the end */
            if (v->scan[w] != 0.0) at += (float)(v->scan[w] / m->spec_secs[w]), at -= floorf(at);
            v->scan[w] += (double)modded(m, base + OSC_SCAN, mod[D_SCAN0 + w]) * n / m->sr;
        }
        float pos = at * (float)(frames - 1);
        int f0 = (int)pos;
        if (f0 > frames - 2) f0 = frames - 2 < 0 ? 0 : frames - 2;
        int f1 = frames > 1 ? f0 + 1 : f0;
        o->ff = frames > 1 ? clampf(pos - (float)f0, 0.f, 1.f) : 0.f;
        float top = hz * powf(2.f, det / 1200.f), up = 0.f;
        for (int u = 0; u < uni; u++) up = fmaxf(up, stack_iv(stack, u));
        top *= powf(2.f, up / 12.f); /* the highest copy of a STACK picks how smooth a table it reads */
        for (int k = 0; k < 2; k++)
            if (o->wm[k] == W_SYNC) top *= 1.f + 15.f * fabsf(o->wa[k]);
        int level = wt_level(top, m->sr);
        o->len = WT_N >> level;
        o->ta = mipw + (size_t)f0 * 2 * WT_N + wt_offset(level);
        o->tb = mipw + (size_t)f1 * 2 * WT_N + wt_offset(level);
        const float morph = type == T_TABLE && m->mip2[w] ? modded(m, P_LATE + LT_MORPH + w, mod[D_MORPH0 + w]) : 0.f;
        if (morph > 0.f) morphed(m, v, w, at, morph, level, o);
        else o->mixed = mixed_table(m, w, level, o);
        const int still = m->p[P_BUS + BS_DRIFT] <= 0.f; /* each copy's share of the pitch is as it was unless something moves it */
        const int kept = still && v->uc[w].uni == uni && v->uc[w].stack == stack && v->uc[w].det == det && v->uc[w].spread == q[OSC_SPREAD];
        const float drift = m->p[P_BUS + BS_DRIFT];
        for (int u = 0; u < uni; u++) {
            float spread = kept ? 0.f : uni_spread(u, uni, q[OSC_SPREAD]), wander = 0.f;
            if (drift > 0.f) { /* each copy glides toward a point of its own choosing, then picks another */
                if ((v->drift_left[w][u] -= (float)n / m->sr) <= 0.f) {
                    v->drift_to[w][u] = urand(&v->rng) * 2.f - 1.f;
                    v->drift_left[w][u] = 0.08f + 0.25f * urand(&v->rng);
                }
                v->drift[w][u] += (v->drift_to[w][u] - v->drift[w][u]) * (1.f - expf(-(float)n / (0.06f * m->sr)));
                wander = drift * v->drift[w][u];
            }
            const float share = kept ? v->uc[w].inc[u] : powf(2.f, (spread * det + wander) / 1200.f + stack_iv(stack, u) / 12.f);
            v->uc[w].inc[u] = share;
            o->inc[u] = hz * share / m->sr;
            o->inc32[u] = (uint32_t)(o->inc[u] * 4294967296.0);
        }
        v->uc[w].uni = still ? uni : 0, v->uc[w].stack = stack, v->uc[w].det = det, v->uc[w].spread = q[OSC_SPREAD];
        o->lenlog = 11 - level;
        o->kind = 1;
        if (v->age == 0.f && mod[D_OPHASE0 + w] != 0.f) /* the note's first step: PHASE moved by its routes */
            for (int u = 0; u < UNI; u++) {
                float ph = v->ph[w][u] + mod[D_OPHASE0 + w];
                v->ph[w][u] = ph - floorf(ph);
                v->ph32[w][u] = (uint32_t)((double)v->ph[w][u] * 4294967295.0);
            }
    }
    o->fm = o->self_fm = 0.f;
    o->needs_src = o->outwarp = 0;
    o->eo = 0.f;
    for (int k = 0; k < 2; k++) {
        int md = o->wm[k];
        float a = o->wa[k], aa = fabsf(a);
        o->lut[k] = NULL, o->sync[k] = o->pwm[k] = o->flip[k] = 0.f;
        if (md == W_FM) o->fm += a * 0.5f, o->needs_src = 1;
        if (md == W_DEEPFM) o->fm += a * 4.f, o->needs_src = 1; /* the same, eight times as far: up to four cycles */
        else if (md == W_SELFFM) o->self_fm += a * 0.5f;
        else if (md == W_AM || md == W_RING) o->needs_src = 1;
        if (md == W_EVENODD && o->kind == 1) o->eo = clampf(o->eo + a, -1.f, 1.f);
        if (md == W_SYNC) o->sync[k] = 1.f + 15.f * aa;
        if (md == W_PWM) o->pwm[k] = 1.f - 0.98f * aa;
        if (md == W_FLIP) o->flip[k] = 1.f - 0.5f * aa;
        if (lut_warp(md) && o->kind == 1 && a != 0.f) {
            if (v->lut_mode[w][k] != md || v->lut_amt[w][k] != a) { /* moved: draw its curve again */
                float dummy = 1.f;
                for (int i = 0; i <= LUT_N; i++) v->lut[w][k][i] = (float)warp_phase(md, a, (double)i / LUT_N, &dummy);
                v->lut_mode[w][k] = md, v->lut_amt[w][k] = a;
            }
            o->lut[k] = v->lut[w][k];
        }
        if (out_warp(md) && a != 0.f) o->outwarp = 1;
    }
    o->plain = o->fm == 0.f && o->self_fm == 0.f && o->eo == 0.f && !o->outwarp && !o->lut[0] && !o->lut[1] && o->sync[0] == 0.f &&
               o->sync[1] == 0.f && o->pwm[0] == 0.f && o->pwm[1] == 0.f && o->flip[0] == 0.f && o->flip[1] == 0.f;
    const int placed = v->uc[w].placed == uni && v->uc[w].width == width && v->uc[w].pan == pan;
    v->uc[w].placed = uni, v->uc[w].width = width, v->uc[w].pan = pan;
    for (int u = 0; u < uni; u++) {
        if (placed) {
            o->l_amp[u] = v->uc[w].l[u] * norm * wt[u] * o->amp, o->r_amp[u] = v->uc[w].r[u] * norm * wt[u] * o->amp;
            continue;
        }
        /* copies spread evenly from left to right; WIDTH past 1 moves them out to the sides,
         * every other one left and right, all the way at 2 */
        float spread = uni > 1 ? (float)u / (uni - 1) * 2.f - 1.f : 0.f;
        if (uni > 1 && width > 1.f) spread += (width - 1.f) * ((u & 1 ? 1.f : -1.f) - spread);
        float p = clampf(pan + spread * fminf(width, 1.f), -1.f, 1.f);
        float a = (p + 1.f) * 0.25f * (float)M_PI; /* equal power */
        v->uc[w].l[u] = cosf(a) * 1.4142f, v->uc[w].r[u] = sinf(a) * 1.4142f;
        o->l_amp[u] = v->uc[w].l[u] * norm * wt[u] * o->amp;
        o->r_amp[u] = v->uc[w].r[u] * norm * wt[u] * o->amp;
    }
    o->n = uni;
}
