/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* positive.c -- a positive organ
 *
 * The chamber organ of a chapel or a manor hall, small enough to carry:
 * flue pipes blown by bellows. STOPS picks the rank: FLUTE, a stopped wooden
 * pipe that is soft and hollow with odd harmonics; PRINCIPAL, open metal
 * pipes and the organ's own voice; REGAL, a buzzing little reed; PLENUM,
 * the principal with its octave, fifteenth and a mixture over it.
 *
 * What makes pipes sound like pipes: CHIFF is the breathy spit as a flue
 * pipe speaks, its upper harmonics arriving before the fundamental settles.
 * WIND is the bellows: a hiss in the pipes, and the pitch and level
 * sagging a little when many notes take the wind at once. TREMULANT shakes
 * the wind supply. Every pipe is tuned a hair from its neighbours, as no
 * two are cut the same.
 *
 * ACTION is the mechanism between the keys and the pipes: each key knocks on
 * its bed going down and ticks coming back up, and as it opens its pallet
 * the wind chest gives a small thump before the pipe speaks.
 *
 * readouts: 0 how much wind is being drawn (0..1), 1 the level.
 */
#include "instrument.h"
#include "dsp.h"
#include "poly.h"

#define PO_PARTIALS 12
enum { positive_STOPS, positive_CHIFF, positive_WIND, positive_TREM, positive_ACTION, positive_LEVEL, positive_A, positive_D,
       positive_S, positive_R, positive_GLIDE, positive_MODE, positive_COUNT };
