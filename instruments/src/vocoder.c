/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* vocoder.c -- the vocoder instrument
 *
 * Render it over a voice, live or recorded (prismo_instrument_render_add):
 * what is in the buffer already is what it hears. The keys play a carrier synth
 * (WAVEFORM: saw, square, buzz, noise), and the vocoder lets through, band
 * by band, as much carrier as the voice has there. BANDS is how many
 * (4..24, spaced evenly in pitch from 100 Hz to 8 kHz). FORMANT moves the
 * carrier's bands up or down against the voice's (+-12 semitones: higher
 * or deeper characters). MIX blends the dry voice back in, from none to
 * all of it. A chord comes out about as loud as one note.
 */
#include "instrument.h"
#include "dsp.h"
#include "poly.h"

#define VC_BANDS 24
enum { vocoder_WAVE, vocoder_FORMANT, vocoder_BANDS, vocoder_MIX, vocoder_LEVEL, vocoder_A, vocoder_D, vocoder_S,
       vocoder_R, vocoder_GLIDE, vocoder_MODE, vocoder_COUNT };
static const pi_param_info vocoder_params[vocoder_COUNT] = {
    {"waveform", "WAVEFORM", "", 0.f, 1.f, 0.f, 0},
    {"formant", "FORMANT", "st", -12.f, 12.f, 0.f, 0},
    {"bands", "BANDS", "", 4.f, 24.f, 16.f, PI_PARAM_STEPPED},
    {"mix", "MIX", "", 0.f, 1.f, 0.f, 0},
    PI_POLY_PARAMS(5.f, 1000.f, 1.f, 200.f),
};
typedef struct {
    const pi_ctx *ctx;
    float sr, p[vocoder_COUNT];
    pi_poly poly;
    float ph[PI_POLY_VOICES];
    pi_svf ana[VC_BANDS], syn[VC_BANDS][2];
    float follow[VC_BANDS];
    float made_for[2]; /* bands and formant the coefficients are for */
    float ga[VC_BANDS], gs[VC_BANDS], kb;
    uint32_t rng;
    float carrier[64]; /* this chunk's carrier, mono */
    float norm;        /* carrier gain: a chord as loud as one note */
} vocoder;
static void vocoder_init(vocoder *m) {
    memset(m->ph, 0, sizeof(m->ph));
    memset(m->ana, 0, sizeof(m->ana));
    memset(m->syn, 0, sizeof(m->syn));
    memset(m->follow, 0, sizeof(m->follow));
    m->made_for[0] = -1.f;
    m->rng = 0xB0CA1u;
    m->norm = 1.f;
}
static void vocoder_start(vocoder *m, int i, int fresh) {
    if (fresh) m->ph[i] = 0.f;
}
static void vc_design(vocoder *m, int n) {
    for (int b = 0; b < n; b++) {
        float hz = 100.f * powf(80.f, ((float)b + 0.5f) / (float)n); /* 100 Hz .. 8 kHz */
        m->ga[b] = pi_svf_g(hz, m->sr);
        m->gs[b] = pi_svf_g(fminf(hz * powf(2.f, m->p[vocoder_FORMANT] / 12.f), 0.45f * m->sr), m->sr);
    }
    m->kb = 2.f / (1.f + (float)n * 0.25f); /* narrower with more bands */
    m->made_for[0] = (float)n;
    m->made_for[1] = m->p[vocoder_FORMANT];
}
static void vocoder_process(void *self, float *io, int frames) {
    vocoder *m = (vocoder *)self;
    const int n = (int)(m->p[vocoder_BANDS] + 0.5f);
    if (m->made_for[0] != (float)n || m->made_for[1] != m->p[vocoder_FORMANT]) vc_design(m, n);
    PI_POLY_ENV(vocoder, m, env);
    const float w = m->p[vocoder_WAVE], mix = m->p[vocoder_MIX], amp = PI_POLY_LEVEL(vocoder, m);
    const float rel = expf(-1.f / (0.008f * m->sr)); /* band levels: 8 ms to fall */
    for (int start = 0; start < frames; start += 64) {
        int len = frames - start < 64 ? frames - start : 64;
        memset(m->carrier, 0, sizeof(m->carrier));
        float power = 0.f; /* the notes' combined strength, as if they were unrelated */
        for (int vi = 0; vi < PI_POLY_VOICES; vi++) { /* the carrier: the notes held */
            pi_voice *v = &m->poly.v[vi];
            if (pi_voice_idle(v)) continue;
            float d = fminf(0.45f, pi_note_hz(pi_poly_note(&m->poly, vi, PI_POLY_GLIDE(vocoder, m), len)) / m->sr);
            for (int i = 0; i < len; i++) {
                float ph = m->ph[vi], x;
                if (w < 0.34f) x = pi_saw(ph, d);
                else if (w < 0.67f) x = pi_pulse(ph, d, 0.5f);
                else x = pi_saw(ph, d) * (1.f - (w - 0.67f) * 3.f) + pi_noise(&m->rng) * (w - 0.67f) * 3.f;
                m->carrier[i] += x * pi_voice_adsr(v, &env) * v->vel;
                m->ph[vi] = ph + d - floorf(ph + d);
            }
            float a = v->env * v->vel;
            power += a * a;
        }
        /* held notes add up: scale the carrier by 1/sqrt(their power), gliding
         * there over a few ms so notes coming and going don't step the level */
        const float target = 1.f / sqrtf(fmaxf(1.f, power)), from = m->norm;
        const float to = from + (target - from) * (1.f - expf(-(float)len / (0.005f * m->sr)));
        for (int i = 0; i < len; i++) m->carrier[i] *= from + (to - from) * (float)(i + 1) / (float)len;
        m->norm = to;
        for (int i = 0; i < len; i++) {
            float *s = io + 2 * (start + i);
            float voice = 0.5f * (s[0] + s[1]), out = 0.f;
            for (int b = 0; b < n; b++) {
                float band;
                pi_svf_run(&m->ana[b], voice, m->ga[b], m->kb, &band, NULL);
                float lvl = fabsf(band);
                m->follow[b] = lvl > m->follow[b] ? lvl : m->follow[b] * rel;
                float cb;
                pi_svf_run(&m->syn[b][0], m->carrier[i], m->gs[b], m->kb, &cb, NULL);
                out += cb * m->follow[b];
            }
            out *= amp * 0.35f; /* a voice at -22 dBFS comes out near -20 */
            s[0] = s[0] * mix + out;
            s[1] = s[1] * mix + out;
        }
    }
}
PI_POLY_INSTRUMENT(vocoder, "vocoder", "Vocoder")
