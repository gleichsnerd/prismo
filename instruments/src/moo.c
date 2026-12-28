/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* moo.c -- the moo instrument
 *
 * A bovine voice. Each note is a low, buzzy throat (a softened pulse
 * train) through three vocal formants that move from a closed "mmm"
 * (lips shut: dark and quiet) to an open "ooo", then relax towards "uh".
 * The pitch scoops up into the note and then sags for as long as it is
 * held: LOWING is how far (up to five semitones down). CUD is a slow,
 * uneven wobble of pitch and mouth. HERD adds up to three more cows,
 * detuned, a little late, and spread across the field. PASTURE is the
 * place: a few far-off reflections, from none (a barn wall in your face)
 * to an open field.
 *
 * readouts (for views): 0 how open the loudest cow's mouth is (0 shut, 1
 * "ooo", 2 "uh"), 1 how far it has sagged (0..1 of LOWING's reach), 2 how
 * loud it is (0..1), 3 CUD's wobble (-1..1), 4 how many keys are mooing.
 */
#include "instrument.h"
#include "dsp.h"
#include "poly.h"

#define MOO_HERD 4
#define MOO_ROOM 9600 /* frames of reflections, enough for 100 ms at 96 kHz */

enum { moo_LOWING, moo_CUD, moo_HERD_N, moo_PASTURE, moo_LEVEL, moo_A, moo_D, moo_S, moo_R, moo_GLIDE, moo_MODE,
       moo_COUNT };
static const pi_param_info moo_params[moo_COUNT] = {
    {"lowing", "LOWING", "", 0.f, 1.f, 0.5f, 0},
    {"cud", "CUD", "", 0.f, 1.f, 0.3f, 0},
    {"herd", "HERD", "", 1.f, 4.f, 1.f, PI_PARAM_STEPPED},
    {"pasture", "PASTURE", "", 0.f, 1.f, 0.3f, 0},
    PI_POLY_PARAMS(60.f, 900.f, 0.8f, 350.f),
};

/* formants (Hz) and their strengths: closed lips, "ooo", "uh" */
static const float MOO_F[3][3] = {{250.f, 700.f, 2300.f}, {320.f, 800.f, 2400.f}, {550.f, 1000.f, 2500.f}};
static const float MOO_A[3][3] = {{1.f, 0.08f, 0.02f}, {1.f, 0.45f, 0.08f}, {1.f, 0.6f, 0.15f}};

typedef struct {
    const pi_ctx *ctx;
    float sr, p[moo_COUNT];
    pi_poly poly;
    float ph[PI_POLY_VOICES][MOO_HERD];
    float age[PI_POLY_VOICES];     /* seconds since the note began */
    float wob[PI_POLY_VOICES][2];  /* CUD's two slow phases */
    pi_svf form[PI_POLY_VOICES][3];
    float buzz[PI_POLY_VOICES];    /* the throat's low-pass */
    float room[2][MOO_ROOM];
    int w;
    uint32_t rng;
    float show[5]; /* the readouts, written at the end of each process */
} moo;

static void moo_init(moo *m) {
    memset(m->ph, 0, sizeof(m->ph));
    memset(m->age, 0, sizeof(m->age));
    memset(m->wob, 0, sizeof(m->wob));
    memset(m->form, 0, sizeof(m->form));
    memset(m->buzz, 0, sizeof(m->buzz));
    memset(m->room, 0, sizeof(m->room));
    m->w = 0;
    m->rng = 0xC0Bu;
    memset(m->show, 0, sizeof(m->show));
}
static void moo_start(moo *m, int i, int fresh) {
    m->age[i] = 0.f; /* every note is a new moo, even legato */
    if (fresh) {
        for (int h = 0; h < MOO_HERD; h++) m->ph[i][h] = 0.17f * (float)h;
        memset(m->form[i], 0, sizeof(m->form[i]));
        m->buzz[i] = 0.f;
        m->wob[i][0] = 0.13f * (float)i;
        m->wob[i][1] = 0.31f * (float)i;
    }
}

/* how open the mouth is (0 shut, 1 "ooo", 2 "uh") this far into a moo */
static inline float moo_mouth(float t) {
    if (t < 0.12f) return 0.f;
    if (t < 0.45f) return (t - 0.12f) / 0.33f;
    return 1.f + fminf(1.f, (t - 0.45f) / 1.2f) * 0.7f;
}

static void moo_process(void *self, float *io, int frames) {
    moo *m = (moo *)self;
    PI_POLY_ENV(moo, m, env);
    const float lowing = m->p[moo_LOWING], cud = m->p[moo_CUD];
    const int herd = (int)(m->p[moo_HERD_N] + 0.5f);
    const float amp = PI_POLY_LEVEL(moo, m) * 0.5f / sqrtf((float)herd);
    const float spread[MOO_HERD] = {0.f, -0.55f, 0.6f, -0.2f};
    const float detune[MOO_HERD] = {0.f, -0.23f, 0.17f, -0.09f};   /* semitones */
    const float late[MOO_HERD] = {0.f, 0.06f, 0.11f, 0.17f};       /* seconds */
    const float buzz_c = 1.f - expf(-2.f * (float)M_PI * 900.f / m->sr);
    float out[2][64];
    float loud = 0.f, mouth = 0.f, sag = 0.f, wobble = 0.f;
    int sounding = 0;
    for (int done = 0; done < frames; done += 64) {
        const int n = frames - done < 64 ? frames - done : 64;
        memset(out, 0, sizeof(out));
        for (int vi = 0; vi < PI_POLY_VOICES; vi++) {
            pi_voice *v = &m->poly.v[vi];
            if (pi_voice_idle(v)) continue;
            const float t = m->age[vi];
            m->wob[vi][0] += (float)n * 0.9f / m->sr;
            m->wob[vi][1] += (float)n * 2.3f / m->sr;
            m->wob[vi][0] -= floorf(m->wob[vi][0]);
            m->wob[vi][1] -= floorf(m->wob[vi][1]);
            const float wob = cud * (0.7f * sinf(2.f * (float)M_PI * m->wob[vi][0]) +
                                     0.3f * sinf(2.f * (float)M_PI * m->wob[vi][1]));
            /* scoop up into the note, then sag while it is held */
            float bend = -2.5f * expf(-t / 0.07f) - 5.f * lowing * (1.f - expf(-t / 1.4f)) + 0.35f * wob;
            const float base = pi_poly_note(&m->poly, vi, PI_POLY_GLIDE(moo, m), n) + bend;
            /* the mouth, and from it the three formants */
            float mo = fminf(2.f, fmaxf(0.f, moo_mouth(t) + 0.15f * wob));
            int a = mo < 1.f ? 0 : 1;
            float f = mo - (float)a;
            float g[3], k = pi_svf_k(0.82f), gain[3];
            for (int j = 0; j < 3; j++) {
                float hz = MOO_F[a][j] + (MOO_F[a + 1][j] - MOO_F[a][j]) * f;
                g[j] = pi_svf_g(fminf(hz, 0.45f * m->sr), m->sr);
                gain[j] = MOO_A[a][j] + (MOO_A[a + 1][j] - MOO_A[a][j]) * f;
            }
            const float shut = 0.35f + 0.65f * fminf(1.f, mo); /* "mmm" is quieter */
            sounding++;
            if (v->env * v->vel >= loud) { /* the views show the loudest cow */
                loud = v->env * v->vel;
                mouth = mo;
                sag = 1.f - expf(-t / 1.4f);
                wobble = wob;
            }
            for (int i = 0; i < n; i++) {
                float e = pi_voice_adsr(v, &env) * v->vel;
                float l = 0.f, r = 0.f;
                for (int h = 0; h < herd; h++) {
                    if (t + (float)i / m->sr < late[h]) continue; /* this cow has not started yet */
                    float d = fminf(0.45f, pi_note_hz(base + detune[h] - (float)h * 0.4f * lowing * (t > 0.5f))
                                               / m->sr);
                    float s = pi_saw(m->ph[vi][h], d);
                    m->ph[vi][h] += d;
                    m->ph[vi][h] -= floorf(m->ph[vi][h]);
                    float pan = spread[h];
                    l += s * (1.f - fmaxf(0.f, pan));
                    r += s * (1.f + fminf(0.f, pan));
                }
                float x = 0.5f * (l + r);
                m->buzz[vi] += (x - m->buzz[vi]) * buzz_c + TINY; /* a throat, not a saw */
                x = m->buzz[vi] + 0.03f * pi_noise(&m->rng) * fminf(1.f, mo);
                float y = 0.f;
                for (int j = 0; j < 3; j++) {
                    float band;
                    pi_svf_run(&m->form[vi][j], x, g[j], k, &band, NULL);
                    y += band * gain[j];
                }
                y = pi_soft(y * 1.6f) * shut * e * amp;
                float side = (l - r) / (fabsf(l) + fabsf(r) + 1.f) * 0.5f; /* where the herd stands */
                out[0][i] += y * (1.f + side);
                out[1][i] += y * (1.f - side);
            }
            m->age[vi] += (float)n / m->sr;
        }
        /* PASTURE: far-off reflections, a little duller each time */
        const float past = m->p[moo_PASTURE];
        static const float taps[4] = {0.023f, 0.041f, 0.067f, 0.089f};
        for (int i = 0; i < n; i++) {
            float l = out[0][i], r = out[1][i];
            float el = 0.f, er = 0.f;
            if (past > 0.f) {
                for (int q = 0; q < 4; q++) {
                    int back = (int)(taps[q] * m->sr);
                    if (back >= MOO_ROOM) back = MOO_ROOM - 1;
                    int at = m->w - back;
                    if (at < 0) at += MOO_ROOM;
                    float gq = past * 0.55f / (float)(q + 1);
                    el += m->room[q & 1][at] * gq;
                    er += m->room[(q + 1) & 1][at] * gq;
                }
            }
            m->room[0][m->w] = l + 0.35f * el;
            m->room[1][m->w] = r + 0.35f * er;
            if (++m->w >= MOO_ROOM) m->w = 0;
            io[2 * (done + i)] += l + el;
            io[2 * (done + i) + 1] += r + er;
        }
    }
    m->show[0] = mouth;
    m->show[1] = sag * m->p[moo_LOWING];
    m->show[2] = fminf(1.f, loud);
    m->show[3] = wobble;
    m->show[4] = (float)sounding;
}

static float moo_readout(void *self, int what) {
    moo *m = (moo *)self;
    return what >= 0 && what < 5 ? m->show[what] : 0.f;
}
PI_POLY_INSTRUMENT_READOUT(moo, "moo", "Moo")
