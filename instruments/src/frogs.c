/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* frogs.c -- the frogs instrument
 *
 * A pond. Each key held puts frogs in it, croaking at the key's pitch for as
 * long as it is held, each in its own time. A croak is a burst of throat
 * pulses (a frog's buzz is pulses, not a tone) through a vocal-sac
 * resonance. SIZE goes from a tiny peeper (high, fast, thin) to a
 * bullfrog (low, slow, booming). CROAK RATE is how often each frog
 * croaks; CHORUS how many frogs a key brings (1 to 3) and how freely they
 * wander from each other's timing. SWAMP adds the night around them.
 *
 * readouts: 0 how many frogs are croaking right now, 1 the pond's level,
 * 2 + n: frog n's throat (0..1, n < 12), for drawing their sacs.
 */
#include "instrument.h"
#include "dsp.h"
#include "poly.h"

#define FROGS_PER 3
enum { frogs_SIZE, frogs_RATE, frogs_CHORUS, frogs_SWAMP, frogs_LEVEL, frogs_A, frogs_D, frogs_S, frogs_R,
       frogs_GLIDE, frogs_MODE, frogs_COUNT };
static const pi_param_info frogs_params[frogs_COUNT] = {
    {"size", "SIZE", "", 0.f, 1.f, 0.5f, 0},
    {"rate", "CROAK RATE", "Hz", 0.3f, 6.f, 1.5f, PI_PARAM_LOG},
    {"chorus", "CHORUS", "", 0.f, 1.f, 0.5f, 0},
    {"swamp", "SWAMP", "", 0.f, 1.f, 0.3f, 0},
    PI_POLY_PARAMS(5.f, 100.f, 1.f, 300.f),
};
typedef struct {
    float timer;   /* seconds to the next croak */
    float t;       /* seconds into the current croak, or <0: quiet */
    float ph, pulse_ph, throat;
    pi_svf sac;
} frog;
typedef struct {
    const pi_ctx *ctx;
    float sr, p[frogs_COUNT];
    pi_poly poly;
    frog f[PI_POLY_VOICES][FROGS_PER];
    pi_svf night[2];
    float crickets, night_level;
    uint32_t rng;
    float show[2 + PI_POLY_VOICES * FROGS_PER];
} frogs;
static float frog_rand(frogs *m) { return 0.5f + 0.5f * pi_noise(&m->rng); }
static void frogs_init(frogs *m) {
    memset(m->f, 0, sizeof(m->f));
    memset(m->night, 0, sizeof(m->night));
    m->crickets = 0.f;
    m->night_level = 0.f;
    m->rng = 0xF206u;
    memset(m->show, 0, sizeof(m->show));
}
static void frogs_start(frogs *m, int i, int fresh) {
    (void)fresh;
    for (int k = 0; k < FROGS_PER; k++) {
        m->f[i][k].timer = 0.02f + 0.25f * (float)k * frog_rand(m); /* the first croaks at once */
        m->f[i][k].t = -1.f;
    }
}
static void frogs_process(void *self, float *io, int frames) {
    frogs *m = (frogs *)self;
    PI_POLY_ENV(frogs, m, env);
    const float size = m->p[frogs_SIZE], rate = m->p[frogs_RATE], chorus = m->p[frogs_CHORUS];
    const int per = 1 + (int)(chorus * 2.f + 0.5f);
    const float croak_len = 0.12f + 0.35f * size, pulse_hz = 55.f - 35.f * size;
    const float sac_hz_mul = 1.6f - 0.9f * size;
    const float amp = PI_POLY_LEVEL(frogs, m) * 0.45f;
    const float dt = 1.f / m->sr;
    float loud = 0.f;
    int croaking = 0;
    for (int vi = 0; vi < PI_POLY_VOICES; vi++) {
        pi_voice *v = &m->poly.v[vi];
        if (pi_voice_idle(v)) {
            for (int k = 0; k < FROGS_PER; k++) m->show[2 + vi * FROGS_PER + k] = 0.f;
            continue;
        }
        const float base = pi_poly_note(&m->poly, vi, PI_POLY_GLIDE(frogs, m), frames) - 24.f * size;
        for (int k = 0; k < per; k++) {
            frog *fr = &m->f[vi][k];
            const float hz = pi_note_hz(base + (float)k * 0.7f - 0.35f);
            const float g = pi_svf_g(fminf(hz * 4.f * sac_hz_mul, 0.4f * m->sr), m->sr), kq = pi_svf_k(0.9f);
            const float d = fminf(0.45f, hz / m->sr);
            float throat = 0.f;
            for (int i = 0; i < frames; i++) {
                fr->timer -= dt; /* counted from the start of the last croak */
                if (fr->t < 0.f) {
                    if (fr->timer <= 0.f && v->gate) {
                        fr->t = 0.f;
                        fr->timer = (1.f / rate) * (1.f + chorus * (frog_rand(m) - 0.5f) * 1.2f);
                    }
                }
                float y = 0.f;
                if (fr->t >= 0.f) {
                    float u = fr->t / croak_len;
                    float shape = sinf((float)M_PI * fminf(1.f, u));
                    fr->pulse_ph += pulse_hz * (1.f + 0.3f * u) * dt;
                    float pulses = fr->pulse_ph - floorf(fr->pulse_ph);
                    float gate = pulses < 0.45f ? sinf((float)M_PI * pulses / 0.45f) : 0.f;
                    float x = pi_saw(fr->ph, d) * gate * shape;
                    fr->ph += d * (1.f - 0.08f * u); /* each croak sags a little */
                    fr->ph -= floorf(fr->ph);
                    float band;
                    pi_svf_run(&fr->sac, x, g, kq, &band, NULL);
                    y = pi_soft(band * 2.f) * 0.8f + x * 0.2f;
                    throat = fmaxf(throat, shape);
                    fr->t += dt;
                    if (u >= 1.f) fr->t = -1.f;
                }
                float e = pi_voice_adsr(v, &env) * v->vel;
                y *= e * amp / (float)per;
                float pan = k == 0 ? 0.f : (k == 1 ? -0.5f : 0.5f);
                io[2 * i] += y * (1.f - fmaxf(0.f, pan));
                io[2 * i + 1] += y * (1.f + fminf(0.f, pan));
                if (fabsf(y) > loud) loud = fabsf(y);
            }
            m->show[2 + vi * FROGS_PER + k] = throat;
            if (throat > 0.05f) croaking++;
        }
        for (int k = per; k < FROGS_PER; k++) m->show[2 + vi * FROGS_PER + k] = 0.f;
    }
    /* the night is heard while any frog is: it follows the loudest envelope down */
    float night = 0.f;
    for (int vi = 0; vi < PI_POLY_VOICES; vi++)
        if (!pi_voice_idle(&m->poly.v[vi])) night = 1.f;
    m->night_level += (night - m->night_level) * fminf(1.f, (float)frames / ((night > m->night_level ? 0.1f : 0.8f) * m->sr));
    const float swamp = m->p[frogs_SWAMP] * m->night_level;
    if (swamp > 1e-4f) { /* the night: a low hush and a far-off cricket */
        const float gl = pi_svf_g(400.f, m->sr), gh = pi_svf_g(4300.f, m->sr), kk = pi_svf_k(0.95f);
        for (int i = 0; i < frames; i++) {
            float lo = pi_svf_run(&m->night[0], pi_noise(&m->rng), gl, pi_svf_k(0.1f), NULL, NULL);
            float band;
            m->crickets += 3.1f / m->sr;
            if (m->crickets >= 1.f) m->crickets -= 1.f;
            float chirp = m->crickets < 0.18f && fmodf(m->crickets * 60.f, 1.f) < 0.5f ? 1.f : 0.f;
            pi_svf_run(&m->night[1], pi_noise(&m->rng) * chirp, gh, kk, &band, NULL);
            float y = swamp * (0.02f * lo + 0.03f * band);
            io[2 * i] += y;
            io[2 * i + 1] += y;
        }
    }
    m->show[0] = (float)croaking;
    m->show[1] = fminf(1.f, loud * 4.f);
}
static float frogs_readout(void *self, int what) {
    frogs *m = (frogs *)self;
    return what >= 0 && what < 2 + PI_POLY_VOICES * FROGS_PER ? m->show[what] : 0.f;
}
PI_POLY_INSTRUMENT_READOUT(frogs, "frogs", "Frogs")
