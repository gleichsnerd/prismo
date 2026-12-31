/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* shawm.c -- shawms and crumhorns
 *
 * The double reeds of town bands and church processions, as waveguides: a
 * reed that opens and shuts with the pressure across it, on a bore that
 * sends the pressure wave back to it. A reed held in the lips (a shawm)
 * opens into a wide cone, which sounds every harmonic and is loud enough
 * for an outdoor wedding. A reed under a cap (a crumhorn) sits on a narrow
 * cylinder, closed at the reed end, which sounds odd harmonics only: a soft,
 * comic buzz. BORE picks which.
 *
 * BITE is how hard the reed is pinched (a stiffer reed: brighter, rasping),
 * SIZE how big the instrument is (its bell rounder and darker: from a
 * treble to a great bass), BREATH the air in the tone, the player's
 * unsteadiness and their vibrato. As with a real reed, playing harder
 * (velocity, the envelope) also plays brighter.
 *
 * TONGUE is how each note is begun: the tongue holds the reed shut and lets
 * it go with a puff, so the note starts with a push and a little spit
 * (0: breathed in softly). Slurred notes in LEGATO are not tongued.
 *
 * The conical bore is STK's Saxofony arrangement (two delay lines either
 * side of the reed), the cylinder STK's Clarinet (STK is the Synthesis
 * ToolKit: STK-LICENSE.txt); the drift and vibrato are wave.h's player.
 * The cone also loses its top on every trip, at a
 * multiple of the note, or the reed overblows: the octave takes over and
 * the note turns shrill.
 *
 * readouts: 0 the loudest voice's breath pressure (0..1), 1 its level.
 */
#include "instrument.h"
#include "dsp.h"
#include "poly.h"
#include "wave.h"

enum { shawm_BORE, shawm_BITE, shawm_SIZE, shawm_BREATH, shawm_TONGUE, shawm_LEVEL, shawm_A, shawm_D, shawm_S, shawm_R,
       shawm_GLIDE, shawm_MODE, shawm_COUNT };
