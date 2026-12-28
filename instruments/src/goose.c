/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* goose.c -- the goose instrument
 *
 * A honk: a nasal, buzzing reed (a narrow pulse) through two tight nasal
 * formants, its pitch jumping up at the start of each honk and falling off
 * at the end. HONKS is how many honks one key gives (1 to 4, in a quick
 * series). HONK is how long and full each one is. ANGER raises the pitch,
 * the breath noise and the rasp, shortens the gaps and opens the formants:
 * from a polite query to a hiss of pure fury. FLAP adds wings.
 *
 * readouts: 0 the loudest honk's level, 1 ANGER as heard, 2 wing flap (0..1).
 */
#include "instrument.h"
#include "dsp.h"
#include "poly.h"

enum { goose_HONK, goose_ANGER, goose_HONKS, goose_FLAP, goose_LEVEL, goose_A, goose_D, goose_S, goose_R,
       goose_GLIDE, goose_MODE, goose_COUNT };
static const pi_param_info goose_params[goose_COUNT] = {
    {"honk", "HONK", "", 0.f, 1.f, 0.5f, 0},
    {"anger", "ANGER", "", 0.f, 1.f, 0.3f, 0},
    {"honks", "HONKS", "", 1.f, 4.f, 2.f, PI_PARAM_STEPPED},
    {"flap", "FLAP", "", 0.f, 1.f, 0.f, 0},
    PI_POLY_PARAMS(2.f, 100.f, 1.f, 60.f),
};
typedef struct {
    const pi_ctx *ctx;
    float sr, p[goose_COUNT];
    pi_poly poly;
    float ph[PI_POLY_VOICES], age[PI_POLY_VOICES], hold[PI_POLY_VOICES];
    pi_svf form[PI_POLY_VOICES][2];
    pi_svf wing;
    float flap_ph;
    uint32_t rng;
    float show[3];
} goose;
static void goose_init(goose *m) {
    memset(m->ph, 0, sizeof(m->ph));
    memset(m->age, 0, sizeof(m->age));
    memset(m->hold, 0, sizeof(m->hold));
    memset(m->form, 0, sizeof(m->form));
    memset(&m->wing, 0, sizeof(m->wing));
    m->flap_ph = 0.f;
    m->rng = 0x600Eu;
    memset(m->show, 0, sizeof(m->show));
}
static void goose_start(goose *m, int i, int fresh) {
    m->age[i] = 0.f;
    if (fresh) {
        m->ph[i] = 0.f;
        memset(m->form[i], 0, sizeof(m->form[i]));
    }
}
static void goose_process(void *self, float *io, int frames) {
    goose *m = (goose *)self;
    PI_POLY_ENV(goose, m, env);
    const float honk = m->p[goose_HONK], anger = m->p[goose_ANGER], flap = m->p[goose_FLAP];
    const int honks = (int)(m->p[goose_HONKS] + 0.5f);
    const float len = 0.12f + 0.25f * honk, gap = (0.1f - 0.06f * anger) + 0.05f * (1.f - honk);
    const float amp = PI_POLY_LEVEL(goose, m) * 0.5f;
    const float f1 = 650.f + 450.f * anger, f2 = 1400.f + 900.f * anger;
    const float g1 = pi_svf_g(f1, m->sr), g2 = pi_svf_g(f2, m->sr), k = pi_svf_k(0.88f - 0.2f * anger);
    float loud = 0.f, wing_level = 0.f;
    for (int vi = 0; vi < PI_POLY_VOICES; vi++) {
        pi_voice *v = &m->poly.v[vi];
        if (pi_voice_idle(v)) continue;
        const float base = pi_poly_note(&m->poly, vi, PI_POLY_GLIDE(goose, m), frames) + 5.f * anger;
        for (int i = 0; i < frames; i++) {
            float t = m->age[vi];
            int which = (int)(t / (len + gap));
            float in = t - (float)which * (len + gap);
            float shape = 0.f, bend = 0.f;
            if (which < honks && in < len) { /* inside a honk: up fast, hold, fall off */
                float u = in / len;
                shape = fminf(1.f, u * 12.f) * (u > 0.75f ? (1.f - u) * 4.f : 1.f);
                bend = 4.f * fminf(1.f, u * 8.f) - 7.f * fmaxf(0.f, u - 0.6f) - 1.5f * (float)which;
            }
            float d = fminf(0.45f, pi_note_hz(base + bend) / m->sr);
            float ph = m->ph[vi];
            float x = pi_pulse(ph, d, 0.12f) + 0.35f * anger * pi_noise(&m->rng); /* a narrow reed, and rasp */
            m->ph[vi] = ph + d - floorf(ph + d);
            float b1, b2;
            pi_svf_run(&m->form[vi][0], x, g1, k, &b1, NULL);
            pi_svf_run(&m->form[vi][1], x, g2, k, &b2, NULL);
            float y = pi_soft((b1 + 0.7f * b2) * (1.5f + 2.f * anger)) * shape;
            float e = pi_voice_adsr(v, &env) * v->vel;
            y *= e * amp;
            io[2 * i] += y;
            io[2 * i + 1] += y;
            if (fabsf(y) > loud) loud = fabsf(y);
            m->age[vi] += 1.f / m->sr;
        }
        /* a goose stops by itself once its honks are done */
        if (m->age[vi] > (float)honks * (len + gap) + 0.05f) pi_voice_release(v);
    }
    if (flap > 0.f) { /* wings: bursts of filtered noise, faster when angry */
        const float rate = 4.f + 6.f * anger;
        const float wg = pi_svf_g(900.f, m->sr), wk = pi_svf_k(0.3f);
        for (int i = 0; i < frames; i++) {
            m->flap_ph += rate / m->sr;
            if (m->flap_ph >= 1.f) m->flap_ph -= 1.f;
            float env_w = m->flap_ph < 0.35f ? sinf((float)M_PI * m->flap_ph / 0.35f) : 0.f;
            float band;
            pi_svf_run(&m->wing, pi_noise(&m->rng), wg, wk, &band, NULL);
            float y = band * env_w * flap * 0.25f * (loud > 0.001f ? 1.f : 0.f);
            io[2 * i] += y;
            io[2 * i + 1] += y * 0.8f;
            if (env_w * flap > wing_level) wing_level = env_w * flap;
        }
    }
    m->show[0] = fminf(1.f, loud * 4.f);
    m->show[1] = anger;
    m->show[2] = wing_level;
}
static float goose_readout(void *self, int what) {
    goose *m = (goose *)self;
    return what >= 0 && what < 3 ? m->show[what] : 0.f;
}
PI_POLY_INSTRUMENT_READOUT(goose, "goose", "Goose")
