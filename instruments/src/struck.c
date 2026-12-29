/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* struck.c -- the struck instrument
 *
 * Things you hit: eight tuned resonances per note, rung by a mallet.
 * MATERIAL goes from wood (a marimba's tuned bar: short, overtones at 4 and
 * 10 times) through metal (a bell's clustered, inharmonic overtones, long)
 * to glass (bright, pure and very long). HARDNESS is the mallet: soft ones
 * only wake the low modes, hard ones add a click and the top. SIZE scales
 * how long it rings. POSITION is where it is struck: the middle silences
 * the modes that have a node there, the edge rings them all.
 *
 * Metal and glass are cast, never perfect: each note's overtones sit a
 * little off the ideal, the same way every time it is struck (it is the same
 * bell), and each overtone is really two close ones, so it beats: the slow
 * warble of a bell left ringing. No two strokes land on quite the same spot.
 *
 * readouts: 0 the loudest note ringing (-1 none), 1 its level.
 */
#include "instrument.h"
#include "dsp.h"
#include "poly.h"

#define MODES 8
enum { struck_MATERIAL, struck_HARDNESS, struck_SIZE, struck_POSITION, struck_LEVEL, struck_A, struck_D,
       struck_S, struck_R, struck_GLIDE, struck_MODE, struck_COUNT };
static const pi_param_info struck_params[struck_COUNT] = {
    {"material", "MATERIAL", "", 0.f, 1.f, 0.f, 0},
    {"hardness", "HARDNESS", "", 0.f, 1.f, 0.5f, 0},
    {"size", "SIZE", "", 0.f, 1.f, 0.5f, 0},
    {"position", "POSITION", "", 0.f, 1.f, 0.3f, 0},
    PI_POLY_PARAMS(0.5f, 6000.f, 1.f, 3000.f),
};
/* ratios and decay (seconds at SIZE 0.5) per mode, for wood, metal and glass */
static const float ST_RATIO[3][MODES] = {{1.f, 3.99f, 10.65f, 20.3f, 31.f, 42.5f, 55.f, 69.f},
                                         {1.f, 2.76f, 5.40f, 8.93f, 13.34f, 18.64f, 24.8f, 31.9f},
                                         {1.f, 2.32f, 4.25f, 6.63f, 9.38f, 12.5f, 16.0f, 19.8f}};
static const float ST_DECAY[3][MODES] = {{0.45f, 0.18f, 0.07f, 0.04f, 0.03f, 0.02f, 0.015f, 0.01f},
                                         {4.5f, 3.2f, 2.4f, 1.7f, 1.2f, 0.9f, 0.6f, 0.4f},
                                         {6.f, 5.f, 4.f, 3.2f, 2.5f, 2.f, 1.5f, 1.1f}};
typedef struct {
    const pi_ctx *ctx;
    float sr, p[struck_COUNT];
    pi_poly poly;
    float y1[PI_POLY_VOICES][MODES], y2[PI_POLY_VOICES][MODES];
    float w[PI_POLY_VOICES][MODES], r[PI_POLY_VOICES][MODES]; /* each one's turn and fall per sample, as last played */
    float hit[PI_POLY_VOICES];   /* the mallet's push, decaying */
    float click[PI_POLY_VOICES];
    float spot[PI_POLY_VOICES];                     /* this stroke's landing, about POSITION */
    float wc[PI_POLY_VOICES][MODES], ws[PI_POLY_VOICES][MODES]; /* each overtone's beating, as a turning phasor */
    uint32_t rng;
    float show[2];
} struck;
static void struck_init(struck *m) {
    memset(m->y1, 0, sizeof(m->y1));
    memset(m->y2, 0, sizeof(m->y2));
    memset(m->w, 0, sizeof(m->w));
    memset(m->hit, 0, sizeof(m->hit));
    memset(m->click, 0, sizeof(m->click));
    memset(m->spot, 0, sizeof(m->spot));
    for (int i = 0; i < PI_POLY_VOICES; i++)
        for (int k = 0; k < MODES; k++) {
            m->wc[i][k] = 1.f;
            m->ws[i][k] = 0.f;
        }
    m->rng = 0x57u;
    m->show[0] = -1.f;
    m->show[1] = 0.f;
}
static void struck_start(struck *m, int i, int fresh) {
    (void)fresh;
    float v = m->poly.v[i].vel * (1.f + 0.06f * pi_noise(&m->rng)); /* no two strokes alike */
    m->hit[i] = v;
    m->click[i] = v;
    m->spot[i] = 0.04f * pi_noise(&m->rng);
    for (int k = 0; k < MODES; k++) { /* the beating starts wherever it starts */
        float ph = (float)M_PI * pi_noise(&m->rng);
        m->wc[i][k] = cosf(ph);
        m->ws[i][k] = sinf(ph);
    }
}
/* a resonance ringing on at another pitch, as loud as it was: its last two samples, moved to where the new
 * pitch would have had them (left alone, a bend down would grow louder by as much as it's lower) */
static void st_retune(float y1, float *y2, float w0, float r0, float w, float r) {
    const float turn = (r0 * *y2 - y1 * cosf(w0)) / sinf(w0);
    *y2 = (y1 * cosf(w) + turn * sinf(w)) / r;
}
/* a fixed number in -1..1 for each note and overtone: the casting */
static inline float st_cast(int note, int k) {
    uint32_t h = (uint32_t)note * 2654435761u ^ (uint32_t)(k + 1) * 40503u;
    h ^= h >> 15;
    h *= 2246822519u;
    h ^= h >> 13;
    return (float)(h & 0xFFFF) / 32767.5f - 1.f;
}
static void struck_process(void *self, float *io, int frames) {
    struck *m = (struck *)self;
    PI_POLY_ENV(struck, m, env);
    const float mat = m->p[struck_MATERIAL] * 2.f, hard = m->p[struck_HARDNESS];
    const float size = powf(4.f, m->p[struck_SIZE] * 2.f - 1.f), pos = 0.02f + 0.48f * m->p[struck_POSITION];
    const int a = mat < 1.f ? 0 : 1;
    const float f = mat - (float)a;
    const float amp = PI_POLY_LEVEL(struck, m) * 6.f;
    const float hit_fall = expf(-1.f / ((0.0015f + 0.006f * (1.f - hard)) * m->sr));
    float loud = 0.f;
    int loud_note = -1;
    for (int vi = 0; vi < PI_POLY_VOICES; vi++) {
        pi_voice *v = &m->poly.v[vi];
        if (pi_voice_idle(v)) continue;
        const float hz = fmaxf(8.f, pi_note_hz(pi_poly_note(&m->poly, vi, PI_POLY_GLIDE(struck, m), frames)));
        float b1[MODES], b2[MODES], g[MODES], rc[MODES], rs[MODES], depth[MODES];
        const float cast = mat < 0.5f ? 0.f : fminf(1.f, (mat - 0.5f) * 2.f); /* wood is cut, not cast */
        const float spot = clampf(pos + m->spot[vi], 0.02f, 0.5f);
        int live = 0;
        for (int k = 0; k < MODES; k++) {
            float ratio = ST_RATIO[a][k] + (ST_RATIO[a + 1][k] - ST_RATIO[a][k]) * f;
            if (k > 0) ratio *= 1.f + 0.006f * cast * st_cast(v->note, k);
            /* the doublet: two close overtones, heard as one beating 0.3-2.5 times a second */
            float beat = (0.3f + 1.1f * (0.5f + 0.5f * st_cast(v->note + 64, k))) * (1.f + 0.15f * (float)k);
            float bw = 2.f * (float)M_PI * beat / m->sr;
            rc[k] = cosf(bw);
            rs[k] = sinf(bw);
            depth[k] = cast * (k == 0 ? 0.12f : 0.35f);
            float dec = (ST_DECAY[a][k] + (ST_DECAY[a + 1][k] - ST_DECAY[a][k]) * f) * size;
            float w = 2.f * (float)M_PI * hz * ratio / m->sr;
            if (w >= (float)M_PI * 0.95f) {
                b1[k] = b2[k] = g[k] = 0.f;
                continue;
            }
            float r = expf(-1.f / (dec * m->sr));
            if (m->w[vi][k] > 0.f && m->w[vi][k] != w) st_retune(m->y1[vi][k], &m->y2[vi][k], m->w[vi][k], m->r[vi][k], w, r);
            m->w[vi][k] = w, m->r[vi][k] = r;
            b1[k] = 2.f * r * cosf(w);
            b2[k] = -r * r;
            /* where it is struck, and how hard the mallet (soft: the top stays quiet) */
            g[k] = fabsf(sinf((float)M_PI * (float)(k + 1) * spot)) * powf(0.25f + 0.75f * hard, (float)k * 0.7f)
                   * (1.f - r) * 4.f;
            live = k + 1;
        }
        for (int i = 0; i < frames; i++) {
            float push = m->hit[vi];
            m->hit[vi] = pi_fade(m->hit[vi], hit_fall);
            float y = 0.f;
            for (int k = 0; k < live; k++) {
                float o = b1[k] * m->y1[vi][k] + b2[k] * m->y2[vi][k] + g[k] * push;
                m->y2[vi][k] = m->y1[vi][k];
                m->y1[vi][k] = o + TINY;
                /* turn the beat's phasor one sample */
                float c0 = m->wc[vi][k], s0 = m->ws[vi][k];
                m->wc[vi][k] = c0 * rc[k] - s0 * rs[k];
                m->ws[vi][k] = c0 * rs[k] + s0 * rc[k];
                y += o * (1.f + depth[k] * c0);
            }
            if ((i & 255) == 0) /* keep the phasors on the circle */
                for (int k = 0; k < live; k++) {
                    float n = 1.5f - 0.5f * (m->wc[vi][k] * m->wc[vi][k] + m->ws[vi][k] * m->ws[vi][k]);
                    m->wc[vi][k] *= n;
                    m->ws[vi][k] *= n;
                }
            float c = m->click[vi] * hard * pi_noise(&m->rng) * 0.3f;
            m->click[vi] = pi_fade(m->click[vi], 0.96f);
            float e = pi_voice_adsr(v, &env);
            float out = (y + c) * e * amp;
            io[2 * i] += out;
            io[2 * i + 1] += out;
            float al = fabsf(out);
            if (al > loud) {
                loud = al;
                loud_note = v->note;
            }
        }
        if (fabsf(m->y1[vi][0]) < 1e-6f && m->hit[vi] < 1e-6f && !v->gate) v->stage = PI_ENV_IDLE;
    }
    m->show[0] = (float)loud_note;
    m->show[1] = fminf(1.f, loud * 4.f);
}
static float struck_readout(void *self, int what) {
    struck *m = (struck *)self;
    return what >= 0 && what < 2 ? m->show[what] : 0.f;
}
PI_POLY_INSTRUMENT_READOUT(struck, "struck", "Struck")