static const pi_param_info shawm_params[shawm_COUNT] = {
    {"bore", "BORE", "SHAWM|CRUMHORN", 0.f, 1.f, 0.f, PI_PARAM_STEPPED},
    {"bite", "BITE", "", 0.f, 1.f, 0.5f, 0},
    {"size", "SIZE", "", 0.f, 1.f, 0.4f, 0},
    {"breath", "BREATH", "", 0.f, 1.f, 0.25f, 0},
    {"tongue", "TONGUE", "", 0.f, 1.f, 0.4f, 0},
    PI_POLY_PARAMS(40.f, 250.f, 0.85f, 110.f),
};
typedef struct {
    pi_wline up, down;      /* the bore either side of the reed (the cylinder uses `up` only) */
    float zero;             /* the bore's loss: a one-zero average */
    pi_onepole wall;        /* the cone's loss, which follows the note */
    pi_dcblock dc;
    pi_onepole bell, hp;
    pi_drift drift;
    float tongue;           /* the tongue's release, decaying */
} sh_voice;
typedef struct {
    const pi_ctx *ctx;
    float sr, p[shawm_COUNT];
    pi_poly poly;
    sh_voice v[PI_POLY_VOICES];
    uint32_t rng;
    float show[2];
} shawm;
static void shawm_init(shawm *m) {
    memset(m->v, 0, sizeof(m->v));
    m->rng = 0x5AA7u;
    m->show[0] = m->show[1] = 0.f;
}
static void shawm_start(shawm *m, int i, int fresh) {
    if (fresh) {
        uint32_t keep = m->v[i].drift.rng;
        memset(&m->v[i], 0, sizeof(m->v[i]));
        m->v[i].drift.rng = keep;
    }
    pi_drift_start(&m->v[i].drift, 0x9E37u * (uint32_t)(i + 1));
    if (fresh || (int)(m->p[shawm_MODE] + 0.5f) != 2) m->v[i].tongue = 0.6f + 0.4f * m->poly.v[i].vel;
}
static void shawm_process(void *self, float *io, int frames) {
    shawm *m = (shawm *)self;
    PI_POLY_ENV(shawm, m, env);
    const int capped = m->p[shawm_BORE] > 0.5f;
    const float bite = m->p[shawm_BITE], size = m->p[shawm_SIZE], breath = m->p[shawm_BREATH];
    const float amp = PI_POLY_LEVEL(shawm, m) * (capped ? 0.55f : 0.5f);
    /* the reed: a stiffer pinch shuts it sooner */
    const float slope = capped ? -(0.28f + 0.12f * bite) : (0.47f + 0.06f * bite); /* inside where a reed speaks */
    const float offset = capped ? 0.7f : 0.5f;
    const float wall_hz = 8.f + 6.f * bite; /* the cone's loss, in multiples of the note */
    const float wall_k = 2.f * (float)M_PI * wall_hz;
    const float c = 0.62f - 0.24f * size; /* the bore's losses: a bigger bore is darker */
    const float bell_k = 1.f - expf(-2.f * (float)M_PI * ((6500.f - 5600.f * size) * (0.7f + 0.6f * bite)) / m->sr);
    const float hp_k = 1.f - expf(-2.f * (float)M_PI * (90.f + 60.f * (1.f - size)) / m->sr);
    float loud = 0.f, blow = 0.f;
    const float tongue = m->p[shawm_TONGUE];
    const float tongue_fall = expf(-1.f / (0.018f * m->sr));
    for (int vi = 0; vi < PI_POLY_VOICES; vi++) {
        pi_voice *v = &m->poly.v[vi];
        if (pi_voice_idle(v)) continue;
        sh_voice *s = &m->v[vi];
        const float note = pi_poly_note(&m->poly, vi, PI_POLY_GLIDE(shawm, m), frames);
        float len = 0.f, wall = 1.f;
        for (int i = 0; i < frames; i++) {
            if ((i & 15) == 0) { /* the player's pitch, retuned every 16 samples */
                float bend = 0.f;
                for (int k = 0; k < 16; k++) bend = pi_drift_step(&s->drift, m->sr, 0.4f + breath, 0.12f * breath, 5.2f);
                float hz = pi_note_hz(note + bend);
                const float period = m->sr / hz;
                /* the loss filters and reed add a little */
                len = capped ? 0.5f * period - 0.6f : period * (1.f - 1.f / wall_k) - 0.5f;
                wall = 1.f - expf(-wall_k / period);
            }
            float e = pi_voice_adsr(v, &env);
            /* a cone speaks its own note over a narrower range of breath than a cylinder */
            float press = capped ? (0.5f + 0.32f * v->vel + 0.12f * bite) * e : (0.64f + 0.16f * v->vel + 0.08f * bite) * e;
            press += press * breath * 0.18f * pi_noise(&m->rng); /* the air in it */
            float tg = s->tongue * tongue;
            if (s->tongue > 1e-4f) { /* the tongue lets the reed go: a push of air, and its spit */
                press += tg * (0.35f + 0.3f * pi_noise(&m->rng)) * (0.3f + e);
                s->tongue *= tongue_fall;
            } else {
                s->tongue = 0.f;
            }
            float out;
            if (capped) { /* a cylinder closed at the reed: STK Clarinet */
                float back = pi_wline_out(&s->up, len);
                float lp = c * back + (1.f - c) * s->zero;
                s->zero = back;
                float diff = -0.95f * lp - press;
                pi_wline_in(&s->up, press + diff * pi_reed(diff, offset, slope));
                out = back;
            } else { /* a cone: the reed between two lengths of bore, STK Saxofony */
                const float pos = 0.4f;
                float b0 = pi_wline_out(&s->up, len * (1.f - pos));
                float lp = c * b0 + (1.f - c) * s->zero;
                s->zero = b0;
                float temp = -0.95f * pi_onepole_run(&s->wall, lp, wall);
                out = temp - pi_wline_out(&s->down, len * pos);
                float diff = press - out;
                pi_wline_in(&s->down, temp);
                pi_wline_in(&s->up, press - diff * pi_reed(diff, offset, slope) - temp);
            }
            /* out of the bell: the breath's push taken away, the bell's size in the tone */
            float y = pi_dcblock_run(&s->dc, out);
            y = pi_onepole_run(&s->bell, y, bell_k);
            y -= pi_onepole_run(&s->hp, y, hp_k) * 0.6f;
            y += tg * 0.05f * pi_noise(&m->rng); /* the "t" itself */
            y = pi_soft(y * 1.6f) * amp * (capped ? 1.f : 0.45f + 0.7f * v->vel); /* a steadier breath, so touch sets the loudness */
            io[2 * i] += y;
            io[2 * i + 1] += y;
            if (fabsf(y) > loud) {
                loud = fabsf(y);
                blow = press;
            }
        }
    }
    m->show[0] = fminf(1.f, blow);
    m->show[1] = fminf(1.f, loud * 2.f);
}
static float shawm_readout(void *self, int what) {
    shawm *m = (shawm *)self;
    return what >= 0 && what < 2 ? m->show[what] : 0.f;
}
PI_POLY_INSTRUMENT_READOUT(shawm, "shawm", "Shawm")
