/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* organ.c -- the organ instrument
 *
 * A tonewheel-style organ: nine drawbars, each a sine at one footage of the
 * note (16', 5 1/3', 8', 4', 2 2/3', 2', 1 3/5', 1 1/3', 1'), pulled out from
 * 0 to 8. PERCUSSION adds a quick decaying second or third harmonic on the
 * first key of a phrase. CLICK is the key contacts' tick. ROTARY spins the
 * sound in a rotating speaker, SLOW or FAST (it speeds up and slows down,
 * as the motors do); DRIVE pushes it into a warm overdrive.
 *
 * readouts: 0 the horn's angle (0..1), 1 the loudest voice's level.
 */
#include "instrument.h"
#include "dsp.h"
#include "poly.h"

#define ROT_LEN 2048
enum { organ_B1, organ_B2, organ_B3, organ_B4, organ_B5, organ_B6, organ_B7, organ_B8, organ_B9, organ_PERC,
       organ_CLICK, organ_ROTARY, organ_DRIVE, organ_LEVEL, organ_A, organ_D, organ_S, organ_R, organ_GLIDE,
       organ_MODE, organ_COUNT };
static const pi_param_info organ_params[organ_COUNT] = {
    {"bar1", "16'", "", 0.f, 8.f, 8.f, PI_PARAM_STEPPED},
    {"bar2", "5 1/3'", "", 0.f, 8.f, 8.f, PI_PARAM_STEPPED},
    {"bar3", "8'", "", 0.f, 8.f, 8.f, PI_PARAM_STEPPED},
    {"bar4", "4'", "", 0.f, 8.f, 0.f, PI_PARAM_STEPPED},
    {"bar5", "2 2/3'", "", 0.f, 8.f, 0.f, PI_PARAM_STEPPED},
    {"bar6", "2'", "", 0.f, 8.f, 0.f, PI_PARAM_STEPPED},
    {"bar7", "1 3/5'", "", 0.f, 8.f, 0.f, PI_PARAM_STEPPED},
    {"bar8", "1 1/3'", "", 0.f, 8.f, 0.f, PI_PARAM_STEPPED},
    {"bar9", "1'", "", 0.f, 8.f, 0.f, PI_PARAM_STEPPED},
    {"percussion", "PERCUSSION", "OFF|2ND|3RD", 0.f, 2.f, 0.f, PI_PARAM_STEPPED},
    {"click", "CLICK", "", 0.f, 1.f, 0.3f, 0},
    {"rotary", "ROTARY", "OFF|SLOW|FAST", 0.f, 2.f, 1.f, PI_PARAM_STEPPED},
    {"drive", "DRIVE", "", 0.f, 1.f, 0.2f, 0},
    PI_POLY_PARAMS(3.f, 50.f, 1.f, 25.f),
};
static const float ORGAN_RATIO[9] = {0.5f, 1.5f, 1.f, 2.f, 3.f, 4.f, 5.f, 6.f, 8.f};
typedef struct {
    const pi_ctx *ctx;
    float sr, p[organ_COUNT];
    pi_poly poly;
    float ph[PI_POLY_VOICES][9];
    float perc[PI_POLY_VOICES], click[PI_POLY_VOICES];
    float horn, drum, speed;   /* rotor angles (turns) and the current spin (0 slow .. 1 fast) */
    float dl[ROT_LEN];
    int w;
    uint32_t rng;
    float show[2];
} organ;
static void organ_init(organ *m) {
    memset(m->ph, 0, sizeof(m->ph));
    memset(m->perc, 0, sizeof(m->perc));
    memset(m->click, 0, sizeof(m->click));
    memset(m->dl, 0, sizeof(m->dl));
    m->horn = m->drum = 0.f;
    m->speed = 0.f;
    m->w = 0;
    m->rng = 0x0F6u;
    m->show[0] = m->show[1] = 0.f;
}
static void organ_start(organ *m, int i, int fresh) {
    int others = 0;
    for (int k = 0; k < PI_POLY_VOICES; k++)
        if (k != i && m->poly.v[k].gate) others = 1;
    m->perc[i] = others ? 0.f : 1.f; /* single-trigger percussion: only a fresh phrase */
    m->click[i] = 1.f;
    if (fresh)
        for (int b = 0; b < 9; b++) m->ph[i][b] = 0.f;
}
static void organ_process(void *self, float *io, int frames) {
    organ *m = (organ *)self;
    PI_POLY_ENV(organ, m, env);
    float bar[9], total = 0.f;
    for (int b = 0; b < 9; b++) {
        bar[b] = m->p[organ_B1 + b] / 8.f;
        total += bar[b];
    }
    const float norm = PI_POLY_LEVEL(organ, m) * 0.5f / fmaxf(1.f, sqrtf(total * 2.f));
    const int perc = (int)(m->p[organ_PERC] + 0.5f);
    const float pfall = expf(-1.f / (0.25f * m->sr)), cfall = expf(-1.f / (0.002f * m->sr));
    const float clk = m->p[organ_CLICK] * 0.15f;
    float mono[64];
    float loud = 0.f;
    for (int done = 0; done < frames; done += 64) {
        const int n = frames - done < 64 ? frames - done : 64;
        memset(mono, 0, sizeof(mono));
        for (int vi = 0; vi < PI_POLY_VOICES; vi++) {
            pi_voice *v = &m->poly.v[vi];
            if (pi_voice_idle(v)) continue;
            float hz = pi_note_hz(pi_poly_note(&m->poly, vi, PI_POLY_GLIDE(organ, m), n));
            float d[9];
            for (int b = 0; b < 9; b++) d[b] = fminf(0.49f, hz * ORGAN_RATIO[b] / m->sr);
            for (int i = 0; i < n; i++) {
                float x = 0.f;
                for (int b = 0; b < 9; b++) {
                    if (bar[b] > 0.f && d[b] < 0.48f) x += bar[b] * sinf(2.f * (float)M_PI * m->ph[vi][b]);
                    m->ph[vi][b] += d[b];
                    m->ph[vi][b] -= floorf(m->ph[vi][b]);
                }
                if (perc) {
                    int pb = perc == 1 ? 3 : 4; /* the 4' (second) or 2 2/3' (third) wheel */
                    x += 1.5f * m->perc[vi] * sinf(2.f * (float)M_PI * m->ph[vi][pb]);
                    m->perc[vi] = pi_fade(m->perc[vi], pfall);
                }
                x += clk * m->click[vi] * pi_noise(&m->rng);
                m->click[vi] = pi_fade(m->click[vi], cfall);
                float e = pi_voice_adsr(v, &env) * v->vel;
                mono[i] += x * e * norm;
                if (e > loud) loud = e;
            }
        }
        /* drive, then the rotating speaker */
        const float dr = m->p[organ_DRIVE];
        const int rot = (int)(m->p[organ_ROTARY] + 0.5f);
        const float target = rot == 2 ? 1.f : 0.f;
        m->speed += (target - m->speed) * (1.f - expf(-(float)n / ((target > m->speed ? 0.8f : 1.5f) * m->sr)));
        const float horn_hz = 0.8f + 6.0f * m->speed, drum_hz = 0.7f + 5.0f * m->speed;
        for (int i = 0; i < n; i++) {
            float x = mono[i];
            if (dr > 0.f) x = pi_soft(x * (1.f + 6.f * dr)) / (1.f + 2.f * dr);
            float l = x, r = x;
            if (rot) {
                m->dl[m->w] = x;
                float hs = sinf(2.f * (float)M_PI * m->horn), ds = sinf(2.f * (float)M_PI * m->drum);
                float dd = (2.f + 1.2f * hs) * 0.001f * m->sr; /* the horn's doppler */
                float rp = (float)m->w - dd;
                if (rp < 0.f) rp += ROT_LEN;
                int i0 = (int)rp;
                float fr = rp - (float)i0, hornx = m->dl[i0 % ROT_LEN] * (1.f - fr) + m->dl[(i0 + 1) % ROT_LEN] * fr;
                float drumx = x * (0.75f + 0.25f * ds);
                l = 0.55f * hornx * (1.f + 0.6f * hs) + 0.45f * drumx * (1.f - 0.3f * ds);
                r = 0.55f * hornx * (1.f - 0.6f * hs) + 0.45f * drumx * (1.f + 0.3f * ds);
                m->w = (m->w + 1) % ROT_LEN;
                m->horn += horn_hz / m->sr;
                m->drum += drum_hz / m->sr;
                if (m->horn >= 1.f) m->horn -= 1.f;
                if (m->drum >= 1.f) m->drum -= 1.f;
            }
            io[2 * (done + i)] += l;
            io[2 * (done + i) + 1] += r;
        }
    }
    m->show[0] = m->horn;
    m->show[1] = loud;
}
static float organ_readout(void *self, int what) {
    organ *m = (organ *)self;
    return what >= 0 && what < 2 ? m->show[what] : 0.f;
}
PI_POLY_INSTRUMENT_READOUT(organ, "organ", "Organ")
