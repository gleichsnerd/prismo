/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* modulation.c -- envelopes (ENV 2-4, and the amp's when it is curved) and the ten LFOs */
#include "internal.h"

/* ---- envelopes and LFOs ------------------------------------------------------------------------ */
/* Stage curves, c in -1..1. A rise is straight at c = 0 and bends as (1 - e^-kx) / (1 - e^-k), k up to
 * +-66 at the ends (fast first above 0, slow first below). A fall is the old exponential at c = 0
 * (k = 6.9), steeper up to k = 27.6 at +1, and below 0 eases through straight (c about -0.33)
 * to slow first, k = -66 at -1. */
static inline float bend(float x, float k) { return fabsf(k) < 1e-4f ? x : (1.f - expf(-k * x)) / (1.f - expf(-k)); }
static inline float curve_up(float x, float c) {
    return c == 0.f ? x : bend(x, (c < 0.f ? -1.f : 1.f) * (powf(67.f, fabsf(c)) - 1.f));
}
static inline float curve_down(float x, float c) { /* 0 -> 1 over the stage */
    if (c >= 0.f) return bend(x, 6.9078f * powf(4.f, c));
    float g = 2.0677f + c * 6.2724f; /* log(1 + 6.9078) down to -log(1 + 66) */
    return bend(x, (g < 0.f ? -1.f : 1.f) * (expf(fabsf(g)) - 1.f));
}
float pe_env_step(env *e, int gate, const float *q, float sr, int n) {
    float ms = (float)n / sr * 1000.f;
    if (!gate && e->stage < E_RELEASE) e->stage = E_RELEASE, e->from = e->level, e->x = 0.f;
    switch (e->stage) {
    case E_ATTACK:
        e->x += ms / fmaxf(q[EP_A], 0.5f);
        if (e->x >= 1.f) e->level = 1.f, e->stage = E_HOLD, e->x = 0.f;
        else e->level = e->from + (1.f - e->from) * curve_up(e->x, q[EP_CA]);
        break;
    case E_HOLD:
        e->x += q[EP_H] > 0.f ? ms / q[EP_H] : 1.f;
        if (e->x >= 1.f) e->stage = E_DECAY, e->x = 0.f;
        break;
    case E_DECAY:
        e->x += ms / fmaxf(q[EP_D], 1.f);
        if (e->x >= 1.f) e->level = q[EP_S], e->stage = E_SUSTAIN;
        else e->level = 1.f - (1.f - q[EP_S]) * curve_down(e->x, q[EP_CD]);
        break;
    case E_SUSTAIN: e->level = q[EP_S]; break;
    case E_RELEASE:
        e->x += ms / fmaxf(q[EP_R], 1.f);
        if (e->x >= 1.f) e->level = 0.f, e->stage = E_IDLE;
        else e->level = dsp_fade(e->from * (1.f - curve_down(e->x, q[EP_CR])), 1.f);
        break;
    default: e->level = 0.f; break;
    }
    return e->level;
}
float pe_lfo_hz(engine *m, int l, float mod) {
    const float *q = m->p + P_LFO + LP_N * l;
    int sync = (int)(q[LP_SYNC] + 0.5f);
    float hz;
    if (sync > 0 && sync < DIVISION_COUNT) {
        float bpm = m->bpm > 0.f ? m->bpm : 120.f;
        hz = bpm / 60.f / division_beats[sync];
    } else {
        hz = q[LP_RATE] * (lfo_fast(m, l) ? 25.f : 1.f);
    }
    return hz * powf(2000.f, mod); /* the whole range, 0.02..40 Hz, is about 2000x */
}
/* An LFO's value at phase ph; held/prev are its random steps, x its chaos. */
float pe_lfo_value(const engine *m, int l, float ph, float held, float prev, const float *x) {
    int shape = (int)(m->p[P_LFO + LP_N * l + LP_SHAPE] + 0.5f);
    switch (shape) {
    case LS_TRI: return ph < 0.5f ? 4.f * ph - 1.f : 3.f - 4.f * ph;
    case LS_UP: return 2.f * ph - 1.f;
    case LS_DOWN: return 1.f - 2.f * ph;
    case LS_SQUARE: return ph < 0.5f ? 1.f : -1.f;
    case LS_RANDOM: return held;
    case LS_SMOOTH: {
        float t = ph * ph * (3.f - 2.f * ph);
        return prev + (held - prev) * t;
    }
    case LS_DRAWN: {
        float f = ph * (LFO_TAB - 1);
        int i = (int)f;
        if (i >= LFO_TAB - 1) return m->lfo_tab[l][LFO_TAB - 1];
        return m->lfo_tab[l][i] + (m->lfo_tab[l][i + 1] - m->lfo_tab[l][i]) * (f - (float)i);
    }
    case LS_LORENZ: return clampf(x[0] / 20.f, -1.f, 1.f);
    case LS_ROSSLER: return clampf(x[0] / 12.f, -1.f, 1.f);
    default: return sinf(2.f * (float)M_PI * ph);
    }
}
/* A FAST LFO that's FREE, this many cycles after the block began: the shared one's phase, worked
 * out where each voice has got to. Its random steps are picked by which cycle it's in. */
float pe_lfo_free(engine *m, int l, float cycles) {
    float ph = m->lfo_was[l] + cycles, turn = floorf(ph);
    float held = m->lfo_held_was[l], prev = m->lfo_prev_was[l];
    if (turn > 0.f) {
        uint32_t s = m->lfo_seed + (uint32_t)turn * 2654435761u + (uint32_t)l * 40503u;
        uint32_t before = s - 2654435761u;
        prev = turn > 1.f ? (urand(&before), urand(&before) * 2.f - 1.f) : held;
        held = (urand(&s), urand(&s) * 2.f - 1.f);
    }
    ph += m->p[P_LFO + LP_N * l + LP_PHASE] - turn;
    return pe_lfo_value(m, l, ph - floorf(ph), held, prev, m->lfo_x[l]);
}
/* Move an LFO on by `cycles` of its own: phase, random steps and chaos (ONCE: stop at the end). */
void pe_lfo_advance(engine *m, uint32_t *rng, int l, float *ph, float *held, float *prev, float *x, float cycles, int once) {
    int shape = (int)(m->p[P_LFO + LP_N * l + LP_SHAPE] + 0.5f);
    if (shape == LS_LORENZ || shape == LS_ROSSLER) {
        if (x[0] == 0.f && x[1] == 0.f && x[2] == 0.f) x[0] = 0.1f + urand(rng), x[1] = 0.f, x[2] = 0.f;
        float t = cycles * (shape == LS_LORENZ ? 1.5f : 6.f);
        int steps = (int)ceilf(t / 0.004f);
        if (steps > 64) steps = 64;
        float dt = steps > 0 ? t / (float)steps : 0.f;
        for (int i = 0; i < steps; i++) {
            float dx, dy, dz;
            if (shape == LS_LORENZ) {
                dx = 10.f * (x[1] - x[0]), dy = x[0] * (28.f - x[2]) - x[1], dz = x[0] * x[1] - 2.6667f * x[2];
            } else {
                dx = -x[1] - x[2], dy = x[0] + 0.2f * x[1], dz = 0.2f + x[2] * (x[0] - 5.7f);
            }
            x[0] += dx * dt, x[1] += dy * dt, x[2] += dz * dt;
        }
    }
    *ph += cycles;
    if (*ph >= 1.f) {
        if (once) {
            *ph = 1.f;
            return;
        }
        *ph -= floorf(*ph);
        *prev = *held;
        *held = urand(rng) * 2.f - 1.f;
    }
}

/* DRAWN: n points across one cycle, -1..1, made into the LFO's table */
int pe_draw_lfo(engine *m, int l, const float *pts, int n) {
    if (l < 0 || l >= NLFO || n < 1) return -1;
    for (int i = 0; i < LFO_TAB; i++) {
        float x = n > 1 ? (float)i / (LFO_TAB - 1) * (float)(n - 1) : 0.f;
        int i0 = (int)x, i1 = i0 + 1 < n ? i0 + 1 : i0;
        m->lfo_tab[l][i] = clampf(pts[i0] + (pts[i1] - pts[i0]) * (x - (float)i0), -1.f, 1.f);
    }
    return 0;
}
