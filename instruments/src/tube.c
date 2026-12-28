/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* tube.c -- the tube instrument
 *
 * A blown pipe: a bore (a delay line as long as half the note's period,
 * with a soft, lossy end) driven by breath through a mouthpiece. With a
 * REED the mouthpiece is a cane flap that slaps shut as the pressure
 * swings: dark and hollow, odd harmonics, clarinet-like. With a JET the air
 * splits on an edge: breathier and purer, flute-like. BREATH is how hard you
 * blow: too little and it only hisses, a little more and it speaks, a lot
 * and it overblows into its upper notes and growls. STIFFNESS is the reed's
 * (or the lips') tension; NOISE the breath in the tone.
 *
 * The player is never quite steady: each note drifts a little, and long
 * notes grow a gentle vibrato (wave.h's player).
 *
 * readouts: 0 how hard the loudest voice is blowing (0..1), 1 its level.
 */
#include "instrument.h"
#include "dsp.h"
#include "poly.h"
#include "wave.h"

#define TUBE_LEN 4096
enum { tube_MOUTH, tube_BREATH, tube_STIFF, tube_NOISE, tube_LEVEL, tube_A, tube_D, tube_S, tube_R, tube_GLIDE,
       tube_MODE, tube_COUNT };
static const pi_param_info tube_params[tube_COUNT] = {
    {"mouthpiece", "MOUTHPIECE", "REED|JET", 0.f, 1.f, 0.f, PI_PARAM_STEPPED},
    {"breath", "BREATH", "", 0.f, 1.f, 0.6f, 0},
    {"stiffness", "STIFFNESS", "", 0.f, 1.f, 0.5f, 0},
    {"noise", "NOISE", "", 0.f, 1.f, 0.15f, 0},
    PI_POLY_PARAMS(40.f, 200.f, 1.f, 90.f),
};
typedef struct {
    const pi_ctx *ctx;
    float sr, p[tube_COUNT];
    pi_poly poly;
    float bore[PI_POLY_VOICES][TUBE_LEN], jet[PI_POLY_VOICES][TUBE_LEN];
    int w[PI_POLY_VOICES];
    float lp[PI_POLY_VOICES], dc[PI_POLY_VOICES][2];
    uint32_t rng;
    pi_drift drift[PI_POLY_VOICES];
    float show[2];
} tube;
static void tube_init(tube *m) {
    memset(m->bore, 0, sizeof(m->bore));
    memset(m->jet, 0, sizeof(m->jet));
    memset(m->w, 0, sizeof(m->w));
    memset(m->lp, 0, sizeof(m->lp));
    memset(m->dc, 0, sizeof(m->dc));
    m->rng = 0x7B3u;
    m->show[0] = m->show[1] = 0.f;
}
static void tube_start(tube *m, int i, int fresh) {
    pi_drift_start(&m->drift[i], 0x70BEu * (uint32_t)(i + 1));
    if (fresh) {
        memset(m->bore[i], 0, sizeof(m->bore[i]));
        memset(m->jet[i], 0, sizeof(m->jet[i]));
        m->lp[i] = m->dc[i][0] = m->dc[i][1] = 0.f;
    }
}
static inline float tube_tap(const float *b, int w, float d) {
    float rp = (float)w - d;
    while (rp < 0.f) rp += TUBE_LEN;
    int i0 = (int)rp;
    float fr = rp - (float)i0;
    int i1 = (i0 + 1) & (TUBE_LEN - 1);
    return b[i0 & (TUBE_LEN - 1)] * (1.f - fr) + b[i1] * fr;
}
static void tube_process(void *self, float *io, int frames) {
    tube *m = (tube *)self;
    PI_POLY_ENV(tube, m, env);
    const int jet = m->p[tube_MOUTH] > 0.5f;
    const float breath = m->p[tube_BREATH], stiff = m->p[tube_STIFF], noise = m->p[tube_NOISE];
    const float amp = PI_POLY_LEVEL(tube, m) * 0.5f;
    float loud = 0.f, blow = 0.f;
    for (int vi = 0; vi < PI_POLY_VOICES; vi++) {
        pi_voice *v = &m->poly.v[vi];
        if (pi_voice_idle(v)) continue;
        float hand = 0.f;
        for (int k = 0; k < frames; k++) hand = pi_drift_step(&m->drift[vi], m->sr, 0.3f, 0.08f, 5.0f);
        const float hz = pi_note_hz(pi_poly_note(&m->poly, vi, PI_POLY_GLIDE(tube, m), frames) + hand);
        /* a reed closes one end: the bore sounds an octave below its length, so half as long */
        /* a jet's loop sounds at 3/2 of its length's frequency (the jet's own delay is part of it) */
        float len = clampf(jet ? m->sr / (hz * 0.66667f) * 1.036f - 2.f : m->sr / hz * 0.5f - 0.3f, 2.f, (float)TUBE_LEN - 4.f);
        for (int i = 0; i < frames; i++) {
            float e = pi_voice_adsr(v, &env) * v->vel;
            float press = e * (jet ? 1.0f + 0.45f * breath : 0.35f + 0.85f * breath);
            press += press * noise * 0.4f * pi_noise(&m->rng);
            float back = tube_tap(m->bore[vi], m->w[vi], len);
            m->lp[vi] += (back - m->lp[vi]) * (0.45f + 0.3f * breath); /* the open end loses the top */
            float ret = -0.95f * m->lp[vi];
            float into;
            if (!jet) { /* a reed: how open it is depends on the pressure across it */
                float diff = ret - press;
                /* the reed only speaks in a band of tension for each pressure: follow it, and let
                 * STIFFNESS move within that band (brighter and buzzier as it stiffens) */
                float slope = fmaxf(0.27f, 0.57f - 0.5f * breath) + 0.04f * (stiff - 0.5f);
                float refl = clampf(0.7f - slope * diff, -1.f, 1.f);
                into = press + diff * refl;
            } else { /* a jet: the breath, delayed across the mouth hole, hits the edge */
                m->dc[vi][1] += (ret - m->dc[vi][1]) * 0.005f; /* keep the breath's steady push out of the loop */
                ret -= m->dc[vi][1];
                float jd = clampf(len * (0.26f + 0.06f * stiff), 1.f, (float)TUBE_LEN - 4.f);
                m->jet[vi][m->w[vi]] = press - 0.5f * ret;
                float j = tube_tap(m->jet[vi], m->w[vi], jd);
                into = clampf(j * j * j - j, -1.f, 1.f) + 0.5f * ret; /* the edge: a cubic */
            }
            m->bore[vi][m->w[vi]] = clampf(into, -2.f, 2.f);
            m->w[vi] = (m->w[vi] + 1) & (TUBE_LEN - 1);
            /* out: what leaves the bell, its offset taken away */
            float y = ret;
            m->dc[vi][0] += (y - m->dc[vi][0]) * 0.002f;
            y = (y - m->dc[vi][0]) * amp * (0.4f + 0.6f * e);
            io[2 * i] += y;
            io[2 * i + 1] += y;
            if (fabsf(y) > loud) {
                loud = fabsf(y);
                blow = press;
            }
        }
    }
    m->show[0] = fminf(1.f, blow);
    m->show[1] = fminf(1.f, loud * 3.f);
}
static float tube_readout(void *self, int what) {
    tube *m = (tube *)self;
    return what >= 0 && what < 2 ? m->show[what] : 0.f;
}
PI_POLY_INSTRUMENT_READOUT(tube, "tube", "Tube")