static const pi_param_info positive_params[positive_COUNT] = {
    {"stops", "STOPS", "FLUTE|PRINCIPAL|REGAL|PLENUM", 0.f, 3.f, 1.f, PI_PARAM_STEPPED},
    {"chiff", "CHIFF", "", 0.f, 1.f, 0.45f, 0},
    {"wind", "WIND", "", 0.f, 1.f, 0.35f, 0},
    {"tremulant", "TREMULANT", "", 0.f, 1.f, 0.f, 0},
    {"action", "ACTION", "", 0.f, 1.f, 0.35f, 0},
    PI_POLY_PARAMS(18.f, 100.f, 1.f, 140.f),
};
/* each rank's harmonics, fundamental first */
static const float PO_SPECTRUM[4][PO_PARTIALS] = {
    {1.f, 0.03f, 0.28f, 0.01f, 0.09f, 0.005f, 0.035f, 0.f, 0.015f, 0.f, 0.006f, 0.f},             /* flute */
    {1.f, 0.48f, 0.32f, 0.2f, 0.13f, 0.09f, 0.065f, 0.045f, 0.03f, 0.022f, 0.015f, 0.01f},        /* principal */
    {0.7f, 0.75f, 0.85f, 0.6f, 0.7f, 0.5f, 0.55f, 0.42f, 0.4f, 0.32f, 0.3f, 0.22f},               /* regal */
    {1.f, 0.85f, 0.55f, 0.7f, 0.25f, 0.45f, 0.1f, 0.38f, 0.12f, 0.15f, 0.05f, 0.18f},             /* plenum */
};
typedef struct {
    float c[PO_PARTIALS], s[PO_PARTIALS];   /* each harmonic as a rotating phasor */
    float rc[PO_PARTIALS], rs[PO_PARTIALS]; /* and its step per sample */
    float amp[PO_PARTIALS];                 /* how far each has spoken, 0..1 */
    float detune;                           /* this pipe's own tuning, in semitones */
    float chiff;
    pi_svf chiff_f;
} po_voice;
typedef struct {
    const pi_ctx *ctx;
    float sr, p[positive_COUNT];
    pi_poly poly;
    po_voice v[PI_POLY_VOICES];
    float trem_ph, sag, hiss_lp, gust;
    float knock, tick, thump;  /* the keys and the chest, decaying */
    pi_svf knock_f, tick_f, thump_f;
    int gate_was[PI_POLY_VOICES];
    uint32_t rng;
    float show[2];
} positive;
static void positive_init(positive *m) {
    memset(m->v, 0, sizeof(m->v));
    m->trem_ph = m->sag = m->hiss_lp = m->gust = 0.f;
    m->knock = m->tick = m->thump = 0.f;
    memset(&m->knock_f, 0, sizeof(m->knock_f));
    memset(&m->tick_f, 0, sizeof(m->tick_f));
    memset(&m->thump_f, 0, sizeof(m->thump_f));
    memset(m->gate_was, 0, sizeof(m->gate_was));
    m->rng = 0x9051u;
    m->show[0] = m->show[1] = 0.f;
}
static void positive_start(positive *m, int i, int fresh) {
    po_voice *v = &m->v[i];
    if (fresh) {
        memset(v, 0, sizeof(*v));
        for (int k = 0; k < PO_PARTIALS; k++) {
            float a = 6.2831853f * (0.5f + 0.5f * pi_noise(&m->rng));
            v->c[k] = cosf(a);
            v->s[k] = sinf(a);
        }
    }
    /* every pipe its own tuning: a hash of the key, so the same pipe always sounds the same */
    uint32_t h = 0x9E3779B9u * (uint32_t)(m->poly.v[i].note + 7);
    v->detune = 0.04f * pi_noise(&h);
    v->chiff = 1.f;
    float hard = 0.5f + 0.5f * m->poly.v[i].vel;
    m->knock = fmaxf(m->knock, hard * (0.85f + 0.3f * (0.5f + 0.5f * pi_noise(&m->rng))));
    m->thump = fmaxf(m->thump, hard);
    m->gate_was[i] = 1;
}
static void positive_process(void *self, float *io, int frames) {
    positive *m = (positive *)self;
    PI_POLY_ENV(positive, m, env);
    const int stop = (int)(m->p[positive_STOPS] + 0.5f);
    const float *spec = PO_SPECTRUM[stop < 0 ? 0 : stop > 3 ? 3 : stop];
    const float chiff = m->p[positive_CHIFF], wind = m->p[positive_WIND], trem = m->p[positive_TREM];
    const float amp = PI_POLY_LEVEL(positive, m) * 0.22f;
    const float chiff_k = expf(-1.f / (0.035f * m->sr));
    /* how each harmonic speaks: the upper ones first (the chiff), the fundamental last */
    float speak[PO_PARTIALS];
    for (int k = 0; k < PO_PARTIALS; k++) {
        float ms = (stop == 2 ? 12.f : 30.f + 70.f * chiff) / (1.f + 0.9f * (float)k);
        speak[k] = 1.f - expf(-1.f / (ms * 0.001f * m->sr));
    }
    int held = 0;
    for (int vi = 0; vi < PI_POLY_VOICES; vi++) held += !pi_voice_idle(&m->poly.v[vi]);
    /* the bellows sag a little under many notes */
    const float sag_k = 1.f - expf(-1.f / (0.12f * m->sr));
    const float hiss_k = 1.f - expf(-2.f * (float)M_PI * 3000.f / m->sr);
    float loud = 0.f;
    /* a key let go ticks as it comes back up */
    for (int vi = 0; vi < PI_POLY_VOICES; vi++) {
        int g = !pi_voice_idle(&m->poly.v[vi]) && m->poly.v[vi].gate;
        if (m->gate_was[vi] && !g) m->tick = fmaxf(m->tick, 0.7f);
        m->gate_was[vi] = g;
    }
    const float action = m->p[positive_ACTION];
    const float knock_g = pi_svf_g(1300.f, m->sr), tick_g = pi_svf_g(2600.f, m->sr), thump_g = pi_svf_g(95.f, m->sr);
    const float kk = pi_svf_k(0.75f), tk = pi_svf_k(0.8f), hk = pi_svf_k(0.6f);
    const float knock_fall = expf(-1.f / (0.008f * m->sr)), tick_fall = expf(-1.f / (0.004f * m->sr));
    const float thump_fall = expf(-1.f / (0.03f * m->sr));
    for (int i = 0; i < frames; i++) {
        m->sag += ((float)held * 0.012f * wind - m->sag) * sag_k;
        m->trem_ph += 5.6f / m->sr;
        m->trem_ph -= floorf(m->trem_ph);
        float tr = trem * sinf(2.f * (float)M_PI * m->trem_ph);
        m->hiss_lp += (pi_noise(&m->rng) - m->hiss_lp) * hiss_k;
        m->gust += ((0.5f + 0.5f * pi_noise(&m->rng)) - m->gust) * (2.f / m->sr); /* the bellows never quite steady */
        float pressure = 1.f - m->sag + 0.2f * tr - 0.12f * wind * m->gust;
        float out = 0.f;
        for (int vi = 0; vi < PI_POLY_VOICES; vi++) {
            pi_voice *pv = &m->poly.v[vi];
            if (pi_voice_idle(pv)) continue;
            po_voice *v = &m->v[vi];
            float e = pi_voice_adsr(pv, &env);
            if ((i & 31) == 0) { /* retune: glide, bend, sag and tremulant; and keep the phasors round */
                float note = pi_poly_note(&m->poly, vi, PI_POLY_GLIDE(positive, m), 32) + v->detune
                             - 0.25f * m->sag + 0.03f * tr - 0.08f * wind * m->gust;
                float w = 2.f * (float)M_PI * pi_note_hz(note) / m->sr;
                for (int k = 0; k < PO_PARTIALS; k++) {
                    float wk = w * (float)(k + 1);
                    if (wk > 0.95f * (float)M_PI) {
                        v->rc[k] = 1.f;
                        v->rs[k] = 0.f;
                        v->amp[k] = 0.f;
                    } else {
                        v->rc[k] = cosf(wk);
                        v->rs[k] = sinf(wk);
                    }
                    float n = 1.f / sqrtf(v->c[k] * v->c[k] + v->s[k] * v->s[k] + 1e-20f);
                    v->c[k] *= n;
                    v->s[k] *= n;
                }
            }
            float y = 0.f;
            for (int k = 0; k < PO_PARTIALS; k++) {
                float c0 = v->c[k], s0 = v->s[k];
                v->c[k] = c0 * v->rc[k] - s0 * v->rs[k];
                v->s[k] = c0 * v->rs[k] + s0 * v->rc[k];
                if (spec[k] <= 0.f || v->rs[k] == 0.f) continue;
                v->amp[k] += (pressure - v->amp[k]) * speak[k];
                y += v->s[k] * spec[k] * v->amp[k];
            }
            /* the chiff: a breath of noise around the second and third harmonics as it speaks */
            float c = v->chiff;
            v->chiff = c > 1e-5f ? c * chiff_k : 0.f;
            if (c > 1e-5f) {
                float g = pi_svf_g(fminf(pi_note_hz((float)pv->note) * 2.5f, 0.4f * m->sr), m->sr), band;
                pi_svf_run(&v->chiff_f, pi_noise(&m->rng), g, pi_svf_k(0.7f), &band, NULL);
                y += band * c * chiff * 0.5f;
            }
            y += m->hiss_lp * wind * 0.09f; /* wind through the pipe's mouth */
            out += y * e * pv->vel;
        }
        if (m->knock + m->tick + m->thump > 1e-5f) { /* the action */
            float b1, b2, b3;
            pi_svf_run(&m->knock_f, pi_noise(&m->rng) * m->knock, knock_g, kk, &b1, NULL);
            pi_svf_run(&m->tick_f, pi_noise(&m->rng) * m->tick, tick_g, tk, &b2, NULL);
            pi_svf_run(&m->thump_f, pi_noise(&m->rng) * m->thump, thump_g, hk, &b3, NULL);
            out += action * (1.6f * b1 + 0.9f * b2 + 2.5f * b3);
            m->knock *= knock_fall;
            m->tick *= tick_fall;
            m->thump *= thump_fall;
            if (m->knock + m->tick + m->thump <= 1e-5f) m->knock = m->tick = m->thump = 0.f;
        }
        float o = pi_soft(out * amp);
        io[2 * i] += o;
        io[2 * i + 1] += o;
        if (fabsf(o) > loud) loud = fabsf(o);
    }
    m->show[0] = fminf(1.f, (float)held / 8.f);
    m->show[1] = fminf(1.f, loud * 3.f);
}
static float positive_readout(void *self, int what) {
    positive *m = (positive *)self;
    return what >= 0 && what < 2 ? m->show[what] : 0.f;
}
PI_POLY_INSTRUMENT_READOUT(positive, "positive", "Positive organ")
